//! Einstellungen & Profil (F9, oder im Hauptmenü): Spielerprofil, Steuerung, Spiel,
//! und Oberfläche. (Server-Status und Spielersuche stehen im Mehrspieler-Fenster.) Die Werte stammen aus dem aktiven Profil
//! ([`ActiveProfile`]) und werden automatisch gespeichert.
//!
//! Texteingabe (Name) ist nur im Hauptmenü möglich – im Spiel würden
//! die Buchstaben sonst Tastenkürzel auslösen.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui_widgets::Activate;

use crate::controls::{Bind, Keybinds, key_table};

use super::skin::Panel;
use super::theme::{self, label};
use super::{BlocksWorld, ButtonColors};
use crate::AppState;
use crate::core::economy::format_money;
use crate::core::profile::{self, AVATAR_COUNT, Profile, clean_name};
use crate::persistence::{ActiveProfile, SwitchProfile};

pub struct SettingsMenuPlugin;

impl Plugin for SettingsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SettingsMenu>()
            .add_systems(
                Update,
                (capture_key, toggle_with_key, type_into_field, sync_window, scroll_body, apply_ui_scale).chain(),
            )
            .add_observer(on_action);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Profile,
    Controls,
    Game,
    Interface,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Profile, Tab::Controls, Tab::Game, Tab::Interface];

    fn label(self) -> &'static str {
        match self {
            Tab::Profile => "Profil",
            Tab::Controls => "Steuerung",
            Tab::Game => "Spiel",
            Tab::Interface => "Oberfläche",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Name,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    MouseSens,
    InvertY,
    MoveSpeed,
    Autosave,
    AutoUpdate,
    AutosaveInterval,
    UiScale,
    ShowFps,
    Fullscreen,
    Animations,
    DiscordPresence,
    ToastSeconds,
    MusicVolume,
}

#[derive(Resource, Default)]
pub struct SettingsMenu {
    pub open: bool,
    tab: Tab,
    dirty: bool,
    focus: Option<Field>,
    name: String,
    message: String,
    confirm_delete: Option<String>,
    /// Aktion, die gerade auf eine neue Taste wartet.
    rebind: Option<Bind>,
    /// Esc beendete nur das Belegen und soll das Fenster nicht schließen.
    swallow_escape: bool,
    scroll: f32,
}

#[derive(Component)]
struct SettingsBody;

#[derive(Component)]
struct SettingsRoot;

#[derive(Component, Clone, Debug)]
enum Action {
    Close,
    Tab(Tab),
    Step(Setting, i8),
    Toggle(Setting),
    Avatar(u8),
    Focus(Field),
    Switch(String),
    Delete(String),
    NewProfile,
    Rebind(Bind),
    ResetBinds,
}

const AVATARS: [Color; AVATAR_COUNT as usize] = [
    Color::srgb(0.30, 0.80, 1.00),
    Color::srgb(0.45, 0.95, 0.55),
    Color::srgb(1.00, 0.65, 0.25),
    Color::srgb(0.95, 0.40, 0.45),
    Color::srgb(0.75, 0.50, 1.00),
    Color::srgb(1.00, 0.85, 0.30),
    Color::srgb(0.40, 0.90, 0.85),
    Color::srgb(0.85, 0.85, 0.90),
];

pub fn avatar_color(index: u8) -> Color {
    AVATARS[index as usize % AVATARS.len()]
}

/// Hauptmenü-Knopf / Taste: Fenster öffnen.
pub fn open(menu: &mut SettingsMenu, profile: &Profile, tab: Tab) {
    menu.open = true;
    menu.tab = tab;
    menu.rebind = None;
    menu.scroll = 0.0;
    menu.dirty = true;
    menu.focus = None;
    menu.name = profile.name.clone();
    menu.message.clear();
    menu.confirm_delete = None;
}

pub fn open_profile(menu: &mut SettingsMenu, profile: &Profile) {
    open(menu, profile, Tab::Profile);
}

pub fn open_settings(menu: &mut SettingsMenu, profile: &Profile) {
    open(menu, profile, Tab::Controls);
}

fn toggle_with_key(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    mut menu: ResMut<SettingsMenu>,
    profile: Res<ActiveProfile>,
) {
    if menu.swallow_escape {
        menu.swallow_escape = false;
        return;
    }
    if menu.open && keys.just_pressed(KeyCode::Escape) {
        if menu.focus.take().is_some() {
            menu.dirty = true;
        } else {
            menu.open = false;
            menu.dirty = true;
        }
    } else if binds.just_pressed(&keys, crate::controls::Bind::Settings) && menu.focus.is_none() {
        if menu.open {
            menu.open = false;
            menu.dirty = true;
        } else {
            open(&mut menu, &profile.0, Tab::Controls);
        }
    }
}

/// Tastatureingabe in das fokussierte Textfeld.
fn type_into_field(
    mut events: MessageReader<KeyboardInput>,
    mut menu: ResMut<SettingsMenu>,
    mut profile: ResMut<ActiveProfile>,
) {
    let Some(field) = menu.focus else {
        events.clear();
        return;
    };
    for event in events.read() {
        if !event.state.is_pressed() {
            continue;
        }
        let buffer = match field {
            Field::Name => &mut menu.name,
        };
        match &event.logical_key {
            Key::Backspace => {
                buffer.pop();
            }
            Key::Enter => {
                menu.focus = None;
                menu.dirty = true;
                break;
            }
            _ => {
                if let Some(text) = &event.text {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        if buffer.chars().count() < 64 {
                            buffer.push(c);
                        }
                    }
                }
            }
        }
        // Änderungen sofort ins Profil übernehmen.
        match field {
            Field::Name => {
                let cleaned = clean_name(&menu.name);
                if !menu.name.trim().is_empty() && profile.0.name != cleaned {
                    profile.0.name = cleaned;
                }
            }
        }
        menu.dirty = true;
    }
}

fn apply_ui_scale(profile: Res<ActiveProfile>, mut scale: ResMut<UiScale>) {
    if profile.is_changed() {
        let wanted = profile.0.settings.ui_scale;
        if (scale.0 - wanted).abs() > f32::EPSILON {
            scale.0 = wanted;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Aufbau
// ---------------------------------------------------------------------------------------------

fn sync_window(
    mut commands: Commands,
    mut menu: ResMut<SettingsMenu>,
    profile: Res<ActiveProfile>,
    updater: Res<crate::updater::Updater>,
    state: Res<State<AppState>>,
    root: Option<Single<Entity, (With<SettingsRoot>, Without<super::anim::Closing>)>>,
) {
    if profile.is_changed() || (menu.open && updater.is_changed()) {
        menu.dirty = true;
    }
    if !menu.dirty {
        return;
    }
    menu.dirty = false;
    if let Some(root) = root {
        if menu.open {
            commands.entity(*root).despawn();
        } else {
            super::anim::close(&mut commands, *root, true, super::anim::enabled(&profile));
        }
    }
    if menu.open {
        spawn_window(&mut commands, &menu, &profile.0, *state.get() == AppState::MainMenu, &updater.status_line());
    }
}

fn button(parent: &mut ChildSpawnerCommands, action: Action, text: impl Into<String>, selected: bool) {
    parent.spawn((
        theme::button_base(ButtonColors {
            normal: if selected { Color::srgb(0.08, 0.32, 0.45) } else { theme::BUTTON },
            hovered: if selected { Color::srgb(0.12, 0.45, 0.62) } else { theme::BUTTON_HOVER },
        }),
        action,
        Node {
            padding: UiRect::axes(px(14), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 15.0, theme::TEXT)],
    ));
}

fn row(parent: &mut ChildSpawnerCommands, title: &str, content: impl FnOnce(&mut ChildSpawnerCommands)) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            padding: UiRect::vertical(px(5)),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|r| {
            r.spawn(label(title, 16.0, theme::TEXT));
            r.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(8),
                ..default()
            })
            .with_children(content);
        });
}

fn stepper(parent: &mut ChildSpawnerCommands, title: &str, setting: Setting, value: String) {
    row(parent, title, |c| {
        button(c, Action::Step(setting, -1), " − ", false);
        c.spawn((
            Node {
                min_width: px(80),
                justify_content: JustifyContent::Center,
                ..default()
            },
            label(value, 16.0, theme::ACCENT),
        ));
        button(c, Action::Step(setting, 1), " + ", false);
    });
}

fn toggle(parent: &mut ChildSpawnerCommands, title: &str, setting: Setting, on: bool) {
    row(parent, title, |c| {
        button(c, Action::Toggle(setting), if on { "An" } else { "Aus" }, on);
    });
}

fn text_field(parent: &mut ChildSpawnerCommands, field: Field, value: &str, focused: bool, enabled: bool, placeholder: &str) {
    let shown = if value.is_empty() && !focused { placeholder.to_string() } else { format!("{value}{}", if focused { "|" } else { "" }) };
    let color = if value.is_empty() && !focused { theme::TEXT_DIM } else { theme::TEXT };
    let mut entity = parent.spawn((
        Node {
            width: px(330),
            padding: UiRect::axes(px(10), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.05, 0.07, 0.10)),
        BorderColor::all(if focused { theme::ACCENT } else { Color::srgba(1.0, 1.0, 1.0, 0.15) }),
        children![label(shown, 15.0, color)],
    ));
    if enabled {
        entity.insert((
            theme::button_base(ButtonColors {
                normal: Color::srgb(0.05, 0.07, 0.10),
                hovered: Color::srgb(0.08, 0.11, 0.16),
            }),
            Action::Focus(field),
        ));
    }
}

fn avatar_dot(parent: &mut ChildSpawnerCommands, color: Color, initial: &str, size: f32) {
    parent.spawn((
        Node {
            width: px(size),
            height: px(size),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(size / 2.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(color),
        children![label(initial.to_string(), size * 0.5, Color::srgb(0.05, 0.07, 0.10))],
    ));
}

fn initial(name: &str) -> String {
    name.chars().next().map_or("?".into(), |c| c.to_uppercase().to_string())
}

fn hours(seconds: f64) -> String {
    let minutes = (seconds / 60.0) as u64;
    format!("{} h {:02} min", minutes / 60, minutes % 60)
}

/// Datum (UTC) aus Unix-Sekunden.
fn date(unix: u64) -> String {
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}.{month:02}.{year}")
}

fn spawn_window(commands: &mut Commands, menu: &SettingsMenu, profile: &Profile, in_menu: bool, update_line: &str) {
    let s = &profile.settings;
    commands
        .spawn((
            Name::new("Einstellungen"),
            SettingsRoot,
            super::anim::AnimOpen { key: "settings", overlay: true },
            BlocksWorld,
            GlobalZIndex(15),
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
                        width: px(780),
                        max_width: percent(95),
                        height: px(620),
                        max_height: percent(92),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(px(22)),
                        row_gap: px(10),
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
                        .with_children(|bar| {
                            bar.spawn(label("EINSTELLUNGEN & PROFIL", 26.0, theme::ACCENT));
                            button(bar, Action::Close, "Schließen (Esc)", false);
                        });
                    window
                        .spawn(Node {
                            column_gap: px(8),
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|tabs| {
                            for tab in Tab::ALL {
                                button(tabs, Action::Tab(tab), tab.label(), menu.tab == tab);
                            }
                        });
                    window
                        .spawn(Node {
                            flex_grow: 1.0,
                            min_height: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(2),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        })
                        .insert((SettingsBody, RelativeCursorPosition::default(), ScrollPosition(Vec2::new(0.0, menu.scroll))))
                        .with_children(|body| match menu.tab {
                            Tab::Profile => profile_tab(body, menu, profile, in_menu),
                            Tab::Controls => {
                                stepper(body, "Maus-Empfindlichkeit", Setting::MouseSens, format!("{:.1}×", s.mouse_sensitivity));
                                toggle(body, "Maus Y-Achse invertieren", Setting::InvertY, s.invert_y);
                                stepper(body, "Bewegungsgeschwindigkeit", Setting::MoveSpeed, format!("{:.1}×", s.move_speed));
                                controls_list(body, menu, profile);
                            }
                            Tab::Game => {
                                toggle(body, "Automatisch speichern", Setting::Autosave, s.autosave);
                                stepper(body, "Speicher-Intervall", Setting::AutosaveInterval, format!("{:.0} s", s.autosave_interval_s));
                                stepper(
                                    body,
                                    "Musik-Lautstärke",
                                    Setting::MusicVolume,
                                    if s.music_volume <= 0.0 { "Aus".to_string() } else { format!("{:.0} %", s.music_volume * 100.0) },
                                );
                                stepper(body, "Meldungen sichtbar für", Setting::ToastSeconds, format!("{:.0} s", s.toast_seconds));
                                body.spawn(label(
                                    format!("Spielstände liegen in: {}", crate::persistence::save_dir().display()),
                                    13.0,
                                    theme::TEXT_DIM,
                                ));
                                let binds = Keybinds::from_settings(&profile.settings.keybinds);
                                body.spawn(label(
                                    format!("{} speichert sofort. Grafik-Optionen: {}.", binds.label(Bind::Save), binds.label(Bind::Graphics)),
                                    13.0,
                                    theme::TEXT_DIM,
                                ));
                                toggle(body, "Beim Start nach Updates suchen", Setting::AutoUpdate, s.auto_update);
                                toggle(body, "Discord-Status anzeigen", Setting::DiscordPresence, s.discord_presence);
                                body.spawn(label("Zeigt Modus und Spielfortschritt in Discord (nur lokal über das Discord-Programm).", 13.0, theme::TEXT_DIM));
                                body.spawn(label(update_line.to_string(), 13.0, theme::TEXT_DIM));
                            }
                            Tab::Interface => {
                                stepper(body, "Oberflächen-Größe", Setting::UiScale, format!("{:.0} %", s.ui_scale * 100.0));
                                toggle(body, "FPS in der Kopfzeile", Setting::ShowFps, s.show_fps);
                                toggle(body, "Vollbild", Setting::Fullscreen, s.fullscreen);
                                toggle(body, "Fenster-Animationen", Setting::Animations, s.animations);
                            }
                        });
                });
        });
}

/// Steuerung: Mausbedienung als Hinweis, darunter alle belegbaren Tasten nach Gruppen.
fn controls_list(body: &mut ChildSpawnerCommands, menu: &SettingsMenu, profile: &Profile) {
    let binds = Keybinds::from_settings(&profile.settings.keybinds);
    body.spawn(Node { width: px(700), ..default() }).with_children(|n| {
        n.spawn(label(
            "Maus: RMT halten = Umsehen · Mausrad = Zoom · LMT ziehen = Einbauen · Monitor anklicken = VM bedienen. Esc (Menü/Abbrechen) und F12 (VM verlassen) sind fest.",
            13.0,
            theme::TEXT_DIM,
        ));
    });
    body.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        margin: UiRect::top(px(8)),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|r| {
        r.spawn(label("Tastenbelegung – Taste anklicken, dann neue Taste drücken", 16.0, theme::ACCENT));
        button(r, Action::ResetBinds, "Standard", false);
    });
    for group in ["Bewegung", "Bauen und Warten", "Fenster", "Sonstiges"] {
        body.spawn((Node { margin: UiRect::top(px(8)), flex_shrink: 0.0, ..default() }, label(group, 14.0, theme::TEXT_DIM)));
        for bind in Bind::ALL.into_iter().filter(|b| b.group() == group) {
            let waiting = menu.rebind == Some(bind);
            let text = if waiting { "Taste drücken …".to_string() } else { binds.label(bind) };
            row(body, bind.label(), |c| button(c, Action::Rebind(bind), text, waiting));
        }
    }
}

/// Wartet eine Aktion auf eine Taste, wird die nächste gedrückte Taste ihre neue Belegung.
fn capture_key(
    mut events: MessageReader<KeyboardInput>,
    mut menu: ResMut<SettingsMenu>,
    mut binds: ResMut<Keybinds>,
    mut profile: ResMut<ActiveProfile>,
) {
    binds.capturing = menu.rebind.is_some();
    let Some(bind) = menu.rebind else {
        events.clear();
        return;
    };
    let table = key_table();
    for event in events.read() {
        if !event.state.is_pressed() || event.repeat {
            continue;
        }
        if event.key_code == KeyCode::Escape {
            menu.rebind = None;
            menu.swallow_escape = true;
        } else if table.iter().any(|(code, _, _)| *code == event.key_code) {
            Keybinds::store(&mut profile.0.settings.keybinds, bind, event.key_code);
            menu.rebind = None;
        } else {
            continue;
        }
        menu.dirty = true;
        binds.unblock_after();
        break;
    }
}

/// Mausrad scrollt den Inhalt des Einstellungsfensters.
fn scroll_body(
    scroll: Res<AccumulatedMouseScroll>,
    mut menu: ResMut<SettingsMenu>,
    body: Option<Single<(&RelativeCursorPosition, &mut ScrollPosition), With<SettingsBody>>>,
) {
    let Some(body) = body else { return };
    let (cursor, mut position) = body.into_inner();
    if scroll.delta.y == 0.0 || !cursor.cursor_over() {
        return;
    }
    let pixels = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y * 40.0,
        MouseScrollUnit::Pixel => scroll.delta.y,
    };
    position.0.y = (position.0.y - pixels).max(0.0);
    menu.scroll = position.0.y;
}

fn profile_tab(body: &mut ChildSpawnerCommands, menu: &SettingsMenu, profile: &Profile, in_menu: bool) {
    body.spawn(Node {
        column_gap: px(16),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|head| {
        avatar_dot(head, avatar_color(profile.avatar), &initial(&profile.name), 64.0);
        head.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        })
        .with_children(|col| {
            text_field(col, Field::Name, &menu.name, menu.focus == Some(Field::Name), in_menu, "Name");
            col.spawn(label(format!("Spieler-ID: {}", profile.id), 11.0, theme::TEXT_DIM));
        });
    });
    if !in_menu {
        body.spawn(label("Name und Konto lassen sich nur im Hauptmenü bearbeiten.", 13.0, theme::WARN));
    }
    body.spawn(Node {
        column_gap: px(8),
        margin: UiRect::vertical(px(8)),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|swatches| {
        for i in 0..AVATAR_COUNT {
            swatches.spawn((
                theme::button_base(ButtonColors {
                    normal: avatar_color(i),
                    hovered: avatar_color(i).lighter(0.15),
                }),
                Action::Avatar(i),
                Node {
                    width: px(30),
                    height: px(30),
                    border: UiRect::all(px(3)),
                    border_radius: BorderRadius::all(px(15)),
                    ..default()
                },
                BorderColor::all(if i == profile.avatar { Color::WHITE } else { Color::NONE }),
            ));
        }
    });

    body.spawn(label("Statistik", 17.0, theme::ACCENT));
    let st = &profile.stats;
    for (name, value) in [
        ("Spielzeit", hours(st.playtime_s)),
        ("Sitzungen", st.sessions.to_string()),
        ("Erledigte Aufträge", st.jobs_completed.to_string()),
        ("Gesamtumsatz", format_money(st.total_earned)),
        ("Höchster Kontostand", format_money(st.best_balance)),
        ("Beste Benchmark-Punktzahl", st.best_benchmark.to_string()),
        ("Bester PC-Benchmark", st.best_pc_benchmark.to_string()),
        ("Dabei seit", date(profile.created_at)),
    ] {
        row(body, name, |c| {
            c.spawn(label(value, 15.0, theme::TEXT_DIM));
        });
    }

    body.spawn((
        label("Profile auf diesem Rechner", 17.0, theme::ACCENT),
        Node {
            margin: UiRect::top(px(10)),
            ..default()
        },
    ));
    let profiles = profile::list_profiles();
    for other in &profiles {
        let active = other.id == profile.id;
        row(body, "", |c| {
            avatar_dot(c, avatar_color(other.avatar), &initial(&other.name), 28.0);
            c.spawn(label(
                format!("{}{}", other.name, if active { "  (aktiv)" } else { "" }),
                16.0,
                if active { theme::MONEY } else { theme::TEXT },
            ));
            if in_menu && !active {
                button(c, Action::Switch(other.id.clone()), "Wechseln", false);
            }
            if in_menu && profiles.len() > 1 {
                let confirm = menu.confirm_delete.as_deref() == Some(other.id.as_str());
                button(
                    c,
                    Action::Delete(other.id.clone()),
                    if confirm { "Wirklich löschen?" } else { "Löschen" },
                    confirm,
                );
            }
        });
    }
    if in_menu {
        row(body, "", |c| button(c, Action::NewProfile, "+ Neues Profil", false));
    }
    if !menu.message.is_empty() {
        body.spawn(label(menu.message.clone(), 13.0, theme::WARN));
    }
}

#[allow(clippy::too_many_arguments)]
fn on_action(
    activate: On<Activate>,
    actions: Query<&Action>,
    mut menu: ResMut<SettingsMenu>,
    mut profile: ResMut<ActiveProfile>,
    mut switch: MessageWriter<SwitchProfile>,
    state: Res<State<AppState>>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    let in_menu = *state.get() == AppState::MainMenu;
    menu.dirty = true;
    match action.clone() {
        Action::Close => {
            menu.open = false;
            menu.focus = None;
            menu.rebind = None;
        }
        Action::Tab(tab) => {
            menu.tab = tab;
            menu.scroll = 0.0;
            menu.rebind = None;
            menu.focus = None;
            menu.message.clear();
        }
        Action::Step(setting, dir) => step(&mut profile.0, setting, dir),
        Action::Toggle(setting) => {
            let s = &mut profile.0.settings;
            match setting {
                Setting::InvertY => s.invert_y = !s.invert_y,
                Setting::Autosave => s.autosave = !s.autosave,
                Setting::AutoUpdate => s.auto_update = !s.auto_update,
                Setting::ShowFps => s.show_fps = !s.show_fps,
                Setting::Fullscreen => s.fullscreen = !s.fullscreen,
                Setting::Animations => s.animations = !s.animations,
                Setting::DiscordPresence => s.discord_presence = !s.discord_presence,
                _ => {}
            }
        }
        Action::Rebind(bind) => menu.rebind = if menu.rebind == Some(bind) { None } else { Some(bind) },
        Action::ResetBinds => {
            profile.0.settings.keybinds.clear();
            menu.rebind = None;
        }
        Action::Avatar(i) => profile.0.avatar = i,
        Action::Focus(field) => {
            if in_menu {
                menu.focus = Some(field);
            }
        }
        Action::Switch(id) => {
            switch.write(SwitchProfile(id));
            menu.message.clear();
            menu.confirm_delete = None;
            menu.focus = None;
            // Namen/URL-Puffer folgen dem neuen Profil beim nächsten Öffnen.
            menu.open = false;
        }
        Action::Delete(id) => {
            if menu.confirm_delete.as_deref() == Some(id.as_str()) {
                profile::delete_profile(&id);
                menu.confirm_delete = None;
            } else {
                menu.confirm_delete = Some(id);
            }
        }
        Action::NewProfile => {
            let count = profile::list_profiles().len();
            let new_profile = Profile::create(&format!("Spieler {}", count + 1));
            if profile::save_profile(&new_profile).is_ok() {
                switch.write(SwitchProfile(new_profile.id));
                menu.open = false;
            }
        }
    }
}

fn step(profile: &mut Profile, setting: Setting, dir: i8) {
    let d = f32::from(dir);
    let s = &mut profile.settings;
    match setting {
        Setting::MouseSens => s.mouse_sensitivity = (s.mouse_sensitivity + 0.1 * d).clamp(0.2, 3.0),
        Setting::MoveSpeed => s.move_speed = (s.move_speed + 0.1 * d).clamp(0.5, 2.5),
        Setting::AutosaveInterval => s.autosave_interval_s = (s.autosave_interval_s + 10.0 * d).clamp(10.0, 300.0),
        Setting::UiScale => s.ui_scale = (s.ui_scale + 0.1 * d).clamp(0.7, 1.6),
        Setting::MusicVolume => s.music_volume = ((s.music_volume + 0.1 * d) * 10.0).round().clamp(0.0, 10.0) / 10.0,
        Setting::ToastSeconds => s.toast_seconds = (s.toast_seconds + d).clamp(2.0, 10.0),
        _ => {}
    }
    // Rundung gegen Fließkomma-Drift.
    s.mouse_sensitivity = (s.mouse_sensitivity * 10.0).round() / 10.0;
    s.move_speed = (s.move_speed * 10.0).round() / 10.0;
    s.ui_scale = (s.ui_scale * 10.0).round() / 10.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_formatted() {
        assert_eq!(date(0), "01.01.1970");
        assert_eq!(date(1_767_225_600), "01.01.2026");
    }

    #[test]
    fn steps_stay_in_range() {
        let mut p = Profile::create("T");
        for _ in 0..100 {
            step(&mut p, Setting::UiScale, 1);
            step(&mut p, Setting::MouseSens, -1);
        }
        assert_eq!(p.settings.ui_scale, 1.6);
        assert_eq!(p.settings.mouse_sensitivity, 0.2);
    }
}
