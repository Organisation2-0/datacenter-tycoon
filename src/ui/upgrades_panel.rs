//! Upgrades (nur Tycoon, Standard-Taste **U**): teure Dauer-Boni für die späte Spielphase.
//! Oben Level und Fortschritt samt Übersicht der Funktionsfreischaltungen, darunter die
//! Upgrade-Reihen mit je drei Rängen.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::hud::{Toasts, price_label};
use super::skin::Panel;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::controls::{Bind, Keybinds};
use crate::core::economy::format_money;
use crate::core::progress::{
    Feature, RANKS, Track, level_for_earnings, level_progress, level_title,
};
use crate::core::session::{ActiveSession, Environment};
use crate::persistence::ActiveProfile;

pub struct UpgradesPanelPlugin;

impl Plugin for UpgradesPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UpgradesOpen>()
            .init_resource::<UpgradesView>()
            .add_systems(Update, (toggle, sync).chain().run_if(in_state(AppState::TycoonMode)))
            .add_systems(OnExit(AppState::TycoonMode), close)
            .add_observer(on_action);
    }
}

/// Ist das Upgrade-Fenster offen?
#[derive(Resource, Default)]
pub struct UpgradesOpen(pub bool);

#[derive(Resource, Default)]
struct UpgradesView {
    dirty: bool,
    since_rebuild: f32,
}

#[derive(Component)]
struct UpgradesRoot;

#[derive(Component, Clone, Copy, Debug)]
enum UpAction {
    Close,
    Buy(Track),
    Move,
}

const GREEN: Color = Color::srgb(0.10, 0.30, 0.20);
const GREEN_HOVER: Color = Color::srgb(0.14, 0.42, 0.28);
const CARD: Color = Color::srgb(0.08, 0.11, 0.16);
const BAR_BG: Color = Color::srgb(0.13, 0.17, 0.23);

fn close(mut open: ResMut<UpgradesOpen>) {
    open.0 = false;
}

#[allow(clippy::too_many_arguments)]
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<Keybinds>,
    mut open: ResMut<UpgradesOpen>,
    mut view: ResMut<UpgradesView>,
    market: Res<super::marketplace::MarketOpen>,
    hosting: Res<super::hosting_panel::HostingOpen>,
    shop: Res<super::drawer::ShopUi>,
    settings: Res<super::settings_menu::SettingsMenu>,
    session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    // Andere Vollbild-Fenster haben Vorrang.
    if market.0 || hosting.0 || shop.open || settings.open {
        if open.0 {
            open.0 = false;
            view.dirty = true;
        }
        return;
    }
    if binds.just_pressed(&keys, Bind::Upgrades) || (open.0 && keys.just_pressed(KeyCode::Escape)) {
        if !open.0 && let Some(message) = session.locked(Feature::Upgrades) {
            toasts.push(message);
            return;
        }
        open.0 = !open.0;
        view.dirty = true;
    }
}

fn level_bar(parent: &mut ChildSpawnerCommands, share: f32) {
    parent
        .spawn((
            Node { width: px(420), height: px(12), border_radius: BorderRadius::all(px(6)), ..default() },
            BackgroundColor(BAR_BG),
        ))
        .with_children(|track| {
            track.spawn((
                Node { width: percent(share * 100.0), height: percent(100), border_radius: BorderRadius::all(px(6)), ..default() },
                BackgroundColor(theme::ACCENT),
            ));
        });
}

/// Karte „Umzug“: nächster Raum samt Preis und Mindestlevel.
fn move_card(list: &mut ChildSpawnerCommands, current: Environment, level: u32, balance: f64, unlimited: bool) {
    list.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(14)),
            row_gap: px(6),
            border_radius: BorderRadius::all(px(8)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CARD),
    ))
    .with_children(|card| {
        card.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
            .with_children(|row| {
                row.spawn(label("Umzug", 17.0, theme::TEXT));
                row.spawn(label(format!("Aktuell: {}", current.label()), 13.0, theme::MONEY));
            });
        let Some(next) = current.next() else {
            card.spawn(label("Du betreibst bereits das größte Rechenzentrum.", 12.0, theme::TEXT_DIM));
            return;
        };
        let Some((min_level, cost)) = next.move_in() else { return };
        card.spawn(label(
            format!("Nächste Stufe: {}. {}", next.label(), next.blurb()),
            12.0,
            theme::TEXT_DIM,
        ));
        card.spawn(label(
            "Racks, Tische, Geräte und Kabel ziehen mit um und behalten ihre Reihenfolge.",
            12.0,
            theme::TEXT_DIM,
        ));
        let ready = level >= min_level && (unlimited || balance >= cost);
        card.spawn((
            theme::button_base(ButtonColors {
                normal: if ready { GREEN } else { theme::BUTTON },
                hovered: if ready { GREEN_HOVER } else { theme::BUTTON_HOVER },
            }),
            UpAction::Move,
            Node {
                padding: UiRect::axes(px(16), px(6)),
                border_radius: BorderRadius::all(px(5)),
                align_self: AlignSelf::FlexEnd,
                ..default()
            },
            children![label(
                if level < min_level {
                    format!("{} ab Level {min_level}", next.label())
                } else {
                    format!("Umziehen {}", price_label(cost))
                },
                13.0,
                theme::TEXT
            )],
        ));
    });
}

fn track_card(list: &mut ChildSpawnerCommands, track: Track, rank: usize, level: u32, balance: f64, unlimited: bool) {
    let ranks = track.ranks();
    list.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(14)),
            row_gap: px(6),
            border_radius: BorderRadius::all(px(8)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CARD),
    ))
    .with_children(|card| {
        card.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
            .with_children(|row| {
                row.spawn(label(format!("{} ({rank}/{RANKS})", track.label()), 17.0, theme::TEXT));
                if rank > 0 {
                    row.spawn(label(format!("Aktiv: {}", track.effect_text(&ranks[rank - 1])), 13.0, theme::MONEY));
                }
            });
        card.spawn(label(track.blurb(), 12.0, theme::TEXT_DIM));
        // Die drei Ränge nebeneinander.
        card.spawn(Node { column_gap: px(8), ..default() }).with_children(|row| {
            for (i, r) in ranks.iter().enumerate() {
                let owned = i < rank;
                row.spawn((
                    Node {
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(px(8)),
                        border_radius: BorderRadius::all(px(5)),
                        ..default()
                    },
                    BackgroundColor(if owned { GREEN } else { BAR_BG }),
                ))
                .with_children(|cell| {
                    cell.spawn(label(format!("Rang {}", i + 1), 12.0, theme::TEXT_DIM));
                    cell.spawn(label(track.effect_text(r), 13.0, theme::TEXT));
                    if owned {
                        cell.spawn(label("gekauft", 12.0, theme::MONEY));
                    } else {
                        let color = if level < r.min_level { theme::WARN } else { theme::TEXT_DIM };
                        cell.spawn(label(format!("Level {} · {}", r.min_level, price_label(r.cost)), 12.0, color));
                    }
                });
            }
        });
        if let Some(next) = ranks.get(rank) {
            let ready = level >= next.min_level && (unlimited || balance >= next.cost);
            card.spawn((
                theme::button_base(ButtonColors {
                    normal: if ready { GREEN } else { theme::BUTTON },
                    hovered: if ready { GREEN_HOVER } else { theme::BUTTON_HOVER },
                }),
                UpAction::Buy(track),
                Node {
                    padding: UiRect::axes(px(16), px(6)),
                    border_radius: BorderRadius::all(px(5)),
                    align_self: AlignSelf::FlexEnd,
                    ..default()
                },
                children![label(
                    if level < next.min_level {
                        format!("Ab Level {}", next.min_level)
                    } else {
                        format!("Kaufen {}", price_label(next.cost))
                    },
                    13.0,
                    theme::TEXT
                )],
            ));
        }
    });
}

fn sync(
    mut commands: Commands,
    time: Res<Time<Real>>,
    open: Res<UpgradesOpen>,
    mut view: ResMut<UpgradesView>,
    session: ActiveSession,
    profile: Res<ActiveProfile>,
    memory: Res<super::scroll::ScrollMemory>,
    root: Option<Single<Entity, (With<UpgradesRoot>, Without<super::anim::Closing>)>>,
) {
    view.since_rebuild += time.delta_secs();
    if open.is_changed() || (open.0 && view.since_rebuild > 0.5) {
        view.dirty = true;
    }
    if !view.dirty {
        return;
    }
    view.dirty = false;
    view.since_rebuild = 0.0;
    if let Some(root) = &root {
        if open.0 {
            commands.entity(**root).despawn();
        } else {
            super::anim::close(&mut commands, **root, true, super::anim::enabled(&profile));
        }
    }
    if !open.0 {
        return;
    }
    let Some(data) = session.get() else { return };
    let level = level_for_earnings(data.total_earned);
    let (share, next) = level_progress(data.total_earned);
    let balance = data.wallet.balance();
    let unlimited = data.wallet.is_unlimited();

    commands
        .spawn((
            Name::new("Upgrades"),
            UpgradesRoot,
            super::anim::AnimOpen { key: "upgrades", overlay: true },
            DespawnOnExit(AppState::TycoonMode),
            BlocksWorld,
            GlobalZIndex(6),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Panel::Dark,
                    Node {
                        width: px(1000),
                        max_width: percent(96),
                        height: px(760),
                        max_height: percent(94),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(px(20)),
                        row_gap: px(12),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|window| {
                    window
                        .spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|bar_row| {
                            bar_row.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                                t.spawn(label("UPGRADES", 26.0, theme::ACCENT));
                                t.spawn(label(
                                    "Teure Dauer-Boni für die späte Spielphase – jeder Rang braucht ein Mindestlevel",
                                    12.0,
                                    theme::TEXT_DIM,
                                ));
                            });
                            bar_row.spawn(Node { align_items: AlignItems::Center, column_gap: px(14), ..default() }).with_children(|r| {
                                r.spawn(label(format!("Konto: {}", data.wallet.display()), 15.0, theme::TEXT));
                                r.spawn((
                                    theme::button_base(ButtonColors { normal: theme::BUTTON, hovered: theme::BUTTON_HOVER }),
                                    UpAction::Close,
                                    Node { padding: UiRect::axes(px(12), px(7)), border_radius: BorderRadius::all(px(5)), ..default() },
                                    children![label("Schließen", 14.0, theme::TEXT)],
                                ));
                            });
                        });

                    // Level und Freischaltungen.
                    window
                        .spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(6), flex_shrink: 0.0, ..default() })
                        .with_children(|col| {
                            col.spawn(label(format!("Level {level} – {}", level_title(level)), 20.0, theme::TEXT));
                            level_bar(col, share);
                            col.spawn(label(
                                match next {
                                    Some(target) => format!(
                                        "Gesamtumsatz {} von {} für Level {}",
                                        format_money(data.total_earned),
                                        format_money(target),
                                        level + 1
                                    ),
                                    None => format!("Höchstes Level erreicht – Gesamtumsatz {}", format_money(data.total_earned)),
                                },
                                12.0,
                                theme::TEXT_DIM,
                            ));
                            col.spawn(Node { column_gap: px(18), flex_wrap: FlexWrap::Wrap, row_gap: px(4), ..default() })
                                .with_children(|row| {
                                    for feature in Feature::ALL {
                                        let open = level >= feature.required_level();
                                        row.spawn(label(
                                            if open {
                                                format!("✔ {}", feature.label())
                                            } else {
                                                format!("🔒 {} (Level {})", feature.label(), feature.required_level())
                                            },
                                            13.0,
                                            if open { theme::MONEY } else { theme::WARN },
                                        ));
                                    }
                                });
                        });

                    window.spawn((
                        super::scroll::ScrollArea("upgrades"),
                        memory.start("upgrades"),
                        Node {
                            flex_grow: 1.0,
                            min_height: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(8),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                    ))
                    .with_children(|list| {
                        move_card(list, data.environment, level, balance, unlimited);
                        for track in Track::ALL {
                            track_card(list, track, data.upgrades.rank(track), level, balance, unlimited);
                        }
                    });
                });
        });
}

fn on_action(
    activate: On<Activate>,
    actions: Query<&UpAction>,
    mut open: ResMut<UpgradesOpen>,
    mut view: ResMut<UpgradesView>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
    mut reenter: ResMut<crate::building::sandbox::ReenterTycoon>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    view.dirty = true;
    match *action {
        UpAction::Close => open.0 = false,
        UpAction::Move => {
            let Some(data) = session.get_mut() else { return };
            let level = level_for_earnings(data.total_earned);
            match data.buy_move(level) {
                Ok(env) => {
                    toasts.push(format!("Umzug abgeschlossen: willkommen im neuen Raum – {}!", env.label()));
                    open.0 = false;
                    reenter.0 = true;
                    next_state.set(AppState::MainMenu);
                }
                Err(message) => toasts.push(message),
            }
        }
        UpAction::Buy(track) => {
            let Some(data) = session.get_mut() else { return };
            let level = level_for_earnings(data.total_earned);
            let mut upgrades = data.upgrades.clone();
            match upgrades.buy(track, level, &mut data.wallet) {
                Ok(rank) => {
                    data.upgrades = upgrades;
                    toasts.push(format!("Upgrade gekauft: {} ({})", track.label(), track.effect_text(&rank)));
                }
                Err(message) => toasts.push(message),
            }
        }
    }
}
