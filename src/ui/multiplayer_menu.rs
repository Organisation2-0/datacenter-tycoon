//! Mehrspieler-Fenster (Hauptmenü → „Mehrspieler“): Lobbys im LAN oder über den Server suchen,
//! eigene Lobby eröffnen, auf Mitspieler warten und das Rennen starten. Während des Rennens
//! zeigt eine Anzeige oben Restzeit und Rangliste; am Ende erscheint die Siegerehrung.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::core::economy::format_money;
use crate::core::session::TycoonSave;
use crate::multiplayer::link::Phase;
use crate::multiplayer::{Multiplayer, RaceSession, Tab, clock_text, end_race};
use crate::net::{Connection, LoginState, Net, NetState};
use crate::persistence::ActiveProfile;

pub struct MultiplayerMenuPlugin;

impl Plugin for MultiplayerMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayersPane>()
            .add_systems(Update, (type_search, sync_window, sync_race_hud, close_with_escape).chain())
            .add_observer(on_action);
    }
}

/// Bereich „Spieler & Server“: Serverstatus, Freigabe des eigenen Spielstands, Spielersuche.
#[derive(Resource, Default)]
pub(super) struct PlayersPane {
    open: bool,
    search: String,
    focus: bool,
}

#[derive(Component)]
struct MpWindow(String);

#[derive(Component)]
struct RaceHud(String);

#[derive(Component, Clone, Copy, Debug)]
enum MpAction {
    Close,
    SetTab(Tab),
    ShowPlayers,
    FocusSearch,
    Search,
    ToggleShare,
    GoogleLogin,
    CancelLogin,
    SignOut,
    /// Admin-Fenster öffnen (nur für Admins).
    Admin,
    /// Spielstand des Spielers an dieser Stelle der Trefferliste ansehen.
    View(usize),
    Refresh,
    HostLan,
    HostServer,
    Join(usize),
    CycleMinutes,
    ToggleMode,
    CycleMax,
    Start,
    Leave,
    BackToMenu,
}

pub(super) fn close_with_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut mp: ResMut<Multiplayer>,
    mut pane: ResMut<PlayersPane>,
    state: Res<State<AppState>>,
    admin: Res<super::admin_panel::AdminPane>,
) {
    if *state.get() == AppState::MainMenu && mp.open && !admin.open && keys.just_pressed(KeyCode::Escape) {
        if pane.focus {
            pane.focus = false;
        } else {
            mp.open = false;
        }
    }
}

/// Tippen ins Suchfeld (nur solange es den Fokus hat).
fn type_search(
    mut events: MessageReader<KeyboardInput>,
    mut pane: ResMut<PlayersPane>,
    mp: Res<Multiplayer>,
    net: Res<Net>,
    mut net_state: ResMut<NetState>,
) {
    if !pane.focus || !mp.open {
        events.clear();
        return;
    }
    for event in events.read() {
        if !event.state.is_pressed() {
            continue;
        }
        match &event.logical_key {
            Key::Backspace => {
                pane.search.pop();
            }
            Key::Enter => {
                pane.focus = false;
                start_search(&pane.search, &net, &mut net_state);
                break;
            }
            _ => {
                if let Some(text) = &event.text {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        if pane.search.chars().count() < 32 {
                            pane.search.push(c);
                        }
                    }
                }
            }
        }
    }
}

fn start_search(query: &str, net: &Net, state: &mut NetState) {
    state.searching = true;
    state.search_message = "Suche …".to_string();
    net.search(query);
}

fn button(parent: &mut ChildSpawnerCommands, action: MpAction, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: color,
            hovered: color.lighter(0.08),
        }),
        action,
        Node {
            padding: UiRect::axes(px(14), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 14.0, theme::TEXT)],
    ));
}

const GREEN: Color = Color::srgb(0.10, 0.30, 0.20);

#[allow(clippy::too_many_arguments)]
fn sync_window(
    mut commands: Commands,
    mp: Res<Multiplayer>,
    net: Res<NetState>,
    pane: Res<PlayersPane>,
    profile: Res<ActiveProfile>,
    state: Res<State<AppState>>,
    time: Res<Time<Real>>,
    window: Option<Single<(Entity, &MpWindow), Without<super::anim::Closing>>>,
    mut last: Local<f64>,
) {
    let show = mp.open && *state.get() == AppState::MainMenu;
    if !show {
        if let Some(window) = window {
            super::anim::close(&mut commands, window.0, false, super::anim::enabled(&profile));
        }
        return;
    }
    // Höchstens 5× pro Sekunde prüfen, ob sich der sichtbare Inhalt geändert hat.
    let now = time.elapsed_secs_f64();
    if window.is_some() && now - *last < 0.2 {
        return;
    }
    *last = now;
    let fingerprint = {
        let lobby = mp.link.as_ref().map(|l| {
            format!(
                "{:?}|{}|{}|{:?}|{}",
                l.role,
                l.connected,
                l.roster.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(","),
                l.phase,
                l.lobby_name
            )
        });
        format!(
            "{:?}|{:?}|{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{:?}|{}|{}|{}|{:?}",
            mp.tab,
            lobby,
            mp.status,
            mp.minutes,
            mp.max_players,
            mp.lan.iter().map(|f| (&f.name, f.players)).collect::<Vec<_>>(),
            mp.server.iter().map(|f| (&f.name, f.players)).collect::<Vec<_>>(),
            net.connection,
            profile.0.server.account_id.is_some(),
            mp.coop_mode,
            pane.open,
            pane.search,
            pane.focus,
            net.search_results.iter().map(|p| (&p.id, p.has_save, p.total_earned as u64)).collect::<Vec<_>>(),
            net.search_message,
            net.view_message,
            net.fetching_save,
            profile.0.settings.share_save,
            net.login,
            crate::net::signed_in(&profile.0),
            net.is_admin(),
            net.warnings.len(),
            net.status.as_ref().map(|s| (s.banned_until, s.ban_reason.clone()))
        )
    };
    if let Some(window) = &window
        && window.1.0 == fingerprint
    {
        return;
    }
    if let Some(window) = window {
        commands.entity(window.0).despawn();
    }

    commands
        .spawn((
            Name::new("Mehrspieler-Fenster"),
            MpWindow(fingerprint),
            super::anim::AnimOpen { key: "multiplayer", overlay: false },
            BlocksWorld,
            GlobalZIndex(30),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: px(90),
                margin: UiRect::left(px(-310)),
                width: px(620),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(8),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            w.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|head| {
                head.spawn(label("MEHRSPIELER", 20.0, theme::ACCENT));
                button(head, MpAction::Close, "Schließen", theme::BUTTON);
            });
            w.spawn((
                Node {
                    width: px(580),
                    ..default()
                },
                children![label(
                    "Rennen: Alle starten im selben Keller mit denselben Aufträgen, wer nach Ablauf der \
                     Zeit am meisten verdient hat, gewinnt. Koop: bis zu 4 Spieler führen gemeinsam eine \
                     Firma – jeder baut in seiner eigenen Halle, die Kasse teilen alle. Dein normaler \
                     Spielstand bleibt in beiden Modi unberührt.",
                    13.0,
                    theme::TEXT_DIM
                )],
            ));
            if let Some(link) = &mp.link {
                lobby_view(w, &mp, link);
            } else if !crate::net::signed_in(&profile.0) {
                login_view(w, &net);
            } else {
                browse_view(w, &mp, &net, &profile, &pane);
            }
            if !mp.status.is_empty() {
                w.spawn((
                    Node {
                        width: px(580),
                        ..default()
                    },
                    children![label(mp.status.clone(), 13.0, theme::WARN)],
                ));
            }
        });
}

fn browse_view(w: &mut ChildSpawnerCommands, mp: &Multiplayer, net: &NetState, profile: &ActiveProfile, pane: &PlayersPane) {
    w.spawn(Node {
        column_gap: px(8),
        ..default()
    })
    .with_children(|tabs| {
        for (tab, text) in [(Tab::Lan, "LAN-Suche"), (Tab::Server, "Über den Server")] {
            let color = if mp.tab == tab && !pane.open { Color::srgb(0.14, 0.30, 0.45) } else { theme::BUTTON };
            button(tabs, MpAction::SetTab(tab), text, color);
        }
        button(
            tabs,
            MpAction::ShowPlayers,
            "Spieler & Server",
            if pane.open { Color::srgb(0.14, 0.30, 0.45) } else { theme::BUTTON },
        );
        if !pane.open {
            button(tabs, MpAction::Refresh, "Aktualisieren", theme::BUTTON);
        }
        if net.is_admin() {
            button(tabs, MpAction::Admin, "Admin", Color::srgb(0.32, 0.12, 0.10));
        }
    });
    if pane.open {
        players_view(w, net, profile, pane);
        return;
    }
    let list = if mp.tab == Tab::Lan { &mp.lan } else { &mp.server };
    w.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        min_height: px(120),
        ..default()
    })
    .with_children(|rows| {
        if list.is_empty() {
            let hint = match mp.tab {
                Tab::Lan => "Keine Lobbys im lokalen Netzwerk gefunden. Ein Freund muss im selben WLAN/LAN eine Lobby eröffnen.",
                Tab::Server => match &net.connection {
                    Connection::Offline(_) => "Server nicht erreichbar – prüfe deine Verbindung.",
                    _ if profile.0.server.account_id.is_none() => "Noch kein Server-Konto (wird beim Start automatisch angelegt).",
                    _ => "Keine offenen Lobbys auf dem Server.",
                },
            };
            rows.spawn((
                Node {
                    width: px(580),
                    ..default()
                },
                children![label(hint, 14.0, theme::TEXT_DIM)],
            ));
        }
        for (i, found) in list.iter().enumerate() {
            rows.spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(px(10), px(6)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.08, 0.11, 0.16)),
            ))
            .with_children(|row| {
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    width: px(400),
                    ..default()
                })
                .with_children(|col| {
                    col.spawn(label(found.name.clone(), 15.0, theme::TEXT));
                    col.spawn(label(
                        format!(
                            "{} · Host {} · {}/{} Spieler{}",
                            if found.coop { "Koop" } else { "Rennen" },
                            found.host,
                            found.players,
                            found.max,
                            if found.coop { String::new() } else { format!(" · {} min", found.minutes) }
                        ),
                        12.0,
                        theme::TEXT_DIM,
                    ));
                });
                button(row, MpAction::Join(i), "Beitreten", GREEN);
            });
        }
    });
    w.spawn(Node {
        column_gap: px(8),
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        row_gap: px(6),
        margin: UiRect::top(px(6)),
        ..default()
    })
    .with_children(|host| {
        host.spawn(label("Eigene Lobby:", 14.0, theme::ACCENT));
        button(host, MpAction::ToggleMode, if mp.coop_mode { "Modus: Koop" } else { "Modus: Rennen" }, theme::BUTTON);
        if !mp.coop_mode {
            button(host, MpAction::CycleMinutes, &format!("Dauer: {} min", mp.minutes), theme::BUTTON);
        }
        let max = if mp.coop_mode { mp.max_players.min(4) } else { mp.max_players };
        button(host, MpAction::CycleMax, &format!("max. {max} Spieler"), theme::BUTTON);
        button(host, MpAction::HostLan, "Im LAN eröffnen", GREEN);
        button(host, MpAction::HostServer, "Über Server eröffnen", GREEN);
    });
}

/// Ohne Google-Anmeldung gibt es im Mehrspieler-Fenster nichts zu tun.
fn login_view(w: &mut ChildSpawnerCommands, net: &NetState) {
    if let Some(status) = net.status.as_ref().filter(|s| s.banned_until > 0) {
        w.spawn(label("Dein Konto ist gesperrt", 17.0, theme::WARN));
        let when = if status.banned_until >= datacenter_proto::BAN_FOREVER {
            "dauerhaft".to_string()
        } else {
            let left = status.banned_until.saturating_sub(crate::core::profile::now_unix());
            if left >= 172_800 { format!("noch {} Tage", left.div_ceil(86_400)) } else { format!("noch {} Stunden", left.div_ceil(3_600)) }
        };
        let reason = if status.ban_reason.is_empty() { String::new() } else { format!(" Grund: {}", status.ban_reason) };
        w.spawn((
            Node { width: px(580), ..default() },
            children![label(
                format!("Mehrspieler, Hochladen und Anschauen sind gesperrt ({when}).{reason} Eigene Spielstände kannst du weiter normal spielen."),
                14.0,
                theme::TEXT
            )],
        ));
        return;
    }
    w.spawn(label("Anmeldung erforderlich", 17.0, theme::ACCENT));
    w.spawn((
        Node { width: px(580), ..default() },
        children![label(
            "Für Mehrspieler (Rennen, Koop, LAN und Server-Lobbys), das Hochladen deines Spielstands              und das Anschauen anderer Spielstände brauchst du ein Konto. Es wird ausschließlich über              Google angelegt: Das Spiel öffnet dazu deinen Browser. Gespeichert wird nur eine              anonyme Google-Kennung – keine E-Mail-Adresse und kein Klarname. Ein bisheriges              Server-Konto von diesem Profil wird dabei mit deinem Google-Konto verknüpft.",
            13.0,
            theme::TEXT_DIM
        )],
    ));
    match (&net.login, &net.auth, &net.connection) {
        (LoginState::Waiting, _, _) => {
            w.spawn(label("Warte auf die Anmeldung im Browser …", 14.0, theme::MONEY));
            button(w, MpAction::CancelLogin, "Abbrechen", theme::BUTTON);
        }
        (_, None, Connection::Offline(reason)) => {
            w.spawn(label(format!("Server nicht erreichbar – {reason}"), 14.0, theme::WARN));
        }
        (_, None, _) => {
            w.spawn(label("Verbinde mit dem Server …", 14.0, theme::TEXT_DIM));
        }
        (login, Some(config), _) if config.google_client_id.is_empty() => {
            let _ = login;
            w.spawn(label("Die Google-Anmeldung ist auf dem Server noch nicht eingerichtet.", 14.0, theme::WARN));
        }
        (login, Some(_), _) => {
            if let LoginState::Failed(message) = login {
                w.spawn(label(message.clone(), 14.0, theme::WARN));
            }
            button(w, MpAction::GoogleLogin, "Mit Google anmelden", GREEN);
        }
    }
}

/// Kleiner runder Avatar mit Anfangsbuchstaben.
fn avatar(parent: &mut ChildSpawnerCommands, index: u8, name: &str) {
    parent.spawn((
        Node {
            width: px(28),
            height: px(28),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(14)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(super::settings_menu::avatar_color(index)),
        children![label(
            name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
            14.0,
            Color::srgb(0.05, 0.07, 0.10)
        )],
    ));
}

/// Serverstatus, Freigabe des eigenen Spielstands und Spielersuche mit „Anschauen“.
fn players_view(w: &mut ChildSpawnerCommands, net: &NetState, profile: &ActiveProfile, pane: &PlayersPane) {
    let (status, color) = match &net.connection {
        Connection::Online => ("Verbunden".to_string(), theme::MONEY),
        Connection::Unknown => ("Verbinde …".to_string(), theme::TEXT_DIM),
        Connection::Offline(reason) => (format!("Offline – {reason}"), theme::WARN),
    };
    w.spawn(label(format!("Server-Status: {status}"), 14.0, color));
    if profile.0.server.google {
        w.spawn(Node { align_items: AlignItems::Center, column_gap: px(10), ..default() }).with_children(|row| {
            row.spawn(label("Angemeldet mit Google", 13.0, theme::MONEY));
            button(row, MpAction::SignOut, "Abmelden", theme::BUTTON);
        });
    }
    if let Some(server) = &net.server_profile {
        w.spawn(label(format!("Dein Konto: {}", server.name), 13.0, theme::TEXT_DIM));
    }
    if !net.notice.is_empty() {
        w.spawn(label(net.notice.clone(), 13.0, theme::WARN));
    }
    w.spawn((
        Node { width: px(580), ..default() },
        children![label(
            "Dein Konto und deine Statistik sind für andere Spieler sichtbar. Zusätzlich kann der zuletzt \
             gespielte Spielstand zum Anschauen bereitliegen – andere können ihn nur ansehen, nichts \
             verändern. Deine Spielstände bleiben auf diesem Rechner.",
            12.0,
            theme::TEXT_DIM
        )],
    ));
    w.spawn(Node { align_items: AlignItems::Center, column_gap: px(10), ..default() }).with_children(|row| {
        let on = profile.0.settings.share_save;
        button(
            row,
            MpAction::ToggleShare,
            if on { "Spielstand freigeben: An" } else { "Spielstand freigeben: Aus" },
            if on { GREEN } else { theme::BUTTON },
        );
    });

    w.spawn((label("Spieler suchen", 16.0, theme::ACCENT), Node { margin: UiRect::top(px(6)), ..default() }));
    w.spawn(Node { column_gap: px(8), align_items: AlignItems::Center, ..default() }).with_children(|row| {
        let empty = pane.search.is_empty() && !pane.focus;
        let shown = if empty {
            "Name oder ID (leer = Rangliste)".to_string()
        } else {
            format!("{}{}", pane.search, if pane.focus { "|" } else { "" })
        };
        row.spawn((
            theme::button_base(ButtonColors {
                normal: Color::srgb(0.05, 0.07, 0.10),
                hovered: Color::srgb(0.08, 0.11, 0.16),
            }),
            MpAction::FocusSearch,
            Node {
                width: px(380),
                padding: UiRect::axes(px(10), px(7)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BorderColor::all(if pane.focus { theme::ACCENT } else { Color::srgba(1.0, 1.0, 1.0, 0.15) }),
            children![label(shown, 15.0, if empty { theme::TEXT_DIM } else { theme::TEXT })],
        ));
        button(row, MpAction::Search, "Suchen", theme::BUTTON);
    });
    if !net.search_message.is_empty() {
        w.spawn(label(net.search_message.clone(), 13.0, theme::TEXT_DIM));
    }
    if net.fetching_save {
        w.spawn(label("Spielstand wird geladen …", 13.0, theme::TEXT_DIM));
    } else if !net.view_message.is_empty() {
        w.spawn(label(net.view_message.clone(), 13.0, theme::WARN));
    }
    let own = profile.0.server.account_id.as_deref();
    w.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(4), max_height: px(300), overflow: Overflow::scroll_y(), ..default() })
        .with_children(|list| {
            for (i, result) in net.search_results.iter().enumerate() {
                list.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: px(10),
                        padding: UiRect::axes(px(10), px(6)),
                        border_radius: BorderRadius::all(px(5)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.08, 0.11, 0.16)),
                ))
                .with_children(|row| {
                    avatar(row, result.avatar, &result.name);
                    row.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() }).with_children(|col| {
                        col.spawn(label(result.name.clone(), 15.0, theme::TEXT));
                        col.spawn(label(
                            format!(
                                "{:.0} h · {} Aufträge · {} Umsatz",
                                result.playtime_s / 3600.0,
                                result.jobs_completed,
                                format_money(result.total_earned)
                            ),
                            12.0,
                            theme::TEXT_DIM,
                        ));
                    });
                    if own == Some(result.id.as_str()) {
                        row.spawn(label("du", 13.0, theme::MONEY));
                    } else if result.has_save {
                        button(row, MpAction::View(i), "Anschauen", GREEN);
                    } else {
                        row.spawn(label("kein Spielstand", 12.0, theme::TEXT_DIM));
                    }
                });
            }
        });
}

fn lobby_view(w: &mut ChildSpawnerCommands, _mp: &Multiplayer, link: &crate::multiplayer::link::Link) {
    use crate::multiplayer::link::Role;
    let title = if link.lobby_name.is_empty() { "Lobby".to_string() } else { link.lobby_name.clone() };
    let detail = if link.coop {
        format!("Koop · max. {} Spieler", link.max_players)
    } else {
        format!("Rennen · {} min · max. {} Spieler", link.minutes, link.max_players)
    };
    w.spawn(label(format!("{title} · {detail}"), 16.0, theme::TEXT));
    if link.role == Role::Client && !link.connected {
        w.spawn(label("Verbinde …", 14.0, theme::TEXT_DIM));
    }
    for (i, player) in link.roster.iter().enumerate() {
        let tag = match (i == 0, i == link.you) {
            (true, true) => " (Host, du)",
            (true, false) => " (Host)",
            (false, true) => " (du)",
            _ => "",
        };
        w.spawn(label(format!("• {}{tag}", player.name), 15.0, theme::TEXT));
    }
    w.spawn(Node {
        column_gap: px(8),
        margin: UiRect::top(px(8)),
        ..default()
    })
    .with_children(|row| {
        if link.role == Role::Host {
            button(row, MpAction::Start, if link.coop { "Koop starten" } else { "Rennen starten" }, GREEN);
        } else {
            row.spawn(label("Der Host startet die Runde.", 14.0, theme::TEXT_DIM));
        }
        button(row, MpAction::Leave, "Lobby verlassen", Color::srgb(0.30, 0.12, 0.10));
    });
}

#[allow(clippy::too_many_arguments)]
fn on_action(
    activate: On<Activate>,
    actions: Query<&MpAction>,
    mut mp: ResMut<Multiplayer>,
    mut race: ResMut<RaceSession>,
    mut tycoon: ResMut<TycoonSave>,
    mut next: ResMut<NextState<AppState>>,
    mut profile: ResMut<ActiveProfile>,
    time: Res<Time<Real>>,
    mut pane: ResMut<PlayersPane>,
    net: Res<Net>,
    mut net_state: ResMut<NetState>,
    mut admin: ResMut<super::admin_panel::AdminPane>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match *action {
        MpAction::Close => mp.open = false,
        MpAction::Admin => admin.show(&net, &mut net_state, &profile),
        MpAction::ShowPlayers => {
            pane.open = true;
            mp.status.clear();
            if net_state.search_results.is_empty() {
                start_search(&pane.search, &net, &mut net_state);
            }
        }
        MpAction::FocusSearch => pane.focus = true,
        MpAction::Search => {
            pane.focus = false;
            start_search(&pane.search, &net, &mut net_state);
        }
        MpAction::GoogleLogin => net.start_login(&mut net_state, &profile.0),
        MpAction::CancelLogin => net.cancel_login(),
        MpAction::SignOut => {
            crate::net::sign_out(&mut profile.0, &mut net_state);
            pane.open = false;
        }
        MpAction::ToggleShare => {
            let on = !profile.0.settings.share_save;
            profile.0.settings.share_save = on;
        }
        MpAction::View(i) => {
            if !net_state.fetching_save
                && let Some(found) = net_state.search_results.get(i).cloned()
            {
                net_state.fetching_save = true;
                net_state.view_message.clear();
                net.fetch_save(&found.id, &found.name);
            }
        }
        MpAction::SetTab(tab) => {
            pane.open = false;
            pane.focus = false;
            mp.tab = tab;
            mp.status.clear();
            mp.refresh_server_list();
        }
        MpAction::Refresh => {
            mp.lan.clear();
            mp.refresh_server_list();
        }
        MpAction::HostLan => mp.host(&profile, false),
        MpAction::HostServer => mp.host(&profile, true),
        MpAction::Join(i) => {
            let found = if mp.tab == Tab::Lan { mp.lan.get(i) } else { mp.server.get(i) }.cloned();
            if let Some(found) = found {
                mp.join(&profile, &found);
            }
        }
        MpAction::CycleMinutes => {
            mp.minutes = match mp.minutes {
                5 => 10,
                10 => 20,
                20 => 30,
                _ => 5,
            }
        }
        MpAction::ToggleMode => {
            mp.coop_mode = !mp.coop_mode;
            if mp.coop_mode {
                mp.max_players = mp.max_players.min(4);
            }
        }
        MpAction::CycleMax => {
            let top = if mp.coop_mode { 4 } else { 8 };
            mp.max_players = if mp.max_players >= top { 2 } else { mp.max_players + 1 };
        }
        MpAction::Start => {
            let now = time.elapsed_secs_f64();
            if let Some(link) = &mut mp.link {
                if link.coop {
                    link.start_coop(now, crate::persistence::peek_coop_balance());
                } else {
                    link.start_race(now);
                }
            }
        }
        MpAction::Leave => mp.leave(&profile),
        MpAction::BackToMenu => {
            end_race(&mut mp, &mut race, &mut tycoon, &profile);
            next.set(AppState::MainMenu);
        }
    }
}

/// Anzeige im Spiel: Restzeit, Rangliste und am Ende die Siegerehrung.
fn sync_race_hud(
    mut commands: Commands,
    mp: Res<Multiplayer>,
    race: Res<RaceSession>,
    state: Res<State<AppState>>,
    time: Res<Time<Real>>,
    hud: Option<Single<(Entity, &RaceHud)>>,
    mut last: Local<f64>,
) {
    let show = race.active && *state.get() == AppState::TycoonMode && mp.link.is_some();
    if !show {
        if let Some(hud) = hud {
            commands.entity(hud.0).despawn();
        }
        return;
    }
    let now = time.elapsed_secs_f64();
    if hud.is_some() && now - *last < 0.25 {
        return;
    }
    *last = now;
    let Some(link) = &mp.link else { return };
    let remaining = link.remaining(now);
    let ranking = link.ranking();
    let fingerprint = format!(
        "{}|{}|{:?}|{}",
        remaining.map_or(0, |r| r as u64),
        ranking.iter().map(|(_, p)| format!("{}{}{}", p.name, p.earned as i64, p.jobs)).collect::<String>(),
        (race.finished, link.you),
        link.treasury.map_or(0, |t| t as i64)
    );
    if let Some(hud) = &hud
        && hud.1.0 == fingerprint
    {
        return;
    }
    if let Some(hud) = hud {
        commands.entity(hud.0).despawn();
    }
    let finished = race.finished || link.phase == Phase::Done;
    commands
        .spawn((
            Name::new("Renn-Anzeige"),
            RaceHud(fingerprint),
            BlocksWorld,
            DespawnOnExit(AppState::TycoonMode),
            GlobalZIndex(25),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: if finished { px(160) } else { px(70) },
                margin: UiRect::left(px(if finished { -230 } else { -200 })),
                width: px(if finished { 460 } else { 400 }),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                row_gap: px(4),
                ..default()
            },
            super::skin::Panel::Dark,
        ))
        .with_children(|w| {
            if finished {
                let winner = ranking.first().map_or("–".to_string(), |(_, p)| p.name.clone());
                if race.coop {
                    w.spawn(label("KOOP-SITZUNG BEENDET", 22.0, theme::ACCENT));
                    w.spawn(label("Deine Halle wurde in deinem Koop-Spielstand gesichert.", 14.0, theme::TEXT_DIM));
                } else {
                    w.spawn(label("RENNEN BEENDET", 22.0, theme::ACCENT));
                    w.spawn(label(format!("Sieger: {winner}"), 18.0, theme::MONEY));
                }
            } else if race.coop {
                let cash = link.treasury.map_or("–".to_string(), format_money);
                w.spawn(label(format!("KOOP · gemeinsame Kasse {cash}"), 18.0, theme::ACCENT));
            } else {
                let text = remaining.map_or("–".to_string(), clock_text);
                w.spawn(label(format!("RENNEN · noch {text}"), 18.0, theme::ACCENT));
            }
            for (place, (index, player)) in ranking.iter().enumerate() {
                let mine = *index == link.you;
                w.spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    width: percent(100),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(label(
                        if race.coop { format!("• {}", player.name) } else { format!("{}. {}", place + 1, player.name) },
                        15.0,
                        if mine { theme::ACCENT } else { theme::TEXT },
                    ));
                    row.spawn(label(
                        format!(
                            "{} · {} Aufträge · {:.1} TFLOPS",
                            format_money(player.earned),
                            player.jobs,
                            player.tflops
                        ),
                        13.0,
                        theme::TEXT_DIM,
                    ));
                });
            }
            if finished {
                w.spawn(Node {
                    margin: UiRect::top(px(8)),
                    ..default()
                })
                .with_children(|row| {
                    button(row, MpAction::BackToMenu, "Zurück zum Hauptmenü", GREEN);
                });
            }
        });
}
