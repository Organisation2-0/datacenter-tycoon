//! Inventar & Shop als Vollbild-Fenster (Standard-Taste **Tab**, wie die Kleinanzeigen).
//!
//! * **Tycoon:** Reiter „Inventar“ (eigene Teile mit Zustand, verkaufen, reparieren) und „Shop“
//!   (kaufen ins Inventar, nur freigeschaltete Stufen, begrenzt durch das Konto).
//! * **Free-Build:** kompletter, unbegrenzter Hardware-Katalog.
//!
//! Gefiltert wird nach Komponente (Gehäuse, CPU, RAM, GPU …), per Suchtext, Sortierung und –
//! im Shop – „nur Bezahlbares“. Ein Teil aus dem Inventar/Katalog nimmt man mit „In die Hand“:
//! Das Fenster schließt sich, das Teil hängt am Cursor und wird über einem Platz abgesetzt.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui_widgets::Activate;

use super::hud::{Toasts, price_label};
use super::skin::Panel;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors, UiDirty};
use crate::building::maintenance::REPAIR_SHARE;
use crate::building::placement::{Held, HeldItem, HeldOrigin};
use crate::controls::Keybinds;
use crate::core::catalog::{Category, ItemKind};
use crate::core::economy::sell_price_at;
use crate::core::session::ActiveSession;
use crate::core::wear::Condition;
use crate::persistence::ActiveProfile;
use crate::{AppState, InGame};

pub struct DrawerPlugin;

impl Plugin for DrawerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShopUi>()
            .add_systems(
                Update,
                (toggle_shop, type_search, sync_shop, scroll_shop).chain().run_if(in_state(InGame)),
            )
            .add_systems(OnEnter(AppState::MainMenu), close_shop)
            .add_observer(on_shop_action);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ShopTab {
    #[default]
    Inventory,
    Shop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Sort {
    #[default]
    Standard,
    PriceAsc,
    PriceDesc,
}

/// Zustand des Fensters (Filter bleiben beim erneuten Öffnen erhalten).
#[derive(Resource, Default)]
pub struct ShopUi {
    pub open: bool,
    tab: ShopTab,
    category: Option<Category>,
    search: String,
    typing: bool,
    affordable_only: bool,
    sort: Sort,
    scroll: f32,
    dirty: bool,
}

#[derive(Component)]
struct ShopRoot;

#[derive(Component)]
struct ShopList;

#[derive(Component, Clone, Copy, Debug)]
enum ShopAction {
    Close,
    Tab(ShopTab),
    Filter(Option<Category>),
    Sort(Sort),
    Affordable,
    FocusSearch,
    ClearSearch,
    /// Teil aus dem Inventar in die Hand nehmen (Tycoon).
    TakeInventory(u64),
    /// Neues Teil aus dem Katalog in die Hand nehmen (Free-Build).
    TakeCatalog(ItemKind),
    /// Teil kaufen und ins Inventar legen (Tycoon-Shop).
    Buy(ItemKind),
    /// Defektes Teil aus dem Inventar reparieren lassen.
    Repair(u64),
    /// Teil aus dem Inventar an den Ankäufer verkaufen (weniger als der Einkaufspreis).
    Sell(u64),
    OpenMarket,
    OpenHosting,
    OpenBenchmark,
}

const GREEN: Color = Color::srgb(0.10, 0.30, 0.20);
const GREEN_HOVER: Color = Color::srgb(0.14, 0.42, 0.28);
const BLUE: Color = Color::srgb(0.08, 0.32, 0.45);
const BLUE_HOVER: Color = Color::srgb(0.12, 0.45, 0.62);
const CARD: Color = Color::srgb(0.08, 0.11, 0.16);

fn close_shop(mut shop: ResMut<ShopUi>) {
    shop.open = false;
    shop.typing = false;
}

fn toggle_shop(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<Keybinds>,
    mut shop: ResMut<ShopUi>,
    market: Res<super::marketplace::MarketOpen>,
    settings: Res<super::settings_menu::SettingsMenu>,
    hosting: Res<super::hosting_panel::HostingOpen>,
) {
    // Kleinanzeigen, Vermietung und Einstellungen haben Vorrang.
    if market.0 || settings.open || hosting.0 {
        if shop.open {
            shop.open = false;
            shop.typing = false;
        }
        return;
    }
    if shop.open && shop.typing && keys.just_pressed(KeyCode::Escape) {
        shop.typing = false;
        shop.dirty = true;
        return;
    }
    if binds.just_pressed(&keys, crate::controls::Bind::Catalog) || (shop.open && keys.just_pressed(KeyCode::Escape)) {
        shop.open = !shop.open;
        shop.typing = false;
        shop.dirty = true;
    }
}

/// Tastatureingabe in das Suchfeld (die Spielaktionen ruhen dabei, siehe `Keybinds::typing`).
fn type_search(
    mut events: MessageReader<KeyboardInput>,
    mut shop: ResMut<ShopUi>,
    mut binds: ResMut<Keybinds>,
) {
    binds.typing = shop.open && shop.typing;
    if !(shop.open && shop.typing) {
        events.clear();
        return;
    }
    for event in events.read() {
        if !event.state.is_pressed() {
            continue;
        }
        match &event.logical_key {
            Key::Backspace => {
                shop.search.pop();
            }
            Key::Enter => shop.typing = false,
            _ => {
                if let Some(text) = &event.text {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        if shop.search.chars().count() < 40 {
                            shop.search.push(c);
                        }
                    }
                }
            }
        }
        shop.dirty = true;
        shop.scroll = 0.0;
    }
}

fn scroll_shop(
    scroll: Res<AccumulatedMouseScroll>,
    mut shop: ResMut<ShopUi>,
    list: Option<Single<(&RelativeCursorPosition, &mut ScrollPosition), With<ShopList>>>,
) {
    let Some(list) = list else { return };
    let (cursor, mut position) = list.into_inner();
    if scroll.delta.y == 0.0 || !cursor.cursor_over() {
        return;
    }
    let pixels = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y * 50.0,
        MouseScrollUnit::Pixel => scroll.delta.y,
    };
    position.0.y = (position.0.y - pixels).max(0.0);
    shop.scroll = position.0.y;
}

/// Ein Eintrag der Liste.
struct Entry {
    title: String,
    spec: String,
    category: Category,
    /// Zeile unter dem Namen (Preis / Zustand) mit Farbe.
    info: String,
    info_color: Color,
    buttons: Vec<(ShopAction, String, Color, Color)>,
    sort_price: f64,
}

fn entries(data: &crate::core::session::SessionData, is_tycoon: bool, shop: &ShopUi) -> Vec<Entry> {
    let mut out = Vec::new();
    if !is_tycoon {
        for kind in ItemKind::all() {
            out.push(Entry {
                title: kind.name(),
                spec: kind.spec_line(),
                category: kind.category(),
                info: format!("Neupreis {}", price_label(kind.price())),
                info_color: theme::TEXT_DIM,
                buttons: vec![(ShopAction::TakeCatalog(kind), "In die Hand".into(), BLUE, BLUE_HOVER)],
                sort_price: kind.price(),
            });
        }
    } else if shop.tab == ShopTab::Inventory {
        for item in &data.inventory {
            let sell = sell_price_at(item.kind.price(), &item.condition, data.upgrades.resale_share());
            let mut buttons = Vec::new();
            let (info, info_color) = if item.condition.broken {
                let cost = (item.kind.price() * REPAIR_SHARE).max(5.0).round();
                buttons.push((ShopAction::Repair(item.uid), format!("Reparieren {}", price_label(cost)), BLUE, BLUE_HOVER));
                ("DEFEKT".to_string(), theme::WARN)
            } else {
                buttons.push((ShopAction::TakeInventory(item.uid), "In die Hand".into(), BLUE, BLUE_HOVER));
                (item.condition.label().to_string(), theme::TEXT_DIM)
            };
            buttons.push((ShopAction::Sell(item.uid), format!("Verkaufen {}", price_label(sell)), theme::BUTTON, theme::BUTTON_HOVER));
            out.push(Entry {
                title: item.kind.name(),
                spec: item.kind.spec_line(),
                category: item.kind.category(),
                info,
                info_color,
                buttons,
                sort_price: sell,
            });
        }
    } else {
        for kind in ItemKind::all().filter(|k| k.tier() <= data.max_tier) {
            let affordable = data.wallet.can_afford(kind.price());
            if shop.affordable_only && !affordable {
                continue;
            }
            out.push(Entry {
                title: kind.name(),
                spec: kind.spec_line(),
                category: kind.category(),
                info: if affordable { "Neu".to_string() } else { "Zu teuer".to_string() },
                info_color: if affordable { theme::TEXT_DIM } else { theme::WARN },
                buttons: vec![(
                    ShopAction::Buy(kind),
                    format!("Kaufen {}", price_label(kind.price())),
                    if affordable { GREEN } else { theme::BUTTON },
                    if affordable { GREEN_HOVER } else { theme::BUTTON_HOVER },
                )],
                sort_price: kind.price(),
            });
        }
    }
    out
}

fn chip(parent: &mut ChildSpawnerCommands, action: ShopAction, text: String, selected: bool) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: if selected { BLUE } else { theme::BUTTON },
            hovered: if selected { BLUE_HOVER } else { theme::BUTTON_HOVER },
        }),
        action,
        Node {
            padding: UiRect::axes(px(12), px(7)),
            border_radius: BorderRadius::all(px(5)),
            flex_shrink: 0.0,
            ..default()
        },
        children![label(text, 14.0, theme::TEXT)],
    ));
}

fn card(list: &mut ChildSpawnerCommands, entry: &Entry) {
    list.spawn((
        Node {
            width: px(272),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::all(px(12)),
            row_gap: px(8),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(CARD),
    ))
    .with_children(|card| {
        card.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(3),
            width: px(248),
            ..default()
        })
        .with_children(|text| {
            text.spawn(label(entry.category.label(), 11.0, theme::ACCENT));
            text.spawn(label(entry.title.clone(), 16.0, theme::TEXT));
            text.spawn(label(entry.spec.clone(), 12.0, theme::TEXT_DIM));
            text.spawn(label(entry.info.clone(), 13.0, entry.info_color));
        });
        card.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(6),
            ..default()
        })
        .with_children(|buttons| {
            for (action, text, normal, hovered) in &entry.buttons {
                buttons.spawn((
                    theme::button_base(ButtonColors { normal: *normal, hovered: *hovered }),
                    *action,
                    Node {
                        padding: UiRect::axes(px(10), px(7)),
                        border_radius: BorderRadius::all(px(5)),
                        flex_grow: 1.0,
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    children![label(text.clone(), 13.0, theme::TEXT)],
                ));
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn sync_shop(
    mut commands: Commands,
    mut shop: ResMut<ShopUi>,
    mut dirty: ResMut<UiDirty>,
    session: ActiveSession,
    profile: Res<ActiveProfile>,
    alerts: Res<super::marketplace::MarketAlerts>,
    root: Option<Single<Entity, (With<ShopRoot>, Without<super::anim::Closing>)>>,
    state: Res<State<AppState>>,
    memory: Res<super::scroll::ScrollMemory>,
) {
    if dirty.0 {
        shop.dirty = true;
        dirty.0 = false;
    }
    if alerts.is_changed() {
        shop.dirty = true;
    }
    if !shop.open {
        if let Some(root) = root {
            super::anim::close(&mut commands, *root, true, super::anim::enabled(&profile));
        }
        return;
    }
    if root.is_some() && !shop.dirty {
        return;
    }
    let Some(data) = session.get() else { return };
    shop.dirty = false;
    if let Some(root) = root {
        commands.entity(*root).despawn();
    }
    let is_tycoon = session.is_tycoon();
    if !is_tycoon {
        shop.tab = ShopTab::Inventory;
    }

    // Filtern und sortieren.
    let all = entries(data, is_tycoon, &shop);
    let query = shop.search.trim().to_lowercase();
    let mut visible: Vec<&Entry> = all
        .iter()
        .filter(|e| shop.category.is_none_or(|c| e.category == c))
        .filter(|e| {
            query.is_empty()
                || e.title.to_lowercase().contains(&query)
                || e.spec.to_lowercase().contains(&query)
                || e.category.label().to_lowercase().contains(&query)
        })
        .collect();
    match shop.sort {
        Sort::Standard => {
            let order = |c: Category| Category::ORDER.iter().position(|o| *o == c).unwrap_or(99);
            visible.sort_by(|a, b| order(a.category).cmp(&order(b.category)).then_with(|| a.title.cmp(&b.title)));
        }
        Sort::PriceAsc => visible.sort_by(|a, b| a.sort_price.total_cmp(&b.sort_price)),
        Sort::PriceDesc => visible.sort_by(|a, b| b.sort_price.total_cmp(&a.sort_price)),
    }
    let count_in = |category: Option<Category>| all.iter().filter(|e| category.is_none_or(|c| e.category == c)).count();
    let title = if is_tycoon { "INVENTAR & SHOP" } else { "HARDWARE-KATALOG" };
    let money = data.wallet.display();
    let inventory_count = data.inventory.len();
    let alert_count = alerts.unseen.len();
    let search_shown = if shop.typing { format!("{}|", shop.search) } else if shop.search.is_empty() { "Suchen …".to_string() } else { shop.search.clone() };
    let search_color = if shop.search.is_empty() && !shop.typing { theme::TEXT_DIM } else { theme::TEXT };

    let root = commands
        .spawn((
            Name::new("Inventar und Shop"),
            ShopRoot,
            super::anim::AnimOpen { key: "shop", overlay: true },
            DespawnOnExit(*state.get()),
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
                        width: px(1240),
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
                    // Kopfzeile.
                    window
                        .spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|bar| {
                            bar.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                                t.spawn(label(title, 26.0, theme::ACCENT));
                                t.spawn(label("Teil auswählen, „In die Hand“ nehmen und im Raum absetzen", 12.0, theme::TEXT_DIM));
                            });
                            bar.spawn(Node { align_items: AlignItems::Center, column_gap: px(10), ..default() }).with_children(|right| {
                                right.spawn(label(format!("Konto: {money}"), 16.0, theme::MONEY));
                                if is_tycoon {
                                    let market_text = if alert_count > 0 {
                                        format!("Kleinanzeigen · {alert_count} Treffer")
                                    } else {
                                        "Kleinanzeigen".to_string()
                                    };
                                    chip(right, ShopAction::OpenMarket, market_text, alert_count > 0);
                                }
                                if is_tycoon {
                                    chip(right, ShopAction::OpenHosting, "Vermietung".into(), false);
                                }
                                chip(right, ShopAction::OpenBenchmark, "Benchmark".into(), false);
                                chip(right, ShopAction::Close, "Schließen".into(), false);
                            });
                        });

                    window
                        .spawn(Node {
                            flex_grow: 1.0,
                            min_height: px(0),
                            column_gap: px(16),
                            ..default()
                        })
                        .with_children(|body| {
                            // Seitenleiste: Reiter, Suche, Komponenten, Sortierung.
                            body.spawn((
                                super::scroll::ScrollArea("shop-side"),
                                memory.start("shop-side"),
                                Node {
                                    width: px(230),
                                    flex_shrink: 0.0,
                                    flex_direction: FlexDirection::Column,
                                    row_gap: px(5),
                                    overflow: Overflow::scroll_y(),
                                    ..default()
                                },
                            ))
                            .with_children(|side| {
                                if is_tycoon {
                                    chip(side, ShopAction::Tab(ShopTab::Inventory), format!("Inventar ({inventory_count})"), shop.tab == ShopTab::Inventory);
                                    chip(side, ShopAction::Tab(ShopTab::Shop), "Shop".into(), shop.tab == ShopTab::Shop);
                                }
                                side.spawn((
                                    theme::button_base(ButtonColors { normal: CARD, hovered: theme::BUTTON_HOVER }),
                                    ShopAction::FocusSearch,
                                    Node {
                                        padding: UiRect::axes(px(10), px(8)),
                                        margin: UiRect::top(px(8)),
                                        border: UiRect::all(px(1)),
                                        border_radius: BorderRadius::all(px(5)),
                                        ..default()
                                    },
                                    BorderColor::all(if shop.typing { theme::ACCENT } else { theme::BUTTON_HOVER }),
                                    children![label(search_shown, 14.0, search_color)],
                                ));
                                if !shop.search.is_empty() {
                                    chip(side, ShopAction::ClearSearch, "Suche löschen".into(), false);
                                }
                                side.spawn((label("Komponenten", 15.0, theme::ACCENT), Node { margin: UiRect::top(px(10)), ..default() }));
                                chip(side, ShopAction::Filter(None), format!("Alle ({})", count_in(None)), shop.category.is_none());
                                for category in Category::ORDER {
                                    let count = count_in(Some(category));
                                    if count == 0 && shop.category != Some(category) {
                                        continue;
                                    }
                                    chip(side, ShopAction::Filter(Some(category)), format!("{} ({count})", category.label()), shop.category == Some(category));
                                }
                                side.spawn((label("Sortieren", 15.0, theme::ACCENT), Node { margin: UiRect::top(px(10)), ..default() }));
                                for (sort, text) in [
                                    (Sort::Standard, "Nach Komponente"),
                                    (Sort::PriceAsc, "Preis aufsteigend"),
                                    (Sort::PriceDesc, "Preis absteigend"),
                                ] {
                                    chip(side, ShopAction::Sort(sort), text.into(), shop.sort == sort);
                                }
                                if is_tycoon && shop.tab == ShopTab::Shop {
                                    side.spawn((label("Filter", 15.0, theme::ACCENT), Node { margin: UiRect::top(px(10)), ..default() }));
                                    chip(side, ShopAction::Affordable, "Nur Bezahlbares".into(), shop.affordable_only);
                                }
                            });

                            body.spawn(Node {
                                flex_grow: 1.0,
                                min_width: px(0),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(8),
                                ..default()
                            })
                            .with_children(|main| {
                                main.spawn(label(format!("{} Teile", visible.len()), 15.0, theme::TEXT_DIM));
                                main.spawn((
                                    ShopList,
                                    RelativeCursorPosition::default(),
                                    ScrollPosition(Vec2::new(0.0, shop.scroll)),
                                    Node {
                                        flex_grow: 1.0,
                                        min_height: px(0),
                                        flex_direction: FlexDirection::Row,
                                        flex_wrap: FlexWrap::Wrap,
                                        align_content: AlignContent::FlexStart,
                                        column_gap: px(12),
                                        row_gap: px(12),
                                        overflow: Overflow::scroll_y(),
                                        ..default()
                                    },
                                ))
                                .with_children(|list| {
                                    if visible.is_empty() {
                                        let hint = if is_tycoon && shop.tab == ShopTab::Inventory && shop.search.is_empty() && shop.category.is_none() {
                                            "Dein Inventar ist leer – kaufe Hardware im Shop oder bei den Kleinanzeigen."
                                        } else {
                                            "Nichts gefunden – passe Suche oder Komponenten-Filter an."
                                        };
                                        list.spawn(label(hint, 14.0, theme::TEXT_DIM));
                                    }
                                    for entry in &visible {
                                        card(list, entry);
                                    }
                                });
                            });
                        });
                });
        })
        .id();
    let _ = root;
}

#[allow(clippy::too_many_arguments)]
fn on_shop_action(
    activate: On<Activate>,
    actions: Query<&ShopAction>,
    mut shop: ResMut<ShopUi>,
    mut market: ResMut<super::marketplace::MarketOpen>,
    mut hosting: ResMut<super::hosting_panel::HostingOpen>,
    mut bench_open: ResMut<super::benchmark_panel::BenchmarkOpen>,
    mut session: ActiveSession,
    mut held: ResMut<Held>,
    mut toasts: ResMut<Toasts>,
    mut dirty: ResMut<UiDirty>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    shop.dirty = true;
    match *action {
        ShopAction::Close => {
            shop.open = false;
            shop.typing = false;
            return;
        }
        ShopAction::Tab(tab) => {
            shop.tab = tab;
            shop.category = None;
            shop.scroll = 0.0;
            return;
        }
        ShopAction::Filter(category) => {
            shop.category = category;
            shop.scroll = 0.0;
            return;
        }
        ShopAction::Sort(sort) => {
            shop.sort = sort;
            return;
        }
        ShopAction::Affordable => {
            shop.affordable_only = !shop.affordable_only;
            return;
        }
        ShopAction::FocusSearch => {
            shop.typing = true;
            return;
        }
        ShopAction::ClearSearch => {
            shop.search.clear();
            shop.typing = false;
            return;
        }
        ShopAction::OpenMarket => {
            shop.open = false;
            shop.typing = false;
            market.0 = true;
            return;
        }
        ShopAction::OpenHosting => {
            shop.open = false;
            shop.typing = false;
            hosting.0 = true;
            return;
        }
        ShopAction::OpenBenchmark => {
            shop.open = false;
            shop.typing = false;
            bench_open.0 = true;
            return;
        }
        _ => {}
    }
    // Ein bereits umgestecktes Teil nicht überschreiben.
    if held.0.as_ref().is_some_and(HeldItem::is_moved) {
        toasts.push("Erst das gehaltene Teil einbauen oder mit Esc zurücklegen.");
        return;
    }
    let Some(data) = session.get_mut() else { return };

    match *action {
        ShopAction::TakeInventory(uid) => {
            if let Some(item) = data.inventory.iter().find(|i| i.uid == uid) {
                held.0 = Some(HeldItem::new(*item, HeldOrigin::Inventory));
                shop.open = false;
            }
        }
        ShopAction::TakeCatalog(kind) => {
            held.0 = Some(HeldItem::new(data.new_item(kind, Condition::NEW), HeldOrigin::Catalog));
            shop.open = false;
        }
        ShopAction::Sell(uid) => {
            if held.0.as_ref().is_some_and(|h| h.item.uid == uid) {
                toasts.push("Das Teil ist gerade in deiner Hand – erst mit Esc zurücklegen.");
                return;
            }
            let Some(item) = data.take_from_inventory(uid) else {
                return;
            };
            let proceeds = sell_price_at(item.kind.price(), &item.condition, data.upgrades.resale_share());
            data.wallet.earn(proceeds);
            toasts.push(format!("Verkauft: {} für {}", item.kind.name(), price_label(proceeds)));
            dirty.0 = true;
        }
        ShopAction::Repair(uid) => {
            let Some(index) = data.inventory.iter().position(|i| i.uid == uid) else {
                return;
            };
            let kind = data.inventory[index].kind;
            let cost = (kind.price() * REPAIR_SHARE).max(5.0).round();
            if data.wallet.try_spend(cost) {
                let item = &mut data.inventory[index];
                item.condition.broken = false;
                // Werkstatt tauscht Lüfter und Wärmeleitpaste: Verschleiß halbiert, Staub weg.
                item.condition.wear *= 0.5;
                item.condition.dust = 0.0;
                toasts.push(format!("{} repariert (-{}).", kind.name(), price_label(cost)));
                dirty.0 = true;
            } else {
                toasts.push("Nicht genug Geld für die Reparatur.");
            }
        }
        ShopAction::Buy(kind) => {
            if data.wallet.try_spend(kind.price()) {
                let item = data.new_item(kind, Condition::NEW);
                data.inventory.push(item);
                toasts.push(format!("Gekauft: {} für {}", kind.name(), price_label(kind.price())));
                dirty.0 = true;
            } else {
                toasts.push("Nicht genug Geld!");
            }
        }
        _ => {}
    }
}
