# Componentes de terceros

Estarus (línea Rust/Tauri) se distribuye bajo licencia MIT (ver `LICENSE`).
Este fichero recoge los componentes de terceros que transporta o invoca. Cada
uno conserva su licencia y avisos de autoría originales; la lista completa de
dependencias (directas y transitivas) con sus versiones exactas está en
`Cargo.lock` y `frontend/package-lock.json`.

## Depencias principales del escritorio

| Componente | Licencia | Uso en Estarus |
|------------|----------|----------------|
| [Tauri 2](https://tauri.app/) + tauri-plugin-single-instance | MIT / Apache-2.0 | Ventana, WebView2, bandeja, IPC |
| [SQLite](https://sqlite.org/) via rusqlite (bundled) | Dominio público / MIT | Sesiones, todos, datos locales |
| [ureq](https://github.com/algesten/ureq) (rustls) | MIT / Apache-2.0 | HTTP del proveedor y de updates |
| [ed25519-dalek](https://github.com/dalek-cryptography/ed25519-dalek) | BSD-3-Clause | Verificación de la firma del canal |
| [Boa](https://github.com/boa-dev/boa) | Unlicense / MIT | Motor JS de la herramienta `run_code` |
| [windows-sys](https://github.com/microsoft/windows-rs) | MIT / Apache-2.0 | Shell restringido, capturas, UIA, RAM |
| [png](https://github.com/image-rs/image-png) | MIT / Apache-2.0 | Capturas de pantalla |
| [serde / serde_json](https://serde.rs/) | MIT / Apache-2.0 | Serialización |
| [regex](https://github.com/rust-lang/regex) | MIT / Apache-2.0 | Parsers del agente |
| [uuid](https://github.com/uuid-rs/uuid) | MIT / Apache-2.0 | IDs de sesiones/turnos |
| [sha2](https://github.com/RustCrypto/hashes) + hex | MIT / Apache-2.0 | SHA-256 del instalador |

## Frontend

| Componente | Licencia | Uso en Estarus |
|------------|----------|----------------|
| [React](https://react.dev/) | MIT | UI |
| [lucide-react](https://lucide.dev/) | ISC | Iconografía |
| [leaflet](https://leafletjs.com/) | BSD-2-Clause | Mapa comercial |
| [TypeScript](https://www.typescriptlang.org/) / [Vite](https://vite.dev/) | Apache-2.0 / MIT | Toolchain |

## Instalador

El instalador NSIS lo genera `tauri-cli` con [NSIS 3](https://nsis.sourceforge.io/)
(zlib/libpng) y el plugin `nsis_tauri_utils` (MIT), que se descargan y se
ejecutan en tiempo de compilación; no se redistribuyen dentro de Estarus.

## Herramientas externas que Estarus invoca si el usuario las instala

Estas no se redistribuyen con Estarus: el usuario las instala por su cuenta y
Estarus las llama como procesos independientes.

- **Git** (https://git-scm.com/, GPLv2) — operaciones de repositorio.
- **ssh** (OpenSSH, BSD) — conexiones y taller remoto.
- **tailscale** (https://tailscale.com/, BSD) — presencia del tailnet.
- **LM Studio** (https://lmstudio.ai/) — motor local alternativo.
- **nvidia-smi** (NVIDIA) — telemetría de GPU del monitor.

## WebView2

El runtime de WebView2 (Microsoft) renderiza la interfaz en Windows. Se rige
por su licencia propia y el sistema lo proporciona o el instalador lo sugiere.
