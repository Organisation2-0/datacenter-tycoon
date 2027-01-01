//! Windows: bindet das DcT-Logo als Programm-Symbol und die Versionsangaben in die EXE ein.

fn main() {
    println!("cargo:rerun-if-changed=assets/branding/dct.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/branding/dct.ico");
        res.set("ProductName", "Datacenter Tycoon");
        res.set("FileDescription", "Datacenter Tycoon");
        res.set("InternalName", "datacenter_tycoon");
        res.set("OriginalFilename", "datacenter_tycoon.exe");
        if let Err(e) = res.compile() {
            // Ohne Ressourcen-Compiler (rc.exe) baut das Spiel trotzdem – nur ohne Symbol.
            println!("cargo:warning=Programm-Symbol konnte nicht eingebettet werden: {e}");
        }
    }
}
