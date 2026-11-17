//! permission_rules — reglas persistentes «Siempre en este proyecto»
//! (port 1:1 de `permission_rules.go`; paridad con el ruleset de ZCode:
//! permission.ruleset version 1, allow/deny por toolName + regla de alcance).
//! Persistido en `%APPDATA%\Estarus\permission_rules.json`.
//!
//! Alcance de una regla:
//!   - Tools de archivos: la RAÍZ DEL PROYECTO; la regla aplica a cualquier
//!     ruta dentro de esa raíz (ZCode guarda la ruta exacta; aquí preferimos
//!     raíz de proyecto porque es lo que el usuario entiende al pulsar
//!     «siempre en este proyecto»).
//!   - Shell: prefijo de comando (primeras palabras del comando).
//!   - Resto de tools: match vacío = la tool, en ese proyecto.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use estarus_rules::natives::{NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL};
use estarus_rules::workspace::{
    clean_path, expand_user_path, get_workspace_root_hint, join_paths, parent_of_pub,
    user_desktop_dir,
};

// Paridá de `toolShellCmd` / `toolShellPowerShell` (agent_exec_tools.go,
// alias antiguos de las tools de shell que siguen reconociéndose).
const TOOL_SHELL_CMD: &str = "shell_cmd";
const TOOL_SHELL_POWERSHELL: &str = "shell_powershell";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionRule {
    pub tool: String,
    #[serde(rename = "match", default, skip_serializing_if = "String::is_empty")]
    pub match_key: String,
    pub decision: String, // allow | deny
}

/// `null` y la ausencia del campo caen al mapa vacío (paridá del nil-map de Go
/// que `start` repara).
fn de_projects_null_as_default<'de, D>(
    d: D,
) -> Result<HashMap<String, Vec<PermissionRule>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt: Option<HashMap<String, Vec<PermissionRule>>> = serde::Deserialize::deserialize(d)?;
    Ok(opt.unwrap_or_default())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionRulesDoc {
    #[serde(default)]
    pub version: i32,
    #[serde(default, deserialize_with = "de_projects_null_as_default")]
    pub projects: HashMap<String, Vec<PermissionRule>>,
}

pub struct PermissionRulesStore {
    path: PathBuf,
    doc: RwLock<PermissionRulesDoc>,
}

impl PermissionRulesStore {
    /// Paridá de `newPermissionRulesStore`:
    /// `%APPDATA%\Estarus\permission_rules.json`.
    pub fn new() -> Self {
        Self {
            path: crate::stores::data_dir().join("permission_rules.json"),
            doc: RwLock::new(PermissionRulesDoc {
                version: 1,
                projects: HashMap::new(),
            }),
        }
    }

    /// Constructor con ruta explícita (paridá del acceso directo a `s.path`
    /// en los tests de Go).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            doc: RwLock::new(PermissionRulesDoc {
                version: 1,
                projects: HashMap::new(),
            }),
        }
    }

    /// Ruta del almacén (los tests de Go la comparan contra Temp).
    pub fn data_path(&self) -> &std::path::Path {
        &self.path
    }

    /// Paridá de `start`: lee el JSON si existe. Un JSON corrupto deja el
    /// estado actual; `projects: null` y `version: 0` se reparan al leerlos.
    pub fn start(&self) {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        let Ok(mut doc) = serde_json::from_slice::<PermissionRulesDoc>(&raw) else {
            return;
        };
        if doc.version == 0 {
            doc.version = 1;
        }
        *self.doc.write().unwrap() = doc;
    }

    /// Paridá de `saveLocked`.
    fn save_locked(&self, doc: &PermissionRulesDoc) -> Result<(), String> {
        let raw = serde_json::to_vec_pretty(doc).map_err(|e| e.to_string())?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, raw).map_err(|e| e.to_string())
    }

    /// Paridá de `addAlwaysAllow`: registra una regla allow para (proyecto,
    /// tool[, match]). La regla queda válida en memoria aunque la escritura
    /// falle; el error avisa de que NO sobrevivirá al reinicio.
    pub fn add_always_allow(
        &self,
        project_root: &str,
        tool: &str,
        match_val: &str,
    ) -> Result<(), String> {
        let key = normalize_project_key(project_root);
        if key.is_empty() {
            return Ok(());
        }
        let tool = normalize_native_tool_name(tool);
        let match_val = normalize_match_key(match_val);
        let mut doc = self.doc.write().unwrap();
        let rules = doc.projects.entry(key.clone()).or_default();
        for r in rules.iter() {
            if r.tool == tool && normalize_match_key(&r.match_key) == match_val {
                return Ok(());
            }
        }
        rules.push(PermissionRule {
            tool,
            match_key: match_val,
            decision: "allow".to_string(),
        });
        self.save_locked(&doc)
    }

    /// Paridá de `allows`: consulta las reglas del proyecto. Devuelve
    /// (permite, huboRegla).
    pub fn allows(
        &self,
        project_root: &str,
        tool: &str,
        paths: &[&str],
        command: &str,
    ) -> (bool, bool) {
        let key = normalize_project_key(project_root);
        if key.is_empty() {
            return (false, false);
        }
        let tool = normalize_native_tool_name(tool);
        let rules = {
            let doc = self.doc.read().unwrap();
            match doc.projects.get(&key) {
                Some(rules) => rules.clone(),
                None => Vec::new(),
            }
        };
        for r in &rules {
            if normalize_native_tool_name(&r.tool) != tool {
                continue;
            }
            if rule_matches(r, paths, command) {
                return (r.decision != "deny", true);
            }
        }
        (false, false)
    }
}

impl Default for PermissionRulesStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Paridá de `normalizeProjectKey` (con el separador del SO).
pub fn normalize_project_key(root: &str) -> String {
    let mut k = root.trim().to_lowercase();
    let trimmed_len = k.trim_end_matches(['/', '\\']).len();
    k.truncate(trimmed_len);
    if cfg!(windows) {
        k = k.replace('/', "\\");
    }
    k
}

/// Paridá de `normalizeMatchKey`.
pub fn normalize_match_key(v: &str) -> String {
    let mut k = v.trim().to_lowercase();
    if cfg!(windows) {
        k = k.replace('/', "\\");
    }
    k
}

fn normalize_native_tool_name(name: &str) -> String {
    estarus_rules::natives::normalize_native_tool_name(name)
}

/// Paridá de `ruleMatches`: dice si la regla aplica a esta llamada concreta.
pub fn rule_matches(r: &PermissionRule, paths: &[&str], command: &str) -> bool {
    let tool = normalize_native_tool_name(&r.tool);
    if tool == NATIVE_TOOL_RUN_POWERSHELL
        || tool == NATIVE_TOOL_RUN_CMD
        || tool == TOOL_SHELL_CMD
        || tool == TOOL_SHELL_POWERSHELL
    {
        if r.match_key.is_empty() {
            return true;
        }
        return normalize_match_key(command).starts_with(&normalize_match_key(&r.match_key));
    }
    // match = raíz de proyecto; todas las rutas deben caer dentro.
    if r.match_key.is_empty() {
        return true;
    }
    if paths.is_empty() {
        return true;
    }
    for p in paths {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if !path_inside_root(p, &r.match_key)
            && !path_inside_root(&relocate_path_to_turn_root(p), &r.match_key)
        {
            return false;
        }
    }
    true
}

/// Paridá de `pathInsideRoot` (agent_permissions.go): `filepath.Clean` +
/// `filepath.Rel`, con comparación de componentes sin distinguir mayúsculas en
/// Windows (sameWord = EqualFold).
pub fn path_inside_root(path: &str, root: &str) -> bool {
    let root = root.trim();
    if root.is_empty() {
        return true;
    }
    let p = clean_path(&expand_user_path(path));
    let r = clean_path(&expand_user_path(root));
    let Some(rel) = path_rel(&r, &p) else {
        return false;
    };
    rel != ".." && !rel.starts_with("..\\")
}

/// Paridá del `filepath.Rel` que necesita `pathInsideRoot`: rel de `target`
/// sobre `base` por componentes. None equivale al error de Go (sin prefijo
/// común suficiente, p.ej. unidades distintas) → «fuera».
pub fn path_rel(base: &str, target: &str) -> Option<String> {
    let norm = |s: &str| -> Vec<String> {
        s.replace('\\', "/")
            .split('/')
            .filter(|p| !p.is_empty() && *p != ".")
            .map(String::from)
            .collect()
    };
    let b = norm(base);
    let t = norm(target);
    let fold = |s: &str| -> String {
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s.to_string()
        }
    };
    let mut i = 0;
    while i < b.len() && i < t.len() && fold(&b[i]) == fold(&t[i]) {
        i += 1;
    }
    if i == b.len() && i == t.len() {
        return Some(".".to_string());
    }
    let mut parts: Vec<String> = vec!["..".to_string(); b.len() - i];
    parts.extend(t[i..].iter().cloned());
    if parts.is_empty() {
        return Some(".".to_string());
    }
    Some(parts.join("\\"))
}

/// Paridá de `relocatePathToTurnRoot` (agent_native_tools.go): las rutas
/// sueltas (solo nombre de archivo) y las del Escritorio se reubican a la
/// raíz del TURNO para que las reglas del proyecto las cubran.
pub fn relocate_path_to_turn_root(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let expanded = expand_user_path(path);
    let root = get_workspace_root_hint();
    if root.is_empty() || expanded.is_empty() {
        return expanded;
    }
    if path_inside_root(&expanded, &root) {
        return expanded;
    }
    let raw = path.replace('/', "\\");
    let filename_only = !go_is_abs(&raw) && !raw.contains('\\');
    let parent = clean_path(&parent_of_pub(&expanded));
    if filename_only || parent.to_lowercase() == clean_path(&user_desktop_dir()).to_lowercase() {
        return clean_path(&join_paths(&[&root, &go_base(&expanded)]));
    }
    expanded
}

/// Paridá de `filepath.IsAbs` en la variante del crate rules (fs_helpers):
/// «/x» y «\x» son absolutas; «C:x» (unidad sin separador) es relativa.
fn go_is_abs(p: &str) -> bool {
    p.starts_with('/')
        || p.starts_with('\\')
        || (p.len() >= 3
            && p.as_bytes()[1] == b':'
            && (p.as_bytes()[2] == b'\\' || p.as_bytes()[2] == b'/')
            && p.as_bytes()[0].is_ascii_alphabetic())
}

/// Paridá de `filepath.Base`.
fn go_base(p: &str) -> String {
    if p.is_empty() {
        return ".".to_string();
    }
    let trimmed = p.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        // Todo separadores: Go devolve uno.
        return p.chars().next().unwrap().to_string();
    }
    match trimmed.rfind(['/', '\\']) {
        Some(i) => trimmed[i + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// Paridá de `AgentToolApproval` (agent_approval.go): el tipo canónico del
/// permiso pendiente vive con el agente (F5/F8); aquí solo hacen falta los
/// campos que determinan el «match» de la regla.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentToolApproval {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

/// Paridá de `ruleMatchForApproval`: decide el «match» de la regla que se crea
/// al pulsar «siempre en este proyecto» — raíz del proyecto para archivos,
/// prefijo del comando para shell, vacío para el resto.
pub fn rule_match_for_approval(req: &AgentToolApproval, project_root: &str) -> String {
    let tool = normalize_native_tool_name(&req.name);
    if tool == NATIVE_TOOL_RUN_POWERSHELL
        || tool == NATIVE_TOOL_RUN_CMD
        || tool == TOOL_SHELL_CMD
        || tool == TOOL_SHELL_POWERSHELL
    {
        // Prefijo conservador: las dos primeras palabras del comando.
        let replaced = req.summary.replace('\n', " ");
        let fields: Vec<&str> = replaced.split_whitespace().collect();
        if fields.is_empty() {
            return String::new();
        }
        return fields.into_iter().take(2).collect::<Vec<_>>().join(" ");
    }
    project_root.to_string()
}

// F8 (bridge App): las puertas del App sobre este almacén se quedan en Go
// hasta que exista el App:
//   - `permissionRulesAllow` / `permissionRulesAllowCtx`: la raíz viene del
//     ctx del TURNO (`turnRootFromCtx`, R35); sin raíz el App calla.
//   - `AlwaysAllowAgentTool`: consume la tarjeta de aprobación
//     (`agentApprovalGate` / `pendingToolApproval`), señala la regla con
//     `ruleMatchForApproval` y responde al waiter; la raíz es la del turno
//     que preguntó (`pending.root`), con caída a la pista global
//     (`getWorkspaceRootHint`) solo para turnos sin identidad.

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn rule(tool: &str, match_key: &str) -> PermissionRule {
        PermissionRule {
            tool: tool.to_string(),
            match_key: match_key.to_string(),
            decision: "allow".to_string(),
        }
    }

    // — permission_rules_test.go —

    #[test]
    fn test_permission_rules_files_inside_project() {
        let root = r"C:\proyecto\demo";
        let s = PermissionRulesStore::with_path(
            PathBuf::from(crate::tests_support::temp_dir("rules_files"))
                .join("permission_rules.json"),
        );
        let (allow, found) = s.allows(root, "write_file", &[&format!(r"{root}\src\a.txt")], "");
        assert!(
            !found,
            "sin reglas no debe haber decisión: ({allow},{found})"
        );
        s.add_always_allow(root, "write_file", root).unwrap();
        let (allow, found) = s.allows(root, "write_file", &[&format!(r"{root}\src\a.txt")], "");
        assert!(
            found && allow,
            "dentro del proyecto debe permitir: ({allow},{found})"
        );
        let (_, found) = s.allows(root, "write_file", &[r"C:\otrado\file.txt"], "");
        assert!(!found, "fuera del proyecto la regla no debe aplicar");
        let (_, found) = s.allows(root, "edit_file", &[&format!(r"{root}\src\a.txt")], "");
        assert!(
            !found,
            "la regla es por herramienta; edit_file no está concedida"
        );
        let (_, found) = s.allows(
            r"C:\otro-proyecto",
            "write_file",
            &[&format!(r"{root}\src\a.txt")],
            "",
        );
        assert!(!found, "las reglas no cruzan de proyecto");
    }

    #[test]
    fn test_permission_rules_shell_prefix() {
        let root = r"C:\proyecto\demo";
        let s = PermissionRulesStore::with_path(
            PathBuf::from(crate::tests_support::temp_dir("rules_shell"))
                .join("permission_rules.json"),
        );
        s.add_always_allow(root, "run_powershell", "git commit")
            .unwrap();
        let (allow, found) = s.allows(root, "run_powershell", &[], r#"git commit -m "hola""#);
        assert!(
            found && allow,
            "prefijo git commit debe permitir: ({allow},{found})"
        );
        let (_, found) = s.allows(root, "run_powershell", &[], "git push origin main");
        assert!(!found, "otro comando no debe heredar el permiso");
    }

    #[test]
    fn test_permission_rules_persist() {
        let root = r"C:\proyecto\demo";
        let path = PathBuf::from(crate::tests_support::temp_dir("rules_persist"))
            .join("permission_rules.json");
        let s = PermissionRulesStore::with_path(path.clone());
        s.add_always_allow(root, "delete_path", root).unwrap();
        s.add_always_allow(root, "delete_path", root).unwrap(); // duplicada: no repite
        let fresh = PermissionRulesStore::with_path(path);
        fresh.start();
        let (_, found) = fresh.allows(root, "delete_path", &[&format!(r"{root}\borrar.txt")], "");
        assert!(found, "la regla debe sobrevivir al relanzamiento");
    }

    #[test]
    fn test_rule_match_for_approval() {
        let root = r"C:\proyecto\demo";
        let file_req = AgentToolApproval {
            name: "edit_file".to_string(),
            paths: vec![format!(r"{root}\a.txt")],
            ..Default::default()
        };
        assert_eq!(
            rule_match_for_approval(&file_req, root),
            root,
            "archivo → raíz de proyecto"
        );
        let shell_req = AgentToolApproval {
            name: "run_powershell".to_string(),
            summary: r#"git commit -m "x""#.to_string(),
            ..Default::default()
        };
        assert_eq!(
            rule_match_for_approval(&shell_req, root),
            "git commit",
            "shell → prefijo de comando"
        );
        let other_req = AgentToolApproval {
            name: "web_fetch".to_string(),
            summary: "https://ejemplo.com".to_string(),
            ..Default::default()
        };
        assert_eq!(
            rule_match_for_approval(&other_req, root),
            root,
            "resto → raíz"
        );
    }

    // — lazu_stores_units_test.go · TestReglesDePermisoDelProyeutu —
    // Las puertas del App (`permissionRulesAllowCtx` con la identidá del
    // turnu y `AlwaysAllowAgentTool` cola la tarxeta de l'aprobación) llegan
    // con F8; equí se espeya'l restu del test.

    #[test]
    fn test_regles_de_permiso_del_proyeutu() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("lazu_reglas");
        std::env::set_var("APPDATA", &dir);
        // La pista global de workspace fuera (los turnos sin raíz caen n'ella).
        estarus_rules::workspace::set_workspace_root_hint("");

        let s = PermissionRulesStore::new();
        assert_eq!(
            s.data_path(),
            Path::new(&dir)
                .join("Estarus")
                .join("permission_rules.json"),
            "la ruta del store"
        );
        s.start(); // ensin ficheru: la versión 1 y el mapa non-nil
        {
            let doc = s.doc.read().unwrap();
            // (El «non-nil» del mapa ye estructural en Rust: HashMap vacíu.)
            assert_eq!(doc.version, 1, "l'estáu inicial (versión)");
        }

        // Les normalizaciones de clave (con el separador del SO).
        let k = normalize_project_key(&format!(" {}\\", Path::new(&dir).join("x").display()));
        assert!(
            k.to_lowercase().ends_with('x'),
            "normalizeProjectKey: {k:?}"
        );
        let k = normalize_match_key("A/B/C");
        assert!(
            k.contains('\\'),
            "normalizeMatchKey tien que pasar les barras: {k:?}"
        );

        // El proyeutu con clave bueya nun rexistra nada.
        s.add_always_allow("", "read_file", "").unwrap();
        {
            let doc = s.doc.read().unwrap();
            assert!(doc.projects.is_empty(), "ensin clave nun hai proyeutu");
        }

        // Archivos: la regla de la raíz val pa les rutes de dientro y non pa les de fuera.
        s.add_always_allow(&dir, "read_file", &dir).unwrap();
        let (ok, found) = s.allows(&dir, "read_file", &[&format!("{}\\a.html", dir), ""], "");
        assert!(ok && found, "la ruta de dentro: {ok} / {found}");
        let (ok, found) = s.allows(&dir, "read_file", &[&format!("{}\\sub\\b.html", dir)], "");
        assert!(ok && found, "el nidiu de dentro: {ok} / {found}");
        let outside = Path::new(&dir).parent().unwrap().join("otru.html");
        let (ok, found) = s.allows(&dir, "read_file", &[&outside.to_string_lossy()], "");
        assert!(
            !(ok || found),
            "la ruta de fuera nun ta cubierta: {ok} / {found}"
        );
        // Sin rutes, la regla de la raíz val (el match nun pesa).
        let (ok, found) = s.allows(&dir, "read_file", &[], "");
        assert!(ok && found, "ensin rutes: {ok} / {found}");
        // El dedupe: la mesma regla nun se repite.
        s.add_always_allow(&dir, "read_file", &dir).unwrap();
        {
            let doc = s.doc.read().unwrap();
            let n = doc
                .projects
                .get(&normalize_project_key(&dir))
                .map(|v| v.len())
                .unwrap_or(0);
            assert_eq!(n, 1, "la regla duplicada: {n}");
        }

        // Shell: el match ye'l prefiju del comando.
        s.add_always_allow(&dir, "run_powershell", "Get-ChildItem")
            .unwrap();
        let (ok, found) = s.allows(&dir, "run_powershell", &[], "Get-ChildItem -Force");
        assert!(ok && found, "el prefiju del shell: {ok} / {found}");
        let (ok, found) = s.allows(&dir, "run_powershell", &[], "Remove-Item x");
        assert!(
            !(ok || found),
            "fuera del prefiju nun hai regla: {ok} / {found}"
        );
        // Una regla de shell ensin match val pa cualquier comando (alta direuta
        // al doc, como'l test de Go, que nun reescribe el discu).
        {
            let mut doc = s.doc.write().unwrap();
            doc.projects
                .entry(normalize_project_key(&dir))
                .or_default()
                .push(rule("run_cmd", ""));
        }
        let (ok, found) = s.allows(&dir, "run_cmd", &[], "dir");
        assert!(ok && found, "el shell ensin match: {ok} / {found}");
        // Nenguna regla pa esa herramienta: `found` false.
        let (ok, found) = s.allows(&dir, "write_file", &[], "");
        assert!(
            !(ok || found),
            "ensin regla pa esa herramienta: {ok} / {found}"
        );
        // Con clave bueya.
        let (ok, found) = s.allows("", "read_file", &[], "");
        assert!(!(ok || found), "con clave bueya: {ok} / {found}");

        // F8: `nilRules.allows` (nil receiver de Go), `permissionRulesAllowCtx`
        // col ctx del turnu y `AlwaysAllowAgentTool` cola tarxeta de l'aprobación:
        // lleguen cola puerta del App (ver comentariu arriba).

        // El discu: un store nuevu lleva les regles del JSON escritu. Contractu
        // midíu: l'alta direuta del `run_cmd` nun reescribe'l discu, que queda
        // coles dos regles que pasaren por `saveLocked`.
        let s2 = PermissionRulesStore::new();
        s2.start();
        {
            let doc = s2.doc.read().unwrap();
            let n = doc
                .projects
                .get(&normalize_project_key(&dir))
                .map(|v| v.len())
                .unwrap_or(0);
            assert_eq!(n, 2, "l'ida y vuelta del discu: {n} regles");
        }

        // F8: la tarxeta t3 (`write_file` cola pista global) suma la cuarta
        // regla y reescribe'l discu; les comprobaciones de n==4 lleguen con F8.

        // El JSON del discu con `version` 0 y `projects` nulu se migra al lleeolu.
        std::fs::write(s.data_path(), br#"{"projects":null}"#).unwrap();
        let s3 = PermissionRulesStore::new();
        s3.start();
        {
            let doc = s3.doc.read().unwrap();
            assert_eq!(doc.version, 1, "la migración del JSON (versión)");
            assert!(
                doc.projects.is_empty(),
                "la migración del JSON (proyeutos non-nil)"
            );
        }
        // El JSON corruptu dexa l'estáu anterior.
        std::fs::write(s.data_path(), b"{").unwrap();
        let s4 = PermissionRulesStore::new();
        {
            let mut previu = HashMap::new();
            previu.insert("previu".to_string(), vec![rule("read_file", "")]);
            *s4.doc.write().unwrap() = PermissionRulesDoc {
                version: 1,
                projects: previu,
            };
        }
        s4.start();
        {
            let doc = s4.doc.read().unwrap();
            assert!(
                doc.projects.contains_key("previu"),
                "el JSON corruptu tien que caltener l'estáu"
            );
        }
    }
}
