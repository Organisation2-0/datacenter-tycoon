//! Belegbare Tasten: Jede Spielaktion hat eine Standardtaste, die in den Einstellungen
//! (Steuerung) geändert werden kann. Die Belegung liegt im Profil (`Settings::keybinds`).
//! Feste Tasten bleiben Esc (Menü/Abbrechen), F12 (VM freigeben) und Entf als zweite Taste zum
//! Ausbauen sowie die Pfeiltasten als zweite Bewegungstasten.

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::persistence::ActiveProfile;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bind {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
    Sprint,
    Focus,
    GrabWhole,
    Cable,
    Extract,
    Clean,
    CleanTool,
    Tray,
    LoadTest,
    Catalog,
    Jobs,
    Market,
    Hosting,
    Upgrades,
    Benchmark,
    Tutorial,
    Settings,
    Graphics,
    Fullscreen,
    Iso,
    Vm,
    VmClick,
    Failures,
    Fill,
    Save,
    Aa,
    Bloom,
}

impl Bind {
    pub const ALL: [Bind; 33] = [
        Bind::Forward,
        Bind::Back,
        Bind::Left,
        Bind::Right,
        Bind::Up,
        Bind::Down,
        Bind::Sprint,
        Bind::Focus,
        Bind::GrabWhole,
        Bind::Cable,
        Bind::Extract,
        Bind::Clean,
        Bind::CleanTool,
        Bind::Tray,
        Bind::LoadTest,
        Bind::Catalog,
        Bind::Jobs,
        Bind::Market,
        Bind::Hosting,
        Bind::Upgrades,
        Bind::Benchmark,
        Bind::Tutorial,
        Bind::Settings,
        Bind::Graphics,
        Bind::Fullscreen,
        Bind::Iso,
        Bind::Vm,
        Bind::VmClick,
        Bind::Failures,
        Bind::Fill,
        Bind::Save,
        Bind::Aa,
        Bind::Bloom,
    ];

    /// Stabiler Name für die Profildatei.
    pub fn id(self) -> &'static str {
        match self {
            Bind::Forward => "forward",
            Bind::Back => "back",
            Bind::Left => "left",
            Bind::Right => "right",
            Bind::Up => "up",
            Bind::Down => "down",
            Bind::Sprint => "sprint",
            Bind::Focus => "focus",
            Bind::GrabWhole => "grab_whole",
            Bind::Cable => "cable",
            Bind::Extract => "extract",
            Bind::Clean => "clean",
            Bind::CleanTool => "clean_tool",
            Bind::Tray => "tray",
            Bind::LoadTest => "load_test",
            Bind::Catalog => "catalog",
            Bind::Jobs => "jobs",
            Bind::Market => "market",
            Bind::Hosting => "hosting",
            Bind::Upgrades => "upgrades",
            Bind::Benchmark => "benchmark",
            Bind::Tutorial => "tutorial",
            Bind::Settings => "settings",
            Bind::Graphics => "graphics",
            Bind::Fullscreen => "fullscreen",
            Bind::Iso => "iso",
            Bind::Vm => "vm",
            Bind::VmClick => "vm_click",
            Bind::Failures => "failures",
            Bind::Fill => "fill",
            Bind::Save => "save",
            Bind::Aa => "aa",
            Bind::Bloom => "bloom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Bind::Forward => "Vorwärts",
            Bind::Back => "Rückwärts",
            Bind::Left => "Links",
            Bind::Right => "Rechts",
            Bind::Up => "Aufwärts",
            Bind::Down => "Abwärts",
            Bind::Sprint => "Schneller bewegen",
            Bind::Focus => "Auf Teil fokussieren",
            Bind::GrabWhole => "Ganzes Gehäuse tragen (mit LMT)",
            Bind::Cable => "Kabel ziehen",
            Bind::Extract => "Ausbauen",
            Bind::Clean => "Schnellreinigung",
            Bind::CleanTool => "Reinigungswerkzeug",
            Bind::Tray => "Server-Auszug",
            Bind::LoadTest => "Lasttest",
            Bind::Catalog => "Katalog / Inventar",
            Bind::Jobs => "Aufträge",
            Bind::Market => "Kleinanzeigen",
            Bind::Hosting => "Vermietung",
            Bind::Upgrades => "Upgrades (Tycoon)",
            Bind::Benchmark => "Benchmark (Server)",
            Bind::Tutorial => "Tutorial neu starten",
            Bind::Settings => "Einstellungen",
            Bind::Graphics => "Grafik-Menü",
            Bind::Fullscreen => "Vollbild an/aus",
            Bind::Iso => "ISO einlegen",
            Bind::Vm => "VM an/aus",
            Bind::VmClick => "Monitor bedienen (Taste)",
            Bind::Failures => "Ausfälle an/aus",
            Bind::Fill => "Halle füllen (Sandbox)",
            Bind::Save => "Sofort speichern",
            Bind::Aa => "Kantenglättung wechseln",
            Bind::Bloom => "Bloom an/aus",
        }
    }

    /// Überschrift der Gruppe in den Einstellungen.
    pub fn group(self) -> &'static str {
        match self {
            Bind::Forward | Bind::Back | Bind::Left | Bind::Right | Bind::Up | Bind::Down | Bind::Sprint | Bind::Focus => {
                "Bewegung"
            }
            Bind::GrabWhole | Bind::Cable | Bind::Extract | Bind::Clean | Bind::CleanTool | Bind::Tray | Bind::LoadTest => {
                "Bauen und Warten"
            }
            Bind::Catalog
            | Bind::Jobs
            | Bind::Market
            | Bind::Hosting
            | Bind::Upgrades
            | Bind::Benchmark
            | Bind::Tutorial
            | Bind::Settings
            | Bind::Graphics
            | Bind::Fullscreen => {
                "Fenster"
            }
            _ => "Sonstiges",
        }
    }

    pub fn default_key(self) -> KeyCode {
        match self {
            Bind::Forward => KeyCode::KeyW,
            Bind::Back => KeyCode::KeyS,
            Bind::Left => KeyCode::KeyA,
            Bind::Right => KeyCode::KeyD,
            Bind::Up => KeyCode::Space,
            Bind::Down => KeyCode::ControlLeft,
            Bind::Sprint | Bind::GrabWhole => KeyCode::ShiftLeft,
            Bind::Focus => KeyCode::KeyF,
            Bind::Cable => KeyCode::KeyK,
            Bind::Extract => KeyCode::KeyX,
            Bind::Clean => KeyCode::KeyR,
            Bind::CleanTool => KeyCode::KeyT,
            Bind::Tray => KeyCode::KeyE,
            Bind::LoadTest => KeyCode::KeyL,
            Bind::Catalog => KeyCode::Tab,
            Bind::Jobs => KeyCode::KeyJ,
            Bind::Market => KeyCode::KeyM,
            Bind::Hosting => KeyCode::KeyH,
            Bind::Upgrades => KeyCode::KeyU,
            Bind::Benchmark => KeyCode::KeyN,
            Bind::Tutorial => KeyCode::F1,
            Bind::Settings => KeyCode::F9,
            Bind::Graphics => KeyCode::F10,
            Bind::Fullscreen => KeyCode::F11,
            Bind::Iso => KeyCode::KeyI,
            Bind::Vm => KeyCode::KeyB,
            Bind::VmClick => KeyCode::KeyV,
            Bind::Failures => KeyCode::F4,
            Bind::Fill => KeyCode::F5,
            Bind::Save => KeyCode::F6,
            Bind::Aa => KeyCode::F2,
            Bind::Bloom => KeyCode::F3,
        }
    }
}

/// Tasten, die man belegen kann (Name für die Datei, deutsche Anzeige).
pub fn key_table() -> Vec<(KeyCode, String, String)> {
    let mut table = Vec::new();
    for (i, c) in ('A'..='Z').enumerate() {
        let code = [
            KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF,
            KeyCode::KeyG, KeyCode::KeyH, KeyCode::KeyI, KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL,
            KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR,
            KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU, KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX,
            KeyCode::KeyY, KeyCode::KeyZ,
        ][i];
        table.push((code, format!("Key{c}"), c.to_string()));
    }
    for (i, code) in [
        KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4,
        KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9,
    ]
    .into_iter()
    .enumerate()
    {
        table.push((code, format!("Digit{i}"), i.to_string()));
    }
    for (i, code) in [
        KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4, KeyCode::F5, KeyCode::F6, KeyCode::F7,
        KeyCode::F8, KeyCode::F9, KeyCode::F10, KeyCode::F11,
    ]
    .into_iter()
    .enumerate()
    {
        table.push((code, format!("F{}", i + 1), format!("F{}", i + 1)));
    }
    for (code, id, label) in [
        (KeyCode::Tab, "Tab", "Tab"),
        (KeyCode::Space, "Space", "Leertaste"),
        (KeyCode::ControlLeft, "ControlLeft", "Strg links"),
        (KeyCode::ControlRight, "ControlRight", "Strg rechts"),
        (KeyCode::ShiftLeft, "ShiftLeft", "Umschalt links"),
        (KeyCode::ShiftRight, "ShiftRight", "Umschalt rechts"),
        (KeyCode::AltLeft, "AltLeft", "Alt links"),
        (KeyCode::ArrowUp, "ArrowUp", "Pfeil hoch"),
        (KeyCode::ArrowDown, "ArrowDown", "Pfeil runter"),
        (KeyCode::ArrowLeft, "ArrowLeft", "Pfeil links"),
        (KeyCode::ArrowRight, "ArrowRight", "Pfeil rechts"),
        (KeyCode::Delete, "Delete", "Entf"),
        (KeyCode::Insert, "Insert", "Einfg"),
        (KeyCode::Home, "Home", "Pos1"),
        (KeyCode::End, "End", "Ende"),
        (KeyCode::PageUp, "PageUp", "Bild hoch"),
        (KeyCode::PageDown, "PageDown", "Bild runter"),
        (KeyCode::Enter, "Enter", "Eingabe"),
        (KeyCode::Backspace, "Backspace", "Rücktaste"),
        (KeyCode::CapsLock, "CapsLock", "Feststelltaste"),
        (KeyCode::Comma, "Comma", ","),
        (KeyCode::Period, "Period", "."),
        (KeyCode::Minus, "Minus", "-"),
    ] {
        table.push((code, id.to_string(), label.to_string()));
    }
    table
}

pub fn key_label(code: KeyCode) -> String {
    key_table().into_iter().find(|(c, _, _)| *c == code).map_or_else(|| format!("{code:?}"), |(_, _, l)| l)
}

#[derive(Resource)]
pub struct Keybinds {
    keys: BTreeMap<&'static str, KeyCode>,
    /// Die Einstellungen warten auf eine neue Taste: Aktionen ruhen.
    pub capturing: bool,
    /// Ein Textfeld hat den Fokus (Suche): Tasten gehören dem Text, nicht dem Spiel.
    pub typing: bool,
    /// Nach dem Belegen noch kurz sperren, damit die gedrückte Taste nichts auslöst.
    blocked_frames: u8,
}

impl Default for Keybinds {
    fn default() -> Self {
        Self::from_settings(&BTreeMap::new())
    }
}

impl Keybinds {
    pub fn from_settings(stored: &BTreeMap<String, String>) -> Self {
        let table = key_table();
        let keys = Bind::ALL
            .iter()
            .map(|bind| {
                let key = stored
                    .get(bind.id())
                    .and_then(|name| table.iter().find(|(_, id, _)| id == name))
                    .map_or_else(|| bind.default_key(), |(code, _, _)| *code);
                (bind.id(), key)
            })
            .collect();
        Self { keys, capturing: false, typing: false, blocked_frames: 0 }
    }

    pub fn key(&self, bind: Bind) -> KeyCode {
        self.keys.get(bind.id()).copied().unwrap_or_else(|| bind.default_key())
    }

    pub fn label(&self, bind: Bind) -> String {
        key_label(self.key(bind))
    }

    fn active(&self) -> bool {
        !self.capturing && !self.typing && self.blocked_frames == 0
    }

    pub fn just_pressed(&self, keys: &ButtonInput<KeyCode>, bind: Bind) -> bool {
        self.active() && keys.just_pressed(self.key(bind))
    }

    pub fn pressed(&self, keys: &ButtonInput<KeyCode>, bind: Bind) -> bool {
        self.active() && keys.pressed(self.key(bind))
    }

    /// Belegt eine Aktion neu (nur für die Einstellungen) und speichert sie im Profil-Format.
    pub fn store(settings: &mut BTreeMap<String, String>, bind: Bind, key: KeyCode) {
        if key == bind.default_key() {
            settings.remove(bind.id());
        } else if let Some((_, id, _)) = key_table().into_iter().find(|(c, _, _)| *c == key) {
            settings.insert(bind.id().to_string(), id);
        }
    }

    pub fn unblock_after(&mut self) {
        self.blocked_frames = 2;
    }
}

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Keybinds>()
            .add_systems(First, tick_block)
            .add_systems(Update, sync_from_profile);
    }
}

fn tick_block(mut binds: ResMut<Keybinds>) {
    if binds.blocked_frames > 0 {
        binds.blocked_frames -= 1;
    }
}

fn sync_from_profile(profile: Res<ActiveProfile>, mut binds: ResMut<Keybinds>) {
    if profile.is_changed() {
        let (capturing, typing, blocked) = (binds.capturing, binds.typing, binds.blocked_frames);
        *binds = Keybinds::from_settings(&profile.0.settings.keybinds);
        binds.capturing = capturing;
        binds.typing = typing;
        binds.blocked_frames = blocked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_unique_ids_and_survive_a_roundtrip() {
        let mut ids: Vec<_> = Bind::ALL.iter().map(|b| b.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Bind::ALL.len());
        let table = key_table();
        for bind in Bind::ALL {
            assert!(table.iter().any(|(c, _, _)| *c == bind.default_key()), "{bind:?} Standardtaste belegbar");
        }

        let mut stored = BTreeMap::new();
        Keybinds::store(&mut stored, Bind::Cable, KeyCode::KeyG);
        Keybinds::store(&mut stored, Bind::Jobs, KeyCode::KeyJ);
        assert_eq!(stored.len(), 1, "Standardtaste wird nicht gespeichert");
        let binds = Keybinds::from_settings(&stored);
        assert_eq!(binds.key(Bind::Cable), KeyCode::KeyG);
        assert_eq!(binds.key(Bind::Jobs), KeyCode::KeyJ);

        stored.insert("forward".into(), "GibtEsNicht".into());
        assert_eq!(Keybinds::from_settings(&stored).key(Bind::Forward), KeyCode::KeyW);
    }

    #[test]
    fn capturing_and_block_frames_suppress_actions() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyK);
        let mut binds = Keybinds::default();
        assert!(binds.just_pressed(&keys, Bind::Cable));
        binds.capturing = true;
        assert!(!binds.just_pressed(&keys, Bind::Cable));
        binds.capturing = false;
        binds.unblock_after();
        assert!(!binds.pressed(&keys, Bind::Cable));
    }
}
