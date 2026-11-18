//! Perfiles de agente, port de `Estarus/internal/estarus/agent_profiles.go`
//! (nota 14: perfiles de agente/subagente con model/thoughtLevel/permisos/
//! maxTurns/tools). El perfil «taller» en vivo lo construye el service (F8)
//! con el estado real de la sesión; aquí vive el tipo, los builtin y el
//! budget de thinking.

use std::collections::HashMap;

/// El perfil de agente (en Go, `AgentProfile`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentProfile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// builtin | live
    #[serde(default)]
    pub source: String,
    #[serde(
        default,
        rename = "system_prompt",
        skip_serializing_if = "String::is_empty"
    )]
    pub system_prompt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// off | low | medium | high
    #[serde(
        default,
        rename = "thought_level",
        skip_serializing_if = "String::is_empty"
    )]
    pub thought_level: String,
    #[serde(
        default,
        rename = "permission_mode",
        skip_serializing_if = "String::is_empty"
    )]
    pub permission_mode: String,
    #[serde(default, rename = "max_turns", skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(
        default,
        rename = "disallowed_tools",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub disallowed_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mcp: bool,
}

impl AgentProfile {
    /// `agentRoundLimit`: el límite de rondas del perfil, o el global.
    pub fn round_limit(&self) -> i32 {
        self.max_turns
            .filter(|n| *n > 0)
            .unwrap_or(estarus_rules::types::MAX_AGENT_ROUNDS)
    }

    /// `agentThinkingBudget`: el budget de thinking (tokens) para el wire
    /// anthropic desde el nivel de pensamiento del perfil (nota 14 §7).
    pub fn thinking_budget(&self) -> i32 {
        match self.thought_level.trim().to_lowercase().as_str() {
            "high" => 4096,
            "medium" => 2048,
            "low" => 1024,
            _ => 0,
        }
    }
}

/// El set de solo lectura del perfil «explore» (`profileExploreTools`).
pub fn profile_explore_tools() -> Vec<String> {
    use estarus_rules::natives::{
        NATIVE_TOOL_FIND, NATIVE_TOOL_GREP, NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_READ_FILE,
        NATIVE_TOOL_WEB_FETCH, NATIVE_TOOL_WEB_SEARCH,
    };
    vec![
        NATIVE_TOOL_READ_FILE.to_string(),
        NATIVE_TOOL_LIST_DIR.to_string(),
        NATIVE_TOOL_GREP.to_string(),
        NATIVE_TOOL_FIND.to_string(),
        NATIVE_TOOL_WEB_SEARCH.to_string(),
        NATIVE_TOOL_WEB_FETCH.to_string(),
        "git_status".to_string(),
        "git_diff".to_string(),
    ]
}

/// Los perfiles builtin de subagente estilo ZCode (`builtinAgentProfiles`).
pub fn builtin_agent_profiles() -> HashMap<String, AgentProfile> {
    let mut map = HashMap::new();
    map.insert(
        "general-purpose".to_string(),
        AgentProfile {
            name: "general-purpose".to_string(),
            description: "Agente de propósito general: investiga, razona y ejecuta tareas con herramientas de archivo, git y red.".to_string(),
            source: "builtin".to_string(),
            max_turns: Some(48),
            mcp: true,
            ..Default::default()
        },
    );
    map.insert(
        "explore".to_string(),
        AgentProfile {
            name: "explore".to_string(),
            description: "Agente de exploración de solo lectura: busca y lee sin modificar nada."
                .to_string(),
            source: "builtin".to_string(),
            thought_level: "medium".to_string(),
            permission_mode: "project".to_string(),
            max_turns: Some(24),
            tools: profile_explore_tools(),
            ..Default::default()
        },
    );
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_agent_profiles() {
        let profiles = builtin_agent_profiles();
        let general = profiles.get("general-purpose").unwrap();
        assert_eq!(general.source, "builtin");
        assert_eq!(general.round_limit(), 48);
        assert!(general.mcp);
        let explore = profiles.get("explore").unwrap();
        assert_eq!(explore.round_limit(), 24);
        assert_eq!(explore.permission_mode, "project");
        assert!(explore.tools.contains(&"read_file".to_string()));
        assert!(explore.tools.contains(&"git_status".to_string()));
    }

    #[test]
    fn test_agent_thinking_budget() {
        let prof = |level: &str| AgentProfile {
            thought_level: level.into(),
            ..Default::default()
        };
        assert_eq!(prof("high").thinking_budget(), 4096);
        assert_eq!(prof(" medium ").thinking_budget(), 2048);
        assert_eq!(prof("low").thinking_budget(), 1024);
        assert_eq!(prof("off").thinking_budget(), 0);
        assert_eq!(prof("").thinking_budget(), 0);
    }

    #[test]
    fn test_agent_round_limit_default() {
        let prof = AgentProfile::default();
        assert_eq!(prof.round_limit(), estarus_rules::types::MAX_AGENT_ROUNDS);
    }

    #[test]
    fn test_harness_profile_qwen3_family() {
        for id in ["Qwen3.8-Flash-Next", "qwen3-32b-instruct", "qwen-3-7b"] {
            let prof = harness_profile_for_model(id);
            assert_eq!(prof.id, "qwen3", "{id} debe mapear a qwen3");
            assert!(prof.addenda.contains("Actúa, no narres"));
        }
    }

    #[test]
    fn test_harness_profile_defaults_and_deepseek() {
        let prof = harness_profile_for_model("glm-5-air");
        assert_eq!(prof.id, "default");
        assert!(prof.addenda.is_empty());
        assert_eq!(
            harness_profile_for_model("deepseek-v4-flash").id,
            "deepseek"
        );
        assert_eq!(harness_profile_for_model("").id, "default");
        assert!(harness_model_addenda("deepseek-r2").contains("cambia el argumento"));
    }
}

// ---------------------------------------------------------------------------
// Eje per-modelo del harness (model_harness_profiles.go): el addenda que se
// cose al system prompt por familia de modelo. Capacidades del wire (visión,
// contexto) van por model_capabilities; aquí van directrices de comportamiento.
// ---------------------------------------------------------------------------

/// `modelHarnessProfile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelHarnessProfile {
    pub id: &'static str,
    pub addenda: &'static str,
}

const DEFAULT_HARNESS_PROFILE: ModelHarnessProfile = ModelHarnessProfile {
    id: "default",
    addenda: "",
};

const QWEN3_ADDENDA: &str = "# Perfil del modelo (Qwen3)\n\
- Actúa, no narres: tu primera respuesta de una tarea de archivo DEBE contener una llamada. Si en dos turnos seguidos no hubo ninguna, asume que toca una herramienta ya, aunque repitas una lectura corta.\n\
- Cuando el prompt pida pruebas, tests o «demuestra», ejecuta el comando de prueba en el turno. Una prueba escrita sin ejecutar no cierra el objetivo.\n\
- Antes de parchear un archivo, léelo en el mismo turno si no lo tienes fresco en la memoria del historial. No parchees texto que no has visto en disco.\n\
- Piensa en corto (2-4 frases) antes de cada herramienta; si el plan crece, ejecuta el primer trozo y sigue en el siguiente paso.";

const DEEPSEEK_ADDENDA: &str = "# Perfil del modelo (DeepSeek)\n\
- Si una llamada de herramienta falló, no la repitas idéntica: cambia el argumento o la herramienta.\n\
- Ejecuta las pruebas que el prompt pida antes de cerrar «hecho».";

/// `harnessProfileForModel`: la primera familia que acierte gana; el default
/// no añade nada al prompt.
pub fn harness_profile_for_model(model_id: &str) -> ModelHarnessProfile {
    let id = model_id.trim().to_lowercase();
    if id.is_empty() {
        return DEFAULT_HARNESS_PROFILE;
    }
    if id.contains("qwen3") || id.contains("qwen-3") || id.contains("qwen 3") {
        return ModelHarnessProfile {
            id: "qwen3",
            addenda: QWEN3_ADDENDA,
        };
    }
    if id.contains("deepseek") {
        return ModelHarnessProfile {
            id: "deepseek",
            addenda: DEEPSEEK_ADDENDA,
        };
    }
    DEFAULT_HARNESS_PROFILE
}

/// `harnessModelAddenda`: el texto que se cose al system prompt del turno.
pub fn harness_model_addenda(model_id: &str) -> &'static str {
    harness_profile_for_model(model_id).addenda
}
