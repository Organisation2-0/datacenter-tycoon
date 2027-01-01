//! Wartung: Reinigen (Druckluft), Reparieren und Abgleich des Hardware-Zustands.
//!
//! * **T**: Reinigungswerkzeug (Pinsel / Druckluft) – **LMT halten** auf einem Gerät entfernt
//!   den Staub nach und nach, mit Staubwolken. **Esc** legt das Werkzeug weg.
//! * **R** auf ein Gerät/Bauteil: Staub entfernen (Tycoon: 2 € Druckluftspray). Im Free-Build
//!   wird dabei auch ein Defekt behoben.
//! * Verschleiß, Staub und Defekte aus der Simulation werden regelmäßig in den Spielstand
//!   übernommen, damit sie beim Umstecken, Ausbauen und Fortsetzen erhalten bleiben.
//! * Ändert sich der Zustand sichtbar (Staubstufe), wird die Optik neu aufgebaut.

use bevy::prelude::*;

use super::placement::{Held, HoverTarget};
use super::world::{Hardware, Socket};
use crate::core::thermal::GpuRuntime;
use crate::core::session::ActiveSession;
use crate::procedural::visuals::{HardwareKit, VisualPart, spawn_item_visual};
use crate::ui::hud::Toasts;
use crate::ui::{PointerOverUi, UiDirty};

/// Kosten einer Reinigung im Tycoon-Modus.
pub const CLEANING_COST: f64 = 2.0;
/// Reparaturkosten als Anteil des Neupreises.
pub const REPAIR_SHARE: f64 = 0.35;

/// Zuletzt dargestellter Optik-Zustand eines Teils.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualBucket(pub (u8, u8));

#[derive(Resource, Default)]
pub struct SyncTimer(f32);

/// Taste R: anvisiertes Teil reinigen.
#[allow(clippy::too_many_arguments)]
pub fn clean_hovered(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    hover: Res<HoverTarget>,
    sockets: Query<&Socket>,
    mut hardware: Query<(&mut Hardware, Option<&mut GpuRuntime>)>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    if !binds.just_pressed(&keys, crate::controls::Bind::Clean) {
        return;
    }
    let is_tycoon = session.is_tycoon();
    let Some(target) = hover
        .socket
        .and_then(|s| sockets.get(s).ok())
        .and_then(|s| s.occupant)
    else {
        return;
    };
    let Ok((mut hw, gpu)) = hardware.get_mut(target) else {
        return;
    };
    let Some(data) = session.get_mut() else { return };

    let mut condition = gpu.as_ref().map_or(hw.item.condition, |g| g.condition);
    let repair = !is_tycoon && condition.broken;
    if condition.dust < 0.02 && !repair {
        toasts.push("Schon sauber.");
        return;
    }
    if is_tycoon && !data.wallet.try_spend(CLEANING_COST) {
        toasts.push("Nicht genug Geld für Druckluftspray.");
        return;
    }
    condition.dust = 0.0;
    if repair {
        condition.broken = false;
    }
    hw.item.condition = condition;
    if let Some(mut gpu) = gpu {
        gpu.condition = condition;
    }
    if let Some(saved) = data.find_installed_mut(hw.item.uid) {
        saved.condition = condition;
    }
    toasts.push(match (repair, is_tycoon) {
        (true, _) => format!("{} repariert und gereinigt.", hw.item.kind.name()),
        (false, true) => format!("{} gereinigt (-2,00 €).", hw.item.kind.name()),
        (false, false) => format!("{} gereinigt.", hw.item.kind.name()),
    });
}

/// Übernimmt den simulierten Zustand (2× pro Sekunde) in Spielstand und `Hardware`.
pub fn sync_conditions(
    time: Res<Time>,
    mut timer: ResMut<SyncTimer>,
    mut session: ActiveSession,
    mut gpus: Query<(&GpuRuntime, &mut Hardware)>,
    mut ui_dirty: ResMut<UiDirty>,
) {
    timer.0 -= time.delta_secs();
    if timer.0 > 0.0 {
        return;
    }
    timer.0 = 0.5;
    let Some(data) = session.get_mut() else { return };
    for (gpu, mut hw) in &mut gpus {
        if hw.item.condition != gpu.condition {
            if gpu.condition.broken != hw.item.condition.broken {
                ui_dirty.0 = true;
            }
            hw.item.condition = gpu.condition;
            if let Some(saved) = data.find_installed_mut(hw.item.uid) {
                saved.condition = gpu.condition;
            }
        }
    }
}

/// Baut die Optik neu auf, wenn sich die sichtbare Staub-/Verschleißstufe ändert.
pub fn refresh_visuals(
    mut commands: Commands,
    mut kit: HardwareKit,
    mut items: Query<(Entity, &Hardware, Option<&mut VisualBucket>, &Children)>,
    parts: Query<(), With<VisualPart>>,
) {
    for (entity, hw, bucket, children) in &mut items {
        let current = VisualBucket(hw.item.condition.visual_bucket());
        match bucket {
            None => {
                commands.entity(entity).insert(current);
            }
            Some(mut previous) if *previous != current => {
                *previous = current;
                for child in children.iter() {
                    if parts.contains(child) {
                        commands.entity(child).despawn();
                    }
                }
                spawn_item_visual(&mut commands, &mut kit, entity, hw.item.kind, hw.item.condition);
            }
            Some(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reinigungswerkzeug
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CleanMode {
    #[default]
    Off,
    /// Weicher Pinsel: gratis, langsam, lässt einen Rest Staub in den Lamellen.
    Brush,
    /// Druckluft: schnell und gründlich, kostet im Tycoon-Modus laufend Geld.
    Air,
}

impl CleanMode {
    pub fn label(self) -> &'static str {
        match self {
            CleanMode::Off => "Aus",
            CleanMode::Brush => "Pinsel",
            CleanMode::Air => "Druckluft",
        }
    }

    fn next(self) -> Self {
        match self {
            CleanMode::Off => CleanMode::Brush,
            CleanMode::Brush => CleanMode::Air,
            CleanMode::Air => CleanMode::Off,
        }
    }

    /// Staub pro Sekunde, der entfernt wird.
    fn rate(self) -> f32 {
        match self {
            CleanMode::Off => 0.0,
            CleanMode::Brush => 0.10,
            CleanMode::Air => 0.40,
        }
    }

    /// Mindest-Staub, den das Werkzeug zurücklässt.
    fn floor(self) -> f32 {
        match self {
            CleanMode::Brush => 0.12,
            _ => 0.0,
        }
    }

    /// Kosten pro Sekunde im Tycoon-Modus.
    fn cost_per_s(self) -> f64 {
        match self {
            CleanMode::Air => 1.5,
            _ => 0.0,
        }
    }

    fn color(self) -> Color {
        match self {
            CleanMode::Air => Color::srgba(0.85, 0.93, 1.0, 0.55),
            _ => Color::srgba(0.72, 0.62, 0.48, 0.55),
        }
    }
}

/// Aktives Reinigungswerkzeug und Infos zum anvisierten Teil (für die Anzeige).
#[derive(Resource, Default, Debug)]
pub struct CleanTool {
    pub mode: CleanMode,
    /// Name und Staubanteil (0..1) des anvisierten Teils.
    pub target: Option<(String, f32)>,
    broke_warned: bool,
}

/// Gemeinsame Mesh-/Material-Handles der Staubwolken (Mesh, Pinsel, Druckluft).
type PuffAssets = Option<(Handle<Mesh>, Handle<StandardMaterial>, Handle<StandardMaterial>)>;

/// Kleine Staubwolke.
#[derive(Component)]
pub struct DustPuff {
    velocity: Vec3,
    life: f32,
}

const PUFF_LIFE: f32 = 0.7;

/// T: Werkzeug wechseln, Esc: weglegen.
pub fn switch_clean_tool(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut tool: ResMut<CleanTool>,
    held: Res<Held>,
    mut toasts: ResMut<Toasts>,
) {
    if binds.just_pressed(&keys, crate::controls::Bind::CleanTool) && held.0.is_none() {
        tool.mode = tool.mode.next();
        tool.broke_warned = false;
        toasts.push(match tool.mode {
            CleanMode::Off => "Reinigungswerkzeug weggelegt.".to_string(),
            mode => format!("Werkzeug: {} – LMT halten zum Reinigen, T wechselt, Esc beendet.", mode.label()),
        });
    }
    if tool.mode != CleanMode::Off && keys.just_pressed(KeyCode::Escape) {
        tool.mode = CleanMode::Off;
    }
}

/// LMT halten: Staub vom anvisierten Teil entfernen.
#[allow(clippy::too_many_arguments)]
pub fn use_clean_tool(
    mouse: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    hover: Res<HoverTarget>,
    over_ui: Res<PointerOverUi>,
    sockets: Query<&Socket>,
    mut hardware: Query<(&mut Hardware, Option<&mut GpuRuntime>, &GlobalTransform)>,
    mut tool: ResMut<CleanTool>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut puff_assets: Local<PuffAssets>,
    mut puff_timer: Local<f32>,
) {
    tool.target = None;
    if tool.mode == CleanMode::Off {
        return;
    }
    let is_tycoon = session.is_tycoon();
    let state = session.state();
    let Some(target) = hover
        .socket
        .and_then(|s| sockets.get(s).ok())
        .and_then(|s| s.occupant)
    else {
        return;
    };
    let Ok((mut hw, gpu, transform)) = hardware.get_mut(target) else {
        return;
    };
    let mut condition = gpu.as_ref().map_or(hw.item.condition, |g| g.condition);
    tool.target = Some((hw.item.kind.name(), condition.dust));

    if !mouse.pressed(MouseButton::Left) || over_ui.0 {
        return;
    }
    let mode = tool.mode;
    let dt = time.delta_secs().min(0.1);
    let Some(data) = session.get_mut() else { return };
    if condition.dust <= mode.floor() + 0.005 {
        if mode == CleanMode::Brush && condition.dust > 0.005 && !tool.broke_warned {
            tool.broke_warned = true;
            toasts.push("Der Pinsel schafft den Rest nicht – dafür braucht es Druckluft.");
        }
        return;
    }
    if is_tycoon {
        let cost = mode.cost_per_s() * dt as f64;
        if cost > 0.0 && !data.wallet.try_spend(cost) {
            toasts.push("Nicht genug Geld für Druckluft.");
            tool.mode = CleanMode::Brush;
            return;
        }
    }
    condition.dust = (condition.dust - mode.rate() * dt).max(mode.floor());
    hw.item.condition = condition;
    if let Some(mut gpu) = gpu {
        gpu.condition = condition;
    }
    if let Some(saved) = data.find_installed_mut(hw.item.uid) {
        saved.condition = condition;
    }

    // Staubwolken am Gerät.
    *puff_timer -= dt;
    if *puff_timer <= 0.0 {
        *puff_timer = 0.035;
        let (mesh, brush, air) = puff_assets.get_or_insert_with(|| {
            let make = |mode: CleanMode| StandardMaterial {
                base_color: mode.color(),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            };
            (
                meshes.add(Sphere::new(0.012)),
                materials.add(make(CleanMode::Brush)),
                materials.add(make(CleanMode::Air)),
            )
        });
        let mesh = mesh.clone();
        let material = if mode == CleanMode::Air { air.clone() } else { brush.clone() };
        let t = time.elapsed_secs();
        let jitter = |k: f32| ((t * 91.7 + k * 12.9898).sin() * 43758.545).fract();
        let origin = transform.translation() + Vec3::new(jitter(1.0) * 0.18, jitter(2.0) * 0.12 + 0.05, jitter(3.0) * 0.18);
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(origin),
            DustPuff {
                velocity: Vec3::new(jitter(4.0) * 0.25, 0.15 + jitter(5.0).abs() * 0.25, jitter(6.0) * 0.25),
                life: PUFF_LIFE,
            },
            bevy::light::NotShadowCaster,
            DespawnOnExit(state),
        ));
    }
}

/// Staubwolken bewegen, schrumpfen lassen und entfernen.
pub fn animate_puffs(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut DustPuff, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.life -= dt;
        if puff.life <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        transform.translation += puff.velocity * dt;
        puff.velocity *= 1.0 - 1.5 * dt;
        let k = puff.life / PUFF_LIFE;
        transform.scale = Vec3::splat(0.4 + 1.6 * (1.0 - k));
    }
}
