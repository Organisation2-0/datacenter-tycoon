//! First-Person-Kamera mit Fokus-Zoom auf Rack-Einschübe.
//!
//! Steuerung:
//! * **Rechte Maustaste halten** – Maus-Look (Cursor wird gefangen)
//! * **WASD / Pfeiltasten** – Bewegen, **Leertaste / Strg** – hoch / runter, **Shift** – schneller
//! * **Mausrad** – Zoom (Sichtfeld)
//! * **F** – Kamera fliegt sanft vor den anvisierten Einschub / das Rack

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use super::placement::HoverTarget;
use super::world::{Socket, SocketKind};
use crate::core::session::ActiveSession;
use crate::procedural::environment::room_bounds;
use crate::ui::PointerOverUi;

const MOUSE_SENSITIVITY: f32 = 0.0022;
const WALK_SPEED: f32 = 2.2;
const SPRINT_FACTOR: f32 = 2.5;
const MIN_FOV: f32 = 0.30; // ~17°
const MAX_FOV: f32 = 1.05; // ~60°

#[derive(Component, Debug)]
pub struct PlayerCamera {
    pub yaw: f32,
    pub pitch: f32,
    /// Maus-Look aktiv (rechte Maustaste gehalten)?
    pub look_active: bool,
    /// Ziel einer laufenden Fokus-Fahrt.
    focus: Option<Transform>,
    target_fov: f32,
}

impl Default for PlayerCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            look_active: false,
            focus: None,
            target_fov: MAX_FOV,
        }
    }
}

impl PlayerCamera {
    /// Yaw/Pitch aus einer gegebenen Rotation übernehmen (z. B. beim Laden).
    pub fn sync_from_transform(&mut self, transform: &Transform) {
        let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
        self.yaw = yaw;
        self.pitch = pitch;
        self.focus = None;
        self.target_fov = MAX_FOV;
    }

    /// Aktuelles Ziel-Sichtfeld (Zoom).
    pub fn target_fov(&self) -> f32 {
        self.target_fov
    }

    /// Kamera sanft an eine Zielposition fahren (z. B. vor den VM-Monitor).
    pub fn focus_on(&mut self, target: Transform, fov: f32) {
        self.focus = Some(target);
        self.target_fov = fov.clamp(MIN_FOV, MAX_FOV);
    }

    fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
}

/// Maus-Look an/aus mit der rechten Maustaste; fängt bzw. befreit den Cursor.
pub fn toggle_mouse_look(
    mouse: Res<ButtonInput<MouseButton>>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera: Single<&mut PlayerCamera>,
) {
    if mouse.just_pressed(MouseButton::Right) {
        camera.look_active = true;
        cursor.visible = false;
        // Windows unterstützt kein echtes "Locked"; "Confined" + Rohdaten der Maus genügt.
        cursor.grab_mode = if cfg!(target_os = "windows") {
            CursorGrabMode::Confined
        } else {
            CursorGrabMode::Locked
        };
    }
    if mouse.just_released(MouseButton::Right) {
        camera.look_active = false;
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }
}

/// Gibt den Cursor frei, z. B. beim Verlassen des Spiels ins Hauptmenü.
pub fn release_cursor(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera: Single<&mut PlayerCamera>,
) {
    camera.look_active = false;
    cursor.visible = true;
    cursor.grab_mode = CursorGrabMode::None;
}

#[allow(clippy::too_many_arguments)]
pub fn move_camera(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    pointer_over_ui: Res<PointerOverUi>,
    hover: Res<HoverTarget>,
    sockets: Query<(&Socket, &GlobalTransform)>,
    session: ActiveSession,
    profile: Res<crate::persistence::ActiveProfile>,
    camera: Single<(&mut Transform, &mut PlayerCamera, &mut Projection)>,
) {
    let settings = &profile.0.settings;
    let (mut transform, mut cam, mut projection) = camera.into_inner();
    let dt = time.delta_secs().min(0.1);

    // --- Blickrichtung --------------------------------------------------------------------
    if cam.look_active && mouse_motion.delta != Vec2::ZERO {
        cam.focus = None;
        let sensitivity = MOUSE_SENSITIVITY * settings.mouse_sensitivity;
        let y_sign = if settings.invert_y { -1.0 } else { 1.0 };
        cam.yaw -= mouse_motion.delta.x * sensitivity;
        cam.pitch = (cam.pitch - y_sign * mouse_motion.delta.y * sensitivity).clamp(-1.5, 1.5);
    }

    // --- Bewegung (horizontal entlang der Blickrichtung) -----------------------------------
    let mut input = Vec3::ZERO;
    if binds.pressed(&keys, crate::controls::Bind::Forward) || keys.pressed(KeyCode::ArrowUp) {
        input.z -= 1.0;
    }
    if binds.pressed(&keys, crate::controls::Bind::Back) || keys.pressed(KeyCode::ArrowDown) {
        input.z += 1.0;
    }
    if binds.pressed(&keys, crate::controls::Bind::Left) || keys.pressed(KeyCode::ArrowLeft) {
        input.x -= 1.0;
    }
    if binds.pressed(&keys, crate::controls::Bind::Right) || keys.pressed(KeyCode::ArrowRight) {
        input.x += 1.0;
    }
    if binds.pressed(&keys, crate::controls::Bind::Up) {
        input.y += 1.0;
    }
    if binds.pressed(&keys, crate::controls::Bind::Down) {
        input.y -= 1.0;
    }

    if input != Vec3::ZERO {
        cam.focus = None;
        let speed = if binds.pressed(&keys, crate::controls::Bind::Sprint) {
            WALK_SPEED * SPRINT_FACTOR * settings.move_speed
        } else {
            WALK_SPEED * settings.move_speed
        };
        let yaw_rot = Quat::from_rotation_y(cam.yaw);
        let planar = yaw_rot * Vec3::new(input.x, 0.0, input.z);
        let delta = planar.normalize_or_zero() + Vec3::Y * input.y;
        transform.translation += delta.normalize_or_zero() * speed * dt;
    }

    // --- Fokus-Zoom auf den anvisierten Socket ---------------------------------------------
    if binds.just_pressed(&keys, crate::controls::Bind::Focus)
        && let Some((socket, gt)) = hover.socket.and_then(|e| sockets.get(e).ok())
    {
        let center = gt.translation();
        let front = gt.affine().transform_vector3(Vec3::Z).normalize_or_zero();
        // (Abstand nach vorne, Höhe über dem Ziel, Sichtfeld) je nach Socket-Ebene.
        let (distance, height, fov) = match socket.kind {
            SocketKind::Floor { .. } => (1.9, 0.25, MAX_FOV),
            SocketKind::Bay { .. } => (0.55, 0.18, 0.8),
            // Tisch und Gehäuse-Steckplätze: schräg von oben, von der Seite des Spielers.
            SocketKind::Table { .. } => (0.85, 0.55, 0.85),
            SocketKind::Slot { .. } => (0.32, 0.30, 0.7),
        };
        let front = match socket.kind {
            SocketKind::Table { .. } | SocketKind::Slot { .. } => {
                (transform.translation - center).with_y(0.0).normalize_or(front)
            }
            _ => front,
        };
        let eye = center + front * distance + Vec3::Y * height;
        cam.focus = Some(Transform::from_translation(eye).looking_at(center, Vec3::Y));
        cam.target_fov = fov;
    }

    if let Some(target) = cam.focus {
        let t = 1.0 - (-6.0 * dt).exp();
        transform.translation = transform.translation.lerp(target.translation, t);
        transform.rotation = transform.rotation.slerp(target.rotation, t);
        let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
        cam.yaw = yaw;
        cam.pitch = pitch;
        if transform.translation.distance(target.translation) < 0.005 {
            cam.focus = None;
        }
    } else {
        transform.rotation = cam.rotation();
    }

    // --- Zoom (Mausrad, nicht über der UI) --------------------------------------------------
    if !pointer_over_ui.0 && mouse_scroll.delta.y != 0.0 {
        let lines = match mouse_scroll.unit {
            MouseScrollUnit::Line => mouse_scroll.delta.y,
            MouseScrollUnit::Pixel => mouse_scroll.delta.y / 40.0,
        };
        cam.target_fov = (cam.target_fov * (1.0 - lines * 0.1)).clamp(MIN_FOV, MAX_FOV);
    }
    if let Projection::Perspective(perspective) = projection.as_mut() {
        let t = 1.0 - (-10.0 * dt).exp();
        perspective.fov += (cam.target_fov - perspective.fov) * t;
    }

    // --- Raumgrenzen -----------------------------------------------------------------------
    if let Some(data) = session.get() {
        let bounds = room_bounds(data.environment);
        transform.translation = transform.translation.clamp(bounds.min, bounds.max);
    }
}
