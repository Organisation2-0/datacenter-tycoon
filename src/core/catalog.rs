//! Hardware-Katalog / Datenbank mit realen Produkten.
//!
//! Alle Produkt- und Firmennamen sind Marken ihrer jeweiligen Inhaber und werden nur zur
//! Identifikation der Hardware genannt (siehe [`Maker::trademark_notice`] und den
//! Credits-Bildschirm). Es werden keine Logos verwendet. Leistungswerte sind gerundete
//! Herstellerangaben (KI-Leistung = FP16/Tensor ohne Sparsity, ältere Karten FP32);
//! Preise sind fiktive Spielpreise.
//!
//! Aufbau:
//! * **Boden-Stellplätze** ← Racks
//! * **Rack-Einschübe (3 HE)** ← Server-Mainboards (offenes Gehäuse), GPUs, Netzteile,
//!   Switches, USVs, Lüftereinschübe
//! * **Server-Slots** ← CPUs (passender Sockel), RAM (passende DDR-Generation), Laufwerke

/// Hersteller (für Anzeigenamen und Markenhinweise in den Credits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Maker {
    /// No-Name-Ware ohne Marke.
    Generic,
    Nvidia,
    Amd,
    Intel,
    Samsung,
    SkHynix,
    Micron,
    Seagate,
    WesternDigital,
    Supermicro,
    Gigabyte,
    Corsair,
    Seasonic,
    Hpe,
    Apc,
    Eaton,
    Cisco,
    Netgear,
    Mikrotik,
    Rittal,
    Kioxia,
    Ubiquiti,
}

impl Maker {
    /// Alle Hersteller (für die Credits).
    pub const ALL: [Maker; 22] = [
        Maker::Generic,
        Maker::Nvidia,
        Maker::Amd,
        Maker::Intel,
        Maker::Samsung,
        Maker::SkHynix,
        Maker::Micron,
        Maker::Seagate,
        Maker::WesternDigital,
        Maker::Supermicro,
        Maker::Gigabyte,
        Maker::Corsair,
        Maker::Seasonic,
        Maker::Hpe,
        Maker::Apc,
        Maker::Eaton,
        Maker::Cisco,
        Maker::Netgear,
        Maker::Mikrotik,
        Maker::Rittal,
        Maker::Kioxia,
        Maker::Ubiquiti,
    ];

    /// Markenname, wie er vor dem Produktnamen steht.
    pub fn brand(self) -> &'static str {
        match self {
            Maker::Generic => "",
            Maker::Nvidia => "NVIDIA",
            Maker::Amd => "AMD",
            Maker::Intel => "Intel",
            Maker::Samsung => "Samsung",
            Maker::SkHynix => "SK hynix",
            Maker::Micron => "Micron",
            Maker::Seagate => "Seagate",
            Maker::WesternDigital => "WD",
            Maker::Supermicro => "Supermicro",
            Maker::Gigabyte => "GIGABYTE",
            Maker::Corsair => "CORSAIR",
            Maker::Seasonic => "Seasonic",
            Maker::Hpe => "HPE",
            Maker::Apc => "APC",
            Maker::Eaton => "Eaton",
            Maker::Cisco => "Cisco",
            Maker::Netgear => "NETGEAR",
            Maker::Mikrotik => "MikroTik",
            Maker::Rittal => "Rittal",
            Maker::Kioxia => "KIOXIA",
            Maker::Ubiquiti => "Ubiquiti",
        }
    }

    /// Markenhinweis für die Credits (`None` für No-Name-Ware).
    pub fn trademark_notice(self) -> Option<&'static str> {
        Some(match self {
            Maker::Generic => return None,
            Maker::Nvidia => {
                "NVIDIA, GeForce, GTX, RTX, Tesla, Mellanox, Spectrum und Quantum sind Marken bzw. \
                 eingetragene Marken der NVIDIA Corporation."
            }
            Maker::Amd => {
                "AMD, Radeon, Instinct und EPYC sind Marken von Advanced Micro Devices, Inc."
            }
            Maker::Intel => "Intel, Xeon und Optane sind Marken der Intel Corporation.",
            Maker::Samsung => "Samsung ist eine Marke der Samsung Electronics Co., Ltd.",
            Maker::SkHynix => "SK hynix ist eine Marke der SK hynix Inc.",
            Maker::Micron => "Micron ist eine Marke der Micron Technology, Inc.",
            Maker::Seagate => "Seagate, BarraCuda, IronWolf und Exos sind Marken der Seagate Technology LLC.",
            Maker::WesternDigital => {
                "WD, WD Red und WD Gold sind Marken der Western Digital Corporation bzw. ihrer \
                 Tochtergesellschaften."
            }
            Maker::Supermicro => "Supermicro ist eine Marke der Super Micro Computer, Inc.",
            Maker::Gigabyte => "GIGABYTE ist eine Marke der Giga-Byte Technology Co., Ltd.",
            Maker::Corsair => "CORSAIR ist eine Marke der Corsair Memory, Inc.",
            Maker::Seasonic => "Seasonic und PRIME sind Marken der Sea Sonic Electronics Co., Ltd.",
            Maker::Hpe => "HPE ist eine Marke der Hewlett Packard Enterprise Development LP.",
            Maker::Apc => {
                "APC, Back-UPS, Smart-UPS und NetShelter sind Marken von Schneider Electric \
                 bzw. ihren Tochtergesellschaften."
            }
            Maker::Eaton => "Eaton ist eine Marke der Eaton Corporation plc.",
            Maker::Cisco => "Cisco, Catalyst und Nexus sind Marken der Cisco Systems, Inc.",
            Maker::Netgear => "NETGEAR ist eine Marke der NETGEAR, Inc.",
            Maker::Mikrotik => "MikroTik ist eine Marke der SIA Mikrotīkls.",
            Maker::Rittal => "Rittal und TS IT sind Marken der Rittal GmbH & Co. KG.",
            Maker::Kioxia => "KIOXIA ist eine Marke der KIOXIA Holdings Corporation.",
            Maker::Ubiquiti => "Ubiquiti und UniFi sind Marken von Ubiquiti Inc.",
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Kompatibilitäts-Merkmale
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CpuSocket {
    Lga2011,
    Lga2011v3,
    Lga3647,
    Lga4189,
    Lga4677,
    Sp3,
    Sp5,
}

impl CpuSocket {
    pub fn label(self) -> &'static str {
        match self {
            CpuSocket::Lga2011 => "LGA 2011",
            CpuSocket::Lga2011v3 => "LGA 2011-3",
            CpuSocket::Lga3647 => "LGA 3647",
            CpuSocket::Lga4189 => "LGA 4189",
            CpuSocket::Lga4677 => "LGA 4677",
            CpuSocket::Sp3 => "SP3",
            CpuSocket::Sp5 => "SP5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RamType {
    Ddr3,
    Ddr4,
    Ddr5,
}

impl RamType {
    pub fn label(self) -> &'static str {
        match self {
            RamType::Ddr3 => "DDR3",
            RamType::Ddr4 => "DDR4",
            RamType::Ddr5 => "DDR5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriveKind {
    Hdd,
    SataSsd,
    NvmeU2,
}

impl DriveKind {
    pub fn label(self) -> &'static str {
        match self {
            DriveKind::Hdd => "HDD",
            DriveKind::SataSsd => "SATA-SSD",
            DriveKind::NvmeU2 => "NVMe (U.2)",
        }
    }
}

/// Optischer Stil eines Racks; bestimmt Generator-Parameter und Materialien.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RackStyle {
    RustyOpenFrame,
    Office,
    Datacenter,
}

// ---------------------------------------------------------------------------------------------
// Spezifikationen je Kategorie
// ---------------------------------------------------------------------------------------------

pub type Rgb = (f32, f32, f32);

#[derive(Debug, Clone)]
pub struct RackSpec {
    pub style: RackStyle,
    /// Anzahl Einschübe (je 3 HE).
    pub bays: usize,
    /// Außentiefe in Metern.
    pub depth: f32,
}

#[derive(Debug, Clone)]
pub struct GpuSpec {
    /// KI-Rechenleistung (TFLOPS, FP16/Tensor dicht; ältere Karten FP32).
    pub tflops: f32,
    pub tdp_w: f32,
    pub vram_gb: u32,
    pub cooler: Cooler,
    /// Anzahl Axiallüfter (Radiallüfter zählen als 1); 0 = passiv gekühlte Datacenter-Karte.
    pub fans: u8,
    /// Kartenlänge ohne Slotblende (m).
    pub length: f32,
    /// Höhe inkl. Slotblende (m): 0.112 = Full-Height, 0.069 = Low-Profile.
    pub height: f32,
    pub thickness: f32,
    pub shroud_color: Rgb,
    pub accent_color: Rgb,
    pub power: GpuPower,
    /// Anzahl Display-Ausgänge an der Slotblende (Datacenter-Karten meist 0).
    pub outputs: u8,
}

/// Bauart des GPU-Kühlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cooler {
    /// Offener Kühler mit Axiallüftern (Partnerkarten, Founders Edition).
    Axial,
    /// Radiallüfter (Blower): bläst die Luft hinten aus dem Gehäuse.
    Blower,
    /// Passiver Kühlkörper in geschlossener Haube – die Gehäuselüfter blasen hindurch.
    Passive,
}

/// Stromanschluss einer Grafikkarte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GpuPower {
    /// Versorgung allein über den PCIe-Steckplatz (bis 75 W).
    Slot,
    Pin6,
    Pin8,
    Pin6Pin8,
    Pin8Pin8,
    /// 12-Pin-Stecker der Ampere Founders Edition.
    Pin12,
    /// 16-Pin 12VHPWR (12V-2x6).
    Vhpwr,
    /// 8-Pin EPS12V (Datacenter-Karten, am Kartenende).
    Eps8,
}

impl GpuPower {
    pub fn label(self) -> &'static str {
        match self {
            GpuPower::Slot => "nur Steckplatz",
            GpuPower::Pin6 => "1× 6-Pin",
            GpuPower::Pin8 => "1× 8-Pin",
            GpuPower::Pin6Pin8 => "6+8-Pin",
            GpuPower::Pin8Pin8 => "2× 8-Pin",
            GpuPower::Pin12 => "12-Pin",
            GpuPower::Vhpwr => "16-Pin 12VHPWR",
            GpuPower::Eps8 => "8-Pin EPS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PsuSpec {
    pub capacity_w: f32,
    pub efficiency: f32,
    /// Hot-Swap-Servernetzteil (Flex Slot / CRPS) statt ATX-Netzteil.
    pub server_style: bool,
    /// Vollmodulares ATX-Netzteil (Kabelbuchsen an der Rückseite).
    pub modular: bool,
}

impl PsuSpec {
    /// Anzahl Stromanschlüsse (je Kabel ein Verbraucher).
    pub fn ports(&self) -> usize {
        match self.capacity_w {
            c if c <= 500.0 => 3,
            c if c <= 1_000.0 => 4,
            _ => 6,
        }
    }
}

/// Dual-Sockel-Mainboard in offenem 2U-Gehäuse (Platz für 2 CPUs, 8 DIMMs, 4 Laufwerke).
#[derive(Debug, Clone)]
pub struct ServerSpec {
    pub socket: CpuSocket,
    pub ram_type: RamType,
    /// Grundverbrauch von Board, Chipsatz und Lüftern.
    pub base_w: f32,
    pub pcb_color: Rgb,
    /// Bestückbare CPU-Sockel (1 oder 2), RAM-Slots, Laufwerks-Anschlüsse und PCIe-x16-Slots
    /// für GPUs. Das Gehäuse bietet immer die Maximalzahl an Plätzen; was das Board nicht hat,
    /// lässt sich nicht bestücken.
    pub cpu_slots: usize,
    pub dimm_slots: usize,
    pub drive_slots: usize,
    pub gpu_slots: usize,
}

#[derive(Debug, Clone)]
pub struct CpuSpec {
    pub socket: CpuSocket,
    pub cores: u32,
    pub threads: u32,
    pub base_ghz: f32,
    pub tdp_w: f32,
}

#[derive(Debug, Clone)]
pub struct RamSpec {
    pub ram_type: RamType,
    pub size_gb: u32,
    pub mts: u32,
}

#[derive(Debug, Clone)]
pub struct StorageSpec {
    pub kind: DriveKind,
    pub capacity_tb: f32,
    pub power_w: f32,
}

#[derive(Debug, Clone)]
pub struct NetworkSpec {
    pub ports: u32,
    pub port_gbit: f32,
    pub power_w: f32,
    /// Infiniband statt Ethernet (nur Anzeige).
    pub infiniband: bool,
    pub port_kind: PortKind,
    /// Gehäusefarbe der Front.
    pub color: Rgb,
}

/// Bauform der Ports an der Switch-Front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortKind {
    /// RJ45-Buchsen (Kupfer).
    Rj45,
    /// SFP/SFP+/SFP28-Käfige.
    Sfp,
    /// QSFP+/QSFP28/QSFP56-Käfige.
    Qsfp,
    /// OSFP-Käfige (400G NDR).
    Osfp,
}

#[derive(Debug, Clone)]
pub struct UpsSpec {
    pub capacity_va: f32,
    pub capacity_w: f32,
    /// Online-Doppelwandler (sonst Line-Interactive/Offline).
    pub online: bool,
}

#[derive(Debug, Clone)]
pub struct CoolingSpec {
    pub fans: u8,
    /// Verbesserung des Luftstroms für alle GPUs im selben Rack (0.15 = 15 % weniger Wärmewiderstand).
    pub airflow_bonus: f32,
    pub power_w: f32,
    /// Farbe der Lüfterrahmen (Noctua-Braun, ARCTIC-Schwarz, ...).
    pub frame_color: Rgb,
}

/// Rackserver-Gehäuse (3U): nimmt Mainboard, CPUs, RAM, Laufwerke, Netzteile und GPUs auf.
/// Es wird am Arbeitstisch bestückt und dann als Ganzes ins Rack geschoben.
#[derive(Debug, Clone)]
pub struct ChassisSpec {
    /// Anzahl Netzteil-Schächte (hinten).
    pub psu_slots: usize,
    /// Anzahl GPU-Plätze (obere Ebene über Mainboard und Lüfterwand).
    pub gpu_slots: usize,
    /// Lackfarbe der Blechteile (sRGB).
    pub color: Rgb,
}

#[derive(Debug, Clone)]
pub enum Spec {
    Rack(RackSpec),
    Chassis(ChassisSpec),
    Gpu(GpuSpec),
    Psu(PsuSpec),
    Server(ServerSpec),
    Cpu(CpuSpec),
    Ram(RamSpec),
    Storage(StorageSpec),
    Network(NetworkSpec),
    Ups(UpsSpec),
    Cooling(CoolingSpec),
}

/// Ein Katalog-Eintrag.
#[derive(Debug, Clone)]
pub struct Model {
    /// Stabile ID (für Startausstattungen und Tests).
    pub id: &'static str,
    pub maker: Maker,
    /// Produktname ohne Marke.
    pub name: &'static str,
    pub price: f64,
    /// Freischalt-Stufe im Tycoon-Modus.
    pub tier: u8,
    pub spec: Spec,
}

// ---------------------------------------------------------------------------------------------
// Kategorien, Montagearten, Slots
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Rack,
    Chassis,
    Server,
    Gpu,
    Cpu,
    Ram,
    Storage,
    Psu,
    Network,
    Ups,
    Cooling,
}

impl Category {
    /// Anzeigereihenfolge in Katalog/Shop.
    pub const ORDER: [Category; 11] = [
        Category::Rack,
        Category::Chassis,
        Category::Server,
        Category::Cpu,
        Category::Ram,
        Category::Storage,
        Category::Gpu,
        Category::Psu,
        Category::Network,
        Category::Ups,
        Category::Cooling,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Rack => "Racks",
            Category::Chassis => "Rackserver-Gehäuse (3U)",
            Category::Server => "Mainboards",
            Category::Gpu => "Grafikkarten / Beschleuniger",
            Category::Cpu => "Prozessoren",
            Category::Ram => "Arbeitsspeicher",
            Category::Storage => "Laufwerke",
            Category::Psu => "Netzteile",
            Category::Network => "Netzwerk",
            Category::Ups => "USV (Notstrom)",
            Category::Cooling => "Kühlung",
        }
    }

    /// Wo Teile dieser Kategorie montiert werden.
    pub fn mount(self) -> Mount {
        match self {
            Category::Rack => Mount::Floor,
            Category::Chassis => Mount::Seat,
            Category::Network | Category::Ups | Category::Cooling => Mount::Bay,
            Category::Server => Mount::Slot(SlotType::Board),
            Category::Gpu => Mount::Slot(SlotType::Gpu),
            Category::Psu => Mount::Slot(SlotType::Psu),
            Category::Cpu => Mount::Slot(SlotType::Cpu),
            Category::Ram => Mount::Slot(SlotType::Dimm),
            Category::Storage => Mount::Slot(SlotType::Drive),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mount {
    /// Boden-Stellplatz (Racks).
    Floor,
    /// Rack-Einschub (Switch, USV, Lüftereinschub).
    Bay,
    /// Rack-Einschub **oder** Arbeitstisch (Rackserver-Gehäuse).
    Seat,
    /// Steckplatz im Gehäuse.
    Slot(SlotType),
}

/// Steckplätze innerhalb eines Rackserver-Gehäuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotType {
    Board,
    Cpu,
    Dimm,
    Drive,
    Psu,
    Gpu,
}

impl SlotType {
    pub fn label(self) -> &'static str {
        match self {
            SlotType::Board => "Mainboard",
            SlotType::Cpu => "CPU-Sockel",
            SlotType::Dimm => "RAM-Slot",
            SlotType::Drive => "Laufwerksschacht",
            SlotType::Psu => "Netzteil-Schacht",
            SlotType::Gpu => "GPU-Platz",
        }
    }
}

pub const SERVER_BOARD_SLOTS: usize = 1;
pub const SERVER_CPU_SLOTS: usize = 2;
pub const SERVER_DIMM_SLOTS: usize = 8;
pub const SERVER_DRIVE_SLOTS: usize = 4;
pub const SERVER_PSU_SLOTS: usize = 2;
pub const SERVER_GPU_SLOTS: usize = 3;

/// Erster Slot-Index jedes Typs im Gehäuse.
pub const BOARD_FIRST: usize = 0;
pub const CPU_FIRST: usize = BOARD_FIRST + SERVER_BOARD_SLOTS;
pub const DIMM_FIRST: usize = CPU_FIRST + SERVER_CPU_SLOTS;
pub const DRIVE_FIRST: usize = DIMM_FIRST + SERVER_DIMM_SLOTS;
pub const PSU_FIRST: usize = DRIVE_FIRST + SERVER_DRIVE_SLOTS;
pub const GPU_FIRST: usize = PSU_FIRST + SERVER_PSU_SLOTS;
/// Slots pro Gehäuse insgesamt (nicht jedes Modell nutzt alle: siehe [`ChassisSpec`]).
pub const CHASSIS_SLOTS: usize = GPU_FIRST + SERVER_GPU_SLOTS;

/// Slot-Reihenfolge im Gehäuse: Mainboard, CPUs, DIMMs, Laufwerke, Netzteile, GPUs.
pub fn server_slot_type(index: usize) -> SlotType {
    match index {
        i if i < CPU_FIRST => SlotType::Board,
        i if i < DIMM_FIRST => SlotType::Cpu,
        i if i < DRIVE_FIRST => SlotType::Dimm,
        i if i < PSU_FIRST => SlotType::Drive,
        i if i < GPU_FIRST => SlotType::Psu,
        _ => SlotType::Gpu,
    }
}

// ---------------------------------------------------------------------------------------------
// Datenbank (siehe `catalog/data.rs`)
// ---------------------------------------------------------------------------------------------

mod data;
pub use data::CATALOG;

// ---------------------------------------------------------------------------------------------
// Typisierter Zugriff
// ---------------------------------------------------------------------------------------------

/// Typ eines Hardware-Teils = Index in [`CATALOG`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemKind(pub u16);

impl ItemKind {
    /// Sucht ein Modell über seine stabile ID. Panikt bei Tippfehlern (durch Tests abgesichert).
    pub fn by_id(id: &str) -> ItemKind {
        let index = CATALOG
            .iter()
            .position(|m| m.id == id)
            .unwrap_or_else(|| panic!("Unbekannte Katalog-ID: {id}"));
        ItemKind(index as u16)
    }

    /// Wie [`ItemKind::by_id`], aber ohne Panik (für Spielstände aus älteren/neueren Versionen).
    pub fn try_by_id(id: &str) -> Option<ItemKind> {
        CATALOG.iter().position(|m| m.id == id).map(|i| ItemKind(i as u16))
    }

    /// Stabile ID des Modells (wird in Spielständen gespeichert).
    pub fn id(self) -> &'static str {
        self.model().id
    }

    pub fn all() -> impl Iterator<Item = ItemKind> {
        (0..CATALOG.len()).map(|i| ItemKind(i as u16))
    }

    pub fn model(self) -> &'static Model {
        &CATALOG[self.0 as usize]
    }

    pub fn spec(self) -> &'static Spec {
        &self.model().spec
    }

    pub fn category(self) -> Category {
        match self.spec() {
            Spec::Rack(_) => Category::Rack,
            Spec::Gpu(_) => Category::Gpu,
            Spec::Psu(_) => Category::Psu,
            Spec::Server(_) => Category::Server,
            Spec::Chassis(_) => Category::Chassis,
            Spec::Cpu(_) => Category::Cpu,
            Spec::Ram(_) => Category::Ram,
            Spec::Storage(_) => Category::Storage,
            Spec::Network(_) => Category::Network,
            Spec::Ups(_) => Category::Ups,
            Spec::Cooling(_) => Category::Cooling,
        }
    }

    /// Vollständiger Anzeigename inkl. Marke, z. B. "NVIDIA GeForce RTX 3090".
    pub fn name(self) -> String {
        let m = self.model();
        match m.maker {
            Maker::Generic => m.name.to_string(),
            maker => format!("{} {}", maker.brand(), m.name),
        }
    }

    pub fn price(self) -> f64 {
        self.model().price
    }

    pub fn tier(self) -> u8 {
        self.model().tier
    }

    /// Anzahl der Unter-Steckplätze (nur Gehäuse).
    pub fn slot_count(self) -> usize {
        match self.spec() {
            Spec::Chassis(_) => CHASSIS_SLOTS,
            _ => 0,
        }
    }

    pub fn chassis(self) -> Option<&'static ChassisSpec> {
        match self.spec() {
            Spec::Chassis(s) => Some(s),
            _ => None,
        }
    }

    pub fn rack(self) -> Option<&'static RackSpec> {
        match self.spec() {
            Spec::Rack(s) => Some(s),
            _ => None,
        }
    }

    pub fn gpu(self) -> Option<&'static GpuSpec> {
        match self.spec() {
            Spec::Gpu(s) => Some(s),
            _ => None,
        }
    }

    /// Braucht dieses Teil ein eigenes Stromkabel vom Netzteil?
    /// (CPUs, RAM und Laufwerke werden über ihren Server versorgt, USVs hängen am Rack.)
    pub fn needs_power_cable(self) -> bool {
        matches!(
            self.category(),
            Category::Gpu | Category::Chassis
        )
    }

    /// Theoretische KI-Spitzenleistung (TFLOPS): GPUs laut Datenblatt, CPUs grob über
    /// Kerne × Takt × 32 FLOP/Takt (AVX).
    pub fn peak_tflops(self) -> f32 {
        match self.spec() {
            Spec::Gpu(g) => g.tflops,
            Spec::Cpu(c) => c.cores as f32 * c.base_ghz * 32.0 / 1_000.0,
            _ => 0.0,
        }
    }

    pub fn server(self) -> Option<&'static ServerSpec> {
        match self.spec() {
            Spec::Server(s) => Some(s),
            _ => None,
        }
    }

    /// Kurze Spezifikationszeile für UI-Listen.
    pub fn spec_line(self) -> String {
        match self.spec() {
            Spec::Rack(r) => format!("{} Einschübe à 3 HE", r.bays),
            Spec::Gpu(g) => format!(
                "{} TFLOPS | {} W | {} GB VRAM | {}",
                g.tflops,
                g.tdp_w,
                g.vram_gb,
                g.power.label()
            ),
            Spec::Psu(p) => format!("{} W | {:.0} % Wirkungsgrad", p.capacity_w, p.efficiency * 100.0),
            Spec::Server(s) => format!(
                "{}× {} | {}× {} | {} Laufwerke | {} GPU-Slot(s) | {}",
                s.cpu_slots,
                s.socket.label(),
                s.dimm_slots,
                s.ram_type.label(),
                s.drive_slots,
                s.gpu_slots,
                if s.cpu_slots == 1 { "Single-Sockel" } else { "Dual-Sockel" }
            ),
            Spec::Chassis(c) => format!(
                "3U | {} Netzteil(e) | {} GPU-Platz/Plätze | 4 Laufwerke",
                c.psu_slots, c.gpu_slots
            ),
            Spec::Cpu(c) => format!(
                "{} | {} Kerne / {} Threads | {} GHz | {} W",
                c.socket.label(),
                c.cores,
                c.threads,
                c.base_ghz,
                c.tdp_w
            ),
            Spec::Ram(r) => format!("{} | {} GB | {} MT/s", r.ram_type.label(), r.size_gb, r.mts),
            Spec::Storage(s) => format!("{} | {} TB", s.kind.label(), s.capacity_tb),
            Spec::Network(n) => format!(
                "{}× {} Gbit/s{} | {} W",
                n.ports,
                n.port_gbit,
                if n.infiniband { " InfiniBand" } else { "" },
                n.power_w
            ),
            Spec::Ups(u) => format!("{} VA / {} W", u.capacity_va, u.capacity_w),
            Spec::Cooling(c) => format!(
                "{} Lüfter | +{:.0} % Luftstrom im Rack | {} W",
                c.fans,
                c.airflow_bonus * 100.0,
                c.power_w
            ),
        }
    }

    /// Konstanter Stromverbrauch (ohne GPUs/CPUs, deren Verbrauch lastabhängig ist).
    pub fn static_power_w(self) -> f32 {
        match self.spec() {
            Spec::Server(s) => s.base_w,
            // Lüfterwand des Gehäuses.
            Spec::Chassis(_) => 20.0,
            Spec::Ram(r) => match r.ram_type {
                RamType::Ddr3 => 4.0,
                RamType::Ddr4 => 4.5,
                RamType::Ddr5 => 6.0,
            },
            Spec::Storage(s) => s.power_w,
            Spec::Network(n) => n.power_w,
            Spec::Cooling(c) => c.power_w,
            _ => 0.0,
        }
    }
}

/// Rechenleistung lesbar formatieren ("0.53", "47", "1200") ohne Gleitkomma-Artefakte.
pub fn format_tflops(value: f32) -> String {
    let value = value.max(0.0);
    let text = if value >= 100.0 {
        format!("{value:.0}")
    } else if value >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    };
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// Prüft, ob `item` in den Gehäuse-Slot mit Index `index` passt. `board` ist das aktuell im
/// Gehäuse steckende Mainboard (bestimmt Sockel, Speichertyp und wie viele Plätze es gibt).
/// Gibt bei Inkompatibilität eine lesbare Begründung zurück.
pub fn check_slot_compat(board: Option<ItemKind>, index: usize, item: ItemKind) -> Result<(), String> {
    let slot = server_slot_type(index);
    match (slot, item.spec()) {
        (SlotType::Board, Spec::Server(_)) => return Ok(()),
        (SlotType::Psu, Spec::Psu(_)) => return Ok(()),
        (SlotType::Drive | SlotType::Gpu | SlotType::Cpu | SlotType::Dimm, _) => {}
        _ => return Err("Passt nicht in diesen Steckplatz.".into()),
    }
    match (slot, item.spec()) {
        (SlotType::Drive, Spec::Storage(_))
        | (SlotType::Gpu, Spec::Gpu(_))
        | (SlotType::Cpu, Spec::Cpu(_))
        | (SlotType::Dimm, Spec::Ram(_)) => {}
        _ => return Err("Passt nicht in diesen Steckplatz.".into()),
    }
    let board_spec = board.and_then(ItemKind::server);
    // Anzahl der Plätze, die dieses Board bietet (ohne Board: Laufwerke/GPUs frei, Rest gesperrt).
    let (first, available, what) = match slot {
        SlotType::Cpu => (CPU_FIRST, board_spec.map(|b| b.cpu_slots), "CPU-Sockel"),
        SlotType::Dimm => (DIMM_FIRST, board_spec.map(|b| b.dimm_slots), "RAM-Slots"),
        SlotType::Drive => (DRIVE_FIRST, board_spec.map(|b| b.drive_slots), "Laufwerksanschlüsse"),
        _ => (GPU_FIRST, board_spec.map(|b| b.gpu_slots), "PCIe-x16-Slots"),
    };
    if let Some(count) = available.filter(|count| index - first >= *count) {
        return Err(format!("Dieses Board hat nur {count} {what}."));
    }
    let Some(board) = board_spec else {
        return match slot {
            SlotType::Drive | SlotType::Gpu => Ok(()),
            _ => Err("Erst ein Mainboard ins Gehäuse einbauen.".into()),
        };
    };
    match (slot, item.spec()) {
        (SlotType::Cpu, Spec::Cpu(c)) if c.socket == board.socket => Ok(()),
        (SlotType::Cpu, Spec::Cpu(c)) => Err(format!(
            "Falscher Sockel: CPU braucht {}, Board hat {}.",
            c.socket.label(),
            board.socket.label()
        )),
        (SlotType::Dimm, Spec::Ram(r)) if r.ram_type == board.ram_type => Ok(()),
        (SlotType::Dimm, Spec::Ram(r)) => Err(format!(
            "Falscher Speicher: Board braucht {}, Riegel ist {}.",
            board.ram_type.label(),
            r.ram_type.label()
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_resolvable() {
        for (i, a) in CATALOG.iter().enumerate() {
            for b in &CATALOG[i + 1..] {
                assert_ne!(a.id, b.id, "doppelte ID");
            }
            assert_eq!(ItemKind::by_id(a.id).0 as usize, i);
        }
    }

    #[test]
    fn boards_limit_their_slots() {
        let one_cpu = Some(ItemKind::by_id("mb_x9srl"));
        let cpu = ItemKind::by_id("cpu_e5_2670");
        assert!(check_slot_compat(one_cpu, CPU_FIRST, cpu).is_ok());
        assert!(check_slot_compat(one_cpu, CPU_FIRST + 1, cpu).is_err());
        let four_dimms = Some(ItemKind::by_id("mb_generic_1s"));
        let ram = ItemKind::by_id("ram_ddr3_8");
        assert!(check_slot_compat(four_dimms, DIMM_FIRST + 3, ram).is_ok());
        assert!(check_slot_compat(four_dimms, DIMM_FIRST + 4, ram).is_err());
        let dual = Some(ItemKind::by_id("mb_x9dri"));
        assert!(check_slot_compat(dual, CPU_FIRST + 1, cpu).is_ok());
    }

    #[test]
    fn boards_differ_in_equipment() {
        let mut dimm_counts = std::collections::HashSet::new();
        let mut cpu_counts = std::collections::HashSet::new();
        for k in ItemKind::all() {
            if let Some(b) = k.server() {
                assert!(b.cpu_slots >= 1 && b.cpu_slots <= SERVER_CPU_SLOTS);
                assert!(b.dimm_slots >= 1 && b.dimm_slots <= SERVER_DIMM_SLOTS);
                assert!(b.drive_slots <= SERVER_DRIVE_SLOTS && b.gpu_slots <= SERVER_GPU_SLOTS);
                dimm_counts.insert(b.dimm_slots);
                cpu_counts.insert(b.cpu_slots);
            }
        }
        assert!(dimm_counts.len() >= 3 && cpu_counts.len() == 2);
    }

    #[test]
    fn every_maker_has_credits() {
        for model in CATALOG {
            if model.maker != Maker::Generic {
                assert!(model.maker.trademark_notice().is_some());
            }
        }
    }

    #[test]
    fn every_board_has_a_matching_cpu_and_ram() {
        for board in ItemKind::all().filter(|k| k.category() == Category::Server) {
            let cpu_ok = ItemKind::all().any(|k| check_slot_compat(Some(board), CPU_FIRST, k).is_ok());
            let ram_ok = ItemKind::all().any(|k| check_slot_compat(Some(board), DIMM_FIRST, k).is_ok());
            assert!(cpu_ok && ram_ok, "{} hat keine passenden Teile", board.name());
        }
    }

    #[test]
    fn socket_mismatch_is_rejected() {
        let board = Some(ItemKind::by_id("mb_x9dri"));
        assert!(check_slot_compat(board, CPU_FIRST, ItemKind::by_id("cpu_e5_2670")).is_ok());
        assert!(check_slot_compat(board, CPU_FIRST, ItemKind::by_id("cpu_epyc_7302")).is_err());
        assert!(check_slot_compat(board, DIMM_FIRST, ItemKind::by_id("ram_ddr4_16")).is_err());
        // Ohne Mainboard keine CPU/RAM; falsche Teile gehören nicht in Slots.
        assert!(check_slot_compat(None, CPU_FIRST, ItemKind::by_id("cpu_e5_2670")).is_err());
        assert!(check_slot_compat(None, GPU_FIRST, ItemKind::by_id("psu_cx450")).is_err());
        assert!(check_slot_compat(None, PSU_FIRST, ItemKind::by_id("psu_cx450")).is_ok());
    }

    #[test]
    fn slot_layout_is_consistent() {
        assert_eq!(server_slot_type(BOARD_FIRST), SlotType::Board);
        assert_eq!(server_slot_type(CPU_FIRST + 1), SlotType::Cpu);
        assert_eq!(server_slot_type(DIMM_FIRST + 7), SlotType::Dimm);
        assert_eq!(server_slot_type(DRIVE_FIRST), SlotType::Drive);
        assert_eq!(server_slot_type(PSU_FIRST + 1), SlotType::Psu);
        assert_eq!(server_slot_type(GPU_FIRST + 2), SlotType::Gpu);
        assert_eq!(CHASSIS_SLOTS, 20);
        for kind in ItemKind::all().filter(|k| k.category() == Category::Chassis) {
            let c = kind.chassis().unwrap();
            assert!(c.psu_slots <= SERVER_PSU_SLOTS && c.gpu_slots <= SERVER_GPU_SLOTS);
            assert_eq!(kind.slot_count(), CHASSIS_SLOTS);
        }
    }

    #[test]
    fn bay_items_fit_the_bay_height() {
        for kind in ItemKind::all() {
            if let Some(g) = kind.gpu() {
                assert!(g.thickness < 0.12 && g.length < 0.44, "{}", kind.name());
            }
        }
    }
}

#[cfg(test)]
mod realism_tests {
    use super::*;

    #[test]
    fn gpus_over_75w_need_an_extra_power_connector() {
        for kind in ItemKind::all() {
            if let Some(g) = kind.gpu() {
                assert_eq!(
                    g.power == GpuPower::Slot,
                    g.tdp_w <= 75.0,
                    "{}: Stromanschluss passt nicht zur Leistungsaufnahme",
                    kind.name()
                );
                // Passive Karten haben keinen Lüfter, aktive mindestens einen.
                assert_eq!(g.cooler == Cooler::Passive, g.fans == 0, "{}", kind.name());
                assert!(g.height == 0.112 || g.height == 0.069, "{}", kind.name());
            }
        }
    }

    #[test]
    fn product_names_are_unique() {
        let mut names: Vec<String> = ItemKind::all().map(|k| k.name()).collect();
        names.sort();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "doppelter Produktname");
    }

    #[test]
    fn every_socket_has_board_cpu_and_matching_ram() {
        for board in ItemKind::all().filter_map(|k| k.server().map(|s| (k, s))) {
            let cpus = ItemKind::all()
                .filter(|k| matches!(k.spec(), Spec::Cpu(c) if c.socket == board.1.socket))
                .count();
            assert!(cpus >= 2, "{}: zu wenige passende CPUs ({cpus})", board.0.name());
            let rams = ItemKind::all()
                .filter(|k| matches!(k.spec(), Spec::Ram(r) if r.ram_type == board.1.ram_type))
                .count();
            assert!(rams >= 3, "{}: zu wenige passende RAM-Module", board.0.name());
        }
    }
}
