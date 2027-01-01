//! Benutzeroberfläche: Hauptmenü (Moduswahl), HUD und Katalog-/Inventar-Drawer.

pub mod admin_panel;
pub mod anim;
pub mod benchmark_panel;
pub mod branding;
pub mod credits;
pub mod drawer;
pub mod graphics_menu;
pub mod hosting_panel;
pub mod hud;
pub mod jobs_panel;
pub mod main_menu;
pub mod marketplace;
pub mod multiplayer_menu;
pub mod photos;
pub mod scroll;
pub mod settings_menu;
pub mod spectate;
pub mod skin;
pub mod showcase;
pub mod theme;
pub mod tutorial;
pub mod upgrades_panel;

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui_widgets::Button;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PointerOverUi>()
            .init_resource::<UiDirty>()
            .add_plugins((
                main_menu::MainMenuPlugin,
                showcase::ShowcasePlugin,
                skin::SkinPlugin,
                photos::PhotosPlugin,
                settings_menu::SettingsMenuPlugin,
                marketplace::MarketplacePlugin,
                benchmark_panel::BenchmarkPanelPlugin,
                tutorial::TutorialPlugin,
                multiplayer_menu::MultiplayerMenuPlugin,
                credits::CreditsPlugin,
                anim::AnimPlugin,
                graphics_menu::GraphicsMenuPlugin,
                hud::HudPlugin,
                drawer::DrawerPlugin,
                jobs_panel::JobsPanelPlugin,
            ))
            .add_plugins((scroll::ScrollPlugin, hosting_panel::HostingPanelPlugin, branding::BrandingPlugin, upgrades_panel::UpgradesPanelPlugin, spectate::SpectatePlugin, admin_panel::AdminPanelPlugin))
            .add_systems(
                PreUpdate,
                update_pointer_over_ui.after(bevy::ui::UiSystems::Focus),
            )
            .add_systems(Update, style_hovered_buttons);
    }
}

/// `true`, wenn sich der Mauszeiger über einem UI-Panel befindet (dann keine Welt-Interaktion).
#[derive(Resource, Default, Debug)]
pub struct PointerOverUi(pub bool);

/// Signalisiert, dass Inventar/Kontostand sich geändert haben und Listen neu aufgebaut werden.
#[derive(Resource, Default, Debug)]
pub struct UiDirty(pub bool);

/// UI-Panels, die Mausklicks für die 3D-Welt blockieren.
#[derive(Component)]
#[require(RelativeCursorPosition)]
pub struct BlocksWorld;

fn update_pointer_over_ui(
    panels: Query<(&RelativeCursorPosition, &InheritedVisibility), With<BlocksWorld>>,
    mut over: ResMut<PointerOverUi>,
) {
    let value = panels
        .iter()
        .any(|(cursor, visible)| visible.get() && cursor.cursor_over());
    if over.0 != value {
        over.0 = value;
    }
}

/// Farben für normale / überfahrene Buttons.
#[derive(Component, Clone, Copy)]
pub struct ButtonColors {
    pub normal: Color,
    pub hovered: Color,
}

/// Buttons, deren Hover-Zustand sich in diesem Frame geändert hat.
type ChangedHoverButtons<'w, 's> = Query<
    'w,
    's,
    (&'static Hovered, &'static ButtonColors, &'static mut BackgroundColor),
    (Changed<Hovered>, With<Button>),
>;

fn style_hovered_buttons(mut buttons: ChangedHoverButtons) {
    for (hovered, colors, mut background) in &mut buttons {
        background.0 = if hovered.get() {
            colors.hovered
        } else {
            colors.normal
        };
    }
}
