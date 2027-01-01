//! Spawnen der prozeduralen Hardware-Darstellung + Animationen (Lüfter, Status-LEDs).
//!
//! Meshes werden pro Modell nur **einmal** erzeugt ([`MeshCache`]) und Materialien geteilt.
//! Hunderte identische Teile teilen sich damit Mesh- und Material-Handles, was Bevys
//! automatisches Instancing/Batching ermöglicht.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::devices::{build_cooling_meshes, build_switch_meshes, build_ups_meshes};
use super::gpu::build_gpu_meshes;
use super::item_mesh::{ItemMeshes, PartMat};
use super::materials::{LedState, LibMat, MaterialLibrary, WearMaterial, WearMaterialCache};
use super::psu::build_psu_meshes;
use super::rack::build_rack_meshes;
use super::server::{
    build_board_meshes, build_chassis_meshes, build_cpu_meshes, build_dimm_meshes, build_drive_meshes,
    chassis_slots,
};
use crate::core::catalog::{Category, ItemKind, Spec};
use crate::core::thermal::{CoolingUnit, GpuRuntime};
use crate::core::wear::Condition;

/// Zwischenspeicher für prozedural erzeugte Meshes (pro Modell).
#[derive(Resource, Default)]
pub struct MeshCache(HashMap<ItemKind, ItemMeshes>, Option<Handle<Mesh>>);

/// Alles, was zum Erzeugen von Hardware-Darstellungen gebraucht wird.
#[derive(SystemParam)]
pub struct HardwareKit<'w> {
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub wear_materials: ResMut<'w, Assets<WearMaterial>>,
    pub library: Res<'w, MaterialLibrary>,
    cache: ResMut<'w, MeshCache>,
    wear_cache: ResMut<'w, WearMaterialCache>,
}

fn build_item_meshes(kind: ItemKind, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    match kind.spec() {
        Spec::Rack(s) => build_rack_meshes(s, meshes),
        Spec::Gpu(s) => build_gpu_meshes(s, meshes),
        Spec::Psu(s) => build_psu_meshes(s, meshes),
        Spec::Server(s) => build_board_meshes(s, meshes),
        Spec::Chassis(s) => build_chassis_meshes(s, meshes),
        Spec::Cpu(s) => build_cpu_meshes(s, meshes),
        Spec::Ram(s) => build_dimm_meshes(s, meshes),
        Spec::Storage(s) => build_drive_meshes(s, meshes),
        Spec::Network(s) => build_switch_meshes(s, meshes),
        Spec::Ups(s) => build_ups_meshes(s, meshes),
        Spec::Cooling(s) => build_cooling_meshes(s, meshes),
    }
}

impl HardwareKit<'_> {
    pub fn item_meshes(&mut self, kind: ItemKind) -> ItemMeshes {
        let meshes = &mut self.meshes;
        self.cache
            .0
            .entry(kind)
            .or_insert_with(|| build_item_meshes(kind, meshes))
            .clone()
    }

    /// Bounding-Box-Größe eines Teils (für Montage-Offset und Vorschau).
    pub fn item_size(&mut self, kind: ItemKind) -> Vec3 {
        // Ohne Klonen der Teileliste: wird pro Kabel und Frame aufgerufen.
        if let Some(cached) = self.cache.0.get(&kind) {
            return cached.size;
        }
        self.item_meshes(kind).size
    }
}

/// Rote Alarm-LED außen am Gehäuse: blinkt, solange im Gehäuse eine GPU defekt ist – so findet man
/// sie auch, wenn die GPU selbst im geschlossenen Rack steckt.
#[derive(Component)]
pub struct AlarmLed;

/// Drehbarer Lüfterrotor (Kind einer Hardware-Entity).
#[derive(Component)]
pub struct Fan {
    angle: f32,
    base: Quat,
}

/// Status-LED einer GPU (Kind einer GPU-Entity).
#[derive(Component)]
pub struct StatusLed {
    state: LedState,
}

/// Teil eines Geräts (nicht des Racks): wirft nur bei Schattenqualität "Hoch" Schatten –
/// Geräte im Rack sind kaum beleuchtet, ihre Schatten kosten aber viel (Schatten-Pässe).
#[derive(Component)]
pub struct DeviceVisual;

/// Bauteil im Inneren eines Gehäuses (Mainboard, CPU, RAM, Laufwerke, Netzteile, GPUs): ab
/// [`INTERIOR_RANGE`] Metern Abstand unsichtbar – aus der Ferne sieht man vom Rack nur die Front.
#[derive(Component)]
pub struct InteriorPart;

/// Sichtweite (m) für Gehäuse-Innenleben, mit weichem Übergang.
pub const INTERIOR_RANGE: f32 = 9.0;

/// Sichtbereich für Innenleben (Culling nach Entfernung).
pub fn interior_range() -> bevy::camera::visibility::VisibilityRange {
    bevy::camera::visibility::VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: INTERIOR_RANGE..INTERIOR_RANGE * 1.15,
        use_aabb: false,
    }
}

/// Feindetail (Lüfter, Kühlrippen): wird je nach Detailgrad in der Ferne ausgeblendet.
#[derive(Component)]
pub struct DetailPart;

/// Sichtbares Teil einer Hardware-Darstellung (wird beim Neuzeichnen ersetzt).
#[derive(Component)]
pub struct VisualPart;

/// Teile einer Geister-Vorschau, deren Material grün/rot umgeschaltet wird.
#[derive(Component)]
pub struct GhostPart;

/// Hängt die sichtbaren Teile eines Hardware-Teils als Kinder an `parent`.
pub fn spawn_item_visual(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    parent: Entity,
    kind: ItemKind,
    condition: Condition,
) {
    let m = kit.item_meshes(kind);
    let is_device = kind.category() != Category::Rack;
    let is_interior = matches!(
        kind.category(),
        Category::Server | Category::Cpu | Category::Ram | Category::Storage | Category::Psu | Category::Gpu
    );
    let all_parts = m
        .parts
        .iter()
        .map(|p| (p, false))
        .chain(m.detail_parts.iter().map(|p| (p, true)));
    for ((mesh, mat), detail) in all_parts {
        let mut entity = commands.spawn((
            Mesh3d(mesh.clone()),
            Transform::default(),
            VisualPart,
            ChildOf(parent),
        ));
        if is_device {
            entity.insert(DeviceVisual);
        } else {
            // Von einem Rack werfen nur Rahmen und Wände Schatten, nicht Skalenstriche, Löcher,
            // Steckdosen oder Füße: je Schattenlicht spart das sechs Zeichenaufrufe pro Teil.
            if !matches!(
                *mat,
                PartMat::Lib(LibMat::Rust | LibMat::SteelGrey | LibMat::PowderBlack)
            ) {
                entity.insert(bevy::light::NotShadowCaster);
            }
        }
        if !is_device && !matches!(*mat, PartMat::Lib(LibMat::RackLedBlue)) {
            // Racks sind Teil der Raytracing-Szene (Schatten, indirektes Licht). Die schwache
            // LED-Leiste nicht: Solari wählt Lichtquellen gleichverteilt, jede Leiste würde den
            // Deckenlampen Samples wegnehmen (= Rauschen).
            entity.insert(crate::graphics::RtGeometry);
        }
        if is_interior {
            entity.insert(InteriorPart);
            if !detail {
                entity.insert(interior_range());
            }
        }
        if detail {
            entity.insert(DetailPart);
        }
        match *mat {
            PartMat::Wear {
                color,
                metallic,
                roughness,
            } => {
                let handle = kit.wear_cache.get(
                    &mut kit.wear_materials,
                    Color::srgb(color.0, color.1, color.2),
                    metallic,
                    roughness,
                    condition,
                );
                entity.insert(MeshMaterial3d(handle));
            }
            PartMat::Lib(lib) => {
                entity.insert(MeshMaterial3d(kit.library.get(lib)));
            }
            PartMat::StatusLed => {
                entity.insert((
                    MeshMaterial3d(kit.library.led(LedState::Off)),
                    StatusLed {
                        state: LedState::Off,
                    },
                ));
            }
        }
    }
    for fan in &m.fans {
        commands.spawn((
            Mesh3d(fan.mesh.clone()),
            MeshMaterial3d(kit.library.plastic_black.clone()),
            fan.transform,
            Fan {
                angle: 0.0,
                base: fan.transform.rotation,
            },
            VisualPart,
            DeviceVisual,
            DetailPart,
            ChildOf(parent),
        ));
    }
}

/// Hängt die (zunächst unsichtbare) Alarm-LED an die rechte Rack-Ohr-Seite der Gehäusefront.
pub fn spawn_alarm_led(commands: &mut Commands, kit: &mut HardwareKit, chassis: Entity, size: Vec3) {
    let mesh = match &kit.cache.1 {
        Some(mesh) => mesh.clone(),
        None => {
            let mesh = kit.meshes.add(Cuboid::new(0.018, 0.018, 0.008));
            kit.cache.1 = Some(mesh.clone());
            mesh
        }
    };
    commands.spawn((
        Name::new("Alarm-LED"),
        AlarmLed,
        Mesh3d(mesh),
        MeshMaterial3d(kit.library.led(LedState::Critical)),
        Transform::from_xyz(size.x * 0.5 + 0.012, (size.y * 0.5).max(0.02), size.z * 0.5 + 0.006),
        Visibility::Hidden,
        bevy::light::NotShadowCaster,
        ChildOf(chassis),
    ));
}

/// Lässt die Alarm-LED blinken, solange im Gehäuse eine GPU defekt ist.
pub fn update_alarm_leds(
    time: Res<Time>,
    gpus: Query<(&GpuRuntime, &crate::core::power::ChassisOf)>,
    mut leds: Query<(&ChildOf, &mut Visibility), With<AlarmLed>>,
) {
    let blink_on = (time.elapsed_secs() * 2.5).fract() < 0.5;
    let mut broken: Vec<Entity> = gpus.iter().filter(|(g, _)| g.condition.broken).map(|(_, c)| c.0).collect();
    broken.sort_unstable();
    for (child_of, mut visibility) in &mut leds {
        let on = blink_on && broken.binary_search(&child_of.parent()).is_ok();
        let wanted = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

/// Spawnt ein Gehäuse samt aller Bauteile als reine Darstellung (ohne Sockel und Simulation) –
/// für das getragene Gehäuse. Bei anderen Teilen nur deren eigene Darstellung.
pub fn spawn_static_visual(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    parent: Entity,
    item: crate::core::session::ItemInstance,
    contents: &[Option<crate::core::session::ItemInstance>],
) {
    spawn_item_visual(commands, kit, parent, item.kind, item.condition);
    let Some(spec) = item.kind.chassis() else { return };
    let slots = chassis_slots(spec);
    for (index, part) in contents.iter().enumerate() {
        let (Some(part), Some(info)) = (part, slots.get(index)) else {
            continue;
        };
        let holder = commands
            .spawn((
                Transform::from_translation(info.anchor).with_rotation(info.rotation),
                Visibility::default(),
                ChildOf(parent),
            ))
            .id();
        spawn_item_visual(commands, kit, holder, part.kind, part.condition);
    }
}

/// Spawnt eine halbtransparente Geister-Vorschau eines Teils als Kinder von `parent`.
pub fn spawn_ghost_visual(commands: &mut Commands, kit: &mut HardwareKit, parent: Entity, kind: ItemKind) {
    let m = kit.item_meshes(kind);
    let ghost = kit.library.ghost_ok.clone();
    let meshes = m
        .parts
        .iter()
        .map(|(mesh, _)| (mesh.clone(), Transform::default()))
        .chain(m.fans.iter().map(|f| (f.mesh.clone(), f.transform)));
    for (mesh, transform) in meshes {
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(ghost.clone()),
            transform,
            GhostPart,
            ChildOf(parent),
        ));
    }
}

// ---------------------------------------------------------------------------------------------
// Animationen
// ---------------------------------------------------------------------------------------------

/// Drehzahl für Lüfter ohne eigene Simulation (z. B. Server-Lüfterwand).
const DEFAULT_FAN_RPM: f32 = 1400.0;

/// Dreht die Lüfterrotoren entsprechend der simulierten Drehzahl.
///
/// Echte 3000 U/min wären bei 60 FPS ein stroboskopisches Flackern (Wagenrad-Effekt);
/// deshalb wird die *sichtbare* Drehzahl auf ein ruhiges Maß skaliert.
pub fn spin_fans(
    time: Res<Time>,
    gpus: Query<&GpuRuntime>,
    cooling: Query<&CoolingUnit>,
    mut fans: Query<(&ChildOf, &mut Fan, &mut Transform, &ViewVisibility)>,
) {
    let dt = time.delta_secs();
    for (child_of, mut fan, mut transform, view) in &mut fans {
        // Lüfter außerhalb des Bildes (Frustum, Entfernung, Verdeckung) nicht animieren.
        if !view.get() {
            continue;
        }
        let parent = child_of.parent();
        let rpm = gpus
            .get(parent)
            .map(|g| g.fan_rpm)
            .or_else(|_| cooling.get(parent).map(|c| c.fan_rpm))
            .unwrap_or(DEFAULT_FAN_RPM);
        let visual_rps = (rpm / 60.0) * 0.12;
        fan.angle = (fan.angle + visual_rps * std::f32::consts::TAU * dt) % std::f32::consts::TAU;
        transform.rotation = fan.base * Quat::from_rotation_y(-fan.angle);
    }
}

/// Färbt die Status-LED je nach Temperatur: grün → gelb → orange → rot (blinkend > 90 °C).
/// Ohne Strom ist sie aus, bei einem Defekt leuchtet sie dauerhaft rot.
pub fn update_status_leds(
    time: Res<Time>,
    library: Res<MaterialLibrary>,
    gpus: Query<&GpuRuntime>,
    mut leds: Query<(&ChildOf, &mut StatusLed, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let blink_on = (time.elapsed_secs() * 4.0).fract() < 0.5;
    for (child_of, mut led, mut material) in &mut leds {
        let Ok(gpu) = gpus.get(child_of.parent()) else {
            continue;
        };
        let state = match gpu.temp_c {
            _ if gpu.condition.broken => LedState::Critical,
            _ if !gpu.powered => LedState::Off,
            t if t < 60.0 => LedState::Cool,
            t if t < 75.0 => LedState::Warm,
            t if t < 88.0 => LedState::Hot,
            t if t < 90.0 || blink_on => LedState::Critical,
            _ => LedState::Off,
        };
        if state != led.state {
            led.state = state;
            material.0 = library.led(state);
        }
    }
}

#[cfg(test)]
mod alarm_tests {
    use super::*;
    use crate::core::power::ChassisOf;
    use crate::core::wear::Condition;

    #[test]
    fn alarm_led_blinks_only_for_chassis_with_a_broken_gpu() {
        let gpu_kind = ItemKind::all().find(|k| k.category() == Category::Gpu).unwrap();
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, update_alarm_leds);
        let world = app.world_mut();
        let sick = world.spawn_empty().id();
        let healthy = world.spawn_empty().id();
        let mut broken = Condition::NEW;
        broken.broken = true;
        world.spawn((GpuRuntime::new(gpu_kind, broken, 20.0, 0.0), ChassisOf(sick)));
        world.spawn((GpuRuntime::new(gpu_kind, Condition::NEW, 20.0, 0.0), ChassisOf(healthy)));
        let led_sick = world.spawn((AlarmLed, Visibility::Hidden, ChildOf(sick))).id();
        let led_ok = world.spawn((AlarmLed, Visibility::Hidden, ChildOf(healthy))).id();

        let (mut on, mut off) = (0, 0);
        for step in 0..40 {
            // 0,05 s pro Bild: zwei volle Blinkperioden.
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(50));
            app.update();
            match *app.world().get::<Visibility>(led_sick).unwrap() {
                Visibility::Hidden => off += 1,
                _ => on += 1,
            }
            assert_eq!(*app.world().get::<Visibility>(led_ok).unwrap(), Visibility::Hidden, "Schritt {step}");
        }
        assert!(on > 5 && off > 5, "die LED am defekten Gehäuse blinkt: an {on}, aus {off}");
    }
}
