//! Lebendige Hintergrund-Vorschau für das Hauptmenü.
//!
//! Hinter dem Menü steht eine echte, voll bestückte Datacenter-Halle (dieselben Generatoren wie im
//! Spiel). Eine Kamera fährt in mehreren Einstellungen durch die Halle, Lüfter drehen sich, die
//! LEDs der GPUs leuchten. Zwischen den Einstellungen wird kurz abgeblendet. Es läuft keine
//! Simulation – die Geräte werden hier nur "optisch" auf Betrieb gestellt.

use bevy::prelude::*;

use super::theme::{self, label};
use crate::AppState;
use crate::building::camera::PlayerCamera;
use crate::building::sandbox::{ReenterFreeBuild, ReenterTycoon, build_gpu_server, fill_hall};
use crate::core::catalog::ItemKind;
use crate::core::session::Installed;
use crate::core::wear::Condition;
use crate::building::world::spawn_rack;
use crate::core::session::{Environment, SessionData};
use crate::core::thermal::{CoolingUnit, GpuRuntime, ambient_temperature};
use crate::procedural::environment::spawn_environment;
use crate::procedural::visuals::HardwareKit;

pub struct ShowcasePlugin;

/// Steuerung von außen (PC-Benchmark): Kamerafahrt von vorn beginnen.
#[derive(Resource, Default)]
pub struct ShowcaseControl {
    pub restart: bool,
}

/// Gesamtlänge der Kamerafahrt in Sekunden (alle Einstellungen nacheinander).
pub const TOUR_SECONDS: f32 = SHOT_LEN * 4.0;

/// Markiert die Beschriftung unten rechts (der Benchmark blendet sie aus).
#[derive(Component)]
pub struct ShowcaseCaption;

impl Plugin for ShowcasePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Showcase>()
            .init_resource::<ShowcaseControl>()
            .add_systems(OnEnter(AppState::MainMenu), reset_showcase)
            // Erst im Update: beim allerersten Menüstart existiert die Materialbibliothek
            // beim OnEnter noch nicht.
            .add_systems(
                Update,
                (spawn_scene, spawn_overlay)
                    .chain()
                    .run_if(in_state(AppState::MainMenu).and_then(|s: Res<Showcase>| s.pending))
                    .run_if(resource_exists::<crate::procedural::materials::MaterialLibrary>),
            )
            .add_systems(
                Update,
                (drive_camera, animate_hardware, update_caption)
                    .run_if(in_state(AppState::MainMenu).and_then(|s: Res<Showcase>| s.active)),
            );
    }
}

/// Laufzeit-Zustand der Vorschau.
#[derive(Resource, Default)]
struct Showcase {
    /// Halle muss (noch) aufgebaut werden.
    pending: bool,
    /// Wurde die Halle aufgebaut? (Nicht beim kurzen Menü-Zwischenstopp von F5.)
    active: bool,
    /// Laufzeit in Sekunden seit Menüstart.
    clock: f32,
    /// Zuletzt angezeigte Einstellung.
    shown: Option<usize>,
}

/// Dauer einer Kameraeinstellung und Länge der Ab-/Aufblende (Sekunden).
const SHOT_LEN: f32 = 11.0;
const FADE: f32 = 1.0;

/// Eine Kamerafahrt: Start- und Endpose (Position, Blickziel).
struct ShotDef {
    title: &'static str,
    text: &'static str,
    from: (Vec3, Vec3),
    to: (Vec3, Vec3),
    fov_deg: f32,
}

fn shots() -> [ShotDef; 4] {
    [
        ShotDef {
            title: "Der Kaltgang",
            text: "Reihen voller GPU-Server, Switches und Lüftereinschübe – \
                   jedes Teil ein echtes Modell aus dem Katalog.",
            from: (Vec3::new(-9.5, 1.55, -4.3), Vec3::new(0.0, 1.35, -4.3)),
            to: (Vec3::new(-6.4, 1.5, -4.3), Vec3::new(0.0, 1.35, -4.3)),
            fov_deg: 62.0,
        },
        ShotDef {
            title: "Server im Detail",
            text: "Rackserver mit EPYC-Prozessoren, ECC-RAM, NVMe-Laufwerken \
                   und bis zu drei Rechenbeschleunigern.",
            from: (Vec3::new(-5.0, 0.55, -4.35), Vec3::new(-4.6, 0.55, -5.45)),
            to: (Vec3::new(-2.6, 1.15, -4.35), Vec3::new(-2.9, 1.15, -5.45)),
            fov_deg: 50.0,
        },
        ShotDef {
            title: "Die ganze Halle",
            text: "Vom rostigen Keller-Regal bis zum Hyperscale-Saal: \
                   Strom, Kühlung, Kabel und Verschleiß wollen verwaltet werden.",
            from: (Vec3::new(7.5, 3.6, 7.0), Vec3::new(-3.5, 1.1, -3.5)),
            to: (Vec3::new(5.0, 3.2, 8.0), Vec3::new(-4.5, 1.3, -3.0)),
            fov_deg: 64.0,
        },
        ShotDef {
            title: "Reihe für Reihe",
            text: "Jeder Einschub lässt sich ausziehen und bestücken – \
                   Mainboard, CPUs, RAM, Netzteile und Grafikkarten.",
            from: (Vec3::new(1.2, 1.35, -4.3), Vec3::new(-8.0, 1.25, -4.3)),
            to: (Vec3::new(-1.4, 1.65, -4.3), Vec3::new(-8.0, 1.25, -4.3)),
            fov_deg: 66.0,
        },
    ]
}

/// Racks, die in der Vorschau gebaut werden (pro Reihe die ersten fünf Stellplätze).
fn in_showcase(spot: usize) -> bool {
    spot % 8 < 5
}

fn reset_showcase(mut showcase: ResMut<Showcase>) {
    *showcase = Showcase {
        pending: true,
        ..default()
    };
}

fn spawn_scene(
    mut commands: Commands,
    mut kit: HardwareKit,
    reenter: Res<ReenterFreeBuild>,
    reenter_tycoon: Res<ReenterTycoon>,
    mut showcase: ResMut<Showcase>,
    mut camera: Query<&mut Projection, (With<Camera3d>, Without<crate::ui::photos::PhotoCamera>)>,
) {
    showcase.pending = false;
    // F5 im Free-Build springt nur für zwei Frames ins Menü – dafür keine Halle aufbauen.
    if reenter.0 || reenter_tycoon.0 {
        showcase.active = false;
        return;
    }
    showcase.active = true;

    let mut data = SessionData::new_free_build();
    fill_hall(&mut data);
    // Fülle die Racks weiter auf: mehr GPU-Server, oben eine USV.
    for spot in 0..data.spots.len() {
        if !in_showcase(spot) {
            continue;
        }
        for bay in 6..8 {
            let server = build_gpu_server(&mut data);
            if let Some(rack) = data.racks[spot].as_mut() {
                rack.bays[bay] = Some(server);
            }
        }
        let ups = Installed::new(data.new_item(ItemKind::by_id("ups_srt5k"), Condition::NEW));
        if let Some(rack) = data.racks[spot].as_mut() {
            rack.bays[8] = Some(ups);
        }
    }
    let state = AppState::MainMenu;
    spawn_environment(
        &mut commands,
        &mut kit.meshes,
        &kit.library,
        Environment::Hall,
        &data.spots,
        state,
    );
    let ambient = ambient_temperature(Environment::Hall);
    for (index, spot) in data.spots.iter().enumerate() {
        if !in_showcase(index) {
            continue;
        }
        if let Some(placed) = data.racks[index].as_ref() {
            spawn_rack(&mut commands, &mut kit, index, spot, placed, state, ambient);
        }
    }
    for mut projection in &mut camera {
        if let Projection::Perspective(p) = &mut *projection {
            p.fov = 62f32.to_radians();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Kamera & Hardware
// ---------------------------------------------------------------------------------------------

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn drive_camera(
    time: Res<Time>,
    mut showcase: ResMut<Showcase>,
    mut control: ResMut<ShowcaseControl>,
    camera: Single<(&mut Transform, &mut Projection), With<PlayerCamera>>,
    mut fade: Query<&mut BackgroundColor, With<FadeOverlay>>,
) {
    if control.restart {
        control.restart = false;
        showcase.clock = 0.0;
    }
    showcase.clock += time.delta_secs();
    let list = shots();
    let total = SHOT_LEN * list.len() as f32;
    let t = showcase.clock % total;
    let index = (t / SHOT_LEN) as usize;
    let local_s = t - index as f32 * SHOT_LEN;
    let shot = &list[index.min(list.len() - 1)];

    // Gleichmäßige Fahrt mit leichtem Ease-in/-out.
    let u = local_s / SHOT_LEN;
    let e = 0.5 * u + 0.5 * smooth(u);
    let pos = shot.from.0.lerp(shot.to.0, e);
    let look = shot.from.1.lerp(shot.to.1, e);
    let (mut transform, mut projection) = camera.into_inner();
    *transform = Transform::from_translation(pos).looking_at(look, Vec3::Y);
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = shot.fov_deg.to_radians();
    }

    // Ein-/Ausblenden durch Schwarz.
    let alpha = if local_s < FADE {
        1.0 - smooth(local_s / FADE)
    } else if local_s > SHOT_LEN - FADE {
        smooth((local_s - (SHOT_LEN - FADE)) / FADE)
    } else {
        0.0
    };
    for mut color in &mut fade {
        color.0 = Color::srgba(0.0, 0.0, 0.0, alpha);
    }
}

/// Stellt alle Geräte optisch auf "läuft": Lüfter drehen, LEDs zeigen schwankende Temperaturen.
fn animate_hardware(
    time: Res<Time>,
    mut gpus: Query<&mut GpuRuntime>,
    mut cooling: Query<&mut CoolingUnit>,
) {
    let t = time.elapsed_secs();
    for mut gpu in &mut gpus {
        let wave = 0.5 + 0.5 * (t * 0.35 + gpu.phase).sin();
        gpu.powered = true;
        gpu.computing = true;
        gpu.load = 0.35 + 0.6 * wave;
        gpu.temp_c = 44.0 + 36.0 * wave;
        gpu.fan_rpm = 1400.0 + 2200.0 * wave;
    }
    for mut unit in &mut cooling {
        unit.fan_rpm = 2600.0;
    }
}

// ---------------------------------------------------------------------------------------------
// Bildunterschrift
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
struct FadeOverlay;
#[derive(Component)]
struct CaptionTitle;
#[derive(Component)]
struct CaptionText;
/// Füllbalken der Einstellung `usize`.
#[derive(Component)]
struct ProgressFill(usize);

fn spawn_overlay(mut commands: Commands, showcase: Res<Showcase>) {
    if !showcase.active {
        return;
    }
    // Abblende liegt hinter dem Menü (negativer Z-Index), aber vor der 3D-Szene.
    commands.spawn((
        Name::new("Vorschau-Abblende"),
        FadeOverlay,
        DespawnOnExit(AppState::MainMenu),
        GlobalZIndex(-10),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 1.0)),
    ));

    let count = shots().len();
    commands
        .spawn((
            Name::new("Vorschau-Beschriftung"),
            ShowcaseCaption,
            DespawnOnExit(AppState::MainMenu),
            Node {
                position_type: PositionType::Absolute,
                right: px(56),
                bottom: px(44),
                width: px(460),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                padding: UiRect::axes(px(20), px(16)),
                border: UiRect::left(px(3)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.62)),
            BorderColor::all(theme::ACCENT),
        ))
        .with_children(|caption| {
            caption.spawn(label("LIVE-VORSCHAU", 13.0, theme::ACCENT));
            caption.spawn((CaptionTitle, label("", 26.0, theme::TEXT)));
            caption.spawn((CaptionText, label("", 15.0, theme::TEXT_DIM)));
            caption
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(6),
                    margin: UiRect::top(px(6)),
                    ..default()
                })
                .with_children(|bars| {
                    for i in 0..count {
                        bars.spawn((
                            Node {
                                flex_grow: 1.0,
                                height: px(3),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.18)),
                        ))
                        .with_children(|bar| {
                            bar.spawn((
                                ProgressFill(i),
                                Node {
                                    width: percent(0),
                                    height: percent(100),
                                    ..default()
                                },
                                BackgroundColor(theme::ACCENT),
                            ));
                        });
                    }
                });
        });
}

fn update_caption(
    mut showcase: ResMut<Showcase>,
    mut title: Query<&mut Text, (With<CaptionTitle>, Without<CaptionText>)>,
    mut text: Query<&mut Text, (With<CaptionText>, Without<CaptionTitle>)>,
    mut fills: Query<(&ProgressFill, &mut Node)>,
) {
    let list = shots();
    let total = SHOT_LEN * list.len() as f32;
    let t = showcase.clock % total;
    let index = ((t / SHOT_LEN) as usize).min(list.len() - 1);
    let progress = (t - index as f32 * SHOT_LEN) / SHOT_LEN;

    if showcase.shown != Some(index) {
        showcase.shown = Some(index);
        for mut t in &mut title {
            t.0 = list[index].title.to_string();
        }
        for mut t in &mut text {
            t.0 = list[index].text.to_string();
        }
    }
    for (fill, mut node) in &mut fills {
        let value = match fill.0.cmp(&index) {
            std::cmp::Ordering::Less => 100.0,
            std::cmp::Ordering::Equal => progress * 100.0,
            std::cmp::Ordering::Greater => 0.0,
        };
        node.width = percent(value);
    }
}
