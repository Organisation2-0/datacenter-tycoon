//! Getragene Teile: Was der Spieler in der Hand hält, ist auch als 3D-Objekt sichtbar und
//! schwebt vor der Kamera. Ein Rackserver wird samt Inhalt (Mainboard, GPUs, Netzteile …) und
//! drehenden Lüftern getragen.
//!
//! Animationen:
//! * **Aufnehmen:** Das Teil fliegt von seinem Platz (Tisch, Rack-Einschub, Slot) in die Hand.
//! * **Tragen:** Weiches Nachführen der Kamera (leichtes Schwingen beim Umsehen).
//! * **Ablegen:** Das Gehäuse erscheint am Ziel und gleitet ins Rack (Teleskopschienen) bzw.
//!   wird auf dem Tisch abgesetzt – siehe `world::Arrival`.

use bevy::prelude::*;

use super::placement::Held;
use crate::AppState;
use crate::core::catalog::Category;
use crate::procedural::visuals::{HardwareKit, spawn_static_visual};

/// Kamera-relative Handposition (rechts unten vor der Kamera), Meter.
const HAND_OFFSET: Vec3 = Vec3::new(0.16, -0.25, -0.82);
/// Wie schnell das Teil der Hand folgt (je größer, desto straffer).
const FOLLOW_RATE: f32 = 12.0;

/// Weltpose, von der das nächste getragene Teil losfliegt (gesetzt beim Aufnehmen).
#[derive(Resource, Default)]
pub struct CarryOrigin(pub Option<Transform>);

/// Aktuelle Weltpose des getragenen Teils (für die Ankunftsanimation beim Ablegen).
#[derive(Resource, Default)]
pub struct CarryPose(pub Option<Transform>);

/// Verwaltet die Entity des getragenen Teils.
#[derive(Resource, Default)]
pub struct Carried {
    entity: Option<Entity>,
    uid: u64,
}

#[derive(Component)]
pub struct CarriedRoot;

/// Zielpose der Hand in der Welt.
fn hand_pose(camera: &Transform, sway: Vec2) -> Transform {
    let rotation = camera.rotation
        * Quat::from_rotation_x(0.55 + sway.y)
        * Quat::from_rotation_y(std::f32::consts::PI + sway.x);
    Transform {
        translation: camera.translation + camera.rotation * HAND_OFFSET,
        rotation,
        scale: Vec3::ONE,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_carried(
    time: Res<Time>,
    held: Res<Held>,
    state: Res<State<AppState>>,
    camera: Single<&GlobalTransform, (With<Camera3d>, Without<crate::ui::photos::PhotoCamera>)>,
    mut origin: ResMut<CarryOrigin>,
    mut carried: ResMut<Carried>,
    mut pose: ResMut<CarryPose>,
    mut kit: HardwareKit,
    mut roots: Query<&mut Transform, With<CarriedRoot>>,
    mut commands: Commands,
    mut last_yaw: Local<f32>,
    mut sway: Local<Vec2>,
) {
    // Racks sind zu groß zum Tragen; alles andere wird in der Hand gezeigt.
    let wanted = held
        .0
        .as_ref()
        .filter(|h| h.item.kind.category() != Category::Rack);
    let cam = camera.compute_transform();

    // Schwingen beim Umsehen: Drehgeschwindigkeit um die Hochachse → leichtes Mitschwingen.
    let yaw = cam.rotation.to_euler(EulerRot::YXZ).0;
    let dyaw = (yaw - *last_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    *last_yaw = yaw;
    let dt = time.delta_secs().max(1e-4);
    let target_sway = Vec2::new((-dyaw / dt * 0.02).clamp(-0.25, 0.25), 0.0);
    *sway = sway.lerp(target_sway, (1.0 - (-8.0 * dt).exp()).clamp(0.0, 1.0));

    // Entity passend zum gehaltenen Teil anlegen bzw. abbauen.
    let needs_new = match (wanted, carried.entity) {
        (Some(h), Some(_)) => h.item.uid != carried.uid,
        (Some(_), None) => true,
        _ => false,
    };
    if wanted.is_none() || needs_new {
        if let Some(entity) = carried.entity.take() {
            commands.entity(entity).try_despawn();
        }
        pose.0 = None;
    }
    if let (Some(h), true) = (wanted, needs_new) {
        let start = origin.0.take().unwrap_or_else(|| hand_pose(&cam, Vec2::ZERO));
        let root = commands
            .spawn((
                Name::new("Getragenes Teil"),
                CarriedRoot,
                start,
                Visibility::default(),
                DespawnOnExit(*state.get()),
            ))
            .id();
        spawn_static_visual(&mut commands, &mut kit, root, h.item, &h.contents);
        carried.entity = Some(root);
        carried.uid = h.item.uid;
        pose.0 = Some(start);
    }

    // Der Hand folgen.
    if let Some(entity) = carried.entity
        && let Ok(mut transform) = roots.get_mut(entity)
    {
        let target = hand_pose(&cam, *sway);
        let k = (1.0 - (-FOLLOW_RATE * dt).exp()).clamp(0.0, 1.0);
        transform.translation = transform.translation.lerp(target.translation, k);
        transform.rotation = transform.rotation.slerp(target.rotation, k);
        pose.0 = Some(*transform);
    }
}
