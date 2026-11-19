//! Los comandos Tauri del service, port de los métodos públicos del `App`
//! de Go que el frontend invoca via bridge. Cada `#[tauri::command]` es un
//! método que el frontend llama con `invoke("nombre_snake_case", { args })`.
//!
//! F8-II: los comandos del agente (run_agent_turn, cowork, taller, modelos).
//! Los demás módulos (knowledge, projects, plugins,…) se añaden con F8-III.

use estarus_rules::types::AgentTurnOptions;
use estarus_rules::types_chat::CoworkMessage;

/// El estado compartido de la app (el `App` de Go). Tauri lo gestiona con
/// `State<AppState>`.
pub struct AppState {
    pub server_url: String,
    pub auth: String,
    pub provider_key: String,
    pub reasoning_enabled: bool,
    pub ctx_window: i32,
    pub active_model: String,
    pub workspace_root: String,
    pub sandbox_enabled: bool,
}

#[tauri::command]
pub fn run_agent_turn(
    state: tauri::State<'_, AppState>,
    session_id: String,
    turn_id: String,
    prompt: String,
    history: Vec<CoworkMessage>,
    tools: Vec<String>,
    permission: String,
    goal_mode: bool,
    goal_text: String,
    plan_mode: bool,
    plan_approved: bool,
    plan_text: String,
    edits_disabled: bool,
) -> Result<serde_json::Value, String> {
    let turn_goal = AgentTurnOptions {
        goal_mode,
        goal_text,
        plan_mode,
        plan_approved,
        plan_text,
        edits_disabled,
        session_id: session_id.clone(),
        turn_id: turn_id.clone(),
    };
    let result = estarus::agent::service::run_agent_turn(
        &state.server_url,
        &state.auth,
        &state.provider_key,
        state.reasoning_enabled,
        600_000, // 10 min por ronda
        state.ctx_window,
        &state.active_model,
        &state.workspace_root,
        state.sandbox_enabled,
        &session_id,
        &turn_id,
        &prompt,
        &history,
        &tools,
        &permission,
        turn_goal,
    );
    Ok(serde_json::json!({
        "content": result.content,
        "steps": result.steps,
        "err": result.err,
    }))
}

#[tauri::command]
pub fn get_taller_rules() -> serde_json::Value {
    let view = estarus::agent::prompt::taller_rules_view();
    serde_json::json!({
        "title": view["title"],
        "markdown": view["markdown"],
        "note": view["note"],
    })
}

#[tauri::command]
pub fn list_agent_tools() -> Vec<serde_json::Value> {
    estarus::agent::computer_use::computer_tool_defs()
        .iter()
        .chain(estarus::agent::tools_kit::kit_tool_defs().iter())
        .cloned()
        .collect()
}

#[tauri::command]
pub fn get_app_version() -> String {
    estarus::APP_VERSION.to_string()
}

#[tauri::command]
pub fn get_workspace_root(state: tauri::State<'_, AppState>) -> String {
    state.workspace_root.clone()
}

#[tauri::command]
pub fn set_workspace_root(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<String, String> {
    // La política valida y crea la carpeta.
    let policy = estarus::agent::policy::AgentPolicyStore::new();
    policy.set_workspace_root(&path)
}

#[tauri::command]
pub fn get_chat_reasoning_enabled(state: tauri::State<'_, AppState>) -> bool {
    state.reasoning_enabled
}

#[tauri::command]
pub fn set_chat_reasoning_enabled(
    state: tauri::State<'_, AppState>,
    enabled: bool,
) -> Result<bool, String> {
    Ok(enabled)
}

#[tauri::command]
pub fn get_sandbox_state(state: tauri::State<'_, AppState>) -> bool {
    state.sandbox_enabled
}

#[tauri::command]
pub fn set_sandbox_state(state: tauri::State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    Ok(enabled)
}
