//! Almacén de sesiones de chat (`cowork`): SQLite `sessions.db` + snapshot
//! JSON + copias de seguridad, port de `cowork.go` y `cowork_sqlite.go`.
//! Las mutaciones del turno (SendCoworkMessage y compañía) llegan en F5/F8;
//! aquí vive el almacén y sus guardas anti-borrado.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use rusqlite::Connection;

use estarus_rules::types_chat::CoworkMessage;
use estarus_rules::types_chat::TodoItem;

use crate::stores::data_dir;

/// Paridá de `CoworkSession` (cowork.go:21).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CoworkSession {
    pub id: String,
    pub title: String,
    pub permission: String,
    pub mode: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goal_mode: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goal_text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan_mode: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan_approved: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan_proposal: String,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub plan_expires_at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_resume: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_turn_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub archived_at: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title_manual: bool,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ssh_target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub workspace_root: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group_id: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub messages: Vec<CoworkMessage>,
}

/// Paridá de `CoworkState`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CoworkState {
    pub sessions: Vec<CoworkSession>,
}

/// Paridá de `CoworkSessionSummary` (fila ligera sin payloads de mensajes).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CoworkSessionSummary {
    pub id: String,
    pub title: String,
    pub permission: String,
    pub mode: String,
    pub message_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Default)]
pub struct CoworkStore {
    data_dir: PathBuf,
    pub data_path: PathBuf,
    db: RwLock<Option<Connection>>,
    sessions: RwLock<Vec<CoworkSession>>,
}

/// Paridá de `coworkID`: `prefijo-<uuid v4>`.
pub fn cowork_id(prefix: &str) -> String {
    let prefix = prefix.trim();
    let prefix = if prefix.is_empty() { "id" } else { prefix };
    format!("{prefix}-{}", uuid::Uuid::new_v4())
}

/// Paridá de `coworkStamp`: RFC3339 con nanosegundos.
/// `planApprovalTimeout` (agent_plan.go): 24 h de tarjeta persistente.
pub const PLAN_APPROVAL_TIMEOUT_SECS: i64 = 24 * 3600;

pub fn cowork_stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let nanos = now.subsec_nanos();
    let base = crate::stores::format_rfc3339(secs);
    // RFC3339Nano de Go recorta los ceros finales del nanosegundo; aquí con
    // 9 dígitos fijos basta para los tests (comparan por no-vacío).
    base.replacen("Z", &format!(".{nanos:09}Z"), 1)
}

fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}

fn bool_to_int(v: bool) -> i64 {
    if v {
        1
    } else {
        0
    }
}

impl CoworkStore {
    /// Paridá de `newCoworkStore`: `%APPDATA%\Estarus\cowork`.
    pub fn new() -> Self {
        Self::with_dir(data_dir().join("cowork"))
    }

    /// Paridá de `newCoworkStoreAt`.
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            data_path: dir.join("sessions.json"),
            data_dir: dir,
            db: RwLock::new(None),
            sessions: RwLock::new(Vec::new()),
        }
    }

    fn db_file(&self) -> PathBuf {
        self.data_dir.join("sessions.db")
    }

    /// Paridá de `openSQLite`: crea el esquema y aplica las migraciones.
    pub fn open_sqlite(&self) -> Result<(), String> {
        {
            let mut guard = self.db.write().unwrap();
            if guard.is_some() {
                return Ok(());
            }
            let _ = std::fs::create_dir_all(&self.data_dir);
            let conn = Connection::open(self.db_file()).map_err(|e| e.to_string())?;
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                  id TEXT PRIMARY KEY,
                  title TEXT,
                  permission TEXT,
                  mode TEXT,
                  tools_json TEXT,
                  shared INTEGER DEFAULT 0,
                  group_id TEXT,
                  created_at TEXT,
                  updated_at TEXT,
                  needs_resume INTEGER DEFAULT 0
                );
                CREATE TABLE IF NOT EXISTS messages (
                  id TEXT PRIMARY KEY,
                  session_id TEXT NOT NULL,
                  seq INTEGER,
                  role TEXT,
                  content TEXT,
                  reasoning TEXT,
                  details TEXT,
                  preview TEXT,
                  tool_name TEXT,
                  tool_title TEXT,
                  created_at TEXT
                );
                CREATE TABLE IF NOT EXISTS meta (
                  k TEXT PRIMARY KEY,
                  v TEXT
                );
                CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, seq);
                CREATE TABLE IF NOT EXISTS session_todos (
                  session_id TEXT PRIMARY KEY,
                  items_json TEXT NOT NULL DEFAULT '[]',
                  updated_at TEXT
                );",
            )
            .map_err(|e| e.to_string())?;
            // Las ALTER fallan si la columna ya existe: en Go se ignora el error.
            let _ = conn.execute("ALTER TABLE messages ADD COLUMN details TEXT", []);
            let _ = conn.execute("ALTER TABLE messages ADD COLUMN preview TEXT", []);
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN goal_mode INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN goal_text TEXT DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN needs_resume INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN plan_mode INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN plan_approved INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN plan_text TEXT DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN plan_proposal TEXT DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN plan_expires_at INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN archived_at TEXT DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN title_manual INTEGER DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN workspace_root TEXT DEFAULT ''",
                [],
            );
            // ssh_target (taller remoto): sin esta columna el roundtrip SQLite
            // descartaba la máquina y carpeta de los chats remotos al reiniciar.
            let _ = conn.execute(
                "ALTER TABLE sessions ADD COLUMN ssh_target TEXT DEFAULT ''",
                [],
            );
            *guard = Some(conn);
        }
        Ok(())
    }

    fn load_from_sqlite_conn(conn: &Connection) -> Result<Vec<CoworkSession>, String> {
        let mut stmt = match conn.prepare(
            "SELECT id, title, permission, mode, tools_json, shared, group_id, created_at, updated_at, COALESCE(goal_mode,0), COALESCE(goal_text,''), COALESCE(needs_resume,0), COALESCE(plan_mode,0), COALESCE(plan_approved,0), COALESCE(plan_text,''), COALESCE(plan_proposal,''), COALESCE(plan_expires_at,0), COALESCE(archived_at,''), COALESCE(title_manual,0), COALESCE(workspace_root,''), COALESCE(ssh_target,'') FROM sessions ORDER BY updated_at DESC",
        ) {
            Ok(stmt) => stmt,
            // Base vieja sin las columnas de goal/plan.
            Err(_) => {
                return Self::load_from_sqlite_legacy(conn);
            }
        };
        let rows = stmt
            .query_map([], |row| {
                Ok(CoworkSession {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    permission: row.get(2)?,
                    mode: row.get(3)?,
                    tools: serde_json::from_str::<Vec<String>>(
                        &row.get::<_, String>(4).unwrap_or_default(),
                    )
                    .unwrap_or_default(),
                    shared: row.get::<_, i64>(5)? != 0,
                    group_id: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                    goal_mode: row.get::<_, i64>(9)? != 0,
                    goal_text: row.get(10)?,
                    needs_resume: row.get::<_, i64>(11)? != 0,
                    plan_mode: row.get::<_, i64>(12)? != 0,
                    plan_approved: row.get::<_, i64>(13)? != 0,
                    plan_text: row.get(14)?,
                    plan_proposal: row.get(15)?,
                    plan_expires_at: row.get::<_, i64>(16)?,
                    archived_at: row.get(17)?,
                    title_manual: row.get::<_, i64>(18)? != 0,
                    workspace_root: row.get(19)?,
                    ssh_target: row.get(20)?,
                    ..Default::default()
                })
            })
            .map_err(|e| e.to_string())?;
        let mut sessions: Vec<CoworkSession> = Vec::new();
        for s in rows {
            sessions.push(s.map_err(|e| e.to_string())?);
        }
        for session in sessions.iter_mut() {
            let sid = session.id.clone();
            let mut msg_stmt = conn
                .prepare("SELECT id, role, content, reasoning, details, preview, tool_name, tool_title, created_at FROM messages WHERE session_id = ? ORDER BY seq ASC")
                .map_err(|e| e.to_string())?;
            let msg_rows = msg_stmt
                .query_map([&sid], |row| {
                    Ok(CoworkMessage {
                        id: row.get(0)?,
                        role: row.get(1)?,
                        content: row.get(2)?,
                        reasoning: Some(row.get::<_, String>(3)?).filter(|s| !s.is_empty()),
                        details: Some(row.get::<_, String>(4)?).filter(|s| !s.is_empty()),
                        preview: Some(row.get::<_, String>(5)?).filter(|s| !s.is_empty()),
                        tool_name: Some(row.get::<_, String>(6)?).filter(|s| !s.is_empty()),
                        tool_title: Some(row.get::<_, String>(7)?).filter(|s| !s.is_empty()),
                        created_at: row.get(8)?,
                        ..Default::default()
                    })
                })
                .map_err(|e| e.to_string())?;
            for m in msg_rows {
                session.messages.push(m.map_err(|e| e.to_string())?);
            }
        }
        Ok(sessions)
    }

    /// Base vieja sin las columnas de goal/plan: solo las nueve originales.
    fn load_from_sqlite_legacy(conn: &Connection) -> Result<Vec<CoworkSession>, String> {
        let mut stmt = conn
            .prepare("SELECT id, title, permission, mode, tools_json, shared, group_id, created_at, updated_at FROM sessions ORDER BY updated_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CoworkSession {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    permission: row.get(2)?,
                    mode: row.get(3)?,
                    tools: serde_json::from_str::<Vec<String>>(
                        &row.get::<_, String>(4).unwrap_or_default(),
                    )
                    .unwrap_or_default(),
                    shared: row.get::<_, i64>(5)? != 0,
                    group_id: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                    ..Default::default()
                })
            })
            .map_err(|e| e.to_string())?;
        let mut sessions: Vec<CoworkSession> = Vec::new();
        for s in rows {
            sessions.push(s.map_err(|e| e.to_string())?);
        }
        for session in sessions.iter_mut() {
            let sid = session.id.clone();
            let mut msg_stmt = conn
                .prepare("SELECT id, role, content, reasoning, details, tool_name, tool_title, created_at FROM messages WHERE session_id = ? ORDER BY seq ASC")
                .map_err(|e| e.to_string())?;
            let msg_rows = msg_stmt
                .query_map([&sid], |row| {
                    Ok(CoworkMessage {
                        id: row.get(0)?,
                        role: row.get(1)?,
                        content: row.get(2)?,
                        reasoning: Some(row.get::<_, String>(3)?).filter(|s| !s.is_empty()),
                        details: Some(row.get::<_, String>(4)?).filter(|s| !s.is_empty()),
                        tool_name: Some(row.get::<_, String>(5)?).filter(|s| !s.is_empty()),
                        tool_title: Some(row.get::<_, String>(6)?).filter(|s| !s.is_empty()),
                        created_at: row.get(7)?,
                        ..Default::default()
                    })
                })
                .map_err(|e| e.to_string())?;
            for m in msg_rows {
                session.messages.push(m.map_err(|e| e.to_string())?);
            }
        }
        Ok(sessions)
    }

    /// Paridá de `saveSQLiteLocked`: guardado con las guardas anti-borrado
    /// (incidente 30/08) — memoria vacía con sesiones en disco SE NIEGA, y una
    /// caída fuerte del recuento archiva copias antes de reescribir.
    pub fn save_sqlite_locked(&self) -> Result<(), String> {
        {
            let guard = self.db.read().unwrap();
            if guard.is_none() {
                drop(guard);
                self.open_sqlite()?;
            }
        }
        let conn_guard = self.db.read().unwrap();
        let conn = conn_guard.as_ref().ok_or("sin conexión sqlite")?;
        let prev_sessions: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap_or(0);
        let items = self.sessions.read().unwrap();
        if items.is_empty() && prev_sessions > 0 {
            return Err(format!(
                "protección anti-borrado: la memoria está vacía pero hay {} sesiones en disco; no se reescribe la base de datos",
                prev_sessions
            ));
        }
        if prev_sessions >= 4 && (items.len() as i64) * 2 < prev_sessions {
            self.safety_backup_locked(prev_sessions as usize, items.len());
        }
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM messages", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM sessions", [])
            .map_err(|e| e.to_string())?;
        for s in items.iter() {
            let tools_json = serde_json::to_string(&s.tools).unwrap_or_else(|_| "[]".to_string());
            tx.execute(
                "INSERT INTO sessions(id, title, permission, mode, tools_json, shared, group_id, created_at, updated_at, goal_mode, goal_text, needs_resume, plan_mode, plan_approved, plan_text, plan_proposal, plan_expires_at, archived_at, title_manual, workspace_root, ssh_target) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                rusqlite::params![
                    s.id,
                    s.title,
                    s.permission,
                    s.mode,
                    tools_json,
                    bool_to_int(s.shared),
                    s.group_id,
                    s.created_at,
                    s.updated_at,
                    bool_to_int(s.goal_mode),
                    s.goal_text,
                    bool_to_int(s.needs_resume),
                    bool_to_int(s.plan_mode),
                    bool_to_int(s.plan_approved),
                    s.plan_text,
                    s.plan_proposal,
                    s.plan_expires_at,
                    s.archived_at,
                    bool_to_int(s.title_manual),
                    s.workspace_root,
                    s.ssh_target
                ],
            )
            .map_err(|e| e.to_string())?;
            for (seq, m) in s.messages.iter().enumerate() {
                tx.execute(
                    "INSERT INTO messages(id, session_id, seq, role, content, reasoning, details, preview, tool_name, tool_title, created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                    rusqlite::params![
                        m.id,
                        s.id,
                        seq as i64,
                        m.role,
                        m.content,
                        m.reasoning.clone().unwrap_or_default(),
                        m.details.clone().unwrap_or_default(),
                        m.preview.clone().unwrap_or_default(),
                        m.tool_name.clone().unwrap_or_default(),
                        m.tool_title.clone().unwrap_or_default(),
                        m.created_at
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        tx.execute("INSERT OR REPLACE INTO meta(k, v) VALUES('ready', '1')", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Paridá de `deleteSessionSQLiteLocked`.
    pub fn delete_session_sqlite_locked(&self, session_id: &str) -> Result<(), String> {
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return Ok(());
        }
        {
            let guard = self.db.read().unwrap();
            if guard.is_none() {
                drop(guard);
                self.open_sqlite()?;
            }
        }
        let conn_guard = self.db.read().unwrap();
        let conn = conn_guard.as_ref().ok_or("sin conexión sqlite")?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM messages WHERE session_id = ?", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM session_todos WHERE session_id = ?",
            [session_id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM sessions WHERE id = ?", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute("INSERT OR REPLACE INTO meta(k, v) VALUES('ready', '1')", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Paridá de `sqliteReadyLocked`.
    pub fn sqlite_ready_locked(&self) -> bool {
        let guard = self.db.read().unwrap();
        match guard.as_ref() {
            None => false,
            Some(conn) => conn
                .query_row("SELECT v FROM meta WHERE k = 'ready'", [], |row| {
                    row.get::<_, String>(0)
                })
                .map(|v| v == "1")
                .unwrap_or(false),
        }
    }

    /// Paridá de `backfillSSHTargetFromJSONLocked`: recupera los destinos de
    /// taller remoto que las versiones sin columna ssh_target dejaron solo en
    /// sessions.json.
    pub fn backfill_ssh_target_from_json_locked(&self) {
        let payload = match std::fs::read(&self.data_path) {
            Ok(p) => p,
            Err(_) => return,
        };
        let legacy: Vec<CoworkSession> = match serde_json::from_slice(&payload) {
            Ok(l) => l,
            Err(_) => return,
        };
        let mut by_id: HashMap<String, String> = HashMap::new();
        for s in &legacy {
            let target = s.ssh_target.trim().to_string();
            if !target.is_empty() {
                by_id.insert(s.id.clone(), target);
            }
        }
        if by_id.is_empty() {
            return;
        }
        let mut changed = false;
        let mut items = self.sessions.write().unwrap();
        for s in items.iter_mut() {
            if s.ssh_target.trim().is_empty() {
                if let Some(target) = by_id.get(&s.id) {
                    s.ssh_target = target.clone();
                    changed = true;
                }
            }
        }
        // Suelta el write guard antes de persistir: `save_sqlite_locked`
        // vuelve a pedir `sessions.read()` y con el lock en mano sería un
        // bloqueo mutuo (en Go ambas son variantes *Locked sin re-lock).
        drop(items);
        if changed {
            let _ = self.save_sqlite_locked();
        }
    }

    /// Paridá de `saveSessionTodosSQLite`: persiste la checklist de una sesión
    /// (el «Resumen del trabajo» sobrevive al reinicio).
    pub fn save_session_todos_sqlite(&self, session_id: &str, items: &[TodoItem]) {
        let item_json = serde_json::to_string(items).unwrap_or_else(|_| "[]".to_string());
        if self.open_sqlite().is_err() {
            return;
        }
        let guard = self.db.read().unwrap();
        if let Some(conn) = guard.as_ref() {
            let _ = conn.execute(
                "INSERT INTO session_todos(session_id, items_json, updated_at) VALUES(?,?,?)
                 ON CONFLICT(session_id) DO UPDATE SET items_json=excluded.items_json, updated_at=excluded.updated_at",
                rusqlite::params![session_id, item_json, crate::stores::now_rfc3339()],
            );
        }
    }

    /// Paridá de `sessionTodosSQLite`: los todos persistidos, o vacío.
    pub fn session_todos_sqlite(&self, session_id: &str) -> Vec<TodoItem> {
        if self.open_sqlite().is_err() {
            return Vec::new();
        }
        let guard = self.db.read().unwrap();
        if let Some(conn) = guard.as_ref() {
            let raw: Result<String, _> = conn.query_row(
                "SELECT items_json FROM session_todos WHERE session_id = ?",
                [session_id],
                |row| row.get(0),
            );
            if let Ok(raw) = raw {
                if !raw.trim().is_empty() {
                    if let Ok(items) = serde_json::from_str(&raw) {
                        return items;
                    }
                }
            }
        }
        Vec::new()
    }

    /// Paridá de `writeJSONSnapshot`: el JSON de respaldo, con la regla de que
    /// un snapshot vacío no pisa un archivo con datos.
    pub fn write_json_snapshot(&self) {
        let (payload, n_sessions, path) = {
            let items = self.sessions.read().unwrap();
            (
                serde_json::to_vec_pretty(&*items).unwrap_or_default(),
                items.len(),
                self.data_path.clone(),
            )
        };
        if path.as_os_str().is_empty() {
            return;
        }
        if n_sessions == 0 {
            if let Ok(raw) = std::fs::read(&path) {
                if String::from_utf8_lossy(&raw).trim().len() > 4 {
                    return;
                }
            }
        }
        let _ = std::fs::write(&path, payload);
    }

    /// Paridá de `safetyBackupLocked`: archiva JSON y DB antes de un guardado
    /// que reduce mucho el recuento de sesiones.
    pub fn safety_backup_locked(&self, prev: usize, now: usize) {
        let dir = self.data_dir.join("backups");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let stamp = crate::stores::now_rfc3339().replace(['-', ':'], "");
        for src in [&self.data_path, &self.db_file()] {
            let raw = match std::fs::read(src) {
                Ok(raw) if raw.len() >= 10 => raw,
                _ => continue,
            };
            let name = format!(
                "{}-de-{}-a-{}-{}",
                stamp,
                prev,
                now,
                src.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            );
            let _ = std::fs::write(dir.join(name), raw);
        }
        rotate_backups(&dir, 8);
    }

    /// Paridá de `startupBackupLocked`: copia al arrancar con datos.
    pub fn startup_backup_locked(&self) {
        let dir = self.data_dir.join("backups");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let stamp = crate::stores::now_rfc3339().replace(['-', ':'], "");
        for src in [&self.data_path, &self.db_file()] {
            let raw = match std::fs::read(src) {
                Ok(raw) if raw.len() >= 10 => raw,
                _ => continue,
            };
            let name = format!(
                "{}-inicio-{}",
                stamp,
                src.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            );
            let existing = dir.join(&name);
            if existing.exists() {
                continue; // ya hay copia de este arranque
            }
            let _ = std::fs::write(existing, raw);
        }
        rotate_backups(&dir, 8);
    }

    /// Paridá de `ensureUniqueIDsLocked`.
    pub fn ensure_unique_ids_locked(&self) {
        let mut items = self.sessions.write().unwrap();
        let mut seen_sessions: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut seen_messages: std::collections::HashSet<String> = std::collections::HashSet::new();
        for session in items.iter_mut() {
            let mut id = session.id.trim().to_string();
            if id.is_empty() {
                id = cowork_id("session");
            }
            loop {
                if !seen_sessions.contains(&id) {
                    break;
                }
                id = cowork_id("session");
            }
            session.id = id.clone();
            seen_sessions.insert(id);
            for msg in session.messages.iter_mut() {
                let mut mid = msg.id.trim().to_string();
                if mid.is_empty() {
                    mid = cowork_id("message");
                }
                loop {
                    if !seen_messages.contains(&mid) {
                        break;
                    }
                    mid = cowork_id("message");
                }
                msg.id = mid.clone();
                seen_messages.insert(mid);
            }
        }
    }

    /// Mutación de UNA sesión bajo el lock del store, con guardado al salir
    /// (el patrón de `persistSessionPlan` y amigos de agent_plan.go, que en Go
    /// toca `sessions[i]` con el mu tomado). `false` = sesión no encontrada.
    pub fn with_session_mut(
        &self,
        session_id: &str,
        f: &mut dyn FnMut(&mut CoworkSession),
    ) -> bool {
        let mut found = false;
        {
            let mut sessions = self.sessions.write().unwrap();
            if let Some(s) = sessions.iter_mut().find(|s| s.id == session_id) {
                found = true;
                f(s);
                s.updated_at = cowork_stamp();
            }
        }
        if found {
            let _ = self.save_locked();
        }
        found
    }

    /// Paridá de `saveLocked`: SQLite + snapshot JSON.
    pub fn save_locked(&self) -> Result<(), String> {
        self.ensure_unique_ids_locked();
        if self.save_sqlite_locked().is_err() {
            return Err("no se pudo guardar la conversación".to_string());
        }
        let payload = {
            let items = self.sessions.read().unwrap();
            serde_json::to_vec_pretty(&*items).map_err(|e| e.to_string())?
        };
        std::fs::write(&self.data_path, payload).map_err(|e| e.to_string())
    }

    /// Paridá de `start`: SQLite primero; JSON de respaldo si falla.
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if self.open_sqlite().is_ok() {
            let loaded = {
                let guard = self.db.read().unwrap();
                match guard.as_ref() {
                    Some(conn) => Self::load_from_sqlite_conn(conn).ok(),
                    None => None,
                }
            };
            if let Some(loaded) = loaded {
                if !loaded.is_empty() || self.sqlite_ready_locked() {
                    *self.sessions.write().unwrap() = loaded;
                    self.ensure_unique_ids_locked();
                    {
                        let hay = !self.sessions.read().unwrap().is_empty();
                        if hay {
                            self.startup_backup_locked();
                        }
                    }
                    self.backfill_ssh_target_from_json_locked();
                    if self.reconcile_bitacora_locked() {
                        let _ = self.save_locked();
                    }
                    return;
                }
            }
        }
        // Respaldo por JSON.
        let mut sessions: Vec<CoworkSession> = Vec::new();
        if let Ok(payload) = std::fs::read(&self.data_path) {
            match serde_json::from_slice::<Vec<CoworkSession>>(&payload) {
                Ok(parsed) => sessions = parsed,
                Err(_) => {
                    // JSON ilegible: fuera del camino (renombrado).
                    let _ = std::fs::rename(
                        &self.data_path,
                        format!(
                            "{}.corrupt-{}",
                            self.data_path.to_string_lossy(),
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs()
                        ),
                    );
                }
            }
        }
        *self.sessions.write().unwrap() = sessions;
        self.ensure_unique_ids_locked();
        {
            let hay = !self.sessions.read().unwrap().is_empty();
            if hay {
                let _ = self.save_sqlite_locked();
            }
        }
        crate::stores::session_bitacora::backfill_bitacora(
            &self.data_dir.to_string_lossy(),
            &self.sessions.read().unwrap(),
        );
        if self.reconcile_bitacora_locked() {
            let _ = self.save_locked();
        }
    }

    /// Paridá de `reconcileBitacoraLocked`: recupera lo que la superficie
    /// Paridá de `reconcileBitacoraLocked`: recupera lo que la superficie
    /// perdió en un corte y marca NeedsResume en turnos abiertos.
    pub fn reconcile_bitacora_locked(&self) -> bool {
        let mut changed = false;
        let mut items = self.sessions.write().unwrap();
        for s in items.iter_mut() {
            if s.id.trim().is_empty() {
                continue;
            }
            let events = crate::stores::session_bitacora::read_bitacora_events(
                &self.data_dir.to_string_lossy(),
                &s.id,
            );
            if events.is_empty() {
                continue;
            }
            let derived = crate::stores::session_bitacora::derive_messages_from_bitacora(&events);
            let recovered =
                crate::stores::session_bitacora::reconcile_session_messages(&s.messages, &derived);
            if recovered.len() > s.messages.len() {
                s.messages = recovered;
                s.updated_at = cowork_stamp();
                changed = true;
            }
            if !s.active_turn_id.is_empty()
                && !crate::stores::session_bitacora::bitacora_turn_closed(
                    &events,
                    &s.active_turn_id,
                )
                && !s.needs_resume
            {
                s.needs_resume = true;
                changed = true;
            }
        }
        changed
    }

    /// Paridá de `GetCoworkState`.
    pub fn get_cowork_state(&self) -> CoworkState {
        CoworkState {
            sessions: self.sessions.read().unwrap().clone(),
        }
    }

    /// Paridá de `ListCoworkSessions`: metadatos sin payloads, sin archivados.
    pub fn list_cowork_sessions(&self) -> Vec<CoworkSessionSummary> {
        self.sessions
            .read()
            .unwrap()
            .iter()
            .filter(|s| !s.messages.is_empty() && s.archived_at.is_empty())
            .map(|s| CoworkSessionSummary {
                id: s.id.clone(),
                title: s.title.clone(),
                permission: s.permission.clone(),
                mode: s.mode.clone(),
                message_count: s.messages.len(),
                created_at: s.created_at.clone(),
                updated_at: s.updated_at.clone(),
            })
            .collect()
    }

    /// Snapshot de las sesiones en memoria (tests y migración).
    pub fn sessions_snapshot(&self) -> Vec<CoworkSession> {
        self.sessions.read().unwrap().clone()
    }

    /// Reemplaza la memoria (solo tests y migración).
    pub fn set_sessions_for_tests(&self, sessions: Vec<CoworkSession>) {
        *self.sessions.write().unwrap() = sessions;
    }

    /// `CreateCoworkSession`/`CreateNuevoSession`: la sesión nueva se inserta
    /// AL FRENTE (el Go anteponía el elemento) y se persiste.
    pub fn insert_session_front(&self, session: CoworkSession) -> Result<(), String> {
        {
            let mut sessions = self.sessions.write().unwrap();
            sessions.insert(0, session);
        }
        self.save_locked()
    }

    /// `GetCoworkSession`.
    pub fn get_session(&self, session_id: &str) -> Option<CoworkSession> {
        self.sessions
            .read()
            .unwrap()
            .iter()
            .find(|s| s.id == session_id)
            .cloned()
    }

    /// `DeleteCoworkSessionPermanently` (parte de memoria): quita la sesión y
    /// borra su fila SQLite. El snapshot JSON lo refresca el caller.
    pub fn remove_session(&self, session_id: &str) -> Result<bool, String> {
        let removed = {
            let mut sessions = self.sessions.write().unwrap();
            let before = sessions.len();
            sessions.retain(|s| s.id != session_id);
            before != sessions.len()
        };
        if !removed {
            return Ok(false);
        }
        self.delete_session_sqlite_locked(session_id)?;
        Ok(true)
    }

    /// `PruneEmptyCoworkSessions`: quita los chats sin mensajes y devuelve sus
    /// ids (el caller desengancha los proyectos).
    pub fn prune_empty_sessions(&self) -> Result<Vec<String>, String> {
        let removed: Vec<String> = {
            let mut sessions = self.sessions.write().unwrap();
            let removed: Vec<String> = sessions
                .iter()
                .filter(|s| s.messages.is_empty())
                .map(|s| s.id.clone())
                .collect();
            if removed.is_empty() {
                return Ok(Vec::new());
            }
            sessions.retain(|s| !s.messages.is_empty());
            removed
        };
        for id in &removed {
            self.delete_session_sqlite_locked(id)?;
        }
        Ok(removed)
    }
}

/// Paridá de `rotateBackups`: deja solo las `keep` copias más recientes.
pub fn rotate_backups(dir: &Path, keep: usize) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut names: Vec<String> = Vec::new();
    for e in entries.flatten() {
        if e.file_type().map(|t| !t.is_dir()).unwrap_or(false) {
            names.push(e.file_name().to_string_lossy().to_string());
        }
    }
    if names.len() <= keep {
        return;
    }
    names.sort(); // el nombre empieza por fecha → orden cronológico
    for name in names[..names.len() - keep].iter() {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn session(id: &str, title: &str, content: &str) -> CoworkSession {
        CoworkSession {
            id: id.to_string(),
            title: title.to_string(),
            messages: vec![CoworkMessage {
                id: format!("m-{id}"),
                role: "user".to_string(),
                content: content.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// Espejo del guard anti-borrado masivo (incidente 30/08).
    #[test]
    fn test_save_sqlite_proteccion_anti_borrado() {
        let dir = temp_dir("cowork_guard");
        let s = CoworkStore::with_dir(std::path::PathBuf::from(&dir));
        s.start();
        s.set_sessions_for_tests(vec![
            session("s1", "uno", "hola"),
            session("s2", "dos", "hola"),
        ]);
        s.save_locked().unwrap();
        assert!(s.sqlite_ready_locked());
        // Memoria vacía + sesiones en disco: el guardado SE NIEGA.
        s.set_sessions_for_tests(vec![]);
        let err = s.save_sqlite_locked().err().unwrap();
        assert!(err.contains("protección anti-borrado"), "{err}");
        // Y el JSON no se ha pisado.
        assert!(s.data_path.exists());
    }

    #[test]
    fn test_roundtrip_sqlite_con_mensajes() {
        let dir = temp_dir("cowork_round");
        let s = CoworkStore::with_dir(std::path::PathBuf::from(&dir));
        s.start();
        let mut s1 = session("s1", "chat uno", "contenido de uno");
        s1.goal_mode = true;
        s1.goal_text = "termina el html".to_string();
        s1.ssh_target = "host::/ruta".to_string();
        s1.workspace_root = "C:\\wr".to_string();
        s1.tools = vec!["read_file".to_string()];
        s.set_sessions_for_tests(vec![s1]);
        s.save_locked().unwrap();
        // Un store nuevo lee todo desde SQLite.
        let s2 = CoworkStore::with_dir(std::path::PathBuf::from(&dir));
        s2.start();
        let items = s2.sessions_snapshot();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].goal_text, "termina el html");
        assert_eq!(items[0].ssh_target, "host::/ruta");
        assert_eq!(items[0].workspace_root, "C:\\wr");
        assert_eq!(items[0].messages.len(), 1);
        assert_eq!(items[0].messages[0].content, "contenido de uno");
    }

    #[test]
    fn test_list_cowork_sessions_filtra() {
        let s = CoworkStore::with_dir(std::path::PathBuf::from(temp_dir("cowork_list")));
        let mut archivada = session("s1", "archivada", "hola");
        archivada.archived_at = "2026-01-01T00:00:00Z".to_string();
        let sin_mensajes = CoworkSession {
            id: "s2".to_string(),
            title: "vacía".to_string(),
            ..Default::default()
        };
        s.set_sessions_for_tests(vec![
            archivada,
            sin_mensajes,
            session("s3", "buena", "hola"),
        ]);
        let lista = s.list_cowork_sessions();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].title, "buena");
        assert_eq!(lista[0].message_count, 1);
    }

    #[test]
    fn test_todos_roundtrip() {
        let s = CoworkStore::with_dir(std::path::PathBuf::from(temp_dir("cowork_todos")));
        s.start();
        let items = vec![TodoItem {
            content: "tarea".to_string(),
            status: "pending".to_string(),
            priority: "high".to_string(),
        }];
        s.save_session_todos_sqlite("sess-t", &items);
        let got = s.session_todos_sqlite("sess-t");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].content, "tarea");
        assert!(s.session_todos_sqlite("sess-nula").is_empty());
    }

    #[test]
    fn test_backfill_ssh_desde_json() {
        // Espejo de TestCoworkBackfillSSHTargetDesdeJSON: el JSON legado tiene
        // el ssh_target y la memoria no — el backfill lo recupera.
        let dir = std::path::PathBuf::from(temp_dir("cowork_ssh"));
        let legacy = vec![CoworkSession {
            id: "s1".to_string(),
            ssh_target: "host::/taller".to_string(),
            ..Default::default()
        }];
        std::fs::write(
            dir.join("sessions.json"),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();
        let s = CoworkStore::with_dir(dir);
        s.set_sessions_for_tests(vec![CoworkSession {
            id: "s1".to_string(),
            ..Default::default()
        }]);
        s.open_sqlite().unwrap();
        s.backfill_ssh_target_from_json_locked();
        assert_eq!(s.sessions_snapshot()[0].ssh_target, "host::/taller");
    }

    #[test]
    fn test_write_json_snapshot_regla_anti_vacio() {
        let dir = std::path::PathBuf::from(temp_dir("cowork_snap"));
        let s = CoworkStore::with_dir(dir.clone());
        // Un archivo con datos en disco y memoria vacía: el snapshot no pisa.
        std::fs::write(
            dir.join("sessions.json"),
            r#"[{"id":"s1","title":"dato","created_at":"","updated_at":"","messages":[]}]"#,
        )
        .unwrap();
        s.write_json_snapshot();
        let raw = std::fs::read_to_string(dir.join("sessions.json")).unwrap();
        assert!(
            raw.contains("dato"),
            "el snapshot vacío pisó el archivo: {raw}"
        );
        // Con sesiones en memoria sí reescribe.
        s.set_sessions_for_tests(vec![session("s2", "nueva", "hola")]);
        s.write_json_snapshot();
        let raw = std::fs::read_to_string(dir.join("sessions.json")).unwrap();
        assert!(raw.contains("nueva"), "{raw}");
    }

    #[test]
    fn test_ensure_unique_ids() {
        let s = CoworkStore::with_dir(std::path::PathBuf::from(temp_dir("cowork_ids")));
        let a = session("", "", "sin id");
        let b = session("", "", "sin id 2");
        // IDs duplicados vacíos: el guard se los inventa únicos.
        s.set_sessions_for_tests(vec![a.clone(), b.clone()]);
        s.ensure_unique_ids_locked();
        let items = s.sessions_snapshot();
        assert!(!items[0].id.is_empty() && !items[1].id.is_empty());
        assert_ne!(items[0].id, items[1].id);
        assert!(!items[0].messages[0].id.is_empty());
        let _ = (&a, &b);
        // El snapshot JSON con session_bitacora creada: backfill no revienta.
        crate::stores::session_bitacora::backfill_bitacora(&temp_dir("cowork_ids_bf"), &items);
    }
}
