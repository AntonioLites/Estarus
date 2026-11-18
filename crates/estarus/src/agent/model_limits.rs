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

// ---------------------------------------------------------------------------
// Diagnóstico de errores del motor (wires/model_limits.go, parte de texto)
// ---------------------------------------------------------------------------

/// `LooksLikeContextOverflow`: ¿el fallo es de ventana de contexto llena?
/// Tiempo y cancelación NO son contexto («context deadline exceeded» decía
/// «el contexto se llenó»).
pub fn looks_like_context_overflow(err: &str) -> bool {
    if err.is_empty() {
        return false;
    }
    let c = err.to_lowercase();
    if [
        "deadline",
        "timeout",
        "canceled",
        "cancelled",
        "cancelado",
        "cancelada",
    ]
    .iter()
    .any(|m| c.contains(m))
    {
        return false;
    }
    if [
        "context length",
        "context window",
        "maximum context",
        "too many tokens",
        "prompt is too long",
        "reduce the length",
        "el contexto del modelo se llenó",
    ]
    .iter()
    .any(|m| c.contains(m))
    {
        return true;
    }
    c.contains("exceed") && c.contains("context")
}

/// `ParseContextOverflow`: extrae (ventana, tokens del prompt) del error.
pub fn parse_context_overflow(err: &str) -> (i64, i64) {
    if err.is_empty() {
        return (0, 0);
    }
    static RE_CTX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_PROMPT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let raw = err.to_lowercase();
    let mut ctx_win = 0i64;
    let mut prompt_tokens = 0i64;
    let re_ctx = RE_CTX.get_or_init(|| {
        regex::Regex::new(r"(?:maximum context length|context length|max_model_len) of (\d+)")
            .unwrap()
    });
    let re_prompt =
        RE_PROMPT.get_or_init(|| regex::Regex::new(r"(\d+) tokens from the input").unwrap());
    if let Some(m) = re_ctx.captures(&raw) {
        ctx_win = m.get(1).and_then(|v| v.as_str().parse().ok()).unwrap_or(0);
    }
    if let Some(m) = re_prompt.captures(&raw) {
        prompt_tokens = m.get(1).and_then(|v| v.as_str().parse().ok()).unwrap_or(0);
    }
    (ctx_win, prompt_tokens)
}

/// `translateProviderAPIError` (wires/helpers.go): el mensaje humano de un
/// error JSON estilo OpenAI, o "" si no lo hay.
pub fn translate_provider_api_error_for_wires(raw: &str) -> String {
    #[derive(serde::Deserialize, Default)]
    struct ErrDetail {
        #[serde(default)]
        message: String,
        #[serde(default)]
        code: String,
    }
    #[derive(serde::Deserialize, Default)]
    struct Payload {
        #[serde(default)]
        error: Option<ErrDetail>,
        #[serde(default)]
        message: String,
        #[serde(default)]
        code: String,
    }
    let body = raw.trim();
    let mut payload = Payload::default();
    if let Some(i) = body.find('{') {
        if let Some(j) = body.rfind('}') {
            if j > i {
                if let Ok(p) = serde_json::from_str::<Payload>(&body[i..=j]) {
                    payload = p;
                }
            }
        }
    }
    let detail_code = payload
        .error
        .as_ref()
        .map(|e| e.code.clone())
        .unwrap_or_default();
    let detail_msg = payload
        .error
        .as_ref()
        .map(|e| e.message.clone())
        .unwrap_or_default();
    let code = if detail_code.trim().is_empty() {
        payload.code.trim()
    } else {
        detail_code.trim()
    }
    .to_lowercase();
    let msg = if detail_msg.trim().is_empty() {
        payload.message.trim()
    } else {
        detail_msg.trim()
    }
    .to_lowercase();
    let blob = raw.to_lowercase();
    if code == "motor_offline"
        || msg.contains("motor de inferencia no disponible")
        || blob.contains(r#""code":"motor_offline""#)
    {
        return "La Centralita respondió, pero su motor de inferencia no está en marcha. En Spark, carga el modelo y vuelve a intentar.".to_string();
    }
    if code == "model_not_found" || msg.contains("model is not available") {
        return "La Centralita no tiene un modelo cargado. En Spark, selecciona o carga un modelo y reintenta.".to_string();
    }
    let human = detail_msg.trim().to_string();
    if !human.is_empty() && !human.contains('{') && !looks_like_context_overflow(&human) {
        return human;
    }
    String::new()
}

/// `UserFacingMotorError`: el resumen en español de un fallo del motor.
pub fn user_facing_motor_error(err: &str) -> String {
    if err.is_empty() {
        return String::new();
    }
    let c = err.to_lowercase();
    if c.contains("deadline") || c.contains("timeout") {
        return "El motor tardó demasiado en responder y se agotó el tiempo de espera. Revisa que el motor esté vivo y reintenta.".to_string();
    }
    if looks_like_context_overflow(err) {
        return "El contexto del modelo se llenó. Recorté el historial; si sigue, abre un chat nuevo.".to_string();
    }
    let translated = translate_provider_api_error_for_wires(err);
    if !translated.is_empty() {
        return translated;
    }
    let mut s = err.to_string();
    if let Some(i) = s.find('{') {
        s = s[..i].trim().to_string();
    }
    let s = s.trim().to_string();
    let s = s
        .strip_prefix("El motor respondió con")
        .unwrap_or(&s)
        .trim()
        .to_string();
    if s.is_empty() {
        return "El motor falló al responder.".to_string();
    }
    crate::stores::truncate_runes(&estarus_rules::runtime_helpers::clip_err(&s, 160), 160)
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
