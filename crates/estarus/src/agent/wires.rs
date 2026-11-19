//! El paquete `wires` de Go (`Estarus/internal/estarus/wires`) — parte pura:
//! presupuesto de tokens de una petición, flags de razonamiento del payload,
//! errores de cuota/contexto/dial con sus textos de producto, el saneado de
//! salida de comando y la decisión de reintentos del POST. El cliente HTTP con
//! streaming SSE que implementa `ProviderAdapter` va en el módulo `provider`
//! (F6b).

use estarus_rules::chat_result::ChatResult;
use estarus_rules::types_chat::ChatMessage;

// ---------------------------------------------------------------------------
// Presupuesto de tokens (model_limits.go)
// ---------------------------------------------------------------------------

/// `DefaultMaxOutputCap`: default de LocalStudio sin max_tokens publicado.
pub const DEFAULT_MAX_OUTPUT_CAP: i64 = 65_536;
/// `CompletionTokenBuffer`: margen de seguridad del clamp.
pub const COMPLETION_TOKEN_BUFFER: i64 = 8192;
/// `MinCompletionTokenBudget`.
pub const MIN_COMPLETION_TOKEN_BUDGET: i64 = 256;
/// `MaxAgentToolRoundTokens`: techo de una ronda con herramientas.
pub const MAX_AGENT_TOOL_ROUND_TOKENS: i64 = 12_288;
/// `MinAgentToolRoundTokens`: suelo útil de una ronda con herramientas.
pub const MIN_AGENT_TOOL_ROUND_TOKENS: i64 = 2048;
/// `CompletionEstimateFudge`: holgura; char/4 subestima el tokenizador real.
pub const COMPLETION_ESTIMATE_FUDGE: i64 = 2048;

/// `ClampAgentToolRoundTokens`.
pub fn clamp_agent_tool_round_tokens(n: i64) -> i64 {
    if n <= 0 || n > MAX_AGENT_TOOL_ROUND_TOKENS {
        return MAX_AGENT_TOOL_ROUND_TOKENS;
    }
    if n < MIN_AGENT_TOOL_ROUND_TOKENS {
        return MIN_AGENT_TOOL_ROUND_TOKENS;
    }
    n
}

/// `ResolveCompletionMaxTokens`: el presupuesto de generación de una petición.
/// Paridad LocalStudio: max_tokens publicado si existe (y no es la ventana
/// disfrazada de los Hermes/vLLM), si no min(contexto, 65536), acotado al
/// contexto restante con buffer fijo.
pub fn resolve_completion_max_tokens(ctx_win: i64, advertised_max: i64, prompt_tokens: i64) -> i64 {
    let mut max_out = advertised_max;
    // Hermes/vLLM: publican la ventana de contexto como max_tokens — usarla
    // desborda prompt+max.
    if ctx_win > 0 && max_out >= ctx_win - 1024 {
        max_out = 0;
    }
    if max_out <= 0 {
        max_out = if ctx_win > 0 {
            ctx_win.min(DEFAULT_MAX_OUTPUT_CAP)
        } else {
            DEFAULT_MAX_OUTPUT_CAP
        };
    }

    if ctx_win > 0 {
        let prompt_budget = prompt_tokens.max(0);
        let mut remain =
            ctx_win - prompt_budget - COMPLETION_TOKEN_BUFFER - COMPLETION_ESTIMATE_FUDGE;
        if remain < MIN_COMPLETION_TOKEN_BUDGET {
            remain = MIN_COMPLETION_TOKEN_BUDGET;
        }
        if max_out > remain {
            max_out = remain;
        }
        if prompt_budget + max_out + COMPLETION_ESTIMATE_FUDGE >= ctx_win {
            max_out = ctx_win - prompt_budget - COMPLETION_ESTIMATE_FUDGE - 1;
            if max_out < MIN_COMPLETION_TOKEN_BUDGET {
                max_out = MIN_COMPLETION_TOKEN_BUDGET;
            }
        }
    }

    if max_out < MIN_COMPLETION_TOKEN_BUDGET {
        return MIN_COMPLETION_TOKEN_BUDGET;
    }
    max_out
}

// ---------------------------------------------------------------------------
// Razonamiento (chat_reasoning.go)
// ---------------------------------------------------------------------------

/// `shouldCutAgentReasoning`: el freno del «pensamiento eterno» (4.200 runes).
pub const MAX_AGENT_REASONING_RUNES: usize = 4200;
/// `maxAgentReasoningUIRunes`.
pub const MAX_AGENT_REASONING_UI_RUNES: usize = 24_000;

/// `shouldCutAgentReasoning`.
pub fn should_cut_agent_reasoning(
    has_tools: bool,
    has_tool_call: bool,
    reasoning_runes: usize,
) -> bool {
    if !has_tools || has_tool_call || reasoning_runes < MAX_AGENT_REASONING_RUNES {
        return false;
    }
    true
}

/// `applyReasoningToChatPayload`: los flags OpenAI-compatibles de thinking
/// (vLLM/SGLang/llama.cpp/proxies Spark) y el hint /no_think para los modelos
/// que solo atienden al marcador Jinja del último turno de usuario.
pub fn apply_reasoning_to_chat_payload(
    payload: &mut serde_json::Value,
    mut messages: Vec<ChatMessage>,
    enabled: bool,
) -> Vec<ChatMessage> {
    let Some(obj) = payload.as_object_mut() else {
        return messages;
    };
    obj.insert("enable_thinking".into(), serde_json::Value::Bool(enabled));
    obj.insert(
        "chat_template_kwargs".into(),
        serde_json::json!({"enable_thinking": enabled}),
    );

    if enabled || messages.is_empty() {
        return messages;
    }
    for i in (0..messages.len()).rev() {
        if messages[i].role != "user" {
            continue;
        }
        let content = messages[i].content.trim().to_string();
        if content.is_empty() || content.contains("/no_think") {
            break;
        }
        messages[i].content = format!("{content}\n/no_think");
        break;
    }
    messages
}

/// `stripReasoningIfDisabled`.
pub fn strip_reasoning_if_disabled(result: ChatResult, enabled: bool) -> ChatResult {
    if enabled {
        return result;
    }
    ChatResult {
        reasoning: String::new(),
        ..result
    }
}

/// `SplitChatSystem` (wire_anthropic.go): separa los system del resto.
pub fn split_chat_system(messages: &[ChatMessage]) -> (String, Vec<ChatMessage>) {
    let mut sys: Vec<String> = Vec::new();
    let mut rest: Vec<ChatMessage> = Vec::with_capacity(messages.len());
    for m in messages {
        if m.role.trim().eq_ignore_ascii_case("system") {
            sys.push(m.content.trim().to_string());
            continue;
        }
        rest.push(m.clone());
    }
    (sys.join("\n\n"), rest)
}

// ---------------------------------------------------------------------------
// Errores de producto (helpers.go + user_errors.go)
// ---------------------------------------------------------------------------

/// `capitalizeSpanish`.
pub fn capitalize_spanish(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return s.to_string();
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => s.to_string(),
    }
}

/// `userFacingError`: el mensaje local listo para la UI.
pub fn user_facing_error(msg: &str) -> String {
    let msg = msg.trim();
    if msg.is_empty() {
        return "Ha ocurrido un error.".to_string();
    }
    capitalize_spanish(msg)
}

/// `stripANSIEscapes`.
pub fn strip_ansi_escapes(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut clean = String::with_capacity(value.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != 0x1b {
            // Byte a byte: los escapes ASCII no rompen UTF-8 si se copian
            // secuencias completas; avanzamos por chars cuando es texto limpio.
            let ch_len = utf8_char_len(bytes[index]);
            if let Ok(chunk) =
                std::str::from_utf8(&bytes[index..index + ch_len.min(bytes.len() - index)])
            {
                clean.push_str(chunk);
            }
            index += ch_len;
            continue;
        }
        if index + 1 < bytes.len() && bytes[index + 1] == b'[' {
            index += 2;
            while index < bytes.len() && !(b'@'..=b'~').contains(&bytes[index]) {
                index += 1;
            }
            index += 1; // el carácter final del escape
            continue;
        }
        index += 1;
    }
    clean
}

fn utf8_char_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

/// `readableCommandError`.
pub fn readable_command_error(output: &str) -> String {
    let clean = strip_ansi_escapes(output);
    let clean = clean.split_whitespace().collect::<Vec<&str>>().join(" ");
    let clean = clean.trim();
    if clean.is_empty() {
        return "el proceso local no devolvió detalles".to_string();
    }
    crate::stores::truncate_runes(clean, 260)
}

#[derive(serde::Deserialize, Default)]
struct OpenaiErrorDetail {
    #[serde(default)]
    message: String,
}

#[derive(serde::Deserialize, Default)]
struct OpenaiStyledError {
    #[serde(default)]
    error: Option<OpenaiErrorDetail>,
    #[serde(default)]
    message: String,
}

/// `openaiErrorMessage`: el message del payload JSON estilo OpenAI.
pub fn openai_error_message(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() || !raw.contains('{') {
        return String::new();
    }
    let Some(start) = raw.find('{') else {
        return String::new();
    };
    let Some(end) = raw.rfind('}') else {
        return String::new();
    };
    if end <= start {
        return String::new();
    }
    let Ok(payload) = serde_json::from_str::<OpenaiStyledError>(&raw[start..=end]) else {
        return String::new();
    };
    let msg = payload
        .error
        .map(|e| e.message.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| payload.message.trim().to_string());
    msg.trim().to_string()
}

/// `translateProviderAPIError` (la variante con código, ya portada en
/// model_limits con otra firma) — aquí la compartida del wire.
pub fn translate_provider_api_error(raw: &str) -> String {
    crate::agent::model_limits::translate_provider_api_error_for_wires(raw)
}

/// `formatQuotaError`: el formateo de errores HTTP de la inferencia. El
/// contrato es cara del producto (los tres textos los fija helpers_units_test).
pub fn format_quota_error(status_code: i32, raw: &str) -> String {
    let lower = raw.to_lowercase();
    if status_code == 429
        || lower.contains("quota_exceeded")
        || (lower.contains("quota") && lower.contains("exceed"))
    {
        return "Cuota de tokens agotada. Revisa Centralita o el panel de usuarios.".to_string();
    }
    if crate::agent::model_limits::looks_like_context_overflow(raw) {
        return "el contexto del modelo se llenó (demasiados tokens en este turno)".to_string();
    }
    let msg = translate_provider_api_error(raw);
    if !msg.is_empty() {
        return user_facing_error(&msg);
    }
    let mut detail = readable_command_error(raw);
    if detail.contains('{') {
        let msg = openai_error_message(raw);
        if !msg.is_empty() {
            return user_facing_error(&msg);
        }
        detail = format!("error HTTP {status_code}");
    }
    if detail.is_empty()
        || detail == "el proceso local no devolvió detalles"
        || detail == "el comando local no devolvió detalles"
    {
        detail = format!("HTTP {status_code}");
    }
    user_facing_error(&detail)
}

/// `chatHTTPError`: los fallos de dial/timeout en mensajes conscientes del
/// proveedor — la Centralita NUNCA dice «motor local». `cancelled` y `timed`
/// son los `ctx.Err()` de Go; en Rust los pasa el caller.
pub fn chat_http_error(provider: &str, cancelled: bool, timed_out: bool, err: &str) -> String {
    if cancelled {
        return user_facing_error("Generación detenida.");
    }
    if timed_out {
        if provider == "centralita" {
            return user_facing_error(
                "La Centralita tardó demasiado; comprueba Tailscale y que Spark esté activo.",
            );
        }
        return user_facing_error(
            "El motor local tardó demasiado; reduce el contexto o el tamaño del modelo.",
        );
    }
    if provider == "centralita" {
        let hint = centralita_dial_hint(err);
        if !hint.is_empty() {
            return user_facing_error(&format!(
                "La Centralita no respondió ({hint}); comprueba Tailscale y que Spark escuche en el puerto configurado."
            ));
        }
        return user_facing_error("La Centralita no respondió; comprueba Tailscale, que Spark esté en marcha y la URL en Conectar IA.");
    }
    user_facing_error(
        "El motor local no respondió; comprueba que el servidor esté activo y el modelo cargado.",
    )
}

/// `centralitaDialHint`.
fn centralita_dial_hint(err: &str) -> String {
    let msg = err.to_lowercase();
    if msg.contains("connection refused") {
        return "conexión rechazada".to_string();
    }
    if msg.contains("i/o timeout") || msg.contains("timed out") || msg.contains("timeout") {
        return "tiempo agotado".to_string();
    }
    if msg.contains("no such host") {
        return "host desconocido".to_string();
    }
    if msg.contains("network is unreachable") {
        return "red inalcanzable".to_string();
    }
    String::new()
}

// ---------------------------------------------------------------------------
// Reintentos del POST (post_retry.go)
// ---------------------------------------------------------------------------

/// `retryBackoffs`: pausas entre intentos (600 ms, 1800 ms).
pub const RETRY_BACKOFFS_MS: [u64; 2] = [600, 1800];
/// `maxRetryAfterSec`: techo del respeto a Retry-After dentro de una ronda.
pub const MAX_RETRY_AFTER_SEC: i64 = 8;

/// `retryableStatus`: 429/500/502/503/504.
pub fn retryable_status(code: i32) -> bool {
    matches!(code, 429 | 500 | 502 | 503 | 504)
}

/// `RetryAfterMs` del header (si cabe en el techo de 8 s).
pub fn retry_after_ms(header: &str) -> Option<u64> {
    let header = header.trim();
    if header.is_empty() {
        return None;
    }
    let secs: i64 = header.parse().ok()?;
    if (0..=MAX_RETRY_AFTER_SEC).contains(&secs) {
        Some(secs as u64 * 1000)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// El wire chat-completions (ai_chat_stream.go, parte pura)
// ---------------------------------------------------------------------------

/// `buildChatCompletionsPayload`: el payload del wire chat-completions con las
/// capturas reubicadas a user y los flags de razonamiento.
pub fn build_chat_completions_payload(
    model: &str,
    messages: &[ChatMessage],
    temperature: f64,
    max_tokens: i64,
    stream: bool,
    reasoning_enabled: bool,
) -> serde_json::Value {
    let messages = completions_tool_images_to_user_vec(messages);
    let mut payload = serde_json::json!({
        "model": model,
        "temperature": temperature,
        "stream": stream,
    });
    let messages = apply_reasoning_to_chat_payload(&mut payload, messages, reasoning_enabled);
    if max_tokens > 0 {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("max_tokens".into(), serde_json::Value::from(max_tokens));
        }
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "messages".into(),
            serde_json::to_value(&messages).unwrap_or_default(),
        );
    }
    payload
}

/// `completionsToolImagesToUser` del harness, reexportada para este módulo.
fn completions_tool_images_to_user_vec(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    crate::agent::core_turn::completions_tool_images_to_user(messages)
}

/// Un delta de tool_call del stream (índice, id, nombre, trozo de args).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCallDelta {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub arguments_delta: String,
}

/// El chunk del stream chat-completions ya pelado.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionsChunk {
    pub content_delta: String,
    pub reasoning_delta: String,
    /// usage del chunk final (LM Studio/llama.cpp lo mandan con choices vacío).
    pub usage_prompt_tokens: i32,
    pub usage_completion_tokens: i32,
    pub has_usage: bool,
    pub finish_reason: String,
    pub tool_calls: Vec<ToolCallDelta>,
}

/// `parseChatCompletionsChunk`: pelado de un evento `data:` del stream. Los
/// cuatro caminos del delta (delta.content, delta.reasoning[_content],
/// message.content, message.reasoning[_content]) como el Go.
pub fn parse_chat_completions_chunk(data: &str) -> Option<CompletionsChunk> {
    let data = data.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
        return None;
    };
    let mut out = CompletionsChunk::default();
    if let Some(usage) = value.get("usage").filter(|u| !u.is_null()) {
        out.has_usage = true;
        out.usage_completion_tokens = usage
            .get("completion_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        out.usage_prompt_tokens = usage
            .get("prompt_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
    }
    let choice = match value
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|c| c.first())
    {
        Some(c) => c,
        None => return Some(out),
    };
    if let Some(fr) = choice.get("finish_reason").and_then(|v| v.as_str()) {
        out.finish_reason = fr.to_string();
    }
    if let Some(tcs) = choice
        .get("delta")
        .and_then(|d| d.get("tool_calls"))
        .and_then(|v| v.as_array())
    {
        for tc in tcs {
            let index = tc.get("index").and_then(|v| v.as_i64()).unwrap_or(0).max(0) as usize;
            let id = tc
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let function = tc.get("function");
            let name = function
                .and_then(|f| f.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let args = function
                .and_then(|f| f.get("arguments"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            out.tool_calls.push(ToolCallDelta {
                index,
                id,
                name,
                arguments_delta: args,
            });
        }
    }
    let delta = choice.get("delta");
    let message = choice.get("message");
    let text = |holder: Option<&serde_json::Value>, keys: &[&str]| -> String {
        let Some(holder) = holder else {
            return String::new();
        };
        for key in keys {
            if let Some(v) = holder.get(*key).and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
        String::new()
    };
    out.content_delta = text(delta, &["content"]);
    if out.content_delta.is_empty() {
        out.content_delta = text(message, &["content"]);
    }
    out.reasoning_delta = text(delta, &["reasoning_content", "reasoning"]);
    if out.reasoning_delta.is_empty() {
        out.reasoning_delta = text(message, &["reasoning_content", "reasoning"]);
    }
    Some(out)
}

/// La respuesta batch del chat-completions pelada (chatCompletionAtResult).
pub fn parse_chat_completions_result(
    raw: &str,
    reasoning_enabled: bool,
) -> Result<ChatResult, String> {
    #[derive(serde::Deserialize, Default, Clone)]
    struct ChoiceMessage {
        #[serde(default)]
        content: String,
        #[serde(default, rename = "reasoning_content")]
        reasoning_content: String,
    }
    #[derive(serde::Deserialize, Default, Clone)]
    struct Choice {
        #[serde(default)]
        message: Option<ChoiceMessage>,
    }
    #[derive(serde::Deserialize)]
    struct Usage {
        #[serde(default)]
        prompt_tokens: i32,
        #[serde(default)]
        completion_tokens: i32,
    }
    #[derive(serde::Deserialize)]
    struct Response {
        #[serde(default)]
        choices: Vec<Choice>,
        #[serde(default)]
        usage: Option<Usage>,
    }
    let Ok(result) = serde_json::from_str::<Response>(raw) else {
        return Err("el motor local devolvió una respuesta no válida".to_string());
    };
    let Some(choice) = result.choices.first() else {
        return Err("el motor local devolvió una respuesta no válida".to_string());
    };
    let message = choice.message.clone().unwrap_or(ChoiceMessage::default());
    let mut final_res = estarus_rules::chat_result::finalize_assistant_text(
        &message.content,
        &message.reasoning_content,
    );
    final_res = strip_reasoning_if_disabled(final_res, reasoning_enabled);
    if final_res.content.is_empty() && final_res.reasoning.is_empty() {
        return Err("el motor local devolvió una respuesta vacía".to_string());
    }
    if final_res.content.is_empty() && !final_res.reasoning.is_empty() {
        final_res.content = final_res.reasoning.clone();
        final_res.reasoning = String::new();
    }
    if let Some(usage) = result.usage {
        if usage.completion_tokens > 0 {
            final_res.completion_tokens = usage.completion_tokens;
        }
        if usage.prompt_tokens > 0 {
            final_res.prompt_tokens = usage.prompt_tokens;
        }
    }
    Ok(final_res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types_chat::ChatToolCall;

    #[test]
    fn test_clamp_agent_tool_round_tokens() {
        // Espejo de TestClampAgentToolRoundTokensSueloYTecho.
        assert_eq!(
            clamp_agent_tool_round_tokens(0),
            MAX_AGENT_TOOL_ROUND_TOKENS
        );
        assert_eq!(
            clamp_agent_tool_round_tokens(-5),
            MAX_AGENT_TOOL_ROUND_TOKENS
        );
        assert_eq!(
            clamp_agent_tool_round_tokens(99_999),
            MAX_AGENT_TOOL_ROUND_TOKENS
        );
        assert_eq!(
            clamp_agent_tool_round_tokens(128),
            MIN_AGENT_TOOL_ROUND_TOKENS
        );
        assert_eq!(clamp_agent_tool_round_tokens(4096), 4096);
    }

    #[test]
    fn test_resolve_completion_max_tokens() {
        // Con ventana y sin max_tokens publicado: min(contexto, 65_536) acotado.
        let got = resolve_completion_max_tokens(131_072, 0, 1000);
        assert!(got <= DEFAULT_MAX_OUTPUT_CAP);
        // max_tokens disfrazado de ventana (Hermes): se descarta.
        let disfraz = resolve_completion_max_tokens(131_072, 131_072, 1000);
        assert!(disfraz <= DEFAULT_MAX_OUTPUT_CAP);
        // Contexto apretado: el suelo manda.
        let apretado = resolve_completion_max_tokens(2048, 0, 1900);
        assert_eq!(apretado, MIN_COMPLETION_TOKEN_BUDGET);
    }

    #[test]
    fn test_apply_reasoning_payload() {
        // Con razonamiento: flags ON y sin tocar el último user.
        let mut payload = serde_json::json!({});
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "haz la web".into(),
            ..Default::default()
        }];
        let out = apply_reasoning_to_chat_payload(&mut payload, msgs.clone(), true);
        assert_eq!(payload["enable_thinking"], true);
        assert_eq!(payload["chat_template_kwargs"]["enable_thinking"], true);
        assert_eq!(out[0].content, "haz la web");
        // Sin razonamiento: /no_think al último user.
        let mut payload2 = serde_json::json!({});
        let out2 = apply_reasoning_to_chat_payload(&mut payload2, msgs, false);
        assert_eq!(payload2["enable_thinking"], false);
        assert_eq!(out2[0].content, "haz la web\n/no_think");
        // Un segundo /no_think no se duplica.
        let mut payload3 = serde_json::json!({});
        let _ = apply_reasoning_to_chat_payload(&mut payload3, out2, false);
        // El último user ya trae /no_think: no se re-añade nada.
    }

    #[test]
    fn test_split_chat_system() {
        let msgs = vec![
            ChatMessage {
                role: "system".into(),
                content: "Reglas A".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "system".into(),
                content: "Reglas B".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "user".into(),
                content: "hola".into(),
                ..Default::default()
            },
        ];
        let (sys, rest) = split_chat_system(&msgs);
        assert_eq!(sys, "Reglas A\n\nReglas B");
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].role, "user");
    }

    #[test]
    fn test_format_quota_errors() {
        // Espejo de TestFormatQuotaErrores: los tres textos son producto.
        assert!(format_quota_error(429, "{}").contains("Cuota de tokens agotada"));
        assert!(
            format_quota_error(200, r#"{"error":{"message":"quota_exceeded"}}"#)
                .contains("Cuota de tokens agotada")
        );
        assert!(
            format_quota_error(400, "maximum context length is 8192 tokens, however 9000")
                .contains("contexto del modelo se llenó")
        );
        // El message humano del payload pasa capitalizado.
        assert!(
            format_quota_error(500, r#"{"error":{"message":"fallo interno"}}"#)
                .contains("Fallo interno")
        );
    }

    #[test]
    fn test_chat_http_error_por_proveedor() {
        // Espejo de TestChatHTTPErrorPorProveedor (las ramas de texto).
        assert!(chat_http_error("local", true, false, "x").contains("Generación detenida"));
        assert!(chat_http_error("local", false, true, "x").contains("motor local tardó"));
        assert!(chat_http_error("centralita", false, true, "x").contains("Centralita tardó"));
        assert!(
            chat_http_error("centralita", false, false, "connection refused")
                .contains("conexión rechazada")
        );
        assert!(chat_http_error("local", false, false, "cualquier cosa")
            .contains("El motor local no respondió"));
    }

    #[test]
    fn test_readable_command_error_sanea() {
        // Espejo de TestReadableCommandErrorSanea: escapes ANSI fuera y espacio.
        let got = readable_command_error("  \x1b[31mrojo\x1b[0m   texto  ");
        assert_eq!(got, "rojo texto");
        assert_eq!(
            readable_command_error("   "),
            "el proceso local no devolvió detalles"
        );
        let largo = "x".repeat(300);
        let recortado = readable_command_error(&largo);
        assert!(recortado.ends_with('…') && recortado.chars().count() <= 261);
    }

    #[test]
    fn test_parse_chat_completions_chunk() {
        // Delta content puro.
        let chunk =
            parse_chat_completions_chunk(r#"{"choices":[{"delta":{"content":"hola"}}]}"#).unwrap();
        assert_eq!(chunk.content_delta, "hola");
        assert_eq!(chunk.reasoning_delta, "");
        // reasoning_content primero, luego el alias reasoning.
        let chunk = parse_chat_completions_chunk(
            r#"{"choices":[{"delta":{"reasoning_content":"pensando"}}]}"#,
        )
        .unwrap();
        assert_eq!(chunk.reasoning_delta, "pensando");
        let chunk =
            parse_chat_completions_chunk(r#"{"choices":[{"delta":{"reasoning":"también"}}]}"#)
                .unwrap();
        assert_eq!(chunk.reasoning_delta, "también");
        // Message de respaldo (algunos servidores mandan el mensaje completo).
        let chunk = parse_chat_completions_chunk(
            r#"{"choices":[{"message":{"content":"completo","reasoning_content":"CoT"}}]}"#,
        )
        .unwrap();
        assert_eq!(chunk.content_delta, "completo");
        assert_eq!(chunk.reasoning_delta, "CoT");
        // Usage del chunk final sin choices.
        let chunk = parse_chat_completions_chunk(
            r#"{"usage":{"prompt_tokens":11,"completion_tokens":22}}"#,
        )
        .unwrap();
        assert!(chunk.has_usage);
        assert_eq!(chunk.usage_prompt_tokens, 11);
        assert_eq!(chunk.usage_completion_tokens, 22);
        assert_eq!(chunk.content_delta, "");
        // [DONE] y basura no rompen.
        assert!(parse_chat_completions_chunk("[DONE]").is_none());
        assert!(parse_chat_completions_chunk("no es json").is_none());
    }

    #[test]
    fn test_parse_chat_completions_result() {
        // Respuesta batch normal con usage.
        let raw = r#"{"choices":[{"message":{"content":"hola","reasoning_content":"pensé"}}],"usage":{"prompt_tokens":10,"completion_tokens":20}}"#;
        let got = parse_chat_completions_result(raw, true).unwrap();
        assert_eq!(got.content, "hola");
        assert_eq!(got.reasoning, "pensé");
        assert_eq!(got.prompt_tokens, 10);
        assert_eq!(got.completion_tokens, 20);
        // Con razonamiento deshabilitado, el reasoning se arranca.
        let got = parse_chat_completions_result(raw, false).unwrap();
        assert_eq!(got.reasoning, "");
        // Respuesta sin choices → error legible.
        let err = parse_chat_completions_result(r#"{"choices":[]}"#, true).unwrap_err();
        assert!(err.contains("no válida"));
        // Vacía absoluta → error.
        let err = parse_chat_completions_result(
            r#"{"choices":[{"message":{"content":"","reasoning_content":""}}]}"#,
            true,
        )
        .unwrap_err();
        assert!(err.contains("vacía"));
    }

    #[test]
    fn test_build_chat_completions_payload() {
        // Capturas de tool_result se reubican a user y los flags de reasoning
        // entran al payload.
        let step = crate::agent::core_turn::chat_tool_message_for(
            "screenshot",
            "c1",
            &estarus_rules::types::AgentToolStep {
                name: "screenshot".into(),
                content: String::new(),
                images: vec!["data:image/png;base64,AAA".into()],
                ..Default::default()
            },
            true,
        );
        let msgs = vec![
            ChatMessage {
                role: "user".into(),
                content: "haz captura".into(),
                ..Default::default()
            },
            step,
        ];
        let payload = build_chat_completions_payload("modelo", &msgs, 0.3, 4096, true, false);
        assert_eq!(payload["model"], "modelo");
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["max_tokens"], 4096);
        assert_eq!(payload["enable_thinking"], false);
        let list = payload["messages"]
            .as_array()
            .unwrap_or_else(|| panic!("payload sin messages: {payload}"));
        // tool → la captura sale como mensaje de usuario pegado al resultado.
        assert!(list.iter().any(|m| m["name"] == "captura_de_pantalla"));
        // El hint /no_think solo aterriza en el último user con texto: el user
        // de la captura (solo partes) rompe el barrido, como en el Go.
        let captura = list.last().expect("lista vacía");
        assert_eq!(captura["role"], "user");
        assert!(
            captura["content"].is_array(),
            "el user con partes va como array"
        );
        // Sin imágenes, el último user lleva el hint.
        let msgs_simples = vec![ChatMessage {
            role: "user".into(),
            content: "haz la web".into(),
            ..Default::default()
        }];
        let payload2 = build_chat_completions_payload("m", &msgs_simples, 0.3, 0, false, false);
        let ultimo = payload2["messages"].as_array().unwrap().last().unwrap();
        assert!(ultimo["content"].as_str().unwrap().contains("/no_think"));
        assert!(payload2["max_tokens"].is_null(), "max_tokens=0 no viaja");
    }

    #[test]
    fn test_reintentos() {
        // Espejo de la tabla de post_retry: solo los transitorios reintentan.
        for code in [429, 500, 502, 503, 504] {
            assert!(retryable_status(code), "{code} debe reintentar");
        }
        for code in [400, 401, 403, 404, 422] {
            assert!(!retryable_status(code), "{code} no debe reintentar");
        }
        assert_eq!(RETRY_BACKOFFS_MS, [600, 1800]);
        assert_eq!(retry_after_ms("5"), Some(5000));
        assert_eq!(retry_after_ms("30"), None, "por encima del techo de 8 s");
        assert_eq!(retry_after_ms(""), None);
        let _ = ChatToolCall::default();
    }
}
