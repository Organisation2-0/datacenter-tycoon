//! Kleinanzeigen-Fenster (nur Tycoon, Taste **M**): Gebrauchtmarkt mit Privatverkäufern.
//!
//! Aufbau und Farbgebung (helle Oberfläche, grüner Akzent, Anzeigenkarten mit Vorschaubild,
//! Preis, Standort und „Direkt kaufen“) sind von kleinanzeigen.de inspiriert. Es wird kein Logo
//! und keine Schrift der Seite verwendet; alle Anzeigen, Verkäufer und Preise sind erfunden.
//! Die Namensnennung steht in den Credits.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui_widgets::Activate;

use super::hud::{Toasts, price_label};
use super::photos::{Photos, photo_order};
use super::skin::{Panel, Skin};
use super::theme::label;
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::core::catalog::Category;
use crate::core::classifieds::{self, Listing};
use crate::core::economy::format_money;
use crate::core::session::ActiveSession;

pub struct MarketplacePlugin;

impl Plugin for MarketplacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MarketOpen>()
            .init_resource::<MarketView>()
            .init_resource::<MarketAlerts>()
            .init_resource::<MarketKnown>()
            .add_systems(OnEnter(AppState::TycoonMode), reset_known)
            .add_systems(
                Update,
                (tick_classifieds, toggle_market, sync_market, scroll_market)
                    .chain()
                    .run_if(in_state(AppState::TycoonMode)),
            )
            .add_systems(OnExit(AppState::TycoonMode), close_market)
            .add_observer(on_market_action);
    }
}

/// Ist das Kleinanzeigen-Fenster offen? (Andere Systeme ignorieren dann Esc & Co.)
#[derive(Resource, Default)]
pub struct MarketOpen(pub bool);

/// Neue Anzeigen in beobachteten Kategorien (bis zum Schließen des Fensters als „NEU“ markiert).
#[derive(Resource, Default)]
pub struct MarketAlerts {
    pub unseen: Vec<u64>,
}

/// Schon bekannte Anzeigen (damit nur wirklich neue Angebote eine Mitteilung auslösen).
#[derive(Resource, Default)]
struct MarketKnown {
    known: Vec<u64>,
    initialized: bool,
}

fn reset_known(mut known: ResMut<MarketKnown>, mut alerts: ResMut<MarketAlerts>) {
    known.known.clear();
    known.initialized = false;
    alerts.unseen.clear();
}

/// Kleinanzeigen: Angebote laufen ab, neue erscheinen – und lösen eine Mitteilung aus, wenn sie in
/// einer beobachteten Kategorie liegen.
fn tick_classifieds(
    mut session: ActiveSession,
    mut dirty: ResMut<super::UiDirty>,
    profile: Res<crate::persistence::ActiveProfile>,
    mut known: ResMut<MarketKnown>,
    mut alerts: ResMut<MarketAlerts>,
    mut toasts: ResMut<Toasts>,
) {
    let Some(data) = session.get_mut() else { return };
    if classifieds::update(data) {
        dirty.0 = true;
    }
    let listings = &data.classifieds.listings;
    if !known.initialized {
        known.known = listings.iter().map(|l| l.item.uid).collect();
        known.initialized = true;
        return;
    }
    let watch = &profile.0.settings.market_watch;
    let mut new_alerts = Vec::new();
    for listing in listings {
        if known.known.contains(&listing.item.uid) {
            continue;
        }
        known.known.push(listing.item.uid);
        let category = listing.item.kind.category();
        if is_watched(watch, listing) {
            new_alerts.push(listing.item.uid);
            toasts.push(format!(
                "Kleinanzeigen: {} ({}) für {} eingestellt – deine Kategorie!",
                listing.item.kind.name(),
                category.label(),
                price_label(listing.price)
            ));
        }
    }
    let present: Vec<u64> = listings.iter().map(|l| l.item.uid).collect();
    known.known.retain(|uid| present.contains(uid));
    if !new_alerts.is_empty() || alerts.unseen.iter().any(|uid| !present.contains(uid)) {
        alerts.unseen.extend(new_alerts);
        alerts.unseen.retain(|uid| present.contains(uid));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Sort {
    #[default]
    Newest,
    PriceAsc,
    PriceDesc,
}

#[derive(Resource, Default)]
struct MarketView {
    category: Option<Category>,
    /// Nur Komplettserver zeigen.
    bundles_only: bool,
    sort: Sort,
    scroll: f32,
    /// Fenster neu aufbauen (Filter, Kauf, neue Angebote).
    dirty: bool,
    /// Geöffnete Einzelansicht (Teile-ID der Anzeige).
    detail: Option<u64>,
    /// Gewähltes Foto in der Einzelansicht (Position in der gemischten Reihenfolge).
    photo: usize,
    photos_version: u32,
    /// Zuletzt dargestellte Angebote (IDs) – ändern sich die, wird neu aufgebaut.
    shown: Vec<u64>,
}

#[derive(Component)]
struct MarketRoot;

#[derive(Component)]
struct MarketList;

#[derive(Component, Clone, Copy, Debug)]
enum MarketAction {
    Close,
    Filter(Option<Category>),
    FilterBundles,
    WatchBundles,
    Sort(Sort),
    Buy(u64),
    Open(u64),
    Back,
    Photo(usize),
    /// Mitteilung für diese Kategorie ein-/ausschalten.
    Watch(Category),
}

// Farben der hellen Oberfläche.
const INK: Color = Color::srgb(0.13, 0.15, 0.16);
const GREY: Color = Color::srgb(0.43, 0.46, 0.48);
const GREEN: Color = Color::srgb(0.38, 0.60, 0.05);
const GREEN_FILL: Color = Color::srgb(0.50, 0.70, 0.10);
const GREEN_FILL_HOVER: Color = Color::srgb(0.43, 0.62, 0.07);
const GREEN_SOFT: Color = Color::srgb(0.90, 0.95, 0.80);
const ROW: Color = Color::srgb(0.93, 0.94, 0.93);
const ROW_HOVER: Color = Color::srgb(0.87, 0.90, 0.85);

const CITIES: [&str; 12] = [
    "04109 Leipzig",
    "10115 Berlin",
    "20095 Hamburg",
    "50667 Köln",
    "80331 München",
    "01067 Dresden",
    "30159 Hannover",
    "70173 Stuttgart",
    "28195 Bremen",
    "90402 Nürnberg",
    "44135 Dortmund",
    "99084 Erfurt",
];

fn toggle_market(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut open: ResMut<MarketOpen>,
    mut view: ResMut<MarketView>,
    mut alerts: ResMut<MarketAlerts>,
    session: ActiveSession,
    mut toasts: ResMut<super::hud::Toasts>,
) {
    // Esc in der Einzelansicht geht erst zurück zur Übersicht.
    if open.0 && view.detail.is_some() && keys.just_pressed(KeyCode::Escape) {
        view.detail = None;
        view.photo = 0;
        view.dirty = true;
        return;
    }
    let pressed = binds.just_pressed(&keys, crate::controls::Bind::Market) || (open.0 && keys.just_pressed(KeyCode::Escape));
    if pressed {
        if !open.0 && let Some(message) = session.locked(crate::core::progress::Feature::Market) {
            toasts.push(message);
            return;
        }
        open.0 = !open.0;
        view.dirty = true;
        if !open.0 {
            alerts.unseen.clear();
        }
    }
}

fn close_market(mut open: ResMut<MarketOpen>) {
    open.0 = false;
}

/// Baut das Fenster auf/ab und bei Änderungen neu.
fn sync_market(
    mut commands: Commands,
    open: Res<MarketOpen>,
    mut view: ResMut<MarketView>,
    session: ActiveSession,
    skin: Option<Res<Skin>>,
    photos: Res<Photos>,
    root: Option<Single<Entity, (With<MarketRoot>, Without<super::anim::Closing>)>>,
    profile: Res<crate::persistence::ActiveProfile>,
    alerts: Res<MarketAlerts>,
    memory: Res<super::scroll::ScrollMemory>,
) {
    let Some(data) = session.get() else { return };
    let ids: Vec<u64> = data.classifieds.listings.iter().map(|l| l.item.uid).collect();
    if open.0 && (view.shown != ids || view.photos_version != photos.version) {
        view.dirty = true;
    }
    // Ist die geöffnete Anzeige weg (gekauft/abgelaufen), zurück zur Übersicht.
    if view.detail.is_some_and(|uid| !ids.contains(&uid)) {
        view.detail = None;
        view.dirty = true;
    }
    if !view.dirty {
        return;
    }
    view.dirty = false;
    if let Some(root) = root {
        if open.0 {
            commands.entity(*root).despawn();
        } else {
            super::anim::close(&mut commands, *root, true, super::anim::enabled(&profile));
        }
    }
    if !open.0 {
        return;
    }
    let Some(skin) = skin else { return };
    view.shown = ids;
    view.photos_version = photos.version;
    spawn_window(&mut commands, &skin, &photos, data, &view, &profile.0.settings.market_watch, &alerts.unseen, memory.start("market-side"));
}

/// Name der Mitteilungs-Kategorie für Komplettserver.
const BUNDLE_WATCH: &str = "Komplettserver";

fn is_watched(watch: &[String], listing: &Listing) -> bool {
    watch.iter().any(|w| w == listing.item.kind.category().label() || (listing.is_bundle() && w == BUNDLE_WATCH))
}

fn category_count(listings: &[Listing], category: Option<Category>) -> usize {
    listings
        .iter()
        .filter(|l| category.is_none_or(|c| l.item.kind.category() == c && !l.is_bundle()))
        .count()
}

/// Zusatzzeilen der Einzelansicht: Inhalt eines Komplettservers.
fn bundle_text(listing: &Listing) -> String {
    if !listing.is_bundle() {
        return String::new();
    }
    let mut lines = vec![String::new(), "Im Paket enthalten:".to_string(), format!("• {}", listing.item.kind.name())];
    let mut parts: Vec<String> = listing.bundle.iter().map(|(_, p)| p.kind.name()).collect();
    parts.sort();
    let mut i = 0;
    while i < parts.len() {
        let count = parts[i..].iter().take_while(|n| **n == parts[i]).count();
        lines.push(if count > 1 { format!("• {count}× {}", parts[i]) } else { format!("• {}", parts[i]) });
        i += count;
    }
    lines.push("Alle Teile kommen einzeln ins Inventar und lassen sich zusammenbauen.".into());
    format!("\n{}", lines.join("\n"))
}

fn hash(uid: u64) -> usize {
    (uid.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize
}

fn posted_text(posted_at_h: f64, now_h: f64) -> String {
    let day = |h: f64| (h / 24.0).floor() as i64;
    let clock = |h: f64| {
        let minutes = (h * 60.0) as i64;
        format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
    };
    match day(now_h) - day(posted_at_h) {
        ..=0 => format!("Heute, {}", clock(posted_at_h)),
        1 => format!("Gestern, {}", clock(posted_at_h)),
        n => format!("vor {n} Tagen"),
    }
}

fn plain_button(
    parent: &mut ChildSpawnerCommands,
    action: MarketAction,
    text: String,
    selected: bool,
) {
    parent.spawn((
        super::theme::button_base(ButtonColors {
            normal: if selected { GREEN_SOFT } else { ROW },
            hovered: if selected { GREEN_SOFT } else { ROW_HOVER },
        }),
        action,
        Node {
            padding: UiRect::axes(px(12), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 14.0, if selected { GREEN } else { INK })],
    ));
}

#[allow(clippy::too_many_arguments)]
fn spawn_window(
    commands: &mut Commands,
    skin: &Skin,
    photos: &Photos,
    data: &crate::core::session::SessionData,
    view: &MarketView,
    watch: &[String],
    unseen: &[u64],
    side_scroll: ScrollPosition,
) {
    let listings = &data.classifieds.listings;
    let mut visible: Vec<&Listing> = listings
        .iter()
        .filter(|l| view.category.is_none_or(|c| l.item.kind.category() == c && !l.is_bundle()))
        .filter(|l| !view.bundles_only || l.is_bundle())
        .collect();
    match view.sort {
        Sort::Newest => visible.sort_by(|a, b| b.posted_at_h.total_cmp(&a.posted_at_h)),
        Sort::PriceAsc => visible.sort_by(|a, b| a.price.total_cmp(&b.price)),
        Sort::PriceDesc => visible.sort_by(|a, b| b.price.total_cmp(&a.price)),
    }
    let now = data.clock_hours;
    let balance = data.wallet.display();

    commands
        .spawn((
            Name::new("Kleinanzeigen"),
            MarketRoot,
            super::anim::AnimOpen { key: "market", overlay: true },
            DespawnOnExit(AppState::TycoonMode),
            BlocksWorld,
            GlobalZIndex(5),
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
                    Panel::LightGray,
                    Node {
                        width: px(1060),
                        max_width: percent(95),
                        height: px(680),
                        max_height: percent(92),
                        flex_direction: FlexDirection::Column,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|window| {
                    // Kopfzeile.
                    window
                        .spawn((
                            Node {
                                height: px(64),
                                flex_shrink: 0.0,
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                padding: UiRect::horizontal(px(24)),
                                border: UiRect::bottom(px(3)),
                                ..default()
                            },
                            BackgroundColor(Color::WHITE),
                            BorderColor::all(GREEN_FILL),
                        ))
                        .with_children(|bar| {
                            bar.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                ..default()
                            })
                            .with_children(|title| {
                                title.spawn(label("Kleinanzeigen", 30.0, GREEN));
                                title.spawn(label(
                                    "Gebrauchtmarkt im Spiel · fiktive Anzeigen",
                                    12.0,
                                    GREY,
                                ));
                            });
                            bar.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: px(18),
                                ..default()
                            })
                            .with_children(|right| {
                                right.spawn(label(format!("Dein Konto: {balance}"), 15.0, INK));
                                right.spawn((
                                    super::theme::button_base(ButtonColors {
                                        normal: GREEN_FILL,
                                        hovered: GREEN_FILL_HOVER,
                                    }),
                                    MarketAction::Close,
                                    Node {
                                        padding: UiRect::axes(px(16), px(8)),
                                        border_radius: BorderRadius::all(px(5)),
                                        ..default()
                                    },
                                    children![label("Schließen (M)", 15.0, Color::WHITE)],
                                ));
                            });
                        });

                    // Körper: Seitenleiste + Liste.
                    window
                        .spawn(Node {
                            flex_grow: 1.0,
                            min_height: px(0),
                            flex_direction: FlexDirection::Row,
                            ..default()
                        })
                        .with_children(|body| {
                            if let Some(listing) = view
                                .detail
                                .and_then(|uid| listings.iter().find(|l| l.item.uid == uid))
                            {
                                spawn_detail(body, skin, photos, listing, view.photo, now, data.wallet.can_afford(listing.price));
                                return;
                            }
                            body.spawn((
                                super::scroll::ScrollArea("market-side"),
                                side_scroll,
                                Node {
                                    width: px(220),
                                    flex_shrink: 0.0,
                                    flex_direction: FlexDirection::Column,
                                    padding: UiRect::all(px(16)),
                                    row_gap: px(4),
                                    overflow: Overflow::scroll_y(),
                                    ..default()
                                },
                            ))
                            .with_children(|side| {
                                side.spawn(label("Kategorien", 16.0, INK));
                                plain_button(
                                    side,
                                    MarketAction::Filter(None),
                                    format!("Alle ({})", listings.len()),
                                    view.category.is_none() && !view.bundles_only,
                                );
                                for category in Category::ORDER {
                                    let count = category_count(listings, Some(category));
                                    if count == 0 {
                                        continue;
                                    }
                                    plain_button(
                                        side,
                                        MarketAction::Filter(Some(category)),
                                        format!("{} ({count})", category.label()),
                                        view.category == Some(category),
                                    );
                                }
                                let bundle_count = listings.iter().filter(|l| l.is_bundle()).count();
                                plain_button(
                                    side,
                                    MarketAction::FilterBundles,
                                    format!("Komplettserver ({bundle_count})"),
                                    view.bundles_only,
                                );
                                side.spawn((
                                    label("Sortieren", 16.0, INK),
                                    Node {
                                        margin: UiRect::top(px(14)),
                                        ..default()
                                    },
                                ));
                                for (sort, text) in [
                                    (Sort::Newest, "Neueste zuerst"),
                                    (Sort::PriceAsc, "Preis aufsteigend"),
                                    (Sort::PriceDesc, "Preis absteigend"),
                                ] {
                                    plain_button(side, MarketAction::Sort(sort), text.to_string(), view.sort == sort);
                                }
                                side.spawn((
                                    label("Mitteilung bei neuen Angeboten", 16.0, INK),
                                    Node {
                                        margin: UiRect::top(px(14)),
                                        ..default()
                                    },
                                ));
                                side.spawn(label(
                                    "Kategorie anklicken: Du bekommst eine Meldung, sobald dort etwas eingestellt wird.",
                                    11.0,
                                    GREY,
                                ));
                                for category in Category::ORDER {
                                    let on = watch.iter().any(|w| w == category.label());
                                    plain_button(
                                        side,
                                        MarketAction::Watch(category),
                                        format!("{} {}", if on { "★" } else { "☆" }, category.label()),
                                        on,
                                    );
                                }
                                let on = watch.iter().any(|w| w == BUNDLE_WATCH);
                                plain_button(
                                    side,
                                    MarketAction::WatchBundles,
                                    format!("{} {BUNDLE_WATCH}", if on { "★" } else { "☆" }),
                                    on,
                                );
                            });

                            body.spawn(Node {
                                flex_grow: 1.0,
                                min_width: px(0),
                                flex_direction: FlexDirection::Column,
                                padding: UiRect::new(px(4), px(16), px(16), px(8)),
                                row_gap: px(8),
                                ..default()
                            })
                            .with_children(|main| {
                                main.spawn(label(
                                    format!("{} Anzeigen", visible.len()),
                                    16.0,
                                    INK,
                                ));
                                main.spawn((
                                    MarketList,
                                    RelativeCursorPosition::default(),
                                    ScrollPosition(Vec2::new(0.0, view.scroll)),
                                    Node {
                                        flex_grow: 1.0,
                                        min_height: px(0),
                                        flex_direction: FlexDirection::Column,
                                        row_gap: px(10),
                                        overflow: Overflow::scroll_y(),
                                        ..default()
                                    },
                                ))
                                .with_children(|list| {
                                    if visible.is_empty() {
                                        list.spawn(label(
                                            "Keine Anzeigen in dieser Kategorie – schau später noch einmal vorbei.",
                                            14.0,
                                            GREY,
                                        ));
                                    }
                                    for listing in &visible {
                                        let watched = is_watched(watch, listing);
                                        spawn_card(list, skin, photos, listing, now, data.wallet.can_afford(listing.price), watched, unseen.contains(&listing.item.uid));
                                    }
                                });
                            });
                        });

                    window.spawn((
                        Node {
                            padding: UiRect::axes(px(24), px(7)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        label(
                            "Gestaltung angelehnt an kleinanzeigen.de – keine Verbindung zum Anbieter, kein Logo übernommen. Details in den Credits.",
                            11.0,
                            GREY,
                        ),
                    ));
                });
        });
}

fn spawn_card(
    list: &mut ChildSpawnerCommands,
    skin: &Skin,
    photos: &Photos,
    listing: &Listing,
    now: f64,
    affordable: bool,
    watched: bool,
    is_new: bool,
) {
    let item = listing.item;
    let category = item.kind.category();
    let h = hash(item.uid);
    let negotiable = h % 3 == 0;
    let pickup_only = matches!(
        category,
        Category::Rack | Category::Chassis | Category::Server | Category::Ups | Category::Cooling
    );
    let (chip_bg, chip_fg) = if item.condition.broken {
        (Color::srgb(0.98, 0.87, 0.85), Color::srgb(0.70, 0.15, 0.10))
    } else if item.condition.dust.max(item.condition.wear) < 0.35 {
        (GREEN_SOFT, GREEN)
    } else {
        (Color::srgb(0.98, 0.93, 0.80), Color::srgb(0.60, 0.40, 0.05))
    };

    list.spawn((
        Panel::Light,
        Node {
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Row,
            column_gap: px(16),
            padding: UiRect::all(px(14)),
            ..default()
        },
    ))
    .with_children(|card| {
        // Vorschaubild (erstes Foto in der Reihenfolge dieser Anzeige).
        let first_photo = photos.get(item.kind, photo_order(item.uid)[0]);
        card.spawn((
            super::theme::button_base(ButtonColors {
                normal: Color::NONE,
                hovered: Color::NONE,
            }),
            MarketAction::Open(item.uid),
            ImageNode::new(first_photo.clone().unwrap_or_else(|| skin.thumb(category))),
            Node {
                width: px(133),
                height: px(100),
                flex_shrink: 0.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::FlexEnd,
                padding: UiRect::bottom(px(6)),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
        ))
        .with_children(|thumb| {
            if first_photo.is_none() {
                thumb.spawn(label(category.label(), 13.0, Color::srgba(1.0, 1.0, 1.0, 0.92)));
            }
        });

        // Text (anklickbar → Einzelansicht).
        card.spawn((
            super::theme::button_base(ButtonColors {
                normal: Color::NONE,
                hovered: Color::srgba(0.5, 0.7, 0.1, 0.10),
            }),
            MarketAction::Open(item.uid),
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                padding: UiRect::axes(px(8), px(4)),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
        ))
        .with_children(|col| {
            col.spawn(label(listing.title(), 18.0, INK));
            col.spawn(label(listing.summary(), 13.0, GREY));
            col.spawn((
                Node {
                    padding: UiRect::axes(px(8), px(2)),
                    border_radius: BorderRadius::all(px(4)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(chip_bg),
                children![label(item.condition.label(), 12.0, chip_fg)],
            ));
            if watched || is_new {
                col.spawn((
                    Node {
                        padding: UiRect::axes(px(8), px(2)),
                        border_radius: BorderRadius::all(px(4)),
                        align_self: AlignSelf::FlexStart,
                        ..default()
                    },
                    BackgroundColor(if is_new { GREEN_FILL } else { GREEN_SOFT }),
                    children![label(
                        if is_new { "★ NEU in deiner Kategorie" } else { "★ Beobachtete Kategorie" },
                        12.0,
                        if is_new { Color::WHITE } else { GREEN },
                    )],
                ));
            }
            col.spawn(label(format!("„{}“", listing.blurb), 13.0, INK));
            col.spawn(label(
                format!(
                    "Privater Anbieter · {} · {} · Aktiv seit {}",
                    listing.seller,
                    CITIES[h % CITIES.len()],
                    2012 + h / 7 % 13
                ),
                12.0,
                GREY,
            ));
        });

        // Preis & Kauf.
        card.spawn(Node {
            width: px(170),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: px(4),
            ..default()
        })
        .with_children(|col| {
            col.spawn(label(posted_text(listing.posted_at_h, now), 12.0, GREY));
            col.spawn(label(
                format!("{}{}", price_label(listing.price), if negotiable { " VB" } else { "" }),
                23.0,
                if affordable { INK } else { Color::srgb(0.75, 0.25, 0.15) },
            ));
            col.spawn(label(
                if pickup_only { "Nur Abholung" } else { "Versand möglich" },
                12.0,
                GREY,
            ));
            col.spawn((
                super::theme::button_base(ButtonColors {
                    normal: GREEN_FILL,
                    hovered: GREEN_FILL_HOVER,
                }),
                MarketAction::Buy(item.uid),
                Node {
                    margin: UiRect::top(px(6)),
                    padding: UiRect::axes(px(16), px(8)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                children![label("Direkt kaufen", 15.0, Color::WHITE)],
            ));
        });
    });
}

/// Einzelansicht einer Anzeige: große Fotos mit Auswahl, Beschreibung, Verkäufer, Kaufen.
fn spawn_detail(
    body: &mut ChildSpawnerCommands,
    skin: &Skin,
    photos: &Photos,
    listing: &Listing,
    selected: usize,
    now: f64,
    affordable: bool,
) {
    let item = listing.item;
    let category = item.kind.category();
    let h = hash(item.uid);
    let order = photo_order(item.uid);
    let selected = selected.min(2);
    let photo_of = |slot: usize| photos.get(item.kind, order[slot]);
    let image_for = |slot: usize| photo_of(slot).unwrap_or_else(|| skin.thumb(category));
    let negotiable = h % 3 == 0;
    let pickup_only = matches!(
        category,
        Category::Rack | Category::Chassis | Category::Server | Category::Ups | Category::Cooling
    );
    let model = item.kind.model();
    let description = format!(
        "{}\n\nTechnische Daten: {}{}\nHersteller: {}\nZustand: {} (Staub {:.0} %, Verschleiß {:.0} %)\n{}\n\nKeine Garantie, keine Rücknahme. Privatverkauf.",
        listing.blurb,
        item.kind.spec_line(),
        bundle_text(listing),
        if model.maker == crate::core::catalog::Maker::Generic { "ohne Markenangabe".to_string() } else { model.maker.brand().to_string() },
        item.condition.label(),
        item.condition.dust * 100.0,
        item.condition.wear * 100.0,
        if pickup_only { "Nur Abholung – zu sperrig für den Versand." } else { "Versand möglich (Käufer trägt die Kosten)." },
    );

    body.spawn((
        MarketList,
        RelativeCursorPosition::default(),
        ScrollPosition::default(),
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(16)),
            row_gap: px(12),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ))
    .with_children(|page| {
        page.spawn((
            super::theme::button_base(ButtonColors {
                normal: ROW,
                hovered: ROW_HOVER,
            }),
            MarketAction::Back,
            Node {
                padding: UiRect::axes(px(14), px(7)),
                border_radius: BorderRadius::all(px(5)),
                align_self: AlignSelf::FlexStart,
                ..default()
            },
            children![label("< Zurück zur Übersicht (Esc)", 14.0, INK)],
        ));

        page.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(22),
            align_items: AlignItems::FlexStart,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            // Fotos.
            row.spawn(Node {
                width: px(440),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            })
            .with_children(|gallery| {
                gallery
                    .spawn((
                        ImageNode::new(image_for(selected)),
                        Node {
                            width: px(440),
                            height: px(330),
                            justify_content: JustifyContent::FlexStart,
                            align_items: AlignItems::FlexEnd,
                            padding: UiRect::all(px(8)),
                            border_radius: BorderRadius::all(px(6)),
                            ..default()
                        },
                    ))
                    .with_child(label(
                        format!("Foto {} von 3 · Symbolbild", selected + 1),
                        12.0,
                        Color::srgb(0.25, 0.27, 0.29),
                    ));
                gallery
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|strip| {
                        for slot in 0..3 {
                            strip.spawn((
                                super::theme::button_base(ButtonColors {
                                    normal: Color::NONE,
                                    hovered: Color::NONE,
                                }),
                                MarketAction::Photo(slot),
                                ImageNode::new(image_for(slot)),
                                Node {
                                    width: px(141),
                                    height: px(106),
                                    border: UiRect::all(px(3)),
                                    border_radius: BorderRadius::all(px(5)),
                                    ..default()
                                },
                                BorderColor::all(if slot == selected { GREEN_FILL } else { Color::srgb(0.82, 0.84, 0.82) }),
                            ));
                        }
                    });
            });

            // Angaben.
            row.spawn(Node {
                flex_grow: 1.0,
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            })
            .with_children(|info| {
                info.spawn(label(listing.title(), 24.0, INK));
                info.spawn(label(
                    format!(
                        "{}{}",
                        price_label(listing.price),
                        if negotiable { " VB" } else { "" }
                    ),
                    32.0,
                    if affordable { INK } else { Color::srgb(0.75, 0.25, 0.15) },
                ));
                info.spawn(label(
                    format!(
                        "{} · {} · {}",
                        CITIES[h % CITIES.len()],
                        posted_text(listing.posted_at_h, now),
                        if pickup_only { "Nur Abholung" } else { "Versand möglich" }
                    ),
                    13.0,
                    GREY,
                ));
                info.spawn((
                    super::theme::button_base(ButtonColors {
                        normal: GREEN_FILL,
                        hovered: GREEN_FILL_HOVER,
                    }),
                    MarketAction::Buy(item.uid),
                    Node {
                        margin: UiRect::vertical(px(6)),
                        padding: UiRect::axes(px(24), px(11)),
                        border_radius: BorderRadius::all(px(6)),
                        align_self: AlignSelf::FlexStart,
                        ..default()
                    },
                    children![label("Direkt kaufen", 18.0, Color::WHITE)],
                ));
                info.spawn((
                    Panel::Light,
                    Node {
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(px(14)),
                        row_gap: px(3),
                        ..default()
                    },
                ))
                .with_children(|seller| {
                    seller.spawn(label(listing.seller, 16.0, INK));
                    seller.spawn(label("Privater Anbieter", 13.0, GREY));
                    seller.spawn(label(
                        format!("Aktiv seit {} · {}", 2012 + h / 7 % 13, if h % 2 == 0 { "TOP-Zufriedenheit" } else { "OK-Zufriedenheit" }),
                        13.0,
                        GREEN,
                    ));
                    seller.spawn(label(format!("Anzeigen-ID: {}", 1_000_000 + item.uid), 12.0, GREY));
                });
            });
        });

        page.spawn((
            Panel::Light,
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(16)),
                row_gap: px(6),
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|text| {
            text.spawn(label("Beschreibung", 17.0, INK));
            text.spawn((
                Node {
                    width: percent(100),
                    ..default()
                },
                label(description, 14.0, INK),
            ));
        });
    });
}

fn scroll_market(
    scroll: Res<AccumulatedMouseScroll>,
    mut view: ResMut<MarketView>,
    list: Option<Single<(&RelativeCursorPosition, &mut ScrollPosition), With<MarketList>>>,
) {
    let Some(list) = list else { return };
    let (cursor, mut position) = list.into_inner();
    if scroll.delta.y != 0.0 && cursor.cursor_over() {
        let pixels = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y * 60.0,
            MouseScrollUnit::Pixel => scroll.delta.y,
        };
        position.0.y = (position.0.y - pixels).max(0.0);
    }
    view.scroll = position.0.y;
}

fn on_market_action(
    activate: On<Activate>,
    actions: Query<&MarketAction>,
    mut open: ResMut<MarketOpen>,
    mut view: ResMut<MarketView>,
    mut session: ActiveSession,
    mut toasts: ResMut<Toasts>,
    mut drawer_dirty: ResMut<super::UiDirty>,
    mut alerts: ResMut<MarketAlerts>,
    mut profile: ResMut<crate::persistence::ActiveProfile>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match *action {
        MarketAction::Watch(category) => {
            let watch = &mut profile.0.settings.market_watch;
            if let Some(i) = watch.iter().position(|w| w == category.label()) {
                watch.remove(i);
            } else {
                watch.push(category.label().to_string());
            }
            view.dirty = true;
        }
        MarketAction::Close => {
            open.0 = false;
            view.dirty = true;
            alerts.unseen.clear();
        }
        MarketAction::FilterBundles => {
            view.category = None;
            view.bundles_only = true;
            view.scroll = 0.0;
            view.dirty = true;
        }
        MarketAction::WatchBundles => {
            let watch = &mut profile.0.settings.market_watch;
            if let Some(i) = watch.iter().position(|w| w == BUNDLE_WATCH) {
                watch.remove(i);
            } else {
                watch.push(BUNDLE_WATCH.to_string());
            }
            view.dirty = true;
        }
        MarketAction::Filter(category) => {
            view.category = category;
            view.bundles_only = false;
            view.scroll = 0.0;
            view.dirty = true;
        }
        MarketAction::Open(uid) => {
            view.detail = Some(uid);
            view.photo = 0;
            view.dirty = true;
        }
        MarketAction::Back => {
            view.detail = None;
            view.photo = 0;
            view.dirty = true;
        }
        MarketAction::Photo(slot) => {
            view.photo = slot;
            view.dirty = true;
        }
        MarketAction::Sort(sort) => {
            view.sort = sort;
            view.dirty = true;
        }
        MarketAction::Buy(uid) => {
            let Some(data) = session.get_mut() else { return };
            let price = data
                .classifieds
                .listings
                .iter()
                .find(|l| l.item.uid == uid)
                .map(|l| l.price)
                .unwrap_or_default();
            match classifieds::buy(data, uid) {
                Ok((item, extra)) => toasts.push(format!(
                    "Gekauft: {}{} für {}{}",
                    item.kind.name(),
                    if extra > 0 { format!(" mit {extra} Teilen (alles im Inventar)") } else { String::new() },
                    format_money(price),
                    if item.condition.broken {
                        " – defekt, erst reparieren!"
                    } else {
                        ""
                    }
                )),
                Err(message) => toasts.push(message),
            }
            view.dirty = true;
            drawer_dirty.0 = true;
        }
    }
}
