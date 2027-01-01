//! Spielstände – strikt getrennt pro Spielmodus.
//!
//! Es gibt **zwei unabhängige Ressourcen**: [`TycoonSave`] und [`FreeBuildSave`]. Kein System
//! greift direkt "irgendeinen" Spielstand an; gemeinsame Systeme nutzen den SystemParam
//! [`ActiveSession`], der anhand von [`AppState`] den richtigen Spielstand auswählt.
//! Dadurch können sich Fortschritt, Inventar und Budget beider Modi nie vermischen.
//!
//! Der Spielstand ist die *Quelle der Wahrheit*; die ECS-Welt (Rack-/GPU-Entities) wird beim
//! Betreten eines Modus daraus aufgebaut und bei jeder Änderung synchron gehalten.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::catalog::{
    BOARD_FIRST, CPU_FIRST, DIMM_FIRST, DRIVE_FIRST, GPU_FIRST, ItemKind,
};
use super::economy::Wallet;
use super::hosting::HostingBoard;
use super::jobs::JobBoard;
use super::rng::Rng;
use super::wear::Condition;
use crate::AppState;

/// Welcher Raum gebaut wird. Im Tycoon-Modus zieht man der Reihe nach um:
/// Keller → Serverraum → Lagerhalle → Datacenter-Halle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    /// Dunkler Keller (Tycoon-Start).
    Basement,
    /// Kleiner, klimatisierter Serverraum (erste Stufe nach dem Keller).
    ServerRoom,
    /// Umgebaute Lagerhalle (zweite Stufe).
    Warehouse,
    /// Große Datacenter-Halle (letzte Tycoon-Stufe, Free-Build).
    Hall,
}

impl Environment {
    /// Kennung im Spielstand.
    pub fn id(self) -> &'static str {
        match self {
            Environment::Basement => "basement",
            Environment::ServerRoom => "serverroom",
            Environment::Warehouse => "warehouse",
            Environment::Hall => "hall",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [Environment::Basement, Environment::ServerRoom, Environment::Warehouse, Environment::Hall]
            .into_iter()
            .find(|e| e.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Environment::Basement => "Keller",
            Environment::ServerRoom => "Serverraum",
            Environment::Warehouse => "Lagerhalle",
            Environment::Hall => "Datacenter-Halle",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Environment::Basement => "Stickig, staubig, drei Stellplätze.",
            Environment::ServerRoom => {
                "Eigener Serverraum mit Klimaanlage: 10 Stellplätze, 2 Arbeitstische, weniger Staub und kühlere Luft."
            }
            Environment::Warehouse => {
                "Umgebaute Lagerhalle mit Doppelreihen: 16 Stellplätze, 2 Arbeitstische, noch weniger Staub."
            }
            Environment::Hall => {
                "Das große Datacenter mit Doppelboden und Kaltgang: 24 Stellplätze, beste Kühlung, kaum Staub."
            }
        }
    }

    /// Nächste Stufe (`None` = schon das Datacenter).
    pub fn next(self) -> Option<Self> {
        match self {
            Environment::Basement => Some(Environment::ServerRoom),
            Environment::ServerRoom => Some(Environment::Warehouse),
            Environment::Warehouse => Some(Environment::Hall),
            Environment::Hall => None,
        }
    }

    /// Mindestlevel und Umzugskosten (€) für den Einzug in diesen Raum.
    pub fn move_in(self) -> Option<(u32, f64)> {
        match self {
            Environment::Basement => None,
            Environment::ServerRoom => Some((5, 8_000.0)),
            Environment::Warehouse => Some((8, 60_000.0)),
            Environment::Hall => Some((12, 400_000.0)),
        }
    }

    /// Stellplätze für Racks.
    pub fn spots(self) -> Vec<FloorSpot> {
        match self {
            Environment::Basement => basement_spots(),
            Environment::ServerRoom => double_row_spots(5, -1.8, -2.85, -0.35),
            Environment::Warehouse => double_row_spots(8, -3.15, -4.85, -2.35),
            Environment::Hall => hall_spots(),
        }
    }

    /// Arbeitstische.
    pub fn benches(self) -> Vec<FloorSpot> {
        let bench = |x: f32, z: f32, yaw: f32| FloorSpot { position: Vec3::new(x, 0.0, z), yaw };
        match self {
            Environment::Basement => vec![bench(0.95, -2.4, 0.0)],
            Environment::ServerRoom => {
                vec![bench(-3.6, 3.05, std::f32::consts::PI), bench(-2.1, 3.05, std::f32::consts::PI)]
            }
            Environment::Warehouse => {
                vec![bench(-6.4, 5.05, std::f32::consts::PI), bench(-4.9, 5.05, std::f32::consts::PI)]
            }
            Environment::Hall => vec![bench(-4.6, 4.7, 0.0), bench(-3.1, 4.7, 0.0)],
        }
    }

    /// Kamera direkt nach dem Einzug.
    pub fn default_camera(self) -> Transform {
        let (eye, target) = match self {
            Environment::Basement => (Vec3::new(-0.2, 1.6, 0.5), Vec3::new(-0.3, 0.75, -2.4)),
            Environment::ServerRoom => (Vec3::new(0.5, 1.65, 1.6), Vec3::new(-0.5, 1.0, -2.0)),
            Environment::Warehouse => (Vec3::new(1.0, 1.7, 3.0), Vec3::new(-0.5, 1.0, -3.5)),
            Environment::Hall => (Vec3::new(1.5, 1.75, 1.0), Vec3::new(-1.5, 1.0, -5.0)),
        };
        Transform::from_translation(eye).looking_at(target, Vec3::Y)
    }
}

/// Ein Stellplatz auf dem Boden, auf den ein Rack gestellt werden kann.
#[derive(Debug, Clone, Copy)]
pub struct FloorSpot {
    pub position: Vec3,
    /// Drehung um die Hochachse; 0 = Rack-Front zeigt nach +Z.
    pub yaw: f32,
}

impl FloorSpot {
    pub fn transform(&self) -> Transform {
        Transform::from_translation(self.position).with_rotation(Quat::from_rotation_y(self.yaw))
    }
}

/// Ein konkretes Hardware-Teil mit eigener ID und eigenem Zustand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemInstance {
    pub uid: u64,
    pub kind: ItemKind,
    pub condition: Condition,
}

/// Ein in einen Einschub verbautes Gerät samt Belegung seiner Unter-Steckplätze
/// (nur Server haben welche: CPUs, DIMMs, Laufwerke).
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub item: ItemInstance,
    pub slots: Vec<Option<ItemInstance>>,
}

impl Installed {
    pub fn new(item: ItemInstance) -> Self {
        Self {
            item,
            slots: vec![None; item.kind.slot_count()],
        }
    }

    /// Gerät mit bereits bekannter Slot-Belegung (z. B. beim Umstecken eines Servers).
    pub fn with_slots(item: ItemInstance, mut slots: Vec<Option<ItemInstance>>) -> Self {
        slots.resize(item.kind.slot_count(), None);
        Self { item, slots }
    }
}

/// Ein aufgestelltes Rack samt Belegung seiner Einschübe.
#[derive(Debug, Clone)]
pub struct PlacedRack {
    pub rack: ItemInstance,
    pub bays: Vec<Option<Installed>>,
}

impl PlacedRack {
    pub fn new(rack: ItemInstance) -> Self {
        let bay_count = rack.kind.rack().map_or(0, |r| r.bays);
        Self {
            rack,
            bays: vec![None; bay_count],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bays.iter().all(Option::is_none)
    }
}

/// Offset der Stellplatz-Nummern für Arbeitstische (Racks haben kleine Nummern); die
/// Stromversorgung und die Kühlung arbeiten pro "Stellplatz".
pub const TABLE_SPOT_BASE: usize = 10_000;

/// Wo ein Rackserver-Gehäuse steckt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChassisLoc {
    /// Einschub `bay` im Rack auf Stellplatz `spot`.
    Rack { spot: usize, bay: usize },
    /// Auf dem Arbeitstisch `table`.
    Table { table: usize },
}

impl ChassisLoc {
    /// Stellplatz-Nummer für Strom/Kühlung (Tische haben eigene Nummern).
    pub fn spot(self) -> usize {
        match self {
            ChassisLoc::Rack { spot, .. } => spot,
            ChassisLoc::Table { table } => TABLE_SPOT_BASE + table,
        }
    }
}

#[cfg(test)]
fn assert_chassis_compatible(installed: &Installed) {
    use super::catalog::{BOARD_FIRST, check_slot_compat};
    let board = installed.slots.get(BOARD_FIRST).copied().flatten().map(|b| b.kind);
    for (i, part) in installed.slots.iter().enumerate() {
        if let Some(part) = part {
            check_slot_compat(board, i, part.kind)
                .expect("Startausstattung muss kompatibel sein");
        }
    }
}

#[cfg(test)]
#[test]
fn starter_server_parts_are_compatible() {
    let session = SessionData::new_tycoon();
    for rack in session.racks.iter().flatten() {
        for installed in rack.bays.iter().flatten() {
            assert_chassis_compatible(installed);
        }
    }
}

/// Stromkabel von einem Netzteil zu einem Verbraucher (beide über ihre Item-ID referenziert,
/// damit Kabel beim Umstecken eindeutig bleiben).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CableLink {
    pub psu: u64,
    pub device: u64,
}

/// Zeitplan für Stromausfälle.
#[derive(Debug, Clone)]
pub struct OutageState {
    /// Sekunden bis zum nächsten Ausfall.
    pub next_in_s: f32,
    /// Restdauer des laufenden Ausfalls (0 = Strom da).
    pub remaining_s: f32,
}

impl OutageState {
    pub fn active(&self) -> bool {
        self.remaining_s > 0.0
    }
}

impl Default for OutageState {
    fn default() -> Self {
        Self {
            next_in_s: 240.0,
            remaining_s: 0.0,
        }
    }
}

/// Kompletter Zustand eines Spielmodus.
#[derive(Debug, Clone)]
pub struct SessionData {
    pub wallet: Wallet,
    /// Nicht verbaute Teile (nur Tycoon; im Free-Build kommt alles direkt aus dem Katalog).
    pub inventory: Vec<ItemInstance>,
    pub environment: Environment,
    pub spots: Vec<FloorSpot>,
    /// Pro Stellplatz (gleicher Index wie `spots`) ein optionales Rack.
    pub racks: Vec<Option<PlacedRack>>,
    /// Arbeitstische (Position/Ausrichtung) …
    pub benches: Vec<FloorSpot>,
    /// … und das Gehäuse, das gerade darauf liegt (gleicher Index wie `benches`).
    pub tables: Vec<Option<Installed>>,
    /// Höchste im Shop freigeschaltete Stufe.
    pub max_tier: u8,
    /// Lasttest aktiv (alle GPUs auf 100 %)? Bis Phase 3 die Auftrags-Simulation kommt.
    pub stress_test: bool,
    /// Letzte Kameraposition, damit man beim Fortsetzen dort weiterspielt.
    pub camera: Transform,
    /// Stromkabel Netzteil → Verbraucher.
    pub cables: Vec<CableLink>,
    /// Auftragsbrett (nur im Tycoon-Modus aktiv).
    pub jobs: JobBoard,
    /// Vermietung von Serverkapazität (nur Tycoon).
    pub hosting: HostingBoard,
    /// Spielzeit in Stunden seit Spielbeginn.
    pub clock_hours: f64,
    /// Summe aller Auftragseinnahmen (bestimmt die Freischaltstufe).
    pub total_earned: f64,
    /// Summe aller Stromkosten.
    pub total_power_cost: f64,
    /// Verschleiß, Ausfälle und Stromausfälle simulieren (Tycoon: immer; Free-Build: F4).
    pub failures_enabled: bool,
    pub outage: OutageState,
    pub rng: Rng,
    /// Gebrauchtmarkt (Kleinanzeigen, nur Tycoon).
    pub classifieds: super::classifieds::Classifieds,
    /// Gekaufte Upgrades (nur Tycoon).
    pub upgrades: super::progress::Upgrades,
    /// Zuletzt gemeldetes Level (für die Level-Up-Meldung, wird nicht gespeichert).
    pub announced_level: u32,
    next_uid: u64,
}

impl SessionData {
    pub(super) fn next_uid(&self) -> u64 {
        self.next_uid
    }

    pub(super) fn set_next_uid(&mut self, value: u64) {
        self.next_uid = value;
    }

    /// Erzeugt ein neues Teil mit eindeutiger ID innerhalb dieses Spielstands.
    pub fn new_item(&mut self, kind: ItemKind, condition: Condition) -> ItemInstance {
        self.next_uid += 1;
        ItemInstance {
            uid: self.next_uid,
            kind,
            condition,
        }
    }

    /// Gehäuse an einem Ort (Rack-Einschub oder Tisch).
    pub fn chassis(&self, loc: ChassisLoc) -> Option<&Installed> {
        match loc {
            ChassisLoc::Rack { spot, bay } => self.racks.get(spot)?.as_ref()?.bays.get(bay)?.as_ref(),
            ChassisLoc::Table { table } => self.tables.get(table)?.as_ref(),
        }
    }

    pub fn chassis_mut(&mut self, loc: ChassisLoc) -> Option<&mut Installed> {
        match loc {
            ChassisLoc::Rack { spot, bay } => {
                self.racks.get_mut(spot)?.as_mut()?.bays.get_mut(bay)?.as_mut()
            }
            ChassisLoc::Table { table } => self.tables.get_mut(table)?.as_mut(),
        }
    }

    /// Mainboard-Typ, der aktuell im Gehäuse steckt.
    pub fn board_of(&self, loc: ChassisLoc) -> Option<ItemKind> {
        self.chassis(loc)?
            .slots
            .get(super::catalog::BOARD_FIRST)
            .copied()
            .flatten()
            .map(|b| b.kind)
    }

    /// Sucht ein verbautes Teil (Rack, Einschub-Gerät oder Gehäuse-Bauteil) über seine ID.
    pub fn find_installed_mut(&mut self, uid: u64) -> Option<&mut ItemInstance> {
        for installed in self.tables.iter_mut().flatten() {
            if installed.item.uid == uid {
                return Some(&mut installed.item);
            }
            if let Some(part) = installed.slots.iter_mut().flatten().find(|p| p.uid == uid) {
                return Some(part);
            }
        }
        for rack in self.racks.iter_mut().flatten() {
            if rack.rack.uid == uid {
                return Some(&mut rack.rack);
            }
            for installed in rack.bays.iter_mut().flatten() {
                if installed.item.uid == uid {
                    return Some(&mut installed.item);
                }
                if let Some(part) = installed.slots.iter_mut().flatten().find(|p| p.uid == uid) {
                    return Some(part);
                }
            }
        }
        None
    }

    /// Entfernt alle Kabel, die an diesem Teil hängen. Gibt die Anzahl zurück.
    pub fn remove_cables_of(&mut self, uid: u64) -> usize {
        let before = self.cables.len();
        self.cables.retain(|c| c.psu != uid && c.device != uid);
        before - self.cables.len()
    }

    /// Entfernt ein Teil anhand seiner ID aus dem Inventar.
    pub fn take_from_inventory(&mut self, uid: u64) -> Option<ItemInstance> {
        let index = self.inventory.iter().position(|item| item.uid == uid)?;
        Some(self.inventory.remove(index))
    }

    /// Zieht in einen größeren Raum um: Racks und Tische behalten ihren Index (und damit ihre
    /// Reihenfolge), Kabel hängen an Teile-IDs und bleiben erhalten.
    pub fn move_to(&mut self, env: Environment) {
        let spots = env.spots();
        let benches = env.benches();
        self.racks.resize(spots.len().max(self.racks.len()), None);
        self.tables.resize(benches.len().max(self.tables.len()), None);
        self.spots = spots;
        self.benches = benches;
        self.environment = env;
        self.camera = env.default_camera();
    }

    /// Kauft den Umzug in die nächste Stufe (Level und Geld müssen stimmen).
    pub fn buy_move(&mut self, level: u32) -> Result<Environment, String> {
        let target = self.environment.next().ok_or("Du bist schon im größten Rechenzentrum.")?;
        let (min_level, cost) = target.move_in().ok_or("Hier ist kein Umzug möglich.")?;
        if level < min_level {
            return Err(format!("{} braucht Level {min_level} (du bist Level {level}).", target.label()));
        }
        if !self.wallet.try_spend(cost) {
            return Err("Nicht genug Geld für den Umzug.".to_string());
        }
        self.move_to(target);
        Ok(target)
    }

    /// Startzustand Tycoon: dunkler Keller, ein rostiges Regal, verstaubte Gebraucht-Hardware.
    pub fn new_tycoon() -> Self {
        let spots = basement_spots();
        let mut session = Self {
            wallet: Wallet::limited(750.0),
            inventory: Vec::new(),
            environment: Environment::Basement,
            racks: vec![None; spots.len()],
            spots,
            benches: vec![FloorSpot {
                position: Vec3::new(0.95, 0.0, -2.4),
                yaw: 0.0,
            }],
            tables: vec![None],
            max_tier: 1,
            stress_test: false,
            // Blick auf Rack (links) und Arbeitstisch (rechts).
            camera: Transform::from_xyz(-0.2, 1.6, 0.5)
                .looking_at(Vec3::new(-0.3, 0.75, -2.4), Vec3::Y),
            cables: Vec::new(),
            jobs: JobBoard::default(),
            hosting: HostingBoard::default(),
            clock_hours: 8.0,
            total_earned: 0.0,
            total_power_cost: 0.0,
            failures_enabled: true,
            outage: OutageState::default(),
            rng: Rng::new(0x5eed_7c00),
            classifieds: Default::default(),
            upgrades: Default::default(),
            announced_level: 1,
            next_uid: 0,
        };

        let used = |dust: f32, wear: f32| Condition::used(dust, wear);
        let id = ItemKind::by_id;

        // Rostiges Regal mit einem alten 3U-Server: Dual-Xeon-Board (eine CPU, zwei Riegel,
        // eine HDD) und einer stark verstaubten Grafikkarte – aber ohne Netzteil.
        let rack = session.new_item(id("rack_rusty"), used(0.6, 0.8));
        let mut placed = PlacedRack::new(rack);

        let chassis = session.new_item(id("chassis_generic_3u"), used(0.8, 0.7));
        let mut server = Installed::new(chassis);
        server.slots[BOARD_FIRST] = Some(session.new_item(id("mb_x9dri"), used(0.8, 0.6)));
        server.slots[CPU_FIRST] = Some(session.new_item(id("cpu_e5_2670"), used(0.7, 0.5)));
        server.slots[DIMM_FIRST] = Some(session.new_item(id("ram_ddr3_8"), used(0.6, 0.4)));
        server.slots[DIMM_FIRST + 1] = Some(session.new_item(id("ram_ddr3_8"), used(0.6, 0.4)));
        server.slots[DRIVE_FIRST] = Some(session.new_item(id("hdd_barracuda_1"), used(0.7, 0.7)));
        server.slots[GPU_FIRST] = Some(session.new_item(id("gpu_750ti"), used(0.9, 0.65)));
        placed.bays[0] = Some(server);
        session.racks[1] = Some(placed);

        // Kram aus dem Karton: ein zweites Gehäuse samt Teilen zum Selberbauen am Tisch.
        let boxed = [
            (id("chassis_generic_3u"), used(0.5, 0.4)),
            (id("mb_x9dri"), used(0.5, 0.4)),
            (id("cpu_e5_2670"), used(0.4, 0.4)),
            (id("ram_ddr3_8"), used(0.3, 0.3)),
            (id("ram_ddr3_8"), used(0.3, 0.3)),
            (id("gpu_970"), used(0.7, 0.5)),
            (id("psu_cx450"), used(0.5, 0.6)),
            (id("net_gs108"), used(0.4, 0.3)),
            (id("cool_generic_3u"), used(0.5, 0.3)),
        ];
        for (kind, condition) in boxed {
            let item = session.new_item(kind, condition);
            session.inventory.push(item);
        }
        session
    }

    /// Startzustand Free-Build: leere Halle mit einem modernen Rack, unbegrenztes Budget.
    pub fn new_free_build() -> Self {
        let spots = hall_spots();
        let mut session = Self {
            wallet: Wallet::unlimited(),
            inventory: Vec::new(),
            environment: Environment::Hall,
            racks: vec![None; spots.len()],
            spots,
            benches: vec![
                FloorSpot {
                    position: Vec3::new(-4.6, 0.0, 4.7),
                    yaw: 0.0,
                },
                FloorSpot {
                    position: Vec3::new(-3.1, 0.0, 4.7),
                    yaw: 0.0,
                },
            ],
            tables: vec![None, None],
            max_tier: u8::MAX,
            stress_test: false,
            cables: Vec::new(),
            jobs: JobBoard::default(),
            hosting: HostingBoard::default(),
            clock_hours: 8.0,
            total_earned: 0.0,
            total_power_cost: 0.0,
            // Sandbox: Ausfälle standardmäßig aus (per F4 zuschaltbar).
            failures_enabled: false,
            outage: OutageState::default(),
            rng: Rng::new(0xf4ee_b111),
            camera: Transform::from_xyz(1.5, 1.75, 1.0)
                .looking_at(Vec3::new(-1.5, 1.0, -5.0), Vec3::Y),
            classifieds: Default::default(),
            upgrades: Default::default(),
            announced_level: 1,
            next_uid: 0,
        };
        let rack = session.new_item(ItemKind::by_id("rack_apc_sx42"), Condition::NEW);
        session.racks[3] = Some(PlacedRack::new(rack));
        session
    }
}

/// Drei Stellplätze an der Rückwand des Kellers.
fn basement_spots() -> Vec<FloorSpot> {
    [-2.6, -1.6, -0.6]
        .into_iter()
        .map(|x| FloorSpot {
            position: Vec3::new(x, 0.0, -2.35),
            yaw: 0.0,
        })
        .collect()
}

/// Zwei gegenüberliegende Rack-Reihen (Kaltgang dazwischen): die hintere schaut nach +Z, die
/// vordere nach -Z. `per_row` Racks je Reihe im Abstand von 0,9 m ab `x0`.
fn double_row_spots(per_row: usize, x0: f32, z_back: f32, z_front: f32) -> Vec<FloorSpot> {
    [(z_back, 0.0), (z_front, std::f32::consts::PI)]
        .into_iter()
        .flat_map(|(z, yaw)| {
            (0..per_row).map(move |i| FloorSpot {
                position: Vec3::new(x0 + i as f32 * 0.9, 0.0, z),
                yaw,
            })
        })
        .collect()
}

/// 3 Reihen × 8 Racks in der Halle; die mittlere Reihe ist gedreht (Kalt-/Warmgang-Prinzip).
fn hall_spots() -> Vec<FloorSpot> {
    let mut spots = Vec::new();
    for (z, yaw) in [(-6.0, 0.0), (-2.6, std::f32::consts::PI), (2.2, 0.0)] {
        for i in 0..8 {
            spots.push(FloorSpot {
                position: Vec3::new(-5.25 + i as f32 * 0.75, 0.0, z),
                yaw,
            });
        }
    }
    spots
}

/// Spielstand des Tycoon-Modus. `None` = noch nie gestartet.
#[derive(Resource, Default)]
pub struct TycoonSave(pub Option<SessionData>);

/// Spielstand des Free-Build-Modus. `None` = noch nie gestartet.
#[derive(Resource, Default)]
pub struct FreeBuildSave(pub Option<SessionData>);

/// Zugriff auf den Spielstand des **aktuell aktiven** Modus.
///
/// Im Hauptmenü liefert er `None`. So kann ein gemeinsames Bau-System nie versehentlich
/// den Spielstand des anderen Modus verändern.
#[derive(SystemParam)]
pub struct ActiveSession<'w> {
    state: Res<'w, State<AppState>>,
    tycoon: ResMut<'w, TycoonSave>,
    free_build: ResMut<'w, FreeBuildSave>,
}

impl ActiveSession<'_> {
    pub fn get(&self) -> Option<&SessionData> {
        match self.state.get() {
            AppState::TycoonMode => self.tycoon.0.as_ref(),
            AppState::FreeBuildMode => self.free_build.0.as_ref(),
            AppState::MainMenu => None,
        }
    }

    /// Schreibzugriff; im Zuschauermodus (fremder Spielstand) gibt es keinen.
    pub fn get_mut(&mut self) -> Option<&mut SessionData> {
        if crate::persistence::spectating() {
            return None;
        }
        match self.state.get() {
            AppState::TycoonMode => self.tycoon.0.as_mut(),
            AppState::FreeBuildMode => self.free_build.0.as_mut(),
            AppState::MainMenu => None,
        }
    }

    /// Aktiver Modus (nur sinnvoll im Spiel).
    pub fn state(&self) -> AppState {
        *self.state.get()
    }

    pub fn is_tycoon(&self) -> bool {
        self.state() == AppState::TycoonMode
    }

    /// Aktuelles Spielerlevel (Free-Build: höchstes Level, dort ist alles offen).
    pub fn level(&self) -> u32 {
        match (self.is_tycoon(), self.get()) {
            (true, Some(data)) => super::progress::level_for_earnings(data.total_earned),
            _ => super::progress::MAX_LEVEL,
        }
    }

    /// `Some(Meldung)`, wenn die Funktion im Tycoon-Modus noch gesperrt ist.
    pub fn locked(&self, feature: super::progress::Feature) -> Option<String> {
        let level = self.level();
        (level < feature.required_level()).then(|| feature.locked_message(level))
    }
}

/// Legt den Spielstand beim ersten Betreten eines Modus an.
pub fn ensure_tycoon_session(mut save: ResMut<TycoonSave>) {
    save.0.get_or_insert_with(SessionData::new_tycoon);
}

pub fn ensure_free_build_session(mut save: ResMut<FreeBuildSave>) {
    save.0.get_or_insert_with(SessionData::new_free_build);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_independent() {
        let tycoon = SessionData::new_tycoon();
        let free = SessionData::new_free_build();
        assert!(!tycoon.wallet.is_unlimited());
        assert!(free.wallet.is_unlimited());
        assert_eq!(tycoon.environment, Environment::Basement);
        assert_eq!(free.environment, Environment::Hall);
        assert!(free.inventory.is_empty());
        assert!(!tycoon.inventory.is_empty());
    }

    #[test]
    fn moving_keeps_racks_and_checks_level_and_money() {
        let mut s = SessionData::new_tycoon();
        let rack_uid = s.racks[1].as_ref().map(|r| r.rack.uid).expect("Startrack");
        assert!(s.buy_move(1).is_err());
        assert!(s.buy_move(5).is_err(), "zu wenig Geld");
        s.wallet = Wallet::limited(10_000.0);
        assert_eq!(s.buy_move(5), Ok(Environment::ServerRoom));
        assert_eq!(s.wallet.balance(), 2_000.0);
        assert_eq!(s.spots.len(), 10);
        assert_eq!(s.racks.len(), 10);
        assert_eq!(s.benches.len(), 2);
        assert_eq!(s.tables.len(), 2);
        assert_eq!(s.racks[1].as_ref().map(|r| r.rack.uid), Some(rack_uid));
        s.wallet = Wallet::limited(1e7);
        assert_eq!(s.buy_move(8), Ok(Environment::Warehouse));
        assert_eq!(s.spots.len(), 16);
        assert_eq!(s.buy_move(12), Ok(Environment::Hall));
        assert_eq!(s.spots.len(), 24);
        assert!(s.buy_move(20).is_err());
    }

    #[test]
    fn uids_are_unique() {
        let mut s = SessionData::new_tycoon();
        let kind = ItemKind::by_id("gpu_970");
        let a = s.new_item(kind, Condition::NEW);
        let b = s.new_item(kind, Condition::NEW);
        assert_ne!(a.uid, b.uid);
        assert!(s.take_from_inventory(a.uid).is_none());
    }
}
