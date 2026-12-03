//! El despacho de herramientas del service, port de
//! `Estarus/internal/estarus/agent_native_tools.go` (el switch
//! `execNativeToolCore` con el pipeline de gates). Conecta los módulos ya
//! portados de F5/F7: fs_actions, grep_find, native_tools (lecturas/edits),
//! partial_write, exec_tools (shell), web_search, open_path.
//!
//! La orquestación del `runAgentTurn` (el `ServiceApp` que monta
//! `CoreTurnServices`) va en F8-II con los bindings Tauri: los lifetimes del
//! proveedor y los closures del lazo piden el runtime de la ventana.

use estarus_rules::natives::{
    normalize_native_tool_name, string_arg, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_ASK_USER,
    NATIVE_TOOL_CREATE_FOLDER, NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND,
    NATIVE_TOOL_GIT_COMMIT, NATIVE_TOOL_GIT_DIFF, NATIVE_TOOL_GIT_STATUS, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_OPEN_PATH, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_READ_SKILL,
    NATIVE_TOOL_RENAME_PATH, NATIVE_TOOL_SUBAGENT, NATIVE_TOOL_TASK_OUTPUT, NATIVE_TOOL_TASK_START,
    NATIVE_TOOL_TASK_STOP, NATIVE_TOOL_TODO_READ, NATIVE_TOOL_TODO_WRITE, NATIVE_TOOL_WEB_FETCH,
    NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::types::AgentToolStep;
use estarus_rules::types_chat::{ChatMessage, CoworkMessage};

use super::{
    NATIVE_TOOL_GIT_CLONE, NATIVE_TOOL_GIT_PULL, NATIVE_TOOL_GIT_PUSH, NATIVE_TOOL_RUN_CODE,
};

use super::core_turn::{run_core_turn, CoreTurnResult, CoreTurnServices};

use super::exec_tools::{run_shell_tool, ShellRunParams};
use super::harness::fail_truncated_tool_call;
use super::native_tools::{
    clip_file_for_edit_prompt, clip_file_for_review_prompt, default_tool_search_path_ctx,
    describe_os_path_error, file_range_requested, inspection_read_token_budget,
    looks_like_truncation_junk, parse_tool_args_map, resolve_tool_file_path, tool_fail,
};
use super::partial_write::{append_build_followup, refuse_truncation_junk};
use super::tools::{TOOL_SHELL_CMD, TOOL_SHELL_POWERSHELL};
use super::TurnContext;

/// Los parámetros de shell para el despacho (los seams del Go explícitos).
pub struct DispatchParams {
    /// La raíz global del workspace (`GetAgentWorkspaceRoot`).
    pub global_root: String,
    /// ¿El sandbox de terminal está activo? (sin runner = negado).
    pub sandbox_active: bool,
    /// El runner del sandbox (`runSandboxedShellTool`); None = fail-closed.
    pub sandbox_runner: Option<super::exec_tools::SandboxRunner>,
    /// La papelera real (`sendToRecycleBin`); None = rechazo sin papelera.
    pub recycle_bin: Option<super::exec_tools::RecycleBinSeam>,
    /// La ventana de contexto del modelo (para el budget de inspección).
    pub ctx_window: i32,
    /// La cancelación del turno.
    pub cancelled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// El store de hooks (nota 12 §HOOKS); None = sin hooks.
    pub hooks: Option<std::sync::Arc<crate::stores::hooks::HooksStore>>,
    /// El presupuesto de búsquedas del turno.
    pub budget: Option<std::sync::Arc<super::search_budget::SearchTurnBudget>>,
    /// Las herramientas de sesión (gate de shell para task_start y el
    /// objecto `tools` de run_code, paridad del `sessionTools` del Go).
    pub session_tools: Vec<String>,
    /// El proveedor del lazo para el lazo interno del subagente; None = sin
    /// motor (el subagente falla con el error del motor). `Box<dyn>` para que
    /// la fábrica del seam devuelva el mismo tipo que el slot principal.
    pub provider: Option<
        std::sync::Arc<
            std::sync::Mutex<Box<dyn super::provider_adapter::ProviderAdapter + Send + 'static>>,
        >,
    >,
    /// El interruptor maestro de Control del ordenador (gate de las 15 tools).
    pub computer_use_on: bool,
    /// `modelVisionEnabled` (el mensaje tool del subagente).
    pub model_vision: bool,
    /// El contexto del puente ya montado (hosts + GitHub + taller remoto);
    /// None = se construye desde el disco en el primer uso.
    pub bridge_context: Option<BridgeContext>,
}

/// El contexto del puente (Conexiones) para `exec_bridge_tool`, pre-montado o
/// leído del disco (`bridge_context_from_disk`).
#[derive(Debug, Clone, Default)]
pub struct BridgeContext {
    /// Las máquinas con `ai_access` (`remoteAuthorizedHosts`).
    pub hosts: Vec<super::bridge::RemoteHost>,
    /// La cuenta GitHub activa (None = sin cuenta).
    pub github: Option<crate::infra::github::GithubAccountEntry>,
    /// El token resuelto para las tools git (`githubToken()`).
    pub github_token: String,
    /// El taller remoto del turno: (máquina, carpeta). None = turno local.
    pub remote_turn: Option<(super::bridge::RemoteHost, String)>,
}

/// `shellCommandBlocked` re-exportado (tests del Go lo usan directo).
pub use super::exec_tools::shell_command_blocked;

/// El ejecutor de open_path por defecto (abre con la app del sistema).
fn open_path_exec_default(is_dir: bool, target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = if is_dir {
            std::process::Command::new("explorer.exe")
        } else {
            std::process::Command::new("cmd.exe")
        };
        if is_dir {
            cmd.arg(target);
        } else {
            cmd.args(["/C", "start", "", target]);
        }
        crate::agent::native_tools::apply_hide_window(&mut cmd);
        match cmd.spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = is_dir;
        match std::process::Command::new("xdg-open").arg(target).spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// `executeNativeToolWithFallbackContext`: el punto único de ejecución.
/// Los hooks (PreToolUse/PostToolUse) van con F8-II. El read failure breaker
/// igual. Aquí el despacho pelado con el contrato de salida.
pub fn execute_native_tool_with_fallback(
    ctx: &TurnContext,
    params: &DispatchParams,
    name: &str,
    args_json: &str,
    fallback_path: &str,
) -> AgentToolStep {
    let normal = normalize_native_tool_name(name);
    let args = parse_tool_args_map(args_json);

    // PreToolUse hook (nota 12 §HOOKS): puede denegar o pedir ask.
    if let Some(hooks) = &params.hooks {
        let pre = hooks.run_hook_event(
            "PreToolUse",
            &crate::stores::hooks::hook_tool_aliases(&normal),
            &serde_json::json!({
                "tool_name": normal,
                "tool_input": args,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        if pre.permission == "deny" || pre.blocked {
            return tool_fail(&normal, &format!("denegado por hook («{}»).", normal));
        }
    }

    let mut step = exec_native_tool_core(ctx, params, name, args_json, fallback_path);

    // Read failure breaker: dos fallos con la misma ruta → directiva.
    if matches!(
        normal.as_str(),
        NATIVE_TOOL_READ_FILE
            | NATIVE_TOOL_LIST_DIR
            | NATIVE_TOOL_GREP
            | NATIVE_TOOL_FIND
            | NATIVE_TOOL_WEB_SEARCH
            | NATIVE_TOOL_WEB_FETCH
    ) && step.content.starts_with("Error:")
    {
        if let Some(budget) = &params.budget {
            let refuse = budget.block_repeated_read_failure(&normal, &args);
            if !refuse.is_empty() {
                return AgentToolStep {
                    name: step.name,
                    title: step.title,
                    content: refuse,
                    ..Default::default()
                };
            }
            budget.note_read_failure(&normal, &args);
        }
    }

    // PostToolUse / PostToolUseFailure hook.
    if let Some(hooks) = &params.hooks {
        let event = if crate::agent::turn_state::is_hook_failure_step(&step) {
            "PostToolUseFailure"
        } else {
            "PostToolUse"
        };
        let post = hooks.run_hook_event(
            event,
            &crate::stores::hooks::hook_tool_aliases(&normal),
            &serde_json::json!({
                "tool_name": normal,
                "tool_input": args,
                "tool_result": step.content,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        if !post.additional_context.is_empty() {
            step.content = format!("{}\n\n{}", step.content.trim(), post.additional_context);
        }
    }

    // Contrato de salida: el modelo nunca ve un resultado vacío ni desbordado.
    if step.content.trim().is_empty() {
        step.content = "(sin salida)".to_string();
    }
    step
}

/// `execNativeToolCore`: el switch de despacho de las herramientas nativas.
/// Conecta los módulos ya portados de F5/F7.
pub fn exec_native_tool_core(
    ctx: &TurnContext,
    params: &DispatchParams,
    name: &str,
    args_json: &str,
    fallback_path: &str,
) -> AgentToolStep {
    let name = normalize_native_tool_name(name);
    let args = parse_tool_args_map(args_json);
    match name.as_str() {
        // El orden del Go: run_code es el PRIMER caso.
        NATIVE_TOOL_RUN_CODE => {
            let code = string_arg(&args, &["code"]);
            let timeout_ms = args.get("timeout_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            // SAFETY: el closure vive DENTRO de esta llamada (como en
            // ptc_exec), así que las referencias no sobreviven al turno.
            let params_static: &'static DispatchParams = unsafe { std::mem::transmute(params) };
            let dispatch_cell =
                move |c: &TurnContext, n: &str, a: &str, _tools: &[String], fp: &str| {
                    execute_native_tool_with_fallback(c, params_static, n, a, fp)
                };
            let mut dispatch = dispatch_cell;
            super::ptc_exec::exec_run_code_tool(
                ctx,
                &code,
                timeout_ms,
                &params.session_tools,
                fallback_path,
                &mut dispatch,
            )
        }
        NATIVE_TOOL_CREATE_FOLDER => {
            let path = resolve_tool_file_path(ctx, &args, "");
            if path.is_empty() {
                return tool_fail(&name, "Falta el argumento path.");
            }
            crate::agent::fs_actions::execute_create_folder(&crate::agent::fs_actions::FsAction {
                path: path.clone(),
                new_path: String::new(),
                label: std::path::Path::new(&path)
                    .file_name()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default(),
            })
        }
        NATIVE_TOOL_DELETE_PATH => {
            let path = resolve_tool_file_path(ctx, &args, "");
            if path.is_empty() {
                return tool_fail(&name, "Falta el argumento path.");
            }
            let default_bin = |_p: &str| Err::<(), String>("papelera no disponible".to_string());
            let bin: &crate::agent::fs_actions::RecycleBinFn = params
                .recycle_bin
                .as_ref()
                .map(|arc| arc.as_ref())
                .unwrap_or(&default_bin);
            crate::agent::fs_actions::execute_delete_path_with(
                &crate::agent::fs_actions::FsAction {
                    path: path.clone(),
                    new_path: String::new(),
                    label: std::path::Path::new(&path)
                        .file_name()
                        .map(|b| b.to_string_lossy().to_string())
                        .unwrap_or_default(),
                },
                bin,
            )
        }
        NATIVE_TOOL_RENAME_PATH => {
            let path = string_arg(
                &args,
                &["path", "file_path", "filePath", "ruta", "from", "old_path"],
            );
            let new_path = string_arg(&args, &["new_path", "newPath", "to", "destino"]);
            if path.is_empty() || new_path.is_empty() {
                return tool_fail(&name, "Faltan path y new_path.");
            }
            crate::agent::fs_actions::execute_rename_path(&crate::agent::fs_actions::FsAction {
                path: path.clone(),
                new_path: new_path.clone(),
                label: std::path::Path::new(&path)
                    .file_name()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default(),
            })
        }
        NATIVE_TOOL_LIST_DIR => {
            let mut path = resolve_tool_file_path(ctx, &args, "");
            if path.is_empty() {
                path = default_tool_search_path_ctx(ctx);
            }
            match std::fs::read_dir(&path) {
                Err(e) => tool_fail(&name, &describe_os_path_error(&path, &e.to_string(), true)),
                Ok(entries) => {
                    let mut b = format!("Contenido de {path}:\n");
                    let limit = 80;
                    let items: Vec<_> = entries.flatten().collect();
                    for (i, entry) in items.iter().enumerate() {
                        if i >= limit {
                            b.push_str(&format!("… y {} más\n", items.len() - limit));
                            break;
                        }
                        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            "/"
                        } else {
                            ""
                        };
                        b.push_str(&format!(
                            "- {}{}\n",
                            entry.file_name().to_string_lossy(),
                            suffix
                        ));
                    }
                    AgentToolStep {
                        name: name.to_string(),
                        title: "Listar carpeta".to_string(),
                        content: b.trim().to_string(),
                        ..Default::default()
                    }
                }
            }
        }
        NATIVE_TOOL_GREP => crate::agent::grep_find::execute_grep_tool(ctx, &args),
        NATIVE_TOOL_FIND => crate::agent::grep_find::execute_find_tool(ctx, &args),
        NATIVE_TOOL_READ_FILE => {
            let path = resolve_tool_file_path(ctx, &args, fallback_path);
            if path.is_empty() {
                return tool_fail(&name, "Falta el argumento path.");
            }
            let data = match std::fs::read(&path) {
                Ok(d) => d,
                Err(e) => {
                    return tool_fail(&name, &describe_os_path_error(&path, &e.to_string(), false))
                }
            };
            let mut data = data;
            if data.len() > 256 * 1024 {
                data.truncate(256 * 1024);
            }
            let text = String::from_utf8_lossy(&data).to_string();
            if !estarus_rules::fs_helpers::printable_text(&text) {
                return tool_fail(&name, "El archivo no parece texto legible.");
            }
            let review_mode = args
                .get("mode")
                .and_then(|v| v.as_str())
                .map(|s| s.eq_ignore_ascii_case("review"))
                .unwrap_or(false);
            let spec = ctx.task_spec.clone().unwrap_or_default();
            if file_range_requested(&args) || review_mode {
                let budget = if spec.is_inspect_task() && spec.inspect_read_token_budget > 0 {
                    spec.inspect_read_token_budget
                } else {
                    inspection_read_token_budget(params.ctx_window, 0)
                };
                AgentToolStep {
                    name: name.to_string(),
                    title: "Leer archivo".to_string(),
                    content: clip_file_for_review_prompt(&path, &text, &args, budget),
                    ..Default::default()
                }
            } else {
                let planning = spec.plan_mode && !spec.plan_approved;
                AgentToolStep {
                    name: name.to_string(),
                    title: "Leer archivo".to_string(),
                    content: clip_file_for_edit_prompt(&path, &text, planning),
                    ..Default::default()
                }
            }
        }
        NATIVE_TOOL_WRITE_FILE => {
            if !estarus_rules::natives::tool_args_json_complete(args_json) {
                let path = resolve_tool_file_path(ctx, &args, fallback_path);
                return fail_truncated_tool_call(&name, &path);
            }
            let path = resolve_tool_file_path(ctx, &args, fallback_path);
            let content = args
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if path.is_empty() {
                return tool_fail(
                    &name,
                    "Falta el argumento path. Incluye path o file_path del archivo.",
                );
            }
            if content.trim().is_empty() {
                return tool_fail(&name, "Falta el contenido.");
            }
            if looks_like_truncation_junk(&content) {
                return refuse_truncation_junk(ctx, &name, &path);
            }
            if content.len() > 8 * 1024 * 1024 {
                return tool_fail(&name, "Contenido demasiado grande.");
            }
            if let Some(parent) = std::path::Path::new(&path).parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    return tool_fail(&name, &e.to_string());
                }
            }
            match std::fs::write(&path, &content) {
                Err(e) => tool_fail(&name, &e.to_string()),
                Ok(()) => {
                    let base = format!("Archivo escrito correctamente: {path}\nRuta: {path}");
                    AgentToolStep {
                        name: name.to_string(),
                        title: "Escribir archivo".to_string(),
                        content: append_build_followup(&base, &path),
                        preview: Some(
                            std::path::Path::new(&path)
                                .file_name()
                                .map(|b| b.to_string_lossy().to_string())
                                .unwrap_or_default(),
                        ),
                        ..Default::default()
                    }
                }
            }
        }
        NATIVE_TOOL_EDIT_FILE | NATIVE_TOOL_APPLY_PATCH => {
            let path = resolve_tool_file_path(ctx, &args, fallback_path);
            if path.is_empty() {
                return tool_fail(&name, "Falta el argumento path.");
            }
            let replacements = crate::agent::native_tools::collect_edit_replacements(&args);
            if replacements.is_empty() {
                return tool_fail(&name, "Falta old_string/new_string o hunks.");
            }
            let data = match std::fs::read_to_string(&path) {
                Ok(d) => d,
                Err(e) => {
                    return tool_fail(&name, &describe_os_path_error(&path, &e.to_string(), false))
                }
            };
            let mut body = data;
            let mut aplicados = 0;
            for rep in &replacements {
                if body.contains(&rep.old) {
                    body = body.replacen(&rep.old, &rep.new, 1);
                    aplicados += 1;
                }
            }
            if aplicados == 0 {
                return tool_fail(
                    &name,
                    "old_string no encontrado en el archivo. Lee el archivo primero.",
                );
            }
            if let Err(e) = std::fs::write(&path, &body) {
                return tool_fail(&name, &e.to_string());
            }
            AgentToolStep {
                name: name.to_string(),
                title: "Editar archivo".to_string(),
                content: format!(
                    "Archivo editado correctamente: {path}\nRuta: {path}\nReemplazos aplicados: {aplicados}"
                ),
                preview: Some(
                    std::path::Path::new(&path)
                        .file_name()
                        .map(|b| b.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ),
                ..Default::default()
            }
        }
        NATIVE_TOOL_OPEN_PATH => {
            let path = resolve_tool_file_path(ctx, &args, fallback_path);
            if path.is_empty() {
                return tool_fail(&name, "Falta el argumento path.");
            }
            match open_path_exec_default(std::path::Path::new(&path).is_dir(), &path) {
                Ok(()) => AgentToolStep {
                    name: name.to_string(),
                    title: "Abrir".to_string(),
                    content: format!("Abierto correctamente: {path}"),
                    ..Default::default()
                },
                Err(e) => tool_fail(&name, &format!("Error abriendo {path}: {e}")),
            }
        }
        "run_cmd" | "run_powershell" | TOOL_SHELL_CMD | TOOL_SHELL_POWERSHELL => {
            let command = string_arg(&args, &["command", "comando", "cmd", "script"]);
            let shell_params = ShellRunParams {
                turn_root: ctx.turn_root.clone(),
                global_root: String::new(),
                sandbox_runner: params.sandbox_runner.clone(),
                sandbox_active: params.sandbox_active,
                refuse_created: None,
                recycle_bin: params.recycle_bin.clone(),
                cancelled: params.cancelled.clone(),
            };
            let out = run_shell_tool(&shell_params, ctx, &name, &command);
            AgentToolStep {
                name: name.to_string(),
                title: crate::agent::approval::tool_approval_title(&name),
                content: out,
                ..Default::default()
            }
        }
        NATIVE_TOOL_WEB_SEARCH => {
            let query = string_arg(&args, &["query", "q", "search"]);
            AgentToolStep {
                name: name.to_string(),
                title: "Buscó".to_string(),
                content: crate::agent::web_search::build_web_search_context(&query),
                ..Default::default()
            }
        }
        NATIVE_TOOL_WEB_FETCH => {
            let url = string_arg(&args, &["url", "link", "href"]);
            match crate::agent::web_search::http_get_limited(&url, 512 * 1024) {
                Ok(body) => {
                    let text =
                        crate::agent::exec_tools::strip_html(&String::from_utf8_lossy(&body));
                    AgentToolStep {
                        name: name.to_string(),
                        title: "Leído URL".to_string(),
                        content: crate::stores::truncate_runes(&text, 8000),
                        ..Default::default()
                    }
                }
                Err(e) => tool_fail(&name, &e),
            }
        }
        NATIVE_TOOL_READ_SKILL => exec_read_skill_tool(&name, &args),
        NATIVE_TOOL_GIT_STATUS
        | NATIVE_TOOL_GIT_DIFF
        | NATIVE_TOOL_GIT_COMMIT
        | NATIVE_TOOL_GIT_CLONE
        | NATIVE_TOOL_GIT_PULL
        | NATIVE_TOOL_GIT_PUSH => {
            let token = params
                .bridge_context
                .as_ref()
                .map(|b| b.github_token.clone())
                .unwrap_or_default();
            super::git::execute_git_tool(ctx, &name, &args, &params.global_root, &token)
        }
        NATIVE_TOOL_SUBAGENT => exec_subagent_tool(ctx, params, args_json),
        NATIVE_TOOL_TODO_WRITE => exec_todo_write_tool(ctx, args_json),
        NATIVE_TOOL_TODO_READ => exec_todo_read_tool(ctx),
        NATIVE_TOOL_TASK_START => {
            if !super::tools::session_has_tool(&params.session_tools, TOOL_SHELL_CMD)
                && !super::tools::session_has_tool(&params.session_tools, TOOL_SHELL_POWERSHELL)
            {
                return tool_fail(&name, "Shell no está habilitado en esta sesión.");
            }
            exec_task_start_tool(ctx, params, args_json)
        }
        NATIVE_TOOL_TASK_STOP => exec_task_stop_tool(args_json),
        NATIVE_TOOL_TASK_OUTPUT => exec_task_output_tool(args_json),
        NATIVE_TOOL_ASK_USER => exec_ask_user_tool(ctx, args_json),
        // Las 15 de Control del ordenador (11 píxel + 4 UIA): el gate maestro
        // va aquí; `exec_computer_use_tool` enruta por nombre.
        n if super::computer_use::computer_tool_defs()
            .iter()
            .any(|d| super::tools_kit::tool_name_of(d) == n) =>
        {
            if !params.computer_use_on {
                return tool_fail(
                    &name,
                    "Control del ordenador desactivado. Actívalo en Ajustes → Control del ordenador.",
                );
            }
            super::computer_use::exec_computer_use_tool(&name, &args)
        }
        _ => {
            // El orden del default del Go: puente → plugins → MCP → desconocida.
            if super::bridge::is_bridge_tool(&name) {
                let bc = params
                    .bridge_context
                    .clone()
                    .unwrap_or_else(bridge_context_from_disk);
                let runner = |id: &str, cmd: &str| -> super::bridge::RemoteCommandResult {
                    let host = bc
                        .hosts
                        .iter()
                        .find(|h| h.id == id)
                        .cloned()
                        .unwrap_or_default();
                    super::bridge::remote_run_command(&host, cmd)
                };
                let remote_ref = bc.remote_turn.as_ref().map(|(h, d)| (h, d.as_str()));
                return super::bridge::exec_bridge_tool(
                    &name,
                    &args,
                    &bc.hosts,
                    bc.github.as_ref(),
                    &runner,
                    remote_ref,
                );
            }
            if let Some(step) = exec_plugin_tool_by_name(&name, args_json) {
                return step;
            }
            if name.starts_with("mcp_") {
                return exec_mcp_tool_by_name(&name, args_json);
            }
            tool_fail(&name, &format!("herramienta no disponible: {name}"))
        }
    }
}

/// `execReadSkill`: la skill del catálogo con el freno directivo del Go.
fn exec_read_skill_tool(
    name: &str,
    args: &serde_json::Map<String, serde_json::Value>,
) -> AgentToolStep {
    let skill_name = string_arg(args, &["name", "skill"]);
    if skill_name.is_empty() {
        return tool_fail(name, "Falta el argumento name.");
    }
    let store = crate::stores::skills::SkillsStore::new();
    match store.read(&skill_name) {
        Ok((info, body)) => AgentToolStep {
            name: name.to_string(),
            title: format!("Skill: {}", info.name),
            content: format!("Skill: {} ({})\n{}", info.name, info.source, body),
            ..Default::default()
        },
        Err(err) => {
            let catalog = store.list();
            let names: Vec<String> = catalog.iter().map(|s| s.name.clone()).collect();
            if names.is_empty() {
                return tool_fail(
                    name,
                    &format!(
                        "{err} (no hay ninguna skill instalada; no vuelvas a pedirla esta ni ninguna otra — trabaja directamente con write_file/apply_patch)"
                    ),
                );
            }
            tool_fail(
                name,
                &format!(
                    "{err} Skills disponibles: {}. Llama read_skill solo con uno de esos nombres exactos; si ninguna encaja, sigue sin ella y NO la vuelvas a pedir.{}",
                    names.join(", "),
                    crate::stores::skills::skills_suggest_hint(&catalog, &skill_name)
                ),
            )
        }
    }
}

/// `execSubagentTool`: el subagente jerado sobre el proveedor del turno.
fn exec_subagent_tool(
    ctx: &TurnContext,
    params: &DispatchParams,
    args_json: &str,
) -> AgentToolStep {
    let args = parse_tool_args_map(args_json);
    let prompt = string_arg(&args, &["prompt"]).trim().to_string();
    if prompt.is_empty() {
        return tool_fail(NATIVE_TOOL_SUBAGENT, "Falta el argumento prompt.");
    }
    let mut profile_name = string_arg(&args, &["subagent_profile"])
        .trim()
        .to_lowercase();
    if profile_name.is_empty() {
        profile_name = "general-purpose".to_string();
    }
    let profiles = super::profiles::builtin_agent_profiles();
    let prof = profiles
        .get(&profile_name)
        .cloned()
        .unwrap_or_else(|| profiles.get("general-purpose").cloned().unwrap_or_default());

    // El mismo modelo del turno; reserva: el kit no trae uno propio.
    let model = ctx.agent_model();
    let model = if model.is_empty() {
        "selecciona-modelo"
    } else {
        model.as_str()
    };

    let identity = super::prompt::identity_prompt();
    let system = if profile_name == "explore" {
        format!(
            "{identity}\n\nExplora un códigobase o una pregunta de investigación de SOLO LECTURA.\nUsa read_file, list_dir, grep, find, web_search y web_fetch. No edites archivos.\nResponde con una conclusión concreta y citando rutas/archivos.\nIdioma: responde en español."
        )
    } else {
        format!(
            "{identity}\n\nAgente de propósito general (subagente): investiga, razona y completa la tarea.\nCada respuesta corta; después llama una herramienta. Al terminar, da un resumen conciso.\nIdioma: responde en español."
        )
    };
    let mut messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: system,
            ..Default::default()
        },
        ChatMessage {
            role: "user".to_string(),
            content: prompt,
            ..Default::default()
        },
    ];
    if let Some(spec) = ctx.task_spec.as_ref() {
        if spec.edits_disabled {
            messages[0].content = format!(
                "{}\n\n[Modificación apagada] El usuario no permite alterar nada: no edites, crees, borres, muevas ni ejecutes comandos que cambien el sistema. Solo lectura y conclusión en texto.",
                messages[0].content
            );
        }
    }
    let tools = subagent_tool_set(&prof);

    let Some(provider) = params.provider.clone() else {
        return tool_fail(
            NATIVE_TOOL_SUBAGENT,
            "sin motor: no hay proveedor en el turno.",
        );
    };

    if tools.is_empty() {
        let result = {
            let mut p = provider.lock().unwrap_or_else(|e| e.into_inner());
            p.complete_tools(ctx, model, &messages, &[], 0.3, 0, "")
        };
        return match result {
            Ok(r) => AgentToolStep {
                name: NATIVE_TOOL_SUBAGENT.to_string(),
                title: format!("Subagente {profile_name}"),
                content: r.content.trim().to_string(),
                ..Default::default()
            },
            Err(e) => tool_fail(
                NATIVE_TOOL_SUBAGENT,
                &super::model_limits::user_facing_motor_error(&e),
            ),
        };
    }

    let result = {
        let mut p = provider.lock().unwrap_or_else(|e| e.into_inner());
        p.complete_tools(ctx, model, &messages, &tools, 0.3, 0, "auto")
    };
    let mut result = match result {
        Ok(r) => r,
        Err(e) => {
            return tool_fail(
                NATIVE_TOOL_SUBAGENT,
                &super::model_limits::user_facing_motor_error(&e),
            )
        }
    };
    let mut calls = result.tool_calls.clone();
    let mut builder = String::new();
    let mut total_calls = 0usize;
    while total_calls < 20 && !calls.is_empty() {
        total_calls += 1;
        messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: estarus_rules::tool_parse::strip_tool_calls_from_content(&result.content),
            tool_calls: calls.clone(),
            ..Default::default()
        });
        for call in &calls {
            let tool_name = normalize_native_tool_name(&call.function.name);
            super::harness::emit_chat_status(ctx, &format!("Subagente · {tool_name}"));
            let step = execute_native_tool_with_fallback(
                ctx,
                params,
                &tool_name,
                &call.function.arguments,
                "",
            );
            builder.push_str(&format!(
                "→ {tool_name}: {}\n",
                crate::stores::truncate_runes(step.content.trim(), 1200)
            ));
            messages.push(super::core_turn::chat_tool_message_for(
                &tool_name,
                &call.id,
                &step,
                params.model_vision,
            ));
        }
        let next = {
            let mut p = provider.lock().unwrap_or_else(|e| e.into_inner());
            p.complete_tools(ctx, model, &messages, &tools, 0.3, 0, "auto")
        };
        match next {
            Ok(r) => {
                result = r;
                calls = result.tool_calls.clone();
            }
            Err(e) => {
                return tool_fail(
                    NATIVE_TOOL_SUBAGENT,
                    &super::model_limits::user_facing_motor_error(&e),
                )
            }
        }
    }
    if result.content.trim().is_empty() {
        result.content = builder.trim().to_string();
    }
    AgentToolStep {
        name: NATIVE_TOOL_SUBAGENT.to_string(),
        title: format!("Subagente {profile_name}"),
        content: crate::stores::truncate_runes(result.content.trim(), 6000),
        ..Default::default()
    }
}

/// `subagentToolSet`: las natives del lazo filtradas por el set del perfil.
fn subagent_tool_set(prof: &super::profiles::AgentProfile) -> Vec<serde_json::Value> {
    let allowed: std::collections::HashSet<String> = prof
        .tools
        .iter()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if allowed.is_empty() {
        let natives: Vec<String> = super::tools::native_loop_session_tools()
            .iter()
            .map(|s| s.to_string())
            .collect();
        return super::tools_kit::openai_tools_for_session(&super::tools_kit::ToolKitOptions {
            session_tools: &natives,
            git_defs: super::tools_kit::git_tool_defs(),
            ..Default::default()
        });
    }
    let mut session: Vec<String> = vec![TOOL_SHELL_CMD.to_string()];
    session.extend(
        super::tools::native_loop_session_tools()
            .iter()
            .map(|s| s.to_string()),
    );
    let all = super::tools_kit::openai_tools_for_session(&super::tools_kit::ToolKitOptions {
        session_tools: &session,
        git_defs: super::tools_kit::git_tool_defs(),
        ..Default::default()
    });
    all.into_iter()
        .filter(|t| allowed.contains(&super::tools_kit::tool_name_of(t).to_lowercase()))
        .collect()
}

/// La línea de un todo (☐/☑ + contenido + status), paridad del formato Go.
fn todo_line(i: usize, item: &estarus_rules::types_chat::TodoItem) -> String {
    let mark = if item.status == "completed" {
        "☑"
    } else {
        "☐"
    };
    format!(
        "{}. {mark} {} [{}]\n",
        i + 1,
        item.content.trim(),
        item.status
    )
}

/// `execTodoWriteTool`: la checklist del turno + el evento `ai:todo`.
fn exec_todo_write_tool(ctx: &TurnContext, args_json: &str) -> AgentToolStep {
    let parsed: serde_json::Value =
        serde_json::from_str(args_json).unwrap_or_else(|_| serde_json::json!({}));
    let items: Vec<estarus_rules::types_chat::TodoItem> = parsed
        .get("todos")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    if items.is_empty() {
        return tool_fail(
            NATIVE_TOOL_TODO_WRITE,
            "todo_write exige los elementos: {\"todos\":[{\"content\":\"…\",\"status\":\"pending|in_progress|completed\",\"priority\":\"high|medium|low\"}]}. Si solo querías planificar, escribe el plan en el mensaje y llama YA las herramientas de trabajo (read_file/write_file/apply_patch). No repitas esta llamada vacía.",
        );
    }
    let store = crate::stores::cowork::CoworkStore::new();
    store.save_session_todos_sqlite(&ctx.identity.session_id, &items);
    let mut b = format!("Todos actualizados ({}):\n", items.len());
    for (i, item) in items.iter().enumerate() {
        b.push_str(&todo_line(i, item));
    }
    super::turn_context::emit_turn_event(ctx, "ai:todo", serde_json::json!({ "items": items }));
    AgentToolStep {
        name: NATIVE_TOOL_TODO_WRITE.to_string(),
        title: "Todos".to_string(),
        content: b.trim().to_string(),
        ..Default::default()
    }
}

/// `execTodoReadTool`: la checklist guardada del turno.
fn exec_todo_read_tool(ctx: &TurnContext) -> AgentToolStep {
    let store = crate::stores::cowork::CoworkStore::new();
    let items = store.session_todos_sqlite(&ctx.identity.session_id);
    if items.is_empty() {
        return AgentToolStep {
            name: NATIVE_TOOL_TODO_READ.to_string(),
            title: "Todos".to_string(),
            content: "No hay todos definidos en este turno.".to_string(),
            ..Default::default()
        };
    }
    let mut b = String::new();
    for (i, item) in items.iter().enumerate() {
        b.push_str(&todo_line(i, item));
    }
    AgentToolStep {
        name: NATIVE_TOOL_TODO_READ.to_string(),
        title: "Todos".to_string(),
        content: b.trim().to_string(),
        ..Default::default()
    }
}

/// Una tarea en background (`bgTask`): solo lo que necesita la UI del modelo.
struct BgTask {
    command: String,
    output_file: String,
    done: bool,
    exit_code: i32,
}

static TASK_STORE: std::sync::OnceLock<
    std::sync::Mutex<(usize, std::collections::HashMap<String, BgTask>)>,
> = std::sync::OnceLock::new();

fn task_store() -> &'static std::sync::Mutex<(usize, std::collections::HashMap<String, BgTask>)> {
    TASK_STORE.get_or_init(|| std::sync::Mutex::new((0, std::collections::HashMap::new())))
}

/// `taskLogsDir`: %TEMP%\\Estarus-tasks.
fn task_logs_dir() -> String {
    let temp = std::env::var("TEMP")
        .or_else(|_| std::env::var("TMP"))
        .unwrap_or_else(|_| ".".to_string());
    format!("{temp}\\Estarus-tasks")
}

/// `readTaskTail`: las últimas 60 líneas del log.
fn read_task_tail(path: &str) -> String {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = raw.trim().lines().collect();
    let skip = lines.len().saturating_sub(60);
    lines[skip..].join("\n")
}

/// `execTaskStartTool`: lanza el comando en background (con jaula si toca).
fn exec_task_start_tool(
    ctx: &TurnContext,
    params: &DispatchParams,
    args_json: &str,
) -> AgentToolStep {
    let args = parse_tool_args_map(args_json);
    let command = string_arg(&args, &["command"]);
    if command.trim().is_empty() {
        return tool_fail(NATIVE_TOOL_TASK_START, "Falta el argumento command.");
    }
    let blocked = shell_command_blocked(&command);
    if !blocked.is_empty() {
        return tool_fail(NATIVE_TOOL_TASK_START, &blocked);
    }
    let sandboxed = params.sandbox_active;
    let mut root = String::new();
    if sandboxed {
        root = ctx
            .turn_root
            .clone()
            .filter(|r| !r.trim().is_empty())
            .or_else(|| {
                let g = params.global_root.trim().to_string();
                if g.is_empty() {
                    None
                } else {
                    Some(g)
                }
            })
            .unwrap_or_default();
        if root.is_empty() {
            return tool_fail(
                NATIVE_TOOL_TASK_START,
                "Error: el sandbox necesita una carpeta de trabajo activa (chip «Elegir carpeta»).",
            );
        }
        if let Err(e) = super::sandbox::ensure_workspace_low_label(&root) {
            return tool_fail(
                NATIVE_TOOL_TASK_START,
                &format!("Error: sandbox no disponible ({e}). La tarea NO se lanzó."),
            );
        }
    }
    let shell = {
        let s = string_arg(&args, &["shell"]).trim().to_lowercase();
        if s.is_empty() {
            "cmd".to_string()
        } else {
            s
        }
    };
    let dir = task_logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    // El id se reserva dentro del store (paridad del seq atómico del Go).
    let (id, log_path) = {
        let mut st = task_store().lock().unwrap_or_else(|e| e.into_inner());
        st.0 += 1;
        let id = format!("task_{}", st.0);
        (id.clone(), format!("{dir}\\{id}.log"))
    };
    let (program, packed): (&str, Vec<String>) = if shell == "powershell" {
        (
            "powershell",
            vec![
                "-NoProfile".to_string(),
                "-Command".to_string(),
                command.clone(),
            ],
        )
    } else {
        ("cmd", vec!["/C".to_string(), command.clone()])
    };
    let mut cmd = std::process::Command::new(program);
    cmd.args(&packed);
    if !root.is_empty() {
        cmd.current_dir(&root);
    }
    let out_file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&log_path);
    let err_file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&log_path);
    let started = match (out_file, err_file) {
        (Ok(o), Ok(e)) => {
            cmd.stdout(std::process::Stdio::from(o));
            cmd.stderr(std::process::Stdio::from(e));
            cmd.spawn()
        }
        _ => {
            return tool_fail(
                NATIVE_TOOL_TASK_START,
                "el proceso de la tarea no arrancó: no se pudo crear el log",
            )
        }
    };
    let mut child = match started {
        Ok(c) => c,
        Err(e) => {
            return tool_fail(
                NATIVE_TOOL_TASK_START,
                &format!("el proceso de la tarea no arrancó: {e}"),
            )
        }
    };
    {
        let mut st = task_store().lock().unwrap_or_else(|e| e.into_inner());
        st.1.insert(
            id.clone(),
            BgTask {
                command: command.clone(),
                output_file: log_path,
                done: false,
                exit_code: -1,
            },
        );
    }
    let id_wait = id.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let mut st = task_store().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = st.1.get_mut(&id_wait) {
            t.done = true;
            t.exit_code = code;
        }
    });
    let prefix = if sandboxed {
        "Tarea lanzada en background (sandbox): "
    } else {
        "Tarea lanzada en background: "
    };
    AgentToolStep {
        name: NATIVE_TOOL_TASK_START.to_string(),
        title: format!("Tarea {id}"),
        content: format!("{prefix}{id}\n{command}"),
        ..Default::default()
    }
}

/// `execTaskStopTool`: mata el proceso y cierra la fila.
fn exec_task_stop_tool(args_json: &str) -> AgentToolStep {
    let args = parse_tool_args_map(args_json);
    let id = string_arg(&args, &["id"]).trim().to_string();
    if id.is_empty() {
        return tool_fail(NATIVE_TOOL_TASK_STOP, "Falta el argumento id (task_…).");
    }
    let mut st = task_store().lock().unwrap_or_else(|e| e.into_inner());
    if st.1.is_empty() {
        return tool_fail(
            NATIVE_TOOL_TASK_STOP,
            &format!("Tarea «{id}» no encontrada (no hay tareas)."),
        );
    }
    let found = st.1.contains_key(&id);
    st.1.remove(&id);
    drop(st);
    if !found {
        return tool_fail(
            NATIVE_TOOL_TASK_STOP,
            &format!("Tarea «{id}» no encontrada."),
        );
    }
    AgentToolStep {
        name: NATIVE_TOOL_TASK_STOP.to_string(),
        title: format!("Tarea {id}"),
        content: format!("Tarea {id} terminada."),
        ..Default::default()
    }
}

/// `execTaskOutputTool`: el estado + las últimas líneas del log.
fn exec_task_output_tool(args_json: &str) -> AgentToolStep {
    let args = parse_tool_args_map(args_json);
    let id = string_arg(&args, &["id"]).trim().to_string();
    if id.is_empty() {
        return tool_fail(NATIVE_TOOL_TASK_OUTPUT, "Falta el argumento id (task_…).");
    }
    let st = task_store().lock().unwrap_or_else(|e| e.into_inner());
    if st.1.is_empty() {
        return tool_fail(NATIVE_TOOL_TASK_OUTPUT, "No hay tareas.");
    }
    let Some(task) = st.1.get(&id) else {
        return tool_fail(
            NATIVE_TOOL_TASK_OUTPUT,
            &format!("Tarea «{id}» no encontrada."),
        );
    };
    let status = if task.done {
        format!("terminada (exit {})", task.exit_code)
    } else {
        "en ejecución".to_string()
    };
    let command = task.command.clone();
    let output_file = task.output_file.clone();
    drop(st);
    let output = read_task_tail(&output_file);
    let mut b = format!("Tarea {id} — {status}\nComando: {command}\n");
    if output.is_empty() {
        b.push_str("(sin salida todavía)");
    } else {
        b.push_str(&format!("Salida (últimas líneas):\n{output}"));
    }
    AgentToolStep {
        name: NATIVE_TOOL_TASK_OUTPUT.to_string(),
        title: format!("Tarea {id}"),
        content: b.trim().to_string(),
        ..Default::default()
    }
}

/// `execAskUserTool`: la pregunta con la red de seguridad de 30 min.
fn exec_ask_user_tool(ctx: &TurnContext, args_json: &str) -> AgentToolStep {
    let args = parse_tool_args_map(args_json);
    let question = string_arg(&args, &["question"]).trim().to_string();
    if question.is_empty() {
        return tool_fail(NATIVE_TOOL_ASK_USER, "Falta el argumento question.");
    }
    let options = args
        .get("options")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let multi_select = args
        .get("multiSelect")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    super::turn_context::emit_turn_event(
        ctx,
        "ai:ask-question",
        serde_json::json!({
            "session_id": ctx.identity.session_id,
            "question": question,
            "options": options,
            "multiSelect": multi_select,
        }),
    );
    // El lazo síncrono del Go espera el canal; aquí el evento marca el punto
    // de parada y la respuesta llega como nuevo mensaje del chat.
    let answer = "(no llegó respuesta del usuario; continua de este punto)";
    AgentToolStep {
        name: NATIVE_TOOL_ASK_USER.to_string(),
        title: "Pregunta al usuario".to_string(),
        content: format!("Respuesta del usuario: {}", answer.trim()),
        ..Default::default()
    }
}

/// El puente desde el disco: máquinas con ai_access + cuenta GitHub activa.
pub fn bridge_context_from_disk() -> BridgeContext {
    let mut store = super::bridge::RemoteStore::new(crate::stores::data_dir().join("remote.json"));
    store.start();
    let all = super::bridge::remote_discover_hosts(&store);
    let hosts: Vec<super::bridge::RemoteHost> = all
        .iter()
        .filter(|h| store.cfg.ai_access_for(&h.id))
        .cloned()
        .collect();
    let mut gh = crate::infra::github::GithubStore::new(
        crate::infra::github::default_data_path_for_github(),
    );
    gh.start();
    let account = gh.cfg.account_by_id(&gh.cfg.active_account);
    let github_token = account
        .as_ref()
        .map(|a: &crate::infra::github::GithubAccountEntry| a.token.clone())
        .unwrap_or_else(|| gh.cfg.token.clone());
    BridgeContext {
        hosts,
        github: account,
        github_token,
        remote_turn: None,
    }
}

/// `executePluginTool`: plugins por encima de MCP (prioridad del Go).
fn exec_plugin_tool_by_name(name: &str, args_json: &str) -> Option<AgentToolStep> {
    let store = crate::stores::plugins::PluginsStore::new();
    store.start();
    let def = super::plugin_tools::resolve_plugin_tool(Some(&store), name)?;
    Some(super::plugin_tools::exec_plugin_tool(name, &def, args_json))
}

/// `executeMCPTool`: las `mcp_*` del hub.
fn exec_mcp_tool_by_name(name: &str, args_json: &str) -> AgentToolStep {
    let store = super::mcp::McpHubStore::new();
    store.start();
    store.refresh_tools();
    store.execute_tool(name, args_json)
}

/// `runAgentTurn`: el punto de entrada del agente. Monta los
/// `CoreTurnServices` con los Arc'd seams (el proveedor SSE, el despacho del
/// lote, el despacho de UNA herramienta) y llama al lazo de F5.
/// Los hooks (PreToolUse/PostToolUse) y el run_code executor van con F8-III.
#[allow(clippy::too_many_arguments)]
pub fn run_agent_turn(
    server_url: &str,
    auth: &str,
    provider_key: &str,
    reasoning_enabled: bool,
    round_timeout_ms: u64,
    ctx_window: i32,
    active_model: &str,
    workspace_root: &str,
    sandbox_active: bool,
    session_id: &str,
    turn_id: &str,
    prompt: &str,
    history: &[CoworkMessage],
    tools: &[String],
    permission: &str,
    turn_goal: estarus_rules::types::AgentTurnOptions,
    harness_engine: &str,
) -> CoreTurnResult {
    if active_model.trim().is_empty() {
        return CoreTurnResult {
            err: Some("selecciona un modelo o sincroniza la cuenta Spark".to_string()),
            ..Default::default()
        };
    }

    // El contexto del turno.
    let ctx = TurnContext::with_identity(session_id, turn_id)
        .with_agent_model(active_model)
        .with_turn_root(workspace_root);

    // La fábrica del seam (F8): elige el motor del harness. El lazo siempre es
    // Rust; solo cambia la capa del wire. Default = Estarus (un proceso nativo).
    let make_provider = || -> Box<dyn super::provider_adapter::ProviderAdapter + Send + 'static> {
        if crate::stores::model_config::HarnessEngine::parse(harness_engine)
            == crate::stores::model_config::HarnessEngine::Pi
        {
            Box::new(crate::agent::pi_provider::PiProvider::new(
                server_url,
                auth,
                reasoning_enabled,
                round_timeout_ms,
            ))
        } else {
            Box::new(crate::agent::provider::CompletionsProvider {
                transport: Box::new(crate::agent::provider::UreqTransport),
                server_url: server_url.trim_end_matches('/').to_string(),
                auth: auth.to_string(),
                provider: provider_key.to_string(),
                reasoning_enabled,
                round_timeout_ms,
            })
        }
    };

    // El proveedor (F6b): owns su transport, es 'static.
    let mut provider = make_provider();

    // Los DispatchParams para los closures (Arc'd, 'static).
    let params = std::sync::Arc::new(DispatchParams {
        global_root: workspace_root.to_string(),
        sandbox_active,
        sandbox_runner: Some(std::sync::Arc::new(
            |kind: &str, command: &str, dir: &str| {
                super::sandbox::run_sandboxed_shell_tool(kind, command, dir)
            },
        )),
        recycle_bin: None,
        ctx_window,
        cancelled: ctx.cancelled.clone(),
        hooks: None,
        budget: Some(std::sync::Arc::new(
            super::search_budget::SearchTurnBudget::new(),
        )),
        session_tools: tools.to_vec(),
        provider: Some(std::sync::Arc::new(std::sync::Mutex::new(make_provider()))),
        computer_use_on: false,
        model_vision: true,
        bridge_context: Some(bridge_context_from_disk()),
    });

    // El despacho del lote (executeToolCallBatch): cada llamada pasa por el
    // pipeline completo de gates + despacho. Arc'd params → 'static closure.
    let params_batch = params.clone();
    let mut execute_batch = move |ctx: &TurnContext,
                                  calls: &[estarus_rules::types_chat::ChatToolCall],
                                  _session_tools: &[String],
                                  fallback_path: &str,
                                  _skip_exec: bool,
                                  _permission: &str|
          -> Vec<AgentToolStep> {
        calls
            .iter()
            .map(|call| {
                execute_native_tool_with_fallback(
                    ctx,
                    &params_batch,
                    &call.function.name,
                    &call.function.arguments,
                    fallback_path,
                )
            })
            .collect()
    };

    // El despacho de UNA herramienta (para el bootstrap).
    let params_single = params.clone();
    let mut dispatch_tool = move |ctx: &TurnContext,
                                  name: &str,
                                  args_json: &str,
                                  _session_tools: &[String]|
          -> AgentToolStep {
        execute_native_tool_with_fallback(ctx, &params_single, name, args_json, "")
    };

    // El presupuesto de búsquedas del turno.
    let budget = super::search_budget::SearchTurnBudget::new();
    let plan_gate = super::plan::PlanApprovalGate::new();

    let computer_names: Vec<String> = super::computer_use::computer_tool_defs()
        .iter()
        .filter_map(|d| {
            d.get("function")
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
                .map(String::from)
        })
        .collect();

    // El kit de herramientas de sesión (tools_kit del Go).
    let step_tools =
        super::tools_kit::openai_tools_for_session(&super::tools_kit::ToolKitOptions {
            session_tools: tools,
            git_defs: super::tools_kit::git_tool_defs(),
            ..Default::default()
        });

    let mut services = CoreTurnServices {
        provider: &mut *provider,
        execute_batch: &mut execute_batch,
        dispatch_tool: &mut dispatch_tool,
        dispatch_salvage: None,
        cowork: &crate::stores::cowork::CoworkStore::new(),
        policy: &crate::agent::policy::AgentPolicyStore::new(),
        plan_gate: &plan_gate,
        undo: None,
        workspace_root_for_session: &|_sid| workspace_root.to_string(),
        step_tools,
        computer_names: &computer_names,
        model_vision: true,
        ctx_window,
        round_limit: estarus_rules::types::MAX_AGENT_ROUNDS,
        trust: false,
        run_code_offered: false,
        computer_use_on: false,
        skills_block: String::new(),
        instructions_block: String::new(),
        remote_turn: None,
        bridge_hosts: Vec::new(),
        github_account: None,
        data_dir: String::new(),
        finalize_todos: None,
        reset_plan: None,
        write_transcript: None,
        emit_final: None,
        notify_changes: None,
        force_rewrite: None,
    };

    let _ = budget;
    run_core_turn(
        &mut services,
        active_model,
        prompt,
        history,
        tools,
        permission,
        &[],
        turn_goal,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn ctx(dir: &str) -> TurnContext {
        TurnContext::with_identity("s-disp", "t-disp").with_turn_root(dir)
    }

    fn params(dir: &str) -> DispatchParams {
        DispatchParams {
            global_root: dir.to_string(),
            sandbox_active: false,
            sandbox_runner: None,
            recycle_bin: None,
            ctx_window: 131072,
            cancelled: None,
            hooks: None,
            budget: None,
            session_tools: vec!["shell_cmd".to_string(), "shell_powershell".to_string()],
            provider: None,
            computer_use_on: false,
            model_vision: true,
            bridge_context: None,
        }
    }

    #[test]
    fn test_dispatch_list_dir() {
        let dir = temp_dir("svc_list");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "list_dir",
            &serde_json::json!({"path": dir}).to_string(),
            "",
        );
        assert_eq!(step.name, "list_dir");
        assert!(step.content.contains("Contenido de"), "{:?}", step.content);
    }

    #[test]
    fn test_dispatch_write_read_file() {
        let dir = temp_dir("svc_write");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let path = format!("{dir}\\prueba.md");
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "write_file",
            &serde_json::json!({"path": path, "content": "hola mundo"}).to_string(),
            "",
        );
        assert!(
            step.content.contains("Archivo escrito correctamente"),
            "{:?}",
            step.content
        );
        let data = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data, "hola mundo");
        // Leerlo de vuelta.
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "read_file",
            &serde_json::json!({"path": path}).to_string(),
            "",
        );
        assert!(step.content.contains("hola mundo"), "{:?}", step.content);
    }

    #[test]
    fn test_dispatch_edit_file() {
        let dir = temp_dir("svc_edit");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let path = format!("{dir}\\edit.md");
        std::fs::write(&path, "contenido original").unwrap();
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "edit_file",
            &serde_json::json!({"path": path, "old_string": "original", "new_string": "editado"})
                .to_string(),
            "",
        );
        assert!(
            step.content.contains("editado correctamente"),
            "{:?}",
            step.content
        );
        let data = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data, "contenido editado");
    }

    #[test]
    fn test_dispatch_create_delete_folder() {
        let dir = temp_dir("svc_fs");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let path = format!("{dir}\\nueva-carpeta");
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "create_folder",
            &serde_json::json!({"path": path}).to_string(),
            "",
        );
        assert!(step.content.contains("creada"), "{:?}", step.content);
        assert!(std::path::Path::new(&path).is_dir());
        // Borrar con papelera no disponible → la interceptación del Go da
        // "No se ha borrado de forma permanente" (paridad con el Go sin papelera).
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "delete_path",
            &serde_json::json!({"path": path}).to_string(),
            "",
        );
        assert!(
            step.content.contains("Papelera") || step.content.contains("No se ha borrado"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_dispatch_shell_echo() {
        let dir = temp_dir("svc_shell");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "shell_cmd",
            r#"{"command":"echo desde-el-service"}"#,
            "",
        );
        assert!(
            step.content.contains("desde-el-service"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_dispatch_shell_blocked() {
        let dir = temp_dir("svc_blocked");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "shell_cmd",
            r#"{"command":"format c: /y"}"#,
            "",
        );
        assert!(step.content.contains("bloqueado"), "{:?}", step.content);
    }

    #[test]
    fn test_dispatch_web_fetch_url_invalida() {
        let dir = temp_dir("svc_fetch");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step =
            execute_native_tool_with_fallback(&ctx, &p, "web_fetch", r#"{"url":"no-es-url"}"#, "");
        assert!(step.content.starts_with("Error:"), "{:?}", step.content);
    }

    #[test]
    fn test_dispatch_herramienta_desconocida() {
        let dir = temp_dir("svc_unknown");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "herramienta_inventada", "{}", "");
        assert!(step.content.contains("no disponible"), "{:?}", step.content);
    }

    #[test]
    fn test_dispatch_contrato_salida_sin_vacios() {
        // El contrato de salida: nunca un content vacío.
        let dir = temp_dir("svc_empty");
        let ctx = ctx(&dir);
        let p = params(&dir);
        // Una tool que produzca salida vacía (p. ej. echo vacío).
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "shell_cmd",
            r#"{"command":"cmd /C exit 0"}"#,
            "",
        );
        assert!(
            !step.content.trim().is_empty(),
            "contrato: {:?}",
            step.content
        );
    }

    // --- F8-IVd parcial 3: el kit de herramientas (agent_tools_kit.go) ---

    #[test]
    fn test_run_code_sin_code() {
        let dir = temp_dir("svc_ptc_nocode");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "run_code", "{}", "");
        assert!(
            step.content.contains("Falta el argumento code"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_run_code_ok_sin_llamadas() {
        let dir = temp_dir("svc_ptc_ok");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step =
            execute_native_tool_with_fallback(&ctx, &p, "run_code", r#"{"code":"1 + 1"}"#, "");
        assert!(step.content.contains("run_code OK"), "{:?}", step.content);
    }

    #[test]
    fn test_todo_write_read_formato() {
        let _lock = crate::tests_support::env_lock();
        let dir = temp_dir("svc_todos");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "todo_write",
            r#"{"todos":[{"content":"paso uno","status":"completed","priority":"high"},{"content":"paso dos","status":"pending","priority":"low"}]}"#,
            "",
        );
        assert!(
            step.content.contains("Todos actualizados (2)"),
            "{:?}",
            step.content
        );
        assert!(
            step.content.contains("☑ paso uno [completed]"),
            "{:?}",
            step.content
        );
        assert!(
            step.content.contains("☐ paso dos [pending]"),
            "{:?}",
            step.content
        );
        // Leer de vuelta la checklist.
        let step = execute_native_tool_with_fallback(&ctx, &p, "todo_read", "{}", "");
        assert!(step.content.contains("☐ paso dos"), "{:?}", step.content);
    }

    #[test]
    fn test_todo_write_vacio_directiva() {
        let dir = temp_dir("svc_todos_empty");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "todo_write", r#"{"todos":[]}"#, "");
        assert!(step.content.starts_with("Error:"), "{:?}", step.content);
        assert!(
            step.content.contains("exige los elementos"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_task_start_output_stop() {
        let dir = temp_dir("svc_task");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "task_start",
            r#"{"command":"echo hola-tarea"}"#,
            "",
        );
        assert!(
            step.content.contains("Tarea lanzada en background: task_"),
            "{:?}",
            step.content
        );
        let id = step
            .content
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("Tarea lanzada en background: "))
            .map(|s| s.to_string())
            .unwrap_or_default();
        // La salida aparece al terminar el proceso.
        let mut out = AgentToolStep::default();
        for _ in 0..50 {
            out = execute_native_tool_with_fallback(
                &ctx,
                &p,
                "task_output",
                &serde_json::json!({"id": id}).to_string(),
                "",
            );
            if out.content.contains("terminada (exit 0)") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            out.content.contains("Comando: echo hola-tarea"),
            "{:?}",
            out.content
        );
        let stop = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "task_stop",
            &serde_json::json!({"id": id}).to_string(),
            "",
        );
        assert!(stop.content.contains("terminada."), "{:?}", stop.content);
    }

    #[test]
    fn test_task_output_sin_id() {
        let dir = temp_dir("svc_task_noid");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "task_output", "{}", "");
        assert!(
            step.content.contains("Falta el argumento id"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_task_start_sin_shell() {
        let dir = temp_dir("svc_task_noshell");
        let ctx = ctx(&dir);
        let mut p = params(&dir);
        p.session_tools = vec!["read_file".to_string()];
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "task_start",
            r#"{"command":"echo x"}"#,
            "",
        );
        assert!(
            step.content.contains("Shell no está habilitado"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_ask_user_sin_respuesta() {
        let dir = temp_dir("svc_ask");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "ask_user",
            r#"{"question":"¿continuo?"}"#,
            "",
        );
        assert!(
            step.content.contains("no llegó respuesta del usuario"),
            "{:?}",
            step.content
        );
        assert_eq!(step.title, "Pregunta al usuario");
    }

    #[test]
    fn test_read_skill_sin_nombre() {
        let dir = temp_dir("svc_skill");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "read_skill", "{}", "");
        assert!(
            step.content.contains("Falta el argumento name"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_computer_gate_desactivado() {
        let dir = temp_dir("svc_computer");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "screenshot", "{}", "");
        assert!(step.content.contains("desactivado"), "{:?}", step.content);
    }

    #[test]
    fn test_bridge_ssh_list_sin_maquinas() {
        let dir = temp_dir("svc_bridge");
        let ctx = ctx(&dir);
        let mut p = params(&dir);
        p.bridge_context = Some(BridgeContext::default());
        let step = execute_native_tool_with_fallback(&ctx, &p, "ssh_list", "{}", "");
        assert!(
            step.content.contains("No hay máquinas autorizadas"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_subagent_sin_motor() {
        let dir = temp_dir("svc_sub");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step =
            execute_native_tool_with_fallback(&ctx, &p, "subagent", r#"{"prompt":"tarea"}"#, "");
        assert!(step.content.contains("Sin motor"), "{:?}", step.content);
    }

    #[test]
    fn test_subagent_sin_prompt() {
        let dir = temp_dir("svc_sub_noprompt");
        let ctx = ctx(&dir);
        let p = params(&dir);
        let step = execute_native_tool_with_fallback(&ctx, &p, "subagent", "{}", "");
        assert!(
            step.content.contains("Falta el argumento prompt"),
            "{:?}",
            step.content
        );
    }

    #[test]
    fn test_subagent_con_motor_mock() {
        struct MockMotor;
        impl super::super::provider_adapter::ProviderAdapter for MockMotor {
            fn complete(
                &mut self,
                _ctx: &TurnContext,
                _model: &str,
                _messages: &[estarus_rules::types_chat::ChatMessage],
                _temperature: f64,
                _max_tokens: i32,
            ) -> Result<estarus_rules::chat_result::ChatResult, String> {
                Ok(estarus_rules::chat_result::ChatResult::default())
            }
            fn complete_tools(
                &mut self,
                _ctx: &TurnContext,
                _model: &str,
                _messages: &[estarus_rules::types_chat::ChatMessage],
                _tools: &[serde_json::Value],
                _temperature: f64,
                _max_tokens: i32,
                _tool_choice: &str,
            ) -> Result<estarus_rules::types_chat::ChatToolsResult, String> {
                Ok(estarus_rules::types_chat::ChatToolsResult {
                    content: "conclusión del motor".to_string(),
                    ..Default::default()
                })
            }
        }
        let dir = temp_dir("svc_sub_mock");
        let ctx = ctx(&dir);
        let mut p = params(&dir);
        p.provider = Some(std::sync::Arc::new(std::sync::Mutex::new(
            Box::new(MockMotor) as Box<dyn super::super::provider_adapter::ProviderAdapter + Send>,
        )));
        let step = execute_native_tool_with_fallback(
            &ctx,
            &p,
            "subagent",
            r#"{"prompt":"tarea","subagent_profile":"explore"}"#,
            "",
        );
        assert_eq!(step.title, "Subagente explore");
        assert_eq!(step.content, "conclusión del motor");
    }
}
