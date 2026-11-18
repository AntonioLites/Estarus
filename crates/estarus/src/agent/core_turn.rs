//! El lazo de turno de EstarusCore, port de
//! `Estarus/internal/estarus/agent_core_turn.go` + `agent_core_turn_runner.go`.
//!
//! Go reparte el turno entre `runEstarusCoreTurn` (preparación, puertas y
//! bucle) y `coreTurnRunner` (estado mutable + ramas con/sin tool-calls y el
//! cierre). Aquí el mismo reparto: las funciones puras del lazo (empujones,
//! clarificadores, recaps, mensajes de herramienta) y el esqueleto del runner
//! con sus `turnOutcome`. El estado del `App` de Go entra por
//! `CoreTurnServices` (seams inyectados por el orquestador F8).

use estarus_rules::chat_result::{
    looks_like_compaction_echo, sanitize_user_facing_assistant_text, take_user_recap,
};
use estarus_rules::done::resolve_target_file;
use estarus_rules::task_spec::{
    last_html_path_from_history, looks_like_html_path, prompt_looks_like_html,
};
use estarus_rules::tool_parse::strip_tool_calls_from_content;
use estarus_rules::types::{AgentToolStep, TaskKind, TaskSpec};
use estarus_rules::types_chat::{
    ChatContentPart, ChatImageURL, ChatMessage, ChatToolsResult, CoworkMessage,
};
use estarus_rules::write_guard::task_aware_user_summary;

use super::turn_context::TurnContext;

/// `turnWallClock`: un turno NUNCA debe correr horas (falla real del 29/09).
pub const TURN_WALL_CLOCK_MS: u64 = 25 * 60 * 1000;

/// `remoteFooter` (remote_workshop.go): el taller remoto de un turno. El
/// struct completo `RemoteHost` viene con bridge_tools (F8); para el lazo
/// bastan los dos datos que el pie imprime.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteTurnFooter {
    pub host: String,
    pub dir: String,
}

// ---------------------------------------------------------------------------
// Empujones y clarificadores (agent_core_turn.go)
// ---------------------------------------------------------------------------

/// `startWorkNudge`.
pub fn start_work_nudge(spec: &TaskSpec, planning: bool) -> String {
    if planning {
        return "Estás en modo plan: aún no se escrifió nada. Sólo herramientas de lectura (read_file, grep, find, list_dir, open_path). \
Investiga lo necesario y termina tu intervención con el bloque `<!--PLAN-->` en español \
(objetivo, pasos y archivos que tocareas). NO llames write_file/edit_file/apply_patch: se activan cuando el usuario apruebe el plan."
            .to_string();
    }
    match spec.kind {
        TaskKind::FileFix => {
            "El archivo YA existe. Llama read_file (si aún no) y luego apply_patch. \
Prohibido PowerShell para editar archivos. Prohibido pedir el contenido al usuario. \
Prohibido planear en inglés: 1 frase en español y llama la herramienta YA."
                .to_string()
        }
        TaskKind::FileCreate => {
            if prompt_looks_like_html(&spec.display_prompt())
                || looks_like_html_path(&spec.target_file)
            {
                "Llama write_file con el contenido del HTML en la carpeta de trabajo (puedes escribir el archivo \
completo en UNA llamada; si es muy largo, un esqueleto base y luego apply_patch en trozos). \
Prohibido scene.js, scene2.js u otros .js/.css. \
Prohibido write_file otra vez sobre un archivo con CONTINUE. Prohibido PowerShell. \
Prohibido planear en inglés: llama la herramienta YA."
                    .to_string()
            } else {
                "Llama write_file con el contenido inicial del archivo o proyecto pedido en la carpeta de trabajo \
(si es muy largo, un esqueleto base y luego apply_patch en trozos). \
Prohibido PowerShell para volcar archivos. \
Prohibido planear en inglés: llama la herramienta YA."
                    .to_string()
            }
        }
        _ => "Usa las herramientas necesarias ahora. No narres el plan: ejecuta.".to_string(),
    }
}

/// `clarifyAfterMotorFail`: responde «qué ocurre?» cuando el proveedor mismo
/// está fallando, con el contexto del turno anterior (Hermes interrupt).
pub fn clarify_after_motor_fail(history: &[CoworkMessage], motor_err: &str) -> String {
    let mut b =
        String::from("El motor de chat falló al responder (no es un error del archivo en sí)");
    if !motor_err.trim().is_empty() {
        b.push_str(": ");
        b.push_str(&estarus_rules::runtime_helpers::clip_err(motor_err, 180));
    }
    b.push_str(".\n\n");
    let path = last_html_path_from_history(history);
    if !path.is_empty() {
        b.push_str(&format!("En el turno anterior se trabajó en: {path}.\n"));
    }
    let prior = estarus_rules::turn_intent::prior_tool_context_from_history(history);
    if !prior.trim().is_empty() {
        b.push_str("Últimas acciones:\n");
        b.push_str(&prior);
        b.push('\n');
    }
    b.push_str("Prueba de nuevo el mismo mensaje; si sigue fallando, revisa que el motor Estarus/LM Studio esté en marcha.");
    b.trim().to_string()
}

/// `clarifyAfterIncompleteWork`: el arreglo anterior quedó a medias.
pub fn clarify_after_incomplete_work(
    history: &[CoworkMessage],
    spec: &TaskSpec,
    steps: &[AgentToolStep],
) -> String {
    let mut path = resolve_target_file(spec, steps);
    if path.is_empty() {
        path = last_html_path_from_history(history);
    }
    let mut b = String::from("El arreglo anterior no se completó.");
    if !path.is_empty() {
        b.push_str(&format!(" Archivo: {path}."));
        let missing = estarus_rules::goal::goal_missing_reason(spec, &path);
        if !missing.is_empty() {
            b.push_str(&format!(" Falta: {missing}."));
        } else if std::path::Path::new(&path).exists() {
            b.push_str(" Hubo lecturas y búsquedas, pero faltan cambios en disco.");
        }
    }
    let prior = estarus_rules::turn_intent::prior_tool_context_from_history(history);
    if !prior.trim().is_empty() {
        b.push_str("\n\nÚltimas acciones:\n");
        b.push_str(&prior);
    }
    b.push_str("\n\nEscribe «continúa» para que siga editando el archivo (no hace falta repetir la petición entera).");
    b.trim().to_string()
}

// ---------------------------------------------------------------------------
// Recaps del cierre (agent_core_turn.go)
// ---------------------------------------------------------------------------

/// `lastAssistantRecap`: de atrás la última respuesta no vacía del assistant
/// en el histórico del turno. El eco de compactación nunca es recap.
pub fn last_assistant_recap(messages: &[ChatMessage]) -> String {
    for msg in messages.iter().rev() {
        if msg.role != "assistant" {
            continue;
        }
        let content = sanitize_user_facing_assistant_text(&take_user_recap(&msg.content));
        if !content.is_empty() && looks_like_compaction_echo(&content) {
            continue;
        }
        if !content.is_empty() {
            return content;
        }
    }
    String::new()
}

/// `finalRecap`: el resumen final es la última respuesta real del modelo; si
/// no dejó texto útil (o dejó un «¿continúa?»), cae al resumen determinista.
pub fn final_recap(messages: &[ChatMessage], steps: &[AgentToolStep], spec: &TaskSpec) -> String {
    let recap = last_assistant_recap(messages);
    if !recap.is_empty() && !estarus_rules::chat_result::looks_like_asks_to_continue(&recap) {
        return recap;
    }
    let path = resolve_target_file(spec, steps);
    task_aware_user_summary(spec, steps, &path)
}

/// El seam del proveedor para el resumen final (una llamada CompleteTools).
pub type CompleteToolsSeam<'a> =
    &'a mut dyn FnMut(&TurnContext, &str, &[ChatMessage]) -> Result<ChatToolsResult, String>;

/// `requestFinalSummary` con el provider como seam: UNA llamada extra para
/// que el modelo redacte el resumen final. Devuelve "" si la salida no
/// parece un cierre real (red de seguridad: cae al resumen determinista).
pub fn request_final_summary_with(
    ctx: &TurnContext,
    model: &str,
    messages: &[ChatMessage],
    complete_tools: CompleteToolsSeam<'_>,
) -> String {
    if ctx.is_cancelled() || model.trim().is_empty() {
        return String::new();
    }
    let prompt = "\n[Resumen final]\nEl turno YA terminó y los cambios están en disco. \
Da ahora SOLO el resumen final en español de lo hecho: qué se hizo, qué archivos se \
crearon o modificaron y en qué carpeta. Máximo 8 líneas, como lista breve. \
Empieza EXACTAMENTE con «## Listo ✿ » o «Listo.». \
No vuelvas a herramientas, no expliques por qué terminó. \
Si tu texto no empieza con «Listo», el sistema lo reemplazará por un resumen genérico.";
    let mut with_prompt = messages.to_vec();
    with_prompt.push(ChatMessage {
        role: "user".to_string(),
        content: prompt.to_string(),
        ..Default::default()
    });
    let Ok(result) = complete_tools(ctx, model, &with_prompt) else {
        return String::new();
    };
    // Truncamiento por deadline: si el turno se canceló a mitad, NO confiamos
    // en esa salida aunque el wire devolviera err=nil.
    if ctx.is_cancelled() {
        return String::new();
    }
    let out = strip_tool_calls_from_content(&result.content);
    let out = sanitize_user_facing_assistant_text(&take_user_recap(&out));
    let out = out.trim().to_string();
    if out.is_empty()
        || estarus_rules::chat_result::looks_like_asks_to_continue(&out)
        || !estarus_rules::chat_result::looks_like_final_summary(&out)
    {
        return String::new();
    }
    out
}

// ---------------------------------------------------------------------------
// Mensajes de herramienta e imágenes (computer_use.go, parte pura)
// ---------------------------------------------------------------------------

/// `chatToolMessageFor`: el tool_result del round. Sin visión, la captura no
/// viaja (nota en el texto); con visión viaja como partes.
pub fn chat_tool_message_for(
    name: &str,
    tool_call_id: &str,
    step: &AgentToolStep,
    vision: bool,
) -> ChatMessage {
    let mut msg = ChatMessage {
        role: "tool".to_string(),
        name: name.to_string(),
        tool_call_id: tool_call_id.to_string(),
        content: step.content.clone(),
        ..Default::default()
    };
    if step.images.is_empty() {
        return msg;
    }
    if !vision {
        msg.content = format!(
            "{}\n(modelo sin visión: la captura no se envió al modelo)",
            step.content.trim()
        );
        return msg;
    }
    let mut txt = step.content.clone();
    if txt.trim().is_empty() {
        txt = "Captura lista.".to_string();
    }
    let mut parts = vec![ChatContentPart {
        part_type: "text".to_string(),
        text: Some(txt),
        image_url: None,
    }];
    for u in &step.images {
        if u.starts_with("data:image/") {
            parts.push(ChatContentPart {
                part_type: "image_url".to_string(),
                text: None,
                image_url: Some(ChatImageURL { url: u.clone() }),
            });
        }
    }
    msg.parts = parts;
    msg
}

/// `hasImageParts`.
pub fn has_image_parts(m: &ChatMessage) -> bool {
    m.parts
        .iter()
        .any(|p| p.part_type == "image_url" && p.image_url.is_some())
}

/// `completionsToolImagesToUser`: el wire chat-completions no admite
/// image_url dentro de un tool_result; las imágenes se reubican en un mensaje
/// de usuario justo después del resultado.
pub fn completions_tool_images_to_user(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let needs = messages
        .iter()
        .any(|m| m.role == "tool" && has_image_parts(m));
    if !needs {
        return messages.to_vec();
    }
    let mut out = Vec::with_capacity(messages.len() + 2);
    for m in messages {
        out.push(m.clone());
        if m.role != "tool" || !has_image_parts(m) {
            continue;
        }
        let mut img_msg = ChatMessage {
            role: "user".to_string(),
            name: "captura_de_pantalla".to_string(),
            ..Default::default()
        };
        for p in &m.parts {
            if p.part_type == "image_url" && p.image_url.is_some() {
                img_msg.parts.push(p.clone());
            }
        }
        if !img_msg.parts.is_empty() {
            out.push(img_msg);
        }
    }
    out
}

/// `looksLikeImageRejection`: el proveedor rechaza mensajes con imágenes
/// (modelo sin visión pese al toggle).
pub fn looks_like_image_rejection(err: &str) -> bool {
    if err.is_empty() {
        return false;
    }
    let msg = err.to_lowercase();
    if !msg.contains("image") && !msg.contains("modalit") && !msg.contains("vision") {
        return false;
    }
    [
        "not support",
        "unsupported",
        "does not support",
        "do not support",
        "invalid",
        "not allowed",
        "no image",
        "only text",
        "text-only",
    ]
    .iter()
    .any(|marker| msg.contains(marker))
}

/// `stripImagesFromMessages`: quita todas las partes de imagen; devuelve true
/// si quitó algo (para reintentar sin imágenes).
pub fn strip_images_from_messages(messages: &mut [ChatMessage]) -> bool {
    let mut changed = false;
    for msg in messages.iter_mut() {
        if msg.parts.is_empty() {
            continue;
        }
        let kept: Vec<ChatContentPart> = msg
            .parts
            .iter()
            .filter(|p| p.part_type != "image_url")
            .cloned()
            .collect();
        if kept.len() == msg.parts.len() {
            continue;
        }
        msg.parts = kept;
        if msg.parts.is_empty() && msg.content.trim().is_empty() {
            msg.content = "(imagen retirada: el motor no acepta imágenes)".to_string();
        }
        changed = true;
    }
    changed
}

// ---------------------------------------------------------------------------
// El runner (agent_core_turn_runner.go): estado del turno y outcomes
// ---------------------------------------------------------------------------

/// `turnOutcomeKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TurnOutcomeKind {
    /// la ronda sigue (el bucle pasa a la siguiente iteración).
    #[default]
    Continue,
    /// cerrar el turno vía finish_turn.
    Finish,
    /// retorno directo (sin saneos).
    Direct,
}

/// `turnOutcome` — lo que una rama del lazo decide.
#[derive(Debug, Clone, Default)]
pub struct TurnOutcome {
    pub kind: TurnOutcomeKind,
    pub content: String,
    pub stop: String,
    pub done: bool,
    pub err: Option<String>,
}

/// `turnContinue` (el default).
pub fn turn_continue() -> TurnOutcome {
    TurnOutcome {
        kind: TurnOutcomeKind::Continue,
        ..Default::default()
    }
}

/// `turnFinishOut`.
pub fn turn_finish_out(content: &str, stop: &str, done: bool) -> TurnOutcome {
    TurnOutcome {
        kind: TurnOutcomeKind::Finish,
        content: content.to_string(),
        stop: stop.to_string(),
        done,
        err: None,
    }
}

/// `turnDirectOut`.
pub fn turn_direct_out(content: &str, err: Option<String>) -> TurnOutcome {
    TurnOutcome {
        kind: TurnOutcomeKind::Direct,
        content: content.to_string(),
        err,
        ..Default::default()
    }
}

/// `coreTurnRunner`: el estado compartido de un turno del motor. Los campos
/// son mutables a propósito — el lazo reasigna spec/root conforme el turno se
/// re-clasifica (ask_user) o se aprueba el plan. El `App` de Go entra por los
/// seams de `CoreTurnServices` (F8).
#[derive(Default)]
pub struct CoreTurnRunner {
    pub ctx: TurnContext,
    pub model: String,
    pub prompt: String,
    pub history: Vec<CoworkMessage>,
    /// herramientas de sesión (lista de nombres)
    pub tools: Vec<String>,
    pub permission: String,
    pub turn_goal: estarus_rules::types::AgentTurnOptions,

    pub spec: TaskSpec,
    pub root: String,
    pub trust: bool,
    pub remote_turn: Option<RemoteTurnFooter>,
    pub step_tools: Vec<serde_json::Value>,
    pub openai_tools: Vec<serde_json::Value>,
    pub ctx_win: i32,

    pub steps: Vec<AgentToolStep>,
    pub messages: Vec<ChatMessage>,
    pub last_assistant: String,
    pub last_reasoning: String,

    pub st: super::turn_state::CoreTurnState,
    pub turn_budget: super::search_budget::SearchTurnBudget,
}

/// Constantes de freno del lazo (las que usa el runner).
pub mod fuses {
    pub use estarus_rules::types::{
        MAX_CONSECUTIVE_ERRORS, MAX_INSPECT_ROUNDS, MAX_LAUNCHER_STALL_ROUNDS,
        MAX_PLAN_EXPLORE_ROUNDS, MAX_THOUGHT_ONLY_ROUNDS,
    };
}

// ---------------------------------------------------------------------------
// El cierre del turno: finishTurn (agent_core_turn_runner.go)
// ---------------------------------------------------------------------------

/// `translateUserRecapIfEnglish` con el provider como seam: si el recap del
/// usuario está en inglés, UNA llamada lo traduce al español.
pub fn translate_user_recap_if_english_with(
    ctx: &TurnContext,
    text: &str,
    complete_tools: CompleteToolsSeam<'_>,
) -> String {
    let text = text.trim();
    if text.is_empty() || !estarus_rules::chat_result::looks_primarily_english(text) {
        return text.to_string();
    }
    if ctx.is_cancelled() {
        return text.to_string();
    }
    let messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: "Traduce al español el texto del usuario. Conserva el significado, listas y rutas. Solo la traducción, sin comentarios.".to_string(),
            ..Default::default()
        },
        ChatMessage {
            role: "user".to_string(),
            content: text.to_string(),
            ..Default::default()
        },
    ];
    let Ok(result) = complete_tools(ctx, "", &messages) else {
        return text.to_string();
    };
    let out = strip_tool_calls_from_content(&result.content);
    let out = out.trim().to_string();
    if out.is_empty() {
        return text.to_string();
    }
    out
}

/// Los servicios del `App` que `finish_turn` necesita. El orquestador F8
/// conecta cada closure a su store; `None` = comportamiento sin App (tests).
pub struct FinishServices<'a> {
    /// `finalizeTodosForSession` (cierra la checklist al terminar con éxito).
    pub finalize_todos: Option<&'a dyn Fn()>,
    /// `resetPlanAfterCompletion` (plan aprobado y terminado → sin plan).
    pub reset_plan: Option<&'a dyn Fn()>,
    /// `requestFinalSummary`/`translateUserRecapIfEnglish` comparten el seam
    /// del proveedor (`agentProvider().CompleteTools`).
    pub complete_tools: CompleteToolsSeam<'a>,
    /// `writeTurnTranscript` (la carpeta de logs).
    pub write_transcript: Option<&'a dyn Fn(&str)>,
    /// `emitFinalAssistantFor` — persistencia + `ai:chat-done`.
    pub emit_final: Option<&'a dyn Fn(&str)>,
}

impl<'a> FinishServices<'a> {
    /// Sin servicios (rama `a == nil` de los tests de Go).
    pub fn none(complete_tools: CompleteToolsSeam<'a>) -> Self {
        Self {
            finalize_todos: None,
            reset_plan: None,
            complete_tools,
            write_transcript: None,
            emit_final: None,
        }
    }
}

/// El resultado de `finish_turn` (el `(content, stop, steps, error)` de Go).
#[derive(Debug, Clone, Default)]
pub struct FinishedTurn {
    pub content: String,
    pub stop: String,
    pub steps: Vec<AgentToolStep>,
    pub err: Option<String>,
}

/// `finishTurn` — el cierre del turno: saneo de la salida, vetos de
/// honestidad, resumen final del modelo o determinista, traducción y
/// transcript. El monólogo de deliberación y el eco de compactación NUNCA son
/// respuesta.
pub fn finish_turn(
    r: &mut CoreTurnRunner,
    content: &str,
    stop: &str,
    done: bool,
    services: &mut FinishServices<'_>,
) -> FinishedTurn {
    let mut done = done;
    let mut stop = stop.to_string();
    let mut content = content.to_string();
    let spec = r.spec.clone();
    let steps = r.steps.clone();
    let history = r.history.clone();
    // El monólogo de deliberación (Qwen piensa en claro) y el eco del prompt
    // interno de compactación NUNCA son respuesta.
    if estarus_rules::chat_result::looks_like_deliberation_monologue(&content)
        || estarus_rules::chat_result::looks_like_compaction_echo(&content)
    {
        content = String::new();
    }
    if done {
        let path = resolve_target_file(&spec, &steps);
        if !path.is_empty() {
            let reason = estarus_rules::write_guard::file_regressed_reason(&path, &steps);
            if estarus_rules::write_guard::file_regressed(&path, &steps) {
                done = false;
                stop = reason;
                content = String::new();
            }
        }
    }
    if done
        && spec.mutation_expected
        && !estarus_rules::turn_intent::steps_contain_successful_file_mutation(&steps)
    {
        // Turno de continuación: la escritura legítima puede venir de un turno
        // previo de esta sesión. Si el historial registra la escritura del
        // objetivo, el cierre es honesto y no se vetoa.
        if !estarus_rules::done::history_wrote_target_file(&spec, &steps, &history) {
            done = false;
            stop = "La tarea pedía modificar el proyecto, pero ninguna escritura terminó correctamente.".to_string();
            content = String::new();
        }
    }
    // v0.1.79 (refinar-vs-dsh, B3/C2): si el usuario pidió DEMOSTRAR
    // ejecutando, no se puede cerrar «hecho» sin una ejecución con salida.
    if done && spec.execution_expected {
        let (missing, reason) = estarus_rules::done::close_evidence_missing(&spec, &steps);
        if missing {
            done = false;
            stop = format!(
                "{reason}. Ejecuta la prueba antes de cerrar (run_powershell / task_start)."
            );
            content = String::new();
        }
    }
    // Terminar con éxito cierra la checklist del turno.
    if done {
        if let Some(finalize) = services.finalize_todos {
            finalize();
        }
    }
    // Plan terminado al completo: la sesión vuelve a «sin plan».
    if done && r.turn_goal.plan_mode && spec.plan_approved {
        if let Some(reset) = services.reset_plan {
            reset();
        }
    }
    content = estarus_rules::chat_result::strip_think_tags(&content);
    content = estarus_rules::chat_result::strip_echoed_assistant(&content, &r.last_assistant);
    content = estarus_rules::chat_result::dedupe_repeated_recap(
        &estarus_rules::chat_result::take_user_recap(&content),
    );
    content = sanitize_user_facing_assistant_text(&content);
    // Resumen final automático (paridad ZCode): UNA llamada extra SOLO al
    // modelo cuando la salida no parece ya un cierre real.
    if !r.trust
        && done
        && spec.is_file_task()
        && estarus_rules::turn_intent::steps_contain_successful_file_mutation(&steps)
        && !estarus_rules::chat_result::looks_like_final_summary(&content)
    {
        let recap =
            request_final_summary_with(&r.ctx, &r.model, &r.messages, services.complete_tools);
        if !recap.is_empty() {
            content = recap;
        } else if done {
            content = String::new();
        }
    }
    if content.trim().is_empty() {
        if spec.is_inspect_task() {
            content = "No pude generar una valoración fiable del archivo. La lectura terminó, pero la respuesta del modelo fue descartada por seguridad.".to_string();
        } else if done {
            let path = resolve_target_file(&spec, &steps);
            content = task_aware_user_summary(&spec, &steps, &path);
        } else {
            content = estarus_rules::done::honest_stop_message(&spec, &steps, &stop);
        }
    }
    if !r.trust {
        content = translate_user_recap_if_english_with(&r.ctx, &content, services.complete_tools);
    }
    content = sanitize_user_facing_assistant_text(&content);
    if content.is_empty() {
        content = "No pude generar una respuesta fiable; la salida del modelo fue descartada por seguridad.".to_string();
    }
    // Carpeta de logs: el bloque legible del turno para copiar/pegar.
    if let Some(write_transcript) = services.write_transcript {
        write_transcript(&content);
    }
    // Persistencia + evento final (el ai:chat-done del frontend).
    if let Some(emit_final) = services.emit_final {
        emit_final(&content);
    } else {
        super::turn_context::emit_turn_event(
            &r.ctx,
            "ai:chat-done",
            serde_json::json!({"content": content, "reasoning": ""}),
        );
    }
    if !done {
        // El motivo concreto ya está en el resumen; el error no debe ser un
        // «Failed» opaco (bug de QA 01/10/2026).
        if stop == "failed" || stop == "stopped" {
            stop = "el turno no completó la tarea; el motivo concreto está en el resumen y en las acciones del turno".to_string();
        }
        return FinishedTurn {
            content,
            stop: String::new(),
            steps,
            err: Some(stop),
        };
    }
    FinishedTurn {
        content,
        stop: String::new(),
        steps,
        err: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::harness::looks_like_canceled_turn;
    use estarus_rules::chat_result::finalize_assistant_text;
    use estarus_rules::types::{
        MAX_INSPECT_ROUNDS, MAX_LAUNCHER_STALL_ROUNDS, MAX_PLAN_EXPLORE_ROUNDS,
    };
    use estarus_rules::types_chat::ChatToolCall;

    #[test]
    fn test_start_work_nudge() {
        let planning = start_work_nudge(&TaskSpec::default(), true);
        assert!(planning.contains("modo plan"));
        assert!(planning.contains("<!--PLAN-->"));
        let fix = start_work_nudge(
            &TaskSpec {
                kind: TaskKind::FileFix,
                ..Default::default()
            },
            false,
        );
        assert!(fix.contains("apply_patch"));
        assert!(fix.contains("YA existe"));
        let create_html = start_work_nudge(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "crea una página web en html de pagodas".into(),
                ..Default::default()
            },
            false,
        );
        assert!(create_html.contains("write_file con el contenido del HTML"));
        let create_otro = start_work_nudge(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "crea un script de facturación".into(),
                ..Default::default()
            },
            false,
        );
        assert!(create_otro.contains("contenido inicial del archivo"));
        let general = start_work_nudge(&TaskSpec::default(), false);
        assert_eq!(
            general,
            "Usa las herramientas necesarias ahora. No narres el plan: ejecuta."
        );
    }

    #[test]
    fn test_clarify_after_motor_fail() {
        let history = vec![CoworkMessage {
            role: "tool".into(),
            content: "carpeta vacía".into(),
            tool_name: Some("list_dir".into()),
            tool_title: Some("Listó carpeta".into()),
            ..Default::default()
        }];
        let got = clarify_after_motor_fail(&history, "fallo del motor");
        assert!(got.contains("El motor de chat falló"));
        assert!(got.contains("fallo del motor"));
        assert!(got.contains("Listó carpeta") || got.contains("Últimas acciones"));
        assert!(got.contains("LM Studio"));
        // Sin error, sin dos puntos raros.
        let sin = clarify_after_motor_fail(&history, "");
        assert!(sin.contains("no es un error del archivo en sí).\n\n"));
    }

    #[test]
    fn test_clarify_after_incomplete_work() {
        let dir = crate::tests_support::temp_dir("core_clarify");
        let path = format!("{dir}\\index.html");
        std::fs::write(&path, "<html><body>medio</body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            target_file: path.clone(),
            ..Default::default()
        };
        let got = clarify_after_incomplete_work(&[], &spec, &[]);
        assert!(got.contains("El arreglo anterior no se completó."));
        assert!(got.contains(&path));
        assert!(got.contains("continúa"));
        // Sin archivo, sin sección de disco.
        let vacio = clarify_after_incomplete_work(&[], &TaskSpec::default(), &[]);
        assert!(!vacio.contains("Archivo:"));
    }

    #[test]
    fn test_last_assistant_recap() {
        let messages = vec![
            ChatMessage {
                role: "assistant".into(),
                content: "Trabajando…".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "user".into(),
                content: "vale".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "assistant".into(),
                content: "Listo. Creé index.html con el canvas.".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            last_assistant_recap(&messages),
            "Listo. Creé index.html con el canvas."
        );
        // El eco de compactación se salta y sigue hacia atrás.
        let eco = vec![
            ChatMessage {
                role: "assistant".into(),
                content: "Listo. Creé index.html.".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "assistant".into(),
                content: "Resume esta conversación anterior:\n\n[system] hola".into(),
                ..Default::default()
            },
        ];
        assert_eq!(last_assistant_recap(&eco), "Listo. Creé index.html.");
        assert_eq!(last_assistant_recap(&[]), "");
    }

    #[test]
    fn test_final_recap_cae_al_determinista() {
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            target_file: "index.html".into(),
            ..Default::default()
        };
        // Sin respuesta útil del modelo → resumen determinista de la tarea.
        let got = final_recap(&[], &[], &spec);
        assert!(got.contains("Listo"), "resumen determinista: {got}");
        // Con una respuesta real del modelo, esa es el recap.
        let con_respuesta = vec![ChatMessage {
            role: "assistant".into(),
            content: "Listo. La web quedó en index.html con tres secciones.".into(),
            ..Default::default()
        }];
        assert_eq!(
            final_recap(&con_respuesta, &[], &spec),
            "Listo. La web quedó en index.html con tres secciones."
        );
    }

    #[test]
    fn test_request_final_summary_guardas() {
        let ctx = TurnContext::with_identity("s", "t");
        let messages = vec![ChatMessage {
            role: "user".into(),
            content: "haz la web".into(),
            ..Default::default()
        }];
        // Cancelado: sin llamada.
        let mut cancelado = TurnContext::with_identity("s", "t");
        cancelado.cancelled = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            true,
        )));
        assert_eq!(
            request_final_summary_with(&cancelado, "m", &messages, &mut |_, _, _| {
                panic!("no debe llamarse con turno cancelado")
            }),
            ""
        );
        // Salida que no parece cierre → "".
        let no_cierre = request_final_summary_with(&ctx, "m", &messages, &mut |_, _, _| {
            Ok(ChatToolsResult {
                content: "Hmm, hay tensión entre los estilos…".into(),
                ..Default::default()
            })
        });
        assert_eq!(no_cierre, "");
        // Cierre real → el texto saneado.
        let cierre = request_final_summary_with(&ctx, "m", &messages, &mut |_, _, _| {
            Ok(ChatToolsResult {
                content: "Listo. Creé index.html con el canvas animado.".into(),
                ..Default::default()
            })
        });
        assert!(cierre.contains("Listo"), "recap final: {cierre}");
    }

    #[test]
    fn test_chat_tool_message_for() {
        let step = AgentToolStep {
            name: "screenshot".into(),
            content: "Captura".into(),
            images: vec!["data:image/png;base64,AAA".into(), "not-image".into()],
            ..Default::default()
        };
        let con_vision = chat_tool_message_for("screenshot", "c1", &step, true);
        assert_eq!(con_vision.parts.len(), 2, "text + la data URL válida");
        assert_eq!(con_vision.parts[1].part_type, "image_url");
        let sin_vision = chat_tool_message_for("screenshot", "c1", &step, false);
        assert!(sin_vision.parts.is_empty());
        assert!(sin_vision.content.contains("modelo sin visión"));
        // Sin capturas, content pelado.
        let paso = AgentToolStep {
            name: "grep".into(),
            content: "dos líneas".into(),
            ..Default::default()
        };
        let plano = chat_tool_message_for("grep", "c2", &paso, true);
        assert!(plano.parts.is_empty());
        assert_eq!(plano.content, "dos líneas");
    }

    #[test]
    fn test_completions_tool_images_to_user() {
        let step = AgentToolStep {
            name: "screenshot".into(),
            content: String::new(),
            images: vec!["data:image/png;base64,AAA".into()],
            ..Default::default()
        };
        let mut msgs = vec![
            ChatMessage {
                role: "user".into(),
                content: "haz captura".into(),
                ..Default::default()
            },
            chat_tool_message_for("screenshot", "c1", &step, true),
        ];
        let out = completions_tool_images_to_user(&msgs);
        assert_eq!(out.len(), 3, "tool + user con la imagen reubicada");
        assert_eq!(out[2].role, "user");
        assert_eq!(out[2].name, "captura_de_pantalla");
        assert_eq!(out[2].parts.len(), 1);
        // Sin imágenes de herramienta, identidad.
        let sin_imgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        assert_eq!(
            completions_tool_images_to_user(&sin_imgs).len(),
            sin_imgs.len()
        );
        // strip_images quita y avisa.
        assert!(strip_images_from_messages(&mut msgs));
        assert_eq!(msgs[1].parts.len(), 1, "queda el parte de texto");
    }

    #[test]
    fn test_looks_like_image_rejection() {
        assert!(looks_like_image_rejection("image not supported"));
        assert!(looks_like_image_rejection("invalid modalit"));
        assert!(!looks_like_image_rejection("no hay imágenes en el turno"));
        assert!(!looks_like_image_rejection(""));
    }

    #[test]
    fn test_outcomes() {
        assert_eq!(turn_continue().kind, TurnOutcomeKind::Continue);
        let fin = turn_finish_out("Listo.", "done", true);
        assert_eq!(fin.kind, TurnOutcomeKind::Finish);
        assert!(fin.done);
        let dir = turn_direct_out("", Some("generación detenida".into()));
        assert_eq!(dir.kind, TurnOutcomeKind::Direct);
        assert_eq!(dir.err.as_deref(), Some("generación detenida"));
    }

    #[test]
    fn test_looks_like_canceled_turn_reusado() {
        assert!(looks_like_canceled_turn("context canceled"));
        assert!(!looks_like_canceled_turn("ok"));
        let _ = ChatToolCall::default(); // el tipo del lote existe
        let _ = (
            MAX_INSPECT_ROUNDS,
            MAX_LAUNCHER_STALL_ROUNDS,
            MAX_PLAN_EXPLORE_ROUNDS,
        );
    }

    #[test]
    fn test_finish_turn_veto_mutacion_ausente() {
        // Tarea de archivo que pide mutación, sin escritura exitosa: veto
        // honesto con el stop concreto (aunque el modelo diga «Listo»).
        let mut r = CoreTurnRunner {
            ctx: TurnContext::with_identity("s-veto", "t"),
            spec: TaskSpec {
                kind: TaskKind::FileCreate,
                mutation_expected: true,
                target_file: "index.html".into(),
                ..Default::default()
            },
            steps: vec![AgentToolStep {
                name: "read_file".into(),
                content: "leído".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let seam: CompleteToolsSeam = &mut |_, _, _| Ok(ChatToolsResult::default());
        let mut services = FinishServices::none(seam);
        let out = finish_turn(
            &mut r,
            "Listo. Creé el archivo.",
            "done",
            true,
            &mut services,
        );
        assert!(out.err.is_some());
        assert!(out
            .err
            .as_deref()
            .unwrap()
            .contains("ninguna escritura terminó correctamente"));
        assert!(
            !out.content.contains("Creé"),
            "el recap mentiroso no sale: {}",
            out.content
        );
    }

    #[test]
    fn test_finish_turn_recap_final_del_modelo() {
        // Tarea completada con escritura exitosa y salida que no parece
        // cierre: UNA llamada extra redacta el recap final.
        let mut r = CoreTurnRunner {
            ctx: TurnContext::with_identity("s-recap", "t"),
            model: "fake-model".into(),
            spec: TaskSpec {
                kind: TaskKind::FileCreate,
                mutation_expected: true,
                target_file: "index.html".into(),
                ..Default::default()
            },
            steps: vec![AgentToolStep {
                name: "write_file".into(),
                content: "Archivo escrito correctamente: index.html\nRuta: index.html".into(),
                ..Default::default()
            }],
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "haz la web".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let llamadas = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let llamadas2 = llamadas.clone();
        let seam: CompleteToolsSeam = &mut |_, _, msgs: &[ChatMessage]| {
            llamadas2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert!(!msgs.is_empty());
            Ok(ChatToolsResult {
                content: "Listo. La web quedó en index.html con el canvas.".into(),
                ..Default::default()
            })
        };
        let mut services = FinishServices::none(seam);
        let out = finish_turn(&mut r, "ya está", "done", true, &mut services);
        assert!(out.err.is_none());
        assert!(
            llamadas.load(std::sync::atomic::Ordering::SeqCst) >= 1,
            "el resumidor se llamó"
        );
        assert!(
            out.content.contains("Listo"),
            "recap final: {}",
            out.content
        );
    }

    #[test]
    fn test_finish_turn_sin_exito_devuelve_error_legible() {
        let mut r = CoreTurnRunner {
            ctx: TurnContext::with_identity("s-stop", "t"),
            ..Default::default()
        };
        let seam: CompleteToolsSeam = &mut |_, _, _| Ok(ChatToolsResult::default());
        let mut services = FinishServices::none(seam);
        let out = finish_turn(&mut r, "", "failed", false, &mut services);
        assert!(out.err.is_some());
        assert!(out.err.as_deref().unwrap().contains("no completó la tarea"));
        assert!(out.stop.is_empty(), "el stop viaja en el error, no aparte");
        assert!(!out.content.is_empty(), "el resumen honesto acompaña");
    }

    #[test]
    fn test_finish_turn_cierra_todos_y_plan() {
        // done=true con plan aprobado: se cierran todos y se resetea el plan.
        let mut r = CoreTurnRunner {
            ctx: TurnContext::with_identity("s-plan", "t"),
            turn_goal: estarus_rules::types::AgentTurnOptions {
                plan_mode: true,
                ..Default::default()
            },
            spec: TaskSpec {
                kind: TaskKind::General,
                plan_approved: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let todos = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let todos2 = todos.clone();
        let plan2 = plan.clone();
        let seam: CompleteToolsSeam = &mut |_, _, _| Ok(ChatToolsResult::default());
        let mut services = FinishServices::none(seam);
        let cierre_todos = || {
            todos2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        let cierre_plan = || {
            plan2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        services.finalize_todos = Some(&cierre_todos);
        services.reset_plan = Some(&cierre_plan);
        let out = finish_turn(&mut r, "Listo. Todo aplicado.", "done", true, &mut services);
        assert!(out.err.is_none());
        assert_eq!(todos.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(plan.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn test_translate_recap_si_ingles() {
        let ctx = TurnContext::with_identity("s-tr", "t");
        // Español: sin llamada.
        let es = translate_user_recap_if_english_with(
            &ctx,
            "Listo. La web quedó creada.",
            &mut |_, _, _| panic!("no debe traducirse el español"),
        );
        assert_eq!(es, "Listo. La web quedó creada.");
        // Inglés: una llamada traduce.
        let en = translate_user_recap_if_english_with(
            &ctx,
            "Done. The web was created.",
            &mut |_, _, _| {
                Ok(ChatToolsResult {
                    content: "Listo. La web quedó creada.".into(),
                    ..Default::default()
                })
            },
        );
        assert_eq!(en, "Listo. La web quedó creada.");
    }

    #[test]
    fn test_runner_default_y_fuses() {
        let r = CoreTurnRunner::default();
        assert!(r.steps.is_empty() && r.messages.is_empty());
        assert_eq!(super::fuses::MAX_CONSECUTIVE_ERRORS, 3);
        assert_eq!(TURN_WALL_CLOCK_MS, 25 * 60 * 1000);
        let _ = finalize_assistant_text("", "");
    }
}
