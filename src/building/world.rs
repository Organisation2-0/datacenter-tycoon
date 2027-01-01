//! Aufbau der Spielwelt aus dem aktiven Spielstand + Ein-/Ausbau von Hardware.
//!
//! Der Spielstand ([`SessionData`]) ist die Quelle der Wahrheit. Jede Änderung (Einbauen,
//! Ausbauen) wird hier **gleichzeitig** im Spielstand und in der ECS-Welt durchgeführt.
//!
//! Socket-Hierarchie:
//! * Boden-Stellplatz → Rack → Rack-Einschub → (Gehäuse | Switch | USV | Lüftereinschub)
//! * Arbeitstisch → Gehäuse
//! * Gehäuse → Slots (Mainboard, CPUs, DIMMs, Laufwerke, Netzteile, GPUs)

use bevy::prelude::*;

use super::camera::PlayerCamera;
use super::tray::{ClosedRackServer, ServerTray, spawn_tray_rails};
use crate::AppState;
use crate::core::catalog::{
    Category, CPU_FIRST, DRIVE_FIRST, ItemKind, Mount, SlotType, Spec, check_slot_compat,
    server_slot_type,
};
use crate::core::power::{
    ChassisOf, DeviceSpot, HostedBy, ItemUid, NetworkDevice, PowerDraw, PowerState, PsuRuntime,
    RackPowered, ServerHost, UpsRuntime,
};
use crate::core::session::{
    ActiveSession, ChassisLoc, FloorSpot, FreeBuildSave, Installed, ItemInstance, PlacedRack,
    SessionData, TycoonSave,
};
use crate::core::thermal::{
    CoolingUnit, CpuRuntime, GpuRuntime, ResourceContribution, StaticPower, ambient_temperature,
};
use crate::procedural::environment::{BENCH_TOP_Y, spawn_bench, spawn_environment};
use crate::procedural::rack::RackLayout;
use crate::procedural::server::chassis_slots;
use crate::procedural::visuals::{HardwareKit, spawn_item_visual};

/// Halbe Höhe des Boden-Sockets (deckt das ganze Rack-Volumen ab).
const FLOOR_SOCKET_HALF_HEIGHT: f32 = 1.0;
/// Halbe Höhe des Tisch-Sockets.
const TABLE_SOCKET_HALF_HEIGHT: f32 = 0.10;

/// Wo im Spielstand ein Socket liegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    /// Boden-Stellplatz für ein Rack.
    Floor { spot: usize },
    /// Einschub `bay` im Rack auf Stellplatz `spot`.
    Bay { spot: usize, bay: usize },
    /// Arbeitstisch.
    Table { table: usize },
    /// Steckplatz `slot` in dem Gehäuse an `loc`.
    Slot { loc: ChassisLoc, slot: usize },
}

impl SocketKind {
    /// Verschachtelungstiefe (größer = feiner; beim Zielen bevorzugt).
    pub fn depth(self) -> u8 {
        match self {
            SocketKind::Floor { .. } => 0,
            SocketKind::Bay { .. } | SocketKind::Table { .. } => 1,
            SocketKind::Slot { .. } => 2,
        }
    }
}

/// Was ein Socket aufnimmt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepts {
    Floor,
    Bay,
    Table,
    /// Gehäuse-Steckplatz; `chassis` ist die Gehäuse-Entity.
    Slot { slot_type: SlotType, chassis: Entity },
}

/// Ankerpunkt (Snapping-Ziel) mit Picking-Volumen.
#[derive(Component, Debug)]
pub struct Socket {
    pub kind: SocketKind,
    pub accepts: Accepts,
    /// Halbe Ausdehnung des Picking-Quaders (lokal).
    pub half_extents: Vec3,
    /// Montagepunkt relativ zum Socket für ein Teil der Tiefe 0
    /// (siehe [`Socket::mount_transform`]).
    pub anchor: Vec3,
    /// Aktuell eingebautes Teil (Entity), falls belegt.
    pub occupant: Option<Entity>,
}

impl Socket {
    /// Gehört das Teil grundsätzlich in diese Art Socket?
    pub fn mount_matches(&self, kind: ItemKind) -> bool {
        match (self.accepts, kind.category().mount()) {
            (Accepts::Floor, Mount::Floor) => true,
            (Accepts::Bay, Mount::Bay | Mount::Seat) => true,
            (Accepts::Table, Mount::Seat) => true,
            (Accepts::Slot { slot_type, .. }, Mount::Slot(t)) => slot_type == t,
            _ => false,
        }
    }

    /// Vollständige Prüfung inkl. Belegung und Kompatibilität (Sockel, DDR-Generation,
    /// Mainboard vorhanden).
    pub fn check(&self, item: &ItemInstance, data: &SessionData) -> Result<(), String> {
        let kind = item.kind;
        if item.condition.broken {
            return Err("Defekte Hardware erst reparieren (Inventar).".into());
        }
        if !self.mount_matches(kind) {
            return Err(match self.accepts {
                Accepts::Slot { slot_type, .. } => {
                    format!("Das passt nicht in den {}.", slot_type.label())
                }
                Accepts::Table => "Auf den Tisch gehört ein Rackserver-Gehäuse.".into(),
                Accepts::Bay => "In Rack-Einschübe gehören Gehäuse, Switches, USVs und Lüfter.".into(),
                Accepts::Floor => "Hier steht nur ein Rack.".into(),
            });
        }
        if self.occupant.is_some() {
            return Err("Dieser Platz ist bereits belegt.".into());
        }
        if let (Accepts::Slot { .. }, SocketKind::Slot { loc, slot }) = (self.accepts, self.kind) {
            return check_slot_compat(data.board_of(loc), slot, kind);
        }
        Ok(())
    }

    /// Lokale Transformation (relativ zum Socket), an der ein Teil mit Tiefe `depth` sitzt.
    /// Bei Einschüben schließt die Vorderkante bündig mit der Front ab.
    pub fn mount_transform(&self, depth: f32) -> Transform {
        let z_shift = if self.accepts == Accepts::Bay {
            depth * 0.5
        } else {
            0.0
        };
        Transform::from_translation(self.anchor - Vec3::Z * z_shift)
    }
}

/// Ein verbautes Hardware-Teil.
#[derive(Component, Debug)]
pub struct Hardware {
    pub item: ItemInstance,
}

/// Wie ein frisch eingebautes Gehäuse in der Welt erscheint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arrival {
    /// Sofort an Ort und Stelle (Laden, Neuaufbau).
    None,
    /// Wird aus dem Auszug in den Rack-Einschub geschoben; Startauszug in Metern.
    Slide(f32),
    /// Wird auf den Tisch abgesetzt; Starthöhe über dem Tisch in Metern.
    Drop(f32),
}

/// Fällt auf den Tisch (Ankunftsanimation).
#[derive(Component, Debug)]
pub struct DropIn {
    pub height: f32,
    pub base_y: f32,
}

/// Baut beim Betreten eines Modus Raum, Stellplätze, Racks, Tische und Hardware auf.
pub fn spawn_world(
    mut commands: Commands,
    mut kit: HardwareKit,
    session: ActiveSession,
    camera: Single<(&mut Transform, &mut PlayerCamera)>,
) {
    let state = session.state();
    let Some(data) = session.get() else {
        warn!("spawn_world ohne aktiven Spielstand");
        return;
    };

    spawn_environment(
        &mut commands,
        &mut kit.meshes,
        &kit.library,
        data.environment,
        &data.spots,
        state,
    );

    let ambient = ambient_temperature(data.environment);
    for (index, spot) in data.spots.iter().enumerate() {
        let floor_socket = commands.spawn_empty().id();
        let occupant = data.racks[index]
            .as_ref()
            .map(|placed| spawn_rack(&mut commands, &mut kit, index, spot, placed, state, ambient));
        commands
            .entity(floor_socket)
            .insert(floor_socket_bundle(index, spot, occupant, state));
    }

    for (index, bench) in data.benches.iter().enumerate() {
        spawn_bench(&mut commands, &mut kit.meshes, &kit.library, bench, state);
        let socket_entity = commands.spawn_empty().id();
        let base = Socket {
            kind: SocketKind::Table { table: index },
            accepts: Accepts::Table,
            half_extents: Vec3::new(0.26, TABLE_SOCKET_HALF_HEIGHT, 0.34),
            anchor: Vec3::new(0.0, -TABLE_SOCKET_HALF_HEIGHT, 0.0),
            occupant: None,
        };
        let loc = ChassisLoc::Table { table: index };
        let occupant = data.tables[index].as_ref().map(|installed| {
            spawn_seat_device(
                &mut commands,
                &mut kit,
                socket_entity,
                &base,
                installed,
                loc,
                ambient,
                Arrival::None,
                false,
            )
        });
        commands.entity(socket_entity).insert((
            Name::new(format!("Arbeitstisch {index}")),
            bench.transform() * Transform::from_xyz(0.0, BENCH_TOP_Y + TABLE_SOCKET_HALF_HEIGHT, 0.0),
            Visibility::default(),
            Socket { occupant, ..base },
            DespawnOnExit(state),
        ));
    }

    let (mut transform, mut player) = camera.into_inner();
    *transform = data.camera;
    player.sync_from_transform(&transform);
}

fn floor_socket_bundle(
    spot_index: usize,
    spot: &FloorSpot,
    occupant: Option<Entity>,
    state: AppState,
) -> impl Bundle {
    (
        Name::new(format!("Stellplatz {spot_index}")),
        spot.transform() * Transform::from_xyz(0.0, FLOOR_SOCKET_HALF_HEIGHT, 0.0),
        Socket {
            kind: SocketKind::Floor { spot: spot_index },
            accepts: Accepts::Floor,
            half_extents: Vec3::new(0.33, FLOOR_SOCKET_HALF_HEIGHT, 0.56),
            anchor: Vec3::new(0.0, -FLOOR_SOCKET_HALF_HEIGHT, 0.0),
            occupant,
        },
        DespawnOnExit(state),
    )
}

/// Spawnt ein Rack inkl. Einschub-Sockets und bereits eingebauter Hardware.
pub fn spawn_rack(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    spot_index: usize,
    spot: &FloorSpot,
    placed: &PlacedRack,
    state: AppState,
    ambient_c: f32,
) -> Entity {
    let spec = placed.rack.kind.rack().expect("PlacedRack enthält immer ein Rack");
    let layout = RackLayout::new(spec);

    let root = commands
        .spawn((
            Name::new(placed.rack.kind.name()),
            spot.transform(),
            Visibility::default(),
            Hardware { item: placed.rack },
            DespawnOnExit(state),
        ))
        .id();
    spawn_item_visual(commands, kit, root, placed.rack.kind, placed.rack.condition);

    for (bay, slot) in placed.bays.iter().enumerate() {
        let socket_entity = commands.spawn_empty().id();
        let base = Socket {
            kind: SocketKind::Bay {
                spot: spot_index,
                bay,
            },
            accepts: Accepts::Bay,
            half_extents: layout.bay_half_extents(),
            anchor: layout.mount_offset(0.0),
            occupant: None,
        };
        let loc = ChassisLoc::Rack {
            spot: spot_index,
            bay,
        };
        let occupant = slot.as_ref().map(|installed| {
            spawn_seat_device(
                commands,
                kit,
                socket_entity,
                &base,
                installed,
                loc,
                ambient_c,
                Arrival::None,
                is_closed_rack(placed.rack.kind),
            )
        });
        commands.entity(socket_entity).insert((
            Name::new(format!("Einschub {bay}")),
            Transform::from_translation(layout.bay_center(bay)),
            Visibility::default(),
            Socket { occupant, ..base },
            ChildOf(root),
        ));
    }
    root
}

/// Laufzeit-Kontext beim Anlegen der Simulations-Komponenten eines Teils.
#[derive(Clone, Copy)]
struct RuntimeCtx {
    /// Stellplatz-Nummer (Rack oder Tisch) für Strom/Kühlung.
    spot: usize,
    /// Das Gehäuse, in dem das Teil steckt (bei Gehäuse-Bauteilen).
    chassis: Option<Entity>,
    ambient_c: f32,
}

/// Hängt die simulationsrelevanten Komponenten passend zur Kategorie an.
fn insert_runtime(entity: &mut EntityCommands, item: ItemInstance, ctx: RuntimeCtx) {
    entity.insert((ItemUid(item.uid), DeviceSpot(ctx.spot)));
    if let Some(chassis) = ctx.chassis {
        entity.insert(ChassisOf(chassis));
    }
    match item.kind.spec() {
        Spec::Gpu(_) => {
            // Deterministische Phase aus der Item-ID → reproduzierbares Leerlauf-Rauschen.
            let phase = (item.uid as f32 * 1.618).fract() * std::f32::consts::TAU;
            entity.insert((
                GpuRuntime::new(item.kind, item.condition, ctx.ambient_c, phase),
                PowerState::default(),
                PowerDraw::default(),
            ));
        }
        Spec::Psu(p) => {
            entity.insert(PsuRuntime::new(p.capacity_w, p.efficiency, p.ports()));
        }
        Spec::Chassis(_) => {
            entity.insert((
                StaticPower(item.kind.static_power_w()),
                ServerHost::default(),
                PowerState::default(),
                PowerDraw::default(),
            ));
        }
        Spec::Server(_) => {
            entity.insert((StaticPower(item.kind.static_power_w()), PowerDraw::default()));
            if let Some(chassis) = ctx.chassis {
                entity.insert(HostedBy(chassis));
            }
        }
        Spec::Cpu(c) => {
            entity.insert((
                CpuRuntime::new(item.kind),
                ResourceContribution {
                    cores: c.cores,
                    threads: c.threads,
                    ..default()
                },
                PowerDraw::default(),
            ));
            if let Some(chassis) = ctx.chassis {
                entity.insert(HostedBy(chassis));
            }
        }
        Spec::Ram(r) => {
            entity.insert((
                StaticPower(item.kind.static_power_w()),
                ResourceContribution {
                    ram_gb: r.size_gb,
                    ..default()
                },
                PowerDraw::default(),
            ));
            if let Some(chassis) = ctx.chassis {
                entity.insert(HostedBy(chassis));
            }
        }
        Spec::Storage(s) => {
            entity.insert((
                StaticPower(item.kind.static_power_w()),
                ResourceContribution {
                    storage_tb: s.capacity_tb,
                    ..default()
                },
                PowerDraw::default(),
            ));
            if let Some(chassis) = ctx.chassis {
                entity.insert(HostedBy(chassis));
            }
        }
        Spec::Cooling(c) => {
            entity.insert((
                StaticPower(item.kind.static_power_w()),
                CoolingUnit {
                    airflow_bonus: c.airflow_bonus,
                    fan_rpm: 0.0,
                },
                RackPowered,
                PowerState::default(),
                PowerDraw::default(),
            ));
        }
        Spec::Network(_) => {
            entity.insert((
                StaticPower(item.kind.static_power_w()),
                NetworkDevice,
                RackPowered,
                PowerState::default(),
                PowerDraw::default(),
            ));
        }
        Spec::Ups(u) => {
            entity.insert(UpsRuntime {
                capacity_w: u.capacity_w,
            });
        }
        Spec::Rack(_) => {}
    }
}

/// Spawnt ein Gerät in einem Einschub oder auf dem Tisch (Gehäuse, Switch, USV, Lüfter) als
/// Kind des Sockets – bei Gehäusen inkl. Steckplatz-Sockets und eingebauter Teile.
#[allow(clippy::too_many_arguments)]
pub fn spawn_seat_device(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    socket_entity: Entity,
    socket: &Socket,
    installed: &Installed,
    loc: ChassisLoc,
    ambient_c: f32,
    arrival: Arrival,
    closed_rack: bool,
) -> Entity {
    let item = installed.item;
    let size = kit.item_size(item.kind);
    let mount = socket.mount_transform(size.z);
    let is_chassis = item.kind.category() == Category::Chassis;

    let mut entity = commands.spawn((
        Name::new(item.kind.name()),
        mount,
        Visibility::default(),
        Hardware { item },
        ChildOf(socket_entity),
    ));
    insert_runtime(
        &mut entity,
        item,
        RuntimeCtx {
            spot: loc.spot(),
            chassis: None,
            ambient_c,
        },
    );
    let id = entity.id();
    spawn_item_visual(commands, kit, id, item.kind, item.condition);

    if !is_chassis {
        return id;
    }

    crate::procedural::visuals::spawn_alarm_led(commands, kit, id, size);

    // Rack-Gehäuse laufen auf Teleskopschienen; Tisch-Gehäuse liegen auf.
    let mut interior_hidden = false;
    match (loc, arrival) {
        (ChassisLoc::Rack { .. }, arrival) => {
            let start = match arrival {
                Arrival::Slide(offset) => offset,
                _ => 0.0,
            };
            commands.entity(id).insert(ServerTray {
                base_z: mount.translation.z,
                manual: false,
                offset: start,
                speed: if matches!(arrival, Arrival::Slide(_)) { 3.4 } else { 8.0 },
            });
            if start > 0.0 {
                commands.entity(id).insert(Transform {
                    translation: mount.translation + Vec3::Z * start,
                    ..mount
                });
            }
            spawn_tray_rails(commands, &kit.library, &mut kit.meshes, id);
            // In geschlossenen Racks sieht man das Innenleben nur bei ausgefahrenem Server.
            if closed_rack {
                commands.entity(id).insert(ClosedRackServer);
                interior_hidden = start < 0.005;
            }
        }
        (ChassisLoc::Table { .. }, Arrival::Drop(height)) if height > 0.0 => {
            commands.entity(id).insert((
                DropIn {
                    height,
                    base_y: mount.translation.y,
                },
                Transform {
                    translation: mount.translation + Vec3::Y * height,
                    ..mount
                },
            ));
        }
        _ => {}
    }

    let spec = item.kind.chassis().expect("Gehäuse hat ChassisSpec");
    for (slot, info) in chassis_slots(spec).into_iter().enumerate() {
        if !info.available {
            continue;
        }
        let slot_entity = commands.spawn_empty().id();
        let base = Socket {
            kind: SocketKind::Slot { loc, slot },
            accepts: Accepts::Slot {
                slot_type: info.slot_type,
                chassis: id,
            },
            half_extents: info.half_extents,
            anchor: info.anchor - info.center,
            occupant: None,
        };
        let occupant = installed
            .slots
            .get(slot)
            .copied()
            .flatten()
            .map(|part| spawn_slot_part(commands, kit, slot_entity, &base, part, loc, id, ambient_c));
        commands.entity(slot_entity).insert((
            Name::new(format!("{} {slot}", info.slot_type.label())),
            Transform::from_translation(info.center).with_rotation(info.rotation),
            if interior_hidden { Visibility::Hidden } else { Visibility::Inherited },
            Socket { occupant, ..base },
            ChildOf(id),
        ));
    }
    id
}

/// Spawnt ein Bauteil im Gehäuse-Steckplatz.
#[allow(clippy::too_many_arguments)]
fn spawn_slot_part(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    socket_entity: Entity,
    socket: &Socket,
    item: ItemInstance,
    loc: ChassisLoc,
    chassis: Entity,
    ambient_c: f32,
) -> Entity {
    let mut entity = commands.spawn((
        Name::new(item.kind.name()),
        socket.mount_transform(0.0),
        Visibility::default(),
        Hardware { item },
        ChildOf(socket_entity),
    ));
    insert_runtime(
        &mut entity,
        item,
        RuntimeCtx {
            spot: loc.spot(),
            chassis: Some(chassis),
            ambient_c,
        },
    );
    let id = entity.id();
    spawn_item_visual(commands, kit, id, item.kind, item.condition);
    id
}

/// Geschlossene Schränke (Datacenter-Stil): Seiten, Rück- und Deckplatte verdecken das
/// Innenleben der Server; Gestelle und Büro-Racks bleiben offen einsehbar.
fn is_closed_rack(kind: ItemKind) -> bool {
    kind.rack().is_some_and(|r| r.style == crate::core::catalog::RackStyle::Datacenter)
}

/// Ein Teil samt Inhalt (bei Gehäusen: eingebaute Bauteile).
#[derive(Debug, Clone, PartialEq)]
pub struct Payload {
    pub item: ItemInstance,
    pub contents: Vec<Option<ItemInstance>>,
}

impl Payload {
    pub fn single(item: ItemInstance) -> Self {
        Self {
            item,
            contents: Vec::new(),
        }
    }

    /// Alle enthaltenen Teile.
    pub fn parts(&self) -> impl Iterator<Item = ItemInstance> + '_ {
        self.contents.iter().flatten().copied()
    }
}

/// Baut ein Teil (ggf. mit Inhalt) in den Socket ein (Spielstand + Welt).
#[allow(clippy::too_many_arguments)]
pub fn install(
    commands: &mut Commands,
    kit: &mut HardwareKit,
    data: &mut SessionData,
    state: AppState,
    socket_entity: Entity,
    socket: &mut Socket,
    payload: Payload,
    arrival: Arrival,
) -> Result<(), String> {
    socket.check(&payload.item, data)?;
    let ambient = ambient_temperature(data.environment);

    match socket.kind {
        SocketKind::Floor { spot } => {
            let placed = PlacedRack::new(payload.item);
            let root = spawn_rack(commands, kit, spot, &data.spots[spot], &placed, state, ambient);
            data.racks[spot] = Some(placed);
            socket.occupant = Some(root);
        }
        SocketKind::Bay { spot, bay } => {
            let Some(rack) = data.racks[spot].as_mut() else {
                return Err("Hier steht kein Rack.".into());
            };
            let installed = Installed::with_slots(payload.item, payload.contents);
            let loc = ChassisLoc::Rack { spot, bay };
            let closed = is_closed_rack(rack.rack.kind);
            let entity = spawn_seat_device(
                commands, kit, socket_entity, socket, &installed, loc, ambient, arrival, closed,
            );
            rack.bays[bay] = Some(installed);
            socket.occupant = Some(entity);
        }
        SocketKind::Table { table } => {
            let installed = Installed::with_slots(payload.item, payload.contents);
            let loc = ChassisLoc::Table { table };
            let entity = spawn_seat_device(
                commands, kit, socket_entity, socket, &installed, loc, ambient, arrival, false,
            );
            data.tables[table] = Some(installed);
            socket.occupant = Some(entity);
        }
        SocketKind::Slot { loc, slot } => {
            let Accepts::Slot { chassis, .. } = socket.accepts else {
                return Err("Kein Gehäuse-Steckplatz.".into());
            };
            let Some(installed) = data.chassis_mut(loc) else {
                return Err("Hier steckt kein Gehäuse.".into());
            };
            installed.slots[slot] = Some(payload.item);
            socket.occupant = Some(spawn_slot_part(
                commands,
                kit,
                socket_entity,
                socket,
                payload.item,
                loc,
                chassis,
                ambient,
            ));
        }
    }
    Ok(())
}

/// Baut das Teil (ggf. samt Inhalt) aus dem Socket aus und gibt es zurück.
///
/// Zweiter Rückgabewert: Anzahl abgezogener Stromkabel. Gehäuse behalten ihre **internen**
/// Kabel (Netzteil → Mainboard/GPU), damit man ein fertig verkabeltes Gehäuse tragen kann.
pub fn uninstall(
    commands: &mut Commands,
    data: &mut SessionData,
    socket: &mut Socket,
) -> Result<(Payload, usize), String> {
    const EMPTY: &str = "Hier ist nichts eingebaut.";
    let entity = socket.occupant.ok_or(EMPTY)?;
    let mut cables_cut = 0;
    let payload = match socket.kind {
        SocketKind::Floor { spot } => {
            let rack = data.racks[spot].as_ref().ok_or(EMPTY)?;
            if !rack.is_empty() {
                return Err("Rack zuerst leeren (alle Einschübe ausbauen).".into());
            }
            Payload::single(data.racks[spot].take().ok_or(EMPTY)?.rack)
        }
        SocketKind::Bay { spot, bay } => {
            let installed = data.racks[spot]
                .as_mut()
                .and_then(|rack| rack.bays[bay].take())
                .ok_or(EMPTY)?;
            Payload {
                item: installed.item,
                contents: installed.slots,
            }
        }
        SocketKind::Table { table } => {
            let installed = data.tables[table].take().ok_or(EMPTY)?;
            Payload {
                item: installed.item,
                contents: installed.slots,
            }
        }
        SocketKind::Slot { loc, slot } => {
            let installed = data.chassis_mut(loc).ok_or(EMPTY)?;
            if server_slot_type(slot) == SlotType::Board
                && installed.slots[CPU_FIRST..DRIVE_FIRST].iter().any(Option::is_some)
            {
                return Err("Erst CPUs und RAM ausbauen, dann das Mainboard.".into());
            }
            let part = installed.slots[slot].take().ok_or(EMPTY)?;
            cables_cut = data.remove_cables_of(part.uid);
            Payload::single(part)
        }
    };
    commands.entity(entity).despawn();
    socket.occupant = None;
    Ok((payload, cables_cut))
}

/// Entfernt alle Kabel eines Teils samt seiner Bauteile (z. B. beim Zerlegen ins Inventar).
pub fn cut_all_cables(data: &mut SessionData, payload: &Payload) -> usize {
    let mut cut = data.remove_cables_of(payload.item.uid);
    for part in payload.parts() {
        cut += data.remove_cables_of(part.uid);
    }
    cut
}

/// Legt ein "in der Hand" gehaltenes, zuvor ausgebautes Teil nur im Spielstand zurück
/// (z. B. beim Verlassen des Modus). Passt es nicht mehr, landet alles im Inventar.
pub fn return_to_origin_in_save(data: &mut SessionData, payload: Payload, from: SocketKind) {
    match from {
        SocketKind::Floor { spot } if data.racks[spot].is_none() => {
            data.racks[spot] = Some(PlacedRack::new(payload.item));
            return;
        }
        SocketKind::Bay { spot, bay } => {
            if let Some(slot) = data.racks[spot].as_mut().map(|r| &mut r.bays[bay])
                && slot.is_none()
            {
                *slot = Some(Installed::with_slots(payload.item, payload.contents));
                return;
            }
        }
        SocketKind::Table { table } if data.tables[table].is_none() => {
            data.tables[table] = Some(Installed::with_slots(payload.item, payload.contents));
            return;
        }
        SocketKind::Slot { loc, slot } => {
            if let Some(target) = data.chassis_mut(loc).map(|c| &mut c.slots[slot])
                && target.is_none()
            {
                *target = Some(payload.item);
                return;
            }
        }
        _ => {}
    }
    cut_all_cables(data, &payload);
    data.inventory.push(payload.item);
    data.inventory.extend(payload.parts());
}

/// Fallendes Gehäuse auf dem Tisch animieren.
pub fn animate_drop_in(
    time: Res<Time>,
    mut commands: Commands,
    mut drops: Query<(Entity, &mut DropIn, &mut Transform)>,
) {
    let k = (-11.0 * time.delta_secs()).exp();
    for (entity, mut drop, mut transform) in &mut drops {
        drop.height *= k;
        if drop.height < 0.001 {
            transform.translation.y = drop.base_y;
            commands.entity(entity).remove::<DropIn>();
        } else {
            transform.translation.y = drop.base_y + drop.height;
        }
    }
}

/// Speichert beim Verlassen des Tycoon-Modus die Kamera in *dessen* Spielstand.
/// (Während `OnExit` zeigt `State<AppState>` bereits auf den neuen Zustand, daher der
/// direkte Zugriff auf den jeweiligen Spielstand statt über `ActiveSession`.)
pub fn store_camera_tycoon(
    camera: Single<&Transform, With<PlayerCamera>>,
    mut save: ResMut<TycoonSave>,
) {
    if let Some(data) = save.0.as_mut() {
        data.camera = **camera;
    }
}

pub fn store_camera_free_build(
    camera: Single<&Transform, With<PlayerCamera>>,
    mut save: ResMut<FreeBuildSave>,
) {
    if let Some(data) = save.0.as_mut() {
        data.camera = **camera;
    }
}
