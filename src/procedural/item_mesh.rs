//! Gemeinsames Ergebnisformat aller Hardware-Generatoren.
//!
//! Jeder Generator liefert eine Liste von Teil-Meshes samt *Materialrolle*. Erst beim
//! Spawnen wird die Rolle auf ein konkretes Material abgebildet – für die echte Darstellung
//! (inkl. Staub/Verschleiß je Exemplar) oder einheitlich grün/rot für die Geister-Vorschau.

use bevy::prelude::*;

use super::materials::LibMat;
use super::mesh_builder::MeshBuilder;
use crate::core::catalog::Rgb;

/// Welche Art Material ein Teil bekommt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PartMat {
    /// Lackiertes/metallisches Teil mit Staub- & Verschleiß-Shader (zustandsabhängig).
    Wear {
        color: Rgb,
        metallic: f32,
        roughness: f32,
    },
    /// Festes Material aus der Bibliothek (Platine, Gold, Kunststoff, LEDs, ...).
    Lib(LibMat),
    /// Temperaturabhängige Status-LED (nur GPUs).
    StatusLed,
}

impl PartMat {
    pub const fn wear(color: Rgb, metallic: f32, roughness: f32) -> Self {
        PartMat::Wear {
            color,
            metallic,
            roughness,
        }
    }
}

/// Ein drehbarer Lüfterrotor (Achse = lokale Y-Achse des Rotors).
#[derive(Debug, Clone)]
pub struct FanMount {
    pub mesh: Handle<Mesh>,
    /// Lage des Rotors; die Drehung erfolgt zusätzlich um dessen lokale Y-Achse.
    pub transform: Transform,
}

/// Alle Meshes eines Hardware-Modells (pro Modell einmal erzeugt und geteilt).
#[derive(Debug, Clone, Default)]
pub struct ItemMeshes {
    pub parts: Vec<(Handle<Mesh>, PartMat)>,
    /// Feindetails (Kühlrippen, Heatpipes): werden je nach Detailgrad in der Ferne ausgeblendet.
    pub detail_parts: Vec<(Handle<Mesh>, PartMat)>,
    pub fans: Vec<FanMount>,
    /// Bounding-Box-Größe (x = Breite/Länge, y = Höhe, z = Tiefe). Ursprung: Mitte unten.
    pub size: Vec3,
}

/// Hilfsstruktur zum Sammeln mehrerer [`MeshBuilder`] je Materialrolle.
#[derive(Default)]
pub struct PartsBuilder {
    groups: Vec<(PartMat, MeshBuilder)>,
    detail_groups: Vec<(PartMat, MeshBuilder)>,
}

impl PartsBuilder {
    /// Liefert den Builder für eine Materialrolle (legt ihn bei Bedarf an).
    pub fn mat(&mut self, mat: PartMat) -> &mut MeshBuilder {
        if let Some(i) = self.groups.iter().position(|(m, _)| *m == mat) {
            return &mut self.groups[i].1;
        }
        self.groups.push((mat, MeshBuilder::new()));
        &mut self.groups.last_mut().expect("gerade eingefügt").1
    }

    /// Wie [`PartsBuilder::mat`], aber für Feindetails (siehe [`ItemMeshes::detail_parts`]).
    pub fn detail(&mut self, mat: PartMat) -> &mut MeshBuilder {
        if let Some(i) = self.detail_groups.iter().position(|(m, _)| *m == mat) {
            return &mut self.detail_groups[i].1;
        }
        self.detail_groups.push((mat, MeshBuilder::new()));
        &mut self.detail_groups.last_mut().expect("gerade eingefügt").1
    }

    pub fn finish(self, meshes: &mut Assets<Mesh>, fans: Vec<FanMount>, size: Vec3) -> ItemMeshes {
        ItemMeshes {
            parts: self
                .groups
                .into_iter()
                .map(|(mat, builder)| (meshes.add(builder.build()), mat))
                .collect(),
            detail_parts: self
                .detail_groups
                .into_iter()
                .map(|(mat, builder)| (meshes.add(builder.build()), mat))
                .collect(),
            fans,
            size,
        }
    }
}
