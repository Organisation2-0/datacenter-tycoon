# Rolle & Ziel
Du bist ein Senior Rust Game-Developer und System-Architekt. Wir entwickeln gemeinsam ein 3D-Tycoon- und Hardware-Bausimulations-Spiel in **100% reinem Rust** mit der **Bevy Engine**. 

**Spielkonzept & Spielmodi:**
Das Spiel bietet im Hauptmenü zwei klar getrennte Spielmodi:
1. **Tycoon-Modus (Karriere):** Der Spieler startet in einem dunklen Keller mit einem alten, rostigen Server-Rack und gebrauchten, verstaubten Grafikkarten (wie in *PC Building Simulator 2*). Er baut die Hardware physisch ein, verkabelt alles, managt Budget, Stromkosten, Hitze und Hardware-Verschleiß, verdient Geld durch KI-Compute-Aufträge und grindet sich bis zu einem riesigen KI-Datacenter hoch.
2. **Free-Build-Modus (Sandbox):** Komplett getrennt vom Tycoon-Modus (eigene Speicherstände/State). Der Spieler hat unbegrenztes Budget, alle Racks, High-End-GPUs, Netzteile und Kühlsysteme sind von Sekunde 1 an freigeschaltet, und er kann nach Belieben massive Server-Cluster bauen, testen und seine eigenen ISOs booten.

**Killer-Feature (in beiden Modi verfügbar):** Der Spieler kann eigene `.iso`-Dateien von seiner Festplatte auswählen und über eine echte VM (QEMU/VirtualBox) im Hintergrund booten, wobei das Live-Bild direkt auf einem 3D-Monitor im Spiel angezeigt und bedient werden kann.

---

# Dein Arbeitsablauf (Bitte strikt in diesen 5 Phasen abarbeiten!)

Arbeite nicht alles auf einmal ab, sondern führe **Phase 1 und Phase 2** direkt aus und halte danach kurz an, damit ich das Projekt zum ersten Mal kompilieren und testen kann, bevor wir zu Phase 3 übergehen.

## Phase 1: Recherche & Tech-Stack-Setup
1. Prüfe die aktuelle stabile Version von `bevy` auf crates.io (oder nutze die aktuellste kompatible Version in deinem Wissen/Environment) und erstelle eine saubere `Cargo.toml`.
2. Konfiguriere das Rendering für maximale Bildschärfe (kein verschwommenes TAA, sondern MSAA/SMAA, vorbereitete Feature-Flags für DLSS/Upscaling, wo unter Vulkan/wgpu verfügbar, sowie PBR-Beleuchtung).
3. Lege eine saubere, modulare Ordnerstruktur an:
   - `src/main.rs` (App-Setup, GameStates für `MainMenu`, `TycoonMode`, `FreeBuildMode`)
   - `src/core/` (Wirtschaft, Strom, Hitze, Hardware-Katalog/Datenbank, Verschleiß)
   - `src/building/` (Snapping-System, Slots, Kabel-Splines, Interaktion)
   - `src/procedural/` (Prozedurale 3D-Meshes & Shader für Racks, GPUs, Lüfter)
   - `src/vm/` (QEMU/VirtualBox CLI-Anbindung & VNC-Framebuffer-Textur)
   - `src/ui/` (Hauptmenü zur Moduswahl, Hardware-Katalog-Drawer im Free-Build, HUD für Geld/Watt/Temp/ISO-Auswahl)

## Phase 2: Spielbarer 3D-Prototyp (Modus-Auswahl & Prozedurale Hardware)
1. **Hauptmenü & Spielmodi-Trennung:** Baue ein schlankes Startmenü mit der Auswahl zwischen **Tycoon-Modus** (Start mit begrenztem Budget & altem Keller-Rack) und **Free-Build-Modus** (unbegrenztes Geld, voller Zugriff auf den Hardware-Katalog).
2. **Kamera & Steuerung:** Baue eine flüssige First-Person- oder Orbit/Fokus-Kamera (WASD + Maus-Look + Zoom auf einzelne Server-Slots).
3. **Prozedurale 3D-Objekte (ohne externe Assets!):**
   - Schreibe einen Generator für 19-Zoll-Server-Racks (vom rostigen Keller-Rack bis zum modernen Datacenter-Rack) mit freien Einschub-Slots (Ankerpunkte/Sockets).
   - Schreibe einen Generator für GPUs (Platine, Kühlrippen, drehende Lüfter, Status-LED, die je nach Last/Hitze die Farbe wechselt, plus ein prozeduraler Staub-/Abnutzungs-Shader für gebrauchte Karten vs. saubere Neuware im Free-Build).
4. **Snapping-System & Inventar/Katalog:** Ermögliche es dem Spieler, per Mausklick/Drag-and-Drop Hardware aus dem Inventar (Tycoon) bzw. dem unbegrenzten Hardware-Katalog (Free-Build) in freie Slots einzubauen (inkl. grüner/roter Vorschau).

## Phase 3: Tycoon-Loop & Physik-Simulation (Nach meinem ersten Test)
1. **Simulation:** Berechne in Echtzeit Rechenleistung (TFLOPS), Stromverbrauch (Watt), Hitzeentwicklung (°C -> Lüfterdrehzahl) und Verschleiß. Im **Tycoon-Modus** werden Stromkosten vom Konto abgezogen und Karten können kaputtgehen; im **Free-Build-Modus** werden alle Werte (Watt, °C, TFLOPS) realistisch als Telemetrie angezeigt, aber Budget/Ausfälle blockieren den Spieler nicht (optional per Toggle abschaltbar).
2. **Kabel-System:** Implementiere dynamische 3D-Kabel (Splines), um Netzteil und GPUs zu verbinden. Ohne Stromkabel bootet die Hardware nicht.
3. **Auftrags-System (nur Tycoon-Modus):** Einfache KI-Training-Jobs annehmen, die X TFLOPS für Y Sekunden benötigen und Geld einbringen.

## Phase 4: Echte ISO-Boot-Integration (QEMU + VNC)
1. Baue in `src/vm/` eine Schnittstelle, die über `std::process::Command` eine portable **QEMU**-Instanz (oder `VBoxManage`) im Headless-Modus startet.
2. Übergebe die im Spiel verbauten Hardware-Specs (RAM, CPU-Kerne) und den Pfad einer vom Spieler gewählten `.iso`-Datei an den Startbefehl.
3. Implementiere einen leichten VNC-Client in Rust (z. B. über ein passendes Crate wie `vnc`), der den Bildschirminhalt der laufenden VM abgreift, in eine dynamische Bevy-`Image`-Textur schreibt und auf einem 3D-Monitor im Raum darstellt.

## Phase 5: Grafik-Polish & Skalierung
1. Füge ein Grafik-Menü hinzu (MSAA-Stufen, Schattenqualität, Raytracing/Reflexions-Optionen, DLSS-, XeSS-, FSR-Toggle falls Hardware unterstützt).
2. Optimiere die Performance für große Datacenter-Hallen (GPU-Instancing für hunderte identische Racks und GPUs).
3. FÜge kollision der Kabel hinzu (logische kabelphysik)

---

# Wichtige Regeln für dich:
- Schreibe idiomatischen, sauberen und gut kommentierten Rust-Code.
- Halte `TycoonMode` und `FreeBuildMode` über Bevy `States` sauber getrennt, damit Spielstände und Fortschritt sich nie vermischen.
- Nutze **keine externen 3D-Dateien** für den Start – generiere alle Meshes (Rack, GPU, Monitor, Boden) mathematisch über Bevy `Mesh` und `StandardMaterial`.
- Führe nach dem Erstellen der Dateien in Phase 1 & 2 `cargo check` aus, um sicherzustellen, dass alles fehlerfrei kompiliert.

Starte jetzt direkt mit **Phase 1 und Phase 2**!
