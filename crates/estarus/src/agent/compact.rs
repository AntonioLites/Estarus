//! Compactación de historial, port de
//! `Estarus/internal/estarus/agent_compact.go` (umbrales estilo
//! DEFAULT_COMPACTION_SETTINGS de LocalStudio/Pi).

use estarus_rules::natives::{normalize_native_tool_name, NATIVE_TOOL_READ_FILE};
use estarus_rules::types::TaskSpec;
use estarus_rules::types_chat::ChatMessage;

use super::messages_normalize::normalize_chat_messages_for_provider;
use super::model_limits::estimate_messages_tokens;
use crate::infra::usage::estimate_text_tokens;

// Umbrales (paridad de las constantes Go).
pub const COMPACT_RESERVE_TOKENS: i32 = 8192;
pub const COMPACT_KEEP_RECENT_TOKENS: i32 = 8000;
pub const COMPACT_TOOL_RESULT_MAX: usize = 700;
pub const COMPACT_KEEP_RECENT_TOOLS: usize = 3;
pub const COMPACT_SOFT_TOKEN_CAP: i32 = 24000;
// Los mensajes no-tool solo encogen con presión real y solo si son de verdad
// voluminosos; un historial sano corto queda intacto (ZCode nunca recorta
// prosa).
pub const COMPACT_NON_TOOL_MAX: usize = 4000;
pub const COMPACT_TAIL_MESSAGE_MAX: usize = 2500;
pub const COMPACT_HINT_MAX_CHARS: usize = 800;

/// `shouldCompactMessages`.
pub fn should_compact_messages(messages: &[ChatMessage], ctx_win: i32) -> bool {
    let n = estimate_messages_tokens(messages);
    if n > COMPACT_SOFT_TOKEN_CAP {
        return true;
    }
    if ctx_win < 4096 {
        return n > 6000;
    }
    let mut reserve = COMPACT_RESERVE_TOKENS;
    if ctx_win > 0 && ctx_win / 4 < reserve {
        reserve = (ctx_win / 4).max(2048);
    }
    n > ctx_win - reserve
}

/// `compactAgentMessages`.
pub fn compact_agent_messages(messages: &[ChatMessage], ctx_win: i32) -> Vec<ChatMessage> {
    compact_agent_messages_for_spec(messages, ctx_win, &TaskSpec::default())
}

/// `compactAgentMessagesForSpec`: la vía mecánica pura (tests y caminos sin
/// contexto de turno). La vía del turno activo añade el resumen semántico.
pub fn compact_agent_messages_for_spec(
    messages: &[ChatMessage],
    ctx_win: i32,
    spec: &TaskSpec,
) -> Vec<ChatMessage> {
    compact_agent_messages_for_spec_summarized(messages, ctx_win, spec, &mut |_| {
        (String::new(), false)
    })
}

/// `compactAgentMessagesForSpecSummarized`: compactación mecánica y, si aún
/// hay presión, colapso del tramo antiguo con el resumidor aportado.
/// Un resumidor que devuelve `(String::new(), false)` reproduce el
/// comportamiento mecánico de siempre.
pub fn compact_agent_messages_for_spec_summarized(
    messages: &[ChatMessage],
    ctx_win: i32,
    spec: &TaskSpec,
    summarize: &mut dyn FnMut(&[ChatMessage]) -> (String, bool),
) -> Vec<ChatMessage> {
    if messages.is_empty() {
        return messages.to_vec();
    }
    let out = drop_stale_harness_nudges(&shrink_old_tool_results_for_spec(messages, spec));
    if !should_compact_messages(&out, ctx_win) {
        return normalize_chat_messages_for_provider(&out);
    }
    let out = shrink_bulky_non_tool_messages(&out);
    normalize_chat_messages_for_provider(&collapse_middle_history_summarized(&out, summarize))
}

/// `forceCompactAgentMessages`.
pub fn force_compact_agent_messages(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    force_compact_agent_messages_for_spec(messages, &TaskSpec::default())
}

/// `forceCompactAgentMessagesForSpec`.
pub fn force_compact_agent_messages_for_spec(
    messages: &[ChatMessage],
    spec: &TaskSpec,
) -> Vec<ChatMessage> {
    let out = shrink_all_tool_results_for_spec(messages, 400, spec);
    let out = shrink_bulky_non_tool_messages(&out);
    let out = drop_stale_harness_nudges(&out);
    normalize_chat_messages_for_provider(&collapse_middle_history(&out))
}

/// `shrinkOldToolResults`.
pub fn shrink_old_tool_results(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    shrink_old_tool_results_for_spec(messages, &TaskSpec::default())
}

/// `shrinkOldToolResultsForSpec`.
pub fn shrink_old_tool_results_for_spec(
    messages: &[ChatMessage],
    spec: &TaskSpec,
) -> Vec<ChatMessage> {
    let tool_idx: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == "tool")
        .map(|(i, _)| i)
        .collect();
    let keep_from = tool_idx.len().saturating_sub(COMPACT_KEEP_RECENT_TOOLS);
    let mut keep_set: std::collections::HashSet<usize> =
        tool_idx[keep_from..].iter().copied().collect();
    if spec.is_inspect_task() {
        for i in (0..messages.len()).rev() {
            if messages[i].role == "tool"
                && normalize_native_tool_name(&messages[i].name) == NATIVE_TOOL_READ_FILE
            {
                keep_set.insert(i);
                break;
            }
        }
    }
    let mut out: Vec<ChatMessage> = messages.to_vec();
    for (i, m) in out.iter_mut().enumerate() {
        if m.role != "tool" || keep_set.contains(&i) {
            continue;
        }
        if m.content.len() <= COMPACT_TOOL_RESULT_MAX {
            continue;
        }
        m.content = format!(
            "{}\n[compacted: tool result truncated]",
            super::truncate_head_chars(&m.content, COMPACT_TOOL_RESULT_MAX)
        );
    }
    out
}

/// `shrinkAllToolResults`.
pub fn shrink_all_tool_results(messages: &[ChatMessage], max: usize) -> Vec<ChatMessage> {
    shrink_all_tool_results_for_spec(messages, max, &TaskSpec::default())
}

/// `shrinkAllToolResultsForSpec`.
pub fn shrink_all_tool_results_for_spec(
    messages: &[ChatMessage],
    max: usize,
    spec: &TaskSpec,
) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = messages.to_vec();
    let mut keep_read: i64 = -1;
    if spec.is_inspect_task() {
        for i in (0..out.len()).rev() {
            if out[i].role == "tool"
                && normalize_native_tool_name(&out[i].name) == NATIVE_TOOL_READ_FILE
            {
                keep_read = i as i64;
                break;
            }
        }
    }
    for (i, m) in out.iter_mut().enumerate() {
        if m.role != "tool" || i as i64 == keep_read {
            continue;
        }
        if m.content.len() <= max {
            continue;
        }
        m.content = format!(
            "{}\n[compacted: tool result truncated]",
            super::truncate_head_chars(&m.content, max)
        );
    }
    out
}

/// `collapseMiddleHistory`.
pub fn collapse_middle_history(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    collapse_middle_history_summarized(messages, &mut |_| (String::new(), false))
}

/// `collapseMiddleHistorySummarized`: colapsa el tramo antiguo en un resumen.
/// Si el resumidor aporta texto (resumen semántico del modelo) es el cuerpo;
/// si no, cae al recuento mecánico de siempre.
pub fn collapse_middle_history_summarized(
    messages: &[ChatMessage],
    summarize: &mut dyn FnMut(&[ChatMessage]) -> (String, bool),
) -> Vec<ChatMessage> {
    // Sistema al frente, luego un resumen de compactación, luego la cola reciente.
    let mut sys: Vec<ChatMessage> = Vec::with_capacity(2);
    let mut rest: Vec<ChatMessage> = Vec::with_capacity(messages.len());
    for m in messages {
        if m.role == "system" && rest.is_empty() {
            sys.push(m.clone());
            continue;
        }
        rest.push(m.clone());
    }
    if rest.len() < 6 {
        return messages.to_vec();
    }

    // Caminar desde el final hasta conservar ~keepRecentTokens.
    let mut kept_tokens = 0;
    let mut cut = rest.len();
    for i in (0..rest.len()).rev() {
        kept_tokens += estimate_text_tokens(&rest[i].text_content())
            + i64::from(rest[i].extra_vision_tokens());
        for tc in &rest[i].tool_calls {
            kept_tokens += estimate_text_tokens(&tc.function.arguments);
        }
        cut = i;
        if kept_tokens >= COMPACT_KEEP_RECENT_TOKENS as i64 && i < rest.len() - 2 {
            break;
        }
    }
    if cut <= 1 {
        let mut out = sys;
        out.extend(rest);
        return out;
    }
    // El corte nunca puede dejar al principio de la cola un resultado «tool»
    // cuyo assistant (con la llamada) se va a resumir: un call_id huérfano
    // hace que el proveedor rechace el turno entero (400). Se avanza el corte
    // hasta salir de resultados huérfanos; si no queda más remedio que partir
    // un lote, no se colapsa nada y se recurre a recortar resultados en sitio.
    if rest[cut].role == "tool" {
        let mut orphan_start = cut;
        while orphan_start < rest.len() && rest[orphan_start].role == "tool" {
            orphan_start += 1;
        }
        if orphan_start < rest.len() {
            cut = orphan_start;
        } else {
            let dropped = &rest[..cut];
            let tail = &rest[cut..];
            let shrunk = shrink_all_tool_results(tail, COMPACT_TOOL_RESULT_MAX);
            let mut out: Vec<ChatMessage> = sys;
            for m in dropped {
                let mut m = m.clone();
                if m.role == "tool" && m.content.len() > 300 {
                    m = cap_chat_message(&m, 300);
                }
                out.push(m);
            }
            out.extend(shrunk);
            return out;
        }
    }

    let dropped: Vec<ChatMessage> = rest[..cut].to_vec();
    let mut tail: Vec<ChatMessage> = rest[cut..].to_vec();
    for m in tail.iter_mut() {
        *m = cap_chat_message(m, COMPACT_TAIL_MESSAGE_MAX);
    }
    let mut summary_body = String::new();
    let (text, ok) = summarize(&dropped);
    if ok && !text.trim().is_empty() {
        summary_body = text.trim().to_string();
    }
    let summary_body = if summary_body.is_empty() {
        format!(
            "- Mensajes anteriores compactados: {}\n- {}\n",
            dropped.len(),
            summarize_dropped_messages(&dropped)
        )
    } else {
        format!(
            "- Mensajes anteriores compactados: {} (resumen semántico del propio modelo)\n- {}\n",
            dropped.len(),
            summary_body
        )
    };
    let summary = ChatMessage {
        role: "user".to_string(),
        content: format!(
            "[Historial compactado para dejar sitio al contexto reciente]\n{summary_body}\
             - Si el usuario pidió un archivo y no hay write_file reciente, llama write_file ahora. \
             Listar una carpeta no termina la tarea.\n\
             - Continúa la conversación normal; el historial reciente sigue arriba."
        ),
        ..Default::default()
    };
    let mut out = sys;
    out.push(summary);
    out.extend(tail);
    out
}

/// `summarizeDroppedMessages`: un resumen compacto y útil del tramo colapsado
/// — objetivo del usuario, última petición pendiente y qué herramientas
/// corrieron. Resumen para contexto, no un volcado literal de cabeceras.
pub fn summarize_dropped_messages(msgs: &[ChatMessage]) -> String {
    let mut b = String::new();
    let mut first_goal = String::new();
    let mut last_ask = String::new();
    let mut tools: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for m in msgs {
        let line = m.content.trim();
        match m.role.as_str() {
            "user" => {
                if first_goal.is_empty() {
                    first_goal = first_line(line);
                }
                if !line.is_empty() {
                    last_ask = first_line(line);
                }
            }
            "assistant" => {
                if line.is_empty() && !m.tool_calls.is_empty() {
                    for tc in &m.tool_calls {
                        let n = normalize_native_tool_name(&tc.function.name);
                        if !n.is_empty() {
                            tools.insert(n);
                        }
                    }
                }
            }
            "tool" if !line.is_empty() => {
                let n = normalize_native_tool_name(&m.name);
                if !n.is_empty() {
                    tools.insert(n);
                }
            }
            _ => {}
        }
    }
    if !first_goal.is_empty() {
        b.push_str("Objetivo del usuario: ");
        b.push_str(&super::truncate_head_chars(&first_goal, 220));
        b.push_str(" | ");
    }
    if !last_ask.is_empty() && last_ask != first_goal {
        b.push_str("Última petición: ");
        b.push_str(&super::truncate_head_chars(&last_ask, 200));
        b.push_str(" | ");
    }
    if !tools.is_empty() {
        b.push_str("Herramientas usadas: ");
        b.push_str(&tools.into_iter().collect::<Vec<_>>().join(", "));
    }
    if b.is_empty() {
        return "Conversación anterior compactada.".to_string();
    }
    b.trim().to_string()
}

/// `firstLine`.
pub fn first_line(s: &str) -> String {
    let s = s.trim().replace("\r\n", "\n").replace('\n', " ");
    super::truncate_head_chars(s.trim(), 160).trim().to_string()
}

/// `capChatMessage`.
pub fn cap_chat_message(m: &ChatMessage, max_chars: usize) -> ChatMessage {
    let mut m = m.clone();
    m.content = super::truncate_head_chars(&m.content, max_chars);
    m
}

/// `shrinkBulkyNonToolMessages`.
pub fn shrink_bulky_non_tool_messages(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let keep_from = messages.len().saturating_sub(2);
    let mut out: Vec<ChatMessage> = messages.to_vec();
    for (i, m) in out.iter_mut().enumerate() {
        if m.role == "system" || m.role == "tool" {
            continue;
        }
        let max = if i >= keep_from {
            COMPACT_TAIL_MESSAGE_MAX
        } else {
            COMPACT_NON_TOOL_MAX
        };
        *m = cap_chat_message(m, max);
    }
    out
}

/// `looksLikeHarnessNudge`.
pub fn looks_like_harness_nudge(text: &str) -> bool {
    let c = text.trim().to_lowercase();
    if c.is_empty() {
        return false;
    }
    const MARKERS: [&str; 6] = [
        "prohibido seguir planificando",
        "la siguiente respuesta debe ser una llamada",
        "llama apply_patch ahora",
        "cero párrafos de análisis",
        "el archivo aún no está terminado. no escribas un mensaje final",
        "[historial compactado para dejar sitio",
    ];
    MARKERS.iter().any(|m| c.contains(m))
}

/// `dropStaleHarnessNudges`: conserva solo el último nudge del historial.
pub fn drop_stale_harness_nudges(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let last = messages
        .iter()
        .rposition(|m| m.role == "user" && looks_like_harness_nudge(&m.content));
    let Some(last) = last else {
        return messages.to_vec();
    };
    messages
        .iter()
        .enumerate()
        .filter(|(i, m)| !(m.role == "user" && looks_like_harness_nudge(&m.content) && *i != last))
        .map(|(_, m)| m.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types_chat::ChatToolCall;
    use estarus_rules::types_chat::ChatToolCallFunction;

    fn pad_tokens(text: &str, tokens: usize) -> String {
        format!("{text}{}", "x".repeat(tokens * 4))
    }

    fn tool_call(id: &str, name: &str) -> ChatToolCall {
        ChatToolCall {
            id: id.to_string(),
            call_type: "function".to_string(),
            function: ChatToolCallFunction {
                name: name.to_string(),
                arguments: "{}".to_string(),
            },
            ..Default::default()
        }
    }

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage {
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    // La cola tras el colapso jamás puede empezar con un resultado tool cuyo
    // assistant (con la llamada) ha quedado en la mitad resumida: un call_id
    // huérfano provoca un 400 del proveedor y el turno entero se rompe.
    #[test]
    fn test_collapse_middle_history_never_orphans_tool_results() {
        let a_with_calls = ChatMessage {
            role: "assistant".to_string(),
            tool_calls: vec![tool_call("call_b1", "read_file")],
            ..Default::default()
        };
        let tool_orphan = ChatMessage {
            role: "tool".to_string(),
            name: "read_file".to_string(),
            tool_call_id: "call_b1".to_string(),
            content: pad_tokens("contenido del fichero", 2000),
            ..Default::default()
        };
        let messages = vec![
            msg("system", "reglas"),
            msg("user", "hola"),
            msg("assistant", "en que te ayudo"),
            a_with_calls,
            tool_orphan,
            msg("user", &pad_tokens("sigamos", 2000)),
            msg("assistant", &pad_tokens("de acuerdo", 2000)),
            msg("user", &pad_tokens("y ahora", 2000)),
        ];
        let got = collapse_middle_history(&messages);
        assert_eq!(got[0].role, "system", "el sistema debe seguir primero");
        assert!(
            !got.last().unwrap().content.is_empty(),
            "el último mensaje ha desaparecido"
        );
        for m in &got {
            if m.role == "tool" && m.tool_call_id == "call_b1" {
                panic!("el resultado tool ha quedado huérfano tras el colapso");
            }
        }
        assert!(
            !(got.len() >= 2 && got[1].role == "tool"),
            "la cola empieza con un tool: {:?}",
            got[1]
        );
    }

    // Variante dura: el corte cae dentro de un lote grande de herramientas y
    // toda la cola al completo son resultados. No se puede colapsar sin romper
    // pares; debe conservarse todo (con resultados recortados).
    #[test]
    fn test_collapse_middle_history_keeps_whole_tool_batch() {
        let mut messages = vec![msg("system", "reglas")];
        messages.extend([
            msg("user", "una cosa"),
            msg("assistant", "vale"),
            msg("user", "otra"),
            msg("assistant", "mira"),
            ChatMessage {
                role: "assistant".to_string(),
                content: pad_tokens("voy a leer cosas", 2000),
                tool_calls: vec![
                    tool_call("call_a", "read_file"),
                    tool_call("call_b", "grep"),
                ],
                ..Default::default()
            },
            ChatMessage {
                role: "tool".to_string(),
                name: "read_file".to_string(),
                tool_call_id: "call_a".to_string(),
                content: "a".repeat(12000),
                ..Default::default()
            },
            ChatMessage {
                role: "tool".to_string(),
                name: "grep".to_string(),
                tool_call_id: "call_b".to_string(),
                content: "b".repeat(12000),
                ..Default::default()
            },
        ]);
        let got = collapse_middle_history(&messages);
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for m in &got {
            if m.role == "tool" {
                *seen.entry(m.tool_call_id.clone()).or_insert(0) += 1;
            }
        }
        assert!(
            seen.get("call_a") == Some(&1) && seen.get("call_b") == Some(&1),
            "el lote de herramientas debe conservarse entero: {got:?}"
        );
    }

    #[test]
    fn test_should_compact_y_resumen_mecanico() {
        // Bajo el techo no compacta.
        let msgs = vec![msg("user", "hola"), msg("assistant", "¿qué hago?")];
        assert!(!should_compact_messages(&msgs, 32_000));
        // Con presión sí, y el resumen mecánico aparece.
        let mut grandes = vec![msg("system", "reglas")];
        for i in 0..14 {
            grandes.push(msg(
                "user",
                &format!(
                    "Trabajemos en el archivo de prueba número {}: {}",
                    (b'a' + i) as char,
                    "detalle de contexto ".repeat(100)
                ),
            ));
            grandes.push(msg("assistant", &"Anotado, sigo con la tarea ".repeat(100)));
        }
        assert!(should_compact_messages(&grandes, 3000));
        let out = compact_agent_messages(&grandes, 3000);
        let joined: String = out
            .iter()
            .map(|m| m.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            joined.contains("[Historial compactado para dejar sitio al contexto reciente]"),
            "el marco mecánico de compactación no está"
        );
        assert!(joined.contains("Mensajes anteriores compactados:"));
    }

    #[test]
    fn test_drop_stale_harness_nudges() {
        let msgs = vec![
            msg("user", "hola"),
            msg("user", "la siguiente respuesta debe ser una llamada"),
            msg("assistant", "ok"),
            msg("user", "la siguiente respuesta debe ser una llamada"),
        ];
        let out = drop_stale_harness_nudges(&msgs);
        let nudges = out
            .iter()
            .filter(|m| looks_like_harness_nudge(&m.content))
            .count();
        assert_eq!(nudges, 1, "solo el último nudge sobrevive");
    }
}
