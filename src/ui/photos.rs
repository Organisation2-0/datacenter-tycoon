//! Produktfotos für die Kleinanzeigen: Jedes Hardware-Modell wird einmal aus drei Blickwinkeln
//! „fotografiert“ (echte Szene mit den Spiel-Modellen, Studiobeleuchtung, eigene Kamera mit
//! Bild als Render-Ziel). Das passiert im Hauptmenü im Hintergrund – dort läuft noch kein
//! Raytracing, die Fotos sehen also immer gleich aus. Jede Anzeige zeigt die drei Fotos ihres
//! Modells in einer eigenen, zufälligen Reihenfolge.

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::AmbientLight;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::AppState;
use crate::core::catalog::ItemKind;
use crate::core::wear::Condition;
use crate::procedural::materials::MaterialLibrary;
use crate::procedural::visuals::{HardwareKit, spawn_item_visual};

/// Anzahl Fotos pro Modell.
pub const VIEWS: u8 = 3;
const WIDTH: u32 = 256;
const HEIGHT: u32 = 192;
/// Render-Ebene des Fotostudios (die Hauptkamera sieht nur Ebene 0).
const LAYER: usize = 1;
/// Weit weg vom Rest der Welt, damit der kurze erste Frame niemanden stört.
const ORIGIN: Vec3 = Vec3::new(0.0, -500.0, 0.0);
/// Frames, bis ein neu erzeugtes Modell Bounding-Boxen und Pipelines hat.
const SETTLE_FRAMES: u32 = 3;
/// Frames pro Foto (Pipelines können beim ersten Mal ein paar Frames brauchen).
const FRAMES_PER_VIEW: u32 = 4;

pub struct PhotosPlugin;

impl Plugin for PhotosPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Photos>()
            .add_systems(
                Update,
                run_studio
                    .run_if(in_state(AppState::MainMenu))
                    .run_if(resource_exists::<MaterialLibrary>)
                    .run_if(resource_exists::<crate::procedural::envmap::EnvMaps>),
            )
            .add_systems(OnExit(AppState::MainMenu), pause_studio);
    }
}

/// Markiert die Fotokamera (damit die Haupt-Kamera-Abfragen sie ignorieren).
#[derive(Component)]
pub struct PhotoCamera;

#[derive(Component)]
struct PhotoModel;

struct Job {
    kind: ItemKind,
    root: Entity,
    frame: u32,
    center: Vec3,
    radius: f32,
}

#[derive(Resource, Default)]
pub struct Photos {
    images: HashMap<(u16, u8), Handle<Image>>,
    ready: HashSet<(u16, u8)>,
    queue: Vec<ItemKind>,
    queued: bool,
    job: Option<Job>,
    camera: Option<Entity>,
    /// Zählt fertige Fotos hoch (damit Fenster sich neu aufbauen).
    pub version: u32,
}

impl Photos {
    /// Foto `view` (0..3) des Modells, sobald es fertig ist.
    pub fn get(&self, kind: ItemKind, view: u8) -> Option<Handle<Image>> {
        let key = (kind.0, view);
        self.ready.contains(&key).then(|| self.images[&key].clone())
    }

}

/// Zufällige, aber pro Anzeige feste Reihenfolge der drei Fotos.
pub fn photo_order(uid: u64) -> [u8; 3] {
    let mut order = [0u8, 1, 2];
    let mut h = uid.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa5a5_5a5a;
    for i in (1..order.len()).rev() {
        h = h.rotate_left(17).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        order.swap(i, (h >> 33) as usize % (i + 1));
    }
    order
}

/// Blickrichtung (vom Objekt zur Kamera) je Foto.
fn view_direction(view: u8) -> Vec3 {
    match view {
        0 => Vec3::new(-0.65, 0.50, 1.0),
        1 => Vec3::new(0.75, 0.40, 1.0),
        _ => Vec3::new(-0.45, 0.60, -1.0),
    }
    .normalize()
}

fn spawn_studio(commands: &mut Commands, env: &crate::procedural::envmap::EnvPair) -> Entity {
    let layers = RenderLayers::layer(LAYER);
    let camera = commands
        .spawn((
            Name::new("Fotostudio-Kamera"),
            PhotoCamera,
            Camera3d::default(),
            Camera {
                order: -10,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::srgb(0.80, 0.82, 0.84)),
                ..default()
            },
            // Die Spielmaterialien laufen je nach Grafikeinstellung (Reflexionen) im Deferred-Modus:
            // die Fotokamera braucht dann die passenden Prepässe (und kein MSAA).
            Msaa::Off,
            bevy::core_pipeline::prepass::DepthPrepass,
            bevy::core_pipeline::prepass::DeferredPrepass,
            Projection::Perspective(PerspectiveProjection {
                fov: 28f32.to_radians(),
                near: 0.004,
                far: 60.0,
                ..default()
            }),
            AmbientLight {
                color: Color::srgb(0.9, 0.93, 1.0),
                brightness: 250.0,
                ..default()
            },
            // Softbox-Umgebung: Metall bekommt weiche Spiegelungen statt schwarz zu bleiben.
            env.light(400.0),
            Transform::from_translation(ORIGIN + Vec3::new(0.0, 0.0, 2.0)),
            layers.clone(),
        ))
        .id();
    // Haupt- und Aufhelllicht hängen an der Kamera (gleiche Ausleuchtung in jedem Foto).
    for (illuminance, yaw, pitch, color) in [
        (9_000.0, 0.7, -0.75, Color::srgb(1.0, 0.97, 0.92)),
        (3_500.0, -0.9, -0.35, Color::srgb(0.85, 0.92, 1.0)),
    ] {
        commands.spawn((
            DirectionalLight {
                illuminance,
                color,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)),
            layers.clone(),
            ChildOf(camera),
        ));
    }
    camera
}

fn make_target(images: &mut Assets<Image>) -> Handle<Image> {
    // Standard-Nutzung (Main + Render): die Kamera liest die Bildgröße aus der Main-World.
    images.add(Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None))
}

#[allow(clippy::too_many_arguments)]
fn run_studio(
    mut commands: Commands,
    mut kit: HardwareKit,
    env: Res<crate::procedural::envmap::EnvMaps>,
    mut photos: ResMut<Photos>,
    mut images: ResMut<Assets<Image>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    bounds: Query<(Entity, &Aabb, &GlobalTransform)>,
    mut camera: Query<(&mut Transform, &mut Camera), With<PhotoCamera>>,
) {
    if !photos.queued {
        photos.queued = true;
        let mut kinds: Vec<ItemKind> = ItemKind::all().collect();
        // Abgearbeitet wird von hinten → niedrige Stufen (früh im Spiel sichtbar) zuletzt sortieren.
        kinds.sort_by_key(|a| std::cmp::Reverse((a.tier(), a.0)));
        photos.queue = kinds;
    }
    let cam_entity = match photos.camera {
        Some(e) => e,
        None => {
            let e = spawn_studio(&mut commands, &env.studio);
            photos.camera = Some(e);
            return;
        }
    };
    let Ok((mut cam_transform, mut cam)) = camera.get_mut(cam_entity) else {
        return; // Kamera wird gerade erst erzeugt.
    };

    // Neuen Auftrag starten.
    if photos.job.is_none() {
        let Some(kind) = photos.queue.pop() else {
            cam.is_active = false;
            return;
        };
        let root = commands
            .spawn((
                Name::new("Foto-Modell"),
                PhotoModel,
                Transform::from_translation(ORIGIN),
                Visibility::default(),
            ))
            .id();
        spawn_item_visual(&mut commands, &mut kit, root, kind, Condition::NEW);
        for view in 0..VIEWS {
            let handle = make_target(&mut images);
            photos.images.insert((kind.0, view), handle);
        }
        photos.job = Some(Job {
            kind,
            root,
            frame: 0,
            center: ORIGIN,
            radius: 0.5,
        });
        return;
    }

    let version = photos.version;
    let mut finished = None;
    let mut newly_ready = None;
    {
        let Photos {
            job: job_slot,
            images: image_map,
            ..
        } = &mut *photos;
        let Some(job) = job_slot.as_mut() else { return };
        job.frame += 1;

        // Frame 1: das Modell nur auf der Studio-Ebene sichtbar machen.
        if job.frame == 1 {
            for entity in children.iter_descendants(job.root) {
                commands.entity(entity).insert(RenderLayers::layer(LAYER));
            }
        }
        // Am Ende der Wartezeit: Größe des Modells bestimmen.
        if job.frame == SETTLE_FRAMES {
            let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for (entity, aabb, transform) in &bounds {
                if parents.root_ancestor(entity) != job.root {
                    continue;
                }
                let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
                for corner in 0..8u32 {
                    let sign = Vec3::new(
                        if corner & 1 == 0 { -1.0 } else { 1.0 },
                        if corner & 2 == 0 { -1.0 } else { 1.0 },
                        if corner & 4 == 0 { -1.0 } else { 1.0 },
                    );
                    let p = transform.transform_point(c + h * sign);
                    min = min.min(p);
                    max = max.max(p);
                }
            }
            if min.x <= max.x {
                job.center = (min + max) / 2.0;
                job.radius = ((max - min).length() / 2.0).max(0.02);
            }
        }
        if job.frame >= SETTLE_FRAMES {
            let local = job.frame - SETTLE_FRAMES;
            let view = (local / FRAMES_PER_VIEW) as u8;
            let sub = local % FRAMES_PER_VIEW;
            if view >= VIEWS {
                finished = Some(job.root);
            } else {
                if sub == 0 {
                    let dist = job.radius / (14f32.to_radians()).sin() * 0.80;
                    let position = job.center + view_direction(view) * dist;
                    *cam_transform = Transform::from_translation(position).looking_at(job.center, Vec3::Y);
                    cam.is_active = true;
                    commands.entity(cam_entity).insert(RenderTarget::Image(ImageRenderTarget {
                        handle: image_map[&(job.kind.0, view)].clone(),
                        scale_factor: 1.0,
                    }));
                }
                if sub == FRAMES_PER_VIEW - 1 {
                    newly_ready = Some((job.kind.0, view));
                }
            }
        }
    }
    if let Some(key) = newly_ready {
        photos.ready.insert(key);
        photos.version = version + 1;
    }
    if let Some(root) = finished {
        commands.entity(root).despawn();
        photos.job = None;
    }
}

/// Beim Verlassen des Menüs (Raytracing startet): Studio abbauen – Solari würde die
/// Studiolichter sonst als Lichtquellen der Spielszene behandeln – und laufenden Auftrag
/// neu beginnen lassen.
fn pause_studio(mut commands: Commands, mut photos: ResMut<Photos>) {
    if let Some(camera) = photos.camera.take() {
        commands.entity(camera).despawn();
    }
    if let Some(job) = photos.job.take() {
        commands.entity(job.root).despawn();
        let keys: Vec<_> = (0..VIEWS).map(|v| (job.kind.0, v)).collect();
        for key in keys {
            photos.ready.remove(&key);
        }
        photos.queue.push(job.kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_order_is_a_permutation_and_varies() {
        let mut seen = std::collections::HashSet::new();
        for uid in 0..200 {
            let mut order = photo_order(uid);
            assert_eq!(photo_order(uid), order, "stabil pro Anzeige");
            order.sort();
            assert_eq!(order, [0, 1, 2]);
            seen.insert(photo_order(uid));
        }
        assert!(seen.len() >= 4, "Reihenfolgen sollten gemischt sein");
    }
}
