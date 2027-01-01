//! # Datacenter Tycoon
//!
//! 3D-Tycoon- und Hardware-Bausimulation in 100 % Rust mit der Bevy Engine.
//!
//! * **Tycoon-Modus:** Start im Keller mit rostigem Rack und verstaubten Gebraucht-GPUs.
//! * **Free-Build-Modus:** Sandbox mit unbegrenztem Budget und komplettem Hardware-Katalog.
//!
//! Beide Modi sind über [`AppState`] strikt getrennt und besitzen jeweils einen eigenen
//! Spielstand (`TycoonSave` bzw. `FreeBuildSave`, siehe [`core::session`]).
//!
//! Modul-Überblick:
//! * [`core`]       – Hardware-Katalog, Wirtschaft, Strom/Hitze-Telemetrie, Verschleiß, Spielstände
//! * [`building`]   – Kamera, Sockets/Snapping, Drag-and-Drop-Platzierung, Spawning der Welt
//! * [`procedural`] – Prozedurale Meshes, Texturen und der Staub-/Verschleiß-Shader
//! * [`vm`]         – (Phase 4) QEMU/VNC-Anbindung, aktuell nur ISO-Auswahl-Zustand
//! * [`ui`]         – Hauptmenü, HUD, Katalog-/Inventar-Drawer
//! * [`graphics`]   – Kamera-Setup und Kantenglättung (MSAA/SMAA, optional DLSS)

#![allow(clippy::type_complexity)] // Bevy-Abfragen mit Filtern sind von Natur aus verschachtelt.
#![allow(clippy::too_many_arguments)] // Bevy-Systeme bekommen ihre Daten als Parameter.

mod building;
mod core;
mod graphics;
mod controls;
mod discord;
mod google_login;
mod display;
mod multiplayer;
mod trailer;
mod music;
mod updater;
mod pcbench;
mod net;
mod persistence;
mod procedural;
mod ui;
mod vm;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};

/// Haupt-Zustandsmaschine des Spiels.
///
/// `TycoonMode` und `FreeBuildMode` sind bewusst zwei getrennte Zustände (keine Sub-States
/// eines gemeinsamen "InGame"), damit Spawning, Despawning und Spielstände pro Modus
/// isoliert bleiben. Für Systeme, die in beiden Modi laufen sollen, gibt es den
/// berechneten Zustand [`InGame`].
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    MainMenu,
    TycoonMode,
    FreeBuildMode,
}

impl AppState {
    /// Ist dies einer der beiden spielbaren Modi?
    pub fn is_in_game(self) -> bool {
        matches!(self, AppState::TycoonMode | AppState::FreeBuildMode)
    }
}

/// Berechneter Zustand: existiert genau dann, wenn einer der beiden Spielmodi aktiv ist.
/// Gemeinsame Systeme (Kamera, Bauen, Simulation, HUD) laufen mit `in_state(InGame)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InGame;

impl ComputedStates for InGame {
    type SourceStates = AppState;

    // Kein erneutes OnEnter, solange wir im Spiel bleiben.
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(sources: AppState) -> Option<Self> {
        sources.is_in_game().then_some(InGame)
    }
}

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Datacenter Tycoon".into(),
                    resolution: WindowResolution::new(1600, 900),
                    present_mode: PresentMode::AutoVsync,
                    ..default()
                }),
                ..default()
            }),
        )
        // Hardware-Raytracing (Bevy Solari): lädt sich nur, wenn die GPU es unterstützt.
        .add_plugins(bevy::solari::SolariPlugins)
        .add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::EntityCountDiagnosticsPlugin::default(),
        ))
        .init_state::<AppState>()
        .add_computed_state::<InGame>()
        .add_plugins((
            graphics::GraphicsPlugin,
            core::CorePlugin,
            persistence::PersistencePlugin,
            net::NetPlugin,
            multiplayer::MultiplayerPlugin,
            updater::UpdaterPlugin,
            controls::ControlsPlugin,
            discord::DiscordPlugin,
            music::MusicPlugin,
            display::DisplayPlugin,
            pcbench::PcBenchPlugin,
            procedural::ProceduralPlugin,
            building::BuildingPlugin,
            vm::VmPlugin,
            ui::UiPlugin,
        ))
        .add_plugins(trailer::TrailerPlugin)
        .run();
}
