//! Prozeduraler 19-Zoll-Rack-Generator.
//!
//! Lokaler Ursprung: Mitte der Standfläche, Front zeigt nach +Z.
//! Jedes Rack besteht aus Einschüben (Bays) zu je 3 HE; für jeden Einschub liefert der
//! Generator einen Ankerpunkt (Socket), an dem GPUs/Netzteile einrasten.
//!
//! Stile:
//! * `RustyOpenFrame` – offener Rahmen mit Diagonalstreben, Rost-Textur.
//! * `Office`         – graues Rack mit Seitenwänden.
//! * `Datacenter`     – schwarzes Rack mit Lüftungsschlitzen und blauer LED-Leiste.

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::item_mesh::{ItemMeshes, PartMat};
use super::materials::LibMat;
use super::mesh_builder::MeshBuilder;
use crate::core::catalog::{RackSpec, RackStyle};

/// Eine Höheneinheit (1 HE / 1U) in Metern.
pub const RACK_UNIT: f32 = 0.04445;
/// Ein Einschub = 3 HE.
pub const BAY_HEIGHT: f32 = RACK_UNIT * 3.0;
/// Außenbreite eines 19"-Racks.
pub const RACK_WIDTH: f32 = 0.60;
/// Nutzbare Innenbreite zwischen den Profilen.
pub const RACK_INNER_WIDTH: f32 = 0.45;
const POST: f32 = 0.04;
const BASE_HEIGHT: f32 = 0.08;
const TOP_HEIGHT: f32 = 0.06;
const SHELF_THICKNESS: f32 = 0.003;


/// Geometrische Daten eines Rack-Modells (ohne GPU-Ressourcen, auch für Logik nutzbar).
#[derive(Clone, Debug)]
pub struct RackLayout {
    pub height: f32,
    pub depth: f32,
    pub bays: usize,
}

impl RackLayout {
    pub fn new(model: &RackSpec) -> Self {
        Self {
            height: BASE_HEIGHT + model.bays as f32 * BAY_HEIGHT + TOP_HEIGHT,
            depth: model.depth,
            bays: model.bays,
        }
    }

    /// Mittelpunkt des Einschubs `bay` (0 = unten).
    pub fn bay_center(&self, bay: usize) -> Vec3 {
        Vec3::new(0.0, BASE_HEIGHT + (bay as f32 + 0.5) * BAY_HEIGHT, 0.0)
    }

    /// Halbe Ausdehnung eines Einschubs (Socket-Volumen für Maus-Picking).
    pub fn bay_half_extents(&self) -> Vec3 {
        Vec3::new(RACK_INNER_WIDTH * 0.5, BAY_HEIGHT * 0.5, self.depth * 0.5 - 0.04)
    }

    /// Montagepunkt relativ zum Einschub-Mittelpunkt: auf dem Fachboden, nahe der Front.
    /// `item_depth` = Tiefe des Teils entlang Z, damit dessen Vorderkante bündig sitzt.
    pub fn mount_offset(&self, item_depth: f32) -> Vec3 {
        Vec3::new(
            0.0,
            -BAY_HEIGHT * 0.5 + SHELF_THICKNESS,
            self.depth * 0.5 - 0.075 - item_depth * 0.5,
        )
    }

    /// Volumen des gesamten Racks (für den Boden-Socket).
    pub fn half_extents(&self) -> Vec3 {
        Vec3::new(RACK_WIDTH * 0.5, self.height * 0.5, self.depth * 0.5)
    }
}

pub fn build_rack_meshes(model: &RackSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let layout = RackLayout::new(model);
    let (w, hgt, d) = (RACK_WIDTH, layout.height, layout.depth);
    let hx = w * 0.5 - POST * 0.5;
    let hz = d * 0.5 - POST * 0.5;

    let mut frame = MeshBuilder::new().with_uv_scale(3.0);

    // Vier senkrechte Profile.
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            frame.cuboid(
                Vec3::new(sx * hx, hgt * 0.5, sz * hz),
                Vec3::new(POST, hgt, POST),
            );
        }
    }
    // Waagrechte Rahmen oben und unten (umlaufend).
    for y in [BASE_HEIGHT * 0.5, hgt - POST * 0.5] {
        for sz in [-1.0, 1.0] {
            frame.cuboid(Vec3::new(0.0, y, sz * hz), Vec3::new(w, POST, POST));
        }
        for sx in [-1.0, 1.0] {
            frame.cuboid(Vec3::new(sx * hx, y, 0.0), Vec3::new(POST, POST, d));
        }
    }
    // Fachböden für jeden Einschub + seitliche Auflagewinkel.
    for bay in 0..layout.bays {
        let y = BASE_HEIGHT + bay as f32 * BAY_HEIGHT + SHELF_THICKNESS * 0.5;
        frame.cuboid(
            Vec3::new(0.0, y, 0.0),
            Vec3::new(RACK_INNER_WIDTH, SHELF_THICKNESS, d - 0.06),
        );
        // Abkantung vorne (Versteifung).
        frame.cuboid(
            Vec3::new(0.0, y + 0.006, d * 0.5 - 0.035),
            Vec3::new(RACK_INNER_WIDTH, 0.012, 0.0015),
        );
    }
    // Deckplatte.
    frame.cuboid(
        Vec3::new(0.0, hgt - 0.002, 0.0),
        Vec3::new(w - 0.01, 0.004, d - 0.01),
    );

    match model.style {
        RackStyle::RustyOpenFrame => {
            // Diagonalstreben an beiden Seiten.
            let diag_len = (hgt * hgt + d * d).sqrt() - POST;
            let angle = (hgt / d).atan();
            for sx in [-1.0, 1.0] {
                let xf = Affine3A::from_translation(Vec3::new(sx * hx, hgt * 0.5, 0.0))
                    * Affine3A::from_rotation_x(-angle);
                frame.cuboid_affine(xf, Vec3::new(0.008, 0.025, diag_len));
            }
            // Wackelige Füße.
            for sx in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    frame.cuboid(
                        Vec3::new(sx * hx, 0.005, sz * hz),
                        Vec3::new(POST * 1.4, 0.01, POST * 1.4),
                    );
                }
            }
        }
        RackStyle::Office | RackStyle::Datacenter => {
            // Sockel.
            frame.cuboid(
                Vec3::new(0.0, 0.02, 0.0),
                Vec3::new(w - 0.02, 0.04, d - 0.02),
            );
        }
    }

    // 19"-Montageschienen vorne mit Lochraster (3 Löcher pro HE).
    let mut rails = MeshBuilder::new();
    let mut holes = MeshBuilder::new();
    let rail_z = d * 0.5 - 0.05;
    let rail_x = RACK_INNER_WIDTH * 0.5 + 0.009;
    let rail_height = layout.bays as f32 * BAY_HEIGHT;
    for sx in [-1.0, 1.0] {
        rails.cuboid(
            Vec3::new(sx * rail_x, BASE_HEIGHT + rail_height * 0.5, rail_z),
            Vec3::new(0.018, rail_height, 0.002),
        );
        let units = layout.bays * 3;
        for u in 0..units {
            for k in 0..3 {
                let y = BASE_HEIGHT
                    + u as f32 * RACK_UNIT
                    + RACK_UNIT * (0.18 + 0.32 * k as f32);
                holes.cuboid(
                    Vec3::new(sx * rail_x, y, rail_z + 0.0012),
                    Vec3::new(0.0065, 0.0065, 0.0006),
                );
            }
        }
    }

    // Hintere Montageschienen (Rack 4-Post) mit Lochraster.
    let rear_z = -d * 0.5 + 0.06;
    for sx in [-1.0_f32, 1.0] {
        rails.cuboid(
            Vec3::new(sx * rail_x, BASE_HEIGHT + rail_height * 0.5, rear_z),
            Vec3::new(0.018, rail_height, 0.002),
        );
        for u in 0..layout.bays * 3 {
            let y = BASE_HEIGHT + u as f32 * RACK_UNIT + RACK_UNIT * 0.5;
            holes.cuboid(
                Vec3::new(sx * rail_x, y, rear_z - 0.0012),
                Vec3::new(0.0065, 0.0065, 0.0006),
            );
        }
    }
    // Höheneinheiten-Markierungen (je 3. HE) an der vorderen Schiene.
    let mut ticks = MeshBuilder::new();
    for bay in 0..=layout.bays {
        let y = BASE_HEIGHT + bay as f32 * BAY_HEIGHT;
        for sx in [-1.0_f32, 1.0] {
            ticks.cuboid(
                Vec3::new(sx * (rail_x + 0.0105), y, rail_z + 0.0012),
                Vec3::new(0.003, 0.0012, 0.0006),
            );
        }
    }

    // Senkrechte Steckdosenleisten (PDU) hinten, Nivellierfüße (Office/Datacenter).
    let mut pdu = MeshBuilder::new();
    let mut outlets = MeshBuilder::new();
    let mut feet = MeshBuilder::new();
    if model.style != RackStyle::RustyOpenFrame {
        let pdu_h = (hgt - 0.35).min(1.70);
        let pdu_z = -d * 0.5 + 0.075;
        for sx in [-1.0_f32, 1.0] {
            let x = sx * (RACK_INNER_WIDTH * 0.5 - 0.035);
            pdu.cuboid(Vec3::new(x, 0.18 + pdu_h * 0.5, pdu_z), Vec3::new(0.050, pdu_h, 0.050));
            // C13-/C19-Buchsen zur Rackmitte hin (je HE eine), unten C19 größer.
            let mut y = 0.28;
            let mut n = 0;
            while y < 0.18 + pdu_h - 0.06 {
                let (w, hh) = if n < 4 { (0.0280, 0.0240) } else { (0.0170, 0.0220) };
                outlets.cuboid(
                    Vec3::new(x - sx * 0.0258, y, pdu_z),
                    Vec3::new(0.0010, hh, w),
                );
                y += 0.040;
                n += 1;
            }
        }
        for sx in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                feet.cylinder(
                    Affine3A::from_translation(Vec3::new(sx * (w * 0.5 - 0.04), 0.004, sz * (d * 0.5 - 0.05))),
                    0.022,
                    0.008,
                    14,
                );
            }
        }
    }

    // Seitenwände + Lüftungsschlitze.
    let panels = match model.style {
        RackStyle::RustyOpenFrame => None,
        RackStyle::Office | RackStyle::Datacenter => {
            let mut p = MeshBuilder::new();
            for sx in [-1.0, 1.0] {
                p.cuboid(
                    Vec3::new(sx * (w * 0.5 + 0.004), hgt * 0.5, 0.0),
                    Vec3::new(0.008, hgt - 0.01, d - 0.01),
                );
            }
            // Rückwand.
            p.cuboid(
                Vec3::new(0.0, hgt * 0.5, -d * 0.5 + 0.004),
                Vec3::new(w - 0.01, hgt - 0.02, 0.006),
            );
            if model.style == RackStyle::Datacenter {
                // Lüftungsschlitze in der Seitenwand (dunkle Streifen).
                for sx in [-1.0, 1.0] {
                    let mut y = 0.2;
                    while y < hgt - 0.2 {
                        holes.cuboid(
                            Vec3::new(sx * (w * 0.5 + 0.0085), y, 0.0),
                            Vec3::new(0.0006, 0.012, d * 0.7),
                        );
                        y += 0.05;
                    }
                }
            }
            Some(meshes.add(p.build_rt()))
        }
    };

    // Blaue Status-Leiste oben an der Front (nur Datacenter).
    let led = (model.style == RackStyle::Datacenter).then(|| {
        let mut l = MeshBuilder::new();
        l.cuboid(
            Vec3::new(0.0, hgt - 0.03, d * 0.5 + 0.001),
            Vec3::new(w * 0.7, 0.006, 0.002),
        );
        meshes.add(l.build_rt())
    });

    let frame_mat = PartMat::Lib(match model.style {
        RackStyle::RustyOpenFrame => LibMat::Rust,
        RackStyle::Office => LibMat::SteelGrey,
        RackStyle::Datacenter => LibMat::PowderBlack,
    });
    let mut parts = vec![
        (meshes.add(frame.build_rt()), frame_mat),
        (meshes.add(ticks.build_rt()), PartMat::Lib(LibMat::LabelWhite)),
        (meshes.add(rails.build_rt()), PartMat::Lib(LibMat::BareMetal)),
        (meshes.add(holes.build_rt()), PartMat::Lib(LibMat::HoleDark)),
    ];
    parts.extend(panels.map(|p| (p, frame_mat)));
    if model.style != RackStyle::RustyOpenFrame {
        parts.push((meshes.add(pdu.build_rt()), PartMat::Lib(LibMat::PlasticBlack)));
        parts.push((meshes.add(outlets.build_rt()), PartMat::Lib(LibMat::HoleDark)));
        parts.push((meshes.add(feet.build_rt()), PartMat::Lib(LibMat::BareMetal)));
    }
    parts.extend(led.map(|l| (l, PartMat::Lib(LibMat::RackLedBlue))));

    ItemMeshes {
        parts,
        detail_parts: Vec::new(),
        fans: Vec::new(),
        size: layout.half_extents() * 2.0,
    }
}
