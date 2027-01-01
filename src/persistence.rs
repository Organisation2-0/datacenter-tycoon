//! Spielstände auf der Festplatte: Laden beim Start, Autosave, Speichern beim Verlassen.
//!
//! Ablageort (Windows): `%APPDATA%\DatacenterTycoon\saves\` – bewusst außerhalb des Spielordners,
//! damit ein Update oder Neuinstallieren die Spielstände nicht berührt. Pro Modus gibt es bis zu
//! [`SLOT_COUNT`] Spielstände (`tycoon.json`, `tycoon-2.json` …, `freebuild.json`, `freebuild-2.json` …)
//! plus `.bak` (vorheriger Stand). Das Dateiformat steht in [`crate::core::savefile`]
//! (versioniert, mit Migration).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;

use crate::core::profile::{self, Profile};
use crate::core::savefile;
use crate::core::session::{FreeBuildSave, SessionData, TycoonSave};
use crate::ui::hud::Toasts;
use crate::{AppState, InGame};

/// Wie oft im Spiel automatisch gespeichert wird (Sekunden).
const AUTOSAVE_INTERVAL_S: f32 = 30.0;

pub struct PersistencePlugin;

impl Plugin for PersistencePlugin {
    fn build(&self, app: &mut App) {
        let active = profile::load_or_create_active();
        *ACTIVE_ID.lock().unwrap() = active.id.clone();
        apply_slot_statics(&active);
        app.insert_resource(Autosave(Timer::from_seconds(
            AUTOSAVE_INTERVAL_S,
            TimerMode::Repeating,
        )))
        .insert_resource(ActiveProfile(active))
        .add_message::<SwitchProfile>()
        .add_message::<SelectSlot>()
        .init_resource::<ProfileSaveTimer>()
        .add_systems(Startup, (count_session, load_saves).chain())
        .add_systems(Update, (apply_profile_switch, apply_slot_select, save_profile_when_changed).chain())
        .add_systems(Update, (autosave, manual_save, track_stats).run_if(in_state(InGame)))
        .add_systems(
            OnExit(AppState::TycoonMode),
            save_tycoon.after(crate::building::world::store_camera_tycoon),
        )
        .add_systems(
            OnExit(AppState::FreeBuildMode),
            save_free_build.after(crate::building::world::store_camera_free_build),
        )
        .add_systems(Last, save_on_exit);
    }
}

#[derive(Resource)]
struct Autosave(Timer);

/// Das aktive Spielerprofil (Name, Avatar, Statistik, Einstellungen, Server-Anbindung).
#[derive(Resource, Debug, Clone)]
pub struct ActiveProfile(pub Profile);

/// Anfrage der Oberfläche: zu einem anderen lokalen Profil wechseln (nur im Hauptmenü).
#[derive(Message, Debug, Clone)]
pub struct SwitchProfile(pub String);

/// Anfrage der Oberfläche: anderen Spielstand-Platz eines Modus wählen (nur im Hauptmenü).
#[derive(Message, Debug, Clone, Copy)]
pub struct SelectSlot {
    pub slot: Slot,
    pub index: u8,
}

#[derive(Resource, Default)]
struct ProfileSaveTimer(f32);

/// Wie viele Spielstände pro Modus angelegt werden können.
pub const SLOT_COUNT: u8 = 5;

static SLOT_TYCOON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static SLOT_FREE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn apply_slot_statics(profile: &Profile) {
    use std::sync::atomic::Ordering::Relaxed;
    SLOT_TYCOON.store(profile.settings.slot_tycoon.min(SLOT_COUNT - 1), Relaxed);
    SLOT_FREE.store(profile.settings.slot_free.min(SLOT_COUNT - 1), Relaxed);
}

/// Zuschauermodus: Ein fremder Spielstand wird nur angezeigt – nichts wird gespeichert, gezählt
/// oder hochgeladen (siehe `spectate`).
pub static SPECTATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn spectating() -> bool {
    SPECTATING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Trailer-Aufnahme (`DCT_TRAILER`): Die Szenen sind gebaut, nicht gespielt – nichts davon darf
/// in die echten Spielstände oder ins Profil gelangen.
pub static TRAILER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sind alle Schreibzugriffe auf Spielstände, Statistik und Server-Schnappschuss gesperrt?
pub fn saves_locked() -> bool {
    spectating() || TRAILER.load(std::sync::atomic::Ordering::Relaxed)
}

/// ID des aktiven Profils für die freien Pfad-Funktionen unten.
static ACTIVE_ID: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Tycoon,
    FreeBuild,
}

impl Slot {
    /// Aktuell gewählter Platz (0-basiert).
    pub fn selected(self) -> u8 {
        use std::sync::atomic::Ordering::Relaxed;
        match self {
            Slot::Tycoon => SLOT_TYCOON.load(Relaxed),
            Slot::FreeBuild => SLOT_FREE.load(Relaxed),
        }
    }

    fn file_name_at(self, index: u8) -> String {
        let base = match self {
            Slot::Tycoon => "tycoon",
            Slot::FreeBuild => "freebuild",
        };
        if index == 0 { format!("{base}.json") } else { format!("{base}-{}.json", index + 1) }
    }

    fn file_name(self) -> String {
        self.file_name_at(self.selected())
    }
}

/// Kurzinfo zu einem belegten Spielstand-Platz (für das Hauptmenü).
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub saved_at: u64,
    pub clock_hours: f64,
    pub balance: f64,
    pub unlimited: bool,
}

/// Liest nur die Kopfdaten eines Platzes; `None` = leer (oder unlesbar).
pub fn slot_info(slot: Slot, index: u8) -> Option<SlotInfo> {
    let text = std::fs::read_to_string(save_dir().join(slot.file_name_at(index))).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let data = value.get("data")?;
    Some(SlotInfo {
        saved_at: value.get("saved_at").and_then(|v| v.as_u64()).unwrap_or(0),
        clock_hours: data.get("clock_hours").and_then(|v| v.as_f64()).unwrap_or(0.0),
        balance: data.get("balance").and_then(|v| v.as_f64()).unwrap_or(0.0),
        unlimited: data.get("unlimited").and_then(|v| v.as_bool()).unwrap_or(false),
    })
}

/// Ordner der Spielstände (wird bei Bedarf angelegt).
pub fn save_dir() -> PathBuf {
    profile::saves_dir(&ACTIVE_ID.lock().unwrap())
}

fn path(slot: Slot) -> PathBuf {
    if slot == Slot::Tycoon && coop_active() {
        return save_dir().join(COOP_FILE);
    }
    save_dir().join(slot.file_name())
}

const COOP_FILE: &str = "coop.json";

/// Koop-Sitzung aktiv: Der Tycoon-Speicherplatz wird auf `coop.json` umgeleitet, damit der
/// normale Spielstand unberührt bleibt, die Koop-Halle aber trotzdem gespeichert wird.
pub static COOP_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn coop_active() -> bool {
    COOP_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Wahr, solange irgendeine Mehrspieler-Sitzung den Tycoon-Spielstand ersetzt.
pub fn in_multiplayer_session() -> bool {
    race_active() || coop_active()
}

/// Koop-Halle des aktiven Profils laden und die Umleitung einschalten.
pub fn begin_coop() -> Option<SessionData> {
    COOP_ACTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
    load_slot(Slot::Tycoon)
}

/// Koop beenden: aktuelle Halle sichern, Umleitung abschalten.
pub fn end_coop(data: Option<&SessionData>) {
    if let Some(data) = data
        && let Err(e) = write_save(Slot::Tycoon, data)
    {
        error!("Koop-Spielstand konnte nicht gespeichert werden: {e}");
    }
    COOP_ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Kassenstand der gespeicherten Koop-Halle (ohne etwas zu verändern); neue Halle: Startkapital.
pub fn peek_coop_balance() -> f64 {
    let saved = read_save(&save_dir().join(COOP_FILE)).ok().flatten().map(|l| l.data);
    saved.unwrap_or_else(SessionData::new_tycoon).wallet.balance()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Schreibt atomar (erst Temp-Datei, dann umbenennen) und behält den vorherigen Stand als `.bak`.
/// Solange ein Mehrspieler-Rennen läuft, gehört der Tycoon-Speicherplatz dem Rennen: Nichts davon
/// darf den echten Spielstand überschreiben oder ins Profil zählen.
pub static RACE_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn race_active() -> bool {
    RACE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

fn write_save(slot: Slot, data: &SessionData) -> std::io::Result<()> {
    if saves_locked() || (slot == Slot::Tycoon && race_active()) {
        return Ok(());
    }
    let target = path(slot);
    std::fs::create_dir_all(save_dir())?;
    let json = savefile::to_json(data, now_unix());
    let tmp = target.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    if target.exists() {
        let _ = std::fs::copy(&target, target.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, &target)
}

/// Löscht den Spielstand eines Modus (für "Neu beginnen").
pub fn delete_save(slot: Slot) {
    if saves_locked() {
        return;
    }
    let target = path(slot);
    let _ = std::fs::copy(&target, target.with_extension("json.bak"));
    let _ = std::fs::remove_file(&target);
}

fn read_save(file: &std::path::Path) -> Result<Option<savefile::Loaded>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("nicht lesbar: {e}")),
    };
    savefile::from_json(&text).map(|(loaded, _)| Some(loaded))
}

/// Lädt einen Slot; bei defekter Datei wird der letzte Backup-Stand versucht.
fn load_slot(slot: Slot) -> Option<SessionData> {
    let file = path(slot);
    match read_save(&file) {
        Ok(Some(loaded)) => {
            for warning in &loaded.warnings {
                warn!("Spielstand {}: {warning}", slot.file_name());
            }
            Some(loaded.data)
        }
        Ok(None) => None,
        Err(error) => {
            error!("Spielstand {} konnte nicht geladen werden: {error}", slot.file_name());
            // Defekte Datei beiseitelegen (nie überschreiben), dann Backup versuchen.
            let broken = file.with_extension(format!("json.defekt-{}", now_unix()));
            let _ = std::fs::rename(&file, broken);
            match read_save(&file.with_extension("json.bak")) {
                Ok(Some(loaded)) => {
                    warn!("Backup von {} geladen.", slot.file_name());
                    Some(loaded.data)
                }
                _ => None,
            }
        }
    }
}

fn load_saves(mut tycoon: ResMut<TycoonSave>, mut free: ResMut<FreeBuildSave>) {
    tycoon.0 = load_slot(Slot::Tycoon);
    free.0 = load_slot(Slot::FreeBuild);
    info!(
        "Spielstände aus {}: Tycoon {}, Free-Build {}",
        save_dir().display(),
        if tycoon.0.is_some() { "ja" } else { "nein" },
        if free.0.is_some() { "ja" } else { "nein" },
    );
}

fn save_all(tycoon: &TycoonSave, free: &FreeBuildSave) -> bool {
    let mut ok = true;
    for (slot, data) in [(Slot::Tycoon, &tycoon.0), (Slot::FreeBuild, &free.0)] {
        if let Some(data) = data
            && let Err(e) = write_save(slot, data)
        {
            error!("Speichern fehlgeschlagen ({}): {e}", slot.file_name());
            ok = false;
        }
    }
    ok
}

fn autosave(
    time: Res<Time>,
    mut timer: ResMut<Autosave>,
    tycoon: Res<TycoonSave>,
    free: Res<FreeBuildSave>,
    mut profile: ResMut<ActiveProfile>,
) {
    let settings = &profile.0.settings;
    if timer.0.duration().as_secs_f32() != settings.autosave_interval_s {
        let interval = settings.autosave_interval_s;
        timer.0.set_duration(std::time::Duration::from_secs_f32(interval));
    }
    if !profile.0.settings.autosave {
        return;
    }
    if timer.0.tick(time.delta()).just_finished() {
        update_stats(&mut profile.0, &tycoon);
        save_all(&tycoon, &free);
    }
}

fn count_session(mut profile: ResMut<ActiveProfile>) {
    profile.0.stats.sessions += 1;
}

/// Spielzeit zählen (Statistik im Profil).
fn track_stats(time: Res<Time>, mut profile: ResMut<ActiveProfile>) {
    if saves_locked() {
        return;
    }
    profile.bypass_change_detection().0.stats.playtime_s += time.delta_secs_f64();
}

/// Übernimmt Kennzahlen aus dem Tycoon-Spielstand ins Profil.
fn update_stats(profile: &mut Profile, tycoon: &TycoonSave) {
    if in_multiplayer_session() || saves_locked() {
        return;
    }
    if let Some(data) = &tycoon.0 {
        let stats = &mut profile.stats;
        stats.total_earned = stats.total_earned.max(data.total_earned);
        stats.jobs_completed = stats.jobs_completed.max(data.jobs.completed);
        if !data.wallet.is_unlimited() {
            stats.best_balance = stats.best_balance.max(data.wallet.balance());
        }
    }
}

/// Profil speichern, wenn es geändert wurde (leicht verzögert, damit Tippen nicht jede Taste schreibt).
fn save_profile_when_changed(
    time: Res<Time>,
    profile: Res<ActiveProfile>,
    mut timer: ResMut<ProfileSaveTimer>,
) {
    if profile.is_changed() && !profile.is_added() {
        timer.0 = 1.0;
    }
    if timer.0 > 0.0 {
        timer.0 -= time.delta_secs();
        if timer.0 <= 0.0
            && let Err(e) = profile::save_profile(&profile.0)
        {
            error!("Profil konnte nicht gespeichert werden: {e}");
        }
    }
}

/// Profilwechsel: aktuellen Stand sichern, neues Profil und dessen Spielstände laden.
fn apply_profile_switch(
    mut requests: MessageReader<SwitchProfile>,
    mut profile: ResMut<ActiveProfile>,
    mut tycoon: ResMut<TycoonSave>,
    mut free: ResMut<FreeBuildSave>,
    state: Res<State<AppState>>,
) {
    for request in requests.read() {
        if *state.get() != AppState::MainMenu {
            continue;
        }
        let Some(new_profile) = profile::load_profile(&request.0) else {
            continue;
        };
        update_stats(&mut profile.0, &tycoon);
        let _ = profile::save_profile(&profile.0);
        save_all(&tycoon, &free);
        profile::set_active(&new_profile.id);
        *ACTIVE_ID.lock().unwrap() = new_profile.id.clone();
        apply_slot_statics(&new_profile);
        profile.0 = new_profile;
        tycoon.0 = load_slot(Slot::Tycoon);
        free.0 = load_slot(Slot::FreeBuild);
    }
}

/// Anderen Spielstand-Platz wählen: den aktuellen sichern, den neuen laden (leer = `None`).
fn apply_slot_select(
    mut requests: MessageReader<SelectSlot>,
    mut profile: ResMut<ActiveProfile>,
    mut tycoon: ResMut<TycoonSave>,
    mut free: ResMut<FreeBuildSave>,
    state: Res<State<AppState>>,
) {
    for request in requests.read() {
        if *state.get() != AppState::MainMenu || request.index >= SLOT_COUNT || spectating() {
            continue;
        }
        save_all(&tycoon, &free);
        match request.slot {
            Slot::Tycoon => profile.0.settings.slot_tycoon = request.index,
            Slot::FreeBuild => profile.0.settings.slot_free = request.index,
        }
        apply_slot_statics(&profile.0);
        match request.slot {
            Slot::Tycoon => tycoon.0 = load_slot(Slot::Tycoon),
            Slot::FreeBuild => free.0 = load_slot(Slot::FreeBuild),
        }
    }
}

/// F6: sofort speichern.
fn manual_save(
    keys: Res<ButtonInput<KeyCode>>,
    binds: Res<crate::controls::Keybinds>,
    tycoon: Res<TycoonSave>,
    free: Res<FreeBuildSave>,
    mut toasts: ResMut<Toasts>,
) {
    if binds.just_pressed(&keys, crate::controls::Bind::Save) {
        if saves_locked() {
            toasts.push("Zuschauermodus – es wird nichts gespeichert.");
        } else if save_all(&tycoon, &free) {
            toasts.push(format!("Spielstand gespeichert ({})", save_dir().display()));
        } else {
            toasts.push("Speichern fehlgeschlagen – siehe Log.");
        }
    }
}

fn save_tycoon(tycoon: Res<TycoonSave>) {
    if let Some(data) = &tycoon.0
        && let Err(e) = write_save(Slot::Tycoon, data)
    {
        error!("Speichern fehlgeschlagen: {e}");
    }
}

fn save_free_build(free: Res<FreeBuildSave>) {
    if let Some(data) = &free.0
        && let Err(e) = write_save(Slot::FreeBuild, data)
    {
        error!("Speichern fehlgeschlagen: {e}");
    }
}

/// Beim Beenden (Menü-Button oder Fenster schließen) alles sichern.
fn save_on_exit(
    mut exits: MessageReader<AppExit>,
    tycoon: Res<TycoonSave>,
    free: Res<FreeBuildSave>,
    mut profile: ResMut<ActiveProfile>,
) {
    if exits.read().next().is_some() {
        update_stats(&mut profile.0, &tycoon);
        let _ = profile::save_profile(&profile.0);
        save_all(&tycoon, &free);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_files_are_numbered_and_the_first_keeps_the_old_name() {
        assert_eq!(Slot::Tycoon.file_name_at(0), "tycoon.json");
        assert_eq!(Slot::Tycoon.file_name_at(1), "tycoon-2.json");
        assert_eq!(Slot::FreeBuild.file_name_at(0), "freebuild.json");
        assert_eq!(Slot::FreeBuild.file_name_at(4), "freebuild-5.json");
        let names: std::collections::HashSet<_> =
            (0..SLOT_COUNT).map(|i| Slot::Tycoon.file_name_at(i)).collect();
        assert_eq!(names.len(), SLOT_COUNT as usize);
    }
}
