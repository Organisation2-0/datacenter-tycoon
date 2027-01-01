//! Prozeduraler GPU-Generator.
//!
//! Die Karte liegt flach im Rack-Einschub: Länge entlang X (Slotblende bei −X), Kartenhöhe
//! entlang Z (die obere Kante mit Stromstecker und LED-Leiste zeigt zur Rack-Front, +Z, der
//! PCIe-Kontakt liegt bei −Z), Lüfter zeigen nach oben (+Y). Lokaler Ursprung: Mitte der
//! Unterseite (Backplate).
//!
//! Aufbau von unten nach oben: Backplate → Platine (mit Goldkontakten und Spannungswandlern) →
//! Kühlrippen/Heatpipes → Haube. Je nach [`Cooler`]:
//! * **Axial** – offene Haube mit je einer Aussparung pro Lüfter, Lüfter sitzt im Rahmen darin.
//! * **Blower** – geschlossene Haube, Radiallüfter am Kartenende (gegenüber der Blende), die Luft
//!   verlässt die Karte durch das Gitter der Slotblende.
//! * **Passive** – geschlossene Haube, Kühlrippen schauen an beiden Enden heraus (Luftstrom der
//!   Gehäuselüfter), Stromanschluss am Kartenende.

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::item_mesh::{FanMount, ItemMeshes, PartMat, PartsBuilder};
use super::materials::LibMat;
use super::mesh_builder::{MeshBuilder, affine};
use crate::core::catalog::{Cooler, GpuPower, GpuSpec};

/// Lage und Austrittsrichtung des Stromanschlusses (lokale Koordinaten, für das Kabel).
pub fn power_port(spec: &GpuSpec) -> (Vec3, Vec3) {
    let l = spec.length;
    let h = spec.height;
    match spec.power {
        GpuPower::Eps8 => (Vec3::new(l * 0.5 + 0.006, 0.012, h * 0.18), Vec3::X),
        GpuPower::Pin12 => (Vec3::new(l * 0.5 - 0.06, 0.012, h * 0.5 + 0.008), Vec3::Z),
        _ => (Vec3::new(l * 0.5 - 0.035, 0.012, h * 0.5 + 0.008), Vec3::Z),
    }
}

/// Größe eines Steckers (x, y, z) und Anzahl nebeneinander.
fn connector(power: GpuPower) -> Option<(Vec3, usize)> {
    Some(match power {
        GpuPower::Slot => return None,
        GpuPower::Pin6 => (Vec3::new(0.0200, 0.0120, 0.0105), 1),
        GpuPower::Pin8 => (Vec3::new(0.0265, 0.0120, 0.0105), 1),
        GpuPower::Pin6Pin8 => (Vec3::new(0.0235, 0.0120, 0.0105), 2),
        GpuPower::Pin8Pin8 => (Vec3::new(0.0265, 0.0120, 0.0105), 2),
        GpuPower::Pin12 => (Vec3::new(0.0230, 0.0120, 0.0105), 1),
        GpuPower::Vhpwr => (Vec3::new(0.0310, 0.0130, 0.0105), 1),
        GpuPower::Eps8 => (Vec3::new(0.0105, 0.0120, 0.0265), 1),
    })
}

pub fn build_gpu_meshes(spec: &GpuSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let l = spec.length;
    let h = spec.height;
    let t = spec.thickness;
    let low_profile = h < 0.08;
    // Platinenhöhe (ohne Blende überstehend).
    let ph = if low_profile { h - 0.004 } else { h };
    let passive = spec.cooler == Cooler::Passive;
    let mut p = PartsBuilder::default();

    let shroud_mat = PartMat::wear(
        spec.shroud_color,
        if passive { 0.9 } else { 0.35 },
        if passive { 0.35 } else { 0.5 },
    );
    let accent_mat = PartMat::wear(spec.accent_color, 0.6, 0.35);
    let alu = PartMat::wear((0.75, 0.76, 0.78), 1.0, 0.4);
    let backplate_mat = PartMat::wear((0.06, 0.06, 0.07), 0.8, 0.45);
    let pcb = PartMat::Lib(LibMat::Pcb);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let dark = PartMat::Lib(LibMat::HoleDark);

    // --- Backplate (mit Lüftungsschlitzen) -------------------------------------------------------
    p.mat(backplate_mat)
        .cuboid(Vec3::new(0.0, 0.0015, 0.0), Vec3::new(l * 0.98, 0.003, ph * 0.95));
    if !passive {
        for i in 0..8 {
            let x = l * 0.5 - 0.035 - i as f32 * 0.012;
            p.mat(dark).cuboid(
                Vec3::new(x, 0.0001, ph * 0.1),
                Vec3::new(0.005, 0.0004, ph * 0.5),
            );
        }
    }

    // --- Platine + Goldkontakte + Spannungswandler -------------------------------------------------
    let finger_x = -l * 0.5 + 0.075;
    p.mat(pcb)
        .cuboid(Vec3::new(0.0, 0.0040, 0.0), Vec3::new(l * 0.97, 0.0016, ph));
    p.mat(pcb).cuboid(
        Vec3::new(finger_x, 0.0040, -ph * 0.5 - 0.001),
        Vec3::new(0.09, 0.0016, 0.004),
    );
    p.mat(PartMat::Lib(LibMat::Gold)).cuboid(
        Vec3::new(finger_x, 0.0040, -ph * 0.5 - 0.004),
        Vec3::new(0.085, 0.0018, 0.008),
    );
    // Drosseln/Kondensatoren am Kartenende (liegen unter der Haube, bei Passivkarten sichtbar).
    for i in 0..6 {
        let x = l * 0.5 - 0.02 - i as f32 * 0.011;
        for z in [-ph * 0.3, ph * 0.3] {
            p.mat(plastic)
                .cuboid(Vec3::new(x, 0.0095, z), Vec3::new(0.008, 0.009, 0.008));
        }
    }

    // --- Kühlrippen + Heatpipes ---------------------------------------------------------------------
    let fin_bottom = 0.006;
    let fin_top = t - 0.005;
    let fin_height = (fin_top - fin_bottom).max(0.004);
    let fin_start = -l * 0.5 + 0.012;
    let fin_end = l * 0.5 - 0.008;
    {
        let heatsink = p.detail(alu);
        let mut x = fin_start;
        let pitch = if low_profile || t < 0.02 { 0.0020 } else { 0.0026 };
        while x < fin_end {
            heatsink.cuboid(
                Vec3::new(x, fin_bottom + fin_height * 0.5, 0.0),
                Vec3::new(0.0005, fin_height, ph * 0.86),
            );
            x += pitch;
        }
    }
    if spec.tdp_w > 90.0 && !passive {
        for z in [-ph * 0.22, 0.0, ph * 0.22] {
            let pipe = affine(
                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Vec3::new(0.0, fin_bottom + 0.004, z),
            );
            p.detail(PartMat::Lib(LibMat::Copper))
                .cylinder(pipe, 0.003, fin_end - fin_start + 0.01, 10);
        }
    }

    // --- Haube ----------------------------------------------------------------------------------------
    let top_th = 0.003;
    let skirt_h = if passive { t - 0.004 } else { t * 0.5 };
    let (hood_x0, hood_x1) = if passive {
        (-l * 0.5 + 0.003, l * 0.5 - 0.008)
    } else {
        (-l * 0.5, l * 0.5)
    };
    let hood_l = hood_x1 - hood_x0;
    let hood_cx = (hood_x0 + hood_x1) * 0.5;
    let mut fans = Vec::new();
    let mut fan_slots: Vec<(f32, f32)> = Vec::new(); // (Mittel-X, Radius) der Aussparungen

    match spec.cooler {
        Cooler::Axial => {
            let n = spec.fans.max(1) as f32;
            let span = l - 0.04;
            let radius = (span / n * 0.5 * 0.92).min(ph * 0.5 * 0.9);
            for i in 0..spec.fans {
                let px = -l * 0.5 + 0.025 + (i as f32 + 0.5) * span / n;
                fan_slots.push((px, radius));
            }
        }
        Cooler::Blower => {
            let radius = (ph * 0.5 * 0.62).min(0.036);
            fan_slots.push((l * 0.5 - radius - 0.014, radius));
        }
        Cooler::Passive => {}
    }

    {
        let shroud = p.mat(shroud_mat);
        let top_y = t - top_th * 0.5;
        if matches!(spec.cooler, Cooler::Axial | Cooler::Blower) && !fan_slots.is_empty() {
            // Deckplatte mit Aussparungen: Streifen vorne/hinten über die gesamte Länge ...
            let open = fan_slots.iter().map(|f| f.1).fold(0.0_f32, f32::max);
            let strip = ph * 0.5 - open;
            for sz in [-1.0_f32, 1.0] {
                shroud.cuboid(
                    Vec3::new(hood_cx, top_y, sz * (open + strip * 0.5)),
                    Vec3::new(hood_l, top_th, strip),
                );
            }
            // ... und Querstege zwischen/neben den Aussparungen.
            let mut edges: Vec<f32> = vec![hood_x0];
            for (cx, r) in &fan_slots {
                edges.push(cx - r);
                edges.push(cx + r);
            }
            edges.push(hood_x1);
            for pair in edges.chunks(2) {
                let (a, b) = (pair[0], pair[1]);
                if b - a > 0.001 {
                    shroud.cuboid(
                        Vec3::new((a + b) * 0.5, top_y, 0.0),
                        Vec3::new(b - a, top_th, open * 2.0),
                    );
                }
            }
        } else {
            shroud.cuboid(Vec3::new(hood_cx, top_y, 0.0), Vec3::new(hood_l, top_th, ph));
        }
        // Seitenschürzen vorne/hinten.
        for z in [ph * 0.5 - 0.0015, -ph * 0.5 + 0.0015] {
            shroud.cuboid(
                Vec3::new(hood_cx, t - skirt_h * 0.5, z),
                Vec3::new(hood_l, skirt_h, 0.003),
            );
        }
        // Stirnseiten: Blenden-Ende immer zu, Passivkarten am Ende offen (Luftstrom).
        shroud.cuboid(
            Vec3::new(hood_x0 + 0.0015, t * 0.5 + 0.002, 0.0),
            Vec3::new(0.003, t - 0.004, ph),
        );
        if !passive {
            shroud.cuboid(
                Vec3::new(hood_x1 - 0.0015, t * 0.5 + 0.002, 0.0),
                Vec3::new(0.003, t - 0.004, ph),
            );
        }
    }

    // --- Zierleisten ------------------------------------------------------------------------------------
    {
        let accent = p.mat(accent_mat);
        accent.cuboid(
            Vec3::new(hood_cx - l * 0.08, t - skirt_h * 0.25, ph * 0.5 + 0.0004),
            Vec3::new(hood_l * 0.6, 0.003, 0.0008),
        );
        accent.cuboid(
            Vec3::new(hood_cx, t + 0.0003, ph * 0.5 - 0.006),
            Vec3::new(hood_l * 0.94, 0.0006, 0.004),
        );
        if passive {
            // Typenschild-Feld auf der Haube.
            // Dezent: dunkles Feld in Akzentfarbe (matt), kein Leuchtschild.
            p.mat(PartMat::wear(
                (spec.accent_color.0 * 0.32, spec.accent_color.1 * 0.32, spec.accent_color.2 * 0.32),
                0.5,
                0.6,
            ))
            .cuboid(
                Vec3::new(hood_cx, t + 0.0003, -ph * 0.12),
                Vec3::new(hood_l * 0.7, 0.0006, ph * 0.28),
            );
        }
    }

    // --- Status-LED ------------------------------------------------------------------------------------
    p.mat(PartMat::StatusLed).cuboid(
        Vec3::new(l * 0.22, t - skirt_h * 0.6, ph * 0.5 + 0.0008),
        Vec3::new(l * 0.22, 0.004, 0.0012),
    );

    // --- Slotblende mit Anschlüssen --------------------------------------------------------------------
    let bracket_w = if low_profile { 0.0185 } else { t.max(0.0185) };
    p.mat(PartMat::Lib(LibMat::BareMetal)).cuboid(
        Vec3::new(-l * 0.5 - 0.001, bracket_w * 0.5, -0.004),
        Vec3::new(0.0015, bracket_w, h + 0.004),
    );
    let outputs = spec.outputs as usize;
    if outputs > 0 {
        // Display-Ausgänge: DisplayPort (schmal) und HDMI (breiter), dazu Lüftungsgitter.
        let pitch = 0.0185;
        let start = -h * 0.5 + 0.012;
        for i in 0..outputs {
            let hdmi = i == outputs.min(4) / 2;
            let (w, hh) = if hdmi { (0.0145, 0.0060) } else { (0.0165, 0.0085) };
            let z = start + i as f32 * pitch;
            if z + w * 0.5 > h * 0.5 + 0.002 {
                break;
            }
            p.mat(dark).cuboid(
                Vec3::new(-l * 0.5 - 0.0018, bracket_w * 0.30, z - 0.004),
                Vec3::new(0.0016, hh, w),
            );
        }
        if bracket_w > 0.03 && !low_profile {
            for i in 0..4 {
                p.mat(dark).cuboid(
                    Vec3::new(-l * 0.5 - 0.0018, bracket_w * 0.72, -h * 0.4 + i as f32 * 0.02),
                    Vec3::new(0.0016, 0.012, 0.012),
                );
            }
        }
    } else {
        // Datacenter-Karte ohne Ausgänge: Bohrungsgitter für die Abluft.
        let rows = if bracket_w > 0.03 { 2 } else { 1 };
        for r in 0..rows {
            for i in 0..8 {
                p.mat(dark).cuboid(
                    Vec3::new(
                        -l * 0.5 - 0.0018,
                        bracket_w * (0.3 + 0.4 * r as f32),
                        -h * 0.42 + i as f32 * 0.0105,
                    ),
                    Vec3::new(0.0016, 0.007, 0.007),
                );
            }
        }
    }

    // --- Stromanschluss -----------------------------------------------------------------------------------
    if let Some((size, count)) = connector(spec.power) {
        let (port, _) = power_port(spec);
        let step = if spec.power == GpuPower::Eps8 { size.z } else { size.x } + 0.002;
        for i in 0..count {
            let offset = i as f32 * step - (count - 1) as f32 * step * 0.5;
            let c = if spec.power == GpuPower::Eps8 {
                Vec3::new(port.x - 0.002, 0.0055 + size.y * 0.5, port.z + offset)
            } else {
                Vec3::new(port.x - offset, 0.0055 + size.y * 0.5, ph * 0.5 + size.z * 0.5 - 0.004)
            };
            p.mat(plastic).cuboid(c, size);
        }
    }

    // --- Lüfter -----------------------------------------------------------------------------------------------
    match spec.cooler {
        Cooler::Axial => {
            let rotor = meshes.add(build_fan_rotor(fan_slots.first().map_or(0.03, |f| f.1)));
            for (i, (px, radius)) in fan_slots.iter().enumerate() {
                // Rahmen um die Aussparung + Nabe; der Rotor sitzt knapp unter der Hauben-Oberkante.
                p.mat(plastic).ring(
                    Affine3A::from_translation(Vec3::new(*px, t - 0.0035, 0.0)),
                    radius * 0.97,
                    radius * 1.05,
                    0.007,
                    40,
                );
                fans.push(FanMount {
                    mesh: rotor.clone(),
                    transform: Transform::from_xyz(*px, t - 0.0045, 0.0)
                        .with_rotation(Quat::from_rotation_y(i as f32 * 0.7)),
                });
            }
        }
        Cooler::Blower => {
            let (px, radius) = fan_slots[0];
            p.mat(plastic).ring(
                Affine3A::from_translation(Vec3::new(px, t - 0.0035, 0.0)),
                radius * 0.98,
                radius * 1.06,
                0.007,
                40,
            );
            let rotor = meshes.add(build_blower_rotor(radius * 0.94, (t * 0.5).clamp(0.008, 0.02)));
            fans.push(FanMount {
                mesh: rotor,
                transform: Transform::from_xyz(px, t - 0.0045 - (t * 0.5).clamp(0.008, 0.02) * 0.5, 0.0),
            });
        }
        Cooler::Passive => {}
    }

    p.finish(
        meshes,
        fans,
        Vec3::new(l + 0.012, t + 0.004, h + 0.012),
    )
}

/// Axiallüfter-Rotor: Nabe + 9 angestellte Blätter, zentriert im Ursprung, Achse = Y.
pub fn build_fan_rotor(radius: f32) -> Mesh {
    let mut b = MeshBuilder::new();
    b.cylinder(Affine3A::IDENTITY, radius * 0.32, 0.0028, 24);
    let blades = 9;
    let blade_len = radius * 0.66;
    let mid = radius * 0.30 + blade_len * 0.5;
    for i in 0..blades {
        let angle = i as f32 / blades as f32 * std::f32::consts::TAU;
        let xf = Affine3A::from_rotation_y(angle)
            * Affine3A::from_translation(Vec3::new(mid, 0.0, 0.0))
            * Affine3A::from_rotation_z(0.08) // leichte Wölbung nach oben
            * Affine3A::from_rotation_x(0.45); // Anstellwinkel
        b.cuboid_affine(xf, Vec3::new(blade_len, 0.0007, radius * 0.42));
    }
    b.build()
}

/// Radiallüfter-Laufrad (Blower): Nabe, Deckscheibe und viele radiale Schaufeln, Achse = Y.
pub fn build_blower_rotor(radius: f32, height: f32) -> Mesh {
    let mut b = MeshBuilder::new();
    b.cylinder(Affine3A::IDENTITY, radius * 0.28, height, 24);
    b.cylinder(
        Affine3A::from_translation(Vec3::new(0.0, height * 0.5 - 0.0004, 0.0)),
        radius,
        0.0008,
        32,
    );
    let blades = 28;
    let len = radius * 0.62;
    for i in 0..blades {
        let angle = i as f32 / blades as f32 * std::f32::consts::TAU;
        let xf = Affine3A::from_rotation_y(angle)
            * Affine3A::from_translation(Vec3::new(radius * 0.30 + len * 0.5, 0.0, 0.0))
            * Affine3A::from_rotation_y(0.35);
        b.cuboid_affine(xf, Vec3::new(len, height * 0.9, 0.0008));
    }
    b.build()
}
