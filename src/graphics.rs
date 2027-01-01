//! Rendering-Konfiguration: Kamera, HDR/Tonemapping, Kantenglättung, Schatten, SSAO,
//! Reflexionen und DLSS. Die Einstellungen werden in `graphics.cfg` gespeichert und im
//! Grafikmenü (F10 bzw. Hauptmenü → Grafik) geändert.
//!
//! Ziel ist ein **scharfes** Bild: TAA wird bewusst nicht verwendet.
//!
//! Abhängigkeiten zwischen den Optionen:
//! * SSAO und Screen-Space-Reflexionen brauchen Prepasses und vertragen kein MSAA → bei
//!   aktiven Effekten wird MSAA automatisch durch SMAA (High) ersetzt.
//! * Reflexionen schalten Bevy auf *Deferred Rendering* um (Materialien inkl. Staub-Shader
//!   unterstützen beides).
//! * DLSS (nur mit Cargo-Feature `dlss`, Vulkan + RTX) ersetzt jede andere Glättung.
//! * Hardware-Raytracing (Bevy Solari) ist experimentell und wird nicht angeboten.

use std::path::PathBuf;

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::fxaa::Fxaa;
use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::{CameraMainTextureUsages, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::{
    DirectionalLightShadowMap, EnvironmentMapLight, GlobalAmbientLight, NotShadowCaster, PointLight,
    PointLightShadowMap, SpotLight,
};
use bevy::pbr::{
    DefaultOpaqueRendererMethod, DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel,
    ScreenSpaceReflections,
};
use bevy::post_process::bloom::Bloom;
use bevy::render::render_resource::TextureUsages;
use bevy::render::renderer::RenderDevice;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use bevy::solari::SolariPlugins;
use bevy::solari::prelude::{RaytracingMesh3d, SolariLighting};
use bevy::prelude::*;

use crate::{AppState, InGame};
use crate::building::camera::PlayerCamera;
use crate::procedural::visuals::{DetailPart, DeviceVisual, InteriorPart};

pub struct GraphicsPlugin;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        // Eigene, projektspezifische UUID für die DLSS-Lizenzierung (nicht aus Beispielen kopiert).
        #[cfg(feature = "dlss")]
        app.insert_resource(bevy::anti_alias::dlss::DlssProjectId(
            bevy::asset::uuid::uuid!("7c3e2a91-5d4b-4f0e-9a61-2b8d6e4f1c07"),
        ));

        let settings = GraphicsSettings::load();
        app.insert_resource(settings)
            .insert_resource(ClearColor(Color::srgb(0.015, 0.017, 0.022)))
            .insert_resource(PointLightShadowMap { size: 1024 })
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .insert_resource(DefaultOpaqueRendererMethod::forward())
            .init_resource::<DlssAvailability>()
            .init_resource::<RaytracingAvailability>()
            .add_systems(Startup, spawn_main_camera)
            .add_systems(OnEnter(AppState::MainMenu), |mut s: ResMut<GraphicsSettings>| s.in_menu = true)
            .add_systems(OnExit(AppState::MainMenu), |mut s: ResMut<GraphicsSettings>| s.in_menu = false)
            .add_systems(OnEnter(InGame), open_rt_gate)
            .add_systems(OnExit(InGame), close_rt_gate)
            .add_systems(
                Update,
                (
                    quick_toggles,
                    detect_dlss,
                    detect_raytracing,
                    apply_camera_settings,
                    apply_ambience,
                    apply_raster_only,
                    apply_shadow_settings,
                    apply_part_settings,
                    sync_rt_meshes,
                    apply_rt_light_levels,
                )
                    .chain(),
            );
    }
}

// ---------------------------------------------------------------------------------------------
// Optionen
// ---------------------------------------------------------------------------------------------

macro_rules! option_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $label:literal),+ $(,)? } default $default:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $( $variant, )+
        }
        impl $name {
            pub const ALL: &'static [$name] = &[$( $name::$variant ),+];
            pub fn label(self) -> &'static str {
                match self { $( $name::$variant => $label ),+ }
            }
            pub fn next(self) -> Self {
                let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
                Self::ALL[(i + 1) % Self::ALL.len()]
            }
            #[allow(dead_code)]
            pub fn prev(self) -> Self {
                let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
                Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
            }
            fn key(self) -> &'static str {
                match self { $( $name::$variant => stringify!($variant) ),+ }
            }
            fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.key() == text)
            }
        }
        impl Default for $name {
            fn default() -> Self {
                $name::$default
            }
        }
    };
}

option_enum! {
    /// Kantenglättung (ohne TAA, das Details verschmiert).
    AntiAliasing {
        Off => "Aus",
        Fxaa => "FXAA (schnell)",
        Msaa2 => "MSAA 2x",
        Msaa4 => "MSAA 4x",
        Msaa8 => "MSAA 8x",
        SmaaLow => "SMAA niedrig",
        SmaaMedium => "SMAA mittel",
        SmaaHigh => "SMAA hoch",
    } default Msaa4
}

impl AntiAliasing {
    pub fn is_msaa(self) -> bool {
        matches!(self, Self::Msaa2 | Self::Msaa4 | Self::Msaa8)
    }
}

option_enum! {
    /// Qualität der Schatten (Auflösung der Schattenkarten).
    ShadowQuality {
        Off => "Aus",
        Low => "Niedrig (512)",
        Medium => "Mittel (1024)",
        High => "Hoch (2048)",
    } default Medium
}

impl ShadowQuality {
    fn map_size(self) -> usize {
        match self {
            Self::Off | Self::Low => 512,
            Self::Medium => 1024,
            Self::High => 2048,
        }
    }
    fn directional_size(self) -> usize {
        match self {
            Self::Off | Self::Low => 1024,
            Self::Medium => 2048,
            Self::High => 4096,
        }
    }
}

option_enum! {
    /// Ambient Occlusion (Kontaktschatten in Ecken und Spalten).
    Ssao {
        Off => "Aus",
        Low => "Niedrig",
        Medium => "Mittel",
        High => "Hoch",
    } default Off
}

option_enum! {
    /// Spiegelungen auf glatten Flächen (Doppelboden, Gehäuse).
    Reflections {
        Off => "Aus",
        ScreenSpace => "Screen-Space (SSR)",
    } default Off
}

option_enum! {
    /// Hardware-Raytracing (Bevy Solari): echte Licht- und Schattenberechnung per Strahlverfolgung.
    Raytracing {
        Off => "Aus",
        On => "An (Solari)",
    } default Off
}

option_enum! {
    /// Detailgrad für entfernte Hardware (Sichtweite kleiner Bauteile wie Lüfter, Kühlrippen).
    Detail {
        Low => "Niedrig (ab 4 m reduziert)",
        Medium => "Mittel (ab 8 m reduziert)",
        High => "Hoch (ab 16 m reduziert)",
        Ultra => "Maximal (nie reduziert)",
    } default High
}

impl Detail {
    /// Entfernung (m), ab der Kleinteile ausgeblendet werden; `None` = nie.
    pub fn cutoff(self) -> Option<f32> {
        match self {
            Self::Low => Some(4.0),
            Self::Medium => Some(8.0),
            Self::High => Some(16.0),
            Self::Ultra => None,
        }
    }
}

/// Globale Grafikeinstellungen.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct GraphicsSettings {
    pub anti_aliasing: AntiAliasing,
    pub shadows: ShadowQuality,
    pub ssao: Ssao,
    pub reflections: Reflections,
    pub raytracing: Raytracing,
    pub detail: Detail,
    pub bloom: bool,
    pub sharpen: bool,
    /// GPU-Occlusion-Culling: verdeckte Meshes werden gar nicht erst gezeichnet.
    pub occlusion: bool,
    pub dlss: bool,
    pub vsync: bool,
    /// Atmosphäre: bildbasiertes Umgebungslicht (Spiegelungen auf Metall) und leichter Tiefendunst.
    pub ambience: bool,
    /// Nur Laufzeit (nicht gespeichert): Raytracing läuft nur im Spiel, nicht im Hauptmenü.
    pub rt_gate: bool,
    /// Nur Laufzeit: Im Hauptmenü läuft die Hallen-Vorschau nur als Hintergrund – dort gelten
    /// leichtere Schatten und kein SSAO (siehe `shadows_eff`, `ssao_eff`).
    pub in_menu: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            anti_aliasing: AntiAliasing::default(),
            shadows: ShadowQuality::default(),
            ssao: Ssao::default(),
            reflections: Reflections::default(),
            raytracing: Raytracing::default(),
            detail: Detail::default(),
            bloom: true,
            sharpen: false,
            occlusion: true,
            dlss: false,
            vsync: true,
            ambience: true,
            rt_gate: false,
            in_menu: false,
        }
    }
}

impl GraphicsSettings {
    fn path() -> PathBuf {
        // Release: neben der EXE; Entwicklung (`cargo run`): im Projektordner.
        if cfg!(debug_assertions) {
            return PathBuf::from("graphics.cfg");
        }
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("graphics.cfg")))
            .unwrap_or_else(|| PathBuf::from("graphics.cfg"))
    }

    /// Lädt `graphics.cfg` (Zeilen `schlüssel=wert`); Unbekanntes wird ignoriert.
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Ok(text) = std::fs::read_to_string(Self::path()) else {
            return settings;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let flag = value == "true";
            match key {
                "anti_aliasing" => {
                    settings.anti_aliasing = AntiAliasing::parse(value).unwrap_or(settings.anti_aliasing)
                }
                "shadows" => settings.shadows = ShadowQuality::parse(value).unwrap_or(settings.shadows),
                "ssao" => settings.ssao = Ssao::parse(value).unwrap_or(settings.ssao),
                "raytracing" => {
                    settings.raytracing = Raytracing::parse(value).unwrap_or(settings.raytracing)
                }
                "reflections" => {
                    settings.reflections = Reflections::parse(value).unwrap_or(settings.reflections)
                }
                "detail" => settings.detail = Detail::parse(value).unwrap_or(settings.detail),
                "bloom" => settings.bloom = flag,
                "sharpen" => settings.sharpen = flag,
                "occlusion" => settings.occlusion = flag,
                "dlss" => settings.dlss = flag,
                "vsync" => settings.vsync = flag,
                "ambience" => settings.ambience = flag,
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) {
        let text = format!(
            "anti_aliasing={}\nshadows={}\nssao={}\nreflections={}\nraytracing={}\ndetail={}\nbloom={}\nsharpen={}\nocclusion={}\ndlss={}\nvsync={}\nambience={}\n",
            self.anti_aliasing.key(),
            self.shadows.key(),
            self.ssao.key(),
            self.reflections.key(),
            self.raytracing.key(),
            self.detail.key(),
            self.bloom,
            self.sharpen,
            self.occlusion,
            self.dlss,
            self.vsync,
            self.ambience
        );
        if let Err(e) = std::fs::write(Self::path(), text) {
            warn!("graphics.cfg konnte nicht gespeichert werden: {e}");
        }
    }

    /// Tatsächlich verwendete Glättung nach Abhängigkeiten (None = MSAA/FXAA/SMAA aus, DLSS).
    pub fn effective_aa(&self, dlss_active: bool, rt_active: bool) -> AntiAliasing {
        if dlss_active {
            return AntiAliasing::Off;
        }
        // SSAO, Reflexionen und Raytracing brauchen Prepasses und vertragen kein MSAA.
        let needs_no_msaa = rt_active || self.ssao_eff() != Ssao::Off || self.reflections != Reflections::Off;
        if self.anti_aliasing.is_msaa() && needs_no_msaa {
            AntiAliasing::SmaaHigh
        } else {
            self.anti_aliasing
        }
    }
}

/// Ob Hardware-Raytracing (Bevy Solari) auf dieser GPU läuft.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RaytracingAvailability {
    #[default]
    Unknown,
    Supported,
    Unsupported,
}

impl RaytracingAvailability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "wird geprüft …",
            Self::Supported => "verfügbar",
            Self::Unsupported => "von dieser GPU nicht unterstützt (Ray Queries fehlen)",
        }
    }
}

impl GraphicsSettings {
    /// Schattenqualität, die tatsächlich gilt: im Hauptmenü höchstens "Niedrig" (ein Schattenlicht).
    pub fn shadows_eff(&self) -> ShadowQuality {
        match self.shadows {
            ShadowQuality::Off => ShadowQuality::Off,
            _ if self.in_menu => ShadowQuality::Low,
            quality => quality,
        }
    }

    /// Ambient Occlusion, die tatsächlich gilt: im Hauptmenü aus.
    pub fn ssao_eff(&self) -> Ssao {
        if self.in_menu { Ssao::Off } else { self.ssao }
    }

    /// Raytracing ist gewählt **und** verfügbar.
    pub fn rt_active(&self, availability: RaytracingAvailability) -> bool {
        self.raytracing == Raytracing::On
            && self.rt_gate
            && availability == RaytracingAvailability::Supported
    }
}

/// Prüft einmalig, ob das Render-Gerät die für Solari nötigen Features hat.
fn detect_raytracing(device: Option<Res<RenderDevice>>, mut availability: ResMut<RaytracingAvailability>) {
    if *availability != RaytracingAvailability::Unknown {
        return;
    }
    if let Some(device) = device {
        *availability = if device.features().contains(SolariPlugins::required_wgpu_features()) {
            RaytracingAvailability::Supported
        } else {
            RaytracingAvailability::Unsupported
        };
        info!("Hardware-Raytracing (Solari): {}", availability.label());
    }
}

/// Markiert Geometrie, die im Raytracing-Modus Licht werfen/blockieren soll (Raum, Racks,
/// Lampen). Geräte (GPUs, Mainboards …) bleiben bewusst draußen: Tausende Kleinteile würden die
/// Beschleunigungsstruktur sprengen, und ihre Materialien (Staub-Shader) kennt Solari nicht.
#[derive(Component)]
pub struct RtGeometry;

/// Nur im Raster-Modus sichtbar: halbtransparente Bodenmarkierungen sähen mit der niedrigen
/// Raytracing-Belichtung als grell leuchtende Flächen aus.
#[derive(Component)]
pub struct RasterOnly;

fn apply_raster_only(
    settings: Res<GraphicsSettings>,
    availability: Res<RaytracingAvailability>,
    mut items: Query<&mut Visibility, With<RasterOnly>>,
    added: Query<(), Added<RasterOnly>>,
) {
    if !settings.is_changed() && !availability.is_changed() && added.is_empty() {
        return;
    }
    let wanted = if settings.rt_active(*availability) {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut items {
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

/// Fügt/entfernt `RaytracingMesh3d` an allen markierten Meshes, je nach Raytracing-Modus.
#[allow(clippy::type_complexity)]
fn sync_rt_meshes(
    settings: Res<GraphicsSettings>,
    availability: Res<RaytracingAvailability>,
    mut commands: Commands,
    candidates: Query<
        (Entity, &Mesh3d),
        (With<RtGeometry>, With<MeshMaterial3d<StandardMaterial>>, Without<RaytracingMesh3d>),
    >,
    active_meshes: Query<Entity, With<RaytracingMesh3d>>,
    new_geometry: Query<(), Added<RtGeometry>>,
) {
    let active = settings.rt_active(*availability);
    if active {
        if settings.is_changed() || availability.is_changed() || !new_geometry.is_empty() {
            for (entity, mesh) in &candidates {
                commands.entity(entity).insert(RaytracingMesh3d(mesh.0.clone()));
            }
        }
    } else if settings.is_changed() || availability.is_changed() {
        for entity in &active_meshes {
            commands.entity(entity).remove::<RaytracingMesh3d>();
        }
    }
}

/// Raytracing erst im Spiel einschalten: Solari bleibt im Hauptmenü aus und startet mit der fertig
/// aufgebauten Szene (mit Solari von Anfang an blieb ein später aufgebauter Raum schwarz).
/// Solari-Einstellungen. Mehr Licht-Proben glätten vor allem helle Flächen (Wände) und dämpfen das
/// Rauschen auf dunklen Geräten etwas; den größten Teil der Glättung übernimmt ohnehin das
/// zeitliche Anti-Aliasing. Noch höhere Werte (Proben 64/24, Weltcache 128/200 000) brachten in
/// der vollen Halle die GPU zum Absturz (Windows-Zeitüberschreitung, „Device lost“).
fn solari_lighting() -> SolariLighting {
    // Trailer-Aufnahme: Bildrate spielt keine Rolle, also etwas mehr (mit Reserve unter dem Absturz).
    let trailer = crate::persistence::TRAILER.load(std::sync::atomic::Ordering::Relaxed);
    if trailer {
        return SolariLighting {
            restir: true,
            confidence_weight_cap: 40.0,
            primary_di_samples: 32,
            secondary_di_samples: 12,
            world_cache_max_temporal_samples: 64.0,
            world_cache_direct_light_sample_count: 96,
            world_cache_cell_updates_soft_target: 120_000,
            ..default()
        };
    }
    SolariLighting {
        restir: true,
        confidence_weight_cap: 32.0,
        primary_di_samples: 24,
        secondary_di_samples: 8,
        world_cache_max_temporal_samples: 48.0,
        world_cache_direct_light_sample_count: 64,
        world_cache_cell_updates_soft_target: 80_000,
        ..default()
    }
}

fn open_rt_gate(mut settings: ResMut<GraphicsSettings>) {
    settings.rt_gate = true;
}

fn close_rt_gate(mut settings: ResMut<GraphicsSettings>) {
    settings.rt_gate = false;
}

/// Belichtung im Raytracing-Modus (siehe `apply_rt_light_levels`).
const RT_EXPOSURE_EV100: f32 = 3.0;

/// Helligkeit leuchtender Materialien im Raster- bzw. Raytracing-Modus.
///
/// Im Raster-Modus beleuchten Punktlichter die Szene, die leuchtenden Flächen sind nur Optik
/// (Bloom, ohne Belichtung). Solari kennt dagegen *nur* leuchtende Flächen als Lichtquellen und
/// verrechnet sie mit der Kamera-Belichtung ([`RT_EXPOSURE_EV100`]) – dafür brauchen sie echte,
/// viel höhere Leuchtdichten. Tabelle: (Material, Farbe, Raster, Raytracing).
#[allow(clippy::too_many_arguments)]
fn apply_rt_light_levels(
    settings: Res<GraphicsSettings>,
    availability: Res<RaytracingAvailability>,
    library: Option<Res<crate::procedural::materials::MaterialLibrary>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut wear_materials: ResMut<Assets<crate::procedural::materials::WearMaterial>>,
    mut applied: Local<Option<bool>>,
) {
    let Some(library) = library else { return };
    let rt = settings.rt_active(*availability);
    if *applied == Some(rt) {
        return;
    }
    let first = applied.is_none();
    *applied = Some(rt);
    // Beim Start im Raster-Modus sind die Materialien schon richtig – nicht anfassen.
    if first && !rt {
        return;
    }
    // Materialien merken sich beim Vorbereiten, ob sie Forward oder Deferred gerendert werden
    // (`DefaultOpaqueRendererMethod`). Ohne Neu-Vorbereitung blieben die beim Start (Raster)
    // angelegten Materialien Forward und würden das Raytracing-Bild einfach übermalen.
    for (_, _material) in materials.iter_mut() {}
    for (_, _material) in wear_materials.iter_mut() {}

    let table: [(&Handle<StandardMaterial>, Color, f32, f32); 5] = [
        (&library.light_panel, Color::srgb(0.95, 0.97, 1.0), 6.0, 500.0),
        (&library.bulb, Color::srgb(1.0, 0.8, 0.5), 40.0, 2500.0),
        (&library.lamp_warm, Color::srgb(1.0, 0.72, 0.42), 14.0, 800.0),
        (&library.fairy, Color::srgb(1.0, 0.70, 0.38), 60.0, 900.0),
        (&library.window_glow, Color::srgb(0.55, 0.65, 0.85), 12.0, 150.0),
    ];
    for (handle, color, raster, raytraced) in table {
        if let Some(mut material) = materials.get_mut(handle) {
            material.emissive = LinearRgba::from(color) * if rt { raytraced } else { raster };
        }
    }
    // Raue Oberflächen glitzern im Raytracing weniger: schwarzer Pulverlack und Doppelboden bekommen
    // dort etwas mehr Rauheit (Spiegelungen der Deckenlampen sind sonst die Hauptquelle des
    // Rauschens auf dunklen Geräten und dem Boden).
    let (black, floor) = if rt { (0.56, 0.20) } else { (0.42, 0.10) };
    if let Some(mut material) = materials.get_mut(&library.powder_black) {
        material.perceptual_roughness = black;
    }
    if let Some(mut material) = materials.get_mut(&library.raised_floor) {
        material.perceptual_roughness = floor;
    }
}

/// Ob DLSS auf diesem System nutzbar ist.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DlssAvailability {
    /// Programm ohne Cargo-Feature `dlss` gebaut.
    #[default]
    NotCompiled,
    /// Feature vorhanden, Hardware/Treiber unterstützen es nicht.
    #[allow(dead_code)]
    Unsupported,
    Supported,
}

impl DlssAvailability {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotCompiled => "nicht enthalten (Build mit --features dlss)",
            Self::Unsupported => "von dieser Hardware nicht unterstützt",
            Self::Supported => "verfügbar",
        }
    }
}

#[cfg(feature = "dlss")]
fn detect_dlss(
    supported: Option<Res<bevy::anti_alias::dlss::DlssSuperResolutionSupported>>,
    mut availability: ResMut<DlssAvailability>,
) {
    let value = if supported.is_some() {
        DlssAvailability::Supported
    } else {
        DlssAvailability::Unsupported
    };
    if *availability != value {
        *availability = value;
    }
}

#[cfg(not(feature = "dlss"))]
fn detect_dlss() {}

// ---------------------------------------------------------------------------------------------
// Kamera
// ---------------------------------------------------------------------------------------------

/// Die eine 3D-Hauptkamera. Sie lebt über alle Zustände hinweg; im Hauptmenü sieht man
/// nur die Clear-Color hinter der UI, im Spiel steuert [`PlayerCamera`] sie.
fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Hauptkamera"),
        Camera3d::default(),
        // HDR für physikalisch plausible Lichtwerte + Bloom für LEDs/Emissives.
        Hdr,
        CameraMainTextureUsages::default(),
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        Msaa::Sample4,
        Projection::Perspective(PerspectiveProjection {
            fov: 60f32.to_radians(),
            near: 0.02,
            ..default()
        }),
        Transform::from_xyz(0.0, 1.7, 3.0).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y),
        PlayerCamera::default(),
    ));
}

/// F2: Kantenglättung durchschalten, F3: Bloom (Schnelltasten, das Menü bietet mehr).
fn quick_toggles(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut settings: ResMut<GraphicsSettings>,
    mut toasts: ResMut<crate::ui::hud::Toasts>,
) {
    if binds.just_pressed(&keys, crate::controls::Bind::Aa) {
        settings.anti_aliasing = settings.anti_aliasing.next();
        toasts.push(format!("Kantenglättung: {}", settings.anti_aliasing.label()));
        settings.save();
    }
    if binds.just_pressed(&keys, crate::controls::Bind::Bloom) {
        settings.bloom = !settings.bloom;
        toasts.push(format!("Bloom: {}", if settings.bloom { "An" } else { "Aus" }));
        settings.save();
    }
}

/// Leichte Farbkorrektur im Raster-Modus: etwas mehr Kontrast und Sättigung gegen den flauen,
/// grauen Gesamteindruck (die Tonemapping-Kurve drückt Mitteltöne sonst zusammen).
fn raster_grading() -> ColorGrading {
    ColorGrading {
        global: ColorGradingGlobal {
            post_saturation: 1.06,
            ..default()
        },
        midtones: ColorGradingSection {
            contrast: 1.07,
            ..default()
        },
        ..default()
    }
}

/// Atmosphäre: bildbasiertes Umgebungslicht (weiche Spiegelungen auf Metall und glatten
/// Flächen, Licht aus allen Richtungen) und in der Halle leichter Tiefendunst. Im Raytracing-Modus
/// aus (Solari berechnet das selbst).
#[allow(clippy::too_many_arguments)]
fn apply_ambience(
    settings: Res<GraphicsSettings>,
    rt_availability: Res<RaytracingAvailability>,
    state: Res<State<AppState>>,
    maps: Option<Res<crate::procedural::envmap::EnvMaps>>,
    camera: Single<Entity, With<PlayerCamera>>,
    ambient: Option<ResMut<GlobalAmbientLight>>,
    mut commands: Commands,
    mut last: Local<Option<(bool, AppState)>>,
) {
    let Some(maps) = maps else { return };
    let on = settings.ambience && !settings.rt_active(*rt_availability);
    let key = (on, *state.get());
    let basement = *state.get() == AppState::TycoonMode;
    // Das Umgebungslicht liefert einen Teil der Grundhelligkeit. Jede Raum-Erzeugung setzt die
    // Grundwerte neu → jeden Frame abgleichen (kostet nur einen Vergleich).
    if let Some(mut ambient) = ambient {
        let wanted = match (basement, on) {
            (true, true) => 8.0,
            (true, false) => 25.0,
            (false, true) => 40.0,
            (false, false) => 120.0,
        };
        if ambient.brightness != wanted {
            ambient.brightness = wanted;
        }
    }
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    let mut camera = commands.entity(*camera);
    if on {
        camera.insert(if basement {
            maps.basement.light(90.0)
        } else {
            maps.hall.light(120.0)
        });
        if basement {
            camera.remove::<DistanceFog>();
        } else {
            camera.insert(DistanceFog {
                color: Color::srgb(0.30, 0.34, 0.40),
                falloff: FogFalloff::from_visibility(200.0),
                ..default()
            });
        }
    } else {
        camera.remove::<(EnvironmentMapLight, DistanceFog)>();
    }
}

/// Überträgt [`GraphicsSettings`] auf die Kamera, sobald sich etwas ändert.
fn apply_camera_settings(
    settings: Res<GraphicsSettings>,
    availability: Res<DlssAvailability>,
    rt_availability: Res<RaytracingAvailability>,
    camera: Single<(Entity, &mut Msaa), With<PlayerCamera>>,
    mut default_method: ResMut<DefaultOpaqueRendererMethod>,
    mut windows: Query<&mut Window>,
    mut commands: Commands,
) {
    if !settings.is_changed() && !availability.is_changed() && !rt_availability.is_changed() {
        return;
    }
    let rt_active = settings.rt_active(*rt_availability);
    let (entity, mut msaa) = camera.into_inner();
    let mut camera = commands.entity(entity);
    let dlss_active = settings.dlss && *availability == DlssAvailability::Supported;

    // --- Kantenglättung -----------------------------------------------------------------------
    let aa = settings.effective_aa(dlss_active, rt_active);
    camera.remove::<(Smaa, Fxaa)>();
    *msaa = match aa {
        AntiAliasing::Msaa2 => Msaa::Sample2,
        AntiAliasing::Msaa4 => Msaa::Sample4,
        AntiAliasing::Msaa8 => Msaa::Sample8,
        _ => Msaa::Off,
    };
    match aa {
        AntiAliasing::Fxaa => {
            camera.insert(Fxaa::default());
        }
        AntiAliasing::SmaaLow => {
            camera.insert(Smaa {
                preset: SmaaPreset::Low,
            });
        }
        AntiAliasing::SmaaMedium => {
            camera.insert(Smaa {
                preset: SmaaPreset::Medium,
            });
        }
        AntiAliasing::SmaaHigh => {
            camera.insert(Smaa {
                preset: SmaaPreset::High,
            });
        }
        _ => {}
    }

    // --- DLSS ---------------------------------------------------------------------------------
    #[cfg(feature = "dlss")]
    {
        use bevy::anti_alias::dlss::Dlss;
        use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass};
        use bevy::render::camera::{MipBias, TemporalJitter};
        if dlss_active {
            camera.insert((
                Dlss::default(),
                TemporalJitter::default(),
                MipBias::default(),
                DepthPrepass,
                MotionVectorPrepass,
            ));
        } else {
            camera.remove::<(Dlss, TemporalJitter, MipBias, MotionVectorPrepass)>();
        }
    }

    // --- Nachbearbeitung ------------------------------------------------------------------------
    if settings.bloom {
        camera.insert(Bloom::NATURAL);
    } else {
        camera.remove::<Bloom>();
    }
    // Schärfen verstärkt das Raytracing-Rauschen → im RT-Modus aus.
    if settings.sharpen && !rt_active {
        camera.insert(ContrastAdaptiveSharpening {
            enabled: true,
            sharpening_strength: 0.6,
            denoise: false,
        });
    } else {
        camera.remove::<ContrastAdaptiveSharpening>();
    }

    // --- Raytracing (Solari) ------------------------------------------------------------------
    // Solari braucht Deferred Rendering, kein MSAA und STORAGE_BINDING auf der Haupttextur. Mit
    // Raytracing sind SSAO und SSR überflüssig (echte Schatten, indirektes Licht, Spiegelungen).
    if rt_active {
        // Solari liefert verrauschtes Licht; ohne DLSS Ray Reconstruction entrauscht temporales AA
        // (Verlauf über mehrere Frames). Kostet etwas Schärfe bei Bewegung.
        camera.insert(TemporalAntiAliasing::default());
        camera.insert((
            // ReSTIR: schärfere, stabilere Schatten.
            // Statische Szene → längerer Verlauf und mehr Licht-Samples pro Pixel = deutlich
            // weniger Rauschen (Standard: 8 / 8).
            solari_lighting(),
            CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            // "Gemütliches" Licht: leicht wärmer, etwas satter.
            ColorGrading {
                global: ColorGradingGlobal {
                    temperature: 0.03,
                    post_saturation: 1.05,
                    ..default()
                },
                ..default()
            },
        ));
        // Solari rechnet Emissive physikalisch mit der Belichtung; EV 3 passt zu den RT-Lampenstärken
        // in `apply_rt_light_levels` (Bevys Standard EV 9.7 würde alles fast schwarz zeigen).
        camera.insert(bevy::camera::Exposure { ev100: RT_EXPOSURE_EV100 });
        camera.remove::<(ScreenSpaceAmbientOcclusion, ScreenSpaceReflections)>();
        default_method.set_to_deferred();
    } else {
        camera.remove::<(SolariLighting, TemporalAntiAliasing)>();
        camera.insert(raster_grading());
        camera.insert(bevy::camera::Exposure::default());
        // MSAA verträgt keine Storage-Texturen → Standard-Nutzung wiederherstellen.
        camera.insert(CameraMainTextureUsages::default());
    }

    // --- SSAO ---------------------------------------------------------------------------------
    match settings.ssao_eff() {
        _ if rt_active => {}
        Ssao::Off => {
            camera.remove::<ScreenSpaceAmbientOcclusion>();
        }
        level => {
            camera.insert(ScreenSpaceAmbientOcclusion {
                quality_level: match level {
                    Ssao::Low => ScreenSpaceAmbientOcclusionQualityLevel::Low,
                    Ssao::Medium => ScreenSpaceAmbientOcclusionQualityLevel::Medium,
                    _ => ScreenSpaceAmbientOcclusionQualityLevel::High,
                },
                ..default()
            });
        }
    }

    // --- Reflexionen (brauchen Deferred Rendering) ----------------------------------------------
    match settings.reflections {
        _ if rt_active => {}
        Reflections::Off => {
            camera.remove::<ScreenSpaceReflections>();
            default_method.set_to_forward();
        }
        Reflections::ScreenSpace => {
            camera.insert(ScreenSpaceReflections {
                // Nur wirklich glatte Flächen spiegeln per SSR: bei rauen wird die Reflexion
                // stochastisch (ohne TAA = weißes Flimmern). Raues Material nutzt das Umgebungslicht.
                min_perceptual_roughness: 0.0..0.04,
                max_perceptual_roughness: 0.24..0.36,
                linear_steps: 20,
                bisection_steps: 5,
                ..default()
            });
            default_method.set_to_deferred();
        }
    }

    // --- Verdeckungs-Culling ---------------------------------------------------------------------
    // Braucht den Depth-Prepass und verträgt sich nicht mit Deferred (SSR, Raytracing).
    let deferred = rt_active || settings.reflections != Reflections::Off;
    if settings.occlusion && !deferred {
        camera.insert((
            bevy::core_pipeline::prepass::DepthPrepass,
            bevy::render::occlusion_culling::OcclusionCulling,
        ));
    } else {
        camera.remove::<bevy::render::occlusion_culling::OcclusionCulling>();
    }

    // --- Fenster -------------------------------------------------------------------------------
    for mut window in &mut windows {
        window.present_mode = if settings.vsync {
            bevy::window::PresentMode::AutoVsync
        } else {
            bevy::window::PresentMode::AutoNoVsync
        };
    }
}

/// Markiert Lichter, die laut Szene Schatten werfen dürfen. `rank` (1 = wichtigstes Licht)
/// bestimmt, ab welcher Schattenqualität das Licht dabei ist: Niedrig = Rang 1, Mittel = bis
/// Rang 2, Hoch = bis Rang 3. Jedes Schattenlicht rendert die Szene sechsmal (Würfelkarte) und
/// ist die mit Abstand teuerste Einstellung – "Aus" schaltet alle ab.
#[derive(Component, Debug, Clone, Copy)]
pub struct ShadowLight {
    pub rank: u8,
}

impl ShadowQuality {
    fn lights(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 3,
        }
    }
}

/// Wendet Schattenqualität und Detailgrad auf Bauteile an: Geräte werfen nur bei "Hoch"
/// Schatten, Feindetails verschwinden ab der Detail-Entfernung.
fn apply_part_settings(
    settings: Res<GraphicsSettings>,
    mut commands: Commands,
    devices: Query<(Entity, Has<InteriorPart>, Has<DetailPart>), With<DeviceVisual>>,
    new_devices: Query<(Entity, Has<InteriorPart>, Has<DetailPart>), Added<DeviceVisual>>,
    details: Query<(Entity, Has<InteriorPart>), With<DetailPart>>,
    new_details: Query<(Entity, Has<InteriorPart>), Added<DetailPart>>,
) {
    let changed = settings.is_changed();
    if changed || !new_devices.is_empty() {
        let casts = settings.shadows_eff() == ShadowQuality::High;
        let targets: Vec<(Entity, bool, bool)> = if changed {
            devices.iter().collect()
        } else {
            new_devices.iter().collect()
        };
        for (entity, interior, detail) in targets {
            // Innenleben (Platinen, RAM, Laufwerke …) und Kleinstteile (Lüfterblätter) werfen kaum
            // sichtbare Schatten, die Schattenpässe kosten aber pro Teil und Licht Zeit.
            if casts && !interior && !detail {
                commands.entity(entity).remove::<NotShadowCaster>();
            } else {
                commands.entity(entity).insert(NotShadowCaster);
            }
        }
    }
    if changed || !new_details.is_empty() {
        let targets: Vec<(Entity, bool)> = if changed {
            details.iter().collect()
        } else {
            new_details.iter().collect()
        };
        for (entity, interior) in targets {
            // Innenleben ist nie weiter sichtbar als INTERIOR_RANGE, Feindetails nie weiter
            // als der Detail-Abstand.
            let mut limit = settings.detail.cutoff();
            if interior {
                limit = Some(limit.map_or(crate::procedural::visuals::INTERIOR_RANGE, |d| {
                    d.min(crate::procedural::visuals::INTERIOR_RANGE)
                }));
            }
            match limit {
                Some(distance) => {
                    commands.entity(entity).insert(VisibilityRange {
                        start_margin: 0.0..0.0,
                        end_margin: distance..distance * 1.15,
                        use_aabb: false,
                    });
                }
                None => {
                    commands.entity(entity).remove::<VisibilityRange>();
                }
            }
        }
    }
}

fn apply_shadow_settings(
    settings: Res<GraphicsSettings>,
    rt_availability: Res<RaytracingAvailability>,
    mut point_map: ResMut<PointLightShadowMap>,
    mut dir_map: ResMut<DirectionalLightShadowMap>,
    mut lights: Query<(&ShadowLight, &mut PointLight)>,
    mut spots: Query<(&ShadowLight, &mut SpotLight)>,
    new_lights: Query<(), Added<ShadowLight>>,
) {
    if !settings.is_changed() && !rt_availability.is_changed() && new_lights.is_empty() {
        return;
    }
    if point_map.size != settings.shadows.map_size() {
        point_map.size = settings.shadows.map_size();
    }
    if dir_map.size != settings.shadows.directional_size() {
        dir_map.size = settings.shadows.directional_size();
    }
    // Mit Raytracing ersetzt Solari die Schattenkarten.
    let quality = settings.shadows_eff();
    let enabled = quality != ShadowQuality::Off && !settings.rt_active(*rt_availability);
    for (marker, mut light) in &mut lights {
        let wanted = enabled && marker.rank != 0 && marker.rank <= quality.lights();
        if light.shadow_maps_enabled != wanted {
            light.shadow_maps_enabled = wanted;
        }
    }
    for (marker, mut light) in &mut spots {
        let wanted = enabled && marker.rank != 0 && marker.rank <= quality.lights();
        if light.shadow_maps_enabled != wanted {
            light.shadow_maps_enabled = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msaa_is_replaced_when_effects_need_prepasses() {
        let mut s = GraphicsSettings {
            anti_aliasing: AntiAliasing::Msaa4,
            ..default()
        };
        assert_eq!(s.effective_aa(false, false), AntiAliasing::Msaa4);
        assert_eq!(s.effective_aa(false, true), AntiAliasing::SmaaHigh);
        s.ssao = Ssao::Medium;
        assert_eq!(s.effective_aa(false, false), AntiAliasing::SmaaHigh);
        s.anti_aliasing = AntiAliasing::Fxaa;
        assert_eq!(s.effective_aa(false, false), AntiAliasing::Fxaa);
        assert_eq!(s.effective_aa(true, false), AntiAliasing::Off);
    }

    #[test]
    fn higher_shadow_quality_enables_more_lights() {
        let counts: Vec<u8> = ShadowQuality::ALL.iter().map(|q| q.lights()).collect();
        assert_eq!(counts, [0, 1, 2, 3]);
    }

    #[test]
    fn options_cycle_and_parse() {
        assert_eq!(AntiAliasing::SmaaHigh.next(), AntiAliasing::Off);
        assert_eq!(AntiAliasing::Off.prev(), AntiAliasing::SmaaHigh);
        assert_eq!(Ssao::parse("High"), Some(Ssao::High));
        assert_eq!(Detail::parse("Nope"), None);
    }
}
