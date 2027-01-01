//! Hardware-Dynamik: Auslastung, Leistungsaufnahme, Temperatur, Lüfter, Verschleiß, Ausfälle.
//!
//! GPUs integrieren ein thermisches RC-Modell:
//!
//! ```text
//! dT/dt = (T_ambient + P · R_th − T) / τ
//! ```
//!
//! mit Leistungsaufnahme `P`, Wärmewiderstand `R_th` (abhängig von Lüfterdrehzahl, Staub,
//! Verschleiß und Lüftereinschüben im selben Rack) und Zeitkonstante `τ`.
//! Ist die Ausfall-Simulation aktiv, wachsen Verschleiß (Last × Hitze) und Staub (Lüfter
//! ziehen Staub an), und Karten können ausfallen.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::catalog::{GpuSpec, ItemKind};
use super::economy::electricity_cost_per_game_hour;
use super::power::{ChassisOf, DeviceSpot, HostedBy, Notice, PowerDraw, PowerGrid, PowerState, ServerHost};
use super::session::{ActiveSession, Environment};
use super::wear::Condition;

/// Von der Auftragslage bestimmte Ziel-Auslastung der Rechenwerke (0..1).
#[derive(Resource, Debug, Clone, Copy)]
pub struct ComputeDemand {
    pub utilization: f32,
}

impl Default for ComputeDemand {
    fn default() -> Self {
        Self { utilization: IDLE_LOAD }
    }
}

/// Erzwingt Volllast auf allen Rechenwerken (läuft während eines Benchmarks).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct ForcedLoad(pub bool);

/// Server, auf dem gerade eine VM läuft (dessen CPUs werden zusätzlich belastet).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct VmLoad {
    pub host: Option<Entity>,
}

/// CPU-Last eines VM-Hosts (die VM selbst braucht Rechenzeit).
const VM_HOST_LOAD: f32 = 0.6;

/// Leerlauf-Auslastung (Betriebssystem, Treiber, Monitoring).
pub const IDLE_LOAD: f32 = 0.06;

/// Laufzeitzustand einer verbauten GPU.
#[derive(Component, Debug, Clone)]
pub struct GpuRuntime {
    pub kind: ItemKind,
    pub condition: Condition,
    /// Auslastung 0..1.
    pub load: f32,
    pub temp_c: f32,
    pub fan_rpm: f32,
    /// Bekommt Strom.
    pub powered: bool,
    /// Rechnet (Strom + Host-Server im Rack).
    pub computing: bool,
    /// Individuelle Phase für leicht unterschiedliche Leerlauf-Last.
    pub phase: f32,
}

impl GpuRuntime {
    pub fn new(kind: ItemKind, condition: Condition, ambient_c: f32, phase: f32) -> Self {
        Self {
            kind,
            condition,
            load: 0.0,
            temp_c: ambient_c,
            fan_rpm: 0.0,
            powered: false,
            computing: false,
            phase,
        }
    }

    fn spec(&self) -> &'static GpuSpec {
        self.kind.gpu().expect("GpuRuntime nur für GPUs")
    }

    /// Aktuelle Leistungsaufnahme in Watt.
    pub fn power_w(&self) -> f32 {
        if self.powered {
            self.spec().tdp_w * (0.10 + 0.90 * self.load)
        } else {
            0.0
        }
    }

    /// Spitzenleistung inkl. thermischer Drosselung (0, wenn die Karte nicht rechnet).
    pub fn peak_tflops(&self) -> f32 {
        if self.computing {
            self.spec().tflops * self.throttle_factor()
        } else {
            0.0
        }
    }

    /// Tatsächlich gelieferte Rechenleistung (skaliert mit der Auslastung).
    pub fn tflops(&self) -> f32 {
        self.peak_tflops() * self.load
    }

    /// Thermisches Throttling ab 83 °C, bei 95 °C nur noch halbe Leistung.
    pub fn throttle_factor(&self) -> f32 {
        1.0 - 0.5 * ((self.temp_c - 83.0) / 12.0).clamp(0.0, 1.0)
    }
}

/// Laufzeitzustand einer verbauten CPU.
#[derive(Component, Debug, Clone)]
pub struct CpuRuntime {
    pub kind: ItemKind,
    pub load: f32,
    pub powered: bool,
    pub computing: bool,
}

impl CpuRuntime {
    pub fn new(kind: ItemKind) -> Self {
        Self {
            kind,
            load: 0.0,
            powered: false,
            computing: false,
        }
    }

    pub fn power_w(&self) -> f32 {
        match self.kind.spec() {
            super::catalog::Spec::Cpu(c) if self.powered => c.tdp_w * (0.20 + 0.80 * self.load),
            _ => 0.0,
        }
    }

    pub fn peak_tflops(&self) -> f32 {
        if self.computing {
            self.kind.peak_tflops()
        } else {
            0.0
        }
    }

    pub fn tflops(&self) -> f32 {
        self.peak_tflops() * self.load
    }
}

/// Teil mit konstantem Verbrauch (Mainboard, RAM, Laufwerke, Switches, Lüfter), solange es
/// Strom bekommt.
#[derive(Component, Debug, Clone)]
pub struct StaticPower(pub f32);

/// Beitrag eines Teils zu den Ressourcen (Kerne, RAM, Speicher), die später an VMs gehen.
#[derive(Component, Debug, Clone, Default)]
pub struct ResourceContribution {
    pub cores: u32,
    pub threads: u32,
    pub ram_gb: u32,
    pub storage_tb: f32,
}

/// Lüftereinschub: verbessert den Luftstrom aller GPUs im selben Rack.
#[derive(Component, Debug, Clone)]
pub struct CoolingUnit {
    pub airflow_bonus: f32,
    pub fan_rpm: f32,
}

/// Aggregierte Werte des aktiven Spielstands für das HUD.
#[derive(Resource, Debug, Default, Clone)]
pub struct Telemetry {
    pub gpu_count: usize,
    pub broken_gpus: usize,
    /// Tatsächlich gelieferte Rechenleistung.
    pub tflops: f32,
    /// Verfügbare Spitzenleistung (alle rechnenden GPUs/CPUs).
    pub peak_tflops: f32,
    pub max_temp_c: f32,
    pub ambient_c: f32,
    pub cores: u32,
    pub threads: u32,
    pub ram_gb: u32,
    pub storage_tb: f32,
    /// Stromkosten pro Spielstunde (€).
    pub cost_per_hour: f64,
}

pub fn ambient_temperature(env: Environment) -> f32 {
    match env {
        // Stickiger Keller ohne Lüftung.
        Environment::Basement => 24.0,
        Environment::ServerRoom => 22.0,
        Environment::Warehouse => 21.0,
        // Klimatisierte Halle (Kaltgang).
        Environment::Hall => 20.0,
    }
}

/// Staubanflug pro Sekunde bei voller Lüfterdrehzahl.
fn dust_rate(env: Environment) -> f32 {
    match env {
        Environment::Basement => 1.4e-4,
        Environment::ServerRoom => 6.0e-5,
        Environment::Warehouse => 3.0e-5,
        Environment::Hall => 1.5e-5,
    }
}

/// Basis-Wärmewiderstand (K/W) bei voller Lüfterdrehzahl, Aktivkühler.
const R_TH_ACTIVE: f32 = 0.16;
/// Passive Datacenter-Karten hängen am Luftstrom des Racks und kühlen etwas schlechter.
const R_TH_PASSIVE: f32 = 0.19;
/// Thermische Zeitkonstante (s).
const TAU_S: f32 = 6.0;
const MAX_FAN_RPM: f32 = 3200.0;
const IDLE_FAN_RPM: f32 = 900.0;
/// Maximal anrechenbarer Kühlungsbonus pro Rack.
const MAX_RACK_COOLING: f32 = 0.5;

fn approach(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    current + (target - current) * (dt * rate).min(1.0)
}

/// Ziel-Auslastung: Lasttest > Aufträge > Leerlauf (mit leichtem Rauschen).
fn target_load(stress: bool, demand: f32, t: f32, phase: f32) -> f32 {
    if stress {
        1.0
    } else {
        (demand + 0.02 * (t * 0.4 + phase).sin()).clamp(0.0, 1.0)
    }
}

/// Server, Switches, RAM, Laufwerke, Lüfter: Verbrauch nur mit Strom.
pub fn update_static_draws(
    mut devices: Query<(&StaticPower, &PowerState, &mut PowerDraw), Without<HostedBy>>,
    mut parts: Query<(&StaticPower, &HostedBy, &mut PowerDraw), Without<PowerState>>,
    hosts: Query<&PowerState>,
) {
    for (watts, state, mut draw) in &mut devices {
        draw.0 = if state.powered() { watts.0 } else { 0.0 };
    }
    for (watts, host, mut draw) in &mut parts {
        let powered = hosts.get(host.0).is_ok_and(|s| s.powered());
        draw.0 = if powered { watts.0 } else { 0.0 };
    }
}

/// Lüftereinschübe drehen mit der Last hoch.
pub fn simulate_cooling_units(
    time: Res<Time>,
    demand: Res<ComputeDemand>,
    forced: Res<ForcedLoad>,
    session: ActiveSession,
    mut units: Query<(&mut CoolingUnit, &PowerState)>,
) {
    let Some(data) = session.get() else { return };
    let dt = time.delta_secs().min(0.1);
    let load = if data.stress_test || forced.0 { 1.0 } else { demand.utilization };
    for (mut unit, state) in &mut units {
        let target = if state.powered() {
            1_000.0 + 1_800.0 * load
        } else {
            0.0
        };
        unit.fan_rpm = approach(unit.fan_rpm, target, 1.5, dt);
    }
}

pub fn simulate_cpus(
    time: Res<Time>,
    demand: Res<ComputeDemand>,
    forced: Res<ForcedLoad>,
    vm_load: Res<VmLoad>,
    session: ActiveSession,
    servers: Query<(&PowerState, &ServerHost)>,
    mut cpus: Query<(&mut CpuRuntime, &HostedBy, &mut PowerDraw)>,
) {
    let Some(data) = session.get() else { return };
    let dt = time.delta_secs().min(0.1);
    for (mut cpu, host, mut draw) in &mut cpus {
        let (powered, ready) = servers
            .get(host.0)
            .map(|(state, h)| (state.powered(), h.ready))
            .unwrap_or((false, false));
        cpu.powered = powered;
        cpu.computing = ready;
        let mut target = if ready {
            target_load(data.stress_test || forced.0, demand.utilization, time.elapsed_secs(), 1.3)
        } else if powered {
            IDLE_LOAD
        } else {
            0.0
        };
        if ready && vm_load.host == Some(host.0) {
            target = target.max(VM_HOST_LOAD);
        }
        cpu.load = approach(cpu.load, target, 2.0, dt);
        draw.0 = cpu.power_w();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn simulate_gpus(
    time: Res<Time>,
    demand: Res<ComputeDemand>,
    forced: Res<ForcedLoad>,
    grid: Res<PowerGrid>,
    mut session: ActiveSession,
    cooling: Query<(&CoolingUnit, &DeviceSpot, &PowerState)>,
    mut gpus: Query<(&mut GpuRuntime, &DeviceSpot, &ChassisOf, &PowerState, &mut PowerDraw, &Name)>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(data) = session.get_mut() else { return };
    let dt = time.delta_secs().min(0.1);
    let t = time.elapsed_secs();
    let ambient = ambient_temperature(data.environment);
    let dust_per_s = dust_rate(data.environment);

    // Kühlungsbonus je Rack (nur laufende Lüftereinschübe).
    let mut rack_cooling: HashMap<usize, f32> = HashMap::default();
    for (unit, spot, state) in &cooling {
        if state.powered() {
            *rack_cooling.entry(spot.0).or_default() += unit.airflow_bonus;
        }
    }

    for (mut gpu, spot, chassis, state, mut draw, name) in &mut gpus {
        gpu.powered = state.powered() && !gpu.condition.broken;
        gpu.computing = gpu.powered && grid.hosts.contains(&chassis.0);

        let target = if gpu.computing {
            target_load(data.stress_test || forced.0, demand.utilization, t, gpu.phase)
        } else if gpu.powered {
            IDLE_LOAD * 0.5
        } else {
            0.0
        };
        gpu.load = approach(gpu.load, target, 1.5, dt);

        // Lüfterkurve: 40 °C → Leerlauf, 80 °C → Maximum.
        let fans = gpu.spec().fans;
        let curve = ((gpu.temp_c - 40.0) / 40.0).clamp(0.0, 1.0);
        let max_rpm = MAX_FAN_RPM * gpu.condition.fan_rpm_factor();
        let target_rpm = if fans == 0 || !gpu.powered {
            0.0
        } else {
            IDLE_FAN_RPM + (max_rpm - IDLE_FAN_RPM) * curve * curve.sqrt()
        };
        gpu.fan_rpm = approach(gpu.fan_rpm, target_rpm, 2.0, dt);

        // Wärmewiderstand: langsame Lüfter kühlen schlechter; Staub und Verschleiß isolieren;
        // Lüftereinschübe im Rack verbessern den Luftstrom.
        let base = if fans == 0 {
            R_TH_PASSIVE
        } else {
            let airflow = (gpu.fan_rpm / MAX_FAN_RPM).clamp(0.2, 1.0);
            R_TH_ACTIVE * (1.6 - 0.6 * airflow)
        };
        let rack_bonus = rack_cooling
            .get(&spot.0)
            .copied()
            .unwrap_or(0.0)
            .min(MAX_RACK_COOLING);
        let r_th = base * gpu.condition.thermal_penalty() * (1.0 - rack_bonus);
        let equilibrium = ambient + gpu.power_w() * r_th;
        gpu.temp_c += (equilibrium - gpu.temp_c) * (dt / TAU_S);
        draw.0 = gpu.power_w();

        // --- Verschleiß, Staub, Ausfall ---------------------------------------------------
        if data.failures_enabled && gpu.powered {
            let heat = ((gpu.temp_c - 60.0).max(0.0) / 15.0).exp();
            gpu.condition.wear = (gpu.condition.wear + 2.0e-5 * gpu.load * heat * dt).min(1.0);
            let suction = if fans == 0 { 0.5 } else { gpu.fan_rpm / MAX_FAN_RPM };
            gpu.condition.dust = (gpu.condition.dust + dust_per_s * suction * dt).min(1.0);

            let p_fail = gpu.condition.failure_rate(gpu.temp_c) * dt;
            if data.rng.chance(p_fail) {
                gpu.condition.broken = true;
                gpu.powered = false;
                gpu.computing = false;
                notices.write(Notice(format!(
                    "{} ist ausgefallen ({:.0} °C, Verschleiß {:.0} %)!",
                    name.as_str(),
                    gpu.temp_c,
                    gpu.condition.wear * 100.0
                )));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_telemetry(
    session: ActiveSession,
    grid: Res<PowerGrid>,
    gpus: Query<&GpuRuntime>,
    cpus: Query<&CpuRuntime>,
    resources: Query<(&ResourceContribution, &HostedBy)>,
    hosts: Query<&PowerState>,
    mut telemetry: ResMut<Telemetry>,
) {
    let ambient = session
        .get()
        .map(|s| ambient_temperature(s.environment))
        .unwrap_or(20.0);

    let mut next = Telemetry {
        ambient_c: ambient,
        max_temp_c: ambient,
        cost_per_hour: electricity_cost_per_game_hour(grid.wall_w as f64)
            * session.get().map_or(1.0, |s| s.upgrades.power_factor()),
        ..default()
    };
    for gpu in &gpus {
        next.gpu_count += 1;
        if gpu.condition.broken {
            next.broken_gpus += 1;
        }
        next.tflops += gpu.tflops();
        next.peak_tflops += gpu.peak_tflops();
        next.max_temp_c = next.max_temp_c.max(gpu.temp_c);
    }
    for cpu in &cpus {
        next.tflops += cpu.tflops();
        next.peak_tflops += cpu.peak_tflops();
    }
    // Ressourcen zählen nur, wenn ihr Server läuft.
    for (r, host) in &resources {
        if hosts.get(host.0).is_ok_and(|s| s.powered()) {
            next.cores += r.cores;
            next.threads += r.threads;
            next.ram_gb += r.ram_gb;
            next.storage_tb += r.storage_tb;
        }
    }
    *telemetry = next;
}
