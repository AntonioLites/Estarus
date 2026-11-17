//! Hooks (nota 12 §HOOKS de ZCode): scripts del usuario que se disparan en
//! eventos. Port 1:1 de `hooks_store.go` + `hooks_runtime.go`.
//!
//! ZCode soporta exactamente 7 eventos; cualquier otro nombre es un evento no
//! soportado (se ignora y se diagnostica). Config en
//! `%APPDATA%\Estarus\hooks.json` (ZCode las pone en config.json→hooks; Estarus
//! no tiene config central, así que el archivo es propietario, con el mismo
//! esquema interno). Desactivados por defecto: hace falta `"enabled": true`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::stores::data_dir;

pub const HOOK_DEFAULT_TIMEOUT_MS: i64 = 60_000;
pub const HOOK_DEFAULT_MAX_OUTPUT_BYTES: i64 = 20_000;

/// Los 7 eventos soportados (paridad de `hookSupportedEvents`).
pub const HOOK_SUPPORTED_EVENTS: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
];

pub fn hook_event_supported(event: &str) -> bool {
    HOOK_SUPPORTED_EVENTS.contains(&event)
}

/// Paridá de `hookDef`: type "command" corre con shell (timeout en segundos,
/// timeoutMs gana); type "process" corre command+args[] sin shell y solo acepta
/// timeoutMs. Campos mezclados (command+args del otro tipo) se descartan.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HookDef {
    #[serde(rename = "type", default)]
    pub r#type: String,
    #[serde(default)]
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shell: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timeout: i64,
    #[serde(rename = "timeoutMs", default, skip_serializing_if = "is_zero")]
    pub timeout_ms: i64,
    #[serde(
        rename = "statusMessage",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub status_message: String,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

impl HookDef {
    /// Paridá de `hookDef.valid`.
    pub fn valid(&self) -> bool {
        let t = self.r#type.trim().to_lowercase();
        (t == "process" || t == "command") && !self.command.trim().is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HookMatchGroup {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub matcher: String,
    #[serde(default)]
    pub hooks: Vec<HookDef>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HooksFileConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(rename = "timeoutMs", default, skip_serializing_if = "is_zero")]
    pub timeout_ms: i64,
    #[serde(rename = "maxOutputBytes", default, skip_serializing_if = "is_zero")]
    pub max_output_bytes: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, Vec<HookMatchGroup>>,
}

/// Registro de diagnóstico: cada ejecución (disparada, bloqueada, timed-out,
/// fallida) se guarda en un ring buffer para el UI. Paridá de `hookRunRecord`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HookRunRecord {
    #[serde(default)]
    pub event: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub matcher: String,
    #[serde(default)]
    pub outcome: String,
    #[serde(rename = "duration_ms", default)]
    pub duration_ms: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub context: String,
    #[serde(default)]
    pub at: String,
}

/// Lo que la UI muestra en Ajustes → Privacidad. Paridá de `HooksStatus`
/// (bridge `GetHooksStatus`; la puerta del App llega en F8).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HooksStatus {
    pub enabled: bool,
    pub path: String,
    #[serde(rename = "per_event")]
    pub per_event: BTreeMap<String, i64>,
    #[serde(rename = "last_runs")]
    pub last_runs: Vec<HookRunRecord>,
}

#[derive(Debug, Default)]
struct HooksInner {
    cfg: HooksFileConfig,
    last_runs: Vec<HookRunRecord>,
}

#[derive(Default)]
pub struct HooksStore {
    data_dir: PathBuf,
    path: PathBuf,
    inner: RwLock<HooksInner>,
}

impl HooksStore {
    /// Paridá de `newHooksStore`: `%APPDATA%\Estarus\hooks.json`.
    pub fn new() -> Self {
        Self::with_dir(data_dir())
    }

    /// Constructor con la carpeta de datos explícita (los tests de Go montan
    /// el store sobre `t.TempDir()`).
    pub fn with_dir(dir: PathBuf) -> Self {
        let path = dir.join("hooks.json");
        Self {
            data_dir: dir,
            path,
            inner: RwLock::new(HooksInner::default()),
        }
    }

    /// Constructor con la ruta del JSON explícita (la carpeta se deduce).
    pub fn with_path(path: PathBuf) -> Self {
        let data_dir = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            data_dir,
            path,
            inner: RwLock::new(HooksInner::default()),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Paridá de `start`: sin archivo → config vacía + ejemplo en disco; JSON
    /// inválido → config vacía segura (el archivo corrupto no se toca).
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(_) => {
                let mut inner = self.inner.write().unwrap();
                inner.cfg = empty_hooks_config();
                let _ = self.save_locked(&inner.cfg);
                return;
            }
        };
        let mut inner = self.inner.write().unwrap();
        match serde_json::from_slice::<HooksFileConfig>(&raw) {
            Ok(cfg) => inner.cfg = sanitize_hooks_config(cfg),
            Err(_) => inner.cfg = empty_hooks_config(),
        }
    }

    /// Escritura en disco (paridá de `saveLocked`): JSON indentado + `\n`.
    fn save_locked(&self, cfg: &HooksFileConfig) -> Result<(), String> {
        let mut data = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
        data.push(b'\n');
        std::fs::write(&self.path, data).map_err(|e| e.to_string())
    }

    /// Paridá de `enabled`.
    pub fn enabled(&self) -> bool {
        self.inner.read().unwrap().cfg.enabled
    }

    /// Paridá de `setEnabled`.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let mut inner = self.inner.write().unwrap();
        inner.cfg.enabled = enabled;
        self.save_locked(&inner.cfg)
    }

    /// Paridá de `cfgTimeoutMs`.
    pub fn cfg_timeout_ms(&self) -> i64 {
        self.inner.read().unwrap().cfg.timeout_ms
    }

    /// Paridá de `cfgMaxOutputBytes`: <=0 cae al default (20000).
    pub fn cfg_max_output_bytes(&self) -> i64 {
        let v = self.inner.read().unwrap().cfg.max_output_bytes;
        if v <= 0 {
            HOOK_DEFAULT_MAX_OUTPUT_BYTES
        } else {
            v
        }
    }

    /// Paridá de `hooksForEvent`: definiciones cuyo matcher encaxe con al
    /// menos un candidato (caso-sensible regex; matcher ausente = todo).
    /// candidates para eventos de tool = nombre + aliases; para SessionStart =
    /// reason; UserPromptSubmit = texto del prompt; Stop = preview.
    pub fn hooks_for_event(&self, event: &str, candidates: &[String]) -> Vec<HookDef> {
        if candidates.is_empty() {
            return Vec::new();
        }
        let inner = self.inner.read().unwrap();
        if !inner.cfg.enabled {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(groups) = inner.cfg.events.get(event) {
            for group in groups {
                if !group.matcher.is_empty() {
                    let re = match Regex::new(&group.matcher) {
                        Ok(re) => re,
                        Err(_) => continue,
                    };
                    if !candidates.iter().any(|c| re.is_match(c)) {
                        continue;
                    }
                }
                out.extend(group.hooks.iter().cloned());
            }
        }
        out
    }

    /// Paridá de `recordRun`: ring buffer de 25.
    pub fn record_run(&self, rec: HookRunRecord) {
        let mut inner = self.inner.write().unwrap();
        inner.last_runs.push(rec);
        if inner.last_runs.len() > 25 {
            let drop = inner.last_runs.len() - 25;
            inner.last_runs.drain(0..drop);
        }
    }

    /// Paridá de `runsSnapshot`.
    pub fn runs_snapshot(&self) -> Vec<HookRunRecord> {
        self.inner.read().unwrap().last_runs.clone()
    }

    /// Paridá de `countPerEvent`.
    pub fn count_per_event(&self) -> BTreeMap<String, i64> {
        let inner = self.inner.read().unwrap();
        inner
            .cfg
            .events
            .iter()
            .map(|(event, groups)| {
                let n: i64 = groups.iter().map(|g| g.hooks.len() as i64).sum();
                (event.clone(), n)
            })
            .collect()
    }

    /// Paridá de `GetHooksStatus` (sin la indirección del App, que llega en F8).
    pub fn status(&self) -> HooksStatus {
        let enabled = self.enabled();
        HooksStatus {
            enabled,
            path: self.path.to_string_lossy().to_string(),
            per_event: self.count_per_event(),
            last_runs: self.runs_snapshot(),
        }
    }

    /// Paridá de `SetHooksEnabled` (bridge de la UI).
    pub fn set_hooks_enabled(&self, enabled: bool) -> Result<(), String> {
        self.set_enabled(enabled)
    }

    /// Paridá de `OpenHooksConfig`: asegura el archivo hooks.json y devuelve la
    /// ruta. F8: el `openPathInOS` final (abrir con el editor por defecto) es
    /// tarea del puente de `src-tauri`.
    pub fn open_hooks_config(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        if self.path.metadata().is_err() {
            let inner = self.inner.read().unwrap();
            self.save_locked(&inner.cfg)?;
        }
        Ok(self.path.clone())
    }

    /// Paridá de `runHookEvent`: dispara los hooks que encaxan con el evento en
    /// paralelo. Devuelve zero sin coste si no hay hooks habilitados o ninguno
    /// encaxe. F8 (hookStdinBase/hookWorkingDir del App): la identidad del
    /// turno (session_id/turn_id del ctx) y el permission_mode del policy se
    /// añaden al stdin, y el cwd del turno viene de turnWorkspaceRoot; aquí
    /// (paridad con `hooksTestApp` y ctx Background) la base lleva solo el
    /// nombre del evento + el input, y el cwd es la carpeta de datos del store.
    pub fn run_hook_event(
        &self,
        event: &str,
        match_values: &[String],
        input: &serde_json::Map<String, serde_json::Value>,
    ) -> HookOutcome {
        if !self.enabled() {
            return HookOutcome::default();
        }
        let hooks = self.hooks_for_event(event, match_values);
        if hooks.is_empty() {
            return HookOutcome::default();
        }

        let mut base = serde_json::Map::new();
        base.insert(
            "hook_event_name".to_string(),
            serde_json::Value::String(event.to_string()),
        );
        for (k, v) in input {
            base.insert(k.clone(), v.clone());
        }
        let cwd = self.data_dir.clone();

        let results: Vec<SingleHookResult> = std::thread::scope(|scope| {
            let handles: Vec<_> = hooks
                .iter()
                .map(|h| {
                    let store: &HooksStore = self;
                    let base = &base;
                    let cwd = &cwd;
                    scope.spawn(move || store.run_single_hook(h, event, base, cwd))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });

        let mut outcome = HookOutcome::default();
        for res in results {
            outcome.fired += 1;
            if !res.additional.is_empty() {
                if !outcome.additional_context.trim().is_empty() {
                    outcome.additional_context.push('\n');
                }
                outcome.additional_context.push_str(&res.additional);
            }
            if !res.permission.is_empty() {
                outcome.permission = res.permission.clone();
            }
            if res.blocked {
                outcome.blocked = true;
            }
            if res.continue_run {
                outcome.continue_run = true;
            }
            self.record_run(HookRunRecord {
                event: event.to_string(),
                matcher: res.matcher.clone(),
                outcome: res.outcome.clone(),
                duration_ms: res.duration_ms,
                stderr: res.stderr.clone(),
                context: crate::stores::truncate_runes(&res.additional, 120),
                at: hook_stamp(),
            });
        }
        outcome
    }

    /// Paridá de `runSingleHook`: ejecuta un hook individual con su timeout y
    /// parsea su stdout como JSON estricto. Exit 0 = pasa, exit 2 = bloquear
    /// (deny), otro ≠0 = error (el stderr se devuelve como feedback, nunca
    /// rompe la tool).
    pub fn run_single_hook(
        &self,
        h: &HookDef,
        _event: &str,
        base: &serde_json::Map<String, serde_json::Value>,
        cwd: &Path,
    ) -> SingleHookResult {
        let start = std::time::Instant::now();
        let mut res = SingleHookResult {
            outcome: "fired".to_string(),
            ..Default::default()
        };

        let session_id = base
            .get("session_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let project_dir = cwd.to_string_lossy().to_string();
        let timeout = resolve_hook_timeout(h, self.cfg_timeout_ms());
        let max_out = self.cfg_max_output_bytes() as usize;

        let mut cmd = match build_hook_command(h, &project_dir, &session_id) {
            Some(cmd) => cmd,
            None => {
                res.outcome = "error".to_string();
                res.stderr = "comando vacío".to_string();
                res.duration_ms = start.elapsed().as_millis() as i64;
                return res;
            }
        };
        let _ = cmd.current_dir(cwd);
        cmd.envs(hook_env_for(&project_dir, &session_id));

        let stdin_bytes = serde_json::to_vec(base).unwrap_or_default();
        use std::process::Stdio;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(_) => {
                // Go: cmd.Run falla sin ExitError → outcome error, stderr vacío.
                res.outcome = "error".to_string();
                res.duration_ms = start.elapsed().as_millis() as i64;
                return res;
            }
        };

        // El stdin se escribe en un hilo propio: el hijo puede no leerlo y el
        // pipe lleno bloquearía (Go usa bytes.NewReader en cmd.Stdin).
        let mut stdin = child.stdin.take();
        let stdin_thread = std::thread::spawn(move || {
            if let Some(s) = stdin.as_mut() {
                let _ = s.write_all(&stdin_bytes);
            }
            drop(stdin);
        });

        let stdout = child
            .stdout
            .take()
            .map(|s| std::thread::spawn(move || read_limited(s, max_out)));
        let stderr = child
            .stderr
            .take()
            .map(|s| std::thread::spawn(move || read_limited(s, 800)));

        // Espera con timeout (paridad de exec.CommandContext + kill al expirar).
        let deadline = start + std::time::Duration::from_millis(timeout as u64);
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        timed_out = true;
                        break child.wait().ok();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break None,
            }
        };
        let _ = stdin_thread.join();
        let stdout_bytes = match stdout {
            Some(t) => t.join().unwrap_or_default(),
            None => Vec::new(),
        };
        let stderr_bytes = match stderr {
            Some(t) => t.join().unwrap_or_default(),
            None => Vec::new(),
        };
        res.duration_ms = start.elapsed().as_millis() as i64;

        if timed_out {
            res.outcome = "timeout".to_string();
            res.stderr = format!("tiempo de espera superado ({timeout} ms)");
            return res;
        }
        match status {
            Some(st) if st.code() == Some(2) => {
                res.outcome = "blocked".to_string();
                res.blocked = true;
                res.stderr = crate::stores::truncate_runes(&stderr_text(&stderr_bytes), 400);
                res
            }
            Some(st) if !st.success() => {
                res.outcome = "error".to_string();
                res.stderr = crate::stores::truncate_runes(&stderr_text(&stderr_bytes), 400);
                res
            }
            _ => {
                parse_hook_stdout(&mut res, &stdout_bytes);
                res
            }
        }
    }
}

fn stderr_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

/// `limitedBuffer` de Go: lee hasta EOF pero solo retiene los primeros limit
/// bytes (el resto se drena para no bloquear al hijo).
fn read_limited<R: Read>(mut reader: R, limit: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if kept.len() < limit {
                    let room = limit - kept.len();
                    kept.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
            Err(_) => break,
        }
    }
    kept
}

/// Parseo del stdout JSON estricto (paridad del final de `runSingleHook`).
fn parse_hook_stdout(res: &mut SingleHookResult, stdout_bytes: &[u8]) {
    let raw = String::from_utf8_lossy(stdout_bytes).trim().to_string();
    if raw.is_empty() {
        return;
    }
    let parsed: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => {
            res.outcome = "error".to_string();
            res.stderr = "salida JSON inválida".to_string();
            return;
        }
    };
    let obj = match parsed.as_object() {
        Some(obj) => obj,
        None => {
            res.outcome = "error".to_string();
            res.stderr = "salida JSON inválida".to_string();
            return;
        }
    };
    for key in obj.keys() {
        if !HOOK_OUTPUT_SCHEMA.contains(&key.as_str()) {
            res.outcome = "error".to_string();
            res.stderr = format!("key no soportada: {key}");
            return;
        }
    }
    if let Some(serde_json::Value::String(text)) = obj.get("additionalContext") {
        if !text.trim().is_empty() {
            res.additional = text.trim().to_string();
        }
    }
    let mut perm = obj
        .get("permissionDecision")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if perm.is_empty() {
        perm = obj.get("permission").and_then(|v| v.as_str()).unwrap_or("");
    }
    match perm {
        "allow" | "ask" | "deny" => {
            res.permission = perm.to_string();
            if perm == "deny" {
                res.blocked = true;
                if res.outcome == "fired" {
                    res.outcome = "blocked".to_string();
                }
            }
        }
        _ => {}
    }
    if let Some(serde_json::Value::Bool(true)) = obj.get("continue") {
        res.continue_run = true;
    }
}

/// Resultado de un hook individual (paridá de `singleHookResult`).
#[derive(Debug, Clone, Default)]
pub struct SingleHookResult {
    pub additional: String,
    pub permission: String,
    pub blocked: bool,
    pub continue_run: bool,
    pub outcome: String,
    pub matcher: String,
    pub duration_ms: i64,
    pub stderr: String,
}

/// Agrega el resultado de disparar todos los hooks de un evento (paridá de
/// `hookOutcome`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookOutcome {
    pub additional_context: String,
    /// allow | ask | deny (último no-vacío gana)
    pub permission: String,
    /// exit 2 o permission deny
    pub blocked: bool,
    /// Stop: {"continue": true}
    pub continue_run: bool,
    pub fired: i64,
}

impl HookOutcome {
    pub fn empty(&self) -> bool {
        !self.blocked
            && !self.continue_run
            && self.permission.is_empty()
            && self.additional_context.trim().is_empty()
    }
}

/// Keys aceptadas en el stdout JSON de un hook (paridad de
/// `hookOutputSchema`). Estricto estilo ZCode: una key extra declara con fallo
/// la ejecución (se dropea, nunca rompe la tool).
const HOOK_OUTPUT_SCHEMA: [&str; 4] = [
    "additionalContext",
    "permissionDecision",
    "permission",
    "continue",
];

pub fn empty_hooks_config() -> HooksFileConfig {
    HooksFileConfig::default()
}

/// Paridá de `sanitizeHooksConfig`: descarta eventos no soportados y hooks con
/// formato malo. Un matcher inválido nunca hace match (se ignora en silencio,
/// no falla).
pub fn sanitize_hooks_config(cfg: HooksFileConfig) -> HooksFileConfig {
    let mut clean = cfg;
    if clean.max_output_bytes < 0 {
        clean.max_output_bytes = 0;
    }
    let mut filtered = BTreeMap::new();
    for (event, groups) in clean.events {
        if !hook_event_supported(&event) {
            continue;
        }
        let mut out = Vec::new();
        for group in groups {
            if !group.matcher.is_empty() && Regex::new(&group.matcher).is_err() {
                continue; // matcher inválido: nunca match
            }
            let hooks: Vec<HookDef> = group.hooks.iter().filter(|h| h.valid()).cloned().collect();
            if hooks.is_empty() {
                continue;
            }
            out.push(HookMatchGroup {
                matcher: group.matcher.clone(),
                hooks,
            });
        }
        if !out.is_empty() {
            filtered.insert(event, out);
        }
    }
    clean.events = filtered;
    clean
}

/// Paridá de `resolveHookTimeout`: timeoutMs → timeout×1000 → config-level
/// timeoutMs → 60000.
pub fn resolve_hook_timeout(h: &HookDef, cfg_timeout_ms: i64) -> i64 {
    if h.timeout_ms > 0 {
        return h.timeout_ms;
    }
    if h.timeout > 0 {
        return h.timeout * 1000;
    }
    if cfg_timeout_ms > 0 {
        return cfg_timeout_ms;
    }
    HOOK_DEFAULT_TIMEOUT_MS
}

/// Paridá de `hookToolAliases`: nombres alternativos estilo ZCode de una tool
/// de Estarus, para que las configs existentes (matcher "Write|Edit", etc.)
/// puedan apuntar a escribir/editaciones/etc. El primer elemento es siempre el
/// nombre original (lowercase).
pub fn hook_tool_aliases(name: &str) -> Vec<String> {
    let raw = name.trim().to_lowercase();
    if raw.is_empty() {
        return Vec::new();
    }
    let mut out = vec![raw.clone()];
    match raw.as_str() {
        "read_file" | "list_dir" | "grep" | "find" | "web_fetch" | "open_path" => {
            out.push("Read".to_string());
            if raw == "grep" {
                out.push("Grep".to_string());
            }
        }
        "write_file" => out.push("Write".to_string()),
        "edit_file" | "apply_patch" => {
            out.extend(["Edit", "Write", "ApplyPatch"].map(String::from));
        }
        "run_cmd" | "run_powershell" => {
            out.extend(["Bash", "Shell"].map(String::from));
        }
        "web_search" => out.push("WebSearch".to_string()),
        "read_skill" => {
            out.extend(["Read", "Skill"].map(String::from));
        }
        _ => {}
    }
    out
}

/// Paridá de `joinHookContext`: concatena contextos adicionales no-vacíos de
/// distintos hooks en un solo bloque de feedback.
pub fn join_hook_context(parts: &[&str]) -> String {
    let non_empty: Vec<&str> = parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    non_empty.join("\n")
}

/// Paridá de `isHookFailureStep`: detecta un paso fallido (toolFail) para
/// despachar PostToolUseFailure en vez de PostToolUse. En Go recibe el
/// `AgentToolStep` y mira su Content; el step vive en el runtime del agente.
pub fn is_hook_failure_step(content: &str) -> bool {
    content.trim().starts_with("Error:")
}

fn hook_template_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").unwrap())
}

/// Paridá de `expandHookVars`: sustituye ${ZCODE_PROJECT_DIR} /
/// ${CLAUDE_PROJECT_DIR} y ${ZCODE_SESSION_ID} / ${CLAUDE_SESSION_ID} /
/// ${CLAUDE_CODE_SESSION_ID} en el comando y en cada argumento. Variable
/// desconocida → vacía. Las mismas variables se inyectan también como env.
pub fn expand_hook_vars(text: &str, project_dir: &str, session_id: &str) -> String {
    if text.is_empty() {
        return text.to_string();
    }
    hook_template_re()
        .replace_all(text, |caps: &regex::Captures| match &caps[1] {
            "ZCODE_PROJECT_DIR" | "CLAUDE_PROJECT_DIR" => project_dir.to_string(),
            "ZCODE_SESSION_ID" | "CLAUDE_SESSION_ID" | "CLAUDE_CODE_SESSION_ID" => {
                session_id.to_string()
            }
            _ => String::new(),
        })
        .to_string()
}

/// Paridá de `hookEnvFor`. En Go devuelve environ+extras para `cmd.Env`; en
/// Rust `Command` hereda el entorno del padre, así que solo se devuelven las
/// variables extra que se inyectan con `Command::envs`.
pub fn hook_env_for(project_dir: &str, session_id: &str) -> Vec<(String, String)> {
    let mut env = Vec::new();
    if !project_dir.is_empty() {
        env.push(("ZCODE_PROJECT_DIR".to_string(), project_dir.to_string()));
        env.push(("CLAUDE_PROJECT_DIR".to_string(), project_dir.to_string()));
    }
    if !session_id.is_empty() {
        env.push(("ZCODE_SESSION_ID".to_string(), session_id.to_string()));
        env.push(("CLAUDE_SESSION_ID".to_string(), session_id.to_string()));
        env.push(("CLAUDE_CODE_SESSION_ID".to_string(), session_id.to_string()));
    }
    env
}

/// Paridá de `buildHookCommand`: construye el Command según type. process corre
/// sin shell; command corre con shell (cmd default, powershell si
/// "shell": "powershell"). El timeout lo aplica el llamador con wait+kill.
pub fn build_hook_command(
    h: &HookDef,
    project_dir: &str,
    session_id: &str,
) -> Option<std::process::Command> {
    let command = expand_hook_vars(&h.command, project_dir, session_id);
    if command.trim().is_empty() {
        return None;
    }
    match h.r#type.trim().to_lowercase().as_str() {
        "process" => {
            let mut cmd = std::process::Command::new(&command);
            for arg in &h.args {
                cmd.arg(expand_hook_vars(arg, project_dir, session_id));
            }
            Some(cmd)
        }
        "command" => {
            if h.shell.trim().eq_ignore_ascii_case("powershell") {
                let mut cmd = std::process::Command::new("powershell");
                cmd.args(["-NoProfile", "-Command", &command]);
                Some(cmd)
            } else {
                let mut cmd = std::process::Command::new("cmd");
                cmd.args(["/d", "/s", "/c", &command]);
                Some(cmd)
            }
        }
        _ => None,
    }
}

/// Momento UTC en RFC3339Nano para los registros de diagnóstico (paridad de
/// `hookStamp`; los ceros finales de la fracción se recortan como en Go).
pub fn hook_stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let base = crate::stores::format_rfc3339(now.as_secs() as i64);
    let mut frac = format!("{:09}", now.subsec_nanos());
    while frac.ends_with('0') {
        frac.pop();
    }
    if frac.is_empty() {
        base
    } else {
        format!("{}.{frac}Z", &base[..base.len() - 1])
    }
}

// F8 (hooks_runtime.go): lo que queda del runtime y vive en el App —
// `withHookAsk`/`hookAskFromContext` (alcance único de la llamada por ctx),
// `hookStdinBase` (session_id/turn_id del ctx + permission_mode del policy),
// `hookWorkingDir` (raíz del workspace del turno), `runHookEvent`/`runSingleHook`
// como métodos del App con el parent ctx del turno (R80) y su uso desde
// `executeNativeToolContext`, `awaitToolApproval`, `startCoworkTurn`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    fn new_test_hooks_store(tag: &str) -> HooksStore {
        let dir = temp_dir(tag);
        let store = HooksStore::with_dir(PathBuf::from(&dir));
        store.start();
        store
    }

    fn write_hooks_config(path: &Path, json_content: &str) {
        std::fs::write(path, json_content).expect("write hooks config");
    }

    /// testHookEcho: hook type process que ejecuta un .cmd real que imprime un
    /// JSON como stdout (evita los problemas de quoting de CreateProcess).
    fn test_hook_echo(tag: &str, json_content: &str) -> HookDef {
        let path = PathBuf::from(temp_dir(tag)).join("hook.cmd");
        let content = format!("@echo off\r\necho {json_content}\r\n");
        std::fs::write(&path, content).expect("write hook script");
        HookDef {
            r#type: "process".to_string(),
            command: path.to_string_lossy().to_string(),
            ..Default::default()
        }
    }

    fn test_hook_exit(code: i32) -> HookDef {
        HookDef {
            r#type: "process".to_string(),
            command: "cmd".to_string(),
            args: vec!["/d".into(), "/c".into(), format!("exit {code}")],
            ..Default::default()
        }
    }

    fn set_cfg(store: &HooksStore, cfg: HooksFileConfig) {
        store.inner.write().unwrap().cfg = cfg;
    }

    const HOOKS_FIXTURE: &str = r#"{
  "enabled": true,
  "timeoutMs": 5000,
  "events": {
    "PreToolUse": [
      { "matcher": "Write|Edit", "hooks": [
        { "type": "command", "command": "echo pre", "timeout": 2 }
      ] },
      { "hooks": [
        { "type": "process", "command": "python", "args": ["-c", "pass"], "timeoutMs": 900 }
      ] }
    ],
    "Stop": [
      { "matcher": "(", "hooks": [ { "type": "command", "command": "echo invalida" } ] }
    ],
    "Nope": [
      { "hooks": [ { "type": "command", "command": "echo nada" } ] }
    ]
  }
}"#;

    /// Espejo de `TestHooksStoreLoadsAndValidates`.
    #[test]
    fn test_hooks_store_loads_and_validates() {
        let store = new_test_hooks_store("hooks_loads");
        write_hooks_config(store.path(), HOOKS_FIXTURE);
        store.start();
        assert!(
            store.enabled(),
            "con enabled:true el store debería estar encendido"
        );

        let per = store.count_per_event();
        assert_eq!(
            per.get("Nope").copied().unwrap_or(0),
            0,
            "evento no soportado Nope debería descartarse"
        );
        assert_eq!(
            per.get("PreToolUse").copied().unwrap_or(0),
            2,
            "PreToolUse debería tener 2 hooks"
        );
        assert_eq!(
            per.get("Stop").copied().unwrap_or(0),
            0,
            "el grupo Stop con regex inválida debería caerse"
        );
    }

    /// Espejo de `TestHooksStoreDisabledByDefault`.
    #[test]
    fn test_hooks_store_disabled_by_default() {
        let store = new_test_hooks_store("hooks_default");
        // archivo ausente → ejemplo disabled
        assert!(
            !store.enabled(),
            "sin archivo los hooks deberían estar desactivados"
        );
        let raw =
            std::fs::read_to_string(store.path()).expect("debería crearse el archivo de ejemplo");
        assert!(
            raw.contains("\"enabled\": false"),
            "ejemplo debería llevar enabled:false: {raw}"
        );
    }

    /// Espejo de `TestHookMatcherAliases`.
    #[test]
    fn test_hook_matcher_aliases() {
        let store = new_test_hooks_store("hooks_aliases");
        write_hooks_config(
            store.path(),
            r#"{
  "enabled": true,
  "events": { "PreToolUse": [ { "matcher": "Write|Edit", "hooks": [ { "type": "command", "command": "echo x" } ] } ] }
}"#,
        );
        store.start();

        // write_file encaxe con el alias Write; un nombre no relacionado no.
        let aliases = hook_tool_aliases("write_file");
        let hooks = store.hooks_for_event("PreToolUse", &aliases);
        assert_eq!(hooks.len(), 1, "write_file debería encaxar con Write");
        let aliases = hook_tool_aliases("web_search");
        let hooks = store.hooks_for_event("PreToolUse", &aliases);
        assert_eq!(
            hooks.len(),
            0,
            "web_search no debería encaxar con Write|Edit"
        );

        let alias = hook_tool_aliases("apply_patch");
        assert!(
            alias.iter().any(|c| c == "ApplyPatch"),
            "apply_patch debería aliás a ApplyPatch: {alias:?}"
        );
    }

    /// Espejo de `TestHookInvalidRegexNeverMatches`.
    #[test]
    fn test_hook_invalid_regex_never_matches() {
        let store = new_test_hooks_store("hooks_regex");
        write_hooks_config(
            store.path(),
            r#"{
  "enabled": true,
  "events": { "PreToolUse": [ { "matcher": "(", "hooks": [ { "type": "command", "command": "echo x" } ] } ] }
}"#,
        );
        store.start();
        let aliases = hook_tool_aliases("read_file");
        let hooks = store.hooks_for_event("PreToolUse", &aliases);
        assert_eq!(hooks.len(), 0, "regex inválida nunca debería match");
    }

    /// Espejo de `TestHookInvalidTypeDropped`.
    #[test]
    fn test_hook_invalid_type_dropped() {
        let store = new_test_hooks_store("hooks_type");
        write_hooks_config(
            store.path(),
            r#"{
  "enabled": true,
  "events": { "PostToolUse": [
    { "hooks": [
      { "type": "prompt", "command": "?", "prompt": "evaluación" },
      { "type": "command", "command": "echo ok" }
    ] }
  ] }
}"#,
        );
        store.start();
        let hooks = store.hooks_for_event("PostToolUse", &["read_file".to_string()]);
        assert_eq!(hooks.len(), 1, "solo el type command debería sobrevivir");
    }

    /// Espejo de `TestResolveHookTimeoutPrecedence`.
    #[test]
    fn test_resolve_hook_timeout_precedence() {
        let mk = |timeout_ms: i64, timeout: i64| HookDef {
            timeout_ms,
            timeout,
            ..Default::default()
        };
        let cases: Vec<(HookDef, i64, i64)> = vec![
            (mk(150, 2), 100, 150),
            (mk(0, 2), 100, 2000),
            (mk(0, 0), 750, 750),
            (mk(0, 0), 0, HOOK_DEFAULT_TIMEOUT_MS),
        ];
        for (i, (hook, cfg_timeout, want)) in cases.into_iter().enumerate() {
            assert_eq!(resolve_hook_timeout(&hook, cfg_timeout), want, "caso {i}");
        }
    }

    /// Espejo de `TestHooksSetEnabledPersists`.
    #[test]
    fn test_hooks_set_enabled_persists() {
        let dir = temp_dir("hooks_persist");
        let store = HooksStore::with_dir(PathBuf::from(&dir));
        store.start();
        store.set_enabled(true).expect("setEnabled");

        let reloaded = HooksStore::with_dir(PathBuf::from(&dir));
        reloaded.start();
        assert!(
            reloaded.enabled(),
            "el enable debería persistir en el archivo"
        );
    }

    /// Espejo de `TestHooksStoreRingBuffer`.
    #[test]
    fn test_hooks_store_ring_buffer() {
        let store = new_test_hooks_store("hooks_ring");
        for _ in 0..30 {
            store.record_run(HookRunRecord {
                event: "Stop".to_string(),
                outcome: "fired".to_string(),
                at: hook_stamp(),
                ..Default::default()
            });
        }
        assert!(
            store.runs_snapshot().len() <= 25,
            "el ring buffer no debería superar 25"
        );
    }

    // --- hooks_runtime_test.go ---

    /// Espejo de `TestRunHookEventCollectsAdditionalContext`.
    #[test]
    fn test_run_hook_event_collects_additional_context() {
        let store = new_test_hooks_store("hooks_run_ctx");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PreToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: "Read".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_run_echo1",
                    r#"{"additionalContext":"hola desde hook"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("tool_name".into(), serde_json::json!("read_file"));
        let aliases = hook_tool_aliases("read_file");
        let outcome = store.run_hook_event("PreToolUse", &aliases, &input);
        assert_eq!(outcome.fired, 1, "espera 1 hook disparado");
        assert!(
            outcome.additional_context.contains("hola desde hook"),
            "additionalContext no recolectado: {:?}",
            outcome.additional_context
        );
        let runs = store.runs_snapshot();
        assert_eq!(runs.len(), 1, "registro de diagnóstico inesperado");
        assert_eq!(runs[0].outcome, "fired");
    }

    /// Espejo de `TestRunHookEventExit2Blocks`.
    #[test]
    fn test_run_hook_event_exit_2_blocks() {
        let store = new_test_hooks_store("hooks_run_exit2");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PreToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![test_hook_exit(2)],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("tool_name".into(), serde_json::json!("write_file"));
        let outcome = store.run_hook_event("PreToolUse", &["write_file".to_string()], &input);
        assert!(outcome.blocked, "exit 2 debería bloquear");
        let runs = store.runs_snapshot();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "blocked", "registro del bloque inesperado");
    }

    /// Espejo de `TestRunHookEventTimeout`.
    #[test]
    fn test_run_hook_event_timeout() {
        let store = new_test_hooks_store("hooks_run_timeout");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PostToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![HookDef {
                    r#type: "process".to_string(),
                    command: "cmd".to_string(),
                    args: vec!["/d".into(), "/c".into(), "ping -n 3 127.0.0.1 >nul".into()],
                    timeout_ms: 100,
                    ..Default::default()
                }],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("tool_name".into(), serde_json::json!("read_file"));
        let outcome = store.run_hook_event("PostToolUse", &["read_file".to_string()], &input);
        assert_eq!(outcome.fired, 1, "el hook debería marcar-fired");
        let runs = store.runs_snapshot();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "timeout", "espera timeout");
        assert!(
            runs[0].stderr.contains("tiempo de espera"),
            "stderr sin aviso de timeout: {:?}",
            runs[0].stderr
        );
    }

    /// Espejo de `TestRunHookEventStrictJSONRejectsExtraKey`.
    #[test]
    fn test_run_hook_event_strict_json_rejects_extra_key() {
        let store = new_test_hooks_store("hooks_run_extra");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "Stop".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![test_hook_echo(
                    "hooks_run_echo2",
                    r#"{"additionalContext":"ok","extra":1}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("response_preview".into(), serde_json::json!("respuesta"));
        let outcome = store.run_hook_event("Stop", &["respuesta".to_string()], &input);
        assert!(
            outcome.additional_context.is_empty(),
            "con key extra el contexto debería dropearse"
        );
        let runs = store.runs_snapshot();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "error", "espera error por key extra");
    }

    /// Espejo de `TestRunHookEventStdinReachesScript`.
    #[test]
    fn test_run_hook_event_stdin_reaches_script() {
        let _g = env_lock();
        let ps1 = PathBuf::from(temp_dir("hooks_run_stdin")).join("stdin-echo.ps1");
        let script = "$in = [Console]::In.ReadToEnd() | ConvertFrom-Json\n".to_string()
            + "[pscustomobject]@{ additionalContext = \"leo:\" + $in.tool_name } | ConvertTo-Json -Compress\n";
        std::fs::write(&ps1, script).expect("write ps1");

        let store = new_test_hooks_store("hooks_run_stdin_store");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PreToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![HookDef {
                    r#type: "process".to_string(),
                    command: "powershell".to_string(),
                    args: vec![
                        "-NoProfile".into(),
                        "-ExecutionPolicy".into(),
                        "Bypass".into(),
                        "-File".into(),
                        ps1.to_string_lossy().to_string(),
                    ],
                    ..Default::default()
                }],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("tool_name".into(), serde_json::json!("web_fetch"));
        let outcome = store.run_hook_event("PreToolUse", &["web_fetch".to_string()], &input);
        assert!(
            outcome.additional_context.contains("leo:web_fetch"),
            "el script debería ver tool_name en stdin, se obtuvo {:?}",
            outcome.additional_context
        );
    }

    /// Espejo de `TestRunHookEventContinueRequested`.
    #[test]
    fn test_run_hook_event_continue_requested() {
        let store = new_test_hooks_store("hooks_run_continue");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "Stop".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![test_hook_echo(
                    "hooks_run_echo3",
                    r#"{"continue":true,"additionalContext":"sigo"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("response_preview".into(), serde_json::json!("parte uno"));
        let outcome = store.run_hook_event("Stop", &["parte uno".to_string()], &input);
        assert!(
            outcome.continue_run,
            "continue:true debería pedir continuación"
        );
        assert!(
            outcome.additional_context.contains("sigo"),
            "additionalContext perdido"
        );
    }

    /// Espejo de `TestExpandHookVarsAndEnv`.
    #[test]
    fn test_expand_hook_vars_and_env() {
        let got = expand_hook_vars(
            "cmd ${ZCODE_PROJECT_DIR} ${CLAUDE_SESSION_ID} ${UNKNOWN_VAR}",
            "C:\\proyecto",
            "sess-1",
        );
        assert!(
            got.contains("cmd C:\\proyecto sess-1 "),
            "expansión de variables incorrecta: {got:?}"
        );
        let env = hook_env_for("C:\\proyecto", "sess-1");
        let joined = env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("|");
        assert!(
            joined.contains("ZCODE_PROJECT_DIR=C:\\proyecto")
                && joined.contains("CLAUDE_SESSION_ID=sess-1"),
            "env vars no inyectadas: {joined}"
        );
    }

    // --- hooks_integration_test.go: las puras (sin el runtime del agente) ---

    /// Espejo de `TestSessionStartFiresForStartupReason`.
    #[test]
    fn test_session_start_fires_for_startup_reason() {
        let store = new_test_hooks_store("hooks_int_session");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "SessionStart".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo1",
                    r#"{"additionalContext":"bienvenida"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert("reason".into(), serde_json::json!("startup"));
        let outcome = store.run_hook_event("SessionStart", &["startup".to_string()], &input);
        assert_eq!(outcome.fired, 1, "SessionStart startup no procesado");
        assert!(
            outcome.additional_context.contains("bienvenida"),
            "contexto de bienvenida perdido: {:?}",
            outcome.additional_context
        );
    }

    /// Espejo de `TestStopHookRunsAtTurnEnd`.
    #[test]
    fn test_stop_hook_runs_at_turn_end() {
        let store = new_test_hooks_store("hooks_int_stop");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "Stop".to_string(),
            vec![HookMatchGroup {
                matcher: String::new(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo2",
                    r#"{"additionalContext":"resumen","continue":false}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);

        let mut input = serde_json::Map::new();
        input.insert(
            "response_preview".into(),
            serde_json::json!("respuesta final"),
        );
        let outcome = store.run_hook_event("Stop", &["respuesta final".to_string()], &input);
        assert_eq!(
            outcome.fired, 1,
            "Stop debería dispararse en el final del turno"
        );
        assert!(
            outcome.additional_context.contains("resumen"),
            "contexto perdido: {:?}",
            outcome.additional_context
        );
    }

    // --- hooks_integration_test.go: las que necesitan el runtime del agente
    // (executeNativeToolContext, awaitToolApproval, startCoworkTurn) — se
    // saltan hasta F8 con la aserción Go documentada. ---

    /// Espejo de `TestPreToolUseDenyBlocksTool` (F8: necesita
    /// `executeNativeToolContext`, el policy y el gate de aprobación del
    /// agente; el hook con exit 2 debe denegar read_file antes de tocar el
    /// disco con "denegado por hook").
    #[test]
    #[ignore = "necesita el runtime del agente (executeNativeToolContext), llega en F8"]
    fn test_pre_tool_use_deny_blocks_tool() {
        let store = new_test_hooks_store("hooks_int_deny");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PreToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: "Read".to_string(),
                hooks: vec![test_hook_exit(2)],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("read_file");
        assert!(!store.hooks_for_event("PreToolUse", &aliases).is_empty());
        // F8: `a.executeNativeToolContext(ctx, nativeToolReadFile, ...)` debe
        // contener "denegado por hook".
    }

    /// Espejo de `TestPreToolUsePermissionDecisionDeny` (F8: hook que imprime
    /// `{"permissionDecision":"deny"}` debe denegar write_file con "denegado
    /// por hook" vía `executeNativeToolContext`).
    #[test]
    #[ignore = "necesita el runtime del agente (executeNativeToolContext), llega en F8"]
    fn test_pre_tool_use_permission_decision_deny() {
        let store = new_test_hooks_store("hooks_int_perm_deny");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PreToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: "Write".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo3",
                    r#"{"permissionDecision":"deny"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("write_file");
        assert_eq!(store.hooks_for_event("PreToolUse", &aliases).len(), 1);
        // F8: la denegación la aplica el executor de tools nativas.
    }

    /// Espejo de `TestPostToolUseAppendsAdditionalContext` (F8: el
    /// additionalContext del hook PostToolUse se appendea al resultado de la
    /// tool en `executeNativeToolContext`).
    #[test]
    #[ignore = "necesita el runtime del agente (executeNativeToolContext), llega en F8"]
    fn test_post_tool_use_appends_additional_context() {
        let store = new_test_hooks_store("hooks_int_post");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PostToolUse".to_string(),
            vec![HookMatchGroup {
                matcher: "Read".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo4",
                    r#"{"additionalContext":"feedback-del-hook"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);
        let dir = temp_dir("hooks_int_post_dir");
        let path = PathBuf::from(&dir).join("datos.txt");
        std::fs::write(&path, "contenido local").expect("write datos");
        let aliases = hook_tool_aliases("read_file");
        assert_eq!(store.hooks_for_event("PostToolUse", &aliases).len(), 1);
        // F8: el paso conserva "contenido local" y añade "feedback-del-hook".
    }

    /// Espejo de `TestPostToolUseFailureEventFires` (F8: PostToolUseFailure se
    /// dispara cuando el paso es fallido — `isHookFailureStep` — desde el
    /// executor de tools).
    #[test]
    #[ignore = "necesita el runtime del agente (executeNativeToolContext), llega en F8"]
    fn test_post_tool_use_failure_event_fires() {
        let store = new_test_hooks_store("hooks_int_fail");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PostToolUseFailure".to_string(),
            vec![HookMatchGroup {
                matcher: "Read".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo5",
                    r#"{"additionalContext":"falla comentada"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("read_file");
        assert_eq!(
            store.hooks_for_event("PostToolUseFailure", &aliases).len(),
            1
        );
        assert!(is_hook_failure_step("Error: no existe"));
        // F8: el paso de read_file sobre fichero ausente debe traer
        // "falla comentada".
    }

    /// Espejo de `TestPermissionRequestHookAllowsWithoutPrompt` (F8: el hook
    /// PermissionRequest con `{"permissionDecision":"allow"}` debe permitir la
    /// tool sin pedir confirmación vía `awaitToolApproval`).
    #[test]
    #[ignore = "necesita el gate de aprobación del agente (awaitToolApproval), llega en F8"]
    fn test_permission_request_hook_allows_without_prompt() {
        let store = new_test_hooks_store("hooks_int_allow");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PermissionRequest".to_string(),
            vec![HookMatchGroup {
                matcher: "Write".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo6",
                    r#"{"permissionDecision":"allow"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("write_file");
        assert_eq!(
            store.hooks_for_event("PermissionRequest", &aliases).len(),
            1
        );
        // F8: `a.awaitToolApproval(nativeToolWriteFile, ...)` debe ser true.
    }

    /// Espejo de `TestPermissionRequestHookDenies` (F8: hook con exit 2 en
    /// PermissionRequest debe rechazar la tool en `awaitToolApproval`).
    #[test]
    #[ignore = "necesita el gate de aprobación del agente (awaitToolApproval), llega en F8"]
    fn test_permission_request_hook_denies() {
        let store = new_test_hooks_store("hooks_int_deny2");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "PermissionRequest".to_string(),
            vec![HookMatchGroup {
                matcher: "Write".to_string(),
                hooks: vec![test_hook_exit(2)],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("write_file");
        assert_eq!(
            store.hooks_for_event("PermissionRequest", &aliases).len(),
            1
        );
        // F8: `a.awaitToolApproval(nativeToolWriteFile, ...)` debe ser false.
    }

    /// Espejo de `TestUserPromptSubmitFiresOnCoworkTurn` (F8: el evento
    /// UserPromptSubmit se dispara en `startCoworkTurn`; necesita el store de
    /// cowork con SQLite).
    #[test]
    #[ignore = "necesita el runtime del cowork (startCoworkTurn + SQLite), llega en F8"]
    fn test_user_prompt_submit_fires_on_cowork_turn() {
        let store = new_test_hooks_store("hooks_int_prompt");
        let mut cfg = empty_hooks_config();
        cfg.enabled = true;
        cfg.events.insert(
            "UserPromptSubmit".to_string(),
            vec![HookMatchGroup {
                matcher: "html".to_string(),
                hooks: vec![test_hook_echo(
                    "hooks_int_echo7",
                    r#"{"additionalContext":"recorda usar flexbox"}"#,
                )],
            }],
        );
        set_cfg(&store, cfg);
        let aliases = hook_tool_aliases("");
        assert!(aliases.is_empty());
        // F8: tras `a.startCoworkTurn("s1", "haz una pagina html", ...)`,
        // `store.runsSnapshot()` trae 1 registro UserPromptSubmit "fired".
    }
}
