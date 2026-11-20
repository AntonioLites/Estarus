//! El proveedor del wire chat-completions, port de
//! `Estarus/internal/estarus/ai_chat_stream.go` + `ai_chat_tools_stream.go`
//! (la variante LocalStudio/LM Studio/Centralita). Implementa el trait
//! `ProviderAdapter` del lazo: `complete` (chat simple, SSE con recaída batch)
//! y `complete_tools` (el stream de la ronda con herramientas, con los
//! deltas de tool_calls acumulados por index como el roundLiveEngine).
//!
//! El transporte HTTP va inyectado (`HttpTransport`): el cliente real
//! (`UreqTransport`) vive aquí mismo y los tests meten un `MockTransport` con
//! respuestas canned — el `httptest` del Go sin las dependencias.

use std::io::{BufRead, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use estarus_rules::chat_result::ChatResult;
use estarus_rules::types_chat::{ChatMessage, ChatToolsResult};

use super::provider_adapter::ProviderAdapter;
use super::turn_context::TurnContext;
use super::wires;

/// La respuesta HTTP pelada que consume el proveedor.
pub struct HttpResponse {
    pub status: u16,
    pub retry_after: String,
    pub body: Box<dyn Read + Send>,
}

/// El fallo del transporte (los tres casos del `chatHTTPError` de Go).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// la generación quedó cancelada (ctx.Err() == Canceled)
    Cancelled,
    /// timeout del cliente (ctx.Err() == DeadlineExceeded)
    Timeout,
    /// fallo de red/dial con su mensaje
    Dial(String),
}

/// El transporte HTTP del proveedor (el `http.Client` de Go). Una petición por
/// llamada, con el body re-enviable: los reintentos los decide el proveedor.
pub trait HttpTransport: Send {
    fn post(
        &self,
        url: &str,
        auth: &str,
        accept_sse: bool,
        body: &[u8],
        timeout_ms: u64,
        cancelled: &AtomicBool,
    ) -> Result<HttpResponse, HttpError>;
}

/// `UreqTransport`: el cliente real (F8 lo construye con la URL/token activos).
pub struct UreqTransport;

impl HttpTransport for UreqTransport {
    fn post(
        &self,
        url: &str,
        auth: &str,
        accept_sse: bool,
        body: &[u8],
        timeout_ms: u64,
        cancelled: &AtomicBool,
    ) -> Result<HttpResponse, HttpError> {
        let _ = cancelled;
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_millis(timeout_ms.max(1)))
            .build();
        let mut request = agent.post(url).set("Content-Type", "application/json").set(
            "Accept",
            if accept_sse {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
        if !auth.trim().is_empty() {
            request = request.set("Authorization", &format!("Bearer {}", auth.trim()));
        }
        match request.send_bytes(body) {
            Ok(response) => {
                let status = response.status();
                let retry_after = response
                    .header("Retry-After")
                    .unwrap_or_default()
                    .to_string();
                Ok(HttpResponse {
                    status,
                    retry_after,
                    body: Box::new(response.into_reader()),
                })
            }
            // El non-2xx llega como error en ureq: respuesta tal cual (el
            // caller formatea el error final).
            Err(ureq::Error::Status(code, response)) => {
                let status = code;
                let retry_after = response
                    .header("Retry-After")
                    .unwrap_or_default()
                    .to_string();
                Ok(HttpResponse {
                    status,
                    retry_after,
                    body: Box::new(response.into_reader()),
                })
            }
            Err(ureq::Error::Transport(t)) => Err(map_transport_error(&t.to_string())),
        }
    }
}

/// El mapeo del fallo de transporte a los tres casos del Go.
fn map_transport_error(msg: &str) -> HttpError {
    let lower = msg.to_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") || lower.contains("deadline") {
        return HttpError::Timeout;
    }
    HttpError::Dial(msg.to_string())
}

/// El proveedor chat-completions (el `activeAgentProvider` de la vía
/// OpenAI-compatible de Go). El modelo que viaja al wire lo pasa el caller en
/// cada llamada (`sendModel` resuelto por el orquestador).
pub struct CompletionsProvider {
    pub transport: Box<dyn HttpTransport + Send>,
    /// La URL del motor (sin `/chat/completions`).
    pub server_url: String,
    /// El token Bearer (Centralita).
    pub auth: String,
    /// La clave del proveedor (`local` | `centralita` | `lmstudio`).
    pub provider: String,
    pub reasoning_enabled: bool,
    /// El timeout por ronda (`chatCompletionRoundTimeout` = 10 min en Go).
    pub round_timeout_ms: u64,
}

impl CompletionsProvider {
    fn post_with_retry(
        &self,
        body: &[u8],
        accept_sse: bool,
        cancelled: &AtomicBool,
    ) -> Result<HttpResponse, String> {
        let url = format!("{}/chat/completions", self.server_url.trim_end_matches('/'));
        for attempt in 0..=wires::RETRY_BACKOFFS_MS.len() {
            let result = self.transport.post(
                &url,
                &self.auth,
                accept_sse,
                body,
                self.round_timeout_ms,
                cancelled,
            );
            match result {
                Ok(response) => {
                    if (200..300).contains(&response.status) {
                        return Ok(response);
                    }
                    if !wires::retryable_status(response.status as i32)
                        || attempt >= wires::RETRY_BACKOFFS_MS.len()
                    {
                        return Ok(response);
                    }
                    let wait = wires::retry_after_ms(&response.retry_after)
                        .unwrap_or(wires::RETRY_BACKOFFS_MS[attempt]);
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                }
                Err(err) => {
                    if cancelled.load(Ordering::SeqCst) || attempt >= wires::RETRY_BACKOFFS_MS.len()
                    {
                        return Err(match err {
                            HttpError::Cancelled => "generación detenida".to_string(),
                            HttpError::Timeout => {
                                wires::chat_http_error(&self.provider, false, true, "")
                            }
                            HttpError::Dial(msg) => {
                                wires::chat_http_error(&self.provider, false, false, &msg)
                            }
                        });
                    }
                    std::thread::sleep(std::time::Duration::from_millis(
                        wires::RETRY_BACKOFFS_MS[attempt],
                    ));
                }
            }
        }
        unreachable!("el bucle retorna en cada rama")
    }

    fn error_from_response(mut response: HttpResponse) -> String {
        let mut raw = Vec::new();
        let _ = response.body.read_to_end(&mut raw);
        wires::format_quota_error(response.status as i32, &String::from_utf8_lossy(&raw))
    }

    /// `chatCompletionStream` + la recaída batch de Centralita
    /// (`chatCompletionAtResult` + `emitSyntheticStreamReplay`).
    pub fn chat_complete(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        temperature: f64,
        max_tokens: i64,
    ) -> Result<ChatResult, String> {
        let cancelled_flag = ctx
            .cancelled
            .clone()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let payload = wires::build_chat_completions_payload(
            model,
            messages,
            temperature,
            max_tokens,
            true,
            self.reasoning_enabled,
        );
        let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
        let response = self.post_with_retry(&body, true, &cancelled_flag)?;
        if !(200..300).contains(&response.status) {
            return Err(Self::error_from_response(response));
        }
        let mut engine = super::round_engine::RoundLiveEngine::new(ctx, false);
        engine.begin();
        let mut usage_prompt = 0;
        let mut usage_completion = 0;
        let read = self.read_sse(response, &cancelled_flag, |chunk| {
            if chunk.has_usage {
                if chunk.usage_completion_tokens > 0 {
                    usage_completion = chunk.usage_completion_tokens;
                }
                if chunk.usage_prompt_tokens > 0 {
                    usage_prompt = chunk.usage_prompt_tokens;
                }
            }
            engine.note_activity();
            // El fusible anti-repetición corta la lectura (paridad del Go).
            engine.feed_reasoning(&chunk.reasoning_delta)
                || engine.feed_content(&chunk.content_delta)
        });
        if read.is_ok() {
            engine.finish_stream();
        }
        engine.stop();
        read?;
        if cancelled_flag.load(Ordering::SeqCst) {
            return Err("generación detenida".to_string());
        }
        let mut result = estarus_rules::chat_result::finalize_assistant_text(
            engine.raw_content(),
            engine.raw_reasoning(),
        );
        result = wires::strip_reasoning_if_disabled(result, self.reasoning_enabled);
        if engine.safety_tripped() && result.content.is_empty() && result.reasoning.is_empty() {
            result.reasoning = "Generación repetitiva detenida por seguridad.".to_string();
        }
        if result.content.is_empty() && result.reasoning.is_empty() {
            // Recaída al batch (Centralita): `emitSyntheticStreamReplay` del Go.
            let payload_batch = wires::build_chat_completions_payload(
                model,
                messages,
                temperature,
                max_tokens,
                false,
                self.reasoning_enabled,
            );
            let body = serde_json::to_vec(&payload_batch).map_err(|e| e.to_string())?;
            let response = self.post_with_retry(&body, false, &cancelled_flag)?;
            if !(200..300).contains(&response.status) {
                return Err(Self::error_from_response(response));
            }
            let mut raw = Vec::new();
            let mut response = response;
            response
                .body
                .read_to_end(&mut raw)
                .map_err(|e| e.to_string())?;
            let batch = wires::parse_chat_completions_result(
                &String::from_utf8_lossy(&raw),
                self.reasoning_enabled,
            )?;
            emit_synthetic_stream_replay(ctx, &batch.content, &batch.reasoning);
            return Ok(batch);
        }
        if result.content.is_empty() && !result.reasoning.is_empty() {
            let split = estarus_rules::chat_result::split_thinking_from_answer(&result.reasoning);
            if !split.content.is_empty() || !split.reasoning.is_empty() {
                result = split;
            }
        }
        result.prompt_tokens = usage_prompt;
        result.completion_tokens = usage_completion;
        super::turn_context::emit_turn_event(
            ctx,
            "ai:chat-done",
            serde_json::json!({"content": result.content, "reasoning": ""}),
        );
        Ok(result)
    }

    fn read_sse(
        &self,
        response: HttpResponse,
        cancelled: &Arc<AtomicBool>,
        mut on_chunk: impl FnMut(wires::CompletionsChunk) -> bool,
    ) -> Result<(), String> {
        let reader = std::io::BufReader::new(response.body);
        for line in reader.lines() {
            if cancelled.load(Ordering::SeqCst) {
                return Err("generación detenida".to_string());
            }
            let Ok(line) = line else {
                break;
            };
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                break;
            }
            if data.is_empty() {
                continue;
            }
            if let Some(chunk) = wires::parse_chat_completions_chunk(data) {
                if on_chunk(chunk) {
                    break;
                }
            }
        }
        Ok(())
    }

    /// `chatCompletionToolsStream`: el stream de la ronda con herramientas.
    #[allow(clippy::too_many_arguments)]
    fn tools_stream(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        tools: &[serde_json::Value],
        temperature: f64,
        max_tokens: i64,
        tool_choice: &str,
    ) -> Result<ChatToolsResult, String> {
        let cancelled_flag = ctx
            .cancelled
            .clone()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let mut payload = wires::build_chat_completions_payload(
            model,
            messages,
            temperature,
            max_tokens,
            true,
            self.reasoning_enabled,
        );
        if !tools.is_empty() {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("tools".into(), serde_json::Value::Array(tools.to_vec()));
                if !tool_choice.trim().is_empty() && tool_choice != "auto" {
                    obj.insert("tool_choice".into(), serde_json::json!(tool_choice));
                }
            }
        }
        let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
        let response = self.post_with_retry(&body, true, &cancelled_flag)?;
        if !(200..300).contains(&response.status) {
            return Err(Self::error_from_response(response));
        }
        // El motor de ronda en vivo: acumula la ronda Y pinta (deltas razonados,
        // heartbeat, tok/s, preview de escritura, fusibles). Paridad de
        // chatCompletionToolsStream del Go.
        let mut engine = super::round_engine::RoundLiveEngine::new(ctx, !tools.is_empty());
        engine.begin();
        let mut usage_prompt = 0;
        let mut usage_completion = 0;
        let mut wire_finish = String::new();
        let read = self.read_sse(response, &cancelled_flag, |chunk| {
            if chunk.has_usage {
                if chunk.usage_completion_tokens > 0 {
                    usage_completion = chunk.usage_completion_tokens;
                }
                if chunk.usage_prompt_tokens > 0 {
                    usage_prompt = chunk.usage_prompt_tokens;
                }
            }
            if !chunk.finish_reason.is_empty() {
                engine.note_wire_finish(&chunk.finish_reason);
                wire_finish = chunk.finish_reason.clone();
            }
            engine.note_activity();
            if engine.feed_reasoning(&chunk.reasoning_delta) {
                return true;
            }
            if engine.feed_content(&chunk.content_delta) {
                return true;
            }
            for tc in &chunk.tool_calls {
                engine.feed_tool_call(tc.index, &tc.id, &tc.name, &tc.arguments_delta);
            }
            if engine.cut_cot_if_due() {
                return true;
            }
            false
        });
        if read.is_ok() {
            engine.finish_stream();
        }
        engine.stop();
        read?;
        if cancelled_flag.load(Ordering::SeqCst) {
            return Err("generación detenida".to_string());
        }
        let (safe_content, _) =
            estarus_rules::chat_result::strip_repetition_tail(engine.raw_content());
        let (safe_reasoning, _) =
            estarus_rules::chat_result::strip_repetition_tail(engine.raw_reasoning());
        let final_res =
            estarus_rules::chat_result::finalize_assistant_text(&safe_content, &safe_reasoning);
        let mut final_res = wires::strip_reasoning_if_disabled(final_res, self.reasoning_enabled);
        let raw_reasoning = safe_reasoning.trim().to_string();
        if !raw_reasoning.is_empty() {
            final_res.reasoning = estarus_rules::chat_result::strip_think_tags(&raw_reasoning);
        }
        final_res.content =
            estarus_rules::chat_result::sanitize_user_facing_assistant_text(&final_res.content);
        if engine.safety_tripped() && final_res.content.is_empty() && final_res.reasoning.is_empty()
        {
            final_res.reasoning = "Generación repetitiva detenida por seguridad.".to_string();
        }
        let mut calls = super::harness::normalize_incoming_tool_calls(engine.tool_calls());
        if calls.is_empty() {
            calls = estarus_rules::tool_parse::parse_tool_calls_from_content(&final_res.content);
            if calls.is_empty() && !final_res.reasoning.is_empty() {
                calls =
                    estarus_rules::tool_parse::parse_tool_calls_from_content(&final_res.reasoning);
            }
        }
        if final_res.content.is_empty() && final_res.reasoning.is_empty() && calls.is_empty() {
            return Err("El motor devolvió una respuesta vacía.".to_string());
        }
        // La prosa visible se resincroniza a la UI aunque vengan llamadas.
        let visible = estarus_rules::chat_spacing::repair_assistant_spacing(
            estarus_rules::tool_parse::strip_tool_calls_from_content(&final_res.content).trim(),
        );
        if calls.is_empty() && !visible.is_empty() {
            super::turn_context::emit_turn_event(
                ctx,
                "ai:chat-done",
                serde_json::json!({"content": visible, "reasoning": ""}),
            );
        }
        let finish_reason = if engine.finish_reason().is_empty() {
            wire_finish
        } else {
            engine.finish_reason().to_string()
        };
        let mut out = ChatToolsResult {
            content: final_res.content,
            reasoning: final_res.reasoning,
            tool_calls: calls,
            finish_reason,
            streamed_write_preview: engine.preview_started(),
            generated_runes: engine.generated_runes() as i32,
            prompt_tokens: usage_prompt,
            completion_tokens: usage_completion,
            ..Default::default()
        };
        if out.content.is_empty() && !out.reasoning.is_empty() {
            let split = estarus_rules::chat_result::split_thinking_from_answer(&out.reasoning);
            if !split.content.is_empty() || !split.reasoning.is_empty() {
                out.content = split.content;
                out.reasoning = split.reasoning;
            }
        }
        Ok(out)
    }
}

/// `emitSyntheticStreamReplay`: la recaída batch se repinta al chat en vivo.
fn emit_synthetic_stream_replay(ctx: &TurnContext, content: &str, reasoning: &str) {
    if !super::turn_context::can_emit_events() {
        return;
    }
    super::turn_context::emit_turn_event(
        ctx,
        "ai:chat-reasoning-delta",
        serde_json::json!({"delta": reasoning}),
    );
    super::turn_context::emit_turn_event(
        ctx,
        "ai:chat-delta",
        serde_json::json!({"delta": content}),
    );
}

impl ProviderAdapter for CompletionsProvider {
    fn complete(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        temperature: f64,
        max_tokens: i32,
    ) -> Result<ChatResult, String> {
        self.chat_complete(ctx, model, messages, temperature, max_tokens as i64)
    }

    fn complete_tools(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        tools: &[serde_json::Value],
        temperature: f64,
        max_tokens: i32,
        tool_choice: &str,
    ) -> Result<ChatToolsResult, String> {
        self.tools_stream(
            ctx,
            model,
            messages,
            tools,
            temperature,
            max_tokens as i64,
            tool_choice,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una respuesta canned del mock: (status, Retry-After, body) o el error.
    type CannedResponse = Result<(u16, String, String), HttpError>;

    /// Transporte canned (el `httptest` del Go).
    struct MockTransport {
        responses: std::sync::Mutex<Vec<CannedResponse>>,
        peticiones: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl MockTransport {
        fn sse(
            status: u16,
            retry_after: &str,
            body: &str,
        ) -> Result<(u16, String, String), HttpError> {
            Ok((status, retry_after.to_string(), body.to_string()))
        }
    }

    impl HttpTransport for MockTransport {
        fn post(
            &self,
            url: &str,
            _auth: &str,
            _accept_sse: bool,
            body: &[u8],
            _timeout_ms: u64,
            _cancelled: &AtomicBool,
        ) -> Result<HttpResponse, HttpError> {
            self.peticiones
                .lock()
                .unwrap()
                .push((url.to_string(), String::from_utf8_lossy(body).to_string()));
            let mut q = self.responses.lock().unwrap();
            if q.is_empty() {
                return Err(HttpError::Dial("sin respuesta scripted".into()));
            }
            let item = q.remove(0);
            match item {
                Ok((status, retry_after, body)) => Ok(HttpResponse {
                    status,
                    retry_after,
                    body: Box::new(std::io::Cursor::new(body.into_bytes())),
                }),
                Err(e) => Err(e),
            }
        }
    }

    fn sse_body(events: &[&str]) -> String {
        let mut b = String::new();
        for e in events {
            b.push_str(&format!("data: {e}\n\n"));
        }
        b.push_str("data: [DONE]\n\n");
        b
    }

    fn provider(transport: MockTransport, reasoning: bool) -> CompletionsProvider {
        CompletionsProvider {
            transport: Box::new(transport),
            server_url: "http://motor.test".into(),
            auth: String::new(),
            provider: "local".into(),
            reasoning_enabled: reasoning,
            round_timeout_ms: 600_000,
        }
    }

    fn ctx() -> TurnContext {
        TurnContext::with_identity("s", "t")
    }

    #[test]
    fn test_chat_complete_stream() {
        // Espejo de la vía SSE de chatCompletionStream: deltas content +
        // reasoning y usage del chunk final.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![MockTransport::sse(
                200,
                "",
                &sse_body(&[
                    r#"{"choices":[{"delta":{"reasoning_content":"pensando "}}]}"#,
                    r#"{"choices":[{"delta":{"content":"hola "}}]}"#,
                    r#"{"choices":[{"delta":{"content":"mundo"}}]}"#,
                    r#"{"usage":{"prompt_tokens":12,"completion_tokens":34}}"#,
                ]),
            )]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "saluda".into(),
            ..Default::default()
        }];
        let got = prov
            .chat_complete(&ctx(), "m1", &msgs, 0.3, 0)
            .expect("el chat debía salir");
        assert_eq!(got.content, "hola mundo");
        assert_eq!(got.reasoning, "pensando"); // finalize recorta
        assert_eq!(got.prompt_tokens, 12);
        assert_eq!(got.completion_tokens, 34);
        let peticiones = peticiones.lock().unwrap();
        assert_eq!(peticiones.len(), 1, "una sola petición");
        assert!(peticiones[0].0.ends_with("/chat/completions"));
        assert!(peticiones[0].1.contains(r#""stream":true"#));
    }

    #[test]
    fn test_chat_complete_cancelled() {
        // El turno cancelado corta el stream con «generación detenida».
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![MockTransport::sse(
                200,
                "",
                &sse_body(&[r#"{"choices":[{"delta":{"content":"a"}}]}"#]),
            )]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let mut turn = TurnContext::with_identity("s", "t");
        turn.cancelled = Some(Arc::new(AtomicBool::new(true)));
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "saluda".into(),
            ..Default::default()
        }];
        let got = prov.chat_complete(&turn, "m1", &msgs, 0.3, 0);
        assert_eq!(got.unwrap_err(), "generación detenida");
    }

    #[test]
    fn test_chat_complete_fallback_batch() {
        // Espejo de la recaída de Centralita: stream vacío → batch → replay.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![
                MockTransport::sse(200, "", &sse_body(&[])),
                Ok((
                    200,
                    String::new(),
                    r#"{"choices":[{"message":{"content":"del batch","reasoning_content":""}}],"usage":{"prompt_tokens":3,"completion_tokens":4}}"#.to_string(),
                )),
            ]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let got = prov.chat_complete(&ctx(), "m1", &msgs, 0.3, 0).unwrap();
        assert_eq!(got.content, "del batch");
        assert_eq!(got.completion_tokens, 4);
        let peticiones = peticiones.lock().unwrap();
        assert_eq!(peticiones.len(), 2);
        assert!(
            peticiones[1].1.contains(r#""stream":false"#),
            "la recaída es batch"
        );
    }

    #[test]
    fn test_error_de_cuota_no_reintenta() {
        // El 400 sale tal cual formateado y SIN reintentos.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![MockTransport::sse(
                400,
                "",
                r#"{"error":{"message":"quota_exceeded"}}"#,
            )]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let err = prov.chat_complete(&ctx(), "m1", &msgs, 0.3, 0).unwrap_err();
        assert!(err.contains("Cuota de tokens agotada"), "{err}");
        assert_eq!(peticiones.lock().unwrap().len(), 1);
    }

    #[test]
    fn test_tools_stream() {
        // Espejo de chatCompletionToolsStream: los deltas de tool_calls se
        // acumulan por index y el finish_reason llega al resultado.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![MockTransport::sse(
                200,
                "",
                &sse_body(&[
                    r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"write_file","arguments":"{\"path\":"}}]}}]}"#,
                    r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.md\"}"}}]}}]}"#,
                    r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                    r#"{"usage":{"prompt_tokens":7,"completion_tokens":9}}"#,
                ]),
            )]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "escribe".into(),
            ..Default::default()
        }];
        let tools = vec![serde_json::json!({"type":"function","function":{"name":"write_file"}})];
        let got = prov
            .complete_tools(&ctx(), "m1", &msgs, &tools, 0.3, 0, "")
            .unwrap();
        assert_eq!(got.tool_calls.len(), 1);
        assert_eq!(got.tool_calls[0].id, "c1");
        assert_eq!(got.tool_calls[0].function.name, "write_file");
        assert_eq!(got.tool_calls[0].function.arguments, "{\"path\":\"a.md\"}");
        assert_eq!(got.finish_reason, "tool_calls");
        assert_eq!(got.prompt_tokens, 7);
        assert_eq!(got.completion_tokens, 9);
        // tool_choice no-auto viaja en el payload.
        let peticiones = peticiones.lock().unwrap();
        assert!(peticiones[0].1.contains(r#""tools""#));
    }

    #[test]
    fn test_dial_error_mensaje_por_proveedor() {
        // Los textos de chatHTTPError salen del proveedor tras los reintentos.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![
                Err(HttpError::Timeout),
                Err(HttpError::Timeout),
                Err(HttpError::Timeout),
            ]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let err = prov.chat_complete(&ctx(), "m1", &msgs, 0.3, 0).unwrap_err();
        assert!(err.contains("motor local tardó"), "{err}");
        // Dial + 2 reintentos = 3 intentos antes de rendirse.
        assert_eq!(peticiones.lock().unwrap().len(), 3);
    }

    #[test]
    fn test_reintento_429_con_retry_after() {
        // El 429 con Retry-After corto reintenta y sale por la 2ª respuesta.
        let transport = MockTransport {
            responses: std::sync::Mutex::new(vec![
                MockTransport::sse(429, "1", r#"{}"#),
                MockTransport::sse(
                    200,
                    "",
                    &sse_body(&[r#"{"choices":[{"delta":{"content":"ok"}}]}"#]),
                ),
            ]),
            peticiones: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let peticiones = transport.peticiones.clone();
        let mut prov = provider(transport, true);
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let got = prov.chat_complete(&ctx(), "m1", &msgs, 0.3, 0).unwrap();
        assert_eq!(got.content, "ok");
        assert_eq!(peticiones.lock().unwrap().len(), 2);
    }
}
