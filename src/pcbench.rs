//! PC-Benchmark (wie bei 3DMark): misst die Leistung des **echten Rechners**, nicht der Server im
//! Spiel. Erst ein CPU-Test (ein Kern und alle Kerne), dann ein Grafiktest: die Kamerafahrt
//! durch die Rechenzentrumshalle mit festen Qualitätseinstellungen. Aus den Bildraten ergeben sich
//! Punkte; die Bestmarke steht im Profil. Die Grafikeinstellungen des Spielers werden danach
//! wiederhergestellt (`graphics.cfg` wird nie angetastet).

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::ui_widgets::Activate;

use crate::AppState;
use crate::graphics::{AntiAliasing, Detail, GraphicsSettings, Raytracing, Reflections, ShadowQuality, Ssao};
use crate::persistence::ActiveProfile;
use crate::ui::main_menu::MenuRoot;
use crate::ui::showcase::{ShowcaseCaption, ShowcaseControl, TOUR_SECONDS};
use crate::ui::theme::{self, label};
use crate::ui::{BlocksWorld, ButtonColors};

pub struct PcBenchPlugin;

impl Plugin for PcBenchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PcBench>()
            .add_systems(
                Update,
                (drive, sync_window).chain().run_if(in_state(AppState::MainMenu)),
            )
            .add_observer(on_action);
    }
}

/// Qualitätsstufe des Grafiktests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Preset {
    #[default]
    Standard,
    Hoch,
}

impl Preset {
    fn label(self) -> &'static str {
        match self {
            Preset::Standard => "Standard",
            Preset::Hoch => "Hoch",
        }
    }

    fn settings(self) -> GraphicsSettings {
        let mut s = GraphicsSettings {
            anti_aliasing: AntiAliasing::SmaaMedium,
            shadows: ShadowQuality::Medium,
            ssao: Ssao::Off,
            reflections: Reflections::Off,
            raytracing: Raytracing::Off,
            detail: Detail::High,
            bloom: true,
            sharpen: false,
            occlusion: true,
            dlss: false,
            vsync: false,
            ambience: true,
            ..GraphicsSettings::default()
        };
        if self == Preset::Hoch {
            s.anti_aliasing = AntiAliasing::SmaaHigh;
            s.shadows = ShadowQuality::High;
            s.ssao = Ssao::High;
            s.reflections = Reflections::ScreenSpace;
            s.occlusion = false;
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CpuResult {
    pub single_mops: f32,
    pub multi_mops: f32,
    pub threads: usize,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub preset: Preset,
    pub cpu: CpuResult,
    pub avg_fps: f32,
    pub min_fps: f32,
    pub low1_fps: f32,
    pub cpu_score: u32,
    pub gfx_score: u32,
    pub total: u32,
    /// Bildrate im Verlauf (gleich lange Abschnitte) für das Diagramm.
    pub curve: Vec<f32>,
    pub gpu: String,
    pub resolution: (u32, u32),
    pub record: bool,
}

pub enum Phase {
    Idle,
    Choose,
    Cpu { rx: Mutex<Receiver<CpuResult>> },
    Gfx { elapsed: f64, frames: Vec<f32> },
    Done(Box<Report>),
}

#[derive(Resource)]
pub struct PcBench {
    pub phase: Phase,
    pub preset: Preset,
    saved: Option<GraphicsSettings>,
}

impl Default for PcBench {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            preset: Preset::Standard,
            saved: None,
        }
    }
}

impl PcBench {
    /// Startet den Durchlauf (zuerst der CPU-Test im Hintergrund).
    pub fn start(&mut self) {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("pc-benchmark-cpu".into())
            .spawn(move || {
                let _ = tx.send(run_cpu_test(WORK_ITERATIONS));
            })
            .expect("CPU-Test-Thread");
        self.phase = Phase::Cpu { rx: Mutex::new(rx) };
    }
}

// ---------------------------------------------------------------------------------------------
// CPU-Test
// ---------------------------------------------------------------------------------------------

const WORK_ITERATIONS: u64 = 160_000_000;

/// Fester Rechenaufwand (Ganzzahl-Mischen + Gleitkomma); der Rückgabewert verhindert,
/// dass der Compiler die Schleife wegoptimiert.
fn work(iterations: u64) -> u64 {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut f = 1.0f64;
    for i in 0..iterations {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        f = f.mul_add(0.999_999_9, (x & 0xff) as f64 * 1e-6);
        if i & 0xffff == 0 {
            x = x.wrapping_add(f as u64);
        }
    }
    x ^ f.to_bits()
}

fn run_cpu_test(iterations: u64) -> CpuResult {
    let start = Instant::now();
    std::hint::black_box(work(iterations));
    let single = start.elapsed().as_secs_f32().max(1e-3);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|k| std::thread::spawn(move || std::hint::black_box(work(iterations + k as u64))))
        .collect();
    for h in handles {
        let _ = h.join();
    }
    let multi = start.elapsed().as_secs_f32().max(1e-3);
    CpuResult {
        single_mops: iterations as f32 / single / 1e6,
        multi_mops: iterations as f32 * threads as f32 / multi / 1e6,
        threads,
    }
}

/// Punkte aus den CPU-Messwerten (Ein-Kern-Leistung zählt stärker, wie im Spiel selbst).
pub fn cpu_score(cpu: &CpuResult) -> u32 {
    (cpu.single_mops * 8.0 + cpu.multi_mops * 0.6).round() as u32
}

// ---------------------------------------------------------------------------------------------
// Auswertung
// ---------------------------------------------------------------------------------------------

/// (Durchschnitt, Minimum, 1-%-Tief) der Bildraten aus Bildzeiten in Sekunden.
pub fn fps_stats(frame_times: &[f32]) -> (f32, f32, f32) {
    if frame_times.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let total: f32 = frame_times.iter().sum();
    let avg = frame_times.len() as f32 / total.max(1e-6);
    let mut sorted = frame_times.to_vec();
    sorted.sort_by(f32::total_cmp);
    let worst = *sorted.last().unwrap();
    // Die langsamsten 1 % der Bilder, gemittelt.
    let n = (sorted.len() / 100).max(1);
    let low_time: f32 = sorted[sorted.len() - n..].iter().sum::<f32>() / n as f32;
    (avg, 1.0 / worst.max(1e-6), 1.0 / low_time.max(1e-6))
}

pub fn gfx_score(avg_fps: f32, low1_fps: f32) -> u32 {
    ((avg_fps * 0.7 + low1_fps * 0.3) * 100.0).round() as u32
}

pub fn total_score(gfx: u32, cpu: u32) -> u32 {
    (f64::from(gfx) * 0.7 + f64::from(cpu) * 0.3).round() as u32
}

/// Bildrate in `buckets` gleich langen Abschnitten (für das Diagramm).
pub fn curve(frame_times: &[f32], buckets: usize) -> Vec<f32> {
    if frame_times.is_empty() || buckets == 0 {
        return Vec::new();
    }
    let per = frame_times.len().div_ceil(buckets).max(1);
    frame_times
        .chunks(per)
        .map(|c| c.len() as f32 / c.iter().sum::<f32>().max(1e-6))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Ablauf
// ---------------------------------------------------------------------------------------------

const WARMUP_S: f64 = 3.0;

#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn drive(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut bench: ResMut<PcBench>,
    mut settings: ResMut<GraphicsSettings>,
    mut control: ResMut<ShowcaseControl>,
    mut profile: ResMut<ActiveProfile>,
    adapter: Option<Res<RenderAdapterInfo>>,
    windows: Query<&Window>,
    mut hidden: Query<&mut Visibility, Or<(With<MenuRoot>, With<ShowcaseCaption>)>>,
) {
    let bench = &mut *bench;
    let running = matches!(bench.phase, Phase::Cpu { .. } | Phase::Gfx { .. });
    // Menü und Beschriftung ausblenden, solange gemessen wird.
    for mut visibility in &mut hidden {
        let wanted = if running { Visibility::Hidden } else { Visibility::Inherited };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    if running && keys.just_pressed(KeyCode::Escape) {
        restore(bench, &mut settings);
        bench.phase = Phase::Idle;
        return;
    }
    match &mut bench.phase {
        Phase::Cpu { rx } => {
            let result = rx.get_mut().unwrap().try_recv();
            if let Ok(cpu) = result {
                // Grafiktest: feste Einstellungen, Kamerafahrt von vorn.
                bench.saved = Some(settings.clone());
                let mut preset = bench.preset.settings();
                preset.in_menu = false;
                *settings = preset;
                control.restart = true;
                bench.phase = Phase::Gfx { elapsed: 0.0, frames: Vec::new() };
                CPU_RESULT.lock().unwrap().replace(cpu);
            }
        }
        Phase::Gfx { elapsed, frames } => {
            let dt = time.delta_secs();
            *elapsed += f64::from(dt);
            if *elapsed > WARMUP_S {
                frames.push(dt);
            }
            if *elapsed >= f64::from(TOUR_SECONDS) + 0.5 {
                let frames = std::mem::take(frames);
                let cpu = CPU_RESULT.lock().unwrap().take().unwrap_or(CpuResult {
                    single_mops: 0.0,
                    multi_mops: 0.0,
                    threads: 1,
                });
                let (avg, min, low1) = fps_stats(&frames);
                let cpu_points = cpu_score(&cpu);
                let gfx_points = gfx_score(avg, low1);
                let total = total_score(gfx_points, cpu_points);
                let record = total > profile.0.stats.best_pc_benchmark;
                if record {
                    profile.0.stats.best_pc_benchmark = total;
                }
                let resolution = windows
                    .iter()
                    .next()
                    .map_or((0, 0), |w| (w.physical_width(), w.physical_height()));
                restore(bench, &mut settings);
                bench.phase = Phase::Done(Box::new(Report {
                    preset: bench.preset,
                    cpu,
                    avg_fps: avg,
                    min_fps: min,
                    low1_fps: low1,
                    cpu_score: cpu_points,
                    gfx_score: gfx_points,
                    total,
                    curve: curve(&frames, 90),
                    gpu: adapter.map_or("unbekannt".to_string(), |a| format!("{} ({:?})", a.name, a.backend)),
                    resolution,
                    record,
                }));
            }
        }
        _ => {}
    }
}

/// CPU-Messwerte zwischen CPU- und Grafikphase.
static CPU_RESULT: Mutex<Option<CpuResult>> = Mutex::new(None);

fn restore(bench: &mut PcBench, settings: &mut GraphicsSettings) {
    if let Some(mut saved) = bench.saved.take() {
        saved.in_menu = true;
        *settings = saved;
    }
}

// ---------------------------------------------------------------------------------------------
// Oberfläche
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
struct BenchWindow(String);

#[derive(Component, Clone, Copy)]
enum Action {
    Start,
    CyclePreset,
    Close,
}

fn button(parent: &mut ChildSpawnerCommands, action: Action, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: color,
            hovered: color.lighter(0.08),
        }),
        action,
        Node {
            padding: UiRect::axes(px(16), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 15.0, theme::TEXT)],
    ));
}

fn row(parent: &mut ChildSpawnerCommands, name: &str, value: String) {
    parent
        .spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            width: percent(100),
            ..default()
        })
        .with_children(|r| {
            r.spawn(label(name, 14.0, theme::TEXT_DIM));
            r.spawn(label(value, 14.0, theme::TEXT));
        });
}

fn sync_window(
    mut commands: Commands,
    bench: ResMut<PcBench>,
    profile: Res<ActiveProfile>,
    window: Option<Single<(Entity, &BenchWindow)>>,
) {
    let (fingerprint, show) = match &bench.phase {
        Phase::Idle => (String::new(), false),
        Phase::Choose => (format!("choose|{:?}|{}", bench.preset, profile.0.stats.best_pc_benchmark), true),
        Phase::Cpu { .. } => (String::from("cpu"), true),
        Phase::Gfx { elapsed, .. } => (format!("gfx|{}", *elapsed as u64), true),
        Phase::Done(r) => (format!("done|{}|{}|{:?}", r.total, r.record, bench.preset), true),
    };
    // Während der Messung nichts einblenden (das Fenster würde die Messung verfälschen).
    let measuring = matches!(bench.phase, Phase::Cpu { .. } | Phase::Gfx { .. });
    if !show || measuring {
        if let Some(window) = window {
            commands.entity(window.0).despawn();
        }
        return;
    }
    if let Some(window) = &window
        && window.1.0 == fingerprint
    {
        return;
    }
    if let Some(window) = window {
        commands.entity(window.0).despawn();
    }
    commands
        .spawn((
            Name::new("PC-Benchmark"),
            BenchWindow(fingerprint),
            BlocksWorld,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(80),
                margin: UiRect::left(px(-280)),
                width: px(560),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(6),
                ..default()
            },
            crate::ui::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(label("PC-BENCHMARK", 22.0, theme::ACCENT));
            match &bench.phase {
                Phase::Done(r) => report_view(w, r, profile.0.stats.best_pc_benchmark),
                _ => {
                    w.spawn((
                        Node {
                            width: px(520),
                            ..default()
                        },
                        children![label(
                            "Misst die Leistung deines Rechners: zuerst ein CPU-Test (ein Kern und alle Kerne), \
                             dann eine Kamerafahrt durch die Halle mit festen Grafikeinstellungen (rund 50 Sekunden). \
                             Menü und Anzeigen verschwinden währenddessen; Esc bricht ab. Deine Grafikeinstellungen \
                             bleiben unverändert.",
                            14.0,
                            theme::TEXT_DIM
                        )],
                    ));
                    if profile.0.stats.best_pc_benchmark > 0 {
                        w.spawn(label(
                            format!("Bestmarke: {} Punkte", profile.0.stats.best_pc_benchmark),
                            14.0,
                            theme::ACCENT,
                        ));
                    }
                }
            }
            w.spawn(Node {
                column_gap: px(8),
                margin: UiRect::top(px(8)),
                ..default()
            })
            .with_children(|b| {
                button(b, Action::Start, if matches!(bench.phase, Phase::Done(_)) { "Erneut messen" } else { "Benchmark starten" }, Color::srgb(0.10, 0.30, 0.20));
                button(b, Action::CyclePreset, &format!("Stufe: {}", bench.preset.label()), theme::BUTTON);
                button(b, Action::Close, "Schließen", theme::BUTTON);
            });
        });
}

fn report_view(w: &mut ChildSpawnerCommands, r: &Report, best: u32) {
    w.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        margin: UiRect::vertical(px(4)),
        ..default()
    })
    .with_children(|c| {
        c.spawn(label(r.total.to_string(), 52.0, theme::ACCENT));
        c.spawn(label(
            if r.record { "Neue Bestmarke!".to_string() } else { format!("Bestmarke: {best}") },
            14.0,
            if r.record { theme::MONEY } else { theme::TEXT_DIM },
        ));
    });
    row(w, "Grafik-Punkte", r.gfx_score.to_string());
    row(w, "CPU-Punkte", r.cpu_score.to_string());
    row(
        w,
        "Bildrate Ø · Minimum · 1-%-Tief",
        format!("{:.0} · {:.0} · {:.0} FPS", r.avg_fps, r.min_fps, r.low1_fps),
    );
    row(
        w,
        "CPU: ein Kern · alle Kerne",
        format!("{:.0} · {:.0} MOps/s ({} Threads)", r.cpu.single_mops, r.cpu.multi_mops, r.cpu.threads),
    );
    row(w, "Grafikkarte", r.gpu.clone());
    row(w, "Auflösung · Stufe", format!("{}×{} · {:?}", r.resolution.0, r.resolution.1, r.preset));
    // Bildraten-Verlauf als Balkendiagramm.
    let max = r.curve.iter().copied().fold(1.0f32, f32::max);
    w.spawn(Node {
        height: px(70),
        width: percent(100),
        align_items: AlignItems::FlexEnd,
        column_gap: px(1),
        margin: UiRect::top(px(6)),
        ..default()
    })
    .with_children(|chart| {
        for fps in &r.curve {
            chart.spawn((
                Node {
                    flex_grow: 1.0,
                    height: percent((fps / max * 100.0).clamp(2.0, 100.0)),
                    ..default()
                },
                BackgroundColor(if *fps < r.low1_fps * 1.2 { theme::WARN } else { theme::ACCENT }),
            ));
        }
    });
    w.spawn(label("Bildrate über die Kamerafahrt", 11.0, theme::TEXT_DIM));
}

fn on_action(activate: On<Activate>, actions: Query<&Action>, mut bench: ResMut<PcBench>) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match action {
        Action::Close => bench.phase = Phase::Idle,
        Action::CyclePreset => {
            bench.preset = match bench.preset {
                Preset::Standard => Preset::Hoch,
                Preset::Hoch => Preset::Standard,
            };
        }
        Action::Start => bench.start(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_statistics_and_scores() {
        let smooth = vec![1.0 / 100.0; 1000];
        let (avg, min, low) = fps_stats(&smooth);
        assert!((avg - 100.0).abs() < 0.5 && (min - 100.0).abs() < 0.5 && (low - 100.0).abs() < 0.5);
        // Ein paar Ruckler senken Minimum und 1-%-Tief, kaum den Durchschnitt.
        let mut jerky = smooth.clone();
        for i in 0..20 {
            jerky[i * 50] = 0.05;
        }
        let (avg2, min2, low2) = fps_stats(&jerky);
        assert!(avg2 > 70.0 && min2 < 25.0 && low2 < 40.0);
        assert!(gfx_score(avg, low) > gfx_score(avg2, low2));
        assert_eq!(fps_stats(&[]), (0.0, 0.0, 0.0));
        let c = curve(&smooth, 90);
        assert!(c.len() <= 90 && c.iter().all(|f| (f - 100.0).abs() < 1.0));
        assert!(total_score(8000, 5000) > total_score(8000, 1000));
    }

    #[test]
    fn cpu_test_runs_and_reports_throughput() {
        let r = run_cpu_test(2_000_000);
        assert!(r.single_mops > 1.0 && r.multi_mops >= r.single_mops * 0.5 && r.threads >= 1);
        assert!(cpu_score(&r) > 0);
        assert_ne!(work(1000), work(1001));
    }

    #[test]
    fn presets_are_fixed_and_independent_of_user_settings() {
        let standard = Preset::Standard.settings();
        let high = Preset::Hoch.settings();
        assert!(!standard.vsync && !high.vsync);
        assert_eq!(high.ssao, Ssao::High);
        assert_ne!(standard.shadows, high.shadows);
        assert_eq!(standard.raytracing, Raytracing::Off);
    }
}
