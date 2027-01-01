//! Trailer-Aufnahme (nur für den Entwickler): eine festgelegte Kamerafahrt durch Keller,
//! Serverraum, Lagerhalle und Datacenter-Halle, getaktet auf den Song des Trailers.
//!
//! Start über `tools\trailer.ps1` (setzt die Umgebungsvariablen):
//!
//! * `DCT_TRAILER=1` – Aufnahme. Das Spiel läuft mit `DCT_TRAILER_SPEED` (Standard **0,25**)
//!   in Zeitlupe; im Schnittprogramm wird das Video mit ×4 beschleunigt und hat dann viermal so
//!   viele Bilder pro Sekunde, wie der Rechner mit Raytracing schafft. Alle Menüs sind ausgeblendet,
//!   der Bildschirm bleibt zwischen den Kapiteln schwarz (dort schneiden).
//! * `DCT_TRAILER=render` – **Offline-Aufnahme** (`tools\trailer_render.ps1`): Das Spiel rechnet jedes
//!   Bild in Ruhe (ohne Echtzeit-Druck, also ohne Ruckler) in 1440p und schickt es an
//!   `tools\trailer_encode.py`, das daraus das fertige 60-fps-MP4 mit Song macht.
//! * `DCT_TRAILER=motion` – wie `preview`, aber die Kamera fährt vor dem Standbild ein Stück
//!   (Bildrauschen in Bewegung prüfen, Bilder nach `trailer-motion\`).
//! * `DCT_TRAILER=preview` – speichert pro Einstellung ein Standbild nach `trailer-preview\`, zum
//!   Prüfen der Kamerafahrten.
//!
//! Sicher für echte Spielstände: Solange der Trailer läuft, wird nichts gespeichert oder hochgeladen
//! ([`crate::persistence::saves_locked`]). Die Musik bleibt aus (kommt im Schnitt dazu).
//!
//! Zeiten in „Video-Sekunden“ (= Spielzeit; nach ×4 im Schnitt entspricht das der Echtzeit des
//! Trailers). Takt des Songs „High-Impact“ (84 s): Schläge bei 8,55 s + n × 3,22 s.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorOptions, PresentMode, PrimaryWindow, WindowPosition};

use crate::AppState;
use crate::building::camera::PlayerCamera;
use crate::building::sandbox::{ReenterTycoon, build_gpu_server, fill_racks};
use crate::core::session::{Environment, SessionData, TycoonSave};

pub struct TrailerPlugin;

impl Plugin for TrailerPlugin {
    fn build(&self, app: &mut App) {
        let Some(mode) = std::env::var_os("DCT_TRAILER") else {
            return;
        };
        let mode = mode.to_string_lossy().to_string();
        let motion = mode == "motion";
        let render = mode == "render";
        let preview = mode == "preview" || motion;
        let speed = std::env::var("DCT_TRAILER_SPEED")
            .ok()
            .and_then(|v| v.replace(',', ".").parse::<f32>().ok())
            .filter(|s| (0.02..=4.0).contains(s))
            .unwrap_or(0.25);
        crate::persistence::TRAILER.store(true, std::sync::atomic::Ordering::Relaxed);
        if render {
            let cfg = RenderCfg::from_env();
            // Jedes Spielbild ist genau ein Teilbild lang; Pausen dazwischen verändern die Zeit nicht.
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / f64::from(cfg.fps * cfg.substeps),
            )))
            .add_systems(Startup, setup_render_window)
            .insert_resource(RenderState::new(cfg));
        }
        app.insert_resource(Trailer::new(preview, motion, if preview || render { 1.0 } else { speed }))
            .add_systems(Startup, spawn_overlay)
            .add_systems(Update, run)
            .add_systems(
                PostUpdate,
                (drive_camera, hide_ui, fade)
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(TransformSystems::Propagate),
            );
    }
}

// ---------------------------------------------------------------------------------------------
// Drehbuch
// ---------------------------------------------------------------------------------------------

/// Ende des Bildmaterials (danach Titel) und Gesamtlänge.
const END: f32 = 74.0;

#[derive(Clone, Copy)]
struct Pose {
    eye: Vec3,
    look: Vec3,
}

#[derive(Clone, Copy)]
struct Shot {
    chapter: usize,
    start: f32,
    end: f32,
    from: Pose,
    to: Pose,
}

const fn pose(eye: [f32; 3], look: [f32; 3]) -> Pose {
    Pose { eye: Vec3::new(eye[0], eye[1], eye[2]), look: Vec3::new(look[0], look[1], look[2]) }
}

const fn shot(chapter: usize, start: f32, end: f32, from: Pose, to: Pose) -> Shot {
    Shot { chapter, start, end, from, to }
}

/// Kapitel: 0 Keller, 1 Serverraum, 2 Lagerhalle, 3 Datacenter-Halle.
const SHOTS: [Shot; 13] = [
    // Keller – Intro, ruhiger Teil (Song: Schlag bei 0,5 s, ruhig bis 8,5 s).
    shot(0, 0.0, 5.33, pose([2.6, 1.55, 2.4], [-1.0, 0.9, -2.4]), pose([0.2, 1.35, 0.9], [-1.5, 1.0, -2.4])),
    shot(0, 5.33, 8.55, pose([-0.7, 0.75, -0.9], [-1.6, 0.35, -2.35]), pose([-1.15, 0.6, -1.5], [-1.6, 0.3, -2.35])),
    shot(0, 8.55, 15.0, pose([-2.4, 1.3, 0.2], [-1.2, 1.0, -2.4]), pose([1.6, 1.3, 0.2], [2.2, 1.0, -2.4])),
    shot(0, 15.0, 21.5, pose([0.2, 1.15, -0.7], [0.95, 0.95, -2.4]), pose([0.7, 1.25, -1.2], [0.95, 0.95, -2.4])),
    // Serverraum – der Aufbau beginnt.
    shot(1, 21.5, 28.0, pose([-4.2, 1.35, -1.6], [-2.2, 1.0, -2.85]), pose([3.6, 1.35, -1.6], [5.6, 1.0, -2.85])),
    // Lagerhalle – Schläge bei 28 s und 31 s.
    shot(2, 28.0, 31.2, pose([-7.2, 0.9, -3.6], [0.0, 1.0, -3.6]), pose([-2.0, 0.95, -3.6], [5.0, 1.1, -3.6])),
    shot(2, 31.2, 37.44, pose([-7.0, 0.9, -3.6], [2.0, 1.3, -3.6]), pose([-7.0, 3.0, -3.6], [2.0, 1.1, -3.6])),
    // Datacenter-Halle – der Drop bei 37,5 s, schnelle Schnitte im Takt.
    shot(3, 37.44, 43.88, pose([-10.0, 1.5, -4.3], [-7.0, 1.1, -4.3]), pose([1.5, 1.55, -4.3], [4.5, 1.1, -4.3])),
    shot(3, 43.88, 47.1, pose([-7.5, 1.2, -3.2], [-6.5, 1.2, -6.0]), pose([1.5, 1.3, -3.2], [2.5, 1.2, -6.0])),
    shot(3, 47.1, 53.54, pose([9.0, 4.2, 7.0], [-2.6, 1.2, -2.0]), pose([9.0, 4.2, -6.0], [-2.6, 1.2, -2.0])),
    shot(3, 53.54, 56.76, pose([-1.0, 1.4, 7.0], [-1.5, 1.2, 2.2]), pose([-1.0, 1.3, 4.3], [-1.5, 1.2, 2.2])),
    shot(3, 56.76, 59.98, pose([-10.5, 0.8, 7.5], [-2.6, 1.4, -3.0]), pose([-10.5, 3.8, 7.5], [-2.6, 1.4, -3.0])),
    shot(3, 59.98, 70.6, pose([-3.0, 1.5, -4.3], [3.0, 1.3, -4.3]), pose([-11.0, 3.0, -4.3], [3.0, 1.3, -4.3])),
];

fn shot_at(t: f32) -> &'static Shot {
    SHOTS.iter().find(|s| t < s.end).unwrap_or(&SHOTS[SHOTS.len() - 1])
}

fn chapter_bounds(chapter: usize) -> (f32, f32) {
    let mut bounds = (f32::MAX, 0.0f32);
    for s in SHOTS.iter().filter(|s| s.chapter == chapter) {
        bounds = (bounds.0.min(s.start), bounds.1.max(s.end));
    }
    bounds
}

/// Kameraposition zur Zeit `t`: gleitend zwischen Anfangs- und Endpose (sanft anfahren/abbremsen).
fn pose_at(t: f32) -> Transform {
    let s = shot_at(t);
    let u = ((t - s.start) / (s.end - s.start)).clamp(0.0, 1.0);
    let e = 0.5 * u + 0.5 * u * u * (3.0 - 2.0 * u);
    let eye = s.from.eye.lerp(s.to.eye, e);
    let look = s.from.look.lerp(s.to.look, e);
    Transform::from_translation(eye).looking_at(look, Vec3::Y)
}

/// Spielstand für ein Kapitel: gefüllte Server-Räume, Dauer-Volllast (Lüfter und LEDs laufen).
fn chapter_session(chapter: usize) -> SessionData {
    let mut data = SessionData::new_tycoon();
    // (Raum, belegte Stellplätze, Einschübe pro Rack bis hinauf gefüllt)
    let (env, racks, bays) = match chapter {
        0 => (Environment::Basement, 0, 0),
        1 => (Environment::ServerRoom, 7, 14),
        2 => (Environment::Warehouse, 13, 13),
        _ => (Environment::Hall, 24, 12),
    };
    if chapter > 0 {
        data.move_to(env);
        // Das rostige Start-Regal gehört nur in den Keller.
        for rack in &mut data.racks {
            *rack = None;
        }
        data.inventory.clear();
        data.cables.clear();
        fill_racks(&mut data, racks);
        // `fill_racks` belegt nur die unteren Einschübe – für die Kamera bis in Augenhöhe auffüllen.
        for spot in 0..racks.min(data.spots.len()) {
            for bay in 6..bays {
                let free = data.racks[spot].as_ref().is_some_and(|r| bay < r.bays.len() && r.bays[bay].is_none());
                if free {
                    let server = build_gpu_server(&mut data);
                    if let Some(rack) = data.racks[spot].as_mut() {
                        rack.bays[bay] = Some(server);
                    }
                }
            }
        }
    }
    data.stress_test = true;
    data.failures_enabled = false;
    data.clock_hours = 21.0;
    data
}

// ---------------------------------------------------------------------------------------------
// Ablauf
// ---------------------------------------------------------------------------------------------

/// Frames im Hauptmenü, bevor die Aufnahme beginnt (Schriften, Modelle, Shader laden).
const BOOT_FRAMES: u32 = 240;
/// Frames nach dem Betreten eines Kapitels, bis das Raytracing-Bild sauber ist (Kamera steht still).
const SETTLE_FRAMES: u32 = 240;
/// Standbild-Vorschau: Frames, bis das Bild konvergiert ist.
const PREVIEW_FRAMES: u32 = 160;
/// Bewegungsprobe: so viele Bilder fährt die Kamera (je 1/120 Video-Sekunde = 30 Bilder/s bei Tempo 0,25).
const MOTION_FRAMES: u32 = 90;

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Phase {
    Boot,
    Switching,
    Settling,
    Playing,
    Finished,
}

#[derive(Resource)]
struct Trailer {
    preview: bool,
    motion: bool,
    speed: f32,
    t: f32,
    phase: Phase,
    /// Aktuell geladenes Kapitel.
    chapter: usize,
    /// Wir verlassen gerade den Spielzustand, um das nächste Kapitel zu laden.
    leaving: bool,
    frames: u32,
    /// Position in `list` (Vorschau und Bewegungsprobe).
    preview_shot: usize,
    preview_frames: u32,
    /// Welche Einstellungen die Vorschau zeigt (`DCT_TRAILER_SHOTS=0,4,7`; Standard alle).
    list: Vec<usize>,
}

impl Trailer {
    fn new(preview: bool, motion: bool, speed: f32) -> Self {
        Self {
            preview,
            motion,
            speed,
            t: 0.0,
            phase: Phase::Boot,
            chapter: 0,
            leaving: false,
            frames: 0,
            preview_shot: 0,
            preview_frames: 0,
            list: std::env::var("DCT_TRAILER_SHOTS")
                .ok()
                .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n| *n < SHOTS.len()).collect::<Vec<usize>>())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| (0..SHOTS.len()).collect()),
        }
    }
}

#[derive(Component)]
struct Overlay;

#[derive(Component)]
struct TitleText(f32);

fn spawn_overlay(mut commands: Commands) {
    commands
        .spawn((
            Name::new("Trailer-Überblendung"),
            Overlay,
            GlobalZIndex(10_000),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(10),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .with_children(|root| {
            root.spawn((
                TitleText(72.0),
                crate::ui::theme::label("DATACENTER TYCOON", 72.0, Color::srgba(1.0, 1.0, 1.0, 0.0)),
            ));
            root.spawn((
                TitleText(28.0),
                crate::ui::theme::label("Organisation 2.0", 28.0, Color::srgba(0.3, 0.8, 1.0, 0.0)),
            ));
        });
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut trailer: ResMut<Trailer>,
    mut vtime: ResMut<Time<Virtual>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut reenter: ResMut<ReenterTycoon>,
    mut save: ResMut<TycoonSave>,
    mut commands: Commands,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    mut render: Option<ResMut<RenderState>>,
) {
    let in_game = *state.get() == AppState::TycoonMode;
    match trailer.phase {
        Phase::Boot => {
            if *state.get() != AppState::MainMenu {
                return;
            }
            trailer.frames += 1;
            if trailer.frames < BOOT_FRAMES {
                return;
            }
            cursor.visible = false;
            vtime.set_relative_speed(trailer.speed);
            trailer.t = if trailer.preview { preview_start(trailer.list[0], trailer.motion) } else { 0.0 };
            let chapter = shot_at(trailer.t).chapter;
            trailer.chapter = chapter;
            save.0 = Some(chapter_session(chapter));
            trailer.phase = Phase::Switching;
            next.set(AppState::TycoonMode);
        }
        Phase::Switching => {
            if trailer.leaving && *state.get() == AppState::MainMenu {
                trailer.leaving = false; // ReenterTycoon bringt uns gleich zurück ins Spiel
            }
            if !trailer.leaving && in_game {
                trailer.phase = Phase::Settling;
                trailer.frames = SETTLE_FRAMES;
            }
        }
        Phase::Settling => {
            trailer.frames = trailer.frames.saturating_sub(1);
            if trailer.frames == 0 {
                trailer.phase = Phase::Playing;
                trailer.preview_frames = 0;
            }
        }
        Phase::Playing => {
            if trailer.preview {
                preview_step(&mut trailer, &mut commands, &mut save, &mut reenter, &mut next, &mut exit);
                return;
            }
            if let Some(render) = render.as_mut() {
                render_step(&mut trailer, render, &mut vtime, &mut commands);
                if trailer.phase == Phase::Finished {
                    finish_render(render);
                    exit.write(AppExit::Success);
                    return;
                }
            } else {
                trailer.t += vtime.delta_secs();
            }
            if trailer.t >= END && render.is_none() {
                trailer.phase = Phase::Finished;
                info!("Trailer-Aufnahme fertig ({END} s Video-Zeit).");
                exit.write(AppExit::Success);
                return;
            }
            let needed = shot_at(trailer.t).chapter;
            if needed != trailer.chapter && trailer.t >= chapter_bounds(trailer.chapter).1 {
                switch_chapter(&mut trailer, needed, &mut save, &mut reenter, &mut next);
            }
        }
        Phase::Finished => {}
    }
}

/// Zeitpunkt einer Einstellung für die Vorschau (Mitte; bei der Bewegungsprobe ein Drittel).
fn preview_start(shot_index: usize, motion: bool) -> f32 {
    let s = &SHOTS[shot_index];
    if motion { s.start + (s.end - s.start) * 0.3 } else { (s.start + s.end) * 0.5 }
}

fn switch_chapter(
    trailer: &mut Trailer,
    chapter: usize,
    save: &mut TycoonSave,
    reenter: &mut ReenterTycoon,
    next: &mut NextState<AppState>,
) {
    trailer.chapter = chapter;
    trailer.phase = Phase::Switching;
    trailer.leaving = true;
    save.0 = Some(chapter_session(chapter));
    reenter.0 = true;
    next.set(AppState::MainMenu);
}

/// Vorschau: pro Einstellung in der Mitte stehen bleiben, Bild konvergieren lassen, Standbild speichern.
fn preview_step(
    trailer: &mut Trailer,
    commands: &mut Commands,
    save: &mut TycoonSave,
    reenter: &mut ReenterTycoon,
    next: &mut NextState<AppState>,
    exit: &mut MessageWriter<AppExit>,
) {
    trailer.preview_frames += 1;
    if trailer.motion {
        trailer.t += 1.0 / 120.0;
    } else {
        trailer.t = preview_start(trailer.list[trailer.preview_shot], false);
    }
    let capture_at = if trailer.motion { MOTION_FRAMES } else { PREVIEW_FRAMES };
    if trailer.preview_frames == capture_at {
        let dir = if trailer.motion { "trailer-motion" } else { "trailer-preview" };
        let _ = std::fs::create_dir_all(dir);
        let path = format!("{dir}/shot-{:02}.png", trailer.list[trailer.preview_shot]);
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if trailer.preview_frames < capture_at + 20 {
        return;
    }
    trailer.preview_frames = 0;
    trailer.preview_shot += 1;
    if trailer.preview_shot >= trailer.list.len() {
        trailer.phase = Phase::Finished;
        info!("Trailer-Vorschau fertig: Bilder in trailer-preview\\");
        exit.write(AppExit::Success);
        return;
    }
    let index = trailer.list[trailer.preview_shot];
    trailer.t = preview_start(index, trailer.motion);
    let needed = SHOTS[index].chapter;
    if needed != trailer.chapter {
        switch_chapter(trailer, needed, save, reenter, next);
    }
}

/// Kamera folgt dem Drehbuch (nach allen anderen Kamera-Systemen, vor der Transform-Berechnung).
fn drive_camera(trailer: Res<Trailer>, mut camera: Query<(&mut Transform, &mut PlayerCamera)>) {
    if !matches!(trailer.phase, Phase::Settling | Phase::Playing) {
        return;
    }
    let target = pose_at(trailer.t);
    for (mut transform, mut player) in &mut camera {
        *transform = target;
        player.sync_from_transform(&target);
    }
}

/// Alle Oberflächen-Wurzeln (HUD, Menüs, Meldungen, Anzeigen) ausblenden – nur die Überblendung bleibt.
fn hide_ui(mut roots: Query<&mut Visibility, (With<Node>, Without<ChildOf>, Without<Overlay>)>) {
    for mut visibility in &mut roots {
        if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
    }
}

const FADE_IN: f32 = 0.6;
const FADE_OUT: f32 = 0.5;

/// Schwarzblende zwischen den Kapiteln und Schlusstitel.
fn fade(
    trailer: Res<Trailer>,
    mut overlay: Query<&mut BackgroundColor, With<Overlay>>,
    mut titles: Query<(&TitleText, &mut TextColor)>,
) {
    let alpha = match trailer.phase {
        Phase::Boot | Phase::Switching | Phase::Settling => 1.0,
        Phase::Finished => 1.0,
        Phase::Playing if trailer.preview => 0.0,
        Phase::Playing => {
            let (start, end) = chapter_bounds(trailer.chapter);
            let fade_in = 1.0 - ((trailer.t - start) / FADE_IN).clamp(0.0, 1.0);
            let fade_out = 1.0 - ((end - trailer.t) / FADE_OUT).clamp(0.0, 1.0);
            fade_in.max(fade_out)
        }
    };
    for mut color in &mut overlay {
        color.0 = Color::srgba(0.0, 0.0, 0.0, alpha);
    }
    // Titel: 71 s bis 72 s einblenden, dann halten.
    let title = if trailer.phase == Phase::Playing && !trailer.preview {
        ((trailer.t - 71.0) / 1.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    for (kind, mut color) in &mut titles {
        let base = if kind.0 > 40.0 { Color::WHITE } else { Color::srgb(0.3, 0.8, 1.0) };
        color.0 = base.with_alpha(title);
    }
}

// ---------------------------------------------------------------------------------------------
// Offline-Aufnahme
// ---------------------------------------------------------------------------------------------

/// Einstellungen der Offline-Aufnahme (Umgebungsvariablen, gesetzt von `trailer_render.ps1`).
#[derive(Clone)]
struct RenderCfg {
    out: String,
    python: String,
    script: String,
    audio: String,
    fps: u32,
    substeps: u32,
    blend: u32,
    width: u32,
    height: u32,
    /// Aufnahmelänge in Video-Sekunden (Standard: der ganze Trailer; kürzer zum Ausprobieren).
    seconds: f32,
}

impl RenderCfg {
    fn from_env() -> Self {
        let text = |key: &str, default: &str| std::env::var(key).unwrap_or_else(|_| default.to_string());
        let number = |key: &str, default: u32, min: u32, max: u32| {
            std::env::var(key).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(default).clamp(min, max)
        };
        let substeps = number("DCT_TRAILER_SUBSTEPS", 4, 1, 16);
        Self {
            out: text("DCT_TRAILER_OUT", "trailer.mp4"),
            python: text("DCT_TRAILER_PY", "python"),
            script: text("DCT_TRAILER_ENCODER", "tools/trailer_encode.py"),
            audio: text("DCT_TRAILER_AUDIO", ""),
            fps: number("DCT_TRAILER_FPS", 60, 1, 240),
            substeps,
            blend: number("DCT_TRAILER_BLEND", substeps, 1, substeps),
            width: number("DCT_TRAILER_W", 2560, 320, 7680),
            height: number("DCT_TRAILER_H", 1440, 240, 4320),
            seconds: std::env::var("DCT_TRAILER_SECONDS")
                .ok()
                .and_then(|v| v.replace(',', ".").parse::<f32>().ok())
                .map_or(END, |s| s.clamp(0.5, END)),
        }
    }
}

/// Ein aufgenommenes Teilbild auf dem Weg zum Encoder.
struct Frame {
    index: u64,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

/// Screenshots, die gleichzeitig unterwegs sein dürfen (danach wartet das Spiel – keine Ruckler).
const MAX_IN_FLIGHT: usize = 4;

#[derive(Resource)]
struct RenderState {
    cfg: RenderCfg,
    tx: Option<SyncSender<Frame>>,
    join: Option<JoinHandle<()>>,
    in_flight: Arc<AtomicUsize>,
    next_index: u64,
    /// Die Zeit dieses Bildes ist um ein Teilbild weitergelaufen – jetzt aufnehmen.
    stepping: bool,
    started: bool,
    captured: u64,
}

impl RenderState {
    fn new(cfg: RenderCfg) -> Self {
        Self {
            cfg,
            tx: None,
            join: None,
            in_flight: Arc::new(AtomicUsize::new(0)),
            next_index: 0,
            stepping: false,
            started: false,
            captured: 0,
        }
    }
}

/// Fenster auf die Zielgröße bringen (1:1 in Pixeln, ohne Rahmen, ohne VSync-Bremse).
fn setup_render_window(mut window: Single<&mut Window, With<PrimaryWindow>>, render: Res<RenderState>) {
    window.resolution.set_scale_factor_override(Some(1.0));
    window.resolution.set(render.cfg.width as f32, render.cfg.height as f32);
    window.decorations = false;
    window.resizable = false;
    window.position = WindowPosition::At(IVec2::ZERO);
    window.present_mode = PresentMode::AutoNoVsync;
}

/// Startet den Encoder (Python) und den Schreib-Thread, der die Bilder in der richtigen Reihenfolge
/// in seine Eingabe schreibt.
fn start_encoder(render: &mut RenderState) -> Result<(), String> {
    let cfg = &render.cfg;
    let mut command = Command::new(&cfg.python);
    command
        .arg(&cfg.script)
        .arg(&cfg.out)
        .args(["--fps", &cfg.fps.to_string(), "--substeps", &cfg.substeps.to_string(), "--blend", &cfg.blend.to_string()]);
    if !cfg.audio.is_empty() {
        command.args(["--audio", &cfg.audio]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Encoder nicht startbar ({} {}): {e}", cfg.python, cfg.script))?;
    let mut stdin = child.stdin.take().ok_or("Keine Eingabe zum Encoder")?;
    let (tx, rx) = sync_channel::<Frame>(3);
    let join = std::thread::Builder::new()
        .name("trailer-encoder".into())
        .spawn(move || {
            let mut pending: BTreeMap<u64, Frame> = BTreeMap::new();
            let mut next = 0u64;
            let mut header_sent = false;
            'frames: for frame in rx {
                pending.insert(frame.index, frame);
                while let Some(frame) = pending.remove(&next) {
                    if !header_sent {
                        let mut header = Vec::with_capacity(8);
                        header.extend_from_slice(&frame.width.to_le_bytes());
                        header.extend_from_slice(&frame.height.to_le_bytes());
                        if stdin.write_all(&header).is_err() {
                            break 'frames;
                        }
                        header_sent = true;
                    }
                    if stdin.write_all(&frame.rgb).is_err() {
                        error!("Der Encoder hat die Verbindung beendet.");
                        break 'frames;
                    }
                    next += 1;
                }
            }
            drop(stdin);
            match child.wait() {
                Ok(status) if status.success() => info!("Encoder beendet."),
                Ok(status) => error!("Encoder mit Fehler beendet: {status}"),
                Err(e) => error!("Encoder nicht abwartbar: {e}"),
            }
        })
        .map_err(|e| e.to_string())?;
    render.tx = Some(tx);
    render.join = Some(join);
    render.started = true;
    Ok(())
}

/// Ein Schritt der Offline-Aufnahme: Bild aufnehmen, das gerade ein Teilbild weitergerechnet wurde,
/// dann entscheiden, ob die Zeit weiterlaufen darf (nur solange der Encoder nachkommt).
fn render_step(trailer: &mut Trailer, render: &mut RenderState, vtime: &mut Time<Virtual>, commands: &mut Commands) {
    if !render.started {
        if let Err(message) = start_encoder(render) {
            error!("{message}");
            trailer.phase = Phase::Finished;
            return;
        }
        info!(
            "Offline-Aufnahme: {}x{} @ {} fps, {} Teilbilder je Bild → {}",
            render.cfg.width, render.cfg.height, render.cfg.fps, render.cfg.substeps, render.cfg.out
        );
    }
    let dt = 1.0 / (render.cfg.fps * render.cfg.substeps) as f32;
    if render.stepping {
        render.stepping = false;
        trailer.t += dt;
        if let Some(tx) = render.tx.clone() {
            let index = render.next_index;
            render.next_index += 1;
            let in_flight = render.in_flight.clone();
            in_flight.fetch_add(1, Ordering::SeqCst);
            commands.spawn(Screenshot::primary_window()).observe(move |captured: On<ScreenshotCaptured>| {
                if let Ok(image) = captured.image.clone().try_into_dynamic() {
                    let rgb = image.to_rgb8();
                    let (width, height) = (rgb.width(), rgb.height());
                    // Blockiert, solange der Encoder nicht nachkommt – genau das Gewollte.
                    let _ = tx.send(Frame { index, width, height, rgb: rgb.into_raw() });
                }
                in_flight.fetch_sub(1, Ordering::SeqCst);
            });
        }
        render.captured += 1;
        if render.captured % 240 == 0 {
            info!("Aufnahme: {:.1} von {END:.0} s", trailer.t);
        }
    }
    if trailer.t >= render.cfg.seconds {
        // Fertig, sobald alle Bilder unterwegs waren und angekommen sind.
        if render.in_flight.load(Ordering::SeqCst) == 0 {
            trailer.phase = Phase::Finished;
        }
        vtime.pause();
        return;
    }
    // Kapitelwechsel: im Schwarz aufhören, das nächste Kapitel laden (Zeit läuft dabei frei).
    let needed = shot_at(trailer.t).chapter;
    if needed != trailer.chapter && trailer.t >= chapter_bounds(trailer.chapter).1 {
        vtime.unpause();
        render.stepping = false;
        return;
    }
    if render.in_flight.load(Ordering::SeqCst) < MAX_IN_FLIGHT {
        vtime.unpause();
        render.stepping = true;
    } else {
        vtime.pause();
    }
}

/// Eingangskanal schließen und auf den Encoder warten (er schreibt das fertige MP4).
fn finish_render(render: &mut RenderState) {
    render.tx = None;
    if let Some(join) = render.join.take() {
        info!("Warte auf den Encoder …");
        let _ = join.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_gapless_and_inside_the_rooms() {
        assert_eq!(SHOTS[0].start, 0.0);
        for pair in SHOTS.windows(2) {
            assert!((pair[0].end - pair[1].start).abs() < 1e-3, "Lücke bei {}", pair[0].end);
            assert!(pair[1].chapter >= pair[0].chapter);
        }
        let last = SHOTS[SHOTS.len() - 1];
        assert!(last.end < END);
        // Kamerapositionen bleiben in den Raumgrenzen (sonst schneidet sie durch Wände).
        let envs = [Environment::Basement, Environment::ServerRoom, Environment::Warehouse, Environment::Hall];
        for s in SHOTS {
            let b = crate::procedural::environment::room_bounds(envs[s.chapter]);
            for p in [s.from.eye, s.to.eye] {
                assert!(p.cmpge(b.min).all() && p.cmple(b.max).all(), "Kapitel {} Kamera {p:?} außerhalb {b:?}", s.chapter);
            }
        }
    }

    #[test]
    fn chapters_have_content() {
        for chapter in 0..4 {
            let data = chapter_session(chapter);
            let racks = data.racks.iter().flatten().count();
            assert!(racks >= 1, "Kapitel {chapter} ohne Racks");
            assert!(data.stress_test);
        }
        assert_eq!(chapter_session(3).racks.iter().flatten().count(), 24);
        assert_eq!(chapter_session(1).environment, Environment::ServerRoom);
    }

    #[test]
    fn camera_pose_moves_smoothly() {
        let a = pose_at(10.0).translation;
        let b = pose_at(10.05).translation;
        assert!(a.distance(b) < 0.1, "Sprung innerhalb einer Einstellung");
    }
}
