//! Zuschauermodus: Spielstand eines anderen Spielers nur ansehen.
//!
//! Aus dem Mehrspieler-Fenster („Spieler & Server“ → „Anschauen“) holt das Spiel den vom Spieler
//! freigegebenen Schnappschuss seines zuletzt gespielten Spielstands und zeigt ihn im passenden
//! Modus an. Dabei gilt:
//!
//! * Die eigenen Spielstände werden beiseitegelegt und beim Zurückkehren ins Hauptmenü
//!   unverändert wiederhergestellt.
//! * Nichts wird gespeichert, ins Profil gezählt oder hochgeladen
//!   ([`crate::persistence::SPECTATING`]).
//! * Der Spielstand ist schreibgeschützt: [`crate::core::session::ActiveSession::get_mut`] liefert
//!   im Zuschauermodus nie etwas, und die Bau-Aktionen sind abgeschaltet. Umsehen (Kamera) geht.

use std::io::Read;
use std::sync::atomic::Ordering;

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::theme::{self, label};
use super::ButtonColors;
use crate::AppState;
use crate::core::savefile;
use crate::core::session::{FreeBuildSave, SessionData, TycoonSave};
use crate::net::NetState;
use crate::persistence::SPECTATING;

pub struct SpectatePlugin;

impl Plugin for SpectatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spectate>()
            .add_systems(Update, (start_from_fetch.run_if(in_state(AppState::MainMenu)), sync_banner, leave_with_escape))
            .add_systems(OnEnter(AppState::MainMenu), restore)
            .add_observer(on_leave);
    }
}

/// Die beiseitegelegten eigenen Spielstände und wessen Spielstand gerade gezeigt wird.
#[derive(Resource, Default)]
pub struct Spectate {
    name: Option<String>,
    stash: Option<(Option<SessionData>, Option<SessionData>)>,
}

#[derive(Component)]
struct Banner;

#[derive(Component)]
struct LeaveButton;

/// Entpackt und liest einen Schnappschuss (gzip-JSON im Spielstandformat).
pub fn decode(gz: &[u8]) -> Result<SessionData, String> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(gz)
        .take(datacenter_proto::MAX_SAVE_RAW_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Der Spielstand ist beschädigt.".to_string())?;
    if text.len() > datacenter_proto::MAX_SAVE_RAW_BYTES {
        return Err("Der Spielstand ist zu groß.".to_string());
    }
    savefile::from_json(&text).map(|(loaded, _)| loaded.data)
}

/// Ist ein Spielstand der Free-Build-Sandbox (unbegrenzt Geld in der Halle) statt Tycoon?
fn is_free_build(data: &SessionData) -> bool {
    data.wallet.is_unlimited()
}

#[allow(clippy::too_many_arguments)]
fn start_from_fetch(
    mut net: ResMut<NetState>,
    mut spectate: ResMut<Spectate>,
    mut tycoon: ResMut<TycoonSave>,
    mut free: ResMut<FreeBuildSave>,
    mut next: ResMut<NextState<AppState>>,
    mut mp: ResMut<crate::multiplayer::Multiplayer>,
    mut settings: ResMut<super::settings_menu::SettingsMenu>,
) {
    let Some((name, gz)) = net.fetched_save.take() else {
        return;
    };
    if SPECTATING.load(Ordering::Relaxed) || crate::persistence::in_multiplayer_session() {
        return;
    }
    let data = match decode(&gz) {
        Ok(data) => data,
        Err(message) => {
            net.view_message = message;
            return;
        }
    };
    let state = if is_free_build(&data) { AppState::FreeBuildMode } else { AppState::TycoonMode };
    spectate.stash = Some((tycoon.0.take(), free.0.take()));
    spectate.name = Some(name);
    SPECTATING.store(true, Ordering::Relaxed);
    match state {
        AppState::FreeBuildMode => free.0 = Some(data),
        _ => tycoon.0 = Some(data),
    }
    mp.open = false;
    settings.open = false;
    next.set(state);
}

/// Zurück im Hauptmenü: eigene Spielstände wiederherstellen, Schreibschutz aufheben.
fn restore(mut spectate: ResMut<Spectate>, mut tycoon: ResMut<TycoonSave>, mut free: ResMut<FreeBuildSave>) {
    if let Some((own_tycoon, own_free)) = spectate.stash.take() {
        tycoon.0 = own_tycoon;
        free.0 = own_free;
    }
    spectate.name = None;
    SPECTATING.store(false, Ordering::Relaxed);
}

fn leave_with_escape(keys: Res<ButtonInput<KeyCode>>, state: Res<State<AppState>>, mut next: ResMut<NextState<AppState>>) {
    if crate::persistence::spectating() && state.get().is_in_game() && keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::MainMenu);
    }
}

fn sync_banner(
    mut commands: Commands,
    spectate: Res<Spectate>,
    state: Res<State<AppState>>,
    banners: Query<Entity, With<Banner>>,
) {
    let wanted = crate::persistence::spectating() && state.get().is_in_game();
    if !wanted {
        for banner in &banners {
            commands.entity(banner).despawn();
        }
        return;
    }
    if !banners.is_empty() {
        return;
    }
    let name = spectate.name.clone().unwrap_or_default();
    commands
        .spawn((
            Name::new("Zuschauer-Anzeige"),
            Banner,
            super::BlocksWorld,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(52),
                margin: UiRect::left(px(-330)),
                width: px(660),
                padding: UiRect::axes(px(16), px(10)),
                column_gap: px(14),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|bar| {
            bar.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|col| {
                col.spawn(label(format!("ZUSCHAUER · Spielstand von {name}"), 16.0, theme::ACCENT));
                col.spawn(label(
                    "Nur ansehen: Umsehen geht, verändern und speichern nicht. Esc = zurück.",
                    12.0,
                    theme::TEXT_DIM,
                ));
            });
            bar.spawn((
                theme::button_base(ButtonColors { normal: theme::BUTTON, hovered: theme::BUTTON_HOVER }),
                LeaveButton,
                Node { padding: UiRect::axes(px(14), px(7)), border_radius: BorderRadius::all(px(5)), ..default() },
                children![label("Beenden", 14.0, theme::TEXT)],
            ));
        });
}

fn on_leave(activate: On<Activate>, buttons: Query<(), With<LeaveButton>>, mut next: ResMut<NextState<AppState>>) {
    if buttons.contains(activate.entity) {
        next.set(AppState::MainMenu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrip_detects_the_mode() {
        let tycoon = SessionData::new_tycoon();
        let back = decode(&crate::net::snapshot_gz(&tycoon)).expect("Tycoon lesbar");
        assert!(!is_free_build(&back));
        assert_eq!(back.spots.len(), tycoon.spots.len());

        let mut hall = SessionData::new_tycoon();
        hall.move_to(crate::core::session::Environment::Hall);
        let back = decode(&crate::net::snapshot_gz(&hall)).expect("Tycoon in der Halle lesbar");
        assert!(!is_free_build(&back), "Tycoon in der Halle bleibt Tycoon");

        let free = SessionData::new_free_build();
        assert!(is_free_build(&decode(&crate::net::snapshot_gz(&free)).expect("Free-Build lesbar")));
    }

    #[test]
    fn broken_snapshots_are_rejected() {
        assert!(decode(b"kein gzip").is_err());
        assert!(decode(&[]).is_err());
    }
}
