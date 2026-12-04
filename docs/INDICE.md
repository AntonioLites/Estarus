# INDICE — Estarus (línea Rust)

Versión de productu: **0.2.3**.

## Mapa

- `docs/HANDOFF.md` — estáu y continuación (tabla de fases F0→F12 + historia).
- `docs/HOJA_DE_RUTA.md` — xestión + correspondencia Go→Rust + versionáu.
- `Cargo.toml` — workspace: `crates/estarus`, `crates/estarus-rules`, `crates/estarus-runtime`, `src-tauri`.
- `crates/estarus/src/lib.rs` — service + manifiestu d'updates (ed25519, payload `estarus-update-v1|version|installer_url|sha256`).
- `crates/estarus-rules/src/lib.rs` — tipos y reglas (espeyu de `internal/estaruscore/rules`).
- `crates/estarus-runtime/src/lib.rs` — shim de paridá (espeyu de `internal/runtime`).
- `src-tauri/` — `main.rs` (ventana frameless, bandeja, single-instance), `tauri.conf.json`, `build.rs`, `icons/`.
- `frontend/` — los 142 ficheros TS de la llínea Go + `dist/` + `node_modules/` (ensin reinstalar).

## Referencies esteriores

- Llínea Go (referencia intacta): `E:\- Repositorios GitHub\Estarus` — 0.1.173.
- Canal: `https://github.com/AntonioLites/Estarus-releases/releases/latest/download/update-manifest.json`.
- Motor del Spark (SSH): `estarus@estarus-control.catfish-bonito.ts.net` (ARM64).

## Puertes d'esta sesión (F0)

`cargo fmt --check` · `cargo clippy -- -D warnings` · `cargo test` (8/8) · `npx tsc --noEmit` · `npx vitest run` (396/396).
