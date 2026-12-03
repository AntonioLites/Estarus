# Publica la version de la línea Rust/Tauri en el repo principal (todo en
# uno: código + releases con el instalador y el latest.json del updater).
#
# 1) Compila todo (build-release.ps1) salvo -SkipBuild.
# 2) Escribe el latest.json del updater oficial (minisign del instalador dentro)
#    (o del exe pelado si no hay instalador), y lo FIRMA con el bin
#    sign-manifest del workspace (ed25519; la clave publica viaja embebida en
#    el cliente — sin firma el release queda invisible para el actualizador).
# 3) Sube release + assets con la API REST de GitHub. Token: -Token > GH_TOKEN
#    > almacen de credenciales de git (github.com).
#
# Prerequisito del repo del canal: PUBLICO y main con al menos un commit.
param(
    [string]$ChannelRepo = 'AntonioLites/Estarus',
    [string]$Token = '',
    [string]$Tag = '',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$projectRoot = Resolve-Path (Join-Path $PSScriptRoot '..\..') | Select-Object -ExpandProperty Path

# --- Token ---
if (-not $Token) { $Token = $env:GH_TOKEN }
if (-not $Token) {
    $env:GCM_INTERACTIVE = 'Never'
    $env:GIT_TERMINAL_PROMPT = '0'
    $lines = @('protocol=https', 'host=github.com', '') | & git credential fill 2>$null
    $line = $lines | Where-Object { $_ -like 'password=*' } | Select-Object -First 1
    if ($line) { $Token = $line.Substring(9).Trim() }
}
if (-not $Token) { throw 'Sin token: pasa -Token, define GH_TOKEN, o ten la cuenta de GitHub en el almacen de credenciales de git.' }

# --- Pipeline completo ---
if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'build-release.ps1')
    if ($LASTEXITCODE -ne 0) { throw "build-release.ps1 fallo (codigo $LASTEXITCODE)." }
}

# --- Version (del Cargo.toml del workspace) y tag ---
$cargoToml = Get-Content -LiteralPath (Join-Path $projectRoot 'Cargo.toml') -Raw -Encoding UTF8
$version = ([regex]::Match($cargoToml, '(?m)^version = "([^"]+)"')).Groups[1].Value.Trim()
if (-not $version) { throw 'No se pudo leer la version del Cargo.toml del workspace.' }
if (-not $Tag) { $Tag = "v$version" }

# --- Artefacto: el Setup si existe; si no, el exe pelado ---
$setup = Get-ChildItem -LiteralPath (Join-Path $projectRoot 'release\stable') -Filter 'Estarus-Setup.exe' -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
$exe = Join-Path $projectRoot 'target\release\estarus-tauri.exe'
# El asset SIEMPRE con nombre fijo «Estarus-Setup.exe» (sin versión, como
# VS Code/Codex): la URL de descarga directa es estable entre releases y la
# versión viaja en el tag y en el manifiesto firmado.
if ($setup) { $artifact = $setup.FullName; $artifactName = 'Estarus-Setup.exe' }
elseif (Test-Path -LiteralPath $exe) { $artifact = $exe; $artifactName = 'Estarus.exe' }
else { throw "No hay instalador en release\stable ni exe en target\release (con -SkipBuild, comprueba que existen)." }

# --- El manifiesto del updater oficial (latest.json, minisign) ---
# El plugin de Tauri lo descarga de .../releases/latest/download/latest.json,
# verifica la firma minisign del INSTALADOR (no de un payload suelto) y lo
# ejecuta en modo silencioso; despues la app se relanza sola.
$sha = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
$installerUrl = "https://github.com/$ChannelRepo/releases/download/$Tag/$artifactName"
$notes = "Estarus $Tag (linea Rust/Tauri).`n`nTaller con lazo nativo, chat, biblioteca, automatizaciones, conexiones SSH/GitHub y plan."
$sigPath = Join-Path $projectRoot "target\release\bundle\nsis\Estarus_${version}_x64-setup.exe.sig"
if (-not (Test-Path -LiteralPath $sigPath)) {
    $candidates = Get-ChildItem -LiteralPath (Join-Path $projectRoot 'target\release\bundle\nsis') -Filter '*.sig' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($candidates) { $sigPath = $candidates.FullName } else { throw 'No hay firma del updater (.sig): compila con createUpdaterArtifacts y TAURI_SIGNING_PRIVATE_KEY_PATH.' }
}
$signature = (Get-Content -LiteralPath $sigPath -Raw).Trim()
$pubDate = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssK')
$latest = [ordered]@{
    version   = $version
    notes     = $notes
    pub_date  = $pubDate
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
            signature = $signature
            url       = $installerUrl
        }
    }
}
# Copia de trabajo en TEMP, sin BOM (el plugin usa serde_json).
$latestPath = Join-Path $env:TEMP ("estarus-latest-$Tag.json")
[System.IO.File]::WriteAllText($latestPath, ($latest | ConvertTo-Json -Depth 5), (New-Object System.Text.UTF8Encoding($false)))
Write-Host 'latest.json generado (minisign del instalador dentro).'

$headers = @{ Authorization = "Bearer $Token" }
Write-Host "Canal: $ChannelRepo - tag: $Tag - artefacto: $artifactName"

# --- 1) ¿Existe ya el release? Reintenta assets a medias ---
$releaseApi = "https://api.github.com/repos/$ChannelRepo/releases"
$release = $null
try { $release = Invoke-RestMethod -Method Get -Uri "$releaseApi/tags/$Tag" -Headers $headers }
catch {
    $code = $null
    if ($_.Exception.Response) { $code = [int]$_.Exception.Response.StatusCode }
    if ("$code" -ne '404') { throw }
}
if ($release) {
    $haveAssets = @($release.assets | ForEach-Object { $_.name })
    if ($haveAssets -contains 'latest.json' -and $haveAssets -contains $artifactName) {
        Write-Host "El release para $Tag ya esta completo: nada que publicar."
        exit 0
    }
    Write-Host 'El release existe pero le faltan assets (intento anterior a medias): se reintentan.'
} else {
    # --- 2) Crear el release (sin target_commitish: GitHub usa la rama por
    #        defecto del canal, que es 'main' — el repo del código es otro) ---
    $relBody = @{ tag_name = $Tag; name = "Estarus $Tag"; body = $notes; draft = $false; prerelease = $false } | ConvertTo-Json -Compress
    try {
        $release = Invoke-RestMethod -Method Post -Uri $releaseApi -Headers $headers -Body $relBody -ContentType 'application/json'
    } catch {
        throw "No se pudo crear el release. Comprueba: (1) permiso repo del token, (2) que el repo del canal existe y es PUBLICO, (3) que la rama $branch tiene commits."
    }
}

# --- 3) Subir los assets. El manifiesto va SIEMPRE con el nombre fijo
#        'update-manifest.json' (la URL del canal es .../latest/download/
#        update-manifest.json); el instalador, con el suyo.
$uploadBase = $release.upload_url.Split('{')[0]
$assets = @(
    @{ Path = $latestPath; Name = 'latest.json' },
    @{ Path = $artifact; Name = $artifactName }
)
foreach ($asset in $assets) {
    $assetBytes = [System.IO.File]::ReadAllBytes($asset.Path)
    try {
        Invoke-RestMethod -Method Post -Uri "$uploadBase`?name=$($asset.Name)" -Headers $headers -Body $assetBytes -ContentType 'application/octet-stream' | Out-Null
        Write-Host "Subido: $($asset.Name)"
    } catch {
        Write-Warning "No se pudo subir $($asset.Name) (¿ya estaba?): $($_.Exception.Message)"
    }
}
Write-Host "Publicado Estarus $Tag en $ChannelRepo."
