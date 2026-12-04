# HANDOFF — Estarus (línea Rust)

Fecha: 04/12/2026 · Versión: **0.2.5** (paridad con la 0.1.173 de la línea Go) · Gates en verde.
Última sesión: 03/12/2026 — bump 0.2.0 → **0.2.1** (6 sitios + `check-versions` OK) y
validación del motor **Pi** (F16): 3 casos del sidecar (chat+reasoning, tool_calls,
sin-reasoning) + e2e de `cargo`, todos en verde. Registro en `docs/PRUEBAS_2026-12-03.md`.
Estado numérico: **791 tests lib workspace** (471 estarus + 315 rules + 5 runtime, con
`--include-ignored`) + vitest 396/396,
`cargo fmt --check` / `clippy --all-targets -D warnings` / `tsc` / `vitest` en verde.
Deps añadidas: `windows-sys 0.52` (Win32), `png 0.17` (capturas), `boa_engine 0.20` (run_code), `ureq 2` (HTTP), `@tauri-apps/api@^2` (bridge.ts).

## Cierre 0.2.0 (F12, 20/11/2026)

El puerto F0-F11 está cerrado: service completo (agente con lazo, frenos,
compact, plan, tools, parallel, salvage, computer use con Win32/UIA, sandbox
real, puente SSH/GitHub, kit de herramientas y run_code con boa), los 92
comandos del puente Tauri, la ventana/bandeja/cristal sin Wails, CI con las
cinco puertas y el firmador del canal. El e2e de F11 arrancó la app release y
sacó el último bug (`camelToSnake` con `_` inicial). Lo que queda abierto no
bloquea el tag: pipeline de publicación del canal (instalador + manifest
firmado), vistas de motor local (ModelHubPanel), Centralita plane, monitor y
CRUD cowork, cada una con su fase cuando toque.

## Qué es esto

Port 1:1 de Estarus (Wails v3 + Go) a **Rust (Tauri 2)**, en su propia carpeta. La línea
Go (`E:\- Repositorios GitHub\Estarus`, 0.1.173) queda como referencia intacta; esta
carpeta va ganando protagonismo fase a fase hasta volverse la principal.

- Repo del código: `AntonioLites/Estarus` (línea Go, rama `master`).
- Canal de distribución: `AntonioLites/Estarus-releases` — `Estarus-Setup.exe` + `update-manifest.json` (SHA-256 + firma ed25519, payload `estarus-update-v1|version|installer_url|sha256`, clave `8188cd6c…c80c`).
- Datos de usuario: `%APPDATA%\Estarus`.

## Estructura

```
Cargo.toml                 # workspace
crates/estarus/            # service App + stores + agent  ← internal/estarus
crates/estarus-rules/      # tipos y reglas                ← internal/estaruscore/rules
crates/estarus-runtime/    # shim de paridá                ← internal/runtime
src-tauri/                 # ventana frameless + cristal + bandeja
frontend/                  # los 142 ficheros TS (idénticos a los de Go) + bridge.ts
tooling/                   # check-versions + sign-manifest (F10)
docs/                      # este HANDOFF + HOJA_DE_RUTA + INDICE
```

## Reglas del proceso (las mismas que en la línea Go)

1. **Un commit por fase**, con su línea en este HANDOFF: qué se hizo, qué gates pasaron, qué prueba nueva cubre.
2. **Gates por fase:** `cargo fmt --check && cargo clippy -- -D warnings && cargo test` + `npx tsc --noEmit && npx vitest run`.
3. **Tests espejo 1:1:** cada `*_test.go` de Go tiene su `#[test]`; `t.TempDir()` → `tempfile`.
4. **Seis sitios de versión** sincronizados en cada release: `Cargo.toml`, `src-tauri/tauri.conf.json`, `frontend/src/core/version.ts`, `frontend/package.json`, `frontend/package-lock.json`, `docs/`.
5. **Publicar:** Setup + manifest al canal; verificar HTTP 200 sin token, SHA == hash del Setup, firma válida.
6. **SendInput** con `windows-sys`: el aviso del runner vale como `log` (misma convención que la sexta batería Go).

## Fases

| Fase | Contenido | Estado |
|---|---|---|
| F0 | Esqueleto: workspace, crates, frontend copiado, docs | ✅ (16/11/2026) |
| F1 | `crates/estarus-rules` ← `internal/estaruscore/rules` (85 ficheros) | ✅ (16/11/2026) |
| F2 | `crates/estarus-runtime` ← `internal/runtime` (2) | ✅ (16/11/2026) |
| F3 | Stores (config, sessions, journal, knowledge, projects…) | ✅ (17/11/2026) |
| F4 | Infra + updates (ed25519 con el mismo payload) | ✅ (17/11/2026) |
| F5 | Agente (turn, frenos, compact, plan, tools, parallel, salvage, journal) | ✅ (19/11) — lazo completo e2e con provider scriptado, 10 baterías de frenos |
| F6 | Wires (OpenAI/Anthropic, web_search, hub) | ✅ (20/11) — F6f cerrado: RoundLiveEngine alimenta las dos vías SSE del proveedor (deltas/heartbeat/tok-s/preview/fusibles) |
| F7 | Computer use + SSH (`windows-sys`, ssh_config, Tailscale) | ✅ (19-20/11) — sandbox real y UIA cerrados con F8-IVd (parciales 1-2) |
| F8 | Service App + bindings (`#[tauri::command]`, `bridge.ts` con `invoke`) | 🔶 F8-I despacho ✅, F8-II run_agent_turn ✅, F8-III hooks/breaker ✅, F8-IVa CU ✅, F8-IVb Tauri/bridge ✅, F8-IVc run_code ✅, F8-IVd (3 parciales) ✅, F8-III bindings (3 parciales: bridge UI + workspace/hooks + conexiones) ✅ (20/11); quedan las vistas de motor local (ModelHubPanel), Centralita plane y cowork CRUD |
| F9 | Ventana/bandeja/cristal multiplataforma (Win/macOS/Linux) | ✅ (20/11) — cerrar-a-bandeja, instancia única, tray con icono/clic, Acrylic con soporte de build, frontend sin Wails |
| F10 | CI + publicación (manifest firmado, seis sitios) | 🔶 CI (5 puertas) ✅, sign-manifest Rust ✅, check-versions ✅ (20/11); queda el pipeline de publicación con el build de producto (F12) |
| F11 | Validación e2e (build, riel/pestañas 900px, interruptores) | ✅ (20/11) — release con dist embebido arranca, riel/pestañas/interruptores renderizan (900px compacto OK) y el bridge responde; el e2e encontró y arregló el `_` inicial de camelToSnake |
| F12 | Cierre: tag `v0.2.0`, historial, nota en el HANDOFF Go | ✅ (20/11) |
| F13 | El chat: CRUD de sesiones del cowork + send/resume con `startCoworkTurn` | ✅ (20/11) — cowork_turn.rs + chat_context.rs (system prompt de chat con addenda por familia) |
| F14 | Vistas: monitor/usage/plugins/biblioteca/automatizaciones/empleo | ✅ (20/11) — telemetry.rs (RAM/GPU), stores completos; leads con superficie honesta hasta su fase |
| F15 | Pipeline de publicación | ✅ (20/11) — build-release.ps1 + publish-release.ps1 (manifest firmado con sign-manifest; NSIS con tauri-cli) |
| F16 | Motor del harness dual (Estarus \| Pi) | ✅ (2/12) — `HarnessEngine` enum en el store + `pi_provider.rs` (sidecar Node `pi-ai` por stdin/stdout) + comandos `get/set_harness_engine` (invoke_handler → **142**) + segment [Estarus][Pi] en Ajustes; el lazo no cambia, solo el seam. Dep fijada `@earendil-works/pi-ai@1.7.0`, un solo lockfile (npm) |

## Historia de la fase

- **F0 (16/11/2026) — HECHO.** Creada la carpeta `Estarus - Rust` con workspace de
  cargo (3 crates + `src-tauri`), `frontend/` copiáu idénticu dende la llínea Go, y
  los trés docs nuevos. Semilla funcional: `crates/estarus` (manifiestu d'updates con
  firma ed25519 verificada contra la mesma clave pública `8188cd6c…c80c`: 4 tests,
  incluyíu'l manifest real de la 0.1.172), `crates/estarus-runtime` (shim de
  paridá con `apply_open_dialog_options` y los sos 4 tests espejo de
  `runtime_test.go`), `crates/estarus-rules` (esquema), y `src-tauri` (ventana
  frameless 1480×920, mínimu 1040×720, tresllúcida, bandeja con menú Abrir/Salir,
  single-instance; iconos dende `Estarus/build/windows/icon.ico` y
  `Estarus/build/appicon.png`). **Puertas:** `cargo build` Finished,
  `cargo fmt --check` llimpiu, `cargo clippy -- -D warnings` ensin avisos,
  `cargo test` **8/8**, `npx tsc --noEmit` llimpiu y `npx vitest run` **396/396**.

- **F1 (16/11/2026) — HECHO.** Port 1:1 de `internal/estaruscore/rules` completo:
  los 24 módulos de `crates/estarus-rules/src` (anchors, chat_result, chat_spacing,
  done, fs_helpers, goal, loop_helpers, misc, natives, partial, plan, read_digest,
  reviewer, runtime_helpers, salvage, sparkcontrol_diag, stream_args, task_spec,
  tool_parse, turn_intent, types, types_chat, workspace, write_guard) espejan sus
  homónimos Go función a función, con las 9 regex de `tool_parse.go` verbatim, los
  umbrales exactos de `write_guard.go`, el byte-scanner de `ExtractBalancedJSON` y
  los escáneres JS de `goal.go`. **Los 61 `*_test.go` espejados** como `#[test]`
  dentro de cada módulo (≈300 funciones de test; 315 en verde, 1 `#[ignore]` por
  aislamiento de `%USERPROFILE%`). Tres bugs de paridad cazados y arreglados por los
  propios tests: `serde(default)` en el veredicto del reviewer, índices byte/char en
  `split_thinking_from_answer`, y `parent_of`/`is_abs_path`/`StringArg` según
  `filepath.Dir`/`filepath.IsAbs`/`Sprintf` de Go; además, todas las cadenas cara al
  usuario restauradas al español del Go (nudges, hints, resúmenes). **Puertas:**
  `cargo fmt --check` limpio, `cargo clippy -- -D warnings` sin avisos, `cargo test`
  **322/322** (4+314+4), `npx tsc --noEmit` limpio y `npx vitest run` **396/396**.

- **F2 (16/11/2026) — HECHO.** `crates/estarus-runtime` completo como shim de
  paridá de `internal/runtime/runtime.go`: los tres tipos de opciones de v2
  (`OpenDialogOptions`, `SaveDialogOptions`, `FileFilter`), `apply_open_dialog_options`
  y `apply_save_dialog_options` (copia de campos preenchidos + corte de filtros
  vacíos), el flag `wails_active`/`mark_active` y los cuatro no-op del shim
  (`events_emit`, `browser_open_url`, `window_show`, `quit`) más los cuatro
  envoltorios de diálogo (`open_file_dialog`, `open_directory_dialog` con su
  `CanChooseDirectories`, `open_multiple_files_dialog`, `save_file_dialog`); el
  puente real con el `AppHandle` de Tauri queda para F8/F9 por diseño y está
  documentado en cada función. Los 3 `*_test.go` espejados (5 tests Rust, con lock
  propio para el flag global). **Puertas:** fmt/clippy limpios, `cargo test`
  **316/316** totales, frontend sin cambios (396/396 de F1).

- **F3 (17/11/2026) — HECHO.** Stores de `crates/estarus` completos: los doce
  módulos previos (`commands`, `computer_use`, `cowork`, `hooks`, `instructions`,
  `permission_rules`, `plugins`, `projects`, `session_bitacora`, `session_log`,
  `skills`, `turn_journal`) más los dos que faltaben, ya remataos nesta sesión:
  - `model_config.rs` ← `model_config_store.go` (476 lln.) + helpers
    `model_capabilities.go`/`wires/core_profile.go`: tipos del documentu
    (`ModelConfigFile`/`ModelProviderConfig`/`ModelEntryConfig`/
    `ModelReasoningConfig`/`ModelToolsConfig`/`ActiveModelConfigInfo`), store con
    `start`/`replace`/`lookup`/`set_core_profile`, y les funciones llibres
    `active_model_config_entry`, `get_active_model_config`,
    `apply_model_tool_config`, `fn_name_of`, `resolve_core_profile`,
    `detect_model_vision` (tabla de families verbatim), `core_profile_auto` y
    `model_parameters_from_name` (regex `(\d+(?:\.\d+)?)\s*b\b`, tope 4000). Los
    6 tests de `model_config_store_test.go` espeyaos + 3 nuevos de visión/perfiles
    → **9/9**.
  - `knowledge.rs` ← `knowledge_store.go` + `knowledge_daily.go` +
    `knowledge_stats.go` (1060 lln.): nodos/aristes/menciones del grafo, semáu
    del Vault por defeutu, `start`/`save_config`/`seed_default_vault`, y les
    funciones pures `title_mentions(_lower)`, `strip_hidden_comments`,
    `mask_for_link` (enmascaráu con espacios del mesmu tamañu),
    `first_plain_mention_any` (con mapa de offsets `lowerWithMap`),
    `normalize_knowledge_id`, `plain_preview`, `parse_tags`, `parse_aliases`,
    `merge_note_tags`, `inline_tags`, `rewrite_incoming_links`,
    `secure_knowledge_path`, `sanitize_note_name`, `trash_file_name` (base 36),
    `strip_vault_note_body` y `count_words_and_chars`; más los métodos del App
    como funciones llibres (`get_knowledge_graph`, `select_knowledge_vault`,
    `read/save/link/rename/delete/create`, `open_knowledge_in_obsidian`,
    `get_vault_stats`, `open_daily_note`). Les 7 bateríes de tests Go
    (`*_test.go` d'aliases, daily, hidden, mentions, obsidian, stats, trash)
    cubiertes con **10** `#[test]` → **10/10**. Paridá notable: `filepath.Clean`
    colapsa `../out.md` a `out.md` ensin error (el error ye pa `..` sueltu y
    absolutas), como nel Go.
  **Puertes:** `cargo fmt --check` llimpiu, `cargo clippy -- -D warnings` ensin
  avisos, `cargo test` del workspace en verde (exit 0), `npx tsc --noEmit` llimpiu
  y `npx vitest run` **396/396**. Nota: `test_backfill_ssh_desde_json` (cowork)
  usa rede y tarda ~60 s; nun ye regresión d'esta fase. ⚠️ Correxida en F4: nun
  yera rede, yera un bloqueo mutuo (ver F4).

- **F4 (17/11/2026) — HECHO.** Paquete `infra` completu, port 1:1 de
  `Estarus/internal/estarus/infra`: los ocho módulos de `crates/estarus/src/infra`
  (`account`, `automations`, `recycle_bin`, `scheduler_cron` veníen de la sesión
  anterior, 13 tests; y los cuatro de esta sesión):
  - `entitlements.rs` ← `entitlements.go`: `ModuleStore` col catálogu local
    (`catalog.json` semáu si falta), `default_data_dir` (LOCALAPPDATA), la vista
    `status_for` colos cuatro mensaxes, `install_package` (esquemes https/file,
    hash SHA-256, `unzip_module` col crate `zip` y gueta de camín seguro,
    INSTALLED.json), `merge_features` y `valid_module_feature`. **5 tests**.
  - `github.rs` ← `github.go`: `GithubStore` (JSON 0600), `GithubConfig` con
    cuentes múltiples, `touch_locked` (refrescu en sitiu por login), `account_by_id`,
    `github_account_id`, `token_hint` (primeros/últimos 4 chars) y `source_label`.
    **2 tests**.
  - `usage.rs` ← `usage.go`: `UsageStore` con ventana deslizante de 8000 y
    `record` qu'enriquez l'eventu (at/id/total/source), `stats` (heatmap de 84
    díes, racha, P95 de latencies, proveyores y modelos ordenaos por tokens, los
    ocho primeros, porcentaxes), `estimate_text_tokens` y el parseo RFC3339
    propiu (sin dependencia chrono). **5 tests**.
  - `updates.rs` ← `updates.go` (500 lln.): canales estable/experimental y presets
    por URL, `UpdateManager` coles ranuras de descarga cancelables, `load_channel`
    (variables d'entornu sobre `channel.json`), `base_status`, `detect_distribution`,
    `decode_update_manifest` (BOM), `validate_update_manifest`, `compare_versions`
    + `split_version` (semver col sufij prerelease), `fetch_manifest` /
    `fetch_manifest_from_url` (firma obligatoria), `download_installer` (progresu),
    `verify_sha256`, `write_channel`, `safe_export_name` y `hidden_command`
    (CREATE_NO_WINDOW). Los GET de los tests van sobre un servidor TCP propiu de
    llende fixa (l'iterador `incoming()` de Rust nunca fina y bloquiaría'l
    procesu de test). **8 tests**, más los 4 de la firma ed25519 de la semilla en
    `lib.rs` (manifest real de la 0.1.172).
  - Dos bugs de paridá cazos polos propios tests: el `UpdateManifest` de `lib.rs`
    necesita `serde(default)` en tolos campos (tolerancia de `json.Unmarshal`),
    y `backfill_ssh_target_from_json_locked` (cowork) tenía un **bloqueo mutuo
    real** de `RwLock`: tomaba `sessions.write()` y llamaba a
    `save_sqlite_locked` (que pide `sessions.read()`) col guard en mano — en Go
    dambes funciones son `*Locked` ensin re-lock. El test que «tardaba ~60 s por
    rede» en F3 yera esti bloquéu; agora pasa en <1 s.
  **Puertes:** `cargo fmt --check` llimpiu, `cargo clippy -- -D warnings` ensin
  avisos, `cargo test` del workspace en verde (**458** = 139 + 314 + 5),
  `npx tsc --noEmit` llimpiu y `npx vitest run` **396/396**.


- **F5 (18/11/2026) — EN CURSO (parciales 1/3, 2/3, 3a-3l y 4a-4d commiteados).**
  El agente es la fase mayor: 42 ficheros `agent*.go` (≈15.600 lln. + ~13.000 de
  tests). El paquete Go es único (`package estarus`); aquí
  `crates/estarus/src/agent/`. Los métodos con estado de `App` quedan como
  funciones libres; el `context.Context` de Go se sustituyó por el struct
  explícito `TurnContext` (identidad, spec, modelo, raíz sembrada).
  **Sesión 18/11 (parciales 4a-4d, 24 tests nuevos; 281 en estarus, 586 en el
  workspace, clippy -D warnings limpio incl. --all-targets):**
  - `harness.rs` ← `agent_harness.go`: `tool_batch_truncated`,
    `fail_truncated_tool_call`, `continue_file_build_nudge`, el limpiador de
    «Pensó» (prefijo/pegado camel/primera línea/tags, con las dos regex y las
    dos listas blancas), `clip_thought_text`, `emit_thought_to_steps`,
    `looks_like_canceled_turn/cancel_recap/tools_unsupported`,
    `build_static_agent_messages` (system plegado con el pie de sesión ya
    montado por el caller), `apply_vision_to_messages` + `extract_attached_image_paths`
    + `vision_data_url` (chat_vision.go, con detector de mime por magic bytes),
    `tool_preview` (del agent_policy.go, con coordenadas), la persistencia en
    vivo (`persistable_tool_message`, `persist_cowork_live_tool_for`,
    `persist_cowork_live_assistant_for`, `persistable_step_images`) y
    `wait_agent_retry`. 11 tests. Bug de paridad cazado: `Path::extension()` de
    Rust da la extensión SIN punto (el Go `filepath.Ext` la da CON punto).
  - `ptc.rs` ← `agent_ptc.go` parte pura: topes (20.000 runes, 200 llamadas,
    8 MB, 50 ms..120 s), `run_code_schema` verbatim, `ptc_tool_names` sobre la
    lista del kit, `clamp_ptc_timeout`, `run_code_offered` (perfil
    «confianza»). **El executor `execRunCodeTool` va con F8**: pide el
    despacho de herramientas y un runtime JS (el `goja` de Go no tiene
    equivalente std; candidato `boa_engine`).
  - `salvage_app.rs` ← `agent_salvage_app.go`: `harness_apply_thought_chunk`
    con el despacho como seam `ToolDispatch` (rama sin despacho = la
    `a == nil` de Go: escritura directa). 3 tests.
  - `reviewer_app.rs` ← `agent_reviewer_app.go`: `goal_reviewer_messages`
    (prompt verbatim, cuerpo del archivo capado a 6000 runes turn2-0160) y
    `run_goal_reviewer_with` con el provider como seam. 3 tests.
  - `compact_semantic.rs` ampliado ← `agent_compact_semantic.go`:
    `semantic_history_summary` (transcript capado a 8 KB, salida ≤1600 runes),
    `semantic_history_summary_cached` (caché por turno con `compaction_span_key`
    + evento `compaction` en la bitácora), `compactAgentTurnMessages` queda
    como composición sobre `compact_agent_messages_for_spec_summarized`. 4
    tests (incl. caída a mecánica y caché).
  - Limpieza: avisos de clippy en tests (imports sin uso, `to_vec`/`format!`
    redundantes, init con `Default::default()`); **clippy --all-targets
    -D warnings limpio**. Mejora de paridad en `rules/partial.rs`:
    `flex_re_first` ahora usa el regex literal del Go (no anclado a inicio de
    línea en las formas de bloque) — cazado por el test del marcador legacy
    `<!-- ESTARUS_CONTINUE -->` a mitad de línea.
  - **Parcial 5a (18/11): esqueleto del lazo.** `provider_adapter.rs` ←
    `agent_provider_adapter.go` (trait `ProviderAdapter` con
    `complete`/`complete_tools`; el proveedor HTTP/SSE real va con F6) y
    `core_turn.rs` ← `agent_core_turn.go` + `agent_core_turn_runner.go`
    (esqueleto): `TURN_WALL_CLOCK` 25 min, `RemoteTurnFooter` (host/dir; el
    `RemoteHost` completo viene con bridge_tools F8), los nudges
    (`start_work_nudge`, verbatim) y clarificadores (`clarify_after_motor_fail`,
    `clarify_after_incomplete_work`), `last_assistant_recap`, `final_recap`
    (recap real del modelo o caída determinista), `request_final_summary_with`,
    `chat_tool_message_for` (con/sin visión), `completions_tool_images_to_user`,
    `strip_images_from_messages`, `looks_like_image_rejection`,
    `TurnOutcomeKind` (Continue/Finish/Direct) + constructores y
    `CoreTurnRunner` (todo el estado del turno). 12 tests.
  - **Parcial 5b (18/11): `finish_turn`** ← `finishTurn`: vetos de honestidad
    (regresión en disco con `file_regressed_reason`, mutación ausente con la
    excepción de continuación `history_wrote_target_file`, evidencia de
    ejecución), cierre de todos (`finalize_todos` seam) y del plan
    (`reset_plan` seam), saneos (deliberación/eco de compactación nunca son
    respuesta), resumen final con guardas, traducción del recap, transcript y
    `ai:chat-done` (seams de `FinishServices`). 5 tests.
  - **Parcial 5c (18/11): system del lazo.** `build_native_agent_messages`
    (addenda por familia de modelo + extras [Objetivo]/[Archivo]/plan/
    Modificación/Kit de acciones verbatim), `profiles.rs` ampliado con
    `harness_profile_for_model`/`harness_model_addenda` (qwen3/deepseek
    verbatim de `model_harness_profiles.go`), `taller_session_footer` (rama
    local; la remota y puentes con F8), `annotate_and_emit_tool_step` +
    `persist_and_emit_tool_steps` (`ai:tool-step` + `ai:tool-event` con
    ok/error, R36). 4 tests + 2 de addenda.
  - **Parcial 5d (18/11): rama sin llamadas.** `round_without_calls` completa
    (guarda de ask respondida, clarify, flujo de plan con `spanish_plan_with` y
    gate, TaskDone, goal reviewer con freno contado, retract-and-continue,
    archivo abierto, rescates force_rewrite/harness-chunk, nudges y fusibles) +
    `filter_open_ai_tools` + struct `RoundServices`. Mejora de paridad:
    `flex_re_first` de `rules/partial.rs` usa el regex literal del Go.
  - **Parcial 5e (18/11): rama con llamadas.** `round_with_calls` completa
    (agenda no es trabajo, cap de shell, observable start, rompe-firmas con
    `execute_batch` como seam, racha de fallos idénticos nudge-3/stop-4, freno
    de alternancia con `restrict_after_alternating_nudge`, runaway,
    re-clasificación tras ask_user, junk de truncamiento, presupuesto de
    búsquedas, cierre por disco, mutación incompleta) + helpers puros
    (`ask_user_answer_from_steps`, `trailing_junk_mutations`).
  - **Parcial 5f (18/11): el bucle.** `run_core_turn` completo con
    `CoreTurnServices` (todos los seams de F8 en un struct): preparación
    (spec/budget/bind/bootstrap), bucle con reloj de pared 25 min, límite de
    rondas, stall del launcher, fusibles de plan/inspección, compactación
    mecánica+semántica, tool_choice, salvaguardas de visión/herramientas/
    overflow, roundErrors y respuestas vacías, y el cierre por
    `finish_and_end`. Además `bootstrap_file_task`/`bootstrap_inspect_task`,
    `force_rewrite_corrupted_html` + seeds de lectura, y los diagnósticos de
    error del motor (`user_facing_motor_error`, `looks_like_context_overflow`,
    `parse_context_overflow`) en `model_limits.rs`. Nota de port: los seams
    `&mut dyn` usan aliases con objeto `+ 'static` (la invarianza de
    `Option<&mut dyn>` re-ligaba la vida del reborrow a la del struct entero y
    cruzaba iteraciones del bucle).
- **F6 (19/11) — EN CURSO.** Los wires (OpenAI-compatible primero; Anthropic y
  /v1/responses después).
  - **F6a:** wires parte pura ← `wires/model_limits.go`, `post_retry.go`,
    `helpers.go`, `chat_reasoning.go`, `wire_anthropic.go`: presupuesto de
    tokens (`resolve_completion_max_tokens`, `clamp_agent_tool_round_tokens`),
    flags de razonamiento y `/no_think`, `split_chat_system`, errores de
    producto (`format_quota_error`, `chat_http_error` — la Centralita nunca
    dice «motor local»), `readable_command_error`/ANSI, tabla de reintentos
    P0-4, el parser del chunk SSE chat-completions (cuatro caminos del delta +
    usage + finish_reason + tool_calls deltas) y el parser batch. 11 tests.
  - **F6b:** el proveedor chat-completions ← `ai_chat_stream.go` +
    `ai_chat_tools_stream.go`: `CompletionsProvider` implementando
    `ProviderAdapter` (SSE con deltas content/reasoning y usage del chunk
    final, acumulación de tool_calls por index como el roundLiveEngine,
    reintentos con Retry-After techo 8 s, errores de dial/timeout por
    proveedor, recaída batch de Centralita con `emitSyntheticStreamReplay`,
    cancelación del turno). Transporte `HttpTransport` inyectable +
    `UreqTransport` real (dep `ureq`). 7 tests con mock canned (el `httptest`
    del Go). **344 tests en estarus.**
  - **F6c:** web_search con red ← `agent_web_search.go` (`httpGetLimited` con
    cabeceras/timeout/limit, `duckDuckGoInstant` y `duckDuckGoHTMLResults` con
    los parsers separados del fetch para tests canned, `unwrap` del redirect
    uddg, `buildWebSearchContext`). 3 tests canned.
  - **F6d:** motor de ronda en vivo ← `ai_round_engine.go` +
    `ai_stream_emit.go` + `liveWritePreview`: deltas razonados de Acciones y
    chat con split y replace, heartbeat de 2 s con hilo, stats tok/s, fusible
    anti-repetición (`safety_repetition`), corte del CoT a 4.200 runes,
    preview `ai:tool-progress` con diff y reubicación R35, tool_calls
    materializadas por índice con IDs sintéticos. 7 tests. **354 tests en
    estarus.**
  - **F6e-1:** wire openai-responses ← `wire_openai.go`
    (`OpenaiResponsesSerializeInput/Tools/Body` con tool_choice
    none/required/auto, `OpenaiSSEState` con Consume de los eventos
    `response.output_*` y usage de `response.completed`, `FlattenOpenaiOutput`
    para el camino batch). 5 tests.
  - **F6e-2:** wire anthropic ← `wire_anthropic.go` (`MessagesBody` con system
    cache ephemeral 1h, max_tokens obligatorio, thinking budget/metadata/
    mcp_servers; `SerializeMessages` con tool_result dentro de user, imágenes
    base64 y fusión de users consecutivos; `SerializeTools` con input_schema;
    `SplitDataURL`; `AnthropicSSEState` con Consume de `content_block_*`/
    `message_*`). 6 tests. **365 tests en estarus.**
  - **F6f (pendiente):** conectar el motor de ronda (F6d) al `CompletionsProvider`
    (F6b) para que las rondas pinten en vivo, y el routing por wire activo
    (`activeWire`) con la resolución de URL/modelo/clave — van con F8, donde el
    orquestador monta el `CoreTurnServices`.
- **F7 (19/11) — EN CURSO.** Shell real y computer use.
  - **F7a:** shell real ← `agent_exec_tools.go`: `run_shell_tool` (powershell/
    cmd con hide-window, timeout 25 s, salida truncada 4.000 runes, mensajes de
    timeout/cancelación), `run_detached_shell` (sin CREATE_NO_WINDOW),
    `shell_working_dir` (R35), `shell_command_blocked`, `strip_html`,
    `intercept_shell_delete` con refuse-created y papelera como seams, y el
    sandbox fail-closed como seam (runner inyectable; sin runner = comando
    negado). El mapa de dependencias: `RecycleBinSeam`/`SandboxRunner`/
    `RefuseCreatedSeam` en `exec_tools.rs`. 9 tests espejo de
    TestShellCommandBlocked/TestShellRunsInWorkspace. **374 tests en estarus.**
  - **F7b:** computer use declarativo ← `computer_use.go`
    (`computerToolDefs` con la superficie completa de 15 herramientas incl.
    las UIA semánticas, `isComputerWriteTool`, `normalizePointerPosition`,
    `captureScaleNote` del MULTI-MONITOR, downscale del destino de captura,
    mapas VK y `parseKeyPress` con compases y teclas extendidas). Las llamadas
    Win32 (`SendInput`/GDI/UIA) van detrás del trait `ComputerUseExec` que
    conecta F8. 8 tests. **380 tests en estarus.**
  - **F7c-1:** clima Open-Meteo ← `agent_exec_tools.go`
    (`looks_like_weather_query`, `extract_place_hint` con la regex del Go,
    `parse_open_meteo_geo/forecast` canned, `weather_text` verbatim,
    `build_weather_tool_context` con los dos GET sobre http_get_limited).
    2 tests. **382 tests en estarus.**
  - **F7c-2:** bloque Win32 ← `computer_use.go` secciones Win32: `SendInput`
    con las structs MOUSEINPUT/KEYBDINPUT de `windows-sys 0.52`,
    `move_pointer_to`/`click_button`/`scroll_wheel`/`type_unicode_text`/
    `press_key_spec` (con el rango 0..65535 de normalizePointerPosition
    corregido — el Go usa math.Round), GDI capturas (`captureVirtualScreen`/
    `capture_window` con PrintWindow + PW_RENDERFULLCONTENT y fallback de
    recorte), `dib_into_rgba` top-down BGRA→RGBA, `is_mostly_black`,
    `downscale_image_max_width` box-filter, `png_data_url` con crate `png`,
    `EnumDisplayMonitors`/`GetMonitorInfoW` y `EnumWindows` con estado por
    lparam (sin estado global), `resolve_window_handle`, `GetCursorPos`, y
    paridad exacta de `parseKeyPress` con mods obligatorios (los VK extras
    del init() del Go: comma/period/slash/semicolon/quote/backslash/minus/
    equals/backquote/pgup/pgdn/numlock + option/super/cmd/meta en
    modificadores). Deps: `windows-sys 0.52` + `png 0.17`. **382 tests en
    estarus.**
  - **F7c-3 (pendiente):** el sandbox real (`sandbox_windows.go`:
    CreateRestrictedToken + SetTokenInformation Integridad Baja,
    `runSandboxedShellTool`) que entra en el seam `SandboxRunner` ya
    preparado en F7a. Después de esto, **F7 queda cerrado** y solo queda
    F8. La UIA (`computer_use_uia.go`, 759 lln. de COM) también va con F8
    junto con `execComputerUseTool` (el despachador que une todo).
- **F8 (19/11) — EN CURSO.** El service que une TODO.
  - **F8-I:** el despacho de herramientas ← `agent_native_tools.go`
    `execNativeToolCore` en `service.rs`: switch completo conectando los
    módulos de F5/F7 (fs_actions, grep_find, native_tools para
    lecturas/edits, partial_write para writes, exec_tools para shell,
    web_search, open_path). El contrato de salida (sin vacíos) incluido.
    Los hooks PreToolUse/PostToolUse y el read failure breaker van con
    F8-II junto con los bindings Tauri.
    **9 tests del despacho verificados** (list_dir, write/read, edit_file,
    create/delete folder, shell_cmd, web_fetch, herramienta desconocida,
    contrato de salida). **391 tests en estarus.**
  - **F8-II:** `run_agent_turn` ← `agent.go`: monta los `CoreTurnServices`
    con proveedor owned (`CompletionsProvider` sin lifetime — transport es
    `Box<dyn HttpTransport + Send>`, el struct es 'static), closures Arc'd
    'static (despacho del lote y single tool capturan `Arc<DispatchParams>`),
    `DispatchParams` sin lifetime (Arc'd closures con Send+Sync), y el kit
    de herramientas de sesión. **El agente es funcional de punta a punta.**
    Deps añadidas: `windows-sys 0.52` + `png 0.17`.
  - **F8-III:** hooks y read failure breaker ← `agent_native_tools.go`
    (PreToolUse/PostToolUse/PostToolUseFailure con HooksStore como Arc seam,
    read failure breaker con SearchTurnBudget — dos fallos con la misma
    ruta → directiva de cambio de enfoque; los campos hooks/budget viajan
    en DispatchParams como Arc para que los closures sean 'static).
  - **F8-IVa:** `execComputerUseTool` ← `computer_use.go` +
    `computer_use_capture_guard.go`: despacha las 15 herramientas de control
    al Win32 (screen_size con monitores, cursor_position, screenshot/
    capture_app con tope 8s y downscale+PNG, list_windows, move_mouse, click,
    drag, scroll, type_text, press_key; UIA semánticas → F8-II; coordArg,
    captureScaleNote paridad Go).
  - **F8-IVb:** bindings Tauri ← `commands.rs` en src-tauri con
    `#[tauri::command]` (run_agent_turn, get_taller_rules, list_agent_tools,
    get/set_workspace_root, get/set_chat_reasoning, get/set_sandbox_state,
    get_app_version) + `AppState` gestionado por Tauri + `bridge.ts` con
    Proxy que convierte method calls a Tauri invoke (camelCase → snake_case).
  - **F8-II:** localAI store ← `local_ai.go`: config persistente del
    modelo/proveedor/URL/API key con `LocalAIConfig`, `resolve_active_chat_model`,
    `local_chat_ready` por proveedor, `normalizeAIProvider`. El subprocess
    de Estarus y LM Studio van con F8-III. 5 tests. **396 tests en estarus.**
  - **F8-IVc:** run_code executor ← `agent_ptc.go` `execRunCodeTool` con
    `boa_engine 0.20` (el `goja` de Go): Context::default, console.log/warn/
    error acotado 8000 runes, `__ptc_dispatch` nativo con los topes de PTC
    (200 llamadas, 8 MB, 50 ms..120 s), objeto `tools` inyectado via JS con
    cada herramienta del turno, IIFE síncrona. Deps añadidas:
    `boa_engine 0.20`. El SAFETY del transmute de lifetimes está documentado:
    el context de boa vive y muere dentro de la función, antes de que las
    referencias capturadas se liberen. RefCell para el FnMut del dispatch
    dentro del closure Fn de boa.
  - **F8-I refactors:** `DispatchParams` y `ShellRunParams` sin lifetime
    (Arc'd closures para sandbox/papelera/refuse-created — los closures son
    'static y pueden capturar Arc'd data), `RecycleBinFn` sin lifetime (Arc
    en vez de referencia), `open_path_exec_default` como fn libre. Sin estos
    refactors, los closures del run_agent_turn no podían ser 'static.
  - **F8-IVd (3 parciales, 20/11):** el `exec_native_tool_core` completo con
    el orden del Go. Parcial 1: sandbox real ← `sandbox_windows.go`
    (CreateRestrictedToken + Integridad Baja, icacls, env-redirection; 5 tests).
    Parcial 2: UIA ← `computer_use_uia.go` (get_app_state/press_element/
    set_element_value/scroll_element por la API plana; 5 tests). Parcial 3:
    el `_ =>` del switch con las armas que faltaban ← `agent_native_tools.go` +
    `agent_tools_kit.go` + `remote_ssh.go`: `run_code` como PRIMER caso (cierre
    recursivo del PtcDispatchFn), `read_skill` tras web_fetch (catálogo + freno
    directivo), las 6 git (token GitHub), subagente (lazo ≤20 sobre el proveedor
    `Arc<Mutex<dyn ProviderAdapter + Send>>` de `DispatchParams`, system por
    perfil, filtro `tool_is_mutating` con edits_disabled, truncate 6000),
    todo_write/todo_read (☐/☑ + sqlite del CoworkStore + `ai:todo`),
    task_start (gate de shell, jaula con `ensure_workspace_low_label` ya
    `pub(crate)`, logs `%TEMP%\Estarus-tasks`, seq `task_%d`, hilo de espera) +
    task_stop/task_output (tail 60 líneas), ask_user (evento `ai:ask-question` +
    red de 30 min con el texto exacto del Go), las 15 de computer use con el
    gate maestro, y el default puente → plugins → `mcp_*` → «herramienta no
    disponible». El puente lee del disco (`bridge_context_from_disk`: hosts con
    ai_access + cuenta GitHub activa) y el runner ssh real usa el binario `ssh`
    con BatchMode, `-p`/`-i`, timeout de 90 s y retry único (paridad de
    `runRemoteCommandFromCtx`). 14 tests nuevos → **430 tests en estarus**
    (749 lib en el workspace). `@tauri-apps/api@^2` como devDep del frontend
    (el import del bridge.ts de F8-IVb no resolvía sin ella).
  - **F8-III bindings (3 parciales, 20/11):** el bridge UI del frontend.
    Parcial 1: asiento/updates/IA local/plan/media ← `pure_bridge.go` +
    `appearance.go` + `chat_edits.go` + `media_files.go` +
    `product/preview_live.go`: get_entitlements/get_account_state (rol admin +
    ModuleStore), updates check/status/download/cancel/restart con
    `UpdateManager` estático (`latest()` getter nuevo), get_local_ai_state /
    use_centralita / sync_spark (server_url getter nuevo), picker
    provider/modelos/perfil-core (`resolve_core_profile`), plan
    pending/resolve con `PlanApprovalGate` estático + `GenerGuard`
    (`IsCoworkGenerating`), todos/session-log, apariencia glass
    (appearance.json), «Modificación» (chat_edits.txt), media data-URL 12 MiB
    con sniff de magic bytes y HTML preview 1 MiB en `%TEMP%\Estarus-preview`.
    Además: fix del bug de F8-II (`State<AppState>` → `State<Mutex<AppState>>`,
    pánico en runtime al invocar) y `bridge.ts` con tabla `COMMAND_PARAMS`
    para args posicionales. Parcial 2: `workspace_view.rs` NUEVO
    (ListWorkspaceRoots/ListWorkspaceDir/GetWorkspaceChanges completos con
    numstat, diffs HEAD a 6000 runes y preview sintético de untracked; 9
    tests) + `app_undo_store()` estático (el `a.undo` del Go) + AGENTS.md,
    skills/comandos con plugin_roots, hooks status/set/open. Parcial 3:
    `remote_state.rs` NUEVO (Tailscale `status --json`, connect/disconnect/
    probe/run/add/remove/ai_access sobre el `ssh` del sistema, ListRemoteDir
    find+fallback POSIX, RemoteGitStatus, SetSessionRemoteTarget cd+pwd;
    8 tests) y `github_ui.rs` NUEVO (whoami/status/cuentas/PAT/credencial
    git+gh/repos, probe Centralita /models, GitProjectPull/Push/
    ImportGitHubProject con `set_project_repo_url` nuevo; 7 tests) →
    **454 tests en estarus** (773 lib en el workspace). 88 comandos
    registrados. Sin binding quedan las vistas de motor local (ModelHubPanel),
    Centralita plane, monitor y el CRUD cowork — con sus fases.
- **Guion F5 restante (tras 5f):**
  *Portado ya (además del lote de la mañana):* `parallel` (tabla de
  concurrencia + lote con hilos prestados), `approval` (gate por sesión R37,
  grants R75, auto-deny 10 min, toolNeedsUserConfirm), `plugin_tools` (registro
  de flags), `native_tools` parte pura (parsers de parche SEARCH/REPLACE y
  diffs, clips de lectura que resumen, args tolerantes, diffs UI),
  `grep_find` (walk con skip dirs, globs **, límites 40-100), `partial_write`
  (rescates por marcador CONTINUE, audio-0172, followup INCOMPLETO),
  `fs_actions` (mkdir/rename reales, delete con papelera inyectable),
  `open_path` (enrutado + extracción de objetivo del shell), `git`
  (status/diff/commit/clone/pull/push reales con GIT_ASKPASS), `undo` (lote por
  sesión R39, anillo 200 con R23, restauración con papelera inyectable) y
  `tools` (registro del lazo: módulos de producto, merge de listas, bloques
  Skills y control del ordenador), `tools_kit` (esquemas OpenAI de toda la
  superficie con ToolKitOptions + filtro remoto nota 13), `mcp` (hub MCP stdio
  JSON-RPC 2.0 sin SDK), `search_budget` (frenos Hermes, cuota web por turno
  medusa-abisal, canonicalSearchKey), `prompt` (identidad/taller embebidos con
  include_str!), `plan` (gate por sesión con R62, persistencia con UnixMilli
  vía el helper with_session_mut nuevo del CoworkStore) y `finalize` (cierre
  del artículo con marcador, obra en vuelo respetada).
  *Ojo con dos deadlocks de mutex no-reentrante cazados en el port (el Go reusa
  el lock del caller en las variantes *Locked): cowork backfill (F4) y
  `AgentUndoStore::snapshot_before_tool` → `live_or_last_turn_for` (F5).
  *Mejoras de diseño ya aplicadas:* `TurnContext.cancelled` es el análogo de
  `ctx.Err()`; `apply_hide_window` en native_tools (la SysProcAttr de Go);
  `AgentPolicyStore::at_path` para tests; los callbacks del gate son
  `ApprovalHooks` (hooks + rulesets los conecta el orquestador).
  **Pendiente (tras 6a-6c; lo que queda de F5):**
  1. Despachos reales del puente (ssh_run/ssh_list/github_api con red y
     `RemoteSSH` → F8 junto con el taller remoto; los pies y descriptores ya
     están portados en `bridge.rs` y cableados a `build_native_agent_messages`).
  2. `agent_web_search.go` (red → F6 con httpGetLimited) y `agent_exec_tools.go`
     (276 → F7, shell real windows-sys; `sandbox_windows.go` va con F7/F8).
     `agent_ptc.go` executor (`execRunCodeTool`) va con F8: pide el despacho y
     un runtime JS (candidato `boa_engine`).
  3. Baterías restantes de frenos y cierre: `TestAceptacionEscenaVoxelDesdeCero`
     (necesita el voxel scaffold completo del despachador) y los de
     activity/final_summary que tocan la persistencia del App (F8).
     **En verde tras 6c-III:** también TestIncompleteContinueMarkerNudgesEndInHonestStop
     (el arnés emula el followup INCOMPLETO del write_file real v2-A1) y
     TestFiveHTMLsStillWork — las diez baterías de frenos del inventario van en verde.
  4. Gates completos (**630 tests workspace** = 326 estarus + 314 rules + 5
     runtime + el resto; tsc limpio; vitest 396/396) → commit F5 cerrado → línea.
  *Baterías de frenos ya en verde tras 6c (arnés de aceptación con despachador
  real contra disco):* TestInspectOnlyTurnStopsAtInspectRounds,
  TestIdenticalFailLoopStopsInFourRounds, TestV94EmptyMotorFuse,
  TestAlternatingSearchAgendaLoopStopsInTenRounds,
  TestAlternatingSearchAgendaWritesWhenModelWorks,
  TestAlternatingNudgeRestrictsNextRoundTools,
  TestV95LengthDisguisedPinchFuse, TestV95SafetyRepetitionBlankCountsAsEmpty.
  *Nota de port nueva:* `CoworkStore::with_session_mut` (mutación de una
  sesión + save, el patrón de persistSessionPlan); la fecha límite del plan
  viaja en MILISEGUNDOS (UnixMilli del Go) — un bug de segundos cazado por el
  propio test de persistencia.
  Notas de port ya tomadas: `truncate_head_chars` vive en `agent/mod.rs` (Go lo
  tiene en agent_compact.go); `path_rel` de permission_rules ahora es `pub`; los
  literales `git_clone`/`git_pull`/`git_push`/`run_code`/`shell_powershell`/
  `shell_cmd` van como consts en `agent/mod.rs`.

- **F16 (2/12/2026) — HECHO.** Motor del harness dual. El seam `ProviderAdapter`
  (`provider_adapter.rs`) admite dos impls: `CompletionsProvider` (Rust, default)
  y `PiProvider` (`pi_provider.rs` nuevo). `PiProvider` lanza el sidecar
  `pi-sidecar.js` con `node` (stdin/stdout, 1 JSON por turno) que invoca el
  `complete()` de `@earendil-works/pi-ai` y normaliza a la forma chat-completions;
  el lazo (`core_turn.rs`) no cambia. El enum `HarnessEngine { Estarus, Pi }` vive
  en `model_config.rs` con `parse`/`as_str`/`resolve_harness_engine`/
  `set_harness_engine` (mismo patrón que `core_profile`). Los comandos
  `get_harness_engine`/`set_harness_engine` van en `commands.rs` + registro en
  `main.rs` (invoke_handler = **142**). La UI: `Segmented` [Estarus][Pi] en la
  sección «Estarus» de `SettingsView.tsx`. Dep `@earendil-works/pi-ai@1.7.0`
  fijada en `package.json`, un solo lockfile (`package-lock.json`; fuera
  `pnpm-lock.yaml`). Tests: `test_harness_engine_parse_y_default`,
  `test_resolve_harness_engine`, `test_set_harness_engine`,
  `test_pi_provider_shape`, `test_build_request_con_tools` + el e2e `#[ignore]`
  `test_pi_provider_complete_e2e`. Gates en verde (fmt/clippy/test/tsc/vitest).

- **Bump 0.2.0 → 0.2.1 (3/12/2026) — HECHO.** Sincronizados los 6 sitios de
  versión + los dos `APP_VERSION` de `lib.rs` (runtime) y las cabeceras de `INDICE.md`
  / `HOJA_DE_RUTA.md`. `tooling/check-versions.ps1` → OK en 0.2.1. Puertas en verde:
  `cargo test --workspace -- --include-ignored` = **790** (470+315+5), tsc 0,
  vitest 396/396. Motor de las pruebas Pi: servidor OpenAI-compatible SSE en
  11434. Registro detallado en `docs/PRUEBAS_2026-12-03.md`.

- **Bump 0.2.1 → 0.2.2 (3/12/2026) — HECHO.** Cada modificación sube de versión.
  Lleva los dos fixes post-0.2.1: (a) `publish-release.ps1` lee el `.sig` con la
  versión del tag (`Estarus_${version}_x64-setup.exe.sig`); (b) alias de serde
  `active_provider`→`provider` en `LocalAIConfig` para migrar el `local_ai.json`
  del Go (sin él, `local_chat_ready()` salía `false`). 6 sitios + `APP_VERSION` ×2
  + cabeceras docs en 0.2.2; `check-versions` OK. Puertas: fmt/clippy 0, tsc 0,
  vitest 396/396, tests 463+314+5 (0 fail). Release `v0.2.2` publicada (instalador
  8.987.661 B + `latest.json` firmado `version:0.2.2`). Commit `dcb93db`.

- **Bump 0.2.2 → 0.2.3 (4/12/2026) — HECHO.** Fix del comando que faltaba: el
  panel de Modelos llamaba a `set_centralita_config` (bridge) pero no estaba
  registrado → error «Command set_centralita_config not found». Añadido en
  `src-tauri/src/commands.rs` (guarda URL+clave+modelo y conmuta a centralita,
  paridad con `activate_control_finish`), tabla de parámetros en `bridge.ts`
  (`baseUrl/apiKey/modelId/displayName`) y entrada en el `invoke_handler`
  (→ **142** comandos). 6 sitios + `APP_VERSION` ×2 + cabeceras docs en 0.2.3;
  `check-versions` OK. Puertas: fmt/clippy 0, tsc 0, vitest 396/396, tests
  470+315+5 (0 fail, e2e Pi incluido con el fake SSE). Release `v0.2.3`.

- **Bump 0.2.3 → 0.2.4 (4/12/2026) — HECHO.** Fix del `Command get_local_a_i_state
  not found` y completáu del bridge. (a) `camelToSnake` canónico en `bridge.ts`
  (dos regex: acrónimos `AIBc`→`ai_bc`, `GetCentralitaState`→`get_centralita_state`)
  + tabla `SNAKE_EXCEPTIONS` pa los irregulares de la línea Go (`UseLMStudioModel`→
  `use_lmstudio_model`, los GitHub, …) — con l'algritmu vieyu `GetLocalAIState`
  salía `get_local_a_i_state` y fallaba. (b) Añadíos **29 comandos** que la UI
  llamaba y nun taben registraos: hub local (`set_estarus_hub_settings`,
  `get_model_configs`, `save_model_config`, `get_active_model_config`,
  `get_estarus_models_dir`, `open_estarus_models_folder`, `import_estarus_model`,
  `start_lmstudio_server`), Spark/Centralita (`get_spark_account_status`,
  `sync_spark_account`, `set_centralita_wire`, `clear_centralita_api_key`,
  `select_centralita_spark_profile`, `delete_centralita_spark_profile`,
  `verify_centralita_connection`) y el plano de la consola (`get_centralita_plane`,
  `start/stop_centralita_host`, `set_centralita_global_stop`,
  `set_centralita_listen_addr`, `upsert/delete_centralita_seat`,
  `reset/rotate_centralita_seat_token`, `upsert/delete_centralita_worker`,
  `set_centralita_worker_desired_model`, `probe_centralita_workers`,
  `upsert/delete_centralita_profile`). Nuevos setters en `local_ai.rs`
  (`set_hub_settings` con clamps del Go 512→2048/262144, `-1`=auto-GPU;
  `set_centralita_model`). Deps: `ureq` (sondu real `/v1/account` y `/v1/models`)
  y `tauri-plugin-dialog` 2.9.0 (`import_estarus_model`). El `invoke_handler`
  pasa de 142 a **171** comandos; `bridge.ts` con files `COMMAND_PARAMS` pa los
  nuevos. 6 sitios + `APP_VERSION` ×2 + cabeceras docs en 0.2.4; `check-versions`
  OK. Puertas: fmt/clippy 0, tsc 0, vitest 396/396, tests 471+315+5 (0 fail, e2e
  Pi con fake SSE). Release `v0.2.4`.

- **Bump 0.2.4 → 0.2.5 (4/12/2026) — HECHO.** Fix del panel de Modelos: al
  pulsar «Guardar» la clave guardada y les etiquetes desapaecíen. Causa raíz:
  **dos fontes de verdá** desincronizaes — el motor llee `local_ai.json` y el
  store de perfiles `centralita.json`, y `GetCentralitaState` (en `github_ui.rs`)
  namás llee la primera con `wire:"chat"` y `spark_profiles:[]` fixos. Fix:
  vista **fusionada** `centralita_state_merged()` en `commands.rs` (motor +
  perfiles, con migración del perfil herederu y sincronización automática del
  JSON de perfiles cola config del motor), con paridá del Go: `sparkKeyHint`
  («…»+4 últ. o «••••»), `shortModelLabel`, `publicProfilesLocked` (activu =
  primeru si nun hai activu), `upsertProfileLocked` (mesma clave → refresca y
  activa; clave nueva → perfil nuevu `spark_…`; ensin clave → actualiza l'activu).
  Los 5 comandos del bloque (`get_centralita_state`, `set_centralita_config`,
  `set_centralita_wire`, `clear_centralita_api_key`,
  `select/delete_centralita_spark_profile`) devuelven agora la vista fusionada y
  escriben nes dos fontes; `clear` tamién llimpia la clave del motor;
  `select` sincroniza `active_model` + `centralita_model`. `probe_centralita`
  pasa a públicu en `github_ui.rs` (usáu pola vista).
  6 sitios + `APP_VERSION` ×2 + cabeceras docs en 0.2.5; `check-versions` OK.
  Puertas: fmt/clippy 0, tsc 0, vitest 396/396, tests 471+315+5 (0 fail, e2e
  Pi con fake SSE). Release `v0.2.5`.

## Cómo siguir (próxima sesión)

1. Lleer esti HANDOFF (la historia de fase va arriba→abajo; el guion de la fase en curso
   está en «Guion F5 restante» / «F6 (19/11) — EN CURSO») y `docs/INDICE.md`.
2. **Queda abierto (producto nuevo, no deuda del port):**
   - **Motor local** (ModelHubPanel): la descarga del runtime llama.cpp y el
     subprocess de chat — el binding ya devuelve estado honesto.
   - **Centralita plane** (GetCentralitaPlane/seats): el lado servidor.
   - **Leads / Video**: subsistemas con worker propio (bindings honestos ya).
   - **Instalador NSIS**: `cargo install tauri-cli --locked` y el
     build-release.ps1 genera `release\stable\Estarus-Setup.exe`.
   - Publish del canal: `tooling/scripts/publish-release.ps1` con la clave del
     canal generada (`cargo run -p sign-manifest -- -generate ...`). — tag `v0.2.0`, revisión del
   historial y nota en el HANDOFF de la línea Go. El pipeline de publicación
   del canal (instalador NSIS + manifest firmado con `tooling/sign-manifest`
   + subida) queda para cuando se decida el repositorio de releases.
   - **F16 cerrada** (2/12): motor dual Estarus | Pi con sidecar Node; los
     números van en la tabla de fases. El test e2e del sidecar está `#[ignore]`
     (necesita `node` ≥22 + un motor local en 11434); se corre con
     `cargo test -p estarus --lib -- --include-ignored`.
   **Nota e2e (F11):** el release necesita `--features custom-protocol` para
   embeber `frontend/dist` (sin ella el webview carga el devUrl). Para validar
   visualmente sin devtools: `ESTARUS_PROBE` ya no existe; el truco que
   funcionó fue `eval()` en la webview escribiendo en el DOM + `PrintWindow`
   (las capturas de escritorio no ven las ventanas DComp/WebView2).
3. **Nuevas puertas con F16:** las cinco siguen intactas; el e2e de Pi (el
   único `#[ignore]` nuevo) se suma a los del updater al correr con
   `--include-ignored`.
4. **Convención de commits:** `F<N> (parcial <x>): <qué> ← <ficheros Go> (<detalles>; <N> tests)`.

## Dónde está el código (mapa rápido del agente)

```
crates/estarus/src/agent/
├── mod.rs                  # consts compartidas, TurnContext re-export, helpers
├── core_turn.rs            # EL LAZO: run_core_turn + round_with/without_calls + finish_turn
├── provider.rs             # CompletionsProvider (SSE chat-completions) ← ai_chat_stream.go
├── provider_adapter.rs     # trait ProviderAdapter (el seam del proveedor)
├── round_engine.rs         # motor de ronda en vivo (deltas/heartbeat/stats/preview)
├── wires.rs                # parte pura del paquete wires (tokens, errores, retry, parsers)
├── wire_openai.rs          # wire /v1/responses
├── wire_anthropic.rs       # wire /v1/messages
├── harness.rs              # helpers del lazo (Pensó, batch truncado, visión, persistencia)
├── bridge.rs               # ssh/github: RemoteHost + pies de sesión (despachos → F8)
├── remote_state.rs         # vista de conexiones: Tailscale + connect/probe + taller remoto (F8-III)
├── github_ui.rs            # vista GitHub/Centralita/proyectos git (F8-III)
├── workspace_view.rs       # raíces/listado/cambios git del workspace (F8-III)
├── plugin_tools.rs         # herramientas de plugins (wire/gates/despacho)
├── web_search.rs           # heurísticas + red DuckDuckGo
├── ptc.rs                  # run_code parte pura (executor → F8 con runtime JS)
├── salvage_app.rs          # harness_apply_thought_chunk (despacho inyectable)
├── reviewer_app.rs         # goal reviewer (provider como seam)
├── compact_semantic.rs     # resumen semántico con caché + bitácora
├── plan.rs / approval.rs / undo.rs / parallel.rs / search_budget.rs / turn_state.rs
├── policy.rs / profiles.rs / tool_steps.rs / tools.rs / tools_kit.rs / mcp.rs
├── win32.rs               # SendInput/GDI/EnumWindows/Monitors (windows-sys)
├── wire_openai.rs         # wire /v1/responses
├── wire_anthropic.rs      # wire /v1/messages
├── service.rs             # el despacho de herramientas (execNativeToolCore) + run_agent_turn
├── ptc_exec.rs            # run_code executor con boa_engine
├── salvage_app.rs / reviewer_app.rs / bridge.rs / exec_tools.rs / local_ai.rs (stores/)
└── ... (compact, edit_*, finalize, fs_actions, git, grep_find, mcp, messages_normalize, …)
```

Los seams que F8 debe conectar: `CoreTurnServices` (core_turn.rs) — provider,
execute_batch (el despacho del lote), dispatch_tool, dispatch_salvage, policy/cowork/
plan_gate, workspace_root_for_session, step_tools (el kit), bridge_hosts/github_account/
remote_turn, finalize_todos/reset_plan/write_transcript/emit_final, notify_changes,
force_rewrite. **`run_agent_turn` en service.rs ya los monta** — F8-IVd añade el
sandbox real (SandboxRunner), la UIA, y los despachos del puente al mismo struct.
