//! Prozedurale Umgebungs-Cubemaps (bildbasiertes Licht): ohne sie sehen Metall und glatte
//! Flächen nur im direkten Licht der Lampen gut aus und sonst schwarz. Die Karten zeigen grob,
//! wie der Raum aussieht (helle Deckenpanele, graue Wände, Boden) und liefern so weiche
//! Spiegelungen und ein glaubwürdiges Umgebungslicht.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};

/// Kantenlänge einer Würfelseite (Pixel). Klein genug für Weichzeichnung durch die Filterung.
const FACE: u32 = 32;

#[derive(Resource)]
pub struct EnvMaps {
    pub hall: EnvPair,
    pub basement: EnvPair,
    pub studio: EnvPair,
}

/// Diffuse und spiegelnde Karte desselben Raums. Die spiegelnde ist heller: Lampen und Wände
/// sollen auf Metall und Lack deutlich sichtbar sein, ohne dass die diffuse Grundhelligkeit
/// (Ambient) mitwächst.
#[derive(Clone)]
pub struct EnvPair {
    pub diffuse: Handle<Image>,
    pub specular: Handle<Image>,
}

impl EnvPair {
    pub fn light(&self, intensity: f32) -> bevy::light::EnvironmentMapLight {
        bevy::light::EnvironmentMapLight {
            diffuse_map: self.diffuse.clone(),
            specular_map: self.specular.clone(),
            intensity,
            ..default()
        }
    }
}

pub struct EnvMapPlugin;

impl Plugin for EnvMapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_env_maps);
    }
}

fn create_env_maps(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut pair = |f: fn(Vec3) -> Vec3, specular_gain: f32| EnvPair {
        diffuse: images.add(cubemap(f, 1.0)),
        specular: images.add(cubemap(f, specular_gain)),
    };
    commands.insert_resource(EnvMaps {
        hall: pair(hall_radiance, 3.0),
        basement: pair(basement_radiance, 2.5),
        studio: pair(studio_radiance, 1.5),
    });
}

/// Blickrichtung (nicht normalisiert) für Würfelseite `face` und Pixel-Koordinaten
/// `s`, `t` ∈ [-1, 1] (s nach rechts, t nach unten), nach der Cubemap-Konvention von OpenGL/wgpu.
fn face_direction(face: u32, s: f32, t: f32) -> Vec3 {
    match face {
        0 => Vec3::new(1.0, -t, -s),
        1 => Vec3::new(-1.0, -t, s),
        2 => Vec3::new(s, 1.0, t),
        3 => Vec3::new(s, -1.0, -t),
        4 => Vec3::new(s, -t, 1.0),
        _ => Vec3::new(-s, -t, -1.0),
    }
}

fn cubemap(radiance: fn(Vec3) -> Vec3, gain: f32) -> Image {
    let mut bytes = Vec::with_capacity((FACE * FACE * 6 * 8) as usize);
    for face in 0..6 {
        for y in 0..FACE {
            for x in 0..FACE {
                let s = (x as f32 + 0.5) / FACE as f32 * 2.0 - 1.0;
                let t = (y as f32 + 0.5) / FACE as f32 * 2.0 - 1.0;
                let c = radiance(face_direction(face, s, t).normalize()) * gain;
                for v in [c.x, c.y, c.z, 1.0] {
                    bytes.extend_from_slice(&half::f16::from_f32(v).to_le_bytes());
                }
            }
        }
    }
    Image {
        texture_view_descriptor: Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        }),
        ..Image::new(
            Extent3d {
                width: FACE,
                height: FACE,
                depth_or_array_layers: 6,
            },
            TextureDimension::D2,
            bytes,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Datacenter-Halle: kühl-neutrale Wände, helle Deckenpanele in einem Raster, hellgrauer Boden.
fn hall_radiance(d: Vec3) -> Vec3 {
    let wall = Vec3::new(0.62, 0.66, 0.72);
    let floor = Vec3::new(0.50, 0.52, 0.55);
    let ceiling = Vec3::new(0.16, 0.17, 0.19);
    if d.y > 0.0 {
        // Wand → Decke: weicher Übergang, Panele als Raster aus Lichtflecken.
        let blend = smooth(0.15, 0.55, d.y);
        let mut c = wall.lerp(ceiling, blend);
        if d.y > 0.25 {
            // Punkt auf der Deckenebene (Höhe 1): x/y, z/y.
            let (px, pz) = (d.x / d.y, d.z / d.y);
            let cell = |v: f32, period: f32, half: f32| {
                let dist = ((v / period).rem_euclid(1.0) - 0.5).abs() * period;
                1.0 - smooth(half * 0.7, half * 1.4, dist)
            };
            let panel = cell(px, 1.6, 0.30) * cell(pz, 1.67, 0.16);
            c += Vec3::new(0.95, 0.97, 1.0) * panel * 4.5 * smooth(0.25, 0.5, d.y);
        }
        c
    } else {
        let blend = smooth(0.0, 0.5, -d.y);
        wall.lerp(floor, blend) * (1.0 - 0.25 * blend)
    }
}

/// Keller: dunkel, warm vom Glühbirnenlicht, ein kühler Fleck vom Fenster.
fn basement_radiance(d: Vec3) -> Vec3 {
    let wall = Vec3::new(0.34, 0.27, 0.20);
    let floor = Vec3::new(0.16, 0.13, 0.10);
    let ceiling = Vec3::new(0.20, 0.16, 0.12);
    let mut c = if d.y > 0.0 {
        wall.lerp(ceiling, smooth(0.1, 0.6, d.y))
    } else {
        wall.lerp(floor, smooth(0.0, 0.4, -d.y))
    };
    // Nackte Glühbirne links oben.
    let bulb = d.dot(Vec3::new(-0.35, 0.75, -0.45).normalize()).max(0.0);
    c += Vec3::new(1.0, 0.72, 0.42) * bulb.powi(24) * 5.0;
    // Fenster an der Rückwand (+Z, hoch).
    let window = d.dot(Vec3::new(0.25, 0.45, 0.85).normalize()).max(0.0);
    c += Vec3::new(0.45, 0.58, 0.85) * window.powi(16) * 2.2;
    c
}

/// Fotostudio: neutrale Softbox-Beleuchtung (hell oben, mittlerer Rest) für die Anzeigenfotos.
fn studio_radiance(d: Vec3) -> Vec3 {
    let base = Vec3::splat(0.55);
    let top = smooth(0.2, 0.9, d.y);
    let softbox = d.dot(Vec3::new(-0.5, 0.7, 0.5).normalize()).max(0.0).powi(6);
    let fill = d.dot(Vec3::new(0.7, 0.2, 0.4).normalize()).max(0.0).powi(4);
    base * (1.0 - 0.35 * smooth(0.0, 0.6, -d.y)) + Vec3::splat(1.0) * top * 0.6
        + Vec3::new(1.0, 0.98, 0.94) * softbox * 2.2
        + Vec3::new(0.85, 0.92, 1.0) * fill * 0.8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_directions_point_to_their_axes() {
        for (face, axis) in [
            (0, Vec3::X),
            (1, Vec3::NEG_X),
            (2, Vec3::Y),
            (3, Vec3::NEG_Y),
            (4, Vec3::Z),
            (5, Vec3::NEG_Z),
        ] {
            assert!(face_direction(face, 0.0, 0.0).normalize().dot(axis) > 0.999);
        }
    }

    #[test]
    fn radiance_is_finite_and_positive() {
        for f in [hall_radiance, basement_radiance, studio_radiance] {
            for i in 0..200 {
                let a = i as f32 * 0.37;
                let d = Vec3::new(a.sin(), (a * 1.3).cos(), (a * 0.7).sin()).normalize();
                let c = f(d);
                assert!(c.is_finite() && c.min_element() >= 0.0, "{d:?} -> {c:?}");
            }
        }
    }
}
