//! Protocolos de wire contra el proveedor, port de
//! `Estarus/internal/estarus/agent_wire.go` (mapeo del kind de ZCode, nota 11).

use std::fmt;

/// El protocolo que se habla contra un proveedor:
/// - `anthropic` → anthropic-messages (POST /v1/messages)
/// - `openai` → openai-responses (POST /v1/responses)
/// - `openai-compatible` → openai-chat-completions (POST /chat/completions)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireKind {
    OpenAICompatible,
    Anthropic,
    OpenAI,
}

impl fmt::Display for WireKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl WireKind {
    /// El nombre canónico (el `String()` de Go).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenAICompatible => "openai-compatible",
            Self::Anthropic => "anthropic",
            Self::OpenAI => "openai",
        }
    }
}

/// `normalizeWireKind`.
pub fn normalize_wire_kind(s: &str) -> WireKind {
    match s.trim().to_lowercase().as_str() {
        "anthropic" | "anthropic-messages" => WireKind::Anthropic,
        "openai" | "openai-responses" | "responses" => WireKind::OpenAI,
        _ => WireKind::OpenAICompatible,
    }
}

/// `activeWire` como función libre: Centralita es el único proveedor
/// multi-gateway y lleva wire explícito en su perfil; los motores locales
/// (Estarus, LM Studio) siempre hablan openai-compatible.
pub fn active_wire(provider_key: &str, centralita_wire: Option<&str>) -> WireKind {
    const AI_PROVIDER_CENTRALITA: &str = "centralita";
    if provider_key != AI_PROVIDER_CENTRALITA {
        return WireKind::OpenAICompatible;
    }
    match centralita_wire {
        Some(w) if !w.is_empty() => normalize_wire_kind(w),
        _ => WireKind::OpenAICompatible,
    }
}

/// `wireEndpoint`: el path HTTP correcto para cada wire sobre la base (ya
/// normalizada a `/v1` para Centralita).
pub fn wire_endpoint(base_url: &str, wire: WireKind) -> String {
    let base = base_url.trim().trim_end_matches('/');
    match wire {
        WireKind::Anthropic => format!("{base}/messages"),
        WireKind::OpenAI => format!("{base}/responses"),
        WireKind::OpenAICompatible => format!("{base}/chat/completions"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_wire_kind() {
        let casos = [
            ("", WireKind::OpenAICompatible),
            ("openai-compatible", WireKind::OpenAICompatible),
            ("chat", WireKind::OpenAICompatible),
            ("anthropic", WireKind::Anthropic),
            ("Anthropic", WireKind::Anthropic),
            ("anthropic-messages", WireKind::Anthropic),
            ("openai", WireKind::OpenAI),
            ("openai-responses", WireKind::OpenAI),
            ("responses", WireKind::OpenAI),
        ];
        for (input, esperado) in casos {
            assert_eq!(
                normalize_wire_kind(input),
                esperado,
                "normalizeWireKind({input:?})"
            );
        }
    }

    #[test]
    fn test_wire_endpoint() {
        let base = "http://127.0.0.1:1234/v1";
        assert_eq!(
            wire_endpoint(base, WireKind::OpenAICompatible),
            format!("{base}/chat/completions")
        );
        assert_eq!(
            wire_endpoint(base, WireKind::Anthropic),
            format!("{base}/messages")
        );
        assert_eq!(
            wire_endpoint(base, WireKind::OpenAI),
            format!("{base}/responses")
        );
        assert_eq!(
            wire_endpoint("http://127.0.0.1:39291", WireKind::Anthropic),
            "http://127.0.0.1:39291/messages"
        );
    }

    #[test]
    fn test_active_wire() {
        // Los motores locales siempre openai-compatible.
        assert_eq!(active_wire("estarus", None), WireKind::OpenAICompatible);
        // Centralita por defecto openai-compatible; el perfil puede cambiarla.
        assert_eq!(
            active_wire("centralita", Some("http://x/v1")),
            WireKind::OpenAICompatible
        );
        assert_eq!(
            active_wire("centralita", Some("anthropic")),
            WireKind::Anthropic
        );
        // Sin centralita configurada, no hay pánico.
        assert_eq!(active_wire("centralita", None), WireKind::OpenAICompatible);
    }
}
