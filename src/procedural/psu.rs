//! Prozeduraler Netzteil-Generator: ATX-Netzteil (Corsair/Seasonic) und Hot-Swap-Servernetzteil
//! (HPE Flex Slot / CRPS, 73,5 × 40 × 185 mm).
//!
//! Lokaler Ursprung: Mitte der Unterseite; die sichtbare Seite mit Kaltgerätebuchse, Schalter
//! bzw. Griff zeigt nach +Z, die Kabelseite (ATX) nach −Z.

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::item_mesh::{ItemMeshes, PartMat, PartsBuilder};
use super::materials::LibMat;
use crate::core::catalog::PsuSpec;

/// Gehäusemaße (x = Breite, y = Höhe, z = Tiefe) nach Leistungsklasse.
fn psu_size(spec: &PsuSpec) -> Vec3 {
    if spec.server_style {
        // CRPS / Flex Slot (HPE): 73,5 × 40 × 185 mm.
        Vec3::new(0.0735, 0.040, 0.185)
    } else {
        // ATX: 150 × 86 mm; die Tiefe wächst mit der Leistung (CX450 125 mm … HX1500i 200 mm).
        let depth = match spec.capacity_w {
            c if c <= 500.0 => 0.125,
            c if c <= 1_000.0 => 0.160,
            _ => 0.200,
        };
        Vec3::new(0.150, 0.086, depth)
    }
}

pub fn build_psu_meshes(spec: &PsuSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let size = psu_size(spec);
    let (w, h, d) = (size.x, size.y, size.z);
    let mut p = PartsBuilder::default();
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let metal = PartMat::Lib(LibMat::BareMetal);

    if spec.server_style {
        build_server_psu(&mut p, spec, size);
    } else {
        // --- ATX-Netzteil --------------------------------------------------------------------------
        p.mat(PartMat::wear((0.045, 0.045, 0.05), 0.7, 0.5))
            .cuboid(Vec3::new(0.0, h * 0.5, 0.0), size);
        // Lüftergitter oben (120/140 mm): Ring + Querstäbe + Nabe.
        let r = if spec.capacity_w <= 500.0 { 0.055 } else { 0.065 };
        let top = h + 0.0008;
        let fan_z = if spec.capacity_w <= 500.0 { 0.0 } else { 0.015 };
        {
            let grille = p.mat(metal);
            for ring_r in [r, r * 0.66, r * 0.33] {
                grille.ring(
                    Affine3A::from_translation(Vec3::new(0.0, top, fan_z)),
                    ring_r - 0.0012,
                    ring_r,
                    0.0016,
                    36,
                );
            }
            for i in 0..6 {
                let a = i as f32 / 6.0 * std::f32::consts::PI;
                grille.cuboid_affine(
                    Affine3A::from_rotation_translation(Quat::from_rotation_y(a), Vec3::new(0.0, top, fan_z)),
                    Vec3::new(r * 2.0, 0.0012, 0.0014),
                );
            }
        }
        p.mat(dark).cylinder(
            Affine3A::from_translation(Vec3::new(0.0, h + 0.0004, fan_z)),
            r - 0.001,
            0.0006,
            36,
        );
        // Seitenetikett.
        for sx in [-1.0_f32, 1.0] {
            p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
                Vec3::new(sx * (w * 0.5 + 0.0003), h * 0.5, 0.0),
                Vec3::new(0.0006, h * 0.55, d * 0.55),
            );
        }
        // Rückseite (+Z): Wabengitter, Kaltgerätebuchse, Wippschalter.
        let z = d * 0.5 + 0.0004;
        for row in 0..5 {
            for col in 0..10 {
                p.mat(dark).cuboid(
                    Vec3::new(-w * 0.5 + 0.012 + col as f32 * 0.0072, 0.012 + row as f32 * 0.012, z),
                    Vec3::new(0.0050, 0.0075, 0.0008),
                );
            }
        }
        p.mat(metal)
            .cuboid(Vec3::new(w * 0.30, h * 0.50, z + 0.0004), Vec3::new(0.030, 0.021, 0.0010));
        p.mat(dark)
            .cuboid(Vec3::new(w * 0.30, h * 0.50, z + 0.0012), Vec3::new(0.0250, 0.0165, 0.0010));
        for dx in [-0.007_f32, 0.0, 0.007] {
            p.mat(metal).cuboid(
                Vec3::new(w * 0.30 + dx, h * 0.50, z + 0.0018),
                Vec3::new(0.0022, 0.0060, 0.0008),
            );
        }
        p.mat(plastic)
            .cuboid(Vec3::new(w * 0.30, h * 0.80, z + 0.0020), Vec3::new(0.0120, 0.0090, 0.0040));
        // Kabelseite (−Z): modulare Anschlüsse bzw. fest verkabeltes Bündel.
        let zc = -d * 0.5 - 0.0005;
        if spec.modular {
            for row in 0..2 {
                for col in 0..6 {
                    let x = -w * 0.5 + 0.022 + col as f32 * 0.0215;
                    let y = h * (0.32 + 0.36 * row as f32);
                    p.mat(plastic)
                        .cuboid(Vec3::new(x, y, zc - 0.001), Vec3::new(0.0185, 0.0165, 0.0030));
                    p.mat(dark)
                        .cuboid(Vec3::new(x, y, zc - 0.0028), Vec3::new(0.0140, 0.0110, 0.0006));
                }
            }
        } else {
            p.mat(plastic).cylinder(
                Affine3A::from_rotation_translation(
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    Vec3::new(0.0, h * 0.5, zc - 0.012),
                ),
                0.030,
                0.030,
                14,
            );
        }
    }

    p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
        Vec3::new(if spec.server_style { w * 0.30 } else { w * 0.42 }, h * 0.82, d * 0.5 + 0.0012),
        Vec3::new(0.004, 0.004, 0.0015),
    );

    p.finish(meshes, Vec::new(), size + Vec3::new(0.0, 0.002, 0.012))
}

/// Hot-Swap-Servernetzteil: Wabengitter für die Abluft, Kaltgerätebuchse (C14/C16), Auswurfgriff
/// mit Entriegelung, Etikett und Lüftungsschlitze in den Seiten.
fn build_server_psu(p: &mut PartsBuilder, _spec: &PsuSpec, size: Vec3) {
    let (w, h, d) = (size.x, size.y, size.z);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let metal = PartMat::Lib(LibMat::BareMetal);

    p.mat(PartMat::wear((0.66, 0.67, 0.69), 0.8, 0.45))
        .cuboid(Vec3::new(0.0, h * 0.5, 0.0), size);
    let z = d * 0.5 + 0.0004;
    // Wabengitter links (Abluft), zwei Reihen.
    for row in 0..3 {
        for col in 0..6 {
            let stagger = if row % 2 == 0 { 0.0 } else { 0.0030 };
            p.mat(dark).cuboid(
                Vec3::new(-w * 0.5 + 0.007 + stagger + col as f32 * 0.0062, 0.0075 + row as f32 * 0.0125, z),
                Vec3::new(0.0044, 0.0085, 0.0008),
            );
        }
    }
    // Kaltgerätebuchse rechts oben.
    p.mat(metal)
        .cuboid(Vec3::new(w * 0.22, h * 0.62, z + 0.0004), Vec3::new(0.0240, 0.0160, 0.0010));
    p.mat(dark)
        .cuboid(Vec3::new(w * 0.22, h * 0.62, z + 0.0012), Vec3::new(0.0200, 0.0120, 0.0010));
    // Auswurfgriff (schwarz) mit Entriegelungslasche.
    p.mat(plastic)
        .cuboid(Vec3::new(w * 0.22, h * 0.18, z + 0.009), Vec3::new(0.0300, 0.0070, 0.0180));
    p.mat(PartMat::Lib(LibMat::PlasticBlue))
        .cuboid(Vec3::new(w * 0.22 + 0.016, h * 0.18, z + 0.004), Vec3::new(0.0050, 0.0060, 0.0090));
    // Seitliche Lüftungsschlitze und Etikett.
    for sx in [-1.0_f32, 1.0] {
        for i in 0..14 {
            p.mat(dark).cuboid(
                Vec3::new(sx * (w * 0.5 + 0.0002), h * 0.7, -d * 0.45 + i as f32 * 0.0095),
                Vec3::new(0.0006, 0.0040, 0.0060),
            );
        }
    }
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
        Vec3::new(0.0, h + 0.0002, -d * 0.1),
        Vec3::new(w * 0.7, 0.0004, d * 0.38),
    );
    // Steckkontakte hinten.
    p.mat(PartMat::Lib(LibMat::Gold))
        .cuboid(Vec3::new(0.0, h * 0.5, -d * 0.5 - 0.002), Vec3::new(w * 0.7, h * 0.45, 0.004));
}
