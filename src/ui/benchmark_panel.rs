//! Benchmark-Fenster (Taste N): startet den Volllasttest, zeigt Fortschritt, Punktzahlen und
//! die Bestmarke des Profils.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::hud::Toasts;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::InGame;
use crate::core::benchmark::{BenchResult, Benchmark, DURATION_S};
use crate::core::economy::format_money;
use crate::core::power::PowerGrid;
use crate::core::session::ActiveSession;
use crate::persistence::ActiveProfile;

pub struct BenchmarkPanelPlugin;

impl Plugin for BenchmarkPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BenchmarkOpen>()
            .add_systems(
                Update,
                (toggle, record_best, sync_panel).chain().run_if(in_state(InGame)),
            )
            .add_systems(OnExit(InGame), |mut open: ResMut<BenchmarkOpen>| open.0 = false)
            .add_observer(on_action);
    }
}

/// Ist das Benchmark-Fenster offen?
#[derive(Resource, Default)]
pub struct BenchmarkOpen(pub bool);

#[derive(Component)]
struct BenchWindow;

#[derive(Component, Clone, Copy)]
enum BenchAction {
    Start,
    Cancel,
    Close,
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut open: ResMut<BenchmarkOpen>,
    market: Res<super::marketplace::MarketOpen>,
    settings: Res<super::settings_menu::SettingsMenu>,
    session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    if market.0 || settings.open {
        return;
    }
    if binds.just_pressed(&keys, crate::controls::Bind::Benchmark) || (open.0 && keys.just_pressed(KeyCode::Escape)) {
        if !open.0 && let Some(message) = session.locked(crate::core::progress::Feature::Benchmark) {
            toasts.push(message);
            return;
        }
        open.0 = !open.0;
    }
}

/// Übernimmt eine neue Bestmarke ins Profil.
fn record_best(mut bench: ResMut<Benchmark>, mut profile: ResMut<ActiveProfile>, mut toasts: ResMut<Toasts>) {
    if !bench.finished {
        return;
    }
    bench.finished = false;
    let Some(total) = bench.last.as_ref().map(|r| r.total) else {
        return;
    };
    if total > profile.0.stats.best_benchmark {
        profile.0.stats.best_benchmark = total;
        bench.record = true;
        toasts.push(format!("Benchmark: neue Bestmarke mit {total} Punkten!"));
    } else {
        toasts.push(format!("Benchmark abgeschlossen: {total} Punkte."));
    }
}

fn button(parent: &mut ChildSpawnerCommands, action: BenchAction, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: color,
            hovered: color.lighter(0.08),
        }),
        action,
        Node {
            padding: UiRect::axes(px(18), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 16.0, theme::TEXT)],
    ));
}

fn row(parent: &mut ChildSpawnerCommands, name: &str, value: String, color: Color) {
    parent
        .spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            width: percent(100),
            ..default()
        })
        .with_children(|r| {
            r.spawn(label(name, 15.0, theme::TEXT_DIM));
            r.spawn(label(value, 15.0, color));
        });
}

fn result_rows(parent: &mut ChildSpawnerCommands, r: &BenchResult, best: u32, record: bool) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            margin: UiRect::vertical(px(6)),
            ..default()
        })
        .with_children(|c| {
            c.spawn(label(format!("{}", r.total), 46.0, theme::ACCENT));
            c.spawn(label(
                if record {
                    "Neue Bestmarke!".to_string()
                } else {
                    format!("Bestmarke: {best}")
                },
                14.0,
                if record { theme::MONEY } else { theme::TEXT_DIM },
            ));
        });
    row(parent, "CPU-Punkte (Kerne & Threads)", r.cpu_score.to_string(), theme::TEXT);
    row(parent, "GPU-Punkte (Rechenleistung)", r.gpu_score.to_string(), theme::TEXT);
    row(parent, "RAM-Punkte", r.ram_score.to_string(), theme::TEXT);
    row(parent, "Speicher-Punkte", r.storage_score.to_string(), theme::TEXT);
    row(
        parent,
        "Rechenleistung Ø / Spitze",
        format!("{:.1} / {:.1} TFLOPS", r.avg_tflops, r.peak_tflops),
        theme::TEXT,
    );
    row(parent, "Stromverbrauch Ø", format!("{:.0} W", r.avg_power_w), theme::TEXT);
    row(parent, "Höchste Temperatur", format!("{:.0} °C", r.max_temp_c), theme::TEXT);
    row(parent, "Effizienz", format!("{:.1} GFLOPS/W", r.efficiency), theme::TEXT);
    if r.throttled {
        parent.spawn(label(
            "Leistung unter Spitze: Hitze, Stromausfall oder Defekte bremsen das System.",
            13.0,
            theme::WARN,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_panel(
    mut commands: Commands,
    open: Res<BenchmarkOpen>,
    bench: Res<Benchmark>,
    profile: Res<ActiveProfile>,
    grid: Res<PowerGrid>,
    session: ActiveSession,
    window: Option<Single<Entity, (With<BenchWindow>, Without<super::anim::Closing>)>>,
    mut last_draw: Local<f32>,
    time: Res<Time>,
) {
    if !open.0 {
        if let Some(window) = window {
            super::anim::close(&mut commands, *window, false, super::anim::enabled(&profile));
        }
        return;
    }
    // Während des Laufs höchstens alle 0,15 s neu aufbauen.
    *last_draw += time.delta_secs();
    if window.is_some() && !open.is_changed() && !bench.is_changed() {
        return;
    }
    if window.is_some() && bench.is_running() && *last_draw < 0.15 && !open.is_changed() {
        return;
    }
    *last_draw = 0.0;
    if let Some(window) = window {
        commands.entity(*window).despawn();
    }
    let best = profile.0.stats.best_benchmark;
    commands
        .spawn((
            Name::new("Benchmark-Fenster"),
            BenchWindow,
            super::anim::AnimOpen { key: "benchmark", overlay: false },
            BlocksWorld,
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(90),
                margin: UiRect::left(px(-250)),
                width: px(500),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(6),
                ..default()
            },
            GlobalZIndex(20),
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(label("BENCHMARK", 22.0, theme::ACCENT));
            if bench.is_running() {
                w.spawn(label(
                    format!(
                        "Volllast läuft … {:.0} s von {:.0} s",
                        bench.progress() * DURATION_S,
                        DURATION_S
                    ),
                    15.0,
                    theme::TEXT,
                ));
                w.spawn((
                    Node {
                        width: percent(100),
                        height: px(10),
                        border_radius: BorderRadius::all(px(5)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.12, 0.14, 0.18)),
                ))
                .with_children(|bar| {
                    bar.spawn((
                        Node {
                            width: percent(bench.progress() * 100.0),
                            height: percent(100),
                            border_radius: BorderRadius::all(px(5)),
                            ..default()
                        },
                        BackgroundColor(theme::ACCENT),
                    ));
                });
                w.spawn(label(
                    format!(
                        "Aktuell: {:.0} W aus der Steckdose",
                        grid.wall_w
                    ),
                    13.0,
                    theme::TEXT_DIM,
                ));
            } else if let Some(result) = &bench.last {
                result_rows(w, result, best, bench.record);
            } else {
                w.spawn(label(
                    "Setzt alle Rechenwerke 20 Sekunden unter Volllast und misst Rechenleistung, \
                     Stromverbrauch und Temperatur. Je besser und kühler die Hardware, desto \
                     mehr Punkte.",
                    14.0,
                    theme::TEXT_DIM,
                ));
                if best > 0 {
                    w.spawn(label(format!("Bestmarke: {best} Punkte"), 14.0, theme::ACCENT));
                }
            }
            if session.get().is_some_and(|d| !d.wallet.is_unlimited()) && !bench.is_running() && grid.wall_w > 1.0 {
                w.spawn(label(
                    format!(
                        "Kosten: Volllast verbraucht Strom (aktuell {} pro Spielstunde, bei Volllast mehr).",
                        format_money(f64::from(grid.wall_w) / 1000.0 * crate::core::economy::PRICE_PER_KWH)
                    ),
                    12.0,
                    theme::TEXT_DIM,
                ));
            }
            w.spawn(Node {
                column_gap: px(8),
                margin: UiRect::top(px(8)),
                ..default()
            })
            .with_children(|buttons| {
                if bench.is_running() {
                    button(buttons, BenchAction::Cancel, "Abbrechen", Color::srgb(0.30, 0.12, 0.10));
                } else {
                    let text = if bench.last.is_some() { "Erneut messen" } else { "Benchmark starten" };
                    button(buttons, BenchAction::Start, text, Color::srgb(0.10, 0.30, 0.20));
                }
                button(buttons, BenchAction::Close, "Schließen", theme::BUTTON);
            });
        });
}

fn on_action(
    activate: On<Activate>,
    actions: Query<&BenchAction>,
    mut bench: ResMut<Benchmark>,
    mut open: ResMut<BenchmarkOpen>,
    mut toasts: ResMut<Toasts>,
    grid: Res<PowerGrid>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match action {
        BenchAction::Start => {
            if grid.outage {
                toasts.push("Ohne Strom kein Benchmark.");
            } else {
                bench.start();
            }
        }
        BenchAction::Cancel => bench.cancel(),
        BenchAction::Close => open.0 = false,
    }
}
