# Comprueba los seis sitios de versión de la llinia Rust.
# Salida: "check-versions OK: todos en X" o la llista de desaxustes.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

function Get-JsonVersion($path) {
  # regex en cuenta de ConvertFrom-Json (PS 5.1 tropieza con "$schema")
  $txt = Get-Content -Raw -LiteralPath $path
  [regex]::Match($txt, '"version"\s*:\s*"([^"]+)"').Groups[1].Value
}

$sites = @{}
$sites['Cargo.toml'] = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$sites['tauri.conf.json'] = Get-JsonVersion (Join-Path $root 'src-tauri\tauri.conf.json')
$sites['version.ts'] = (Select-String -LiteralPath (Join-Path $root 'frontend\src\core\version.ts') -Pattern "'([^']+)'").Matches[0].Groups[1].Value
$sites['package.json'] = Get-JsonVersion (Join-Path $root 'frontend\package.json')
$sites['package-lock.json'] = Get-JsonVersion (Join-Path $root 'frontend\package-lock.json')
$txtH = Get-Content -Raw -LiteralPath (Join-Path $root 'docs\HANDOFF.md')
# primer númberu en negrina del HANDOFF == la versión de la cabecera
$sites['HANDOFF.md'] = [regex]::Match($txtH, '\*\*(\d+\.\d+\.\d+)\*\*').Groups[1].Value

$vals = @($sites.Values | Sort-Object -Unique)
if ($vals.Count -ne 1) {
  Write-Host 'DESAXUSTE de versiones:'
  $sites.GetEnumerator() | ForEach-Object { Write-Host ("  {0} = {1}" -f $_.Key, $_.Value) }
  exit 1
}
Write-Host ("check-versions OK: todos en {0}" -f $vals[0])
exit 0
