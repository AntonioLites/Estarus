//! Normalización de mensajes para el proveedor, port de
//! `Estarus/internal/estarus/agent_messages_normalize.go` (reglas
//! Hermes/OpenAI) y del recordatorio de fecha de `chat_context.go`.

use estarus_rules::types_chat::ChatMessage;

/// `normalizeChatMessagesForProvider`:
/// - como mucho un mensaje system inicial (fundido)
/// - ningún system tras el primer turno con contenido
/// - roles vacíos descartados
pub fn normalize_chat_messages_for_provider(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    if messages.is_empty() {
        return Vec::new();
    }
    let mut sys_parts: Vec<String> = Vec::new();
    let mut rest: Vec<ChatMessage> = Vec::with_capacity(messages.len());
    let mut saw_non_system = false;
    for m in messages {
        let role = m.role.trim().to_lowercase();
        let content = m.content.trim().to_string();
        if role.is_empty() {
            continue;
        }
        if role == "system" {
            if !saw_non_system {
                if !content.is_empty() {
                    sys_parts.push(content);
                }
                continue;
            }
            // Un «system» a mitad de conversación (notas de compactación) pasa
            // a user para que las APIs lo acepten.
            if content.is_empty() {
                continue;
            }
            rest.push(ChatMessage {
                role: "user".to_string(),
                content: format!("[Contexto interno]\n{content}"),
                ..Default::default()
            });
            continue;
        }
        saw_non_system = true;
        rest.push(m.clone());
    }
    let mut out: Vec<ChatMessage> = Vec::with_capacity(rest.len() + 1);
    if !sys_parts.is_empty() {
        out.push(ChatMessage {
            role: "system".to_string(),
            content: sys_parts.join("\n\n"),
            ..Default::default()
        });
    }
    out.extend(rest);
    heal_tool_call_pairing(&merge_adjacent_user_messages(&out))
}

/// `healToolCallPairing`: cierra las parejas tool_calls/tool rotas del
/// historial (turno interrumpido a mitad de tanda) con un resultado sintético,
/// porque los proveedores estrictos tipo OpenAI rechazan el 400. Los
/// resultados ya presentes se conservan siempre.
pub fn heal_tool_call_pairing(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = Vec::with_capacity(messages.len() + 2);
    let mut pending: Vec<(String, String)> = Vec::new(); // (call_id, herramienta)
    let mut answered: Vec<String> = Vec::new(); // resultados reales ya presentes
    let flush = |out: &mut Vec<ChatMessage>,
                 pending: &mut Vec<(String, String)>,
                 answered: &mut Vec<String>| {
        let ids: Vec<String> = pending.iter().map(|(id, _)| id.clone()).collect();
        for id in ids {
            if answered.contains(&id) {
                continue;
            }
            let name = pending
                .iter()
                .find(|(pid, _)| *pid == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            out.push(ChatMessage {
                role: "tool".to_string(),
                name,
                tool_call_id: id.clone(),
                content: "La ejecución quedó interrumpida antes de dejar resultado. No la des por hecha: comprueba el estado y repite la llamada si hace falta.".to_string(),
                ..Default::default()
            });
            answered.push(id);
        }
        pending.clear();
    };
    for m in messages {
        match m.role.as_str() {
            "tool" => {
                if !m.tool_call_id.is_empty() {
                    if !answered.contains(&m.tool_call_id) {
                        answered.push(m.tool_call_id.clone());
                    }
                    pending.retain(|(id, _)| *id != m.tool_call_id);
                }
                out.push(m.clone());
            }
            "assistant" => {
                flush(&mut out, &mut pending, &mut answered);
                out.push(m.clone());
                for tc in &m.tool_calls {
                    if !tc.id.is_empty()
                        && !answered.contains(&tc.id)
                        && !pending.iter().any(|(id, _)| *id == tc.id)
                    {
                        pending.push((tc.id.clone(), tc.function.name.clone()));
                    }
                }
            }
            _ => {
                flush(&mut out, &mut pending, &mut answered);
                out.push(m.clone());
            }
        }
    }
    flush(&mut out, &mut pending, &mut answered);
    out
}

/// `mergeAdjacentUserMessages`: funde turnos user consecutivos (ZCode nota 11).
/// Los mensajes con nota de harness `<system-reminder>` se quedan separados
/// para no doblarse dentro del prompt real del usuario.
pub fn merge_adjacent_user_messages(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = Vec::with_capacity(messages.len());
    for m in messages {
        if let Some(last) = out.last_mut() {
            let mergeable = last.role == "user"
                && m.role == "user"
                && !last.content.contains("<system-reminder>")
                && !m.content.contains("<system-reminder>")
                && last.tool_calls.is_empty()
                && m.tool_calls.is_empty();
            if mergeable {
                last.content = format!("{}\n\n{}", last.content.trim(), m.content.trim());
                continue;
            }
        }
        out.push(m.clone());
    }
    out
}

/// `chatDateReminderMessage` (en Go vive en chat_context.go).
pub fn chat_date_reminder_message() -> ChatMessage {
    let today = crate::stores::format_rfc3339(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
    )[..10]
        .to_string();
    ChatMessage {
        role: "user".to_string(),
        content: format!(
            "<system-reminder>\n\
             As you answer the user's questions, you can use the following context:\n\
             # currentDate\n\
             Today's date is {today}.\n\n\
             IMPORTANT: este contexto puede o no ser relevante para tus tareas; no responde a él a menos que sea muy relevante.\n\
             </system-reminder>"
        ),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types_chat::ChatToolCall;

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage {
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_normalize_chat_messages_merges_leading_systems() {
        let input = vec![
            msg("system", "A"),
            msg("system", "B"),
            msg("user", "hola"),
            msg("system", "compact mid"),
            msg("assistant", "ok"),
        ];
        let out = normalize_chat_messages_for_provider(&input);
        assert!(out.len() >= 3, "len={}", out.len());
        assert_eq!(out[0].role, "system");
        assert!(
            out[0].content.contains("A") && out[0].content.contains("B"),
            "systems not merged: {}",
            out[0].content
        );
        for m in out.iter().skip(1) {
            assert_ne!(m.role, "system", "system after start: {m:?}");
        }
        assert!(
            out.iter()
                .any(|m| m.content.contains("compact mid") && m.role == "user"),
            "mid system must become user context"
        );
    }

    #[test]
    fn test_merge_adjacent_user_messages() {
        let input = vec![
            msg("user", "hola"),
            msg("user", "segunda duda"),
            msg("assistant", "ok"),
            msg("user", "tercera"),
        ];
        let out = normalize_chat_messages_for_provider(&input);
        let users = out.iter().filter(|m| m.role == "user").count();
        assert_eq!(users, 2, "consecutive users must merge: {out:?}");
    }

    #[test]
    fn test_date_reminder_stays_separate() {
        let reminder = chat_date_reminder_message();
        let input = vec![
            msg("system", "sys"),
            reminder,
            msg("user", "¿qué día es hoy?"),
        ];
        let out = normalize_chat_messages_for_provider(&input);
        assert_eq!(out.len(), 3, "date reminder must stay separate: {out:?}");
        assert!(
            out[1].content.contains("<system-reminder>"),
            "reminder lost at index 1"
        );
        assert!(
            out[1].content.contains("Today's date is"),
            "reminder must carry the date"
        );
    }

    #[test]
    fn test_heal_tool_call_pairing() {
        // Una llamada interrumpida recibe un resultado sintético.
        let input = vec![ChatMessage {
            role: "assistant".to_string(),
            tool_calls: vec![ChatToolCall {
                id: "call_1".to_string(),
                function: estarus_rules::types_chat::ChatToolCallFunction {
                    name: "read_file".to_string(),
                    arguments: "{}".to_string(),
                },
                ..Default::default()
            }],
            ..Default::default()
        }];
        let out = heal_tool_call_pairing(&input);
        assert_eq!(out.len(), 2, "la llamada huérfana debe sanarse: {out:?}");
        assert_eq!(out[1].role, "tool");
        assert_eq!(out[1].tool_call_id, "call_1");
        assert!(out[1].content.contains("interrumpida"));

        // El resultado real ya presente no se duplica.
        let input = vec![
            ChatMessage {
                role: "assistant".to_string(),
                tool_calls: vec![ChatToolCall {
                    id: "call_1".to_string(),
                    function: estarus_rules::types_chat::ChatToolCallFunction {
                        name: "read_file".to_string(),
                        arguments: "{}".to_string(),
                    },
                    ..Default::default()
                }],
                ..Default::default()
            },
            ChatMessage {
                role: "tool".to_string(),
                tool_call_id: "call_1".to_string(),
                content: "resultado real".to_string(),
                ..Default::default()
            },
        ];
        let out = heal_tool_call_pairing(&input);
        assert_eq!(out.len(), 2, "sin duplicación: {out:?}");
        assert_eq!(out[1].content, "resultado real");
    }
}
