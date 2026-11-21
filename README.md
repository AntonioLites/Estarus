# Estarus

Espacio de trabajo local, modular y asistido por IA, por AntonioLites.
Escritorio nativo para Windows: **backend 100 % en Rust con Tauri 2** e
interfaz React/TypeScript renderizada en WebView2. Sin nube: tus archivos, tu
motor y tus claves se quedan en tu equipo.

- **Web**: [estarus.app](https://estarus.app) — **Descargas**: [última versión](https://github.com/AntonioLites/Estarus/releases/latest)
- **Licencia**: MIT (ver `LICENSE`) · Avisos de terceros en `THIRD_PARTY_NOTICES.md`

## Descargar

1. Baja el instalador de la [última versión publicada](https://github.com/AntonioLites/Estarus/releases/latest): **`Estarus-Setup.exe`**.
2. Instala y abre Estarus. **No hay registro**: el asiento local ya nace administrador.
3. Las actualizaciones llegan solas: el propio programa consulta el canal
   (`update-manifest.json`, firmado ed25519 y verificado con la clave pública
   embebida) y te propone instalar la versión nueva.

## Qué incluye

- **Taller (agente)**: lazo completo con herramientas nativas — leer/escribir/editar
  archivos, grep/find, shell (cmd/PowerShell con **sandbox de token restringido e
  integridad baja**), git, web search/fetch, control del ordenador (Win32 +
  UIAutomation: capturas, clic, teclado), `run_code` (JS embebido), subagentes,
  tareas en segundo plano y modo **plan con aprobación**.
- **Chat**: conversación con el motor local o la Centralita, con interruptores
  de razonamiento / internet / modificación.
- **Motor local**: modelos GGUF/LM Studio en tu PC (sin claves de terceros).
- **Biblioteca**: bóveda de notas al estilo Obsidian (grafo, enlaces [[wiki]],
  papelera, apertura directa).
- **Automatizaciones**: acciones locales y bots headless programados por cron.
- **Conexiones**: SSH (ssh_config + Tailscale, taller remoto con vista de
  archivos y git) y GitHub (cuentas PAT, repos, pull/push/import).
- **Empleo**: perfil y evaluación de ofertas con IA, todo en local.
- **Monitor/uso**: telemetría del equipo y estadísticas de tokens.

## Compilar desde el código

```powershell
# Requisitos: Rust stable, Node 20+, npm
npm install --prefix frontend
npm run build --prefix frontend          # dist que se embebe en el exe
cargo build --release -p estarus-tauri --features custom-protocol
# Instalador NSIS (opcional):
cargo install tauri-cli --locked
cargo tauri build --bundles nsis
```

Las cinco puertas de calidad (CI en cada push): `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`,
`npx tsc --noEmit` y `npx vitest run`.

## Estructura

| Carpeta | Contenido |
|---------|-----------|
| `crates/estarus` | El servicio: agente, proveedores, almacenes, herramientas |
| `crates/estarus-rules` | Lógica pura compartida (parsers, frenos, helpers) |
| `crates/estarus-runtime` | Runtime compartido |
| `frontend/` | UI React/TypeScript |
| `src-tauri/` | La ventana, la bandeja y los comandos del puente |
| `tooling/` | `check-versions` y scripts de build/publish del release |

## Actualizaciones

El updater es el plugin oficial de Tauri: al abrir Estarus comprueba el
[`latest.json`](https://github.com/AntonioLites/Estarus/releases/latest/download/latest.json)
del release «latest» de este mismo repo, verifica la firma **minisign** del
instalador con la clave pública embebida y lo ejecuta en silencioso — después
la app se relanza sola. Comprometer el repo no permite sustituir el binario
sin la clave privada. Se puede apagar en Ajustes («Actualizar automáticamente
al abrir Estarus»). Para publicar: `tooling/scripts/build-release.ps1` y
`tooling/scripts/publish-release.ps1`.
