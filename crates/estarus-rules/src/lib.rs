//! `estarus-rules` — tipos y reglas puras, port 1:1 de
//! `Estarus/internal/estaruscore/rules`.
//!
//! Sin dependencias de UI: los tipos del manifiesto de updates, los pasos del
//! agente y los helpers de texto. Los `*_test.go` homónimos se espejan abajo
//! como `#[cfg(test)]`.

/// Versión de la línea Rust (= paridad con la 0.1.173 de Go).
pub const APP_VERSION: &str = "0.2.3";

pub mod anchors;
pub mod chat_result;
pub mod chat_spacing;
pub mod done;
pub mod fs_helpers;
pub mod goal;
pub mod loop_helpers;
pub mod misc;
pub mod natives;
pub mod partial;
pub mod plan;
pub mod read_digest;
pub mod reviewer;
pub mod runtime_helpers;
pub mod salvage;
pub mod sparkcontrol_diag;
pub mod stream_args;
pub mod task_spec;
pub mod tool_parse;
pub mod turn_intent;
pub mod types;
pub mod types_chat;
pub mod workspace;
pub mod write_guard;

/// Soporte común de los tests espejados (t.TempDir() de Go): carpeta única
/// por test bajo %TEMP%.
#[cfg(test)]
pub mod tests_support {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    /// Lock global para los tests que tocan %USERPROFILE%/%HOME% (el
    /// equivalente Go —t.Setenv— también prohíbe el paralelismo).
    pub fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn temp_dir(tag: &str) -> String {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "estarus_rules_{}_{}_{}",
            tag,
            n,
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir.to_string_lossy().to_string()
    }
}
