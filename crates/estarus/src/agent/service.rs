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
    normalize_native_tool_name, string_arg, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_OPEN_PATH, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RENAME_PATH,
    NATIVE_TOOL_WEB_FETCH, NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::types::AgentToolStep;
use estarus_rules::types_chat::CoworkMessage;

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
        _ => {
            // MCP y plugins: el despacho extendido va en F8-II.
            tool_fail(&name, &format!("herramienta no disponible: {name}"))
        }
    }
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

    // El proveedor (F6b): owns su transport, es 'static.
    let mut provider = crate::agent::provider::CompletionsProvider {
        transport: Box::new(crate::agent::provider::UreqTransport),
        server_url: server_url.trim_end_matches('/').to_string(),
        auth: auth.to_string(),
        provider: provider_key.to_string(),
        reasoning_enabled,
        round_timeout_ms,
    };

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
        provider: &mut provider,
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
}
