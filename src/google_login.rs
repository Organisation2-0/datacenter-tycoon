//! Anmeldung über Google im Browser (OAuth für installierte Apps, PKCE, Loopback-Weiterleitung).
//!
//! Ablauf: Das Spiel öffnet Googles Anmeldeseite im Browser und lauscht kurz auf `127.0.0.1`. Nach
//! der Anmeldung leitet Google mit einem Code dorthin zurück; den Code reicht das Spiel samt
//! PKCE-Prüfwert an **unseren Server**, der ihn bei Google einlöst (das Client-Geheimnis liegt nur
//! dort). Angefordert wird nur `openid` – das Spiel erfährt weder E-Mail-Adresse noch Klarnamen.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use datacenter_proto::{GoogleLogin, RegisterResponse, b64url_encode};
use sha2::{Digest, Sha256};

use crate::core::backend::{HttpBackend, SERVER_URL};

/// Wie lange auf die Anmeldung im Browser gewartet wird.
const WAIT: Duration = Duration::from_secs(180);

pub struct Args {
    pub client_id: String,
    pub name: String,
    pub avatar: u8,
    /// Älteres Konto, das mit dem Google-Konto verknüpft werden soll.
    pub account_id: Option<String>,
    pub token: Option<String>,
    pub cancel: Arc<AtomicBool>,
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("Zufallsquelle des Betriebssystems");
    buf
}

/// PKCE-Prüfwert (Verifier) und seine Ableitung (Challenge, S256).
pub fn pkce() -> (String, String) {
    let verifier = b64url_encode(&random_bytes::<48>());
    let challenge = b64url_encode(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

pub fn pct_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn pct_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Adresse der Google-Anmeldeseite.
pub fn auth_url(client_id: &str, redirect_uri: &str, challenge: &str, state: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code\
         &scope=openid&code_challenge={challenge}&code_challenge_method=S256&state={state}&prompt=select_account",
        pct_encode(client_id),
        pct_encode(redirect_uri),
    )
}

/// Liest aus der ersten Zeile einer HTTP-Anfrage (`GET /?code=…&state=… HTTP/1.1`) die Parameter.
pub fn query_params(request_line: &str) -> Vec<(String, String)> {
    let target = request_line.split_whitespace().nth(1).unwrap_or("");
    let query = target.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (pct_decode(k), pct_decode(v)))
        .collect()
}

fn open_browser(url: &str) -> bool {
    #[cfg(windows)]
    let result = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    result.is_ok()
}

fn reply(stream: &mut TcpStream, status: &str, body: &str) {
    let page = format!(
        "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\"><title>Datacenter Tycoon</title>\
         <body style=\"font-family:sans-serif;background:#10151c;color:#e6edf3;text-align:center;padding-top:18vh\">\
         <h2>Datacenter Tycoon</h2><p>{body}</p></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
}

/// Wartet auf die Weiterleitung von Google und gibt (Code) zurück.
fn wait_for_code(listener: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + WAIT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Anmeldung abgebrochen.".into());
        }
        if Instant::now() > deadline {
            return Err("Zeit abgelaufen – die Anmeldung im Browser wurde nicht beendet.".into());
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let text = String::from_utf8_lossy(&buf[..n]);
        let line = text.lines().next().unwrap_or("");
        let params = query_params(line);
        let get = |key: &str| params.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        if let Some(error) = get("error") {
            reply(&mut stream, "200 OK", "Die Anmeldung wurde abgebrochen. Du kannst dieses Fenster schließen.");
            return Err(if error == "access_denied" { "Anmeldung abgelehnt.".into() } else { format!("Google meldet: {error}") });
        }
        match (get("code"), get("state")) {
            (Some(code), Some(got)) if got == state => {
                reply(&mut stream, "200 OK", "Anmeldung erfolgreich – du kannst dieses Fenster schließen und zum Spiel zurückkehren.");
                return Ok(code);
            }
            (Some(_), _) => reply(&mut stream, "400 Bad Request", "Ungültige Anmeldeantwort."),
            // Favicon-Anfragen u. Ä. ignorieren.
            _ => reply(&mut stream, "404 Not Found", "Nicht gefunden."),
        }
    }
}

/// Führt die ganze Anmeldung aus (blockiert bis zu drei Minuten – in eigenem Thread aufrufen).
pub fn run(args: Args) -> Result<RegisterResponse, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Lokaler Anschluss nicht verfügbar: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let (verifier, challenge) = pkce();
    let state = b64url_encode(&random_bytes::<16>());
    if !open_browser(&auth_url(&args.client_id, &redirect_uri, &challenge, &state)) {
        return Err("Der Browser konnte nicht geöffnet werden.".into());
    }
    let code = wait_for_code(&listener, &state, &args.cancel)?;
    let request = GoogleLogin {
        code,
        code_verifier: verifier,
        redirect_uri,
        name: args.name,
        avatar: args.avatar,
        account_id: args.account_id,
        token: args.token,
    };
    HttpBackend::with_timeout(SERVER_URL, Duration::from_secs(30))
        .google_login(&request)
        .map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_the_sha256_of_the_verifier() {
        let (verifier, challenge) = pkce();
        assert!((43..=128).contains(&verifier.len()));
        assert_eq!(challenge, b64url_encode(&Sha256::digest(verifier.as_bytes())));
        assert_ne!(pkce().0, verifier, "jedes Mal neu");
        // Beispiel aus RFC 7636, Anhang B.
        let rfc = b64url_encode(&Sha256::digest(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert_eq!(rfc, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn percent_coding_and_query_parsing() {
        assert_eq!(pct_encode("http://127.0.0.1:5000"), "http%3A%2F%2F127.0.0.1%3A5000");
        assert_eq!(pct_decode("a%20b%2Fc+d"), "a b/c d");
        assert_eq!(pct_decode("100%"), "100%");
        let params = query_params("GET /?code=4%2F0AbC&state=xyz&scope=openid HTTP/1.1");
        assert_eq!(params[0], ("code".to_string(), "4/0AbC".to_string()));
        assert_eq!(params[1].1, "xyz");
        assert!(query_params("GET /favicon.ico HTTP/1.1").is_empty());
    }

    #[test]
    fn auth_url_asks_only_for_openid() {
        let url = auth_url("cid.apps.googleusercontent.com", "http://127.0.0.1:5000", "chal", "st");
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("scope=openid&") && !url.contains("email") && !url.contains("profile"));
        assert!(url.contains("code_challenge_method=S256") && url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5000"));
    }

    #[test]
    fn loopback_flow_returns_the_code_and_checks_the_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let handle = std::thread::spawn(move || wait_for_code(&listener, "richtig", &flag));
        let send = |path: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let mut response = String::new();
            let _ = s.read_to_string(&mut response);
            response
        };
        assert!(send("/?code=x&state=falsch").contains("400"), "falscher State wird abgelehnt");
        assert!(send("/favicon.ico").contains("404"));
        assert!(send("/?code=4%2Fabc&state=richtig").contains("200 OK"));
        assert_eq!(handle.join().unwrap(), Ok("4/abc".to_string()));
    }
}
