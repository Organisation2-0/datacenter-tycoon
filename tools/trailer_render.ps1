# Trailer ohne Bildaussetzer aufnehmen: 1440p, 60 fps, mit Song (nur fuer den Entwickler).
#
#   powershell -File tools\trailer_render.ps1                      # ganzer Trailer -> trailer-1440p60.mp4
#   powershell -File tools\trailer_render.ps1 -Seconds 10          # nur die ersten 10 s (zum Ausprobieren)
#   powershell -File tools\trailer_render.ps1 -Out D:\trailer.mp4 -Audio "D:\song.m4a"
#
# Anders als OBS nimmt das Programm nicht den Bildschirm auf: Das Spiel rechnet jedes Bild in Ruhe
# (so lange es eben dauert, mit Raytracing) und reicht es direkt an den Encoder weiter. Deshalb
# gibt es keine Frame-Drops, egal wie langsam die Grafikkarte ist. Pro Videobild werden 4 Teilbilder
# gerechnet und gemittelt (-Substeps/-Blend): das glaettet das Raytracing-Rauschen und gibt eine
# natuerliche Bewegungsunschaerfe.
#
# Dauer: grob 10-30 Minuten fuer 74 s Video (je nach Grafikkarte). Waehrend der Aufnahme das Fenster
# nicht verdecken/verschieben und nichts anderes auf der Grafikkarte laufen lassen.
# Das Fenster wird 2560x1440 gross (unten/rechts ueber den Rand, falls der Bildschirm kleiner ist; dann
# steht am Ende eine Warnung mit der tatsaechlichen Groesse). Es wird nichts in Spielstaende geschrieben.
#
# Beim ersten Start wird ein kleiner Python-Ordner fuer den Encoder eingerichtet
# (%USERPROFILE%\.dct\encoder-venv, Pakete "av" und "numpy"; braucht Python 3 und Internet).
param(
    [string]$Out = "",
    [string]$Audio = "",
    [int]$Fps = 60,
    [int]$Width = 2560,
    [int]$Height = 1440,
    [int]$Substeps = 4,
    [int]$Blend = 4,
    [double]$Seconds = 0,
    [ValidateSet("auto", "av1", "h264", "cpu")][string]$Codec = "auto",
    [string]$Exe = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Out) { $Out = Join-Path $root "trailer-${Height}p${Fps}.mp4" }
$Out = [System.IO.Path]::GetFullPath($Out)

# --- Spiel-EXE -------------------------------------------------------------------------------------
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

# --- Song ------------------------------------------------------------------------------------------
if (-not $Audio) {
    $found = Get-ChildItem (Join-Path $env:USERPROFILE "Downloads") -Filter "*High-Impact*.m4a" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($found) { $Audio = $found.FullName }
}
if ($Audio -and -not (Test-Path $Audio)) { throw "Song nicht gefunden: $Audio" }
if (-not $Audio) { Write-Warning "Kein Song angegeben (-Audio) - das Video wird ohne Ton erzeugt." }

# --- Python-Umgebung fuer den Encoder ----------------------------------------------------------------
$venv = Join-Path $env:USERPROFILE ".dct\encoder-venv"
$py = Join-Path $venv "Scripts\python.exe"
if (-not (Test-Path $py)) {
    Write-Host "Richte den Encoder ein (einmalig) ..."
    $system = (Get-Command python -ErrorAction SilentlyContinue)
    if (-not $system) { throw "Python 3 nicht gefunden (python.org oder Microsoft Store)." }
    & $system.Source -m venv $venv
    & $py -m pip install --quiet av numpy
    if ($LASTEXITCODE -ne 0) { throw "Pakete 'av' und 'numpy' konnten nicht installiert werden." }
}

# --- Aufnahme ----------------------------------------------------------------------------------------
$env:DCT_TRAILER = "render"
$env:DCT_TRAILER_OUT = $Out
$env:DCT_TRAILER_PY = $py
$env:DCT_TRAILER_ENCODER = Join-Path $root "tools\trailer_encode.py"
$env:DCT_TRAILER_AUDIO = $Audio
$env:DCT_TRAILER_FPS = "$Fps"
$env:DCT_TRAILER_W = "$Width"
$env:DCT_TRAILER_H = "$Height"
$env:DCT_TRAILER_SUBSTEPS = "$Substeps"
$env:DCT_TRAILER_BLEND = "$Blend"
$env:DCT_TRAILER_CODEC = $Codec
if ($Seconds -gt 0) { $env:DCT_TRAILER_SECONDS = "$Seconds".Replace(",", ".") }
Write-Host "Aufnahme: ${Width}x${Height} @ $Fps fps -> $Out"
Write-Host "Das Spielfenster bleibt zuerst schwarz (Laden). Fortschritt steht im Log darunter."
Set-Location $root
$started = Get-Date
& $Exe
$minutes = [math]::Round(((Get-Date) - $started).TotalMinutes, 1)
if (Test-Path $Out) {
    $size = [math]::Round((Get-Item $Out).Length / 1MB, 1)
    Write-Host "Fertig nach $minutes min: $Out ($size MB)"
} else {
    Write-Warning "Es ist keine Datei entstanden - siehe Meldungen oben."
}
