//! Materialien: Standard-PBR-Bibliothek + Staub-/Verschleiß-Material (Shader-Erweiterung).

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::textures;
use crate::core::wear::Condition;

/// Der Shader ist per `embedded_asset!` ins Binary eingebettet (siehe `ProceduralPlugin`),
/// das Spiel braucht also keinen `assets`-Ordner.
const WEAR_SHADER_PATH: &str = "embedded://datacenter_tycoon/procedural/shaders/wear.wesl";

/// Erweiterung des StandardMaterials um prozeduralen Staub und Verschleiß
/// (siehe `src/procedural/shaders/wear.wesl`).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WearExtension {
    /// x = Staub, y = Verschleiß, z = Seed, w = reserviert (16-Byte-Ausrichtung).
    #[uniform(100)]
    pub params: Vec4,
}

impl MaterialExtension for WearExtension {
    fn fragment_shader() -> ShaderRef {
        WEAR_SHADER_PATH.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        WEAR_SHADER_PATH.into()
    }
}

pub type WearMaterial = ExtendedMaterial<StandardMaterial, WearExtension>;

/// Status-LED-Farben (Index = [`LedState`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedState {
    Off = 0,
    Cool = 1,
    Warm = 2,
    Hot = 3,
    Critical = 4,
}

/// Zentrale Bibliothek wiederverwendeter Materialien.
///
/// Gemeinsam genutzte Handles sind wichtig für die Performance: Bevy fasst Meshes mit
/// identischem Mesh+Material automatisch zu instanzierten Draw-Calls zusammen.
#[derive(Resource)]
pub struct MaterialLibrary {
    pub rust: Handle<StandardMaterial>,
    pub steel_grey: Handle<StandardMaterial>,
    pub powder_black: Handle<StandardMaterial>,
    pub bare_metal: Handle<StandardMaterial>,
    pub hole_dark: Handle<StandardMaterial>,
    pub pcb: Handle<StandardMaterial>,
    pub gold: Handle<StandardMaterial>,
    pub copper: Handle<StandardMaterial>,
    pub led_amber: Handle<StandardMaterial>,
    pub label_white: Handle<StandardMaterial>,
    pub lcd: Handle<StandardMaterial>,
    pub plastic_black: Handle<StandardMaterial>,
    pub plastic_white: Handle<StandardMaterial>,
    pub plastic_blue: Handle<StandardMaterial>,
    pub chip: Handle<StandardMaterial>,
    pub rack_led_blue: Handle<StandardMaterial>,
    pub leds: [Handle<StandardMaterial>; 5],
    pub cable: Handle<StandardMaterial>,
    pub cable_alert: Handle<StandardMaterial>,
    pub ghost_ok: Handle<StandardMaterial>,
    pub ghost_bad: Handle<StandardMaterial>,
    // Umgebung
    pub concrete: Handle<StandardMaterial>,
    pub basement_wall: Handle<StandardMaterial>,
    pub raised_floor: Handle<StandardMaterial>,
    pub hall_wall: Handle<StandardMaterial>,
    pub ceiling_dark: Handle<StandardMaterial>,
    pub light_panel: Handle<StandardMaterial>,
    pub bulb: Handle<StandardMaterial>,
    pub wood: Handle<StandardMaterial>,
    pub tape_yellow: Handle<StandardMaterial>,
    pub floor_marking: Handle<StandardMaterial>,
    pub pipe: Handle<StandardMaterial>,
    pub screen_idle: Handle<StandardMaterial>,
    pub window_glow: Handle<StandardMaterial>,
    /// Warmes Lampenlicht (Arbeits-/Schreibtischlampe) und Lichterkette – leuchtende Flächen
    /// sind im Raytracing-Modus echte Lichtquellen.
    pub lamp_warm: Handle<StandardMaterial>,
    pub fairy: Handle<StandardMaterial>,
    /// Verzinktes Lüftungsblech, roter Lack (Feuerlöscher, Löschleitung), grünes Notausgang-Licht,
    /// dunkles Glas (Türfenster).
    pub duct: Handle<StandardMaterial>,
    pub red_paint: Handle<StandardMaterial>,
    pub exit_green: Handle<StandardMaterial>,
    pub glass_dark: Handle<StandardMaterial>,
    /// Dezent eingefärbte Boden-Streifen für Kalt- und Warmgang.
    pub aisle_cold: Handle<StandardMaterial>,
    pub aisle_hot: Handle<StandardMaterial>,
    /// Kellerrequisiten: Pappe und ein blaues Fass.
    pub cardboard: Handle<StandardMaterial>,
    pub barrel: Handle<StandardMaterial>,
}

/// Benannte Materialien aus der Bibliothek (für generische Teilelisten der Generatoren).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibMat {
    Pcb,
    Gold,
    Copper,
    BareMetal,
    PlasticBlack,
    PlasticWhite,
    PlasticBlue,
    /// Dunkelgraue IC-Gehäuse (DRAM, Controller).
    Chip,
    HoleDark,
    Rust,
    SteelGrey,
    PowderBlack,
    RackLedBlue,
    LedGreen,
    LedAmber,
    LabelWhite,
    Lcd,
}

impl MaterialLibrary {
    pub fn led(&self, state: LedState) -> Handle<StandardMaterial> {
        self.leds[state as usize].clone()
    }

    pub fn get(&self, mat: LibMat) -> Handle<StandardMaterial> {
        match mat {
            LibMat::Pcb => self.pcb.clone(),
            LibMat::Gold => self.gold.clone(),
            LibMat::Copper => self.copper.clone(),
            LibMat::BareMetal => self.bare_metal.clone(),
            LibMat::PlasticBlack => self.plastic_black.clone(),
            LibMat::PlasticWhite => self.plastic_white.clone(),
            LibMat::PlasticBlue => self.plastic_blue.clone(),
            LibMat::Chip => self.chip.clone(),
            LibMat::HoleDark => self.hole_dark.clone(),
            LibMat::Rust => self.rust.clone(),
            LibMat::SteelGrey => self.steel_grey.clone(),
            LibMat::PowderBlack => self.powder_black.clone(),
            LibMat::RackLedBlue => self.rack_led_blue.clone(),
            LibMat::LedGreen => self.leds[LedState::Cool as usize].clone(),
            LibMat::LedAmber => self.led_amber.clone(),
            LibMat::LabelWhite => self.label_white.clone(),
            LibMat::Lcd => self.lcd.clone(),
        }
    }
}

fn pbr(color: Color, metallic: f32, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        metallic,
        perceptual_roughness: roughness,
        ..default()
    }
}

fn emissive(color: Color, strength: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        emissive: LinearRgba::from(color) * strength,
        ..default()
    }
}

fn textured(texture: Handle<Image>, metallic: f32, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        metallic,
        perceptual_roughness: roughness,
        ..default()
    }
}

fn textured_n(texture: Handle<Image>, normal: Handle<Image>, metallic: f32, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        normal_map_texture: Some(normal),
        metallic,
        perceptual_roughness: roughness,
        ..default()
    }
}

fn ghost(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color.with_alpha(0.35),
        emissive: LinearRgba::from(color) * 0.8,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    }
}

pub fn create_material_library(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut tex_pair = |(color, normal): (Image, Image)| (images.add(color), images.add(normal));
    let (rust_tex, rust_nrm) = tex_pair(textures::rust_pbr());
    let (concrete_tex, concrete_nrm) = tex_pair(textures::concrete_pbr());
    let (raised_tex, raised_nrm) = tex_pair(textures::raised_floor_pbr());
    let (wall_tex, wall_nrm) = tex_pair(textures::wall_pbr());
    let (hall_wall_tex, hall_wall_nrm) = tex_pair(textures::hall_wall_pbr());
    let (ceiling_tex, ceiling_nrm) = tex_pair(textures::ceiling_pbr());
    let pcb_tex = images.add(textures::pcb_texture());
    let grain_nrm = images.add(textures::powder_coat_normal());

    let mut add = |m: StandardMaterial| materials.add(m);

    let library = MaterialLibrary {
        rust: add(textured_n(rust_tex, rust_nrm, 0.35, 0.85)),
        steel_grey: add(pbr(Color::srgb(0.55, 0.57, 0.60), 0.6, 0.5)),
        powder_black: add(StandardMaterial {
            normal_map_texture: Some(grain_nrm),
            ..pbr(Color::srgb(0.065, 0.068, 0.075), 0.25, 0.42)
        }),
        bare_metal: add(pbr(Color::srgb(0.78, 0.79, 0.80), 1.0, 0.32)),
        hole_dark: add(pbr(Color::srgb(0.01, 0.01, 0.01), 0.0, 0.9)),
        pcb: add(textured(pcb_tex, 0.1, 0.6)),
        gold: add(pbr(Color::srgb(1.0, 0.78, 0.34), 1.0, 0.25)),
        copper: add(pbr(Color::srgb(0.95, 0.55, 0.38), 1.0, 0.3)),
        led_amber: add(emissive(Color::srgb(1.0, 0.6, 0.1), 10.0)),
        label_white: add(pbr(Color::srgb(0.85, 0.86, 0.85), 0.0, 0.7)),
        lcd: add(emissive(Color::srgb(0.25, 0.75, 0.95), 3.0)),
        plastic_black: add(pbr(Color::srgb(0.02, 0.02, 0.022), 0.0, 0.6)),
        plastic_white: add(pbr(Color::srgb(0.80, 0.80, 0.76), 0.0, 0.55)),
        plastic_blue: add(pbr(Color::srgb(0.05, 0.16, 0.55), 0.0, 0.5)),
        chip: add(pbr(Color::srgb(0.045, 0.047, 0.05), 0.2, 0.35)),
        rack_led_blue: add(emissive(Color::srgb(0.15, 0.45, 1.0), 8.0)),
        leds: [
            add(pbr(Color::srgb(0.05, 0.05, 0.05), 0.0, 0.4)),
            add(emissive(Color::srgb(0.1, 1.0, 0.25), 12.0)),
            add(emissive(Color::srgb(1.0, 0.85, 0.1), 12.0)),
            add(emissive(Color::srgb(1.0, 0.4, 0.05), 14.0)),
            add(emissive(Color::srgb(1.0, 0.05, 0.03), 18.0)),
        ],
        // Gelbe 12-V-Stromkabel: heben sich vom schwarzen Gehäuse ab.
        cable: add(pbr(Color::srgb(0.85, 0.62, 0.05), 0.0, 0.5)),
        cable_alert: add(StandardMaterial {
            base_color: Color::srgb(0.5, 0.04, 0.03),
            emissive: LinearRgba::rgb(2.0, 0.05, 0.02),
            perceptual_roughness: 0.45,
            ..default()
        }),
        ghost_ok: add(ghost(Color::srgb(0.2, 1.0, 0.35))),
        ghost_bad: add(ghost(Color::srgb(1.0, 0.15, 0.1))),
        concrete: add(textured_n(concrete_tex, concrete_nrm, 0.0, 0.95)),
        basement_wall: add(textured_n(wall_tex, wall_nrm, 0.0, 0.92)),
        raised_floor: add(textured_n(raised_tex, raised_nrm, 0.10, 0.10)),
        hall_wall: add(textured_n(hall_wall_tex, hall_wall_nrm, 0.0, 0.62)),
        ceiling_dark: add(textured_n(ceiling_tex, ceiling_nrm, 0.1, 0.8)),
        duct: add(pbr(Color::srgb(0.66, 0.68, 0.71), 0.9, 0.38)),
        red_paint: add(pbr(Color::srgb(0.62, 0.04, 0.03), 0.0, 0.42)),
        exit_green: add(emissive(Color::srgb(0.1, 0.9, 0.3), 5.0)),
        cardboard: add(pbr(Color::srgb(0.40, 0.31, 0.21), 0.0, 0.92)),
        barrel: add(pbr(Color::srgb(0.08, 0.17, 0.36), 0.45, 0.48)),
        aisle_cold: add(StandardMaterial {
            base_color: Color::srgba(0.25, 0.55, 0.95, 0.10),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.6,
            ..default()
        }),
        aisle_hot: add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.45, 0.12, 0.07),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.6,
            ..default()
        }),
        glass_dark: add(StandardMaterial {
            base_color: Color::srgb(0.03, 0.05, 0.07),
            metallic: 0.0,
            perceptual_roughness: 0.08,
            reflectance: 0.8,
            ..default()
        }),
        light_panel: add(emissive(Color::srgb(0.95, 0.97, 1.0), 6.0)),
        bulb: add(emissive(Color::srgb(1.0, 0.8, 0.5), 40.0)),
        wood: add(pbr(Color::srgb(0.32, 0.21, 0.12), 0.0, 0.75)),
        tape_yellow: add(pbr(Color::srgb(0.85, 0.65, 0.05), 0.0, 0.7)),
        floor_marking: add(pbr(Color::srgb(0.9, 0.9, 0.9), 0.0, 0.6)),
        pipe: add(pbr(Color::srgb(0.42, 0.40, 0.36), 0.8, 0.55)),
        screen_idle: add(emissive(Color::srgb(0.02, 0.04, 0.12), 2.0)),
        // Kühles Mondlicht vom Kellerfenster – Kontrast zum warmen Lampenlicht.
        window_glow: add(emissive(Color::srgb(0.55, 0.65, 0.85), 12.0)),
        lamp_warm: add(emissive(Color::srgb(1.0, 0.72, 0.42), 14.0)),
        fairy: add(emissive(Color::srgb(1.0, 0.70, 0.38), 60.0)),
    };
    commands.insert_resource(library);
}

/// Schlüssel für zwischengespeicherte Verschleiß-Materialien. Staub/Verschleiß werden in
/// 8 Stufen quantisiert, damit viele Karten dieselben Materialien teilen (Batching).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct WearKey {
    color: [u8; 3],
    metallic: u8,
    roughness: u8,
    dust: u8,
    wear: u8,
}

#[derive(Resource, Default)]
pub struct WearMaterialCache(HashMap<WearKey, Handle<WearMaterial>>);

impl WearMaterialCache {
    /// Liefert (oder erzeugt) ein Verschleiß-Material für Grundfarbe + Zustand.
    pub fn get(
        &mut self,
        assets: &mut Assets<WearMaterial>,
        color: Color,
        metallic: f32,
        roughness: f32,
        condition: Condition,
    ) -> Handle<WearMaterial> {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 7.0).round() as u8;
        let srgb = color.to_srgba();
        let key = WearKey {
            color: [srgb.red, srgb.green, srgb.blue].map(|c| (c * 255.0).round() as u8),
            metallic: q(metallic),
            roughness: q(roughness),
            dust: q(condition.dust),
            wear: q(condition.wear),
        };
        self.0
            .entry(key)
            .or_insert_with(|| {
                let seed = (key.dust as f32 * 3.1 + key.wear as f32 * 1.7) % 7.0;
                assets.add(ExtendedMaterial {
                    base: StandardMaterial {
                        base_color: color,
                        metallic,
                        perceptual_roughness: roughness,
                        ..default()
                    },
                    extension: WearExtension {
                        params: Vec4::new(
                            key.dust as f32 / 7.0,
                            key.wear as f32 / 7.0,
                            seed,
                            0.0,
                        ),
                    },
                })
            })
            .clone()
    }
}
