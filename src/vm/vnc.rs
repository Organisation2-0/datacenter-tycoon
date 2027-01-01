//! Schlanker VNC-/RFB-Client (RFC 6143) in reinem Rust, ohne externe Abhängigkeiten.
//!
//! Unterstützt:
//! * Protokoll 3.3 / 3.7 / 3.8, Sicherheitstyp "None" (QEMU lauscht nur auf 127.0.0.1)
//! * Kodierungen **Raw** und **CopyRect**, Pseudo-Kodierung **DesktopSize** (Auflösungswechsel)
//! * QEMU-Erweiterung **Extended Key Event** (-258): Tasten werden als PC-Scancodes gesendet,
//!   damit die Tastaturbelegung des Gastsystems (z. B. Deutsch) korrekt greift
//! * Tastatur- und absolute Zeiger-Ereignisse (mit `usb-tablet` im Gast)
//!
//! Aufbau: Ein Lese-Thread verarbeitet Server-Nachrichten und schreibt in einen gemeinsamen
//! RGBA-Framebuffer; ein Schreib-Thread sendet Eingaben und Bild-Anfragen aus einem Kanal.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const ENCODING_RAW: i32 = 0;
const ENCODING_COPY_RECT: i32 = 1;
const ENCODING_DESKTOP_SIZE: i32 = -223;
const ENCODING_QEMU_EXT_KEY: i32 = -258;

/// Bildspeicher in RGBA8, wie ihn die Bevy-Textur erwartet.
#[derive(Debug, Default)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Wird bei jeder Änderung erhöht (Textur nur dann neu hochladen).
    pub version: u64,
}

impl FrameBuffer {
    fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.pixels = vec![0; (width * height * 4) as usize];
        // Alpha auf deckend setzen.
        for px in self.pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        self.version += 1;
    }
}

/// Verbindungsstatus.
#[derive(Debug, Clone, PartialEq)]
pub enum VncStatus {
    Connecting,
    Connected { name: String },
    Closed(String),
}

/// Zwischen den Threads und dem Spiel geteilter Zustand.
#[derive(Debug)]
pub struct VncShared {
    pub framebuffer: Mutex<FrameBuffer>,
    pub status: Mutex<VncStatus>,
    /// Server unterstützt QEMU Extended Key Events (Scancodes).
    pub ext_keys: AtomicBool,
}

impl VncShared {
    fn set_status(&self, status: VncStatus) {
        if let Ok(mut s) = self.status.lock() {
            *s = status;
        }
    }
}

/// Nachrichten an den Server.
#[derive(Debug, Clone, Copy)]
pub enum Outgoing {
    /// Taste: X11-Keysym und optional XT-Scancode (QEMU-Nummerierung).
    Key { down: bool, keysym: u32, scancode: Option<u32> },
    /// Absolute Zeigerposition + Tastenmaske (Bit 0 links, 1 Mitte, 2 rechts, 3/4 Rad).
    Pointer { mask: u8, x: u16, y: u16 },
    RequestUpdate { incremental: bool },
    Quit,
}

/// Laufende VNC-Verbindung.
pub struct VncClient {
    pub shared: Arc<VncShared>,
    tx: Sender<Outgoing>,
}

impl VncClient {
    /// Verbindet im Hintergrund (mit Wiederholversuchen, bis `timeout` abläuft – QEMU braucht
    /// einen Moment, bis der VNC-Port offen ist).
    pub fn connect(addr: SocketAddr, timeout: Duration) -> Self {
        let shared = Arc::new(VncShared {
            framebuffer: Mutex::new(FrameBuffer::default()),
            status: Mutex::new(VncStatus::Connecting),
            ext_keys: AtomicBool::new(false),
        });
        let (tx, rx) = mpsc::channel();
        let thread_shared = shared.clone();
        let thread_tx = tx.clone();
        thread::Builder::new()
            .name("vnc-reader".into())
            .spawn(move || {
                let result = run_connection(addr, timeout, &thread_shared, thread_tx, rx);
                let reason = match result {
                    Ok(()) => "Verbindung beendet".to_string(),
                    Err(e) => format!("VNC-Fehler: {e}"),
                };
                thread_shared.set_status(VncStatus::Closed(reason));
            })
            .expect("VNC-Thread starten");
        Self { shared, tx }
    }

    pub fn send(&self, message: Outgoing) {
        // Wenn die Verbindung schon zu ist, ist das egal.
        let _ = self.tx.send(message);
    }

    pub fn status(&self) -> VncStatus {
        self.shared
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(VncStatus::Closed("Status nicht lesbar".into()))
    }

    pub fn supports_scancodes(&self) -> bool {
        self.shared.ext_keys.load(Ordering::Relaxed)
    }
}

impl Drop for VncClient {
    fn drop(&mut self) {
        let _ = self.tx.send(Outgoing::Quit);
    }
}

// ---------------------------------------------------------------------------------------------
// Protokoll
// ---------------------------------------------------------------------------------------------

fn read_u8(s: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    s.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_u16(s: &mut impl Read) -> io::Result<u16> {
    let mut b = [0u8; 2];
    s.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_u32(s: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    s.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_i32(s: &mut impl Read) -> io::Result<i32> {
    Ok(read_u32(s)? as i32)
}

fn read_string(s: &mut impl Read) -> io::Result<String> {
    let len = read_u32(s)? as usize;
    if len > 1 << 20 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Zeichenkette zu lang"));
    }
    let mut buf = vec![0u8; len];
    s.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn protocol_error(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// Versionsaustausch, Sicherheit (None), ClientInit/ServerInit. Liefert (Breite, Höhe, Name).
fn handshake(stream: &mut TcpStream) -> io::Result<(u16, u16, String)> {
    let mut version = [0u8; 12];
    stream.read_exact(&mut version)?;
    if &version[..4] != b"RFB " {
        return Err(protocol_error("Kein VNC-Server"));
    }
    let minor = std::str::from_utf8(&version[8..11])
        .ok()
        .and_then(|m| m.parse::<u32>().ok())
        .unwrap_or(3);
    let (reply, minor): (&[u8; 12], u32) = match minor {
        m if m >= 8 => (b"RFB 003.008\n", 8),
        7 => (b"RFB 003.007\n", 7),
        _ => (b"RFB 003.003\n", 3),
    };
    stream.write_all(reply)?;

    if minor >= 7 {
        let count = read_u8(stream)? as usize;
        if count == 0 {
            return Err(protocol_error(read_string(stream)?));
        }
        let mut types = vec![0u8; count];
        stream.read_exact(&mut types)?;
        if !types.contains(&1) {
            return Err(protocol_error(
                "Server verlangt Passwort-Authentifizierung (nicht unterstützt)",
            ));
        }
        stream.write_all(&[1])?;
        if minor >= 8 && read_u32(stream)? != 0 {
            return Err(protocol_error(read_string(stream)?));
        }
    } else {
        match read_u32(stream)? {
            0 => return Err(protocol_error(read_string(stream)?)),
            1 => {}
            _ => return Err(protocol_error("Nicht unterstützte Sicherheitsart")),
        }
    }

    // ClientInit: geteilte Sitzung erlauben.
    stream.write_all(&[1])?;
    let width = read_u16(stream)?;
    let height = read_u16(stream)?;
    let mut _server_format = [0u8; 16];
    stream.read_exact(&mut _server_format)?;
    let name = read_string(stream)?;

    // Pixelformat: 32 bpp, Tiefe 24, Little Endian, True Color, R<<16 | G<<8 | B.
    let mut set_format = vec![0u8, 0, 0, 0];
    set_format.extend_from_slice(&[32, 24, 0, 1]);
    set_format.extend_from_slice(&255u16.to_be_bytes());
    set_format.extend_from_slice(&255u16.to_be_bytes());
    set_format.extend_from_slice(&255u16.to_be_bytes());
    set_format.extend_from_slice(&[16, 8, 0, 0, 0, 0]);
    stream.write_all(&set_format)?;

    let encodings = [
        ENCODING_COPY_RECT,
        ENCODING_RAW,
        ENCODING_DESKTOP_SIZE,
        ENCODING_QEMU_EXT_KEY,
    ];
    let mut set_encodings = vec![2u8, 0];
    set_encodings.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
    for e in encodings {
        set_encodings.extend_from_slice(&e.to_be_bytes());
    }
    stream.write_all(&set_encodings)?;
    Ok((width, height, name))
}

fn encode(message: Outgoing, framebuffer_size: (u16, u16)) -> Option<Vec<u8>> {
    Some(match message {
        Outgoing::Key {
            down,
            keysym,
            scancode: Some(code),
        } => {
            // QEMU Extended Key Event: Typ 255, Subtyp 0.
            let mut m = vec![255u8, 0];
            m.extend_from_slice(&(down as u16).to_be_bytes());
            m.extend_from_slice(&keysym.to_be_bytes());
            m.extend_from_slice(&code.to_be_bytes());
            m
        }
        Outgoing::Key {
            down,
            keysym,
            scancode: None,
        } => {
            let mut m = vec![4u8, down as u8, 0, 0];
            m.extend_from_slice(&keysym.to_be_bytes());
            m
        }
        Outgoing::Pointer { mask, x, y } => {
            let mut m = vec![5u8, mask];
            m.extend_from_slice(&x.to_be_bytes());
            m.extend_from_slice(&y.to_be_bytes());
            m
        }
        Outgoing::RequestUpdate { incremental } => {
            let (w, h) = framebuffer_size;
            let mut m = vec![3u8, incremental as u8, 0, 0, 0, 0];
            m.extend_from_slice(&w.to_be_bytes());
            m.extend_from_slice(&h.to_be_bytes());
            m
        }
        Outgoing::Quit => return None,
    })
}

fn connect_with_retry(addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let start = Instant::now();
    loop {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
            Ok(stream) => return Ok(stream),
            Err(e) if start.elapsed() > timeout => return Err(e),
            Err(_) => thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn run_connection(
    addr: SocketAddr,
    timeout: Duration,
    shared: &Arc<VncShared>,
    tx: Sender<Outgoing>,
    rx: Receiver<Outgoing>,
) -> io::Result<()> {
    let mut stream = connect_with_retry(addr, timeout)?;
    stream.set_nodelay(true)?;
    let (width, height, name) = handshake(&mut stream)?;
    if let Ok(mut fb) = shared.framebuffer.lock() {
        fb.resize(width as u32, height as u32);
    }
    shared.set_status(VncStatus::Connected { name });

    // Schreib-Thread: Eingaben und Bild-Anfragen.
    let mut writer = stream.try_clone()?;
    let writer_shared = shared.clone();
    thread::Builder::new()
        .name("vnc-writer".into())
        .spawn(move || {
            while let Ok(message) = rx.recv() {
                let size = writer_shared
                    .framebuffer
                    .lock()
                    .map(|fb| (fb.width as u16, fb.height as u16))
                    .unwrap_or((0, 0));
                let Some(bytes) = encode(message, size) else {
                    let _ = writer.shutdown(Shutdown::Both);
                    break;
                };
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        })?;

    let _ = tx.send(Outgoing::RequestUpdate { incremental: false });
    let mut raw = Vec::new();
    loop {
        match read_u8(&mut stream)? {
            0 => {
                read_u8(&mut stream)?; // Padding
                let rects = read_u16(&mut stream)?;
                for _ in 0..rects {
                    read_rect(&mut stream, shared, &mut raw)?;
                }
                if let Ok(mut fb) = shared.framebuffer.lock() {
                    fb.version += 1;
                }
                // Nächstes (inkrementelles) Bild anfordern – der Server antwortet erst bei
                // Änderungen, das ist also keine Dauerschleife.
                let _ = tx.send(Outgoing::RequestUpdate { incremental: true });
            }
            1 => {
                // SetColourMapEntries (bei True Color nicht genutzt) überspringen.
                read_u8(&mut stream)?;
                let _first = read_u16(&mut stream)?;
                let count = read_u16(&mut stream)? as usize;
                let mut skip = vec![0u8; count * 6];
                stream.read_exact(&mut skip)?;
            }
            2 => {} // Bell
            3 => {
                let mut pad = [0u8; 3];
                stream.read_exact(&mut pad)?;
                let _clipboard = read_string(&mut stream)?;
            }
            other => return Err(protocol_error(format!("Unbekannte Server-Nachricht {other}"))),
        }
    }
}

fn read_rect(stream: &mut TcpStream, shared: &VncShared, raw: &mut Vec<u8>) -> io::Result<()> {
    let x = read_u16(stream)? as u32;
    let y = read_u16(stream)? as u32;
    let w = read_u16(stream)? as u32;
    let h = read_u16(stream)? as u32;
    let encoding = read_i32(stream)?;
    match encoding {
        ENCODING_RAW => {
            raw.resize((w * h * 4) as usize, 0);
            stream.read_exact(raw)?;
            let mut fb = shared
                .framebuffer
                .lock()
                .map_err(|_| protocol_error("Framebuffer gesperrt"))?;
            blit_bgrx(&mut fb, x, y, w, h, raw);
        }
        ENCODING_COPY_RECT => {
            let src_x = read_u16(stream)? as u32;
            let src_y = read_u16(stream)? as u32;
            let mut fb = shared
                .framebuffer
                .lock()
                .map_err(|_| protocol_error("Framebuffer gesperrt"))?;
            copy_rect(&mut fb, src_x, src_y, x, y, w, h);
        }
        ENCODING_DESKTOP_SIZE => {
            let mut fb = shared
                .framebuffer
                .lock()
                .map_err(|_| protocol_error("Framebuffer gesperrt"))?;
            fb.resize(w, h);
        }
        ENCODING_QEMU_EXT_KEY => {
            shared.ext_keys.store(true, Ordering::Relaxed);
        }
        other => return Err(protocol_error(format!("Unerwartete Kodierung {other}"))),
    }
    Ok(())
}

/// Kopiert Pixel im Server-Format (B, G, R, X) als RGBA in den Framebuffer.
fn blit_bgrx(fb: &mut FrameBuffer, x: u32, y: u32, w: u32, h: u32, data: &[u8]) {
    for row in 0..h {
        let dy = y + row;
        if dy >= fb.height {
            break;
        }
        for col in 0..w {
            let dx = x + col;
            if dx >= fb.width {
                break;
            }
            let src = ((row * w + col) * 4) as usize;
            let dst = ((dy * fb.width + dx) * 4) as usize;
            fb.pixels[dst] = data[src + 2];
            fb.pixels[dst + 1] = data[src + 1];
            fb.pixels[dst + 2] = data[src];
            fb.pixels[dst + 3] = 255;
        }
    }
}

fn copy_rect(fb: &mut FrameBuffer, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) {
    let (fw, fh) = (fb.width, fb.height);
    if sx + w > fw || sy + h > fh || dx + w > fw || dy + h > fh {
        return;
    }
    // Über einen Zwischenpuffer kopieren, da sich Quelle und Ziel überlappen können.
    let mut tmp = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let start = (((sy + row) * fw + sx) * 4) as usize;
        tmp.extend_from_slice(&fb.pixels[start..start + (w * 4) as usize]);
    }
    for row in 0..h {
        let start = (((dy + row) * fw + dx) * 4) as usize;
        let src = (row * w * 4) as usize;
        fb.pixels[start..start + (w * 4) as usize].copy_from_slice(&tmp[src..src + (w * 4) as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgrx_is_converted_to_rgba() {
        let mut fb = FrameBuffer::default();
        fb.resize(2, 1);
        blit_bgrx(&mut fb, 1, 0, 1, 1, &[10, 20, 30, 0]);
        assert_eq!(&fb.pixels[4..8], &[30, 20, 10, 255]);
    }

    #[test]
    fn copy_rect_handles_overlap() {
        let mut fb = FrameBuffer::default();
        fb.resize(3, 1);
        fb.pixels[0..4].copy_from_slice(&[1, 2, 3, 255]);
        fb.pixels[4..8].copy_from_slice(&[4, 5, 6, 255]);
        copy_rect(&mut fb, 0, 0, 1, 0, 2, 1);
        assert_eq!(&fb.pixels[4..8], &[1, 2, 3, 255]);
        assert_eq!(&fb.pixels[8..12], &[4, 5, 6, 255]);
    }

    #[test]
    fn key_messages_are_encoded() {
        let ext = encode(
            Outgoing::Key {
                down: true,
                keysym: 0x61,
                scancode: Some(0x1e),
            },
            (0, 0),
        )
        .unwrap();
        assert_eq!(ext, vec![255, 0, 0, 1, 0, 0, 0, 0x61, 0, 0, 0, 0x1e]);
        let plain = encode(
            Outgoing::Key {
                down: false,
                keysym: 0xff0d,
                scancode: None,
            },
            (0, 0),
        )
        .unwrap();
        assert_eq!(plain, vec![4, 0, 0, 0, 0, 0, 0xff, 0x0d]);
    }

    #[test]
    fn handshake_against_fake_server() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(b"RFB 003.008\n").unwrap();
            let mut v = [0u8; 12];
            s.read_exact(&mut v).unwrap();
            assert_eq!(&v, b"RFB 003.008\n");
            s.write_all(&[1, 1]).unwrap(); // ein Sicherheitstyp: None
            assert_eq!(read_u8(&mut s).unwrap(), 1);
            s.write_all(&0u32.to_be_bytes()).unwrap();
            assert_eq!(read_u8(&mut s).unwrap(), 1); // ClientInit
            let mut init = Vec::new();
            init.extend_from_slice(&640u16.to_be_bytes());
            init.extend_from_slice(&480u16.to_be_bytes());
            init.extend_from_slice(&[0u8; 16]);
            init.extend_from_slice(&4u32.to_be_bytes());
            init.extend_from_slice(b"Test");
            s.write_all(&init).unwrap();
            // SetPixelFormat (20 Byte) + SetEncodings (4 + 4 × 4 Byte) lesen und prüfen,
            // bevor die Verbindung geschlossen wird.
            let mut pixel_format = [0u8; 20];
            s.read_exact(&mut pixel_format).unwrap();
            assert_eq!(pixel_format[0], 0);
            assert_eq!(pixel_format[4], 32, "32 bpp angefordert");
            let mut encodings = [0u8; 20];
            s.read_exact(&mut encodings).unwrap();
            assert_eq!(encodings[0], 2);
            assert_eq!(u16::from_be_bytes([encodings[2], encodings[3]]), 4);
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        let (w, h, name) = handshake(&mut stream).unwrap();
        server.join().unwrap();
        assert_eq!((w, h, name.as_str()), (640, 480, "Test"));
    }
}
