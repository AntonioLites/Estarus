//! La vista del espacio de trabajo para la UI: accesos rápidos, listado de
//! carpeta y cambios de git, port de `workspace_files.go` +
//! `workspace_changes.go`. La raíz activa y los proyectos llegan inyectados
//! (el App de Go los lee de sus campos).

use std::path::Path;

use serde::{Deserialize, Serialize};

use estarus_rules::workspace::{clean_path, expand_user_path};

use super::undo::AgentChange;

/// El tope de entradas del listado (`workspaceListLimit`).
pub const WORKSPACE_LIST_LIMIT: usize = 600;
/// El tope de ficheros del panel de cambios (`changesFileLimit`).
pub const CHANGES_FILE_LIMIT: usize = 60;
/// El tope de runes del diff por fichero (`changesDiffRunes`).
pub const CHANGES_DIFF_RUNES: usize = 6000;
/// El timeout de cada git (`changesGitTimeout`).
pub const CHANGES_GIT_TIMEOUT_SECS: u64 = 20;

/// Un acceso rápido (`WorkspaceRoot`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRoot {
    pub label: String,
    pub path: String,
    /// workspace | home | special | project
    pub kind: String,
    pub exists: bool,
}

/// Una entrada del listado (`WorkspaceEntry`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceEntry {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub ext: String,
    #[serde(rename = "is_dir")]
    pub is_dir: bool,
    pub size: i64,
    #[serde(rename = "modified_at")]
    pub modified_at: String,
    pub missing: bool,
    #[serde(rename = "has_children")]
    pub has_children: bool,
}

/// El contenido de una carpeta (`WorkspaceListing`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceListing {
    pub path: String,
    pub parent: String,
    pub exists: bool,
    pub truncated: bool,
    pub dirs: i64,
    pub files: i64,
    pub entries: Vec<WorkspaceEntry>,
    pub roots: Vec<WorkspaceRoot>,
    pub message: String,
}

/// Un fichero modificado (`WorkspaceChangeFile`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceChangeFile {
    pub path: String,
    pub status: String,
    pub label: String,
    pub staged: bool,
    pub untracked: bool,
    pub added: i64,
    pub deleted: i64,
    #[serde(default)]
    pub diff: String,
    pub truncated: bool,
}

/// El panel de cambios (`WorkspaceChanges`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceChanges {
    pub dir: String,
    pub branch: String,
    #[serde(rename = "is_repo")]
    pub is_repo: bool,
    pub files: Vec<WorkspaceChangeFile>,
    #[serde(rename = "session_changes")]
    pub session_changes: Vec<AgentChange>,
    #[serde(rename = "added_total")]
    pub added_total: i64,
    #[serde(rename = "deleted_total")]
    pub deleted_total: i64,
    pub message: String,
    #[serde(rename = "checked_at")]
    pub checked_at: String,
}

/// El perfil de usuario (`os.UserHomeDir`).
fn home_dir() -> String {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default()
}

/// La carpeta de config (`os.UserConfigDir`).
fn config_dir() -> String {
    if let Ok(v) = std::env::var("APPDATA") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    let home = home_dir();
    if home.is_empty() {
        String::new()
    } else {
        format!("{home}/.config")
    }
}

/// La carpeta de caché (`os.UserCacheDir`).
fn cache_dir() -> String {
    if let Ok(v) = std::env::var("LOCALAPPDATA") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    let home = home_dir();
    if home.is_empty() {
        String::new()
    } else {
        format!("{home}/.cache")
    }
}

fn join_win(base: &str, name: &str) -> String {
    let base = base.trim_end_matches(['\\', '/']);
    if base.is_empty() {
        return String::new();
    }
    format!("{base}\\{name}")
}

fn add_root(
    seen: &mut Vec<String>,
    out: &mut Vec<WorkspaceRoot>,
    label: &str,
    path: &str,
    kind: &str,
) {
    let path = path.trim().to_string();
    if path.is_empty() {
        return;
    }
    let clean = clean_path(&path);
    let key = clean.to_lowercase();
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    out.push(WorkspaceRoot {
        label: label.to_string(),
        exists: workspace_path_exists(&clean),
        path: clean,
        kind: kind.to_string(),
    });
}

/// `workspacePathExists`.
pub fn workspace_path_exists(path: &str) -> bool {
    std::fs::metadata(path).is_ok()
}

/// `ListWorkspaceRoots`: los accesos rápidos del explorador. `projects` son
/// pares (nombre, working_dir) del store de proyectos.
pub fn list_workspace_roots(
    workspace_root: &str,
    projects: &[(String, String)],
) -> Vec<WorkspaceRoot> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<WorkspaceRoot> = Vec::new();
    let root = workspace_root.trim();
    if !root.is_empty() {
        // Etiqueta corta: el selector del explorador es estrecho.
        add_root(&mut seen, &mut out, "Trabajo", root, "workspace");
    }
    let home = home_dir();
    if !home.is_empty() {
        add_root(&mut seen, &mut out, "Inicio", &home, "home");
        add_root(
            &mut seen,
            &mut out,
            "Escritorio",
            &join_win(&home, "Desktop"),
            "special",
        );
        add_root(
            &mut seen,
            &mut out,
            "Documentos",
            &join_win(&home, "Documents"),
            "special",
        );
        add_root(
            &mut seen,
            &mut out,
            "Descargas",
            &join_win(&home, "Downloads"),
            "special",
        );
    }
    for (name, dir) in projects {
        add_root(&mut seen, &mut out, name, dir, "project");
    }
    #[cfg(target_os = "windows")]
    add_root(&mut seen, &mut out, "Disco local (C:)", "C:\\", "special");
    #[cfg(not(target_os = "windows"))]
    add_root(&mut seen, &mut out, "Sistema (/)", "/", "special");
    out
}

/// `workspaceAllowedRoots`: dentro de qué raíces se puede mirar.
pub fn workspace_allowed_roots(workspace_root: &str, projects: &[(String, String)]) -> Vec<String> {
    let mut roots = Vec::new();
    let root = workspace_root.trim();
    if !root.is_empty() {
        roots.push(root.to_string());
    }
    let home = home_dir();
    if !home.is_empty() {
        roots.push(home);
    }
    let config = config_dir();
    if !config.is_empty() {
        roots.push(config);
    }
    let cache = cache_dir();
    if !cache.is_empty() {
        roots.push(cache);
    }
    for (_, dir) in projects {
        let dir = dir.trim();
        if !dir.is_empty() {
            roots.push(dir.to_string());
        }
    }
    roots
}

/// `workspacePathAllowed`: ¿el objetivo cae dentro de alguna raíz?
pub fn workspace_path_allowed(target: &str, allowed: &[String]) -> bool {
    let clean = clean_path(target).to_lowercase();
    for root in allowed {
        let prefix = clean_path(root);
        if prefix.is_empty() {
            continue;
        }
        let prefix = prefix.to_lowercase();
        if clean == prefix
            || clean.starts_with(format!("{prefix}\\").as_str())
            || clean.starts_with(format!("{prefix}/").as_str())
        {
            return true;
        }
    }
    false
}

/// `workspaceParentOf`: la carpeta contenedora sin pasar de la raíz.
pub fn workspace_parent_of(path: &str) -> String {
    let parent = estarus_rules::workspace::parent_of_pub(&clean_path(path));
    if clean_path(&parent) == clean_path(path) {
        return String::new();
    }
    parent
}

/// `ListWorkspaceDir`: directores primero, después archivos, ambos por nombre.
pub fn list_workspace_dir(
    path: &str,
    workspace_root: &str,
    projects: &[(String, String)],
) -> WorkspaceListing {
    let mut target = path.trim().to_string();
    if target.is_empty() {
        target = workspace_root.trim().to_string();
        if target.is_empty() {
            let home = home_dir();
            if home.is_empty() {
                return WorkspaceListing {
                    message: "no hay carpeta de trabajo ni carpeta de usuario que abrir"
                        .to_string(),
                    ..Default::default()
                };
            }
            target = home;
        }
    }
    target = expand_user_path(&target);
    let allowed = workspace_allowed_roots(workspace_root, projects);
    if !workspace_path_allowed(&target, &allowed) {
        return WorkspaceListing {
            message: format!("no se puede listar {target}: está fuera de tus carpetas autorizadas"),
            ..Default::default()
        };
    }
    let target = clean_path(&target);
    let parent = workspace_parent_of(&target);
    let roots = list_workspace_roots(workspace_root, projects);
    let read = std::fs::read_dir(&target);
    let dir_entries = match read {
        Ok(entries) => entries,
        Err(e) => {
            return WorkspaceListing {
                parent,
                roots,
                message: format!("No se pudo abrir la carpeta: {e}"),
                ..Default::default()
            };
        }
    };
    let mut listing = WorkspaceListing {
        exists: true,
        parent,
        roots,
        ..Default::default()
    };
    for item in dir_entries.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        let mut entry = WorkspaceEntry {
            name: name.clone(),
            ..Default::default()
        };
        if name.starts_with('.') {
            entry.ext = "dot".to_string();
        }
        match item.metadata() {
            Ok(info) => {
                entry.size = info.len() as i64;
                entry.modified_at = info
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| crate::stores::format_rfc3339(d.as_secs() as i64))
                    .unwrap_or_default();
            }
            Err(_) => entry.missing = true,
        }
        let full = format!("{target}\\{name}");
        entry.path = full.clone();
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            entry.is_dir = true;
            listing.dirs += 1;
        } else {
            let ext = Path::new(&name)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            entry.ext = ext;
            listing.files += 1;
        }
        listing.entries.push(entry);
        if listing.entries.len() >= WORKSPACE_LIST_LIMIT {
            listing.truncated = true;
            break;
        }
    }
    listing.entries.sort_by(|left, right| {
        if left.is_dir != right.is_dir {
            return if right.is_dir {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        left.name.to_lowercase().cmp(&right.name.to_lowercase())
    });
    if listing.entries.is_empty() {
        listing.message = "Carpeta vacía.".to_string();
    }
    listing
}

/// `workspaceChangesDir`: la carpeta pedida, la de trabajo o la de un proyecto.
pub fn workspace_changes_dir(
    working_dir: &str,
    workspace_root: &str,
    projects: &[(String, String)],
) -> String {
    let dir = expand_user_path(working_dir);
    if !dir.trim().is_empty() {
        return dir;
    }
    let root = workspace_root.trim();
    if !root.is_empty() {
        return root.to_string();
    }
    for (_, dir) in projects {
        let dir = dir.trim();
        if !dir.is_empty() {
            return dir.to_string();
        }
    }
    String::new()
}

/// `normalizeGitPath`: quita las comillas de git y uniforma separadores.
fn normalize_git_path(value: &str) -> String {
    let value = value.trim().trim_matches('"');
    value.replace('\\', "/")
}

/// `parseNumstat`.
fn parse_numstat(value: &str) -> i64 {
    let value = value.trim();
    if value == "-" || value.is_empty() {
        return 0;
    }
    let mut n: i64 = 0;
    for digit in value.chars() {
        if !digit.is_ascii_digit() {
            return 0;
        }
        n = n * 10 + (digit as i64 - '0' as i64);
    }
    n
}

/// `workspaceStatusLabel`.
pub fn workspace_status_label(status: &str) -> &'static str {
    match status.trim() {
        "??" => "nuevo",
        "M" | "MM" | "AM" => "modificado",
        "A" => "añadido",
        "D" => "borrado",
        "R" | "RM" => "renombrado",
        "UU" | "AA" | "DD" => "en conflicto",
        _ => "modificado",
    }
}

/// `workspaceReadPreview`: las primeras líneas de un fichero nuevo para el
/// diff sintético. Binario (nulos antes de 800 bytes) o mayor de 256 KiB, no.
fn workspace_read_preview(path: &str) -> Option<Vec<String>> {
    let info = std::fs::metadata(path).ok()?;
    if info.is_dir() || info.len() > 256 * 1024 {
        return None;
    }
    let payload = std::fs::read(path).ok()?;
    if payload.is_empty() {
        return None;
    }
    if let Some(index) = payload.iter().position(|b| *b == 0) {
        if index < 800 {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&payload).replace("\r\n", "\n");
    let mut lines: Vec<String> = text
        .trim_end_matches('\n')
        .split('\n')
        .map(|s| s.to_string())
        .collect();
    if lines.len() > 400 {
        lines.truncate(400);
    }
    Some(lines)
}

/// Corta a `max` runes (el Go cuenta runes, no bytes).
fn truncate_runes(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// `GetWorkspaceChanges`: estado de git + diffs + los cambios de la sesión.
pub fn get_workspace_changes(
    working_dir: &str,
    workspace_root: &str,
    projects: &[(String, String)],
    session_changes: Vec<AgentChange>,
) -> WorkspaceChanges {
    let dir = workspace_changes_dir(working_dir, workspace_root, projects);
    let mut result = WorkspaceChanges {
        dir: dir.clone(),
        files: Vec::new(),
        session_changes,
        checked_at: crate::stores::now_rfc3339(),
        ..Default::default()
    };
    if dir.is_empty() {
        result.message =
            "Vincula una carpeta de trabajo para ver los cambios del proyecto.".to_string();
        return result;
    }
    match std::fs::metadata(&dir) {
        Ok(info) if info.is_dir() => {}
        _ => {
            result.message = format!("La carpeta de trabajo no está accesible: {dir}");
            return result;
        }
    }
    let git = |args: &[&str]| super::git::run_git_bounded(&dir, "", CHANGES_GIT_TIMEOUT_SECS, args);
    let branch = match git(&["rev-parse", "--abbrev-ref", "HEAD"]) {
        Ok(branch) => branch,
        Err(_) => {
            result.message =
                "Esta carpeta no es un repositorio de git; se muestran solo los cambios de la sesión."
                    .to_string();
            return result;
        }
    };
    result.is_repo = true;
    result.branch = branch.trim().to_string();
    if result.branch == "HEAD" {
        if let Ok(short) = git(&["rev-parse", "--short", "HEAD"]) {
            result.branch = format!("@{}", short.trim());
        }
    }
    let status_out = match git(&["status", "--porcelain"]) {
        Ok(out) => out,
        Err(e) => {
            result.message = format!("git status falló: {e}");
            return result;
        }
    };
    if status_out.trim().is_empty() {
        result.message = format!("Sin cambios pendientes en {}.", result.branch);
        return result;
    }

    // numstat va separado por tabs: partir por espacios rompería rutas con huecos.
    let mut numstat: std::collections::HashMap<String, (i64, i64)> =
        std::collections::HashMap::new();
    for staged in [false, true] {
        let args: Vec<&str> = if staged {
            vec!["diff", "--cached", "--numstat"]
        } else {
            vec!["diff", "--numstat"]
        };
        let out = match git(&args) {
            Ok(out) => out,
            Err(_) => continue,
        };
        for line in out.split('\n') {
            let fields: Vec<&str> = line.trim_end_matches('\r').splitn(3, '\t').collect();
            if fields.len() < 3 {
                continue;
            }
            let key = normalize_git_path(fields[2]);
            let entry = numstat.entry(key).or_insert((0, 0));
            entry.0 += parse_numstat(fields[0]);
            entry.1 += parse_numstat(fields[1]);
        }
    }

    let status_flat = status_out.replace('\r', "");
    let lines: Vec<&str> = status_flat.split('\n').collect();
    for line in &lines {
        let bytes = line.as_bytes();
        if bytes.len() < 4 {
            continue;
        }
        // Formato porcelain: XY<espacio>ruta. X = índice (staged), Y = árbol.
        let index_status = bytes[0] as char;
        let worktree_status = bytes[1] as char;
        let staged = index_status != ' ' && index_status != '?';
        let untracked = index_status == '?' && worktree_status == '?';
        let status = if staged {
            index_status
        } else if worktree_status != ' ' {
            worktree_status
        } else {
            'M'
        };
        let raw_path = line[3..].trim();
        if raw_path.is_empty() {
            continue;
        }
        // Los renombrados vienen como «viejo -> nuevo»: nos queda el nuevo.
        let raw_path = match raw_path.find(" -> ") {
            Some(index) => &raw_path[index + 4..],
            None => raw_path,
        };
        let rel = normalize_git_path(raw_path);
        let mut file = WorkspaceChangeFile {
            path: format!("{dir}\\{}", rel.replace('/', "\\")),
            status: status.to_string(),
            label: workspace_status_label(&status.to_string()).to_string(),
            staged,
            untracked,
            ..Default::default()
        };
        if let Some(counts) = numstat.get(&rel) {
            file.added = counts.0;
            file.deleted = counts.1;
        }
        result.added_total += file.added;
        result.deleted_total += file.deleted;
        if file.untracked {
            // git no da diff de lo no rastreado: se construye un «añadido».
            if let Some(preview) = workspace_read_preview(&file.path) {
                file.added = preview.len() as i64;
                result.added_total += preview.len() as i64;
                let mut builder = String::new();
                builder.push_str(&format!(
                    "--- a/{rel}\n+++ b/{rel}\n@@ -0,0 +1,{} @@\n",
                    preview.len()
                ));
                for item in &preview {
                    builder.push('+');
                    builder.push_str(item);
                    builder.push('\n');
                }
                file.diff = builder;
            }
        }
        if !file.untracked && result.files.len() < CHANGES_FILE_LIMIT {
            // Diff contra HEAD: lo stageado y lo del árbol a la vez.
            if let Ok(diff) = git(&["diff", "HEAD", "--", &rel]) {
                let text = diff.trim_end_matches(['\r', '\n']).to_string();
                if !text.is_empty() {
                    if text.chars().count() > CHANGES_DIFF_RUNES {
                        file.diff = format!("{}\n…", truncate_runes(&text, CHANGES_DIFF_RUNES));
                        file.truncated = true;
                    } else {
                        file.diff = text;
                    }
                }
            }
        }
        result.files.push(file);
    }
    if lines.len() > CHANGES_FILE_LIMIT {
        result.message = format!(
            "Mostrando {CHANGES_FILE_LIMIT} de {} archivos modificados.",
            lines.len()
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<(String, String)> {
        vec![("MiProyecto".to_string(), "C:\\prj\\miproyecto".to_string())]
    }

    #[test]
    fn test_roots_orden_y_etiquetas() {
        let roots = list_workspace_roots("C:\\trabajo", &projects());
        let labels: Vec<&str> = roots.iter().map(|r| r.label.as_str()).collect();
        assert!(labels.contains(&"Trabajo"));
        assert!(labels.contains(&"Inicio"));
        assert!(labels.contains(&"Escritorio"));
        assert!(labels.contains(&"MiProyecto"));
        assert!(labels.contains(&"Disco local (C:)"));
        let trabajo = roots.iter().find(|r| r.label == "Trabajo").unwrap();
        assert_eq!(trabajo.kind, "workspace");
    }

    #[test]
    fn test_roots_sin_duplicados() {
        let roots = list_workspace_roots("C:\\trabajo", &[("A".into(), "C:\\trabajo".into())]);
        let count = roots.iter().filter(|r| r.path == "C:\\trabajo").count();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_path_allowed() {
        let allowed = workspace_allowed_roots("C:\\trabajo", &projects());
        assert!(workspace_path_allowed("C:\\trabajo\\sub", &allowed));
        assert!(workspace_path_allowed("C:\\prj\\miproyecto\\x", &allowed));
        assert!(!workspace_path_allowed("D:\\otro", &allowed));
    }

    #[test]
    fn test_list_dir_fuera_de_raices() {
        let listing = list_workspace_dir("Q:\\sinpermiso", "C:\\trabajo", &projects());
        assert!(!listing.exists);
        assert!(listing
            .message
            .contains("fuera de tus carpetas autorizadas"));
    }

    #[test]
    fn test_status_labels() {
        assert_eq!(workspace_status_label("??"), "nuevo");
        assert_eq!(workspace_status_label("A"), "añadido");
        assert_eq!(workspace_status_label("UU"), "en conflicto");
        assert_eq!(workspace_status_label("X"), "modificado");
    }

    #[test]
    fn test_numstat_y_normalize() {
        assert_eq!(parse_numstat("12"), 12);
        assert_eq!(parse_numstat("-"), 0);
        assert_eq!(parse_numstat("x2"), 0);
        assert_eq!(normalize_git_path("\"a b/c.txt\""), "a b/c.txt");
    }

    #[test]
    fn test_changes_dir_prioridad() {
        assert_eq!(
            workspace_changes_dir("D:\\pedido", "C:\\trabajo", &projects()),
            "D:\\pedido"
        );
        assert_eq!(
            workspace_changes_dir("", "C:\\trabajo", &projects()),
            "C:\\trabajo"
        );
        assert_eq!(
            workspace_changes_dir("", "", &projects()),
            "C:\\prj\\miproyecto"
        );
        assert_eq!(workspace_changes_dir("", "", &[]), "");
    }

    #[test]
    fn test_changes_sin_carpeta() {
        let out = get_workspace_changes("", "", &[], Vec::new());
        assert!(out.message.contains("Vincula una carpeta de trabajo"));
    }

    #[test]
    fn test_changes_no_repo() {
        let tmp = std::env::temp_dir().join("estarus_wv_no_repo");
        let _ = std::fs::create_dir_all(&tmp);
        let out = get_workspace_changes(tmp.to_string_lossy().as_ref(), "", &[], Vec::new());
        assert!(!out.is_repo);
        assert!(out.message.contains("no es un repositorio de git"));
    }
}
