//! Turn journal — crash latch del turno, port de `agent_turn_journal.go`.
//! Escrito al abrir el turno y cerrado a la salida limpia: si Estarus muere a
//! medias, el siguiente arranque ve `in_progress` y lo marca. R40: el journal
//! vive por sesión (map `turn_journals.json`), con espejo legacy
//! `turn_journal.json` para las sesiones sin id.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use estarus_rules::types::{TaskKind, TaskSpec};

pub const TURN_JOURNAL_OPEN: &str = "in_progress";
pub const TURN_JOURNAL_CLOSED: &str = "closed";
pub const TURN_JOURNAL_INTERRUPTED: &str = "interrupted";
pub const TURN_JOURNAL_CANCELED: &str = "canceled";
pub const TURN_JOURNAL_DISMISSED: &str = "dismissed";

/// Las sesiones sin id (rutas antiguas, pruebas) viven en la llave "".
pub const LEGACY_JOURNAL_KEY: &str = "";

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TurnJournal {
    pub status: String,
    pub pid: i64,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub turn_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task_kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stop_reason: String,
    pub prompt: String,
    pub workspace: String,
    pub target_file: String,
    pub started_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct JournalStoreMap {
    pub journals: HashMap<String, TurnJournal>,
}

static TURN_JOURNAL_PATH_TEST: Mutex<Option<String>> = Mutex::new(None);

/// Fija la ruta del journal para los tests (paridá de `turnJournalPathTest`).
pub fn set_turn_journal_path_test(path: &str) {
    *TURN_JOURNAL_PATH_TEST.lock().unwrap() = Some(path.to_string());
}

fn turn_journal_path_test() -> Option<String> {
    TURN_JOURNAL_PATH_TEST
        .lock()
        .unwrap()
        .clone()
        .filter(|p| !p.trim().is_empty())
}

/// Paridá de `turnJournalMapPath`.
pub fn turn_journal_map_path() -> PathBuf {
    if let Some(p) = turn_journal_path_test() {
        return PathBuf::from(&p)
            .parent()
            .map(|d| d.join("turn_journals.json"))
            .unwrap_or_else(|| PathBuf::from("turn_journals.json"));
    }
    crate::stores::data_dir().join("turn_journals.json")
}

/// Paridá de `sanitizeJournalKey`.
pub fn sanitize_journal_key(s: &str) -> String {
    s.chars()
        .map(|r| match r {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '.' => '_',
            _ => r,
        })
        .collect()
}

fn base_dir_for(name: &str) -> PathBuf {
    if let Some(p) = turn_journal_path_test() {
        return PathBuf::from(&p)
            .parent()
            .map(|d| d.join(name))
            .unwrap_or_else(|| PathBuf::from(name));
    }
    crate::stores::data_dir().join(name)
}

/// Paridá de `turnJournalFilePathFor`.
pub fn turn_journal_file_path_for(session_id: &str) -> PathBuf {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        if let Some(p) = turn_journal_path_test() {
            return PathBuf::from(p);
        }
        return base_dir_for("turn_journal.json");
    }
    base_dir_for(&format!(
        "turn_journal-{}.json",
        sanitize_journal_key(session_id)
    ))
}

/// Paridá de `readTurnJournalStore`: todos los journals (map por sesión más
/// los ficheros legacy sin migrar).
pub fn read_turn_journal_store() -> HashMap<String, TurnJournal> {
    let mut out: HashMap<String, TurnJournal> = HashMap::new();
    if let Ok(raw) = std::fs::read(turn_journal_map_path()) {
        if let Ok(s) = serde_json::from_slice::<JournalStoreMap>(&raw) {
            for (k, mut j) in s.journals {
                if j.session_id.trim().is_empty() {
                    j.session_id = k.clone();
                }
                out.insert(k, j);
            }
        }
    }
    let base_dir = turn_journal_map_path()
        .parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_default();
    let mut names = vec![turn_journal_file_path_for("")
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()];
    if let Ok(entries) = std::fs::read_dir(&base_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("turn_journal-") && name.ends_with(".json") {
                names.push(name);
            }
        }
    }
    for name in names {
        let key = if name == "turn_journal.json" {
            LEGACY_JOURNAL_KEY.to_string()
        } else {
            let key = name
                .trim_start_matches("turn_journal-")
                .trim_end_matches(".json")
                .to_string();
            if out.contains_key(&key) {
                continue;
            }
            key
        };
        let raw = match std::fs::read(base_dir.join(&name)) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let j: TurnJournal = match serde_json::from_slice(&raw) {
            Ok(j) => j,
            Err(_) => continue,
        };
        if out.contains_key(&key) {
            continue;
        }
        out.insert(key, j);
    }
    out
}

/// Paridá de `writeTurnJournalMapKey`: persiste un journal bajo una llave
/// exacta; para las sin id mantiene además el espejo legacy.
pub fn write_turn_journal_map_key(key: &str, mut j: TurnJournal) {
    j.updated_at = crate::stores::now_rfc3339();
    if key == LEGACY_JOURNAL_KEY {
        j.session_id = String::new();
    } else {
        j.session_id = key.to_string();
    }
    let path = turn_journal_map_path();
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let mut store = read_turn_journal_store_locked();
    store.insert(key.to_string(), j.clone());
    if let Ok(raw) = serde_json::to_vec(&JournalStoreMap { journals: store }) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &raw).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    if key == LEGACY_JOURNAL_KEY {
        write_turn_journal_file(&turn_journal_file_path_for(""), j);
    }
}

fn write_turn_journal_file(path: &Path, j: TurnJournal) {
    let raw = match serde_json::to_vec(&j) {
        Ok(r) => r,
        Err(_) => return,
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &raw).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Paridá de `writeTurnJournal`: se encamina a su llave de sesión.
pub fn write_turn_journal(j: TurnJournal) {
    let key = if j.session_id.is_empty() {
        LEGACY_JOURNAL_KEY.to_string()
    } else {
        j.session_id.clone()
    };
    write_turn_journal_map_key(&key, j);
}

/// Paridá de `readTurnJournalFor`.
pub fn read_turn_journal_for(session_id: &str) -> TurnJournal {
    read_turn_journal_store()
        .get(session_id)
        .cloned()
        .unwrap_or_default()
}

/// Paridá de `readTurnJournal`: el journal vivo más reciente (o el último
/// actualizado si ninguno está vivo).
pub fn read_turn_journal() -> TurnJournal {
    let store = read_turn_journal_store();
    let mut best: Option<TurnJournal> = None;
    let mut best_live: Option<TurnJournal> = None;
    for j in store.into_values() {
        if best
            .as_ref()
            .map(|b| j.updated_at > b.updated_at)
            .unwrap_or(true)
        {
            best = Some(j.clone());
        }
        let live = j.status == TURN_JOURNAL_OPEN
            || j.status == TURN_JOURNAL_INTERRUPTED
            || j.status == TURN_JOURNAL_CANCELED;
        if live
            && best_live
                .as_ref()
                .map(|b| j.updated_at > b.updated_at)
                .unwrap_or(true)
        {
            best_live = Some(j)
        }
    }
    best_live.or(best).unwrap_or_default()
}

/// Paridá de `migrateTurnJournalsIfNeeded`: si solo existe el journal único
/// antiguo, lo vuelca al map por sesión. Idempotente.
pub fn migrate_turn_journals_if_needed() {
    if turn_journal_map_path().exists() {
        return;
    }
    let mut found = false;
    let mut store: HashMap<String, TurnJournal> = HashMap::new();
    if let Ok(raw) = std::fs::read(turn_journal_file_path_for("")) {
        if let Ok(j) = serde_json::from_slice::<TurnJournal>(&raw) {
            store.insert(LEGACY_JOURNAL_KEY.to_string(), j);
            found = true;
        }
    }
    let base_dir = turn_journal_map_path()
        .parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_default();
    if let Ok(entries) = std::fs::read_dir(&base_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("turn_journal-") || !name.ends_with(".json") {
                continue;
            }
            let key = name
                .trim_start_matches("turn_journal-")
                .trim_end_matches(".json")
                .to_string();
            if let Ok(raw) = std::fs::read(base_dir.join(&name)) {
                if let Ok(j) = serde_json::from_slice::<TurnJournal>(&raw) {
                    if let std::collections::hash_map::Entry::Vacant(e) = store.entry(key) {
                        e.insert(j);
                        found = true;
                    }
                }
            }
        }
    }
    if found {
        if let Ok(raw) = serde_json::to_vec(&JournalStoreMap { journals: store }) {
            let _ = std::fs::write(turn_journal_map_path(), raw);
        }
    }
}

fn read_turn_journal_store_locked() -> HashMap<String, TurnJournal> {
    migrate_turn_journals_if_needed();
    read_turn_journal_store()
}

static JOURNAL_MO: Mutex<()> = Mutex::new(());

/// Paridá de `recoverCrashedTurnJournal`: los journals `in_progress` de este
/// mismo proceso se marcan `interrupted` (proceso previo muerto). Los de otro
/// PID vivo se dejan.
pub fn recover_crashed_turn_journal() {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let mut store = read_turn_journal_store();
    let mut changed = false;
    for j in store.values_mut() {
        if j.status != TURN_JOURNAL_OPEN {
            continue;
        }
        if j.pid == std::process::id() as i64 {
            continue;
        }
        j.status = TURN_JOURNAL_INTERRUPTED.to_string();
        j.pid = 0;
        changed = true;
    }
    if changed {
        if let Ok(raw) = serde_json::to_vec(&JournalStoreMap { journals: store }) {
            let path = turn_journal_map_path();
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &raw).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
}

/// Paridá de `openTurnJournalFor`: abre el journal del turno de SU sesión y
/// no pisa el de las demás; sin id vive en la llave "".
pub fn open_turn_journal_for(session_id: &str, turn_id: &str, prompt: &str, workspace: &str) {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    write_turn_journal_map_key(
        &if session_id.trim().is_empty() {
            LEGACY_JOURNAL_KEY.to_string()
        } else {
            session_id.trim().to_string()
        },
        TurnJournal {
            status: TURN_JOURNAL_OPEN.to_string(),
            pid: std::process::id() as i64,
            session_id: session_id.trim().to_string(),
            turn_id: turn_id.trim().to_string(),
            prompt: estarus_rules::runtime_helpers::clip_err(prompt.trim(), 400),
            workspace: workspace.trim().to_string(),
            started_at: crate::stores::now_rfc3339(),
            ..Default::default()
        },
    );
}

/// Paridá de `openTurnJournal`.
pub fn open_turn_journal(session_id: &str, prompt: &str, workspace: &str) {
    open_turn_journal_for(session_id, "", prompt, workspace);
}

/// Paridá de `cleanTurnJournalTarget` (misc.go doble en turn journal): quita
/// comillas, prefijos de volcado, metadatos «(N caracteres)» y punto final.
pub fn clean_turn_journal_target(path: &str) -> String {
    let mut path = path
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string();
    for pref in ["Contenido completo de ", "Contenido de "] {
        if let Some(rest) = path.strip_prefix(pref) {
            path = rest.to_string();
        }
    }
    if let Some(idx) = path.find('\n') {
        path = path[..idx].trim().to_string();
    }
    if let Some(idx) = path.rfind(" (") {
        if idx > 0 {
            let meta = path[idx + 2..].to_lowercase();
            if meta.contains("caracter") || meta.contains("línea") || meta.contains("linea") {
                path = path[..idx].trim().to_string();
            }
        }
    }
    if path.ends_with('.') {
        path = path[..path.len() - 1].to_string();
    }
    if path.is_empty() {
        return String::new();
    }
    estarus_rules::misc::clean_path(&path)
}

/// Paridá de `touchTurnJournalFileFor`: solo toca el journal de la sesión
/// dueña y, con turnID, el del dueño del turnID.
pub fn touch_turn_journal_file_for(session_id: &str, turn_id: &str, path: &str) {
    let path = clean_turn_journal_target(path);
    if path.is_empty() {
        return;
    }
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    for (key, mut j) in read_turn_journal_store() {
        if !session_id.is_empty() && key != session_id && j.session_id != session_id {
            continue;
        }
        if j.status != TURN_JOURNAL_OPEN || j.pid != std::process::id() as i64 {
            continue;
        }
        let turn_id = turn_id.trim();
        if !turn_id.is_empty() && !j.turn_id.is_empty() && j.turn_id != turn_id {
            continue;
        }
        if j.target_file.eq_ignore_ascii_case(&path) {
            continue;
        }
        j.target_file = path.clone();
        write_turn_journal_map_key(&key, j);
    }
}

/// Paridá de `touchTurnJournalFile`.
pub fn touch_turn_journal_file(path: &str) {
    touch_turn_journal_file_for("", "", path);
}

/// Paridá de `updateTurnJournalSpecSession`.
pub fn update_turn_journal_spec_session(session_id: &str, turn_id: &str, spec: &TaskSpec) {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    for (key, mut j) in read_turn_journal_store() {
        if !session_id.is_empty() && key != session_id && j.session_id != session_id {
            continue;
        }
        if j.status != TURN_JOURNAL_OPEN || j.pid != std::process::id() as i64 {
            continue;
        }
        let turn_id = turn_id.trim();
        if !turn_id.is_empty() && !j.turn_id.is_empty() && j.turn_id != turn_id {
            continue;
        }
        j.task_kind = match spec.kind {
            TaskKind::None => "none",
            TaskKind::Clarify => "clarify",
            TaskKind::Inspect => "inspect",
            TaskKind::FileCreate => "file_create",
            TaskKind::FileFix => "file_fix",
            TaskKind::General => "general",
        }
        .to_string();
        let target = clean_turn_journal_target(&spec.target_file);
        if !target.is_empty() {
            j.target_file = target;
        }
        write_turn_journal_map_key(&key, j);
    }
}

/// Paridá de `updateTurnJournalSpec`.
pub fn update_turn_journal_spec(turn_id: &str, spec: &TaskSpec) {
    update_turn_journal_spec_session("", turn_id, spec);
}

/// Paridá de `journalTurnDiskRemainsOpen`: el turno deja el disco «abierto»
/// si era tarea de ficheros y el objetivo sigue sin cerrar. La verdad es el
/// disco, no el veredicto del modelo.
pub fn journal_turn_disk_remains_open(session_id: &str, turn_id: &str) -> bool {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let session_id = session_id.trim();
    let turn_id = turn_id.trim();
    for (key, j) in read_turn_journal_store() {
        if !session_id.is_empty() {
            if key != session_id && j.session_id != session_id {
                continue;
            }
        } else if turn_id.is_empty() {
            if key != LEGACY_JOURNAL_KEY {
                continue;
            }
        } else if j.turn_id != turn_id {
            continue;
        }
        if !j.session_id.is_empty() && !session_id.is_empty() && j.session_id != session_id {
            continue;
        }
        if !turn_id.is_empty() && !j.turn_id.is_empty() && j.turn_id != turn_id {
            continue;
        }
        match task_kind_from_wire(j.task_kind.trim()) {
            TaskKind::Clarify | TaskKind::Inspect | TaskKind::None => return false,
            _ => {}
        }
        let target = j.target_file.trim();
        if target.is_empty() {
            return false;
        }
        return !estarus_rules::done::file_looks_complete(target);
    }
    false
}

/// Paridá de `closeTurnJournalSession`: cierra SOLO el journal del turno
/// dueño. Con journal ya cancelado, el stop manda y devuelve true sin pisar.
pub fn close_turn_journal_session(session_id: &str, turn_id: &str) -> bool {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let session_id = session_id.trim();
    let turn_id = turn_id.trim();
    let store = read_turn_journal_store();
    for (key, mut j) in store {
        if !session_id.is_empty() {
            if key != session_id && j.session_id != session_id {
                continue;
            }
        } else if turn_id.is_empty() {
            if key != LEGACY_JOURNAL_KEY {
                continue;
            }
        } else if j.turn_id != turn_id {
            continue;
        }
        if j.status == TURN_JOURNAL_CANCELED {
            return true;
        }
        if j.status != TURN_JOURNAL_OPEN || (j.pid != 0 && j.pid != std::process::id() as i64) {
            return false;
        }
        j.status = TURN_JOURNAL_CLOSED.to_string();
        j.stop_reason = "done".to_string();
        j.pid = 0;
        write_turn_journal_map_key(&key, j);
        return true;
    }
    false
}

/// Paridá de `closeTurnJournalFor`.
pub fn close_turn_journal_for(turn_id: &str) -> bool {
    close_turn_journal_session("", turn_id)
}

/// Paridá de `closeTurnJournal`.
pub fn close_turn_journal() -> bool {
    close_turn_journal_session("", "")
}

/// Paridá de `cancelTurnJournalSession`.
pub fn cancel_turn_journal_session(session_id: &str, turn_id: &str) {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let session_id = session_id.trim();
    let turn_id = turn_id.trim();
    for (key, mut j) in read_turn_journal_store() {
        if !session_id.is_empty() && key != session_id && j.session_id != session_id {
            continue;
        }
        if j.status != TURN_JOURNAL_OPEN && j.status != TURN_JOURNAL_CANCELED {
            continue;
        }
        if j.status == TURN_JOURNAL_OPEN && j.pid != 0 && j.pid != std::process::id() as i64 {
            continue;
        }
        if !turn_id.is_empty() && !j.turn_id.is_empty() && j.turn_id != turn_id {
            continue;
        }
        j.status = TURN_JOURNAL_CANCELED.to_string();
        j.stop_reason = "cancel".to_string();
        j.pid = 0;
        write_turn_journal_map_key(&key, j);
    }
}

/// Paridá de `cancelTurnJournalFor`.
pub fn cancel_turn_journal_for(turn_id: &str) {
    cancel_turn_journal_session("", turn_id);
}

/// Paridá de `cancelTurnJournal`.
pub fn cancel_turn_journal() {
    cancel_turn_journal_session("", "");
}

/// Paridá de `latchTurnJournalOnQuit`: tras el apagón quedan marcados TODOS
/// los turnos abiertos, con su sesión.
pub fn latch_turn_journal_on_quit() {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let mut store = read_turn_journal_store();
    let mut changed = false;
    for j in store.values_mut() {
        if j.status != TURN_JOURNAL_OPEN {
            continue;
        }
        j.status = TURN_JOURNAL_INTERRUPTED.to_string();
        j.pid = 0;
        changed = true;
    }
    if !changed {
        return;
    }
    if let Ok(raw) = serde_json::to_vec(&JournalStoreMap { journals: store }) {
        let path = turn_journal_map_path();
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
        let tmp = path.with_extension("json.tmp");

        if std::fs::write(&tmp, &raw).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Paridá de `dismissTurnJournalSession`.
pub fn dismiss_turn_journal_session(session_id: &str) {
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let session_id = session_id.trim();
    for (key, mut j) in read_turn_journal_store() {
        if !session_id.is_empty() && key != session_id && j.session_id != session_id {
            continue;
        }
        if j.status != TURN_JOURNAL_INTERRUPTED && j.status != TURN_JOURNAL_CANCELED {
            continue;
        }
        j.status = TURN_JOURNAL_DISMISSED.to_string();
        write_turn_journal_map_key(&key, j);
    }
}

/// Paridá de `dismissTurnJournal`.
pub fn dismiss_turn_journal() {
    dismiss_turn_journal_session("");
}

/// Paridá de `incompleteTurnJournals`: los journals pendientes ordenados por
/// fecha (el más reciente al final).
pub fn incomplete_turn_journals() -> Vec<TurnJournal> {
    recover_crashed_turn_journal();
    let _g = JOURNAL_MO.lock().unwrap_or_else(|e| e.into_inner());
    migrate_turn_journals_if_needed();
    let mut out: Vec<TurnJournal> = read_turn_journal_store()
        .into_values()
        .filter(|j| j.status == TURN_JOURNAL_INTERRUPTED || j.status == TURN_JOURNAL_CANCELED)
        .collect();
    out.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
    out
}

/// Paridá de `incompleteTurnJournal`.
pub fn incomplete_turn_journal() -> TurnJournal {
    let list = incomplete_turn_journals();
    list.last().cloned().unwrap_or_default()
}

/// Paridá de `interruptedTurnSnapshot`: instantánea de los turnos
/// interrumpidos (la principal + el superset `turns`).
pub fn interrupted_turn_snapshot() -> serde_json::Value {
    use serde_json::json;
    let list = incomplete_turn_journals();
    if list.is_empty() {
        return json!({"present": false});
    }
    let mut entries = Vec::new();
    for j in &list {
        let marker = if j.target_file.is_empty() {
            false
        } else {
            estarus_rules::partial::file_has_continue_marker(&j.target_file)
        };
        entries.push(json!({
            "reason": j.status,
            "session_id": j.session_id,
            "turn_id": j.turn_id,
            "task_kind": j.task_kind,
            "prompt": j.prompt,
            "workspace": j.workspace,
            "target_file": j.target_file,
            "continue_marker": marker,
            "started_at": j.started_at,
        }));
    }
    let mut main = entries
        .last()
        .cloned()
        .unwrap_or_else(|| json!({}))
        .as_object()
        .cloned()
        .unwrap_or_default();
    main.insert("present".to_string(), json!(true));
    main.insert("turns".to_string(), json!(entries));
    serde_json::Value::Object(main)
}

/// Paridá de `rules.TaskKind(...)`: desde el wire string al enum.
/// (Función libre: `TaskKind` vive en `estarus_rules` y no se puede
/// impl-dentro de este crate.)
pub fn task_kind_from_wire(value: &str) -> TaskKind {
    match value.trim() {
        "clarify" => TaskKind::Clarify,
        "inspect" => TaskKind::Inspect,
        "file_create" => TaskKind::FileCreate,
        "file_fix" => TaskKind::FileFix,
        "general" => TaskKind::General,
        _ => TaskKind::None,
    }
}
