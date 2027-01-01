//! Prozedurale Rack-Geräte: Netzwerk-Switch, USV und Lüftereinschub.
//! Lokaler Ursprung jeweils Mitte unten, Front zeigt nach +Z.

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::gpu::build_fan_rotor;
use super::item_mesh::{FanMount, ItemMeshes, PartMat, PartsBuilder};
use super::materials::LibMat;
use crate::core::catalog::{CoolingSpec, NetworkSpec, PortKind, UpsSpec};

/// Switch: 1U-Rackgerät (44,45 mm) mit realistischem Portraster – RJ45-Buchsen in zwei
/// gestaffelten Reihen, SFP-/QSFP-/OSFP-Käfige mit Metallschirm, Link-LEDs, Konsolen-/
/// Management-Port und Status-LEDs. Kleine Desktop-Switches (GS108) als Metallbox.
pub fn build_switch_meshes(spec: &NetworkSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let desktop = spec.ports <= 8;
    let size = if desktop {
        Vec3::new(0.158, 0.027, 0.101)
    } else {
        Vec3::new(0.44, 0.0445, 0.30)
    };
    let (w, h, d) = (size.x, size.y, size.z);
    let mut p = PartsBuilder::default();
    let body = PartMat::wear(spec.color, 0.7, 0.45);
    let metal = PartMat::Lib(LibMat::BareMetal);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    p.mat(body).cuboid(Vec3::new(0.0, h * 0.5, 0.0), size);
    let face_z = d * 0.5;

    if !desktop {
        // Rack-Ohren und seitliche Lüftungsschlitze.
        for sx in [-1.0_f32, 1.0] {
            p.mat(body).cuboid(
                Vec3::new(sx * (w * 0.5 + 0.0175), h * 0.5, d * 0.5 - 0.001),
                Vec3::new(0.035, h, 0.002),
            );
            p.mat(dark).cuboid(
                Vec3::new(sx * (w * 0.5 + 0.0175), h * 0.5, d * 0.5 + 0.0002),
                Vec3::new(0.007, 0.0060, 0.0006),
            );
        }
    }

    // --- Portraster ------------------------------------------------------------------------------
    // Geometrie je Bauform: (Breite, Höhe, Käfig-Vorsprung).
    let (port_w, port_h, protrude) = match spec.port_kind {
        PortKind::Rj45 => (0.0125, 0.0120, 0.0012),
        PortKind::Sfp => (0.0135, 0.0085, 0.0030),
        PortKind::Qsfp => (0.0185, 0.0085, 0.0030),
        PortKind::Osfp => (0.0230, 0.0095, 0.0035),
    };
    // OSFP: 2 Netzwerkports pro Käfig (QM9700: 32 Käfige für 64 Ports).
    let cages = if spec.port_kind == PortKind::Osfp { spec.ports / 2 } else { spec.ports } as usize;
    let rows = if desktop {
        1
    } else if cages > 24 || spec.port_kind != PortKind::Rj45 && cages > 12 {
        2
    } else {
        1
    };
    let rows = if spec.port_kind == PortKind::Sfp && cages <= 26 && !desktop { 1 } else { rows };
    let per_row = cages.div_ceil(rows);
    // Bei 48 RJ45 + 4 Uplinks bleibt rechts Platz für Uplink-SFPs; sonst bis zum Konsolenfeld.
    let usable = if desktop { w - 0.020 } else { w - 0.095 };
    let pitch = (usable / per_row as f32).min(port_w + 0.0012);
    let span = pitch * per_row as f32;
    let start_x = if desktop { -span * 0.5 } else { -w * 0.5 + 0.018 };
    let row_gap = if rows == 2 { port_h + 0.0035 } else { 0.0 };
    let base_y = if rows == 2 { h * 0.5 - row_gap * 0.5 } else { h * 0.46 };
    for i in 0..cages {
        // Zeilen abwechselnd (Port 1 oben, Port 2 unten, ...) wie bei Catalyst-Switches.
        let (row, col) = if rows == 2 && spec.port_kind == PortKind::Rj45 {
            (i % 2, i / 2)
        } else {
            (i / per_row, i % per_row)
        };
        let x = start_x + (col as f32 + 0.5) * pitch;
        let y = base_y + if rows == 2 { (if row == 0 { 1.0 } else { -1.0 }) * row_gap * 0.5 } else { 0.0 };
        // Käfig/Buchse (Metallschirm) + dunkle Öffnung.
        p.mat(metal).cuboid(
            Vec3::new(x, y, face_z + protrude * 0.5),
            Vec3::new(port_w, port_h, protrude),
        );
        p.mat(dark).cuboid(
            Vec3::new(x, y - port_h * 0.04, face_z + protrude + 0.0003),
            Vec3::new(port_w * 0.80, port_h * 0.70, 0.0008),
        );
        if spec.port_kind == PortKind::Rj45 {
            // Kontaktleiste im Inneren.
            p.mat(PartMat::Lib(LibMat::Gold)).cuboid(
                Vec3::new(x, y - port_h * 0.18, face_z + protrude + 0.0009),
                Vec3::new(port_w * 0.55, port_h * 0.14, 0.0006),
            );
        }
        // Link-/Aktivitäts-LED über dem Port.
        let led = if (i * 7 + 3) % 5 == 0 { LibMat::LedAmber } else { LibMat::LedGreen };
        if (i * 3) % 4 != 1 {
            p.mat(PartMat::Lib(led)).cuboid(
                Vec3::new(x, y + port_h * 0.5 + 0.0022, face_z + 0.0006),
                Vec3::new(0.0035, 0.0018, 0.0010),
            );
        }
    }
    // Konsolen-/Management-Port (RJ45 blau/schwarz), USB und Status-LEDs rechts.
    if !desktop {
        let cx = w * 0.5 - 0.045;
        p.mat(plastic).cuboid(
            Vec3::new(cx, h * 0.62, face_z + 0.0010),
            Vec3::new(0.0125, 0.0110, 0.0020),
        );
        p.mat(PartMat::Lib(LibMat::PlasticBlue)).cuboid(
            Vec3::new(cx + 0.016, h * 0.62, face_z + 0.0010),
            Vec3::new(0.0125, 0.0110, 0.0020),
        );
        p.mat(metal).cuboid(
            Vec3::new(cx + 0.032, h * 0.62, face_z + 0.0008),
            Vec3::new(0.0130, 0.0060, 0.0016),
        );
        for (k, led) in [LibMat::LedGreen, LibMat::LedGreen, LibMat::LedAmber, LibMat::LedGreen]
            .into_iter()
            .enumerate()
        {
            p.mat(PartMat::Lib(led)).cuboid(
                Vec3::new(cx + k as f32 * 0.0085 - 0.004, h * 0.22, face_z + 0.0006),
                Vec3::new(0.0035, 0.0035, 0.0010),
            );
        }
        // Lüftergitter rechts (Abluftschlitze).
        for i in 0..6 {
            p.mat(dark).cuboid(
                Vec3::new(w * 0.5 - 0.020, h * 0.25 + (i % 2) as f32 * 0.002, face_z + 0.0003),
                Vec3::new(0.0040 + 0.0, 0.0030, 0.0006),
            );
            let _ = i;
        }
    } else {
        p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
            Vec3::new(-w * 0.5 + 0.012, h * 0.75, face_z + 0.0006),
            Vec3::new(0.003, 0.003, 0.001),
        );
        // Gummifüße.
        for (sx, sz) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            p.mat(plastic).cylinder(
                Affine3A::from_translation(Vec3::new(sx * (w * 0.5 - 0.012), -0.0010, sz * (d * 0.5 - 0.012))),
                0.0050,
                0.0020,
                10,
            );
        }
    }

    let extra = if desktop { 0.0 } else { 0.07 };
    p.finish(meshes, Vec::new(), Vec3::new(w + extra, h, d + 0.004))
}

/// USV: Desktop-Gerät (Back-UPS) oder Rack-USV in 2U/3U mit Frontblende, LCD mit Tasten,
/// Power-Taster, Lüftungsschlitzen, Rack-Ohren und Griffen.
pub fn build_ups_meshes(spec: &UpsSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let desktop = spec.capacity_va < 1_000.0;
    // 3U (131 mm) bei großen Online-Geräten, sonst 2U (88 mm).
    let tall = spec.online && spec.capacity_va >= 3_000.0;
    let size = if desktop {
        Vec3::new(0.130, 0.100, 0.260)
    } else if tall {
        Vec3::new(0.430, 0.131, 0.570)
    } else {
        Vec3::new(0.430, 0.088, 0.440)
    };
    let (w, h, d) = (size.x, size.y, size.z);
    let mut p = PartsBuilder::default();
    let body = PartMat::wear((0.045, 0.045, 0.05), 0.3, 0.5);
    let bezel = PartMat::wear((0.09, 0.09, 0.10), 0.2, 0.55);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    p.mat(body).cuboid(Vec3::new(0.0, h * 0.5, 0.0), size);
    let fz = d * 0.5;

    if desktop {
        // Back-UPS: schwarzes Kunststoffgehäuse, Mulde mit Power-Taster und Status-LEDs.
        p.mat(bezel)
            .cuboid(Vec3::new(0.0, h * 0.5, fz + 0.0015), Vec3::new(w * 0.94, h * 0.92, 0.003));
        for i in 0..8 {
            p.mat(dark).cuboid(
                Vec3::new(-w * 0.34 + i as f32 * (w * 0.30 / 7.0), h * 0.40, fz + 0.0032),
                Vec3::new(0.0030, h * 0.55, 0.0008),
            );
        }
        p.mat(PartMat::Lib(LibMat::LabelWhite)).cylinder(
            Affine3A::from_rotation_translation(
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::new(w * 0.26, h * 0.62, fz + 0.0035),
            ),
            0.0115,
            0.0016,
            20,
        );
        p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
            Vec3::new(w * 0.26, h * 0.62, fz + 0.0046),
            Vec3::new(0.0120, 0.0120, 0.0008),
        );
        p.mat(PartMat::Lib(LibMat::LedAmber)).cuboid(
            Vec3::new(w * 0.26, h * 0.34, fz + 0.0035),
            Vec3::new(0.005, 0.004, 0.001),
        );
        // Gummifüße.
        for (sx, sz) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            p.mat(plastic).cylinder(
                Affine3A::from_translation(Vec3::new(sx * (w * 0.5 - 0.015), -0.001, sz * (d * 0.5 - 0.02))),
                0.0070,
                0.0020,
                10,
            );
        }
        return p.finish(meshes, Vec::new(), Vec3::new(w, h, d + 0.004));
    }

    // Rack-USV: dunklere Frontblende, Ohren mit Griffen.
    p.mat(bezel)
        .cuboid(Vec3::new(0.0, h * 0.5, fz + 0.002), Vec3::new(w, h, 0.004));
    for sx in [-1.0_f32, 1.0] {
        p.mat(body).cuboid(
            Vec3::new(sx * (w * 0.5 + 0.0245), h * 0.5, fz - 0.001),
            Vec3::new(0.049, h, 0.002),
        );
        p.mat(plastic).cuboid(
            Vec3::new(sx * (w * 0.5 + 0.0245), h * 0.5, fz + 0.012),
            Vec3::new(0.012, h * 0.55, 0.020),
        );
    }
    // Lüftungsschlitze links (Gitter), Batteriefach-Fuge.
    let slots = if tall { 24 } else { 20 };
    for i in 0..slots {
        p.mat(dark).cuboid(
            Vec3::new(-w * 0.46 + i as f32 * (w * 0.50 / slots as f32), h * 0.5, fz + 0.0042),
            Vec3::new(0.0032, h * 0.72, 0.0008),
        );
    }
    // LCD mit Rahmen, Navigationstasten und Power-Taster rechts.
    let lcd_x = w * 0.28;
    p.mat(plastic).cuboid(
        Vec3::new(lcd_x, h * 0.55, fz + 0.0044),
        Vec3::new(0.056, h * 0.34, 0.0012),
    );
    p.mat(PartMat::Lib(LibMat::Lcd)).cuboid(
        Vec3::new(lcd_x, h * 0.57, fz + 0.0052),
        Vec3::new(0.046, h * 0.24, 0.0008),
    );
    for k in 0..4 {
        p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
            Vec3::new(lcd_x - 0.021 + k as f32 * 0.014, h * 0.30, fz + 0.0046),
            Vec3::new(0.008, 0.0050, 0.0014),
        );
    }
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cylinder(
        Affine3A::from_rotation_translation(
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Vec3::new(w * 0.45, h * 0.55, fz + 0.0044),
        ),
        0.0080,
        0.0020,
        18,
    );
    p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
        Vec3::new(w * 0.45, h * 0.55, fz + 0.0056),
        Vec3::new(0.0085, 0.0085, 0.0008),
    );
    let extra = 0.098;
    p.finish(meshes, Vec::new(), Vec3::new(w + extra, h, d + 0.004))
}

/// Lüftereinschub (3U): Frontblech mit drei Lüftern samt Schutzgitter, Seitenwänden, Rack-Ohren
/// und Anschlusskabel. Die Lüfter blasen nach vorne.
pub fn build_cooling_meshes(spec: &CoolingSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let (w, h, d) = (0.44, 0.124, 0.060);
    let fan_r = 0.052;
    let mut p = PartsBuilder::default();
    let frame = PartMat::wear(spec.frame_color, 0.2, 0.6);
    let panel = PartMat::wear((0.08, 0.08, 0.09), 0.6, 0.5);
    let metal = PartMat::Lib(LibMat::BareMetal);
    let dark = PartMat::Lib(LibMat::HoleDark);

    // Frontblech (mit Ohren), Seitenwände, Rückwand.
    p.mat(panel)
        .cuboid(Vec3::new(0.0, h * 0.5, d * 0.5 - 0.001), Vec3::new(w + 0.04, h, 0.002));
    for sx in [-1.0_f32, 1.0] {
        p.mat(panel).cuboid(
            Vec3::new(sx * (w * 0.5 - 0.001), h * 0.5, 0.0),
            Vec3::new(0.002, h, d),
        );
    }
    p.mat(panel)
        .cuboid(Vec3::new(0.0, h * 0.5, -d * 0.5 + 0.001), Vec3::new(w, h, 0.002));
    // Zuleitung mit Zugentlastung an der Rückwand.
    p.mat(PartMat::Lib(LibMat::PlasticBlack)).cylinder(
        Affine3A::from_rotation_translation(
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Vec3::new(w * 0.38, h * 0.3, -d * 0.5 - 0.012),
        ),
        0.005,
        0.024,
        10,
    );

    let rotor = meshes.add(build_fan_rotor(fan_r * 0.95));
    let mut fans = Vec::new();
    let n = spec.fans.max(1);
    for i in 0..n {
        let x = -w * 0.5 + (i as f32 + 0.5) * w / n as f32;
        let center = Vec3::new(x, h * 0.5, 0.0);
        let xf = Affine3A::from_rotation_translation(
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            center,
        );
        // Quadratischer Lüfterrahmen mit runder Öffnung.
        p.mat(frame).ring(
            xf * Affine3A::from_rotation_y(std::f32::consts::FRAC_PI_4),
            fan_r * 1.02,
            fan_r * 1.45,
            d - 0.006,
            4,
        );
        p.mat(frame).ring(xf, fan_r, fan_r * 1.04, d - 0.006, 32);
        // Schutzgitter vorne: konzentrische Ringe + Speichen.
        let gz = d * 0.5 + 0.0012;
        for r in [fan_r * 0.98, fan_r * 0.66, fan_r * 0.33] {
            p.mat(metal).ring(
                Affine3A::from_rotation_translation(
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    Vec3::new(x, h * 0.5, gz),
                ),
                r - 0.0012,
                r,
                0.0016,
                30,
            );
        }
        for k in 0..4 {
            let a = k as f32 / 4.0 * std::f32::consts::PI;
            p.mat(metal).cuboid_affine(
                Affine3A::from_rotation_translation(
                    Quat::from_rotation_z(a),
                    Vec3::new(x, h * 0.5, gz),
                ),
                Vec3::new(fan_r * 2.0, 0.0014, 0.0016),
            );
        }
        p.mat(dark).cylinder(
            Affine3A::from_rotation_translation(
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::new(x, h * 0.5, d * 0.5 - 0.004),
            ),
            fan_r * 0.30,
            0.0010,
            16,
        );
        fans.push(FanMount {
            mesh: rotor.clone(),
            transform: Transform::from_translation(center + Vec3::Z * 0.004)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        });
    }

    p.finish(meshes, fans, Vec3::new(w + 0.04, h, d))
}
