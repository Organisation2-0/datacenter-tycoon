//! HUD: Kopfzeile (Modus, Geld, Watt, TFLOPS, Temperatur, ISO), Info-Panel zum anvisierten
//! Teil, Fadenkreuz, Steuerungshinweise und Kurzmeldungen (Toasts).

use std::collections::VecDeque;

use bevy::prelude::*;

use super::BlocksWorld;
use super::skin::Panel;
use super::theme::{self, label};
use crate::building::camera::PlayerCamera;
use crate::building::placement::{Held, HeldOrigin, HoverTarget};
use crate::building::world::{Hardware, Socket, SocketKind};
use crate::core::catalog::{
    ItemKind, format_tflops, SERVER_CPU_SLOTS, SERVER_DIMM_SLOTS, SERVER_DRIVE_SLOTS, SlotType, Spec,
    server_slot_type,
};
use crate::core::economy::{format_clock, format_money};
use crate::core::power::{Notice, PowerGrid, PowerState, PsuRuntime};
use crate::core::session::{ActiveSession, ChassisLoc, Installed};
use crate::core::thermal::{GpuRuntime, Telemetry};
use crate::vm::{IsoSelection, MonitorHover, VmRuntime, VmSettings};
use crate::{AppState, InGame};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toasts>()
            .add_systems(OnEnter(AppState::TycoonMode), spawn_hud)
            .add_systems(OnEnter(AppState::FreeBuildMode), spawn_hud)
            .add_systems(
                Update,
                (update_top_bar, update_info_panel, update_crosshair).run_if(in_state(InGame)),
            )
            .add_systems(Update, (forward_notices, update_toasts).chain())
            .add_systems(Update, update_tool_panel.run_if(in_state(InGame)))
            .add_systems(Update, apply_hud_settings);
    }
}

/// Kurze Statusmeldungen, die einige Sekunden eingeblendet werden.
#[derive(Resource)]
pub struct Toasts {
    queue: VecDeque<(String, f32)>,
    /// Anzeigedauer in Sekunden (Einstellung im Profil).
    pub duration: f32,
}

impl Default for Toasts {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            duration: 4.0,
        }
    }
}

impl Toasts {
    pub fn push(&mut self, message: impl Into<String>) {
        let message = message.into();
        // Gleiche Meldung nicht stapeln, nur auffrischen.
        if let Some(existing) = self.queue.iter_mut().find(|(m, _)| *m == message) {
            existing.1 = self.duration;
            return;
        }
        self.queue.push_back((message, self.duration));
        while self.queue.len() > 4 {
            self.queue.pop_front();
        }
    }
}

#[derive(Component)]
struct TopBarText;
#[derive(Component)]
struct InfoText;
#[derive(Component)]
struct InfoPanel;
#[derive(Component)]
struct Crosshair;
#[derive(Component)]
struct ToastContainer;

/// Anzeige des Reinigungswerkzeugs (unten mittig).
#[derive(Component)]
struct ToolPanel;

#[derive(Component)]
struct ToolText;

fn spawn_hud(mut commands: Commands, state: Res<State<AppState>>) {
    let state = *state.get();
    let mode = match state {
        AppState::TycoonMode => "TYCOON",
        _ => "FREE-BUILD",
    };

    // Kopfzeile.
    commands.spawn((
        Name::new("HUD Kopfzeile"),
        DespawnOnExit(state),
        BlocksWorld,
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            right: px(0),
            padding: UiRect::axes(px(16), px(8)),
            column_gap: px(24),
            align_items: AlignItems::Center,
            ..default()
        },
        Panel::Dark,
        children![
            label(mode, 18.0, theme::ACCENT),
            (label("", 15.0, theme::TEXT), TopBarText),
        ],
    ));

    // Info-Panel unten links (anvisiertes / gehaltenes Teil).
    commands.spawn((
        Name::new("HUD Info"),
        DespawnOnExit(state),
        InfoPanel,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: px(16),
            bottom: px(44),
            padding: UiRect::all(px(12)),
            min_width: px(300),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        Panel::Dark,
        children![(label("", 15.0, theme::TEXT), InfoText)],
    ));

    // Fadenkreuz (nur im Maus-Look sichtbar).
    commands.spawn((
        Name::new("Fadenkreuz"),
        DespawnOnExit(state),
        Crosshair,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(6),
            height: px(6),
            margin: UiRect::new(px(-3), px(0), px(-3), px(0)),
            border_radius: BorderRadius::all(px(3)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
    ));

    // Reinigungswerkzeug (nur sichtbar, wenn aktiv).
    commands.spawn((
        Name::new("Werkzeug-Anzeige"),
        DespawnOnExit(state),
        ToolPanel,
        Visibility::Hidden,
        Panel::Dark,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(48),
            left: percent(50),
            margin: UiRect::left(px(-230)),
            width: px(460),
            padding: UiRect::axes(px(16), px(10)),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        },
        children![(label("", 15.0, theme::TEXT), ToolText)],
    ));

    // Toasts oben mittig.
    commands.spawn((
        Name::new("Toasts"),
        DespawnOnExit(state),
        Node {
            position_type: PositionType::Absolute,
            top: px(66),
            left: px(0),
            right: px(0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            ..default()
        },
        ToastContainer,
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_top_bar(
    session: ActiveSession,
    telemetry: Res<Telemetry>,
    grid: Res<PowerGrid>,
    iso: Res<IsoSelection>,
    vm: Res<VmRuntime>,
    vm_settings: Res<VmSettings>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    profile: Res<crate::persistence::ActiveProfile>,
    mut text: Single<&mut Text, With<TopBarText>>,
) {
    let Some(data) = session.get() else { return };
    // 1 Echtzeit-Sekunde = 1 Spielstunde → Kosten pro Echtzeit-Minute.
    let cost_per_minute = telemetry.cost_per_hour * 60.0;
    let level = crate::core::progress::level_for_earnings(data.total_earned);
    let money = if data.wallet.is_unlimited() {
        format!(
            "Budget: unbegrenzt   |   Strom: {}/min (nur Anzeige)",
            format_money(cost_per_minute)
        )
    } else {
        format!(
            "Level {} {} ({})   |   Konto: {}   |   Strom: -{}/min",
            level,
            crate::core::progress::level_title(level),
            match crate::core::progress::level_progress(data.total_earned).1 {
                Some(_) => format!("{:.0} %", crate::core::progress::level_progress(data.total_earned).0 * 100.0),
                None => "max".to_string(),
            },
            data.wallet.display(),
            format_money(cost_per_minute)
        )
    };
    let psu = if grid.psu_capacity_w > 0.0 {
        format!("{:.0} W / {:.0} W Netzteile", grid.dc_w, grid.psu_capacity_w)
    } else {
        "kein Netzteil".to_string()
    };
    let mut alerts = Vec::new();
    if grid.outage {
        alerts.push("STROMAUSFALL".to_string());
    }
    if grid.overloaded_psus > 0 {
        alerts.push(format!("{} NT überlastet", grid.overloaded_psus));
    }
    if telemetry.broken_gpus > 0 {
        alerts.push(format!("{} GPU defekt (rote LED blinkt am Gehäuse)", telemetry.broken_gpus));
    }
    if !grid.network_ok {
        alerts.push("kein Netzwerk".to_string());
    }
    let alerts = if alerts.is_empty() {
        String::new()
    } else {
        format!("   |   ! {}", alerts.join(", "))
    };
    let content = format!(
        "{money}   |   {}   |   {psu} (Steckdose {:.0} W){alerts}\n\
         {} / {} TFLOPS   |   {} {}   |   {} Kerne / {} GB RAM / {:.1} TB   |   \
         max. {:.0} °C (Raum {:.0} °C)   |   {}   |   {}   |   {}",
        format_clock(data.clock_hours),
        grid.wall_w.max(0.0),
        format_tflops(telemetry.tflops),
        format_tflops(telemetry.peak_tflops),
        telemetry.gpu_count,
        if telemetry.gpu_count == 1 { "GPU" } else { "GPUs" },
        telemetry.cores,
        telemetry.ram_gb,
        telemetry.storage_tb,
        telemetry.max_temp_c,
        telemetry.ambient_c,
        if data.stress_test { "Lasttest 100 %" } else { "Normalbetrieb" },
        vm.status_line(&iso, &vm_settings),
        if profile.0.settings.show_fps {
            super::graphics_menu::fps_text(&diagnostics)
        } else {
            String::new()
        },
    );
    if text.0 != content {
        text.0 = content;
    }
}

/// Übernimmt Meldungen der Simulation als Toasts.
fn forward_notices(mut notices: MessageReader<Notice>, mut toasts: ResMut<Toasts>) {
    for notice in notices.read() {
        toasts.push(notice.0.clone());
    }
}

fn describe_item(kind: ItemKind) -> String {
    format!("{}\n{}", kind.name(), kind.spec_line())
}

/// Belegung eines Servers, z. B. "CPUs 1/2 | RAM 2/8 (16 GB) | Laufwerke 1/4".
fn server_summary(installed: &Installed) -> String {
    let mut used = [0usize; 5];
    let mut ram_gb = 0;
    for (i, slot) in installed.slots.iter().enumerate() {
        let Some(part) = slot else { continue };
        let index = match server_slot_type(i) {
            SlotType::Board => continue,
            SlotType::Cpu => 0,
            SlotType::Dimm => 1,
            SlotType::Drive => 2,
            SlotType::Psu => 3,
            SlotType::Gpu => 4,
        };
        used[index] += 1;
        if let Spec::Ram(r) = part.kind.spec() {
            ram_gb += r.size_gb;
        }
    }
    let board = installed
        .slots
        .first()
        .copied()
        .flatten()
        .map_or("kein Mainboard".to_string(), |b| b.kind.name());
    let spec = installed.item.kind.chassis();
    format!(
        "{board}
CPUs {}/{} | RAM {}/{} ({} GB) | Laufwerke {}/{}
Netzteile {}/{} | GPUs {}/{}",
        used[0],
        SERVER_CPU_SLOTS,
        used[1],
        SERVER_DIMM_SLOTS,
        ram_gb,
        used[2],
        SERVER_DRIVE_SLOTS,
        used[3],
        spec.map_or(0, |c| c.psu_slots),
        used[4],
        spec.map_or(0, |c| c.gpu_slots)
    )
}

use crate::controls::Bind;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_info_panel(
    binds: Res<crate::controls::Keybinds>,
    session: ActiveSession,
    monitor: Res<MonitorHover>,
    vm: Res<VmRuntime>,
    vm_settings: Res<VmSettings>,
    iso: Res<IsoSelection>,
    held: Res<Held>,
    hover: Res<HoverTarget>,
    sockets: Query<&Socket>,
    hardware: Query<(
        &Hardware,
        Option<&GpuRuntime>,
        Option<&PowerState>,
        Option<&PsuRuntime>,
    )>,
    panel: Single<&mut Visibility, With<InfoPanel>>,
    mut text: Single<&mut Text, With<InfoText>>,
) {
    let mut visibility = panel.into_inner();

    let content = if let Some(h) = &held.0 {
        let origin = match h.origin {
            HeldOrigin::Inventory => "aus dem Inventar",
            HeldOrigin::Catalog => "aus dem Katalog",
            HeldOrigin::Moved { .. } => "wird umgesteckt",
        };
        let hint = match (hover.socket, hover.valid) {
            (Some(_), true) => "Loslassen/Klicken zum Einbauen".to_string(),
            (Some(_), false) => hover
                .reason
                .clone()
                .unwrap_or_else(|| "Platz belegt oder unpassend".into()),
            (None, _) => "Auf einen passenden Platz zeigen (Esc = abbrechen)".to_string(),
        };
        let parts = h.contents.iter().flatten().count();
        let contents = if parts > 0 {
            format!(" – mit {parts} Bauteilen")
        } else {
            String::new()
        };
        Some(format!(
            "IN DER HAND ({origin}{contents})\n{}\nZustand: {}\n> {hint}",
            describe_item(h.item.kind),
            h.item.condition.label()
        ))
    } else {
        let socket = hover.socket.and_then(|e| sockets.get(e).ok());
        socket
            .and_then(|socket| socket.occupant)
            .and_then(|occupant| hardware.get(occupant).ok())
            .map(|(hw, runtime, power, psu)| {
                let mut s = format!(
                    "{}\nZustand: {} (Staub {:.0} %, Verschleiß {:.0} %)",
                    describe_item(hw.item.kind),
                    hw.item.condition.label(),
                    hw.item.condition.dust * 100.0,
                    hw.item.condition.wear * 100.0
                );
                if let Some(power) = power {
                    s.push_str(&format!("\nStatus: {}", power.status.label()));
                }
                if let Some(psu) = psu {
                    s.push_str(&format!(
                        "\nLast {:.0} W / {:.0} W | Anschlüsse {}/{}{}",
                        psu.load_w,
                        psu.capacity_w,
                        psu.ports_used,
                        psu.ports,
                        if psu.tripped_s > 0.0 {
                            format!(" | ÜBERLASTSCHUTZ ({:.0} s)", psu.tripped_s)
                        } else {
                            String::new()
                        }
                    ));
                }
                if let Some(gpu) = runtime {
                    s.push_str(&format!(
                        "\nLast {:.0} % | {:.0} W | {:.1} °C | Lüfter {:.0} U/min",
                        gpu.load * 100.0,
                        gpu.power_w(),
                        gpu.temp_c,
                        gpu.fan_rpm
                    ));
                    if gpu.throttle_factor() < 1.0 {
                        s.push_str("\n!! Thermisches Throttling !!");
                    }
                }
                let loc = socket.and_then(|s| match s.kind {
                    SocketKind::Bay { spot, bay } => Some(ChassisLoc::Rack { spot, bay }),
                    SocketKind::Table { table } => Some(ChassisLoc::Table { table }),
                    _ => None,
                });
                if let (Some(loc), Some(data)) = (loc, session.get())
                    && let Some(installed) = data.chassis(loc)
                    && !installed.slots.is_empty()
                {
                    s.push('\n');
                    s.push_str(&server_summary(installed));
                }
                s.push_str(&format!(
                    "\nLMT ziehen = umstecken | {}+LMT = ganzes Gehäuse | {} = ausbauen | {} = reinigen",
                    binds.label(Bind::GrabWhole),
                    binds.label(Bind::Extract),
                    binds.label(Bind::Clean)
                ));
                s
            })
    };

    // Monitor anvisiert (und kein Gerät): VM-Hinweise.
    let content = content.or_else(|| {
        monitor.screen.map(|_| {
            format!(
                "ADMIN-MONITOR\n{}\nKlick / V = VM bedienen (F12 zurück)\nI = ISO wählen | B = VM starten/stoppen",
                vm.status_line(&iso, &vm_settings)
            )
        })
    });

    match content {
        Some(c) => {
            *visibility = Visibility::Inherited;
            if text.0 != c {
                text.0 = c;
            }
        }
        None => *visibility = Visibility::Hidden,
    }
}

fn update_crosshair(
    camera: Single<&PlayerCamera>,
    mut crosshair: Single<&mut Visibility, With<Crosshair>>,
) {
    let wanted = if camera.look_active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if **crosshair != wanted {
        **crosshair = wanted;
    }
}

/// Übernimmt Profil-Einstellungen: Meldungsdauer, Hilfezeile.
fn apply_hud_settings(
    profile: Res<crate::persistence::ActiveProfile>,
    mut toasts: ResMut<Toasts>,
) {
    if !profile.is_changed() {
        return;
    }
    toasts.duration = profile.0.settings.toast_seconds;
}

fn update_tool_panel(
    binds: Res<crate::controls::Keybinds>,
    tool: Res<crate::building::maintenance::CleanTool>,
    mut panel: Single<&mut Visibility, With<ToolPanel>>,
    mut text: Single<&mut Text, With<ToolText>>,
) {
    use crate::building::maintenance::CleanMode;
    if tool.mode == CleanMode::Off {
        **panel = Visibility::Hidden;
        return;
    }
    **panel = Visibility::Inherited;
    let target = match &tool.target {
        Some((name, dust)) => format!("{name}
Staub: {:.0} %", dust * 100.0),
        None => "Auf ein Gerät zielen".to_string(),
    };
    let content = format!(
        "Werkzeug: {}  ({} = wechseln, Esc = weglegen)
LMT halten = reinigen
{target}",
        tool.mode.label(),
        binds.label(Bind::CleanTool)
    );
    if text.0 != content {
        text.0 = content;
    }
}

/// Farbe des Akzentstreifens einer Meldung je nach Inhalt.
fn toast_color(message: &str) -> Color {
    const BAD: [&str; 6] = ["Nicht genug", "fehlgeschlagen", "defekt", "DEFEKT", "Ausfall", "weg"];
    const GOOD: [&str; 5] = ["gekauft", "gespeichert", "repariert", "Gebraucht", "abgeschlossen"];
    if BAD.iter().any(|k| message.contains(k)) {
        theme::WARN
    } else if GOOD.iter().any(|k| message.contains(k)) {
        theme::MONEY
    } else {
        theme::ACCENT
    }
}

fn update_toasts(
    mut commands: Commands,
    time: Res<Time>,
    mut toasts: ResMut<Toasts>,
    container: Option<Single<Entity, With<ToastContainer>>>,
    mut shown: Local<Vec<String>>,
) {
    let dt = time.delta_secs();
    for (_, remaining) in toasts.queue.iter_mut() {
        *remaining -= dt;
    }
    while toasts.queue.front().is_some_and(|(_, t)| *t <= 0.0) {
        toasts.queue.pop_front();
    }
    let Some(container) = container else { return };
    let current: Vec<String> = toasts.queue.iter().map(|(m, _)| m.clone()).collect();
    if *shown == current {
        return;
    }
    *shown = current;
    commands.entity(*container).despawn_children();
    commands.entity(*container).with_children(|parent| {
        for message in shown.iter() {
            parent
                .spawn((
                    Panel::Dark,
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(12),
                        padding: UiRect::new(px(10), px(18), px(9), px(9)),
                        max_width: px(720),
                        ..default()
                    },
                ))
                .with_children(|toast| {
                    toast.spawn((
                        Node {
                            width: px(4),
                            align_self: AlignSelf::Stretch,
                            border_radius: BorderRadius::all(px(2)),
                            ..default()
                        },
                        BackgroundColor(toast_color(message)),
                    ));
                    toast.spawn(label(message.clone(), 16.0, theme::TEXT));
                });
        }
    });
}

/// Hilfsfunktion für den Drawer: Preis als Text.
pub fn price_label(price: f64) -> String {
    format_money(price)
}
