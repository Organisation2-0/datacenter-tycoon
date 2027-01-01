//! Stromnetz: Netzteile, Kabel, Überlastschutz, USV-Puffer und Stromausfälle.
//!
//! Regeln:
//! * Server, GPUs, Switches und Lüftereinschübe brauchen ein **Stromkabel** zu einem Netzteil.
//!   CPUs, RAM und Laufwerke hängen an ihrem Server.
//! * Jedes Netzteil hat begrenzte Anschlüsse und Leistung. Übersteigt die Last die Kapazität,
//!   schaltet der Überlastschutz das Netzteil für einige Sekunden ab.
//! * GPUs rechnen nur, wenn im selben Rack ein laufender **Host-Server** (mind. 1 CPU + 1 RAM)
//!   steckt. Aufträge brauchen außerdem **Netzwerk** (ein Switch mit Strom).
//! * Bei einem **Stromausfall** laufen nur Racks weiter, deren USV die Last tragen kann.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

use super::session::ActiveSession;
use super::thermal::{CpuRuntime, GpuRuntime, ResourceContribution};

/// Kurzmeldung aus der Simulation (die UI zeigt sie als Toast an).
#[derive(Message, Debug, Clone)]
pub struct Notice(pub String);

/// Item-ID eines verbauten Teils (Verknüpfung zu Kabeln und Spielstand).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemUid(pub u64);

/// Stellplatz (Rack) eines verbauten Teils.
#[derive(Component, Debug, Clone, Copy)]
pub struct DeviceSpot(pub usize);

/// Bauteil (Mainboard/CPU/RAM/Laufwerk) wird vom Gehäuse `0` versorgt.
#[derive(Component, Debug, Clone, Copy)]
pub struct HostedBy(pub Entity);

/// Bauteil (Netzteil, GPU, ...) steckt im Gehäuse `0`.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChassisOf(pub Entity);

/// Rack-Gerät ohne eigenes Netzteil (Switch, Lüftereinschub): wird über die Rack-Steckdosenleiste
/// versorgt und läuft, solange das Rack Strom hat.
#[derive(Component, Debug)]
pub struct RackPowered;

/// Aktuelle Leistungsaufnahme (DC-Watt) eines Teils; von der Simulation geschrieben.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PowerDraw(pub f32);

/// Markiert Netzwerkgeräte.
#[derive(Component, Debug)]
pub struct NetworkDevice;

/// Zustand eines Server-Mainboards als Host für GPUs.
#[derive(Component, Debug, Default)]
pub struct ServerHost {
    pub cpus: u32,
    pub ram_gb: u32,
    pub ready: bool,
}

/// Verbautes Netzteil.
#[derive(Component, Debug, Clone)]
pub struct PsuRuntime {
    pub capacity_w: f32,
    pub efficiency: f32,
    pub ports: usize,
    pub ports_used: usize,
    /// Aktuelle DC-Last.
    pub load_w: f32,
    /// > 0: Überlastschutz hat ausgelöst (Restzeit in s).
    pub tripped_s: f32,
}

impl PsuRuntime {
    pub fn new(capacity_w: f32, efficiency: f32, ports: usize) -> Self {
        Self {
            capacity_w,
            efficiency,
            ports,
            ports_used: 0,
            load_w: 0.0,
            tripped_s: 0.0,
        }
    }
}

/// Verbaute USV: puffert bei Stromausfall alle Netzteile im selben Rack.
#[derive(Component, Debug, Clone)]
pub struct UpsRuntime {
    pub capacity_w: f32,
}

/// Warum ein Verbraucher (nicht) läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceStatus {
    #[default]
    NoCable,
    Running,
    /// Läuft, rechnet aber nicht (GPU ohne Host-Server im Rack).
    NoHost,
    /// Server läuft, aber CPU oder RAM fehlt.
    MissingParts,
    Overload,
    Outage,
    Broken,
}

impl DeviceStatus {
    pub fn label(self) -> &'static str {
        match self {
            DeviceStatus::NoCable => "Kein Strom – Kabel vom Netzteil fehlt (K)",
            DeviceStatus::Running => "Läuft",
            DeviceStatus::NoHost => "Wartet – das Gehäuse braucht Mainboard, CPU und RAM (und Strom)",
            DeviceStatus::MissingParts => "Bootet nicht – mindestens 1 CPU und 1 RAM-Riegel nötig",
            DeviceStatus::Overload => "Aus – Netzteil überlastet (Überlastschutz)",
            DeviceStatus::Outage => "Aus – Stromausfall (keine ausreichende USV)",
            DeviceStatus::Broken => "DEFEKT – ausbauen und reparieren",
        }
    }

    /// Bekommt das Gerät Strom?
    pub fn powered(self) -> bool {
        matches!(
            self,
            DeviceStatus::Running | DeviceStatus::NoHost | DeviceStatus::MissingParts
        )
    }
}

/// Zustand eines Verbrauchers mit eigenem Stromkabel.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct PowerState {
    pub status: DeviceStatus,
}

impl PowerState {
    pub fn powered(&self) -> bool {
        self.status.powered()
    }
}

/// Zusammenfassung des Stromnetzes für Simulation und HUD.
#[derive(Resource, Debug, Default)]
pub struct PowerGrid {
    pub outage: bool,
    pub network_ok: bool,
    /// Gehäuse mit einsatzbereitem Host (laufendes Mainboard + CPU + RAM).
    pub hosts: HashSet<Entity>,
    pub dc_w: f32,
    pub wall_w: f32,
    pub psu_capacity_w: f32,
    pub overloaded_psus: usize,
    /// Verbraucher ohne Kabel.
    pub uncabled_devices: usize,
}

/// Maximale Kabellänge (m).
pub const MAX_CABLE_LENGTH: f32 = 3.0;
const TRIP_COOLDOWN_S: f32 = 8.0;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_power(
    time: Res<Time>,
    mut session: ActiveSession,
    mut psus: Query<(&ItemUid, &DeviceSpot, &Name, &mut PsuRuntime)>,
    mut consumers: Query<(
        Entity,
        &ItemUid,
        &DeviceSpot,
        &mut PowerState,
        Option<&GpuRuntime>,
        Option<&mut ServerHost>,
        Has<NetworkDevice>,
        Has<RackPowered>,
        Option<&ChassisOf>,
    )>,
    draws: Query<&PowerDraw>,
    hosted: Query<(
        &HostedBy,
        &PowerDraw,
        Option<&CpuRuntime>,
        Option<&ResourceContribution>,
    )>,
    ups: Query<(&DeviceSpot, &UpsRuntime)>,
    mut grid: ResMut<PowerGrid>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(data) = session.get_mut() else { return };
    let dt = time.delta_secs().min(0.1);

    // --- Stromausfälle --------------------------------------------------------------------
    if data.failures_enabled {
        let was_active = data.outage.active();
        if was_active {
            data.outage.remaining_s = (data.outage.remaining_s - dt).max(0.0);
            if !data.outage.active() {
                notices.write(Notice("Strom ist wieder da.".into()));
            }
        } else {
            data.outage.next_in_s -= dt;
            if data.outage.next_in_s <= 0.0 {
                data.outage.remaining_s = data.rng.range(10.0, 25.0);
                data.outage.next_in_s = data.rng.range(180.0, 360.0);
                notices.write(Notice(
                    "STROMAUSFALL! Nur Racks mit ausreichender USV laufen weiter.".into(),
                ));
            }
        }
    } else {
        data.outage.remaining_s = 0.0;
    }
    let outage = data.outage.active();

    // --- Lasten aufsummieren (Server + eingesteckte Bauteile) ------------------------------
    let mut hosted_load: HashMap<Entity, f32> = HashMap::default();
    let mut host_parts: HashMap<Entity, (u32, u32)> = HashMap::default();
    for (host, draw, cpu, resources) in &hosted {
        *hosted_load.entry(host.0).or_default() += draw.0;
        let entry = host_parts.entry(host.0).or_default();
        if cpu.is_some() {
            entry.0 += 1;
        }
        if let Some(r) = resources {
            entry.1 += r.ram_gb;
        }
    }

    let mut consumer_load: HashMap<u64, f32> = HashMap::default();
    for (entity, uid, ..) in &consumers {
        let own = draws.get(entity).map(|d| d.0).unwrap_or(0.0);
        let parts = hosted_load.get(&entity).copied().unwrap_or(0.0);
        consumer_load.insert(uid.0, own + parts);
    }

    // --- Netzteile: Last, Anschlüsse, Überlastschutz ----------------------------------------
    let mut psu_of_device: HashMap<u64, u64> = HashMap::default();
    let mut psu_load: HashMap<u64, (f32, usize)> = HashMap::default();
    for cable in &data.cables {
        psu_of_device.insert(cable.device, cable.psu);
        let entry = psu_load.entry(cable.psu).or_default();
        entry.0 += consumer_load.get(&cable.device).copied().unwrap_or(0.0);
        entry.1 += 1;
    }

    let mut psu_ok: HashMap<u64, (bool, usize)> = HashMap::default();
    let mut wall_by_spot: HashMap<usize, f32> = HashMap::default();
    let mut next_grid = PowerGrid {
        outage,
        ..default()
    };
    for (uid, spot, name, mut psu) in &mut psus {
        let (load, ports) = psu_load.get(&uid.0).copied().unwrap_or((0.0, 0));
        psu.ports_used = ports;
        psu.tripped_s = (psu.tripped_s - dt).max(0.0);
        if psu.tripped_s <= 0.0 && load > psu.capacity_w {
            psu.tripped_s = TRIP_COOLDOWN_S;
            notices.write(Notice(format!(
                "{} überlastet ({:.0} W von {:.0} W) – Überlastschutz hat abgeschaltet!",
                name.as_str(),
                load,
                psu.capacity_w
            )));
        }
        let running = psu.tripped_s <= 0.0;
        psu.load_w = if running { load } else { 0.0 };
        if !running {
            next_grid.overloaded_psus += 1;
        }
        next_grid.psu_capacity_w += psu.capacity_w;
        next_grid.dc_w += psu.load_w;
        *wall_by_spot.entry(spot.0).or_default() += psu.load_w / psu.efficiency.max(0.5);
        psu_ok.insert(uid.0, (running, spot.0));
    }

    // Rack-Geräte (Switch, Lüfter) hängen an der Rack-Steckdosenleiste: ihr Verbrauch zählt
    // direkt zur Netzlast des Racks.
    for (entity, _, spot, _, _, _, _, rack_powered, _) in &consumers {
        if rack_powered {
            let watts = draws.get(entity).map(|d| d.0).unwrap_or(0.0);
            *wall_by_spot.entry(spot.0).or_default() += watts;
            next_grid.dc_w += watts;
        }
    }

    // USV-Puffer pro Rack.
    let mut ups_capacity: HashMap<usize, f32> = HashMap::default();
    for (spot, u) in &ups {
        *ups_capacity.entry(spot.0).or_default() += u.capacity_w;
    }
    let backed = |spot: usize| {
        let need = wall_by_spot.get(&spot).copied().unwrap_or(0.0);
        ups_capacity.get(&spot).is_some_and(|cap| *cap >= need)
    };

    // --- Verbraucher: Status bestimmen ----------------------------------------------------
    for (entity, uid, spot, mut state, gpu, server, _network, rack_powered, _) in &mut consumers {
        let status = if gpu.is_some_and(|g| g.condition.broken) {
            DeviceStatus::Broken
        } else if rack_powered {
            if outage && !backed(spot.0) {
                DeviceStatus::Outage
            } else {
                DeviceStatus::Running
            }
        } else if let Some(psu_uid) = psu_of_device.get(&uid.0) {
            match psu_ok.get(psu_uid) {
                None => DeviceStatus::NoCable,
                Some((false, _)) => DeviceStatus::Overload,
                Some((true, psu_spot)) if outage && !backed(*psu_spot) => DeviceStatus::Outage,
                Some(_) => DeviceStatus::Running,
            }
        } else {
            DeviceStatus::NoCable
        };
        state.status = status;

        if let Some(mut host) = server {
            let (cpus, ram_gb) = host_parts.get(&entity).copied().unwrap_or((0, 0));
            host.cpus = cpus;
            host.ram_gb = ram_gb;
            host.ready = status.powered() && cpus > 0 && ram_gb > 0;
            if status.powered() && !host.ready {
                state.status = DeviceStatus::MissingParts;
            }
        }
    }

    // Hosts und Netzwerk erst nach dem ersten Durchlauf bekannt.
    for (entity, _, _, state, gpu, server, network, _, _) in &consumers {
        if server.is_some_and(|h| h.ready) {
            next_grid.hosts.insert(entity);
        }
        if network && state.powered() {
            next_grid.network_ok = true;
        }
        if state.status == DeviceStatus::NoCable && gpu.is_none_or(|g| !g.condition.broken) {
            next_grid.uncabled_devices += 1;
        }
    }
    for (_, _, _, mut state, gpu, _, _, _, chassis) in &mut consumers {
        let host_ready = chassis.is_some_and(|c| next_grid.hosts.contains(&c.0));
        if gpu.is_some() && state.status == DeviceStatus::Running && !host_ready {
            state.status = DeviceStatus::NoHost;
        }
    }

    next_grid.wall_w = wall_by_spot.values().sum();
    *grid = next_grid;
}
