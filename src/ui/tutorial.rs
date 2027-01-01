//! Tutorial (Tycoon-Modus): führt vom ersten Griff zum Gehäuse bis zum ersten erledigten
//! Auftrag. Die Schritte schalten sich automatisch weiter, sobald das Spiel die Handlung
//! erkennt. Startet beim ersten Spielstart, F1 startet es jederzeit neu, „Überspringen“ beendet es.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::building::placement::Held;
use crate::core::catalog::{BOARD_FIRST, Category, CPU_FIRST, DIMM_FIRST, GPU_FIRST, PSU_FIRST};
use crate::core::power::PowerGrid;
use crate::core::session::{ActiveSession, SessionData};
use crate::persistence::ActiveProfile;

pub struct TutorialPlugin;

impl Plugin for TutorialPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tutorial>()
            .add_systems(OnEnter(AppState::TycoonMode), auto_start)
            .add_systems(
                Update,
                (restart_with_key, track_input, advance, sync_panel)
                    .chain()
                    .run_if(in_state(AppState::TycoonMode)),
            )
            .add_observer(on_action);
    }
}

/// Fortschritt im Tutorial.
#[derive(Resource, Default, Debug)]
pub struct Tutorial {
    pub active: bool,
    pub step: usize,
    /// Schritt 1: Kamera wurde gedreht und bewegt.
    looked: bool,
    moved: bool,
}

/// Anzahl der Schritte (siehe [`STEPS`]).
const STEP_COUNT: usize = STEPS.len();

/// (Titel, Anleitung) je Schritt.
const STEPS: [(&str, &str); 11] = [
    (
        "Willkommen im Keller!",
        "Hier baust du dein erstes Rechenzentrum auf. Das Tutorial begleitet dich bis zum ersten \
         bezahlten Auftrag. Es geht automatisch weiter, sobald du den jeweiligen Schritt erledigt \
         hast.",
    ),
    (
        "Umsehen und bewegen",
        "Halte die rechte Maustaste und bewege die Maus, um dich umzusehen. Mit {forward}, {left}, {back}, {right} läufst \
         du, mit {up} und {down} gehst du hoch und runter, mit dem Mausrad zoomst du.",
    ),
    (
        "Teil in die Hand nehmen",
        "Öffne mit {catalog} dein Inventar. Klicke beim „Gebrauchten 3U-Servergehäuse“ auf „In die \
         Hand“ – das Fenster schließt sich und das Teil hängt an deiner Maus. Mit Esc legst du es \
         zurück.",
    ),
    (
        "Gehäuse auf den Arbeitstisch",
        "Setze das Gehäuse auf den Arbeitstisch rechts neben dem Rack (Linksklick auf den \
         leuchtenden Platz). Dort bestückst du Server, bevor sie ins Rack kommen.",
    ),
    (
        "Mainboard, CPU und RAM",
        "Nimm das Mainboard aus dem Inventar und setze es ins Gehäuse. Danach die CPU in den \
         Sockel und mindestens einen RAM-Riegel in einen RAM-Slot. Passen Teile nicht, sagt dir \
         eine Meldung warum (Sockel, Speichertyp, Anzahl der Slots).",
    ),
    (
        "Netzteil und Grafikkarte",
        "Baue das Netzteil in den Netzteil-Schacht hinten und die GPU auf die obere Ebene. Die \
         GPU rechnet später deine KI-Aufträge.",
    ),
    (
        "Server ins Rack",
        "Halte Shift und ziehe das fertige Gehäuse vom Tisch in einen Einschub des Racks \
         (Shift + Linksklick auf den Server, tragen, im Rack absetzen).",
    ),
    (
        "Netzwerk herstellen",
        "Ohne Internet gibt es keine Daten. Nimm den Switch aus dem Inventar und setze ihn in \
         einen freien Einschub des Racks.",
    ),
    (
        "Strom verkabeln",
        "Drücke {cable} für den Kabelmodus: Klicke das Netzteil und dann jedes Gerät, das Strom \
         braucht (Server, Switch, Lüfter). Kabel dürfen höchstens 3 Meter lang sein.",
    ),
    (
        "Ersten Auftrag annehmen",
        "Öffne mit {jobs} das Auftragsbrett und nimm einen Auftrag an („Annehmen“). Wähle einen, den \
         deine Rechenleistung schafft, und beobachte oben im Balken Strom und Temperatur.",
    ),
    (
        "Geschafft – jetzt wachsen!",
        "Der erste Auftrag läuft: Nach der Frist gibt es Geld. Damit kaufst du im Shop bessere \
         Hardware und steigst im Level auf – neue Funktionen werden mit dem Level frei: {benchmark} Benchmark (Level 2), {market} Kleinanzeigen (Level 3), {upgrades} Upgrades (Level 4), {hosting} Vermietung (Level 5), VM (Level 8). Weitere Helfer: \
         {clean_tool} Reinigungswerkzeug, {tray} Server herausziehen, {graphics} Grafik, \
         {tutorial} Tutorial neu starten. Tasten änderst du in den Einstellungen unter Steuerung.",
    ),
];

/// Was das Spiel gerade über den Spieler weiß (für die Schritt-Erkennung).
pub struct Progress<'a> {
    pub data: &'a SessionData,
    pub grid: &'a PowerGrid,
    pub holding: bool,
    pub looked: bool,
    pub moved: bool,
}

/// Ist die Aufgabe von `step` erfüllt?
pub fn step_done(step: usize, p: &Progress) -> bool {
    let table = p.data.tables.first().and_then(|t| t.as_ref());
    let has = |first: usize, count: usize| {
        table.is_some_and(|t| t.slots.iter().skip(first).take(count).any(Option::is_some))
    };
    // Im Starterspielstand steckt schon ein (unfertiger) Server im Rack – gezählt werden
    // deshalb mindestens zwei Gehäuse.
    let racked = p
        .data
        .racks
        .iter()
        .flatten()
        .flat_map(|r| r.bays.iter().flatten())
        .filter(|i| i.item.kind.category() == Category::Chassis)
        .count();
    let in_rack = usize::from(racked >= 2);
    match step {
        0 => false, // nur per Knopf
        1 => p.looked && p.moved,
        2 => p.holding || table.is_some() || in_rack > 0,
        3 => table.is_some() || in_rack > 0,
        4 => in_rack > 0 || (has(BOARD_FIRST, 1) && has(CPU_FIRST, 2) && has(DIMM_FIRST, 8)),
        5 => in_rack > 0 || (has(PSU_FIRST, 2) && has(GPU_FIRST, 3)),
        6 => in_rack > 0,
        7 => p.grid.network_ok,
        8 => !p.data.cables.is_empty() && p.grid.uncabled_devices == 0,
        9 => !p.data.jobs.active.is_empty() || p.data.jobs.completed > 0,
        10 => false, // Abschluss per Knopf
        _ => true,
    }
}

fn auto_start(mut tutorial: ResMut<Tutorial>, profile: Res<ActiveProfile>, session: ActiveSession) {
    let fresh = session
        .get()
        .is_some_and(|d| d.total_earned == 0.0 && d.jobs.completed == 0 && d.cables.is_empty());
    *tutorial = Tutorial {
        active: !profile.0.settings.tutorial_done
            && fresh
            && !crate::persistence::in_multiplayer_session(),
        ..default()
    };
}

fn restart_with_key(keys: Res<ButtonInput<KeyCode>>, binds: Res<crate::controls::Keybinds>, mut tutorial: ResMut<Tutorial>) {
    if binds.just_pressed(&keys, crate::controls::Bind::Tutorial) {
        *tutorial = Tutorial {
            active: true,
            ..default()
        };
    }
}

fn track_input(keys: Res<ButtonInput<KeyCode>>, binds: Res<crate::controls::Keybinds>, mouse: Res<ButtonInput<MouseButton>>, mut tutorial: ResMut<Tutorial>) {
    if !tutorial.active || tutorial.step != 1 {
        return;
    }
    if mouse.pressed(MouseButton::Right) {
        tutorial.looked = true;
    }
    if [crate::controls::Bind::Forward, crate::controls::Bind::Back, crate::controls::Bind::Left, crate::controls::Bind::Right].into_iter().any(|b| binds.pressed(&keys, b)) {
        tutorial.moved = true;
    }
}

/// Schaltet weiter, solange der aktuelle Schritt erfüllt ist (mehrere Schritte können in einem
/// Rutsch fertig sein, z. B. wenn der Spieler schon weiter ist).
fn advance(
    mut tutorial: ResMut<Tutorial>,
    session: ActiveSession,
    grid: Res<PowerGrid>,
    held: Res<Held>,
) {
    if !tutorial.active {
        return;
    }
    let Some(data) = session.get() else { return };
    let progress = Progress {
        data,
        grid: &grid,
        holding: held.0.is_some(),
        looked: tutorial.looked,
        moved: tutorial.moved,
    };
    let mut step = tutorial.step;
    while step < STEP_COUNT && step_done(step, &progress) {
        step += 1;
    }
    if step != tutorial.step {
        tutorial.step = step;
    }
}

#[derive(Component)]
struct TutorialPanel;

#[derive(Component, Clone, Copy)]
enum TutorialAction {
    Next,
    Skip,
}

/// Ersetzt `{forward}` usw. durch die aktuell belegten Tasten.
fn fill_keys(text: &str, binds: &crate::controls::Keybinds) -> String {
    use crate::controls::Bind;
    let mut out = text.to_string();
    for bind in Bind::ALL {
        out = out.replace(&format!("{{{}}}", bind.id()), &binds.label(bind));
    }
    out
}

fn sync_panel(
    mut commands: Commands,
    tutorial: Res<Tutorial>,
    panel: Option<Single<Entity, With<TutorialPanel>>>,
    binds: Res<crate::controls::Keybinds>,
) {
    if !tutorial.is_changed() && !binds.is_changed() && panel.is_some() == tutorial.active {
        return;
    }
    if let Some(panel) = panel {
        commands.entity(*panel).despawn();
    }
    if !tutorial.active || tutorial.step >= STEP_COUNT {
        return;
    }
    let step = tutorial.step;
    let (title, body) = STEPS[step];
    let body = fill_keys(body, &binds);
    let manual = matches!(step, 0 | STEP_COUNT_LAST);
    commands
        .spawn((
            Name::new("Tutorial"),
            TutorialPanel,
            BlocksWorld,
            DespawnOnExit(AppState::TycoonMode),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(70),
                margin: UiRect::left(px(-270)),
                width: px(540),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(14)),
                row_gap: px(6),
                ..default()
            },
            GlobalZIndex(4),
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(label(
                format!("TUTORIAL  ·  Schritt {} von {}", step + 1, STEP_COUNT),
                12.0,
                theme::TEXT_DIM,
            ));
            w.spawn(label(title, 20.0, theme::ACCENT));
            w.spawn((
                Node {
                    width: px(510),
                    ..default()
                },
                children![label(body, 14.0, theme::TEXT)],
            ));
            w.spawn((
                Node {
                    width: percent(100),
                    height: px(5),
                    border_radius: BorderRadius::all(px(3)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.12, 0.14, 0.18)),
            ))
            .with_children(|bar| {
                bar.spawn((
                    Node {
                        width: percent(step as f32 / (STEP_COUNT - 1) as f32 * 100.0),
                        height: percent(100),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(theme::ACCENT),
                ));
            });
            w.spawn(Node {
                column_gap: px(8),
                margin: UiRect::top(px(4)),
                ..default()
            })
            .with_children(|row| {
                if manual {
                    let text = if step == 0 { "Los geht’s" } else { "Fertig" };
                    button(row, TutorialAction::Next, text, Color::srgb(0.10, 0.30, 0.20));
                }
                if step != STEP_COUNT_LAST {
                    button(row, TutorialAction::Skip, "Überspringen", theme::BUTTON);
                }
            });
        });
}

/// Index des letzten Schritts.
const STEP_COUNT_LAST: usize = STEP_COUNT - 1;

fn button(parent: &mut ChildSpawnerCommands, action: TutorialAction, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: color,
            hovered: color.lighter(0.08),
        }),
        action,
        Node {
            padding: UiRect::axes(px(14), px(5)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 14.0, theme::TEXT)],
    ));
}

fn on_action(
    activate: On<Activate>,
    actions: Query<&TutorialAction>,
    mut tutorial: ResMut<Tutorial>,
    mut profile: ResMut<ActiveProfile>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match action {
        TutorialAction::Next => {
            if tutorial.step + 1 >= STEP_COUNT {
                tutorial.active = false;
                profile.0.settings.tutorial_done = true;
            } else {
                tutorial.step += 1;
            }
        }
        TutorialAction::Skip => {
            tutorial.active = false;
            profile.0.settings.tutorial_done = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::session::SessionData;

    #[test]
    fn fresh_game_needs_manual_start_and_steps_follow_progress() {
        let data = SessionData::new_tycoon();
        let grid = PowerGrid::default();
        let mut p = Progress {
            data: &data,
            grid: &grid,
            holding: false,
            looked: false,
            moved: false,
        };
        assert!(!step_done(0, &p));
        assert!(!step_done(1, &p));
        p.looked = true;
        p.moved = true;
        assert!(step_done(1, &p));
        assert!(!step_done(2, &p));
        p.holding = true;
        assert!(step_done(2, &p));
        assert!(!step_done(3, &p), "Gehäuse liegt noch nicht auf dem Tisch");
        assert!(!step_done(9, &p));
        assert_eq!(STEPS.len(), STEP_COUNT);
    }
}
