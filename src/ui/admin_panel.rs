//! Admin-Fenster (Hauptmenü → Mehrspieler → „Admin“): Spieler suchen, verwarnen, sperren,
//! umbenennen, Spielstand entfernen oder Konto löschen. Das Fenster gibt es nur, wenn der Server das
//! eigene Konto als Admin meldet – der Server prüft jede Maßnahme aber selbst noch einmal.
//!
//! Außerdem: Verwarnungen des Betreibers erscheinen für jeden Spieler als Hinweisfenster.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use datacenter_proto::{AdminAccount, AdminAction, BAN_FOREVER};

use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::core::economy::format_money;
use crate::multiplayer::Multiplayer;
use crate::net::{Net, NetState};
use crate::persistence::ActiveProfile;

pub struct AdminPanelPlugin;

impl Plugin for AdminPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AdminPane>()
            .add_systems(Update, (type_text, refresh_after_action, sync_window, sync_warning).chain())
            // Esc schließt zuerst das Admin-Fenster; das Mehrspieler-Fenster sieht es noch offen.
            .add_systems(Update, close_with_escape.after(super::multiplayer_menu::close_with_escape))
            .add_observer(on_action);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Field {
    #[default]
    None,
    Search,
    Text,
}

/// Zustand des Admin-Fensters.
#[derive(Resource, Default)]
pub struct AdminPane {
    pub open: bool,
    search: String,
    /// Grund / Nachricht / neuer Name – je nach Maßnahme.
    text: String,
    focus: Field,
    selected: Option<String>,
    /// „Konto löschen“ wartet auf die zweite Bestätigung für dieses Konto.
    confirm_delete: Option<String>,
    /// Nach der laufenden Maßnahme die Liste neu laden.
    refresh_after: bool,
}

impl AdminPane {
    /// Öffnet das Fenster und lädt die Liste.
    pub fn show(&mut self, net: &Net, state: &mut NetState, profile: &ActiveProfile) {
        self.open = true;
        search(net, state, profile, &self.search);
    }
}

fn search(net: &Net, state: &mut NetState, profile: &ActiveProfile, query: &str) {
    state.admin_busy = true;
    state.admin_message.clear();
    net.admin_search(&profile.0, query);
}

#[derive(Component)]
struct AdminWindow(String);

#[derive(Component)]
struct WarningWindow(String);

#[derive(Component, Clone, Debug)]
enum AdminUi {
    Close,
    FocusSearch,
    FocusText,
    Search,
    Select(String),
    Warn,
    Ban(Option<u32>),
    Unban,
    ClearSave,
    Rename,
    Delete,
    /// Hinweis auf eine Verwarnung schließen.
    DismissWarning,
}

fn button(parent: &mut ChildSpawnerCommands, action: AdminUi, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors { normal: color, hovered: color.lighter(0.08) }),
        action,
        Node {
            padding: UiRect::axes(px(12), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 14.0, theme::TEXT)],
    ));
}

const GREEN: Color = Color::srgb(0.10, 0.30, 0.20);
const RED: Color = Color::srgb(0.32, 0.12, 0.10);

fn close_with_escape(keys: Res<ButtonInput<KeyCode>>, mut pane: ResMut<AdminPane>) {
    if pane.open && keys.just_pressed(KeyCode::Escape) {
        if pane.focus != Field::None {
            pane.focus = Field::None;
        } else {
            pane.open = false;
        }
    }
}

/// Tippen in Suchfeld bzw. Textfeld (je nach Fokus).
fn type_text(
    mut events: MessageReader<KeyboardInput>,
    mut pane: ResMut<AdminPane>,
    net: Res<Net>,
    mut state: ResMut<NetState>,
    profile: Res<ActiveProfile>,
) {
    if !pane.open || pane.focus == Field::None {
        events.clear();
        return;
    }
    for event in events.read() {
        if !event.state.is_pressed() {
            continue;
        }
        let focus = pane.focus;
        match &event.logical_key {
            Key::Backspace => {
                match focus {
                    Field::Search => pane.search.pop(),
                    _ => pane.text.pop(),
                };
            }
            Key::Enter => {
                pane.focus = Field::None;
                if focus == Field::Search {
                    let query = pane.search.clone();
                    search(&net, &mut state, &profile, &query);
                }
                break;
            }
            _ => {
                if let Some(text) = &event.text {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        let (field, max) = if focus == Field::Search { (&mut pane.search, 32) } else { (&mut pane.text, 200) };
                        if field.chars().count() < max {
                            field.push(c);
                        }
                    }
                }
            }
        }
    }
}

/// Nach einer Maßnahme die Trefferliste auffrischen.
fn refresh_after_action(mut pane: ResMut<AdminPane>, net: Res<Net>, mut state: ResMut<NetState>, profile: Res<ActiveProfile>) {
    if pane.refresh_after && !state.admin_busy {
        pane.refresh_after = false;
        let message = state.admin_message.clone();
        let query = pane.search.clone();
        state.admin_busy = true;
        net.admin_search(&profile.0, &query);
        state.admin_message = message;
    }
}

fn ban_text(account: &AdminAccount) -> Option<String> {
    (account.banned_until > 0).then(|| {
        let when = if account.banned_until >= BAN_FOREVER {
            "dauerhaft".to_string()
        } else {
            let left = account.banned_until.saturating_sub(crate::core::profile::now_unix());
            if left >= 172_800 {
                format!("noch {} Tage", left.div_ceil(86_400))
            } else {
                format!("noch {} h", left.div_ceil(3_600))
            }
        };
        if account.ban_reason.is_empty() { format!("GESPERRT ({when})") } else { format!("GESPERRT ({when}): {}", account.ban_reason) }
    })
}

#[allow(clippy::too_many_arguments)]
fn sync_window(
    mut commands: Commands,
    pane: Res<AdminPane>,
    net: Res<NetState>,
    profile: Res<ActiveProfile>,
    mp: Res<Multiplayer>,
    state: Res<State<AppState>>,
    time: Res<Time<Real>>,
    window: Option<Single<(Entity, &AdminWindow)>>,
    mut last: Local<f64>,
) {
    let show = pane.open && mp.open && *state.get() == AppState::MainMenu && net.is_admin();
    if !show {
        if let Some(window) = window {
            commands.entity(window.0).despawn();
        }
        return;
    }
    let now = time.elapsed_secs_f64();
    if window.is_some() && now - *last < 0.2 {
        return;
    }
    *last = now;
    let fingerprint = format!(
        "{}|{}|{:?}|{:?}|{:?}|{}|{}|{:?}",
        pane.search,
        pane.text,
        pane.focus,
        pane.selected,
        pane.confirm_delete,
        net.admin_message,
        net.admin_busy,
        net.admin_results.iter().map(|a| (&a.profile.id, &a.profile.name, a.banned_until, a.warnings)).collect::<Vec<_>>()
    );
    if let Some(window) = &window
        && window.1.0 == fingerprint
    {
        return;
    }
    if let Some(window) = window {
        commands.entity(window.0).despawn();
    }
    let own = profile.0.server.account_id.clone();
    let selected = pane
        .selected
        .as_ref()
        .and_then(|id| net.admin_results.iter().find(|a| &a.profile.id == id))
        .cloned();

    commands
        .spawn((
            Name::new("Admin-Fenster"),
            AdminWindow(fingerprint),
            BlocksWorld,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(50),
                margin: UiRect::left(px(-340)),
                width: px(680),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(16)),
                row_gap: px(7),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
                .with_children(|head| {
                    head.spawn(label("ADMIN", 20.0, theme::ACCENT));
                    button(head, AdminUi::Close, "Schließen", theme::BUTTON);
                });
            w.spawn(Node { column_gap: px(8), align_items: AlignItems::Center, ..default() }).with_children(|row| {
                text_field(row, AdminUi::FocusSearch, &pane.search, "Name oder ID (leer = Rangliste)", pane.focus == Field::Search, 420);
                button(row, AdminUi::Search, "Suchen", theme::BUTTON);
            });
            if net.admin_busy {
                w.spawn(label("Lade …", 13.0, theme::TEXT_DIM));
            } else if !net.admin_message.is_empty() {
                w.spawn(label(net.admin_message.clone(), 13.0, theme::MONEY));
            }
            w.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(3),
                max_height: px(230),
                overflow: Overflow::scroll_y(),
                ..default()
            })
            .with_children(|list| {
                for account in &net.admin_results {
                    let is_selected = pane.selected.as_deref() == Some(account.profile.id.as_str());
                    let banned = account.banned_until > 0;
                    list.spawn((
                        theme::button_base(ButtonColors {
                            normal: if is_selected { Color::srgb(0.14, 0.30, 0.45) } else { Color::srgb(0.08, 0.11, 0.16) },
                            hovered: Color::srgb(0.12, 0.18, 0.26),
                        }),
                        AdminUi::Select(account.profile.id.clone()),
                        Node {
                            flex_shrink: 0.0,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(px(10), px(5)),
                            border_radius: BorderRadius::all(px(5)),
                            ..default()
                        },
                    ))
                    .with_children(|row| {
                        row.spawn(label(
                            format!(
                                "{}{}   ·   {:.0} h · {} Umsatz",
                                account.profile.name,
                                if account.is_admin { " (Admin)" } else { "" },
                                account.profile.playtime_s / 3600.0,
                                format_money(account.profile.total_earned)
                            ),
                            14.0,
                            if banned { theme::WARN } else { theme::TEXT },
                        ));
                        let mut chips = Vec::new();
                        if banned {
                            chips.push("gesperrt".to_string());
                        }
                        if account.warnings > 0 {
                            chips.push(format!("{} Verwarnung(en)", account.warnings));
                        }
                        if own.as_deref() == Some(account.profile.id.as_str()) {
                            chips.push("du".to_string());
                        }
                        row.spawn(label(chips.join(" · "), 12.0, theme::TEXT_DIM));
                    });
                }
            });

            let Some(target) = selected else {
                w.spawn(label("Wähle oben einen Spieler aus.", 13.0, theme::TEXT_DIM));
                return;
            };
            let protected = target.is_admin || own.as_deref() == Some(target.profile.id.as_str());
            w.spawn(label(format!("Ausgewählt: {}", target.profile.name), 16.0, theme::ACCENT));
            w.spawn(label(
                format!(
                    "ID {} · {} Aufträge · Spielstand {}",
                    target.profile.id,
                    target.profile.jobs_completed,
                    if target.profile.has_save { "freigegeben" } else { "keiner" }
                ),
                12.0,
                theme::TEXT_DIM,
            ));
            if let Some(text) = ban_text(&target) {
                w.spawn(label(text, 13.0, theme::WARN));
            }
            if protected {
                w.spawn(label("Admins (und du selbst) sind vor Sperren, Löschen und Verwarnen geschützt.", 12.0, theme::TEXT_DIM));
            }
            w.spawn(label("Grund / Nachricht / neuer Name:", 13.0, theme::TEXT_DIM));
            text_field(w, AdminUi::FocusText, &pane.text, "Text für Verwarnung, Sperrgrund oder neuen Namen", pane.focus == Field::Text, 640);
            w.spawn(Node { column_gap: px(8), row_gap: px(6), flex_wrap: FlexWrap::Wrap, ..default() }).with_children(|row| {
                if !protected {
                    button(row, AdminUi::Warn, "Verwarnen", Color::srgb(0.32, 0.24, 0.08));
                    button(row, AdminUi::Ban(Some(24)), "Sperren 1 Tag", RED);
                    button(row, AdminUi::Ban(Some(24 * 7)), "7 Tage", RED);
                    button(row, AdminUi::Ban(Some(24 * 30)), "30 Tage", RED);
                    button(row, AdminUi::Ban(None), "Dauerhaft", RED);
                    button(row, AdminUi::Rename, "Umbenennen", theme::BUTTON);
                }
                if target.banned_until > 0 {
                    button(row, AdminUi::Unban, "Entsperren", GREEN);
                }
                if target.profile.has_save {
                    button(row, AdminUi::ClearSave, "Spielstand entfernen", theme::BUTTON);
                }
                if !protected {
                    let sure = pane.confirm_delete.as_deref() == Some(target.profile.id.as_str());
                    button(row, AdminUi::Delete, if sure { "Wirklich löschen?" } else { "Konto löschen" }, RED);
                }
            });
        });
}

fn text_field(parent: &mut ChildSpawnerCommands, action: AdminUi, text: &str, hint: &str, focused: bool, width: i32) {
    let empty = text.is_empty() && !focused;
    let shown = if empty { hint.to_string() } else { format!("{text}{}", if focused { "|" } else { "" }) };
    parent.spawn((
        theme::button_base(ButtonColors { normal: Color::srgb(0.05, 0.07, 0.10), hovered: Color::srgb(0.08, 0.11, 0.16) }),
        action,
        Node {
            width: px(width),
            padding: UiRect::axes(px(10), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(5)),
            overflow: Overflow::clip(),
            ..default()
        },
        BorderColor::all(if focused { theme::ACCENT } else { Color::srgba(1.0, 1.0, 1.0, 0.15) }),
        children![label(shown, 14.0, if empty { theme::TEXT_DIM } else { theme::TEXT })],
    ));
}

#[allow(clippy::too_many_arguments)]
fn on_action(
    activate: On<Activate>,
    actions: Query<&AdminUi>,
    mut pane: ResMut<AdminPane>,
    net: Res<Net>,
    mut state: ResMut<NetState>,
    profile: Res<ActiveProfile>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    let text = pane.text.trim().to_string();
    let target = pane.selected.clone();
    let send = |pane: &mut AdminPane, state: &mut NetState, what: AdminAction| {
        if let Some(target) = &target {
            state.admin_busy = true;
            state.admin_message.clear();
            net.admin_act(&profile.0, target, what);
            pane.refresh_after = true;
        }
    };
    match action.clone() {
        AdminUi::Close => pane.open = false,
        AdminUi::FocusSearch => pane.focus = Field::Search,
        AdminUi::FocusText => pane.focus = Field::Text,
        AdminUi::Search => {
            pane.focus = Field::None;
            let query = pane.search.clone();
            search(&net, &mut state, &profile, &query);
        }
        AdminUi::Select(id) => {
            pane.selected = Some(id);
            pane.confirm_delete = None;
            pane.focus = Field::None;
        }
        AdminUi::Warn => {
            if text.is_empty() {
                state.admin_message = "Bitte zuerst einen Text für die Verwarnung eingeben.".into();
            } else {
                send(&mut pane, &mut state, AdminAction::Warn { message: text });
                pane.text.clear();
            }
        }
        AdminUi::Ban(hours) => {
            send(&mut pane, &mut state, AdminAction::Ban { hours, reason: text });
            pane.text.clear();
        }
        AdminUi::Unban => send(&mut pane, &mut state, AdminAction::Unban),
        AdminUi::ClearSave => send(&mut pane, &mut state, AdminAction::ClearSave),
        AdminUi::Rename => {
            if text.is_empty() {
                state.admin_message = "Bitte zuerst den neuen Namen eingeben.".into();
            } else {
                send(&mut pane, &mut state, AdminAction::Rename { name: text });
                pane.text.clear();
            }
        }
        AdminUi::Delete => {
            if target.is_some() && pane.confirm_delete == target {
                send(&mut pane, &mut state, AdminAction::Delete);
                pane.confirm_delete = None;
                pane.selected = None;
            } else {
                pane.confirm_delete = target;
            }
        }
        AdminUi::DismissWarning => {
            if !state.new_warnings.is_empty() {
                state.new_warnings.remove(0);
            }
        }
    }
}

/// Verwarnung des Betreibers als Hinweisfenster (in jedem Bildschirm, bis „Verstanden“).
fn sync_warning(mut commands: Commands, net: Res<NetState>, window: Option<Single<(Entity, &WarningWindow)>>) {
    let Some(warning) = net.new_warnings.first() else {
        if let Some(window) = window {
            commands.entity(window.0).despawn();
        }
        return;
    };
    let fingerprint = format!("{}|{}", warning.created_at, warning.message);
    if let Some(window) = &window {
        if window.1.0 == fingerprint {
            return;
        }
        commands.entity(window.0).despawn();
    }
    let message = warning.message.clone();
    let more = net.new_warnings.len() - 1;
    commands
        .spawn((
            Name::new("Verwarnung"),
            WarningWindow(fingerprint),
            BlocksWorld,
            GlobalZIndex(90),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(30),
                margin: UiRect::left(px(-230)),
                width: px(460),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(10),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(label("VERWARNUNG DES BETREIBERS", 19.0, theme::WARN));
            w.spawn((Node { width: px(420), ..default() }, children![label(message, 15.0, theme::TEXT)]));
            if more > 0 {
                w.spawn(label(format!("Noch {more} weitere Verwarnung(en)."), 12.0, theme::TEXT_DIM));
            }
            button(w, AdminUi::DismissWarning, "Verstanden", GREEN);
        });
}
