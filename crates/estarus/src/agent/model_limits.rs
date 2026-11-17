//! Estimación de tokens, port de `Estarus/internal/estarus/wires/model_limits.go`
//! (las funciones que el lazo del agente necesita; el resto del fichero va con
//! F6). `EstimateTextTokens` es idéntico al de infra/usage.go — misma fórmula
//! (runes+3)/4 — así que se reutiliza.

use estarus_rules::types_chat::ChatMessage;

/// `MinAgentToolRoundTokens`: suelo de una ronda con herramientas (QA
/// 01/10/2026: por debajo, finish=length en cada ronda).
pub const MIN_AGENT_TOOL_ROUND_TOKENS: i32 = 2048;

/// `EstimateMessagesTokens`.
pub fn estimate_messages_tokens(messages: &[ChatMessage]) -> i32 {
    let mut n: i32 = 0;
    for message in messages {
        n += crate::infra::usage::estimate_text_tokens(&message.text_content()) as i32;
        n += message.extra_vision_tokens();
        for call in &message.tool_calls {
            n += crate::infra::usage::estimate_text_tokens(&call.function.name) as i32;
            n += crate::infra::usage::estimate_text_tokens(&call.function.arguments) as i32;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_estimate_messages_tokens() {
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "abcdefgh".into(), // 2 tokens
            ..Default::default()
        }];
        assert_eq!(estimate_messages_tokens(&msgs), 2);
    }
}
