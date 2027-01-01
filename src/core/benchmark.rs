//! Benchmark: Ein 20-sekündiger Volllasttest über das ganze Rechenzentrum. Gemessen werden
//! Rechenleistung, Stromverbrauch und Temperatur; daraus entsteht eine Gesamtpunktzahl, die
//! mit der Bestmarke verglichen wird (Bestmarke steht im Spielerprofil).

use bevy::prelude::*;

use super::power::PowerGrid;
use super::thermal::{ForcedLoad, Telemetry};

/// Dauer eines Durchlaufs (Echtzeit-Sekunden).
pub const DURATION_S: f32 = 20.0;

/// Ergebnis eines Durchlaufs.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchResult {
    pub cpu_score: u32,
    pub ram_score: u32,
    pub gpu_score: u32,
    pub storage_score: u32,
    pub total: u32,
    pub avg_tflops: f32,
    pub peak_tflops: f32,
    pub avg_power_w: f32,
    pub max_temp_c: f32,
    /// GFLOPS pro Watt.
    pub efficiency: f32,
    /// Leistung lag deutlich unter der Spitze (Hitze/Strom/Defekte).
    pub throttled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Accumulator {
    elapsed: f32,
    samples: u32,
    tflops: f64,
    peak: f64,
    power: f64,
    max_temp: f32,
    cores: u32,
    threads: u32,
    ram_gb: u32,
    storage_tb: f32,
}

#[derive(Debug, Clone, Default)]
pub enum BenchPhase {
    #[default]
    Idle,
    Running(Accumulator),
}

#[derive(Resource, Default, Debug)]
pub struct Benchmark {
    pub phase: BenchPhase,
    pub last: Option<BenchResult>,
    /// Ein Durchlauf ist gerade fertig geworden (das Profil prüft daraufhin die Bestmarke).
    pub finished: bool,
    /// Das letzte Ergebnis ist die beste Punktzahl des Profils.
    pub record: bool,
}

impl Benchmark {
    pub fn is_running(&self) -> bool {
        matches!(self.phase, BenchPhase::Running(_))
    }

    /// Fortschritt 0..1 des laufenden Durchlaufs.
    pub fn progress(&self) -> f32 {
        match &self.phase {
            BenchPhase::Running(a) => (a.elapsed / DURATION_S).clamp(0.0, 1.0),
            BenchPhase::Idle => 0.0,
        }
    }

    pub fn start(&mut self) {
        if !self.is_running() {
            self.phase = BenchPhase::Running(Accumulator::default());
            self.finished = false;
            self.record = false;
        }
    }

    pub fn cancel(&mut self) {
        self.phase = BenchPhase::Idle;
    }
}

/// Punktzahlen aus den Mittelwerten (reine Funktion → testbar).
pub fn score(acc: &Accumulator) -> BenchResult {
    let n = acc.samples.max(1) as f64;
    let avg_tflops = (acc.tflops / n) as f32;
    let peak = (acc.peak / n) as f32;
    let avg_power = (acc.power / n) as f32;
    // Gewichtung so gewählt, dass ein Starter-Keller bei einigen Dutzend Punkten liegt und die
    // volle Halle bei einigen Hunderttausend.
    let cpu_score = (acc.threads as f32 * 1.5 + acc.cores as f32).round() as u32;
    let ram_score = acc.ram_gb / 8;
    let gpu_score = avg_tflops.round() as u32;
    let storage_score = (acc.storage_tb * 2.0).round() as u32;
    let total = cpu_score + ram_score + gpu_score + storage_score;
    BenchResult {
        cpu_score,
        ram_score,
        gpu_score,
        storage_score,
        total,
        avg_tflops,
        peak_tflops: peak,
        avg_power_w: avg_power,
        max_temp_c: acc.max_temp,
        efficiency: if avg_power > 1.0 { avg_tflops * 1000.0 / avg_power } else { 0.0 },
        throttled: peak > 0.01 && avg_tflops < peak * 0.9,
    }
}

/// Sammelt während des Durchlaufs Messwerte und wertet am Ende aus.
pub fn run_benchmark(
    time: Res<Time>,
    telemetry: Res<Telemetry>,
    grid: Res<PowerGrid>,
    mut forced: ResMut<ForcedLoad>,
    mut bench: ResMut<Benchmark>,
) {
    let Benchmark { phase, last, finished, .. } = &mut *bench;
    let BenchPhase::Running(acc) = phase else {
        if forced.0 {
            forced.0 = false;
        }
        return;
    };
    if !forced.0 {
        forced.0 = true;
    }
    acc.elapsed += time.delta_secs();
    // Die ersten Sekunden dienen dem Hochfahren (Last, Lüfter, Temperatur) und zählen nicht.
    if acc.elapsed > 4.0 {
        acc.samples += 1;
        acc.tflops += f64::from(telemetry.tflops);
        acc.peak += f64::from(telemetry.peak_tflops);
        acc.power += f64::from(grid.wall_w);
        acc.max_temp = acc.max_temp.max(telemetry.max_temp_c);
        acc.cores = telemetry.cores;
        acc.threads = telemetry.threads;
        acc.ram_gb = telemetry.ram_gb;
        acc.storage_tb = telemetry.storage_tb;
    }
    if acc.elapsed >= DURATION_S {
        let result = score(acc);
        *last = Some(result);
        *finished = true;
        *phase = BenchPhase::Idle;
        forced.0 = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_hardware_scores_higher_and_throttling_is_detected() {
        let small = Accumulator {
            samples: 10,
            tflops: 10.0,
            peak: 10.0,
            power: 4_000.0,
            max_temp: 60.0,
            cores: 8,
            threads: 16,
            ram_gb: 16,
            storage_tb: 1.0,
            ..default()
        };
        let big = Accumulator {
            samples: 10,
            tflops: 800.0,
            peak: 1_000.0,
            power: 30_000.0,
            max_temp: 82.0,
            cores: 128,
            threads: 256,
            ram_gb: 1024,
            storage_tb: 60.0,
            ..default()
        };
        let (a, b) = (score(&small), score(&big));
        assert!(b.total > a.total);
        assert!(!a.throttled && b.throttled);
        assert!(a.efficiency > 0.0);
        assert_eq!(score(&Accumulator::default()).total, 0);
    }
}
