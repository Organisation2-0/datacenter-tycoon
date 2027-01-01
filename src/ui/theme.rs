//! Gemeinsame Farben, Schriftgrößen und Widget-Bausteine.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSource;
use bevy::ui_widgets::{ActivateOnPress, Button};

use super::ButtonColors;

pub const TEXT: Color = Color::srgb(0.88, 0.91, 0.95);
pub const TEXT_DIM: Color = Color::srgb(0.55, 0.60, 0.68);
pub const ACCENT: Color = Color::srgb(0.30, 0.80, 1.0);
pub const MONEY: Color = Color::srgb(0.45, 0.95, 0.55);
pub const WARN: Color = Color::srgb(1.0, 0.65, 0.25);

pub const BUTTON: Color = Color::srgb(0.10, 0.13, 0.18);
pub const BUTTON_HOVER: Color = Color::srgb(0.16, 0.24, 0.33);

/// Bevorzugte Systemschriften (mit Umlauten, €, °, –); `sans-serif` als letzte Rückfallebene.
const FONT_FAMILIES: &str = "Segoe UI, Noto Sans, DejaVu Sans, Helvetica, Arial, sans-serif";

pub fn font(size: f32) -> TextFont {
    TextFont {
        font: FontSource::Families(FONT_FAMILIES.into()),
        font_size: FontSize::Px(size),
        ..default()
    }
}

/// Text-Bundle mit Größe und Farbe.
pub fn label(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(text), font(size), TextColor(color))
}

/// Button-Grundgerüst (Aktivierung beim Drücken → erlaubt Drag-and-Drop aus Listen).
pub fn button_base(colors: ButtonColors) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        colors,
        BackgroundColor(colors.normal),
    )
}

pub fn default_button_colors() -> ButtonColors {
    ButtonColors {
        normal: BUTTON,
        hovered: BUTTON_HOVER,
    }
}
