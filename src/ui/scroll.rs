//! Mausrad-Scrollen für beliebige Bereiche (z. B. die Seitenleisten in Inventar und Kleinanzeigen).
//! Die Scroll-Position wird pro Bereich gemerkt, damit ein Neuaufbau des Fensters (Filterklick)
//! die Leiste nicht wieder nach oben springen lässt.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Bereich, der mit dem Mausrad scrollt, solange der Zeiger darüber steht. Der Name ist der
/// Schlüssel für die gemerkte Position.
#[derive(Component)]
#[require(RelativeCursorPosition, ScrollPosition)]
pub struct ScrollArea(pub &'static str);

#[derive(Resource, Default)]
pub struct ScrollMemory(HashMap<&'static str, f32>);

impl ScrollMemory {
    /// Startposition für einen neu aufgebauten Bereich.
    pub fn start(&self, key: &'static str) -> ScrollPosition {
        ScrollPosition(Vec2::new(0.0, self.0.get(key).copied().unwrap_or(0.0)))
    }
}

pub struct ScrollPlugin;

impl Plugin for ScrollPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScrollMemory>().add_systems(Update, scroll_areas);
    }
}

fn scroll_areas(
    wheel: Res<AccumulatedMouseScroll>,
    mut areas: Query<(&ScrollArea, &RelativeCursorPosition, &mut ScrollPosition)>,
    mut memory: ResMut<ScrollMemory>,
) {
    let pixels = match wheel.unit {
        MouseScrollUnit::Line => wheel.delta.y * 40.0,
        MouseScrollUnit::Pixel => wheel.delta.y,
    };
    for (area, cursor, mut position) in &mut areas {
        if pixels != 0.0 && cursor.cursor_over() {
            position.0.y = (position.0.y - pixels).max(0.0);
        }
        memory.0.insert(area.0, position.0.y);
    }
}
