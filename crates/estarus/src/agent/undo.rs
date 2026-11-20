//! Deshacer cambios del agente, port de
//! `Estarus/internal/estarus/agent_undo.go`. La clave del lote es la SESIÓN
//! del turno (R39), no un turnID global: dos sesiones en marcha no comparten
//! lote y deshacer en una no revierte la edición de la otra.
//!
//! La papelera (`sendToRecycleBin`, SHFileOperation en recycle_bin_windows.go)
//! llega con el subsistema nativo de Windows (F7); aquí va inyectada.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_RENAME_PATH,
    NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::workspace::expand_user_path;
use serde::{Deserialize, Serialize};

/// `maxUndoSnapshotBytes`.
pub const MAX_UNDO_SNAPSHOT_BYTES: u64 = 8 * 1024 * 1024;

/// El anillo de cambios vivos (R23).
const UNDO_RING: usize = 200;

/// Un cambio de archivo registrado para revisar/deshacer (`AgentChange`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentChange {
    pub id: String,
    pub turn_id: String,
    #[serde(default, rename = "session_id")]
    pub session_id: String,
    pub tool: String,
    /// write | edit | delete | rename | mkdir
    pub kind: String,
    pub path: String,
    #[serde(default, rename = "new_path")]
    pub new_path: String,
    pub created: bool,
    #[serde(default)]
    pub diff: String,
    #[serde(default, rename = "created_at")]
    pub created_at: String,
    #[serde(default)]
    pub undone: bool,
}

/// La papelera inyectable (F7 la conecta a SHFileOperation).
pub type RecycleBinFn<'a> = &'a dyn Fn(&str) -> Result<(), String>;

struct UndoInner {
    turn_id: String,
    live: HashMap<String, String>,
    changes: Vec<AgentChange>,
    last_seen: HashMap<String, i64>,
}

/// El almacén de undo (`agentUndoStore`).
pub struct AgentUndoStore {
    dir: PathBuf,
    inner: Mutex<UndoInner>,
}

/// El almacén a nivel de app (el `a.undo` del App de Go): acumula los cambios
/// entre turnos para el panel «Cambios» y la revisión. Los turnos y el puente
/// Tauri comparten ESTA instancia.
static APP_UNDO: std::sync::OnceLock<AgentUndoStore> = std::sync::OnceLock::new();

/// `a.undo`: el almacén compartido de la app.
pub fn app_undo_store() -> &'static AgentUndoStore {
    APP_UNDO.get_or_init(AgentUndoStore::new)
}

/// El generador de ids (el `coworkID` de Go: prefijo + uuid).
fn cowork_id(prefix: &str) -> String {
    format!("{}-{}", prefix, uuid::Uuid::new_v4())
}

impl AgentUndoStore {
    /// `newAgentUndoStore`: carpeta `%APPDATA%\Estarus\undo` (o la que se pase
    /// para las pruebas).
    pub fn new() -> Self {
        let dir = crate::stores::data_dir().join("undo");
        let _ = std::fs::create_dir_all(&dir);
        Self::with_dir(dir)
    }

    /// Almacén en una carpeta concreta (tests).
    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            inner: Mutex::new(UndoInner {
                turn_id: String::new(),
                live: HashMap::new(),
                changes: Vec::new(),
                last_seen: HashMap::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, UndoInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `beginTurnSessionKey`: reparte un turnID nuevo para SU sesión (no pisa
    /// el lote vivo de otra) y lo deja como reserva global.
    pub fn begin_turn_session_key(&self, session_id: &str) {
        let mut inner = self.lock();
        let new_id = cowork_id("turn");
        inner.turn_id = new_id.clone();
        if !session_id.is_empty() {
            inner.live.insert(session_id.to_string(), new_id);
        }
    }

    /// `beginTurn` (reserva sin identidad).
    pub fn begin_turn(&self) {
        self.begin_turn_session_key("");
    }

    /// `liveTurnFor`.
    pub fn live_turn_for(&self, session_id: &str) -> String {
        let inner = self.lock();
        if session_id.is_empty() {
            return inner.turn_id.clone();
        }
        inner.live.get(session_id).cloned().unwrap_or_default()
    }

    /// `liveOrLastTurnFor`: el lote vivo y, si la sesión no arrancó, el último
    /// que dejó cambios; si tampoco, uno nuevo.
    pub fn live_or_last_turn_for(&self, session_id: &str) -> String {
        let mut inner = self.lock();
        Self::live_or_last_turn_for_locked(&mut inner, session_id)
    }

    /// El cuerpo sin lock propio (R39: el llamador ya lo tiene — en Go el
    /// mutex lo pide el store una única vez; un Mutex de std no es reentrante).
    fn live_or_last_turn_for_locked(inner: &mut UndoInner, session_id: &str) -> String {
        if session_id.is_empty() {
            if inner.turn_id.is_empty() {
                inner.turn_id = cowork_id("turn");
            }
            return inner.turn_id.clone();
        }
        if let Some(t) = inner.live.get(session_id) {
            if !t.is_empty() {
                return t.clone();
            }
        }
        for ch in inner.changes.iter().rev() {
            if ch.session_id == session_id && !ch.turn_id.is_empty() {
                return ch.turn_id.clone();
            }
        }
        let id = cowork_id("turn");
        inner.live.insert(session_id.to_string(), id.clone());
        id
    }

    fn touch_session(inner: &mut UndoInner, session_id: &str, at: i64) {
        if !session_id.is_empty() {
            inner.last_seen.insert(session_id.to_string(), at);
        }
    }

    /// `pickSessionForUndo` (R39): el turno activo si tiene lote; si no, la
    /// sesión de actividad más reciente.
    pub fn pick_session_for_undo(&self, global_session: &str) -> String {
        let inner = self.lock();
        Self::pick_session_for_undo_locked(&inner, global_session)
    }

    fn pick_session_for_undo_locked(inner: &UndoInner, global_session: &str) -> String {
        if !global_session.is_empty()
            && !Self::live_turn_for_locked_inner(inner, global_session).is_empty()
        {
            return global_session.to_string();
        }
        let mut best = String::new();
        let mut best_at = 0i64;
        for (k, t) in inner.last_seen.iter() {
            if Self::live_turn_for_locked_inner(inner, k).is_empty() {
                continue;
            }
            if best.is_empty() || *t > best_at {
                best = k.clone();
                best_at = *t;
            }
        }
        best
    }

    fn live_turn_for_locked(&self, inner: &UndoInner, session_id: &str) -> String {
        Self::live_turn_for_locked_inner(inner, session_id)
    }

    fn live_turn_for_locked_inner(inner: &UndoInner, session_id: &str) -> String {
        if session_id.is_empty() {
            return inner.turn_id.clone();
        }
        inner.live.get(session_id).cloned().unwrap_or_default()
    }

    fn snapshot_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.bak"))
    }

    /// `snapshotBeforeTool` como método del store (el App solo aporta la clave
    /// de sesión, R39).
    pub fn snapshot_before_tool(&self, session_key: &str, name: &str, paths: &[&str]) {
        let name = normalize_native_tool_name(name);
        match name.as_str() {
            NATIVE_TOOL_WRITE_FILE
            | NATIVE_TOOL_EDIT_FILE
            | NATIVE_TOOL_APPLY_PATCH
            | NATIVE_TOOL_DELETE_PATH
            | NATIVE_TOOL_RENAME_PATH
            | NATIVE_TOOL_CREATE_FOLDER => {}
            _ => return,
        }
        let mut inner = self.lock();
        let live = Self::live_or_last_turn_for_locked(&mut inner, session_key);
        let now = crate::stores::now_rfc3339();
        let Some(primary) = paths.first().filter(|p| !p.is_empty()) else {
            return;
        };
        let primary = *primary;
        let mut change = AgentChange {
            id: cowork_id("chg"),
            turn_id: live,
            session_id: session_key.to_string(),
            tool: name.clone(),
            path: primary.to_string(),
            created_at: now,
            ..Default::default()
        };
        change.kind = match name.as_str() {
            n if n == NATIVE_TOOL_CREATE_FOLDER => "mkdir".to_string(),
            n if n == NATIVE_TOOL_DELETE_PATH => "delete".to_string(),
            n if n == NATIVE_TOOL_RENAME_PATH => {
                if let Some(second) = paths.get(1) {
                    change.new_path = second.to_string();
                }
                "rename".to_string()
            }
            n if n == NATIVE_TOOL_WRITE_FILE => "write".to_string(),
            _ => "edit".to_string(),
        };
        match std::fs::metadata(primary) {
            Err(_) => {
                change.created = true;
            }
            Ok(info) => {
                if !info.is_dir() && info.len() <= MAX_UNDO_SNAPSHOT_BYTES {
                    if let Ok(data) = std::fs::read(primary) {
                        // Sin carpeta de snapshots el undo quedaría cojo: se
                        // recrea (puede desaparecer con una limpieza de disco).
                        let _ = std::fs::create_dir_all(&self.dir);
                        if std::fs::write(self.snapshot_path(&change.id), &data).is_err() {
                            // Sin copia previa fiable no se registra: un undo
                            // que no puede restaurar es peor que no ofrecerlo.
                            return;
                        }
                        if change.kind == "write" || change.kind == "edit" {
                            change.diff = crate::agent::native_tools::unified_replace_diff(
                                &base_name(primary),
                                &clip_diff(&String::from_utf8_lossy(&data)),
                                "",
                            );
                        }
                    }
                } else if info.is_dir() && name == NATIVE_TOOL_DELETE_PATH {
                    change.kind = "delete".to_string();
                }
            }
        }
        inner.changes.push(change);
        Self::touch_session(&mut inner, session_key, now_epoch_secs());
        if inner.changes.len() > UNDO_RING {
            // R23: las entradas expulsadas se llevan su copia .bak.
            let cut = inner.changes.len() - UNDO_RING;
            for ch in &inner.changes[..cut] {
                let _ = std::fs::remove_file(self.snapshot_path(&ch.id));
            }
            inner.changes.drain(..cut);
        }
    }

    /// `pathCreatedThisTurnCtx` (R39): el lote vivo de la sesión del ctx.
    pub fn path_created_this_turn(&self, session_key: &str, path: &str) -> bool {
        let want = clean_lower(path);
        if want.is_empty() || want == "." {
            return false;
        }
        let inner = self.lock();
        let turn_id = self.live_turn_for_locked(&inner, session_key);
        if turn_id.is_empty() {
            return false;
        }
        inner.changes.iter().any(|ch| {
            !ch.undone
                && ch.turn_id == turn_id
                && ch.session_id == session_key
                && ch.created
                && clean_lower(&ch.path) == want
        })
    }

    /// `refuseDeleteCreatedThisTurnCtx`.
    pub fn refuse_delete_created_this_turn(&self, session_key: &str, paths: &[&str]) -> String {
        for p in paths {
            if self.path_created_this_turn(session_key, p) {
                return "No envíes a la Papelera el archivo o carpeta que acabas de crear en este turno. El usuario no lo ha pedido.".to_string();
            }
        }
        String::new()
    }

    /// `attachChangeDiffCtx` (R39): solo el lote de la sesión dueña.
    pub fn attach_change_diff(&self, session_key: &str, name: &str, path: &str, diff: &str) {
        if diff.trim().is_empty() {
            return;
        }
        let mut inner = self.lock();
        for ch in inner.changes.iter_mut().rev() {
            if ch.path == path && ch.tool == name && !ch.undone && ch.session_id == session_key {
                ch.diff = diff.to_string();
                break;
            }
        }
    }

    /// `ListAgentChanges`.
    pub fn list_changes(&self) -> Vec<AgentChange> {
        self.lock().changes.clone()
    }

    /// `undoLastAgentTurnFor` (R39): deshace el lote de la sesión (o el que
    /// se resuelva del binding sin id).
    pub fn undo_last_agent_turn_for(
        &self,
        session_id: &str,
        global_session: &str,
        recycle_bin: RecycleBinFn<'_>,
    ) -> Result<Vec<AgentChange>, String> {
        let mut inner = self.lock();
        let session_id = if session_id.is_empty() {
            Self::pick_session_for_undo_locked(&inner, global_session)
        } else {
            session_id.to_string()
        };
        let mut turn_id = Self::live_turn_for_locked_inner(&inner, &session_id);
        if turn_id.is_empty() {
            for ch in inner.changes.iter().rev() {
                if !ch.undone && (session_id.is_empty() || ch.session_id == session_id) {
                    turn_id = ch.turn_id.clone();
                    break;
                }
            }
        }
        if turn_id.is_empty() {
            return Err("No hay un turno reciente para deshacer.".to_string());
        }
        let batch: Vec<usize> = inner
            .changes
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, ch)| {
                ch.turn_id == turn_id
                    && !ch.undone
                    && (session_id.is_empty() || ch.session_id == session_id)
            })
            .map(|(i, _)| i)
            .collect();
        let mut undone = Vec::new();
        let mut first_err: Option<String> = None;
        for i in batch {
            let ch = inner.changes[i].clone();
            if let Err(e) = restore_agent_change(&self.dir, &ch, recycle_bin) {
                if first_err.is_none() {
                    first_err = Some(e);
                }
                continue;
            }
            inner.changes[i].undone = true;
            undone.push(inner.changes[i].clone());
        }
        if undone.is_empty() {
            return Err(match first_err {
                Some(e) => format!("No se pudo deshacer: {e}"),
                None => "No hay un turno reciente para deshacer.".to_string(),
            });
        }
        Ok(undone)
    }

    /// `UndoAgentFileSession`: «deshaz esa ruta» — el lote dueño es el de la
    /// sesión dueña del cambio (R39).
    pub fn undo_agent_file_session(
        &self,
        path: &str,
        session_id: &str,
        recycle_bin: RecycleBinFn<'_>,
    ) -> Result<Vec<AgentChange>, String> {
        let path = expand_user_path(path.trim()).trim().to_string();
        if path.is_empty() {
            return Err("Falta la ruta.".to_string());
        }
        let mut inner = self.lock();
        let want = clean_lower(&path);
        let mut owner_session = String::new();
        for ch in inner.changes.iter().rev() {
            if ch.undone || (!session_id.is_empty() && ch.session_id != session_id) {
                continue;
            }
            if clean_lower(&ch.path) == want || clean_lower(&ch.new_path) == want {
                owner_session = ch.session_id.clone();
                break;
            }
        }
        if owner_session.is_empty() && !session_id.is_empty() {
            // El dueño puede ser una sesión sin id en el cambio ("" global).
            let any = inner.changes.iter().rev().any(|ch| {
                !ch.undone && (clean_lower(&ch.path) == want || clean_lower(&ch.new_path) == want)
            });
            if !any {
                return Err("No hay un cambio reciente de ese archivo.".to_string());
            }
        }
        let idxs: Vec<usize> = inner
            .changes
            .iter()
            .enumerate()
            .filter(|(_, ch)| {
                !ch.undone
                    && ch.session_id == owner_session
                    && (clean_lower(&ch.path) == want || clean_lower(&ch.new_path) == want)
            })
            .map(|(i, _)| i)
            .collect();
        if idxs.is_empty() {
            return Err("No hay un cambio reciente de ese archivo.".to_string());
        }
        let first = inner.changes[idxs[0]].clone();
        match restore_agent_change(&self.dir, &first, recycle_bin) {
            Err(e) => Err(format!("No se pudo deshacer: {e}")),
            Ok(()) => {
                let undone: Vec<AgentChange> = idxs
                    .iter()
                    .map(|&i| {
                        inner.changes[i].undone = true;
                        inner.changes[i].clone()
                    })
                    .collect();
                Ok(undone)
            }
        }
    }
}

impl Default for AgentUndoStore {
    fn default() -> Self {
        Self::new()
    }
}

/// `restoreAgentChange`.
pub fn restore_agent_change(
    dir: &Path,
    ch: &AgentChange,
    recycle_bin: RecycleBinFn<'_>,
) -> Result<(), String> {
    match ch.kind.as_str() {
        "mkdir" => recycle_bin(&ch.path),
        "rename" => {
            if ch.new_path.is_empty() {
                return Err("falta la ruta nueva".to_string());
            }
            std::fs::rename(&ch.new_path, &ch.path).map_err(|e| e.to_string())
        }
        "delete" => {
            let bak = dir.join(format!("{}.bak", ch.id));
            if std::fs::metadata(&bak).is_err() {
                return Err(format!(
                    "no hay copia previa de {} (está en la Papelera)",
                    ch.path
                ));
            }
            copy_file_contents(&bak, &ch.path)
        }
        _ => {
            let bak = dir.join(format!("{}.bak", ch.id));
            if ch.created {
                if std::fs::metadata(&ch.path).is_ok() {
                    return recycle_bin(&ch.path);
                }
                return Ok(());
            }
            if std::fs::metadata(&bak).is_err() {
                return Err(format!("no hay copia previa de {}", ch.path));
            }
            copy_file_contents(&bak, &ch.path)
        }
    }
}

/// `clipDiff`.
pub fn clip_diff(s: &str) -> String {
    let runes: Vec<char> = s.chars().collect();
    if runes.len() > 4000 {
        let cut: String = runes[..4000].iter().collect();
        return format!("{cut}\n\u{2026}");
    }
    s.to_string()
}

/// `pruneScratchFiles` (R23): los .bak huérfanos y .log viejos por antigüedad.
pub fn prune_scratch_files(dir: &Path, ext: &str, max_age_secs: i64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(ext) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if now - mtime >= max_age_secs {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `copyFileContents`.
pub fn copy_file_contents(src: &Path, dst: &str) -> Result<(), String> {
    let data = std::fs::read(src).map_err(|e| e.to_string())?;
    if let Some(parent) = Path::new(dst).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(dst, data).map_err(|e| e.to_string())
}

fn base_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|b| b.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn clean_lower(path: &str) -> String {
    estarus_rules::misc::clean_path(path).to_lowercase()
}

fn now_epoch_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn test_store(dir: &str) -> AgentUndoStore {
        let s = AgentUndoStore::with_dir(Path::new(dir).join("undo"));
        s.begin_turn();
        s
    }

    // Resiliencia 0.1.34: restaurar un archivo editado.
    #[test]
    fn test_undo_restaura_archivo_editado() {
        let dir = temp_dir("undo_edit");
        let s = test_store(&dir);
        let archivo = Path::new(&dir)
            .join("nota.md")
            .to_string_lossy()
            .to_string();
        std::fs::write(&archivo, "versión original").unwrap();
        s.snapshot_before_tool("", NATIVE_TOOL_EDIT_FILE, &[&archivo]);
        std::fs::write(&archivo, "versión machacada por el agente").unwrap();

        let bin = |_: &str| Err("sin papelera en tests".to_string());
        let undone = s.undo_agent_file_session(&archivo, "", &bin).unwrap();
        assert_eq!(undone.len(), 1);
        let data = std::fs::read_to_string(&archivo).unwrap();
        assert_eq!(data, "versión original", "el archivo volvió a su original");
    }

    #[test]
    fn test_undo_doble_rechaza_claro() {
        let dir = temp_dir("undo_doble");
        let s = test_store(&dir);
        let archivo = Path::new(&dir)
            .join("nota.md")
            .to_string_lossy()
            .to_string();
        std::fs::write(&archivo, "original").unwrap();
        s.snapshot_before_tool("", NATIVE_TOOL_WRITE_FILE, &[&archivo]);
        std::fs::write(&archivo, "editado").unwrap();
        let bin = |_: &str| Err("sin papelera".to_string());
        assert!(s.undo_agent_file_session(&archivo, "", &bin).is_ok());
        assert!(
            s.undo_agent_file_session(&archivo, "", &bin).is_err(),
            "el segundo undo del mismo archivo debe rechazarse con error claro"
        );
    }

    #[test]
    fn test_undo_last_turn_restaura_lote_completo() {
        let dir = temp_dir("undo_lote");
        let s = test_store(&dir);
        let a1 = Path::new(&dir).join("a.txt").to_string_lossy().to_string();
        let a2 = Path::new(&dir).join("b.txt").to_string_lossy().to_string();
        std::fs::write(&a1, "A original").unwrap();
        std::fs::write(&a2, "B original").unwrap();
        s.snapshot_before_tool("", NATIVE_TOOL_WRITE_FILE, &[&a1]);
        std::fs::write(&a1, "A nuevo").unwrap();
        s.snapshot_before_tool("", NATIVE_TOOL_WRITE_FILE, &[&a2]);
        std::fs::write(&a2, "B nuevo").unwrap();

        let bin = |_: &str| Err("sin papelera".to_string());
        let undone = s.undo_last_agent_turn_for("", "", &bin).unwrap();
        assert_eq!(undone.len(), 2);
        for (p, want) in [(&a1, "A original"), (&a2, "B original")] {
            let data = std::fs::read_to_string(p).unwrap();
            assert_eq!(data, want, "{p} no se restauró");
        }
    }

    #[test]
    fn test_undo_archivo_borrado_se_recupera() {
        let dir = temp_dir("undo_del");
        let s = test_store(&dir);
        let archivo = Path::new(&dir)
            .join("importante.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&archivo, "contenido valioso").unwrap();
        s.snapshot_before_tool("", NATIVE_TOOL_DELETE_PATH, &[&archivo]);
        std::fs::remove_file(&archivo).unwrap();

        let bin = |_: &str| Err("sin papelera".to_string());
        s.undo_agent_file_session(&archivo, "", &bin).unwrap();
        let data = std::fs::read_to_string(&archivo).unwrap();
        assert!(
            data.contains("valioso"),
            "el archivo borrado no se recuperó"
        );
    }

    #[test]
    fn test_undo_sin_cambios_rechaza_claro() {
        let dir = temp_dir("undo_vacio");
        let s = test_store(&dir);
        let bin = |_: &str| Err("sin papelera".to_string());
        assert!(s.undo_last_agent_turn_for("", "", &bin).is_err());
        assert!(s
            .undo_agent_file_session("no-existe.txt", "", &bin)
            .is_err());
    }

    // R23: la purga de arranque borra .bak huérfanos viejos sin pisar los
    // recientes de esta sesión.
    #[test]
    fn test_r23_pruja_borrabasura_por_antiguedad() {
        let dir = temp_dir("undo_pruja");
        let undo_dir = Path::new(&dir).join("undo");
        std::fs::create_dir_all(&undo_dir).unwrap();
        let bak_viejo = undo_dir.join("chg-viejo.bak");
        let bak_vivo = undo_dir.join("chg-vivo.bak");
        std::fs::write(&bak_viejo, "x").unwrap();
        std::fs::write(&bak_vivo, "x").unwrap();
        // El viejo queda con fecha de hace 48 h.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        // set_modified exige permiso de escritura en Windows.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&bak_viejo)
            .unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        prune_scratch_files(&undo_dir, ".bak", 24 * 3600);
        assert!(
            !bak_viejo.exists(),
            "el .bak huérfano viejo no se podó (R23 presente)"
        );
        assert!(bak_vivo.exists(), "el .bak reciente no debe borrarse");
    }

    // R23: al llenar el anillo, las expulsadas se llevan su copia.
    #[test]
    fn test_r23_expulsion_del_ring_borra_su_snapshot() {
        let dir = temp_dir("undo_ring");
        let s = test_store(&dir);
        for i in 0..205 {
            let name = Path::new(&dir)
                .join(format!("f{i:03}.txt"))
                .to_string_lossy()
                .to_string();
            std::fs::write(&name, format!("v{i}")).unwrap();
            s.snapshot_before_tool("", NATIVE_TOOL_EDIT_FILE, &[&name]);
        }
        let ids: std::collections::HashSet<String> =
            s.list_changes().iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids.len(), 200, "el anillo no recortó a 200");
        for entry in std::fs::read_dir(&s.dir).unwrap().flatten() {
            let id = entry
                .file_name()
                .to_string_lossy()
                .trim_end_matches(".bak")
                .to_string();
            assert!(
                ids.contains(&id),
                "snapshot expulsado {id:?} sigue en disco"
            );
        }
    }
}
