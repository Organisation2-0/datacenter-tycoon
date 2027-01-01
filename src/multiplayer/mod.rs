//! Mehrspieler (Peer-to-Peer): Lobbys im LAN (UDP-Broadcast) oder über den Server finden und
//! gemeinsam ein **Rechenzentrum-Rennen** spielen. Alle starten mit einem frischen Tycoon-Keller
//! (gleicher Zufallswert für die Aufträge); wer nach Ablauf der Zeit am meisten verdient hat,
//! gewinnt. Der echte Tycoon-Spielstand bleibt während des Rennens unangetastet (siehe
//! `persistence::RACE_ACTIVE`).
//!
//! Der Server vermittelt nur Lobbys und Adressen; Spieldaten laufen direkt zwischen den Spielern.

pub mod link;

use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;
use datacenter_proto::{GAME_UDP_PORT, JoinRequest, Lobby, LobbyCreate, LobbyUpdate};

use self::link::{Event, Found, Link, Phase};
use crate::AppState;
use crate::core::backend::{HttpBackend, NetError, SERVER_URL, STUN_PORT, server_host};
use crate::core::rng::Rng;
use crate::core::session::{SessionData, TycoonSave};
use crate::core::thermal::Telemetry;
use crate::persistence::{ActiveProfile, RACE_ACTIVE};

pub struct MultiplayerPlugin;

impl Plugin for MultiplayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Multiplayer::start())
            .init_resource::<RaceSession>()
            .add_systems(
                Update,
                (tick, handle_events, push_stats, coop_sync).chain(),
            )
            .add_systems(OnExit(AppState::MainMenu), leave_when_playing_alone)
            .add_systems(OnExit(AppState::TycoonMode), abandon_race_on_exit);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Lan,
    Server,
}

enum Req {
    List,
    Create { token: String, req: LobbyCreate },
    Pulse { token: String, id: String, req: LobbyUpdate },
    Join { token: String, id: String, req: JoinRequest },
    Close { token: String, id: String, account: String },
}

enum Resp {
    Listed(Result<Vec<Lobby>, NetError>),
    Created(Result<Lobby, NetError>),
    Pulsed(Result<datacenter_proto::LobbyPulse, NetError>),
    Joined(Result<Lobby, NetError>),
}

/// Zustand der Mehrspieler-Oberfläche und der laufenden Verbindung.
#[derive(Resource)]
pub struct Multiplayer {
    pub open: bool,
    pub tab: Tab,
    pub link: Option<Link>,
    pub lan: Vec<Found>,
    pub server: Vec<Found>,
    pub status: String,
    /// Dauer und Spielerzahl für neue Lobbys.
    pub minutes: u32,
    pub max_players: u32,
    /// Neue Lobbys als Koop-Sitzung (gemeinsame Kasse) statt als Rennen eröffnen.
    pub coop_mode: bool,
    pub clock: f64,
    beacon: Option<UdpSocket>,
    tx: Sender<Req>,
    rx: Mutex<Receiver<Resp>>,
    server_lobby: Option<String>,
    create_at: Option<(f64, String)>,
    join_at: Option<(f64, String)>,
    next_list: f64,
    next_pulse: f64,
}

/// Rennen-Zustand (Tycoon-Spielstand wird währenddessen beiseitegelegt).
#[derive(Resource, Default)]
pub struct RaceSession {
    pub active: bool,
    pub finished: bool,
    /// Koop-Sitzung statt Rennen.
    pub coop: bool,
    /// Kassenstand, den ich zuletzt mit der gemeinsamen Kasse abgeglichen habe.
    applied: Option<f64>,
    /// Summe meiner Kontoänderungen seit Beitritt.
    contrib: f64,
    stash: Option<SessionData>,
}

fn stun_addr() -> Option<SocketAddr> {
    (server_host().as_str(), STUN_PORT)
        .to_socket_addrs()
        .ok()?
        .find(SocketAddr::is_ipv4)
}

impl Multiplayer {
    fn start() -> Self {
        let (tx, worker_rx) = channel::<Req>();
        let (worker_tx, rx) = channel::<Resp>();
        std::thread::Builder::new()
            .name("lobby-server".into())
            .spawn(move || {
                let backend = HttpBackend::new(SERVER_URL);
                for request in worker_rx {
                    let response = match request {
                        Req::List => Some(Resp::Listed(backend.list_lobbies())),
                        Req::Create { token, req } => Some(Resp::Created(backend.create_lobby(&token, &req))),
                        Req::Pulse { token, id, req } => Some(Resp::Pulsed(backend.pulse_lobby(&token, &id, &req))),
                        Req::Join { token, id, req } => Some(Resp::Joined(backend.join_lobby(&token, &id, &req))),
                        Req::Close { token, id, account } => {
                            let _ = backend.close_lobby(&token, &id, &account);
                            None
                        }
                    };
                    if let Some(response) = response
                        && worker_tx.send(response).is_err()
                    {
                        break;
                    }
                }
            })
            .expect("Lobby-Thread");
        Self {
            open: false,
            tab: Tab::Lan,
            link: None,
            lan: Vec::new(),
            server: Vec::new(),
            status: String::new(),
            minutes: 10,
            max_players: 4,
            coop_mode: false,
            clock: 0.0,
            beacon: None,
            tx,
            rx: Mutex::new(rx),
            server_lobby: None,
            create_at: None,
            join_at: None,
            next_list: 0.0,
            next_pulse: 0.0,
        }
    }

    fn account(profile: &ActiveProfile) -> Option<(String, String)> {
        let link = &profile.0.server;
        Some((link.account_id.clone()?, link.token.clone()?))
    }

    /// Lobby eröffnen (`over_server`: zusätzlich in der Serverliste anzeigen).
    pub fn host(&mut self, profile: &ActiveProfile, over_server: bool) {
        if self.link.is_some() {
            return;
        }
        if !crate::net::signed_in(&profile.0) {
            self.status = "Mehrspieler braucht die Anmeldung mit Google.".into();
            return;
        }
        let name = profile.0.name.clone();
        let coop = self.coop_mode;
        let lobby_name = if coop { format!("{name}s Koop") } else { format!("{name}s Rennen") };
        let account = Self::account(profile);
        if over_server && account.is_none() {
            self.status = "Kein Server-Konto – Lobby nur im LAN möglich (Server nicht erreicht?).".into();
            return;
        }
        match Link::host(&name, &lobby_name, self.minutes, self.max_players, true, GAME_UDP_PORT) {
            Ok(mut link) => {
                if coop {
                    link.set_coop();
                }
                if over_server {
                    if let Some(stun) = stun_addr() {
                        link.query_public_endpoint(stun);
                    }
                    self.create_at = Some((self.clock + 1.2, lobby_name.clone()));
                }
                self.status = if over_server {
                    "Lobby wird beim Server angemeldet …".into()
                } else {
                    "Lobby im LAN sichtbar. Warte auf Mitspieler …".into()
                };
                self.link = Some(link);
            }
            Err(e) => self.status = format!("Lobby konnte nicht eröffnet werden: {e}"),
        }
    }

    /// Einer gefundenen Lobby beitreten.
    pub fn join(&mut self, profile: &ActiveProfile, found: &Found) {
        if self.link.is_some() {
            return;
        }
        if !crate::net::signed_in(&profile.0) {
            self.status = "Mehrspieler braucht die Anmeldung mit Google.".into();
            return;
        }
        match Link::join(&profile.0.name, found.addrs.clone()) {
            Ok(link) => {
                if let Some(id) = &found.server_id {
                    if let Some(stun) = stun_addr() {
                        link.query_public_endpoint(stun);
                    }
                    self.join_at = Some((self.clock + 1.0, id.clone()));
                }
                self.status = format!("Verbinde mit „{}“ …", found.name);
                self.link = Some(link);
            }
            Err(e) => self.status = format!("Verbindung nicht möglich: {e}"),
        }
    }

    /// Lobby verlassen bzw. schließen.
    pub fn leave(&mut self, profile: &ActiveProfile) {
        if let Some(link) = &mut self.link {
            link.leave();
        }
        self.link = None;
        self.create_at = None;
        self.join_at = None;
        if let (Some(id), Some((account, token))) = (self.server_lobby.take(), Self::account(profile)) {
            let _ = self.tx.send(Req::Close { token, id, account });
        }
    }

    pub fn refresh_server_list(&mut self) {
        self.next_list = 0.0;
    }
}

fn parse_addr(text: &str) -> Option<SocketAddr> {
    text.parse().ok()
}

/// Wandelt eine Serverlobby in einen Listeneintrag.
fn lobby_to_found(l: &Lobby, now: f64) -> Found {
    let mut addrs = Vec::new();
    if let Some(lan) = l.lan_addr.as_deref().and_then(parse_addr) {
        addrs.push(lan);
    }
    if let Some(public) = parse_addr(&l.public_addr) {
        addrs.push(public);
    }
    Found {
        name: l.name.clone(),
        host: l.host_name.clone(),
        players: l.players,
        max: l.max_players,
        minutes: l.minutes,
        coop: l.mode == "coop",
        addrs,
        server_id: Some(l.id.clone()),
        last_seen: now,
    }
}

#[allow(clippy::too_many_arguments)]
fn tick(
    time: Res<Time<Real>>,
    mut mp: ResMut<Multiplayer>,
    profile: Res<ActiveProfile>,
) {
    let now = time.elapsed_secs_f64();
    mp.clock = now;
    let mp = &mut *mp;

    if let Some(link) = &mut mp.link {
        link.poll(now);
    }

    // --- Serverlobby anlegen, sobald die öffentliche Adresse bekannt ist (oder Zeit um) ----------
    if let Some((at, lobby_name)) = mp.create_at.clone()
        && let Some(link) = &mp.link
        && (link.public_endpoint.is_some() || now >= at)
    {
        mp.create_at = None;
        if let Some((account, token)) = Multiplayer::account(&profile) {
            let lan_addr = link::local_ip().map(|ip| SocketAddr::new(ip, link.local_port()).to_string());
            let req = LobbyCreate {
                account_id: account,
                name: lobby_name,
                mode: if link.coop { "coop" } else { "race" }.into(),
                minutes: link.minutes,
                max_players: link.max_players,
                udp_port: link.local_port(),
                lan_addr,
                public_addr: link.public_endpoint.clone(),
            };
            let _ = mp.tx.send(Req::Create { token, req });
        }
    }
    // --- Beitritt über den Server melden (damit der Host ein Loch in sein NAT stanzt) ---------------
    if let Some((at, id)) = mp.join_at.clone()
        && let Some(link) = &mp.link
        && (link.public_endpoint.is_some() || now >= at)
    {
        mp.join_at = None;
        if let (Some(endpoint), Some((account, token))) =
            (link.public_endpoint.clone(), Multiplayer::account(&profile))
        {
            let _ = mp.tx.send(Req::Join {
                token,
                id,
                req: JoinRequest { account_id: account, endpoint },
            });
        }
    }
    // --- Lebenszeichen der Serverlobby --------------------------------------------------------------
    if let (Some(id), Some(link)) = (mp.server_lobby.clone(), &mp.link)
        && now >= mp.next_pulse
    {
        mp.next_pulse = now + 5.0;
        if let Some((account, token)) = Multiplayer::account(&profile) {
            let _ = mp.tx.send(Req::Pulse {
                token,
                id,
                req: LobbyUpdate {
                    account_id: account,
                    players: link.player_count() as u32,
                    started: link.phase != Phase::Lobby && !link.coop,
                },
            });
        }
    }
    // --- Serverliste auffrischen, solange das Fenster offen ist --------------------------------------
    if mp.open && mp.tab == Tab::Server && mp.link.is_none() && now >= mp.next_list {
        mp.next_list = now + 4.0;
        let _ = mp.tx.send(Req::List);
    }
    // --- LAN-Beacons lesen -----------------------------------------------------------------------------
    if mp.open && mp.tab == Tab::Lan && mp.link.is_none() {
        if mp.beacon.is_none() {
            mp.beacon = link::beacon_listener().ok();
        }
        if let Some(socket) = &mp.beacon {
            let mut buf = [0u8; 1024];
            while let Ok((n, from)) = socket.recv_from(&mut buf) {
                if let Some(found) = link::parse_beacon(&buf[..n], from, now) {
                    match mp.lan.iter_mut().find(|f| f.addrs == found.addrs) {
                        Some(slot) => *slot = found,
                        None => mp.lan.push(found),
                    }
                }
            }
        }
        mp.lan.retain(|f| now - f.last_seen < 4.0);
    } else if mp.beacon.is_some() {
        mp.beacon = None;
    }
    // --- Antworten des Lobby-Threads ------------------------------------------------------------------
    let responses: Vec<Resp> = mp.rx.lock().unwrap().try_iter().collect();
    for response in responses {
        match response {
            Resp::Listed(Ok(lobbies)) => {
                let own = mp.server_lobby.clone();
                mp.server = lobbies
                    .iter()
                    .filter(|l| own.as_deref() != Some(l.id.as_str()))
                    .map(|l| lobby_to_found(l, now))
                    .collect();
            }
            Resp::Listed(Err(e)) => {
                mp.status = e.message;
                mp.server.clear();
            }
            Resp::Created(Ok(lobby)) => {
                mp.server_lobby = Some(lobby.id);
                mp.next_pulse = now + 5.0;
                mp.status = "Lobby ist über den Server sichtbar. Warte auf Mitspieler …".into();
            }
            Resp::Created(Err(e)) => {
                mp.status = format!("Server-Lobby fehlgeschlagen: {} – weiter nur im LAN sichtbar.", e.message);
            }
            Resp::Pulsed(Ok(pulse)) => {
                let targets: Vec<SocketAddr> = pulse.joiners.iter().filter_map(|j| parse_addr(j)).collect();
                if let Some(link) = &mp.link {
                    link.punch(&targets);
                }
            }
            Resp::Pulsed(Err(e)) => {
                if e.status == Some(404) {
                    mp.server_lobby = None;
                }
            }
            Resp::Joined(Err(e)) => {
                mp.status = format!("Beitritt beim Server fehlgeschlagen: {}", e.message);
            }
            Resp::Joined(Ok(_)) => {}
        }
    }
}

/// Seed aus dem Lobbynamen: alle Spieler eines Rennens bekommen dieselben Aufträge.
fn race_seed(lobby: &str) -> u64 {
    lobby.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

#[allow(clippy::too_many_arguments)]
fn handle_events(
    mut mp: ResMut<Multiplayer>,
    mut race: ResMut<RaceSession>,
    mut tycoon: ResMut<TycoonSave>,
    mut next: ResMut<NextState<AppState>>,
    state: Res<State<AppState>>,
    profile: Res<ActiveProfile>,
) {
    let events: Vec<Event> = match &mut mp.link {
        Some(link) => std::mem::take(&mut link.events),
        None => return,
    };
    for event in events {
        match event {
            Event::PlayerJoined(name) => mp.status = format!("{name} ist beigetreten."),
            Event::PlayerLeft(name) => mp.status = format!("{name} hat die Lobby verlassen."),
            Event::Connected => mp.status = "Verbunden. Warte, bis der Host das Rennen startet …".into(),
            Event::Disconnected(reason) => {
                mp.status = reason;
                if race.active {
                    race.finished = true;
                } else {
                    mp.leave(&profile);
                }
            }
            Event::RaceStarted { .. } => {
                if *state.get() == AppState::MainMenu && !race.active {
                    let link_info = mp.link.as_ref().map(|l| (l.lobby_name.clone(), l.coop));
                    let (lobby, coop) = link_info.unwrap_or_default();
                    race.stash = tycoon.0.take();
                    race.coop = coop;
                    race.applied = None;
                    race.contrib = 0.0;
                    tycoon.0 = Some(if coop {
                        crate::persistence::begin_coop().unwrap_or_else(|| {
                            let mut data = SessionData::new_tycoon();
                            data.rng = Rng::new(race_seed(&lobby));
                            data
                        })
                    } else {
                        let mut data = SessionData::new_tycoon();
                        data.rng = Rng::new(race_seed(&lobby));
                        data
                    });
                    race.active = true;
                    race.finished = false;
                    if !coop {
                        RACE_ACTIVE.store(true, Ordering::Relaxed);
                    }
                    mp.open = false;
                    next.set(AppState::TycoonMode);
                }
            }
            Event::RaceFinished => race.finished = true,
        }
    }
}

/// Während des Rennens die eigenen Werte an die Mitspieler melden.
fn push_stats(
    mut mp: ResMut<Multiplayer>,
    race: Res<RaceSession>,
    tycoon: Res<TycoonSave>,
    telemetry: Res<Telemetry>,
) {
    if !race.active || race.finished {
        return;
    }
    let (Some(link), Some(data)) = (&mut mp.link, &tycoon.0) else {
        return;
    };
    link.set_own_stats(data.total_earned, telemetry.tflops, data.jobs.completed);
}

/// Koop: eigene Kontoänderungen an den Host melden und den Kassenstand der gemeinsamen Kasse übernehmen.
/// Jeder Spieler hat seine eigene Halle, aber alle teilen sich dasselbe Geld: Der Host addiert die
/// Beiträge (idempotent, daher verträgt es verlorene Pakete) und schickt die Summe an alle zurück.
fn coop_sync(mut mp: ResMut<Multiplayer>, mut race: ResMut<RaceSession>, mut tycoon: ResMut<TycoonSave>) {
    if !race.active || !race.coop || race.finished {
        return;
    }
    let (Some(link), Some(data)) = (&mut mp.link, &mut tycoon.0) else {
        return;
    };
    if link.phase != Phase::Coop {
        return;
    }
    let balance = data.wallet.balance();
    match race.applied {
        Some(applied) => race.contrib += balance - applied,
        None => {
            // Gast übernimmt beim ersten Mal die Kasse des Hosts, der Host behält seine.
            match (link.role, link.treasury) {
                (link::Role::Client, Some(treasury)) => {
                    data.wallet.set_balance(treasury);
                    race.applied = Some(treasury);
                }
                (link::Role::Host, _) => race.applied = Some(balance),
                _ => {}
            }
            return;
        }
    }
    link.set_own_contrib(race.contrib);
    let target = match link.treasury {
        Some(treasury) => treasury + race.contrib - link.echoed_contrib(),
        None => balance,
    };
    if (target - balance).abs() > 0.005 {
        data.wallet.set_balance(target);
    }
    race.applied = Some(data.wallet.balance());
}

/// Rennen ordentlich verlassen: eigener Spielstand zurück, Verbindung schließen.
pub fn end_race(mp: &mut Multiplayer, race: &mut RaceSession, tycoon: &mut TycoonSave, profile: &ActiveProfile) {
    if race.active {
        if race.coop {
            crate::persistence::end_coop(tycoon.0.as_ref());
            race.coop = false;
        }
        tycoon.0 = race.stash.take();
        race.active = false;
        race.finished = false;
        RACE_ACTIVE.store(false, Ordering::Relaxed);
    }
    mp.leave(profile);
}

/// Wer im Rennen das Spiel ins Menü verlässt (z. B. Esc-Menü), gibt auf.
fn abandon_race_on_exit(
    mut mp: ResMut<Multiplayer>,
    mut race: ResMut<RaceSession>,
    mut tycoon: ResMut<TycoonSave>,
    profile: Res<ActiveProfile>,
) {
    end_race(&mut mp, &mut race, &mut tycoon, &profile);
}

/// Wer aus dem Menü heraus allein spielt, verlässt die Lobby (sonst bliebe sie ohne Spieler offen).
fn leave_when_playing_alone(mut mp: ResMut<Multiplayer>, race: Res<RaceSession>, profile: Res<ActiveProfile>) {
    if !race.active && mp.link.is_some() {
        mp.leave(&profile);
    }
}

/// Formatiert Sekunden als `m:ss`.
pub fn clock_text(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_stable_and_differs_between_lobbies() {
        assert_eq!(race_seed("Anna"), race_seed("Anna"));
        assert_ne!(race_seed("Anna"), race_seed("Ben"));
        assert_eq!(clock_text(125.4), "2:05");
    }

    #[test]
    fn server_lobby_is_converted_with_both_addresses() {
        let lobby = Lobby {
            id: "x".into(),
            name: "L".into(),
            host_name: "H".into(),
            host_account: "a".into(),
            mode: "race".into(),
            minutes: 10,
            players: 1,
            max_players: 4,
            started: false,
            lan_addr: Some("192.168.1.2:48395".into()),
            public_addr: "203.0.113.5:48395".into(),
        };
        let found = lobby_to_found(&lobby, 1.0);
        assert_eq!(found.addrs.len(), 2);
        assert_eq!(found.server_id.as_deref(), Some("x"));
    }

    fn coop_app(link: Link) -> App {
        let mut app = App::new();
        let mut mp = Multiplayer::start();
        mp.link = Some(link);
        app.insert_resource(mp)
            .insert_resource(RaceSession { active: true, coop: true, ..default() })
            .insert_resource(TycoonSave(Some(SessionData::new_tycoon())))
            .add_systems(Update, coop_sync);
        app
    }

    fn balance(app: &App) -> f64 {
        app.world().resource::<TycoonSave>().0.as_ref().unwrap().wallet.balance()
    }

    fn pump(host: &mut App, guest: &mut App, from: f64, to: f64) {
        let mut t = from;
        while t < to {
            for app in [&mut *host, &mut *guest] {
                app.update();
                app.world_mut().resource_mut::<Multiplayer>().link.as_mut().unwrap().poll(t);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            t += 0.05;
        }
    }

    #[test]
    fn coop_wallet_is_shared_between_two_halls() {
        let mut host_link = Link::host("Anna", "Koop", 0, 4, false, 0).unwrap();
        host_link.set_coop();
        let guest_link = Link::join("Ben", vec![SocketAddr::from(([127, 0, 0, 1], host_link.local_port()))]).unwrap();
        let (mut host, mut guest) = (coop_app(host_link), coop_app(guest_link));
        pump(&mut host, &mut guest, 0.0, 2.0);
        let start = balance(&host);
        host.world_mut().resource_mut::<Multiplayer>().link.as_mut().unwrap().start_coop(2.0, start);
        pump(&mut host, &mut guest, 2.0, 5.0);
        assert!((balance(&guest) - start).abs() < 0.01, "Gast übernimmt die Kasse des Hosts");

        // Gast gibt 100 aus, Host verdient 300: beide sehen dieselbe Kasse.
        assert!(guest.world_mut().resource_mut::<TycoonSave>().0.as_mut().unwrap().wallet.try_spend(100.0));
        host.world_mut().resource_mut::<TycoonSave>().0.as_mut().unwrap().wallet.earn(300.0);
        pump(&mut host, &mut guest, 5.0, 9.0);
        let expected = start - 100.0 + 300.0;
        assert!((balance(&host) - expected).abs() < 0.01, "Host {} statt {expected}", balance(&host));
        assert!((balance(&guest) - expected).abs() < 0.01, "Gast {} statt {expected}", balance(&guest));

        // Gleichzeitige Änderungen in einem Bild gehen nicht verloren.
        guest.world_mut().resource_mut::<TycoonSave>().0.as_mut().unwrap().wallet.earn(50.0);
        host.world_mut().resource_mut::<TycoonSave>().0.as_mut().unwrap().wallet.earn(70.0);
        pump(&mut host, &mut guest, 9.0, 13.0);
        assert!((balance(&host) - (expected + 120.0)).abs() < 0.01);
        assert!((balance(&guest) - (expected + 120.0)).abs() < 0.01);
    }
}
