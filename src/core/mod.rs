//! Spiellogik ohne Darstellung: Katalog, Wirtschaft, Strom, Hitze, Verschleiß, Aufträge,
//! Spielstände.

pub mod backend;
pub mod benchmark;
pub mod business;
pub mod classifieds;
pub mod catalog;
pub mod economy;
pub mod hosting;
pub mod jobs;
pub mod power;
pub mod progress;
pub mod profile;
pub mod rng;
pub mod savefile;
pub mod session;
pub mod thermal;
pub mod wear;

use bevy::prelude::*;

use crate::{AppState, InGame};
use session::{FreeBuildSave, TycoonSave};

pub struct CorePlugin;

/// Reihenfolge der Simulation pro Frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    /// Leistungsaufnahme und Temperaturen der Geräte.
    Devices,
    /// Stromnetz (Kabel, Netzteile, USV, Ausfälle) auf Basis der aktuellen Lasten.
    Power,
    /// Telemetrie, Aufträge, Stromrechnung.
    Business,
}

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TycoonSave>()
            .init_resource::<FreeBuildSave>()
            .init_resource::<power::PowerGrid>()
            .init_resource::<thermal::ComputeDemand>()
            .init_resource::<thermal::Telemetry>()
            .init_resource::<thermal::ForcedLoad>()
            .init_resource::<benchmark::Benchmark>()
            .init_resource::<thermal::VmLoad>()
            .add_message::<power::Notice>()
            .configure_sets(
                Update,
                (SimSet::Devices, SimSet::Power, SimSet::Business)
                    .chain()
                    .run_if(in_state(InGame)),
            )
            .add_systems(
                Update,
                (
                    (
                        thermal::update_static_draws,
                        thermal::simulate_cooling_units,
                        thermal::simulate_cpus,
                        thermal::simulate_gpus,
                    )
                        .chain()
                        .in_set(SimSet::Devices),
                    power::update_power.in_set(SimSet::Power),
                    (
                        thermal::update_telemetry,
                        business::run_jobs,
                        business::advance_clock_and_bill,
                        benchmark::run_benchmark,
                    )
                        .chain()
                        .in_set(SimSet::Business),
                ),
            )
            .add_systems(OnExit(InGame), |mut bench: ResMut<benchmark::Benchmark>, mut forced: ResMut<thermal::ForcedLoad>| {
                bench.cancel();
                forced.0 = false;
            })
            // Spielstand anlegen, *bevor* die Welt daraus gebaut wird (siehe building::world).
            .add_systems(
                OnEnter(AppState::TycoonMode),
                session::ensure_tycoon_session.in_set(SessionSetup),
            )
            .add_systems(
                OnEnter(AppState::FreeBuildMode),
                session::ensure_free_build_session.in_set(SessionSetup),
            );
    }
}

/// System-Set: Spielstand ist nach diesem Set garantiert vorhanden.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionSetup;
