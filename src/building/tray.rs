//! Server-Auszüge: Wie in echten Rechenzentren laufen Rackserver auf Teleskopschienen und lassen
//! sich nach vorne aus dem Rack ziehen, damit man von oben an CPUs, RAM und Laufwerke kommt.
//!
//! * **E** auf einen Server (oder einen seiner Steckplätze) → herausziehen / einschieben
//! * Hält der Spieler ein Bauteil (CPU, RAM, GPU, Netzteil …) in der Hand oder ist der Kabel-
//!   Modus aktiv, fahren alle Server automatisch aus.

use bevy::prelude::*;

use super::placement::{Held, HoverTarget};
use super::world::Socket;
use crate::core::catalog::Mount;
use crate::procedural::materials::MaterialLibrary;

/// So weit (m) fährt ein Server aus – genug, dass CPUs und DIMMs vor der Rack-Front liegen.
const EXTEND_DISTANCE: f32 = 0.56;
/// Halbe Tiefe des Servergehäuses (Schienen beginnen an dessen Rückseite).
const SERVER_HALF_DEPTH: f32 = 0.30;

/// Auszugszustand eines Servers.
#[derive(Component, Debug)]
pub struct ServerTray {
    /// Z-Position im eingeschobenen Zustand (relativ zum Einschub-Socket).
    pub base_z: f32,
    /// Vom Spieler per E herausgezogen.
    pub manual: bool,
    /// Aktueller Auszug in Metern (animiert).
    pub offset: f32,
    /// Geschwindigkeit der Animation (je größer, desto schneller; ~3 = gemächliches Einschieben).
    pub speed: f32,
}

/// Server in einem geschlossenen Schrank: Das Innenleben (Steckplatz-Bauteile) ist nur
/// sichtbar, solange er ausgefahren ist – eingeschoben sieht man nur die Front. Spart im
/// vollen Rechenzentrum über 80 % der gezeichneten Teile.
#[derive(Component)]
pub struct ClosedRackServer;

/// Blendet das Innenleben eingeschobener Server in geschlossenen Schränken aus.
#[allow(clippy::type_complexity)]
pub fn update_interior_visibility(
    trays: Query<(&ServerTray, &Children), (With<ClosedRackServer>, Changed<ServerTray>)>,
    mut slots: Query<(&Socket, &mut Visibility)>,
) {
    for (tray, children) in &trays {
        let wanted = if tray.offset > 0.005 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for child in children.iter() {
            let Ok((socket, mut visibility)) = slots.get_mut(child) else {
                continue;
            };
            if matches!(socket.kind, super::world::SocketKind::Slot { .. }) && *visibility != wanted {
                *visibility = wanted;
            }
        }
    }
}

/// Teleskopschiene (Kind des Servers), wird mit dem Auszug gestreckt.
#[derive(Component)]
pub struct TrayRail;

/// Hängt dem Server zwei Teleskopschienen an.
pub fn spawn_tray_rails(commands: &mut Commands, library: &MaterialLibrary, meshes: &mut Assets<Mesh>, server: Entity) {
    let rail = meshes.add(Cuboid::new(0.006, 0.018, 1.0));
    for x in [-0.224, 0.224] {
        commands.spawn((
            Mesh3d(rail.clone()),
            MeshMaterial3d(library.bare_metal.clone()),
            Transform::from_xyz(x, 0.03, -SERVER_HALF_DEPTH).with_scale(Vec3::new(1.0, 1.0, 0.0)),
            Visibility::Hidden,
            TrayRail,
            ChildOf(server),
        ));
    }
}

/// E: Server unter dem Mauszeiger herausziehen / einschieben.
pub fn toggle_tray(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    hover: Res<HoverTarget>,
    sockets: Query<(&Socket, &ChildOf)>,
    mut trays: Query<&mut ServerTray>,
) {
    if !binds.just_pressed(&keys, crate::controls::Bind::Tray) {
        return;
    }
    let Some(hovered) = hover.socket else { return };
    let Ok((socket, child_of)) = sockets.get(hovered) else {
        return;
    };
    // Einschub mit Server → dessen Belegung; Server-Steckplatz → dessen Eltern-Server.
    let server = if trays.contains(child_of.parent()) {
        Some(child_of.parent())
    } else {
        socket.occupant.filter(|e| trays.contains(*e))
    };
    if let Some(mut tray) = server.and_then(|e| trays.get_mut(e).ok()) {
        tray.manual = !tray.manual;
    }
}

/// Animiert Auszug und Schienen.
pub fn animate_trays(
    time: Res<Time>,
    held: Res<Held>,
    cable_tool: Res<super::cables::CableTool>,
    mut trays: Query<(&mut ServerTray, &mut Transform, &Children), Without<TrayRail>>,
    mut rails: Query<(&mut Transform, &mut Visibility), With<TrayRail>>,
) {
    let holding_slot_part = held
        .0
        .as_ref()
        .is_some_and(|h| matches!(h.item.kind.category().mount(), Mount::Slot(_)));
    let dt = time.delta_secs();

    for (mut tray, mut transform, children) in &mut trays {
        // Beim Bestücken (Bauteil in der Hand) und beim Verkabeln fahren alle Server aus.
        let target = if tray.manual || holding_slot_part || cable_tool.active {
            EXTEND_DISTANCE
        } else {
            0.0
        };
        if (tray.offset - target).abs() < 1e-4 {
            continue;
        }
        let t = 1.0 - (-tray.speed * dt).exp();
        tray.offset += (target - tray.offset) * t;
        if (tray.offset - target).abs() < 1e-3 {
            tray.offset = target;
            // Nach einer Ankunfts-Animation normales Tempo für manuelles Aus-/Einfahren.
            tray.speed = 8.0;
        }
        transform.translation.z = tray.base_z + tray.offset;

        for child in children.iter() {
            if let Ok((mut rail, mut visibility)) = rails.get_mut(child) {
                rail.scale.z = tray.offset.max(1e-4);
                rail.translation.z = -SERVER_HALF_DEPTH - tray.offset * 0.5;
                *visibility = if tray.offset > 0.005 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::world::{Accepts, SocketKind};
    use crate::core::catalog::SlotType;
    use crate::core::session::ChassisLoc;

    fn setup(offset: f32) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_systems(Update, update_interior_visibility);
        let chassis = app
            .world_mut()
            .spawn((
                ServerTray {
                    base_z: 0.0,
                    manual: false,
                    offset,
                    speed: 8.0,
                },
                ClosedRackServer,
            ))
            .id();
        let slot = app
            .world_mut()
            .spawn((
                Socket {
                    kind: SocketKind::Slot {
                        loc: ChassisLoc::Rack { spot: 0, bay: 0 },
                        slot: 0,
                    },
                    accepts: Accepts::Slot {
                        slot_type: SlotType::Cpu,
                        chassis,
                    },
                    half_extents: Vec3::splat(0.05),
                    anchor: Vec3::ZERO,
                    occupant: None,
                },
                Visibility::Inherited,
                ChildOf(chassis),
            ))
            .id();
        (app, chassis, slot)
    }

    #[test]
    fn interior_is_hidden_while_retracted_and_shown_when_extended() {
        let (mut app, chassis, slot) = setup(0.0);
        app.update();
        assert_eq!(*app.world().get::<Visibility>(slot).unwrap(), Visibility::Hidden);

        app.world_mut().get_mut::<ServerTray>(chassis).unwrap().offset = 0.3;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(slot).unwrap(), Visibility::Inherited);

        app.world_mut().get_mut::<ServerTray>(chassis).unwrap().offset = 0.0;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(slot).unwrap(), Visibility::Hidden);
    }
}
