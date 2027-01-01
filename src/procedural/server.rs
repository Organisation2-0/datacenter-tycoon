//! Prozedurale Rackserver: 3U-Gehäuse (ohne Deckel), Mainboard und die Bauteile, die hinein-
//! gesteckt werden (CPU mit Passivkühler, RAM-Riegel, Laufwerke). Netzteile und GPUs haben
//! eigene Generatoren (`psu.rs`, `gpu.rs`) und sitzen in den Gehäuse-Slots.
//!
//! Gehäuse-Koordinaten (Ursprung: Mitte unten, Front/Laufwerke zeigen nach +Z):
//! * Front (z = +0.15 … +0.30): vier Laufwerksschächte
//! * z ≈ +0.12: Lüfterwand
//! * z = -0.175 … +0.085: Mainboard mit 2 CPU-Sockeln und 8 DIMM-Slots
//! * **obere Ebene** (y ≥ 0.064): GPUs liegen quer in Längsrichtung über Mainboard und
//!   Lüfterwand (bis zu 3 nebeneinander)
//! * Rückseite (z = -0.30 … -0.10, y ≥ 0.03): Netzteile über dem hinteren Mainboard-Rand
//!
//! Slot-Reihenfolge: siehe `catalog::server_slot_type`.

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::gpu::build_fan_rotor;
use super::item_mesh::{FanMount, ItemMeshes, PartMat, PartsBuilder};
use super::materials::LibMat;
use super::mesh_builder::MeshBuilder;
use crate::core::catalog::{
    CHASSIS_SLOTS, ChassisSpec, CPU_FIRST, CpuSocket, CpuSpec, DIMM_FIRST, DRIVE_FIRST, DriveKind, GPU_FIRST,
    PSU_FIRST, RamSpec, RamType, SERVER_CPU_SLOTS, SERVER_DRIVE_SLOTS, ServerSpec, SlotType,
    StorageSpec,
};

/// Außenmaße des Servergehäuses (3U).
pub const CHASSIS_SIZE: Vec3 = Vec3::new(0.43, 0.13, 0.60);
/// Oberkante der Hauptplatine.
const BOARD_TOP: f32 = 0.0096;
const BOARD_LEN: f32 = 0.26;
const BOARD_Z: f32 = -0.045;
const CPU_Z: f32 = BOARD_Z + 0.0175;
const CPU_X: [f32; SERVER_CPU_SLOTS] = [-0.105, 0.105];
/// Je CPU zwei DIMMs links und zwei rechts.
const DIMM_OFFSETS: [f32; 4] = [-0.058, -0.050, 0.050, 0.058];
const DRIVE_X: [f32; SERVER_DRIVE_SLOTS] = [-0.153, -0.051, 0.051, 0.153];
const DRIVE_SIZE: Vec3 = Vec3::new(0.100, 0.026, 0.147);
const DIMM_SIZE: Vec3 = Vec3::new(0.0013, 0.031, 0.133);
/// Lüfterwand.
const FAN_Z: f32 = CHASSIS_SIZE.z * 0.5 - DRIVE_SIZE.z - 0.03;
/// Höhe, auf der die GPUs aufliegen (Unterkante), und Mitte ihrer Längsachse.
const GPU_Y: f32 = 0.070;
const GPU_Z: f32 = 0.125;
/// Höhe der Netzteil-Auflage und Mitte der Netzteile (Rückseite).
const PSU_Y: f32 = 0.030;
const PSU_Z: f32 = -0.20;

/// Lage und Picking-Volumen eines Gehäuse-Steckplatzes (relativ zum Gehäuse-Ursprung).
#[derive(Debug, Clone, Copy)]
pub struct SlotInfo {
    pub slot_type: SlotType,
    /// Montagepunkt (Mitte unten des eingesteckten Teils, in Gehäuse-Koordinaten).
    pub anchor: Vec3,
    /// Mittelpunkt des Picking-Quaders.
    pub center: Vec3,
    /// Halbe Ausdehnung des Picking-Quaders im **Socket-Koordinatensystem** (siehe `rotation`).
    pub half_extents: Vec3,
    /// Ausrichtung des Sockets (und damit des eingesteckten Teils) um die Hochachse.
    pub rotation: Quat,
    /// Hat dieses Gehäuse-Modell diesen Platz überhaupt?
    pub available: bool,
}

impl SlotInfo {
    fn new(slot_type: SlotType, anchor: Vec3, half: Vec3) -> Self {
        Self {
            slot_type,
            anchor,
            center: anchor + Vec3::Y * half.y,
            half_extents: half,
            rotation: Quat::IDENTITY,
            available: true,
        }
    }
}

/// X-Positionen von `n` Teilen nebeneinander, `pitch` Abstand.
fn columns(n: usize, pitch: f32) -> Vec<f32> {
    (0..n)
        .map(|i| (i as f32 - (n as f32 - 1.0) * 0.5) * pitch)
        .collect()
}

/// Alle [`CHASSIS_SLOTS`] Steckplätze in Slot-Reihenfolge; nicht vorhandene sind `available: false`.
pub fn chassis_slots(spec: &ChassisSpec) -> Vec<SlotInfo> {
    let mut slots = Vec::with_capacity(CHASSIS_SLOTS);

    // Mainboard: Anker im Gehäuse-Ursprung (das Board-Mesh ist in Gehäuse-Koordinaten modelliert).
    let mut board = SlotInfo::new(SlotType::Board, Vec3::ZERO, Vec3::new(0.205, 0.012, BOARD_LEN * 0.5));
    board.center = Vec3::new(0.0, BOARD_TOP * 0.5, BOARD_Z);
    slots.push(board);

    for x in CPU_X {
        slots.push(SlotInfo::new(
            SlotType::Cpu,
            Vec3::new(x, BOARD_TOP, CPU_Z),
            Vec3::new(0.042, 0.026, 0.045),
        ));
    }
    for cpu_x in CPU_X {
        for dx in DIMM_OFFSETS {
            slots.push(SlotInfo::new(
                SlotType::Dimm,
                Vec3::new(cpu_x + dx, BOARD_TOP + 0.002, CPU_Z),
                Vec3::new(0.0035, 0.018, DIMM_SIZE.z * 0.5),
            ));
        }
    }
    for x in DRIVE_X {
        slots.push(SlotInfo::new(
            SlotType::Drive,
            Vec3::new(x, 0.004, CHASSIS_SIZE.z * 0.5 - DRIVE_SIZE.z * 0.5 - 0.002),
            DRIVE_SIZE * 0.5,
        ));
    }
    // Netzteile: um 180° gedreht, damit die Kaltgerätebuchse nach hinten zeigt.
    let psu_x = columns(spec.psu_slots, 0.21);
    for i in 0..crate::core::catalog::SERVER_PSU_SLOTS {
        let mut info = SlotInfo::new(
            SlotType::Psu,
            Vec3::new(psu_x.get(i).copied().unwrap_or(0.0), PSU_Y, PSU_Z),
            Vec3::new(0.085, 0.045, 0.11),
        );
        info.rotation = Quat::from_rotation_y(std::f32::consts::PI);
        info.available = i < spec.psu_slots;
        slots.push(info);
    }
    // GPUs: Länge entlang Z (Slotblende hinten), Karten nebeneinander.
    let gpu_x = columns(spec.gpu_slots, 0.14);
    for i in 0..crate::core::catalog::SERVER_GPU_SLOTS {
        // Halbe Ausdehnung im Socket-System: x = Kartenlänge, y = Dicke, z = Kartenhöhe.
        let mut info = SlotInfo::new(
            SlotType::Gpu,
            Vec3::new(gpu_x.get(i).copied().unwrap_or(0.0), GPU_Y, GPU_Z),
            Vec3::new(0.17, 0.035, 0.064),
        );
        info.rotation = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
        info.available = i < spec.gpu_slots;
        slots.push(info);
    }
    debug_assert_eq!(slots.len(), CHASSIS_SLOTS);
    debug_assert_eq!(slots[CPU_FIRST].slot_type, SlotType::Cpu);
    debug_assert_eq!(slots[DIMM_FIRST].slot_type, SlotType::Dimm);
    debug_assert_eq!(slots[DRIVE_FIRST].slot_type, SlotType::Drive);
    debug_assert_eq!(slots[PSU_FIRST].slot_type, SlotType::Psu);
    debug_assert_eq!(slots[GPU_FIRST].slot_type, SlotType::Gpu);
    slots
}

/// Leeres Gehäuse: Blechschale ohne Deckel, Laufwerksschächte, Lüfterwand, Frontpanel mit
/// Lüftungsgitter, Bedienfeld und Rack-Ohren, Auflagen für die GPU-Ebene und die Netzteile
/// sowie Abstandsbolzen für das Mainboard.
pub fn build_chassis_meshes(spec: &ChassisSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let (w, h, d) = (CHASSIS_SIZE.x, CHASSIS_SIZE.y, CHASSIS_SIZE.z);
    let mut p = PartsBuilder::default();
    let sheet = PartMat::wear(spec.color, 0.85, 0.42);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let metal = PartMat::Lib(LibMat::BareMetal);

    // --- Blechschale ------------------------------------------------------------------------
    {
        let c = p.mat(sheet);
        c.cuboid(Vec3::new(0.0, 0.001, 0.0), Vec3::new(w, 0.002, d));
        for sx in [-1.0, 1.0] {
            c.cuboid(Vec3::new(sx * (w * 0.5 - 0.00075), h * 0.5, 0.0), Vec3::new(0.0015, h, d));
            // Rack-Ohren vorne (19 Zoll = 482,6 mm → je 26 mm überstehend).
            c.cuboid(
                Vec3::new(sx * (w * 0.5 + 0.013), h * 0.5, d * 0.5 - 0.001),
                Vec3::new(0.026, h, 0.002),
            );
        }
        c.cuboid(Vec3::new(0.0, h * 0.5, -d * 0.5 + 0.00075), Vec3::new(w, h, 0.0015));
        // Frontblende über den Laufwerken.
        let top_y = 0.004 + DRIVE_SIZE.y + 0.003;
        c.cuboid(
            Vec3::new(0.0, (top_y + h) * 0.5, d * 0.5 - 0.00075),
            Vec3::new(w, h - top_y, 0.0015),
        );
        // Trennstege zwischen den Laufwerksschächten.
        for x in [-0.204, -0.102, 0.0, 0.102, 0.204] {
            c.cuboid(
                Vec3::new(x, 0.004 + DRIVE_SIZE.y * 0.5, d * 0.5 - DRIVE_SIZE.z * 0.5),
                Vec3::new(0.0015, DRIVE_SIZE.y + 0.004, DRIVE_SIZE.z),
            );
        }
        // GPU-Ebene: zwei Querstreben auf Eckpfosten.
        for z in [0.01, 0.25] {
            c.cuboid(Vec3::new(0.0, GPU_Y - 0.004, z), Vec3::new(w - 0.004, 0.006, 0.012));
            for sx in [-1.0, 1.0] {
                c.cuboid(
                    Vec3::new(sx * (w * 0.5 - 0.01), (GPU_Y - 0.004) * 0.5, z),
                    Vec3::new(0.012, GPU_Y - 0.004, 0.012),
                );
            }
        }
        // Netzteil-Auflage hinten (schirmt zugleich den hinteren Platinenrand ab).
        c.cuboid(
            Vec3::new(0.0, PSU_Y - 0.002, PSU_Z),
            Vec3::new(w - 0.004, 0.003, 0.20),
        );
        for sx in [-1.0, 1.0] {
            c.cuboid(
                Vec3::new(sx * (w * 0.5 - 0.01), (PSU_Y - 0.003) * 0.5, PSU_Z),
                Vec3::new(0.012, PSU_Y - 0.003, 0.012),
            );
        }
        // Luftleitblech über den CPUs (Tunnel für den Kühlluftstrom).
        for x in [-0.105_f32, 0.105] {
            for sx in [-1.0_f32, 1.0] {
                c.cuboid(
                    Vec3::new(x + sx * 0.052, 0.036, -0.03),
                    Vec3::new(0.0012, 0.040, 0.11),
                );
            }
        }
    }
    // Leere Schächte innen dunkel.
    p.mat(dark).cuboid(
        Vec3::new(0.0, 0.004 + DRIVE_SIZE.y * 0.5, d * 0.5 - DRIVE_SIZE.z - 0.003),
        Vec3::new(w - 0.01, DRIVE_SIZE.y, 0.002),
    );
    // Abstandsbolzen für das Mainboard.
    for (x, z) in [(-0.19, BOARD_Z - 0.12), (0.19, BOARD_Z - 0.12), (-0.19, BOARD_Z + 0.1), (0.19, BOARD_Z + 0.1)] {
        p.mat(PartMat::Lib(LibMat::Gold))
            .cuboid(Vec3::new(x, 0.005, z), Vec3::new(0.006, 0.007, 0.006));
    }

    // --- Frontpanel: Lüftungsgitter ---------------------------------------------------------------
    let front_z = d * 0.5 + 0.0003;
    {
        let slots = p.detail(dark);
        let y0 = 0.004 + DRIVE_SIZE.y + 0.016;
        for row in 0..5 {
            for col in 0..30 {
                let x = -0.195 + col as f32 * 0.0072;
                slots.cuboid(
                    Vec3::new(x, y0 + row as f32 * 0.0125, front_z),
                    Vec3::new(0.0052, 0.0075, 0.0006),
                );
            }
        }
    }
    // Bedienfeld rechts: Power-Taster (mit Ring), Reset, LEDs, 2× USB.
    let px = w * 0.5 - 0.050;
    let py = h - 0.030;
    p.mat(metal).ring(
        Affine3A::from_rotation_translation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(px - 0.022, py, d * 0.5 + 0.0015)),
        0.0040,
        0.0058,
        0.003,
        16,
    );
    p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
        Vec3::new(px - 0.022, py, d * 0.5 + 0.0031),
        Vec3::new(0.0034, 0.0034, 0.0008),
    );
    p.mat(plastic).cuboid(Vec3::new(px - 0.006, py, d * 0.5 + 0.002), Vec3::new(0.007, 0.007, 0.004));
    for (i, led) in [LibMat::LedGreen, LibMat::LedAmber, LibMat::LedGreen, LibMat::LedAmber]
        .into_iter()
        .enumerate()
    {
        p.mat(PartMat::Lib(led)).cuboid(
            Vec3::new(px + 0.008 + i as f32 * 0.008, py + 0.012, d * 0.5 + 0.0008),
            Vec3::new(0.0034, 0.0034, 0.0012),
        );
    }
    for i in 0..2 {
        p.mat(dark).cuboid(
            Vec3::new(px + 0.012 + i as f32 * 0.016, py - 0.008, d * 0.5 + 0.0006),
            Vec3::new(0.0135, 0.0058, 0.0012),
        );
        p.mat(metal).cuboid(
            Vec3::new(px + 0.012 + i as f32 * 0.016, py - 0.008, d * 0.5 + 0.0003),
            Vec3::new(0.0150, 0.0070, 0.0006),
        );
    }
    // Griffe an den Rack-Ohren.
    for sx in [-1.0_f32, 1.0] {
        p.mat(plastic).cuboid(
            Vec3::new(sx * (w * 0.5 + 0.013), h * 0.5, d * 0.5 + 0.008),
            Vec3::new(0.012, h * 0.55, 0.014),
        );
        for sy in [-1.0_f32, 1.0] {
            p.mat(metal).cuboid(
                Vec3::new(sx * (w * 0.5 + 0.013), h * 0.5 + sy * h * 0.30, d * 0.5 + 0.0012),
                Vec3::new(0.012, 0.007, 0.0025),
            );
        }
    }

    // --- Lüfterwand mit Rahmen ----------------------------------------------------------------------
    let fan_r = 0.026;
    let rotor = meshes.add(build_fan_rotor(fan_r));
    let mut fans = Vec::new();
    // Tragrahmen der Lüfterwand (Querblech mit Aussparungen wird durch vier Rahmen angedeutet).
    p.mat(sheet).cuboid(Vec3::new(0.0, 0.0095, FAN_Z), Vec3::new(w - 0.004, 0.017, 0.004));
    p.mat(sheet).cuboid(Vec3::new(0.0, 0.0625, FAN_Z), Vec3::new(w - 0.004, 0.003, 0.004));
    for i in 0..4 {
        let x = -0.15 + i as f32 * 0.1;
        let xf = Affine3A::from_rotation_translation(
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Vec3::new(x, 0.035, FAN_Z),
        );
        p.mat(plastic).ring(xf, fan_r * 1.02, fan_r * 1.25, 0.025, 28);
        // Lüftergitter-Querstäbe (80-mm-Lüfter, Vorderseite).
        for k in [-0.5_f32, 0.5] {
            p.mat(dark).cuboid(
                Vec3::new(x, 0.035 + k * fan_r, FAN_Z + 0.013),
                Vec3::new(fan_r * 1.9, 0.001, 0.001),
            );
        }
        fans.push(FanMount {
            mesh: rotor.clone(),
            transform: Transform::from_xyz(x, 0.035, FAN_Z)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        });
    }

    // Blechschrauben an den Seitenwänden (außen), Seriennummern-Aufkleber, Lüfterkabel.
    {
        let screws = p.detail(PartMat::Lib(LibMat::Chip));
        for sx in [-1.0_f32, 1.0] {
            for k in 0..8 {
                for y in [0.020_f32, 0.110] {
                    screws.cylinder(
                        Affine3A::from_rotation_translation(
                            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                            Vec3::new(sx * (w * 0.5 + 0.0003), y, -0.27 + k as f32 * 0.075),
                        ),
                        0.0022,
                        0.0010,
                        8,
                    );
                }
            }
        }
    }
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
        Vec3::new(-0.150, h - 0.012, d * 0.5 + 0.0009),
        Vec3::new(0.050, 0.014, 0.0004),
    );
    for k in 0..3 {
        p.detail(dark).cuboid(
            Vec3::new(-0.150, h - 0.008 - k as f32 * 0.0040, d * 0.5 + 0.0012),
            Vec3::new(0.040 - k as f32 * 0.008, 0.0012, 0.0003),
        );
    }
    for i in 0..4 {
        let x = -0.15 + i as f32 * 0.1;
        p.detail(plastic).cuboid(
            Vec3::new(x, 0.014, (FAN_Z - 0.014 + 0.073) * 0.5),
            Vec3::new(0.0030, 0.0030, FAN_Z - 0.014 - 0.073),
        );
    }
    p.finish(meshes, fans, CHASSIS_SIZE + Vec3::new(0.026, 0.0, 0.0))
}

/// Gehäuse-/Package-Maße je Sockel: (Package-Breite x, Package-Tiefe z, Kühlkörper-Breite,
/// Kühlkörper-Tiefe, Anzahl Lamellen, Kühlerhöhe).
fn socket_dims(socket: CpuSocket) -> (f32, f32, f32, f32, usize, f32) {
    match socket {
        CpuSocket::Lga2011 | CpuSocket::Lga2011v3 => (0.0525, 0.0450, 0.070, 0.085, 22, 0.050),
        CpuSocket::Lga3647 => (0.0760, 0.0565, 0.082, 0.090, 26, 0.052),
        CpuSocket::Lga4189 => (0.0735, 0.0566, 0.082, 0.090, 26, 0.052),
        CpuSocket::Lga4677 => (0.0775, 0.0565, 0.084, 0.092, 28, 0.054),
        CpuSocket::Sp3 => (0.0754, 0.0585, 0.084, 0.094, 28, 0.052),
        CpuSocket::Sp5 => (0.0754, 0.0720, 0.088, 0.100, 30, 0.054),
    }
}


// ---------------------------------------------------------------------------------------------
// Feindetails (Siebdruck, Leiterbahnen, SMD-Bauteile) – wie in PC Building Simulator
// ---------------------------------------------------------------------------------------------

/// Deterministischer Pseudozufall in [0, 1) für Beschriftungen und Bauteilraster.
fn hash01(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9e37_79b1) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65_535.0
}

/// Siebdruck-Beschriftung: `n` kleine Striche in +X-Richtung (wirkt wie Schrift).
fn silk_text(b: &mut MeshBuilder, at: Vec3, n: usize, seed: u32, scale: f32) {
    let mut x = 0.0;
    for k in 0..n {
        let w = (0.0012 + hash01(seed * 31 + k as u32) * 0.0018) * scale;
        b.cuboid(
            at + Vec3::new(x + w * 0.5, 0.00015, 0.0),
            Vec3::new(w, 0.0003, 0.0022 * scale),
        );
        x += w + 0.0008 * scale;
    }
}

/// Siebdruck-Rahmen um ein Bauteil (Mitte, Ausdehnung in x/z).
fn silk_rect(b: &mut MeshBuilder, center: Vec3, size_x: f32, size_z: f32) {
    let t = 0.0006;
    for sz in [-1.0_f32, 1.0] {
        b.cuboid(
            center + Vec3::new(0.0, 0.00015, sz * size_z * 0.5),
            Vec3::new(size_x, 0.0003, t),
        );
    }
    for sx in [-1.0_f32, 1.0] {
        b.cuboid(
            center + Vec3::new(sx * size_x * 0.5, 0.00015, 0.0),
            Vec3::new(t, 0.0003, size_z),
        );
    }
}

/// Bündel paralleler Leiterbahnen entlang Z (`along_z`) oder X.
fn trace_bundle(b: &mut MeshBuilder, origin: Vec3, length: f32, count: usize, pitch: f32, along_z: bool) {
    for k in 0..count {
        let off = (k as f32 - (count as f32 - 1.0) * 0.5) * pitch;
        // Leichte Längenstreuung wirkt wie ein geroutetes Bündel.
        let len = length * (0.85 + 0.15 * hash01(k as u32 * 7 + count as u32));
        if along_z {
            b.cuboid(origin + Vec3::new(off, 0.00012, 0.0), Vec3::new(0.0006, 0.00024, len));
        } else {
            b.cuboid(origin + Vec3::new(0.0, 0.00012, off), Vec3::new(len, 0.00024, 0.0006));
        }
    }
}

/// Mainboard-Details: Leiterbahnen zwischen Sockeln, RAM und Spannungswandlern, Siebdruck,
/// SMD-Bauteile, Lüfter-/USB-/TPM-Header, BMC- und BIOS-Chip, Montagebohrungen.
fn add_board_details(p: &mut PartsBuilder, spec: &ServerSpec) {
    let c = spec.pcb_color;
    let trace_mat = PartMat::wear((c.0 * 1.6 + 0.02, c.1 * 1.5 + 0.03, c.2 * 1.6 + 0.02), 0.15, 0.45);
    let silk = PartMat::Lib(LibMat::LabelWhite);
    let chip = PartMat::Lib(LibMat::Chip);
    let gold = PartMat::Lib(LibMat::Gold);
    let dark = PartMat::Lib(LibMat::HoleDark);
    let white = PartMat::Lib(LibMat::PlasticWhite);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let (pkg_w, pkg_d, ..) = socket_dims(spec.socket);
    let y0 = BOARD_TOP;

    for (n, x) in CPU_X.into_iter().enumerate() {
        let cpu_here = n < spec.cpu_slots;
        // Speicherkanäle: Bündel zwischen Sockel und den beiden DIMM-Reihen (nur bei Sockel + RAM).
        if cpu_here && spec.dimm_slots > n * 4 {
            for sx in [-1.0_f32, 1.0] {
                let gap_from = pkg_w * 0.5 + 0.008;
                let gap_to = 0.047;
                let len = (gap_to - gap_from).max(0.004);
                trace_bundle(
                    p.detail(trace_mat),
                    Vec3::new(x + sx * (gap_from + len * 0.5), y0, CPU_Z),
                    len,
                    12,
                    0.0042,
                    false,
                );
            }
        }
        if cpu_here {
            // Versorgungsbahnen vom Spannungswandler zum Sockel.
            trace_bundle(
                p.detail(trace_mat),
                Vec3::new(x, y0, CPU_Z - pkg_d * 0.5 - 0.016),
                0.024,
                14,
                0.0045,
                true,
            );
            // Siebdruck: Sockelrahmen, Bezeichnung, Pin-1-Markierung.
            let s = p.detail(silk);
            silk_rect(s, Vec3::new(x, y0, CPU_Z), pkg_w + 0.020, pkg_d + 0.020);
            silk_text(s, Vec3::new(x - 0.016, y0, CPU_Z + pkg_d * 0.5 + 0.016), 6, 10 + n as u32, 1.0);
            s.cuboid(
                Vec3::new(x - pkg_w * 0.5 - 0.008, y0 + 0.00015, CPU_Z - pkg_d * 0.5 - 0.008),
                Vec3::new(0.003, 0.0003, 0.003),
            );
            // Entkoppel-Kondensatoren (SMD) rund um den Sockel.
            let caps = p.detail(chip);
            for k in 0..10 {
                for r in 0..2 {
                    caps.cuboid(
                        Vec3::new(
                            x - pkg_w * 0.5 + 0.004 + k as f32 * (pkg_w - 0.008) / 9.0,
                            y0 + 0.0004,
                            CPU_Z + pkg_d * 0.5 + 0.009 + r as f32 * 0.0045,
                        ),
                        Vec3::new(0.0016, 0.0008, 0.0032),
                    );
                }
            }
        }
        // DIMM-Bezeichnungen (A1, A2, …) neben den Slots.
        let tag = p.detail(silk);
        for (i, dx) in DIMM_OFFSETS.into_iter().enumerate() {
            if n * 4 + i >= spec.dimm_slots {
                continue;
            }
            silk_text(tag, Vec3::new(x + dx - 0.0045, y0, CPU_Z - DIMM_SIZE.z * 0.5 - 0.016), 3, 40 + (n * 4 + i) as u32, 0.7);
        }
    }
    // CPU-Brücke zwischen den Sockeln (Interconnect-Bahnen).
    if spec.cpu_slots == 2 {
        trace_bundle(
            p.detail(trace_mat),
            Vec3::new(0.0, y0, CPU_Z),
            0.060,
            16,
            0.0040,
            false,
        );
    }
    // PCIe-Bahnen vom Chipsatz zum x16-Slot.
    trace_bundle(p.detail(trace_mat), Vec3::new(0.0, y0, BOARD_Z + 0.062), 0.034, 16, 0.0038, true);
    silk_rect(p.detail(silk), Vec3::new(0.0, y0, BOARD_Z + 0.03), 0.046, 0.046);
    silk_text(p.detail(silk), Vec3::new(-0.012, y0, BOARD_Z + 0.062), 5, 77, 0.9);

    // Lüfter-Header (weiße 4-Pin-Stecker) an der Vorderkante, USB-/TPM-/Panel-Header links.
    for (k, x) in [-0.150_f32, -0.128, -0.106, 0.090, 0.112, 0.134, 0.156].into_iter().enumerate() {
        p.mat(white).cuboid(Vec3::new(x, y0 + 0.0025, 0.073), Vec3::new(0.0085, 0.0050, 0.0050));
        silk_text(p.detail(silk), Vec3::new(x - 0.004, y0, 0.0805), 4, 90 + k as u32, 0.6);
        for pin in 0..4 {
            p.detail(gold).cuboid(
                Vec3::new(x - 0.0030 + pin as f32 * 0.0020, y0 + 0.0056, 0.073),
                Vec3::new(0.0004, 0.0012, 0.0004),
            );
        }
    }
    // TPM-/Front-Panel-Header: zwei Reihen Stiftleisten.
    for (hx, hz, cols) in [(-0.168_f32, -0.02_f32, 10usize), (-0.168, 0.02, 8)] {
        p.mat(plastic).cuboid(
            Vec3::new(hx, y0 + 0.0013, hz),
            Vec3::new(0.0050, 0.0026, cols as f32 * 0.0025),
        );
        for k in 0..cols {
            for r in [-0.0009_f32, 0.0009] {
                p.detail(gold).cuboid(
                    Vec3::new(hx + r, y0 + 0.0032, hz - (cols as f32 - 1.0) * 0.00125 + k as f32 * 0.0025),
                    Vec3::new(0.0004, 0.0010, 0.0004),
                );
            }
        }
    }
    // BMC-Chip (Fernwartung) und BIOS-Flash mit Aufkleber, SMD-Spulen daneben.
    p.mat(chip).cuboid(Vec3::new(0.085, y0 + 0.0011, -0.150), Vec3::new(0.0210, 0.0022, 0.0210));
    silk_rect(p.detail(silk), Vec3::new(0.085, y0, -0.150), 0.030, 0.030);
    silk_text(p.detail(silk), Vec3::new(0.070, y0, -0.172), 5, 120, 0.8);
    p.mat(chip).cuboid(Vec3::new(0.130, y0 + 0.0008, -0.150), Vec3::new(0.0075, 0.0016, 0.0050));
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
        Vec3::new(0.130, y0 + 0.0018, -0.150),
        Vec3::new(0.0060, 0.0003, 0.0040),
    );
    for k in 0..6 {
        p.detail(chip).cuboid(
            Vec3::new(0.105 + k as f32 * 0.0035, y0 + 0.0005, -0.135),
            Vec3::new(0.0022, 0.0010, 0.0030),
        );
    }
    // Montagebohrungen mit Messingring.
    for (x, z) in [(-0.17, BOARD_Z - 0.12), (0.17, BOARD_Z - 0.12), (-0.17, BOARD_Z + 0.10), (0.17, BOARD_Z + 0.10), (0.0, BOARD_Z - 0.12), (0.0, BOARD_Z + 0.10)] {
        p.detail(gold).ring(Affine3A::from_translation(Vec3::new(x, y0 + 0.0003, z)), 0.0020, 0.0042, 0.0006, 14);
        p.detail(dark).cylinder(Affine3A::from_translation(Vec3::new(x, y0 + 0.0004, z)), 0.0020, 0.0006, 12);
    }
    // Hersteller-Beschriftung groß auf der Platine (zwischen Chipsatz und Sockeln).
    silk_text(p.detail(silk), Vec3::new(-0.03, y0, BOARD_Z + 0.105), 9, 200, 1.4);
}

/// Mainboard (Dual-Sockel): Platine, Sockel mit Haltebügel, DIMM-Slots, Spannungswandler mit
/// Kühlkörpern und Drosseln, Chipsatz, PCIe-Slot, Stromanschlüsse, Batterie und Rück-I/O.
/// Modelliert in Gehäuse-Koordinaten (Anker im Gehäuse-Ursprung).
pub fn build_board_meshes(spec: &ServerSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let mut p = PartsBuilder::default();
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let white = PartMat::Lib(LibMat::PlasticWhite);
    let blue = PartMat::Lib(LibMat::PlasticBlue);
    let chip = PartMat::Lib(LibMat::Chip);
    let metal = PartMat::Lib(LibMat::BareMetal);
    let gold = PartMat::Lib(LibMat::Gold);
    let (pkg_w, pkg_d, ..) = socket_dims(spec.socket);

    p.mat(PartMat::wear(spec.pcb_color, 0.1, 0.55)).cuboid(
        Vec3::new(0.0, BOARD_TOP - 0.0008, BOARD_Z),
        Vec3::new(CHASSIS_SIZE.x - 0.07, 0.0016, BOARD_LEN),
    );
    for (n, x) in CPU_X.into_iter().enumerate() {
        let a = Vec3::new(x, BOARD_TOP, CPU_Z);
        let has_cpu = n < spec.cpu_slots;
        if has_cpu {
        // Sockelkörper (schwarz) mit Metallrahmen (ILM) und Haltebügel.
        p.mat(plastic)
            .cuboid(a + Vec3::Y * 0.002, Vec3::new(pkg_w + 0.010, 0.004, pkg_d + 0.010));
        p.mat(metal).cuboid(
            a + Vec3::new(0.0, 0.0044, -(pkg_d * 0.5 + 0.004)),
            Vec3::new(pkg_w + 0.012, 0.0016, 0.004),
        );
        p.mat(metal).cuboid(
            a + Vec3::new(0.0, 0.0044, pkg_d * 0.5 + 0.004),
            Vec3::new(pkg_w + 0.012, 0.0016, 0.004),
        );
        for sx in [-1.0_f32, 1.0] {
            p.mat(metal).cuboid(
                a + Vec3::new(sx * (pkg_w * 0.5 + 0.004), 0.0044, 0.0),
                Vec3::new(0.004, 0.0016, pkg_d + 0.012),
            );
        }
        // Haltebügel (Lever) seitlich.
        p.mat(metal).cuboid(
            a + Vec3::new(pkg_w * 0.5 + 0.009, 0.0062, pkg_d * 0.2),
            Vec3::new(0.0016, 0.0016, pkg_d * 0.7),
        );
        // Kontaktfeld (leer sichtbar, von CPU bedeckt).
        p.mat(gold)
            .cuboid(a + Vec3::Y * 0.0042, Vec3::new(pkg_w * 0.92, 0.0004, pkg_d * 0.9));

        }
        // DIMM-Slots: abwechselnd schwarz/blau (Kanal A/B), je mit Verriegelungen an den Enden.
        for (i, dx) in DIMM_OFFSETS.into_iter().enumerate() {
            if n * 4 + i >= spec.dimm_slots {
                continue;
            }
            let mat = if i % 2 == 0 { plastic } else { blue };
            p.mat(mat).cuboid(
                Vec3::new(x + dx, BOARD_TOP + 0.005, CPU_Z),
                Vec3::new(0.0062, 0.0090, DIMM_SIZE.z + 0.010),
            );
            for sz in [-1.0_f32, 1.0] {
                p.mat(white).cuboid(
                    Vec3::new(x + dx, BOARD_TOP + 0.007, CPU_Z + sz * (DIMM_SIZE.z * 0.5 + 0.007)),
                    Vec3::new(0.0050, 0.0120, 0.0045),
                );
            }
        }
        if has_cpu {
        // VRM: Spulen-/Drosselreihe, Kondensatoren und Kühlkörper an der Rückseite des Sockels.
        let vrm_z = CPU_Z - pkg_d * 0.5 - 0.034;
        p.mat(PartMat::wear((0.72, 0.73, 0.75), 1.0, 0.4)).cuboid(
            Vec3::new(x, BOARD_TOP + 0.009, vrm_z),
            Vec3::new(0.075, 0.018, 0.014),
        );
        {
            let det = p.detail(chip);
            for k in 0..8 {
                det.cuboid(
                    Vec3::new(x - 0.035 + k as f32 * 0.010, BOARD_TOP + 0.0045, vrm_z - 0.014),
                    Vec3::new(0.0085, 0.009, 0.0085),
                );
                det.cuboid(
                    Vec3::new(x - 0.035 + k as f32 * 0.010, BOARD_TOP + 0.0045, vrm_z + 0.0145),
                    Vec3::new(0.0085, 0.009, 0.0085),
                );
            }
        }
        {
            // Elektrolytkondensatoren (Zylinder) neben dem Sockel.
            let caps = p.detail(PartMat::Lib(LibMat::PlasticBlue));
            for k in 0..6 {
                caps.cylinder(
                    Affine3A::from_translation(Vec3::new(
                        x + if n == 0 { -1.0 } else { 1.0 } * 0.060,
                        BOARD_TOP + 0.007,
                        CPU_Z - 0.030 + k as f32 * 0.011,
                    )),
                    0.0045,
                    0.014,
                    10,
                );
            }
        }
        // 8-Pin-CPU-Stromanschluss (weiß).
        p.mat(white).cuboid(
            Vec3::new(x + if n == 0 { -0.06 } else { 0.06 }, BOARD_TOP + 0.007, vrm_z - 0.026),
            Vec3::new(0.0210, 0.0140, 0.0100),
        );
        }
    }
    // Chipsatz (PCH) mit Rippenkühler, Drosseln und Batterie.
    let alu = PartMat::wear((0.70, 0.71, 0.73), 1.0, 0.4);
    p.mat(alu).cuboid(
        Vec3::new(0.0, BOARD_TOP + 0.003, BOARD_Z + 0.03),
        Vec3::new(0.038, 0.006, 0.038),
    );
    {
        let fins = p.detail(alu);
        for k in 0..9 {
            fins.cuboid(
                Vec3::new(-0.016 + k as f32 * 0.004, BOARD_TOP + 0.011, BOARD_Z + 0.03),
                Vec3::new(0.0012, 0.010, 0.038),
            );
        }
    }
    p.mat(metal)
        .cylinder(Affine3A::from_translation(Vec3::new(0.0, BOARD_TOP + 0.0025, BOARD_Z - 0.09)), 0.0100, 0.0050, 18);
    // PCIe-x16-Slot (für die GPU-Riser) mit goldenen Kontakten.
    p.mat(plastic).cuboid(
        Vec3::new(0.0, BOARD_TOP + 0.0055, 0.045),
        Vec3::new(0.0085, 0.011, 0.0885),
    );
    p.mat(gold).cuboid(
        Vec3::new(0.0, BOARD_TOP + 0.0112, 0.045),
        Vec3::new(0.0014, 0.0004, 0.0820),
    );
    // SATA-/U.2-Anschlüsse und 24-Pin-Stromanschluss.
    for i in 0..4 {
        p.mat(plastic).cuboid(
            Vec3::new(-0.065 + i as f32 * 0.0115, BOARD_TOP + 0.0045, BOARD_Z + 0.085),
            Vec3::new(0.0075, 0.009, 0.019),
        );
    }
    p.mat(white).cuboid(
        Vec3::new(0.0, BOARD_TOP + 0.0095, BOARD_Z + 0.115),
        Vec3::new(0.0560, 0.0190, 0.0100),
    );
    // Rück-I/O: VGA, 2× USB, IPMI, 2–4× LAN (RJ45 mit Metallgehäuse).
    let io_z = BOARD_Z - BOARD_LEN * 0.5 + 0.012;
    let io_x = -0.15;
    p.mat(blue).cuboid(Vec3::new(io_x, BOARD_TOP + 0.0075, io_z), Vec3::new(0.0310, 0.0150, 0.0160));
    for i in 0..2 {
        p.mat(metal).cuboid(
            Vec3::new(io_x + 0.027 + i as f32 * 0.0135, BOARD_TOP + 0.0075, io_z),
            Vec3::new(0.0125, 0.0150, 0.0165),
        );
    }
    for i in 0..4 {
        p.mat(metal).cuboid(
            Vec3::new(io_x + 0.060 + i as f32 * 0.0165, BOARD_TOP + 0.0080, io_z),
            Vec3::new(0.0155, 0.0160, 0.0210),
        );
        p.mat(PartMat::Lib(LibMat::HoleDark)).cuboid(
            Vec3::new(io_x + 0.060 + i as f32 * 0.0165, BOARD_TOP + 0.0060, io_z + 0.0105),
            Vec3::new(0.0120, 0.0090, 0.0006),
        );
    }
    add_board_details(&mut p, spec);
    p.finish(meshes, Vec::new(), CHASSIS_SIZE)
}

/// CPU mit Heatspreader (IHS, Package-Maße je Sockel) und passivem 2U-Kühlkörper: Kupferboden,
/// Heatpipes und Aluminium-Lamellen in Luftstromrichtung Z.
pub fn build_cpu_meshes(spec: &CpuSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let (pkg_w, pkg_d, hs_w, hs_d, n_fins, hs_h) = socket_dims(spec.socket);
    let mut p = PartsBuilder::default();
    // Substrat + IHS (Intel: vernickelt, AMD: gleichfalls Metall-Heatspreader).
    p.mat(PartMat::Lib(LibMat::Pcb))
        .cuboid(Vec3::new(0.0, 0.0008, 0.0), Vec3::new(pkg_w, 0.0016, pkg_d));
    p.mat(PartMat::Lib(LibMat::BareMetal)).cuboid(
        Vec3::new(0.0, 0.0030, 0.0),
        Vec3::new(pkg_w * 0.86, 0.0028, pkg_d * 0.86),
    );
    // Kupferboden + Aluminium-Lamellen.
    p.mat(PartMat::Lib(LibMat::Copper))
        .cuboid(Vec3::new(0.0, 0.0072, 0.0), Vec3::new(hs_w, 0.0056, hs_d));
    {
        let fins = p.detail(PartMat::wear((0.78, 0.79, 0.80), 1.0, 0.35));
        let fin_h = hs_h - 0.010;
        for i in 0..n_fins {
            let x = -hs_w * 0.5 + (i as f32 + 0.5) * hs_w / n_fins as f32;
            // Schlitz in der Mitte (hier greift der Schraubendreher / Luftleitkanal).
            if x.abs() < hs_w * 0.035 {
                continue;
            }
            fins.cuboid(
                Vec3::new(x, 0.010 + fin_h * 0.5, 0.0),
                Vec3::new(0.0006, fin_h, hs_d),
            );
        }
    }
    // Heatpipes (Kupfer, U-förmig) zwischen Boden und Lamellen.
    for k in [-1.0_f32, 1.0] {
        p.mat(PartMat::Lib(LibMat::Copper)).cylinder(
            Affine3A::from_rotation_translation(
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::new(k * hs_w * 0.22, 0.012, 0.0),
            ),
            0.0030,
            hs_d * 0.96,
            10,
        );
    }
    // Aluminium-Grundplatte mit vier Montage-Ohren, Federn und Rändelschrauben.
    let alu = PartMat::wear((0.70, 0.71, 0.73), 1.0, 0.40);
    p.mat(alu)
        .cuboid(Vec3::new(0.0, 0.0105, 0.0), Vec3::new(hs_w * 0.94, 0.0030, hs_d * 0.94));
    for (x, z) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let pos = Vec3::new(x * (hs_w * 0.5 + 0.004), 0.0105, z * (hs_d * 0.5 - 0.012));
        p.mat(alu).cuboid(pos, Vec3::new(0.016, 0.0030, 0.014));
        p.mat(PartMat::Lib(LibMat::Chip)).cylinder(
            Affine3A::from_translation(pos + Vec3::Y * 0.0030),
            0.0032,
            0.0036,
            10,
        );
        p.mat(PartMat::Lib(LibMat::BareMetal)).ring(
            Affine3A::from_translation(pos + Vec3::Y * 0.0054),
            0.0030,
            0.0046,
            0.0050,
            10,
        );
    }
    // Heatpipe-Bögen: senkrechte Schenkel steigen in die Lamellen.
    for k in [-1.0_f32, 1.0] {
        for e in [-1.0_f32, 1.0] {
            p.mat(PartMat::Lib(LibMat::Copper)).cylinder(
                Affine3A::from_translation(Vec3::new(k * hs_w * 0.22, 0.012 + (hs_h - 0.018) * 0.5, e * hs_d * 0.46)),
                0.0030,
                hs_h - 0.018,
                10,
            );
        }
    }
    // Haltebügel/Federschrauben.
    for (x, z) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        p.mat(PartMat::Lib(LibMat::PlasticBlack)).cylinder(
            Affine3A::from_translation(Vec3::new(x * (hs_w * 0.5 - 0.003), hs_h - 0.001, z * (hs_d * 0.5 - 0.005))),
            0.003,
            0.004,
            10,
        );
    }
    p.finish(meshes, Vec::new(), Vec3::new(hs_w, hs_h + 0.001, hs_d))
}

/// RAM-Riegel (RDIMM/LRDIMM) hochkant mit je 9 (DDR5: 10) DRAM-Chips pro Seite, Register-Chip,
/// bei DDR5 zusätzlich PMIC, Etikett, Goldkontakten und der für die DDR-Generation typischen
/// Kerbe. Große LRDIMM/3DS-Module haben gestapelte (dickere) Chips.
pub fn build_dimm_meshes(spec: &RamSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let mut p = PartsBuilder::default();
    let (w, h, d) = (DIMM_SIZE.x, DIMM_SIZE.y, DIMM_SIZE.z);
    p.mat(PartMat::Lib(LibMat::Pcb))
        .cuboid(Vec3::new(0.0, h * 0.5, 0.0), DIMM_SIZE);
    // Goldkontakte mit Kerbe.
    let notch = match spec.ram_type {
        RamType::Ddr3 => 0.53,
        RamType::Ddr4 => 0.575,
        RamType::Ddr5 => 0.42,
    };
    let nz = -d * 0.5 + d * notch;
    for (a, b) in [(-d * 0.5 + 0.002, nz - 0.0015), (nz + 0.0015, d * 0.5 - 0.002)] {
        p.mat(PartMat::Lib(LibMat::Gold)).cuboid(
            Vec3::new(0.0, 0.0015, (a + b) * 0.5),
            Vec3::new(w + 0.0002, 0.003, b - a),
        );
    }
    p.mat(PartMat::Lib(LibMat::HoleDark))
        .cuboid(Vec3::new(0.0, 0.0012, nz), Vec3::new(w + 0.0004, 0.0024, 0.0030));

    let stacked = spec.size_gb >= 128;
    let chip_t = if stacked { 0.0026 } else { 0.0012 };
    let chips = if spec.ram_type == RamType::Ddr5 { 10 } else { 9 };
    let chip_len = 0.0112;
    let reg_z = 0.0; // Register/RCD in der Mitte
    for sx in [-1.0_f32, 1.0] {
        let face = sx * (w * 0.5 + chip_t * 0.5);
        for i in 0..chips {
            // Chips links und rechts vom Register-Chip, mit Lücke in der Mitte.
            let slot = i as f32 / (chips - 1) as f32;
            let mut z = -d * 0.5 + 0.012 + slot * (d - 0.024);
            if (z - reg_z).abs() < 0.008 {
                z += if z < reg_z { -0.006 } else { 0.006 };
            }
            p.mat(PartMat::Lib(LibMat::Chip)).cuboid(
                Vec3::new(face, h * 0.55, z),
                Vec3::new(chip_t, 0.0105, chip_len),
            );
        }
        // Register/RCD.
        p.mat(PartMat::Lib(LibMat::Chip)).cuboid(
            Vec3::new(face, h * 0.60, reg_z),
            Vec3::new(chip_t, 0.0080, 0.0080),
        );
    }
    if spec.ram_type == RamType::Ddr5 {
        // PMIC + Spulen am linken Ende, SPD-Hub.
        p.mat(PartMat::Lib(LibMat::Chip)).cuboid(
            Vec3::new(w * 0.5 + 0.0007, h * 0.45, -d * 0.5 + 0.024),
            Vec3::new(0.0014, 0.0090, 0.0070),
        );
        p.mat(PartMat::Lib(LibMat::PlasticBlack)).cuboid(
            Vec3::new(w * 0.5 + 0.0012, h * 0.2, -d * 0.5 + 0.014),
            Vec3::new(0.0024, 0.0040, 0.0050),
        );
    }
    // Kontaktfinger: dunkle Schlitze auf den Goldstreifen, SMD-Kondensatoren am Platinenrand.
    {
        let slits = p.detail(PartMat::Lib(LibMat::HoleDark));
        let mut z = -d * 0.5 + 0.004;
        while z < d * 0.5 - 0.003 {
            if (z - nz).abs() > 0.003 {
                for sx in [-1.0_f32, 1.0] {
                    slits.cuboid(
                        Vec3::new(sx * (w * 0.5 + 0.0001), 0.0016, z),
                        Vec3::new(0.0001, 0.0028, 0.0003),
                    );
                }
            }
            z += 0.0014;
        }
        let smd = p.detail(PartMat::Lib(LibMat::Chip));
        for sx in [-1.0_f32, 1.0] {
            for k in 0..14 {
                let z = -d * 0.5 + 0.010 + k as f32 * (d - 0.020) / 13.0;
                smd.cuboid(
                    Vec3::new(sx * (w * 0.5 + 0.0003), h * 0.93, z),
                    Vec3::new(0.0006, 0.0014, 0.0020),
                );
            }
        }
        // Haltekerben an den Platinenenden.
        for sz in [-1.0_f32, 1.0] {
            p.detail(PartMat::Lib(LibMat::HoleDark)).cuboid(
                Vec3::new(0.0, h * 0.5, sz * (d * 0.5 - 0.0005)),
                Vec3::new(w + 0.0004, 0.0035, 0.0011),
            );
        }
    }
    // Etikett auf der Außenseite (weiß) mit Farbbalken und Textzeilen.
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
        Vec3::new(-(w * 0.5 + chip_t + 0.0002), h * 0.80, -d * 0.2),
        Vec3::new(0.0004, 0.0055, 0.045),
    );
    let stripe = match spec.ram_type {
        RamType::Ddr3 => LibMat::PlasticBlue,
        RamType::Ddr4 => LibMat::LedGreen,
        RamType::Ddr5 => LibMat::LedAmber,
    };
    p.mat(PartMat::Lib(stripe)).cuboid(
        Vec3::new(-(w * 0.5 + chip_t + 0.0005), h * 0.80 + 0.0030, -d * 0.2),
        Vec3::new(0.0003, 0.0010, 0.045),
    );
    for k in 0..3 {
        p.detail(PartMat::Lib(LibMat::HoleDark)).cuboid(
            Vec3::new(-(w * 0.5 + chip_t + 0.0005), h * 0.80 - 0.0008 - k as f32 * 0.0010, -d * 0.2 + 0.002 * (k as f32 - 1.0)),
            Vec3::new(0.0002, 0.0004, 0.030 - k as f32 * 0.004),
        );
    }
    p.finish(meshes, Vec::new(), DIMM_SIZE + Vec3::new(0.004, 0.0, 0.0))
}

/// Laufwerk im Hot-Swap-Rahmen (Front mit Griff und Aktivitäts-LED zeigt nach +Z): 3,5″-HDD mit
/// Metalldeckel und Schrauben, SATA-SSD (2,5″, 7 mm) und U.2-NVMe (2,5″, 15 mm).
pub fn build_drive_meshes(spec: &StorageSpec, meshes: &mut Assets<Mesh>) -> ItemMeshes {
    let mut p = PartsBuilder::default();
    let (w, h, d) = (DRIVE_SIZE.x, DRIVE_SIZE.y, DRIVE_SIZE.z);
    let plastic = PartMat::Lib(LibMat::PlasticBlack);
    let metal = PartMat::Lib(LibMat::BareMetal);
    let hdd = spec.kind == DriveKind::Hdd;

    // Rahmen (Seitenschienen + Front mit Lüftungsschlitzen).
    for sx in [-1.0, 1.0] {
        p.mat(plastic).cuboid(
            Vec3::new(sx * (w * 0.5 - 0.002), h * 0.5, 0.0),
            Vec3::new(0.004, h, d),
        );
    }
    p.mat(plastic)
        .cuboid(Vec3::new(0.0, h * 0.5, d * 0.5 - 0.004), Vec3::new(w, h, 0.008));
    for i in 0..14 {
        p.mat(PartMat::Lib(LibMat::HoleDark)).cuboid(
            Vec3::new(-w * 0.44 + i as f32 * (w * 0.62 / 13.0), h * 0.78, d * 0.5 + 0.0004),
            Vec3::new(0.0035, h * 0.20, 0.0010),
        );
    }
    // Auswurfhebel (Metall) mit Griff.
    p.mat(metal).cuboid(
        Vec3::new(-w * 0.1, h * 0.38, d * 0.5 + 0.003),
        Vec3::new(w * 0.6, h * 0.32, 0.004),
    );
    p.mat(PartMat::Lib(LibMat::PlasticBlue)).cuboid(
        Vec3::new(-w * 0.38, h * 0.38, d * 0.5 + 0.0062),
        Vec3::new(0.012, h * 0.2, 0.0035),
    );
    p.mat(PartMat::Lib(LibMat::LedGreen)).cuboid(
        Vec3::new(w * 0.38, h * 0.62, d * 0.5 + 0.0006),
        Vec3::new(0.004, 0.003, 0.0012),
    );

    // Laufwerkskörper je nach Typ.
    let (body_size, body_color) = match spec.kind {
        DriveKind::Hdd => (Vec3::new(0.0915, 0.024, 0.135), (0.74, 0.75, 0.77)),
        DriveKind::SataSsd => (Vec3::new(0.0698, 0.007, 0.1), (0.07, 0.07, 0.08)),
        DriveKind::NvmeU2 => (Vec3::new(0.0698, 0.015, 0.1), (0.58, 0.60, 0.64)),
    };
    let body_z = d * 0.5 - 0.008 - body_size.z * 0.5;
    p.mat(PartMat::wear(body_color, 0.8, 0.4)).cuboid(
        Vec3::new(0.0, 0.001 + body_size.y * 0.5, body_z),
        body_size,
    );
    // Rahmenschrauben, zweite LED (Fehler) und Beschriftung der Etiketten.
    for sx in [-1.0_f32, 1.0] {
        for dz in [-0.040_f32, 0.020] {
            p.detail(PartMat::Lib(LibMat::Chip)).cylinder(
                Affine3A::from_rotation_translation(
                    Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                    Vec3::new(sx * (w * 0.5 + 0.0004), h * 0.5, dz),
                ),
                0.0025,
                0.0008,
                8,
            );
        }
    }
    p.mat(PartMat::Lib(LibMat::LedAmber)).cuboid(
        Vec3::new(w * 0.38, h * 0.38, d * 0.5 + 0.0006),
        Vec3::new(0.004, 0.003, 0.0012),
    );
    for k in 0..4 {
        p.detail(PartMat::Lib(LibMat::HoleDark)).cuboid(
            Vec3::new(0.0, 0.0017 + match spec.kind {
                DriveKind::Hdd => 0.024,
                DriveKind::SataSsd => 0.007,
                DriveKind::NvmeU2 => 0.015,
            }, d * 0.5 - 0.008 - 0.100 + k as f32 * 0.012),
            Vec3::new(0.050 - k as f32 * 0.006, 0.0004, 0.0016),
        );
    }
    // Etikett und (HDD) Schrauben im Deckel.
    p.mat(PartMat::Lib(LibMat::LabelWhite)).cuboid(
        Vec3::new(0.0, 0.0012 + body_size.y, body_z),
        Vec3::new(body_size.x * 0.72, 0.0004, body_size.z * 0.5),
    );
    if hdd {
        for (sx, sz) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            p.mat(PartMat::Lib(LibMat::Chip)).cylinder(
                Affine3A::from_translation(Vec3::new(
                    sx * body_size.x * 0.42,
                    0.0013 + body_size.y,
                    body_z + sz * body_size.z * 0.44,
                )),
                0.0028,
                0.0008,
                8,
            );
        }
        p.mat(PartMat::Lib(LibMat::Pcb)).cuboid(
            Vec3::new(0.0, 0.0006, body_z),
            Vec3::new(body_size.x * 0.8, 0.0012, body_size.z * 0.6),
        );
        // SATA-Stecker an der Rückseite.
        p.mat(plastic).cuboid(
            Vec3::new(body_size.x * 0.25, 0.006, body_z - body_size.z * 0.5 - 0.004),
            Vec3::new(0.030, 0.007, 0.008),
        );
    } else if spec.kind == DriveKind::NvmeU2 {
        // Kühlrippen-Profil auf dem Gehäuse und SFF-8639-Stecker.
        for i in 0..8 {
            p.mat(metal).cuboid(
                Vec3::new(0.0, 0.0012 + body_size.y + 0.0004, body_z - body_size.z * 0.3 + i as f32 * 0.0095),
                Vec3::new(body_size.x * 0.8, 0.0008, 0.0016),
            );
        }
        p.mat(plastic).cuboid(
            Vec3::new(0.0, 0.006, body_z - body_size.z * 0.5 - 0.004),
            Vec3::new(0.0450, 0.008, 0.008),
        );
    } else {
        p.mat(plastic).cuboid(
            Vec3::new(body_size.x * 0.25, 0.0045, body_z - body_size.z * 0.5 - 0.004),
            Vec3::new(0.030, 0.0045, 0.008),
        );
    }
    p.finish(meshes, Vec::new(), DRIVE_SIZE + Vec3::new(0.0, 0.0, 0.004))
}
