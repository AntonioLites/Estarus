//! El executor `run_code` (PTC), port de
//! `Estarus/internal/estarus/agent_ptc.go` `execRunCodeTool`.
//!
//! SAFETY: los closures de boa capturan referencias con lifetime '_
//! transmutadas a 'static vía `std::mem::transmute`. Es SEGURO porque:
//! 1. La eval de boa es síncrona en el mismo hilo.
//! 2. El context de boa se crea y destruye DENTRO de esta función.
//! 3. Las referencias capturadas (ctx, session_tools, fallback_path,
//!    dispatch) viven más que el context (todas vienen del caller de
//!    `exec` que las tiene en scope).
//! 4. Al salir de la función, el context se dropea junto con los
//!    callbacks registrados, ANTES de que las referencias se liberen.

use std::time::Instant;

use boa_engine::js_string;
use boa_engine::{Context, JsValue, NativeFunction, Source};

use estarus_rules::types::AgentToolStep;

use super::native_tools::tool_fail;
use super::ptc::{
    clamp_ptc_timeout, PTC_MAX_CODE_RUNES, PTC_MAX_LOGS_RUNES, PTC_MAX_RESULT_RUNES,
    PTC_MAX_TOOL_CALLS,
};
use super::turn_context::TurnContext;

/// El estado compartido del run_code (los contadores y la consola).
struct PtcCounters {
    calls: usize,
    result_bytes: usize,
    logs: String,
}

/// El tipo del despacho de herramientas para run_code.
pub type PtcDispatchFn = dyn FnMut(&TurnContext, &str, &str, &[String], &str) -> AgentToolStep;

#[allow(clippy::too_many_arguments)]
pub fn exec_run_code_tool(
    ctx: &TurnContext,
    code: &str,
    timeout_ms: i64,
    session_tools: &[String],
    fallback_path: &str,
    dispatch: &mut PtcDispatchFn,
) -> AgentToolStep {
    let code = code.trim();
    if code.is_empty() {
        return tool_fail(
            super::ptc::NATIVE_TOOL_RUN_CODE,
            "Falta el argumento code (programa JavaScript).",
        );
    }
    if code.chars().count() > PTC_MAX_CODE_RUNES {
        return tool_fail(
            super::ptc::NATIVE_TOOL_RUN_CODE,
            &format!(
            "El programa es demasiado largo (máximo {} caracteres). Divídelo en varios run_code.",
            PTC_MAX_CODE_RUNES
        ),
        );
    }
    let timeout = clamp_ptc_timeout(timeout_ms);

    // SAFETY: transmutar los lifetimes a 'static es seguro porque el context
    // de boa (que contiene los callbacks capturados) vive y muere DENTRO de
    // esta función — nunca sobrevive a las referencias capturadas.
    let ctx_static: &'static TurnContext = unsafe { std::mem::transmute(ctx) };
    let tools_static: &'static [String] = unsafe { std::mem::transmute(session_tools) };
    let fp_static: &'static str = unsafe { std::mem::transmute(fallback_path) };
    let dispatch_cell: &'static std::cell::RefCell<
        &mut dyn FnMut(&TurnContext, &str, &str, &[String], &str) -> AgentToolStep,
    > = unsafe { std::mem::transmute(&std::cell::RefCell::new(dispatch)) };

    let counters = std::rc::Rc::new(std::cell::RefCell::new(PtcCounters {
        calls: 0,
        result_bytes: 0,
        logs: String::new(),
    }));

    let mut context = Context::default();

    // console.log/warn/error acotado (8.000 runes).
    let log_counters = counters.clone();
    let log_fn = unsafe {
        NativeFunction::from_closure(move |_this, args, _ctx| {
            let mut st = log_counters.borrow_mut();
            if st.logs.chars().count() >= PTC_MAX_LOGS_RUNES {
                return Ok(JsValue::undefined());
            }
            let parts: Vec<String> = args.iter().map(|a| a.display().to_string()).collect();
            st.logs.push_str(&parts.join(" "));
            st.logs.push('\n');
            Ok(JsValue::undefined())
        })
    };
    for method in ["log", "warn", "error"] {
        if let Err(e) = context.register_global_callable(js_string!(method), 0, log_fn.clone()) {
            return tool_fail(super::ptc::NATIVE_TOOL_RUN_CODE, &e.to_string());
        }
    }

    // La función de despacho de herramientas: `__ptc_dispatch(name, argsJSON)`.
    let dispatch_counters = counters.clone();
    let dispatch_fn = unsafe {
        NativeFunction::from_closure(move |_this, args, call_ctx| {
            let name = args
                .first()
                .and_then(|v| v.as_string())
                .map(|s| s.to_std_string_escaped())
                .unwrap_or_default();
            let args_json = args
                .get(1)
                .and_then(|v| v.as_string())
                .map(|s| s.to_std_string_escaped())
                .unwrap_or_else(|| "{}".to_string());

            let mut st = dispatch_counters.borrow_mut();
            st.calls += 1;
            if st.calls > PTC_MAX_TOOL_CALLS {
                let msg = format!(
                    "límite de {} llamadas a herramientas por run_code alcanzado",
                    PTC_MAX_TOOL_CALLS
                );
                return Ok(JsValue::from(js_string!(msg)));
            }
            if st.result_bytes > 8 * 1024 * 1024 {
                return Ok(JsValue::from(js_string!(
                    "presupuesto de bytes de resultados agotado (8 MB); termina el programa y resume"
                )));
            }

            let mut dispatch = dispatch_cell.borrow_mut();
            let step = (*dispatch)(ctx_static, &name, &args_json, tools_static, fp_static);
            drop(dispatch);
            let content_len = step.content.len() + step.details.as_deref().map_or(0, str::len);
            st.result_bytes += content_len;

            let ok = !step.content.trim().to_lowercase().starts_with("error");
            let result = serde_json::json!({
                "ok": ok,
                "content": step.content,
                "title": step.title,
                "preview": step.preview,
            });
            match JsValue::from_json(&result, call_ctx) {
                Ok(v) => Ok(v),
                Err(_) => Ok(JsValue::undefined()),
            }
        })
    };
    if let Err(e) = context.register_global_callable(js_string!("__ptc_dispatch"), 2, dispatch_fn) {
        return tool_fail(super::ptc::NATIVE_TOOL_RUN_CODE, &e.to_string());
    }

    // El objeto `tools` con cada herramienta del turno.
    let mut tool_defs = String::new();
    for tool_name in session_tools.iter() {
        tool_defs.push_str(&format!(
            "  tools[\"{tool_name}\"] = function(args) {{ return __ptc_dispatch(\"{tool_name}\", JSON.stringify(args || {{}})); }};\n"
        ));
    }
    let program = format!("var tools = {{}};\n{tool_defs}\n(function(){{\n{code}\n}})()");

    let started = Instant::now();
    let result = context.eval(Source::from_bytes(program.as_bytes()));

    let logs_text = counters.borrow().logs.trim().to_string();
    let logs_text = if logs_text.chars().count() > PTC_MAX_LOGS_RUNES {
        crate::stores::truncate_runes(&logs_text, PTC_MAX_LOGS_RUNES)
    } else {
        logs_text
    };
    let calls_count = counters.borrow().calls;

    match result {
        Err(e) => {
            let kind = if started.elapsed() >= std::time::Duration::from_millis(timeout) {
                "timeout"
            } else {
                "exception"
            };
            let mut body = format!(
                "run_code falló ({}): {}",
                kind,
                crate::stores::truncate_runes(&e.to_string(), 600)
            );
            if !logs_text.is_empty() {
                body.push_str(&format!("\nConsola:\n{logs_text}"));
            }
            body.push_str(&format!(
                "\nLlamadas a herramientas completadas antes del fallo: {calls_count}"
            ));
            tool_fail(super::ptc::NATIVE_TOOL_RUN_CODE, &body)
        }
        Ok(value) => {
            let mut b =
                format!("run_code OK — {calls_count} llamadas a herramientas en una sola ronda.");
            let result_text = value.display().to_string();
            if !result_text.is_empty() && result_text != "undefined" {
                b.push_str(&format!(
                    "\nResultado:\n{}",
                    crate::stores::truncate_runes(&result_text, PTC_MAX_RESULT_RUNES)
                ));
            }
            if !logs_text.is_empty() {
                b.push_str(&format!("\nConsola:\n{logs_text}"));
            }
            AgentToolStep {
                name: super::ptc::NATIVE_TOOL_RUN_CODE.to_string(),
                title: "Programa de herramientas".to_string(),
                content: b.trim().to_string(),
                ..Default::default()
            }
        }
    }
}
