//! El system prompt del Taller, port de
//! `Estarus/internal/estarus/agent_prompt.go` (los dos markdown embebidos) y
//! las líneas de política de permisos. El pie de sesión (carpetas, bridge,
//! remoto) va con el orquestador F8 porque depende del App.

/// `identityMarkdown` (go:embed prompts/identidad.md).
const IDENTITY_MARKDOWN: &str = include_str!("prompts/identidad.md");

/// `tallerMethodMarkdown` (go:embed prompts/taller.md).
const TALLER_METHOD_MARKDOWN: &str = include_str!("prompts/taller.md");

/// `spanishTurnHint`.
pub const SPANISH_TURN_HINT: &str =
    "[Idioma] Piensa y responde en español. El código de los archivos puede ir en inglés.";

/// `tallerRecencyClose`.
pub const TALLER_RECENCY_CLOSE: &str =
    "CIERRE: piensa y habla al usuario en español; el código de los archivos puede ir en inglés.";

/// `identityPrompt`.
pub fn identity_prompt() -> String {
    IDENTITY_MARKDOWN.trim().to_string()
}

/// `tallerMethodPrompt`.
pub fn taller_method_prompt() -> String {
    TALLER_METHOD_MARKDOWN.trim().to_string()
}

/// `tallerRulesDocument`.
pub fn taller_rules_document() -> String {
    format!("{}\n\n{}", identity_prompt(), taller_method_prompt())
}

/// `withSpanishTurnHint`.
pub fn with_spanish_turn_hint(prompt: &str) -> String {
    let p = prompt.trim();
    if p.is_empty() {
        return SPANISH_TURN_HINT.to_string();
    }
    if p.to_lowercase().contains("piensa y responde en español") {
        return p.to_string();
    }
    format!("{p}\n\n{SPANISH_TURN_HINT}")
}

/// `permissionPolicyLine`.
pub fn permission_policy_line(permission: &str) -> String {
    match super::normalize_cowork_permission(permission).as_str() {
        "project" => {
            "Política de permisos: lectura/ejecución concedida para esta sesión.".to_string()
        }
        "autonomous" => {
            "Política de permisos: modo autónomo; completa la tarea con las herramientas."
                .to_string()
        }
        _ => {
            "Política de permisos: el usuario ya confirmó el uso de herramientas para este mensaje."
                .to_string()
        }
    }
}

/// La vista del visor de reglas (`GetTallerRules`).
pub fn taller_rules_view() -> serde_json::Value {
    serde_json::json!({
        "title": "Reglas de Taller",
        "markdown": taller_rules_document(),
        "note": "En cada turno se añaden carpeta de trabajo y permisos. Si la tarea es crear o editar archivos, el shell se oculta y solo quedan herramientas de archivo. Si aplica, también Objetivo o la ruta.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_y_taller() {
        let identity = identity_prompt();
        let taller = taller_method_prompt();
        assert!(!identity.is_empty(), "el embed trae el markdown");
        assert!(!taller.is_empty());
        let doc = taller_rules_document();
        assert!(doc.contains(&identity) && doc.contains(&taller));
        assert!(doc.contains("\n\n"));
    }

    #[test]
    fn test_with_spanish_turn_hint() {
        assert_eq!(with_spanish_turn_hint(""), SPANISH_TURN_HINT);
        assert_eq!(with_spanish_turn_hint("  "), SPANISH_TURN_HINT);
        let ya = "para [Idioma] piensa y responde en español y listo";
        assert_eq!(with_spanish_turn_hint(ya), ya);
        let got = with_spanish_turn_hint("haz la web");
        assert_eq!(got, "haz la web\n\n[Idioma] Piensa y responde en español. El código de los archivos puede ir en inglés.");
    }

    #[test]
    fn test_permission_policy_line() {
        assert!(permission_policy_line("proyecto").contains("lectura/ejecución"));
        assert!(permission_policy_line("autonomo").contains("autónomo"));
        assert!(permission_policy_line("").contains("ya confirmó"));
        assert!(permission_policy_line("safe").contains("ya confirmó"));
    }
}
