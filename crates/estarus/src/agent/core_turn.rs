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
use estarus_rules::types::{
    AgentToolStep, TaskKind, TaskSpec, MAX_CONSECUTIVE_ERRORS, MAX_INSPECT_ROUNDS,
    MAX_LAUNCHER_STALL_ROUNDS, MAX_PLAN_EXPLORE_ROUNDS,
};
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
pub type CompleteToolsSeam<'a> = &'a mut (dyn FnMut(&TurnContext, &str, &[ChatMessage]) -> Result<ChatToolsResult, String>
             + 'static);

/// El proveedor como parámetro suelto (vida propia por llamada).
pub type ProviderSeam<'a> = &'a mut (dyn super::provider_adapter::ProviderAdapter + 'static);

/// `executeToolCallBatch`: el lote de llamadas ejecutado por el pipeline
/// completo. Recibe (ctx, llamadas filtradas, herramientas de sesión, ruta de
/// respaldo, saltar ejecución si el lote vino truncado, permiso).
pub type ExecuteBatchSeam<'a> = &'a mut (dyn FnMut(
    &TurnContext,
    &[estarus_rules::types_chat::ChatToolCall],
    &[String],
    &str,
    bool,
    &str,
) -> Vec<AgentToolStep>
             + 'static);

/// `requestFinalSummary` con el provider como seam: UNA llamada extra para
/// que el modelo redacte el resumen final. Devuelve "" si la salida no
/// parece un cierre real (red de seguridad: cae al resumen determinista).
pub fn request_final_summary_with(
    ctx: &TurnContext,
    model: &str,
    messages: &[ChatMessage],
    provider: ProviderSeam<'_>,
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
    let Ok(result) = provider.complete_tools(ctx, model, &with_prompt, &[], 0.3, 0, "") else {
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
// El system del lazo nativo y los emisores de pasos (agent_core_turn.go)
// ---------------------------------------------------------------------------

/// El pie de sesión local (`tallerSessionFooter` rama local): línea de
/// permisos + escritorio/descargas + carpeta de trabajo + puentes. El pie del
/// taller remoto (`remoteWorkshopFooter`) y el de puentes completos
/// (`bridgeSessionFooter`) vienen con bridge_tools (F8); mientras tanto el
/// caller pasa el texto ya montado en `remote_footer_text`.
#[allow(clippy::too_many_arguments)]
pub fn taller_session_footer(
    permission: &str,
    remote: Option<(&crate::agent::bridge::RemoteHost, &str)>,
    workspace_root: &str,
    bridge_hosts: &[crate::agent::bridge::RemoteHost],
    github_account: Option<&crate::infra::github::GithubAccountEntry>,
) -> String {
    if let Some((host, dir)) = remote {
        // Taller remoto: el pie describe la máquina y su carpeta; las rutas
        // locales (escritorio, workspace) no aplican en este turno.
        let mut b = super::prompt::permission_policy_line(permission);
        b.push_str(&crate::agent::bridge::remote_workshop_footer(
            host,
            dir,
            github_account,
        ));
        return b;
    }
    let mut b = super::prompt::permission_policy_line(permission);
    b.push_str("\nDirectorio útil (escritorio): ");
    b.push_str(&estarus_rules::workspace::user_desktop_dir());
    b.push_str("\nDescargas: ");
    b.push_str(&estarus_rules::workspace::user_downloads_dir());
    let root = workspace_root.trim();
    if !root.is_empty() {
        b.push_str("\nCarpeta de trabajo del agente (workspace root): ");
        b.push_str(root);
        b.push_str("\nLas rutas relativas se resuelven contra esta carpeta. Usa git_status / git_diff / git_commit si el usuario pide git.");
    }
    // Conexiones que el usuario autoriza: el asistente sabe que existen.
    b.push_str(&crate::agent::bridge::bridge_session_footer(
        bridge_hosts,
        github_account,
    ));
    b
}

/// `buildNativeAgentMessages`: el system estático + el addenda por familia de
/// modelo + los extras que las reglas estáticas no cubren (Objetivo, modo
/// plan, bloqueo de shell en tareas de archivo).
#[allow(clippy::too_many_arguments)]
pub fn build_native_agent_messages(
    model: &str,
    prompt: &str,
    history: &[CoworkMessage],
    permission: &str,
    pre_steps: &[AgentToolStep],
    spec: &TaskSpec,
    remote: Option<(&crate::agent::bridge::RemoteHost, &str)>,
    workspace_root: &str,
    bridge_hosts: &[crate::agent::bridge::RemoteHost],
    github_account: Option<&crate::infra::github::GithubAccountEntry>,
    skills_block: &str,
    computer_use_on: bool,
    instructions_block: &str,
    run_code_offered: bool,
) -> Vec<ChatMessage> {
    let session_footer = taller_session_footer(
        permission,
        remote,
        workspace_root,
        bridge_hosts,
        github_account,
    );
    let mut messages = super::harness::build_static_agent_messages(
        prompt,
        history,
        pre_steps,
        &session_footer,
        skills_block,
        computer_use_on,
        instructions_block,
    );
    if messages.is_empty() {
        return messages;
    }
    // El addenda por familia cierra el system cuando el modelo tiene perfil.
    let addenda = super::profiles::harness_model_addenda(model);
    if !addenda.is_empty() {
        messages[0].content = format!("{}\n\n{}", messages[0].content, addenda);
    }
    let mut extra = String::new();
    if spec.plan_mode {
        if spec.plan_approved {
            extra.push_str("\n[Modo plan — plan aprobado]\n");
            extra.push_str("- El usuario aprobó el plan de esta tarea. Ya puedes crear y modificar archivos para terminar el trabajo.\n");
            if !spec.plan_text.trim().is_empty() {
                extra.push_str("- Plan aprobado:\n");
                extra.push_str(&estarus_rules::runtime_helpers::clip_err(
                    &spec.plan_text,
                    3000,
                ));
                extra.push('\n');
            }
        } else {
            extra.push_str("\n[Modo plan]\n");
            if remote.is_some() {
                extra.push_str("- Estás en modo plan: con ssh_run SOLO comandos de lectura (cat, ls, grep, git status/diff); nada de crear, editar ni borrar en el equipo remoto.\n");
            } else {
                extra.push_str("- Estás en modo plan: NO creas, modifiches ni borras archivos. Sólo herramientas de lectura (read_file, list_dir, grep, find, open_path, web_search, web_fetch, git_status, git_diff).\n");
            }
            extra.push_str("- Investiga lo necesario para disenar la solución (lee archivos, explora la carpeta, busca).\n");
            extra.push_str("- Termina tu intervención con un bloque `<!--PLAN-->` (empezando en la línea `<!--PLAN-->` y cerrado con `-->` o final del texto) que contiene: Objetivo, Pasos (lista) y Archivos (lista de rutas que tocarás). El contenido del bloque es lo que se muestra al usuario para aprobación.\n");
            extra.push_str("- Todo el contenido del bloque EN ESPAÑOL (objetivo, pasos y archivos; NO en inglés). Nunca escribas el plan en inglés.\n");
            extra.push_str("- No ejecutes mutaciones: el harness bloquea cualquier escritura hasta que el usuario apruebe el plan.\n");
        }
    }
    if spec.goal_mode {
        extra.push_str("\n\n[Objetivo]\n");
        extra.push_str(
            "- Modo Objetivo activo: NO pidas «continúa», «adelante» ni confirmación al usuario.\n",
        );
        if remote.is_some() {
            extra.push_str(
                "- Sigue con ssh_run hasta que el objetivo quede cumplido en la carpeta remota.\n",
            );
        } else if spec.edits_disabled {
            // Con «Modificación» apagada no hay objetivo que empuje escrituras.
            extra.push_str("- «Modificación» apagada por el usuario: NO alteres nada. Investiga de solo lectura y explica con texto qué cambiarías; el objetivo queda en pausa hasta que encienda el botón «Modificación».\n");
        } else {
            extra.push_str("- Sigue con apply_patch/write_file hasta que el objetivo quede cumplido en disco.\n");
        }
        if !spec.edits_disabled {
            extra.push_str("- Prohibido recap intermedio tipo «qué falta»; solo herramientas hasta verificación OK.\n");
        }
        if !spec.goal_text.trim().is_empty() {
            extra.push_str("- Objetivo: ");
            extra.push_str(&estarus_rules::runtime_helpers::clip_err(
                &spec.goal_text,
                500,
            ));
            extra.push('\n');
        }
    }
    if spec.is_file_task() && remote.is_none() {
        // [Archivo] describe el juego de herramientas LOCAL.
        extra.push_str("\n[Archivo]\n");
        if run_code_offered {
            extra.push_str("- Tarea de archivo activa. La shell de comandos está deshabilitada, pero `run_code` SÍ está disponible: para cálculos, tablas o cualquier cuenta, escribe un programa JavaScript y ejecútalo, no lo calcules de memoria.\n");
        } else {
            extra.push_str("- Tarea de archivo activa. Shell y ejecución de código están deshabilitadas en este turno: haz los cálculos con read_file/grep/web o, si son mecánicos, déjalos escritos en el archivo para que los ejecute el navegador.\n");
        }
        if spec.plan_mode && !spec.plan_approved {
            extra.push_str("- Estás en fase de PLAN de esta tarea: SOLO herramientas de lectura (read_file, list_dir, grep, find, open_path, web_search, web_fetch, git_status, git_diff).\n");
            extra.push_str("- NO llames write_file / edit_file / apply_patch / create_folder / rename_path: se activan cuando el usuario apruebe el plan.\n");
        } else if spec.edits_disabled {
            extra.push_str("- «Modificación» apagada por el usuario: SOLO read_file, grep, find, list_dir, open_path, git_status, git_diff. Ninguna escritura, creación, borrado ni renombrado.\n");
        } else {
            extra.push_str("- SOLO read_file, grep, find, write_file, edit_file, apply_patch, list_dir, open_path, create_folder, rename_path.\n");
        }
        if !spec.target_dir.is_empty() {
            extra.push_str("- Carpeta objetivo: ");
            extra.push_str(&spec.target_dir);
            extra.push('\n');
        }
        if !spec.target_file.is_empty() {
            extra.push_str("- Archivo existente: ");
            extra.push_str(&spec.target_file);
            extra.push('\n');
        }
    }
    if spec.edits_disabled {
        extra.push_str("\n[Modificación apagada]\n");
        extra.push_str("- El usuario tiene el interruptor «Modificación» APAGADO: solo lectura. No puedes crear, editar, borrar, mover ni renombrar archivos, ni ejecutar comandos que alteren nada, ni commitear/pushear, ni manejar ratón/teclado. Investiga con read_file/grep/find/list_dir y responde con texto; si la tarea exige alterar algo, dilo claro y pide que encienda el botón «Modificación».\n");
    }
    // [Kit de acciones] paridad ZCode.
    extra.push_str("\n\n[Kit de acciones — usa estas herramientas clicables]\n");
    if remote.is_none() {
        extra.push_str("- `subagent` (el Agent de ZCode): delega una subtarea complexa o una investigación ampla a un subagente. Úsalo cuando tengas varias rutas/búsquedas a cubrir, necesites leer mucho contexto, o una subtarea se pueda corre de forma independente — el subagente devuelva la conclusión y tu conservas el contexto principal. Perfil `explore` = solo lectura, para investigación ampla (búsquedas fan-out). Perfil `general-purpose` = ejecuta subtareas de trabajo. No lo uses para búsquedas puntuales simples: lee directo.\n");
    }
    extra.push_str("- `todo_write` (el TodoWrite de ZCode): al INICIO de una tarea de trabajo arma la lista de todos del plan con statuses (`pending`, `in_progress`, `completed`). Marca `in_progress` la tarea que empieces y `completed` la que termines, y RE-ENVÍA `todo_write` con la lista actualizada a medida que avanzas — el usuario ve el marcado avanzar en la interfaz. Cuando el trabajo esté terminando, envía la lista completa con todo `completed` (no pidas confirmación para marcar).\n");
    extra.push_str("- `ask_user` (el AskUserQuestion de ZCode): SIEMPRE que tu respuesta vaya a ofrecer al usuario elegir entre alternativas (opciones numeradas o equivalentes), llámala con esas opciones en lugar de enumerarlas como texto plano — la tarjeta es clicable y el usuario también puede escribir ahí su propia respuesta. Fuera de ese caso, úsala solo para una decisión estructurada real sin respuesta razonable por defecto.\n");
    if run_code_offered {
        extra.push_str("- `run_code` (PTC): para tareas con MUCHAS lecturas/búsquedas/comparaciones, escribe un programa JavaScript y resuelve todo en UNA ronda. Las herramientas están como funciones SÍNCRONAS en `tools` (sin await): `const f = tools.read_file({path: \"a.md\"}); if (f.ok) { ... }` — cada llamada devuelve `{ok, content, title, preview}`. Devuelve el resultado final con `return`; `console.log` disponible. Topes: 60s, 200 llamadas.\n");
    }
    let content = messages[0].content.trim().to_string();
    let content = content
        .strip_suffix(super::prompt::TALLER_RECENCY_CLOSE)
        .unwrap_or(&content)
        .to_string();
    messages[0].content = format!(
        "{}{}\n\n{}",
        content.trim(),
        extra,
        super::prompt::TALLER_RECENCY_CLOSE
    );
    super::messages_normalize::normalize_chat_messages_for_provider(&messages)
}

/// `annotateAndEmitToolStep`: rellena el preview y publica el paso.
pub fn annotate_and_emit_tool_step(
    step: &mut AgentToolStep,
    call_name: &str,
    args_json: &str,
    ctx: &TurnContext,
    budget: &super::search_budget::SearchTurnBudget,
    persist: Option<&crate::stores::cowork::CoworkStore>,
) {
    let name = if step.name.is_empty() {
        call_name.to_string()
    } else {
        step.name.clone()
    };
    if step.preview.clone().unwrap_or_default().trim().is_empty() {
        step.preview = Some(super::harness::tool_preview(ctx, &name, args_json, step));
    }
    let mut one = vec![step.clone()];
    persist_and_emit_tool_steps(&mut one, call_name, args_json, ctx, budget, persist);
}

/// `persistAndEmitToolSteps`: persistencia en vivo + `ai:tool-step` y
/// `ai:tool-event` con el ok/error para la UI (R36: la identidad del turno
/// viaja en el TurnContext).
pub fn persist_and_emit_tool_steps(
    steps: &mut [AgentToolStep],
    call_name: &str,
    args_json: &str,
    ctx: &TurnContext,
    budget: &super::search_budget::SearchTurnBudget,
    persist: Option<&crate::stores::cowork::CoworkStore>,
) {
    if steps.is_empty() {
        return;
    }
    let has_ui = super::turn_context::can_emit_events();
    for step in steps.iter_mut() {
        budget.note_successful_file_mutation_from(step);
        if let Some(store) = persist {
            super::harness::persist_cowork_live_tool_for(store, &ctx.identity.session_id, step);
        }
        if !has_ui || estarus_rules::loop_helpers::tool_step_quiet_in_ui(step) {
            continue;
        }
        let p = estarus_rules::runtime_helpers::extract_path_from_tool_content(&step.content);
        if !p.is_empty() {
            crate::stores::turn_journal::touch_turn_journal_file_for(
                &ctx.identity.session_id,
                &ctx.identity.turn_id,
                &p,
            );
        }
        let name = if step.name.is_empty() {
            call_name.to_string()
        } else {
            step.name.clone()
        };
        let mut preview = step.preview.clone().unwrap_or_default().trim().to_string();
        if preview.is_empty() {
            preview = super::harness::tool_preview(ctx, &name, args_json, step);
            step.preview = Some(preview.clone());
        }
        let lower = step.content.to_lowercase();
        let ok = !lower.trim().starts_with("error") && !lower.contains("prohibido");
        let mut err_text = String::new();
        if !ok {
            err_text = step.content.clone();
            if err_text.chars().count() > 240 {
                err_text = format!("{}…", err_text.chars().take(240).collect::<String>());
            }
        }
        if estarus_rules::natives::normalize_native_tool_name(&step.name) != "thought" {
            super::harness::emit_chat_status(ctx, &step.title);
        }
        super::turn_context::emit_turn_event(
            ctx,
            "ai:tool-step",
            serde_json::json!({
                "name": step.name,
                "title": step.title,
                "content": step.content,
                "details": step.details,
                "preview": preview,
                "ok": ok,
                "error": err_text,
                "images": step.images,
            }),
        );
        super::turn_context::emit_turn_event(
            ctx,
            "ai:tool-event",
            serde_json::json!({
                "phase": "end",
                "name": step.name,
                "title": step.title,
                "preview": preview,
                "content": step.content,
                "details": step.details,
                "ok": ok,
                "error": err_text,
                "images": step.images,
            }),
        );
    }
}

// ---------------------------------------------------------------------------
// Filtros de herramientas por spec (agent_policy.go) y ramas del runner
// ---------------------------------------------------------------------------

/// `filterOpenAITools`: la superficie visible del turno según el spec
/// (inspección = solo lectura y capturas; Modificación apagada / plan sin
/// aprobar = sin mutantes; tarea de archivo sin shell = shell fuera salvo
/// demostración pedida).
pub fn filter_open_ai_tools(
    spec: &TaskSpec,
    tools: &[serde_json::Value],
    computer_names: &[String],
) -> Vec<serde_json::Value> {
    use super::tools::{TOOL_SHELL_CMD, TOOL_SHELL_POWERSHELL};
    use crate::agent::policy::tool_is_mutating;
    use estarus_rules::natives::{
        normalize_native_tool_name, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP, NATIVE_TOOL_LIST_DIR,
        NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL,
    };

    let fn_name = |t: &serde_json::Value| -> String {
        t.get("function")
            .and_then(|f| f.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string()
    };
    if spec.is_inspect_task() {
        let mut out = Vec::with_capacity(4);
        for t in tools {
            let name = fn_name(t);
            if computer_names.iter().any(|c| c == &name)
                || name == "web_search"
                || name == "web_fetch"
            {
                out.push(t.clone());
                continue;
            }
            if matches!(
                normalize_native_tool_name(&name).as_str(),
                NATIVE_TOOL_READ_FILE | NATIVE_TOOL_LIST_DIR | NATIVE_TOOL_GREP | NATIVE_TOOL_FIND
            ) {
                out.push(t.clone());
            }
        }
        return out;
    }
    if spec.edits_disabled {
        // Interruptor «Modificación» apagado: ni mutantes ni comandos en
        // background (task_start cuenta como mutación).
        return tools
            .iter()
            .filter(|t| !tool_is_mutating(&fn_name(t)))
            .cloned()
            .collect();
    }
    if spec.plan_mode && !spec.plan_approved {
        // Plan mode: solo lectura hasta la aprobación. Un subconjunto vacío
        // NO vuelve a la lista completa: lista vacía y el modelo propone.
        return tools
            .iter()
            .filter(|t| !tool_is_mutating(&fn_name(t)))
            .cloned()
            .collect();
    }
    if spec.allow_shell || !spec.is_file_task() {
        return tools.to_vec();
    }
    let mut out: Vec<serde_json::Value> = Vec::with_capacity(tools.len());
    for t in tools {
        let name = normalize_native_tool_name(&fn_name(t));
        if matches!(
            name.as_str(),
            NATIVE_TOOL_RUN_POWERSHELL
                | NATIVE_TOOL_RUN_CMD
                | TOOL_SHELL_POWERSHELL
                | TOOL_SHELL_CMD
        ) {
            // v0.1.79 (B3/C2): si el usuario pidió DEMOSTRAR ejecutando, la
            // herramienta no se oculta; el veto shell-como-editor sigue vivo.
            if spec.execution_expected {
                out.push(t.clone());
            }
            continue;
        }
        out.push(t.clone());
    }
    if out.is_empty() {
        return tools.to_vec();
    }
    out
}

/// `spanishPlan` con el provider como seam: si el plan propuesto está en
/// inglés, UNA llamada lo traduce (el plan al usuario SIEMPRE en español).
pub fn spanish_plan_with(
    ctx: &TurnContext,
    plan: estarus_rules::plan::PlanProposal,
    provider: ProviderSeam<'_>,
) -> estarus_rules::plan::PlanProposal {
    use estarus_rules::chat_result::looks_primarily_english;
    use estarus_rules::plan::{extract_plan_from_content, plan_display_text};
    let src = plan_display_text(&plan);
    if src.trim().is_empty() || !looks_primarily_english(&src) {
        return plan;
    }
    if ctx.is_cancelled() {
        return plan;
    }
    let messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: "Traduce al español el plan del usuario. Conserva el significado, las listas, las rutas de archivo y los nombres propios. Devuelve SOLO un bloque `<!--PLAN-->` con: Obxectivo, Pasos (uno por línea, cada uno empezando con -) y Archivos (rutas, una por línea). Sin comentarios fuera del bloque.".to_string(),
            ..Default::default()
        },
        ChatMessage {
            role: "user".to_string(),
            content: src.clone(),
            ..Default::default()
        },
    ];
    let Ok(result) = provider.complete_tools(ctx, "", &messages, &[], 0.2, 0, "") else {
        return plan;
    };
    let out = estarus_rules::tool_parse::strip_tool_calls_from_content(&result.content);
    let out = out.trim().to_string();
    if out.is_empty() || out == src {
        return plan;
    }
    extract_plan_from_content(&out)
}

/// `roundWithoutCalls`: la ronda cuyo resultado no trajo llamadas de
/// herramienta. Clarify, propuesta de plan, cierre por TaskDone, goal
/// reviewer, frenos de archivo abierto, rescates del harness y nudges.
#[allow(clippy::too_many_arguments)]
pub fn round_without_calls(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    _planning: bool,
    provider: ProviderSeam<'_>,
    cowork: &crate::stores::cowork::CoworkStore,
    plan_gate: &super::plan::PlanApprovalGate,
    persist: Option<&crate::stores::cowork::CoworkStore>,
    dispatch: Option<super::salvage_app::ToolDispatch<'_>>,
    force_rewrite: Option<super::salvage_app::ForceRewriteCtxSeam<'_>>,
    #[allow(unused_variables)] computer_names: &[String],
) -> TurnOutcome {
    use estarus_rules::chat_result::{
        finalize_assistant_text, looks_like_asks_to_continue, looks_like_intent_to_start_work,
        looks_like_work_narration, take_user_recap,
    };
    use estarus_rules::goal::{goal_continue_nudge, should_retract_and_continue};
    use estarus_rules::loop_helpers::cursor_style_user_summary;
    use estarus_rules::plan::{
        extract_plan_from_content, plan_approval_exec_nudge, plan_display_text,
    };
    use estarus_rules::reviewer::{
        decide_goal_reviewer_action, goal_reviewer_nudge, model_stopped,
        parse_goal_reviewer_result, GoalReviewerAction,
    };
    use estarus_rules::salvage::should_keep_file_nudging;
    use estarus_rules::task_spec::ensure_canonical_html_target;
    use estarus_rules::tool_parse::strip_tool_calls_from_content;
    use estarus_rules::types::{
        MAX_EMPTY_NUDGES, MAX_GOAL_CONTINUE_NUDGES, MAX_INSPECT_ROUNDS, MAX_THOUGHT_ONLY_ROUNDS,
    };

    const NUDGE_TRAS_ASK: &str = "Tu último mensaje anuncia el trabajo pero no has ejecutado ninguna herramienta todavía. Continúa la tarea que pidió el usuario en su respuesta: usa las herramientas necesarias (list_dir, read_file, write_file, run_powershell…) y termínala de verdad.";

    let st = &mut r.st;
    st.thought_only_rounds += 1;
    let visible = strip_tool_calls_from_content(&result.content);
    let final_res = finalize_assistant_text(visible.trim(), &r.last_reasoning);
    let mut recap = take_user_recap(&final_res.content);
    // Una ristra degenerada («(1,1)/(1,-1)…» ×90) JAMÁS es recap.
    recap = estarus_rules::chat_result::strip_degenerate_loop(&recap);

    // Tras una ask_user respondida, un stop de SOLO TEXTO sin herramientas
    // desde entonces es el ANUNCIO del trabajo, no un resultado (bug 06/10).
    if st.ask_answered
        && r.steps.len() as i32 == st.ask_answered_at_steps
        && st.empty_nudges < MAX_EMPTY_NUDGES
    {
        st.empty_nudges += 1;
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: NUDGE_TRAS_ASK.to_string(),
            ..Default::default()
        });
        return turn_continue();
    }

    if r.spec.kind == TaskKind::Clarify && !st.ask_answered {
        if recap.trim().is_empty() {
            recap = clarify_after_incomplete_work(&r.history, &r.spec, &r.steps);
        }
        return turn_finish_out(&recap, "clarify", true);
    }

    // Plan mode: el modelo dejó de llamar herramientas → propuso el plan.
    if r.spec.plan_mode && !r.spec.plan_approved {
        let plan = extract_plan_from_content(&final_res.content);
        let plan = spanish_plan_with(&r.ctx, plan, provider);
        let plan_step = AgentToolStep {
            name: "plan".to_string(),
            title: "Plan propuesto".to_string(),
            content: plan_display_text(&plan),
            ..Default::default()
        };
        r.steps.push(plan_step);
        let mut ultimo = r.steps.last_mut().unwrap().clone();
        annotate_and_emit_tool_step(&mut ultimo, "plan", "{}", &r.ctx, &r.turn_budget, persist);
        *r.steps.last_mut().unwrap() = ultimo;
        super::plan::persist_session_plan(cowork, &r.turn_goal.session_id, &plan, false);
        let approved = super::plan::await_plan_approval(
            plan_gate,
            Some(cowork),
            super::turn_context::can_emit_events(),
            &r.turn_goal.session_id,
            &r.turn_goal.turn_id,
            &plan,
            || r.ctx.is_cancelled(),
            0,
        );
        let Ok(approved) = approved else {
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(
                    &r.spec,
                    &r.steps,
                    "la aprobación del plan no está disponible",
                ),
                "failed",
                false,
            );
        };
        if !approved {
            // Rechazo no es un fallo: es una pausa interactiva.
            super::plan::clear_pending_plan(cowork, &r.turn_goal.session_id);
            return turn_direct_out(
                "Plan rechazado. Cuéntame qué ajustar o repite la petición.",
                None,
            );
        }
        super::plan::persist_session_plan(cowork, &r.turn_goal.session_id, &plan, true);
        r.spec.plan_approved = true;
        r.spec.plan_text = plan.raw.trim().to_string();
        r.spec.goal_mode = true; // la ejecución del plan corre sin pausas
        r.ctx.task_spec = Some(r.spec.clone());
        r.openai_tools = filter_open_ai_tools(&r.spec, &r.step_tools, &[]);
        st.thought_only_rounds = 0;
        st.empty_nudges = 0;
        st.disable_think = false;
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: plan_approval_exec_nudge(&plan),
            ..Default::default()
        });
        return turn_continue();
    }

    // El cierre «done» por TaskDone NO puede adelantar al verificador cuando
    // el modelo para aquí mismo (turn2-0161).
    if estarus_rules::done::task_done(&r.spec, &r.steps)
        && !(r.spec.goal_mode && r.spec.is_file_task() && model_stopped(result))
    {
        if recap.trim().is_empty() {
            recap = cursor_style_user_summary(&r.steps);
        }
        if r.spec.goal_mode && looks_like_asks_to_continue(&recap) {
            recap = cursor_style_user_summary(&r.steps);
        }
        return turn_finish_out(&recap, "done", true);
    }

    // Modo-Zcode: el stop del modelo ES la señal; el reviewer audita antes.
    if r.spec.goal_mode && r.spec.is_file_task() && model_stopped(result) {
        let verdict_parsed = crate::agent::reviewer_app::goal_reviewer_messages(
            &r.spec,
            &r.steps,
            &r.messages,
            &recap,
        );
        let verdict_raw =
            provider.complete_tools(&r.ctx, &r.model, &verdict_parsed, &[], 0.2, 0, "");
        let (verdict, ok) = match verdict_raw {
            Ok(content) => (parse_goal_reviewer_result(&content.content), true),
            Err(_) => (None, false),
        };
        let verdict_v = verdict.unwrap_or_default();
        match decide_goal_reviewer_action(&verdict_v, ok, st.reviewer_rounds) {
            GoalReviewerAction::Continue => {
                st.reviewer_rounds += 1;
                st.empty_nudges = 0;
                st.thought_only_rounds = 0;
                r.messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: goal_reviewer_nudge(&verdict_v.next_action),
                    ..Default::default()
                });
                return turn_continue();
            }
            GoalReviewerAction::TrustStop | GoalReviewerAction::Done => {
                // El «confiamos en el stop» jamás se salta el disco abierto.
                if estarus_rules::done::file_task_disk_open(&r.spec, &r.steps) {
                    st.goal_continue_rounds += 1;
                    if st.goal_continue_rounds >= MAX_GOAL_CONTINUE_NUDGES {
                        return turn_finish_out(
                            &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El verificador dio por cerrado el archivo, pero seguía incompleto en disco. Puedes enviar «continúa» para reintentar."),
                            "failed",
                            false,
                        );
                    }
                    r.messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: goal_continue_nudge(&r.spec, &r.steps),
                        ..Default::default()
                    });
                    return turn_continue();
                }
                // orbe-partículas: el anuncio sin parche se empuja igual.
                if looks_like_work_narration(&recap) || looks_like_intent_to_start_work(&recap) {
                    st.goal_continue_rounds += 1;
                    if st.goal_continue_rounds >= MAX_GOAL_CONTINUE_NUDGES {
                        return turn_finish_out(
                            &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo anunció un cambio y se paró sin ejecutarlo. Puedes enviar «continúa» para reintentar."),
                            "failed",
                            false,
                        );
                    }
                    r.messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: goal_continue_nudge(&r.spec, &r.steps),
                        ..Default::default()
                    });
                    return turn_continue();
                }
                if recap.trim().is_empty() {
                    recap = cursor_style_user_summary(&r.steps);
                }
                if looks_like_asks_to_continue(&recap) {
                    recap = cursor_style_user_summary(&r.steps);
                }
                return turn_finish_out(&recap, "done", true);
            }
        }
    }

    if r.spec.goal_mode
        && r.spec.is_file_task()
        && should_retract_and_continue(&r.spec, &recap, &r.steps, &r.history, &r.prompt)
    {
        // Modo Objetivo: no nos rendimos mientras el objetivo no se cumple.
        st.goal_continue_rounds += 1;
        if st.goal_continue_rounds >= MAX_GOAL_CONTINUE_NUDGES {
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo se quedó empujando el objetivo sin completarlo en disco. Puedes enviar «continúa» para reintentar."),
                "failed",
                false,
            );
        }
        st.empty_nudges += 1;
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: goal_continue_nudge(&r.spec, &r.steps),
            ..Default::default()
        });
        return turn_continue();
    }

    if !r.spec.is_file_task() {
        // Archivo en construcción manifiestamente abierto (neuro-viz).
        if !r.spec.plan_mode
            && estarus_rules::turn_intent::file_build_visibly_open(&r.prompt, &r.history, &r.steps)
        {
            if st.empty_nudges < MAX_EMPTY_NUDGES {
                st.empty_nudges += 1;
                let nudge = super::harness::continue_file_build_nudge(&r.steps);
                r.messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: nudge,
                    ..Default::default()
                });
                return turn_continue();
            }
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(
                    &r.spec,
                    &r.steps,
                    "El archivo en construcción seguía manifiestamente abierto.",
                ),
                "failed",
                false,
            );
        }
        if !recap.trim().is_empty() {
            // org2-0163 (2.ª vez): solo queda «pidió cambios y no hizo ninguno».
            if r.spec.mutation_expected
                && !estarus_rules::turn_intent::steps_contain_successful_file_mutation(&r.steps)
            {
                return turn_finish_out(
                    "",
                    "La petición requería cambios en disco, pero el modelo solo devolvió texto.",
                    false,
                );
            }
            return turn_finish_out(&recap, "done", true);
        }
        if r.spec.is_inspect_task() {
            st.disable_think = true;
            if st.inspect_rounds >= MAX_INSPECT_ROUNDS {
                return turn_finish_out(
                    "No pude generar una valoración fiable del archivo. La lectura sí terminó; vuelve a intentarlo con otro modelo.",
                    "failed",
                    false,
                );
            }
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: "Tu salida anterior era razonamiento interno. Responde directamente en español con la valoración final y sin herramientas.".to_string(),
                ..Default::default()
            });
            return turn_continue();
        }
    }

    // Modo confianza: el stop del modelo ES el fin del turno.
    if r.trust {
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(
                &r.spec,
                &r.steps,
                "El modelo cerró el turno sin completar la tarea. Envía «continúa» para reintentar.",
            ),
            "failed",
            false,
        );
    }
    st.empty_nudges += 1;
    // No se devuelven planes largos en inglés al contexto (refuerzan el stall).
    if !r.trust && st.empty_nudges >= 1 && r.spec.is_file_task() {
        ensure_canonical_html_target(&mut r.spec);
        r.ctx.task_spec = Some(r.spec.clone());
        if let Some(force_rewrite) = force_rewrite {
            let rewritten = force_rewrite(&r.ctx, &r.spec);
            if !rewritten.is_empty() {
                for paso in rewritten {
                    let nombre = paso.name.clone();
                    r.steps.push(paso.clone());
                    let mut ultimo = paso;
                    annotate_and_emit_tool_step(
                        &mut ultimo,
                        &nombre,
                        "{}",
                        &r.ctx,
                        &r.turn_budget,
                        persist,
                    );
                    *r.steps.last_mut().unwrap() = ultimo;
                    r.messages.push(ChatMessage {
                        role: "tool".to_string(),
                        name: nombre,
                        content: r.steps.last().unwrap().content.clone(),
                        ..Default::default()
                    });
                }
                st.empty_nudges = 0;
                st.thought_only_rounds = 0;
                let nudge = super::harness::continue_file_build_nudge(&r.steps);
                r.messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: nudge,
                    ..Default::default()
                });
                return turn_continue();
            }
        }
        // Model dumped a music/JS plan into Pensó — harness applies one chunk.
        let patched = crate::agent::salvage_app::harness_apply_thought_chunk(
            &r.spec,
            &r.last_reasoning,
            dispatch,
        );
        if !patched.is_empty() {
            for paso in patched {
                let nombre = paso.name.clone();
                r.steps.push(paso.clone());
                let mut ultimo = paso;
                annotate_and_emit_tool_step(
                    &mut ultimo,
                    &nombre,
                    "{}",
                    &r.ctx,
                    &r.turn_budget,
                    persist,
                );
                *r.steps.last_mut().unwrap() = ultimo;
                r.messages.push(ChatMessage {
                    role: "tool".to_string(),
                    name: nombre,
                    content: r.steps.last().unwrap().content.clone(),
                    ..Default::default()
                });
            }
            st.empty_nudges = 0;
            st.thought_only_rounds = 0;
            let nudge = super::harness::continue_file_build_nudge(&r.steps);
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: nudge,
                ..Default::default()
            });
            return turn_continue();
        }
    }
    if st.thought_only_rounds >= MAX_THOUGHT_ONLY_ROUNDS {
        if r.spec.goal_mode && !estarus_rules::done::task_done(&r.spec, &r.steps) {
            // Modo Objetivo: seguimos empujando con freno contado.
            st.goal_continue_rounds += 1;
            if st.goal_continue_rounds >= MAX_GOAL_CONTINUE_NUDGES {
                return turn_finish_out(
                    &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo se quedó empujando el objetivo sin completarlo en disco. Puedes enviar «continúa» para reintentar."),
                    "failed",
                    false,
                );
            }
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: goal_continue_nudge(&r.spec, &r.steps),
                ..Default::default()
            });
            return turn_continue();
        }
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo se quedó pensando sin llamar herramientas. Pare para no llenar el contexto."),
            "failed",
            false,
        );
    }
    if !r.trust && st.thought_only_rounds >= 2 {
        st.disable_think = true;
    }
    if st.empty_nudges >= MAX_EMPTY_NUDGES {
        if (should_keep_file_nudging(&r.spec, &r.steps) || r.spec.goal_mode)
            && st.thought_only_rounds < MAX_THOUGHT_ONLY_ROUNDS
        {
            let mut nudge =
                estarus_rules::runtime_helpers::force_tool_nudge(&r.spec, st.thought_only_rounds);
            if r.spec.goal_mode {
                nudge = goal_continue_nudge(&r.spec, &r.steps);
            }
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: nudge,
                ..Default::default()
            });
            return turn_continue();
        }
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(
                &r.spec,
                &r.steps,
                "El modelo dejó de usar herramientas sin terminar el archivo.",
            ),
            "failed",
            false,
        );
    }
    let nudge = estarus_rules::runtime_helpers::force_tool_nudge(&r.spec, st.empty_nudges);
    r.messages.push(ChatMessage {
        role: "user".to_string(),
        content: nudge,
        ..Default::default()
    });
    turn_continue()
}

// ---------------------------------------------------------------------------
// Ronda con llamadas (agent_core_turn_runner.go, roundWithCalls)
// ---------------------------------------------------------------------------

/// `askUserAnswerFromSteps`: la respuesta real del usuario a una ask_user de
/// mitad de turno (es una NUEVA instrucción).
pub fn ask_user_answer_from_steps(steps: &[AgentToolStep]) -> String {
    use estarus_rules::natives::{normalize_native_tool_name, NATIVE_TOOL_ASK_USER};
    for step in steps {
        if normalize_native_tool_name(&step.name) != NATIVE_TOOL_ASK_USER {
            continue;
        }
        let content = step.content.trim();
        if !content.starts_with("Respuesta del usuario:") {
            continue;
        }
        if content.contains("no llegó respuesta del usuario")
            || content.contains("turno detenido mientras se esperaba")
        {
            continue;
        }
        return content
            .strip_prefix("Respuesta del usuario:")
            .unwrap_or(content)
            .trim()
            .to_string();
    }
    String::new()
}

/// `trailingJunkMutations`: cuántas mutaciones de archivo, contando desde el
/// final, salieron cortadas sin código útil.
pub fn trailing_junk_mutations(steps: &[AgentToolStep]) -> usize {
    use estarus_rules::loop_helpers::is_file_mutating_tool;
    let mut n = 0;
    for step in steps.iter().rev() {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let blob = format!(
            "{}\n{}",
            step.content,
            step.details.clone().unwrap_or_default()
        );
        if super::native_tools::looks_like_truncation_junk(&blob)
            || blob.to_lowercase().contains("venía cortado")
        {
            n += 1;
            continue;
        }
        break;
    }
    n
}

/// `restrictAfterAlternatingNudge`: el nudge y el esquema van juntos — fuera
/// web_search/web_fetch/todo_write de la ronda siguiente.
pub fn restrict_after_alternating_nudge(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    use estarus_rules::natives::{
        normalize_native_tool_name, NATIVE_TOOL_TODO_WRITE, NATIVE_TOOL_WEB_FETCH,
        NATIVE_TOOL_WEB_SEARCH,
    };
    let out: Vec<serde_json::Value> = tools
        .iter()
        .filter(|t| {
            let name = t
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("");
            !matches!(
                normalize_native_tool_name(name).as_str(),
                NATIVE_TOOL_WEB_SEARCH | NATIVE_TOOL_WEB_FETCH | NATIVE_TOOL_TODO_WRITE
            )
        })
        .cloned()
        .collect();
    if out.is_empty() {
        return tools.to_vec();
    }
    out
}

/// `roundWithCalls`: la ronda que trajo llamadas de herramienta — tope de
/// shell, eventos observables, rompe-firmas, ejecución del lote (el despacho
/// es el seam `execute_batch` de F8), re-clasificación tras ask_user, frenos
/// de truncamiento y de búsqueda, cierre por disco.
#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
pub fn round_with_calls(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    calls: &[estarus_rules::types_chat::ChatToolCall],
    planning: bool,
    #[allow(unused_variables)] provider: ProviderSeam<'_>,
    execute_batch: ExecuteBatchSeam<'_>,
    policy: &super::policy::AgentPolicyStore,
    persist: Option<&crate::stores::cowork::CoworkStore>,
    computer_names: &[String],
    model_vision: bool,
) -> TurnOutcome {
    use super::tools::{TOOL_SHELL_CMD, TOOL_SHELL_POWERSHELL};
    use crate::agent::native_tools::tool_fail;
    use estarus_rules::loop_helpers::{
        last_write_path_from_steps, sanitize_tool_calls_for_history, trailing_search_steps,
    };
    use estarus_rules::natives::{
        normalize_native_tool_name, NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL,
        NATIVE_TOOL_TASK_START, NATIVE_TOOL_TODO_READ, NATIVE_TOOL_TODO_WRITE,
    };
    use estarus_rules::types::{
        MAX_EMPTY_NUDGES, MAX_IDENTICAL_FAIL_ROUNDS, MAX_INCOMPLETE_MUTATION_NUDGES,
        MAX_NON_MUTATING_FILE_ROUNDS, MAX_SHELL_PER_TURN, MAX_THOUGHT_ONLY_ROUNDS,
    };

    let st = &mut r.st;
    // v0.1.80 (refinar-vs-dsh, B1): la agenda no es trabajo. Una tanda solo
    // de todo_write/todo_read sigue contando thought-only y recibe empuje.
    let mut progress_only = true;
    for call in calls {
        if !matches!(
            normalize_native_tool_name(&call.function.name).as_str(),
            NATIVE_TOOL_TODO_WRITE | NATIVE_TOOL_TODO_READ
        ) {
            progress_only = false;
        }
    }
    if progress_only {
        st.thought_only_rounds += 1;
        if st.thought_only_rounds >= MAX_THOUGHT_ONLY_ROUNDS {
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo se quedó solo actualizando la agenda sin llamar herramientas de trabajo. Pare para no llenar el contexto."),
                "failed",
                false,
            );
        }
        if st.empty_nudges < MAX_EMPTY_NUDGES {
            st.empty_nudges += 1;
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: "La agenda quedó actualizada, pero esta ronda no trajo ninguna herramienta de trabajo. No vuelvas a anunciar: ejecuta ahora las herramientas que faltan (read_file, apply_patch, write_file, run_powershell) para terminar la tarea.".to_string(),
                ..Default::default()
            });
        }
    } else {
        st.thought_only_rounds = 0;
        st.empty_nudges = 0;
    }
    let safe_calls = sanitize_tool_calls_for_history(calls);
    r.messages.push(ChatMessage {
        role: "assistant".to_string(),
        content: estarus_rules::tool_parse::strip_tool_calls_from_content(&result.content),
        tool_calls: safe_calls,
        ..Default::default()
    });

    let skip_exec = super::harness::tool_batch_truncated(&result.finish_reason, calls);
    let mut fallback = last_write_path_from_steps(&r.steps);
    if fallback.is_empty() {
        fallback = r.spec.target_file.clone();
    }

    // Cap shell spam even if policy left shell available.
    let mut filtered: Vec<estarus_rules::types_chat::ChatToolCall> =
        Vec::with_capacity(calls.len());
    for call in calls {
        let name = normalize_native_tool_name(&call.function.name);
        if matches!(
            name.as_str(),
            NATIVE_TOOL_RUN_POWERSHELL
                | NATIVE_TOOL_RUN_CMD
                | TOOL_SHELL_POWERSHELL
                | TOOL_SHELL_CMD
                | NATIVE_TOOL_TASK_START
        ) {
            // v0.1.79: con ExecutionExpected el shell NO es editor, es
            // demostración — se deja correr (con tope).
            if st.take_shell(
                r.spec.allow_shell || r.spec.execution_expected,
                MAX_SHELL_PER_TURN,
            ) {
                let mut step = tool_fail(
                    &name,
                    &format!(
                        "Límite de shell en este turno ({}). Usa read_file / apply_patch / write_file.",
                        MAX_SHELL_PER_TURN
                    ),
                );
                let args = call.function.arguments.clone();
                r.steps.push(step.clone());
                annotate_and_emit_tool_step(
                    r.steps.last_mut().unwrap(),
                    &name,
                    &args,
                    &r.ctx,
                    &r.turn_budget,
                    persist,
                );
                r.messages.push(ChatMessage {
                    role: "tool".to_string(),
                    name: name.clone(),
                    tool_call_id: call.id.clone(),
                    content: step.content.clone(),
                    ..Default::default()
                });
                let _ = &mut step;
                continue;
            }
        }
        filtered.push(call.clone());
    }

    // Observable start (Hermes-style) antes de ejecutar; cancel entre tools.
    for call in &filtered {
        let prev = super::harness::tool_preview(
            &r.ctx,
            &call.function.name,
            &call.function.arguments,
            &AgentToolStep {
                name: call.function.name.clone(),
                ..Default::default()
            },
        );
        if super::turn_context::can_emit_events() {
            super::turn_context::emit_turn_event(
                &r.ctx,
                "ai:tool-event",
                serde_json::json!({
                    "phase": "start",
                    "name": normalize_native_tool_name(&call.function.name),
                    "title": call.function.name,
                    "preview": prev,
                }),
            );
            super::harness::emit_chat_status(&r.ctx, &call.function.name);
        }
    }
    // Rompe-firmas repetidas: la misma tanda tres veces → se exige otro enfoque.
    let sig = super::turn_state::batch_signature(&filtered);
    let batch: Vec<AgentToolStep>;
    if st.batch_repeated(&sig) {
        batch = filtered
            .iter()
            .map(|call| {
                tool_fail(
                    &call.function.name,
                    "Haz repetido exactamente la misma llamada 3 veces seguidas y el resultado no cambia. NO la repitas otra vez: revisa el error anterior y usa un enfoque distinto (otra ruta, otra herramienta, o pregunta al usuario).",
                )
            })
            .collect();
    } else {
        batch = execute_batch(
            &r.ctx,
            &filtered,
            &r.tools.clone(),
            &fallback,
            skip_exec,
            &r.permission.clone(),
        );
        // A2: una tanda sobre la misma tanda que fue TODA fallos no es
        // estancamiento; la racha solo cuenta tandas con algún resultado.
        st.note_batch_fails(super::turn_state::batch_all_failed(&batch));
    }
    // Racha de tandas IDÉNTICAS que fallaron ENTERAS (nudge en 3, parada en 4).
    let fail_streak = st.note_identical_failures(&sig, super::turn_state::batch_all_failed(&batch));
    for (call, step) in filtered.iter().zip(batch.iter()) {
        let args = call.function.arguments.clone();
        let vision = model_vision;
        r.steps.push(step.clone());
        annotate_and_emit_tool_step(
            r.steps.last_mut().unwrap(),
            &call.function.name,
            &args,
            &r.ctx,
            &r.turn_budget,
            persist,
        );
        r.messages.push(chat_tool_message_for(
            &call.function.name,
            &call.id,
            step,
            vision,
        ));
        if r.ctx.is_cancelled() {
            continue;
        }
    }

    // Freno de tandas idénticas fallidas: nudge a la tercera, parada a la
    // cuarta. Nunca antes: los dos primeros reintentos son legítimos (A2).
    if fail_streak >= MAX_IDENTICAL_FAIL_ROUNDS {
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "La misma llamada falló cuatro veces seguidas con el mismo error. Pare para no llenar el contexto: revisa el error o cambia de enfoque (otra ruta, otra herramienta)."),
            "failed",
            false,
        );
    }
    if fail_streak >= MAX_IDENTICAL_FAIL_ROUNDS - 1 {
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: "Llevas tres rondas pidiendo EXACTAMENTE la misma llamada y falla igual cada vez. Repetirla no va a funcionar: NO la llames otra vez. O usas un enfoque distinto (otra ruta, otra herramienta como write_file/apply_patch), o dices al usuario el bloqueo concreto y terminas.".to_string(),
            ..Default::default()
        });
    }

    // Freno de alternancia sin mutación (paridad OpenHands alternating):
    // nudge en la séptima ronda, parada honesta en la décima.
    if r.spec.is_file_task() && !r.trust && !planning {
        let non_mut = st.note_non_mutating_round(
            estarus_rules::turn_intent::steps_contain_successful_file_mutation(&r.steps),
        );
        if non_mut >= MAX_NON_MUTATING_FILE_ROUNDS {
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El modelo pasó diez rondas buscando y actualizando la agenda sin escribir ningún archivo. Pare para no llenar el contexto: tiene suficiente información; que escriba ya con write_file/apply_patch o diga el bloqueo concreto."),
                "failed",
                false,
            );
        } else if non_mut == MAX_NON_MUTATING_FILE_ROUNDS - 3 {
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: "Llevas siete rondas de búsquedas y agenda sin escribir nada en disco. Ya sabes suficiente: PROHIBIDO web_search, web_fetch y todo_write. Llama a write_file AHORA con el primer archivo completo, y sigue con el resto.".to_string(),
                ..Default::default()
            });
            // El nudge y el esquema van juntos (0.1.164).
            r.openai_tools = restrict_after_alternating_nudge(&r.openai_tools);
        }
    }

    let runaway = estarus_rules::write_guard::file_build_runaway_reason(&r.spec, &r.steps);
    if !runaway.is_empty() {
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, &runaway),
            "failed",
            false,
        );
    }

    // Respuesta real del usuario a mitad de turno (ask_user): NUEVA instrucción.
    let answered = ask_user_answer_from_steps(&batch);
    if !answered.is_empty() {
        st.ask_answered = true;
        st.ask_answered_at_steps = r.steps.len() as i32;
        if matches!(
            r.spec.kind,
            TaskKind::Clarify | TaskKind::None | TaskKind::Inspect
        ) {
            let mut reclassified = estarus_rules::task_spec::infer_task_spec(
                &format!("{}\\n\\n[El usuario eligió]: {}", r.prompt, answered),
                &r.history,
                &r.root,
            );
            if matches!(reclassified.kind, TaskKind::Clarify | TaskKind::None) {
                // La respuesta corta no basta para inferir: trabajo genérico.
                reclassified.kind = TaskKind::General;
            }
            // Conserva los gates del turno (objetivo/plan/modificación).
            estarus_rules::goal::apply_goal_to_spec(&mut reclassified, &r.turn_goal);
            estarus_rules::goal::apply_plan_to_spec(&mut reclassified, &r.turn_goal);
            r.spec = reclassified;
            r.ctx.task_spec = Some(r.spec.clone());
            crate::stores::turn_journal::update_turn_journal_spec_session(
                &r.turn_goal.session_id,
                &r.turn_goal.turn_id,
                &r.spec,
            );
            r.turn_budget.arm(r.spec.is_file_task(), false);
            let dest = policy.bind_turn_file_destination(
                &r.turn_goal.session_id,
                &r.spec.display_prompt(),
                &r.root,
            );
            if !dest.is_empty() {
                r.root = dest;
                r.ctx.turn_root = Some(r.root.clone());
            }
            // El filtro se calculó con el spec viejo: recomputar.
            if r.remote_turn.is_none() {
                r.openai_tools = filter_open_ai_tools(&r.spec, &r.step_tools, computer_names);
            }
        }
    }

    if trailing_junk_mutations(&r.steps) >= 2 {
        let path = last_write_path_from_steps(&r.steps);
        if !path.is_empty() {
            super::partial_write::scrub_truncation_placeholders(&path);
        }
        return turn_finish_out(
            &estarus_rules::done::honest_stop_message(
                &r.spec,
                &r.steps,
                "Los parches salían cortados y no añadían código útil.",
            ),
            "failed",
            false,
        );
    }

    if r.spec.is_file_task() && !r.trust && r.turn_budget.exhausted() && !st.search_nudge_sent {
        st.search_nudge_sent = true;
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: "Límite de búsquedas. PROHIBIDO grep, find y web_search. Llama apply_patch o edit_file YA con un cambio concreto al archivo.".to_string(),
            ..Default::default()
        });
    } else if r.spec.is_inspect_task()
        && (r.turn_budget.exhausted() || r.turn_budget.inspection_exhausted())
        && !st.search_nudge_sent
    {
        st.search_nudge_sent = true;
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: "Inspección suficiente. No llames más herramientas; responde ahora con una valoración concreta en español.".to_string(),
            ..Default::default()
        });
    }

    if r.spec.is_file_task()
        && !r.trust
        && trailing_search_steps(&r.steps) >= 6
        && !estarus_rules::turn_intent::steps_contain_successful_file_mutation(&r.steps)
    {
        // Fase de plan: «demasiadas lecturas» empuja la propuesta del plan.
        if planning {
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: "Exploración suficiente. Propone el plan en español con <!--PLAN-->; no llames más herramientas.".to_string(),
                ..Default::default()
            });
        } else {
            r.messages.push(ChatMessage {
                role: "user".to_string(),
                content: "Demasiadas lecturas seguidas sin editar. PROHIBIDO read_file/grep. Llama apply_patch AHORA.".to_string(),
                ..Default::default()
            });
        }
    }

    estarus_rules::runtime_helpers::sync_spec_target_from_steps(&mut r.spec, &r.steps);
    r.ctx.task_spec = Some(r.spec.clone());

    // El disco es la verdad: artículo cerrado con solo residuos → finalizar
    // AHORA, no otra ronda contra un documento ya cerrado.
    let (new_steps, cerrado) = crate::agent::finalize::finalize_closed_artifact(&r.spec, &r.steps);
    if cerrado {
        r.steps = new_steps;
        if r.steps.last().map(|s| s.name.as_str()) == Some("finalizar") {
            let mut ultimo = r.steps.last().unwrap().clone();
            annotate_and_emit_tool_step(
                &mut ultimo,
                "finalizar",
                "{}",
                &r.ctx,
                &r.turn_budget,
                persist,
            );
            *r.steps.last_mut().unwrap() = ultimo;
        }
    }

    if estarus_rules::done::task_done(&r.spec, &r.steps) {
        return turn_finish_out(&final_recap(&r.messages, &r.steps, &r.spec), "done", true);
    }

    if r.spec.is_file_task()
        && estarus_rules::turn_intent::steps_contain_successful_file_mutation(&r.steps)
    {
        let reason = estarus_rules::salvage::incomplete_mutation_reason(&r.spec, &r.steps);
        if !reason.is_empty() {
            if r.trust {
                return turn_finish_out(
                    &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, &reason),
                    "failed",
                    false,
                );
            }
            if st.incomplete_mutation_nudges < MAX_INCOMPLETE_MUTATION_NUDGES {
                st.incomplete_mutation_nudges += 1;
                let mut nudge = format!(
                    "{reason} Prohibido responder «Hecho». Sigue con apply_patch hasta completarlo. Prohibido scene.js."
                );
                if estarus_rules::salvage::prompt_wants_launcher_expansion(&r.spec.display_prompt())
                {
                    nudge.push_str("\\n");
                    nudge.push_str(&estarus_rules::salvage::launcher_patch_nudge(
                        &estarus_rules::done::resolve_target_file(&r.spec, &r.steps),
                    ));
                }
                r.messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: nudge,
                    ..Default::default()
                });
                return turn_continue();
            }
            return turn_finish_out(
                &estarus_rules::done::honest_stop_message(&r.spec, &r.steps, &reason),
                "failed",
                false,
            );
        }
    }
    turn_continue()
}

// ---------------------------------------------------------------------------
// Bootstrap del turno y rescates de arranque (agent_core_turn.go + fs_actions)
// ---------------------------------------------------------------------------

/// El despacho de UNA herramienta del pipeline completo (el
/// `executeNativeToolContext` de Go): (ctx, nombre, argsJSON, sessionTools).
/// Lo conecta el orquestador F8.
pub type DispatchToolSeam<'a> =
    &'a mut (dyn FnMut(&TurnContext, &str, &str, &[String]) -> AgentToolStep + 'static);

/// `forceRewriteCorruptedHTML` (agent_fs_actions.go): el HTML corrupto se
/// sobrescribe con un esqueleto limpio (voxel si el prompt lo pide) + el
/// marcador CONTINUE. `undo` = `snapshotBeforeTool`; `notify` = el aviso UI
/// (`emitAgentChanges`, F8).
pub fn force_rewrite_corrupted_html(
    ctx: &TurnContext,
    spec: &TaskSpec,
    undo: Option<&super::undo::AgentUndoStore>,
    notify: Option<&dyn Fn()>,
) -> Vec<AgentToolStep> {
    use estarus_rules::natives::NATIVE_TOOL_WRITE_FILE;
    use estarus_rules::partial::continue_marker_in;
    let mut spec = spec.clone();
    estarus_rules::task_spec::ensure_canonical_html_target(&mut spec);
    let mut path = spec.target_file.trim().to_string();
    if path.is_empty() {
        path = estarus_rules::done::resolve_target_file(&spec, &[]);
    }
    if path.is_empty() || estarus_rules::task_spec::is_bare_desktop_index_html(&path) {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read(&path) else {
        return Vec::new();
    };
    let content = String::from_utf8_lossy(&raw).to_string();
    let lower = content.to_lowercase();
    let mut corrupt = estarus_rules::fs_helpers::html_looks_agent_corrupted(&content);
    if !corrupt {
        // Stall recovery: volcados grandes de Three.js con restos de planeación.
        corrupt = spec.kind == TaskKind::FileFix
            && raw.len() > 5000
            && (lower.contains("@@next@@")
                || lower.contains("i'll write")
                || lower.contains("<style>...</style>")
                || lower.contains("// everything"));
    }
    if !corrupt {
        return Vec::new();
    }
    let pl = spec.display_prompt().to_lowercase();
    let mut body = super::fs_actions::html_generic_scaffold().to_string();
    if super::fs_actions::wants_voxel_scaffold(&pl)
        || lower.contains("pagoda")
        || lower.contains("voxel")
        || lower.contains("cerezo")
    {
        body = super::fs_actions::html_voxel_scaffold().to_string();
    }
    if continue_marker_in(&body).is_empty() {
        body = format!(
            "{}\n{}\n",
            body.trim_end_matches(['\r', '\n']),
            super::partial_write::marker_for_path(&path)
        );
    }
    if let Some(undo) = undo {
        undo.snapshot_before_tool(&ctx.identity.session_id, NATIVE_TOOL_WRITE_FILE, &[&path]);
    }
    if std::fs::write(&path, &body).is_err() {
        return vec![AgentToolStep {
            name: NATIVE_TOOL_WRITE_FILE.to_string(),
            title: "Escribir archivo".to_string(),
            content: format!("ERROR reescribiendo {path}: no se pudo escribir"),
            ..Default::default()
        }];
    }
    if let Some(notify) = notify {
        notify();
    }
    let base = std::path::Path::new(&path)
        .file_name()
        .map(|b| b.to_string_lossy().to_string())
        .unwrap_or_default();
    let paso = AgentToolStep {
        name: NATIVE_TOOL_WRITE_FILE.to_string(),
        title: "Escribir archivo".to_string(),
        content: super::partial_write::append_build_followup(
            &format!(
                "HTML corrupto sobrescrito con esqueleto limpio ({} bytes).\nRuta: {}\nSigue con apply_patch.",
                body.len(),
                path
            ),
            &path,
        ),
        details: Some(super::native_tools::file_add_diff(&base, &body)),
        preview: Some(base),
        ..Default::default()
    };
    vec![paso]
}

/// `seedExistingFileReadAt`: carga el HTML en disco que el usuario pidió
/// arreglar, para que el modelo no se atasque pidiendo «la salida de lectura».
pub fn seed_existing_file_read_at(
    ctx: &TurnContext,
    path: &str,
    steps: &[AgentToolStep],
    session_tools: &[String],
    dispatch: DispatchToolSeam<'_>,
) -> Option<AgentToolStep> {
    use estarus_rules::natives::NATIVE_TOOL_READ_FILE;
    let path = path.trim();
    if path.is_empty() || estarus_rules::task_spec::is_bare_desktop_index_html(path) {
        return None;
    }
    if estarus_rules::fs_helpers::steps_already_have_successful_read(steps) {
        return None;
    }
    if std::fs::metadata(path).is_err() {
        return None;
    }
    let args = serde_json::json!({"path": path}).to_string();
    let step = dispatch(ctx, NATIVE_TOOL_READ_FILE, &args, session_tools);
    if step.content.trim().to_lowercase().starts_with("error") {
        return None;
    }
    Some(step)
}

/// `seedExistingFileRead`: la variante que busca el HTML en la carpeta destino.
pub fn seed_existing_file_read(
    ctx: &TurnContext,
    prompt: &str,
    steps: &[AgentToolStep],
    workspace_root: &str,
    session_tools: &[String],
    dispatch: DispatchToolSeam<'_>,
) -> Option<AgentToolStep> {
    let lower = prompt.trim().to_lowercase();
    if !estarus_rules::fs_helpers::wants_modify_file(&lower)
        || estarus_rules::fs_helpers::wants_create_file(&lower)
    {
        return None;
    }
    if estarus_rules::fs_helpers::steps_already_have_successful_read(steps) {
        return None;
    }
    let root = workspace_root.trim();
    let dest = estarus_rules::fs_helpers::resolve_create_destination(prompt, root);
    // Nunca sembrar un Desktop\index.html pelado cuando la tarea nombró carpeta.
    if estarus_rules::task_spec::is_bare_user_home_dir(&dest) {
        return None;
    }
    let path = estarus_rules::fs_helpers::find_existing_html_in_dir(&dest);
    if path.is_empty() || estarus_rules::task_spec::is_bare_desktop_index_html(&path) {
        return None;
    }
    seed_existing_file_read_at(ctx, &path, steps, session_tools, dispatch)
}

/// `bootstrapInspectTask`: la lectura sembrada de la tarea de inspección.
#[allow(clippy::too_many_arguments)]
pub fn bootstrap_inspect_task(
    ctx: &TurnContext,
    spec: &TaskSpec,
    session_tools: &[String],
    mut steps: Vec<AgentToolStep>,
    mut messages: Vec<ChatMessage>,
    dispatch: DispatchToolSeam<'_>,
    budget: &super::search_budget::SearchTurnBudget,
    persist: Option<&crate::stores::cowork::CoworkStore>,
) -> (Vec<AgentToolStep>, Vec<ChatMessage>) {
    use estarus_rules::natives::NATIVE_TOOL_READ_FILE;
    if estarus_rules::fs_helpers::steps_already_have_successful_read(&steps) {
        return (steps, messages);
    }
    let path = spec.target_file.trim().to_string();
    if path.is_empty() || !std::path::Path::new(&path).exists() {
        return (steps, messages);
    }
    let args = format!(
        "{{\"path\":\"{}\",\"mode\":\"review\"}}",
        path.replace('"', "\\\"")
    );
    let step = dispatch(ctx, NATIVE_TOOL_READ_FILE, &args, session_tools);
    steps.push(step.clone());
    let mut ultimo = steps.last().unwrap().clone();
    annotate_and_emit_tool_step(
        &mut ultimo,
        NATIVE_TOOL_READ_FILE,
        &args,
        ctx,
        budget,
        persist,
    );
    *steps.last_mut().unwrap() = ultimo;
    // Rol user, no tool: esta lectura previa del harness NO tiene un tool_use
    // del asistente que emparejar.
    messages.push(ChatMessage {
        role: "user".to_string(),
        name: NATIVE_TOOL_READ_FILE.to_string(),
        content: format!("[Lectura previa del harness de {path}]\n{}", step.content),
        ..Default::default()
    });
    (steps, messages)
}

/// `bootstrapFileTask` — Hermes-style: ruta pegajosa + reescritura corrupta
/// propiedad del harness. En modo confianza no siembra nada.
#[allow(clippy::too_many_arguments)]
pub fn bootstrap_file_task(
    ctx: &TurnContext,
    mut spec: TaskSpec,
    mut steps: Vec<AgentToolStep>,
    mut messages: Vec<ChatMessage>,
    trust: bool,
    session_tools: &[String],
    workspace_root: &str,
    dispatch: DispatchToolSeam<'_>,
    undo: Option<&super::undo::AgentUndoStore>,
    notify: Option<&dyn Fn()>,
    budget: &super::search_budget::SearchTurnBudget,
    persist: Option<&crate::stores::cowork::CoworkStore>,
) -> (TaskSpec, Vec<AgentToolStep>, Vec<ChatMessage>) {
    // Modo confianza: sin lecturas sembradas ni reescrituras del harness.
    if trust {
        return (spec, steps, messages);
    }
    macro_rules! append_tool {
        ($step:expr, $args:expr) => {{
            let args_json: &str = $args;
            let paso: AgentToolStep = $step;
            steps.push(paso.clone());
            let mut ultimo = steps.last().unwrap().clone();
            annotate_and_emit_tool_step(&mut ultimo, &paso.name, args_json, ctx, budget, persist);
            *steps.last_mut().unwrap() = ultimo;
            // Contexto del harness como user, sin tool_call_id huérfano.
            messages.push(ChatMessage {
                role: "user".to_string(),
                name: paso.name.clone(),
                content: format!(
                    "[Acción previa del harness: {}]\n{}",
                    paso.name, paso.content
                ),
                ..Default::default()
            });
        }};
    }

    if spec.kind == TaskKind::FileFix {
        let rewritten = force_rewrite_corrupted_html(ctx, &spec, undo, notify);
        if !rewritten.is_empty() {
            for paso in rewritten {
                append_tool!(paso, "{}");
            }
            if let Some(seeded) =
                seed_existing_file_read_at(ctx, &spec.target_file, &steps, session_tools, dispatch)
            {
                append_tool!(seeded, "{\"path\":\"\"}");
            }
            let nudge = super::harness::continue_file_build_nudge(&steps);
            messages.push(ChatMessage {
                role: "user".to_string(),
                content: nudge,
                ..Default::default()
            });
            return (spec, steps, messages);
        }

        let seeded =
            seed_existing_file_read_at(ctx, &spec.target_file, &steps, session_tools, dispatch)
                .or_else(|| {
                    let s = seed_existing_file_read(
                        ctx,
                        &spec.display_prompt(),
                        &steps,
                        workspace_root,
                        session_tools,
                        dispatch,
                    )?;
                    // Que un Desktop\index.html pelado no pise la ruta pegajosa.
                    let p =
                        estarus_rules::runtime_helpers::extract_path_from_tool_content(&s.content);
                    if !p.is_empty() && !estarus_rules::task_spec::is_bare_desktop_index_html(&p) {
                        let folder = estarus_rules::fs_helpers::extract_folder_name(
                            &spec.display_prompt(),
                            &spec.display_prompt().to_lowercase(),
                        );
                        if folder.is_empty() || p.to_lowercase().contains(&folder.to_lowercase()) {
                            spec.target_file = p;
                        }
                    }
                    Some(s)
                });
        if let Some(seeded) = seeded {
            append_tool!(seeded, "{\"path\":\"\"}");
            let content = steps.last().map(|s| s.content.clone()).unwrap_or_default();
            if estarus_rules::fs_helpers::html_looks_agent_corrupted(&content) {
                let rewritten = force_rewrite_corrupted_html(ctx, &spec, undo, notify);
                if !rewritten.is_empty() {
                    for paso in rewritten {
                        append_tool!(paso, "{}");
                    }
                    let nudge = super::harness::continue_file_build_nudge(&steps);
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: nudge,
                        ..Default::default()
                    });
                    return (spec, steps, messages);
                }
                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: estarus_rules::runtime_helpers::corrupt_rewrite_nudge(&spec),
                    ..Default::default()
                });
                return (spec, steps, messages);
            }
        }
    }

    let planning = spec.plan_mode && !spec.plan_approved;
    let nudge = start_work_nudge(&spec, planning);
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: nudge,
        ..Default::default()
    });
    (spec, steps, messages)
}

// ---------------------------------------------------------------------------
// runEstarusCoreTurn: preparación + bucle (agent_core_turn.go)
// ---------------------------------------------------------------------------

/// Todos los servicios del `App` que consume el lazo. El orquestador F8 los
/// construye una vez por turno: el proveedor (F6), el despacho de herramientas
/// (permisos→hooks→sandbox→contrato→undo→bitácora) y los stores de F3.
pub struct CoreTurnServices<'a> {
    /// `agentProvider()` — el seam del proveedor (F6 lo implementa).
    pub provider: ProviderSeam<'a>,
    /// `executeToolCallBatch` (despacho del lote).
    pub execute_batch: ExecuteBatchSeam<'a>,
    /// `executeNativeToolContext` (despacho de UNA herramienta para bootstrap).
    pub dispatch_tool: DispatchToolSeam<'a>,
    /// El despacho para el salvage de Pensó (`harnessApplyThoughtChunk`).
    pub dispatch_salvage: Option<super::salvage_app::ToolDispatch<'a>>,
    pub cowork: &'a crate::stores::cowork::CoworkStore,
    pub policy: &'a super::policy::AgentPolicyStore,
    pub plan_gate: &'a super::plan::PlanApprovalGate,
    pub undo: Option<&'a super::undo::AgentUndoStore>,
    /// `workspaceRootForSessionID`.
    pub workspace_root_for_session: &'a dyn Fn(&str) -> String,
    /// La superficie OpenAI ya montada (`openaiToolsForSession`).
    pub step_tools: Vec<serde_json::Value>,
    /// Los nombres de las herramientas de control del ordenador activas.
    pub computer_names: &'a [String],
    /// `modelVisionEnabled`.
    pub model_vision: bool,
    /// `modelContextWindow`.
    pub ctx_window: i32,
    /// `agentRoundLimit` (perfil o maxAgentRounds).
    pub round_limit: i32,
    /// `coreProfileTrustMode`.
    pub trust: bool,
    /// `runCodeOffered`.
    pub run_code_offered: bool,
    /// El interruptor maestro del control del ordenador.
    pub computer_use_on: bool,
    /// La sección «### Skills» ya montada.
    pub skills_block: String,
    /// El bloque de instrucciones del usuario ya montado.
    pub instructions_block: String,
    /// Las máquinas autorizadas del panel de Conexiones (`remoteAuthorizedHosts`).
    pub bridge_hosts: Vec<crate::agent::bridge::RemoteHost>,
    /// La cuenta GitHub activa (None = sin cuenta).
    pub github_account: Option<crate::infra::github::GithubAccountEntry>,
    /// El taller remoto del turno: (máquina, carpeta). None = turno local.
    pub remote_turn: Option<(crate::agent::bridge::RemoteHost, String)>,
    /// El data dir de la bitácora.
    pub data_dir: String,
    /// Cierres del finish (stores reales de F8; None = sin App).
    pub finalize_todos: Option<&'a dyn Fn()>,
    pub reset_plan: Option<&'a dyn Fn()>,
    pub write_transcript: Option<&'a dyn Fn(&str)>,
    pub emit_final: Option<&'a dyn Fn(&str)>,
    /// El aviso UI tras mutaciones del harness (`emitAgentChanges`, F8).
    pub notify_changes: Option<&'a dyn Fn()>,
    /// `forceRewriteCorruptedHTML` con los servicios ya atados (undo + aviso).
    pub force_rewrite: Option<super::salvage_app::ForceRewriteCtxSeam<'a>>,
}

/// El resultado del turno (el `(content, stop, steps, err)` de Go).
pub type CoreTurnResult = FinishedTurn;

/// `finishTurn` + el cierre de la política del turno, en un solo punto para
/// que el reborrow del proveedor quede acotado.
fn finish_and_end(
    r: &mut CoreTurnRunner,
    services: &mut CoreTurnServices<'_>,
    sid: &str,
    content: &str,
    stop: &str,
    done: bool,
) -> CoreTurnResult {
    let mut fs = FinishServices {
        finalize_todos: services.finalize_todos,
        reset_plan: services.reset_plan,
        provider: &mut *services.provider,
        write_transcript: services.write_transcript,
        emit_final: services.emit_final,
    };
    let out = finish_turn(r, content, stop, done, &mut fs);
    services.policy.end_turn(sid, &r.ctx.identity.turn_id);
    out
}

/// `runEstarusCoreTurn` — el lazo de turno de EstarusCore: herramientas
/// observables, cancelación interrumpible, política de archivos y parada
/// honesta con errores reales.
#[allow(clippy::too_many_arguments)]
pub fn run_core_turn(
    services: &mut CoreTurnServices<'_>,
    model: &str,
    prompt: &str,
    history: &[CoworkMessage],
    tools: &[String],
    permission: &str,
    pre_steps: &[AgentToolStep],
    turn_goal: estarus_rules::types::AgentTurnOptions,
) -> CoreTurnResult {
    let mut r = CoreTurnRunner {
        model: model.to_string(),
        prompt: prompt.to_string(),
        history: history.to_vec(),
        tools: tools.to_vec(),
        permission: permission.to_string(),
        turn_goal: turn_goal.clone(),
        steps: pre_steps.to_vec(),
        ..Default::default()
    };
    // La carpeta del turno es la de SU conversación: sin elección no hay
    // carpeta y nunca se hereda la de otro chat.
    let mut sid = r.ctx.identity.session_id.clone();
    if sid.is_empty() {
        sid = turn_goal.session_id.clone();
    }
    r.root = (services.workspace_root_for_session)(&sid);
    let sid_final = if r.ctx.identity.session_id.is_empty() {
        sid.clone()
    } else {
        r.ctx.identity.session_id.clone()
    };
    services
        .policy
        .begin_turn(&sid_final, &r.ctx.identity.turn_id, permission, &r.root);

    r.spec = estarus_rules::task_spec::infer_task_spec(prompt, history, &r.root);
    estarus_rules::goal::apply_goal_to_spec(&mut r.spec, &turn_goal);
    estarus_rules::goal::apply_plan_to_spec(&mut r.spec, &turn_goal);
    crate::stores::turn_journal::update_turn_journal_spec_session(
        &turn_goal.session_id,
        &turn_goal.turn_id,
        &r.spec,
    );
    r.ctx.task_spec = Some(r.spec.clone());
    r.ctx.agent_model = Some(model.to_string());
    r.turn_budget
        .arm(r.spec.is_inspect_task(), r.spec.is_inspect_task());
    if !r.spec.is_inspect_task() {
        r.turn_budget.arm(r.spec.is_file_task(), false);
    }
    let dest =
        services
            .policy
            .bind_turn_file_destination(&sid_final, &r.spec.display_prompt(), &r.root);
    if !dest.is_empty() {
        r.root = dest;
    }
    // R35 anti-regresión: la raíz del turno sembrada en el contexto.
    r.ctx.turn_root = Some(r.root.clone());

    // Perfil del motor: confianza = apenas interviene; red = redes de rescate.
    r.trust = services.trust;
    r.step_tools = services.step_tools.clone();
    r.remote_turn = services
        .remote_turn
        .as_ref()
        .map(|(host, dir)| RemoteTurnFooter {
            host: crate::agent::bridge::remote_display_name(host),
            dir: dir.clone(),
        });
    r.openai_tools = r.step_tools.clone();
    if r.remote_turn.is_none() {
        r.openai_tools = filter_open_ai_tools(&r.spec, &r.step_tools, services.computer_names);
    }
    // En fase de plan una lista vacía de herramientas es válida; los demás
    // tipos de tarea exigen al menos una.
    if r.openai_tools.is_empty()
        && r.remote_turn.is_none()
        && !(r.spec.plan_mode && !r.spec.plan_approved)
    {
        services
            .policy
            .end_turn(&sid_final, &r.ctx.identity.turn_id);
        return CoreTurnResult {
            err: Some("no hay herramientas nativas disponibles".to_string()),
            steps: r.steps,
            ..Default::default()
        };
    }

    r.messages = build_native_agent_messages(
        model,
        prompt,
        history,
        permission,
        pre_steps,
        &r.spec,
        services
            .remote_turn
            .as_ref()
            .map(|(host, dir)| (host, dir.as_str())),
        &r.root,
        &services.bridge_hosts,
        services.github_account.as_ref(),
        &services.skills_block,
        services.computer_use_on,
        &services.instructions_block,
        services.run_code_offered,
    );
    r.ctx_win = services.ctx_window;
    if r.spec.is_inspect_task() {
        r.spec.inspect_read_token_budget = super::native_tools::inspection_read_token_budget(
            r.ctx_win,
            super::model_limits::estimate_messages_tokens(&r.messages),
        );
        r.ctx.task_spec = Some(r.spec.clone());
    }

    for msg in history.iter().rev() {
        if msg.role == "assistant" && !msg.content.trim().is_empty() {
            r.last_assistant = msg.content.clone();
            break;
        }
    }

    // Clarify: respuesta del contexto previo, sin reinicio del harness.
    if r.spec.kind == TaskKind::Clarify {
        let prior = estarus_rules::turn_intent::prior_tool_context_from_history(history);
        let mut nudge =
            "El usuario pregunta sobre el turno anterior. Responde en español a SU pregunta \
con hechos concretos. NO retomes el arreglo del archivo. No llames herramientas \
salvo que pida continuar el arreglo."
                .to_string();
        if !prior.trim().is_empty() {
            nudge.push_str(&format!("\n\nContexto de acciones previas:\n{prior}"));
        }
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: nudge,
            ..Default::default()
        });
    } else if r.spec.is_file_task() {
        estarus_rules::task_spec::ensure_canonical_html_target(&mut r.spec);
        crate::stores::turn_journal::update_turn_journal_spec_session(
            &turn_goal.session_id,
            &turn_goal.turn_id,
            &r.spec,
        );
        r.ctx.task_spec = Some(r.spec.clone());
        let dest = services.policy.bind_turn_file_destination(
            &sid_final,
            &r.spec.display_prompt(),
            &r.root,
        );
        if !dest.is_empty() {
            r.root = dest;
            r.ctx.turn_root = Some(r.root.clone());
        }
        let (spec2, steps2, msgs2) = bootstrap_file_task(
            &r.ctx,
            r.spec.clone(),
            r.steps.clone(),
            r.messages.clone(),
            r.trust,
            tools,
            &r.root,
            services.dispatch_tool,
            services.undo,
            services.notify_changes,
            &r.turn_budget,
            Some(services.cowork),
        );
        r.spec = spec2;
        r.steps = steps2;
        r.messages = msgs2;
        r.ctx.task_spec = Some(r.spec.clone());
        crate::stores::turn_journal::update_turn_journal_spec_session(
            &turn_goal.session_id,
            &turn_goal.turn_id,
            &r.spec,
        );
    } else if r.spec.is_inspect_task() {
        let (steps2, msgs2) = bootstrap_inspect_task(
            &r.ctx,
            &r.spec,
            tools,
            r.steps.clone(),
            r.messages.clone(),
            services.dispatch_tool,
            &r.turn_budget,
            Some(services.cowork),
        );
        r.steps = steps2;
        r.messages = msgs2;
        let mut nudge = "Tarea de inspección de solo lectura. Da una opinión concreta en español. \
No edites archivos. No repitas lecturas ni búsquedas; usa como máximo una búsqueda adicional si falta un dato esencial."
            .to_string();
        if estarus_rules::fs_helpers::steps_already_have_successful_read(&r.steps) {
            nudge.push_str(" El contenido necesario ya está en el resultado de Leer archivo: responde sin más herramientas salvo necesidad real.");
        }
        r.messages.push(ChatMessage {
            role: "user".to_string(),
            content: nudge,
            ..Default::default()
        });
    }

    let turn_start = std::time::Instant::now();
    let mut rounds = 0i32;
    loop {
        rounds += 1;
        // Reloj de pared del turno: nunca horas (falla real del 29/09).
        let wall = turn_start.elapsed().as_millis() as u64;
        if wall > TURN_WALL_CLOCK_MS {
            let ms = format!("{} minutos", TURN_WALL_CLOCK_MS / 60_000);
            return finish_and_end(
                &mut r,
                services,
                &sid_final,
                "",
                &format!("El turno superó {ms} de trabajo continuo y se detuvo con lo hecho guardado. Envía «continúa» para seguir donde quedó."),
                false,
            );
        }
        if rounds > services.round_limit {
            // El disco es la verdad: el tope de rondas sobre un trabajo ya
            // completo cierra DONE con el resumen, no «failed».
            let planning_now = r.spec.plan_mode && !r.spec.plan_approved;
            if !planning_now && estarus_rules::done::task_done(&r.spec, &r.steps) {
                let recap = final_recap(&r.messages, &r.steps, &r.spec);
                return finish_and_end(&mut r, services, &sid_final, &recap, "done", true);
            }
            return finish_and_end(
                &mut r,
                services,
                &sid_final,
                "",
                "Se alcanzó el límite de seguridad de rondas sin completar la tarea.",
                false,
            );
        }
        // Durante la fase de plan el freno de stall no dispara.
        let planning = r.spec.plan_mode && !r.spec.plan_approved;
        if rounds > MAX_LAUNCHER_STALL_ROUNDS && r.spec.is_file_task() && !planning {
            let path = estarus_rules::done::resolve_target_file(&r.spec, &r.steps);
            if !path.is_empty()
                && (estarus_rules::salvage::enhance_goals_missing(&r.spec, &path)
                    || estarus_rules::salvage::mutation_substance_missing(&r.spec, &r.steps, &path))
            {
                let mut stop = "Tras muchos intentos el objetivo sigue sin cumplirse en disco. Puedes enviar «continúa» para reintentar.".to_string();
                let reason = estarus_rules::goal::goal_missing_reason(&r.spec, &path);
                if !reason.is_empty() {
                    stop.push_str(&format!(" Falta: {reason}."));
                }
                return finish_and_end(&mut r, services, &sid_final, "", &stop, false);
            }
        }
        if r.ctx.is_cancelled() {
            super::harness::retract_streamed_assistant(&r.ctx);
            services
                .policy
                .end_turn(&sid_final, &r.ctx.identity.turn_id);
            return CoreTurnResult {
                err: Some("generación detenida".to_string()),
                steps: r.steps,
                ..Default::default()
            };
        }

        let (new_steps, cerrado) =
            crate::agent::finalize::finalize_closed_artifact(&r.spec, &r.steps);
        if cerrado {
            r.steps = new_steps;
            if r.steps.last().map(|s| s.name.as_str()) == Some("finalizar") {
                let mut ultimo = r.steps.last().unwrap().clone();
                annotate_and_emit_tool_step(
                    &mut ultimo,
                    "finalizar",
                    "{}",
                    &r.ctx,
                    &r.turn_budget,
                    Some(services.cowork),
                );
                *r.steps.last_mut().unwrap() = ultimo;
            }
        }

        // En fase de plan el turno NO está listo por «archivo ya completo».
        if !planning && estarus_rules::done::task_done(&r.spec, &r.steps) {
            let recap = final_recap(&r.messages, &r.steps, &r.spec);
            return finish_and_end(&mut r, services, &sid_final, &recap, "done", true);
        }

        // Compactación mecánica y, si la presión persiste, resumen semántico.
        {
            let ctx_clone = r.ctx.clone();
            let data_dir = services.data_dir.clone();
            let model_owned = r.model.clone();
            let mut state = std::mem::take(&mut r.st);
            let provider = &mut *services.provider;
            let out = super::compact::compact_agent_messages_for_spec_summarized(
                &r.messages,
                r.ctx_win,
                &r.spec,
                &mut |dropped: &[ChatMessage]| {
                    super::compact_semantic::semantic_history_summary_cached(
                        &ctx_clone,
                        dropped,
                        Some(&mut state),
                        &data_dir,
                        &model_owned,
                        &mut |prompt: &[ChatMessage]| {
                            provider
                                .complete(&ctx_clone, &model_owned, prompt, 0.2, 320)
                                .ok()
                                .map(|res| res.content)
                        },
                    )
                },
            );
            r.st = state;
            r.messages = out;
        }
        r.messages = super::messages_normalize::normalize_chat_messages_for_provider(&r.messages);

        let need_tools = r.spec.is_file_task()
            && !planning
            && !estarus_rules::done::task_done(&r.spec, &r.steps)
            && r.spec.kind != TaskKind::Clarify;
        let tool_choice = r.st.tool_choice_for_round(need_tools, r.trust);
        let mut round_tools = r.turn_budget.tools_for_agent_round(&r.openai_tools);
        // Modo plan pre-aprobación: la exploración readonly tiene un límite.
        if planning {
            r.st.plan_explore_rounds += 1;
            if r.st.plan_explore_rounds >= MAX_PLAN_EXPLORE_ROUNDS {
                round_tools = Vec::new();
                if !r.st.plan_explore_nudge_sent {
                    r.st.plan_explore_nudge_sent = true;
                    r.messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: "Exploración suficiente. Propone ahora el plan en español, completo y concreto (objetivo, pasos y archivos). No llames más herramientas.".to_string(),
                        ..Default::default()
                    });
                }
            }
        }
        if r.spec.is_inspect_task() {
            r.st.inspect_rounds += 1;
            if r.st.inspect_rounds >= MAX_INSPECT_ROUNDS || r.turn_budget.inspection_exhausted() {
                round_tools = Vec::new();
                r.st.disable_think = true;
                if !r.st.inspect_final_nudge_sent {
                    r.messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: "Responde ahora con tu valoración final en español. No llames más herramientas.".to_string(),
                        ..Default::default()
                    });
                    r.st.inspect_final_nudge_sent = true;
                }
            }
        }

        let think_budget = 0;
        // El timeout de la ronda (10 min) lo aplica el proveedor (F6).
        let result = services.provider.complete_tools(
            &r.ctx,
            &r.model,
            &r.messages,
            &round_tools,
            0.3,
            think_budget,
            &tool_choice,
        );
        let result = match result {
            Ok(res) => res,
            Err(err) => {
                if r.ctx.is_cancelled() || super::harness::looks_like_canceled_turn(&err) {
                    super::harness::retract_streamed_assistant(&r.ctx);
                    services
                        .policy
                        .end_turn(&sid_final, &r.ctx.identity.turn_id);
                    return CoreTurnResult {
                        err: Some("generación detenida".to_string()),
                        steps: r.steps,
                        ..Default::default()
                    };
                }
                if r.ctx.is_cancelled() {
                    continue;
                }
                // Salvaguarda de visión: reintenta la ronda sin imágenes.
                if looks_like_image_rejection(&err) && strip_images_from_messages(&mut r.messages) {
                    super::harness::emit_chat_status(&r.ctx, "Reintentando sin imágenes…");
                    continue;
                }
                // Salvaguarda de herramientas (LM Studio sin function-calling).
                if super::harness::looks_like_tools_unsupported(&err)
                    && !r.st.tools_unsupported_tried
                {
                    r.st.tools_unsupported_tried = true;
                    super::harness::emit_chat_status(
                        &r.ctx,
                        "Reintentando sin exigir herramientas…",
                    );
                    continue;
                }
                r.st.round_errors += 1;
                let last_motor_err = super::model_limits::user_facing_motor_error(&err);
                if super::model_limits::looks_like_context_overflow(&err) {
                    r.messages =
                        super::compact::force_compact_agent_messages_for_spec(&r.messages, &r.spec);
                }
                if r.st.round_errors >= MAX_CONSECUTIVE_ERRORS {
                    if r.spec.kind == TaskKind::Clarify {
                        let recap = clarify_after_motor_fail(&r.history, &last_motor_err);
                        return finish_and_end(
                            &mut r, services, &sid_final, &recap, "clarify", true,
                        );
                    }
                    let stop = format!("El motor falló varias veces seguidas: {last_motor_err}");
                    let honesto =
                        estarus_rules::done::honest_stop_message(&r.spec, &r.steps, &stop);
                    return finish_and_end(&mut r, services, &sid_final, &honesto, "failed", false);
                }
                super::harness::emit_chat_status(&r.ctx, "Reintentando…");
                super::harness::wait_agent_retry(&r.ctx.cancelled);
                continue;
            }
        };
        // v0.1.94: una respuesta 200 con SSE vacío va igual que un error.
        if estarus_rules::reviewer::looks_like_empty_motor_report(&result) {
            r.st.round_errors += 1;
            if r.st.round_errors >= MAX_CONSECUTIVE_ERRORS {
                let honesto = estarus_rules::done::honest_stop_message(&r.spec, &r.steps, "El motor está devolviendo respuestas vacías. Espera unos segundos y envía «continúa», o prueba con otro modelo.");
                return finish_and_end(&mut r, services, &sid_final, &honesto, "failed", false);
            }
            super::harness::emit_chat_status(&r.ctx, "Respuesta vacía del motor, reintentando…");
            super::harness::wait_agent_retry(&r.ctx.cancelled);
            continue;
        }
        r.st.round_errors = 0;

        if !result.reasoning.is_empty() {
            r.last_reasoning = result.reasoning.clone();
            super::harness::emit_thought_to_steps(&mut r.steps, &result.reasoning);
        }

        let mut calls = result.tool_calls.clone();
        if calls.is_empty() {
            calls = estarus_rules::tool_parse::parse_tool_calls_from_content(&result.content);
        }
        if calls.is_empty() && !result.reasoning.is_empty() {
            calls = estarus_rules::tool_parse::parse_tool_calls_from_content(&result.reasoning);
        }

        let outcome = if calls.is_empty() {
            round_without_calls(
                &mut r,
                &result,
                planning,
                &mut *services.provider,
                services.cowork,
                services.plan_gate,
                Some(services.cowork),
                services.dispatch_salvage.as_deref_mut(),
                services.force_rewrite,
                services.computer_names,
            )
        } else {
            round_with_calls(
                &mut r,
                &result,
                &calls,
                planning,
                &mut *services.provider,
                &mut *services.execute_batch,
                services.policy,
                Some(services.cowork),
                services.computer_names,
                services.model_vision,
            )
        };
        // apply ejecuta la decisión de la rama contra el bucle.
        match outcome.kind {
            TurnOutcomeKind::Continue => {}
            TurnOutcomeKind::Finish => {
                return finish_and_end(
                    &mut r,
                    services,
                    &sid_final,
                    &outcome.content,
                    &outcome.stop,
                    outcome.done,
                );
            }
            TurnOutcomeKind::Direct => {
                services
                    .policy
                    .end_turn(&sid_final, &r.ctx.identity.turn_id);
                return CoreTurnResult {
                    content: outcome.content,
                    steps: r.steps,
                    err: outcome.err,
                    ..Default::default()
                };
            }
        }
    }
}

// ---------------------------------------------------------------------------
// El cierre del turno: finishTurn (agent_core_turn_runner.go)
// ---------------------------------------------------------------------------

/// `translateUserRecapIfEnglish` con el provider como seam: si el recap del
/// usuario está en inglés, UNA llamada lo traduce al español.
pub fn translate_user_recap_if_english_with(
    ctx: &TurnContext,
    text: &str,
    provider: ProviderSeam<'_>,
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
    let Ok(result) = provider.complete_tools(ctx, "", &messages, &[], 0.2, 0, "") else {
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
    /// El proveedor del turno (`agentProvider()`) para el resumen final y la
    /// traducción del recap.
    pub provider: ProviderSeam<'a>,
    /// `writeTurnTranscript` (la carpeta de logs).
    pub write_transcript: Option<&'a dyn Fn(&str)>,
    /// `emitFinalAssistantFor` — persistencia + `ai:chat-done`.
    pub emit_final: Option<&'a dyn Fn(&str)>,
}

impl<'a> FinishServices<'a> {
    /// Sin servicios (rama `a == nil` de los tests de Go): el proveedor que
    /// pica el caller.
    pub fn none(provider: ProviderSeam<'a>) -> Self {
        Self {
            finalize_todos: None,
            reset_plan: None,
            provider,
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
        let recap = request_final_summary_with(&r.ctx, &r.model, &r.messages, services.provider);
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
        content = translate_user_recap_if_english_with(&r.ctx, &content, services.provider);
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

    /// Stub de proveedor para los tests de cierre (el providerOverride de Go).
    #[derive(Default)]
    struct TestProvider {
        tools_result: ChatToolsResult,
        llamadas: usize,
    }
    impl TestProvider {
        fn panico() -> Self {
            Self::default()
        }
    }
    impl crate::agent::provider_adapter::ProviderAdapter for TestProvider {
        fn complete(
            &mut self,
            _ctx: &TurnContext,
            _model: &str,
            _messages: &[ChatMessage],
            _temperature: f64,
            _max_tokens: i32,
        ) -> Result<estarus_rules::chat_result::ChatResult, String> {
            Ok(estarus_rules::chat_result::ChatResult::default())
        }
        fn complete_tools(
            &mut self,
            _ctx: &TurnContext,
            _model: &str,
            _messages: &[ChatMessage],
            _tools: &[serde_json::Value],
            _temperature: f64,
            _max_tokens: i32,
            _tool_choice: &str,
        ) -> Result<ChatToolsResult, String> {
            self.llamadas += 1;
            Ok(self.tools_result.clone())
        }
    }
    use estarus_rules::chat_result::finalize_assistant_text;
    use estarus_rules::types::{
        MAX_IDENTICAL_FAIL_ROUNDS, MAX_INCOMPLETE_MUTATION_NUDGES, MAX_INSPECT_ROUNDS,
        MAX_LAUNCHER_STALL_ROUNDS, MAX_NON_MUTATING_FILE_ROUNDS, MAX_PLAN_EXPLORE_ROUNDS,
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
        let mut p_no = TestProvider::panico();
        assert_eq!(
            request_final_summary_with(&cancelado, "m", &messages, &mut p_no),
            ""
        );
        // Salida que no parece cierre → "".
        let mut p_mal = TestProvider {
            tools_result: ChatToolsResult {
                content: "Hmm, hay tensión entre los estilos…".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let no_cierre = request_final_summary_with(&ctx, "m", &messages, &mut p_mal);
        assert_eq!(no_cierre, "");
        // Cierre real → el texto saneado.
        let mut p_ok = TestProvider {
            tools_result: ChatToolsResult {
                content: "Listo. Creé index.html con el canvas animado.".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let cierre = request_final_summary_with(&ctx, "m", &messages, &mut p_ok);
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

    /// Provider scriptado (el `scriptedAgentProvider` de los tests Go).
    struct ScriptedProvider {
        results: std::sync::Mutex<Vec<ChatToolsResult>>,
        llamadas: usize,
        /// El esquema que vio en cada ronda (el `alternNudgeProvider` de Go).
        tool_names: std::sync::Mutex<Vec<Vec<String>>>,
    }
    impl ScriptedProvider {
        fn tool_call(name: &str, args: serde_json::Value) -> ChatToolsResult {
            ChatToolsResult {
                tool_calls: vec![estarus_rules::types_chat::ChatToolCall {
                    id: "c1".into(),
                    call_type: "function".into(),
                    index: 0,
                    function: estarus_rules::types_chat::ChatToolCallFunction {
                        name: name.into(),
                        arguments: args.to_string(),
                    },
                }],
                finish_reason: "tool_calls".into(),
                ..Default::default()
            }
        }
    }
    impl Default for ScriptedProvider {
        fn default() -> Self {
            Self {
                results: std::sync::Mutex::new(Vec::new()),
                llamadas: 0,
                tool_names: std::sync::Mutex::new(Vec::new()),
            }
        }
    }
    impl crate::agent::provider_adapter::ProviderAdapter for ScriptedProvider {
        fn complete(
            &mut self,
            _ctx: &TurnContext,
            _model: &str,
            _messages: &[ChatMessage],
            _temperature: f64,
            _max_tokens: i32,
        ) -> Result<estarus_rules::chat_result::ChatResult, String> {
            Ok(estarus_rules::chat_result::ChatResult::default())
        }
        fn complete_tools(
            &mut self,
            _ctx: &TurnContext,
            _model: &str,
            _messages: &[ChatMessage],
            _tools: &[serde_json::Value],
            _temperature: f64,
            _max_tokens: i32,
            _tool_choice: &str,
        ) -> Result<ChatToolsResult, String> {
            self.llamadas += 1;
            self.tool_names.lock().unwrap().push(
                _tools
                    .iter()
                    .filter_map(|t| {
                        t.get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(|n| n.as_str())
                            .map(String::from)
                    })
                    .collect(),
            );
            let mut q = self.results.lock().unwrap();
            if q.is_empty() {
                return Ok(ChatToolsResult {
                    content: String::new(),
                    finish_reason: "stop".into(),
                    ..Default::default()
                });
            }
            Ok(q.remove(0))
        }
    }

    #[test]
    fn test_v2_write_file_end_to_end() {
        // Espejo de TestV2WriteFileEndToEnd: el lazo con un provider scriptado
        // escribe index.html (ruta relativa contra la carpeta de trabajo) y
        // cierra «done» con el recap.
        let dir = crate::tests_support::temp_dir("core_e2e");
        let mut provider = ScriptedProvider::default();
        provider
            .results
            .lock()
            .unwrap()
            .push(ScriptedProvider::tool_call(
                estarus_rules::natives::NATIVE_TOOL_WRITE_FILE,
                serde_json::json!({
                    "path": "index.html",
                    "content": "<!DOCTYPE html><html><body><h1>Hola</h1></body></html>"
                }),
            ));
        provider.results.lock().unwrap().push(ChatToolsResult {
            content: "Listo. Creé index.html con un saludo en la carpeta de trabajo.".into(),
            finish_reason: "stop".into(),
            ..Default::default()
        });

        let policy =
            crate::agent::policy::AgentPolicyStore::at_path(std::path::PathBuf::from(&dir));
        let cowork = crate::stores::cowork::CoworkStore::with_dir(std::path::PathBuf::from(&dir));
        let plan_gate = crate::agent::plan::PlanApprovalGate::new();
        let dir_for_root = dir.clone();
        let mut services = CoreTurnServices {
            provider: &mut provider,
            execute_batch: &mut |ctx: &TurnContext,
                                 calls: &[estarus_rules::types_chat::ChatToolCall],
                                 _session_tools: &[String],
                                 _fallback: &str,
                                 _skip_exec: bool,
                                 _permission: &str|
             -> Vec<AgentToolStep> {
                // El despacho mínimo del test: write_file real contra la raíz.
                let mut out = Vec::new();
                for call in calls {
                    let name =
                        estarus_rules::natives::normalize_native_tool_name(&call.function.name);
                    if name == estarus_rules::natives::NATIVE_TOOL_WRITE_FILE {
                        if let Ok(args) =
                            serde_json::from_str::<serde_json::Value>(&call.function.arguments)
                        {
                            let raw = args["path"].as_str().unwrap_or_default();
                            let content = args["content"].as_str().unwrap_or_default();
                            let path = ctx.turn_root.clone().unwrap_or_default()
                                + "\\"
                                + raw.trim_start_matches(['\\', '/']);
                            if std::fs::write(&path, content).is_ok() {
                                out.push(AgentToolStep {
                                    name: name.clone(),
                                    title: "Escribir archivo".into(),
                                    content: format!(
                                        "Archivo escrito correctamente: {}\nRuta: {}",
                                        raw, path
                                    ),
                                    preview: Some(raw.to_string()),
                                    ..Default::default()
                                });
                                continue;
                            }
                        }
                    }
                    out.push(crate::agent::native_tools::tool_fail(
                        &name,
                        "no soportada en el test",
                    ));
                }
                out
            },
            dispatch_tool: &mut |_ctx: &TurnContext,
                                 _name: &str,
                                 _args: &str,
                                 _tools: &[String]|
             -> AgentToolStep {
                crate::agent::native_tools::tool_fail("noop", "no soportada en el test")
            },
            dispatch_salvage: None,
            cowork: &cowork,
            policy: &policy,
            plan_gate: &plan_gate,
            undo: None,
            workspace_root_for_session: &move |_| dir_for_root.clone(),
            step_tools: crate::agent::tools_kit::openai_tools_for_session(&Default::default()),
            computer_names: &[],
            model_vision: false,
            ctx_window: 131072,
            round_limit: 12,
            trust: false,
            run_code_offered: false,
            computer_use_on: false,
            skills_block: String::new(),
            instructions_block: String::new(),
            remote_turn: None,
            bridge_hosts: Vec::new(),
            github_account: None,
            data_dir: dir.clone(),
            finalize_todos: None,
            reset_plan: None,
            write_transcript: None,
            emit_final: None,
            notify_changes: None,
            force_rewrite: None,
        };

        let turn_goal = estarus_rules::types::AgentTurnOptions {
            session_id: "session-harness".into(),
            turn_id: "turn-harness".into(),
            ..Default::default()
        };
        let out = run_core_turn(
            &mut services,
            "fake-model",
            "Créame un html con un h1 que diga Hola",
            &[],
            &crate::agent::tools::native_loop_session_tools()
                .into_iter()
                .map(String::from)
                .collect::<Vec<String>>(),
            "full",
            &[],
            turn_goal,
        );
        assert!(out.err.is_none(), "turno falló: {:?}", out.err);
        assert!(out.content.contains("Listo"), "recap: {}", out.content);
        let path = format!("{dir}\\index.html");
        let data = std::fs::read_to_string(&path).expect("el archivo debía existir");
        assert!(data.contains("<h1>Hola</h1>"), "contenido: {data}");
        assert!(
            estarus_rules::turn_intent::steps_contain_successful_file_mutation(&out.steps),
            "falta el paso de escritura"
        );
        // El disco es la verdad: tras la escritura completa, TaskDone cierra
        // el turno sin gastar otra ronda (igual que el Go).
        assert!(provider.llamadas >= 1, "el provider debía recibir la ronda");
    }

    /// El arnés de aceptación (el `acceptanceApp` + `runAcceptanceTurn` de Go):
    /// servicios mínimos reales (policy/cowork en tempdir) + despachador que
    /// sabe ejecutar las herramientas del lazo contra el disco.
    struct Acceptance {
        dir: String,
        provider: ScriptedProvider,
    }

    impl Acceptance {
        fn new(tag: &str) -> Self {
            Self {
                dir: crate::tests_support::temp_dir(tag),
                provider: ScriptedProvider::default(),
            }
        }

        fn script(&mut self, results: Vec<ChatToolsResult>) {
            *self.provider.results.lock().unwrap() = results;
        }

        fn tool_call(name: &str, args: serde_json::Value) -> ChatToolsResult {
            ScriptedProvider::tool_call(name, args)
        }

        fn run(&mut self, prompt: &str, session_id: &str, turn_id: &str) -> FinishedTurn {
            let dir = self.dir.clone();
            let policy =
                crate::agent::policy::AgentPolicyStore::at_path(std::path::PathBuf::from(&dir));
            let cowork =
                crate::stores::cowork::CoworkStore::with_dir(std::path::PathBuf::from(&dir));
            let plan_gate = crate::agent::plan::PlanApprovalGate::new();
            let dir_for_root = dir.clone();
            let dir_for_dispatch = dir.clone();
            let mut services = CoreTurnServices {
                provider: &mut self.provider,
                execute_batch: &mut move |ctx: &TurnContext,
                                          calls: &[estarus_rules::types_chat::ChatToolCall],
                                          _tools: &[String],
                                          _fallback: &str,
                                          _skip_exec: bool,
                                          _permission: &str|
                      -> Vec<AgentToolStep> {
                    // El despacho mínimo de aceptación: las herramientas del
                    // lazo contra el disco, como el execNativeToolCore de Go.
                    calls
                        .iter()
                        .map(|call| {
                            let name = estarus_rules::natives::normalize_native_tool_name(
                                &call.function.name,
                            );
                            let args: serde_json::Value =
                                serde_json::from_str(&call.function.arguments)
                                    .unwrap_or_else(|_| serde_json::json!({}));
                            match name.as_str() {
                                estarus_rules::natives::NATIVE_TOOL_WRITE_FILE => {
                                    let raw = args["path"].as_str().unwrap_or_default();
                                    let content = args["content"].as_str().unwrap_or_default();
                                    let root = ctx.turn_root.clone().unwrap_or_default();
                                    // Ruta absoluta = tal cual; relativa = contra
                                    // la raíz del turno (R35).
                                    let path = if raw.contains(':') || raw.starts_with('/') {
                                        raw.to_string()
                                    } else {
                                        format!("{}\\{}", root, raw.trim_start_matches(['\\', '/']))
                                    };
                                    match std::fs::write(&path, content) {
                                        Ok(()) => {
                                            // El write_file real añade el followup
                                            // INCOMPLETO cuando el archivo queda con
                                            // marcador (v2-A1, agent_partial_write.go).
                                            let base = format!(
                                                "Archivo escrito correctamente: {}\nRuta: {}",
                                                raw, path
                                            );
                                            AgentToolStep {
                                                name: name.clone(),
                                                title: "Escribir archivo".into(),
                                                content: crate::agent::partial_write::append_build_followup(
                                                    &base, &path,
                                                ),
                                                preview: Some(raw.to_string()),
                                                ..Default::default()
                                            }
                                        }
                                        Err(e) => crate::agent::native_tools::tool_fail(
                                            &name,
                                            &format!("no se pudo escribir {}: {}", path, e),
                                        ),
                                    }
                                }
                                estarus_rules::natives::NATIVE_TOOL_LIST_DIR => {
                                    let path = args["path"].as_str().unwrap_or_default();
                                    let mut entries: Vec<String> = Vec::new();
                                    if let Ok(rd) = std::fs::read_dir(path) {
                                        for e in rd.flatten() {
                                            entries
                                                .push(e.file_name().to_string_lossy().to_string());
                                        }
                                    }
                                    entries.sort();
                                    AgentToolStep {
                                        name: name.clone(),
                                        title: "Listó carpeta".into(),
                                        content: if entries.is_empty() {
                                            "carpeta vacía".to_string()
                                        } else {
                                            entries.join("\n")
                                        },
                                        ..Default::default()
                                    }
                                }
                                estarus_rules::natives::NATIVE_TOOL_READ_FILE => {
                                    let path = args["path"].as_str().unwrap_or_default();
                                    match std::fs::read_to_string(path) {
                                        Ok(data) => AgentToolStep {
                                            name: name.clone(),
                                            title: "Leído archivo".into(),
                                            content: format!("{}\nRuta: {}", data.trim(), path),
                                            ..Default::default()
                                        },
                                        Err(e) => crate::agent::native_tools::tool_fail(
                                            &name,
                                            &format!("no se pudo leer {}: {}", path, e),
                                        ),
                                    }
                                }
                                estarus_rules::natives::NATIVE_TOOL_READ_SKILL => {
                                    // Catálogo vacío: read_skill siempre falla,
                                    // como el newTestSkillsStore del Go.
                                    crate::agent::native_tools::tool_fail(
                                        &name,
                                        "la skill no existe en el catálogo",
                                    )
                                }
                                estarus_rules::natives::NATIVE_TOOL_WEB_SEARCH => {
                                    let q = args["query"].as_str().unwrap_or_default();
                                    AgentToolStep {
                                        name: name.clone(),
                                        title: "Buscó".into(),
                                        content: format!("resultados para {}", q),
                                        ..Default::default()
                                    }
                                }
                                estarus_rules::natives::NATIVE_TOOL_TODO_WRITE => AgentToolStep {
                                    name: name.clone(),
                                    title: "Agenda".into(),
                                    content: "Agenda actualizada.".to_string(),
                                    ..Default::default()
                                },
                                _ => crate::agent::native_tools::tool_fail(
                                    &name,
                                    "no soportada en el arnés de aceptación",
                                ),
                            }
                        })
                        .collect()
                },
                dispatch_tool: &mut |ctx: &TurnContext,
                                     name: &str,
                                     args_json: &str,
                                     _tools: &[String]| {
                    // El despacho de UNA herramienta (bootstrap): read_file real.
                    let name_n = estarus_rules::natives::normalize_native_tool_name(name);
                    let args: serde_json::Value =
                        serde_json::from_str(args_json).unwrap_or_else(|_| serde_json::json!({}));
                    if name_n == estarus_rules::natives::NATIVE_TOOL_READ_FILE {
                        let path = args["path"].as_str().unwrap_or_default();
                        if let Ok(data) = std::fs::read_to_string(path) {
                            return AgentToolStep {
                                name: name_n.clone(),
                                title: "Leído archivo".into(),
                                content: format!("{}\nRuta: {}", data.trim(), path),
                                ..Default::default()
                            };
                        }
                    }
                    let _ = ctx;
                    crate::agent::native_tools::tool_fail(&name_n, "no soportada en el arnés")
                },
                dispatch_salvage: None,
                cowork: &cowork,
                policy: &policy,
                plan_gate: &plan_gate,
                undo: None,
                workspace_root_for_session: &move |_| dir_for_root.clone(),
                step_tools: crate::agent::tools_kit::openai_tools_for_session(
                    &crate::agent::tools_kit::ToolKitOptions {
                        session_tools: &crate::agent::tools::native_loop_session_tools()
                            .into_iter()
                            .map(String::from)
                            .collect::<Vec<String>>(),
                        git_defs: crate::agent::tools_kit::git_tool_defs(),
                        ..Default::default()
                    },
                ),
                computer_names: &[],
                model_vision: false,
                ctx_window: 131072,
                round_limit: 64,
                trust: false,
                run_code_offered: false,
                computer_use_on: false,
                skills_block: String::new(),
                instructions_block: String::new(),
                remote_turn: None,
                bridge_hosts: Vec::new(),
                github_account: None,
                data_dir: dir_for_dispatch.clone(),
                finalize_todos: None,
                reset_plan: None,
                write_transcript: None,
                emit_final: None,
                notify_changes: None,
                force_rewrite: None,
            };
            run_core_turn(
                &mut services,
                "fake-model",
                prompt,
                &[],
                &crate::agent::tools::native_loop_session_tools()
                    .into_iter()
                    .map(String::from)
                    .collect::<Vec<String>>(),
                "full",
                &[],
                estarus_rules::types::AgentTurnOptions {
                    session_id: session_id.to_string(),
                    turn_id: turn_id.to_string(),
                    ..Default::default()
                },
            )
        }
    }

    #[test]
    fn test_inspect_only_turn_stops_at_inspect_rounds() {
        // Espejo de TestInspectOnlyTurnStopsAtInspectRounds: rondas sin texto
        // ni llamadas (runes que no llegan al alambre) → el freno de
        // inspección corta en maxInspectRounds con la parada honesta.
        let mut acc = Acceptance::new("brake_inspect");
        std::fs::write(
            format!("{}\\index.html", acc.dir),
            "<!DOCTYPE html><html><body><main>Portada simple.</main></body></html>",
        )
        .unwrap();
        acc.script(vec![
            ChatToolsResult {
                finish_reason: "stop".into(),
                generated_runes: 5,
                ..Default::default()
            };
            6
        ]);
        let out = acc.run(
            "revisa el archivo y dime tu opinion",
            "s-brake-inspect",
            "t-brake-inspect",
        );
        assert!(
            acc.provider.llamadas as i32 <= MAX_INSPECT_ROUNDS + 2,
            "la inspección debía cortarse en ≤{} rondas, fueron {}: {:?}",
            MAX_INSPECT_ROUNDS + 2,
            acc.provider.llamadas as i32,
            out.content
        );
        assert!(
            out.content
                .contains("No pude generar una valoración fiable"),
            "el corte de inspección debe ser la parada honesta: {:?} / err={:?} / pasos={:?}",
            out.content,
            out.err,
            out.steps
                .iter()
                .map(|s| (
                    s.name.clone(),
                    s.content.chars().take(40).collect::<String>()
                ))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_identical_fail_loop_stops_in_four_rounds() {
        // Espejo de TestIdenticalFailLoopStopsInFourRoundds: la misma llamada
        // fallida repetida → parada honesta en maxIdenticalFailRounds.
        let mut acc = Acceptance::new("brake_identical");
        let stubborn = Acceptance::tool_call(
            estarus_rules::natives::NATIVE_TOOL_READ_SKILL,
            serde_json::json!({"name": "html-helper"}),
        );
        acc.script(vec![stubborn; 6]);
        let out = acc.run(
            "créame una carpeta \"pruebadehtml\" en el escritorio con 5 html diferentes",
            "s-loop-guard",
            "t-loop-guard",
        );
        assert!(out.err.is_some(), "debe cerrar con parada honesta");
        assert!(
            acc.provider.llamadas as i32 <= MAX_IDENTICAL_FAIL_ROUNDS + 1,
            "el freno dejó correr {} rondas (tope {})",
            acc.provider.llamadas as i32,
            MAX_IDENTICAL_FAIL_ROUNDS + 1
        );
        assert!(
            out.content.contains("misma llamada") || out.content.contains("cambia de enfoque"),
            "cierre esperado por fallos idénticos: {:?}",
            out.content
        );
    }

    #[test]
    fn test_v94_empty_motor_fuse() {
        // Espejo de TestV94EmptyMotorFuse: tres respuestas vacías seguidas →
        // parada honesta del fusible.
        let mut acc = Acceptance::new("brake_empty");
        acc.script(vec![ChatToolsResult::default(); 5]);
        let out = acc.run("créame una web de pruebas", "s-empty", "t-empty");
        assert!(out.err.is_some());
        assert!(
            out.content.contains("respuestas vacías"),
            "cierre esperado por motor vacío: {:?}",
            out.content
        );
        assert!(
            acc.provider.llamadas <= 4,
            "fueron {}",
            acc.provider.llamadas
        );
    }

    #[test]
    fn test_alternating_search_agenda_loop_stops_in_ten_rounds() {
        // Espejo de TestAlternatingSearchAgendaLoopStopsInTenRounds: 16 tandas
        // alternas agenda/búsqueda (consultas nuevas) sin una sola mutación →
        // el freno de alternancia corta en diez rondas con parada honesta.
        let mut acc = Acceptance::new("brake_alternating");
        let mut script = Vec::new();
        for i in 1..=16i32 {
            if i % 2 == 1 {
                script.push(Acceptance::tool_call(
                    estarus_rules::natives::NATIVE_TOOL_TODO_WRITE,
                    serde_json::json!({"todos": [{"content": format!("buscar ideas {i}"), "status": "in_progress"}]}),
                ));
            } else {
                script.push(Acceptance::tool_call(
                    estarus_rules::natives::NATIVE_TOOL_WEB_SEARCH,
                    serde_json::json!({"query": format!("ideas para html de prueba {i}")}),
                ));
            }
        }
        acc.script(script);
        let out = acc.run(
            "créame una carpeta \"pruebadehtml\" con 5 html diferentes",
            "s-alter",
            "t-alter",
        );
        assert!(
            acc.provider.llamadas < 16,
            "el lazo llegó al final del script sin parar: {:?}",
            out.content
        );
        assert!(
            acc.provider.llamadas as i32 <= MAX_NON_MUTATING_FILE_ROUNDS + 2,
            "el lazo hizo {} llamadas sin mutar (tope {})",
            acc.provider.llamadas as i32,
            MAX_NON_MUTATING_FILE_ROUNDS
        );
        assert!(
            out.content.contains("No se terminó") || out.content.contains("no completó"),
            "esperada parada honesta: {:?}",
            out.content
        );
        assert!(
            out.content.contains("sin escribir ningún archivo")
                || out.content.contains("diez rondas"),
            "cierre esperado por alternancia sin mutación: {:?}",
            out.content
        );
    }

    #[test]
    fn test_v95_length_disguised_pinch_fuse() {
        // Espejo de TestV95LengthDisguisedPinchFuse: finish_reason «length»
        // con CERO de producción real no es truncamiento, es un pinchazo.
        let mut acc = Acceptance::new("brake_pinch");
        acc.script(vec![
            ChatToolsResult {
                finish_reason: "length".into(),
                ..Default::default()
            };
            8
        ]);
        let out = acc.run(
            "haz una pagina sencilla en pinchado.html",
            "session-pinch",
            "turn-pinch",
        );
        assert!(out.err.is_some(), "cierre honesto, no nil");
        assert_eq!(acc.provider.llamadas, 3, "fusible maxConsecutiveErrors");
        assert!(
            out.content.contains("vacías"),
            "cierre esperado por respuestas vacías: {:?}",
            out.content
        );
    }

    #[test]
    fn test_v95_safety_repetition_blank_counts_as_empty() {
        // Espejo de TestV95SafetyRepetitionBlankCountsAsEmpty: una ronda
        // safety_repetition totalmente vacía ante el lazo ES un pinchazo,
        // aunque los runes se emitieran (5000).
        let mut acc = Acceptance::new("brake_rep");
        acc.script(vec![
            ChatToolsResult {
                finish_reason: "safety_repetition".into(),
                generated_runes: 5000,
                ..Default::default()
            };
            8
        ]);
        let out = acc.run(
            "haz una pagina sencilla en bucle.html",
            "session-rep",
            "turn-rep",
        );
        assert!(out.err.is_some(), "cierre honesto, no nil");
        assert_eq!(acc.provider.llamadas, 3, "fusible maxConsecutiveErrors");
        assert!(
            out.content.contains("vacías"),
            "cierre esperado por respuestas vacías: {:?}",
            out.content
        );
    }

    #[test]
    fn test_alternating_search_agenda_writes_when_model_works() {
        // Espejo de TestAlternatingSearchAgendaWritesWhenModelWorks: el freno
        // de alternancia SOLO caza al que nunca escribe; con mutación con
        // éxito se desarma y los cuatro archivos quedan en disco.
        let mut acc = Acceptance::new("brake_alter_ok");
        let html = "<!DOCTYPE html>\n<html><head><style>body{margin:0;background:#020617}</style></head><body><h1>Página</h1><main>Contenido real de la página de prueba con suficiente cuerpo.</main><script>console.log('lista')</script></body></html>";
        let mut llamadas: Vec<estarus_rules::types_chat::ChatToolCall> = Vec::new();
        for i in 1..=4i32 {
            llamadas.push(estarus_rules::types_chat::ChatToolCall {
                id: format!("call-{i}"),
                call_type: "function".into(),
                index: 0,
                function: estarus_rules::types_chat::ChatToolCallFunction {
                    name: estarus_rules::natives::NATIVE_TOOL_WRITE_FILE.into(),
                    arguments: serde_json::json!({
                        "path": format!("{}\\pruebadehtml\\pagina-{}.html", acc.dir, i),
                        "content": html,
                    })
                    .to_string(),
                },
            });
        }
        acc.script(vec![
            Acceptance::tool_call(
                estarus_rules::natives::NATIVE_TOOL_WEB_SEARCH,
                serde_json::json!({"query": "inspiración portadas"}),
            ),
            ChatToolsResult {
                tool_calls: llamadas,
                finish_reason: "tool_calls".into(),
                ..Default::default()
            },
            ChatToolsResult {
                content: "Listo: cuatro páginas en pruebadehtml.".into(),
                finish_reason: "stop".into(),
                ..Default::default()
            },
        ]);
        let out = acc.run(
            "créame una carpeta \"pruebadehtml\" con 4 html",
            "s-alter-ok",
            "t-alter-ok",
        );
        assert!(
            !out.content.contains("diez rondas")
                && !out.content.contains("sin escribir ningún archivo"),
            "el freno de alternancia cortó trabajo legítimo que escribía: {:?}",
            out.content
        );
        for i in 1..=4i32 {
            let path = format!("{}\\pruebadehtml\\pagina-{}.html", acc.dir, i);
            assert!(
                std::path::Path::new(&path).exists(),
                "falta {path} en disco (recap={:?})",
                out.content
            );
        }
    }

    #[test]
    fn test_alternating_nudge_restricts_next_round_tools() {
        // Espejo de TestAlternatingNudgeRestrictsNextRoundTools: el nudge del
        // freno de alternancia (ronda 7) y el esquema de la ronda siguiente no
        // pueden divergir — la octava ronda ya no ve todo_write/web_search.
        let mut acc = Acceptance::new("brake_nudge");
        let dir = acc.dir.clone();
        let mut script = Vec::new();
        for i in 1..=7i32 {
            if i % 2 == 1 {
                script.push(Acceptance::tool_call(
                    estarus_rules::natives::NATIVE_TOOL_TODO_WRITE,
                    serde_json::json!({"todos": [{"content": format!("paso {i}"), "status": "in_progress"}]}),
                ));
            } else {
                script.push(Acceptance::tool_call(
                    estarus_rules::natives::NATIVE_TOOL_WEB_SEARCH,
                    serde_json::json!({"query": format!("html de prueba {i}")}),
                ));
            }
        }
        script.push(Acceptance::tool_call(
            estarus_rules::natives::NATIVE_TOOL_WRITE_FILE,
            serde_json::json!({
                "path": format!("{}\\demo.html", dir),
                "content": "<!DOCTYPE html>\n<html><body><h1>Hola</h1></body></html>",
            }),
        ));
        script.push(ChatToolsResult {
            content: "Listo: demo.html en el escritorio.".into(),
            finish_reason: "stop".into(),
            ..Default::default()
        });
        acc.script(script);
        let out = acc.run(
            "créame un html de prueba en el escritorio",
            "s-nudge",
            "t-nudge",
        );
        let nombres = acc.provider.tool_names.lock().unwrap().clone();
        assert!(nombres.len() >= 8, "rondas: {}", nombres.len());
        // En la ronda 8 (tras el nudge) el esquema ya no ofrece lo prohibido.
        let ronda8 = &nombres[7];
        assert!(
            !ronda8
                .iter()
                .any(|n| n == "todo_write" || n == "web_search" || n == "web_fetch"),
            "la ronda 8 aún ve las herramientas prohibidas: {:?}",
            ronda8
        );
        assert!(
            ronda8.iter().any(|n| n == "write_file"),
            "la ronda 8 debe conservar write_file: {:?}",
            ronda8
        );
        assert!(
            std::path::Path::new(&format!("{}\\demo.html", dir)).exists(),
            "el archivo debía caer (recap={:?})",
            out.content
        );
        assert!(
            !out.content.contains("diez rondas"),
            "la escritura desarma el freno: {:?}",
            out.content
        );
    }

    #[test]
    fn test_incomplete_continue_marker_nudges_end_in_honest_stop() {
        // Espejo de TestIncompleteContinueMarkerNudgesEndInHonestStop: el
        // modelo escribe con marcador CONTINUE y luego solo lista; el freno
        // de mutación incompleta empuja (hasta maxIncompleteMutationNudges) y
        // cierra con parada honesta nombrando el marcador — nunca «done».
        let mut acc = Acceptance::new("brake_cont");
        let target = format!("{}\\pagoda.html", acc.dir);
        let with_marker = "<!DOCTYPE html>\n<html><head><style>body{margin:0}</style></head>\n<body><main>Contenido de la pagoda</main><!-- CONTINUE --><script>console.log(1)</script></body></html>";
        let mut script = vec![Acceptance::tool_call(
            estarus_rules::natives::NATIVE_TOOL_WRITE_FILE,
            serde_json::json!({"path": target, "content": with_marker}),
        )];
        // Las firmas de list_dir alternan para que el rompe-firmas no interfiera.
        let dir2 = format!("{}\\.", acc.dir);
        for (i, path) in [
            acc.dir.clone(),
            dir2.clone(),
            acc.dir.clone(),
            dir2.clone(),
            acc.dir.clone(),
            dir2.clone(),
            acc.dir.clone(),
        ]
        .into_iter()
        .enumerate()
        {
            let _ = i;
            script.push(Acceptance::tool_call(
                estarus_rules::natives::NATIVE_TOOL_LIST_DIR,
                serde_json::json!({"path": path}),
            ));
        }
        acc.script(script);
        let out = acc.run(
            "créame un html de una pagoda, escríbelo ya",
            "s-brake-cont",
            "t-brake-cont",
        );
        assert!(
            acc.provider.llamadas as i32 <= MAX_INCOMPLETE_MUTATION_NUDGES + 3,
            "la mutación incompleta debía cerrarse pronto, fueron {}: {:?}",
            acc.provider.llamadas,
            out.content
        );
        assert!(
            out.content.contains("No se terminó") || out.content.contains("no completó"),
            "el abandono con CONTINUE debe cerrar con parada honesta: {:?}",
            out.content
        );
        assert!(
            out.content.contains("CONTINUE"),
            "la parada debe nombrar el marcador abierto: {:?}",
            out.content
        );
        let got = std::fs::read_to_string(&target).expect("pagoda.html sigue en disco");
        assert!(
            got.contains("CONTINUE"),
            "el marcador debía quedar tal cual en disco: {got}"
        );
    }

    #[test]
    fn test_five_htmls_still_work() {
        // Espejo de TestFiveHTMLsStillWork: cinco write_file con firmas
        // distintas en UNA tanda — la racha de fallos jamás arranca y los
        // cinco archivos quedan en disco.
        let mut acc = Acceptance::new("brake_five");
        let html = "<!DOCTYPE html>\n<html><head><style>body{margin:0;background:#020617}</style></head><body><h1>Página demo</h1><main>Contenido real de la página de prueba con suficiente cuerpo.</main><script>console.log('lista')</script></body></html>";
        let mut llamadas: Vec<estarus_rules::types_chat::ChatToolCall> = Vec::new();
        for i in 1..=5i32 {
            llamadas.push(estarus_rules::types_chat::ChatToolCall {
                id: format!("call-{i}"),
                call_type: "function".into(),
                index: 0,
                function: estarus_rules::types_chat::ChatToolCallFunction {
                    name: estarus_rules::natives::NATIVE_TOOL_WRITE_FILE.into(),
                    arguments: serde_json::json!({
                        "path": format!("{}\\pruebadehtml\\pagina-{}.html", acc.dir, i),
                        "content": html,
                    })
                    .to_string(),
                },
            });
        }
        acc.script(vec![
            ChatToolsResult {
                tool_calls: llamadas,
                finish_reason: "tool_calls".into(),
                ..Default::default()
            },
            ChatToolsResult {
                content: "Listo: cinco páginas en la carpeta pruebadehtml.".into(),
                finish_reason: "stop".into(),
                ..Default::default()
            },
        ]);
        let out = acc.run(
            "créame una carpeta \"pruebadehtml\" con 5 html diferentes de lo que quieras",
            "s-five-html",
            "t-five-html",
        );
        assert!(
            !out.content.contains("misma llamada") && !out.content.contains("cambia de enfoque"),
            "el freno anti-bucle disparó sobre trabajo legítimo: {:?}",
            out.content
        );
        for i in 1..=5i32 {
            let path = format!("{}\\pruebadehtml\\pagina-{}.html", acc.dir, i);
            assert!(
                std::path::Path::new(&path).exists(),
                "falta {path} en disco (recap={:?})",
                out.content
            );
        }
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
        let mut provider = TestProvider::default();
        let mut services = FinishServices::none(&mut provider);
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
        let mut provider = TestProvider {
            tools_result: ChatToolsResult {
                content: "Listo. La web quedó en index.html con el canvas.".into(),
                ..Default::default()
            },
            llamadas: 0,
        };
        let mut services = FinishServices::none(&mut provider);
        let out = finish_turn(&mut r, "ya está", "done", true, &mut services);
        assert!(out.err.is_none());
        assert!(provider.llamadas >= 1, "el resumidor se llamó");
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
        let mut provider = TestProvider::default();
        let mut services = FinishServices::none(&mut provider);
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
        let mut provider = TestProvider::default();
        let mut services = FinishServices::none(&mut provider);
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
    fn test_build_native_agent_messages_addenda_y_extras() {
        // Espejo de TestHarnessModelAddendaLandsInAgentPromptV87 y
        // TestV2ExtraDoesNotRepeatLanguageContract.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            goal_mode: true,
            goal_text: "pagoda HTML".into(),
            prompt: "Crea una página.".into(),
            ..Default::default()
        };
        let msgs = build_native_agent_messages(
            "Qwen3.8-Flash-Next",
            "Crea una página.",
            &[],
            "full",
            &[],
            &spec,
            None,
            "C:\\tmp\\taller",
            &[],
            None,
            "",
            false,
            "",
            false,
        );
        assert!(!msgs.is_empty());
        let sys = &msgs[0].content;
        assert!(
            sys.contains("Perfil del modelo (Qwen3)"),
            "addenda qwen3 en el system"
        );
        assert_eq!(sys.matches("IDIOMA OBLIGATORIO").count(), 1);
        assert!(sys.contains("[Objetivo]"));
        assert!(sys.contains("pagoda HTML"));
        assert!(sys.contains("[Archivo]"));
        assert!(sys.contains("deshabilitad"));
        assert!(sys.contains("Carpeta de trabajo del agente"));
        assert!(sys.contains("[Kit de acciones"));
        assert!(sys.contains("`subagent`"));
        assert!(sys.contains("`todo_write`"));
        assert!(sys.contains("`ask_user`"));
        assert!(sys
            .trim_end()
            .ends_with(crate::agent::prompt::TALLER_RECENCY_CLOSE));
        // Sin modelo registrado: sin addenda.
        let msgs2 = build_native_agent_messages(
            "",
            "Crea una página.",
            &[],
            "full",
            &[],
            &spec,
            None,
            "",
            &[],
            None,
            "",
            false,
            "",
            false,
        );
        assert!(!msgs2[0].content.contains("Perfil del modelo"));
    }

    #[test]
    fn test_build_native_agent_messages_plan_y_modificacion() {
        // Fase de plan sin aprobar: solo lectura; y con Modificación apagada.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            plan_mode: true,
            plan_approved: false,
            edits_disabled: true,
            ..Default::default()
        };
        let msgs = build_native_agent_messages(
            "",
            "haz una web",
            &[],
            "full",
            &[],
            &spec,
            None,
            "",
            &[],
            None,
            "",
            false,
            "",
            false,
        );
        let sys = &msgs[0].content;
        assert!(sys.contains("[Modo plan]"));
        assert!(sys.contains("NO creas, modifiches ni borras"));
        assert!(sys.contains("fase de PLAN"));
        assert!(sys.contains("[Modificación apagada]"));
        assert!(sys.contains("NO llames write_file"));
    }

    #[test]
    fn test_build_native_agent_messages_run_code() {
        // Con la puerta de confianza abierta, el [Archivo] y el kit cambian.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            ..Default::default()
        };
        let msgs = build_native_agent_messages(
            "qwen3-30b",
            "haz una web",
            &[],
            "full",
            &[],
            &spec,
            None,
            "",
            &[],
            None,
            "",
            false,
            "",
            true,
        );
        let sys = &msgs[0].content;
        assert!(sys.contains("`run_code` SÍ está disponible"));
        assert!(sys.contains("`run_code` (PTC)"));
    }

    #[test]
    fn test_annotate_and_persist_tool_steps() {
        // El preview se rellena y el evento ai:tool-step viaja con ok/error.
        let ctx = TurnContext::with_identity("s-steps", "t-steps");
        let budget = crate::agent::search_budget::SearchTurnBudget::new();
        let mut step = AgentToolStep {
            name: "write_file".into(),
            title: "Escribir archivo".into(),
            content: "Archivo escrito correctamente: index.html\nRuta: index.html".into(),
            ..Default::default()
        };
        annotate_and_emit_tool_step(
            &mut step,
            "write_file",
            "{\"path\":\"index.html\"}",
            &ctx,
            &budget,
            None,
        );
        assert!(step.preview.is_some());
        let mut pasos = vec![
            AgentToolStep {
                name: "write_file".into(),
                content: "Archivo escrito correctamente".into(),
                ..Default::default()
            },
            AgentToolStep {
                name: "grep".into(),
                content: "Error: nada encontrado".into(),
                ..Default::default()
            },
        ];
        persist_and_emit_tool_steps(&mut pasos, "grep", "", &ctx, &budget, None);
    }

    #[test]
    fn test_translate_recap_si_ingles() {
        let ctx = TurnContext::with_identity("s-tr", "t");
        // Español: sin llamada.
        let mut p_no = TestProvider::panico();
        let es =
            translate_user_recap_if_english_with(&ctx, "Listo. La web quedó creada.", &mut p_no);
        assert_eq!(es, "Listo. La web quedó creada.");
        // Inglés: una llamada traduce.
        let mut p_tr = TestProvider {
            tools_result: ChatToolsResult {
                content: "Listo. La web quedó creada.".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let en =
            translate_user_recap_if_english_with(&ctx, "Done. The web was created.", &mut p_tr);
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
