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
        let mut prof = AgentProfile::default();
        prof.thought_level = "high".into();
        assert_eq!(prof.thinking_budget(), 4096);
        prof.thought_level = " medium ".into();
        assert_eq!(prof.thinking_budget(), 2048);
        prof.thought_level = "low".into();
        assert_eq!(prof.thinking_budget(), 1024);
        prof.thought_level = "off".into();
        assert_eq!(prof.thinking_budget(), 0);
        prof.thought_level = String::new();
        assert_eq!(prof.thinking_budget(), 0);
    }

    #[test]
    fn test_agent_round_limit_default() {
        let prof = AgentProfile::default();
        assert_eq!(prof.round_limit(), estarus_rules::types::MAX_AGENT_ROUNDS);
    }
}
