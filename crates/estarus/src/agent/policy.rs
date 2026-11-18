//! Política del turno del agente, port de
//! `Estarus/internal/estarus/agent_permissions.go` (enforcement duro, no solo
//! texto de prompt).
//!
//! En Go los métodos viven sobre `App` y el `context.Context` lleva la
//! identidad del turno; aquí el almacén es independiente y la identidad viaja
//! como `TurnIdentity` explícito. Lo que en Go llama a undo/turn-grants desde
//! `beginAgentTurnFor` lo hará el orquestador del service (F8), que es quien
//! posee esos almacenes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use estarus_rules::misc::clean_path;
use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND, NATIVE_TOOL_GIT_COMMIT,
    NATIVE_TOOL_GREP, NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RENAME_PATH,
    NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL, NATIVE_TOOL_TASK_START,
    NATIVE_TOOL_WRITE_FILE,
};

// Los literales `git_clone`/`git_pull`/`git_push`/`run_code` del paquete Go
// viven en el módulo raíz del agente aquí.
use super::{
    normalize_cowork_permission, NATIVE_TOOL_GIT_CLONE, NATIVE_TOOL_GIT_PULL, NATIVE_TOOL_GIT_PUSH,
    NATIVE_TOOL_RUN_CODE,
};
use estarus_rules::fs_helpers::resolve_create_destination;
use estarus_rules::workspace::{expand_user_path, expand_user_path_root, user_desktop_dir};

use crate::stores::permission_rules::path_rel;

/// La política de un turno (en Go, `agentTurnPolicy`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentTurnPolicy {
    pub permission: String,
    pub root: String,
    pub turn_id: String,
}

/// Identifica al turno dueño del espejo global (en Go, `turnOwner`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnOwner {
    pub session_id: String,
    pub turn_id: String,
}

/// El almacén de política (en Go, `agentPolicyStore`): raíz persistida,
/// política activa y política por sesión (R19 — varios turnos en marcha sin
/// pisarse las jaulas).
pub struct AgentPolicyStore {
    path: PathBuf,
    inner: RwLock<Inner>,
}

#[derive(Debug, Clone, Default)]
struct Inner {
    root: String,
    active: AgentTurnPolicy,
    turns: HashMap<String, AgentTurnPolicy>,
    active_owner: TurnOwner,
}

impl AgentPolicyStore {
    /// `newAgentPolicyStore`: carga la raíz persistida descartando carpetas
    /// muertas (R*: una carpeta borrada deja de alimentar prompts y políticas).
    pub fn new() -> Self {
        let dir = crate::stores::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("agent_workspace.txt");
        let mut inner = Inner::default();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            let root = raw.trim().to_string();
            if workspace_root_live(&root) {
                inner.root = root.clone();
                estarus_rules::workspace::set_workspace_root_hint(&root);
            }
        }
        Self {
            path,
            inner: RwLock::new(inner),
        }
    }

    /// Almacén en una ruta concreta, sin leer el fichero persistido (tests y
    /// llamadas sin disco).
    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            inner: RwLock::new(Inner::default()),
        }
    }

    /// `beginAgentTurnFor` — la parte del almacén: registra la política por
    /// sesión y (si procede por R19) el espejo global. El undo lote y las
    /// concesiones «permitir para este turno» las conecta el orquestador.
    pub fn begin_turn(&self, session_id: &str, turn_id: &str, permission: &str, root: &str) {
        let mut root = root.trim().to_string();
        if !workspace_root_live(&root) {
            root = String::new();
        }
        let normalized = normalize_cowork_permission(permission);
        let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let entry = AgentTurnPolicy {
            permission: normalized,
            root,
            turn_id: turn_id.to_string(),
        };
        inner.turns.insert(session_id.to_string(), entry.clone());
        // El espejo global manda solo en lecturas sin identidad (rutas viejas,
        // /mode, UI de ajustes). Si ya hay otro turno activo, NO se le pisa.
        if (inner.active_owner.session_id.is_empty() && inner.active.permission.is_empty())
            || inner.active_owner.session_id == session_id
        {
            inner.active = entry;
            inner.active_owner = TurnOwner {
                session_id: session_id.to_string(),
                turn_id: turn_id.to_string(),
            };
        }
        let hint = inner
            .turns
            .get(session_id)
            .map(|p| p.root.clone())
            .unwrap_or_default();
        estarus_rules::workspace::set_workspace_root_hint(&hint);
    }

    /// `endAgentTurnFor` — borra solo la entrada propia y, si era dueño del
    /// espejo global, lo libera. Un end aplazado de otro turno no puede quitar
    /// la jaula al que sigue en marcha.
    pub fn end_turn(&self, session_id: &str, turn_id: &str) {
        let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if session_id.is_empty() {
            inner.turns.remove("");
        } else if let Some(own) = inner.turns.get(session_id) {
            if own.turn_id == turn_id {
                inner.turns.remove(session_id);
            }
        }
        let owner = inner.active_owner.clone();
        if (session_id.is_empty() && owner == TurnOwner::default())
            || (!session_id.is_empty()
                && owner.session_id == session_id
                && owner.turn_id == turn_id)
        {
            inner.active = AgentTurnPolicy::default();
            inner.active_owner = TurnOwner::default();
        }
        let root = inner.root.clone();
        drop(inner);
        let root = if workspace_root_live(&root) {
            root
        } else {
            String::new()
        };
        estarus_rules::workspace::set_workspace_root_hint(&root);
    }

    /// `currentAgentPolicy`: el espejo global con saneo de raíces muertas.
    pub fn current(&self) -> AgentTurnPolicy {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut inner = Inner::clone(&guard);
        if inner.active.root.is_empty() && inner.active.permission.is_empty() {
            inner.active.root = inner.root.clone();
        }
        if !workspace_root_live(&inner.active.root) {
            inner.active.root = String::new();
        }
        inner.active
    }

    /// `agentPolicyFromCtx`: con sesión, manda SOLO su entrada (R19); sin
    /// identidad, recae en el espejo global.
    pub fn policy_for_session(&self, session_id: &str) -> AgentTurnPolicy {
        let entry = {
            let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
            inner.turns.get(session_id).cloned()
        };
        match entry {
            Some(mut policy) => {
                if !workspace_root_live(&policy.root) {
                    policy.root = String::new();
                }
                policy
            }
            None => self.current(),
        }
    }

    /// `GetAgentWorkspaceRoot`: la raíz efectiva, sin heredar carpetas muertas.
    pub fn get_workspace_root(&self) -> String {
        let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let r = inner.active.root.trim().to_string();
        if !r.is_empty() && workspace_root_live(&r) {
            return r;
        }
        if !inner.active.permission.is_empty() {
            // Turno activo: su raíz manda aunque sea vacía — no se cuela la
            // raíz por defecto de otro contexto.
            return String::new();
        }
        let r = inner.root.trim().to_string();
        if workspace_root_live(&r) {
            return r;
        }
        String::new()
    }

    /// `SetAgentWorkspaceRoot`: valida, persiste y actualiza la pista global.
    pub fn set_workspace_root(&self, path: &str) -> Result<String, String> {
        let mut path = path.trim().to_string();
        if !path.is_empty() {
            path = expand_user_path(&path);
            match std::fs::metadata(&path) {
                Ok(m) if m.is_dir() => {}
                _ => {
                    return Err("La carpeta de trabajo no existe o no es un directorio.".to_string())
                }
            }
        }
        let payload = path.clone();
        {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            inner.root = path.clone();
        }
        std::fs::write(&self.path, payload).map_err(|e| e.to_string())?;
        estarus_rules::workspace::set_workspace_root_hint(&path);
        Ok(path)
    }

    /// `bindTurnFileDestination`: fija el destino resuelto de un fichero
    /// creado en la conversación y enlaza la política de la sesión.
    pub fn bind_turn_file_destination(
        &self,
        session_id: &str,
        prompt: &str,
        saved: &str,
    ) -> String {
        if prompt.trim().is_empty() {
            return String::new();
        }
        let dest = resolve_create_destination(prompt, saved);
        if dest.is_empty() {
            return String::new();
        }
        let _ = std::fs::create_dir_all(&dest);
        estarus_rules::workspace::set_workspace_root_hint(&dest);
        let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if !session_id.is_empty() {
            if let Some(entry) = inner.turns.get_mut(session_id) {
                if !entry.permission.is_empty() {
                    entry.root = dest.clone();
                }
            }
        }
        if !inner.active.permission.is_empty() && inner.active_owner.session_id == session_id {
            inner.active.root = dest.clone();
        }
        dest
    }
}

impl Default for AgentPolicyStore {
    fn default() -> Self {
        Self::new()
    }
}

/// `workspaceRootLive`: una raíz muerta se trata como «sin carpeta».
pub fn workspace_root_live(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    std::fs::metadata(expand_user_path(path))
        .map(|m| m.is_dir())
        .unwrap_or(false)
}

const SYSTEM_PATH_DENY: [&str; 5] = [
    r"c:\windows",
    r"c:\program files",
    r"c:\program files (x86)",
    r"c:\programdata",
    r"c:\system volume information",
];

/// `pathIsDeniedSystem`.
pub fn path_is_denied_system(path: &str) -> bool {
    let clean = clean_path(&expand_user_path(path)).to_lowercase();
    for deny in SYSTEM_PATH_DENY {
        let d = clean_path(deny).to_lowercase();
        if clean == d || clean.starts_with(&format!("{d}\\")) {
            return true;
        }
    }
    false
}

/// `pathInsideRoot`.
pub fn path_inside_root(path: &str, root: &str) -> bool {
    let root = root.trim();
    if root.is_empty() {
        return true;
    }
    let path = clean_path(&expand_user_path(path));
    let root = clean_path(&expand_user_path(root));
    match path_rel(&root, &path) {
        // Go: `rel != ".." && !strings.HasPrefix(rel, ".."+sep)` — equivale a
        // que el relativo no empiece por «..» (el join usa «\» en Windows).
        Some(rel) => !rel.starts_with(".."),
        None => false,
    }
}

/// `toolTouchesFiles`.
pub fn tool_touches_files(name: &str) -> bool {
    matches!(
        normalize_native_tool_name(name).as_str(),
        NATIVE_TOOL_WRITE_FILE
            | NATIVE_TOOL_EDIT_FILE
            | NATIVE_TOOL_APPLY_PATCH
            | NATIVE_TOOL_CREATE_FOLDER
            | NATIVE_TOOL_DELETE_PATH
            | NATIVE_TOOL_RENAME_PATH
            | NATIVE_TOOL_READ_FILE
            | NATIVE_TOOL_LIST_DIR
            | NATIVE_TOOL_GREP
            | NATIVE_TOOL_FIND
    )
}

/// `toolIsMutating` (parte nativa): task_start es shell disfrazado y cuenta
/// como mutante. Las herramientas de plugins (side_effect) y de control del
/// ordenador se añaden en F5.8/F7 cuando porten sus módulos.
pub fn tool_is_mutating(name: &str) -> bool {
    match normalize_native_tool_name(name).as_str() {
        NATIVE_TOOL_WRITE_FILE
        | NATIVE_TOOL_EDIT_FILE
        | NATIVE_TOOL_APPLY_PATCH
        | NATIVE_TOOL_CREATE_FOLDER
        | NATIVE_TOOL_DELETE_PATH
        | NATIVE_TOOL_RENAME_PATH
        | NATIVE_TOOL_RUN_POWERSHELL
        | NATIVE_TOOL_RUN_CMD
        | NATIVE_TOOL_TASK_START
        | NATIVE_TOOL_GIT_COMMIT
        | NATIVE_TOOL_GIT_CLONE
        | NATIVE_TOOL_GIT_PULL
        | NATIVE_TOOL_GIT_PUSH
        | NATIVE_TOOL_RUN_CODE => true,
        _ => {
            // Herramientas contribuidas por plugins: side_effect marca
            // escritura (prohibida en modo plan pre-aprobación, paridad ZCode).
            let (side_effect, ok) = super::plugin_tools::plugin_tool_side_effect(name);
            if ok {
                return side_effect;
            }
            // Control del ordenador (refino 0.0.81): mover/clickar/teclear es
            // escribir en el escritorio → ocultas en modo plan pre-aprobación.
            // El consentimiento global es el botón maestro, no una tarjeta por
            // acción (ver toolNeedsUserConfirm).
            super::approval::is_computer_write_tool(name)
        }
    }
}

/// `toolIsDangerous`.
pub fn tool_is_dangerous(name: &str) -> bool {
    matches!(
        normalize_native_tool_name(name).as_str(),
        NATIVE_TOOL_DELETE_PATH
            | NATIVE_TOOL_RUN_POWERSHELL
            | NATIVE_TOOL_RUN_CMD
            | NATIVE_TOOL_TASK_START
    )
}

/// `enforceToolPolicy` como función libre: devuelvi un error español si la
/// herramienta no debe correr. Sin turno activo (permiso balerío) no se
/// aplica (tests unitarios / aduydas direutas).
pub fn enforce_tool_policy(policy: &AgentTurnPolicy, name: &str, target_paths: &[&str]) -> String {
    let name = normalize_native_tool_name(name);
    for p in target_paths {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if path_is_denied_system(p) {
            return format!("Ruta de sistema bloqueada por seguridad: {p}");
        }
    }
    if policy.permission.is_empty() {
        return String::new();
    }
    if matches!(policy.permission.as_str(), "ask" | "project")
        && tool_touches_files(&name)
        && !policy.root.is_empty()
    {
        for p in target_paths {
            let p = p.trim();
            if !p.is_empty() && !path_inside_root(p, &policy.root) {
                return format!(
                    "Fuera de la carpeta de trabajo ({}). Cambia la raíz o usa modo autónomo.",
                    policy.root
                );
            }
        }
    }
    // "autonomous": todo el poder salvo la lista de sistema (ya comprobada).
    String::new()
}

/// `relocatePathToRoot` (R35): apoya la ruta en la raíz pedida, con la regla
/// de «nombre suelto» y escritorio. Sin App (preview del stream) se invoca
/// con la raíz sembrada en el contexto de turno.
pub fn relocate_path_to_root(root: &str, path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let expanded = expand_user_path_root(path, root);
    if root.is_empty() || expanded.is_empty() {
        return expanded;
    }
    if path_inside_root(&expanded, root) {
        return expanded;
    }
    let raw = path.replace('/', "\\");
    let filename_only = !raw.starts_with(['\\', '/']) && !raw.contains('\\') && !raw.contains('/');
    let parent = clean_path(
        std::path::Path::new(&expanded)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
            .as_str(),
    );
    let desktop = clean_path(&user_desktop_dir());
    if filename_only || parent.eq_ignore_ascii_case(&desktop) {
        let base = std::path::Path::new(&expanded)
            .file_name()
            .map(|b| b.to_string_lossy().to_string())
            .unwrap_or_default();
        return clean_path(&format!("{root}\\{base}"));
    }
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_path_inside_root() {
        let root = r"C:\Users\me\Desktop\proyecto";
        assert!(path_inside_root(
            r"C:\Users\me\Desktop\proyecto\index.html",
            root
        ));
        assert!(
            !path_inside_root(r"C:\Windows\System32\cmd.exe", root),
            "system path must not count as inside root"
        );
    }

    #[test]
    fn test_path_is_denied_system() {
        assert!(path_is_denied_system(r"C:\Windows\System32\drivers"));
        assert!(!path_is_denied_system(r"C:\Users\me\Desktop\ok.html"));
    }

    #[test]
    fn test_relative_path_uses_workspace_root() {
        let _lock = env_lock();
        let root = temp_dir("pol_rel");
        let prev = estarus_rules::workspace::get_workspace_root_hint();
        estarus_rules::workspace::set_workspace_root_hint(&root);
        let got = expand_user_path("index.html");
        estarus_rules::workspace::set_workspace_root_hint(&prev);
        assert_eq!(
            got,
            format!("{root}\\index.html").replace("\\\\", "\\"),
            "la relativa debe apoyarse en la pista"
        );
    }

    #[test]
    fn test_workspace_root_muerto_es_invisible() {
        let _lock = env_lock();
        let dir = temp_dir("pol_muerto");
        let prev = estarus_rules::workspace::get_workspace_root_hint();
        estarus_rules::workspace::set_workspace_root_hint("");
        let muerta = std::path::Path::new(&dir)
            .join("carpeta-borrada")
            .to_string_lossy()
            .to_string();
        let s = AgentPolicyStore::new();
        {
            let mut inner = s.inner.write().unwrap_or_else(|e| e.into_inner());
            inner.root = muerta.clone();
            inner.active = AgentTurnPolicy {
                permission: "ask".into(),
                root: muerta.clone(),
                ..Default::default()
            };
        }
        assert_eq!(s.get_workspace_root(), "", "raíz muerta debe ser invisible");
        assert_eq!(
            s.current().root,
            "",
            "el jail no debe operar con raíz muerta"
        );
        assert_eq!(
            enforce_tool_policy(
                &s.current(),
                NATIVE_TOOL_WRITE_FILE,
                &[r"C:\Users\me\Desktop\fara-raiz.html"]
            ),
            "",
            "sin carpeta viva no debe haber jail"
        );
        estarus_rules::workspace::set_workspace_root_hint(&prev);
    }

    #[test]
    fn test_workspace_root_vivo_sigue_operativo() {
        let _lock = env_lock();
        let dir = temp_dir("pol_vivo");
        let viva = std::path::Path::new(&dir).join("viva");
        std::fs::create_dir_all(&viva).unwrap();
        let viva = viva.to_string_lossy().to_string();
        let s = AgentPolicyStore::new();
        {
            let mut inner = s.inner.write().unwrap_or_else(|e| e.into_inner());
            inner.root = viva.clone();
            inner.active = AgentTurnPolicy {
                permission: "ask".into(),
                root: viva.clone(),
                ..Default::default()
            };
        }
        assert_eq!(
            s.get_workspace_root(),
            viva,
            "raíz viva debe devolverse tal cual"
        );
        let fuera = format!(
            "{}\\fuera-de-raiz.txt",
            std::path::Path::new(&viva)
                .parent()
                .unwrap()
                .to_string_lossy()
        );
        assert!(
            !enforce_tool_policy(&s.current(), NATIVE_TOOL_WRITE_FILE, &[&fuera]).is_empty(),
            "jail con raíz viva debe rechazar rutas fuera"
        );
        let dentro = format!("{viva}\\dentro.txt");
        assert_eq!(
            enforce_tool_policy(&s.current(), NATIVE_TOOL_WRITE_FILE, &[&dentro]),
            "",
            "jail con raíz viva debe permitir rutas dentro"
        );
    }

    #[test]
    fn test_begin_end_turn_por_sesion() {
        let _lock = env_lock();
        let dir = temp_dir("pol_turn");
        let viva = std::path::Path::new(&dir).join("proyecto");
        std::fs::create_dir_all(&viva).unwrap();
        let otra = std::path::Path::new(&dir).join("otra");
        std::fs::create_dir_all(&otra).unwrap();
        let prev = estarus_rules::workspace::get_workspace_root_hint();
        estarus_rules::workspace::set_workspace_root_hint("");
        let s = AgentPolicyStore::new();
        {
            let mut inner = s.inner.write().unwrap_or_else(|e| e.into_inner());
            inner.root = otra.to_string_lossy().to_string();
        }
        // El turno del agente toma la raíz de su sesión, no la global.
        s.begin_turn("", "", "project", &viva.to_string_lossy());
        assert_eq!(s.get_workspace_root(), viva.to_string_lossy());
        s.end_turn("", "");
        assert_eq!(
            s.get_workspace_root(),
            otra.to_string_lossy(),
            "fuera de turno vuelve la raíz por defecto"
        );

        // Turno sin carpeta: no hereda la global.
        s.begin_turn("", "", "project", "");
        assert_eq!(
            s.get_workspace_root(),
            "",
            "turno sin carpeta no hereda la global"
        );
        s.end_turn("", "");
        estarus_rules::workspace::set_workspace_root_hint(&prev);
    }

    #[test]
    fn test_set_workspace_root_valida() {
        let _lock = env_lock();
        let dir = temp_dir("pol_set");
        let s = AgentPolicyStore {
            path: std::path::Path::new(&dir).join("agent_workspace.txt"),
            inner: RwLock::new(Inner::default()),
        };
        // Carpeta inexistente → error.
        assert!(s.set_workspace_root(&format!("{dir}\\no-esiste")).is_err());
        let viva = std::path::Path::new(&dir).join("viva");
        std::fs::create_dir_all(&viva).unwrap();
        let got = s.set_workspace_root(&viva.to_string_lossy()).unwrap();
        assert_eq!(got, viva.to_string_lossy());
        let persistido = std::fs::read_to_string(s.path.clone()).unwrap();
        assert_eq!(persistido, viva.to_string_lossy());
    }
}
