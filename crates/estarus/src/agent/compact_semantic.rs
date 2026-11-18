//! Compactación semántica, port de
//! `Estarus/internal/estarus/agent_compact_semantic.go` (paridad del
//! compaction provider de DeepSeek Harness): cuando la mecánica no basta, el
//! propio modelo redacta un resumen fiel del tramo antiguo. Cualquier fallo
//! (motor ausente, timeout, texto vacío) degrada al recorte mecánico — el
//! resumen es una mejora, nunca un requisito.
//!
//! Las funciones con App (`compactAgentTurnMessages`) quedan como composición
//! libre sobre `compact_agent_messages_for_spec_summarized` de `compact.rs`;
//! el provider va como seam (`SemanticComplete`).

use estarus_rules::types_chat::ChatMessage;

use super::turn_context::TurnContext;

/// `compactionSpanKey`: identifica el tramo colapsado (hash FNV-1a del rol y
/// el contenido recortado de cada mensaje): mismo tramo → mismo resumen.
pub fn compaction_span_key(dropped: &[ChatMessage]) -> String {
    let mut b = String::new();
    for m in dropped {
        b.push_str(&m.role);
        b.push('|');
        b.push_str(&super::truncate_head_chars(&m.text_content(), 200));
        b.push('\n');
    }
    let mut hash: u64 = 14_695_981_039_346_656_037;
    for by in b.as_bytes() {
        hash ^= u64::from(*by);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("{hash:016x}")
}

/// La llamada al motor para el resumen (`agentProvider().Complete`): devuelve
/// el content o `None` si falló. El timeout de 30 s lo pone el orquestador.
pub type SemanticComplete<'a> = &'a mut dyn FnMut(&[ChatMessage]) -> Option<String>;

/// `semanticHistorySummary`: pide al motor activo un resumen corto del tramo
/// antiguo. Salida acotada (≤1600 runes); si el motor no responde o responde
/// mal, `None` y el llamador cae al recorte mecánico.
pub fn semantic_history_summary(
    dropped: &[ChatMessage],
    model: &str,
    complete: SemanticComplete<'_>,
) -> Option<String> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let mut b = String::new();
    for m in dropped {
        let line = m.text_content().trim().to_string();
        if line.is_empty() {
            continue;
        }
        b.push_str(&format!("[{}] {}\n", m.role, line));
        if b.len() > 8000 {
            break;
        }
    }
    if b.is_empty() {
        return None;
    }
    let prompt = vec![
        ChatMessage {
            role: "system".to_string(),
            content: "Eres un asistente que resume conversaciones de trabajo para que otra instancia continúe la tarea. Resume en español, máximo 150 palabras: objetivo del usuario, decisiones tomadas, archivos creados o editados y qué queda pendiente. Sin florituras, sin despedidas.".to_string(),
            ..Default::default()
        },
        ChatMessage {
            role: "user".to_string(),
            content: format!("Resume esta conversación anterior:\n\n{b}"),
            ..Default::default()
        },
    ];
    let result = complete(&prompt)?;
    let summary = result.trim().to_string();
    if summary.is_empty() || summary.chars().count() > 1600 {
        return None;
    }
    Some(summary)
}

/// `semanticHistorySummaryCached` con la caché por turno: mismo tramo
/// colapsado → mismo resumen, sin nueva llamada al motor. Un resumen nuevo
/// deja su evento en la bitácora. `state` es `None` fuera de turno.
#[allow(clippy::too_many_arguments)]
pub fn semantic_history_summary_cached(
    ctx: &TurnContext,
    dropped: &[ChatMessage],
    state: Option<&mut super::turn_state::CoreTurnState>,
    data_dir: &str,
    model: &str,
    complete: SemanticComplete<'_>,
) -> (String, bool) {
    if dropped.len() < 4 {
        return (String::new(), false);
    }
    let key = compaction_span_key(dropped);
    if let Some(st) = state.as_deref() {
        if st.compaction_key == key && !st.compaction_summary.is_empty() {
            return (st.compaction_summary.clone(), true);
        }
    }
    let Some(summary) = semantic_history_summary(dropped, model, complete) else {
        return (String::new(), false);
    };
    if let Some(st) = state {
        st.compaction_key = key;
        st.compaction_summary = summary.clone();
    }
    crate::stores::session_bitacora::append_bitacora_event(
        data_dir,
        &ctx.identity.session_id,
        &mut crate::stores::session_bitacora::SessionBitacoraEvent {
            event_type: crate::stores::session_bitacora::BITACORA_COMPACTION.to_string(),
            turn_id: ctx.identity.turn_id.clone(),
            note: format!("resumen semántico de {} mensajes antiguos", dropped.len()),
            ..Default::default()
        },
    );
    (summary, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    /// `presionDeContextoHistoria`: la historia larga que fuerza la compactación.
    fn presion_de_contexto_historia() -> Vec<ChatMessage> {
        let mut msgs = vec![ChatMessage {
            role: "system".to_string(),
            content: "Sistema.".to_string(),
            ..Default::default()
        }];
        for i in 0..14 {
            msgs.push(ChatMessage {
                role: "user".to_string(),
                content: format!(
                    "Trabajemos en el archivo de prueba número {}: {}",
                    char::from(b'a' + i),
                    "detalle de contexto ".repeat(100)
                ),
                ..Default::default()
            });
            msgs.push(ChatMessage {
                role: "assistant".to_string(),
                content: "Anotado, sigo con la tarea ".repeat(100),
                ..Default::default()
            });
        }
        msgs
    }

    #[test]
    fn test_compactacion_semantica_aplica_resumen() {
        let dir = temp_dir("semantic_aplica");
        let ctx = TurnContext::with_identity("sess-sem", "turn-sem");
        let mut state = super::super::turn_state::CoreTurnState::default();
        let mut llamadas = 0usize;
        let out = super::super::compact::compact_agent_messages_for_spec_summarized(
            &presion_de_contexto_historia(),
            3000,
            &Default::default(),
            &mut |dropped| {
                semantic_history_summary_cached(
                    &ctx,
                    dropped,
                    Some(&mut state),
                    &dir,
                    "fake-model",
                    &mut |prompt| {
                        llamadas += 1;
                        assert!(!prompt.is_empty());
                        Some("Resumen: el usuario pidió crear notas.md y el asistente la creó con tres niveles.".to_string())
                    },
                )
            },
        );
        let joined: String = out.iter().map(|m| format!("{}\n", m.content)).collect();
        assert!(
            joined.contains("resumen semántico del propio modelo"),
            "el marco del resumen semántico no está"
        );
        assert!(
            joined.contains("el usuario pidió crear notas.md"),
            "el resumen del modelo no llegó al contexto"
        );
        assert!(llamadas > 0, "el resumidor no se llamó");
        let events = crate::stores::session_bitacora::read_bitacora_events(&dir, "sess-sem");
        assert!(
            !events.is_empty(),
            "la compactación no dejó huella en la bitácora"
        );
        assert_eq!(
            events.last().unwrap().event_type,
            crate::stores::session_bitacora::BITACORA_COMPACTION
        );
    }

    #[test]
    fn test_compactacion_semantica_cae_a_mecanica() {
        let dir = temp_dir("semantic_mecanica");
        let ctx = TurnContext::with_identity("sess-sem-mec", "turn-sem");
        let mut state = super::super::turn_state::CoreTurnState::default();
        let out = super::super::compact::compact_agent_messages_for_spec_summarized(
            &presion_de_contexto_historia(),
            3000,
            &Default::default(),
            &mut |dropped| {
                // Provider sin texto: sin resumen → recorte mecánico.
                semantic_history_summary_cached(
                    &ctx,
                    dropped,
                    Some(&mut state),
                    &dir,
                    "fake-model",
                    &mut |_| Some(String::new()),
                )
            },
        );
        let joined: String = out.iter().map(|m| format!("{}\n", m.content)).collect();
        assert!(
            !joined.contains("resumen semántico del propio modelo"),
            "el resumen semántico no debía aplicarse sin motor que responda"
        );
        assert!(joined.contains("[Historial compactado para dejar sitio al contexto reciente]"));
        assert!(joined.contains("Mensajes anteriores compactados:"));
    }

    #[test]
    fn test_caché_del_resumen_por_turno() {
        let ctx = TurnContext::with_identity("sess-cache", "turn-cache");
        let mut state = super::super::turn_state::CoreTurnState::default();
        let dropped: Vec<ChatMessage> = (0..6)
            .map(|i| ChatMessage {
                role: "user".to_string(),
                content: format!("mensaje {i}: {}", "detalle ".repeat(40)),
                ..Default::default()
            })
            .collect();
        let mut llamadas = 0usize;
        let (s1, ok1) = semantic_history_summary_cached(
            &ctx,
            &dropped,
            Some(&mut state),
            "",
            "fake-model",
            &mut |_| {
                llamadas += 1;
                Some("primer resumen".to_string())
            },
        );
        assert!(ok1 && s1 == "primer resumen");
        let (s2, ok2) = semantic_history_summary_cached(
            &ctx,
            &dropped,
            Some(&mut state),
            "",
            "fake-model",
            &mut |_| {
                llamadas += 1;
                Some("segundo resumen".to_string())
            },
        );
        assert!(
            ok2 && s2 == "primer resumen",
            "la caché evita la segunda llamada"
        );
        assert_eq!(llamadas, 1);
    }

    #[test]
    fn test_resumen_tope_de_runes() {
        let dropped: Vec<ChatMessage> = (0..6)
            .map(|i| ChatMessage {
                role: "user".to_string(),
                content: format!("mensaje {i}: {}", "detalle ".repeat(40)),
                ..Default::default()
            })
            .collect();
        let largo = "x".repeat(1700);
        let got = semantic_history_summary(&dropped, "fake-model", &mut |_| Some(largo.clone()));
        assert!(got.is_none(), "un resumen de >1600 runes no vale");
        let corto =
            semantic_history_summary(&dropped, "fake-model", &mut |_| Some("breve".to_string()));
        assert_eq!(corto.as_deref(), Some("breve"));
        // Sin modelo activo, ni llamada.
        assert!(semantic_history_summary(&dropped, "  ", &mut |_| Some("x".into())).is_none());
    }
}
