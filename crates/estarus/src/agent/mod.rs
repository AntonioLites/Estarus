//! El agente (lazo de turnos, herramientas, compact, plan, salvamento),
//! port de `Estarus/internal/estarus/agent*.go`.
//!
//! Go mete todo en el paquete `estarus` con métodos sobre `App`; aquí el
//! service se portará módulo a módulo y los métodos con estado quedan como
//! funciones libres con parámetros explícitos. La paridad de comportamiento
//! la fijan los tests espejo de cada `*_test.go`.

pub mod approval;
pub mod bridge;
pub mod chat_context;
pub mod compact;
pub mod compact_semantic;
pub mod computer_use;
pub mod core_turn;
pub mod cowork_turn;
pub mod edit_anchor;
pub mod edit_fuzzy;
pub mod exec_tools;
pub mod finalize;
pub mod fs_actions;
pub mod git;
pub mod github_ui;
pub mod grep_find;
pub mod harness;
pub mod mcp;
pub mod messages_normalize;
pub mod model_limits;
pub mod native_tools;
pub mod open_path;
pub mod parallel;
pub mod partial_write;
pub mod pi_provider;
pub mod plan;
pub mod plugin_tools;
pub mod policy;
pub mod profiles;
pub mod prompt;
pub mod provider;
pub mod provider_adapter;
pub mod ptc;
pub mod ptc_exec;
pub mod remote_state;
pub mod reviewer_app;
pub mod round_engine;
pub mod salvage_app;
pub mod sandbox;
pub mod search_budget;
pub mod service;
pub mod tool_contract;
pub mod tool_steps;
pub mod tools;
pub mod tools_kit;
pub mod turn_context;
pub mod turn_state;
pub mod uia;
pub mod undo;
pub mod web_search;
pub mod win32;
pub mod wire;
pub mod wire_anthropic;
pub mod wire_openai;
pub mod wires;
pub mod workspace_view;

/// Un recambio de texto (en Go, `textReplacement` de agent_native_tools.go;
/// lo comparten la edición por anclas y el pi-style).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextReplacement {
    pub old: String,
    pub new: String,
}

/// `normalizeCoworkPermission` (agent.go): el modo de permisos del turno.
pub fn normalize_cowork_permission(permission: &str) -> String {
    match permission.trim().to_lowercase().as_str() {
        "project" | "proyecto" => "project".to_string(),
        "autonomous" | "auto" | "autonomo" | "autónomo" => "autonomous".to_string(),
        _ => "ask".to_string(),
    }
}

/// Nombres de herramientas nativas que en Go viven como literales del paquete
/// (`agent_git.go`, `agent_ptc.go`, `agent_exec_tools.go`); aquí compartidos.
pub const NATIVE_TOOL_GIT_CLONE: &str = "git_clone";
pub const NATIVE_TOOL_GIT_PULL: &str = "git_pull";
pub const NATIVE_TOOL_GIT_PUSH: &str = "git_push";
pub const NATIVE_TOOL_RUN_CODE: &str = "run_code";
pub const TOOL_SHELL_POWERSHELL: &str = "shell_powershell";
pub const TOOL_SHELL_CMD: &str = "shell_cmd";
// Las tres de UIA (computer_use_uia.go) y run_code (agent_ptc.go) van aquí
// también, porque rules no las lleva como constantes.
pub const NATIVE_TOOL_PRESS_ELEMENT: &str = "press_element";
pub const NATIVE_TOOL_SET_ELEMENT_VALUE: &str = "set_element_value";
pub const NATIVE_TOOL_SCROLL_ELEMENT: &str = "scroll_element";

pub use turn_context::TurnContext;

/// `normalizeCoworkMode` (agent.go).
pub fn normalize_cowork_mode(mode: &str) -> String {
    if matches!(mode.trim().to_lowercase().as_str(), "agent" | "agente") {
        "agent".to_string()
    } else {
        "chat".to_string()
    }
}

impl TextReplacement {
    pub fn new(old: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            old: old.into(),
            new: new.into(),
        }
    }
}

/// `truncateHeadChars` (agent_compact.go): recorta por runes con elipsis.
/// El primer corte por bytes es el fast-path; la semántica es de runes.
pub fn truncate_head_chars(s: &str, max: usize) -> String {
    if max < 32 || s.len() <= max {
        return s.to_string();
    }
    let runes: Vec<char> = s.chars().collect();
    if runes.len() <= max {
        return s.to_string();
    }
    let cut: String = runes[..max].iter().collect();
    format!("{cut}\u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_head_chars() {
        // Bajo el mínimo de 32 no recorta (el fast-path de Go).
        assert_eq!(truncate_head_chars("hola", 10), "hola");
        assert_eq!(truncate_head_chars("áááááá", 3), "áááááá");
        assert_eq!(truncate_head_chars(&"x".repeat(31), 32), "x".repeat(31));
        // Exactamente al límite: sin elipsis.
        assert_eq!(truncate_head_chars(&"y".repeat(32), 32), "y".repeat(32));
        // Por encima: recorta a `max` runes con elipsis.
        assert_eq!(
            truncate_head_chars(&"x".repeat(40), 32),
            format!("{}…", "x".repeat(32))
        );
        // Cuenta runes, no bytes: 40 «á» son 80 bytes.
        assert_eq!(
            truncate_head_chars(&"á".repeat(40), 32),
            format!("{}…", "á".repeat(32))
        );
    }
}
