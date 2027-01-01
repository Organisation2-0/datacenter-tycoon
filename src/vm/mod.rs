//! Virtuelle Maschinen: eigene `.iso`-Dateien in einer echten QEMU-VM booten und das Live-Bild
//! auf einem 3D-Monitor im Spiel anzeigen und bedienen.
//!
//! Ablauf:
//! 1. **I** – ISO-Datei wählen (nativer Datei-Dialog)
//! 2. **B** – VM starten/stoppen. RAM und CPU-Kerne kommen vom stärksten *laufenden* Server im
//!    Spiel (aus Sicherheitsgründen gedeckelt). Netzwerk bekommt die VM nur, wenn im Spiel ein
//!    Switch läuft.
//! 3. **Monitor anklicken** – Tastatur und Maus gehen an die VM; **F12** führt zurück ins Spiel.
//!
//! Verliert der Host-Server Strom (Stromausfall, Überlast, Kabel gezogen), stürzt die VM ab.
//!
//! Module: [`qemu`] (Prozess), [`vnc`] (RFB-Client), [`keymap`] (Tastencodes).

pub mod keymap;
pub mod qemu;
pub mod vnc;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::input::InputSystems;
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButtonInput, MouseWheel};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, TexelCopyBufferLayout, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;

use crate::building::cables::CableTool;
use crate::building::camera::PlayerCamera;
use crate::building::placement::Held;
use crate::core::power::{HostedBy, PowerGrid, PowerState, ServerHost};
use crate::core::thermal::{ResourceContribution, VmLoad};
use crate::procedural::materials::MaterialLibrary;
use crate::core::session::ActiveSession;
use crate::ui::hud::Toasts;
use crate::ui::theme::{self, label};
use crate::{AppState, InGame};
use qemu::{QemuProcess, VmConfig, find_qemu};
use vnc::{Outgoing, VncClient, VncStatus};

pub struct VmPlugin;

impl Plugin for VmPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<IsoSelection>()
            .init_resource::<IsoPicker>()
            .init_resource::<VmRuntime>()
            .init_resource::<VmControl>()
            .init_resource::<MonitorHover>()
            .insert_resource(VmSettings::from_env())
            .init_resource::<VmFrameSource>()
            .add_plugins(ExtractResourcePlugin::<VmFrameSource>::default())
            .add_systems(PreUpdate, capture_input.after(InputSystems))
            .add_systems(OnEnter(AppState::TycoonMode), spawn_banner)
            .add_systems(OnEnter(AppState::FreeBuildMode), spawn_banner)
            .add_systems(OnExit(InGame), shutdown_vm)
            .add_systems(
                Update,
                (
                    pick_iso,
                    toggle_vm,
                    watch_vm,
                    update_monitor_hover,
                    enter_control,
                    forward_input,
                    restore_camera_after_control,
                    update_screen,
                    update_banner,
                )
                    .chain()
                    .run_if(in_state(InGame)),
            );
        app.sub_app_mut(RenderApp).add_systems(
            Render,
            upload_vm_frame
                .in_set(RenderSystems::Prepare)
                .after(RenderSystems::PrepareAssets),
        );
    }
}

/// Bildschirm-Fläche (Einheits-Quad, per `Transform::scale` auf Größe gebracht), auf der das
/// VM-Bild erscheint.
#[derive(Component, Debug, Clone, Copy)]
pub struct VmScreen {
    /// Maximale Bildfläche innerhalb des Monitorgehäuses (m).
    pub max_size: Vec2,
}

/// Vom Spieler gewählte ISO-Datei.
#[derive(Resource, Default, Debug)]
pub struct IsoSelection {
    pub path: Option<PathBuf>,
}

impl IsoSelection {
    /// Anzeigetext für das HUD.
    pub fn label(&self) -> String {
        match &self.path {
            Some(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            None => "keine".to_string(),
        }
    }
}

/// Offener Datei-Dialog (läuft in einem eigenen Thread, damit das Spiel nicht einfriert).
#[derive(Resource, Default)]
struct IsoPicker(Mutex<Option<Receiver<Option<PathBuf>>>>);

/// Einstellungen (per Umgebungsvariablen anpassbar).
#[derive(Resource, Debug)]
pub struct VmSettings {
    pub qemu: Option<PathBuf>,
    /// Obergrenze für den VM-Arbeitsspeicher, unabhängig vom Spiel-Server (Host-Schutz).
    pub max_ram_mb: u32,
    pub max_cores: u32,
}

impl VmSettings {
    fn from_env() -> Self {
        let host_threads = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(4);
        Self {
            qemu: find_qemu(),
            max_ram_mb: std::env::var("DCT_VM_MAX_RAM_MB")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(4_096),
            max_cores: (host_threads.saturating_sub(2)).clamp(1, 16),
        }
    }
}

/// Laufende VM samt VNC-Verbindung und Bildschirm-Textur.
#[derive(Resource, Default)]
pub struct VmRuntime {
    process: Option<QemuProcess>,
    client: Option<VncClient>,
    /// Server-Entity, auf der die VM "läuft".
    host: Option<Entity>,
    config: Option<VmConfig>,
    image: Option<Handle<Image>>,
    material: Option<Handle<StandardMaterial>>,
    image_size: (u32, u32),
}

impl VmRuntime {
    pub fn running(&self) -> bool {
        self.process.is_some()
    }

    fn connected(&self) -> bool {
        self.client
            .as_ref()
            .is_some_and(|c| matches!(c.status(), VncStatus::Connected { .. }))
    }

    /// Statuszeile für das HUD.
    pub fn status_line(&self, iso: &IsoSelection, settings: &VmSettings) -> String {
        if settings.qemu.is_none() {
            return "VM: QEMU nicht gefunden".into();
        }
        match (&self.config, &self.client) {
            (Some(cfg), Some(client)) => {
                let state = match client.status() {
                    VncStatus::Connecting => "bootet".to_string(),
                    VncStatus::Connected { .. } => format!(
                        "läuft, {}×{}",
                        self.image_size.0, self.image_size.1
                    ),
                    VncStatus::Closed(_) => "getrennt".to_string(),
                };
                format!(
                    "VM: {} ({} Kerne, {} MB) – {state}",
                    iso.label(),
                    cfg.cores,
                    cfg.ram_mb
                )
            }
            _ => format!("VM: aus | ISO: {}", iso.label()),
        }
    }

    fn stop(&mut self) {
        self.client = None;
        if let Some(mut process) = self.process.take() {
            process.kill();
        }
        self.host = None;
        self.config = None;
    }
}

/// Steuerungsmodus: Eingaben gehen an die VM.
#[derive(Resource, Default)]
pub struct VmControl {
    pub active: bool,
    /// Kamerapose und Zoom vor dem Betreten der Steuerung – dorthin geht es beim Verlassen zurück.
    pub(crate) return_pose: Option<(Transform, f32)>,
    pressed: HashSet<(u32, Option<u32>)>,
    mask: u8,
    last_pointer: Option<(u16, u16)>,
}

/// Monitor unter dem Mauszeiger samt Bildkoordinate (0..1).
#[derive(Resource, Default)]
pub struct MonitorHover {
    pub screen: Option<Entity>,
    pub uv: Option<Vec2>,
}

#[derive(Component)]
struct ControlBanner;

// ---------------------------------------------------------------------------------------------
// Eingabe-Abfangen
// ---------------------------------------------------------------------------------------------

/// Im Steuerungsmodus sieht das Spiel keine Tasten/Maus mehr (nur die VM bekommt sie über die
/// Roh-Ereignisse). So reagieren WASD, Esc, K, … nicht im Spiel, während man in der VM tippt.
fn capture_input(
    control: Res<VmControl>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut motion: ResMut<AccumulatedMouseMotion>,
) {
    if control.active {
        keys.reset_all();
        mouse.reset_all();
        scroll.delta = Vec2::ZERO;
        motion.delta = Vec2::ZERO;
    }
}

// ---------------------------------------------------------------------------------------------
// ISO & Start/Stopp
// ---------------------------------------------------------------------------------------------

fn pick_iso(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    picker: Res<IsoPicker>,
    mut iso: ResMut<IsoSelection>,
    mut toasts: ResMut<Toasts>,
) {
    let Ok(mut pending) = picker.0.lock() else { return };

    if let Some(rx) = pending.as_ref() {
        match rx.try_recv() {
            Ok(Some(path)) => {
                toasts.push(format!(
                    "ISO gewählt: {} – B startet die VM.",
                    path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
                ));
                iso.path = Some(path);
                *pending = None;
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => *pending = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        return;
    }

    if binds.just_pressed(&keys, crate::controls::Bind::Iso) {
        let (tx, rx) = mpsc::channel();
        let start_dir = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|home| PathBuf::from(home).join("Downloads"));
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new()
                .set_title("ISO-Datei für die VM wählen")
                .add_filter("Disk-Images", &["iso", "img"]);
            if let Some(dir) = start_dir.filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            let _ = tx.send(dialog.pick_file());
        });
        *pending = Some(rx);
    }
}

/// Wählt den stärksten laufenden Server als VM-Host: (Entity, Kerne, RAM in GB).
fn best_host(
    servers: &Query<(Entity, &ServerHost, &PowerState)>,
    cpus: &Query<(&HostedBy, &ResourceContribution)>,
) -> Option<(Entity, u32, u32)> {
    servers
        .iter()
        .filter(|(_, host, state)| host.ready && state.powered())
        .map(|(entity, host, _)| {
            let cores: u32 = cpus
                .iter()
                .filter(|(h, _)| h.0 == entity)
                .map(|(_, r)| r.cores)
                .sum();
            (entity, cores, host.ram_gb)
        })
        .max_by_key(|(_, cores, ram)| (*cores, *ram))
}

#[allow(clippy::too_many_arguments)]
fn toggle_vm(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    iso: Res<IsoSelection>,
    settings: Res<VmSettings>,
    grid: Res<PowerGrid>,
    servers: Query<(Entity, &ServerHost, &PowerState)>,
    cpus: Query<(&HostedBy, &ResourceContribution)>,
    mut runtime: ResMut<VmRuntime>,
    mut toasts: ResMut<Toasts>,
    session: ActiveSession,
) {
    if !binds.just_pressed(&keys, crate::controls::Bind::Vm) {
        return;
    }
    if runtime.running() {
        runtime.stop();
        toasts.push("VM ausgeschaltet.");
        return;
    }
    if let Some(message) = session.locked(crate::core::progress::Feature::Vm) {
        toasts.push(message);
        return;
    }
    let Some(qemu) = settings.qemu.clone() else {
        toasts.push(
            "QEMU nicht gefunden – installieren (winget install SoftwareFreedomConservancy.QEMU) \
             oder Pfad per DCT_QEMU setzen.",
        );
        return;
    };
    let Some(iso_path) = iso.path.clone() else {
        toasts.push("Erst mit I eine ISO-Datei wählen.");
        return;
    };
    let Some((host, cores, ram_gb)) = best_host(&servers, &cpus) else {
        toasts.push("Kein laufender Server mit CPU + RAM – die VM braucht einen Host.");
        return;
    };

    let config = VmConfig {
        iso: iso_path,
        cores: cores.clamp(1, settings.max_cores),
        ram_mb: (ram_gb * 1024).clamp(256, settings.max_ram_mb),
        network: grid.network_ok,
    };
    match QemuProcess::spawn(&qemu, &config) {
        Ok(process) => {
            toasts.push(format!(
                "VM bootet: {} Kerne, {} MB RAM{}{}",
                config.cores,
                config.ram_mb,
                if config.network { ", Netzwerk" } else { ", ohne Netzwerk (kein Switch)" },
                if (ram_gb * 1024) > settings.max_ram_mb || cores > settings.max_cores {
                    " (zum Schutz des PCs gedeckelt)"
                } else {
                    ""
                }
            ));
            runtime.client = Some(VncClient::connect(process.vnc_addr, Duration::from_secs(20)));
            runtime.process = Some(process);
            runtime.host = Some(host);
            runtime.config = Some(config);
        }
        Err(e) => toasts.push(e),
    }
}

/// Überwacht QEMU, VNC-Verbindung und Stromversorgung des Host-Servers.
fn watch_vm(
    mut runtime: ResMut<VmRuntime>,
    mut control: ResMut<VmControl>,
    hosts: Query<&PowerState>,
    mut vm_load: ResMut<VmLoad>,
    mut toasts: ResMut<Toasts>,
) {
    vm_load.host = runtime.host;
    if !runtime.running() {
        control.active = false;
        return;
    }
    let host_ok = runtime
        .host
        .and_then(|h| hosts.get(h).ok())
        .is_some_and(|s| s.powered());
    let reason = if !host_ok {
        Some("Host-Server ohne Strom – die VM ist abgestürzt!".to_string())
    } else if let Some(status) = runtime.process.as_mut().and_then(|p| p.exited()) {
        let detail = runtime
            .process
            .as_ref()
            .and_then(|p| p.last_error())
            .unwrap_or_else(|| format!("Exit-Code {status}"));
        Some(format!("VM beendet: {detail}"))
    } else if let Some(VncStatus::Closed(why)) = runtime.client.as_ref().map(|c| c.status()) {
        Some(format!("Verbindung zur VM verloren: {why}"))
    } else {
        None
    };
    if let Some(reason) = reason {
        runtime.stop();
        control.active = false;
        vm_load.host = None;
        toasts.push(reason);
    }
}

fn shutdown_vm(mut runtime: ResMut<VmRuntime>, mut control: ResMut<VmControl>) {
    runtime.stop();
    control.active = false;
}

// ---------------------------------------------------------------------------------------------
// Monitor & Steuerung
// ---------------------------------------------------------------------------------------------

/// Strahl gegen die Bildschirm-Quads → getroffener Monitor und Bildkoordinate.
fn update_monitor_hover(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &PlayerCamera)>,
    screens: Query<(Entity, &GlobalTransform), With<VmScreen>>,
    mut hover: ResMut<MonitorHover>,
) {
    let (cam, cam_gt, player) = camera.into_inner();
    let screen_pos = if player.look_active {
        Some(Vec2::new(window.width(), window.height()) * 0.5)
    } else {
        window.cursor_position()
    };
    *hover = MonitorHover::default();
    let Some(ray) = screen_pos.and_then(|p| cam.viewport_to_world(cam_gt, p).ok()) else {
        return;
    };
    for (entity, gt) in &screens {
        let inverse = gt.affine().inverse();
        let origin = inverse.transform_point3(ray.origin);
        let dir = inverse.transform_vector3(*ray.direction);
        if dir.z.abs() < 1e-6 {
            continue;
        }
        let t = -origin.z / dir.z;
        if t <= 0.0 || t > 6.0 {
            continue;
        }
        let p = origin + dir * t;
        if p.x.abs() <= 0.5 && p.y.abs() <= 0.5 {
            hover.screen = Some(entity);
            hover.uv = Some(Vec2::new(p.x + 0.5, 0.5 - p.y));
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn enter_control(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    hover: Res<MonitorHover>,
    held: Res<Held>,
    cable_tool: Res<CableTool>,
    runtime: Res<VmRuntime>,
    screens: Query<(&GlobalTransform, &VmScreen)>,
    mut camera: Single<(&mut PlayerCamera, &Transform)>,
    mut control: ResMut<VmControl>,
    mut toasts: ResMut<Toasts>,
) {
    let (camera, camera_transform) = &mut *camera;
    if control.active || held.0.is_some() || cable_tool.active {
        return;
    }
    let Some(screen) = hover.screen else { return };
    if !(mouse.just_pressed(MouseButton::Left) || binds.just_pressed(&keys, crate::controls::Bind::VmClick)) {
        return;
    }
    if !runtime.connected() {
        toasts.push("Kein Bild – I: ISO wählen, B: VM starten.");
        return;
    }
    control.active = true;
    control.last_pointer = None;
    // Pose merken, damit F12 die Kamera wieder dorthin zurückbringt (nicht auf Monitorhöhe stehen lassen).
    control.return_pose = Some((**camera_transform, camera.target_fov()));
    toasts.push("VM-Steuerung aktiv – F12 führt zurück ins Spiel.");

    // Kamera vor den Bildschirm fahren.
    if let Ok((gt, vm_screen)) = screens.get(screen) {
        let center = gt.translation();
        let front = gt.affine().transform_vector3(Vec3::Z).normalize_or(Vec3::Z);
        let distance = vm_screen.max_size.y * 1.45 + 0.08;
        let eye = center + front * distance;
        camera.focus_on(Transform::from_translation(eye).looking_at(center, Vec3::Y), 0.85);
    }
}

#[allow(clippy::too_many_arguments)]
fn forward_input(
    mut keyboard: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    hover: Res<MonitorHover>,
    runtime: Res<VmRuntime>,
    mut control: ResMut<VmControl>,
    mut toasts: ResMut<Toasts>,
) {
    let (Some(client), true) = (runtime.client.as_ref(), control.active) else {
        // Ereignisse verwerfen, damit sie beim Betreten nicht nachträglich ankommen.
        keyboard.clear();
        buttons.clear();
        wheel.clear();
        return;
    };
    let scancodes = client.supports_scancodes();

    for event in keyboard.read() {
        if event.key_code == KeyCode::F12 {
            if event.state == ButtonState::Pressed {
                // Gedrückte Tasten loslassen, damit nichts "hängen" bleibt.
                for (keysym, scancode) in control.pressed.drain() {
                    client.send(Outgoing::Key {
                        down: false,
                        keysym,
                        scancode,
                    });
                }
                if control.mask != 0 {
                    let (x, y) = control.last_pointer.unwrap_or((0, 0));
                    client.send(Outgoing::Pointer { mask: 0, x, y });
                    control.mask = 0;
                }
                control.active = false;
                toasts.push("Zurück im Spiel.");
                return;
            }
            continue;
        }
        let scancode = scancodes.then(|| keymap::scancode(event.key_code)).flatten();
        let keysym = keymap::keysym(event.key_code, &event.logical_key).unwrap_or(0);
        if scancode.is_none() && keysym == 0 {
            continue;
        }
        let down = event.state == ButtonState::Pressed;
        if down {
            control.pressed.insert((keysym, scancode));
        } else {
            control.pressed.remove(&(keysym, scancode));
        }
        client.send(Outgoing::Key {
            down,
            keysym,
            scancode,
        });
    }

    // Zeigerposition aus der Bildkoordinate.
    let size = runtime.image_size;
    let pointer = hover.uv.map(|uv| {
        (
            (uv.x * size.0 as f32).clamp(0.0, size.0.saturating_sub(1) as f32) as u16,
            (uv.y * size.1 as f32).clamp(0.0, size.1.saturating_sub(1) as f32) as u16,
        )
    });
    let mut mask_changed = false;
    for event in buttons.read() {
        let bit = match event.button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 4,
            _ => continue,
        };
        match event.state {
            ButtonState::Pressed => control.mask |= bit,
            ButtonState::Released => control.mask &= !bit,
        }
        mask_changed = true;
    }
    let position = pointer.or(control.last_pointer);
    if let Some((x, y)) = position
        && (mask_changed || pointer != control.last_pointer)
    {
        client.send(Outgoing::Pointer {
            mask: control.mask,
            x,
            y,
        });
        control.last_pointer = Some((x, y));
    }
    // Mausrad = Tasten 4/5 kurz drücken.
    if let Some((x, y)) = position {
        for event in wheel.read() {
            let bit = if event.y > 0.0 { 8 } else { 16 };
            let notches = (event.y.abs().ceil() as u32).clamp(1, 5);
            for _ in 0..notches {
                client.send(Outgoing::Pointer {
                    mask: control.mask | bit,
                    x,
                    y,
                });
                client.send(Outgoing::Pointer {
                    mask: control.mask,
                    x,
                    y,
                });
            }
        }
    }
}

/// Bereitet Textur und Material für das VM-Bild vor (nur bei Verbindung oder neuer Auflösung)
/// und passt das Seitenverhältnis an. Die Pixel selbst schreibt [`upload_vm_frame`] direkt in
/// der Render-Welt in die GPU-Textur – ohne Umweg über das Asset-System.
fn update_screen(
    mut runtime: ResMut<VmRuntime>,
    mut source: ResMut<VmFrameSource>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    library: Res<MaterialLibrary>,
    mut screens: Query<(&VmScreen, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let size = runtime
        .client
        .as_ref()
        .filter(|c| matches!(c.status(), VncStatus::Connected { .. }))
        .and_then(|c| c.shared.framebuffer.lock().ok().map(|fb| (fb.width, fb.height)))
        .filter(|(w, h)| *w > 0 && *h > 0);

    let Some((width, height)) = size else {
        // Ohne Bild: Monitor zeigt "kein Signal" (dunkel, volle Größe).
        if source.image.is_some() {
            *source = VmFrameSource::default();
            runtime.image = None;
            runtime.material = None;
            runtime.image_size = (0, 0);
        }
        for (screen, mut transform, mut material) in &mut screens {
            if material.0 != library.screen_idle {
                material.0 = library.screen_idle.clone();
                transform.scale = screen.max_size.extend(1.0);
            }
        }
        return;
    };

    if runtime.image.is_none() || runtime.image_size != (width, height) {
        // Neue Auflösung → frische Textur + frisches Material (keine veralteten Bindungen).
        let mut image = Image::new_fill(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.texture_descriptor.usage |= TextureUsages::COPY_DST;
        let handle = images.add(image);
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(handle.clone()),
            unlit: true,
            ..default()
        });
        *source = VmFrameSource {
            image: Some(handle.id()),
            shared: runtime.client.as_ref().map(|c| c.shared.clone()),
        };
        runtime.image = Some(handle);
        runtime.material = Some(material);
        runtime.image_size = (width, height);
    }
    let Some(material) = runtime.material.clone() else { return };

    // Bild unverzerrt in die Monitorfläche einpassen.
    let aspect = width as f32 / height as f32;
    for (screen, mut transform, mut mat) in &mut screens {
        let max = screen.max_size;
        let fitted = if aspect > max.x / max.y {
            Vec2::new(max.x, max.x / aspect)
        } else {
            Vec2::new(max.y * aspect, max.y)
        };
        if transform.scale.truncate() != fitted {
            transform.scale = fitted.extend(1.0);
        }
        if mat.0 != material {
            mat.0 = material.clone();
        }
    }
}

/// Verbindung zwischen VNC-Framebuffer und GPU-Textur (wird in die Render-Welt extrahiert).
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub struct VmFrameSource {
    image: Option<AssetId<Image>>,
    shared: Option<Arc<vnc::VncShared>>,
}

/// Render-Welt: schreibt neue VNC-Bilder direkt per `write_texture` in die GPU-Textur.
fn upload_vm_frame(
    source: Res<VmFrameSource>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(AssetId<Image>, u64)>>,
) {
    let (Some(id), Some(shared)) = (source.image, source.shared.as_ref()) else {
        *last = None;
        return;
    };
    let Some(gpu) = gpu_images.get(id) else { return };
    let Ok(fb) = shared.framebuffer.lock() else { return };
    if *last == Some((id, fb.version)) {
        return;
    }
    let size = gpu.texture_descriptor.size;
    if (fb.width, fb.height) != (size.width, size.height)
        || fb.pixels.len() != (size.width * size.height * 4) as usize
    {
        // Auflösung hat gewechselt; die Hauptwelt legt gleich eine neue Textur an.
        return;
    }
    queue.write_texture(
        gpu.texture.as_image_copy(),
        &fb.pixels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 4),
            rows_per_image: Some(size.height),
        },
        size,
    );
    *last = Some((id, fb.version));
}

/// Verlässt der Spieler die VM-Steuerung (F12, VM-Absturz, Stromausfall, Menü), fährt die Kamera
/// sanft zur gemerkten Pose zurück und der Zoom wird zurückgesetzt.
fn restore_camera_after_control(mut camera: Single<&mut PlayerCamera>, mut control: ResMut<VmControl>) {
    // `return_pose` wird beim Betreten gesetzt; ist die Steuerung danach nicht mehr aktiv
    // (egal warum), geht es dorthin zurück.
    if !control.active
        && let Some((pose, fov)) = control.return_pose.take()
    {
        camera.focus_on(pose, fov);
    }
}

fn spawn_banner(mut commands: Commands, state: Res<State<AppState>>) {
    commands.spawn((
        Name::new("VM-Banner"),
        ControlBanner,
        DespawnOnExit(*state.get()),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            top: px(70),
            left: percent(50),
            margin: UiRect::left(px(-260)),
            width: px(520),
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(px(12), px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.6, 0.05, 0.05, 0.85)),
        children![label(
            "VM-STEUERUNG – Tastatur & Maus gehen an die VM | F12 = zurück",
            15.0,
            theme::TEXT
        )],
    ));
}

fn update_banner(control: Res<VmControl>, mut banner: Single<&mut Visibility, With<ControlBanner>>) {
    let wanted = if control.active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if **banner != wanted {
        **banner = wanted;
    }
}
