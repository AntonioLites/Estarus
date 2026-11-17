//! Gate de aprobación de herramientas, port de
//! `Estarus/internal/estarus/agent_approval.go`: tarjetas por sesión (R37),
//! concesión «permitir para este turno» (R75) y auto-deny a los 10 minutos.
//!
//! El método `awaitToolApprovalContext` de Go mezcla política, hooks y reglas
//! de proyecto del App; aquí es una función libre con las dependencias como
//! parámetros opcionales (los conecta el orquestador del service en F8).

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, MutexGuard};

use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CAPTURE_APP,
    NATIVE_TOOL_CLICK, NATIVE_TOOL_CREATE_FOLDER, NATIVE_TOOL_CURSOR_POSITION,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_DRAG, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND,
    NATIVE_TOOL_GIT_COMMIT, NATIVE_TOOL_GIT_DIFF, NATIVE_TOOL_GIT_STATUS, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_LIST_WINDOWS, NATIVE_TOOL_MOVE_MOUSE, NATIVE_TOOL_OPEN_PATH,
    NATIVE_TOOL_PRESS_KEY, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RENAME_PATH, NATIVE_TOOL_RUN_CMD,
    NATIVE_TOOL_RUN_POWERSHELL, NATIVE_TOOL_SCREENSHOT, NATIVE_TOOL_SCREEN_SIZE,
    NATIVE_TOOL_SCROLL, NATIVE_TOOL_TASK_START, NATIVE_TOOL_TYPE_TEXT, NATIVE_TOOL_WEB_FETCH,
    NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
};

use super::{
    plugin_tools::plugin_tool_needs_approval,
    policy::{path_inside_root, relocate_path_to_root, tool_is_dangerous, tool_is_mutating},
    TurnContext, NATIVE_TOOL_PRESS_ELEMENT, NATIVE_TOOL_RUN_CODE, NATIVE_TOOL_SCROLL_ELEMENT,
    NATIVE_TOOL_SET_ELEMENT_VALUE,
};

/// El timeout de la tarjeta (`agentApprovalTimeout`).
pub const AGENT_APPROVAL_TIMEOUT_SECS: u64 = 600;

/// El payload que la UI muestra antes de que corra una herramienta sensible.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AgentToolApproval {
    pub id: String,
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

struct PendingToolApproval {
    req: AgentToolApproval,
    reply: mpsc::Sender<bool>,
    /// La raíz del TURNO que creó la tarjeta (R35): «siempre en este proyecto»
    /// recuerda la regla en la carpeta del turno que pregunta.
    #[allow(dead_code)]
    root: String,
    /// Identidad del turno dueño (R37).
    #[allow(dead_code)]
    session_id: String,
    #[allow(dead_code)]
    turn_id: String,
}

/// El gate (`agentApprovalGate`): pending y turnGranted por sesión — una
/// tarjeta de una sesión no bloquea ni autoriza a la otra.
pub struct AgentApprovalGate {
    inner: Mutex<GateInner>,
}

#[derive(Default)]
struct GateInner {
    pending: HashMap<String, PendingToolApproval>,
    turn_granted: HashMap<String, bool>,
    /// Para tests sin UI. Producción siempre false.
    auto_approve: bool,
}

impl AgentApprovalGate {
    /// `newAgentApprovalGate`.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GateInner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, GateInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `grantedForSession`: «permitir para este turno» activo para esa sesión.
    pub fn granted_for_session(&self, session_id: &str) -> bool {
        self.lock()
            .turn_granted
            .get(session_id)
            .copied()
            .unwrap_or(false)
    }

    /// `resetTurnGrantsFor` (R37): limpiar la concesión solo del turno que
    /// empieza — empezar B no borra ni hereda la concesión de A.
    pub fn reset_turn_grants_for(&self, session_id: &str) {
        self.lock().turn_granted.remove(session_id);
    }

    /// `allowAgentToolsForTurnSession` (R75): con id explícito el dueño es ese
    /// chat; sin id, la ÚNICA tarjeta pendiente decide. Con dos pendientes no
    /// se adivina por el espejo (era el agujero: A concedida sin aprobar y B
    /// colgada hasta el auto-deny).
    pub fn allow_agent_tools_for_turn_session(&self, session_id: &str, active_turn_session: &str) {
        let mut session_id = session_id.trim().to_string();
        let mut inner = self.lock();
        let mut anonymous_ambiguous = false;
        if session_id.is_empty() {
            if inner.pending.len() == 1 {
                session_id = inner.pending.keys().next().cloned().unwrap_or_default();
            } else if inner.pending.len() >= 2 {
                anonymous_ambiguous = true;
            } else {
                session_id = active_turn_session.to_string();
            }
        }
        if anonymous_ambiguous {
            return;
        }
        inner.turn_granted.insert(session_id.clone(), true);
        let pending = inner.pending.remove(&session_id);
        drop(inner);
        if let Some(p) = pending {
            let _ = p.reply.send(true);
        }
    }

    /// `PendingAgentToolApproval`: la tarjeta pendiente de la sesión (para
    /// repintar al volver a un chat; si nadie la atiende, auto-denegar).
    pub fn pending_agent_tool_approval(&self, session_id: &str) -> Option<AgentToolApproval> {
        let inner = self.lock();
        for (sid, pending) in inner.pending.iter() {
            if !session_id.is_empty() && sid != session_id {
                continue;
            }
            return Some(pending.req.clone());
        }
        None
    }

    /// `ResolveAgentToolApproval`: la respuesta de la UI por id (o la única).
    pub fn resolve_agent_tool_approval(&self, id: &str, allow: bool) {
        let mut inner = self.lock();
        let mut target: Option<(String, mpsc::Sender<bool>)> = None;
        for (sid, p) in inner.pending.iter() {
            if id.is_empty() || p.req.id == id {
                target = Some((sid.clone(), p.reply.clone()));
                break;
            }
        }
        if let Some((sid, reply)) = target {
            inner.pending.remove(&sid);
            drop(inner);
            let _ = reply.send(allow);
        }
    }

    /// `denyPendingToolApprovalFor` (R37): auto-denegar solo la tarjeta del
    /// turno que se cancela. sessionID "" = llave anónima.
    pub fn deny_pending_tool_approval_for(&self, session_id: &str) {
        let pending = {
            let mut inner = self.lock();
            inner.pending.remove(session_id)
        };
        if let Some(p) = pending {
            let _ = p.reply.send(false);
        }
    }

    /// Activa el auto-aprobar (solo tests).
    pub fn set_auto_approve_for_tests(&self, on: bool) {
        self.lock().auto_approve = on;
    }

    /// Inspección para tests: ¿hay tarjeta pendiente en la sesión?
    pub fn has_pending_for_tests(&self, session_id: &str) -> bool {
        self.lock().pending.contains_key(session_id)
    }

    /// Registra una tarjeta directamente (para tests del flujo de UI).
    pub fn insert_pending_for_tests(&self, session_id: &str, req: AgentToolApproval) {
        let (tx, _rx) = mpsc::channel();
        self.lock().pending.insert(
            session_id.to_string(),
            PendingToolApproval {
                req,
                reply: tx,
                root: String::new(),
                session_id: String::new(),
                turn_id: String::new(),
            },
        );
    }
}

impl Default for AgentApprovalGate {
    fn default() -> Self {
        Self::new()
    }
}

/// `toolNeedsUserConfirm`: ¿la herramienta exige tarjeta con ese permiso?
pub fn tool_needs_user_confirm(permission: &str, name: &str) -> bool {
    // Control del ordenador (refino 0.0.81): el consentimiento global es el
    // botón maestro de Ajustes, no una tarjeta por cada click (inusable).
    if is_computer_write_tool(name) {
        return false;
    }
    // El manifiesto del plugin puede declarar needs_approval: tarjeta pase lo
    // que pase por el switch (0.1.1).
    if plugin_tool_needs_approval(name) {
        return true;
    }
    match permission {
        "ask" => {
            tool_is_mutating(name)
                || normalize_native_tool_name(name) == NATIVE_TOOL_WEB_SEARCH
                || normalize_native_tool_name(name) == NATIVE_TOOL_WEB_FETCH
        }
        "project" => tool_is_dangerous(name),
        _ => false,
    }
}

/// `isComputerWriteTool` (computer_use.go): mover/clickar/teclear es escribir
/// en el escritorio — el consentimiento es el botón maestro, no la tarjeta.
pub fn is_computer_write_tool(name: &str) -> bool {
    matches!(
        normalize_native_tool_name(name).as_str(),
        NATIVE_TOOL_MOVE_MOUSE
            | NATIVE_TOOL_CLICK
            | NATIVE_TOOL_DRAG
            | NATIVE_TOOL_SCROLL
            | NATIVE_TOOL_TYPE_TEXT
            | NATIVE_TOOL_PRESS_KEY
            | NATIVE_TOOL_PRESS_ELEMENT
            | NATIVE_TOOL_SET_ELEMENT_VALUE
            | NATIVE_TOOL_SCROLL_ELEMENT
    )
}

/// `writeAlreadyRequestedByUserCtx`: una escritura ya pedida por el usuario en
/// esta carpeta del TURNO (R35) no vuelve a preguntar.
pub fn write_already_requested_by_user(name: &str, paths: &[&str], turn_root: &str) -> bool {
    match normalize_native_tool_name(name).as_str() {
        NATIVE_TOOL_WRITE_FILE
        | NATIVE_TOOL_EDIT_FILE
        | NATIVE_TOOL_APPLY_PATCH
        | NATIVE_TOOL_CREATE_FOLDER => {}
        _ => return false,
    }
    if turn_root.is_empty() {
        return false;
    }
    if paths.is_empty() {
        return true;
    }
    for p in paths {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        let relocated = relocate_path_to_root(turn_root, p);
        if !path_inside_root(p, turn_root) && !path_inside_root(&relocated, turn_root) {
            return false;
        }
    }
    true
}

/// La decisión de un hook `PermissionRequest`: `None` = sin opinión.
pub type HookPermissionRequest<'m> = &'m mut dyn FnMut(&str, &[&str]) -> Option<bool>;

/// Las reglas «siempre en este proyecto» del almacén de permission_rules.
pub type PermissionRulesAllow<'m> = &'m mut dyn FnMut(&str, &[&str], &str) -> bool;

/// Las dependencias externas del await (hooks y reglas de proyecto), como
/// callbacks — sin ellas se comporta como el Go sin hooks ni rulesets.
pub struct ApprovalHooks<'a> {
    /// `PermissionRequest` (nota 12 §HOOKS): Some(true/false) decide sin prompt.
    pub permission_request: Option<HookPermissionRequest<'a>>,
    /// Reglas «siempre en este proyecto»: lo ya concedido con alcance de
    /// proyecto no vuelve a preguntar.
    pub permission_rules_allow: Option<PermissionRulesAllow<'a>>,
    /// forceAsk (hook Ask del ctx).
    pub force_ask: bool,
}

impl ApprovalHooks<'_> {
    /// Sin hooks ni rulesets: comportamiento del Go sin hooks activos.
    pub fn none() -> Self {
        Self {
            permission_request: None,
            permission_rules_allow: None,
            force_ask: false,
        }
    }
}

/// `awaitToolApprovalContext`: la decisión completa. Devuelve true si la
/// herramienta puede correr.
#[allow(clippy::too_many_arguments)]
pub fn await_tool_approval(
    gate: Option<&AgentApprovalGate>,
    policy: &super::policy::AgentTurnPolicy,
    ctx: &TurnContext,
    name: &str,
    paths: &[&str],
    summary: &str,
    hooks: ApprovalHooks<'_>,
    has_app_ctx: bool,
) -> bool {
    let force_ask = hooks.force_ask;
    if (policy.permission.is_empty() || !tool_needs_user_confirm(&policy.permission, name))
        && !force_ask
    {
        return true;
    }
    let turn_root = ctx.turn_root().unwrap_or_default();
    if write_already_requested_by_user(name, paths, &turn_root) {
        return true;
    }
    if let Some(rules_allow) = hooks.permission_rules_allow {
        if rules_allow(name, paths, summary) {
            return true;
        }
    }
    let Some(gate) = gate else {
        return false;
    };
    // R37: el grant y la «ocupación» se consultan por la sesión del ctx, no
    // por el global.
    let sid = ctx.identity.session_id.clone();
    let (granted, busy) = {
        let inner = gate.lock();
        (
            inner.turn_granted.get(&sid).copied().unwrap_or(false) || inner.auto_approve,
            inner.pending.contains_key(&sid),
        )
    };
    if granted {
        return true;
    }

    // PermissionRequest antes que los atajos de UI: la decisión del hook manda.
    if let Some(hook) = hooks.permission_request {
        match hook(name, paths) {
            Some(false) => return false,
            Some(true) => return true,
            None => {}
        }
    }
    if !has_app_ctx || busy {
        return false;
    }

    let mut req = AgentToolApproval {
        id: format!("approve-{}", uuid::Uuid::new_v4()),
        name: name.to_string(),
        title: tool_approval_title(name),
        paths: compact_paths(paths),
        summary: summary.trim().to_string(),
    };
    if req.summary.is_empty() {
        req.summary = req.title.clone();
    }
    let (tx, rx) = mpsc::channel();
    gate.lock().pending.insert(
        sid.clone(),
        PendingToolApproval {
            req: req.clone(),
            reply: tx,
            root: turn_root,
            session_id: ctx.identity.session_id.clone(),
            turn_id: ctx.identity.turn_id.clone(),
        },
    );

    super::turn_context::emit_turn_event(
        ctx,
        "agent:tool-approval",
        serde_json::json!({
            "id": req.id, "name": req.name, "title": req.title,
            "paths": req.paths, "summary": req.summary,
        }),
    );

    let deadline = std::time::Duration::from_secs(AGENT_APPROVAL_TIMEOUT_SECS);
    match rx.recv_timeout(deadline) {
        Ok(allow) => allow,
        Err(_) => {
            // Timeout de 10 minutos (o canal cerrado): auto-deny de la tarjeta.
            gate.deny_pending_tool_approval_for(&sid);
            false
        }
    }
}

/// `toolApprovalTitle`.
pub fn tool_approval_title(name: &str) -> String {
    let title = match normalize_native_tool_name(name).as_str() {
        NATIVE_TOOL_WRITE_FILE => "Escribir archivo",
        NATIVE_TOOL_EDIT_FILE => "Editar archivo",
        NATIVE_TOOL_APPLY_PATCH => "Aplicar parche",
        NATIVE_TOOL_CREATE_FOLDER => "Crear carpeta",
        NATIVE_TOOL_DELETE_PATH => "Enviar a la Papelera",
        NATIVE_TOOL_RENAME_PATH => "Renombrar",
        NATIVE_TOOL_RUN_POWERSHELL => "Ejecutar PowerShell",
        NATIVE_TOOL_RUN_CMD => "Ejecutar comando",
        NATIVE_TOOL_TASK_START => "Lanzar tarea en background",
        NATIVE_TOOL_WEB_SEARCH => "Buscar en internet",
        NATIVE_TOOL_WEB_FETCH => "Leer una URL",
        NATIVE_TOOL_LIST_DIR => "Listar carpeta",
        NATIVE_TOOL_READ_FILE => "Leer archivo",
        NATIVE_TOOL_OPEN_PATH => "Abrir",
        NATIVE_TOOL_GREP | NATIVE_TOOL_FIND => "Buscar en archivos",
        NATIVE_TOOL_GIT_STATUS => "Estado de Git",
        NATIVE_TOOL_GIT_DIFF => "Cambios de Git",
        NATIVE_TOOL_GIT_COMMIT => "Commit de Git",
        NATIVE_TOOL_RUN_CODE => "Ejecutar programa de herramientas",
        NATIVE_TOOL_SCREENSHOT => "Capturar pantalla",
        NATIVE_TOOL_CAPTURE_APP => "Capturar ventana",
        NATIVE_TOOL_SCREEN_SIZE => "Tamaño de pantalla",
        NATIVE_TOOL_LIST_WINDOWS => "Listar ventanas",
        NATIVE_TOOL_CURSOR_POSITION => "Posición del puntero",
        NATIVE_TOOL_MOVE_MOUSE => "Mover puntero",
        NATIVE_TOOL_CLICK => "Click del ratón",
        NATIVE_TOOL_DRAG => "Arrastrar con el ratón",
        NATIVE_TOOL_SCROLL => "Scroll del ratón",
        NATIVE_TOOL_TYPE_TEXT => "Teclear texto",
        NATIVE_TOOL_PRESS_KEY => "Pulsar tecla",
        _ => "",
    };
    if title.is_empty() {
        name.to_string()
    } else {
        title.to_string()
    }
}

/// `compactPaths`: sin rutas repetidas ni vacías.
pub fn compact_paths(paths: &[&str]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let p = p.trim();
        if p.is_empty() || seen.iter().any(|s| s.eq_ignore_ascii_case(p)) {
            continue;
        }
        seen.push(p.to_string());
        out.push(p.to_string());
    }
    out
}

/// `approvalSummary`: el texto de la tarjeta según la herramienta.
pub fn approval_summary(
    name: &str,
    paths: &[&str],
    args: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let name = normalize_native_tool_name(name);
    let string_arg = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(v) = args.get(*k).and_then(|v| v.as_str()) {
                return v.to_string();
            }
        }
        String::new()
    };
    match name.as_str() {
        NATIVE_TOOL_RUN_POWERSHELL | NATIVE_TOOL_RUN_CMD | NATIVE_TOOL_TASK_START => {
            let cmd = string_arg(&["command", "comando", "cmd", "script"]);
            if cmd.is_empty() {
                return tool_approval_title(&name);
            }
            format!(
                "{}: {}",
                tool_approval_title(&name),
                crate::stores::truncate_runes(&cmd, 180)
            )
        }
        NATIVE_TOOL_WEB_SEARCH => {
            format!(
                "Buscar: {}",
                crate::stores::truncate_runes(&string_arg(&["query", "q", "search"]), 160)
            )
        }
        NATIVE_TOOL_WEB_FETCH => {
            format!(
                "Leer: {}",
                crate::stores::truncate_runes(&string_arg(&["url", "link", "href"]), 180)
            )
        }
        _ => {
            if paths.is_empty() {
                return tool_approval_title(&name);
            }
            format!("{} · {}", tool_approval_title(&name), paths.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::policy::{enforce_tool_policy, AgentPolicyStore};
    use crate::tests_support::{env_lock, temp_dir};
    use std::sync::Mutex;

    fn gate() -> AgentApprovalGate {
        AgentApprovalGate::new()
    }

    #[test]
    fn test_plugin_needs_approval_honored() {
        let _lock = env_lock();
        crate::agent::plugin_tools::refresh_plugin_tool_registry(&[
            crate::agent::plugin_tools::PluginToolSpec {
                name: "plugin_ping".into(),
                command: "ping -n 1 127.0.0.1".into(),
                needs_approval: true,
                ..Default::default()
            },
            crate::agent::plugin_tools::PluginToolSpec {
                name: "plugin_free".into(),
                command: "ver".into(),
                ..Default::default()
            },
        ]);
        assert!(
            tool_needs_user_confirm("", "plugin_ping"),
            "needs_approval:true debe exigir tarjeta pase lo que pase por el switch"
        );
        assert!(
            !tool_needs_user_confirm("", "plugin_free"),
            "una herramienta de plugin sin needs_approval no cambia de comportamiento"
        );
        crate::agent::plugin_tools::refresh_plugin_tool_registry(&[]);
    }

    #[test]
    fn test_ask_requires_confirm_not_hard_block() {
        let _lock = env_lock();
        let dir = temp_dir("approval_ask");
        let policy_store =
            AgentPolicyStore::at_path(std::path::Path::new(&dir).join("agent_workspace.txt"));
        let gate = gate();
        // Turno ask sin carpeta: la escritura al escritorio no se bloquea duro;
        // la confirmación pasa por el gate.
        policy_store.begin_turn("", "", "ask", "");
        let policy = policy_store.policy_for_session("");
        assert_eq!(
            enforce_tool_policy(
                &policy,
                NATIVE_TOOL_WRITE_FILE,
                &[r"C:\Users\me\Desktop\a.html"]
            ),
            "",
            "ask must not hard-block write; confirmation happens in the gate"
        );
        assert!(
            tool_needs_user_confirm("ask", NATIVE_TOOL_WRITE_FILE),
            "ask must require confirm for write"
        );
        assert!(
            !await_tool_approval(
                Some(&gate),
                &policy,
                &TurnContext::default(),
                NATIVE_TOOL_WRITE_FILE,
                &[r"C:\Users\me\Desktop\a.html"],
                "write",
                ApprovalHooks::none(),
                false, // sin contexto de App: auto-deny
            ),
            "without UI, ask must deny the pending tool"
        );
        policy_store.end_turn("", "");
    }

    #[test]
    fn test_project_allows_write_confirms_dangerous() {
        let _lock = env_lock();
        let dir = temp_dir("approval_project");
        let policy_store =
            AgentPolicyStore::at_path(std::path::Path::new(&dir).join("agent_workspace.txt"));
        policy_store.begin_turn("", "", "project", "");
        let policy = policy_store.policy_for_session("");
        assert_eq!(
            enforce_tool_policy(&policy, NATIVE_TOOL_RUN_POWERSHELL, &[]),
            "",
            "project must not hard-block shell; confirmation happens in the gate"
        );
        assert!(tool_needs_user_confirm(
            "project",
            NATIVE_TOOL_RUN_POWERSHELL
        ));
        assert_eq!(
            enforce_tool_policy(
                &policy,
                NATIVE_TOOL_READ_FILE,
                &[r"C:\Users\me\Desktop\a.html"]
            ),
            "",
            "project should allow read"
        );
        assert!(
            !tool_needs_user_confirm("project", NATIVE_TOOL_WRITE_FILE),
            "project should auto-allow write inside workspace"
        );
        policy_store.end_turn("", "");
    }

    #[test]
    fn test_ask_turn_grant_skips_further_prompts() {
        let _lock = env_lock();
        let dir = temp_dir("approval_grant");
        let policy_store =
            AgentPolicyStore::at_path(std::path::Path::new(&dir).join("agent_workspace.txt"));
        let gate = gate();
        policy_store.begin_turn("", "", "ask", "");
        let policy = policy_store.policy_for_session("");
        gate.allow_agent_tools_for_turn_session("", "");
        assert!(
            await_tool_approval(
                Some(&gate),
                &policy,
                &TurnContext::default(),
                NATIVE_TOOL_WRITE_FILE,
                &[r"C:\Users\me\Desktop\a.html"],
                "write",
                ApprovalHooks::none(),
                true,
            ),
            "turn grant should auto-allow"
        );
        policy_store.end_turn("", "");
        gate.reset_turn_grants_for("");
    }

    #[test]
    fn test_compact_paths_y_titulos() {
        assert_eq!(
            compact_paths(&["  a.html ", "", "A.HTML", "b.txt"]),
            vec!["a.html", "b.txt"]
        );
        assert_eq!(tool_approval_title("write_file"), "Escribir archivo");
        assert_eq!(tool_approval_title("delete_path"), "Enviar a la Papelera");
        assert_eq!(tool_approval_title("otra_tool"), "otra_tool");
        let mut args = serde_json::Map::new();
        args.insert("command".into(), serde_json::json!("echo hola"));
        assert!(approval_summary("run_cmd", &[], &args).contains("echo hola"));
    }
}
