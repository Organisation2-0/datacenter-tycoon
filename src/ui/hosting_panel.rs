//! Vermietung (nur Tycoon, Standard-Taste **H**): Kerne, Arbeitsspeicher und Speicherplatz
//! laufender Server an Kunden vermieten – Minecraft- und andere Spieleserver, Cloud-VMs,
//! SSH-/Shell-Server, Webhosting und Speicherplatz. Links die laufenden Verträge, rechts die
//! Angebote (nach Dienst filterbar); oben die Auslastung der Kapazität.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::hud::{Toasts, price_label};
use super::skin::Panel;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::controls::{Bind, Keybinds};
use crate::core::economy::format_money;
use crate::core::hosting::{Capacity, MAX_DOWNTIME_H, Offer, Rental, Service};
use crate::core::session::ActiveSession;
use crate::core::thermal::Telemetry;
use crate::persistence::ActiveProfile;

pub struct HostingPanelPlugin;

impl Plugin for HostingPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HostingOpen>()
            .init_resource::<HostingView>()
            .add_systems(Update, (toggle, sync).chain().run_if(in_state(AppState::TycoonMode)))
            .add_systems(OnExit(AppState::TycoonMode), close)
            .add_observer(on_action);
    }
}

/// Ist das Vermietungs-Fenster offen? (Andere Systeme ignorieren dann Esc & Maus.)
#[derive(Resource, Default)]
pub struct HostingOpen(pub bool);

#[derive(Resource, Default)]
struct HostingView {
    filter: Option<Service>,
    dirty: bool,
    since_rebuild: f32,
}

#[derive(Component)]
struct HostingRoot;

#[derive(Component, Clone, Copy, Debug)]
enum HostAction {
    Close,
    Filter(Option<Service>),
    Accept(u32),
    Cancel(u32),
}

const GREEN: Color = Color::srgb(0.10, 0.30, 0.20);
const GREEN_HOVER: Color = Color::srgb(0.14, 0.42, 0.28);
const BLUE: Color = Color::srgb(0.08, 0.32, 0.45);
const BLUE_HOVER: Color = Color::srgb(0.12, 0.45, 0.62);
const CARD: Color = Color::srgb(0.08, 0.11, 0.16);
const BAR_BG: Color = Color::srgb(0.13, 0.17, 0.23);

fn close(mut open: ResMut<HostingOpen>) {
    open.0 = false;
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<Keybinds>,
    mut open: ResMut<HostingOpen>,
    mut view: ResMut<HostingView>,
    market: Res<super::marketplace::MarketOpen>,
    shop: Res<super::drawer::ShopUi>,
    settings: Res<super::settings_menu::SettingsMenu>,
    session: ActiveSession,
    mut toasts: ResMut<Toasts>,
) {
    // Andere Vollbild-Fenster haben Vorrang.
    if market.0 || shop.open || settings.open {
        if open.0 {
            open.0 = false;
            view.dirty = true;
        }
        return;
    }
    if binds.just_pressed(&keys, Bind::Hosting) || (open.0 && keys.just_pressed(KeyCode::Escape)) {
        if !open.0 && let Some(message) = session.locked(crate::core::progress::Feature::Hosting) {
            toasts.push(message);
            return;
        }
        open.0 = !open.0;
        view.dirty = true;
    }
}

fn format_hours(hours: f32) -> String {
    let h = hours.round() as i64;
    if h >= 24 {
        let (d, rest) = (h / 24, h % 24);
        if rest == 0 { format!("{d} Tage") } else { format!("{d} Tage {rest} h") }
    } else {
        format!("{h} h")
    }
}

fn need_text(need: Capacity) -> String {
    format!("{} Kerne · {} GB RAM · {:.2} TB", need.cores, need.ram_gb, need.storage_tb)
}

fn chip(parent: &mut ChildSpawnerCommands, action: HostAction, text: String, selected: bool) {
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

fn bar(parent: &mut ChildSpawnerCommands, title: &str, used: f32, total: f32, detail: String) {
    let share = if total > 0.0 { (used / total).clamp(0.0, 1.0) } else { 0.0 };
    parent
        .spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(4), width: px(330), ..default() })
        .with_children(|col| {
            col.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|row| {
                row.spawn(label(title, 14.0, theme::TEXT));
                row.spawn(label(detail, 13.0, theme::TEXT_DIM));
            });
            col.spawn((
                Node { width: percent(100), height: px(10), border_radius: BorderRadius::all(px(5)), ..default() },
                BackgroundColor(BAR_BG),
            ))
            .with_children(|track| {
                track.spawn((
                    Node { width: percent(share * 100.0), height: percent(100), border_radius: BorderRadius::all(px(5)), ..default() },
                    BackgroundColor(if share > 0.9 { theme::WARN } else { theme::ACCENT }),
                ));
            });
        });
}

fn rental_card(list: &mut ChildSpawnerCommands, rental: &Rental, fee: f64) {
    let o = &rental.offer;
    list.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(4),
            border_radius: BorderRadius::all(px(8)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CARD),
    ))
    .with_children(|card| {
        card.spawn(label(format!("{} · {}", o.service.label(), o.customer), 16.0, theme::TEXT));
        card.spawn(label(format!("Reserviert: {}", need_text(o.need)), 12.0, theme::TEXT_DIM));
        if rental.served {
            card.spawn(label(
                format!("● läuft · +{}/h · noch {}", price_label(o.price_per_h), format_hours(rental.remaining_h())),
                13.0,
                theme::MONEY,
            ));
        } else {
            card.spawn(label(
                format!(
                    "⚠ ausgefallen seit {} h – der Kunde kündigt nach {MAX_DOWNTIME_H:.0} h",
                    rental.down_h.round()
                ),
                13.0,
                theme::WARN,
            ));
        }
        card.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
            .with_children(|row| {
                row.spawn(label(format!("Bisher verdient: {}", format_money(rental.earned)), 12.0, theme::TEXT_DIM));
                row.spawn((
                    theme::button_base(ButtonColors { normal: theme::BUTTON, hovered: theme::BUTTON_HOVER }),
                    HostAction::Cancel(o.id),
                    Node { padding: UiRect::axes(px(10), px(5)), border_radius: BorderRadius::all(px(5)), ..default() },
                    children![label(format!("Kündigen ({})", price_label(fee)), 12.0, theme::WARN)],
                ));
            });
    });
}

fn offer_card(list: &mut ChildSpawnerCommands, offer: &Offer, fits: bool) {
    list.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(4),
            border_radius: BorderRadius::all(px(8)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CARD),
    ))
    .with_children(|card| {
        card.spawn(label(format!("{} · {}", offer.service.label(), offer.customer), 16.0, theme::TEXT));
        card.spawn(label(offer.service.blurb(), 12.0, theme::TEXT_DIM));
        card.spawn(label(format!("Braucht: {}", need_text(offer.need)), 13.0, theme::TEXT));
        card.spawn(label(
            format!(
                "{}/h · Laufzeit {} · bis zu {} Umsatz",
                price_label(offer.price_per_h),
                format_hours(offer.term_h),
                format_money(offer.price_per_h * f64::from(offer.term_h))
            ),
            13.0,
            theme::MONEY,
        ));
        card.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
            .with_children(|row| {
                row.spawn(label(
                    if fits { "Passt in deine freie Kapazität" } else { "Zu wenig freie Kapazität" },
                    12.0,
                    if fits { theme::TEXT_DIM } else { theme::WARN },
                ));
                row.spawn((
                    theme::button_base(ButtonColors {
                        normal: if fits { GREEN } else { theme::BUTTON },
                        hovered: if fits { GREEN_HOVER } else { theme::BUTTON_HOVER },
                    }),
                    HostAction::Accept(offer.id),
                    Node { padding: UiRect::axes(px(16), px(6)), border_radius: BorderRadius::all(px(5)), ..default() },
                    children![label("Vermieten", 13.0, theme::TEXT)],
                ));
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    time: Res<Time<Real>>,
    open: Res<HostingOpen>,
    mut view: ResMut<HostingView>,
    session: ActiveSession,
    telemetry: Res<Telemetry>,
    profile: Res<ActiveProfile>,
    memory: Res<super::scroll::ScrollMemory>,
    root: Option<Single<Entity, (With<HostingRoot>, Without<super::anim::Closing>)>>,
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
    let had_root = root.is_some();
    if let Some(root) = &root {
        if open.0 {
            commands.entity(**root).despawn();
        } else {
            super::anim::close(&mut commands, **root, true, super::anim::enabled(&profile));
        }
    }
    let _ = had_root;
    if !open.0 {
        return;
    }
    let Some(data) = session.get() else { return };
    let board = &data.hosting;
    let total = Capacity { cores: telemetry.cores, ram_gb: telemetry.ram_gb, storage_tb: telemetry.storage_tb };
    let used = board.allocated();
    let free = Capacity {
        cores: total.cores.saturating_sub(used.cores),
        ram_gb: total.ram_gb.saturating_sub(used.ram_gb),
        storage_tb: (total.storage_tb - used.storage_tb).max(0.0),
    };
    let income = board.income_per_hour() * data.upgrades.rent_factor();
    let offers: Vec<&Offer> = board.offers.iter().filter(|o| view.filter.is_none_or(|f| o.service == f)).collect();

    commands
        .spawn((
            Name::new("Vermietung"),
            HostingRoot,
            super::anim::AnimOpen { key: "hosting", overlay: true },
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
                    window
                        .spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|bar_row| {
                            bar_row.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                                t.spawn(label("VERMIETUNG", 26.0, theme::ACCENT));
                                t.spawn(label(
                                    "Vermiete freie Kerne, RAM und Speicher deiner laufenden Server – Kunden zahlen pro Stunde",
                                    12.0,
                                    theme::TEXT_DIM,
                                ));
                            });
                            bar_row.spawn(Node { align_items: AlignItems::Center, column_gap: px(14), ..default() }).with_children(|r| {
                                r.spawn(label(format!("Einnahmen: {}/h", price_label(income)), 16.0, theme::MONEY));
                                r.spawn(label(format!("Konto: {}", data.wallet.display()), 15.0, theme::TEXT));
                                chip(r, HostAction::Close, "Schließen".into(), false);
                            });
                        });

                    // Auslastung.
                    window
                        .spawn(Node { column_gap: px(28), flex_shrink: 0.0, flex_wrap: FlexWrap::Wrap, row_gap: px(8), ..default() })
                        .with_children(|bars| {
                            bar(bars, "Kerne", used.cores as f32, total.cores as f32, format!("{} / {} belegt", used.cores, total.cores));
                            bar(bars, "Arbeitsspeicher", used.ram_gb as f32, total.ram_gb as f32, format!("{} / {} GB belegt", used.ram_gb, total.ram_gb));
                            bar(bars, "Speicherplatz", used.storage_tb, total.storage_tb, format!("{:.2} / {:.2} TB belegt", used.storage_tb, total.storage_tb));
                        });
                    if total.cores == 0 {
                        window.spawn(label(
                            "Noch keine Kapazität: Baue einen Server mit Mainboard, CPU, RAM und Laufwerk, verkable ihn und schalte ihn ein – dann kannst du ihn vermieten.",
                            13.0,
                            theme::WARN,
                        ));
                    }

                    window
                        .spawn(Node { flex_grow: 1.0, min_height: px(0), column_gap: px(16), ..default() })
                        .with_children(|body| {
                            // Laufende Verträge.
                            body.spawn(Node { width: px(460), flex_shrink: 0.0, flex_direction: FlexDirection::Column, row_gap: px(8), min_height: px(0), ..default() })
                                .with_children(|col| {
                                    col.spawn(label(
                                        format!("Laufende Verträge ({}/{})", board.active.len(), data.upgrades.max_rentals()),
                                        16.0,
                                        theme::ACCENT,
                                    ));
                                    col.spawn((
                                        super::scroll::ScrollArea("host-active"),
                                        memory.start("host-active"),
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
                                        if board.active.is_empty() {
                                            list.spawn(label("Noch keine Verträge – nimm rechts ein Angebot an.", 13.0, theme::TEXT_DIM));
                                        }
                                        for rental in &board.active {
                                            let fee = (rental.offer.price_per_h * 6.0 * 100.0).round() / 100.0;
                                            rental_card(list, rental, fee);
                                        }
                                    });
                                });

                            // Angebote.
                            body.spawn(Node { flex_grow: 1.0, min_width: px(0), flex_direction: FlexDirection::Column, row_gap: px(8), min_height: px(0), ..default() })
                                .with_children(|col| {
                                    col.spawn(label(format!("Angebote ({})", offers.len()), 16.0, theme::ACCENT));
                                    col.spawn(Node { column_gap: px(6), flex_wrap: FlexWrap::Wrap, row_gap: px(6), flex_shrink: 0.0, ..default() })
                                        .with_children(|chips| {
                                            chip(chips, HostAction::Filter(None), "Alle".into(), view.filter.is_none());
                                            for service in Service::ALL {
                                                chip(chips, HostAction::Filter(Some(service)), service.label().into(), view.filter == Some(service));
                                            }
                                        });
                                    col.spawn((
                                        super::scroll::ScrollArea("host-offers"),
                                        memory.start("host-offers"),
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
                                        if offers.is_empty() {
                                            list.spawn(label("Gerade keine Angebote dieser Art – neue kommen laufend.", 13.0, theme::TEXT_DIM));
                                        }
                                        for offer in &offers {
                                            offer_card(list, offer, offer.need.fits_in(free));
                                        }
                                    });
                                });
                        });
                });
        });
}

fn on_action(
    activate: On<Activate>,
    actions: Query<&HostAction>,
    mut open: ResMut<HostingOpen>,
    mut view: ResMut<HostingView>,
    mut session: ActiveSession,
    telemetry: Res<Telemetry>,
    mut toasts: ResMut<Toasts>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    view.dirty = true;
    match *action {
        HostAction::Close => open.0 = false,
        HostAction::Filter(filter) => view.filter = filter,
        HostAction::Accept(id) => {
            let Some(data) = session.get_mut() else { return };
            let cap = Capacity { cores: telemetry.cores, ram_gb: telemetry.ram_gb, storage_tb: telemetry.storage_tb };
            match data.hosting.accept_with(id, cap, data.upgrades.max_rentals()) {
                Ok(rental) => toasts.push(format!(
                    "Vermietet: {} an {} (+{}/h)",
                    rental.offer.service.label(),
                    rental.offer.customer,
                    price_label(rental.offer.price_per_h)
                )),
                Err(message) => toasts.push(message),
            }
        }
        HostAction::Cancel(id) => {
            let Some(data) = session.get_mut() else { return };
            if let Some(fee) = data.hosting.cancel(id) {
                data.wallet.charge(fee);
                toasts.push(format!("Vertrag gekündigt (Gebühr {}).", price_label(fee)));
            }
        }
    }
}
