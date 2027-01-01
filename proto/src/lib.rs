//! Gemeinsames Drahtformat (JSON) von Spiel und Server.
//!
//! Der Server speichert Konten, Statistiken und **je Konto einen einzigen Schnappschuss des zuletzt
//! gespielten Spielstands** (nur zum Anschauen durch andere Spieler, nie zum Weiterspielen).
//! Alle Routen liegen unter `/api/v1`:
//!
//! | Route | Auth | Zweck |
//! |---|---|---|
//! | `GET  /health` | – | Lebenszeichen |
//! | `POST /api/v1/accounts` | – | Konto anlegen ([`RegisterRequest`] → [`RegisterResponse`]) |
//! | `GET  /api/v1/accounts?search=&limit=` | – | Spieler suchen / Rangliste ([`AccountList`]) |
//! | `GET  /api/v1/accounts/{id}` | – | ein Profil ([`PublicProfile`]) |
//! | `PUT  /api/v1/accounts/{id}` | Bearer | Name, Avatar, Statistik aktualisieren ([`UpdateRequest`]) |
//! | `DELETE /api/v1/accounts/{id}` | Bearer | Konto löschen |
//! | `GET  /api/v1/auth/config` | – | Ist die Anmeldung über Google Pflicht? ([`AuthConfig`]) |
//! | `POST /api/v1/auth/google` | – | Mit Google anmelden bzw. Konto anlegen ([`GoogleLogin`] → [`RegisterResponse`]) |
//! | `PUT  /api/v1/accounts/{id}/save` | Bearer | Schnappschuss hochladen (gzip-JSON, Body roh) |
//! | `GET  /api/v1/accounts/{id}/save` | – | Schnappschuss ansehen (gzip-JSON) |
//! | `DELETE /api/v1/accounts/{id}/save` | Bearer | Schnappschuss entfernen |
//! | `GET  /api/v1/accounts/{id}/status` | Bearer | Sperre, neue Verwarnungen, Admin? ([`AccountStatus`]) |
//! | `GET  /api/v1/admin/accounts?search=&limit=` | Admin | Konten mit Sperr-/Warnstatus ([`AdminList`]) |
//! | `POST /api/v1/admin/action` | Admin | sperren, verwarnen, umbenennen, löschen ([`AdminRequest`]) |
//!
//! Admin-Anfragen tragen die eigene Konto-ID im Header `X-Account` und das Token als Bearer.
//! Gesperrte Konten bekommen bei schreibenden Routen den Status 423.
//!
//! Fehler kommen als HTTP-Status mit Body [`ErrorBody`].

use serde::{Deserialize, Serialize};

/// Höchstzahl der Avatar-Farben (Spiel und Server müssen übereinstimmen).
pub const AVATAR_COUNT: u8 = 8;
pub const MAX_NAME_CHARS: usize = 24;
pub const MIN_NAME_CHARS: usize = 2;

/// Was andere Spieler über ein Konto sehen dürfen.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct PublicProfile {
    pub id: String,
    pub name: String,
    pub avatar: u8,
    pub playtime_s: f64,
    pub total_earned: f64,
    pub jobs_completed: u32,
    pub best_balance: f64,
    /// Sekunden seit 1970: Konto angelegt.
    pub created_at: u64,
    /// Sekunden seit 1970: zuletzt online (letzte Aktualisierung).
    pub last_seen: u64,
    /// Liegt ein Schnappschuss zum Anschauen vor?
    pub has_save: bool,
}

/// Antwort auf `GET /api/v1/auth/config`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct AuthConfig {
    /// OAuth-Client-ID der Google-Anmeldung (öffentlich). Leer = Google nicht eingerichtet.
    pub google_client_id: String,
    /// Ohne Google-Anmeldung sind Hochladen und Mehrspieler gesperrt.
    pub required: bool,
}

/// Anmeldung über Google (OAuth „Installierte App“ mit PKCE und Loopback-Weiterleitung).
///
/// Das Spiel holt im Browser einen Autorisierungscode; der **Server** tauscht ihn bei Google gegen
/// die Identität ein (das Client-Geheimnis liegt nur auf dem Server). Gespeichert wird nur die
/// Google-Nutzerkennung (`sub`) – weder E-Mail-Adresse noch Klarname.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct GoogleLogin {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    /// Gewünschter Anzeigename und Avatar (nur beim ersten Anmelden mit diesem Google-Konto).
    pub name: String,
    pub avatar: u8,
    /// Vorhandenes (älteres, anonymes) Konto, das mit dem Google-Konto verknüpft werden soll.
    pub account_id: Option<String>,
    pub token: Option<String>,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url ohne Auffüllung (für PKCE und JWT-Nutzlast).
pub fn b64url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..=chunk.len() {
            out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.trim_end_matches('=').bytes() {
        let v = B64.iter().position(|&b| b == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Größtmöglicher Schnappschuss (gzip-komprimiert / entpackt) und Mindestabstand der Uploads.
pub const MAX_SAVE_GZ_BYTES: usize = 512 * 1024;
pub const MAX_SAVE_RAW_BYTES: usize = 8 * 1024 * 1024;
pub const MIN_SAVE_INTERVAL_S: u64 = 20;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct RegisterRequest {
    pub name: String,
    pub avatar: u8,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct RegisterResponse {
    pub account_id: String,
    /// Geheimes Zugangs-Token. Der Server speichert nur einen Hash davon.
    pub token: String,
}

/// Änderungen am eigenen Konto. Fehlende Felder bleiben unverändert.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct UpdateRequest {
    pub name: Option<String>,
    pub avatar: Option<u8>,
    pub playtime_s: Option<f64>,
    pub total_earned: Option<f64>,
    pub jobs_completed: Option<u32>,
    pub best_balance: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct AccountList {
    pub accounts: Vec<PublicProfile>,
}

/// Zeitpunkt „für immer“ bei einer Sperre.
pub const BAN_FOREVER: u64 = i64::MAX as u64;
/// HTTP-Status für gesperrte Konten (423 Locked) – getrennt von 403 (= Google-Anmeldung fehlt).
pub const STATUS_BANNED: u16 = 423;

/// Verwarnung des Betreibers an einen Spieler.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Warning {
    pub message: String,
    pub created_at: u64,
}

/// Antwort auf `GET /api/v1/accounts/{id}/status` (Bearer): Sperre, neue Verwarnungen (werden mit
/// dem Abruf als zugestellt markiert) und ob das Konto Admin ist (zeigt das Admin-Fenster).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct AccountStatus {
    pub is_admin: bool,
    /// Sekunden seit 1970 (0 = nicht gesperrt, [`BAN_FOREVER`] = dauerhaft).
    pub banned_until: u64,
    pub ban_reason: String,
    pub warnings: Vec<Warning>,
}

/// Ein Konto aus Sicht des Admins.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct AdminAccount {
    pub profile: PublicProfile,
    pub is_admin: bool,
    pub banned_until: u64,
    pub ban_reason: String,
    /// Anzahl bisheriger Verwarnungen.
    pub warnings: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct AdminList {
    pub accounts: Vec<AdminAccount>,
}

/// Maßnahme des Admins gegen ein Konto.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AdminAction {
    /// Sperren für `hours` Stunden (`None` = dauerhaft).
    Ban { hours: Option<u32>, reason: String },
    Unban,
    Warn { message: String },
    /// Den zum Anschauen hochgeladenen Spielstand entfernen.
    ClearSave,
    /// Anzeigenamen ändern (z. B. bei anstößigen Namen).
    Rename { name: String },
    /// Konto samt Schnappschuss löschen.
    Delete,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct AdminRequest {
    /// Konto-ID des Ziels.
    pub target: String,
    pub action: AdminAction,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ErrorBody {
    pub error: String,
}

/// Bereinigt einen Anzeigenamen (Steuerzeichen raus, Leerzeichen am Rand, Länge) und prüft ihn.
pub fn validate_name(raw: &str) -> Result<String, String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_string();
    let len = name.chars().count();
    if len < MIN_NAME_CHARS {
        return Err(format!("Der Name braucht mindestens {MIN_NAME_CHARS} Zeichen."));
    }
    if len > MAX_NAME_CHARS {
        return Err(format!("Der Name darf höchstens {MAX_NAME_CHARS} Zeichen lang sein."));
    }
    Ok(name)
}

// ---------------------------------------------------------------------------------------------
// Lobbys für Peer-to-Peer-Spiele (siehe Server `lobby.rs`)
// ---------------------------------------------------------------------------------------------

/// Standard-UDP-Port des Spiels (Mitspieler-Verbindungen und LAN-Suche).
pub const GAME_UDP_PORT: u16 = 48395;

/// Eine offene Lobby, wie sie die Serverliste zeigt.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Lobby {
    pub id: String,
    pub name: String,
    pub host_name: String,
    pub host_account: String,
    /// Spielmodus (z. B. `race`).
    pub mode: String,
    pub minutes: u32,
    pub players: u32,
    pub max_players: u32,
    pub started: bool,
    /// Adresse im Heimnetz des Hosts (für Spieler im selben LAN).
    pub lan_addr: Option<String>,
    /// Von außen sichtbare UDP-Adresse des Hosts.
    pub public_addr: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct LobbyList {
    pub lobbies: Vec<Lobby>,
}

/// Lobby anlegen (Host). Die öffentliche Adresse ermittelt der Server aus der Verbindung,
/// sofern der Host sie nicht per UDP-Abfrage selbst herausgefunden hat.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LobbyCreate {
    pub account_id: String,
    pub name: String,
    pub mode: String,
    pub minutes: u32,
    pub max_players: u32,
    pub udp_port: u16,
    pub lan_addr: Option<String>,
    pub public_addr: Option<String>,
}

/// Lebenszeichen des Hosts; die Antwort nennt neue Beitrittswillige (für das NAT-Lochen).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LobbyUpdate {
    pub account_id: String,
    pub players: u32,
    pub started: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct LobbyPulse {
    /// UDP-Adressen von Spielern, die gerade beitreten wollen.
    pub joiners: Vec<String>,
}

/// Beitrittswunsch: die eigene, von außen sichtbare UDP-Adresse.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct JoinRequest {
    pub account_id: String,
    pub endpoint: String,
}

/// Prüft einen Lobby-Namen (gleiche Regeln wie Spielernamen, aber bis 32 Zeichen).
pub fn validate_lobby_name(raw: &str) -> Result<String, String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_string();
    let len = name.chars().count();
    if !(2..=32).contains(&len) {
        return Err("Der Lobby-Name braucht 2 bis 32 Zeichen.".into());
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_roundtrips_and_matches_known_values() {
        assert_eq!(b64url_encode(b""), "");
        assert_eq!(b64url_encode(b"f"), "Zg");
        assert_eq!(b64url_encode(b"fo"), "Zm8");
        assert_eq!(b64url_encode(b"foo"), "Zm9v");
        assert_eq!(b64url_encode(&[0xfb, 0xff]), "-_8");
        for len in 0..40u8 {
            let data: Vec<u8> = (0..len).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
            assert_eq!(b64url_decode(&b64url_encode(&data)), Some(data));
        }
        assert_eq!(b64url_decode("Zm9v"), Some(b"foo".to_vec()));
        assert!(b64url_decode("@@").is_none());
    }

    #[test]
    fn names_are_validated() {
        assert_eq!(validate_name("  Anna\u{0} "), Ok("Anna".to_string()));
        assert!(validate_name("A").is_err());
        assert!(validate_name(&"x".repeat(25)).is_err());
    }
}

// ---------------------------------------------------------------------------------------------
// Automatische Updates
// ---------------------------------------------------------------------------------------------
//
// `GET /api/v1/update/{platform}` liefert das [`UpdateManifest`] der neuesten Version (404, wenn
// keine veröffentlicht ist); die Datei selbst liegt unter `GET /download/{platform}/{file}`
// (gzip-komprimiert). Weil die Verbindung unverschlüsselt sein kann, ist das Manifest mit Ed25519
// **signiert**: Das Spiel führt nur Programme aus, deren Signatur zum eingebauten öffentlichen
// Schlüssel passt. Der private Schlüssel liegt nie auf dem Server.

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct UpdateManifest {
    pub platform: String,
    pub version: String,
    /// Größe des ausgepackten Programms in Bytes.
    pub size: u64,
    /// SHA-256 des ausgepackten Programms (hex).
    pub sha256: String,
    /// Dateiname der gzip-Datei unter `/download/{platform}/`.
    pub file: String,
    /// Ed25519-Signatur (hex) über [`UpdateManifest::signed_text`].
    pub signature: String,
    /// Was ist neu? (kurzer Text)
    pub notes: String,
}

impl UpdateManifest {
    /// Genau dieser Text wird signiert (alles, was ausgeführt oder angezeigt werden darf).
    pub fn signed_text(&self) -> String {
        format!(
            "datacenter-tycoon-update\n{}\n{}\n{}\n{}\n{}",
            self.platform, self.version, self.size, self.sha256, self.file
        )
    }

    pub fn sign(&mut self, secret: &[u8; 32]) {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(secret);
        self.signature = to_hex(&key.sign(self.signed_text().as_bytes()).to_bytes());
    }

    /// Passt die Signatur zum öffentlichen Schlüssel (hex)?
    pub fn verify(&self, public_key_hex: &str) -> bool {
        use ed25519_dalek::{Signature, Verifier, VerifyingKey};
        let (Some(key), Some(sig)) = (from_hex(public_key_hex), from_hex(&self.signature)) else {
            return false;
        };
        let (Ok(key), Ok(sig)) = (<[u8; 32]>::try_from(key), Signature::from_slice(&sig)) else {
            return false;
        };
        VerifyingKey::from_bytes(&key)
            .is_ok_and(|key| key.verify(self.signed_text().as_bytes(), &sig).is_ok())
            && valid_file_name(&self.file)
            && matches!(self.platform.as_str(), "windows" | "linux")
    }
}

/// Öffentlicher Schlüssel (hex) zu einem geheimen Schlüssel.
pub fn public_key_hex(secret: &[u8; 32]) -> String {
    to_hex(ed25519_dalek::SigningKey::from_bytes(secret).verifying_key().as_bytes())
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// Nur harmlose Dateinamen (kein Pfad, keine Sonderzeichen) – schützt vor Pfadtricks im Manifest.
pub fn valid_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Ist `candidate` eine höhere Versionsnummer als `current` (z. B. `0.2.0` > `0.1.9`)?
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> { v.trim().split('.').map(|p| p.parse().ok()).collect() };
    match (parse(candidate), parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    fn sample() -> UpdateManifest {
        UpdateManifest {
            platform: "windows".into(),
            version: "0.2.0".into(),
            size: 123,
            sha256: "ab".repeat(32),
            file: "datacenter_tycoon-0.2.0.exe.gz".into(),
            ..default_manifest()
        }
    }

    fn default_manifest() -> UpdateManifest {
        UpdateManifest::default()
    }

    #[test]
    fn signature_roundtrip_and_tamper_detection() {
        let secret = [7u8; 32];
        let public = public_key_hex(&secret);
        let mut m = sample();
        m.sign(&secret);
        assert!(m.verify(&public));
        let mut forged = m.clone();
        forged.sha256 = "cd".repeat(32);
        assert!(!forged.verify(&public));
        let mut other_file = m.clone();
        other_file.file = "../evil.exe".into();
        assert!(!other_file.verify(&public));
        assert!(!m.verify(&public_key_hex(&[8u8; 32])));
        assert!(!m.verify("kein-hex"));
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_newer("0.2.0", "0.1.9"));
        assert!(version_newer("0.10.0", "0.9.0"));
        assert!(!version_newer("0.1.0", "0.1.0"));
        assert!(!version_newer("bogus", "0.1.0"));
        assert!(!version_newer("0.1", "0.1.0"));
    }
}
