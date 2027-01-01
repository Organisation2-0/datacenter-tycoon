//! Client für den Konto-Server (Statistiken, Spielersuche und ein Schnappschuss des zuletzt gespielten Spielstands zum Anschauen).
//!
//! Der Server ist fest im Spiel hinterlegt ([`SERVER_URL`]) und lässt sich in der Oberfläche nicht
//! ändern – wie bei einer Plattform mit zentralen Konten. Betreiber setzen die Adresse beim Bauen:
//! `DATACENTER_SERVER_URL=https://spiel.example.org cargo build --release`.
//! Das Drahtformat und die Routen stehen in `datacenter_proto` (Projektordner `proto/`), die
//! Server-Implementierung in `server/`.

use std::time::Duration;

pub use datacenter_proto::PublicProfile;
use datacenter_proto::{
    AccountList, AuthConfig, ErrorBody, GoogleLogin, JoinRequest, Lobby, LobbyCreate, LobbyList, LobbyPulse, LobbyUpdate,
    RegisterRequest, RegisterResponse, UpdateRequest,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Fest eingestellte Server-Adresse (zur Bauzeit überschreibbar).
pub const SERVER_URL: &str = match option_env!("DATACENTER_SERVER_URL") {
    Some(url) => url,
    None => "http://www.noobnet.eu:48393",
};

/// UDP-Port der „Wer bin ich“-Abfrage auf dem Server (für Mehrspieler hinter NAT).
pub const STUN_PORT: u16 = 48394;

/// Rechnername aus [`SERVER_URL`] (ohne Schema und Port).
pub fn server_host() -> String {
    let rest = SERVER_URL.split("://").nth(1).unwrap_or(SERVER_URL);
    let authority = rest.split('/').next().unwrap_or(rest);
    authority.rsplit_once(':').map_or(authority, |(host, _)| host).to_string()
}

/// Fehler einer Server-Anfrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetError {
    /// HTTP-Status, falls der Server geantwortet hat (sonst Verbindungsproblem).
    pub status: Option<u16>,
    pub message: String,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl NetError {
    pub fn is_conflict(&self) -> bool {
        self.status == Some(409)
    }

    /// Konto existiert nicht (mehr) oder Token passt nicht → neu registrieren.
    pub fn is_account_lost(&self) -> bool {
        matches!(self.status, Some(401 | 404))
    }
}

/// Blockierender HTTP-Client; läuft im Hintergrund-Thread (siehe `net`).
pub struct HttpBackend {
    agent: ureq::Agent,
    base: String,
}

impl HttpBackend {
    pub fn new(base_url: &str) -> Self {
        Self::with_timeout(base_url, Duration::from_secs(6))
    }

    pub fn with_timeout(base_url: &str, timeout: Duration) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            base: base_url.trim_end_matches('/').to_string(),
        }
    }

    fn finish<T: DeserializeOwned>(mut response: ureq::http::Response<ureq::Body>) -> Result<T, NetError> {
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return response.body_mut().read_json::<T>().map_err(|e| NetError {
                status: Some(status),
                message: format!("Unerwartete Antwort des Servers: {e}"),
            });
        }
        let message = response
            .body_mut()
            .read_json::<ErrorBody>()
            .map(|b| b.error)
            .unwrap_or_else(|_| format!("Serverfehler {status}"));
        Err(NetError {
            status: Some(status),
            message,
        })
    }

    fn connection_error(error: ureq::Error) -> NetError {
        NetError {
            status: None,
            message: format!("Server nicht erreichbar ({error})"),
        }
    }

    fn send_json<B: Serialize, T: DeserializeOwned>(
        &self,
        request: ureq::RequestBuilder<ureq::typestate::WithBody>,
        body: &B,
    ) -> Result<T, NetError> {
        Self::finish(request.send_json(body).map_err(Self::connection_error)?)
    }

    /// Ist die Google-Anmeldung Pflicht, und mit welcher Client-ID?
    pub fn auth_config(&self) -> Result<AuthConfig, NetError> {
        let response = self
            .agent
            .get(format!("{}/api/v1/auth/config", self.base))
            .call()
            .map_err(Self::connection_error)?;
        Self::finish(response)
    }

    pub fn google_login(&self, request: &GoogleLogin) -> Result<RegisterResponse, NetError> {
        self.send_json(self.agent.post(format!("{}/api/v1/auth/google", self.base)), request)
    }

    pub fn register(&self, name: &str, avatar: u8) -> Result<RegisterResponse, NetError> {
        let body = RegisterRequest {
            name: name.to_string(),
            avatar,
        };
        self.send_json(self.agent.post(format!("{}/api/v1/accounts", self.base)), &body)
    }

    pub fn update(&self, account_id: &str, token: &str, update: &UpdateRequest) -> Result<PublicProfile, NetError> {
        let request = self
            .agent
            .put(format!("{}/api/v1/accounts/{account_id}", self.base))
            .header("Authorization", format!("Bearer {token}"));
        self.send_json(request, update)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<PublicProfile>, NetError> {
        let response = self
            .agent
            .get(format!("{}/api/v1/accounts", self.base))
            .query("search", query)
            .query("limit", limit.to_string())
            .call()
            .map_err(Self::connection_error)?;
        Self::finish::<AccountList>(response).map(|l| l.accounts)
    }
}

impl HttpBackend {
    /// Eigener Status: Sperre, neue Verwarnungen, Admin?
    pub fn status(&self, account_id: &str, token: &str) -> Result<datacenter_proto::AccountStatus, NetError> {
        let response = self
            .agent
            .get(format!("{}/api/v1/accounts/{account_id}/status", self.base))
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .map_err(Self::connection_error)?;
        Self::finish(response)
    }

    /// Admin: Konten mit Sperr- und Warnstatus.
    pub fn admin_accounts(
        &self,
        account_id: &str,
        token: &str,
        query: &str,
    ) -> Result<Vec<datacenter_proto::AdminAccount>, NetError> {
        let response = self
            .agent
            .get(format!("{}/api/v1/admin/accounts", self.base))
            .query("search", query)
            .query("limit", "30")
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Account", account_id)
            .call()
            .map_err(Self::connection_error)?;
        Self::finish::<datacenter_proto::AdminList>(response).map(|l| l.accounts)
    }

    /// Admin: Maßnahme gegen ein Konto.
    pub fn admin_action(
        &self,
        account_id: &str,
        token: &str,
        request: &datacenter_proto::AdminRequest,
    ) -> Result<(), NetError> {
        let mut response = self
            .agent
            .post(format!("{}/api/v1/admin/action", self.base))
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Account", account_id)
            .send_json(request)
            .map_err(Self::connection_error)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        let message = response
            .body_mut()
            .read_json::<ErrorBody>()
            .map(|b| b.error)
            .unwrap_or_else(|_| format!("Serverfehler {status}"));
        Err(NetError { status: Some(status), message })
    }

    /// Lädt den Schnappschuss des eigenen Spielstands (gzip-JSON) hoch.
    pub fn upload_save(&self, account_id: &str, token: &str, gz: &[u8]) -> Result<(), NetError> {
        let response = self
            .agent
            .put(format!("{}/api/v1/accounts/{account_id}/save", self.base))
            .header("Authorization", format!("Bearer {token}"))
            .send(gz)
            .map_err(Self::connection_error)?;
        Self::expect_ok(response)
    }

    pub fn delete_save(&self, account_id: &str, token: &str) -> Result<(), NetError> {
        let response = self
            .agent
            .delete(format!("{}/api/v1/accounts/{account_id}/save", self.base))
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .map_err(Self::connection_error)?;
        Self::expect_ok(response)
    }

    /// Schnappschuss eines Spielers zum Anschauen (gzip-JSON).
    pub fn download_save(&self, account_id: &str) -> Result<Vec<u8>, NetError> {
        let mut response = self
            .agent
            .get(format!("{}/api/v1/accounts/{account_id}/save", self.base))
            .call()
            .map_err(Self::connection_error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let message = if status == 404 {
                "Dieser Spieler hat (noch) keinen Spielstand freigegeben.".to_string()
            } else {
                format!("Serverfehler {status}")
            };
            return Err(NetError { status: Some(status), message });
        }
        response
            .body_mut()
            .with_config()
            .limit(datacenter_proto::MAX_SAVE_GZ_BYTES as u64 + 1)
            .read_to_vec()
            .map_err(|e| NetError { status: Some(status), message: format!("Spielstand nicht lesbar: {e}") })
    }

    fn expect_ok(response: ureq::http::Response<ureq::Body>) -> Result<(), NetError> {
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(NetError { status: Some(status), message: format!("Serverfehler {status}") })
        }
    }

    pub fn list_lobbies(&self) -> Result<Vec<Lobby>, NetError> {
        let response = self
            .agent
            .get(format!("{}/api/v1/lobbies", self.base))
            .call()
            .map_err(Self::connection_error)?;
        Self::finish::<LobbyList>(response).map(|l| l.lobbies)
    }

    pub fn create_lobby(&self, token: &str, req: &LobbyCreate) -> Result<Lobby, NetError> {
        let request = self
            .agent
            .post(format!("{}/api/v1/lobbies", self.base))
            .header("Authorization", format!("Bearer {token}"));
        self.send_json(request, req)
    }

    pub fn pulse_lobby(&self, token: &str, id: &str, req: &LobbyUpdate) -> Result<LobbyPulse, NetError> {
        let request = self
            .agent
            .put(format!("{}/api/v1/lobbies/{id}", self.base))
            .header("Authorization", format!("Bearer {token}"));
        self.send_json(request, req)
    }

    pub fn join_lobby(&self, token: &str, id: &str, req: &JoinRequest) -> Result<Lobby, NetError> {
        let request = self
            .agent
            .post(format!("{}/api/v1/lobbies/{id}/join", self.base))
            .header("Authorization", format!("Bearer {token}"));
        self.send_json(request, req)
    }

    pub fn close_lobby(&self, token: &str, id: &str, account_id: &str) -> Result<(), NetError> {
        let response = self
            .agent
            .delete(format!("{}/api/v1/lobbies/{id}", self.base))
            .query("account_id", account_id)
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .map_err(Self::connection_error)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(NetError { status: Some(status), message: format!("Serverfehler {status}") })
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn server_host_is_extracted() {
        assert!(!super::server_host().is_empty());
        assert!(!super::server_host().contains(':'));
    }

    use super::*;

    #[test]
    fn default_server_is_fixed_and_well_formed() {
        assert!(SERVER_URL.starts_with("http://") || SERVER_URL.starts_with("https://"));
    }

    #[test]
    fn unreachable_server_gives_connection_error() {
        // Port 1 ist praktisch nie offen.
        let backend = HttpBackend::new("http://127.0.0.1:1");
        let error = backend.search("x", 5).unwrap_err();
        assert_eq!(error.status, None);
        assert!(error.message.contains("nicht erreichbar"));
    }
}
