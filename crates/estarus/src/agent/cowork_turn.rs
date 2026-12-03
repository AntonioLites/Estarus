//! El turno del chat (`startCoworkTurn` + `completeCoworkTurn` de
//! `cowork.go`): persiste el mensaje del usuario, arranca la huella del turno,
//! corre el lazo (agent) o el chat pelado (chat) y persiste la respuesta con
//! sus pasos. El comando Tauri es síncrono: emite `cowork:turn-start` antes y
//! `cowork:turn-done` al cerrar, que es el contrato que la UI espera.

use estarus_rules::types_chat::CoworkMessage;

use crate::stores::cowork::{cowork_id, cowork_stamp, CoworkSession, CoworkStore};
use crate::stores::session_bitacora::{append_bitacora_event, bitacora_message_event};

use super::chat_context::{chat_date_reminder_message, chat_system_prompt};
use super::turn_context::{emit_turn_event, TurnContext};

/// `continueCanceledPrompt`.
pub const CONTINUE_CANCELED_PROMPT: &str =
    "Continúa. El turno anterior se canceló; el trabajo no está terminado. No empieces de cero.";

fn looks_like_hidden_continue_prompt(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    t.starts_with("continúa. el turno anterior se canceló")
        || t.starts_with("continua. el turno anterior se canceló")
}

fn truncate_runes(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

fn last_user_content(history: &[CoworkMessage]) -> String {
    history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default()
}

/// `goalSeedForPrompt`: el objetivo pegajoso por defecto es el propio prompt.
fn goal_seed_for_prompt(prompt: &str) -> String {
    prompt.trim().to_string()
}

/// `composeTurnGoal` (modo Objetivo forzado en Taller).
#[allow(clippy::too_many_arguments)]
fn compose_turn_goal(
    mode: &str,
    goal_mode: bool,
    goal_text: &str,
    plan_mode: bool,
    plan_approved: bool,
    plan_text: &str,
    session_id: &str,
    turn_id: &str,
    edits_disabled: bool,
) -> estarus_rules::types::AgentTurnOptions {
    estarus_rules::types::AgentTurnOptions {
        goal_mode: mode == "agent" || goal_mode || !goal_text.trim().is_empty(),
        goal_text: goal_text.trim().to_string(),
        plan_mode,
        plan_approved,
        plan_text: plan_text.to_string(),
        edits_disabled,
        session_id: session_id.to_string(),
        turn_id: turn_id.to_string(),
    }
}

/// `startCoworkTurn`: la preparación del turno (persistencia + eventos) y la
/// ejecución completa. Devuelve la sesión actualizada al cerrar el turno.
#[allow(clippy::too_many_arguments)]
pub fn start_cowork_turn(
    server_url: &str,
    auth: &str,
    provider_key: &str,
    reasoning_enabled: bool,
    round_timeout_ms: u64,
    ctx_window: i32,
    active_model: &str,
    global_root: &str,
    sandbox_active: bool,
    session_id: &str,
    prompt: &str,
    permission: &str,
    persist_user: bool,
) -> Result<CoworkSession, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("escribe un mensaje".to_string());
    }
    let store = CoworkStore::new();
    store.start();
    let Some(mut session) = store.get_session(session_id) else {
        return Err("la sesión ya no existe".to_string());
    };

    // Tools y modo: el agente lleva SIEMPRE el lote del lazo nativo.
    let mut tools = super::tools::normalize_tool_list(&session.tools);
    let mut mode = session.mode.trim().to_string();
    if mode.is_empty() {
        session.mode = "chat".to_string();
        mode = "chat".to_string();
    }
    if mode == "agent" {
        tools = super::tools::merge_agent_tool_lists(&[
            &tools,
            &super::tools::native_loop_session_tools()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        ]);
    }
    session.tools = tools.clone();
    let now = cowork_stamp();
    if persist_user && !permission.trim().is_empty() {
        session.permission = permission.trim().to_string();
    }
    session.needs_resume = false;
    if persist_user && mode == "agent" && session.plan_mode {
        // Cada tarea en modo plan vuelve a planificar.
        session.plan_approved = false;
        session.plan_text.clear();
        session.plan_proposal.clear();
        session.plan_expires_at = 0;
    }
    let mut persisted_user: Option<CoworkMessage> = None;
    if persist_user {
        let msg = CoworkMessage {
            id: cowork_id("message"),
            role: "user".to_string(),
            content: prompt.to_string(),
            created_at: now.clone(),
            ..Default::default()
        };
        session.messages.push(msg.clone());
        persisted_user = Some(msg);
    }
    let history = session.messages.clone();
    // R20: la huella del turno se graba antes de persistir.
    let turn_id = cowork_id("turn");
    session.active_turn_id = turn_id.clone();
    // Objetivo pegajoso: petición nueva ≠ «continúa» refresca la semilla.
    let goal_seed = if looks_like_hidden_continue_prompt(prompt) {
        last_user_content(&history[..history.len() - 1.min(history.len())])
    } else {
        goal_seed_for_prompt(prompt)
    };
    if mode == "agent" || session.goal_mode {
        session.goal_mode = true;
        if session.goal_text.trim().is_empty() {
            session.goal_text = goal_seed.clone();
        }
    }
    if !store.with_session_mut(session_id, &mut |s| {
        *s = session.clone();
    }) {
        return Err("la sesión ya no existe".to_string());
    }

    // Bitácora: el turno y el mensaje del usuario entran antes del modelo.
    let data_dir = crate::stores::data_dir().to_string_lossy().to_string();
    append_bitacora_event(
        &data_dir,
        session_id,
        &mut crate::stores::session_bitacora::SessionBitacoraEvent {
            event_type: "turn_start".to_string(),
            turn_id: turn_id.clone(),
            prompt: truncate_runes(prompt, 4000),
            mode: mode.clone(),
            permission: session.permission.clone(),
            ..Default::default()
        },
    );
    if let Some(user) = &persisted_user {
        append_bitacora_event(
            &data_dir,
            session_id,
            &mut bitacora_message_event(&turn_id, user),
        );
    }
    emit_turn_event(
        &TurnContext::with_identity(session_id, &turn_id),
        "cowork:turn-start",
        serde_json::json!({"session_id": session_id, "turn_id": turn_id}),
    );

    // El lazo. El comando Tauri es síncrono: el turno corre aquí y el cierre
    // emite cowork:turn-done antes de devolver la sesión.
    let turn_result = complete_cowork_turn(
        server_url,
        auth,
        provider_key,
        reasoning_enabled,
        round_timeout_ms,
        ctx_window,
        active_model,
        global_root,
        sandbox_active,
        &store,
        &mut session,
        &turn_id,
        prompt,
        &history,
        &tools,
        &mode,
    );
    let err_msg = turn_result.err.clone().unwrap_or_default();

    // Bitácora de cierre + evento cowork:turn-done (el contrato de la UI).
    let stop_reason = if looks_like_canceled_turn(&err_msg) {
        "canceled"
    } else if !err_msg.is_empty() {
        "error"
    } else {
        "ok"
    };
    append_bitacora_event(
        &data_dir,
        session_id,
        &mut crate::stores::session_bitacora::SessionBitacoraEvent {
            event_type: "turn_end".to_string(),
            turn_id: turn_id.clone(),
            stop_reason: stop_reason.to_string(),
            error: err_msg.clone(),
            ..Default::default()
        },
    );
    if looks_like_canceled_turn(&err_msg) {
        let _ = store.with_session_mut(session_id, &mut |s| {
            s.needs_resume = true;
        });
    }
    let _ = store.with_session_mut(session_id, &mut |s| {
        s.active_turn_id.clear();
    });
    emit_turn_event(
        &TurnContext::with_identity(session_id, &turn_id),
        "cowork:turn-done",
        serde_json::json!({"session_id": session_id, "turn_id": turn_id, "error": err_msg}),
    );
    match turn_result.err {
        Some(err) if looks_like_canceled_turn(&err) || !err.is_empty() => Err(err),
        _ => Ok(store.get_session(session_id).unwrap_or(session)),
    }
}

fn looks_like_canceled_turn(err: &str) -> bool {
    let lower = err.to_lowercase();
    lower.contains("detenida") || lower.contains("detenido") || lower.contains("cancelad")
}

/// `completeCoworkTurn`: el lazo (agent) o el chat pelado, y la persistencia
/// de pasos/respuesta en la sesión.
#[allow(clippy::too_many_arguments)]
fn complete_cowork_turn(
    server_url: &str,
    auth: &str,
    provider_key: &str,
    reasoning_enabled: bool,
    round_timeout_ms: u64,
    ctx_window: i32,
    active_model: &str,
    global_root: &str,
    sandbox_active: bool,
    store: &CoworkStore,
    session: &mut CoworkSession,
    turn_id: &str,
    prompt: &str,
    history: &[CoworkMessage],
    tools: &[String],
    mode: &str,
) -> super::core_turn::CoreTurnResult {
    let session_id = session.id.clone();
    let session_root = session.workspace_root.trim().to_string();
    let root = if session_root.is_empty() {
        global_root.to_string()
    } else {
        session_root
    };
    let edits_disabled = false; // el interruptor llega como parámetro del comando (F8-II)
    let mut turn_goal = compose_turn_goal(
        mode,
        session.goal_mode,
        &session.goal_text,
        session.plan_mode,
        session.plan_approved,
        &session.plan_text,
        &session_id,
        turn_id,
        edits_disabled,
    );
    // «Hola!» no es un objetivo pegajoso.
    if turn_goal.goal_mode && turn_goal.goal_text.trim().is_empty() {
        turn_goal.goal_text = goal_seed_for_prompt(prompt);
    }

    let result = if mode == "agent" {
        // El motor del harness del modelo activo (estarus | pi). El lazo siempre
        // es Rust; el motor solo cambia la capa del wire del proveedor.
        let mc = crate::stores::model_config::ModelConfigStore::new();
        mc.start();
        let entry =
            crate::stores::model_config::active_model_config_entry(&mc, provider_key, active_model);
        let harness_engine = crate::stores::model_config::resolve_harness_engine(entry.as_ref())
            .as_str()
            .to_string();
        // Taller: el lazo completo de F8-II.
        super::service::run_agent_turn(
            server_url,
            auth,
            provider_key,
            reasoning_enabled,
            round_timeout_ms,
            ctx_window,
            active_model,
            &root,
            sandbox_active,
            &session_id,
            turn_id,
            prompt,
            history,
            tools,
            &session.permission,
            turn_goal,
            &harness_engine,
        )
    } else {
        // Chat pelado: system prompt de chat + historial user/assistant.
        chat_complete_turn(
            server_url,
            auth,
            reasoning_enabled,
            round_timeout_ms,
            active_model,
            &root,
            &session_id,
            turn_id,
            prompt,
            history,
            ctx_window,
        )
    };
    persist_turn_result(store, session, turn_id, prompt, &result);
    result
}

/// `chat_complete_turn`: la vía sin herramientas del modo Chat
/// (`completeCoworkTurn` rama else del Go).
#[allow(clippy::too_many_arguments)]
fn chat_complete_turn(
    server_url: &str,
    auth: &str,
    reasoning_enabled: bool,
    round_timeout_ms: u64,
    active_model: &str,
    root: &str,
    session_id: &str,
    turn_id: &str,
    _prompt: &str,
    history: &[CoworkMessage],
    ctx_window: i32,
) -> super::core_turn::CoreTurnResult {
    let mut err: Option<String> = None;
    let local = crate::stores::local_ai::LocalAIStore::new();
    local.start();
    if !local.local_chat_ready() {
        err = Some("inicia el motor Estarus o LM Studio antes de conversar".to_string());
    } else if active_model.trim().is_empty() {
        err = Some("selecciona un modelo o sincroniza la cuenta Spark".to_string());
    }
    if let Some(e) = err {
        return super::core_turn::CoreTurnResult {
            err: Some(e),
            ..Default::default()
        };
    }
    let mut messages = vec![estarus_rules::types_chat::ChatMessage {
        role: "system".to_string(),
        content: chat_system_prompt(active_model, root),
        ..Default::default()
    }];
    messages.push(chat_date_reminder_message());
    for message in history {
        if message.role != "user" && message.role != "assistant" {
            continue;
        }
        messages.push(estarus_rules::types_chat::ChatMessage {
            role: message.role.clone(),
            content: message.content.clone(),
            ..Default::default()
        });
    }
    messages = super::compact::compact_agent_messages(&messages, ctx_window);

    let ctx = TurnContext::with_identity(session_id, turn_id);
    let mut provider = crate::agent::provider::CompletionsProvider {
        transport: Box::new(crate::agent::provider::UreqTransport),
        server_url: server_url.trim_end_matches('/').to_string(),
        auth: auth.to_string(),
        provider: "local".to_string(),
        reasoning_enabled,
        round_timeout_ms,
    };
    use super::provider_adapter::ProviderAdapter;
    match provider.complete(&ctx, active_model, &messages, 0.7, 0) {
        Ok(result) => {
            let finalizado = estarus_rules::chat_result::finalize_assistant_text(
                &result.content,
                &result.reasoning,
            );
            let mut out = super::core_turn::CoreTurnResult {
                content: finalizado.content,
                steps: Vec::new(),
                ..Default::default()
            };
            // El Pensó del chat (el Go lo persiste cuando no hay pasos).
            if !finalizado.reasoning.trim().is_empty() {
                out.steps.push(estarus_rules::types::AgentToolStep {
                    name: "thought".to_string(),
                    title: "Pensó".to_string(),
                    content: finalizado.reasoning.trim().to_string(),
                    ..Default::default()
                });
            }
            if out.content.is_empty() && finalizado.reasoning.trim().is_empty() {
                out.err = Some("el motor local devolvió una respuesta vacía".to_string());
            }
            out
        }
        Err(e) => super::core_turn::CoreTurnResult {
            err: Some(e),
            ..Default::default()
        },
    }
}

/// La persistencia del resultado en la sesión (`completeCoworkTurn` cola del
/// Go): pasos como mensajes tool, el Pensó cuando no hay pasos, la respuesta
/// final saneada y el auto-título del primer intercambio.
fn persist_turn_result(
    store: &CoworkStore,
    session: &mut CoworkSession,
    turn_id: &str,
    prompt: &str,
    result: &super::core_turn::CoreTurnResult,
) {
    let data_dir = crate::stores::data_dir().to_string_lossy().to_string();
    let stamp = cowork_stamp();
    let mut persisted = 0usize;
    for step in &result.steps {
        if step.content.trim().is_empty() && step.title.is_empty() {
            continue;
        }
        let msg = CoworkMessage {
            id: cowork_id("tool"),
            role: "tool".to_string(),
            content: step.content.clone(),
            tool_name: Some(step.name.clone()),
            tool_title: Some(if step.title.is_empty() {
                step.name.clone()
            } else {
                step.title.clone()
            }),
            created_at: stamp.clone(),
            ..Default::default()
        };
        session.messages.push(msg.clone());
        append_bitacora_event(
            &data_dir,
            &session.id,
            &mut bitacora_message_event(turn_id, &msg),
        );
        persisted += 1;
    }
    let final_content =
        estarus_rules::chat_spacing::repair_assistant_spacing(result.content.trim());
    if !final_content.is_empty() {
        let already = session
            .messages
            .iter()
            .any(|m| m.role == "assistant" && m.content == final_content);
        if !already {
            let msg = CoworkMessage {
                id: cowork_id("message"),
                role: "assistant".to_string(),
                content: final_content.clone(),
                created_at: stamp.clone(),
                ..Default::default()
            };
            session.messages.push(msg.clone());
            append_bitacora_event(
                &data_dir,
                &session.id,
                &mut bitacora_message_event(turn_id, &msg),
            );
            persisted += 1;
        }
    }
    session.updated_at = cowork_stamp();
    // Auto-título del primer intercambio (el recorte del prompt del Go).
    if session.messages.len() == 2 && session.title == "Nueva conversación" && !session.title_manual
    {
        session.title = truncate_runes(prompt.trim(), 42);
        persisted += 1;
    }
    if persisted > 0 {
        let _ = store.with_session_mut(&session.id, &mut |s| {
            *s = session.clone();
        });
    }
    let _ = store.save_locked();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un APPDATA propio para el test (el store lee el entorno en cada new()).
    struct AppDataGuard {
        old: Option<String>,
        dir: String,
    }

    impl AppDataGuard {
        fn new(tag: &str) -> Self {
            let old = std::env::var("APPDATA").ok();
            let dir = crate::tests_support::temp_dir(tag);
            std::env::set_var("APPDATA", &dir);
            Self { old, dir }
        }
    }

    impl Drop for AppDataGuard {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("APPDATA", v),
                None => std::env::remove_var("APPDATA"),
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn test_turno_persiste_usuario_y_fallo_modelo() {
        let _lock = crate::tests_support::env_lock();
        let _appdata = AppDataGuard::new("cowork_turn");
        let store = CoworkStore::new();
        store.start();
        let now = cowork_stamp();
        let session = CoworkSession {
            id: "session-test-turno".to_string(),
            title: "Nueva conversación".to_string(),
            mode: "agent".to_string(),
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        };
        store.insert_session_front(session.clone()).unwrap();

        // Sin modelo activo, el lazo falla PERO el mensaje del usuario queda
        // persistido, la huella del turno se limpia y el error sube.
        let out = start_cowork_turn(
            "http://motor.test",
            "",
            "local",
            true,
            600_000,
            131072,
            "",
            "",
            false,
            "session-test-turno",
            "crea un html del orbe",
            "project",
            true,
        );
        assert!(out.is_err());
        // Instancia fresca: las memorias de cada store no se comparten.
        let fresh = CoworkStore::new();
        fresh.start();
        let after = fresh.get_session("session-test-turno").unwrap();
        assert_eq!(after.messages.len(), 1);
        assert_eq!(after.messages[0].role, "user");
        assert_eq!(after.messages[0].content, "crea un html del orbe");
        assert!(after.active_turn_id.is_empty());
        // El objetivo pegajoso del agente queda sembrado.
        assert_eq!(after.goal_text, "crea un html del orbe");
    }

    #[test]
    fn test_turno_sin_prompt() {
        let _lock = crate::tests_support::env_lock();
        let _appdata = AppDataGuard::new("cowork_turn_vacio");
        let out = start_cowork_turn(
            "http://motor.test",
            "",
            "local",
            true,
            600_000,
            131072,
            "",
            "",
            false,
            "session-x",
            "   ",
            "project",
            true,
        );
        assert_eq!(out.unwrap_err(), "escribe un mensaje");
    }

    #[test]
    fn test_turno_sesion_desaparecida() {
        let _lock = crate::tests_support::env_lock();
        let _appdata = AppDataGuard::new("cowork_turn_muerta");
        let out = start_cowork_turn(
            "http://motor.test",
            "",
            "local",
            true,
            600_000,
            131072,
            "",
            "",
            false,
            "session-no-esta",
            "hola",
            "project",
            true,
        );
        assert_eq!(out.unwrap_err(), "la sesión ya no existe");
    }
}
