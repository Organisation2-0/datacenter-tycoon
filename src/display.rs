//! Vollbild: Taste (Standard F11) oder Schalter in den Einstellungen → Oberfläche.
//! Rahmenloses Vollbild auf dem aktuellen Monitor; die Wahl steht im Profil.

use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};

use crate::controls::{Bind, Keybinds};
use crate::persistence::ActiveProfile;

pub struct DisplayPlugin;

impl Plugin for DisplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (toggle, apply).chain());
    }
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, binds: Res<Keybinds>, mut profile: ResMut<ActiveProfile>) {
    if binds.just_pressed(&keys, Bind::Fullscreen) {
        let settings = &mut profile.0.settings;
        settings.fullscreen = !settings.fullscreen;
    }
}

fn apply(profile: Res<ActiveProfile>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    if !profile.is_changed() {
        return;
    }
    let wanted = if profile.0.settings.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    } else {
        WindowMode::Windowed
    };
    if window.mode != wanted {
        window.mode = wanted;
    }
}
