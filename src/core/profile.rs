//! Spielerprofile: Name, Avatar, Statistik und persönliche Einstellungen.
//!
//! Jedes Profil hat eine **eindeutige, stabile ID** (128 Bit, hexadezimal) und einen eigenen
//! Ordner `%APPDATA%\DatacenterTycoon\profiles\<id>\` mit `profile.json` und den Spielständen
//! (`saves\`). Die ID ist auch der künftige Schlüssel für Server-Konten: siehe
//! [`super::backend`]. Das Dateiformat ist versioniert und fehlertolerant (`serde(default)`).

use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const PROFILE_VERSION: u32 = 1;
/// Anzahl der wählbaren Avatar-Farben.
pub const AVATAR_COUNT: u8 = 8;

/// Spielstatistik (wird lokal geführt und später mit dem Server abgeglichen).
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Stats {
    pub playtime_s: f64,
    pub sessions: u32,
    pub jobs_completed: u32,
    pub total_earned: f64,
    pub best_balance: f64,
    /// Beste Benchmark-Punktzahl (siehe `core::benchmark`).
    pub best_benchmark: u32,
    /// Beste Punktzahl des PC-Benchmarks (Grafik + CPU).
    pub best_pc_benchmark: u32,
}

/// Persönliche Einstellungen (Steuerung, Spiel, Oberfläche).
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Settings {
    /// Faktor auf die Maus-Empfindlichkeit (1.0 = Standard).
    pub mouse_sensitivity: f32,
    pub invert_y: bool,
    /// Faktor auf die Lauf-Geschwindigkeit.
    pub move_speed: f32,
    pub autosave: bool,
    pub autosave_interval_s: f32,
    /// Skalierung der Oberfläche.
    pub ui_scale: f32,
    pub show_fps: bool,
    pub show_hints: bool,
    /// Wie lange Meldungen sichtbar bleiben.
    pub toast_seconds: f32,
    /// Das Tutorial wurde abgeschlossen oder übersprungen.
    pub tutorial_done: bool,
    /// Beim Start nach neuen Spielversionen suchen.
    pub auto_update: bool,
    /// Eigene Tastenbelegung (Aktion → Taste); fehlende Einträge = Standard.
    pub keybinds: std::collections::BTreeMap<String, String>,
    /// Vollbild (rahmenlos) statt Fenster.
    pub fullscreen: bool,
    /// Fenster gleiten beim Öffnen/Schließen.
    pub animations: bool,
    /// Discord-Status (Rich Presence) anzeigen.
    pub discord_presence: bool,
    /// Kleinanzeigen: Kategorien (Anzeigename), für die es eine Mitteilung bei neuen Angeboten gibt.
    pub market_watch: Vec<String>,
    /// Gewählter Spielstand-Platz (0..5) je Modus.
    pub slot_tycoon: u8,
    pub slot_free: u8,
    /// Den zuletzt gespielten Spielstand auf dem Server zum Anschauen bereitstellen.
    pub share_save: bool,
    /// Lautstärke der Hintergrundmusik (0 = aus, 1 = voll).
    pub music_volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 1.0,
            invert_y: false,
            move_speed: 1.0,
            autosave: true,
            autosave_interval_s: 30.0,
            ui_scale: 1.0,
            show_fps: true,
            show_hints: true,
            toast_seconds: 4.0,
            tutorial_done: false,
            auto_update: true,
            keybinds: std::collections::BTreeMap::new(),
            fullscreen: false,
            animations: true,
            discord_presence: true,
            market_watch: Vec::new(),
            slot_tycoon: 0,
            slot_free: 0,
            share_save: true,
            music_volume: 0.4,
        }
    }
}

/// Anbindung an einen (späteren) Server.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct ServerLink {
    /// Früher einstellbare Adresse – wird ignoriert, der Server ist fest eingestellt
    /// (`backend::SERVER_URL`). Bleibt nur für alte Profildateien erhalten.
    pub url: String,
    /// Vom Server vergebene Konto-ID (nach der Registrierung).
    pub account_id: Option<String>,
    /// Zugangs-Token des Servers (wird nie angezeigt).
    pub token: Option<String>,
    /// Das Konto ist über Google angemeldet bzw. verknüpft.
    pub google: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Profile {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub avatar: u8,
    pub created_at: u64,
    pub stats: Stats,
    pub settings: Settings,
    pub server: ServerLink,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            version: PROFILE_VERSION,
            id: String::new(),
            name: "Spieler".to_string(),
            avatar: 0,
            created_at: 0,
            stats: Stats::default(),
            settings: Settings::default(),
            server: ServerLink::default(),
        }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Zufällige 128-Bit-ID als 32 Hex-Zeichen (Zufall aus dem Betriebssystem-Seed von `RandomState`).
pub fn new_id() -> String {
    let word = || {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(now_unix());
        hasher.finish()
    };
    format!("{:016x}{:016x}", word(), word())
}

/// Entfernt Steuerzeichen, kürzt und füllt leere Namen auf.
pub fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).take(24).collect();
    let name = name.trim().to_string();
    if name.is_empty() { "Spieler".to_string() } else { name }
}

impl Profile {
    pub fn create(name: &str) -> Self {
        Self {
            id: new_id(),
            name: clean_name(name),
            created_at: now_unix(),
            ..default_profile()
        }
    }

    /// Das, was der Server von diesem Profil erfährt (nie Token oder Einstellungen).
    pub fn update_request(&self) -> datacenter_proto::UpdateRequest {
        datacenter_proto::UpdateRequest {
            name: Some(self.name.clone()),
            avatar: Some(self.avatar),
            playtime_s: Some(self.stats.playtime_s),
            total_earned: Some(self.stats.total_earned),
            jobs_completed: Some(self.stats.jobs_completed),
            best_balance: Some(self.stats.best_balance),
        }
    }
}

fn default_profile() -> Profile {
    Profile::default()
}

// ---------------------------------------------------------------------------------------------
// Ablage auf der Festplatte
// ---------------------------------------------------------------------------------------------

/// Wurzel der Spieldaten.
pub fn data_root() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("DatacenterTycoon")
}

fn profiles_dir() -> PathBuf {
    data_root().join("profiles")
}

pub fn profile_dir(id: &str) -> PathBuf {
    profiles_dir().join(id)
}

/// Spielstand-Ordner eines Profils.
pub fn saves_dir(id: &str) -> PathBuf {
    profile_dir(id).join("saves")
}

/// Nur Hex-Zeichen: schützt vor Pfadtricks, falls eine ID von außen kommt.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn save_profile(profile: &Profile) -> std::io::Result<()> {
    if !valid_id(&profile.id) {
        return Err(std::io::Error::other("ungültige Profil-ID"));
    }
    let dir = profile_dir(&profile.id);
    std::fs::create_dir_all(&dir)?;
    let target = dir.join("profile.json");
    let tmp = dir.join("profile.json.tmp");
    let json = serde_json::to_string_pretty(profile).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &target)
}

pub fn load_profile(id: &str) -> Option<Profile> {
    if !valid_id(id) {
        return None;
    }
    let text = std::fs::read_to_string(profile_dir(id).join("profile.json")).ok()?;
    let mut profile: Profile = serde_json::from_str(&text).ok()?;
    profile.id = id.to_string(); // Ordnername ist maßgeblich.
    profile.settings.ui_scale = profile.settings.ui_scale.clamp(0.7, 1.6);
    profile.settings.autosave_interval_s = profile.settings.autosave_interval_s.clamp(10.0, 600.0);
    Some(profile)
}

/// Alle lokalen Profile, zuletzt erstellte zuletzt.
pub fn list_profiles() -> Vec<Profile> {
    let mut profiles: Vec<Profile> = std::fs::read_dir(profiles_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| load_profile(&entry.file_name().to_string_lossy()))
        .collect();
    profiles.sort_by_key(|p| p.created_at);
    profiles
}

pub fn delete_profile(id: &str) {
    if valid_id(id) {
        let _ = std::fs::remove_dir_all(profile_dir(id));
    }
}

fn active_file() -> PathBuf {
    data_root().join("active_profile")
}

pub fn set_active(id: &str) {
    let _ = std::fs::create_dir_all(data_root());
    let _ = std::fs::write(active_file(), id);
}

/// Lädt das zuletzt aktive Profil; legt beim ersten Start eines an (und übernimmt
/// Spielstände der Version ohne Profile, `saves\` direkt unter dem Datenordner).
pub fn load_or_create_active() -> Profile {
    let remembered = std::fs::read_to_string(active_file()).unwrap_or_default();
    if let Some(profile) = load_profile(remembered.trim()) {
        return profile;
    }
    if let Some(first) = list_profiles().into_iter().next() {
        set_active(&first.id);
        return first;
    }
    let profile = Profile::create("Spieler");
    let legacy = data_root().join("saves");
    if legacy.is_dir() {
        let _ = std::fs::create_dir_all(profile_dir(&profile.id));
        let _ = std::fs::rename(&legacy, saves_dir(&profile.id));
    }
    let _ = save_profile(&profile);
    set_active(&profile.id);
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_hex() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 32);
        assert!(valid_id(&a));
        assert!(!valid_id("../x"));
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  \n "), "Spieler");
        assert_eq!(clean_name("Anna\u{0}"), "Anna");
        assert_eq!(clean_name(&"x".repeat(100)).len(), 24);
    }

    #[test]
    fn profile_json_roundtrip_and_defaults() {
        let mut p = Profile::create("Test");
        p.settings.mouse_sensitivity = 1.7;
        p.stats.total_earned = 99.5;
        let json = serde_json::to_string(&p).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, p.id);
        assert_eq!(back.settings.mouse_sensitivity, 1.7);
        // Altes/minimales Format: fehlende Felder → Standardwerte.
        let minimal: Profile = serde_json::from_str(r#"{"name":"Alt"}"#).unwrap();
        assert_eq!(minimal.name, "Alt");
        assert!(minimal.settings.autosave);
        assert!(minimal.server.url.is_empty());
    }

    #[test]
    fn update_request_has_no_private_data() {
        let mut p = Profile::create("Anna");
        p.server.token = Some("geheim".into());
        let json = serde_json::to_string(&p.update_request()).unwrap();
        assert!(!json.contains("geheim"));
        assert!(json.contains("Anna"));
    }
}
