# Neuen Build erzeugen, archivieren, als Auto-Update veroeffentlichen (und optional als GitHub-Release).
#
#   powershell -File tools\release.ps1 -Notes "Was ist neu?" [-Github] [-NoUpload]
#
# Die Version kommt aus Cargo.toml (vorher erhoehen!). Jeder Build landet in archive\<version>\:
#   datacenter-tycoon-<version>-windows.zip   fertige EXE
#   update\                                   signierte Update-Dateien (.gz + manifest.json)
#   INFO.txt                                  Version, Datum, Groesse, SHA-256, Notizen
# Zusaetzlich steht eine Zeile in archive\builds.csv. Der Ordner archive\ gehoert nicht ins Git-Repo.
param(
    [string]$Notes = "",
    [switch]$Github,
    [switch]$NoUpload
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = ((Get-Content Cargo.toml | Select-String '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value)
$target = Join-Path $env:TEMP "dct-rel"
$key = Join-Path $env:USERPROFILE ".dct\update-signing.key"
$archive = Join-Path $root "archive\$version"
if (Test-Path $archive) { throw "Version $version ist schon archiviert ($archive). Erst die Version in Cargo.toml erhoehen." }
if (-not (Test-Path $key)) { throw "Signaturschluessel fehlt: $key" }

Write-Host "Baue Version $version ..."
cargo build --release --target-dir $target -p datacenter_tycoon
if ($LASTEXITCODE -ne 0) { throw "Build fehlgeschlagen" }
cargo build --release --target-dir $target --manifest-path (Join-Path $root "server\Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Server-Build fehlgeschlagen" }
$exe = Join-Path $target "release\datacenter_tycoon.exe"
$tool = Join-Path $target "release\datacenter_server.exe"

New-Item -ItemType Directory -Force -Path $archive | Out-Null
$zip = Join-Path $archive "datacenter-tycoon-$version-windows.zip"
Compress-Archive -Path $exe -DestinationPath $zip -Force
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
$size = (Get-Item $exe).Length

& $tool publish $key windows $exe $version (Join-Path $archive "update") $Notes
if ($LASTEXITCODE -ne 0) { throw "Veroeffentlichen (Signieren) fehlgeschlagen" }

@(
    "Datacenter Tycoon $version",
    "Datum:   $(Get-Date -Format 'yyyy-MM-dd HH:mm')",
    "Groesse: $size Bytes",
    "SHA-256: $hash",
    "Notizen: $Notes"
) | Set-Content -Encoding utf8 (Join-Path $archive "INFO.txt")
$csv = Join-Path $root "archive\builds.csv"
if (-not (Test-Path $csv)) { "version;datum;sha256;bytes;notizen" | Set-Content -Encoding utf8 $csv }
"$version;$(Get-Date -Format 'yyyy-MM-dd');$hash;$size;$($Notes -replace ';', ',')" | Add-Content -Encoding utf8 $csv

if (-not $NoUpload) {
    # Zugangsdaten stehen nicht im Repository: tools/release.local.ps1 (ignoriert) setzt $server und $sshPort.
    . (Join-Path $PSScriptRoot "release.local.ps1")
    $dir = Join-Path $archive "update\windows"
    Get-ChildItem $dir -Filter *.gz | ForEach-Object { scp -P $sshPort $_.FullName "${server}:dct-server/updates/windows/" }
    scp -P $sshPort (Join-Path $dir "manifest.json") "${server}:dct-server/updates/windows/"
    ssh -p $sshPort $server 'chmod 600 ~/dct-server/updates/windows/*'
    Write-Host "Update $version liegt auf dem Server."
}

if ($Github) {
    $parts = $version.Split('.')
    $tag = if ($parts[2] -eq "0") { "v$($parts[0]).$($parts[1])" } else { "v$version" }
    gh release create $tag $zip --repo Organisation2-0/datacenter-tycoon --title "Datacenter Tycoon $($tag.TrimStart('v'))" --notes $Notes
}
Write-Host "Fertig: $archive"
