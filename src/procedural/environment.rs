//! Prozedurale Räume: dunkler Keller (Tycoon-Start) und große Datacenter-Halle (Free-Build).
//! Alles wird aus Quadern/Zylindern zusammengesetzt; keine externen Modelle.

use bevy::light::{GlobalAmbientLight, NotShadowCaster};
use bevy::math::Affine3A;
use bevy::prelude::*;

use super::materials::MaterialLibrary;
use super::mesh_builder::MeshBuilder;
use crate::AppState;
use crate::graphics::{RtGeometry, ShadowLight};
use crate::core::session::{Environment, FloorSpot};
use crate::vm::VmScreen;

/// Begrenzung für die Kamera (Innenraum).
#[derive(Debug, Clone, Copy)]
pub struct RoomBounds {
    pub min: Vec3,
    pub max: Vec3,
}

pub fn room_bounds(env: Environment) -> RoomBounds {
    match env {
        Environment::Basement => RoomBounds {
            min: Vec3::new(-3.8, 0.3, -2.8),
            max: Vec3::new(3.8, 2.35, 2.8),
        },
        Environment::ServerRoom => RoomBounds {
            min: Vec3::new(-4.7, 0.3, -3.2),
            max: Vec3::new(4.7, 2.65, 3.2),
        },
        Environment::Warehouse => RoomBounds {
            min: Vec3::new(-7.7, 0.3, -5.2),
            max: Vec3::new(7.7, 3.45, 5.2),
        },
        Environment::Hall => RoomBounds {
            min: Vec3::new(-11.5, 0.3, -8.5),
            max: Vec3::new(11.5, 4.6, 8.5),
        },
    }
}

fn spawn_static(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    builder: MeshBuilder,
    material: Handle<StandardMaterial>,
    state: AppState,
) -> Entity {
    commands
        .spawn((
            Mesh3d(meshes.add(builder.build_rt())),
            MeshMaterial3d(material),
            Transform::default(),
            RtGeometry,
            DespawnOnExit(state),
        ))
        .id()
}

/// Raum als nach innen gerichtete Box aus dicken Platten (Boden, Decke, vier Wände).
fn room_shell(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    size: Vec3,
    floor: (Handle<StandardMaterial>, f32),
    walls: (Handle<StandardMaterial>, f32),
    ceiling: (Handle<StandardMaterial>, f32),
    state: AppState,
) {
    let (hx, hz) = (size.x * 0.5, size.z * 0.5);
    let th = 0.2;

    let mut f = MeshBuilder::new().with_uv_scale(floor.1);
    f.cuboid(Vec3::new(0.0, -th * 0.5, 0.0), Vec3::new(size.x, th, size.z));
    spawn_static(commands, meshes, f, floor.0, state);

    let mut c = MeshBuilder::new().with_uv_scale(ceiling.1);
    c.cuboid(
        Vec3::new(0.0, size.y + th * 0.5, 0.0),
        Vec3::new(size.x, th, size.z),
    );
    spawn_static(commands, meshes, c, ceiling.0, state);

    let mut w = MeshBuilder::new().with_uv_scale(walls.1);
    w.cuboid(
        Vec3::new(0.0, size.y * 0.5, -hz - th * 0.5),
        Vec3::new(size.x + 2.0 * th, size.y, th),
    );
    w.cuboid(
        Vec3::new(0.0, size.y * 0.5, hz + th * 0.5),
        Vec3::new(size.x + 2.0 * th, size.y, th),
    );
    w.cuboid(
        Vec3::new(-hx - th * 0.5, size.y * 0.5, 0.0),
        Vec3::new(th, size.y, size.z),
    );
    w.cuboid(
        Vec3::new(hx + th * 0.5, size.y * 0.5, 0.0),
        Vec3::new(th, size.y, size.z),
    );
    spawn_static(commands, meshes, w, walls.0, state);
}

/// Rechteckige Bodenmarkierung um einen Stellplatz.
fn spot_outline(builder: &mut MeshBuilder, spot: &FloorSpot, size: Vec2, line: f32) {
    let xf = Affine3A::from_rotation_translation(
        Quat::from_rotation_y(spot.yaw),
        spot.position + Vec3::Y * 0.001,
    );
    let (hx, hz) = (size.x * 0.5, size.y * 0.5);
    for (center, extent) in [
        (Vec3::new(0.0, 0.0, hz), Vec3::new(size.x, 0.002, line)),
        (Vec3::new(0.0, 0.0, -hz), Vec3::new(size.x, 0.002, line)),
        (Vec3::new(hx, 0.0, 0.0), Vec3::new(line, 0.002, size.y)),
        (Vec3::new(-hx, 0.0, 0.0), Vec3::new(line, 0.002, size.y)),
    ] {
        builder.cuboid_affine(xf * Affine3A::from_translation(center), extent);
    }
}

pub fn spawn_environment(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    env: Environment,
    spots: &[FloorSpot],
    state: AppState,
) {
    match env {
        Environment::Basement => spawn_basement(commands, meshes, lib, spots, state),
        Environment::ServerRoom => spawn_plain_room(commands, meshes, lib, &SERVER_ROOM, spots, state),
        Environment::Warehouse => spawn_plain_room(commands, meshes, lib, &WAREHOUSE, spots, state),
        Environment::Hall => spawn_hall(commands, meshes, lib, spots, state),
    }
}

fn spawn_basement(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    spots: &[FloorSpot],
    state: AppState,
) {
    let size = Vec3::new(8.0, 2.5, 6.0);
    room_shell(
        commands,
        meshes,
        size,
        (lib.concrete.clone(), 0.5),
        (lib.basement_wall.clone(), 0.6),
        (lib.concrete.clone(), 0.4),
        state,
    );

    // Abgenutztes gelbes Klebeband um die Stellplätze.
    let mut tape = MeshBuilder::new();
    for spot in spots {
        spot_outline(&mut tape, spot, Vec2::new(0.78, 1.12), 0.035);
    }
    spawn_static(commands, meshes, tape, lib.tape_yellow.clone(), state);

    // Rohre unter der Decke.
    let mut pipes = MeshBuilder::new();
    for (z, r) in [(-2.6, 0.05), (-2.35, 0.035), (1.8, 0.06)] {
        pipes.cylinder(
            Affine3A::from_rotation_translation(
                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Vec3::new(0.0, 2.32, z),
            ),
            r,
            8.0,
            18,
        );
    }
    // Senkrechtes Fallrohr in der Ecke.
    pipes.cylinder(
        Affine3A::from_translation(Vec3::new(-3.85, 1.25, -2.85)),
        0.07,
        2.5,
        18,
    );
    spawn_static(commands, meshes, pipes, lib.pipe.clone(), state);

    // Alter Holztisch mit Monitor: zeigt das Live-Bild der VM.
    spawn_admin_desk(
        commands,
        meshes,
        lib,
        Vec3::new(2.4, 0.0, -2.45),
        0.0,
        lib.wood.clone(),
        state,
    );

    // Kellerfenster: kaltes Licht von draußen.
    let mut window = MeshBuilder::new();
    window.cuboid(Vec3::new(0.8, 2.15, 2.999), Vec3::new(0.9, 0.35, 0.002));
    let window_entity = spawn_static(commands, meshes, window, lib.window_glow.clone(), state);
    commands.entity(window_entity).insert(NotShadowCaster);

    spawn_fairy_lights(commands, meshes, lib, state);
    spawn_basement_props(commands, meshes, lib, state);

    // Nackte Glühbirne am Kabel – einzige echte Lichtquelle.
    let mut cable = MeshBuilder::new();
    cable.cylinder(
        Affine3A::from_translation(Vec3::new(-0.9, 2.2, -1.2)),
        0.004,
        0.6,
        8,
    );
    spawn_static(commands, meshes, cable, lib.plastic_black.clone(), state);
    commands.spawn((
        Mesh3d(meshes.add(rt_mesh(Sphere::new(0.035).mesh().uv(24, 16)))),
        MeshMaterial3d(lib.bulb.clone()),
        Transform::from_xyz(-0.9, 1.88, -1.2),
        RtGeometry,
        NotShadowCaster,
        DespawnOnExit(state),
    ));
    commands.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.78, 0.52),
            intensity: 160_000.0,
            range: 14.0,
            radius: 0.03,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-0.9, 1.84, -1.2),
        ShadowLight { rank: 1 },
        DespawnOnExit(state),
    ));
    // Schwaches, kühles Fensterlicht.
    commands.spawn((
        SpotLight {
            color: Color::srgb(0.6, 0.7, 1.0),
            intensity: 60_000.0,
            range: 9.0,
            outer_angle: 0.9,
            inner_angle: 0.4,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.8, 2.15, 2.9).looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y),
        DespawnOnExit(state),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.55, 0.6, 0.75),
        brightness: 25.0,
        ..default()
    });
}

/// Krimskrams im Keller: gestapelte Pappkartons an der linken Wand und ein altes Fass rechts.
fn spawn_basement_props(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    state: AppState,
) {
    let mut boxes = MeshBuilder::new().with_uv_scale(1.0);
    let yaw = |a: f32, p: Vec3| Affine3A::from_rotation_translation(Quat::from_rotation_y(a), p);
    for (angle, center, size) in [
        (0.12, Vec3::new(-3.30, 0.225, -0.25), Vec3::new(0.62, 0.45, 0.50)),
        (-0.20, Vec3::new(-3.28, 0.65, -0.22), Vec3::new(0.50, 0.40, 0.42)),
        (-0.05, Vec3::new(-3.35, 0.19, 0.55), Vec3::new(0.46, 0.38, 0.40)),
        (0.30, Vec3::new(-2.75, 0.14, 0.50), Vec3::new(0.34, 0.28, 0.30)),
    ] {
        boxes.cuboid_affine(yaw(angle, center), size);
    }
    spawn_static(commands, meshes, boxes, lib.cardboard.clone(), state);

    // Klebeband-Streifen auf den obersten Kartons.
    let mut tape = MeshBuilder::new();
    tape.cuboid_affine(yaw(-0.20, Vec3::new(-3.28, 0.852, -0.22)), Vec3::new(0.06, 0.004, 0.42));
    tape.cuboid_affine(yaw(0.12, Vec3::new(-3.30, 0.452, -0.25)), Vec3::new(0.06, 0.004, 0.50));
    spawn_static(commands, meshes, tape, lib.tape_yellow.clone(), state);

    // Blaues Ölfass mit Spannringen.
    let mut barrel = MeshBuilder::new();
    barrel.cylinder(Affine3A::from_translation(Vec3::new(3.35, 0.45, 0.15)), 0.28, 0.90, 24);
    let mut rings = MeshBuilder::new();
    for y in [0.12, 0.45, 0.78] {
        rings.cylinder(Affine3A::from_translation(Vec3::new(3.35, y, 0.15)), 0.288, 0.035, 24);
    }
    spawn_static(commands, meshes, barrel, lib.barrel.clone(), state);
    spawn_static(commands, meshes, rings, lib.steel_grey.clone(), state);
}

/// Schreibtisch mit Monitor; `origin` = Tischmitte am Boden, Monitor blickt nach +Z (gedreht
/// um `yaw`). Der Bildschirm ist ein Einheits-Quad mit [`VmScreen`], damit das VM-Bild mit
/// korrekten UV-Koordinaten erscheint.
#[allow(clippy::too_many_arguments)]
fn spawn_admin_desk(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    origin: Vec3,
    yaw: f32,
    desk_material: Handle<StandardMaterial>,
    state: AppState,
) {
    let base = Transform::from_translation(origin).with_rotation(Quat::from_rotation_y(yaw));
    let root = commands
        .spawn((
            Name::new("Admin-Arbeitsplatz"),
            base,
            Visibility::default(),
            DespawnOnExit(state),
        ))
        .id();
    let child = |commands: &mut Commands, mesh: Handle<Mesh>, material: Handle<StandardMaterial>| {
        commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::default(),
                RtGeometry,
                ChildOf(root),
            ))
            .id()
    };

    let mut desk = MeshBuilder::new().with_uv_scale(2.0);
    desk.cuboid(Vec3::new(0.0, 0.74, 0.0), Vec3::new(1.4, 0.04, 0.7));
    for (x, z) in [(-0.65, -0.3), (0.65, -0.3), (-0.65, 0.3), (0.65, 0.3)] {
        desk.cuboid(Vec3::new(x, 0.36, z), Vec3::new(0.05, 0.72, 0.05));
    }
    child(commands, meshes.add(desk.build_rt()), desk_material);

    // 24-Zoll-Monitor (16:10) + Tastatur.
    let mut monitor = MeshBuilder::new();
    monitor.cuboid(Vec3::new(0.0, 0.77, -0.12), Vec3::new(0.26, 0.02, 0.18));
    monitor.cuboid(Vec3::new(0.0, 0.92, -0.16), Vec3::new(0.05, 0.28, 0.03));
    monitor.cuboid(Vec3::new(0.0, 1.13, -0.13), Vec3::new(0.56, 0.36, 0.035));
    monitor.cuboid(Vec3::new(0.0, 0.765, 0.15), Vec3::new(0.44, 0.015, 0.14));
    child(commands, meshes.add(monitor.build_rt()), lib.plastic_black.clone());

    // Schreibtischlampe: warmer Schirm als Lichtquelle (Raytracing) + kleines Punktlicht (Raster).
    let mut lamp = MeshBuilder::new();
    lamp.cuboid(Vec3::new(-0.55, 0.765, -0.12), Vec3::new(0.12, 0.02, 0.12));
    lamp.cuboid(Vec3::new(-0.55, 0.93, -0.12), Vec3::new(0.015, 0.3, 0.015));
    lamp.cuboid(Vec3::new(-0.48, 1.08, -0.12), Vec3::new(0.16, 0.012, 0.012));
    child(commands, meshes.add(lamp.build_rt()), lib.plastic_black.clone());
    commands.spawn((
        Name::new("Schreibtischlampe"),
        Mesh3d(meshes.add(rt_mesh(Mesh::from(Cuboid::new(0.12, 0.05, 0.12))))),
        MeshMaterial3d(lib.lamp_warm.clone()),
        Transform::from_xyz(-0.40, 1.06, -0.12),
        RtGeometry,
        NotShadowCaster,
        ChildOf(root),
    ));
    commands.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.78, 0.5),
            intensity: 14_000.0,
            range: 3.5,
            radius: 0.06,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-0.40, 1.0, -0.12),
        ChildOf(root),
    ));

    let max_size = Vec2::new(0.52, 0.325);
    commands.spawn((
        Name::new("VM-Bildschirm"),
        Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial3d(lib.screen_idle.clone()),
        Transform::from_xyz(0.0, 1.13, -0.112).with_scale(max_size.extend(1.0)),
        VmScreen { max_size },
        NotShadowCaster,
        ChildOf(root),
    ));
}

/// Welche der zwölf Deckenlampen Schatten werfen (siehe `ShadowLight::rank`): eine mittlere
/// Lampe immer, zwei weitere bei höherer Qualität – alle anderen nie.
fn shadow_rank(index: usize) -> u8 {
    match index {
        5 => 1,
        1 => 2,
        9 => 3,
        _ => 0,
    }
}

fn spawn_hall(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    spots: &[FloorSpot],
    state: AppState,
) {
    let size = Vec3::new(24.0, 5.0, 18.0);
    // Doppelboden: eine Textur-Kachel = eine 60-cm-Platte.
    room_shell(
        commands,
        meshes,
        size,
        (lib.raised_floor.clone(), 1.0 / 1.2),
        (lib.hall_wall.clone(), 1.0 / 3.3),
        (lib.ceiling_dark.clone(), 1.0 / 3.0),
        state,
    );
    spawn_hall_details(commands, meshes, lib, size, state);

    let mut markings = MeshBuilder::new();
    for spot in spots {
        spot_outline(&mut markings, spot, Vec2::new(0.72, 1.1), 0.02);
    }
    spawn_static(commands, meshes, markings, lib.floor_marking.clone(), state);

    // Kabeltrassen über den Rack-Reihen.
    let mut trays = MeshBuilder::new();
    for z in [-6.0, -2.6, 2.2] {
        trays.cuboid(Vec3::new(-2.6, 2.6, z), Vec3::new(7.0, 0.06, 0.3));
        for x in [-5.8, -2.6, 0.6] {
            trays.cuboid(Vec3::new(x, 3.8, z), Vec3::new(0.03, 2.4, 0.03));
        }
    }
    spawn_static(commands, meshes, trays, lib.steel_grey.clone(), state);

    // Leuchtpanele an der Decke + Punktlichter darunter.
    let mut panels = MeshBuilder::new();
    let mut index = 0;
    for x in [-8.0, -2.7, 2.7, 8.0] {
        for z in [-5.0, 0.5, 5.5] {
            panels.cuboid(Vec3::new(x, 4.97, z), Vec3::new(1.2, 0.03, 0.6));
            let rank = shadow_rank(index);
            let color = Color::srgb(0.95, 0.97, 1.0);
            if rank == 0 {
                commands.spawn((
                    PointLight {
                        color,
                        intensity: 450_000.0,
                        range: 16.0,
                        radius: 0.3,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(x, 4.8, z),
                    DespawnOnExit(state),
                ));
            } else {
                // Lampen mit Schatten sind Spotlights nach unten: eine Schattenkarte statt
                // sechs (Würfelkarte) – gleiche Helligkeit im Kegel, deutlich billiger.
                commands.spawn((
                    SpotLight {
                        color,
                        intensity: 450_000.0,
                        range: 16.0,
                        radius: 0.3,
                        inner_angle: 1.0,
                        outer_angle: 1.25,
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    Transform::from_xyz(x, 4.8, z).looking_at(Vec3::new(x, 0.0, z), Vec3::X),
                    ShadowLight { rank },
                    DespawnOnExit(state),
                ));
            }
            index += 1;
        }
    }
    let panel_entity = spawn_static(commands, meshes, panels, lib.light_panel.clone(), state);
    commands.entity(panel_entity).insert(NotShadowCaster);

    // Admin-Konsole vor den Racks (Free-Build): Monitor blickt zur Hallenmitte.
    spawn_admin_desk(
        commands,
        meshes,
        lib,
        Vec3::new(3.6, 0.0, 4.6),
        0.0,
        lib.steel_grey.clone(),
        state,
    );

    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.9, 1.0),
        brightness: 120.0,
        ..default()
    });
}

/// Die Zwischenstufen zwischen Keller und Datacenter-Halle teilen sich einen Generator.
struct PlainRoom {
    size: Vec3,
    warehouse: bool,
    /// Raster der Deckenpanele (x- und z-Positionen).
    panels_x: &'static [f32],
    panels_z: &'static [f32],
    light_intensity: f32,
    light_range: f32,
    desk: Vec3,
    ambient: f32,
}

const SERVER_ROOM: PlainRoom = PlainRoom {
    size: Vec3::new(10.0, 2.8, 7.0),
    warehouse: false,
    panels_x: &[-2.5, 2.5],
    panels_z: &[-2.0, 0.0, 2.0],
    light_intensity: 150_000.0,
    light_range: 9.0,
    desk: Vec3::new(3.6, 0.0, -2.9),
    ambient: 70.0,
};

const WAREHOUSE: PlainRoom = PlainRoom {
    size: Vec3::new(16.0, 3.6, 11.0),
    warehouse: true,
    panels_x: &[-5.5, -1.8, 1.8, 5.5],
    panels_z: &[-3.6, 0.0, 3.6],
    light_intensity: 300_000.0,
    light_range: 12.0,
    desk: Vec3::new(6.2, 0.0, -4.9),
    ambient: 90.0,
};

fn spawn_plain_room(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    room: &PlainRoom,
    spots: &[FloorSpot],
    state: AppState,
) {
    let size = room.size;
    let (hx, hz, h) = (size.x * 0.5, size.z * 0.5, size.y);
    room_shell(
        commands,
        meshes,
        size,
        if room.warehouse { (lib.concrete.clone(), 0.5) } else { (lib.raised_floor.clone(), 1.0 / 1.2) },
        (lib.hall_wall.clone(), 1.0 / 3.3),
        (lib.ceiling_dark.clone(), 1.0 / 3.0),
        state,
    );

    // Bodenmarkierung um die Stellplätze.
    let mut markings = MeshBuilder::new();
    for spot in spots {
        spot_outline(&mut markings, spot, Vec2::new(0.72, 1.1), 0.02);
    }
    spawn_static(commands, meshes, markings, lib.floor_marking.clone(), state);

    // Sockelleiste und Warnstreifen rundum.
    let mut skirting = MeshBuilder::new();
    let mut stripe = MeshBuilder::new();
    for (center, extent) in [
        (Vec3::new(0.0, 0.0, -hz + 0.02), Vec3::new(size.x, 1.0, 0.04)),
        (Vec3::new(0.0, 0.0, hz - 0.02), Vec3::new(size.x, 1.0, 0.04)),
        (Vec3::new(-hx + 0.02, 0.0, 0.0), Vec3::new(0.04, 1.0, size.z)),
        (Vec3::new(hx - 0.02, 0.0, 0.0), Vec3::new(0.04, 1.0, size.z)),
    ] {
        skirting.cuboid(center + Vec3::Y * 0.08, extent * Vec3::new(1.0, 0.16, 1.0));
        let widen = if extent.x > extent.z { Vec3::new(0.0, 0.0, 0.012) } else { Vec3::new(0.012, 0.0, 0.0) };
        stripe.cuboid(center + Vec3::Y * 0.2, extent * Vec3::new(1.0, 0.05, 1.0) + widen);
    }
    spawn_static(commands, meshes, skirting, lib.powder_black.clone(), state);
    spawn_static(commands, meshes, stripe, lib.tape_yellow.clone(), state);

    // Kabeltrassen über den Rack-Reihen und Kalt-/Warmgang dazwischen.
    let mut rows: Vec<f32> = Vec::new();
    for spot in spots {
        if !rows.iter().any(|z| (z - spot.position.z).abs() < 0.01) {
            rows.push(spot.position.z);
        }
    }
    let x_min = spots.iter().map(|s| s.position.x).fold(f32::MAX, f32::min);
    let x_max = spots.iter().map(|s| s.position.x).fold(f32::MIN, f32::max);
    let (row_x, row_len) = ((x_min + x_max) * 0.5, x_max - x_min + 1.0);
    let mut trays = MeshBuilder::new();
    for z in &rows {
        trays.cuboid(Vec3::new(row_x, h - 0.3, *z), Vec3::new(row_len, 0.06, 0.3));
        for x in [x_min, row_x, x_max] {
            trays.cuboid(Vec3::new(x, h - 0.15, *z), Vec3::new(0.03, 0.3, 0.03));
        }
    }
    spawn_static(commands, meshes, trays, lib.steel_grey.clone(), state);
    if let [a, b] = rows[..] {
        let mut aisle = MeshBuilder::new();
        aisle.cuboid(Vec3::new(row_x, 0.003, (a + b) * 0.5), Vec3::new(row_len, 0.002, (b - a).abs() - 1.0));
        let entity = spawn_static(commands, meshes, aisle, lib.aisle_cold.clone(), state);
        commands
            .entity(entity)
            .remove::<RtGeometry>()
            .insert((NotShadowCaster, crate::graphics::RasterOnly));
    }

    // Lüftungskanal und rote Löschleitung unter der Decke.
    let mut ducts = MeshBuilder::new();
    ducts.cuboid(Vec3::new(0.0, h - 0.22, hz - 0.5), Vec3::new(size.x - 0.6, 0.3, 0.5));
    spawn_static(commands, meshes, ducts, lib.duct.clone(), state);
    let mut pipe = MeshBuilder::new();
    pipe.cylinder(
        Affine3A::from_rotation_translation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(0.0, h - 0.08, -hz + 0.12),
        ),
        0.04,
        size.x - 0.4,
        14,
    );
    spawn_static(commands, meshes, pipe, lib.red_paint.clone(), state);

    // Notausgang-Tür an der +X-Wand mit Leuchte, Feuerlöscher daneben.
    let door_x = hx - 0.03;
    let mut frame = MeshBuilder::new();
    frame.cuboid(Vec3::new(door_x, 1.05, 0.0), Vec3::new(0.06, 2.1, 1.1));
    spawn_static(commands, meshes, frame, lib.powder_black.clone(), state);
    let mut leaf = MeshBuilder::new();
    leaf.cuboid(Vec3::new(door_x - 0.03, 1.0, 0.0), Vec3::new(0.05, 2.0, 0.95));
    spawn_static(commands, meshes, leaf, lib.steel_grey.clone(), state);
    let mut sign = MeshBuilder::new();
    sign.cuboid(Vec3::new(door_x - 0.03, 2.3_f32.min(h - 0.3), 0.0), Vec3::new(0.04, 0.2, 0.5));
    commands.spawn((
        Name::new("Notausgang-Leuchte"),
        Mesh3d(meshes.add(sign.build())),
        MeshMaterial3d(lib.exit_green.clone()),
        Transform::default(),
        NotShadowCaster,
        DespawnOnExit(state),
    ));
    let mut extinguisher = MeshBuilder::new();
    extinguisher.cylinder(Affine3A::from_translation(Vec3::new(hx - 0.15, 0.85, 1.0)), 0.075, 0.42, 14);
    spawn_static(commands, meshes, extinguisher, lib.red_paint.clone(), state);

    // Leuchtpanele an der Decke + Licht darunter.
    let mut panels = MeshBuilder::new();
    let mut index = 0;
    for &x in room.panels_x {
        for &z in room.panels_z {
            panels.cuboid(Vec3::new(x, h - 0.03, z), Vec3::new(1.2, 0.03, 0.6));
            let rank = shadow_rank(index);
            let color = Color::srgb(0.95, 0.97, 1.0);
            let at = Vec3::new(x, h - 0.2, z);
            if rank == 0 {
                commands.spawn((
                    PointLight {
                        color,
                        intensity: room.light_intensity,
                        range: room.light_range,
                        radius: 0.3,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(at),
                    DespawnOnExit(state),
                ));
            } else {
                commands.spawn((
                    SpotLight {
                        color,
                        intensity: room.light_intensity,
                        range: room.light_range,
                        radius: 0.3,
                        inner_angle: 1.0,
                        outer_angle: 1.25,
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    Transform::from_translation(at).looking_at(Vec3::new(x, 0.0, z), Vec3::X),
                    ShadowLight { rank },
                    DespawnOnExit(state),
                ));
            }
            index += 1;
        }
    }
    let panel_entity = spawn_static(commands, meshes, panels, lib.light_panel.clone(), state);
    commands.entity(panel_entity).insert(NotShadowCaster);

    // Admin-Konsole mit VM-Monitor.
    spawn_admin_desk(
        commands,
        meshes,
        lib,
        room.desk,
        0.0,
        if room.warehouse { lib.steel_grey.clone() } else { lib.wood.clone() },
        state,
    );

    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.8, 0.86, 1.0),
        brightness: room.ambient,
        ..default()
    });
}

/// Ausstattung der Halle: Sockelleiste mit Warnstreifen, Wandpfeiler, Notausgang-Tür, Lüftungs-
/// und Löschleitungen unter der Decke, Feuerlöscher sowie farbig markierte Kalt-/Warmgänge.
fn spawn_hall_details(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    size: Vec3,
    state: AppState,
) {
    let (hx, hz, h) = (size.x * 0.5, size.z * 0.5, size.y);

    // Sockelleiste und gelber Warnstreifen rundum.
    let mut skirting = MeshBuilder::new();
    let mut stripe = MeshBuilder::new();
    for (center, extent) in [
        (Vec3::new(0.0, 0.0, -hz + 0.02), Vec3::new(size.x, 1.0, 0.04)),
        (Vec3::new(0.0, 0.0, hz - 0.02), Vec3::new(size.x, 1.0, 0.04)),
        (Vec3::new(-hx + 0.02, 0.0, 0.0), Vec3::new(0.04, 1.0, size.z)),
        (Vec3::new(hx - 0.02, 0.0, 0.0), Vec3::new(0.04, 1.0, size.z)),
    ] {
        skirting.cuboid(center + Vec3::Y * 0.08, extent * Vec3::new(1.0, 0.16, 1.0) + Vec3::new(0.0, 0.0, 0.0));
        let widen = if extent.x > extent.z { Vec3::new(0.0, 0.0, 0.012) } else { Vec3::new(0.012, 0.0, 0.0) };
        stripe.cuboid(center + Vec3::Y * 0.2, extent * Vec3::new(1.0, 0.05, 1.0) + widen);
    }
    spawn_static(commands, meshes, skirting, lib.powder_black.clone(), state);
    spawn_static(commands, meshes, stripe, lib.tape_yellow.clone(), state);

    // Wandpfeiler im Abstand von 6 m (Raster der Halle) mit dunklem Kopfstück.
    let mut pilasters = MeshBuilder::new().with_uv_scale(1.0 / 3.3);
    let mut caps = MeshBuilder::new();
    for z in [-6.0, 0.0, 6.0] {
        for sx in [-1.0, 1.0] {
            pilasters.cuboid(Vec3::new(sx * (hx - 0.15), h * 0.5, z), Vec3::new(0.30, h, 0.50));
            caps.cuboid(Vec3::new(sx * (hx - 0.16), h - 0.06, z), Vec3::new(0.34, 0.12, 0.56));
        }
    }
    for x in [-8.0, -4.0, 4.0, 8.0] {
        for sz in [-1.0, 1.0] {
            pilasters.cuboid(Vec3::new(x, h * 0.5, sz * (hz - 0.15)), Vec3::new(0.50, h, 0.30));
            caps.cuboid(Vec3::new(x, h - 0.06, sz * (hz - 0.16)), Vec3::new(0.56, 0.12, 0.34));
        }
    }
    spawn_static(commands, meshes, pilasters, lib.hall_wall.clone(), state);
    spawn_static(commands, meshes, caps, lib.powder_black.clone(), state);

    // Doppeltür an der +X-Wand (z = -3) mit Notausgang-Leuchte.
    let door_x = hx - 0.03;
    let mut frame = MeshBuilder::new();
    frame.cuboid(Vec3::new(door_x, 1.1, -3.0), Vec3::new(0.06, 2.3, 2.0));
    let mut leaves = MeshBuilder::new();
    for dz in [-0.47, 0.47] {
        leaves.cuboid(Vec3::new(door_x - 0.025, 1.05, -3.0 + dz), Vec3::new(0.05, 2.1, 0.9));
    }
    let mut handles = MeshBuilder::new();
    for dz in [-0.1, 0.1] {
        handles.cuboid(Vec3::new(door_x - 0.08, 1.0, -3.0 + dz), Vec3::new(0.03, 0.9, 0.03));
    }
    let mut glass = MeshBuilder::new();
    for dz in [-0.47, 0.47] {
        glass.cuboid(Vec3::new(door_x - 0.055, 1.55, -3.0 + dz), Vec3::new(0.01, 0.6, 0.4));
    }
    spawn_static(commands, meshes, frame, lib.powder_black.clone(), state);
    spawn_static(commands, meshes, leaves, lib.steel_grey.clone(), state);
    spawn_static(commands, meshes, handles, lib.bare_metal.clone(), state);
    spawn_static(commands, meshes, glass, lib.glass_dark.clone(), state);
    // Notausgang-Leuchte: bewusst nicht im Raytracing-Modell (kleine Lichtquelle, würde Samples
    // von den Deckenlampen abziehen).
    let mut sign = MeshBuilder::new();
    sign.cuboid(Vec3::new(door_x - 0.03, 2.55, -3.0), Vec3::new(0.04, 0.22, 0.6));
    commands.spawn((
        Name::new("Notausgang-Leuchte"),
        Mesh3d(meshes.add(sign.build())),
        MeshMaterial3d(lib.exit_green.clone()),
        Transform::default(),
        NotShadowCaster,
        DespawnOnExit(state),
    ));

    // Lüftungskanäle und Löschleitung unter der Decke samt Aufhängung.
    let mut ducts = MeshBuilder::new();
    let mut hangers = MeshBuilder::new();
    for (z, y, w, hh) in [(-8.1, 4.45, 0.7, 0.5), (7.9, 4.35, 0.6, 0.45)] {
        ducts.cuboid(Vec3::new(0.0, y, z), Vec3::new(size.x - 0.6, hh, w));
        for k in -3..=3 {
            let x = k as f32 * 3.6;
            // Flanschring und Hängestab.
            ducts.cuboid(Vec3::new(x, y, z), Vec3::new(0.06, hh + 0.05, w + 0.05));
            hangers.cuboid(Vec3::new(x + 1.8, (y + hh * 0.5 + h) * 0.5, z), Vec3::new(0.02, h - y - hh * 0.5, 0.02));
        }
    }
    spawn_static(commands, meshes, ducts, lib.duct.clone(), state);
    spawn_static(commands, meshes, hangers, lib.steel_grey.clone(), state);
    let mut pipe = MeshBuilder::new();
    pipe.cylinder(
        Affine3A::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(0.0, 4.72, -8.7)),
        0.045,
        size.x - 0.4,
        14,
    );
    pipe.cylinder(
        Affine3A::from_rotation_translation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(-11.7, 4.72, 0.0)),
        0.045,
        size.z - 0.4,
        14,
    );
    spawn_static(commands, meshes, pipe, lib.red_paint.clone(), state);

    // Feuerlöscher an den Pfeilern neben der Tür und an der Rückwand.
    let mut extinguishers = MeshBuilder::new();
    let mut heads = MeshBuilder::new();
    for (x, z) in [(hx - 0.34, -5.6), (-hx + 0.34, -0.55), (-4.35, hz - 0.2)] {
        extinguishers.cylinder(Affine3A::from_translation(Vec3::new(x, 0.85, z)), 0.075, 0.42, 14);
        heads.cuboid(Vec3::new(x, 1.1, z), Vec3::new(0.05, 0.06, 0.05));
        heads.cuboid(Vec3::new(x, 1.45, z), Vec3::new(0.34, 0.26, 0.02));
    }
    spawn_static(commands, meshes, extinguishers, lib.red_paint.clone(), state);
    spawn_static(commands, meshes, heads, lib.powder_black.clone(), state);

    // Kaltgang (blau) und Warmgang (orange) als dezente Bodenmarkierung.
    for (z_center, depth, material) in [(-4.3, 1.5, lib.aisle_cold.clone()), (-0.2, 1.5, lib.aisle_hot.clone())] {
        let mut aisle = MeshBuilder::new();
        aisle.cuboid(Vec3::new(-2.6, 0.003, z_center), Vec3::new(6.4, 0.002, depth));
        let entity = spawn_static(commands, meshes, aisle, material, state);
        commands
            .entity(entity)
            .remove::<RtGeometry>()
            .insert((NotShadowCaster, crate::graphics::RasterOnly));
    }
}

/// Höhe der Tischplatte (Oberkante) über dem Boden.
pub const BENCH_TOP_Y: f32 = 0.90;

/// Arbeitstisch zum Bestücken der Rackserver: Stahlrahmen, Holzplatte, Ablageboden und eine
/// Arbeitslampe. Platte 1,3 m × 0,75 m; das Gehäuse liegt mittig auf der Platte.
pub fn spawn_bench(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    bench: &FloorSpot,
    state: AppState,
) {
    let root = commands
        .spawn((
            Name::new("Arbeitstisch"),
            bench.transform(),
            Visibility::default(),
            DespawnOnExit(state),
        ))
        .id();
    let add = |commands: &mut Commands, meshes: &mut Assets<Mesh>, b: MeshBuilder, mat: Handle<StandardMaterial>| {
        commands
            .spawn((
                Mesh3d(meshes.add(b.build_rt())),
                MeshMaterial3d(mat),
                Transform::default(),
                RtGeometry,
                ChildOf(root),
            ))
            .id()
    };

    let (hx, hz) = (0.65, 0.375);
    // Holzplatte mit Stahlkante.
    let mut top = MeshBuilder::new().with_uv_scale(1.5);
    top.cuboid(Vec3::new(0.0, BENCH_TOP_Y - 0.02, 0.0), Vec3::new(hx * 2.0, 0.04, hz * 2.0));
    add(commands, meshes, top, lib.wood.clone());

    let mut steel = MeshBuilder::new();
    // Beine + Querstreben + Ablageboden.
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            steel.cuboid(
                Vec3::new(sx * (hx - 0.03), (BENCH_TOP_Y - 0.04) * 0.5, sz * (hz - 0.03)),
                Vec3::new(0.05, BENCH_TOP_Y - 0.04, 0.05),
            );
        }
        steel.cuboid(Vec3::new(sx * (hx - 0.03), 0.25, 0.0), Vec3::new(0.03, 0.03, hz * 2.0 - 0.06));
    }
    for sz in [-1.0, 1.0] {
        steel.cuboid(Vec3::new(0.0, 0.25, sz * (hz - 0.03)), Vec3::new(hx * 2.0 - 0.06, 0.03, 0.03));
        steel.cuboid(Vec3::new(0.0, BENCH_TOP_Y - 0.055, sz * (hz - 0.03)), Vec3::new(hx * 2.0 - 0.06, 0.03, 0.03));
    }
    steel.cuboid(Vec3::new(0.0, 0.265, 0.0), Vec3::new(hx * 2.0 - 0.1, 0.012, hz * 2.0 - 0.1));
    // Rückwand-Lochblech mit Haltern für die Lampe.
    steel.cuboid(Vec3::new(0.0, BENCH_TOP_Y + 0.35, -hz + 0.01), Vec3::new(hx * 2.0 - 0.1, 0.7, 0.012));
    add(commands, meshes, steel, lib.steel_grey.clone());

    // Arbeitslampe am Lochblech.
    let mut arm = MeshBuilder::new();
    arm.cuboid(Vec3::new(0.0, BENCH_TOP_Y + 0.72, -hz + 0.12), Vec3::new(0.02, 0.02, 0.22));
    add(commands, meshes, arm, lib.plastic_black.clone());
    commands.spawn((
        Mesh3d(meshes.add(rt_mesh(Mesh::from(Cuboid::new(0.28, 0.02, 0.08))))),
        MeshMaterial3d(lib.lamp_warm.clone()),
        Transform::from_xyz(0.0, BENCH_TOP_Y + 0.70, -hz + 0.25),
        RtGeometry,
        NotShadowCaster,
        ChildOf(root),
    ));
    commands.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.86, 0.66),
            intensity: 35_000.0,
            range: 6.0,
            radius: 0.1,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.0, BENCH_TOP_Y + 0.62, -hz + 0.28),
        ChildOf(root),
    ));
}

/// Mesh für Raytracing vorbereiten (Tangenten; Solari verlangt sie).
fn rt_mesh(mesh: Mesh) -> Mesh {
    match mesh.clone().with_generated_tangents() {
        Ok(m) => m,
        Err(_) => mesh,
    }
}

/// Lichterkette im Keller: zwei durchhängende Girlanden mit warm leuchtenden Birnchen an der
/// Rück- und der linken Wand. Leuchtende Meshes sind im Raytracing-Modus echte Lichtquellen
/// (weiche, warme Lichtinseln); im Raster-Modus glühen sie über Bloom.
fn spawn_fairy_lights(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &MaterialLibrary,
    state: AppState,
) {
    // Alle Birnchen in EINEM Mesh: Solari behandelt jedes leuchtende Mesh als eigene Lichtquelle
    // und verteilt die Samples gleichmäßig – 27 Einzel-Birnchen würden die Hauptlampe verrauschen.
    let mut bulbs = MeshBuilder::new();
    let mut wire = MeshBuilder::new();
    // (Start, Ende) je Girlande; Durchhang als Parabel.
    let strings = [
        (Vec3::new(-3.85, 2.30, -2.93), Vec3::new(3.85, 2.30, -2.93), 17),
        (Vec3::new(-3.93, 2.30, -2.70), Vec3::new(-3.93, 2.30, 2.80), 12),
    ];
    for (a, b, count) in strings {
        let mut previous = a;
        for i in 0..=count {
            let u = i as f32 / count as f32;
            let sag = -0.32 * 4.0 * u * (1.0 - u);
            let p = a.lerp(b, u) + Vec3::Y * sag;
            // Kabelstück zwischen den Birnchen.
            let mid = (previous + p) * 0.5;
            let len = previous.distance(p).max(0.001);
            let dir = (p - previous).normalize_or(Vec3::X);
            wire.cuboid_affine(
                Affine3A::from_rotation_translation(Quat::from_rotation_arc(Vec3::X, dir), mid),
                Vec3::new(len, 0.006, 0.006),
            );
            previous = p;
            if i > 0 && i < count {
                bulbs.ring(Affine3A::from_translation(p - Vec3::Y * 0.02), 0.0, 0.02, 0.03, 8);
            }
        }
    }
    commands.spawn((
        Name::new("Lichterkette"),
        Mesh3d(meshes.add(bulbs.build_rt())),
        MeshMaterial3d(lib.fairy.clone()),
        Transform::default(),
        RtGeometry,
        NotShadowCaster,
        DespawnOnExit(state),
    ));
    commands.spawn((
        Mesh3d(meshes.add(wire.build_rt())),
        MeshMaterial3d(lib.plastic_black.clone()),
        Transform::default(),
        NotShadowCaster,
        DespawnOnExit(state),
    ));
}
