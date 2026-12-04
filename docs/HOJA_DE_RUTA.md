# HOJA DE RUTA — Estarus (línea Rust)

Versión: **0.2.3** · Paridá cola 0.1.173 de la llínea Go.

## Xestión

- Los puntos d'avanzue tán na tabla de fases de `HANDOFF.md` (F0→F12).
- Cada fase: gates → commit → línea nel HANDOFF. Nun se precieden dos fases.
- Les fases tán ordenaes por dependencia: regles y runtime primero (fueyes),
  depués stores, infra, axente, cables, control, ventana, CI, e2e y cierre.

## Correspondencia Go → Rust

| Orixe (Go) | Destín (Rust) |
|---|---|
| `internal/estaruscore/rules/*.go` | `crates/estarus-rules/src/lib.rs` (módulos) |
| `internal/runtime/runtime.go` | `crates/estarus-runtime/src/lib.rs` |
| `internal/estarus/*.go` | `crates/estarus/src/*` |
| `internal/estarus/infra/updates.go` | `crates/estarus` (manifest, yá na semilla) |
| `main.go` | `src-tauri/src/main.rs` |
| `frontend/src/*` (142) | `frontend/src/*` idénticos + `core/bridge.ts` |
| `tooling/scripts/*.ps1` | `tooling/` (`check-versions`, `sign-manifest`) |

## Versionáu

- `0.2.0` = paridá cola 0.1.173 de Go. Darréu: `0.2.1, 0.2.2…` na escala Rust.
- El tag git de la nueva llinia: `v0.2.0` nel commit de F12.
