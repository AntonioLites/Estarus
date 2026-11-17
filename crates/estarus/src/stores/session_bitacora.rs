//! Bitácora de sesión — el registro append-only del que se deriva todo
//! (paridad del log de sesión de DeepSeek Harness): cada mensaje, cada paso de
//! herramienta y cada ciclo de turno se añade como una línea JSON que NUNCA se
//! edita ni se borra. `cowork/bitacora/sess_<id>.jsonl`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use super::cowork::CoworkSession;
use estarus_rules::types_chat::CoworkMessage;

use crate::stores::truncate_runes;

pub const BITACORA_TURN_START: &str = "turn_start";
pub const BITACORA_USER_MESSAGE: &str = "user_message";
pub const BITACORA_ASSISTANT_MESSAGE: &str = "assistant_message";
pub const BITACORA_ASSISTANT_PATCH: &str = "assistant_patch";
pub const BITACORA_TOOL_STEP: &str = "tool_step";
pub const BITACORA_COMPACTION: &str = "compaction";
pub const BITACORA_TURN_END: &str = "turn_end";
pub const BITACORA_REWIND: &str = "rewind";
pub const BITACORA_MIGRATED: &str = "migrated";

/// Acota los diffs/código de UI del evento (Details nunca vuelve al modelo).
pub const BITACORA_MAX_DETAILS: usize = 16 * 1024;

/// Una línea de la bitácora. Los campos de mensaje replican CoworkMessage.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SessionBitacoraEvent {
    pub seq: i64,
    pub time: String,
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub turn_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preview: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool_title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub details: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub details_clipped: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub permission: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stop_reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Estado por fichero: último seq y tamaño esperado. El mutex serializa las
/// escrituras concurrentes y mantiene el orden monotónico.
struct BitacoraFileState {
    seq: i64,
    size: i64,
}

static BITACORA_STATES: OnceLock<Mutex<HashMap<String, BitacoraFileState>>> = OnceLock::new();

fn bitacora_states() -> &'static Mutex<HashMap<String, BitacoraFileState>> {
    BITACORA_STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn bitacora_dir(data_dir: &str) -> PathBuf {
    PathBuf::from(data_dir).join("bitacora")
}

pub fn bitacora_path(data_dir: &str, session_id: &str) -> PathBuf {
    bitacora_dir(data_dir).join(format!(
        "sess_{}.jsonl",
        crate::stores::session_log::sanitize_file_part(session_id)
    ))
}

/// Paridá de `bitacoraRepairTail`: recorta del final toda línea incompleta o
/// ilegible y devuelve el seq máximo y el tamaño resultante.
pub fn bitacora_repair_tail(path: &std::path::Path) -> (i64, i64) {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return (0, 0),
    };
    let lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
    let mut end = lines.len();
    let mut max_seq = 0i64;
    while end > 0 {
        let line: Vec<u8> = lines[end - 1]
            .iter()
            .copied()
            .skip_while(|b| (*b as char).is_whitespace())
            .collect();
        let line = String::from_utf8_lossy(&line)
            .trim_end()
            .as_bytes()
            .to_vec();
        if line.is_empty() {
            end -= 1;
            continue;
        }
        let probe: Result<SessionBitacoraEvent, _> = serde_json::from_slice(&line);
        match probe {
            Ok(probe) if !probe.event_type.is_empty() && probe.seq > 0 => {
                if probe.seq > max_seq {
                    max_seq = probe.seq;
                }
                break;
            }
            _ => {
                end -= 1;
                continue;
            }
        }
    }
    let mut good: Vec<u8> = Vec::new();
    if end > 0 {
        good = lines[..end].join(&b'\n');
        good.push(b'\n');
    }
    if good.len() != data.len() {
        let _ = std::fs::write(path, &good);
    }
    (max_seq, good.len() as i64)
}

/// Paridá de `appendBitacoraEvent`: añade un evento a la bitácora. Silencioso
/// por diseño: la bitácora nunca debe romper un turno por un fallo de disco.
pub fn append_bitacora_event(data_dir: &str, session_id: &str, ev: &mut SessionBitacoraEvent) {
    let session_id = session_id.trim().to_string();
    let data_dir = data_dir.trim().to_string();
    if session_id.is_empty() || data_dir.is_empty() {
        return;
    }
    let path = bitacora_path(&data_dir, &session_id);
    let key = path.to_string_lossy().to_string();
    let mut states = bitacora_states().lock().unwrap();
    let (mut seq, mut size) = match states.get(&key) {
        Some(st) => (st.seq, st.size),
        None => {
            let (seq, size) = bitacora_repair_tail(&path);
            states.insert(key.clone(), BitacoraFileState { seq, size });
            (seq, size)
        }
    };
    // El tamaño del fichero manda: si no coincide con lo que este proceso
    // conoce, se repara la cola antes de añadir.
    if let Ok(info) = std::fs::metadata(&path) {
        if info.len() as i64 != size {
            let repaired = bitacora_repair_tail(&path);
            seq = repaired.0;
            size = repaired.1;
            states.insert(key.clone(), BitacoraFileState { seq, size });
        }
    }
    seq += 1;
    ev.seq = seq;
    if ev.time.trim().is_empty() {
        ev.time = crate::stores::now_rfc3339();
    }
    if ev.details.len() > BITACORA_MAX_DETAILS {
        ev.details = truncate_runes(&ev.details, BITACORA_MAX_DETAILS);
        ev.details_clipped = true;
    }
    let payload = match serde_json::to_vec(ev) {
        Ok(p) => p,
        Err(_) => return,
    };
    let mut payload = payload;
    payload.push(b'\n');
    if std::fs::create_dir_all(bitacora_dir(&data_dir)).is_err() {
        return;
    }
    use std::io::Write;
    let mut f = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(f) => f,
        Err(_) => return,
    };
    if f.write_all(&payload).is_err() {
        return;
    }
    if let Some(st) = states.get_mut(&key) {
        st.seq = seq;
        st.size += payload.len() as i64;
    }
}

/// Paridá de `bitacoraMessageEvent`: traduce un CoworkMessage recién añadido
/// a su evento de bitácora (user/assistant → mensaje; tool → paso).
pub fn bitacora_message_event(turn_id: &str, msg: &CoworkMessage) -> SessionBitacoraEvent {
    let mut ev = SessionBitacoraEvent {
        turn_id: turn_id.to_string(),
        message_id: msg.id.clone(),
        role: msg.role.clone(),
        content: msg.content.clone(),
        reasoning: msg.reasoning.clone().unwrap_or_default(),
        preview: msg.preview.clone().unwrap_or_default(),
        tool_name: msg.tool_name.clone().unwrap_or_default(),
        tool_title: msg.tool_title.clone().unwrap_or_default(),
        images: msg.images.clone(),
        details: msg.details.clone().unwrap_or_default(),
        time: msg.created_at.clone(),
        ..Default::default()
    };
    ev.event_type = match msg.role.as_str() {
        "user" => BITACORA_USER_MESSAGE.to_string(),
        "tool" => BITACORA_TOOL_STEP.to_string(),
        _ => BITACORA_ASSISTANT_MESSAGE.to_string(),
    };
    ev
}

/// Paridá de `readBitacoraEvents`: lee la bitácora completa de una sesión.
pub fn read_bitacora_events(data_dir: &str, session_id: &str) -> Vec<SessionBitacoraEvent> {
    let path = bitacora_path(data_dir, session_id.trim());
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    let mut events = Vec::new();
    for line in data.split(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(line).trim().as_bytes().to_vec();
        if line.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_slice::<SessionBitacoraEvent>(&line) {
            if ev.event_type.is_empty() {
                continue;
            }
            events.push(ev);
        }
    }
    events
}

/// Paridá de `deriveMessagesFromBitacora`: reconstruye la conversación desde
/// el log append-only.
pub fn derive_messages_from_bitacora(events: &[SessionBitacoraEvent]) -> Vec<CoworkMessage> {
    let mut msgs: Vec<CoworkMessage> = Vec::new();
    for ev in events {
        match ev.event_type.as_str() {
            BITACORA_USER_MESSAGE | BITACORA_ASSISTANT_MESSAGE | BITACORA_TOOL_STEP => {
                let mut role = ev.role.clone();
                if role.is_empty() {
                    role = match ev.event_type.as_str() {
                        BITACORA_USER_MESSAGE => "user".to_string(),
                        BITACORA_TOOL_STEP => "tool".to_string(),
                        _ => "assistant".to_string(),
                    };
                }
                msgs.push(CoworkMessage {
                    id: ev.message_id.clone(),
                    role,
                    content: ev.content.clone(),
                    reasoning: Some(ev.reasoning.clone()).filter(|s| !s.is_empty()),
                    details: Some(ev.details.clone()).filter(|s| !s.is_empty()),
                    preview: Some(ev.preview.clone()).filter(|s| !s.is_empty()),
                    tool_name: Some(ev.tool_name.clone()).filter(|s| !s.is_empty()),
                    tool_title: Some(ev.tool_title.clone()).filter(|s| !s.is_empty()),
                    images: ev.images.clone(),
                    created_at: ev.time.clone(),
                });
            }
            BITACORA_ASSISTANT_PATCH => {
                for i in (0..msgs.len()).rev() {
                    if msgs[i].role == "assistant" {
                        msgs[i].content = ev.content.clone();
                        if !ev.reasoning.trim().is_empty() {
                            msgs[i].reasoning = Some(ev.reasoning.clone());
                        }
                        break;
                    }
                }
            }
            BITACORA_REWIND => {
                if ev.removed_ids.is_empty() {
                    continue;
                }
                let removed: std::collections::HashSet<&String> = ev.removed_ids.iter().collect();
                msgs.retain(|msg| !removed.contains(&msg.id));
            }
            _ => {}
        }
    }
    msgs
}

/// Paridá de `reconcileSessionMessages`: solo actúa cuando la superficie es
/// prefijo exacto de la derivación.
pub fn reconcile_session_messages(
    live: &[CoworkMessage],
    derived: &[CoworkMessage],
) -> Vec<CoworkMessage> {
    if derived.len() <= live.len() {
        return live.to_vec();
    }
    for i in 0..live.len() {
        if live[i].id != derived[i].id {
            return live.to_vec();
        }
    }
    derived.to_vec()
}

/// Paridá de `bitacoraTurnClosed`: si el turno no aparece en el log se
/// considera cerrado.
pub fn bitacora_turn_closed(events: &[SessionBitacoraEvent], turn_id: &str) -> bool {
    for ev in events.iter().rev() {
        if ev.turn_id == turn_id {
            return ev.event_type == BITACORA_TURN_END;
        }
    }
    true
}

/// Paridá de `bitacoraCoversSurface`: cobertura por subsecuencia de IDs.
pub fn bitacora_covers_surface(derived: &[CoworkMessage], surface: &[CoworkMessage]) -> bool {
    let mut j = 0;
    for msg in derived {
        if j >= surface.len() {
            break;
        }
        if !surface[j].id.is_empty() && msg.id == surface[j].id {
            j += 1;
        }
    }
    j == surface.len()
}

/// Paridá de `historyForTurn` sin el App.
pub fn history_for_turn(
    data_dir: &str,
    session_id: &str,
    surface: &[CoworkMessage],
) -> Vec<CoworkMessage> {
    if session_id.trim().is_empty() {
        return surface.to_vec();
    }
    let events = read_bitacora_events(data_dir, session_id);
    if events.is_empty() {
        return surface.to_vec();
    }
    let derived = derive_messages_from_bitacora(&events);
    if bitacora_covers_surface(&derived, surface) {
        derived
    } else {
        surface.to_vec()
    }
}

/// Paridá de `ReadSessionBitacora`: la bitácora como JSON.
pub fn read_session_bitacora(data_dir: &str, session_id: &str) -> String {
    let events = read_bitacora_events(data_dir, session_id);
    serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string())
}

/// Paridá de `backfillBitacoraLocked`: crea la bitácora de las sesiones que
/// aún no la tienen (migración de las conversaciones previas): marcador
/// «migrated» + un evento por mensaje conservando IDs y fechas. Nunca
/// reescribe una bitácora existente.
pub fn backfill_bitacora(data_dir: &str, sessions: &[CoworkSession]) {
    if data_dir.trim().is_empty() {
        return;
    }
    for session in sessions {
        if session.id.trim().is_empty() || session.messages.is_empty() {
            continue;
        }
        let path = bitacora_path(data_dir, &session.id);
        if let Ok(info) = std::fs::metadata(&path) {
            if info.len() > 0 {
                continue;
            }
        }
        append_bitacora_event(
            data_dir,
            &session.id,
            &mut SessionBitacoraEvent {
                event_type: BITACORA_MIGRATED.to_string(),
                note: "sesión migrada del almacén vivo; la bitácora empieza aquí".to_string(),
                ..Default::default()
            },
        );
        for msg in &session.messages {
            append_bitacora_event(data_dir, &session.id, &mut bitacora_message_event("", msg));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn msg(id: &str, role: &str, content: &str) -> CoworkMessage {
        CoworkMessage {
            id: id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_bitacora_append_y_repair_tail() {
        let dir = temp_dir("bita_repair");
        let ds = dir.clone();
        let path = bitacora_path(&ds, "sess-r");
        let mut ev = SessionBitacoraEvent {
            event_type: BITACORA_USER_MESSAGE.to_string(),
            message_id: "m1".to_string(),
            role: "user".to_string(),
            content: "hola".to_string(),
            ..Default::default()
        };
        append_bitacora_event(&ds, "sess-r", &mut ev);
        assert_eq!(ev.seq, 1);
        assert!(!ev.time.is_empty());
        let mut ev2 = SessionBitacoraEvent {
            event_type: BITACORA_ASSISTANT_MESSAGE.to_string(),
            message_id: "m2".to_string(),
            role: "assistant".to_string(),
            content: "listo".to_string(),
            ..Default::default()
        };
        append_bitacora_event(&ds, "sess-r", &mut ev2);
        assert_eq!(ev2.seq, 2);
        // Cola corrupta: una línea rota al final se repara al escribir.
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            use std::io::Write;
            let _ = f.write_all(b"{linea rota sin cerrar");
        }
        let mut ev3 = SessionBitacoraEvent {
            event_type: BITACORA_TURN_END.to_string(),
            turn_id: "t1".to_string(),
            ..Default::default()
        };
        append_bitacora_event(&ds, "sess-r", &mut ev3);
        assert_eq!(ev3.seq, 3);
        let events = read_bitacora_events(&ds, "sess-r");
        assert_eq!(events.len(), 3);
        assert!(bitacora_turn_closed(&events, "t1"));
    }

    #[test]
    fn test_bitacora_details_clipped() {
        let dir = temp_dir("bita_clip");
        let mut ev = SessionBitacoraEvent {
            event_type: BITACORA_TOOL_STEP.to_string(),
            details: "x".repeat(BITACORA_MAX_DETAILS + 100),
            ..Default::default()
        };
        append_bitacora_event(&dir, "sess-c", &mut ev);
        assert!(ev.details_clipped);
        assert_eq!(ev.details.chars().count(), BITACORA_MAX_DETAILS + 1); // truncado + elipsis
    }

    #[test]
    fn test_derive_messages_from_bitacora() {
        let events = vec![
            SessionBitacoraEvent {
                event_type: BITACORA_USER_MESSAGE.to_string(),
                message_id: "m1".to_string(),
                role: "user".to_string(),
                content: "uno".to_string(),
                ..Default::default()
            },
            SessionBitacoraEvent {
                event_type: BITACORA_ASSISTANT_MESSAGE.to_string(),
                message_id: "m2".to_string(),
                role: "assistant".to_string(),
                content: "borrador".to_string(),
                ..Default::default()
            },
            SessionBitacoraEvent {
                event_type: BITACORA_ASSISTANT_PATCH.to_string(),
                content: "corregido".to_string(),
                reasoning: "pensé".to_string(),
                ..Default::default()
            },
            SessionBitacoraEvent {
                event_type: BITACORA_REWIND.to_string(),
                removed_ids: vec!["m1".to_string()],
                ..Default::default()
            },
        ];
        let msgs = derive_messages_from_bitacora(&events);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].content, "corregido");
        assert_eq!(msgs[0].reasoning.as_deref(), Some("pensé"));
        assert_eq!(msgs[0].role, "assistant");
    }

    #[test]
    fn test_reconcile_y_covers_surface() {
        let live = vec![msg("m1", "user", "uno")];
        let derived = vec![msg("m1", "user", "uno"), msg("m2", "assistant", "dos")];
        // La superficie es prefijo exacto: se recupera la derivación.
        assert_eq!(reconcile_session_messages(&live, &derived).len(), 2);
        // La derivación no llega: no se toca.
        assert_eq!(reconcile_session_messages(&derived, &live).len(), 2);
        // Historia distinta (rebobinado legítimo): no se toca.
        let otra = vec![msg("m9", "user", "otra")];
        assert_eq!(reconcile_session_messages(&otra, &derived).len(), 1);
        // Cobertura por subsecuencia.
        assert!(bitacora_covers_surface(&derived, &live));
        assert!(!bitacora_covers_surface(&live, &derived));
        let con_hueco = vec![msg("mX", "user", "hueco")];
        assert!(!bitacora_covers_surface(&derived, &con_hueco));
    }

    #[test]
    fn test_history_for_turn_y_read_session_bitacora() {
        let dir = temp_dir("bita_hist");
        let mut ev = SessionBitacoraEvent {
            event_type: BITACORA_USER_MESSAGE.to_string(),
            message_id: "m1".to_string(),
            role: "user".to_string(),
            content: "uno".to_string(),
            ..Default::default()
        };
        append_bitacora_event(&dir, "sess-h", &mut ev);
        let surface = vec![msg("m1", "user", "uno")];
        let hist = history_for_turn(&dir, "sess-h", &surface);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].content, "uno");
        // Sin log, la superficie intacta.
        assert_eq!(history_for_turn(&dir, "sess-nula", &surface).len(), 1);
        let json = read_session_bitacora(&dir, "sess-h");
        assert!(json.starts_with('['));
        assert_eq!(read_session_bitacora(&dir, "sess-nula"), "[]");
    }
}
