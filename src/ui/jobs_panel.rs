//! Auftragsbrett (nur Tycoon, Taste J): laufende KI-Jobs mit Fortschritt, neue Angebote,
//! Umsatz/Freischaltstufe und eine Checkliste, was zum Rechnen noch fehlt.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::hud::Toasts;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::core::business::apply_job_event;
use crate::core::catalog::format_tflops;
use crate::core::economy::{format_money, next_tier_threshold};
use crate::core::jobs::{Job, MAX_ACTIVE_JOBS};
use crate::core::power::{Notice, PowerGrid};
use crate::core::session::ActiveSession;
use crate::core::thermal::Telemetry;

pub struct JobsPanelPlugin;

impl Plugin for JobsPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::TycoonMode), spawn_panel)
            .add_systems(
                Update,
                (toggle_panel, rebuild_panel).run_if(in_state(AppState::TycoonMode)),
            )
            .add_observer(on_job_action);
    }
}

#[derive(Component)]
struct JobsPanel;

#[derive(Component)]
struct JobsContent;

#[derive(Component, Clone, Copy)]
enum JobAction {
    Accept(u32),
    Cancel(u32),
}

#[derive(Component)]
struct RefreshTimer(f32);

fn spawn_panel(mut commands: Commands) {
    commands
        .spawn((
            Name::new("Auftragsbrett"),
            DespawnOnExit(AppState::TycoonMode),
            JobsPanel,
            BlocksWorld,
            RefreshTimer(0.0),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(62),
                width: px(390),
                max_height: percent(70),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                row_gap: px(6),
                overflow: Overflow::clip_y(),
                border: UiRect::right(px(1)),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|panel| {
            panel.spawn(label("AUFTRÄGE", 20.0, theme::ACCENT));
            panel.spawn((
                JobsContent,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                },
            ));
        });
}

fn toggle_panel(keys: Res<ButtonInput<KeyCode>>, binds: Res<crate::controls::Keybinds>, mut panel: Single<&mut Visibility, With<JobsPanel>>) {
    if binds.just_pressed(&keys, crate::controls::Bind::Jobs) {
        **panel = match **panel {
            Visibility::Hidden => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
    }
}

fn small_button(parent: &mut ChildSpawnerCommands, action: JobAction, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: color,
            hovered: color.lighter(0.08),
        }),
        action,
        Node {
            padding: UiRect::axes(px(10), px(4)),
            border_radius: BorderRadius::all(px(4)),
            align_self: AlignSelf::FlexEnd,
            ..default()
        },
        children![label(text, 13.0, theme::TEXT)],
    ));
}

fn progress_bar(parent: &mut ChildSpawnerCommands, fraction: f32, color: Color) {
    parent
        .spawn((
            Node {
                width: percent(100),
                height: px(6),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.12, 0.14, 0.18)),
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: percent(fraction.clamp(0.0, 1.0) * 100.0),
                    height: percent(100),
                    border_radius: BorderRadius::all(px(3)),
                    ..default()
                },
                BackgroundColor(color),
            ));
        });
}

fn job_card(parent: &mut ChildSpawnerCommands, job: &Job, active: bool) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(8)),
                row_gap: px(3),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BackgroundColor(theme::BUTTON),
        ))
        .with_children(|card| {
            card.spawn(label(job.title, 14.0, theme::TEXT));
            card.spawn(label(
                format!(
                    "{} | {} TFLOPS × {:.0} s | Frist {:.0} s | {}",
                    job.client,
                    format_tflops(job.tflops),
                    job.duration_s,
                    job.deadline_s,
                    format_money(job.reward)
                ),
                12.0,
                theme::TEXT_DIM,
            ));
            if active {
                let speed = job.assigned_tflops / job.tflops;
                let color = if speed >= 0.99 {
                    theme::MONEY
                } else if speed > 0.0 {
                    theme::WARN
                } else {
                    Color::srgb(1.0, 0.3, 0.25)
                };
                progress_bar(card, job.progress(), color);
                card.spawn(label(
                    format!(
                        "{:.0} % | bekommt {} TFLOPS ({:.0} %) | noch {:.0} s Frist",
                        job.progress() * 100.0,
                        format_tflops(job.assigned_tflops),
                        speed * 100.0,
                        job.time_left()
                    ),
                    12.0,
                    color,
                ));
                small_button(card, JobAction::Cancel(job.id), "Abbrechen (Strafe)", theme::BUTTON_HOVER);
            } else {
                small_button(card, JobAction::Accept(job.id), "Annehmen", Color::srgb(0.08, 0.32, 0.45));
            }
        });
}

fn rebuild_panel(
    time: Res<Time>,
    mut commands: Commands,
    session: ActiveSession,
    grid: Res<PowerGrid>,
    telemetry: Res<Telemetry>,
    mut panel: Single<(&mut RefreshTimer, &Visibility), With<JobsPanel>>,
    content: Single<Entity, With<JobsContent>>,
) {
    let (timer, visibility) = &mut *panel;
    timer.0 -= time.delta_secs();
    if timer.0 > 0.0 || **visibility == Visibility::Hidden {
        return;
    }
    timer.0 = 0.25;
    let Some(data) = session.get() else { return };

    // Checkliste: was fehlt, damit Aufträge laufen?
    let mut hints: Vec<String> = Vec::new();
    if grid.psu_capacity_w == 0.0 {
        hints.push("Netzteil in ein Server-Gehäuse einbauen (Arbeitstisch!).".into());
    }
    if grid.uncabled_devices > 0 {
        hints.push(format!(
            "{} Gerät(e) ohne Kabel – im Kabelmodus vom Netzteil ziehen.",
            grid.uncabled_devices
        ));
    }
    if grid.overloaded_psus > 0 {
        hints.push("Netzteil überlastet – stärkeres Netzteil kaufen oder Last verteilen.".into());
    }
    if grid.outage {
        hints.push("Stromausfall – eine USV im Rack hält die Server am Laufen.".into());
    }
    if grid.hosts.is_empty() {
        hints.push("Ein Server-Gehäuse braucht Mainboard, CPU und RAM (Host für die GPUs).".into());
    }
    if !grid.network_ok {
        hints.push("Einen Switch in ein Rack einbauen (Internet für die Daten).".into());
    }
    if telemetry.peak_tflops <= 0.0 && grid.hosts.is_empty() && grid.overloaded_psus == 0 {
        hints.push("GPUs rechnen nur in einem laufenden Gehäuse (Mainboard + CPU + RAM).".into());
    }

    let tier_line = match next_tier_threshold(data.total_earned) {
        Some((tier, threshold)) => format!(
            "Stufe {} | Umsatz {} | Stufe {tier} ab {}",
            data.max_tier.min(4),
            format_money(data.total_earned),
            format_money(threshold)
        ),
        None => format!(
            "Alle Stufen frei | Umsatz {}",
            format_money(data.total_earned)
        ),
    };

    commands.entity(*content).despawn_children();
    commands.entity(*content).with_children(|list| {
        list.spawn(label(
            format!(
                "Erledigt {} | Gescheitert {} | Stromkosten gesamt {}",
                data.jobs.completed,
                data.jobs.failed,
                format_money(data.total_power_cost)
            ),
            12.0,
            theme::TEXT_DIM,
        ));
        list.spawn(label(tier_line, 12.0, theme::TEXT_DIM));

        if !hints.is_empty() {
            list.spawn(label("Checkliste", 15.0, theme::WARN));
            for hint in &hints {
                list.spawn(label(format!("• {hint}"), 12.0, theme::WARN));
            }
        }

        list.spawn(label(
            format!("Laufend ({}/{MAX_ACTIVE_JOBS})", data.jobs.active.len()),
            15.0,
            theme::ACCENT,
        ));
        if data.jobs.active.is_empty() {
            list.spawn(label("Keine – nimm unten einen Auftrag an.", 12.0, theme::TEXT_DIM));
        }
        for job in &data.jobs.active {
            job_card(list, job, true);
        }
        list.spawn(label(
            format!("Angebote (verfügbar: {} TFLOPS)", format_tflops(telemetry.peak_tflops)),
            15.0,
            theme::ACCENT,
        ));
        for job in &data.jobs.offers {
            job_card(list, job, false);
        }
    });
}

fn on_job_action(
    activate: On<Activate>,
    actions: Query<&JobAction>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
    mut notices: MessageWriter<Notice>,
    mut panel: Query<&mut RefreshTimer, With<JobsPanel>>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    let Some(data) = session.get_mut() else { return };
    match *action {
        JobAction::Accept(id) => match data.jobs.accept(id) {
            Ok(job) => toasts.push(format!("Angenommen: {} für {}", job.title, job.client)),
            Err(e) => toasts.push(e),
        },
        JobAction::Cancel(id) => {
            if let Some(event) = data.jobs.cancel(id) {
                apply_job_event(data, event, &mut notices);
            }
        }
    }
    // Sofort neu zeichnen.
    for mut timer in &mut panel {
        timer.0 = 0.0;
    }
}
