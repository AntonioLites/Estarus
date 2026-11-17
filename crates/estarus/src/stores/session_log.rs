//! Carpeta de logs (paridad ZCode nota 27-cli-log-files): dos artefactos por
//! sesión — `logs/rollout/model-io-sess_<id>.jsonl` (una línea JSON por
//! llamada al modelo) y `logs/sesiones/sess_<id>.txt` (transcripto legible).
//! Los ficheros se cortan a maxLogFileBytes para no crecer sin límite.

use std::path::PathBuf;

use crate::stores::data_dir;

pub const MAX_LOG_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Registro de diagnóstica de una llamada al modelo (paridá de
/// `wires.ModelIORecord`; el tipo canónico vive en F6 y este lo reexporta).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelIOUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub total_tokens: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_read_tokens: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write_tokens: i64,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelIORecord {
    #[serde(rename = "type")]
    pub record_type: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub completed_at: String,
    #[serde(rename = "duration_ms")]
    pub duration_ms: i64,
    pub model: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    #[serde(default)]
    pub messages: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_names: Vec<String>,
    pub usage: ModelIOUsage,
    #[serde(rename = "latency_ms")]
    pub latency_ms: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub finish_reason: String,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub generated_runes: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub turn_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub trace_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

/// `ESTARUS_LOGS_DIR` permite aislar la carpeta de logs en tests.
pub fn logs_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("ESTARUS_LOGS_DIR") {
        let t = override_dir.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    data_dir().join("logs")
}

pub fn rollout_log_dir() -> PathBuf {
    logs_dir().join("rollout")
}

pub fn session_log_dir() -> PathBuf {
    logs_dir().join("sesiones")
}

pub fn ensure_log_dirs() -> Result<(), String> {
    std::fs::create_dir_all(rollout_log_dir()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(session_log_dir()).map_err(|e| e.to_string())
}

/// Paridá de `sanitizeFilePart`: parte de nombre de fichero segura.
pub fn sanitize_file_part(s: &str) -> String {
    let mut out = String::new();
    for r in s.chars() {
        match r {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => out.push(r),
            _ => out.push('_'),
        }
    }
    if out.is_empty() {
        out.push_str("global");
    }
    out
}

/// Paridá de `appendTailFile`: añade y recorta la cola si supera el máximo.
pub fn append_tail_file(path: &std::path::Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > MAX_LOG_FILE_BYTES {
            trim_log_tail(path, (MAX_LOG_FILE_BYTES / 2) as i64);
        }
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(data);
    }
}

/// Paridá de `trimLogTail`: deja solo los últimos keep_bytes, alineado a salto
/// de línea para no cortar un JSON a medias.
pub fn trim_log_tail(path: &std::path::Path, keep_bytes: i64) {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return,
    };
    if (data.len() as i64) <= keep_bytes {
        return;
    }
    let mut tail = &data[data.len() - keep_bytes as usize..];
    if let Some(i) = tail.iter().position(|b| *b == b'\n') {
        tail = &tail[i + 1..];
    }
    let _ = std::fs::write(path, tail);
}

/// Paridá de `appendModelIOLine`: persiste un registro model_io al rollout
/// JSONL. Los registros vacíos NO se escriben (una llamada real siempre deja
/// huella: modelo, mensajes, tokens o error).
pub fn append_model_io_line(rec: &ModelIORecord) {
    if rec.model.trim().is_empty()
        && rec.messages == 0
        && rec.error.is_empty()
        && rec.usage.total_tokens == 0
    {
        return;
    }
    if ensure_log_dirs().is_err() {
        return;
    }
    let mut rec = rec.clone();
    let session = rec.session_id.trim().to_string();
    let session = if session.is_empty() {
        "global".to_string()
    } else {
        session
    };
    if rec.completed_at.is_empty() {
        rec.completed_at = crate::stores::now_rfc3339();
    }
    let mut line = match serde_json::to_vec(&rec) {
        Ok(l) => l,
        Err(_) => return,
    };
    line.push(b'\n');
    let path = rollout_log_dir().join(format!(
        "model-io-sess_{}.jsonl",
        sanitize_file_part(&session)
    ));
    append_tail_file(&path, &line);
}

/// Paridá de `writeTurnTranscript` sin la resolución de identidad del contexto
/// (eso vive en F5/F8): construye y persiste el bloque legible del turno.
pub fn append_turn_transcript(session_id: &str, block: &str) {
    if ensure_log_dirs().is_err() {
        return;
    }
    let session = if session_id.trim().is_empty() {
        "global"
    } else {
        session_id.trim()
    };
    let path = session_log_dir().join(format!("sess_{}.txt", sanitize_file_part(session)));
    append_tail_file(&path, block.as_bytes());
}

/// Paridá de `ReadSessionLog`: el contenido del log de una sesión. kind "txt"
/// (default) devuelve el transcripto; "jsonl"/"json" el registro de llamadas.
pub fn read_session_log(session_id: &str, kind: &str) -> String {
    let session = sanitize_file_part(session_id.trim());
    let session = if session.is_empty() {
        "global".to_string()
    } else {
        session
    };
    let k = kind.trim().to_lowercase();
    if k == "jsonl" || k == "json" {
        let path = rollout_log_dir().join(format!("model-io-sess_{session}.jsonl"));
        return std::fs::read_to_string(path).unwrap_or_default();
    }
    let path = session_log_dir().join(format!("sess_{session}.txt"));
    std::fs::read_to_string(path).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// logsTestDir aísla la carpeta de logs en un directorio temporal.
    fn logs_test_dir(tag: &str) -> String {
        let base = crate::tests_support::temp_dir(tag);
        let dir = format!("{}\\logs", base);
        std::env::set_var("ESTARUS_LOGS_DIR", &dir);
        dir
    }

    #[test]
    fn test_logs_dir_override() {
        let _g = crate::tests_support::env_lock();
        let dir = logs_test_dir("sl_override");
        assert_eq!(logs_dir(), std::path::PathBuf::from(&dir));
    }

    #[test]
    fn test_append_model_io_line_writes_jsonl() {
        let _g = crate::tests_support::env_lock();
        let base = logs_test_dir("sl_jsonl");
        let rec = ModelIORecord {
            record_type: "chat_tools".to_string(),
            started_at: "2026-08-25T10:00:00Z".to_string(),
            duration_ms: 120,
            latency_ms: 118,
            model: "local".to_string(),
            provider: "llama".to_string(),
            session_id: "sess-abc-123".to_string(),
            turn_id: "turn-xyz".to_string(),
            usage: ModelIOUsage {
                input_tokens: 10,
                output_tokens: 20,
                total_tokens: 30,
                ..Default::default()
            },
            ..Default::default()
        };
        append_model_io_line(&rec);

        let path = std::path::PathBuf::from(&base)
            .join("rollout")
            .join("model-io-sess_sess-abc-123.jsonl");
        let raw = std::fs::read_to_string(&path).expect("el rollout JSONL no se creó");
        let line = raw.trim();
        assert!(line.contains(r#""session_id":"sess-abc-123""#), "{line}");
        assert!(line.contains(r#""turn_id":"turn-xyz""#), "{line}");
        let decoded: ModelIORecord = serde_json::from_str(line).expect("la línea es JSON válido");
        assert_eq!(decoded.session_id, "sess-abc-123");
        assert_eq!(decoded.usage.total_tokens, 30);
    }

    #[test]
    fn test_append_model_io_line_ignores_empty_records() {
        let _g = crate::tests_support::env_lock();
        let base = logs_test_dir("sl_vacio");
        // Ruido: sin modelo, sin mensajes, sin error y sin tokens.
        append_model_io_line(&ModelIORecord {
            record_type: "chat".to_string(),
            latency_ms: 1,
            session_id: "sess-fantasma".to_string(),
            ..Default::default()
        });
        assert!(
            !std::path::PathBuf::from(&base)
                .join("rollout")
                .join("model-io-sess_sess-fantasma.jsonl")
                .exists(),
            "el registro vacío se persistió igualmente"
        );
        append_model_io_line(&ModelIORecord {
            record_type: "chat".to_string(),
            model: "local".to_string(),
            session_id: "sess-real".to_string(),
            messages: 2,
            ..Default::default()
        });
        let raw = std::fs::read_to_string(
            std::path::PathBuf::from(&base)
                .join("rollout")
                .join("model-io-sess_sess-real.jsonl"),
        )
        .expect("la llamada real se perdió");
        assert!(raw.contains(r#""model":"local""#), "{raw}");
    }

    #[test]
    fn test_append_turn_transcript_and_read_session_log() {
        let _g = crate::tests_support::env_lock();
        let base = logs_test_dir("sl_transcript");
        // writeTurnTranscript sin la identidad del ctx (F5/F8): bloque directo.
        let block = "===== Turno turn-1 • 2026-08-25T10:00:00Z =====\nPedido: crea un html\nAcciones (2):\n  01. apply_patch — Aplicar parche\n  02. read_file — Leer archivo\nRespuesta final:\nListo. Cambios aplicados en index.html (+29681 / −1348 caracteres en parches).\n\n";
        append_turn_transcript("sess-log", block);

        let txt = read_session_log("sess-log", "txt");
        assert!(txt.contains("Turno turn-1"), "{txt}");
        assert!(
            txt.contains("Acciones (2):") || txt.contains("apply_patch"),
            "{txt}"
        );
        assert!(
            txt.contains("Respuesta final:") && txt.contains("Listo."),
            "{txt}"
        );

        let _ = read_session_log("sess-log", "jsonl");
        let _ = read_session_log("sess-sin", "txt"); // no falla con sesión sin log
        let _ = base;
    }

    #[test]
    fn test_trim_log_tail_keeps_complete_lines() {
        let dir = crate::tests_support::temp_dir("sl_trim");
        let path = std::path::PathBuf::from(&dir).join("x.txt");
        let mut b = String::new();
        for _ in 0..200 {
            b.push_str("linea de log numero con longitud suficiente para el test\n");
        }
        std::fs::write(&path, &b).unwrap();
        trim_log_tail(&path, 512);
        let raw = std::fs::read(&path).unwrap();
        assert!(
            raw.len() <= 2048,
            "trimLogTail no recortó: {} bytes",
            raw.len()
        );
        assert!(
            raw.starts_with(b"linea de log numero"),
            "el tail recortado debe empezar en una línea completa"
        );
    }
}
