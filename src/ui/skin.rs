//! Prozedurale UI-Texturen: abgerundete Panels mit Verlauf, feinem Rauschen und Kontur sowie
//! Vorschaubilder für die Kleinanzeigen. Panels werden mit der Komponente [`Panel`] markiert;
//! [`apply_panel_skin`] ersetzt dann die Hintergrundfarbe durch ein 9-Slice-Bild.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::{BorderRect, SliceScaleMode, TextureSlicer};
use bevy::ui::widget::NodeImageMode;

use crate::core::catalog::Category;

pub struct SkinPlugin;

impl Plugin for SkinPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_skin)
            .add_systems(PostUpdate, apply_panel_skin.before(bevy::ui::UiSystems::Prepare));
    }
}

/// Art des Panels.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// Dunkle Standardfläche (HUD, Drawer, Menüs).
    Dark,
    /// Etwas hellere Karte auf einem dunklen Panel.
    Card,
    /// Weiße Karte (Kleinanzeigen).
    Light,
    /// Hellgraue Fläche (Kleinanzeigen-Hintergrund).
    LightGray,
}

#[derive(Resource)]
pub struct Skin {
    dark: Handle<Image>,
    card: Handle<Image>,
    light: Handle<Image>,
    light_gray: Handle<Image>,
    /// Vorschaubilder je Kategorie (Reihenfolge wie [`Category::ORDER`]).
    thumbs: Vec<Handle<Image>>,
}

impl Skin {
    /// Vorschaubild für eine Hardware-Kategorie.
    pub fn thumb(&self, category: Category) -> Handle<Image> {
        let index = Category::ORDER.iter().position(|c| *c == category).unwrap_or(0);
        self.thumbs[index % self.thumbs.len()].clone()
    }
}

const SIZE: u32 = 48;
const RADIUS: f32 = 10.0;
const SLICE: f32 = 14.0;

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca6b) ^ seed.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65535.0
}

fn to_image(data: Vec<u8>, size: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Abgerundetes Panel: vertikaler Verlauf, Rauschen, helle Oberkante, Kontur.
struct PanelStyle {
    top: [f32; 4],
    bottom: [f32; 4],
    border: [f32; 4],
    highlight: f32,
    noise: f32,
    scanlines: f32,
    radius: f32,
}

fn panel_image(style: &PanelStyle) -> Image {
    let n = SIZE as f32;
    let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            // Abstand zum abgerundeten Rechteck (vorzeichenbehaftet, <0 = innen).
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let cx = (px - n / 2.0).abs() - (n / 2.0 - style.radius);
            let cy = (py - n / 2.0).abs() - (n / 2.0 - style.radius);
            let dist = Vec2::new(cx.max(0.0), cy.max(0.0)).length() + cx.max(cy).min(0.0) - style.radius;
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                data.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let t = py / n;
            let mut c = lerp4(style.top, style.bottom, t);
            // Rauschen und feine Zeilen.
            let noise = (hash(x, y, 7) - 0.5) * style.noise;
            let line = if y % 3 == 0 { -style.scanlines } else { 0.0 };
            for channel in c.iter_mut().take(3) {
                *channel = (*channel + noise + line).clamp(0.0, 1.0);
            }
            // Helle Oberkante (innerhalb der Kontur).
            if (-2.5..-1.0).contains(&dist) && py < n * 0.5 {
                let fade = 1.0 - (py / (n * 0.5));
                for channel in c.iter_mut().take(3) {
                    *channel = (*channel + style.highlight * fade).clamp(0.0, 1.0);
                }
            }
            // Kontur.
            let edge = ((dist + 1.0).clamp(0.0, 1.0)) * style.border[3];
            let c = lerp4(c, [style.border[0], style.border[1], style.border[2], c[3].max(style.border[3])], edge);
            let alpha = c[3] * coverage;
            data.extend_from_slice(&[
                (c[0] * 255.0) as u8,
                (c[1] * 255.0) as u8,
                (c[2] * 255.0) as u8,
                (alpha * 255.0) as u8,
            ]);
        }
    }
    to_image(data, SIZE)
}

/// Vorschaubild: Farbverlauf mit Vignette und Rauschen – wie ein Produktfoto vor Studiohintergrund.
fn thumb_image(hue: f32) -> Image {
    const S: u32 = 64;
    let base = Color::hsl(hue, 0.45, 0.42).to_srgba();
    let light = Color::hsl(hue, 0.35, 0.66).to_srgba();
    let mut data = Vec::with_capacity((S * S * 4) as usize);
    for y in 0..S {
        for x in 0..S {
            let u = x as f32 / (S - 1) as f32;
            let v = y as f32 / (S - 1) as f32;
            let diagonal = ((u + v) * 0.5).clamp(0.0, 1.0);
            let r = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
            let vignette = (1.0 - r * 0.9).clamp(0.35, 1.0);
            let noise = (hash(x, y, 31) - 0.5) * 0.05;
            let mix = |a: f32, b: f32| ((a + (b - a) * (1.0 - diagonal)) * vignette + noise).clamp(0.0, 1.0);
            data.extend_from_slice(&[
                (mix(base.red, light.red) * 255.0) as u8,
                (mix(base.green, light.green) * 255.0) as u8,
                (mix(base.blue, light.blue) * 255.0) as u8,
                255,
            ]);
        }
    }
    to_image(data, S)
}

fn create_skin(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let dark = panel_image(&PanelStyle {
        top: [0.075, 0.095, 0.130, 0.90],
        bottom: [0.030, 0.040, 0.060, 0.93],
        border: [0.25, 0.75, 1.0, 0.38],
        highlight: 0.05,
        noise: 0.025,
        scanlines: 0.012,
        radius: RADIUS,
    });
    let card = panel_image(&PanelStyle {
        top: [0.105, 0.130, 0.175, 0.86],
        bottom: [0.055, 0.070, 0.100, 0.90],
        border: [0.30, 0.62, 0.85, 0.30],
        highlight: 0.06,
        noise: 0.025,
        scanlines: 0.010,
        radius: RADIUS,
    });
    let light = panel_image(&PanelStyle {
        top: [1.0, 1.0, 1.0, 1.0],
        bottom: [0.975, 0.98, 0.975, 1.0],
        border: [0.82, 0.84, 0.82, 1.0],
        highlight: 0.0,
        noise: 0.006,
        scanlines: 0.0,
        radius: 7.0,
    });
    let light_gray = panel_image(&PanelStyle {
        top: [0.945, 0.952, 0.945, 1.0],
        bottom: [0.925, 0.932, 0.925, 1.0],
        border: [0.78, 0.80, 0.78, 1.0],
        highlight: 0.0,
        noise: 0.008,
        scanlines: 0.0,
        radius: 8.0,
    });
    let count = Category::ORDER.len();
    let thumbs = (0..count)
        .map(|i| images.add(thumb_image(i as f32 / count as f32 * 300.0 + 150.0)))
        .collect();
    commands.insert_resource(Skin {
        dark: images.add(dark),
        card: images.add(card),
        light: images.add(light),
        light_gray: images.add(light_gray),
        thumbs,
    });
}

/// Ersetzt bei frisch erzeugten [`Panel`]n die Hintergrundfarbe durch das passende Bild.
pub fn apply_panel_skin(
    mut commands: Commands,
    skin: Option<Res<Skin>>,
    panels: Query<(Entity, &Panel), Added<Panel>>,
) {
    let Some(skin) = skin else { return };
    for (entity, kind) in &panels {
        let handle = match kind {
            Panel::Dark => skin.dark.clone(),
            Panel::Card => skin.card.clone(),
            Panel::Light => skin.light.clone(),
            Panel::LightGray => skin.light_gray.clone(),
        };
        // Bilder werden im Inhaltsbereich (ohne Padding) gezeichnet – daher als eigener, den
        // ganzen Rahmen füllender Kindknoten hinter dem Inhalt.
        commands
            .entity(entity)
            .remove::<(BackgroundColor, BorderColor)>()
            .with_child((
                Name::new("Panel-Hintergrund"),
                sliced(handle),
                ZIndex(-1),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(0),
                    bottom: px(0),
                    ..default()
                },
            ));
    }
}

/// 9-Slice-Bild für Panels.
pub fn sliced(handle: Handle<Image>) -> ImageNode {
    ImageNode::new(handle).with_mode(NodeImageMode::Sliced(TextureSlicer {
        border: BorderRect::all(SLICE),
        center_scale_mode: SliceScaleMode::Stretch,
        sides_scale_mode: SliceScaleMode::Stretch,
        max_corner_scale: 1.0,
    }))
}
