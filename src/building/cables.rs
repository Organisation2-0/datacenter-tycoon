//! Kabel-Werkzeug und Darstellung der Stromkabel.
//!
//! Bedienung (Taste **K** schaltet den Kabel-Modus um):
//! * Netzteil anklicken, dann Verbraucher (Server, GPU, Switch, Lüfter) – oder umgekehrt.
//! * **X / Entf** auf einem Gerät zieht dessen Kabel ab.
//! * **Esc** bricht das angefangene Kabel ab bzw. verlässt den Modus.
//!
//! Die Kabel werden als hängende Bézier-Röhren gezeichnet und folgen ihren Endpunkten live
//! (z. B. wenn ein Server auf seinen Schienen herausgezogen wird).

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::camera::PlayerCamera;
use super::placement::HoverTarget;
use super::world::{Hardware, Socket, SocketKind};
use crate::core::catalog::{Category, ItemKind};
use crate::core::power::{ChassisOf, HostedBy, ItemUid, MAX_CABLE_LENGTH, PowerState, PsuRuntime};
use crate::core::session::{ActiveSession, CableLink};
use crate::procedural::cable_mesh::{build_cable_mesh, cable_curve, sample_curve};
use crate::procedural::materials::MaterialLibrary;
use crate::procedural::visuals::HardwareKit;
use crate::ui::PointerOverUi;
use crate::ui::hud::Toasts;
use crate::{AppState, InGame};

pub struct CablePlugin;

impl Plugin for CablePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CableTool>()
            .add_systems(OnExit(InGame), reset_tool)
            .add_systems(
                Update,
                (cable_tool_input, sync_cable_visuals, draw_cable_tool)
                    .chain()
                    .in_set(super::BuildSet::Visualize)
                    .before(super::tray::animate_trays),
            );
    }
}

/// Zustand des Kabel-Werkzeugs.
#[derive(Resource, Default, Debug)]
pub struct CableTool {
    pub active: bool,
    /// Bereits angeklicktes erstes Gerät (Item-ID).
    pub pending: Option<u64>,
}

/// Darstellung eines Kabels.
#[derive(Component)]
struct CableVisual {
    link: CableLink,
    ends: (Vec3, Vec3),
    alert: bool,
}

fn reset_tool(mut tool: ResMut<CableTool>) {
    *tool = CableTool::default();
}

/// Lokaler Anschlusspunkt + Austrittsrichtung eines Geräts (Front-rechts bzw. GPU-Stecker).
fn power_port(kind: ItemKind, size: Vec3) -> (Vec3, Vec3) {
    if let Some(g) = kind.gpu() {
        return crate::procedural::gpu::power_port(g);
    }
    match kind.category() {
        // Mainboard-Stromanschluss mitten auf der Platine, zwischen den CPU-Sockeln.
        Category::Chassis => (Vec3::new(0.0, 0.016, 0.06), Vec3::Y),
        // Netzteil: Kabelausgang an der Innenseite (die Buchse zeigt nach hinten).
        Category::Psu => (Vec3::new(0.0, size.y * 0.5, -size.z * 0.5 - 0.004), Vec3::NEG_Z),
        _ => (
            Vec3::new(size.x * 0.38, size.y * 0.5, size.z * 0.5 + 0.004),
            Vec3::Z,
        ),
    }
}

/// Weltposition und -richtung des Stromanschlusses eines Geräts.
fn port_world(kit: &mut HardwareKit, kind: ItemKind, gt: &GlobalTransform) -> (Vec3, Vec3) {
    let (local, dir) = power_port(kind, kit.item_size(kind));
    (
        gt.transform_point(local),
        gt.affine().transform_vector3(dir).normalize_or(Vec3::Z),
    )
}

/// Gerät (Einschub-Belegung) unter dem Mauszeiger; Server-Steckplätze zählen zum Server.
fn hovered_device(
    hover: &HoverTarget,
    sockets: &Query<&Socket>,
    hosted: &Query<&HostedBy>,
) -> Option<Entity> {
    let socket = sockets.get(hover.socket?).ok()?;
    let part = match socket.kind {
        // Bauteil im Gehäuse (Netzteil, GPU) oder das Gehäuse selbst (Mainboard-Anschluss).
        SocketKind::Slot { .. } | SocketKind::Bay { .. } | SocketKind::Table { .. } => socket.occupant,
        SocketKind::Floor { .. } => None,
    }?;
    // Mainboard, CPUs, RAM und Laufwerke hängen alle am Mainboard-Anschluss des Gehäuses.
    Some(hosted.get(part).map_or(part, |h| h.0))
}

#[allow(clippy::too_many_arguments)]
fn cable_tool_input(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mouse: Res<ButtonInput<MouseButton>>,
    pointer_over_ui: Res<PointerOverUi>,
    camera: Single<&PlayerCamera>,
    hover: Res<HoverTarget>,
    sockets: Query<&Socket>,
    devices: Query<(&Hardware, &GlobalTransform)>,
    psus: Query<&PsuRuntime>,
    uids: Query<(Entity, &ItemUid)>,
    chassis_of: Query<&ChassisOf>,
    hosted: Query<&HostedBy>,
    mut tool: ResMut<CableTool>,
    mut session: ActiveSession,
    mut kit: HardwareKit,
    mut toasts: ResMut<Toasts>,
) {
    if binds.just_pressed(&keys, crate::controls::Bind::Cable) {
        tool.active = !tool.active;
        tool.pending = None;
        toasts.push(if tool.active {
            "Kabel-Modus: Netzteil und GPU bzw. Gehäuse (Mainboard) nacheinander anklicken – X = Kabel abziehen, K/Esc = Ende"
        } else {
            "Kabel-Modus beendet."
        });
        return;
    }
    if !tool.active {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        if tool.pending.take().is_none() {
            tool.active = false;
            toasts.push("Kabel-Modus beendet.");
        }
        return;
    }
    let Some(data) = session.get_mut() else { return };
    let device = hovered_device(&hover, &sockets, &hosted);

    // Kabel abziehen.
    if binds.just_pressed(&keys, crate::controls::Bind::Extract) || keys.just_pressed(KeyCode::Delete) {
        if let Some((hw, _)) = device.and_then(|d| devices.get(d).ok()) {
            let removed = data.remove_cables_of(hw.item.uid);
            toasts.push(if removed > 0 {
                format!("{removed} Kabel abgezogen.")
            } else {
                "An diesem Gerät hängt kein Kabel.".to_string()
            });
        }
        return;
    }

    if !mouse.just_pressed(MouseButton::Left) || (pointer_over_ui.0 && !camera.look_active) {
        return;
    }
    let Some((hw, _)) = device.and_then(|d| devices.get(d).ok()) else {
        return;
    };
    let item = hw.item;
    let is_psu = item.kind.category() == Category::Psu;
    if !is_psu && !item.kind.needs_power_cable() {
        toasts.push("Dieses Gerät braucht kein eigenes Stromkabel.");
        return;
    }

    let Some(first_uid) = tool.pending else {
        if !is_psu && data.cables.iter().any(|c| c.device == item.uid) {
            toasts.push("Gerät hat bereits ein Kabel (X = abziehen).");
            return;
        }
        tool.pending = Some(item.uid);
        return;
    };
    if first_uid == item.uid {
        tool.pending = None;
        return;
    }

    // Zweites Ende: genau eines der beiden muss ein Netzteil sein.
    let entity_of = |uid: u64| uids.iter().find(|(_, u)| u.0 == uid).map(|(e, _)| e);
    let Some(first_entity) = entity_of(first_uid) else {
        tool.pending = None;
        return;
    };
    let Ok((first_hw, first_gt)) = devices.get(first_entity) else {
        tool.pending = None;
        return;
    };
    let first_is_psu = first_hw.item.kind.category() == Category::Psu;
    if first_is_psu == is_psu {
        toasts.push(if is_psu {
            "Zwei Netzteile lassen sich nicht verbinden."
        } else {
            "Ein Ende des Kabels muss an ein Netzteil."
        });
        return;
    }
    let (psu_entity, psu_uid, device_uid) = if is_psu {
        (device.expect("Gerät vorhanden"), item.uid, first_uid)
    } else {
        (first_entity, first_uid, item.uid)
    };

    if data.cables.iter().any(|c| c.device == device_uid) {
        toasts.push("Gerät hat bereits ein Kabel (X = abziehen).");
        tool.pending = None;
        return;
    }
    // Kabel verlaufen nur *im* Gehäuse (Netzteil → Mainboard/GPU desselben Servers).
    let this_entity = device.expect("Gerät vorhanden");
    let chassis_key = |e: Entity| chassis_of.get(e).map(|c| c.0).unwrap_or(e);
    if chassis_key(this_entity) != chassis_key(first_entity) {
        toasts.push("Netzteil und Verbraucher müssen im selben Server-Gehäuse stecken.");
        return;
    }
    if let Ok(psu) = psus.get(psu_entity) {
        let used = data.cables.iter().filter(|c| c.psu == psu_uid).count();
        if used >= psu.ports {
            toasts.push(format!("Alle {} Anschlüsse dieses Netzteils sind belegt.", psu.ports));
            return;
        }
    }
    let (_, gt) = devices.get(device.expect("Gerät vorhanden")).expect("Gerät vorhanden");
    let a = port_world(&mut kit, first_hw.item.kind, first_gt).0;
    let b = port_world(&mut kit, item.kind, gt).0;
    if a.distance(b) > MAX_CABLE_LENGTH {
        toasts.push(format!(
            "Zu weit entfernt ({:.1} m, max. {MAX_CABLE_LENGTH:.0} m).",
            a.distance(b)
        ));
        return;
    }

    data.cables.push(CableLink {
        psu: psu_uid,
        device: device_uid,
    });
    tool.pending = None;
    toasts.push("Kabel verlegt.");
}

/// Hält die Kabel-Meshes synchron mit dem Spielstand und den Gerätepositionen.
#[allow(clippy::too_many_arguments)]
fn sync_cable_visuals(
    mut commands: Commands,
    mut kit: HardwareKit,
    session: ActiveSession,
    state: Res<State<AppState>>,
    library: Res<MaterialLibrary>,
    devices: Query<(&ItemUid, &Hardware, &GlobalTransform, Option<&PowerState>)>,
    mut visuals: Query<(
        Entity,
        &mut CableVisual,
        &Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(data) = session.get() else { return };
    let by_uid: HashMap<u64, (ItemKind, GlobalTransform, bool)> = devices
        .iter()
        .map(|(uid, hw, gt, power)| {
            let alert = power.is_some_and(|p| !p.powered());
            (uid.0, (hw.item.kind, *gt, alert))
        })
        .collect();

    let mut existing: HashMap<(u64, u64), Entity> = HashMap::default();
    for (entity, mut visual, mesh, mut material) in &mut visuals {
        let key = (visual.link.psu, visual.link.device);
        let endpoints = by_uid.get(&visual.link.psu).zip(by_uid.get(&visual.link.device));
        let still_linked = data.cables.contains(&visual.link);
        let (Some(((psu_kind, psu_gt, _), (dev_kind, dev_gt, alert))), true) =
            (endpoints, still_linked)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        existing.insert(key, entity);

        let (a, a_dir) = port_world(&mut kit, *psu_kind, psu_gt);
        let (b, b_dir) = port_world(&mut kit, *dev_kind, dev_gt);
        if visual.ends.0.distance(a) > 1e-3 || visual.ends.1.distance(b) > 1e-3 {
            visual.ends = (a, b);
            if let Some(mut m) = kit.meshes.get_mut(&mesh.0) {
                *m = build_cable_mesh(a, a_dir, b, b_dir);
            }
        }
        // Kabel zu einem Gerät ohne Strom (Überlast/Ausfall) rot hervorheben.
        if visual.alert != *alert {
            visual.alert = *alert;
            material.0 = if *alert {
                library.cable_alert.clone()
            } else {
                library.cable.clone()
            };
        }
    }

    for link in &data.cables {
        if existing.contains_key(&(link.psu, link.device)) {
            continue;
        }
        let (Some((psu_kind, psu_gt, _)), Some((dev_kind, dev_gt, _))) =
            (by_uid.get(&link.psu), by_uid.get(&link.device))
        else {
            continue;
        };
        let (a, a_dir) = port_world(&mut kit, *psu_kind, psu_gt);
        let (b, b_dir) = port_world(&mut kit, *dev_kind, dev_gt);
        let mesh = kit.meshes.add(build_cable_mesh(a, a_dir, b, b_dir));
        commands.spawn((
            Name::new("Stromkabel"),
            Mesh3d(mesh),
            MeshMaterial3d(library.cable.clone()),
            Transform::default(),
            CableVisual {
                link: *link,
                ends: (a, b),
                alert: false,
            },
            DespawnOnExit(*state.get()),
        ));
    }
}

/// Vorschau des angefangenen Kabels (zum Mauszeiger) und Markierung der Geräte.
#[allow(clippy::too_many_arguments)]
fn draw_cable_tool(
    tool: Res<CableTool>,
    hover: Res<HoverTarget>,
    sockets: Query<&Socket>,
    hosted: Query<&HostedBy>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &PlayerCamera)>,
    devices: Query<(&ItemUid, &Hardware, &GlobalTransform)>,
    mut kit: HardwareKit,
    mut gizmos: Gizmos,
) {
    if !tool.active {
        return;
    }
    let yellow = Color::srgb(1.0, 0.85, 0.1);

    // Alle Netzteile markieren, damit man sie im Rack findet.
    for (_, hw, gt) in &devices {
        if hw.item.kind.category() == Category::Psu {
            let (port, _) = port_world(&mut kit, hw.item.kind, gt);
            gizmos.sphere(Isometry3d::from_translation(port), 0.015, yellow);
        }
    }

    // Anvisiertes Gerät umrahmen.
    if let Some(device) = hovered_device(&hover, &sockets, &hosted)
        && let Ok((_, hw, gt)) = devices.get(device)
    {
        let size = kit.item_size(hw.item.kind);
        let mut outline = gt.compute_transform();
        outline.translation = gt.transform_point(Vec3::Y * size.y * 0.5);
        outline.scale = size;
        gizmos.cube(outline, yellow);
    }

    // Angefangenes Kabel zum Mauszeiger.
    let Some(pending) = tool.pending else { return };
    let Some((_, hw, gt)) = devices.iter().find(|(uid, _, _)| uid.0 == pending) else {
        return;
    };
    let (cam, cam_gt, player) = camera.into_inner();
    let screen = if player.look_active {
        Some(Vec2::new(window.width(), window.height()) * 0.5)
    } else {
        window.cursor_position()
    };
    let Some(ray) = screen.and_then(|p| cam.viewport_to_world(cam_gt, p).ok()) else {
        return;
    };
    let (a, a_dir) = port_world(&mut kit, hw.item.kind, gt);
    let distance = a.distance(ray.origin).clamp(0.3, 4.0);
    let b = ray.get_point(distance * 0.85);
    let points = sample_curve(&cable_curve(a, a_dir, b, Vec3::ZERO), 20);
    gizmos.linestrip(points, yellow);
}
