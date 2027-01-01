//! Bauen & Interaktion: Kamera, Sockets/Snapping, Drag-and-Drop, Welt-Aufbau.
//! (Dynamische Kabel-Splines folgen in Phase 3 als `cables`-Modul.)

pub mod cables;
pub mod camera;
pub mod carry;
pub mod maintenance;
pub mod placement;
pub mod sandbox;
pub mod tray;
pub mod world;

use bevy::prelude::*;

use crate::core::SessionSetup;
use crate::{AppState, InGame};
use placement::{Ghost, Held, HoverTarget};

pub struct BuildingPlugin;

/// Reihenfolge der Bau-Systeme pro Frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum BuildSet {
    /// Eingaben lesen, die Kamera bewegen.
    Camera,
    /// Anvisierten Socket bestimmen.
    Hover,
    /// Einbauen / Ausbauen / Greifen.
    Act,
    /// Vorschau und Hervorhebungen.
    Visualize,
}

impl Plugin for BuildingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((cables::CablePlugin, sandbox::SandboxPlugin))
            .init_resource::<maintenance::SyncTimer>()
            .init_resource::<maintenance::CleanTool>()
            .init_resource::<carry::CarryOrigin>()
            .init_resource::<carry::CarryPose>()
            .init_resource::<carry::Carried>()
            .init_resource::<Held>()
            .init_resource::<HoverTarget>()
            .init_resource::<Ghost>()
            .configure_sets(
                Update,
                (
                    BuildSet::Camera,
                    BuildSet::Hover,
                    BuildSet::Act,
                    BuildSet::Visualize,
                )
                    .chain()
                    .run_if(in_state(InGame)),
            )
            // Zuschauermodus (fremder Spielstand): nur Kamera und Anzeige, keine Bau-Aktionen.
            .configure_sets(
                Update,
                BuildSet::Act.run_if(|| !crate::persistence::spectating()),
            )
            // Welt aus dem jeweiligen Spielstand aufbauen (nach dessen Anlage).
            .add_systems(
                OnEnter(AppState::TycoonMode),
                world::spawn_world.after(SessionSetup),
            )
            .add_systems(
                OnEnter(AppState::FreeBuildMode),
                world::spawn_world.after(SessionSetup),
            )
            .add_systems(
                OnExit(AppState::TycoonMode),
                (world::store_camera_tycoon, placement::clear_held_tycoon),
            )
            .add_systems(
                OnExit(AppState::FreeBuildMode),
                (world::store_camera_free_build, placement::clear_held_free_build),
            )
            .add_systems(OnExit(InGame), camera::release_cursor)
            .add_systems(
                Update,
                (
                    (camera::toggle_mouse_look, camera::move_camera)
                        .chain()
                        .in_set(BuildSet::Camera),
                    placement::update_hover.in_set(BuildSet::Hover),
                    (
                        placement::handle_build_input,
                        placement::toggle_stress_test,
                        placement::toggle_failures,
                        tray::toggle_tray,
                        maintenance::clean_hovered,
                        (maintenance::switch_clean_tool, maintenance::use_clean_tool).chain(),
                    )
                        .in_set(BuildSet::Act),
                    (maintenance::sync_conditions, maintenance::refresh_visuals)
                        .chain()
                        .after(crate::core::SimSet::Business)
                        .run_if(in_state(InGame)),
                    // Auszüge zuerst bewegen, damit die Vorschau an der neuen Position sitzt.
                    (
                        maintenance::animate_puffs,
                        tray::animate_trays,
                        tray::update_interior_visibility,
                        world::animate_drop_in,
                        carry::update_carried,
                        placement::update_ghost,
                    )
                        .chain()
                        .in_set(BuildSet::Visualize),
                ),
            );
    }
}
