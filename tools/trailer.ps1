# Trailer-Aufnahme (nur fuer den Entwickler).
#
#   powershell -File tools\trailer.ps1                 # aufnehmen (Zeitlupe 0,25x, Raytracing Ultra)
#   powershell -File tools\trailer.ps1 -Mode preview   # pro Einstellung ein Standbild -> trailer-preview\
#   powershell -File tools\trailer.ps1 -Mode motion    # Standbilder mitten in der Fahrt -> trailer-motion\
#   powershell -File tools\trailer.ps1 -Shots 7,9      # Vorschau nur fuer bestimmte Einstellungen
#   powershell -File tools\trailer.ps1 -Speed 0.5      # anderes Tempo (Standard 0.25)
#
# Ablauf der Aufnahme:
#   1. Aufnahmeprogramm (OBS o. ae.) vorbereiten, Spielfenster aufnehmen, Bildrate moeglichst hoch.
#   2. Skript starten. Das Fenster bleibt schwarz, bis die Fahrt beginnt (ca. 10-20 s Ladezeit);
#      zwischen den vier Kapiteln wird es kurz schwarz (dort im Schnitt trennen).
#   3. Das Spiel beendet sich nach dem Schlusstitel selbst.
#   4. Im Schnittprogramm: Video auf 400 % (x4) beschleunigen, Song "High-Impact" (84 s) darunterlegen.
#      Das fertige Video ist ca. 74 s lang; der Song beginnt bei 0:00 (Schlag bei 0:00,5).
#
# Songtakt (aus dem Song gemessen): Schlag bei 8,55 s + n x 3,22 s. Die Schnitte liegen darauf:
#   0:00 Keller-Intro | 0:08,5 Keller | 0:21,5 Serverraum | 0:28 Lagerhalle | 0:37,4 DROP - Datacenter-Halle
#   0:70,6 Abblende, 0:71-0:74 Titel "DATACENTER TYCOON / Organisation 2.0".
#
# Es wird nichts gespeichert oder hochgeladen (Spielstaende und Profil bleiben unberuehrt),
# die Hintergrundmusik des Spiels ist aus. Raytracing muss in den Grafik-Optionen auf "An" stehen
# (graphics.cfg neben der EXE: raytracing=On).
param(
    [ValidateSet("record", "preview", "motion")][string]$Mode = "record",
    [double]$Speed = 0.25,
    [int[]]$Shots = @(),
    [string]$Exe = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $candidates = @(
        (Join-Path $env:TEMP "dct-rel\release\datacenter_tycoon.exe"),
        (Join-Path $root "target\release\datacenter_tycoon.exe")
    ) | Where-Object { Test-Path $_ }
    if (-not $candidates) { throw "Keine gebaute EXE gefunden (cargo build --release) - oder -Exe angeben." }
    $Exe = ($candidates | Sort-Object { (Get-Item $_).LastWriteTime } -Descending | Select-Object -First 1)
}
$cfg = Join-Path (Split-Path -Parent $Exe) "graphics.cfg"
if ((Test-Path $cfg) -and ((Get-Content $cfg) -match "^raytracing=Off")) {
    Write-Warning "In $cfg steht raytracing=Off - fuer den Trailer auf On stellen."
}
$env:DCT_TRAILER = if ($Mode -eq "record") { "1" } else { $Mode }
$env:DCT_TRAILER_SPEED = "$Speed".Replace(",", ".")
if ($Shots.Count -gt 0) { $env:DCT_TRAILER_SHOTS = ($Shots -join ",") }
Write-Host "Starte $Exe  (Modus: $Mode, Tempo: $Speed)"
Set-Location $root
& $Exe
