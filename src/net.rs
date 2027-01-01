//! Anbindung an den Konto-Server im Hintergrund: automatische Registrierung, regelmäßiger
//! Statistik-Abgleich und Spielersuche. Alle Netzwerkzugriffe laufen in einem eigenen Thread;
//! das Spiel selbst wartet nie auf den Server und funktioniert auch offline.
//!
//! Der Server speichert Konten und Statistiken sowie – sofern im Profil erlaubt – einen
//! Schnappschuss des zuletzt gespielten Spielstands, den andere Spieler nur ansehen können.
//! Die eigenen Spielstände (alle Plätze) bleiben auf diesem Rechner.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use bevy::prelude::*;
use datacenter_proto::{
    AccountStatus, AdminAccount, AdminAction, AdminRequest, AuthConfig, PublicProfile, RegisterResponse, UpdateRequest, Warning,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::core::backend::{HttpBackend, NetError, SERVER_URL};
use crate::core::profile::Profile;
use crate::persistence::ActiveProfile;

/// Abstand der regelmäßigen Aktualisierung (zeigt zugleich "zuletzt online").
const HEARTBEAT_S: f32 = 60.0;
/// Wartezeit nach einer Änderung (Name tippen …), bevor sie gesendet wird.
const DEBOUNCE_S: f32 = 3.0;
/// Abstand der Statusabfragen (Sperre, Verwarnungen).
const STATUS_POLL_S: f32 = 45.0;
/// Pause nach einem Verbindungsfehler.
const RETRY_S: f32 = 30.0;

/// Verlangt der Server die Anmeldung über Google? (Erst nach der ersten Antwort bekannt.)
static GOOGLE_REQUIRED: AtomicBool = AtomicBool::new(false);

pub fn google_required() -> bool {
    GOOGLE_REQUIRED.load(Ordering::Relaxed)
}

/// Hat der Betreiber dieses Konto gesperrt? (Vom Server gemeldet; dann sind Mehrspieler und
/// Hochladen aus.)
static BANNED: AtomicBool = AtomicBool::new(false);

pub fn banned() -> bool {
    BANNED.load(Ordering::Relaxed)
}

/// Darf dieses Profil Server-Funktionen nutzen (Spielstand hochladen, Mehrspieler)? Ist Google
/// Pflicht, nur mit einem über Google angemeldeten Konto.
pub fn signed_in(profile: &Profile) -> bool {
    !banned()
        && (!google_required()
            || (profile.server.google && profile.server.account_id.is_some() && profile.server.token.is_some()))
}

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Net::start())
            .init_resource::<NetState>()
            .init_resource::<NetTimers>()
            .init_resource::<ShareTimer>()
            .add_systems(Update, (receive, schedule, poll_status).chain())
            .add_systems(Update, share_toggle)
            .add_systems(Update, share_periodically.run_if(in_state(crate::InGame)))
            .add_systems(OnExit(crate::AppState::TycoonMode), share_on_exit_tycoon)
            .add_systems(OnExit(crate::AppState::FreeBuildMode), share_on_exit_free)
            .add_systems(Last, final_sync);
    }
}

enum Request {
    Register { name: String, avatar: u8 },
    Update { account_id: String, token: String, update: UpdateRequest },
    Search { query: String },
    UploadSave { account_id: String, token: String, gz: Vec<u8> },
    DeleteSave { account_id: String, token: String },
    FetchSave { account_id: String, name: String },
    Config,
    Status { account_id: String, token: String },
    AdminList { account_id: String, token: String, query: String },
    AdminAct { account_id: String, token: String, request: AdminRequest },
}

enum Response {
    Registered { requested_name: String, result: Result<(String, String), NetError> },
    Updated(Result<PublicProfile, NetError>),
    Searched(Result<Vec<PublicProfile>, NetError>),
    SaveShared(Result<(), NetError>),
    SaveFetched { name: String, result: Result<Vec<u8>, NetError> },
    Config(Result<AuthConfig, NetError>),
    LoggedIn(Result<RegisterResponse, String>),
    Status(Result<AccountStatus, NetError>),
    AdminList(Result<Vec<AdminAccount>, NetError>),
    AdminDone { what: String, result: Result<(), NetError> },
}

/// Kanäle zum Hintergrund-Thread.
#[derive(Resource)]
pub struct Net {
    tx: Sender<Request>,
    rx: Mutex<Receiver<Response>>,
    /// Für die Google-Anmeldung (eigener Thread, da sie bis zu drei Minuten wartet).
    response_tx: Sender<Response>,
    cancel_login: Arc<AtomicBool>,
}

impl Net {
    fn start() -> Self {
        let (tx, worker_rx) = channel::<Request>();
        let (worker_tx, rx) = channel::<Response>();
        let response_tx = worker_tx.clone();
        std::thread::Builder::new()
            .name("konto-server".into())
            .spawn(move || {
                let backend = HttpBackend::new(SERVER_URL);
                for request in worker_rx {
                    let response = match request {
                        Request::Register { name, avatar } => Response::Registered {
                            result: backend.register(&name, avatar).map(|r| (r.account_id, r.token)),
                            requested_name: name,
                        },
                        Request::Update { account_id, token, update } => {
                            Response::Updated(backend.update(&account_id, &token, &update))
                        }
                        Request::Search { query } => Response::Searched(backend.search(&query, 20)),
                        Request::UploadSave { account_id, token, gz } => {
                            Response::SaveShared(backend.upload_save(&account_id, &token, &gz))
                        }
                        Request::DeleteSave { account_id, token } => {
                            Response::SaveShared(backend.delete_save(&account_id, &token))
                        }
                        Request::Config => Response::Config(backend.auth_config()),
                        Request::Status { account_id, token } => Response::Status(backend.status(&account_id, &token)),
                        Request::AdminList { account_id, token, query } => {
                            Response::AdminList(backend.admin_accounts(&account_id, &token, &query))
                        }
                        Request::AdminAct { account_id, token, request } => Response::AdminDone {
                            what: admin_action_text(&request.action),
                            result: backend.admin_action(&account_id, &token, &request),
                        },
                        Request::FetchSave { account_id, name } => Response::SaveFetched {
                            result: backend.download_save(&account_id),
                            name,
                        },
                    };
                    if worker_tx.send(response).is_err() {
                        break;
                    }
                }
            })
            .expect("Hintergrund-Thread");
        Self { tx, rx: Mutex::new(rx), response_tx, cancel_login: Arc::new(AtomicBool::new(false)) }
    }

    /// Öffnet die Google-Anmeldung im Browser (nur wenn der Server sie verlangt/anbietet).
    pub fn start_login(&self, state: &mut NetState, profile: &Profile) {
        let Some(config) = state.auth.clone().filter(|c| !c.google_client_id.is_empty()) else {
            state.login = LoginState::Failed("Die Anmeldung ist auf dem Server nicht eingerichtet.".into());
            return;
        };
        if state.login == LoginState::Waiting {
            return;
        }
        state.login = LoginState::Waiting;
        self.cancel_login.store(false, Ordering::Relaxed);
        let args = crate::google_login::Args {
            client_id: config.google_client_id,
            name: profile.name.clone(),
            avatar: profile.avatar,
            account_id: profile.server.account_id.clone(),
            token: profile.server.token.clone(),
            cancel: self.cancel_login.clone(),
        };
        let tx = self.response_tx.clone();
        let _ = std::thread::Builder::new().name("google-anmeldung".into()).spawn(move || {
            let _ = tx.send(Response::LoggedIn(crate::google_login::run(args)));
        });
    }

    /// Admin: Konten suchen (mit Sperr-/Warnstatus).
    pub fn admin_search(&self, profile: &Profile, query: &str) {
        if let (Some(account_id), Some(token)) = (profile.server.account_id.clone(), profile.server.token.clone()) {
            let _ = self.tx.send(Request::AdminList { account_id, token, query: query.to_string() });
        }
    }

    /// Admin: Maßnahme gegen ein Konto.
    pub fn admin_act(&self, profile: &Profile, target: &str, action: AdminAction) {
        if let (Some(account_id), Some(token)) = (profile.server.account_id.clone(), profile.server.token.clone()) {
            let _ = self.tx.send(Request::AdminAct { account_id, token, request: AdminRequest { target: target.to_string(), action } });
        }
    }

    pub fn cancel_login(&self) {
        self.cancel_login.store(true, Ordering::Relaxed);
    }

    pub fn search(&self, query: &str) {
        let _ = self.tx.send(Request::Search { query: query.to_string() });
    }

    /// Schnappschuss eines anderen Spielers zum Anschauen holen.
    pub fn fetch_save(&self, account_id: &str, name: &str) {
        let _ = self.tx.send(Request::FetchSave { account_id: account_id.to_string(), name: name.to_string() });
    }
}

/// Stand der Google-Anmeldung.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum LoginState {
    #[default]
    Idle,
    /// Der Browser ist offen; das Spiel wartet auf die Rückmeldung.
    Waiting,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Connection {
    /// Noch nichts versucht.
    #[default]
    Unknown,
    Online,
    Offline(String),
}

/// Zustand der Server-Anbindung (für die Oberfläche).
#[derive(Resource, Default, Debug)]
pub struct NetState {
    pub connection: Connection,
    /// So steht das eigene Konto auf dem Server (Name kann abweichen, falls umbenannt wurde).
    pub server_profile: Option<PublicProfile>,
    /// Hinweis zur letzten Namens-/Konto-Aktion.
    pub notice: String,
    pub search_results: Vec<PublicProfile>,
    pub search_message: String,
    pub searching: bool,
    /// Angekommener Schnappschuss eines anderen Spielers (Name, gzip-JSON) – wird von `spectate`
    /// abgeholt.
    pub fetched_save: Option<(String, Vec<u8>)>,
    /// Läuft gerade ein Abruf eines fremden Spielstands?
    pub fetching_save: bool,
    /// Meldung zum letzten Anschauen-Versuch.
    pub view_message: String,
    /// Anmelde-Einstellungen des Servers (`None` = noch nicht erfahren).
    pub auth: Option<AuthConfig>,
    pub login: LoginState,
    /// Sperre/Admin-Status des eigenen Kontos (vom Server).
    pub status: Option<AccountStatus>,
    /// Verwarnungen des Betreibers in dieser Sitzung (neueste zuletzt).
    pub warnings: Vec<Warning>,
    /// Noch nicht als Hinweis angezeigte Verwarnungen.
    pub new_warnings: Vec<Warning>,
    /// Admin-Fenster: Trefferliste, Meldung, laufende Anfrage.
    pub admin_results: Vec<AdminAccount>,
    pub admin_message: String,
    pub admin_busy: bool,
}

impl NetState {
    pub fn is_admin(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.is_admin)
    }
}

fn admin_action_text(action: &AdminAction) -> String {
    match action {
        AdminAction::Ban { hours: Some(h), .. } => format!("Gesperrt für {h} h"),
        AdminAction::Ban { hours: None, .. } => "Dauerhaft gesperrt".into(),
        AdminAction::Unban => "Entsperrt".into(),
        AdminAction::Warn { .. } => "Verwarnung gesendet".into(),
        AdminAction::ClearSave => "Spielstand entfernt".into(),
        AdminAction::Rename { .. } => "Umbenannt".into(),
        AdminAction::Delete => "Konto gelöscht".into(),
    }
}

type Fingerprint = (String, u8, u64, u64, u32, u64);

/// Interne Zeitgeber (getrennt von [`NetState`], damit die Oberfläche nicht jedes Bild neu baut).
#[derive(Resource, Default)]
struct NetTimers {
    registering: bool,
    config_in_flight: bool,
    config_retry_in: f32,
    update_in_flight: bool,
    status_in_flight: bool,
    /// Sekunden bis zur nächsten Statusabfrage (Sperre, Verwarnungen).
    status_in: f32,
    /// Zuletzt gesendete Werte (zum Erkennen von Änderungen).
    last_sent: Option<Fingerprint>,
    since_sent: f32,
    since_change: f32,
    retry_in: f32,
}

fn fingerprint(p: &Profile) -> Fingerprint {
    (
        p.name.clone(),
        p.avatar,
        p.stats.playtime_s as u64 / 30,
        p.stats.total_earned as u64,
        p.stats.jobs_completed,
        p.stats.best_balance as u64,
    )
}

fn receive(
    net: Res<Net>,
    mut state: ResMut<NetState>,
    mut timers: ResMut<NetTimers>,
    mut profile: ResMut<ActiveProfile>,
) {
    let rx = net.rx.lock().unwrap();
    while let Ok(response) = rx.try_recv() {
        match response {
            Response::Registered { requested_name, result } => {
                timers.registering = false;
                match result {
                    Ok((account_id, token)) => {
                        info!("Konto auf dem Server angelegt.");
                        profile.0.server.account_id = Some(account_id);
                        profile.0.server.token = Some(token);
                        state.connection = Connection::Online;
                        state.notice.clear();
                        timers.last_sent = None;
                    }
                    Err(error) if error.is_conflict() => {
                        // Name vergeben: mit Zahl versuchen (der lokale Name bleibt unverändert).
                        state.notice = format!("Der Name „{requested_name}“ ist auf dem Server vergeben – bitte im Profil ändern.");
                        state.connection = Connection::Online;
                        timers.retry_in = RETRY_S * 4.0;
                    }
                    Err(error) => {
                        state.connection = Connection::Offline(error.message);
                        timers.retry_in = RETRY_S;
                    }
                }
            }
            Response::Updated(result) => {
                timers.update_in_flight = false;
                match result {
                    Ok(server_profile) => {
                        state.connection = Connection::Online;
                        if server_profile.name == profile.0.name {
                            state.notice.clear();
                        } else {
                            state.notice = format!("Auf dem Server heißt du noch „{}“.", server_profile.name);
                        }
                        state.server_profile = Some(server_profile);
                    }
                    Err(error) if error.is_conflict() => {
                        state.connection = Connection::Online;
                        state.notice = "Dieser Name ist auf dem Server schon vergeben.".to_string();
                        // Beim nächsten Mal ohne den Namen senden, bis er geändert wird.
                        timers.last_sent = Some(fingerprint(&profile.0));
                    }
                    Err(error) if error.status == Some(datacenter_proto::STATUS_BANNED) => {
                        BANNED.store(true, Ordering::Relaxed);
                        state.connection = Connection::Online;
                        state.notice = error.message;
                        timers.retry_in = RETRY_S * 2.0;
                    }
                    Err(error) if error.status == Some(403) => {
                        // Der Server verlangt die Google-Anmeldung für dieses Konto.
                        GOOGLE_REQUIRED.store(true, Ordering::Relaxed);
                        profile.0.server.google = false;
                        state.server_profile = None;
                    }
                    Err(error) if error.is_account_lost() => {
                        // Konto beim Server gelöscht/unbekannt → neu registrieren.
                        profile.0.server.account_id = None;
                        profile.0.server.token = None;
                        state.server_profile = None;
                    }
                    Err(error) => {
                        state.connection = Connection::Offline(error.message);
                        timers.retry_in = RETRY_S;
                        timers.last_sent = None;
                    }
                }
            }
            Response::Status(result) => {
                timers.status_in_flight = false;
                match result {
                    Ok(status) => {
                        BANNED.store(status.banned_until > 0, Ordering::Relaxed);
                        state.connection = Connection::Online;
                        for warning in &status.warnings {
                            state.warnings.push(warning.clone());
                            state.new_warnings.push(warning.clone());
                        }
                        state.status = Some(status);
                    }
                    // Konto weg oder Token ungültig: die übrigen Abfragen kümmern sich darum.
                    Err(_) => {}
                }
            }
            Response::AdminList(result) => {
                state.admin_busy = false;
                match result {
                    Ok(list) => {
                        state.admin_message = format!("{} Konten", list.len());
                        state.admin_results = list;
                    }
                    Err(error) => state.admin_message = error.message,
                }
            }
            Response::AdminDone { what, result } => {
                state.admin_busy = false;
                state.admin_message = match result {
                    Ok(()) => format!("{what}."),
                    Err(error) => error.message,
                };
            }
            Response::Config(result) => {
                timers.config_in_flight = false;
                match result {
                    Ok(config) => {
                        GOOGLE_REQUIRED.store(config.required, Ordering::Relaxed);
                        state.connection = Connection::Online;
                        state.auth = Some(config);
                    }
                    Err(error) => {
                        state.connection = Connection::Offline(error.message);
                        timers.config_retry_in = RETRY_S;
                    }
                }
            }
            Response::LoggedIn(result) => match result {
                Ok(login) => {
                    info!("Mit Google angemeldet.");
                    profile.0.server.account_id = Some(login.account_id);
                    profile.0.server.token = Some(login.token);
                    profile.0.server.google = true;
                    state.login = LoginState::Idle;
                    state.notice.clear();
                    state.connection = Connection::Online;
                    state.server_profile = None;
                    timers.last_sent = None;
                    timers.retry_in = 0.0;
                    timers.status_in = 0.0;
                }
                Err(message) => state.login = LoginState::Failed(message),
            },
            Response::SaveShared(result) => {
                // Zu häufige Uploads (429) und Offline sind harmlos; der nächste Versuch folgt.
                if let Err(error) = result
                    && error.status != Some(429)
                {
                    debug!("Schnappschuss nicht hochgeladen: {error}");
                }
            }
            Response::SaveFetched { name, result } => {
                state.fetching_save = false;
                match result {
                    Ok(gz) => {
                        state.view_message.clear();
                        state.fetched_save = Some((name, gz));
                    }
                    Err(error) => state.view_message = error.message,
                }
            }
            Response::Searched(result) => {
                state.searching = false;
                match result {
                    Ok(list) => {
                        state.search_message = format!("{} Treffer", list.len());
                        state.search_results = list;
                        state.connection = Connection::Online;
                    }
                    Err(error) => {
                        state.search_results.clear();
                        state.search_message = error.message.clone();
                        state.connection = Connection::Offline(error.message);
                    }
                }
            }
        }
    }
}

fn schedule(
    time: Res<Time>,
    net: Res<Net>,
    mut state: ResMut<NetState>,
    mut timers: ResMut<NetTimers>,
    profile: Res<ActiveProfile>,
) {
    let dt = time.delta_secs();
    timers.since_sent += dt;
    timers.since_change += dt;
    timers.retry_in = (timers.retry_in - dt).max(0.0);
    timers.config_retry_in = (timers.config_retry_in - dt).max(0.0);
    // Zuerst erfahren, ob der Server die Google-Anmeldung verlangt.
    if state.auth.is_none() {
        if !timers.config_in_flight && timers.config_retry_in <= 0.0 {
            timers.config_in_flight = true;
            let _ = net.tx.send(Request::Config);
        }
        return;
    }
    if timers.registering || timers.update_in_flight || timers.retry_in > 0.0 {
        return;
    }
    let profile = &profile.0;
    // Ohne Google-Anmeldung (Pflicht) gibt es weder Konto noch Abgleich – nur der Anmelde-Knopf.
    if !signed_in(profile) {
        return;
    }

    let (Some(account_id), Some(token)) = (profile.server.account_id.clone(), profile.server.token.clone()) else {
        timers.registering = true;
        let _ = net.tx.send(Request::Register {
            name: profile.name.clone(),
            avatar: profile.avatar,
        });
        return;
    };

    if state.server_profile.as_ref().is_some_and(|p| p.id != account_id) {
        state.server_profile = None;
        timers.last_sent = None;
    }
    let current = fingerprint(profile);
    let changed = timers.last_sent.as_ref() != Some(&current);
    if changed {
        timers.since_change = 0.0;
        // Sofort merken, damit die Wartezeit nicht jedes Bild neu startet.
        timers.last_sent = Some(current);
        timers.since_sent = HEARTBEAT_S - DEBOUNCE_S;
    }
    if timers.since_sent >= HEARTBEAT_S {
        timers.since_sent = 0.0;
        timers.update_in_flight = true;
        let _ = net.tx.send(Request::Update {
            account_id,
            token,
            update: profile.update_request(),
        });
    }
}

/// Fragt regelmäßig den Konto-Status ab: Sperre, neue Verwarnungen und ob das Konto Admin ist.
fn poll_status(time: Res<Time<Real>>, net: Res<Net>, state: Res<NetState>, mut timers: ResMut<NetTimers>, profile: Res<ActiveProfile>) {
    timers.status_in -= time.delta_secs();
    if timers.status_in > 0.0 || timers.status_in_flight || state.auth.is_none() {
        return;
    }
    let (Some(account_id), Some(token)) = (profile.0.server.account_id.clone(), profile.0.server.token.clone()) else {
        return;
    };
    timers.status_in_flight = true;
    timers.status_in = STATUS_POLL_S;
    let _ = net.tx.send(Request::Status { account_id, token });
}

/// Beim Beenden noch einmal die Statistik senden (kurz warten, höchstens 1,5 s).
fn final_sync(mut exits: MessageReader<AppExit>, net: Res<Net>, profile: Res<ActiveProfile>) {
    if exits.read().next().is_none() {
        return;
    }
    let (Some(account_id), Some(token)) = (profile.0.server.account_id.clone(), profile.0.server.token.clone()) else {
        return;
    };
    if !signed_in(&profile.0) {
        return;
    }
    let _ = net.tx.send(Request::Update {
        account_id,
        token,
        update: profile.0.update_request(),
    });
    let rx = net.rx.lock().unwrap();
    let _ = rx.recv_timeout(Duration::from_millis(1_500));
}

// ---------------------------------------------------------------------------------------------
// Schnappschuss des Spielstands zum Anschauen
// ---------------------------------------------------------------------------------------------

/// Abstand der Schnappschuss-Uploads im Spiel.
const SHARE_INTERVAL_S: f32 = 120.0;

#[derive(Resource, Default)]
struct ShareTimer {
    since: f32,
    /// Zuletzt bekannter Zustand der Freigabe (zum Erkennen des Abschaltens).
    was_sharing: Option<bool>,
}

/// Abmelden: Konto-Zugang und Google-Verknüpfung dieses Profils vergessen (das Konto selbst bleibt
/// auf dem Server und lässt sich mit demselben Google-Konto wieder öffnen).
pub fn sign_out(profile: &mut Profile, state: &mut NetState) {
    profile.server.account_id = None;
    profile.server.token = None;
    profile.server.google = false;
    state.server_profile = None;
    state.search_results.clear();
    state.login = LoginState::Idle;
    state.status = None;
    state.admin_results.clear();
    BANNED.store(false, Ordering::Relaxed);
}

/// Komprimierter Schnappschuss (gzip-JSON im Spielstandformat).
pub fn snapshot_gz(data: &crate::core::session::SessionData) -> Vec<u8> {
    use std::io::Write;
    let json = crate::core::savefile::to_json(data, crate::core::profile::now_unix());
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = encoder.write_all(json.as_bytes());
    encoder.finish().unwrap_or_default()
}

/// Darf jetzt geteilt werden? Nie im Zuschauermodus oder in Mehrspieler-Sitzungen.
fn may_share(profile: &Profile) -> bool {
    signed_in(profile)
        && profile.settings.share_save
        && !crate::persistence::saves_locked()
        && !crate::persistence::in_multiplayer_session()
        && profile.server.account_id.is_some()
        && profile.server.token.is_some()
}

fn send_snapshot(net: &Net, profile: &Profile, data: &crate::core::session::SessionData) {
    if !may_share(profile) {
        return;
    }
    let (Some(account_id), Some(token)) = (profile.server.account_id.clone(), profile.server.token.clone()) else {
        return;
    };
    let gz = snapshot_gz(data);
    if gz.len() <= datacenter_proto::MAX_SAVE_GZ_BYTES {
        let _ = net.tx.send(Request::UploadSave { account_id, token, gz });
    }
}

/// Wird die Freigabe abgeschaltet, verschwindet der Schnappschuss vom Server.
fn share_toggle(net: Res<Net>, profile: Res<ActiveProfile>, mut timer: ResMut<ShareTimer>) {
    let sharing = profile.0.settings.share_save;
    if timer.was_sharing == Some(true)
        && !sharing
        && let (Some(account_id), Some(token)) = (profile.0.server.account_id.clone(), profile.0.server.token.clone())
    {
        let _ = net.tx.send(Request::DeleteSave { account_id, token });
    }
    timer.was_sharing = Some(sharing);
}

fn share_periodically(
    time: Res<Time<Real>>,
    net: Res<Net>,
    profile: Res<ActiveProfile>,
    mut timer: ResMut<ShareTimer>,
    session: crate::core::session::ActiveSession,
) {
    timer.since += time.delta_secs();
    if timer.since < SHARE_INTERVAL_S {
        return;
    }
    timer.since = 0.0;
    if let Some(data) = session.get() {
        send_snapshot(&net, &profile.0, data);
    }
}

fn share_on_exit_tycoon(net: Res<Net>, profile: Res<ActiveProfile>, save: Res<crate::core::session::TycoonSave>) {
    if let Some(data) = &save.0 {
        send_snapshot(&net, &profile.0, data);
    }
}

fn share_on_exit_free(net: Res<Net>, profile: Res<ActiveProfile>, save: Res<crate::core::session::FreeBuildSave>) {
    if let Some(data) = &save.0 {
        send_snapshot(&net, &profile.0, data);
    }
}
