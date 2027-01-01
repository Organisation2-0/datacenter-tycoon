//! Kleine Fenster-Animationen: Menüs gleiten beim Öffnen ein und beim Schließen aus
//! (leichtes Skalieren und Verschieben). In den Einstellungen unter „Oberfläche“ abschaltbar.
//!
//! Fenster benutzen [`open`] direkt nach dem Erzeugen und [`close`] statt `despawn`, wenn sie
//! geschlossen (nicht nur neu aufgebaut) werden. Suchabfragen nach dem Fenster sollten
//! `Without<Closing>` verwenden, damit ein gerade ausfadendes Fenster nicht mehr als offen gilt.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::persistence::ActiveProfile;

/// Dauer der Animation in Sekunden.
const DURATION: f32 = 0.16;
const MIN_SCALE: f32 = 0.93;
const SLIDE_PX: f32 = 14.0;

/// Fenster, das gerade ausgeblendet wird (danach wird `root` entfernt).
#[derive(Component)]
pub struct Closing;

#[derive(Component)]
struct WindowAnim {
    t: f32,
    closing: bool,
    /// Wird nach dem Schließen entfernt.
    root: Entity,
}

pub struct AnimPlugin;

impl Plugin for AnimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RecentlyRemoved>()
            .add_observer(note_removed)
            .add_systems(Update, (start_open, animate).chain());
    }
}

/// Das Element, das sich bewegt: bei einem Overlay (abgedunkelter Vollbild-Hintergrund) das
/// erste Kind (das Fenster), sonst die Wurzel selbst.
fn target(world: &World, root: Entity, overlay: bool) -> Entity {
    if overlay && let Some(children) = world.get::<Children>(root) && let Some(first) = children.first() {
        *first
    } else {
        root
    }
}

/// Marker am Fenster: beim Erzeugen gleitet es ein. Wird ein Fenster nur neu aufgebaut (gleicher
/// `key` wurde eben erst entfernt), gibt es keine Animation – sonst würde es bei jeder Änderung blinken.
#[derive(Component)]
pub struct AnimOpen {
    pub key: &'static str,
    /// Overlay: abgedunkelter Vollbild-Hintergrund, bewegt wird das erste Kind.
    pub overlay: bool,
}

#[derive(Resource, Default)]
struct RecentlyRemoved(HashMap<&'static str, f32>);

fn note_removed(remove: On<Remove<AnimOpen>>, windows: Query<&AnimOpen>, time: Res<Time<Real>>, mut recent: ResMut<RecentlyRemoved>) {
    if let Ok(marker) = windows.get(remove.entity) {
        recent.0.insert(marker.key, time.elapsed_secs());
    }
}

fn start_open(
    new: Query<(Entity, &AnimOpen), Added<AnimOpen>>,
    time: Res<Time<Real>>,
    recent: Res<RecentlyRemoved>,
    profile: Res<ActiveProfile>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    for (entity, marker) in &new {
        let rebuilt = recent.0.get(marker.key).is_some_and(|t| now - t < 0.25);
        if rebuilt || !enabled(&profile) {
            continue;
        }
        let (root, overlay) = (entity, marker.overlay);
        commands.queue(move |world: &mut World| {
            let target = target(world, root, overlay);
            if let Ok(mut entity) = world.get_entity_mut(target) {
                entity.insert((WindowAnim { t: 0.0, closing: false, root }, apply(0.0, false)));
            }
        });
    }
}

/// Fenster schließen: mit Animation (falls an), sonst sofort.
pub fn close(commands: &mut Commands, root: Entity, overlay: bool, enabled: bool) {
    if !enabled {
        commands.entity(root).despawn();
        return;
    }
    commands.queue(move |world: &mut World| {
        if world.get::<Closing>(root).is_some() {
            return;
        }
        let target = target(world, root, overlay);
        if let Ok(mut entity) = world.get_entity_mut(root) {
            entity.insert(Closing);
        }
        if let Ok(mut entity) = world.get_entity_mut(target) {
            entity.insert(WindowAnim { t: 0.0, closing: true, root });
        }
    });
}

/// Schalter aus den Profil-Einstellungen.
pub fn enabled(profile: &ActiveProfile) -> bool {
    profile.0.settings.animations
}

fn apply(progress: f32, closing: bool) -> UiTransform {
    let eased = 1.0 - (1.0 - progress).powi(3);
    // Öffnen: von klein/unten nach normal; Schließen: umgekehrt.
    let amount = if closing { eased } else { 1.0 - eased };
    UiTransform {
        translation: Val2::px(0.0, SLIDE_PX * amount),
        scale: Vec2::splat(1.0 - (1.0 - MIN_SCALE) * amount),
        rotation: Rot2::IDENTITY,
    }
}

fn animate(
    time: Res<Time<Real>>,
    mut commands: Commands,
    mut windows: Query<(Entity, &mut WindowAnim, Option<&mut UiTransform>)>,
) {
    for (entity, mut anim, transform) in &mut windows {
        anim.t += time.delta_secs();
        let progress = (anim.t / DURATION).clamp(0.0, 1.0);
        if let Some(mut transform) = transform {
            *transform = apply(progress, anim.closing);
        }
        if progress >= 1.0 {
            if anim.closing {
                commands.entity(anim.root).despawn();
            } else {
                commands.entity(entity).remove::<WindowAnim>().insert(UiTransform::IDENTITY);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_goes_from_small_to_normal_and_close_reverses() {
        assert!((apply(0.0, false).scale.x - MIN_SCALE).abs() < 1e-5);
        assert!((apply(1.0, false).scale.x - 1.0).abs() < 1e-5);
        assert!((apply(0.0, true).scale.x - 1.0).abs() < 1e-5);
        assert!((apply(1.0, true).scale.x - MIN_SCALE).abs() < 1e-5);
    }
}
