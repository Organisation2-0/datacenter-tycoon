//! Die Produktdatenbank. Alle Einträge sind reale, tatsächlich erhältliche (bzw. erhältlich
//! gewesene) Produkte mit gerundeten Herstellerangaben:
//!
//! * KI-Leistung (`tflops`): GeForce-RTX/AMD-Karten mit Tensor-/Matrix-Kernen als FP16 dicht
//!   (GeForce mit FP32-Akkumulation), Datacenter-Karten FP16-Tensor dicht ohne Sparsity,
//!   ältere Karten ohne Tensor-Kerne als FP32.
//! * Maße, Stromanschlüsse und Kühlerbauart entsprechen den Referenzdesigns bzw. Founders Editions.
//! * Preise sind fiktive Spielpreise.
//!
//! Vereinfachung: Alle 3U-Gehäuse haben im Spiel vier Laufwerksschächte (reale Gehäuse haben
//! teils mehr); die Netzteil-/GPU-Plätze entsprechen dem jeweiligen Modell.

use super::*;

macro_rules! model {
    ($id:literal, $maker:ident, $name:literal, $price:expr, $tier:expr, $spec:expr) => {
        Model {
            id: $id,
            maker: Maker::$maker,
            name: $name,
            price: $price,
            tier: $tier,
            spec: $spec,
        }
    };
}

/// GPU mit Full-Height-Blende.
#[allow(clippy::too_many_arguments)]
const fn gpu(
    tflops: f32,
    tdp_w: f32,
    vram_gb: u32,
    cooler: Cooler,
    fans: u8,
    length: f32,
    thickness: f32,
    colors: (Rgb, Rgb),
    power: GpuPower,
    outputs: u8,
) -> Spec {
    Spec::Gpu(GpuSpec {
        tflops,
        tdp_w,
        vram_gb,
        cooler,
        fans,
        length,
        height: 0.112,
        thickness,
        shroud_color: colors.0,
        accent_color: colors.1,
        power,
        outputs,
    })
}

/// Passive Datacenter-Karte (geschlossene Haube, Anschluss am Kartenende).
#[allow(clippy::too_many_arguments)]
const fn gpu_passive(
    tflops: f32,
    tdp_w: f32,
    vram_gb: u32,
    length: f32,
    thickness: f32,
    colors: (Rgb, Rgb),
    power: GpuPower,
    outputs: u8,
) -> Spec {
    gpu(tflops, tdp_w, vram_gb, Cooler::Passive, 0, length, thickness, colors, power, outputs)
}

/// Passive Low-Profile-Karte (halbe Höhe, Single-Slot).
const fn gpu_low_profile(tflops: f32, tdp_w: f32, vram_gb: u32, colors: (Rgb, Rgb)) -> Spec {
    Spec::Gpu(GpuSpec {
        tflops,
        tdp_w,
        vram_gb,
        cooler: Cooler::Passive,
        fans: 0,
        length: 0.168,
        height: 0.069,
        thickness: 0.0185,
        shroud_color: colors.0,
        accent_color: colors.1,
        power: GpuPower::Slot,
        outputs: 0,
    })
}

const fn cpu(socket: CpuSocket, cores: u32, threads: u32, base_ghz: f32, tdp_w: f32) -> Spec {
    Spec::Cpu(CpuSpec {
        socket,
        cores,
        threads,
        base_ghz,
        tdp_w,
    })
}

const fn ram(ram_type: RamType, size_gb: u32, mts: u32) -> Spec {
    Spec::Ram(RamSpec {
        ram_type,
        size_gb,
        mts,
    })
}

const fn chassis(psu_slots: usize, gpu_slots: usize, color: Rgb) -> Spec {
    Spec::Chassis(ChassisSpec {
        psu_slots,
        gpu_slots,
        color,
    })
}

/// Mainboard: Sockel, Speichertyp, Grundverbrauch, Platinenfarbe und die Anzahl von CPU-Sockeln,
/// RAM-Slots, Laufwerksanschlüssen und PCIe-x16-Slots.
#[allow(clippy::too_many_arguments)]
const fn server(
    socket: CpuSocket,
    ram_type: RamType,
    base_w: f32,
    pcb_color: Rgb,
    (cpu_slots, dimm_slots, drive_slots, gpu_slots): (usize, usize, usize, usize),
) -> Spec {
    Spec::Server(ServerSpec {
        socket,
        ram_type,
        base_w,
        pcb_color,
        cpu_slots,
        dimm_slots,
        drive_slots,
        gpu_slots,
    })
}

const fn drive(kind: DriveKind, capacity_tb: f32, power_w: f32) -> Spec {
    Spec::Storage(StorageSpec {
        kind,
        capacity_tb,
        power_w,
    })
}

const fn psu(capacity_w: f32, efficiency: f32, server_style: bool, modular: bool) -> Spec {
    Spec::Psu(PsuSpec {
        capacity_w,
        efficiency,
        server_style,
        modular,
    })
}

const fn net(
    ports: u32,
    port_gbit: f32,
    power_w: f32,
    infiniband: bool,
    port_kind: PortKind,
    color: Rgb,
) -> Spec {
    Spec::Network(NetworkSpec {
        ports,
        port_gbit,
        power_w,
        infiniband,
        port_kind,
        color,
    })
}

const fn ups(capacity_va: f32, capacity_w: f32, online: bool) -> Spec {
    Spec::Ups(UpsSpec {
        capacity_va,
        capacity_w,
        online,
    })
}

const fn fan_tray(airflow_bonus: f32, power_w: f32, frame_color: Rgb) -> Spec {
    Spec::Cooling(CoolingSpec {
        fans: 3,
        airflow_bonus,
        power_w,
        frame_color,
    })
}

const BLACK: Rgb = (0.06, 0.06, 0.07);
const GREEN_PCB: Rgb = (0.05, 0.22, 0.10);
const BLUE_PCB: Rgb = (0.05, 0.12, 0.28);
const NV_GREEN: Rgb = (0.46, 0.73, 0.0);
const AMD_RED: Rgb = (0.85, 0.12, 0.10);
const GUNMETAL: Rgb = (0.17, 0.18, 0.19);
const SILVER: Rgb = (0.60, 0.61, 0.63);
const GOLD: Rgb = (0.70, 0.58, 0.30);

pub const CATALOG: &[Model] = &[
    // --- Racks -----------------------------------------------------------------------------
    model!("rack_rusty", Generic, "Gebrauchtes 19-Zoll-Gestell (18 HE, offener Rahmen)", 60.0, 0,
        Spec::Rack(RackSpec { style: RackStyle::RustyOpenFrame, bays: 6, depth: 0.80 })),
    model!("rack_rittal_24", Rittal, "TS IT Serverschrank (24 HE)", 650.0, 1,
        Spec::Rack(RackSpec { style: RackStyle::Office, bays: 8, depth: 0.80 })),
    model!("rack_apc_sv42", Apc, "NetShelter SV 42U (AR2400)", 1_700.0, 2,
        Spec::Rack(RackSpec { style: RackStyle::Datacenter, bays: 14, depth: 1.06 })),
    model!("rack_apc_sx42", Apc, "NetShelter SX 42U (AR3100)", 2_400.0, 2,
        Spec::Rack(RackSpec { style: RackStyle::Datacenter, bays: 14, depth: 1.07 })),
    model!("rack_rittal_42", Rittal, "TS IT Serverschrank (42 HE)", 1_900.0, 3,
        Spec::Rack(RackSpec { style: RackStyle::Office, bays: 14, depth: 1.00 })),
    // --- Rackserver-Gehäuse ----------------------------------------------------------------
    model!("chassis_generic_3u", Generic, "Gebrauchtes 3U-Servergehäuse", 45.0, 0,
        chassis(1, 1, (0.30, 0.31, 0.32))),
    model!("chassis_sm_836", Supermicro, "SC836BE1C-R1K03B (3U, 2 Netzteile)", 380.0, 1,
        chassis(2, 2, (0.55, 0.56, 0.58))),
    model!("chassis_sm_836_gpu", Supermicro, "SC836BA-R920B (3U, 2 Netzteile, schwarz)", 1_100.0, 3,
        chassis(2, 3, (0.07, 0.07, 0.08))),
    // --- Mainboards ------------------------------------------------------------------------
    // Ausstattung: (CPU-Sockel, RAM-Slots, Laufwerke, PCIe-x16 für GPUs).
    model!("mb_generic_1s", Generic, "Gebrauchtes Single-Sockel-Board (1× LGA 2011)", 25.0, 0,
        server(CpuSocket::Lga2011, RamType::Ddr3, 30.0, GREEN_PCB, (1, 4, 2, 1))),
    model!("mb_x9srl", Supermicro, "X9SRL-F (1× LGA 2011)", 45.0, 0,
        server(CpuSocket::Lga2011, RamType::Ddr3, 35.0, GREEN_PCB, (1, 8, 4, 2))),
    model!("mb_x9dri", Supermicro, "X9DRi-LN4F+ (2× LGA 2011)", 70.0, 0,
        server(CpuSocket::Lga2011, RamType::Ddr3, 45.0, GREEN_PCB, (2, 8, 4, 2))),
    model!("mb_x10srl", Supermicro, "X10SRL-F (1× LGA 2011-3)", 150.0, 1,
        server(CpuSocket::Lga2011v3, RamType::Ddr4, 32.0, GREEN_PCB, (1, 8, 3, 2))),
    model!("mb_x10dri", Supermicro, "X10DRi (2× LGA 2011-3)", 240.0, 1,
        server(CpuSocket::Lga2011v3, RamType::Ddr4, 40.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_x11spl", Supermicro, "X11SPL-F (1× LGA 3647)", 230.0, 1,
        server(CpuSocket::Lga3647, RamType::Ddr4, 38.0, GREEN_PCB, (1, 6, 4, 2))),
    model!("mb_x11dpi", Supermicro, "X11DPi-NT (2× LGA 3647)", 420.0, 1,
        server(CpuSocket::Lga3647, RamType::Ddr4, 50.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_x12spl", Supermicro, "X12SPL-F (1× LGA 4189)", 520.0, 2,
        server(CpuSocket::Lga4189, RamType::Ddr4, 42.0, GREEN_PCB, (1, 8, 4, 2))),
    model!("mb_x12dpi", Supermicro, "X12DPi-NT6 (2× LGA 4189)", 950.0, 2,
        server(CpuSocket::Lga4189, RamType::Ddr4, 55.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_h11ssl", Supermicro, "H11SSL-i (1× SP3)", 280.0, 2,
        server(CpuSocket::Sp3, RamType::Ddr4, 36.0, GREEN_PCB, (1, 8, 4, 2))),
    model!("mb_h11dsi", Supermicro, "H11DSi (2× SP3)", 520.0, 2,
        server(CpuSocket::Sp3, RamType::Ddr4, 45.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_h12ssl", Supermicro, "H12SSL-i (1× SP3)", 460.0, 2,
        server(CpuSocket::Sp3, RamType::Ddr4, 40.0, GREEN_PCB, (1, 8, 4, 3))),
    model!("mb_h12dsi", Supermicro, "H12DSi-N6 (2× SP3)", 900.0, 2,
        server(CpuSocket::Sp3, RamType::Ddr4, 55.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_x13dei", Supermicro, "X13DEI-T (2× LGA 4677)", 1_600.0, 3,
        server(CpuSocket::Lga4677, RamType::Ddr5, 70.0, GREEN_PCB, (2, 8, 4, 3))),
    model!("mb_mz93", Gigabyte, "MZ93-FS0 (2× SP5)", 1_800.0, 3,
        server(CpuSocket::Sp5, RamType::Ddr5, 65.0, BLUE_PCB, (2, 8, 4, 3))),
    model!("mb_h13ssl", Supermicro, "H13SSL-N (1× SP5)", 1_100.0, 3,
        server(CpuSocket::Sp5, RamType::Ddr5, 55.0, GREEN_PCB, (1, 8, 4, 3))),
    model!("mb_h13dsi", Supermicro, "H13DSi-NT6 (2× SP5)", 2_000.0, 4,
        server(CpuSocket::Sp5, RamType::Ddr5, 70.0, GREEN_PCB, (2, 8, 4, 3))),
    // --- Prozessoren -----------------------------------------------------------------------
    model!("cpu_e5_2620", Intel, "Xeon E5-2620", 8.0, 0,
        cpu(CpuSocket::Lga2011, 6, 12, 2.0, 95.0)),
    model!("cpu_e5_2670", Intel, "Xeon E5-2670", 12.0, 0,
        cpu(CpuSocket::Lga2011, 8, 16, 2.6, 115.0)),
    model!("cpu_e5_2680", Intel, "Xeon E5-2680", 16.0, 0,
        cpu(CpuSocket::Lga2011, 8, 16, 2.7, 130.0)),
    model!("cpu_e5_2697v2", Intel, "Xeon E5-2697 v2", 35.0, 1,
        cpu(CpuSocket::Lga2011, 12, 24, 2.7, 130.0)),
    model!("cpu_e5_2620v4", Intel, "Xeon E5-2620 v4", 18.0, 1,
        cpu(CpuSocket::Lga2011v3, 8, 16, 2.1, 85.0)),
    model!("cpu_e5_2680v4", Intel, "Xeon E5-2680 v4", 50.0, 1,
        cpu(CpuSocket::Lga2011v3, 14, 28, 2.4, 120.0)),
    model!("cpu_e5_2690v4", Intel, "Xeon E5-2690 v4", 45.0, 1,
        cpu(CpuSocket::Lga2011v3, 14, 28, 2.6, 135.0)),
    model!("cpu_e5_2699v4", Intel, "Xeon E5-2699 v4", 120.0, 2,
        cpu(CpuSocket::Lga2011v3, 22, 44, 2.2, 145.0)),
    model!("cpu_gold_6130", Intel, "Xeon Gold 6130", 60.0, 1,
        cpu(CpuSocket::Lga3647, 16, 32, 2.1, 125.0)),
    model!("cpu_gold_6248", Intel, "Xeon Gold 6248", 140.0, 2,
        cpu(CpuSocket::Lga3647, 20, 40, 2.5, 150.0)),
    model!("cpu_plat_8280", Intel, "Xeon Platinum 8280", 600.0, 2,
        cpu(CpuSocket::Lga3647, 28, 56, 2.7, 205.0)),
    model!("cpu_gold_5318y", Intel, "Xeon Gold 5318Y", 550.0, 2,
        cpu(CpuSocket::Lga4189, 24, 48, 2.1, 165.0)),
    model!("cpu_gold_6338", Intel, "Xeon Gold 6338", 1_400.0, 2,
        cpu(CpuSocket::Lga4189, 32, 64, 2.0, 205.0)),
    model!("cpu_plat_8380", Intel, "Xeon Platinum 8380", 4_500.0, 3,
        cpu(CpuSocket::Lga4189, 40, 80, 2.3, 270.0)),
    model!("cpu_gold_6448y", Intel, "Xeon Gold 6448Y", 3_000.0, 3,
        cpu(CpuSocket::Lga4677, 32, 64, 2.1, 225.0)),
    model!("cpu_plat_8480", Intel, "Xeon Platinum 8480+", 10_000.0, 4,
        cpu(CpuSocket::Lga4677, 56, 112, 2.0, 350.0)),
    model!("cpu_epyc_7302", Amd, "EPYC 7302", 350.0, 2,
        cpu(CpuSocket::Sp3, 16, 32, 3.0, 155.0)),
    model!("cpu_epyc_7402", Amd, "EPYC 7402", 650.0, 2,
        cpu(CpuSocket::Sp3, 24, 48, 2.8, 180.0)),
    model!("cpu_epyc_7542", Amd, "EPYC 7542", 1_200.0, 2,
        cpu(CpuSocket::Sp3, 32, 64, 2.9, 225.0)),
    model!("cpu_epyc_7713", Amd, "EPYC 7713", 3_200.0, 3,
        cpu(CpuSocket::Sp3, 64, 128, 2.0, 225.0)),
    model!("cpu_epyc_7763", Amd, "EPYC 7763", 3_900.0, 3,
        cpu(CpuSocket::Sp3, 64, 128, 2.45, 280.0)),
    model!("cpu_epyc_9354", Amd, "EPYC 9354", 3_500.0, 3,
        cpu(CpuSocket::Sp5, 32, 64, 3.25, 280.0)),
    model!("cpu_epyc_9454", Amd, "EPYC 9454", 5_500.0, 3,
        cpu(CpuSocket::Sp5, 48, 96, 2.75, 290.0)),
    model!("cpu_epyc_9654", Amd, "EPYC 9654", 9_500.0, 4,
        cpu(CpuSocket::Sp5, 96, 192, 2.4, 360.0)),
    model!("cpu_epyc_9754", Amd, "EPYC 9754", 11_000.0, 4,
        cpu(CpuSocket::Sp5, 128, 256, 2.25, 360.0)),
    // --- Arbeitsspeicher (ECC-Registered) --------------------------------------------------
    model!("ram_ddr3_4", Samsung, "4 GB DDR3-1333 ECC RDIMM", 3.0, 0, ram(RamType::Ddr3, 4, 1333)),
    model!("ram_ddr3_8", Samsung, "8 GB DDR3-1600 ECC RDIMM", 6.0, 0, ram(RamType::Ddr3, 8, 1600)),
    model!("ram_ddr3_16", Samsung, "16 GB DDR3-1866 ECC RDIMM", 12.0, 0, ram(RamType::Ddr3, 16, 1866)),
    model!("ram_ddr4_8", Samsung, "8 GB DDR4-2133 ECC RDIMM", 10.0, 1, ram(RamType::Ddr4, 8, 2133)),
    model!("ram_ddr4_16", Samsung, "16 GB DDR4-2400 ECC RDIMM", 25.0, 1, ram(RamType::Ddr4, 16, 2400)),
    model!("ram_ddr4_32", SkHynix, "32 GB DDR4-2933 ECC RDIMM", 60.0, 2, ram(RamType::Ddr4, 32, 2933)),
    model!("ram_ddr4_64", Micron, "64 GB DDR4-3200 ECC RDIMM", 150.0, 2, ram(RamType::Ddr4, 64, 3200)),
    model!("ram_ddr4_128", Samsung, "128 GB DDR4-2933 ECC LRDIMM", 350.0, 3, ram(RamType::Ddr4, 128, 2933)),
    model!("ram_ddr5_32", SkHynix, "32 GB DDR5-4800 ECC RDIMM", 200.0, 3, ram(RamType::Ddr5, 32, 4800)),
    model!("ram_ddr5_64", Samsung, "64 GB DDR5-4800 ECC RDIMM", 300.0, 3, ram(RamType::Ddr5, 64, 4800)),
    model!("ram_ddr5_128", Micron, "128 GB DDR5-4800 ECC RDIMM", 700.0, 4, ram(RamType::Ddr5, 128, 4800)),
    model!("ram_ddr5_256", Samsung, "256 GB DDR5-4800 ECC 3DS-RDIMM", 2_200.0, 4, ram(RamType::Ddr5, 256, 4800)),
    // --- Laufwerke -------------------------------------------------------------------------
    model!("hdd_barracuda_1", Seagate, "BarraCuda 1 TB (HDD)", 20.0, 0, drive(DriveKind::Hdd, 1.0, 6.0)),
    model!("hdd_wdred_4", WesternDigital, "Red Plus 4 TB (HDD)", 75.0, 0, drive(DriveKind::Hdd, 4.0, 5.0)),
    model!("hdd_wdgold_12", WesternDigital, "Gold 12 TB (HDD)", 260.0, 1, drive(DriveKind::Hdd, 12.0, 7.0)),
    model!("hdd_ironwolf_16", Seagate, "IronWolf Pro 16 TB (HDD)", 330.0, 2, drive(DriveKind::Hdd, 16.0, 9.0)),
    model!("hdd_exos_18", Seagate, "Exos X18 18 TB (HDD)", 380.0, 2, drive(DriveKind::Hdd, 18.0, 9.0)),
    model!("ssd_870evo_1", Samsung, "870 EVO 1 TB (SATA-SSD)", 80.0, 1, drive(DriveKind::SataSsd, 1.0, 3.0)),
    model!("ssd_pm883_3", Samsung, "PM883 3,84 TB (SATA-SSD)", 450.0, 2, drive(DriveKind::SataSsd, 3.84, 3.0)),
    model!("nvme_p4510_4", Intel, "DC P4510 4 TB (U.2 NVMe)", 600.0, 2, drive(DriveKind::NvmeU2, 4.0, 16.0)),
    model!("nvme_pm9a3_4", Samsung, "PM9A3 3,84 TB (U.2 NVMe)", 400.0, 2, drive(DriveKind::NvmeU2, 3.84, 12.0)),
    model!("nvme_cd6_8", Kioxia, "CD6-R 7,68 TB (U.2 NVMe)", 900.0, 3, drive(DriveKind::NvmeU2, 7.68, 18.0)),
    model!("nvme_optane_p5800x", Intel, "Optane SSD DC P5800X 1,6 TB (U.2 NVMe)", 2_500.0, 3, drive(DriveKind::NvmeU2, 1.6, 17.0)),
    model!("nvme_9400_15", Micron, "9400 PRO 15,36 TB (U.2 NVMe)", 1_800.0, 3, drive(DriveKind::NvmeU2, 15.36, 21.0)),
    // --- Grafikkarten / Beschleuniger ------------------------------------------------------
    // Ältere GeForce / Radeon (FP32).
    model!("gpu_750ti", Nvidia, "GeForce GTX 750 Ti", 30.0, 0,
        gpu(1.3, 60.0, 2, Cooler::Axial, 1, 0.190, 0.036, (BLACK, NV_GREEN), GpuPower::Slot, 3)),
    model!("gpu_970", Nvidia, "GeForce GTX 970", 80.0, 0,
        gpu(3.9, 145.0, 4, Cooler::Axial, 2, 0.267, 0.038, ((0.14, 0.14, 0.15), NV_GREEN), GpuPower::Pin6Pin8, 4)),
    model!("gpu_rx580", Amd, "Radeon RX 580", 100.0, 0,
        gpu(6.2, 185.0, 8, Cooler::Axial, 2, 0.241, 0.040, ((0.08, 0.08, 0.09), AMD_RED), GpuPower::Pin8, 5)),
    model!("gpu_1060", Nvidia, "GeForce GTX 1060 6 GB", 110.0, 0,
        gpu(4.4, 120.0, 6, Cooler::Blower, 1, 0.250, 0.036, ((0.34, 0.35, 0.37), NV_GREEN), GpuPower::Pin6, 4)),
    model!("gpu_1080ti", Nvidia, "GeForce GTX 1080 Ti", 220.0, 1,
        gpu(11.3, 250.0, 11, Cooler::Blower, 1, 0.267, 0.040, ((0.30, 0.31, 0.33), NV_GREEN), GpuPower::Pin6Pin8, 4)),
    model!("gpu_mi50", Amd, "Instinct MI50 (passiv)", 700.0, 2,
        gpu_passive(26.5, 300.0, 32, 0.267, 0.038, ((0.10, 0.10, 0.11), AMD_RED), GpuPower::Pin8Pin8, 0)),
    model!("gpu_p100", Nvidia, "Tesla P100 PCIe 16 GB (passiv)", 400.0, 1,
        gpu_passive(9.3, 250.0, 16, 0.267, 0.038, ((0.12, 0.12, 0.13), SILVER), GpuPower::Eps8, 0)),
    model!("gpu_2080ti", Nvidia, "GeForce RTX 2080 Ti", 450.0, 1,
        gpu(53.8, 250.0, 11, Cooler::Axial, 2, 0.267, 0.040, (SILVER, GUNMETAL), GpuPower::Pin8Pin8, 5)),
    model!("gpu_rx6800xt", Amd, "Radeon RX 6800 XT", 550.0, 2,
        gpu(20.7, 300.0, 16, Cooler::Axial, 3, 0.267, 0.050, ((0.10, 0.10, 0.11), AMD_RED), GpuPower::Pin8Pin8, 4)),
    // Moderne GeForce / Radeon (FP16 Tensor/Matrix).
    model!("gpu_3060", Nvidia, "GeForce RTX 3060 12 GB", 300.0, 1,
        gpu(25.5, 170.0, 12, Cooler::Axial, 2, 0.242, 0.040, ((0.10, 0.10, 0.11), NV_GREEN), GpuPower::Pin8, 4)),
    model!("gpu_3080", Nvidia, "GeForce RTX 3080 10 GB", 650.0, 2,
        gpu(59.5, 320.0, 10, Cooler::Axial, 2, 0.285, 0.040, (GUNMETAL, SILVER), GpuPower::Pin12, 4)),
    model!("gpu_3090", Nvidia, "GeForce RTX 3090", 900.0, 2,
        gpu(71.0, 350.0, 24, Cooler::Axial, 2, 0.313, 0.056, (GUNMETAL, SILVER), GpuPower::Pin12, 4)),
    model!("gpu_7900xtx", Amd, "Radeon RX 7900 XTX", 950.0, 2,
        gpu(123.0, 355.0, 24, Cooler::Axial, 2, 0.287, 0.050, ((0.07, 0.07, 0.08), AMD_RED), GpuPower::Pin8Pin8, 4)),
    model!("gpu_4080", Nvidia, "GeForce RTX 4080", 1_200.0, 3,
        gpu(97.5, 320.0, 16, Cooler::Axial, 2, 0.304, 0.061, ((0.20, 0.20, 0.22), SILVER), GpuPower::Vhpwr, 4)),
    model!("gpu_4090", Nvidia, "GeForce RTX 4090", 1_900.0, 3,
        gpu(165.0, 450.0, 24, Cooler::Axial, 2, 0.304, 0.061, ((0.20, 0.20, 0.22), SILVER), GpuPower::Vhpwr, 4)),
    // Workstation.
    model!("gpu_a6000", Nvidia, "RTX A6000", 4_500.0, 3,
        gpu(154.8, 300.0, 48, Cooler::Axial, 1, 0.267, 0.038, ((0.12, 0.12, 0.13), GOLD), GpuPower::Eps8, 4)),
    // Datacenter (passiv).
    model!("gpu_t4", Nvidia, "Tesla T4 (passiv, Low-Profile)", 700.0, 1,
        gpu_low_profile(65.0, 70.0, 16, ((0.10, 0.10, 0.11), SILVER))),
    model!("gpu_l4", Nvidia, "L4 (passiv, Low-Profile)", 2_000.0, 3,
        gpu_low_profile(121.0, 72.0, 24, ((0.08, 0.08, 0.09), SILVER))),
    model!("gpu_a10", Nvidia, "A10 (passiv)", 2_800.0, 3,
        gpu_passive(125.0, 150.0, 24, 0.267, 0.0185, ((0.08, 0.08, 0.09), SILVER), GpuPower::Pin8, 0)),
    model!("gpu_v100", Nvidia, "Tesla V100 PCIe 32 GB (passiv)", 1_800.0, 2,
        gpu_passive(112.0, 250.0, 32, 0.267, 0.038, ((0.10, 0.10, 0.11), SILVER), GpuPower::Eps8, 0)),
    model!("gpu_a30", Nvidia, "A30 (passiv)", 4_000.0, 3,
        gpu_passive(165.0, 165.0, 24, 0.267, 0.038, ((0.08, 0.08, 0.09), SILVER), GpuPower::Eps8, 0)),
    model!("gpu_a40", Nvidia, "A40 (passiv)", 4_500.0, 3,
        gpu_passive(150.0, 300.0, 48, 0.267, 0.038, ((0.09, 0.09, 0.10), GOLD), GpuPower::Eps8, 3)),
    model!("gpu_mi100", Amd, "Instinct MI100 (passiv)", 6_000.0, 3,
        gpu_passive(184.6, 300.0, 32, 0.267, 0.038, ((0.10, 0.10, 0.11), AMD_RED), GpuPower::Pin8Pin8, 0)),
    model!("gpu_mi210", Amd, "Instinct MI210 (passiv)", 9_000.0, 4,
        gpu_passive(181.0, 300.0, 64, 0.267, 0.038, ((0.60, 0.61, 0.63), AMD_RED), GpuPower::Eps8, 0)),
    model!("gpu_a100", Nvidia, "A100 PCIe 80 GB (passiv)", 15_000.0, 4,
        gpu_passive(312.0, 300.0, 80, 0.267, 0.038, ((0.08, 0.08, 0.09), SILVER), GpuPower::Eps8, 0)),
    model!("gpu_l40s", Nvidia, "L40S (passiv)", 8_000.0, 4,
        gpu_passive(362.0, 350.0, 48, 0.267, 0.038, ((0.08, 0.08, 0.09), SILVER), GpuPower::Vhpwr, 4)),
    model!("gpu_h100", Nvidia, "H100 PCIe 80 GB (passiv)", 25_000.0, 4,
        gpu_passive(756.0, 350.0, 80, 0.267, 0.038, ((0.07, 0.07, 0.08), SILVER), GpuPower::Vhpwr, 0)),
    // --- Netzteile -------------------------------------------------------------------------
    model!("psu_cx450", Corsair, "CX450", 25.0, 0, psu(450.0, 0.85, false, false)),
    model!("psu_rm850x", Corsair, "RM850x", 130.0, 1, psu(850.0, 0.90, false, true)),
    model!("psu_rm1000x", Corsair, "RM1000x", 190.0, 1, psu(1_000.0, 0.90, false, true)),
    model!("psu_hx1500i", Corsair, "HX1500i", 330.0, 2, psu(1_500.0, 0.92, false, true)),
    model!("psu_hpe_800", Hpe, "800 W Flex Slot Platinum", 180.0, 1, psu(800.0, 0.94, true, false)),
    model!("psu_hpe_1600", Hpe, "1600 W Flex Slot Platinum", 300.0, 2, psu(1_600.0, 0.94, true, false)),
    model!("psu_tx1600", Seasonic, "PRIME TX-1600", 450.0, 2, psu(1_600.0, 0.94, false, true)),
    // --- Netzwerk --------------------------------------------------------------------------
    model!("net_gs108", Netgear, "GS108 (8× 1 GbE)", 20.0, 0,
        net(8, 1.0, 4.0, false, PortKind::Rj45, (0.12, 0.20, 0.38))),
    model!("net_2960x", Cisco, "Catalyst 2960-X (48× 1 GbE)", 90.0, 1,
        net(48, 1.0, 45.0, false, PortKind::Rj45, (0.62, 0.64, 0.67))),
    model!("net_usw_pro48", Ubiquiti, "UniFi Switch Pro 48 (48× 1 GbE)", 220.0, 1,
        net(48, 1.0, 60.0, false, PortKind::Rj45, (0.80, 0.81, 0.83))),
    model!("net_crs326", Mikrotik, "CRS326-24S+2Q+RM (24× 10 GbE)", 500.0, 2,
        net(24, 10.0, 40.0, false, PortKind::Sfp, (0.16, 0.17, 0.19))),
    model!("net_93180", Cisco, "Nexus 93180YC-FX (48× 25 GbE)", 2_800.0, 3,
        net(48, 25.0, 250.0, false, PortKind::Sfp, (0.58, 0.60, 0.63))),
    model!("net_9336c", Cisco, "Nexus 9336C-FX2 (36× 100 GbE)", 7_500.0, 3,
        net(36, 100.0, 330.0, false, PortKind::Qsfp, (0.58, 0.60, 0.63))),
    model!("net_sn2700", Nvidia, "Mellanox SN2700 (32× 100 GbE)", 9_000.0, 3,
        net(32, 100.0, 200.0, false, PortKind::Qsfp, (0.05, 0.05, 0.06))),
    model!("net_sn3700", Nvidia, "Mellanox SN3700 (32× 200 GbE)", 14_000.0, 4,
        net(32, 200.0, 330.0, false, PortKind::Qsfp, (0.05, 0.05, 0.06))),
    model!("net_qm8700", Nvidia, "Quantum QM8700 (40× 200G InfiniBand)", 18_000.0, 4,
        net(40, 200.0, 250.0, true, PortKind::Qsfp, (0.05, 0.05, 0.06))),
    model!("net_qm9700", Nvidia, "Quantum-2 QM9700 (64× 400G InfiniBand)", 30_000.0, 4,
        net(64, 400.0, 750.0, true, PortKind::Osfp, (0.05, 0.05, 0.06))),
    // --- USV -------------------------------------------------------------------------------
    model!("ups_bx700", Apc, "Back-UPS 700", 60.0, 0, ups(700.0, 390.0, false)),
    model!("ups_smt1500", Apc, "Smart-UPS 1500 RM 2U", 450.0, 1, ups(1_500.0, 1_000.0, false)),
    model!("ups_5px1500", Eaton, "5PX 1500 RT2U", 600.0, 1, ups(1_500.0, 1_350.0, false)),
    model!("ups_smt3000", Apc, "Smart-UPS 3000 RM 2U", 1_100.0, 2, ups(3_000.0, 2_700.0, false)),
    model!("ups_9px3000", Eaton, "9PX 3000 RT", 1_500.0, 2, ups(3_000.0, 3_000.0, true)),
    model!("ups_srt5k", Apc, "Smart-UPS SRT 5000 RM", 3_200.0, 3, ups(5_000.0, 4_500.0, true)),
    // --- Kühlung (19-Zoll-Lüftereinschübe) -----------------------------------------------------
    model!("cool_generic_3u", Generic, "19-Zoll-Lüftereinschub 3 HE (3× 120 mm)", 25.0, 0,
        fan_tray(0.12, 3.0, (0.03, 0.03, 0.035))),
    model!("cool_apc_acf002", Apc, "Rack Fan Tray (ACF002)", 140.0, 1,
        fan_tray(0.20, 5.0, (0.06, 0.06, 0.07))),
    model!("cool_rittal_fan", Rittal, "19-Zoll-Lüftereinschub (3 Lüfter)", 280.0, 2,
        fan_tray(0.28, 12.0, (0.55, 0.57, 0.60))),
];
