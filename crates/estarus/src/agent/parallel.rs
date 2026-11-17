//! Lote paralelo de llamadas de herramienta, port de
//! `Estarus/internal/estarus/agent_parallel.go` (tabla declarativa de
//! concurrencia, paridad isConcurrencySafe de DeepSeek Harness).

use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_FIND, NATIVE_TOOL_GIT_DIFF, NATIVE_TOOL_GIT_STATUS,
    NATIVE_TOOL_GREP, NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_TODO_READ,
    NATIVE_TOOL_WEB_FETCH, NATIVE_TOOL_WEB_SEARCH,
};
use estarus_rules::types::AgentToolStep;
use estarus_rules::types_chat::ChatToolCall;

use super::approval::tool_needs_user_confirm;
use super::plugin_tools::plugin_tool_side_effect;

/// `maxToolConcurrency` — paridad ZCode (DEFAULT_MAX_CONCURRENCY = 10): el
/// lote paralelo corre en tandas de diez, nunca cien hilos a la vez.
pub const MAX_TOOL_CONCURRENCY: usize = 10;

/// `toolCallParallelSafe`: solo las herramientas que declaran explícitamente
/// ser seguras entran en el lote paralelo; el resto va en serie. Las de
/// plugins entran cuando su manifiesto declara side_effect=false.
pub fn tool_call_parallel_safe(name: &str) -> bool {
    match normalize_native_tool_name(name).as_str() {
        NATIVE_TOOL_READ_FILE
        | NATIVE_TOOL_LIST_DIR
        | NATIVE_TOOL_GREP
        | NATIVE_TOOL_FIND
        | NATIVE_TOOL_WEB_SEARCH
        | NATIVE_TOOL_WEB_FETCH
        | NATIVE_TOOL_GIT_STATUS
        | NATIVE_TOOL_GIT_DIFF
        | NATIVE_TOOL_TODO_READ => true,
        _ => {
            let (side_effect, is_plugin) = plugin_tool_side_effect(name);
            if is_plugin {
                !side_effect
            } else {
                false
            }
        }
    }
}

/// `batchCanRunParallel`.
pub fn batch_can_run_parallel(calls: &[ChatToolCall], permission: &str, skip_exec: bool) -> bool {
    if skip_exec || calls.len() < 2 {
        return false;
    }
    for call in calls {
        let name = normalize_native_tool_name(&call.function.name);
        if !tool_call_parallel_safe(&name) {
            return false;
        }
        if tool_needs_user_confirm(permission, &name) {
            return false;
        }
    }
    true
}

/// El ejecutor de una llamada (el `executeNativeToolWithFallbackContext` de
/// Go): lo aporta el despacho de herramientas (F5.8).
pub type ToolExecutor<'a> = &'a (dyn Fn(&ChatToolCall) -> AgentToolStep + Send + Sync);

/// `toolFail`: el paso de error estándar (paridad del helper de Go).
pub fn tool_fail(name: &str, msg: &str) -> AgentToolStep {
    AgentToolStep {
        name: name.to_string(),
        title: name.to_string(),
        content: format!("Error: {msg}"),
        ..Default::default()
    }
}

/// `executeToolCallBatch`: paralelo cuando la tabla lo permite (tandas de
/// diez), serie en caso contrario. `cancelled` sustituye al ctx de Go.
pub fn execute_tool_call_batch(
    calls: &[ChatToolCall],
    cancelled: impl Fn() -> bool + Send + Sync,
    skip_exec: bool,
    permission: &str,
    handle_truncated: &dyn Fn(&ChatToolCall) -> AgentToolStep,
    execute: ToolExecutor<'_>,
) -> Vec<AgentToolStep> {
    let mut out: Vec<AgentToolStep> = Vec::with_capacity(calls.len());
    if batch_can_run_parallel(calls, permission, skip_exec) {
        if cancelled() {
            return calls
                .iter()
                .map(|c| tool_fail(&c.function.name, "Generación detenida."))
                .collect();
        }
        // Hilos con préstamo: en tandas de diez (paridad del WaitGroup de Go).
        let is_cancelled = &cancelled;
        std::thread::scope(|s| {
            for chunk in calls.chunks(MAX_TOOL_CONCURRENCY) {
                let mut handles = Vec::with_capacity(chunk.len());
                for call in chunk {
                    handles.push(s.spawn(move || {
                        if is_cancelled() {
                            tool_fail(&call.function.name, "Generación detenida.")
                        } else {
                            execute(call)
                        }
                    }));
                }
                for handle in handles {
                    match handle.join() {
                        Ok(step) => out.push(step),
                        Err(_) => out.push(tool_fail("herramienta", "la ejecución falló")),
                    }
                }
            }
        });
        return out;
    }
    for call in calls {
        if cancelled() {
            out.push(tool_fail(&call.function.name, "Generación detenida."));
            continue;
        }
        if skip_exec {
            let mut step = handle_truncated(call);
            let wrote = estarus_rules::loop_helpers::tool_result_succeeded(&step.content)
                || step.content.to_lowercase().contains("parcial");
            if !wrote && estarus_rules::natives::tool_args_json_complete(&call.function.arguments) {
                step = execute(call);
            }
            out.push(step);
            continue;
        }
        out.push(execute(call));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::natives::{
        NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE,
        NATIVE_TOOL_GIT_COMMIT, NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL,
        NATIVE_TOOL_SUBAGENT, NATIVE_TOOL_TASK_START, NATIVE_TOOL_TODO_READ, NATIVE_TOOL_WEB_FETCH,
        NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
    };

    fn call(name: &str) -> ChatToolCall {
        ChatToolCall {
            function: estarus_rules::types_chat::ChatToolCallFunction {
                name: name.to_string(),
                arguments: "{}".to_string(),
            },
            ..Default::default()
        }
    }

    // Tabla declarativa de concurrencia (paridad isConcurrencySafe): solo las
    // herramientas marcadas explícitamente entran en el lote paralelo.
    #[test]
    fn test_tabla_concurrencia_declarada() {
        let safe = [
            NATIVE_TOOL_READ_FILE,
            NATIVE_TOOL_LIST_DIR,
            NATIVE_TOOL_GREP,
            NATIVE_TOOL_FIND,
            NATIVE_TOOL_WEB_SEARCH,
            NATIVE_TOOL_WEB_FETCH,
            NATIVE_TOOL_GIT_STATUS,
            NATIVE_TOOL_GIT_DIFF,
            NATIVE_TOOL_TODO_READ,
        ];
        for name in safe {
            assert!(
                tool_call_parallel_safe(name),
                "{name} debía ser seguro para paralelo"
            );
        }
        let serial = [
            NATIVE_TOOL_WRITE_FILE,
            NATIVE_TOOL_EDIT_FILE,
            NATIVE_TOOL_APPLY_PATCH,
            NATIVE_TOOL_RUN_POWERSHELL,
            NATIVE_TOOL_RUN_CMD,
            NATIVE_TOOL_DELETE_PATH,
            NATIVE_TOOL_GIT_COMMIT,
            NATIVE_TOOL_TASK_START,
            estarus_rules::natives::NATIVE_TOOL_SUBAGENT,
        ];
        for name in serial {
            assert!(!tool_call_parallel_safe(name), "{name} debía ser serial");
        }
    }

    #[test]
    fn test_batch_can_run_parallel() {
        let ok = vec![call("read_file"), call("grep")];
        assert!(batch_can_run_parallel(&ok, "autonomous", false));
        // Con menos de dos no vale la pena.
        assert!(!batch_can_run_parallel(
            &ok[..1].to_vec(),
            "autonomous",
            false
        ));
        // Una mutante rompe el lote.
        let mutado = vec![call("read_file"), call("write_file")];
        assert!(!batch_can_run_parallel(&mutado, "autonomous", false));
        // En ask, las web tools piden tarjeta → serie.
        let web = vec![call("web_search"), call("web_fetch")];
        assert!(!batch_can_run_parallel(&web, "ask", false));
        assert!(batch_can_run_parallel(&web, "autonomous", false));
        assert!(
            !batch_can_run_parallel(&ok, "autonomous", true),
            "skipExec manda"
        );
    }
}
