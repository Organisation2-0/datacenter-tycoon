# Datacenter Tycoon

3D-Tycoon- und Hardware-Bausimulation in Rust mit [Bevy](https://bevyengine.org) 0.20 und Raytracing (Bevy Solari).
Aktuelle Version: **1.3.2**

Vom rostigen Keller zum eigenen Rechenzentrum: Hardware kaufen, gebraucht handeln, Server und Racks bauen, Kabel verlegen, Aufträge erfüllen – und dabei Strom, Hitze und Verschleiß im Griff behalten.

## Features

**Spielmodi**
- **Tycoon:** Start im Keller, dann Ausbau über zwei Zwischenstufen (Serverraum, Lagerhalle) bis zum großen Rechenzentrum. Geld, Aufträge, Upgrades, Stromkosten, Wartung.
- **Free-Build:** Alles frei zusammenbauen, ohne Geldsorgen.

**Hardware und Simulation**
- Prozedural erzeugte Server, Racks, GPUs, Boards, Netzteile und Kabel mit PBR-Materialien und Verschleiß.
- Wärme, Stromverbrauch und Ausfälle: GPUs altern und können ausfallen. Defekte GPUs melden sich per HUD-Hinweis und blinkender roter LED am Gehäuse.
- Gebrauchtmarkt (Kleinanzeigen-Tribut), Verkauf, Reparatur im Inventar.
- Benchmark im Spiel (`N`) sowie ein **PC-Benchmark** für den echten Rechner.
- Tutorial, Fotomodus, Hintergrundmusik (frei) und Credits.

**Mehrspieler und Konten**
- **Rechenzentrum-Rennen** und **Koop** (gemeinsame Kasse, bis 4 Spieler), per LAN-Suche oder über den Server (P2P).
- **Konten nur über Google-Anmeldung**; Spielername und Statistiken im Profil.
- **5 Spielstand-Slots** pro Spieler; ein Schnappschuss des zuletzt gespielten Standes wird hochgeladen und kann von anderen **nur angesehen** werden („Anschauen“ im Spielerprofil).
- **Admin-Fenster** (nur für Admin-Konten): Spieler verwarnen, sperren (Stunden/Tage/dauerhaft), umbenennen, Spielstand entfernen, Konto löschen.
- Discord-Status (optional) und signiertes Auto-Update.

## Bauen und starten

```
cargo run --release
cargo test --release --workspace
```

Windows und Linux; eine GPU mit Vulkan/DX12 wird empfohlen, für Raytracing eine RT-fähige Karte.
Die Server-Adresse ist fest eingebaut.

## Steuerung (Auszug)

| Taste | Aktion |
|---|---|
| `M` | Kleinanzeigen-Marktplatz |
| `N` | Benchmark |
| `Esc` | Menü / Fenster schließen |

Alle weiteren Bedienhinweise erklärt das Tutorial im Spiel.

## Server

Der Konto-, Lobby- und Update-Server wird ausschließlich vom Autor betrieben. Das Spiel verbindet sich fest mit diesem Server; ein eigener Betrieb ist nicht vorgesehen und nicht erlaubt.

## Werkzeuge

| Datei | Zweck |
|---|---|
| `tools/release.ps1` | Release bauen, archivieren und signieren (nur für den Betreiber) |
| `tools/trailer.ps1` | Trailer-Aufnahme in Zeitlupe (0,25×) für den Videoschnitt |
| `tools/trailer_render.ps1`, `tools/trailer_encode.py` | Offline-Renderer für 1440p60 ohne Frame-Drops, Encoding per Intel QuickSync (AV1) |
| `tools/make_logo.py` | Erzeugt das DcT-Logo (PNG, ICO, Roh-RGBA) aus gezeichneten Formen |

Das Logo dient als EXE-Symbol (`build.rs`) und erscheint oben rechts im Hauptmenü.

## Discord-Status (Rich Presence)

Das Spiel kann in Discord anzeigen, was du gerade spielst (Einstellungen → Spiel → „Discord-Status anzeigen“). Einmalig einrichten:

1. Im [Discord Developer Portal](https://discord.com/developers/applications) eine Anwendung „Datacenter Tycoon“ anlegen.
2. Die **Application ID** in `src/discord_app_id.txt` eintragen und das Spiel neu bauen (ohne ID bleibt die Funktion aus).
3. Unter *Rich Presence → Art Assets* das Bild `assets/branding/dct-logo-1024.png` als `dct_logo` hochladen.

## Projektaufbau

| Ordner | Inhalt |
|---|---|
| `src/` | Das Spiel (`core/` Simulation, `building/` Bauen, `procedural/` Grafik, `ui/` Oberfläche, `multiplayer/`, `vm/`) |
| `proto/` | Gemeinsames Drahtformat von Spiel und Server |
| `server/` | Konto-/Lobby-Server (nicht zum Betrieb durch Dritte gedacht) |
| `assets/` | Logo und Branding |
| `tools/` | Release-, Trailer- und Logo-Skripte |

## Hinweis

Reale Hardware-Namen und Marken gehören ihren jeweiligen Inhabern; das Spiel steht in keiner Verbindung zu ihnen.
Die Kleinanzeigen-Anlehnung ist ein Tribut ohne Logo und ohne Verbindung zum Original.
