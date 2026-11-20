//! Helpers compartidos del lazo de EstarusCore, port de
//! `Estarus/internal/estarus/agent_harness.go`.
//!
//! El lazo viejo `runAgentToolLoop` se podó en Go; EstarusCore es el único
//! runtime de producción. Aquí van las funciones puras del harness: el
//! presupuesto del turno, el recortado de «Pensó», los frenos de batch
//! truncado y los detectores de cancelación. Las funciones que tocan el `App`
//! (`buildStaticAgentMessages`, `emitToolSteps`, `emitFinalAssistantFor`,
//! `retractStreamedAssistant`) quedan como funciones libres sobre los stores
//! de F3, con el `TurnContext` explícito sustituyendo al `context.Context`.

use std::sync::atomic::{AtomicBool, Ordering};

use estarus_rules::chat_result::{finalize_assistant_text, sanitize_user_facing_assistant_text};
use estarus_rules::loop_helpers::{last_write_path_from_steps, tool_step_quiet_in_ui};
use estarus_rules::natives::{
    normalize_native_tool_name, string_arg, tool_args_json_complete, NATIVE_TOOL_APPLY_PATCH,
    NATIVE_TOOL_CAPTURE_APP, NATIVE_TOOL_CLICK, NATIVE_TOOL_CREATE_FOLDER, NATIVE_TOOL_DELETE_PATH,
    NATIVE_TOOL_DRAG, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_MOVE_MOUSE, NATIVE_TOOL_OPEN_PATH, NATIVE_TOOL_PRESS_KEY,
    NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL, NATIVE_TOOL_SCREENSHOT,
    NATIVE_TOOL_SCROLL, NATIVE_TOOL_TYPE_TEXT, NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::partial::edit_hint_from_file;
use estarus_rules::runtime_helpers::extract_path_from_tool_content;
use estarus_rules::turn_intent::prior_tool_context_from_history;
use estarus_rules::types::AgentToolStep;
use estarus_rules::types_chat::{
    ChatContentPart, ChatImageURL, ChatMessage, ChatToolCall, CoworkMessage,
};

use super::approval::tool_approval_title;
use super::native_tools::{
    bool_arg, parse_tool_args_map, resolve_tool_file_path, tool_file_path_arg,
};
use super::partial_write::{append_build_followup, continue_marker_from_disk};
use super::prompt::{with_spanish_turn_hint, TALLER_RECENCY_CLOSE};
use super::tool_steps::format_tool_steps_for_prompt;
use super::turn_context::emit_turn_event;
use super::TurnContext;

/// `maxThoughtStepsPerTurn`: tope de «Pensó» por turno.
pub const MAX_THOUGHT_STEPS_PER_TURN: usize = 8;
/// `maxThoughtRunes`: recorte del cuerpo de un «Pensó».
pub const MAX_THOUGHT_RUNES: usize = 900;

/// `agentTurnTimeout`: presupuesto del turno entero (0 = solo cancelación,
/// como LocalStudio; sin reloj de pared sobre el lazo).
pub const AGENT_TURN_TIMEOUT_MS: u64 = 0;
/// `chatCompletionRoundTimeout`: 10 min por petición (el proxy de LocalStudio).
pub const CHAT_COMPLETION_ROUND_TIMEOUT_MS: u64 = 600_000;

/// `normalizeIncomingToolCalls`: nombre pelado (vacíos fuera), ID sintético,
/// tipo «function», nombre normalizado, args `{}` y re-indexado.
pub fn normalize_incoming_tool_calls(calls: Vec<ChatToolCall>) -> Vec<ChatToolCall> {
    let mut out = Vec::with_capacity(calls.len());
    for (index, mut call) in calls.into_iter().enumerate() {
        let name = call.function.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        if call.id.trim().is_empty() {
            call.id = estarus_rules::tool_parse::new_tool_call_id(index as i32);
        }
        if call.call_type.trim().is_empty() {
            call.call_type = "function".to_string();
        }
        call.function.name = normalize_native_tool_name(&name);
        if call.function.arguments.trim().is_empty() {
            call.function.arguments = "{}".to_string();
        }
        call.index = index as i32;
        out.push(call);
    }
    out
}

/// `toolBatchTruncated`: solo `finish_reason=length` rechaza el lote entero;
/// y si el proveedor omitió el motivo pero hay JSON de escritura incompleto.
pub fn tool_batch_truncated(finish_reason: &str, calls: &[ChatToolCall]) -> bool {
    if finish_reason.trim().eq_ignore_ascii_case("length") {
        return true;
    }
    for call in calls {
        let name = normalize_native_tool_name(&call.function.name);
        if name != NATIVE_TOOL_WRITE_FILE
            && name != NATIVE_TOOL_EDIT_FILE
            && name != NATIVE_TOOL_APPLY_PATCH
        {
            continue;
        }
        if !tool_args_json_complete(&call.function.arguments) {
            return true;
        }
    }
    false
}

/// `failTruncatedToolCall`: el paso de reintento con el marcador vivo.
pub fn fail_truncated_tool_call(name: &str, path: &str) -> AgentToolStep {
    let name = normalize_native_tool_name(name);
    let mut title = tool_approval_title(&name);
    if title.is_empty() || title == name {
        title = "Herramienta".to_string();
    }
    let marker = continue_marker_from_disk(path);
    let content = format!(
        "Continúa el archivo. No te detengas y no expliques esto al usuario. \
Llama apply_patch ahora: old_string SOLO «{marker}», \
new_string UN trozo pequeño (unas 20 líneas) y el mismo marcador otra vez al final."
    );
    AgentToolStep {
        name,
        title,
        content: append_build_followup(&content, path),
        ..Default::default()
    }
}

/// `continueFileBuildNudge`: el empujón cuando el archivo aún cojea.
pub fn continue_file_build_nudge(steps: &[AgentToolStep]) -> String {
    let path = last_write_path_from_steps(steps);
    let mut msg = "El archivo aún no está terminado. No escribas un mensaje final. No menciones límites de tokens. Llama apply_patch ahora con old_string y new_string (o hunks[]). Nunca llames la herramienta solo con path.".to_string();
    if !path.is_empty() {
        msg += &format!(" Archivo: {path}.");
        let hint = edit_hint_from_file(&path);
        if !hint.is_empty() {
            msg += "\n";
            msg += &hint;
        }
    }
    msg
}

/// `looksLikeCanceledTurn`: ¿el error es una cancelación de turno?
pub fn looks_like_canceled_turn(err: &str) -> bool {
    if err.is_empty() {
        return false;
    }
    let c = err.to_lowercase();
    c.contains("generación detenida")
        || c.contains("context canceled")
        || c.contains("context cancelled")
}

/// `looksLikeCancelRecap`: ¿el recap final es el de turno cancelado?
pub fn looks_like_cancel_recap(text: &str) -> bool {
    text.trim()
        .to_lowercase()
        .starts_with("cancelado. el trabajo no se terminó")
}

/// `countThoughtSteps`: cuántos «Pensó» hay en los pasos.
pub fn count_thought_steps(steps: &[AgentToolStep]) -> usize {
    steps
        .iter()
        .filter(|s| s.name.trim().eq_ignore_ascii_case("thought"))
        .count()
}

/// `clipThoughtText`: deja el «Pensó» limpio y recortado, o vacío si no pinta.
pub fn clip_thought_text(text: &str) -> String {
    let text = estarus_rules::chat_result::strip_think_tags(text.trim());
    if text.is_empty() {
        return String::new();
    }
    let text = strip_thought_garbage(&text);
    if text.is_empty() {
        return String::new();
    }
    let lower = text.to_lowercase();
    if lower.starts_with("generando")
        || lower.starts_with("reintentando")
        || lower.starts_with("pensando")
        || lower.starts_with("el modelo está trabajando")
    {
        return String::new();
    }
    let runes: Vec<char> = text.chars().collect();
    if runes.len() < 4 {
        return String::new();
    }
    if runes.len() > MAX_THOUGHT_RUNES {
        return format!("{}…", runes[..MAX_THOUGHT_RUNES].iter().collect::<String>());
    }
    text
}

/// `emitThoughtToSteps`: añade o fusiona el «Pensó» con el anterior.
pub fn emit_thought_to_steps(steps: &mut Vec<AgentToolStep>, text: &str) {
    let text = clip_thought_text(text);
    if text.is_empty() {
        return;
    }
    if let Some(last) = steps.last() {
        if last.name == "thought" {
            let prev = last.content.trim().to_string();
            if text == prev || text.starts_with(&prev) || prev.starts_with(&text) {
                if let Some(last_mut) = steps.last_mut() {
                    last_mut.content = text;
                }
                return;
            }
        }
    }
    if count_thought_steps(steps) >= MAX_THOUGHT_STEPS_PER_TURN {
        return;
    }
    steps.push(AgentToolStep {
        name: "thought".to_string(),
        title: "Pensó".to_string(),
        content: text,
        ..Default::default()
    });
}

// --- limpiador de chatarra del «Pensó» (el embudo completo) ---

fn thought_garbage_prefix_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"^([\p{L}][\p{L}\p{N}_-]{1,11}):[ \t]+(\S)").unwrap())
}

fn thought_label_whitelist() -> &'static [&'static str] {
    &[
        "nota",
        "aviso",
        "recordatorio",
        "ojo",
        "cuidado",
        "plan",
        "objetivo",
        "tarea",
        "pasos",
        "decision",
        "opcion",
        "estado",
        "causa",
        "problema",
        "contexto",
        "primero",
        "ahora",
        "entonces",
        "actualmente",
        "antes",
        "despues",
        "bien",
        "vale",
        "siguiente",
        "luego",
        "note",
        "next",
        "step",
        "state",
        "summary",
    ]
}

fn thought_pegged_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"^([a-záéíóúñ]{2,12})([A-Z][a-z].*)$").unwrap())
}

fn thought_pegged_whitelist() -> &'static [&'static str] {
    &["git", "web", "app", "css", "html", "json", "api", "csv"]
}

fn strip_thought_garbage_prefix(text: &str) -> String {
    let Some(caps) = thought_garbage_prefix_re().captures(text) else {
        return text.to_string();
    };
    let word = fold_fold_word(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
    if thought_label_whitelist().contains(&word.as_str()) {
        return text.to_string();
    }
    // El prefijo es m[0] menos el primer carácter de la frase (m[2]).
    let full = caps.get(0).map(|m| m.as_str()).unwrap_or(text);
    let frase = caps.get(2).map(|m| m.as_str()).unwrap_or("");
    let cut = full.len() - frase.len();
    text[cut..].to_string()
}

fn strip_thought_pegged_garbage(text: &str) -> String {
    let Some(caps) = thought_pegged_re().captures(text) else {
        return text.to_string();
    };
    let folded = fold_fold_word(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
    if thought_label_whitelist().contains(&folded.as_str())
        || thought_pegged_whitelist().contains(&folded.as_str())
    {
        return text.to_string();
    }
    let rest = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
    if !rest.contains(' ') {
        return text.to_string(); // «dringDone.» sin frase: no tocamos
    }
    rest
}

fn strip_thought_garbage_first_line(text: &str) -> String {
    let Some((first, rest)) = text.split_once('\n') else {
        return text.to_string();
    };
    let first = first.trim();
    if first.is_empty() || first.chars().count() > 12 {
        return text.to_string();
    }
    if first.contains([' ', '\t', '«', '»', '"', '\'']) {
        return text.to_string();
    }
    if !first.chars().all(|c| c.is_alphabetic() || c.is_numeric()) {
        return text.to_string();
    }
    let word = fold_fold_word(first);
    if thought_label_whitelist().contains(&word.as_str())
        || thought_pegged_whitelist().contains(&word.as_str())
    {
        return text.to_string();
    }
    if rest.split_whitespace().count() < 3 {
        return text.to_string();
    }
    rest.trim().to_string()
}

fn thought_is_tag_fragment(text: &str) -> bool {
    if !text.contains('<') || !text.contains('>') {
        return false;
    }
    if text.contains(' ') || text.contains("<!") || text.contains("<!--") {
        return false;
    }
    if text.chars().count() > 40 {
        return false;
    }
    text.chars().all(|c| (c as u32) < 128)
}

fn strip_thought_garbage(text: &str) -> String {
    let mut text = strip_thought_garbage_prefix(text);
    text = strip_thought_pegged_garbage(&text);
    text = strip_thought_garbage_first_line(&text);
    if thought_is_tag_fragment(&text) {
        return String::new();
    }
    text
}

/// `foldFoldWord`: minúsculas sin tildes, para comparar con la lista blanca.
fn fold_fold_word(s: &str) -> String {
    s.to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace('ú', "u")
        .replace('ñ', "n")
}

/// `looksLikeToolsUnsupported`: ¿el proveedor dijo que no admite tools?
pub fn looks_like_tools_unsupported(err: &str) -> bool {
    if err.is_empty() {
        return false;
    }
    let lower = err.to_lowercase();
    lower.contains("tool")
        && (lower.contains("not support")
            || lower.contains("unsupported")
            || lower.contains("does not have")
            || lower.contains("no tools")
            || lower.contains("function calling"))
}

// --- funciones con el App: quedan libres sobre el TurnContext + stores ---

/// `buildStaticAgentMessages`: el system plegado (reglas + pie + extras) y la
/// historia filtrada. El `App` de Go se descompone en los datos que ya traen
/// los stores de F3: las skills, el interruptor de computer use, las
/// instrucciones del usuario y el pie de sesión ya montado.
#[allow(clippy::too_many_arguments)]
pub fn build_static_agent_messages(
    prompt: &str,
    history: &[CoworkMessage],
    pre_steps: &[AgentToolStep],
    session_footer: &str,
    skills_block: &str,
    computer_use_on: bool,
    instructions_block: &str,
) -> Vec<ChatMessage> {
    let mut sys = super::prompt::taller_rules_document();
    sys.push_str("\n\n");
    sys.push_str(session_footer);
    if !skills_block.is_empty() {
        sys.push_str("\n\n");
        sys.push_str(skills_block);
    }
    if computer_use_on {
        sys.push_str("\n\n");
        sys.push_str(&super::tools::computer_use_prompt_block());
    }
    let mut messages = vec![ChatMessage {
        role: "system".to_string(),
        content: sys,
        ..Default::default()
    }];
    // El contexto previo se pliega en el único system (nunca más de un system).
    let mut extras: Vec<String> = Vec::new();
    if !pre_steps.is_empty() {
        extras.push(format!(
            "Contexto ya obtenido antes del turno:\n{}",
            format_tool_steps_for_prompt(pre_steps)
        ));
    }
    let prior = prior_tool_context_from_history(history);
    if !prior.is_empty() {
        extras.push(prior);
    }
    if !extras.is_empty() {
        messages[0].content = format!("{}\n\n{}", messages[0].content, extras.join("\n\n"));
    }
    if !instructions_block.is_empty() {
        messages[0].content = format!("{}\n\n{}", messages[0].content, instructions_block);
    }
    messages[0].content = format!("{}\n\n{}", messages[0].content, TALLER_RECENCY_CLOSE);
    for message in history {
        if message.role != "user" && message.role != "assistant" {
            continue;
        }
        messages.push(ChatMessage {
            role: message.role.clone(),
            content: message.content.clone(),
            ..Default::default()
        });
    }
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: with_spanish_turn_hint(prompt),
        ..Default::default()
    });
    let messages = apply_vision_to_messages(&messages, prompt);
    super::messages_normalize::normalize_chat_messages_for_provider(&messages)
}

/// `retractStreamedAssistant`: borra del chat en vivo el trozo de narrativa
/// que el motor iba soltando cuando el turno se canceló.
pub fn retract_streamed_assistant(ctx: &TurnContext) {
    emit_turn_event(
        ctx,
        "ai:chat-delta",
        serde_json::json!({"delta": "", "replace": true}),
    );
}

/// `emitToolSteps`: publica los pasos en la UI y en el journal. Las capturas
/// viajan también al frontend. La persistencia en vivo la hace
/// `persist_cowork_live_tool` sobre el store de F3.
pub fn emit_tool_steps(
    ctx: &TurnContext,
    steps: &[AgentToolStep],
    budget: &super::search_budget::SearchTurnBudget,
) {
    if steps.is_empty() {
        return;
    }
    let has_ui = super::turn_context::can_emit_events();
    for step in steps {
        budget.note_successful_file_mutation_from(step);
        if !has_ui || tool_step_quiet_in_ui(step) {
            continue;
        }
        let p = extract_path_from_tool_content(&step.content);
        if !p.is_empty() {
            // R40: el journal tocado es el de la sesión del turno que emite.
            crate::stores::turn_journal::touch_turn_journal_file_for(
                &ctx.identity.session_id,
                &ctx.identity.turn_id,
                &p,
            );
        }
        if normalize_native_tool_name(&step.name) != "thought" {
            emit_chat_status(ctx, &step.title);
        }
        let mut preview = step.preview.clone().unwrap_or_default().trim().to_string();
        if preview.is_empty() {
            preview = tool_preview(ctx, &step.name, "", step);
        }
        let mut payload = serde_json::json!({
            "name": step.name,
            "title": step.title,
            "content": step.content,
            "details": step.details,
            "preview": preview,
        });
        if !step.images.is_empty() {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("images".into(), serde_json::json!(step.images));
            }
        }
        emit_turn_event(ctx, "ai:tool-step", payload);
    }
}

/// `persistableToolMessage`: el mensaje de herramienta que sobrevive en el
/// historial, o `None` si el paso no pinta (chatarra del Pensó, paso callado).
pub fn persistable_tool_message(step: &AgentToolStep, now: &str) -> Option<CoworkMessage> {
    if normalize_native_tool_name(&step.name) == "thought" {
        let content = clip_thought_text(&step.content);
        if content.is_empty() {
            return None;
        }
        return Some(CoworkMessage {
            id: crate::stores::cowork::cowork_id("tool"),
            role: "tool".to_string(),
            content,
            tool_name: Some("thought".to_string()),
            tool_title: Some("Pensó".to_string()),
            created_at: now.to_string(),
            ..Default::default()
        });
    }
    if tool_step_quiet_in_ui(step) {
        return None;
    }
    let mut details = step.details.clone();
    if let Some(d) = &details {
        if d.len() > 512_000 {
            details = Some(format!("{}\n…", &d[..512_000]));
        }
    }
    let mut preview = step.preview.clone().unwrap_or_default().trim().to_string();
    if preview.chars().count() > 240 {
        preview = crate::stores::truncate_runes(&preview, 240);
    }
    Some(CoworkMessage {
        id: crate::stores::cowork::cowork_id("tool"),
        role: "tool".to_string(),
        content: step.content.clone(),
        reasoning: None,
        details,
        preview: Some(preview),
        tool_name: Some(step.name.clone()),
        tool_title: Some(step.title.clone()),
        images: persistable_step_images(&step.images),
        created_at: now.to_string(),
    })
}

/// `persistableStepImages`: máximo 2 capturas, descartando data URLs >8 MB.
pub fn persistable_step_images(images: &[String]) -> Vec<String> {
    images
        .iter()
        .filter(|img| img.len() <= 8_000_000)
        .take(2)
        .cloned()
        .collect()
}

/// `persistCoworkLiveToolFor`: el paso en vivo al historial de la sesión, sin
/// duplicados (patrón de `with_session_mut`).
pub fn persist_cowork_live_tool_for(
    store: &crate::stores::cowork::CoworkStore,
    session_id: &str,
    step: &AgentToolStep,
) {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return;
    }
    let now = crate::stores::cowork::cowork_stamp();
    let Some(msg) = persistable_tool_message(step, &now) else {
        return;
    };
    store.with_session_mut(session_id, &mut |session| {
        if cowork_message_already_stored(&session.messages, &msg) {
            return;
        }
        session.messages.push(msg.clone());
    });
}

/// `persistCoworkLiveAssistantFor`: el recap en vivo (sin duplicados, el
/// recap de cancelación no entra).
pub fn persist_cowork_live_assistant_for(
    store: &crate::stores::cowork::CoworkStore,
    session_id: &str,
    content: &str,
) {
    let content = sanitize_user_facing_assistant_text(
        &estarus_rules::chat_spacing::repair_assistant_spacing(content),
    );
    if content.is_empty() || looks_like_cancel_recap(&content) {
        return;
    }
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return;
    }
    let now = crate::stores::cowork::cowork_stamp();
    store.with_session_mut(session_id, &mut |session| {
        if session_has_assistant_content(&session.messages, &content) {
            return;
        }
        session.messages.push(CoworkMessage {
            id: crate::stores::cowork::cowork_id("message"),
            role: "assistant".to_string(),
            content: content.clone(),
            created_at: now.clone(),
            ..Default::default()
        });
    });
}

fn cowork_message_already_stored(msgs: &[CoworkMessage], msg: &CoworkMessage) -> bool {
    msgs.iter().any(|m| {
        m.role == msg.role && m.content.trim() == msg.content.trim() && m.tool_name == msg.tool_name
    })
}

fn session_has_assistant_content(msgs: &[CoworkMessage], content: &str) -> bool {
    let want = content.trim();
    if want.is_empty() {
        return false;
    }
    msgs.iter()
        .any(|m| m.role == "assistant" && m.content.trim() == want)
}

/// `emitChatStatus`.
pub fn emit_chat_status(ctx: &TurnContext, message: &str) {
    if message.trim().is_empty() {
        return;
    }
    emit_turn_event(
        ctx,
        "ai:chat-status",
        serde_json::json!({"message": message}),
    );
}

/// `emitFinalAssistantFor`: el recap final saneado, persistido y emitido.
/// La persistencia la hace el caller sobre el `CoworkStore` (F8); aquí el
/// texto final listo.
pub fn emit_final_assistant_text(content: &str, reasoning: &str, is_inspect: bool) -> String {
    let final_result = finalize_assistant_text(content, reasoning);
    let mut final_content = sanitize_user_facing_assistant_text(&final_result.content);
    if final_content.is_empty() && is_inspect {
        final_content = "No pude generar una valoración fiable del archivo. La lectura terminó, pero la respuesta del modelo fue descartada por seguridad.".to_string();
    }
    final_content
}

/// `toolPreview`: el resumen visible de una herramienta, con la raíz del
/// turno para resolver rutas (R35).
pub fn tool_preview(
    ctx: &TurnContext,
    name: &str,
    args_json: &str,
    step: &AgentToolStep,
) -> String {
    let args = parse_tool_args_map(args_json);
    match normalize_native_tool_name(name).as_str() {
        NATIVE_TOOL_RUN_POWERSHELL
        | NATIVE_TOOL_RUN_CMD
        | super::tools::TOOL_SHELL_POWERSHELL
        | super::tools::TOOL_SHELL_CMD => {
            let cmd = string_arg(&args, &["command", "comando", "cmd", "script"]);
            let cmd = cmd.replace('\n', " ");
            let cmd = cmd.trim();
            let runes: Vec<char> = cmd.chars().collect();
            if runes.len() > 160 {
                return format!("{}…", runes[..160].iter().collect::<String>());
            }
            return cmd.to_string();
        }
        NATIVE_TOOL_GREP | NATIVE_TOOL_FIND => {
            let pat = string_arg(&args, &["pattern", "query", "q", "glob"]);
            let path = string_arg(&args, &["path", "ruta", "dir"]);
            if !path.is_empty() {
                let base = std::path::Path::new(&path)
                    .file_name()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default();
                return format!("{pat} @ {base}");
            }
            return pat;
        }
        NATIVE_TOOL_READ_FILE
        | NATIVE_TOOL_WRITE_FILE
        | NATIVE_TOOL_EDIT_FILE
        | NATIVE_TOOL_APPLY_PATCH
        | NATIVE_TOOL_OPEN_PATH
        | NATIVE_TOOL_LIST_DIR
        | NATIVE_TOOL_DELETE_PATH
        | NATIVE_TOOL_CREATE_FOLDER => {
            let mut p = resolve_tool_file_path(ctx, &args, "");
            if p.is_empty() {
                p = tool_file_path_arg(ctx, &args);
            }
            if !p.is_empty() {
                return std::path::Path::new(&p)
                    .file_name()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
        }
        NATIVE_TOOL_SCREENSHOT => return "Pantalla completa".to_string(),
        NATIVE_TOOL_CAPTURE_APP => {
            let t = string_arg(&args, &["title"]);
            if !t.is_empty() {
                return crate::stores::truncate_runes(&t, 60);
            }
            let w = string_arg(&args, &["window", "id"]);
            if !w.is_empty() {
                return format!("Ventana {w}");
            }
            return "Ventana enfocada".to_string();
        }
        NATIVE_TOOL_MOVE_MOUSE => {
            let c = format_coord_preview(&args);
            if !c.is_empty() {
                return c;
            }
        }
        NATIVE_TOOL_CLICK => {
            let mut button = string_arg(&args, &["button", "boton"]);
            if button.is_empty() {
                button = "left".to_string();
            }
            let mut kind = kind_of(button.as_str()).to_string();
            if bool_arg(&args, &["double", "double_click"]) {
                kind = format!("doble {kind}");
            }
            let c = format_coord_preview(&args);
            return if c.is_empty() {
                format!("Click {kind}")
            } else {
                format!("Click {kind} en {c}")
            };
        }
        NATIVE_TOOL_DRAG => {
            if let (Some(f), Some(t)) = (coord_arg(&args, "from"), coord_arg(&args, "to")) {
                return format!("({}, {}) → ({}, {})", f[0], f[1], t[0], t[1]);
            }
        }
        NATIVE_TOOL_SCROLL => {
            return format!("Scroll {}", string_arg(&args, &["direction", "dir"]));
        }
        NATIVE_TOOL_TYPE_TEXT => {
            let t = string_arg(&args, &["text", "texto"]);
            if !t.is_empty() {
                return crate::stores::truncate_runes(&t, 60);
            }
        }
        NATIVE_TOOL_PRESS_KEY => {
            let k = string_arg(&args, &["key", "tecla"]);
            if !k.is_empty() {
                return k;
            }
        }
        _ => {}
    }
    if !step.title.is_empty() {
        return step.title.clone();
    }
    name.to_string()
}

fn kind_of(button: &str) -> &'static str {
    match button {
        "right" => "dcho",
        "middle" => "central",
        _ => "izq",
    }
}

fn coord_arg(args: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<[i64; 2]> {
    let raw = args.get(key)?;
    let arr = raw.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let x = to_i64(&arr[0])?;
    let y = to_i64(&arr[1])?;
    if x >= 0 && y >= 0 {
        Some([x, y])
    } else {
        None
    }
}

fn to_i64(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn format_coord_preview(args: &serde_json::Map<String, serde_json::Value>) -> String {
    let x = int_arg_preview(args, "x");
    let y = int_arg_preview(args, "y");
    if let (Some(x), Some(y)) = (x, y) {
        if x >= 0 && y >= 0 {
            return format!("({x}, {y})");
        }
    }
    String::new()
}

fn int_arg_preview(args: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<i64> {
    args.get(key)
        .or_else(|| args.get(&key.to_uppercase()))
        .and_then(to_i64)
}

/// `applyVisionToMessages`: adjunta las imágenes del prompt al último user.
pub fn apply_vision_to_messages(messages: &[ChatMessage], prompt: &str) -> Vec<ChatMessage> {
    let paths = extract_attached_image_paths(prompt);
    if paths.is_empty() || messages.is_empty() {
        return messages.to_vec();
    }
    let mut out = messages.to_vec();
    let idx = out.iter().rposition(|m| m.role == "user");
    let Some(idx) = idx else {
        return out;
    };
    let mut text = out[idx].text_content();
    if text.trim().is_empty() {
        text = prompt.trim().to_string();
    }
    let mut parts = vec![ChatContentPart {
        part_type: "text".to_string(),
        text: Some(text),
        image_url: None,
    }];
    let mut attached = 0;
    for path in paths {
        match vision_data_url(&path) {
            Some(url) => {
                parts.push(ChatContentPart {
                    part_type: "image_url".to_string(),
                    text: None,
                    image_url: Some(ChatImageURL { url }),
                });
                attached += 1;
            }
            None => {
                if let Some(first) = parts[0].text.as_mut() {
                    first.push_str(&format!("\n(No pude leer la imagen adjunta: {path})"));
                }
            }
        }
    }
    if attached == 0 {
        return out;
    }
    out[idx].parts = parts;
    out
}

const MAX_VISION_IMAGE_BYTES: u64 = 4 << 20;

fn extract_attached_image_paths(prompt: &str) -> Vec<String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Vec::new();
    }
    static ADJUNTO: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let adjunto =
        ADJUNTO.get_or_init(|| regex::Regex::new(r"(?is)\[Contexto adjunto\]\s*(.*)$").unwrap());
    let src = adjunto
        .captures(prompt)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .unwrap_or(prompt);
    static WIN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static POSIX_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let win = WIN_RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)[A-Za-z]:\\[^\s\n"'<>]+?\.(?:png|jpe?g|gif|webp|bmp)"#).unwrap()
    });
    let posix = POSIX_RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)(?:/[^\s\n"'<>]+?\.(?:png|jpe?g|gif|webp|bmp))"#).unwrap()
    });
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut add = |p: &str| {
        let mut p = p.trim().trim_matches('"').trim_matches('\'').to_string();
        p = p.trim_end_matches(')').to_string();
        if p.is_empty() || seen.iter().any(|s| s.eq_ignore_ascii_case(&p)) {
            return;
        }
        if !looks_like_image_path(&p) {
            return;
        }
        seen.push(p.clone());
        out.push(p);
    };
    for m in win.find_iter(src).take(8) {
        add(m.as_str());
    }
    for m in posix.find_iter(src).take(8) {
        add(m.as_str());
    }
    out
}

fn looks_like_image_path(path: &str) -> bool {
    matches!(
        std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase()),
        Some(e) if matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
    )
}

fn vision_data_url(path: &str) -> Option<String> {
    let path = path.trim();
    let path = std::path::Path::new(path);
    let info = std::fs::metadata(path).ok()?;
    if info.is_dir() || info.len() == 0 || info.len() > MAX_VISION_IMAGE_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let mime = match detect_content_type(&data) {
        Some(m) => m,
        None => match std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
        {
            Some(e) if e == "png" => "image/png".to_string(),
            Some(e) if e == "jpg" || e == "jpeg" => "image/jpeg".to_string(),
            Some(e) if e == "gif" => "image/gif".to_string(),
            Some(e) if e == "webp" => "image/webp".to_string(),
            Some(e) if e == "bmp" => "image/bmp".to_string(),
            _ => return None,
        },
    };
    Some(format!("data:{mime};base64,{}", base64_encode(&data)))
}

fn detect_content_type(data: &[u8]) -> Option<String> {
    // Los magic numbers que usa http.DetectContentType para las imágenes.
    if data.len() >= 8 && &data[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("image/png".to_string());
    }
    if data.len() >= 3 && &data[..3] == b"\xff\xd8\xff" {
        return Some("image/jpeg".to_string());
    }
    if data.len() >= 6 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a") {
        return Some("image/gif".to_string());
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("image/webp".to_string());
    }
    if data.len() >= 2 && &data[..2] == b"BM" {
        return Some("image/bmp".to_string());
    }
    None
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 2 < data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    match data.len() - i {
        1 => {
            let n = (data[i] as u32) << 16;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push_str("==");
        }
        2 => {
            let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(T[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// `waitAgentRetry`: el respiro entre reintentos (700 ms, respetando la
/// cancelación del turno).
pub fn wait_agent_retry(cancelled: &Option<std::sync::Arc<AtomicBool>>) {
    let start = std::time::Instant::now();
    let delay = std::time::Duration::from_millis(700);
    while start.elapsed() < delay {
        if let Some(flag) = cancelled {
            if flag.load(Ordering::SeqCst) {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: &str) -> ChatToolCall {
        ChatToolCall {
            id: "c".into(),
            call_type: "function".into(),
            index: 0,
            function: estarus_rules::types_chat::ChatToolCallFunction {
                name: name.into(),
                arguments: args.into(),
            },
        }
    }

    #[test]
    fn test_tool_batch_truncated() {
        let incomplete = call(
            NATIVE_TOOL_EDIT_FILE,
            r#"{"path":"x","old_string":"</body>","new_string":"<audio"#,
        );
        assert!(tool_batch_truncated("", &[incomplete]));
        assert!(tool_batch_truncated("length", &[]));
        let ok = call(NATIVE_TOOL_WRITE_FILE, r#"{"path":"x","content":"hola"}"#);
        assert!(!tool_batch_truncated("tool_calls", &[ok]));
    }

    #[test]
    fn test_fail_truncated_uses_continue_marker_from_disk() {
        let dir = crate::tests_support::temp_dir("harness_marker");
        let path = format!("{dir}\\p.html");
        std::fs::write(&path, "<html><!-- ESTARUS_CONTINUE --></html>").unwrap();
        let step = fail_truncated_tool_call(NATIVE_TOOL_APPLY_PATCH, &path);
        assert!(step.content.contains("<!-- ESTARUS_CONTINUE -->"));
        assert!(!step.content.contains("<!--SCENE-->"));
        assert!(tool_step_quiet_in_ui(&step));
    }

    #[test]
    fn test_clip_thought_text_drops_status_lines() {
        assert_eq!(clip_thought_text("Generando…"), "");
        assert_eq!(clip_thought_text("Reintentando…"), "");
        assert_eq!(
            clip_thought_text("  Voy a crear el esqueleto de la pagoda.  "),
            "Voy a crear el esqueleto de la pagoda."
        );
        assert_eq!(clip_thought_text("it."), "");
    }

    #[test]
    fn test_clip_thought_text_strips_garbage_prefixes() {
        let cases = [
            (
                "zai: I need to generate a CSV with 200 random points.",
                "I need to generate a CSV with 200 random points.",
            ),
            (
                "Tramo: markup listo. Ahora el script, en hunks.",
                "markup listo. Ahora el script, en hunks.",
            ),
            (
                "ession: First, check the existing file? The task says there's an existing x",
                "First, check the existing file? The task says there's an existing x",
            ),
            (
                "Chips: Let me check the existing file.",
                "Let me check the existing file.",
            ),
            (
                "ponente: Let me build the CSS first.",
                "Let me build the CSS first.",
            ),
            (
                "redacted: Now the sidebar markup.",
                "Now the sidebar markup.",
            ),
            (
                "case: Let me check the existing file first.",
                "Let me check the existing file first.",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(clip_thought_text(input), want, "in={input}");
        }
        for legit in [
            "Nota: el marcador sigue en el bloque.",
            "Plan: CSS primero, JS después.",
            "Primero: la estructura, luego el script.",
            "Ahora: toca el motor de animación.",
            "Note: two CONTINUE markers present.",
        ] {
            assert_eq!(clip_thought_text(legit), legit, "legit {legit}");
        }
        assert_eq!(
            clip_thought_text("Voy a cerrar el hunk."),
            "Voy a cerrar el hunk."
        );
    }

    #[test]
    fn test_clip_thought_text_strips_garbage_shapes_round2() {
        let cases = [
            ("pollyNow the body markup.", "Now the body markup."),
            ("qlson\nContinuar con el CSS.", "Continuar con el CSS."),
            ("></function>", ""),
            ("</div>", ""),
        ];
        for (input, want) in cases {
            assert_eq!(clip_thought_text(input), want, "in={input}");
        }
        for legit in [
            "gitHub Actions corre el test otra vez.",
            "macOS guarda la caché en otro lado.",
            "cssStyles heredan del bloque.",
            "Nota: falta el keyframe final.",
            "Siguiente: el script del canvas.",
        ] {
            assert_eq!(clip_thought_text(legit), legit, "legit {legit}");
        }
        assert_eq!(
            clip_thought_text("Continuar con el CSS.\nY luego el script."),
            "Continuar con el CSS.\nY luego el script."
        );
        assert_eq!(
            clip_thought_text("Nota:\nHay tres CONTINUE en el archivo."),
            "Nota:\nHay tres CONTINUE en el archivo."
        );
    }

    #[test]
    fn test_clip_thought_text_caps_code_dump() {
        let big = "x".repeat(1200);
        let got = clip_thought_text(&big);
        assert_eq!(got.chars().count(), MAX_THOUGHT_RUNES + 1); // + la elipsis
        assert!(got.ends_with('…'));
    }

    #[test]
    fn test_looks_like_canceled_turn() {
        assert!(looks_like_canceled_turn("generación detenida"));
        assert!(looks_like_canceled_turn("context canceled"));
        assert!(!looks_like_canceled_turn("Selecciona un modelo"));
        assert!(looks_like_cancel_recap(
            "Cancelado. El trabajo no se terminó.\n\nHasta aquí:\n• Leer archivo"
        ));
    }

    #[test]
    fn test_thought_only_cap() {
        let mut steps = Vec::new();
        for i in 0..20 {
            emit_thought_to_steps(
                &mut steps,
                &format!("Voy a aplicar el parche número {i} ahora mismo."),
            );
        }
        assert!(count_thought_steps(&steps) <= MAX_THOUGHT_STEPS_PER_TURN);
    }

    #[test]
    fn test_looks_like_tools_unsupported() {
        assert!(looks_like_tools_unsupported("tools not supported"));
        assert!(looks_like_tools_unsupported(
            "this model does not have tools"
        ));
        assert!(looks_like_tools_unsupported("no tools available"));
        assert!(looks_like_tools_unsupported(
            "function calling not supported by tool model"
        ));
        assert!(!looks_like_tools_unsupported(""));
        assert!(!looks_like_tools_unsupported("hola"));
        // Sin la palabra «tool» en el mensaje, Go no lo detecta: paridad.
        assert!(!looks_like_tools_unsupported(
            "does not have function calling"
        ));
    }

    #[test]
    fn test_extract_attached_image_paths() {
        let prompt = "qué hay en la foto\n\n[Contexto adjunto]\n- Archivo: C:\\Users\\me\\Desktop\\pagoda.png (tipo: image)";
        let got = extract_attached_image_paths(prompt);
        assert_eq!(got.len(), 1);
        assert!(got[0].to_lowercase().ends_with("pagoda.png"));
    }

    #[test]
    fn test_apply_vision_to_messages_sends_image_parts() {
        let dir = crate::tests_support::temp_dir("harness_vision");
        let path = format!("{dir}\\dot.png");
        let tiny = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        std::fs::write(&path, base64_decode_simple(tiny)).unwrap();
        let prompt =
            format!("describe la imagen\n\n[Contexto adjunto]\n- Archivo: {path} (tipo: image)");
        let msgs = apply_vision_to_messages(
            &[ChatMessage {
                role: "user".into(),
                content: prompt.clone(),
                ..Default::default()
            }],
            &prompt,
        );
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].parts.len() >= 2);
        assert_eq!(msgs[0].parts[0].part_type, "text");
        assert_eq!(msgs[0].parts[1].part_type, "image_url");
        assert!(msgs[0].parts[1]
            .image_url
            .as_ref()
            .unwrap()
            .url
            .starts_with("data:image/png;base64,"));
        let payload = serde_json::to_string(&msgs[0]).unwrap();
        assert!(payload.contains(r#""type":"image_url""#));
    }

    fn base64_decode_simple(s: &str) -> Vec<u8> {
        crate::base64_decode(s).unwrap_or_default()
    }
}
