//! Discord Rich Presence: zeigt in Discord, was du gerade im Spiel machst (Hauptmenü, Tycoon,
//! Free-Build, Koop/Rennen). Das Spiel spricht dafür nur lokal mit dem laufenden Discord-Programm
//! (IPC) – es gehen keine Daten an andere Server. Abschaltbar unter Einstellungen → Spiel.
//!
//! Die Anwendungs-ID (öffentlich, kein Geheimnis) steht in `src/discord_app_id.txt`; ist die Datei
//! leer, bleibt die Funktion aus. Das Logo muss im Discord-Entwicklerportal unter „Rich Presence →
//! Art Assets“ als `dct_logo` hochgeladen werden (Datei: `assets/branding/dct-logo-1024.png`).

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use discord_rich_presence::activity::{Activity, Assets, Party, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

use crate::AppState;
use crate::core::session::TycoonSave;
use crate::multiplayer::Multiplayer;
use crate::persistence::{ActiveProfile, RACE_ACTIVE};

const APP_ID: &str = include_str!("discord_app_id.txt");
/// Discord erlaubt wenige Aktualisierungen; mindestens so viele Sekunden Abstand.
const MIN_INTERVAL: Duration = Duration::from_secs(16);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub details: String,
    pub state: String,
    /// (aktuelle Spieler, maximal) in einer Lobby/Koop-Runde.
    pub party: Option<(i32, i32)>,
}

pub struct DiscordPlugin;

impl Plugin for DiscordPlugin {
    fn build(&self, app: &mut App) {
        let id = APP_ID.trim();
        if id.is_empty() {
            app.insert_resource(Presence { tx: None, last: None, sent_at: None });
            return;
        }
        let (tx, rx) = channel::<Option<Status>>();
        let id = id.to_string();
        std::thread::Builder::new().name("discord-presence".into()).spawn(move || worker(&id, &rx)).ok();
        app.insert_resource(Presence { tx: Some(tx), last: None, sent_at: None })
            .add_systems(Update, update_presence);
    }
}

#[derive(Resource)]
struct Presence {
    tx: Option<Sender<Option<Status>>>,
    last: Option<Option<Status>>,
    sent_at: Option<Instant>,
}

/// Was soll Discord gerade anzeigen?
fn describe(state: AppState, in_multiplayer_menu: bool, data: Option<(f64, f64)>, race: bool, lobby: Option<(usize, u32, bool)>) -> Status {
    let day = |hours: f64| (hours / 24.0).floor() as i64 + 1;
    match state {
        AppState::MainMenu => {
            if in_multiplayer_menu {
                let state = lobby.map_or("Sucht Mitspieler".to_string(), |(n, max, coop)| {
                    format!("{} · {n}/{max} Spieler", if coop { "Koop-Lobby" } else { "Rennen-Lobby" })
                });
                Status { details: "In der Mehrspieler-Lobby".into(), state, party: lobby.map(|(n, max, _)| (n as i32, max as i32)) }
            } else {
                Status { details: "Im Hauptmenü".into(), state: "Plant das nächste Rechenzentrum".into(), party: None }
            }
        }
        AppState::TycoonMode => {
            let (hours, tflops) = data.unwrap_or_default();
            let mode = match (race, lobby) {
                (true, _) => "Rechenzentrum-Rennen",
                (false, Some((_, _, true))) => "Koop-Rechenzentrum",
                _ => "Tycoon-Modus",
            };
            Status {
                details: mode.into(),
                state: format!("Tag {} · {tflops:.1} TFLOPS", day(hours)),
                party: lobby.map(|(n, max, _)| (n as i32, max as i32)),
            }
        }
        AppState::FreeBuildMode => Status { details: "Free-Build-Modus".into(), state: "Baut Server ohne Budget".into(), party: None },
    }
}

fn update_presence(
    state: Res<State<AppState>>,
    profile: Res<ActiveProfile>,
    tycoon: Res<TycoonSave>,
    mp: Res<Multiplayer>,
    telemetry: Res<crate::core::thermal::Telemetry>,
    mut presence: ResMut<Presence>,
) {
    let Some(tx) = presence.tx.clone() else { return };
    let wanted: Option<Status> = if profile.0.settings.discord_presence {
        let data = tycoon.0.as_ref().map(|d| (d.clock_hours, f64::from(telemetry.tflops)));
        let lobby = mp.link.as_ref().filter(|l| l.connected).map(|l| (l.player_count(), l.max_players, l.coop));
        Some(describe(*state.get(), mp.open, data, RACE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed), lobby))
    } else {
        None
    };
    if presence.last.as_ref() == Some(&wanted) {
        return;
    }
    if presence.sent_at.is_some_and(|t| t.elapsed() < MIN_INTERVAL) {
        return;
    }
    let _ = tx.send(wanted.clone());
    presence.last = Some(wanted);
    presence.sent_at = Some(Instant::now());
}

fn worker(app_id: &str, rx: &Receiver<Option<Status>>) {
    let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut client: Option<DiscordIpcClient> = None;
    let mut latest: Option<Status> = None;
    let mut dirty = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(status) => {
                latest = status;
                dirty = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Nicht verbunden: regelmäßig erneut versuchen (Discord kann später starten).
        if client.is_none() {
            let mut c = DiscordIpcClient::new(app_id);
            if c.connect().is_ok() {
                client = Some(c);
                dirty = true;
            }
        }
        let Some(c) = client.as_mut() else { continue };
        if !dirty {
            continue;
        }
        let result = match &latest {
            Some(status) => {
                let mut activity = Activity::new()
                    .details(status.details.as_str())
                    .state(status.state.as_str())
                    .timestamps(Timestamps::new().start(started))
                    .assets(Assets::new().large_image("dct_logo").large_text("Datacenter Tycoon"));
                if let Some((n, max)) = status.party {
                    activity = activity.party(Party::new().size([n, max]));
                }
                c.set_activity(activity)
            }
            None => c.clear_activity(),
        };
        match result {
            Ok(()) => dirty = false,
            Err(_) => {
                // Verbindung verloren: beim nächsten Durchlauf neu aufbauen.
                let _ = c.close();
                client = None;
            }
        }
    }
    if let Some(mut c) = client {
        let _ = c.clear_activity();
        let _ = c.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_texts_follow_the_game_state() {
        let menu = describe(AppState::MainMenu, false, None, false, None);
        assert_eq!(menu.details, "Im Hauptmenü");
        let lobby = describe(AppState::MainMenu, true, None, false, Some((2, 4, true)));
        assert!(lobby.state.contains("Koop-Lobby") && lobby.state.contains("2/4"));
        assert_eq!(lobby.party, Some((2, 4)));
        let game = describe(AppState::TycoonMode, false, Some((50.0, 12.34)), false, None);
        assert_eq!(game.details, "Tycoon-Modus");
        assert_eq!(game.state, "Tag 3 · 12.3 TFLOPS");
        let race = describe(AppState::TycoonMode, false, Some((0.0, 0.0)), true, Some((3, 4, false)));
        assert_eq!(race.details, "Rechenzentrum-Rennen");
        assert_eq!(describe(AppState::FreeBuildMode, false, None, false, None).details, "Free-Build-Modus");
    }
}
