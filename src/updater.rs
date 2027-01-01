//! Automatische Updates: beim Start fragt das Spiel den Server nach der neuesten Version. Gibt es
//! eine neuere, erscheint im Hauptmenü ein Hinweis; ein Klick lädt sie herunter, prüft sie und
//! startet das Spiel neu. **Nichts wird ohne gültige Signatur ausgeführt** (siehe
//! `datacenter_proto::UpdateManifest`), auch wenn die Verbindung unverschlüsselt ist.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use datacenter_proto::{UpdateManifest, version_newer};
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::core::backend::SERVER_URL;
use crate::persistence::ActiveProfile;
use crate::ui::theme::{self, label};
use crate::ui::{BlocksWorld, ButtonColors};

/// Öffentlicher Schlüssel, mit dem Updates signiert sein müssen (Ed25519, hex).
pub const UPDATE_PUBLIC_KEY: &str = include_str!("update_public_key.txt");
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(windows)]
const PLATFORM: &str = "windows";
#[cfg(not(windows))]
const PLATFORM: &str = "linux";

pub struct UpdaterPlugin;

impl Plugin for UpdaterPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Updater::new())
            .add_systems(Startup, (clean_up_old_files, start_check))
            .add_systems(Update, (receive, sync_banner).chain())
            .add_observer(on_action);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateManifest),
    Downloading,
    Ready(PathBuf),
    Failed(String),
}

enum Msg {
    Checked(Result<Option<UpdateManifest>, String>),
    Downloaded(Result<PathBuf, String>),
}

#[derive(Resource)]
pub struct Updater {
    pub state: UpdateState,
    /// Hinweis im Hauptmenü weggeklickt (bis zum nächsten Start).
    dismissed: bool,
    /// Heruntergeladene (ausgepackte) Bytes des laufenden Downloads und Gesamtgröße.
    progress: Arc<AtomicU64>,
    total: u64,
    tx: Sender<Msg>,
    rx: Mutex<Receiver<Msg>>,
}

impl Updater {
    fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            state: UpdateState::Idle,
            dismissed: false,
            progress: Arc::new(AtomicU64::new(0)),
            total: 0,
            tx,
            rx: Mutex::new(rx),
        }
    }

    pub fn status_line(&self) -> String {
        match &self.state {
            UpdateState::Idle => format!("Version {CURRENT_VERSION}"),
            UpdateState::Checking => format!("Version {CURRENT_VERSION} · suche nach Updates …"),
            UpdateState::UpToDate => format!("Version {CURRENT_VERSION} · aktuell"),
            UpdateState::Available(m) => format!("Version {CURRENT_VERSION} · Update {} verfügbar", m.version),
            UpdateState::Downloading => format!("Version {CURRENT_VERSION} · Update wird geladen …"),
            UpdateState::Ready(_) => format!("Version {CURRENT_VERSION} · Update bereit"),
            UpdateState::Failed(e) => format!("Version {CURRENT_VERSION} · Update-Suche: {e}"),
        }
    }

    fn start_check(&mut self) {
        if matches!(self.state, UpdateState::Checking | UpdateState::Downloading) {
            return;
        }
        self.state = UpdateState::Checking;
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let _ = tx.send(Msg::Checked(check(SERVER_URL)));
            })
            .ok();
    }

    fn start_download(&mut self, manifest: UpdateManifest, account: (String, String)) {
        self.state = UpdateState::Downloading;
        self.total = manifest.size;
        self.progress.store(0, Ordering::Relaxed);
        let (tx, progress) = (self.tx.clone(), self.progress.clone());
        std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let result = exe_path().and_then(|exe| download(SERVER_URL, &manifest, Some((&account.0, &account.1)), &sibling(&exe, ".update"), &progress));
                let _ = tx.send(Msg::Downloaded(result));
            })
            .ok();
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Fragt den Server; `Ok(None)` = nichts Neues.
fn check(base: &str) -> Result<Option<UpdateManifest>, String> {
    let url = format!("{}/api/v1/update/{PLATFORM}", base.trim_end_matches('/'));
    let mut response = agent(Duration::from_secs(8)).get(&url).call().map_err(|_| "Server nicht erreichbar".to_string())?;
    match response.status().as_u16() {
        404 => return Ok(None),
        200 => {}
        code => return Err(format!("Server antwortet mit {code}")),
    }
    let text = response.body_mut().read_to_string().map_err(|_| "Antwort unlesbar".to_string())?;
    accept_manifest(&text, CURRENT_VERSION, UPDATE_PUBLIC_KEY.trim())
}

/// Prüft Signatur, Plattform und Version eines Manifests (ohne Netzwerk, daher testbar).
fn accept_manifest(text: &str, current: &str, key: &str) -> Result<Option<UpdateManifest>, String> {
    let manifest: UpdateManifest = serde_json::from_str(text).map_err(|_| "Manifest unlesbar".to_string())?;
    if manifest.platform != PLATFORM || !manifest.verify(key) {
        return Err("Update-Signatur ungültig – ignoriert".into());
    }
    Ok(version_newer(&manifest.version, current).then_some(manifest))
}

fn exe_path() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Programmpfad unbekannt: {e}"))
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Lädt die gepackte Datei, entpackt sie dabei, prüft Größe und SHA-256 und legt sie neben das
/// Spiel. Die Signatur des Manifests wurde schon geprüft; Größe und Hash binden die Datei daran.
/// Spieldateien gibt der Server nur an angemeldete Konten heraus (`auth` = Konto-ID und Token).
fn download(
    base: &str,
    manifest: &UpdateManifest,
    auth: Option<(&str, &str)>,
    target: &Path,
    progress: &AtomicU64,
) -> Result<PathBuf, String> {
    let target = target.to_path_buf();
    let url = format!("{}/download/{PLATFORM}/{}", base.trim_end_matches('/'), manifest.file);
    let mut request = agent(Duration::from_secs(600)).get(&url);
    if let Some((account, token)) = auth {
        request = request.header("X-Account", account).header("Authorization", format!("Bearer {token}"));
    }
    let response = request.call().map_err(|_| "Download fehlgeschlagen".to_string())?;
    match response.status().as_u16() {
        200 => {}
        401 => return Err("Server-Konto nötig (Anmeldung beim Server fehlt)".to_string()),
        429 => return Err("Zu viele Downloads – bitte später erneut".to_string()),
        code => return Err(format!("Server antwortet mit {code}")),
    }
    let result = (|| {
        let mut decoder = flate2::read::GzDecoder::new(response.into_body().into_reader());
        let mut file = std::fs::File::create(&target).map_err(|e| format!("Datei nicht schreibbar: {e}"))?;
        let mut hasher = Sha256::new();
        let (mut buf, mut total) = (vec![0u8; 64 * 1024], 0u64);
        loop {
            let n = decoder.read(&mut buf).map_err(|_| "Download beschädigt".to_string())?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > manifest.size {
                return Err("Download größer als angekündigt".to_string());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("Schreiben fehlgeschlagen: {e}"))?;
            progress.store(total, Ordering::Relaxed);
        }
        file.flush().map_err(|e| e.to_string())?;
        if total != manifest.size || datacenter_proto::to_hex(&hasher.finalize()) != manifest.sha256 {
            return Err("Prüfsumme stimmt nicht – Update verworfen".to_string());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
        }
        Ok(target.clone())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&target);
    }
    result
}

/// Ersetzt das laufende Programm (das alte bleibt als `.old`, auch unter Windows möglich) und
/// startet die neue Version.
fn install_and_launch(new: &Path) -> Result<(), String> {
    let exe = exe_path()?;
    swap_files(&exe, new)?;
    std::process::Command::new(&exe)
        .current_dir(exe.parent().unwrap_or_else(|| Path::new(".")))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Neustart fehlgeschlagen: {e}"))
}

/// Altes Programm zur Seite legen, neues an seine Stelle; bei einem Fehler bleibt alles wie es war.
fn swap_files(exe: &Path, new: &Path) -> Result<(), String> {
    let old = sibling(exe, ".old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Programm nicht ersetzbar: {e}"))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Installation fehlgeschlagen: {e}"));
    }
    Ok(())
}

/// Reste eines früheren Updates aufräumen.
fn clean_up_old_files() {
    if let Ok(exe) = exe_path() {
        let _ = std::fs::remove_file(sibling(&exe, ".old"));
        let _ = std::fs::remove_file(sibling(&exe, ".update"));
    }
}

fn start_check(mut updater: ResMut<Updater>, profile: Res<ActiveProfile>) {
    if profile.0.settings.auto_update {
        updater.start_check();
    }
}

fn receive(mut updater: ResMut<Updater>) {
    let messages: Vec<Msg> = updater.rx.lock().unwrap().try_iter().collect();
    for message in messages {
        updater.state = match message {
            Msg::Checked(Ok(Some(manifest))) => UpdateState::Available(manifest),
            Msg::Checked(Ok(None)) => UpdateState::UpToDate,
            Msg::Checked(Err(e)) | Msg::Downloaded(Err(e)) => UpdateState::Failed(e),
            Msg::Downloaded(Ok(path)) => UpdateState::Ready(path),
        };
    }
}

#[derive(Component)]
struct Banner(String);

#[derive(Component, Clone, Copy)]
enum UpdateAction {
    Download,
    Install,
    Dismiss,
}

fn banner_button(parent: &mut ChildSpawnerCommands, action: UpdateAction, text: &str, color: Color) {
    parent.spawn((
        theme::button_base(ButtonColors { normal: color, hovered: color.lighter(0.08) }),
        action,
        Node {
            padding: UiRect::axes(px(14), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        children![label(text, 14.0, theme::TEXT)],
    ));
}

/// Hinweis unten rechts im Hauptmenü.
fn sync_banner(
    mut commands: Commands,
    updater: Res<Updater>,
    app_state: Res<State<AppState>>,
    banner: Option<Single<(Entity, &Banner)>>,
) {
    let in_menu = *app_state.get() == AppState::MainMenu;
    let progress = updater.progress.load(Ordering::Relaxed);
    let percent_done = (progress * 100).checked_div(updater.total).unwrap_or(0);
    let fingerprint = format!("{:?}|{percent_done}|{}", updater.state, updater.dismissed);
    let wanted = in_menu
        && !updater.dismissed
        && matches!(updater.state, UpdateState::Available(_) | UpdateState::Downloading | UpdateState::Ready(_));
    if !wanted {
        if let Some(banner) = banner {
            commands.entity(banner.0).despawn();
        }
        return;
    }
    if let Some(banner) = &banner
        && banner.1.0 == fingerprint
    {
        return;
    }
    if let Some(banner) = banner {
        commands.entity(banner.0).despawn();
    }
    commands
        .spawn((
            Name::new("Update-Hinweis"),
            Banner(fingerprint),
            BlocksWorld,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                right: px(20),
                bottom: px(20),
                width: px(360),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(14)),
                row_gap: px(6),
                ..default()
            },
            crate::ui::skin::Panel::Dark,
        ))
        .with_children(|w| match &updater.state {
            UpdateState::Available(m) => {
                w.spawn(label(format!("Update {} verfügbar", m.version), 17.0, theme::ACCENT));
                w.spawn(label(format!("Du hast {CURRENT_VERSION}. {}", m.notes), 13.0, theme::TEXT_DIM));
                w.spawn(Node { column_gap: px(8), ..default() }).with_children(|row| {
                    banner_button(row, UpdateAction::Download, "Jetzt laden", Color::srgb(0.10, 0.30, 0.20));
                    banner_button(row, UpdateAction::Dismiss, "Später", theme::BUTTON);
                });
            }
            UpdateState::Downloading => {
                w.spawn(label(format!("Update wird geladen … {percent_done} %"), 16.0, theme::ACCENT));
            }
            UpdateState::Ready(_) => {
                w.spawn(label("Update ist bereit", 17.0, theme::ACCENT));
                w.spawn(label("Das Spiel speichert, startet neu und ist danach aktuell.", 13.0, theme::TEXT_DIM));
                w.spawn(Node { column_gap: px(8), ..default() }).with_children(|row| {
                    banner_button(row, UpdateAction::Install, "Neu starten", Color::srgb(0.10, 0.30, 0.20));
                    banner_button(row, UpdateAction::Dismiss, "Später", theme::BUTTON);
                });
            }
            _ => {}
        });
}

fn on_action(
    activate: On<Activate>,
    actions: Query<&UpdateAction>,
    mut updater: ResMut<Updater>,
    profile: Res<ActiveProfile>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match action {
        UpdateAction::Download => {
            if let UpdateState::Available(manifest) = updater.state.clone() {
                let link = &profile.0.server;
                match (link.account_id.clone(), link.token.clone()) {
                    (Some(id), Some(token)) => updater.start_download(manifest, (id, token)),
                    _ => updater.state = UpdateState::Failed("Kein Server-Konto – erst beim Server anmelden".into()),
                }
            }
        }
        UpdateAction::Install => {
            if let UpdateState::Ready(path) = updater.state.clone() {
                match install_and_launch(&path) {
                    Ok(()) => {
                        exit.write(AppExit::Success);
                    }
                    Err(e) => updater.state = UpdateState::Failed(e),
                }
            }
        }
        UpdateAction::Dismiss => updater.dismissed = true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_need_a_valid_signature_platform_and_newer_version() {
        let secret = [3u8; 32];
        let mut manifest = UpdateManifest {
            platform: PLATFORM.into(),
            version: "99.0.0".into(),
            size: 10,
            sha256: "00".repeat(32),
            file: "x.gz".into(),
            ..UpdateManifest::default()
        };
        manifest.sign(&secret);
        let text = serde_json::to_string(&manifest).unwrap();
        // Mit dem eingebauten Schlüssel passt eine fremde Signatur nie.
        assert!(accept_manifest(&text, "0.1.0", UPDATE_PUBLIC_KEY.trim()).is_err());
        assert!(accept_manifest("{kaputt", "0.1.0", UPDATE_PUBLIC_KEY.trim()).is_err());
        let key = datacenter_proto::public_key_hex(&secret);
        assert_eq!(accept_manifest(&text, "0.1.0", &key).unwrap().unwrap().version, "99.0.0");
        assert!(accept_manifest(&text, "99.0.0", &key).unwrap().is_none(), "gleiche Version: kein Update");
        let mut wrong_platform = manifest.clone();
        wrong_platform.platform = "amiga".into();
        wrong_platform.sign(&secret);
        assert!(accept_manifest(&serde_json::to_string(&wrong_platform).unwrap(), "0.1.0", &key).is_err());
        assert!(UPDATE_PUBLIC_KEY.trim().len() == 64, "öffentlicher Schlüssel eingetragen");
    }

    #[test]
    fn sibling_files_keep_the_directory() {
        let exe = Path::new("C:/Spiele/dct.exe");
        assert_eq!(sibling(exe, ".old"), Path::new("C:/Spiele/dct.exe.old"));
    }

    /// Mini-HTTP-Server: liefert `routes` (Pfad → Bytes) und beantwortet alles andere mit 404.
    fn serve(routes: Vec<(String, Vec<u8>)>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                let (status, body) = match routes.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn full_update_flow_checks_downloads_verifies_and_swaps() {
        let dir = std::env::temp_dir().join(format!("dct-updater-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = b"MZ neues Spiel, Version 9".repeat(1000);
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(&program).unwrap();
        let packed = packed.finish().unwrap();

        let secret = [5u8; 32];
        let key = datacenter_proto::public_key_hex(&secret);
        let mut manifest = UpdateManifest {
            platform: PLATFORM.into(),
            version: "9.0.0".into(),
            size: program.len() as u64,
            sha256: datacenter_proto::to_hex(&Sha256::digest(&program)),
            file: "spiel-9.gz".into(),
            ..UpdateManifest::default()
        };
        manifest.sign(&secret);
        let base = serve(vec![
            (format!("/api/v1/update/{PLATFORM}"), serde_json::to_vec(&manifest).unwrap()),
            (format!("/download/{PLATFORM}/spiel-9.gz"), packed.clone()),
            (format!("/download/{PLATFORM}/kaputt.gz"), packed[..packed.len() / 2].to_vec()),
        ]);

        // Prüfung gegen den eingebauten Schlüssel schlägt fehl (Testsignatur ist fremd) ...
        assert!(check(&base).is_err());
        // ... mit dem passenden Schlüssel wird das Update angenommen.
        let text = ureq::get(&format!("{base}/api/v1/update/{PLATFORM}")).call().unwrap().body_mut().read_to_string().unwrap();
        let accepted = accept_manifest(&text, "0.2.0", &key).unwrap().expect("neuere Version");

        let target = dir.join("spiel.exe.update");
        let progress = AtomicU64::new(0);
        download(&base, &accepted, None, &target, &progress).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), program);
        assert_eq!(progress.load(Ordering::Relaxed), program.len() as u64);

        // Beschädigter oder ausgetauschter Inhalt wird verworfen und hinterlässt keine Datei.
        let mut broken = accepted.clone();
        broken.file = "kaputt.gz".into();
        assert!(download(&base, &broken, None, &target, &progress).is_err());
        assert!(!target.exists());
        let mut tampered = accepted.clone();
        tampered.sha256 = "00".repeat(32);
        assert!(download(&base, &tampered, None, &target, &progress).is_err());
        assert!(!target.exists());
        let mut too_small = accepted.clone();
        too_small.size = 10;
        assert!(download(&base, &too_small, None, &target, &progress).is_err());

        // Austausch: neues Programm liegt am alten Ort, das alte als .old.
        download(&base, &accepted, None, &target, &progress).unwrap();
        let exe = dir.join("spiel.exe");
        std::fs::write(&exe, b"altes spiel").unwrap();
        swap_files(&exe, &target).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), program);
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"altes spiel");
        assert!(swap_files(&exe, &dir.join("gibt-es-nicht")).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), program, "bei Fehler bleibt das Programm unverändert");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
