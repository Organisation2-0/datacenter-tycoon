//! Snapping & Drag-and-Drop: Hardware aus Inventar/Katalog oder aus einem Rack greifen und in
//! freie Sockets einrasten lassen – mit grüner (gültig) / roter (ungültig) Vorschau.
//!
//! Bedienung:
//! * Eintrag im Drawer anklicken **oder ziehen** → Teil "in der Hand"
//! * Über einem Socket loslassen / klicken → einbauen
//! * Eingebaute Teile mit gedrückter linker Maustaste **ziehen** → umstecken
//!   (Server nehmen ihre CPUs, RAM-Riegel und Laufwerke mit)
//! * **X / Entf** → anvisiertes Teil ausbauen (Tycoon: ins Inventar) bzw. Gehaltenes ablegen
//! * **Esc** → Gehaltenes abbrechen; ohne gehaltenes Teil zurück ins Hauptmenü

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::cables::CableTool;
use super::camera::PlayerCamera;
use super::carry::{CarryOrigin, CarryPose};
use super::world::{
    Accepts, Arrival, Payload, Socket, SocketKind, cut_all_cables, install, return_to_origin_in_save, uninstall,
};
use crate::AppState;
use crate::core::catalog::ItemKind;
use crate::core::session::{ActiveSession, FreeBuildSave, ItemInstance, TycoonSave};
use crate::core::wear::Condition;
use crate::procedural::materials::MaterialLibrary;
use crate::procedural::visuals::{GhostPart, HardwareKit, spawn_ghost_visual};
use crate::ui::hud::Toasts;
use crate::ui::{PointerOverUi, UiDirty};

/// Maximale Greif-/Bau-Reichweite in Metern.
const REACH: f32 = 9.0;

/// Woher das gehaltene Teil stammt – bestimmt, was beim Abbrechen passiert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldOrigin {
    /// Liegt noch im Inventar (wird erst beim Einbauen entnommen).
    Inventory,
    /// Neues Teil aus dem unbegrenzten Free-Build-Katalog.
    Catalog,
    /// Aus einem Socket ausgebaut (umstecken); beim Abbrechen zurück an den Ursprung.
    Moved { from: Entity, from_kind: SocketKind },
}

#[derive(Debug, Clone)]
pub struct HeldItem {
    pub item: ItemInstance,
    /// Inhalt (nur bei umgesteckten Servern: CPUs, RAM, Laufwerke).
    pub contents: Vec<Option<ItemInstance>>,
    pub origin: HeldOrigin,
}

impl HeldItem {
    pub fn new(item: ItemInstance, origin: HeldOrigin) -> Self {
        Self {
            item,
            contents: Vec::new(),
            origin,
        }
    }

    fn payload(&self) -> Payload {
        Payload {
            item: self.item,
            contents: self.contents.clone(),
        }
    }

    pub fn is_moved(&self) -> bool {
        matches!(self.origin, HeldOrigin::Moved { .. })
    }
}

/// Das Teil "in der Hand" des Spielers.
#[derive(Resource, Default, Debug)]
pub struct Held(pub Option<HeldItem>);

/// Der aktuell anvisierte Socket.
#[derive(Resource, Default, Debug)]
pub struct HoverTarget {
    pub socket: Option<Entity>,
    /// Gehaltenes Teil kann hier eingebaut werden.
    pub valid: bool,
    /// Begründung, falls nicht (z. B. "Falscher Sockel").
    pub reason: Option<String>,
}

/// Verwaltung der Geister-Vorschau.
#[derive(Resource, Default)]
pub struct Ghost {
    entity: Option<Entity>,
    kind: Option<ItemKind>,
    valid: Option<bool>,
}

/// Strahl ↔ orientierter Quader (OBB) Schnitt. Gibt die Distanz entlang des Strahls zurück.
fn ray_obb(ray: Ray3d, transform: &GlobalTransform, half: Vec3) -> Option<f32> {
    let inverse = transform.affine().inverse();
    let origin = inverse.transform_point3(ray.origin);
    let dir = inverse.transform_vector3(*ray.direction);

    let mut t_min = f32::NEG_INFINITY;
    let mut t_max = f32::INFINITY;
    for axis in 0..3 {
        let (o, d, h) = (origin[axis], dir[axis], half[axis]);
        if d.abs() < 1e-8 {
            if o.abs() > h {
                return None;
            }
        } else {
            let t1 = (-h - o) / d;
            let t2 = (h - o) / d;
            t_min = t_min.max(t1.min(t2));
            t_max = t_max.min(t1.max(t2));
        }
    }
    let hit = t_min.max(0.0);
    (t_max >= hit).then_some(hit)
}

/// Ermittelt per Strahl aus Maus-Cursor (bzw. Bildschirmmitte im Maus-Look) den Socket.
#[allow(clippy::too_many_arguments)]
pub fn update_hover(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &PlayerCamera)>,
    pointer_over_ui: Res<PointerOverUi>,
    held: Res<Held>,
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    session: ActiveSession,
    trays: Query<&super::tray::ServerTray>,
    sockets: Query<(Entity, &Socket, &GlobalTransform)>,
    mut hover: ResMut<HoverTarget>,
) {
    let (camera, camera_gt, player) = camera.into_inner();
    let screen_pos = if player.look_active {
        Some(Vec2::new(window.width(), window.height()) * 0.5)
    } else if pointer_over_ui.0 {
        None
    } else {
        window.cursor_position()
    };
    let ray = screen_pos.and_then(|pos| camera.viewport_to_world(camera_gt, pos).ok());
    let Some(ray) = ray else {
        *hover = HoverTarget::default();
        return;
    };

    let held_kind = held.0.as_ref().map(|h| h.item.kind);
    // Shift = ganzes Gehäuse greifen statt eines Bauteils darin.
    let grab_whole = binds.pressed(&keys, crate::controls::Bind::GrabWhole);
    // Bester Treffer je Verschachtelungstiefe (Boden, Einschub, Server-Steckplatz).
    let mut best: [Option<(f32, Entity)>; 3] = [None; 3];

    for (entity, socket, gt) in &sockets {
        let relevant = match held_kind {
            Some(kind) => socket.mount_matches(kind),
            None => socket.occupant.is_some(),
        };
        if !relevant {
            continue;
        }
        // Bauteile eines Gehäuses sind nur erreichbar, wenn es auf dem Tisch liegt oder aus dem
        // Rack gezogen ist (eingeschoben kommt man nicht hinein). Shift greift das ganze Gehäuse.
        if let Accepts::Slot { chassis, .. } = socket.accepts {
            let reachable = trays.get(chassis).is_err_and(|_| true)
                || trays.get(chassis).is_ok_and(|t| t.offset > 0.3);
            if !reachable || (grab_whole && held_kind.is_none()) {
                continue;
            }
        }
        let Some(distance) = ray_obb(ray, gt, socket.half_extents) else {
            continue;
        };
        if distance > REACH {
            continue;
        }
        let slot = &mut best[socket.kind.depth() as usize];
        if slot.is_none_or(|(d, _)| distance < d) {
            *slot = Some((distance, entity));
        }
    }

    // Feinere Sockets haben Vorrang: Server-Steckplatz vor Einschub vor Rack (Boden-Socket).
    let chosen = best[2].or(best[1]).or(best[0]).map(|(_, e)| e);
    let held_item = held.0.as_ref().map(|h| h.item);
    let check = match (chosen, held_item, session.get()) {
        (Some(entity), Some(item), Some(data)) => {
            sockets.get(entity).ok().map(|(_, s, _)| s.check(&item, data))
        }
        _ => None,
    };
    hover.socket = chosen;
    hover.valid = matches!(check, Some(Ok(())));
    hover.reason = check.and_then(Result::err);
}

/// Alles, was Bau-Aktionen verändern.
#[derive(SystemParam)]
pub struct BuildCtx<'w, 's> {
    commands: Commands<'w, 's>,
    kit: HardwareKit<'w>,
    session: ActiveSession<'w>,
    sockets: Query<'w, 's, &'static mut Socket>,
    held: ResMut<'w, Held>,
    toasts: ResMut<'w, Toasts>,
    ui_dirty: ResMut<'w, UiDirty>,
    origin: ResMut<'w, CarryOrigin>,
    pose: Res<'w, CarryPose>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

impl BuildCtx<'_, '_> {
    /// Gehaltenes Teil in `socket_entity` einbauen.
    fn place_held(&mut self, socket_entity: Entity) -> bool {
        let Some(held) = self.held.0.clone() else { return false };
        let state = self.session.state();
        let is_tycoon = self.session.is_tycoon();
        let Some(data) = self.session.get_mut() else { return false };
        let Ok(mut socket) = self.sockets.get_mut(socket_entity) else { return false };

        // Vorab prüfen, damit ein Inventar-Teil nicht entnommen wird, wenn es nicht passt.
        if let Err(reason) = socket.check(&held.item, data) {
            self.toasts.push(reason);
            return false;
        }
        if held.origin == HeldOrigin::Inventory && data.take_from_inventory(held.item.uid).is_none() {
            self.held.0 = None;
            return false;
        }

        // Ankunftsanimation: Gehäuse werden ins Rack geschoben bzw. auf den Tisch gesetzt – von
        // dort, wo sie gerade in der Hand schweben.
        let arrival = if held.item.kind.category() == crate::core::catalog::Category::Chassis {
            let hand = self.pose.0.map(|p| p.translation);
            let socket_gt = self.globals.get(socket_entity).ok();
            let local = hand.zip(socket_gt).map(|(h, gt)| gt.affine().inverse().transform_point3(h));
            match socket.kind {
                SocketKind::Bay { .. } => {
                    let depth = self.kit.item_size(held.item.kind).z;
                    let target_z = socket.mount_transform(depth).translation.z;
                    let offset = local.map_or(0.8, |l| l.z - target_z).clamp(0.45, 1.1);
                    Arrival::Slide(offset)
                }
                SocketKind::Table { .. } => {
                    let target_y = socket.mount_transform(0.0).translation.y;
                    Arrival::Drop(local.map_or(0.2, |l| l.y - target_y).clamp(0.12, 0.35))
                }
                _ => Arrival::None,
            }
        } else {
            Arrival::None
        };

        match install(
            &mut self.commands,
            &mut self.kit,
            data,
            state,
            socket_entity,
            &mut socket,
            held.payload(),
            arrival,
        ) {
            Ok(()) => {
                // Free-Build: Katalog-Teil bleibt in der Hand (mehrfach platzieren).
                self.held.0 = if !is_tycoon && held.origin == HeldOrigin::Catalog {
                    Some(HeldItem::new(
                        data.new_item(held.item.kind, Condition::NEW),
                        HeldOrigin::Catalog,
                    ))
                } else {
                    None
                };
                self.ui_dirty.0 = true;
                true
            }
            Err(err) => {
                if held.origin == HeldOrigin::Inventory {
                    data.inventory.push(held.item);
                }
                self.toasts.push(err);
                false
            }
        }
    }

    /// Teil aus dem Socket ausbauen und in die Hand nehmen (Drag-Start).
    fn pick_up(&mut self, socket_entity: Entity) {
        let Some(data) = self.session.get_mut() else { return };
        let Ok(mut socket) = self.sockets.get_mut(socket_entity) else { return };
        let from_kind = socket.kind;
        // Ausgangsposition merken: das getragene Teil fliegt von dort in die Hand.
        self.origin.0 = socket
            .occupant
            .and_then(|e| self.globals.get(e).ok())
            .map(|gt| gt.compute_transform());
        match uninstall(&mut self.commands, data, &mut socket) {
            Ok((payload, cables_cut)) => {
                if cables_cut > 0 {
                    self.toasts.push(format!("{cables_cut} Stromkabel abgezogen."));
                }
                self.held.0 = Some(HeldItem {
                    item: payload.item,
                    contents: payload.contents,
                    origin: HeldOrigin::Moved {
                        from: socket_entity,
                        from_kind,
                    },
                });
                self.ui_dirty.0 = true;
            }
            Err(err) => self.toasts.push(err),
        }
    }

    /// Anvisiertes Teil endgültig ausbauen (Tycoon: ins Inventar, Free-Build: entsorgen).
    fn remove(&mut self, socket_entity: Entity) {
        let is_tycoon = self.session.is_tycoon();
        let Some(data) = self.session.get_mut() else { return };
        let Ok(mut socket) = self.sockets.get_mut(socket_entity) else { return };
        match uninstall(&mut self.commands, data, &mut socket) {
            Ok((payload, cables_cut)) => {
                if cables_cut > 0 {
                    self.toasts.push(format!("{cables_cut} Stromkabel abgezogen."));
                }
                let name = payload.item.kind.name();
                let parts = payload.parts().count();
                // Zerlegt ins Inventar bzw. entsorgt: auch die internen Kabel sind weg.
                cut_all_cables(data, &payload);
                if is_tycoon {
                    data.inventory.push(payload.item);
                    data.inventory.extend(payload.parts());
                    self.toasts.push(if parts > 0 {
                        format!("{name} + {parts} Bauteile ins Inventar gelegt.")
                    } else {
                        format!("{name} ins Inventar gelegt.")
                    });
                } else {
                    self.toasts.push(format!("{name} entfernt."));
                }
                self.ui_dirty.0 = true;
            }
            Err(err) => self.toasts.push(err),
        }
    }

    /// Gehaltenes Teil loslassen, ohne es einzubauen.
    fn cancel_held(&mut self) {
        let Some(held) = self.held.0.take() else { return };
        if let HeldOrigin::Moved { from, from_kind } = held.origin {
            // Zurück an den ursprünglichen Platz; falls der nicht mehr existiert → Spielstand.
            let payload = held.payload();
            self.held.0 = Some(held);
            if !self.place_held(from) {
                self.held.0 = None;
                if let Some(data) = self.session.get_mut() {
                    return_to_origin_in_save(data, payload, from_kind);
                }
            }
        }
        self.ui_dirty.0 = true;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_build_input(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    pointer_over_ui: Res<PointerOverUi>,
    hover: Res<HoverTarget>,
    camera: Single<&PlayerCamera>,
    cable_tool: Res<CableTool>,
    graphics_menu: Res<crate::ui::graphics_menu::GraphicsMenu>,
    market: Res<crate::ui::marketplace::MarketOpen>,
    shop: Res<crate::ui::drawer::ShopUi>,
    hosting: Res<crate::ui::hosting_panel::HostingOpen>,
    clean_tool: Res<super::maintenance::CleanTool>,
    settings_menu: Res<crate::ui::settings_menu::SettingsMenu>,
    mut next_state: ResMut<NextState<AppState>>,
    mut ctx: BuildCtx,
) {
    // Im Kabel-Modus übernimmt das Kabel-Werkzeug die Maus (siehe `cables`).
    if cable_tool.active || graphics_menu.open || market.0 || shop.open || hosting.0 || settings_menu.open || clean_tool.mode != super::maintenance::CleanMode::Off {
        return;
    }
    let over_ui = pointer_over_ui.0 && !camera.look_active;

    // Esc: Gehaltenes abbrechen oder zurück ins Menü.
    if keys.just_pressed(KeyCode::Escape) {
        if ctx.held.0.is_some() {
            ctx.cancel_held();
        } else {
            next_state.set(AppState::MainMenu);
        }
        return;
    }

    // Drag-Start: eingebaute GPU/Netzteil bzw. leeres Rack greifen.
    if mouse.just_pressed(MouseButton::Left)
        && !over_ui
        && ctx.held.0.is_none()
        && let Some(socket_entity) = hover.socket
    {
        ctx.pick_up(socket_entity);
        return;
    }

    // Loslassen bzw. Klick: einbauen.
    if mouse.just_released(MouseButton::Left) && !over_ui && ctx.held.0.is_some() {
        match hover.socket {
            Some(socket_entity) if hover.valid => {
                ctx.place_held(socket_entity);
            }
            Some(_) => {
                let reason = hover.reason.clone().unwrap_or_else(|| "Ungültiger Platz.".into());
                ctx.toasts.push(reason);
                if ctx.held.0.as_ref().is_some_and(HeldItem::is_moved) {
                    ctx.cancel_held();
                }
            }
            None => {
                // Umgesteckte Teile springen ins Leere losgelassen zurück; Teile aus dem
                // Drawer bleiben in der Hand (Klick-und-Platzieren).
                if ctx.held.0.as_ref().is_some_and(HeldItem::is_moved) {
                    ctx.cancel_held();
                }
            }
        }
        return;
    }

    // Ausbauen / Ablegen.
    if binds.just_pressed(&keys, crate::controls::Bind::Extract) || keys.just_pressed(KeyCode::Delete) {
        if ctx.held.0.is_some() {
            ctx.cancel_held();
        } else if let Some(socket_entity) = hover.socket {
            ctx.remove(socket_entity);
        }
    }
}

/// Lasttest an/aus (alle GPUs auf 100 % → Hitze/Lüfter/LEDs beobachten).
pub fn toggle_stress_test(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    if binds.just_pressed(&keys, crate::controls::Bind::LoadTest)
        && let Some(data) = session.get_mut()
    {
        data.stress_test = !data.stress_test;
        toasts.push(if data.stress_test {
            "Lasttest AN – alle GPUs laufen auf 100 %"
        } else {
            "Lasttest AUS – Leerlauf"
        });
    }
}

/// F4 (nur Free-Build): Verschleiß, Ausfälle und Stromausfälle an/aus.
pub fn toggle_failures(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    if !binds.just_pressed(&keys, crate::controls::Bind::Failures) {
        return;
    }
    if session.is_tycoon() {
        toasts.push("Im Tycoon-Modus gehören Ausfälle dazu.");
        return;
    }
    if let Some(data) = session.get_mut() {
        data.failures_enabled = !data.failures_enabled;
        toasts.push(if data.failures_enabled {
            "Simulation: Verschleiß, Ausfälle & Stromausfälle AN"
        } else {
            "Simulation: Verschleiß, Ausfälle & Stromausfälle AUS"
        });
    }
}

/// Positioniert/färbt die Geister-Vorschau und zeichnet Socket-Umrisse.
#[allow(clippy::too_many_arguments)]
pub fn update_ghost(
    mut commands: Commands,
    mut kit: HardwareKit,
    held: Res<Held>,
    hover: Res<HoverTarget>,
    state: Res<State<AppState>>,
    sockets: Query<(&Socket, &GlobalTransform)>,
    mut ghost: ResMut<Ghost>,
    mut transforms: Query<(&mut Transform, &mut Visibility)>,
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>, With<GhostPart>>,
    mut gizmos: Gizmos,
) {
    let held_kind = held.0.as_ref().map(|h| h.item.kind);

    // Geist neu aufbauen, wenn sich das gehaltene Teil ändert.
    if ghost.kind != held_kind {
        if let Some(entity) = ghost.entity.take() {
            commands.entity(entity).despawn();
        }
        ghost.kind = held_kind;
        ghost.valid = None;
        if let Some(kind) = held_kind {
            let root = commands
                .spawn((
                    Name::new("Vorschau"),
                    Transform::default(),
                    Visibility::Hidden,
                    DespawnOnExit(*state.get()),
                ))
                .id();
            spawn_ghost_visual(&mut commands, &mut kit, root, kind);
            ghost.entity = Some(root);
        }
    }

    let hovered = hover.socket.and_then(|e| sockets.get(e).ok());

    // Umriss des anvisierten Sockets.
    if let Some((socket, gt)) = hovered {
        let color = match (held_kind, hover.valid) {
            (Some(_), true) => Color::srgb(0.2, 1.0, 0.4),
            (Some(_), false) => Color::srgb(1.0, 0.2, 0.15),
            (None, _) => Color::srgb(0.4, 0.8, 1.0),
        };
        let mut outline = gt.compute_transform();
        outline.scale = socket.half_extents * 2.0;
        gizmos.cube(outline, color);
    }

    let (Some(root), Some(kind)) = (ghost.entity, held_kind) else {
        return;
    };
    let Ok((mut transform, mut visibility)) = transforms.get_mut(root) else {
        // Frisch gespawnt – ab dem nächsten Frame verfügbar.
        return;
    };
    let Some((socket, gt)) = hovered else {
        *visibility = Visibility::Hidden;
        return;
    };

    let depth = kit.item_size(kind).z;
    *transform = gt.compute_transform() * socket.mount_transform(depth);
    *visibility = Visibility::Visible;

    if ghost.valid != Some(hover.valid) {
        ghost.valid = Some(hover.valid);
        let material = ghost_material(&kit.library, hover.valid);
        for mut part in &mut parts {
            part.0 = material.clone();
        }
    }
}

fn ghost_material(lib: &MaterialLibrary, valid: bool) -> Handle<StandardMaterial> {
    if valid {
        lib.ghost_ok.clone()
    } else {
        lib.ghost_bad.clone()
    }
}

/// Beim Verlassen eines Modus: gehaltenes (umgestecktes) Teil im richtigen Spielstand
/// zurücklegen, Vorschau zurücksetzen.
pub fn clear_held_tycoon(
    mut held: ResMut<Held>,
    mut ghost: ResMut<Ghost>,
    mut save: ResMut<TycoonSave>,
) {
    if let (Some(h), Some(data)) = (held.0.take(), save.0.as_mut())
        && let HeldOrigin::Moved { from_kind, .. } = h.origin
    {
        return_to_origin_in_save(data, h.payload(), from_kind);
    }
    *ghost = Ghost::default();
}

pub fn clear_held_free_build(
    mut held: ResMut<Held>,
    mut ghost: ResMut<Ghost>,
    mut save: ResMut<FreeBuildSave>,
) {
    if let (Some(h), Some(data)) = (held.0.take(), save.0.as_mut())
        && let HeldOrigin::Moved { from_kind, .. } = h.origin
    {
        return_to_origin_in_save(data, h.payload(), from_kind);
    }
    *ghost = Ghost::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_hits_unit_box() {
        let ray = Ray3d::new(Vec3::new(0.0, 0.0, 5.0), Dir3::NEG_Z);
        let d = ray_obb(ray, &GlobalTransform::IDENTITY, Vec3::splat(0.5)).unwrap();
        assert!((d - 4.5).abs() < 1e-5);
    }

    #[test]
    fn ray_misses_box() {
        let ray = Ray3d::new(Vec3::new(2.0, 0.0, 5.0), Dir3::NEG_Z);
        assert!(ray_obb(ray, &GlobalTransform::IDENTITY, Vec3::splat(0.5)).is_none());
    }

    #[test]
    fn rotated_box_is_hit() {
        let gt = GlobalTransform::from(
            Transform::from_xyz(1.0, 0.0, 0.0).with_rotation(Quat::from_rotation_y(0.7)),
        );
        let ray = Ray3d::new(Vec3::new(1.0, 0.0, 5.0), Dir3::NEG_Z);
        assert!(ray_obb(ray, &gt, Vec3::splat(0.3)).is_some());
    }
}
