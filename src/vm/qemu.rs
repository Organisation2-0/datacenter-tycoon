//! QEMU-Anbindung über `std::process::Command`: Programm finden, Headless-VM mit VNC starten,
//! Prozess überwachen und beenden.
//!
//! Suchreihenfolge für `qemu-system-x86_64`:
//! 1. Umgebungsvariable `DCT_QEMU` (voller Pfad zur EXE)
//! 2. Portabler Ordner `qemu/` neben dem Spiel bzw. im Arbeitsverzeichnis
//! 3. `PATH`
//! 4. Standard-Installationsorte (`C:\Program Files\qemu`, `/usr/bin`, Homebrew)

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(windows)]
const QEMU_EXE: &str = "qemu-system-x86_64.exe";
#[cfg(not(windows))]
const QEMU_EXE: &str = "qemu-system-x86_64";

/// Sucht eine QEMU-Installation.
pub fn find_qemu() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("DCT_QEMU").map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("qemu").join(QEMU_EXE));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("qemu").join(QEMU_EXE));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&paths).map(|p| p.join(QEMU_EXE)));
    }
    for dir in [
        r"C:\Program Files\qemu",
        r"C:\Program Files (x86)\qemu",
        "/usr/bin",
        "/usr/local/bin",
        "/opt/homebrew/bin",
    ] {
        candidates.push(Path::new(dir).join(QEMU_EXE));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Hardware-Ausstattung und Medium einer VM.
#[derive(Debug, Clone)]
pub struct VmConfig {
    pub iso: PathBuf,
    pub cores: u32,
    pub ram_mb: u32,
    /// Virtuelle Netzwerkkarte mit NAT ins Internet (nur, wenn im Spiel Netzwerk läuft).
    pub network: bool,
}

impl VmConfig {
    /// Kommandozeile für QEMU.
    pub fn args(&self, vnc_display: u16) -> Vec<String> {
        let mut args: Vec<String> = vec!["-name".into(), "Datacenter Tycoon VM".into()];
        // Hardware-Beschleunigung mit Rückfall auf reine Emulation (TCG).
        let accel: &[&str] = if cfg!(windows) {
            &["whpx", "tcg"]
        } else if cfg!(target_os = "macos") {
            &["hvf", "tcg"]
        } else {
            &["kvm", "tcg"]
        };
        if let Ok(custom) = std::env::var("DCT_VM_ACCEL") {
            args.extend(["-accel".into(), custom]);
        } else {
            for a in accel {
                args.extend(["-accel".into(), (*a).into()]);
            }
        }
        args.extend([
            "-m".into(),
            self.ram_mb.to_string(),
            "-smp".into(),
            self.cores.max(1).to_string(),
            "-cdrom".into(),
            self.iso.display().to_string(),
            "-boot".into(),
            "d".into(),
            "-vga".into(),
            "std".into(),
            // Absolutes Zeigegerät: der Mauszeiger im Spiel landet exakt an der gleichen Stelle.
            "-usb".into(),
            "-device".into(),
            "usb-tablet".into(),
            "-rtc".into(),
            "base=localtime".into(),
            "-display".into(),
            "none".into(),
            "-vnc".into(),
            format!("127.0.0.1:{vnc_display}"),
        ]);
        if self.network {
            args.extend(["-nic".into(), "user,model=e1000".into()]);
        } else {
            args.extend(["-nic".into(), "none".into()]);
        }
        args
    }
}

/// Laufender QEMU-Prozess.
pub struct QemuProcess {
    child: Child,
    pub vnc_addr: SocketAddr,
    /// Letzte Fehlermeldungen von QEMU (stderr).
    stderr: Arc<Mutex<String>>,
}

/// Erster freier VNC-Display (Port 5900 + n) im Bereich 40..99.
fn free_vnc_display() -> Option<u16> {
    (40..100).find(|n| TcpListener::bind((Ipv4Addr::LOCALHOST, 5900 + n)).is_ok())
}

impl QemuProcess {
    pub fn spawn(qemu: &Path, config: &VmConfig) -> Result<Self, String> {
        let display = free_vnc_display().ok_or("Kein freier VNC-Port gefunden")?;
        let mut command = Command::new(qemu);
        command
            .args(config.args(display))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Kein Konsolenfenster öffnen.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("QEMU konnte nicht gestartet werden: {e}"))?;

        // stderr im Hintergrund mitlesen (für Fehlermeldungen beim Absturz).
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(mut pipe) = child.stderr.take() {
            let log = stderr.clone();
            thread::Builder::new()
                .name("qemu-stderr".into())
                .spawn(move || {
                    let mut buf = [0u8; 1024];
                    while let Ok(n) = pipe.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        if let Ok(mut log) = log.lock() {
                            log.push_str(&String::from_utf8_lossy(&buf[..n]));
                            if log.len() > 8_192 {
                                let cut = log.len() - 4_096;
                                log.drain(..cut);
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }

        Ok(Self {
            child,
            vnc_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 5900 + display)),
            stderr,
        })
    }

    /// `Some(status)`, wenn QEMU beendet ist.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Letzte aussagekräftige Fehlerzeile (Warnungen werden übersprungen).
    pub fn last_error(&self) -> Option<String> {
        let log = self.stderr.lock().ok()?;
        log.lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.contains("warning:"))
            .map(|l| l.chars().take(160).collect())
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for QemuProcess {
    fn drop(&mut self) {
        // Nie eine VM verwaist zurücklassen.
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_contain_hardware_and_vnc() {
        let config = VmConfig {
            iso: PathBuf::from("test.iso"),
            cores: 4,
            ram_mb: 2048,
            network: false,
        };
        let args = config.args(42).join(" ");
        assert!(args.contains("-m 2048"));
        assert!(args.contains("-smp 4"));
        assert!(args.contains("-cdrom test.iso"));
        assert!(args.contains("-vnc 127.0.0.1:42"));
        assert!(args.contains("-nic none"));
    }
}
