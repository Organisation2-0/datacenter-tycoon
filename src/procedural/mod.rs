//! Prozedurale Inhalte: Meshes (Racks, GPUs, Netzteile, Räume), Texturen und Materialien.
//! Es werden **keine externen 3D-Dateien** verwendet.

pub mod cable_mesh;
pub mod devices;
pub mod environment;
pub mod envmap;
pub mod gpu;
pub mod item_mesh;
pub mod materials;
pub mod mesh_builder;
pub mod psu;
pub mod rack;
pub mod server;
pub mod textures;
pub mod visuals;

use bevy::asset::embedded_asset;
use bevy::prelude::*;

use crate::InGame;
use materials::{WearMaterial, WearMaterialCache};
use visuals::MeshCache;

pub struct ProceduralPlugin;

impl Plugin for ProceduralPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/wear.wesl");
        app.add_plugins((MaterialPlugin::<WearMaterial>::default(), envmap::EnvMapPlugin))
            .init_resource::<MeshCache>()
            .init_resource::<WearMaterialCache>()
            .add_systems(Startup, materials::create_material_library)
            .add_systems(
                Update,
                (visuals::spin_fans, visuals::update_status_leds, visuals::update_alarm_leds)
                    // Auch im Hauptmenü: dort läuft die Vorschau-Halle.
                    .run_if(in_state(InGame).or_else(in_state(crate::AppState::MainMenu))),
            );
    }
}
