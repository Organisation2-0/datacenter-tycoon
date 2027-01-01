//! Hauptmenü mit klarer Trennung der beiden Spielmodi.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::ButtonColors;
use super::credits::{CreditsBackButton, CreditsOverlay, spawn_credits};
use super::theme::{self, label};
use crate::AppState;
use crate::core::session::{FreeBuildSave, TycoonSave};
use crate::persistence::{SLOT_COUNT, Slot, SlotInfo, slot_info};

pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::MainMenu), spawn_main_menu)
            .add_systems(Update, (refresh_main_menu, update_player_label).chain().run_if(in_state(AppState::MainMenu)))
            .add_observer(on_menu_activate)
            .add_observer(on_credits_back);
    }
}

#[derive(Component, Clone, Copy, Debug)]
enum MenuButton {
    /// Spielstand-Platz wählen (nur im Hauptmenü).
    SelectSlot(Slot, u8),
    PlayTycoon,
    ResetTycoon,
    PlayFreeBuild,
    ResetFreeBuild,
    Credits,
    Graphics,
    Settings,
    Profile,
    Multiplayer,
    PcBenchmark,
    Quit,
}

/// Zeile „Spieler: Name“ im Menü.
#[derive(Component)]
struct PlayerLabel;

fn update_player_label(
    profile: Res<crate::persistence::ActiveProfile>,
    mut text: Query<&mut Text, With<PlayerLabel>>,
) {
    for mut text in &mut text {
        let wanted = format!("Spieler: {}", profile.0.name);
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

#[derive(Component)]
pub struct MenuRoot;

fn spawn_main_menu(
    mut commands: Commands,
    tycoon: Res<TycoonSave>,
    free: Res<FreeBuildSave>,
    profile: Res<crate::persistence::ActiveProfile>,
    branding: Res<super::branding::Branding>,
) {
    build_main_menu(&mut commands, &tycoon, &free, &profile, &branding);
}

/// Baut das Menü neu, wenn sich Spielstände ändern (Laden beim Start, Profilwechsel, Zurücksetzen).
fn refresh_main_menu(
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    tycoon: Res<TycoonSave>,
    free: Res<FreeBuildSave>,
    profile: Res<crate::persistence::ActiveProfile>,
    branding: Res<super::branding::Branding>,
) {
    if tycoon.is_changed() || free.is_changed() {
        for root in &roots {
            commands.entity(root).despawn();
        }
        build_main_menu(&mut commands, &tycoon, &free, &profile, &branding);
    }
}

fn build_main_menu(
    commands: &mut Commands,
    tycoon: &TycoonSave,
    free: &FreeBuildSave,
    profile: &crate::persistence::ActiveProfile,
    branding: &super::branding::Branding,
) {
    let summary = |slot: Slot| {
        move |data: &crate::core::session::SessionData| {
            format!(
                "Spielstand {} von {SLOT_COUNT} · {} · Konto {}",
                slot.selected() + 1,
                crate::core::economy::format_clock(data.clock_hours),
                data.wallet.display()
            )
        }
    };
    let tycoon_info = tycoon.0.as_ref().map(summary(Slot::Tycoon));
    let free_info = free.0.as_ref().map(summary(Slot::FreeBuild));
    let slots = |slot: Slot| (0..SLOT_COUNT).map(|i| slot_info(slot, i)).collect::<Vec<_>>();

    commands
        .spawn((
            Name::new("Hauptmenü"),
            MenuRoot,
            DespawnOnExit(AppState::MainMenu),
            // Transparent: dahinter läuft die 3D-Vorschau (siehe `showcase`).
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Row,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Menüleiste"),
                Node {
                    width: px(600),
                    min_width: px(600),
                    height: percent(100),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(48), px(32)),
                    row_gap: px(10),
                    border: UiRect::right(px(1)),
                    ..default()
                },
                super::skin::Panel::Dark,
            ))
            .with_children(|panel| {
                // Logo oben rechts in der Menüleiste.
                panel.spawn((
                    Name::new("Logo"),
                    ImageNode::new(branding.logo.clone()),
                    Node {
                        position_type: PositionType::Absolute,
                        right: px(40),
                        top: px(36),
                        width: px(104),
                        height: px(104),
                        ..default()
                    },
                ));
                panel.spawn((PlayerLabel, label(format!("Spieler: {}", profile.0.name), 15.0, theme::MONEY)));
                panel.spawn(label("SIMULATION  ·  BAUEN  ·  BETREIBEN", 13.0, theme::ACCENT));
                panel.spawn(label("DATACENTER", 64.0, theme::TEXT));
                panel.spawn((
                    Node {
                        margin: UiRect::top(px(-22)),
                        ..default()
                    },
                    label("TYCOON", 64.0, theme::ACCENT),
                ));
                panel.spawn(label(
                    "Vom rostigen Keller-Rack zum KI-Datacenter",
                    19.0,
                    theme::TEXT_DIM,
                ));

                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(14),
                        margin: UiRect::top(px(18)),
                        ..default()
                    })
                    .with_children(|cards| {
                        mode_card(
                            cards,
                            "TYCOON-MODUS",
                            "Karriere",
                            "Start im dunklen Keller mit einem rostigen Regal und                              verstaubten Gebraucht-GPUs. Begrenztes Budget, Strom,                              Hitze und Verschleiß – grinde dich hoch.",
                            tycoon_info,
                            Slot::Tycoon,
                            slots(Slot::Tycoon),
                            MenuButton::PlayTycoon,
                            MenuButton::ResetTycoon,
                        );
                        mode_card(
                            cards,
                            "FREE-BUILD-MODUS",
                            "Sandbox",
                            "Unbegrenztes Budget, alle Racks, High-End-GPUs und                              Netzteile sofort freigeschaltet – mit eigenem,                              getrenntem Spielstand.",
                            free_info,
                            Slot::FreeBuild,
                            slots(Slot::FreeBuild),
                            MenuButton::PlayFreeBuild,
                            MenuButton::ResetFreeBuild,
                        );
                    });

                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        width: px(504),
                        column_gap: px(10),
                        row_gap: px(10),
                        margin: UiRect::top(px(4)),
                        ..default()
                    })
                    .with_children(|row| {
                        for (button, text) in [
                            (MenuButton::Multiplayer, "Mehrspieler"),
                            (MenuButton::PcBenchmark, "Benchmark"),
                            (MenuButton::Graphics, "Grafik"),
                            (MenuButton::Settings, "Einstellungen"),
                            (MenuButton::Profile, "Profil"),
                            (MenuButton::Credits, "Credits"),
                            (MenuButton::Quit, "Beenden"),
                        ] {
                            row.spawn((
                                theme::button_base(theme::default_button_colors()),
                                button,
                                Node {
                                    padding: UiRect::axes(px(12), px(8)),
                                    border_radius: BorderRadius::all(px(6)),
                                    ..default()
                                },
                                children![label(text, 17.0, theme::TEXT)],
                            ));
                        }
                    });

                panel.spawn(label(
                    "Steuerung und Tastenbelegung: Einstellungen → Steuerung",
                    13.0,
                    theme::TEXT_DIM,
                ));
                panel.spawn(label("Ein Spiel von Organisation 2.0", 13.0, theme::ACCENT));
            });
        });
}

fn mode_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    subtitle: &str,
    description: &str,
    save_info: Option<String>,
    slot: Slot,
    slots: Vec<Option<SlotInfo>>,
    play: MenuButton,
    reset: MenuButton,
) {
    parent
        .spawn((
            Node {
                width: px(504),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(8),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            super::skin::Panel::Card,
        ))
        .with_children(|card| {
            card.spawn(label(title, 24.0, theme::TEXT));
            card.spawn(label(subtitle, 16.0, theme::ACCENT));
            card.spawn((
                Node {
                    width: px(464),
                    ..default()
                },
                label(description, 14.0, theme::TEXT_DIM),
            ));
            // Spielstand-Plätze: gefüllte Plätze hell, leere gedimmt, der gewählte hervorgehoben.
            card.spawn(Node { align_items: AlignItems::Center, column_gap: px(6), ..default() })
                .with_children(|row| {
                    row.spawn(label("Spielstand:", 14.0, theme::TEXT_DIM));
                    for (i, info) in slots.iter().enumerate() {
                        let selected = i as u8 == slot.selected();
                        row.spawn((
                            theme::button_base(if selected {
                                ButtonColors {
                                    normal: Color::srgb(0.08, 0.32, 0.45),
                                    hovered: Color::srgb(0.12, 0.45, 0.62),
                                }
                            } else {
                                theme::default_button_colors()
                            }),
                            MenuButton::SelectSlot(slot, i as u8),
                            Node {
                                padding: UiRect::axes(px(14), px(5)),
                                border_radius: BorderRadius::all(px(5)),
                                ..default()
                            },
                            children![label(
                                (i + 1).to_string(),
                                16.0,
                                if info.is_some() { theme::TEXT } else { theme::TEXT_DIM }
                            )],
                        ));
                    }
                });
            let save_exists = save_info.is_some();
            card.spawn(label(
                save_info.unwrap_or_else(|| "Noch kein Spielstand".to_string()),
                14.0,
                if save_exists { theme::MONEY } else { theme::TEXT_DIM },
            ));

            card.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(12),
                margin: UiRect::top(px(4)),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|buttons| {
                buttons.spawn((
                    theme::button_base(ButtonColors {
                        normal: Color::srgb(0.08, 0.32, 0.45),
                        hovered: Color::srgb(0.12, 0.45, 0.62),
                    }),
                    play,
                    Node {
                        padding: UiRect::axes(px(22), px(10)),
                        border_radius: BorderRadius::all(px(6)),
                        ..default()
                    },
                    children![label(
                        if save_exists { "Fortsetzen" } else { "Starten" },
                        20.0,
                        theme::TEXT
                    )],
                ));
                if save_exists {
                    buttons.spawn((
                        theme::button_base(theme::default_button_colors()),
                        reset,
                        Node {
                            padding: UiRect::axes(px(16), px(10)),
                            border_radius: BorderRadius::all(px(6)),
                            ..default()
                        },
                        children![label("Neu beginnen", 18.0, theme::WARN)],
                    ));
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn on_menu_activate(
    activate: On<Activate>,
    mut commands: Commands,
    overlay: Query<(), With<CreditsOverlay>>,
    mut graphics_menu: ResMut<super::graphics_menu::GraphicsMenu>,
    mut settings_menu: ResMut<super::settings_menu::SettingsMenu>,
    mut multiplayer: ResMut<crate::multiplayer::Multiplayer>,
    mut select_slot: MessageWriter<crate::persistence::SelectSlot>,
    mut pc_bench: ResMut<crate::pcbench::PcBench>,
    profile: Res<crate::persistence::ActiveProfile>,
    buttons: Query<&MenuButton>,
    mut next_state: ResMut<NextState<AppState>>,
    mut tycoon: ResMut<TycoonSave>,
    mut free: ResMut<FreeBuildSave>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    match button {
        MenuButton::SelectSlot(slot, index) => {
            select_slot.write(crate::persistence::SelectSlot { slot: *slot, index: *index });
        }
        MenuButton::PlayTycoon => next_state.set(AppState::TycoonMode),
        MenuButton::ResetTycoon => {
            // Nur der Tycoon-Spielstand wird verworfen – Free-Build bleibt unberührt.
            tycoon.0 = None;
            crate::persistence::delete_save(crate::persistence::Slot::Tycoon);
            next_state.set(AppState::TycoonMode);
        }
        MenuButton::PlayFreeBuild => next_state.set(AppState::FreeBuildMode),
        MenuButton::ResetFreeBuild => {
            free.0 = None;
            crate::persistence::delete_save(crate::persistence::Slot::FreeBuild);
            next_state.set(AppState::FreeBuildMode);
        }
        MenuButton::Multiplayer => multiplayer.open = true,
        MenuButton::PcBenchmark => {
            multiplayer.open = false;
            pc_bench.phase = crate::pcbench::Phase::Choose;
        }
        MenuButton::Graphics => graphics_menu.open = true,
        MenuButton::Settings => super::settings_menu::open_settings(&mut settings_menu, &profile.0),
        MenuButton::Profile => super::settings_menu::open_profile(&mut settings_menu, &profile.0),
        MenuButton::Credits => {
            if overlay.is_empty() {
                spawn_credits(&mut commands);
            }
        }
        MenuButton::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

fn on_credits_back(
    activate: On<Activate>,
    buttons: Query<(), With<CreditsBackButton>>,
    overlay: Query<Entity, With<CreditsOverlay>>,
    mut commands: Commands,
) {
    if buttons.contains(activate.entity) {
        for entity in &overlay {
            commands.entity(entity).despawn();
        }
    }
}
