# Compila el release de la línea Rust/Tauri: frontend (vite) + exe con el
# dist embebido. El instalador NSIS solo sale con el CLI de Tauri instalado
# (cargo install tauri-cli --locked): sin él, el artefacto es el exe pelado.
$ErrorActionPreference = 'Stop'
$projectRoot = Resolve-Path (Join-Path $PSScriptRoot '..\..') | Select-Object -ExpandProperty Path
Set-Location $projectRoot

# Las seis versiones en orden (check-versions es la puerta 6).
& (Join-Path $PSScriptRoot '..\check-versions.ps1')
if ($LASTEXITCODE -ne 0) { throw 'check-versions.ps1 fallo: alinea las seis versiones antes de publicar.' }

# --- Frontend ---
Push-Location (Join-Path $projectRoot 'frontend')
npm run build
if ($LASTEXITCODE -ne 0) { throw 'npm run build fallo.' }
Pop-Location

# --- Exe con el dist embebido (custom-protocol en release) ---
cargo build --release -p estarus-tauri --features custom-protocol
if ($LASTEXITCODE -ne 0) { throw 'cargo build --release fallo.' }

$exe = Join-Path $projectRoot 'target\release\estarus-tauri.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "No salio el exe: $exe" }

# --- Instalador (NSIS via tauri-cli, si esta) ---
$tauriCli = Get-Command 'cargo-tauri' -ErrorAction SilentlyContinue
if ($tauriCli) {
    Write-Host 'tauri-cli detectado: generando el bundle NSIS firmado (minisign para el updater)...'
    # La clave del updater (el artefacto sale con su .sig al lado).
    $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -LiteralPath (Join-Path $projectRoot 'release\keys\updater.key') -Raw).Trim()
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
    cargo tauri build --no-bundle
    cargo tauri build --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw 'cargo tauri build fallo.' }
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
    $setup = Get-ChildItem -LiteralPath (Join-Path $projectRoot 'target\release\bundle\nsis') -Filter '*.exe' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($setup) {
        $outDir = Join-Path $projectRoot 'release\stable'
        New-Item -ItemType Directory -Force -Path $outDir | Out-Null
        Copy-Item -LiteralPath $setup.FullName -Destination (Join-Path $outDir 'Estarus-Setup.exe') -Force
        Write-Host "Instalador NSIS copiado a release\stable\Estarus-Setup.exe"
    } else {
        Write-Warning 'El bundle NSIS no salio: queda el exe pelado como artefacto.'
    }
} else {
    Write-Warning 'Sin tauri-cli (cargo install tauri-cli --locked): el artefacto es el exe pelado, no hay instalador NSIS.'
}

Write-Host "build-release OK: $exe"
