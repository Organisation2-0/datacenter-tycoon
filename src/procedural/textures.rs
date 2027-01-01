//! Prozedural erzeugte, kachelbare Texturen (Rost, Beton, Doppelboden, Platine).
//!
//! Alle Texturen werden einmalig auf der CPU berechnet. Damit sie auch aus der Entfernung
//! scharf und flimmerfrei bleiben, wird eine vollständige **Mipmap-Kette** erzeugt und mit
//! anisotroper Filterung (16x) abgetastet.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

const SIZE: u32 = 256;

// ---------------------------------------------------------------------------------------------
// Rauschen
// ---------------------------------------------------------------------------------------------

/// Ganzzahl-Hash → [0, 1).
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Periodisches Value-Noise: `period` Gitterzellen pro Texturbreite → nahtlos kachelbar.
fn value_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let x = u * period as f32;
    let y = v * period as f32;
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let wrap = |i: i32| i.rem_euclid(period);
    let corner = |dx: i32, dy: i32| hash2(wrap(xi + dx), wrap(yi + dy), seed);
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * sx;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// Fraktales Rauschen (mehrere Oktaven), Ergebnis ~[0, 1].
fn fbm(u: f32, v: f32, base_period: i32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut period = base_period;
    for o in 0..octaves {
        sum += amp * value_noise(u, v, period, seed.wrapping_add(o * 101));
        norm += amp;
        amp *= 0.5;
        period *= 2;
    }
    sum / norm
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------------------------------------
// Bild-Erzeugung inkl. Mipmaps
// ---------------------------------------------------------------------------------------------

/// Hängt an Level 0 (`base`, quadratisch, `size` Pixel, 4 Byte/Pixel) eine vollständige
/// Mipmap-Kette (2x2-Boxfilter) an und setzt den anisotropen Sampler.
fn finish(base: Vec<u8>, size: u32, format: TextureFormat) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        base.clone(),
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    let mut all = base;
    let mut level = all.clone();
    let mut size = size;
    let mut levels = 1;
    while size > 1 {
        let next = size / 2;
        let mut down = Vec::with_capacity((next * next * 4) as usize);
        for y in 0..next {
            for x in 0..next {
                for c in 0..4 {
                    let at = |xx: u32, yy: u32| level[((yy * size + xx) * 4 + c) as usize] as u32;
                    let sum = at(2 * x, 2 * y)
                        + at(2 * x + 1, 2 * y)
                        + at(2 * x, 2 * y + 1)
                        + at(2 * x + 1, 2 * y + 1);
                    down.push((sum / 4) as u8);
                }
            }
        }
        all.extend_from_slice(&down);
        level = down;
        size = next;
        levels += 1;
    }
    image.data = Some(all);
    image.texture_descriptor.mip_level_count = levels;

    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    image
}

fn to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0) as u8
}

/// Erzeugt eine sRGB-Textur aus einer Farbfunktion `f(u, v) -> sRGB [0,1]`.
fn generate(mut f: impl FnMut(f32, f32) -> [f32; 3]) -> Image {
    let mut base = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let u = (x as f32 + 0.5) / SIZE as f32;
            let v = (y as f32 + 0.5) / SIZE as f32;
            let c = f(u, v);
            base.extend_from_slice(&[to_byte(c[0]), to_byte(c[1]), to_byte(c[2]), 255]);
        }
    }
    finish(base, SIZE, TextureFormat::Rgba8UnormSrgb)
}

/// Farb- **und** Normalentextur aus einer Funktion `f(u, v) -> (Farbe, Höhe)`. Die Höhe (ca. 0..1,
/// größer = erhaben) wird per Differenzen (kachelbar, mit Überlauf) in eine Normalenkarte
/// umgerechnet; `strength` bestimmt, wie stark das Relief wirkt.
fn generate_pbr(
    size: u32,
    strength: f32,
    mut f: impl FnMut(f32, f32) -> ([f32; 3], f32),
) -> (Image, Image) {
    let n = size as usize;
    let mut color = Vec::with_capacity(n * n * 4);
    let mut height = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / size as f32;
            let v = (y as f32 + 0.5) / size as f32;
            let (c, h) = f(u, v);
            color.extend_from_slice(&[to_byte(c[0]), to_byte(c[1]), to_byte(c[2]), 255]);
            height[y * n + x] = h;
        }
    }
    let mut normal = Vec::with_capacity(n * n * 4);
    let at = |x: i64, y: i64| height[(y.rem_euclid(n as i64) as usize) * n + x.rem_euclid(n as i64) as usize];
    for y in 0..n as i64 {
        for x in 0..n as i64 {
            let dx = (at(x + 1, y) - at(x - 1, y)) * 0.5 * strength * size as f32 / 256.0;
            let dy = (at(x, y + 1) - at(x, y - 1)) * 0.5 * strength * size as f32 / 256.0;
            // OpenGL-Konvention (Y nach oben im Bild): Bild-y zeigt nach unten.
            let nv = Vec3::new(-dx, dy, 1.0).normalize();
            normal.extend_from_slice(&[
                to_byte(nv.x * 0.5 + 0.5),
                to_byte(nv.y * 0.5 + 0.5),
                to_byte(nv.z * 0.5 + 0.5),
                255,
            ]);
        }
    }
    (
        finish(color, size, TextureFormat::Rgba8UnormSrgb),
        finish(normal, size, TextureFormat::Rgba8Unorm),
    )
}

// ---------------------------------------------------------------------------------------------
// Konkrete Texturen
// ---------------------------------------------------------------------------------------------

/// Verrosteter Stahl: graue Grundierung mit Rostflecken und Lochfraß (Rost ist rau und erhaben).
pub fn rust_pbr() -> (Image, Image) {
    generate_pbr(256, 1.2, |u, v| {
        let patches = fbm(u, v, 4, 5, 11);
        let detail = fbm(u, v, 32, 3, 12);
        let pits = value_noise(u, v, 96, 13);
        let paint = [0.30, 0.31, 0.30];
        let rust_light = [0.55, 0.28, 0.10];
        let rust_dark = [0.25, 0.10, 0.04];
        let rust = lerp3(rust_dark, rust_light, detail);
        let mask = smoothstep(0.42, 0.62, patches + (detail - 0.5) * 0.25);
        let mut c = lerp3(paint, rust, mask);
        let mut h = 0.35 + mask * 0.35 + (detail - 0.5) * 0.25 * mask;
        if pits > 0.93 {
            c = lerp3(c, [0.12, 0.05, 0.02], 0.7);
            h -= 0.3;
        }
        (c, h)
    })
}

/// Rauer Kellerbeton mit Flecken, feinen Kieseln und Schalungsfugen.
pub fn concrete_pbr() -> (Image, Image) {
    generate_pbr(256, 1.6, |u, v| {
        let large = fbm(u, v, 3, 5, 21);
        let grain = value_noise(u, v, 128, 22);
        let stains = smoothstep(0.55, 0.75, fbm(u, v, 5, 4, 23));
        let base = 0.36 + (large - 0.5) * 0.12 + (grain - 0.5) * 0.06;
        let c = [base, base * 0.98, base * 0.95];
        // Kleine Luftporen.
        let pore = value_noise(u, v, 64, 24);
        let pit = smoothstep(0.86, 0.95, pore);
        let height = 0.5 + (large - 0.5) * 0.3 + (grain - 0.5) * 0.35 - pit * 0.45;
        (lerp3(c, [0.20, 0.19, 0.17], stains * 0.6 + pit * 0.3), height)
    })
}

/// Doppelboden: 2 × 2 Platten à 60 cm (eine Kachel = 1,20 m). Eine der vier Platten ist eine
/// gelochte Lüftungsplatte (Kaltgang), alle haben Fugen, abgeschrägte Kanten und Eckschrauben.
pub fn raised_floor_pbr() -> (Image, Image) {
    generate_pbr(512, 1.4, |u, v| {
        let (tu, tv) = ((u * 2.0).fract(), (v * 2.0).fract());
        let (ix, iy) = ((u * 2.0) as i32, (v * 2.0) as i32);
        let edge = tu.min(tv).min(1.0 - tu).min(1.0 - tv);
        let speckle = value_noise(u, v, 128, 31);
        let wear = fbm(u, v, 6, 3, 32);
        let base = 0.50 + (speckle - 0.5) * 0.04 + (wear - 0.5) * 0.06;
        let grate = ix == 1 && iy == 0;
        // Fuge: dunkle Rinne; danach eine kleine Fase.
        if edge < 0.007 {
            return ([0.07, 0.07, 0.08], 0.0);
        }
        let bevel = smoothstep(0.007, 0.03, edge);
        let mut color = [base * (0.78 + 0.22 * bevel), base * (0.78 + 0.22 * bevel), base * (0.80 + 0.22 * bevel)];
        let mut height = 0.55 + 0.45 * bevel;
        // Eckschrauben.
        for (cx, cy) in [(0.07, 0.07), (0.93, 0.07), (0.07, 0.93), (0.93, 0.93)] {
            let d = ((tu - cx).powi(2) + (tv - cy).powi(2)).sqrt();
            if d < 0.022 {
                color = [0.30, 0.30, 0.32];
                height = 0.35;
            }
        }
        if grate {
            // 10 × 10 Löcher im Raster (Kaltluft kommt von unten).
            let (gu, gv) = ((tu * 10.0).fract(), (tv * 10.0).fract());
            let d = ((gu - 0.5).powi(2) + (gv - 0.5).powi(2)).sqrt();
            let inside = edge > 0.06;
            if inside && d < 0.30 {
                color = [0.02, 0.02, 0.025];
                height = 0.05;
            } else {
                color = [color[0] * 0.85, color[1] * 0.85, color[2] * 0.88];
            }
        }
        (color, height)
    })
}

/// Lackierte Hallenwand aus Stahlpaneelen: 2 × 2 quadratische Paneele (je 1,65 m, so spielt die
/// Textur-Ausrichtung der Wandflächen keine Rolle) mit Fugen, Nieten, leichtem Schmutz.
pub fn hall_wall_pbr() -> (Image, Image) {
    generate_pbr(512, 1.2, |u, v| {
        let (pu, pv) = ((u * 2.0).fract(), (v * 2.0).fract());
        let edge_x = pu.min(1.0 - pu) / 2.0; // Abstand zur Fuge in Kachel-Einheiten
        let edge_y = pv.min(1.0 - pv) / 2.0;
        let edge = edge_x.min(edge_y);
        let grime = fbm(u, v, 5, 4, 61);
        let fine = value_noise(u, v, 160, 62);
        let base = 0.74 + (grime - 0.5) * 0.10 + (fine - 0.5) * 0.02;
        let mut c = [base * 0.97, base, base * 1.03];
        let mut h = 0.6 + (fine - 0.5) * 0.06;
        if edge < 0.0025 {
            c = [0.28, 0.30, 0.33];
            h = 0.0;
        } else if edge < 0.006 {
            h = 0.3;
            c = [c[0] * 0.85, c[1] * 0.85, c[2] * 0.87];
        }
        // Nieten entlang der Paneelkanten (alle 1/16 Paneelbreite).
        let (ru, rv) = ((pu * 16.0).fract(), (pv * 16.0).fract());
        let on_band = (0.011..0.016).contains(&edge_x) || (0.011..0.016).contains(&edge_y);
        if on_band && ((ru - 0.5).powi(2) + (rv - 0.5).powi(2)).sqrt() < 0.28 {
            c = [c[0] * 0.75, c[1] * 0.75, c[2] * 0.78];
            h = 0.85;
        }
        (c, h)
    })
}

/// Rasterdecke: 5 × 5 Platten (je 60 cm) mit Tragschiene und feiner Lochung.
pub fn ceiling_pbr() -> (Image, Image) {
    generate_pbr(512, 1.0, |u, v| {
        let (tu, tv) = ((u * 5.0).fract(), (v * 5.0).fract());
        let edge = tu.min(tv).min(1.0 - tu).min(1.0 - tv);
        let noise = value_noise(u, v, 100, 71);
        let base = 0.20 + (noise - 0.5) * 0.03;
        if edge < 0.012 {
            return ([0.36, 0.37, 0.39], 0.9); // helle Tragschiene
        }
        if edge < 0.022 {
            return ([0.05, 0.05, 0.055], 0.1); // Schattenfuge
        }
        // Lochung: Punktraster.
        let (gu, gv) = ((tu * 16.0).fract(), (tv * 16.0).fract());
        let d = ((gu - 0.5).powi(2) + (gv - 0.5).powi(2)).sqrt();
        if d < 0.2 && edge > 0.06 {
            return ([0.03, 0.03, 0.035], 0.1);
        }
        ([base, base, base * 1.04], 0.6)
    })
}

/// Feinkörniger Pulverlack (nur Normalenkarte): bricht die Spiegelungen auf glatten schwarzen
/// Flächen zu einem weichen, lebendigen Glanz statt einer glatten Plastikfläche.
pub fn powder_coat_normal() -> Image {
    generate_pbr(128, 0.28, |u, v| {
        ([0.0; 3], value_noise(u, v, 64, 81) * 0.4 + value_noise(u, v, 128, 82) * 0.6)
    })
    .1
}

/// Grüne Leiterplatte mit Leiterbahnen und Lötpunkten.
pub fn pcb_texture() -> Image {
    generate(|u, v| {
        let base = [0.03, 0.16, 0.07];
        let trace = [0.10, 0.38, 0.16];
        // Leiterbahnen: horizontale und vertikale Segmente auf einem Raster.
        let cell = 32.0;
        let (cx, cy) = ((u * cell).floor() as i32, (v * cell).floor() as i32);
        let (fx, fy) = ((u * cell).fract(), (v * cell).fract());
        let horizontal = hash2(cx, cy, 41) > 0.55 && (fy - 0.5).abs() < 0.08;
        let vertical = hash2(cx, cy, 42) > 0.62 && (fx - 0.5).abs() < 0.08;
        let pad = hash2(cx, cy, 43) > 0.85 && ((fx - 0.5).powi(2) + (fy - 0.5).powi(2)) < 0.05;
        if pad {
            [0.75, 0.68, 0.40]
        } else if horizontal || vertical {
            trace
        } else {
            base
        }
    })
}

/// Gestrichene Kellerwand: oben hell, unten feuchte Flecken, leicht körnig.
pub fn wall_pbr() -> (Image, Image) {
    generate_pbr(256, 1.1, |u, v| {
        let noise = fbm(u, v, 4, 5, 51);
        let fine = value_noise(u, v, 64, 52);
        let base = 0.52 + (noise - 0.5) * 0.10 + (fine - 0.5) * 0.04;
        let damp = smoothstep(0.55, 0.85, fbm(u, v, 6, 4, 53)) * 0.35;
        let c = [base, base * 0.97, base * 0.90];
        (lerp3(c, [0.28, 0.27, 0.22], damp), 0.5 + (noise - 0.5) * 0.4 + (fine - 0.5) * 0.4)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_tileable() {
        // Rand links (u≈0) und rechts (u≈1) müssen identisch sein.
        for i in 0..16 {
            let v = i as f32 / 16.0;
            let a = value_noise(0.0, v, 8, 1);
            let b = value_noise(1.0, v, 8, 1);
            assert!((a - b).abs() < 1e-4);
        }
    }

    #[test]
    fn flat_height_gives_flat_normals_and_bumps_tilt_them() {
        let (_, flat) = generate_pbr(32, 1.0, |_, _| ([0.5; 3], 0.5));
        let data = flat.data.as_ref().unwrap();
        // Z (blau) = 1 → 255, X/Y (rot/grün) = 0 → 127/128.
        assert!(data[0].abs_diff(128) <= 1 && data[1].abs_diff(128) <= 1 && data[2] == 255);
        // Eine Rampe in u kippt die Normale seitlich.
        let (_, ramp) = generate_pbr(32, 200.0, |u, _| ([0.5; 3], u.min(1.0 - u)));
        let data = ramp.data.as_ref().unwrap();
        assert!(data[(8 * 4) as usize].abs_diff(128) > 8);
    }

    #[test]
    fn all_environment_textures_build() {
        for (color, normal) in [rust_pbr(), concrete_pbr(), raised_floor_pbr(), wall_pbr(), hall_wall_pbr(), ceiling_pbr()] {
            assert_eq!(color.width(), normal.width());
            assert_eq!(color.texture_descriptor.mip_level_count, normal.texture_descriptor.mip_level_count);
        }
        assert_eq!(powder_coat_normal().width(), 128);
    }

    #[test]
    fn mip_chain_is_complete() {
        let img = generate(|_, _| [0.5, 0.5, 0.5]);
        assert_eq!(img.texture_descriptor.mip_level_count, 9); // 256 → 1
    }
}
