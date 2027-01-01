//! Peer-to-Peer-Verbindung über UDP (Stern: ein Host, bis zu sieben Mitspieler).
//!
//! Die Logik ist unabhängig von Bevy und mit simulierter Zeit testbar: [`Link::poll`] nimmt die
//! aktuelle Zeit in Sekunden entgegen. Nachrichten sind kleine JSON-Pakete; verlorene Pakete
//! schaden nicht, weil Stand (Rangliste, Phase, Restzeit) mehrmals pro Sekunde komplett gesendet wird.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use serde::{Deserialize, Serialize};

/// Port, auf dem Hosts im LAN ihre Lobby ausrufen (Beacons) und Suchende lauschen.
pub const BEACON_PORT: u16 = 48396;
/// Ohne Lebenszeichen so lange (s) gilt ein Mitspieler als weg.
pub const PEER_TIMEOUT_S: f64 = 6.0;
const SEND_INTERVAL_S: f64 = 0.5;
const BEACON_INTERVAL_S: f64 = 1.0;
const JOIN_INTERVAL_S: f64 = 0.4;
const JOIN_GIVE_UP_S: f64 = 10.0;
const HOST_TIMEOUT_S: f64 = 8.0;
/// Nach Ablauf der Zeit wartet der Mitspieler so lange auf das Endergebnis des Hosts.
const DONE_GRACE_S: f64 = 3.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PlayerEntry {
    pub name: String,
    pub earned: f64,
    pub tflops: f32,
    pub jobs: u32,
    /// Koop: Summe aller Kontoänderungen dieses Spielers seit Beitritt (steigt und fällt).
    #[serde(default)]
    pub contrib: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WirePhase {
    Lobby,
    Race,
    Done,
    Coop,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t")]
enum Msg {
    Beacon {
        name: String,
        host: String,
        players: u32,
        max: u32,
        minutes: u32,
        port: u16,
        #[serde(default)]
        coop: bool,
    },
    Join { name: String },
    Welcome { you: u8 },
    Full,
    Roster {
        players: Vec<PlayerEntry>,
        phase: WirePhase,
        remaining_s: f32,
        minutes: u32,
        lobby: String,
        you: u8,
        #[serde(default)]
        treasury: f64,
    },
    Stats {
        earned: f64,
        tflops: f32,
        jobs: u32,
        #[serde(default)]
        contrib: f64,
    },
    Leave,
    Punch,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Lobby,
    Race { ends_at: f64 },
    /// Koop-Sitzung läuft (ohne Zeitlimit; der Host beendet sie).
    Coop,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Client,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    PlayerJoined(String),
    PlayerLeft(String),
    Connected,
    RaceStarted { minutes: u32 },
    RaceFinished,
    Disconnected(String),
}

struct Peer {
    addr: SocketAddr,
    last_seen: f64,
    entry: PlayerEntry,
}

pub struct Link {
    socket: UdpSocket,
    pub role: Role,
    pub lobby_name: String,
    pub minutes: u32,
    pub max_players: u32,
    /// Im LAN per Broadcast ausrufen?
    pub broadcast: bool,
    peers: Vec<Peer>,
    /// Alle Spieler wie sie jeder sieht (Index 0 = Host).
    pub roster: Vec<PlayerEntry>,
    pub you: usize,
    candidates: Vec<SocketAddr>,
    host_addr: Option<SocketAddr>,
    pub connected: bool,
    pub phase: Phase,
    /// Koop-Lobby (gemeinsame Kasse statt Rennen)?
    pub coop: bool,
    /// Gemeinsame Kasse laut Host (Koop, ab Start bekannt).
    pub treasury: Option<f64>,
    treasury_base: f64,
    /// Beiträge ausgeschiedener Mitspieler (bleiben in der Kasse).
    departed: f64,
    pub events: Vec<Event>,
    /// Von außen sichtbare Adresse laut Server-Abfrage (falls schon beantwortet).
    pub public_endpoint: Option<String>,
    own: PlayerEntry,
    started_at: f64,
    last_roster_rx: f64,
    next_send: f64,
    next_beacon: f64,
    next_join: f64,
    done_deadline: Option<f64>,
}

fn bind(port: u16) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind(("0.0.0.0", port))?;
    socket.set_nonblocking(true)?;
    let _ = socket.set_broadcast(true);
    Ok(socket)
}

/// IP-Adresse der Netzwerkkarte, über die ins Internet/LAN gesendet wird (es wird nichts gesendet).
pub fn local_ip() -> Option<IpAddr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("192.0.2.1:9").ok()?;
    probe.local_addr().ok().map(|a| a.ip())
}

impl Link {
    fn new(socket: UdpSocket, role: Role, name: &str) -> Self {
        Self {
            socket,
            role,
            lobby_name: String::new(),
            minutes: 10,
            max_players: 4,
            broadcast: false,
            peers: Vec::new(),
            roster: vec![PlayerEntry {
                name: name.to_string(),
                ..default_entry()
            }],
            you: 0,
            candidates: Vec::new(),
            host_addr: None,
            connected: role == Role::Host,
            phase: Phase::Lobby,
            coop: false,
            treasury: None,
            treasury_base: 0.0,
            departed: 0.0,
            events: Vec::new(),
            public_endpoint: None,
            own: PlayerEntry {
                name: name.to_string(),
                ..default_entry()
            },
            started_at: f64::NAN,
            last_roster_rx: 0.0,
            next_send: 0.0,
            next_beacon: 0.0,
            next_join: 0.0,
            done_deadline: None,
        }
    }

    /// Lobby eröffnen. `port` 0 = beliebiger freier Port (der Standardport wird zuerst versucht).
    pub fn host(
        name: &str,
        lobby_name: &str,
        minutes: u32,
        max_players: u32,
        broadcast: bool,
        port: u16,
    ) -> io::Result<Self> {
        let socket = bind(port).or_else(|_| bind(0))?;
        let mut link = Self::new(socket, Role::Host, name);
        link.lobby_name = lobby_name.to_string();
        link.minutes = minutes;
        link.max_players = max_players.clamp(2, 8);
        link.broadcast = broadcast;
        Ok(link)
    }

    /// Einer Lobby beitreten; `candidates` sind mögliche Adressen des Hosts (LAN, öffentlich).
    pub fn join(name: &str, candidates: Vec<SocketAddr>) -> io::Result<Self> {
        let mut link = Self::new(bind(0)?, Role::Client, name);
        link.candidates = candidates;
        Ok(link)
    }

    pub fn local_port(&self) -> u16 {
        self.socket.local_addr().map_or(0, |a| a.port())
    }

    /// Sendet eine „Wer bin ich“-Abfrage an den UDP-Dienst des Servers.
    pub fn query_public_endpoint(&self, server: SocketAddr) {
        let _ = self.socket.send_to(b"DCT?", server);
    }

    /// Löcher in den eigenen NAT-Router „stanzen“: Pakete an künftige Mitspieler schicken.
    pub fn punch(&self, targets: &[SocketAddr]) {
        for target in targets {
            for _ in 0..3 {
                self.send_to(*target, &Msg::Punch);
            }
        }
    }

    /// Lobby als Koop-Lobby (bis 4 Spieler) kennzeichnen.
    pub fn set_coop(&mut self) {
        self.coop = true;
        self.max_players = self.max_players.clamp(2, 4);
    }

    /// Koop: eigene Kontoänderung seit Beitritt melden.
    pub fn set_own_contrib(&mut self, contrib: f64) {
        self.own.contrib = contrib;
        if self.role == Role::Host {
            self.roster[0] = self.own.clone();
        }
    }

    /// Koop: Beitrag, den der Host von mir zuletzt gesehen hat (kommt per Roster zurück).
    pub fn echoed_contrib(&self) -> f64 {
        match self.role {
            Role::Host => self.own.contrib,
            Role::Client => self.roster.get(self.you).map_or(0.0, |p| p.contrib),
        }
    }

    /// Host startet die Koop-Sitzung; `balance` ist der Kassenstand zum Start.
    pub fn start_coop(&mut self, now: f64, balance: f64) {
        if self.role == Role::Host && self.coop && self.phase == Phase::Lobby {
            self.phase = Phase::Coop;
            self.treasury_base = balance - self.own.contrib;
            self.treasury = Some(balance);
            self.started_at = now;
            self.events.push(Event::RaceStarted { minutes: 0 });
            self.next_send = now;
        }
    }

    pub fn set_own_stats(&mut self, earned: f64, tflops: f32, jobs: u32) {
        self.own.earned = earned;
        self.own.tflops = tflops;
        self.own.jobs = jobs;
        if self.role == Role::Host {
            self.roster[0] = self.own.clone();
        }
    }

    pub fn player_count(&self) -> usize {
        self.roster.len()
    }

    /// Host startet das Rennen.
    pub fn start_race(&mut self, now: f64) {
        if self.role == Role::Host && !self.coop && self.phase == Phase::Lobby {
            self.phase = Phase::Race {
                ends_at: now + f64::from(self.minutes) * 60.0,
            };
            self.started_at = now;
            self.events.push(Event::RaceStarted { minutes: self.minutes });
            self.next_send = now;
        }
    }

    /// Verbleibende Sekunden des Rennens.
    pub fn remaining(&self, now: f64) -> Option<f64> {
        match self.phase {
            Phase::Race { ends_at } => Some((ends_at - now).max(0.0)),
            _ => None,
        }
    }

    /// Rangliste nach Verdienst (Index im Roster, Eintrag).
    pub fn ranking(&self) -> Vec<(usize, &PlayerEntry)> {
        let mut list: Vec<_> = self.roster.iter().enumerate().collect();
        list.sort_by(|a, b| b.1.earned.total_cmp(&a.1.earned));
        list
    }

    pub fn leave(&mut self) {
        match self.role {
            Role::Host => {
                for peer in &self.peers {
                    self.send_to(peer.addr, &Msg::Closed);
                }
            }
            Role::Client => {
                if let Some(host) = self.host_addr {
                    self.send_to(host, &Msg::Leave);
                }
            }
        }
    }

    fn send_to(&self, addr: SocketAddr, msg: &Msg) {
        if let Ok(bytes) = serde_json::to_vec(msg) {
            let _ = self.socket.send_to(&bytes, addr);
        }
    }

    fn roster_message(&self, now: f64, you: usize) -> Msg {
        Msg::Roster {
            players: self.roster.clone(),
            phase: match self.phase {
                Phase::Lobby => WirePhase::Lobby,
                Phase::Race { .. } => WirePhase::Race,
                Phase::Coop => WirePhase::Coop,
                Phase::Done => WirePhase::Done,
            },
            remaining_s: self.remaining(now).unwrap_or(0.0) as f32,
            minutes: self.minutes,
            lobby: self.lobby_name.clone(),
            you: you as u8,
            treasury: self.treasury.unwrap_or(0.0),
        }
    }

    fn rebuild_roster(&mut self) {
        self.roster = std::iter::once(self.own.clone())
            .chain(self.peers.iter().map(|p| p.entry.clone()))
            .collect();
    }

    /// Alles pro Bild: Pakete lesen, Zeitgeber bedienen.
    pub fn poll(&mut self, now: f64) {
        if self.started_at.is_nan() {
            self.started_at = now;
            self.last_roster_rx = now;
        }
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = self.socket.recv_from(&mut buf) {
            let data = &buf[..n];
            if let Ok(msg) = serde_json::from_slice::<Msg>(data) {
                match self.role {
                    Role::Host => self.host_receive(msg, from, now),
                    Role::Client => self.client_receive(msg, from, now),
                }
            } else if let Ok(text) = std::str::from_utf8(data)
                && text.parse::<SocketAddr>().is_ok()
            {
                self.public_endpoint = Some(text.to_string());
            }
        }
        match self.role {
            Role::Host => self.host_tick(now),
            Role::Client => self.client_tick(now),
        }
    }

    fn host_receive(&mut self, msg: Msg, from: SocketAddr, now: f64) {
        match msg {
            Msg::Join { name } => {
                if let Some(peer) = self.peers.iter_mut().find(|p| p.addr == from) {
                    peer.last_seen = now;
                    let you = 1 + self.peers.iter().position(|p| p.addr == from).unwrap_or(0);
                    self.send_to(from, &Msg::Welcome { you: you as u8 });
                    return;
                }
                let open = self.phase == Phase::Lobby || (self.coop && self.phase == Phase::Coop);
                if !open || self.roster.len() as u32 >= self.max_players {
                    self.send_to(from, &Msg::Full);
                    return;
                }
                let name = clean_name(&name, self.roster.len());
                self.peers.push(Peer {
                    addr: from,
                    last_seen: now,
                    entry: PlayerEntry {
                        name: name.clone(),
                        ..default_entry()
                    },
                });
                self.rebuild_roster();
                self.events.push(Event::PlayerJoined(name));
                self.send_to(from, &Msg::Welcome { you: self.peers.len() as u8 });
                self.next_send = now;
            }
            Msg::Stats { earned, tflops, jobs, contrib } => {
                if let Some(peer) = self.peers.iter_mut().find(|p| p.addr == from) {
                    peer.last_seen = now;
                    // Während des Rennens zählen nur steigende Werte (kein Zurückdrehen).
                    peer.entry.earned = earned.max(0.0);
                    peer.entry.tflops = tflops.max(0.0);
                    peer.entry.jobs = jobs;
                    peer.entry.contrib = if contrib.is_finite() { contrib } else { 0.0 };
                }
            }
            Msg::Leave => {
                if let Some(i) = self.peers.iter().position(|p| p.addr == from) {
                    let peer = self.peers.remove(i);
                    self.departed += peer.entry.contrib;
                    self.events.push(Event::PlayerLeft(peer.entry.name));
                    self.rebuild_roster();
                    self.next_send = now;
                }
            }
            _ => {}
        }
    }

    fn host_tick(&mut self, now: f64) {
        // Zeit abgelaufen → Rennen beendet.
        if let Phase::Race { ends_at } = self.phase
            && now >= ends_at
        {
            self.phase = Phase::Done;
            self.events.push(Event::RaceFinished);
            self.next_send = now;
        }
        // Verschwundene Mitspieler entfernen.
        let before = self.peers.len();
        let mut gone = Vec::new();
        self.peers.retain(|p| {
            let alive = now - p.last_seen <= PEER_TIMEOUT_S;
            if !alive {
                gone.push(p.entry.name.clone());
            }
            if !alive {
                self.departed += p.entry.contrib;
            }
            alive
        });
        if self.peers.len() != before {
            for name in gone {
                self.events.push(Event::PlayerLeft(name));
            }
            self.next_send = now;
        }
        self.rebuild_roster();
        self.roster[0] = self.own.clone();
        if self.phase == Phase::Coop {
            self.treasury = Some(self.treasury_base + self.departed + self.roster.iter().map(|p| p.contrib).sum::<f64>());
        }
        if now >= self.next_send {
            self.next_send = now + SEND_INTERVAL_S;
            for (i, peer) in self.peers.iter().enumerate() {
                let msg = self.roster_message(now, i + 1);
                self.send_to(peer.addr, &msg);
            }
        }
        if self.broadcast && self.phase == Phase::Lobby && now >= self.next_beacon {
            self.next_beacon = now + BEACON_INTERVAL_S;
            let beacon = Msg::Beacon {
                name: self.lobby_name.clone(),
                host: self.own.name.clone(),
                players: self.roster.len() as u32,
                max: self.max_players,
                minutes: self.minutes,
                port: self.local_port(),
                coop: self.coop,
            };
            let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, BEACON_PORT))];
            if let Some(IpAddr::V4(ip)) = local_ip() {
                let o = ip.octets();
                targets.push(SocketAddr::from((Ipv4Addr::new(o[0], o[1], o[2], 255), BEACON_PORT)));
            }
            for target in targets {
                self.send_to(target, &beacon);
            }
        }
    }

    fn client_receive(&mut self, msg: Msg, from: SocketAddr, now: f64) {
        let known = self.host_addr == Some(from) || (self.host_addr.is_none() && self.candidates.contains(&from));
        // Antworten des Hosts kommen im LAN/NAT von der Adresse, an die wir geschickt haben.
        let known = known || (self.host_addr.is_none() && self.candidates.iter().any(|c| c.ip() == from.ip()));
        if !known {
            return;
        }
        match msg {
            Msg::Welcome { you } => {
                if !self.connected {
                    self.connected = true;
                    self.host_addr = Some(from);
                    self.you = usize::from(you);
                    self.last_roster_rx = now;
                    self.events.push(Event::Connected);
                }
            }
            Msg::Full => {
                if !self.connected {
                    self.events.push(Event::Disconnected("Die Lobby ist voll oder schon gestartet.".into()));
                    self.candidates.clear();
                }
            }
            Msg::Roster { players, phase, remaining_s, minutes, lobby, you, treasury } => {
                if !self.connected {
                    self.connected = true;
                    self.host_addr = Some(from);
                    self.events.push(Event::Connected);
                }
                self.last_roster_rx = now;
                self.roster = players;
                self.you = usize::from(you);
                self.minutes = minutes;
                self.lobby_name = lobby;
                match phase {
                    WirePhase::Lobby => {}
                    WirePhase::Coop => {
                        self.coop = true;
                        self.treasury = Some(treasury);
                        if self.phase == Phase::Lobby {
                            self.phase = Phase::Coop;
                            self.events.push(Event::RaceStarted { minutes: 0 });
                        }
                    }
                    WirePhase::Race => match self.phase {
                        Phase::Lobby => {
                            self.phase = Phase::Race {
                                ends_at: now + f64::from(remaining_s),
                            };
                            self.events.push(Event::RaceStarted { minutes });
                        }
                        Phase::Race { .. } => {
                            self.phase = Phase::Race {
                                ends_at: now + f64::from(remaining_s),
                            };
                        }
                        Phase::Done | Phase::Coop => {}
                    },
                    WirePhase::Done => {
                        if self.phase != Phase::Done {
                            self.phase = Phase::Done;
                            self.events.push(Event::RaceFinished);
                        }
                    }
                }
            }
            Msg::Closed => {
                self.events.push(Event::Disconnected("Der Host hat die Lobby geschlossen.".into()));
                self.connected = false;
                self.candidates.clear();
                self.host_addr = None;
            }
            _ => {}
        }
    }

    fn client_tick(&mut self, now: f64) {
        if !self.connected {
            if self.candidates.is_empty() {
                return;
            }
            if now - self.started_at > JOIN_GIVE_UP_S {
                self.candidates.clear();
                self.events.push(Event::Disconnected("Keine Antwort vom Host.".into()));
                return;
            }
            if now >= self.next_join {
                self.next_join = now + JOIN_INTERVAL_S;
                let msg = Msg::Join { name: self.own.name.clone() };
                for candidate in self.candidates.clone() {
                    self.send_to(candidate, &msg);
                }
            }
            return;
        }
        let Some(host) = self.host_addr else { return };
        if now >= self.next_send {
            self.next_send = now + SEND_INTERVAL_S;
            self.send_to(
                host,
                &Msg::Stats {
                    earned: self.own.earned,
                    tflops: self.own.tflops,
                    jobs: self.own.jobs,
                    contrib: self.own.contrib,
                },
            );
        }
        if now - self.last_roster_rx > HOST_TIMEOUT_S {
            self.connected = false;
            self.host_addr = None;
            self.candidates.clear();
            self.events.push(Event::Disconnected("Verbindung zum Host verloren.".into()));
            return;
        }
        // Zeit abgelaufen, aber das Endergebnis fehlt noch: kurz warten, dann selbst beenden.
        if let Phase::Race { ends_at } = self.phase {
            let deadline = *self.done_deadline.get_or_insert(ends_at + DONE_GRACE_S);
            if now >= deadline {
                self.phase = Phase::Done;
                self.done_deadline = None;
                self.events.push(Event::RaceFinished);
            } else if now < ends_at {
                self.done_deadline = Some(ends_at + DONE_GRACE_S);
            }
        }
    }
}

fn default_entry() -> PlayerEntry {
    PlayerEntry::default()
}

fn clean_name(raw: &str, index: usize) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).take(24).collect();
    let name = name.trim().to_string();
    if name.is_empty() { format!("Spieler {}", index + 1) } else { name }
}

/// Eine über LAN-Beacon oder Server gefundene Lobby.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub players: u32,
    pub max: u32,
    pub minutes: u32,
    pub coop: bool,
    /// Mögliche Adressen des Hosts (LAN, öffentlich).
    pub addrs: Vec<SocketAddr>,
    /// Lobby-ID auf dem Server (nur bei Serverlobbys).
    pub server_id: Option<String>,
    pub last_seen: f64,
}

/// Liest ein LAN-Beacon (nur gültige Spiel-Pakete).
pub fn parse_beacon(data: &[u8], from: SocketAddr, now: f64) -> Option<Found> {
    match serde_json::from_slice::<Msg>(data).ok()? {
        Msg::Beacon { name, host, players, max, minutes, port, coop } => Some(Found {
            coop,
            name,
            host,
            players,
            max,
            minutes,
            addrs: vec![SocketAddr::new(from.ip(), port)],
            server_id: None,
            last_seen: now,
        }),
        _ => None,
    }
}

/// Lauschsocket für LAN-Beacons.
pub fn beacon_listener() -> io::Result<UdpSocket> {
    bind(BEACON_PORT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback(port: u16) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, port))
    }

    fn pump(links: &mut [&mut Link], from: f64, to: f64) {
        let mut t = from;
        while t < to {
            for link in links.iter_mut() {
                link.poll(t);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            t += 0.05;
        }
    }

    #[test]
    fn join_exchange_stats_race_and_finish() {
        let mut host = Link::host("Anna", "Testlobby", 1, 3, false, 0).unwrap();
        let mut guest = Link::join("Ben", vec![loopback(host.local_port())]).unwrap();
        pump(&mut [&mut host, &mut guest], 0.0, 2.0);
        assert!(guest.connected, "Gast muss verbunden sein");
        assert_eq!(host.roster.len(), 2);
        assert_eq!(guest.roster.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Anna", "Ben"]);
        assert_eq!(guest.you, 1);
        assert!(host.events.contains(&Event::PlayerJoined("Ben".into())));
        assert!(guest.events.contains(&Event::Connected));

        // Statistik fließt in beide Richtungen.
        host.set_own_stats(100.0, 1.5, 2);
        guest.set_own_stats(250.0, 0.5, 4);
        pump(&mut [&mut host, &mut guest], 2.0, 4.0);
        assert_eq!(host.ranking()[0].1.name, "Ben");
        assert!((guest.roster[0].earned - 100.0).abs() < 1e-9);

        // Rennen: Start beim Host, Gast zieht nach, Ende per Zeit.
        host.start_race(4.0);
        pump(&mut [&mut host, &mut guest], 4.0, 6.0);
        assert!(matches!(guest.phase, Phase::Race { .. }));
        assert!(guest.events.iter().any(|e| matches!(e, Event::RaceStarted { minutes: 1 })));
        assert!(host.remaining(10.0).unwrap() > 50.0);
        pump(&mut [&mut host, &mut guest], 6.0, 70.0);
        assert_eq!(host.phase, Phase::Done);
        assert_eq!(guest.phase, Phase::Done);
    }

    #[test]
    fn full_lobby_and_leaving() {
        let mut host = Link::host("Anna", "Klein", 5, 2, false, 0).unwrap();
        let mut a = Link::join("Ben", vec![loopback(host.local_port())]).unwrap();
        let mut b = Link::join("Cleo", vec![loopback(host.local_port())]).unwrap();
        pump(&mut [&mut host, &mut a, &mut b], 0.0, 2.0);
        assert_eq!(host.roster.len(), 2, "nur Platz für zwei");
        assert!(a.connected ^ b.connected);
        a.leave();
        b.leave();
        pump(&mut [&mut host], 2.0, 2.5);
        assert_eq!(host.roster.len(), 1);
    }

    #[test]
    fn host_close_disconnects_clients_and_garbage_is_ignored() {
        let mut host = Link::host("Anna", "Zu", 5, 4, false, 0).unwrap();
        let mut guest = Link::join("Ben", vec![loopback(host.local_port())]).unwrap();
        // Müll-Paket an den Host.
        UdpSocket::bind("127.0.0.1:0").unwrap().send_to(b"hallo welt", loopback(host.local_port())).unwrap();
        pump(&mut [&mut host, &mut guest], 0.0, 1.5);
        assert!(guest.connected);
        host.leave();
        pump(&mut [&mut guest], 1.5, 2.0);
        assert!(guest.events.iter().any(|e| matches!(e, Event::Disconnected(_))));
    }

    #[test]
    fn beacons_are_parsed_and_names_cleaned() {
        let msg = Msg::Beacon { name: "X".into(), host: "Y".into(), players: 1, max: 4, minutes: 10, port: 48395, coop: false };
        let bytes = serde_json::to_vec(&msg).unwrap();
        let found = parse_beacon(&bytes, "192.168.1.9:5000".parse().unwrap(), 3.0).unwrap();
        assert_eq!(found.addrs, vec!["192.168.1.9:48395".parse::<SocketAddr>().unwrap()]);
        assert!(parse_beacon(b"{}", loopback(1), 0.0).is_none());
        assert_eq!(clean_name("\u{7}  ", 2), "Spieler 3");
    }

    #[test]
    fn coop_treasury_adds_up_contributions() {
        let mut host = Link::host("Anna", "Koop", 0, 8, false, 0).unwrap();
        host.set_coop();
        assert_eq!(host.max_players, 4, "Koop ist auf 4 Spieler begrenzt");
        let mut guest = Link::join("Ben", vec![loopback(host.local_port())]).unwrap();
        pump(&mut [&mut host, &mut guest], 0.0, 2.0);
        host.start_coop(2.0, 10_000.0);
        pump(&mut [&mut host, &mut guest], 2.0, 4.0);
        assert_eq!(guest.phase, Phase::Coop);
        assert!(guest.coop);
        assert!((guest.treasury.unwrap() - 10_000.0).abs() < 1e-6);

        // Gast verdient 500, Host gibt 200 aus: Kasse = 10 300 bei beiden.
        guest.set_own_contrib(500.0);
        host.set_own_contrib(-200.0);
        pump(&mut [&mut host, &mut guest], 4.0, 6.0);
        assert!((host.treasury.unwrap() - 10_300.0).abs() < 1e-6);
        assert!((guest.treasury.unwrap() - 10_300.0).abs() < 1e-6);
        assert!((guest.echoed_contrib() - 500.0).abs() < 1e-6);

        // Verlässt der Gast die Sitzung, bleibt sein Beitrag in der Kasse.
        guest.leave();
        pump(&mut [&mut host], 6.0, 7.0);
        assert_eq!(host.roster.len(), 1);
        assert!((host.treasury.unwrap() - 10_300.0).abs() < 1e-6);
    }
}
