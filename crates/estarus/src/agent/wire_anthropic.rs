//! El wire anthropic, port de
//! `Estarus/internal/estarus/wires/wire_anthropic.go`: body de `/v1/messages`
//! (system con cache ephemeral, tool_result dentro de user, fusión de users
//! consecutivos), `SerializeTools` con `input_schema`, `SplitDataURL` y el
//! estado SSE de los eventos `content_block_*`/`message_*`. El POST y la
//! resolución de URL van con el transporte del proveedor (F6b/F8).

use estarus_rules::types_chat::ChatMessage;

use serde::Serialize;

use crate::agent::wire_openai::AccumToolCall;

/// `CacheControl`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CacheControl {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ttl: String,
}

/// `ContentBlock`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ContentBlock {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub signature: String,
    /// redacted_thinking
    #[serde(skip_serializing_if = "String::is_empty")]
    pub data: String,
    /// tool_use
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty", rename = "tool_use_id")]
    pub tool_use_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
    /// tool_result
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ImageSource>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "cache_control")]
    pub cache_control: Option<CacheControl>,
}

/// `ImageSource`.
#[derive(Debug, Clone, Serialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "media_type")]
    pub media_type: String,
    pub data: String,
}

/// `Message` del wire anthropic.
#[derive(Debug, Clone, Serialize)]
pub struct AnthropicMessage {
    pub role: String,
    pub content: Vec<ContentBlock>,
}

/// `Usage`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
pub struct AnthropicUsage {
    #[serde(default, rename = "input_tokens")]
    pub input_tokens: i64,
    #[serde(default, rename = "output_tokens")]
    pub output_tokens: i64,
    #[serde(default, rename = "cache_read_input_tokens")]
    pub cache_read_tokens: i64,
    #[serde(default, rename = "cache_creation_input_tokens")]
    pub cache_write_tokens: i64,
}

/// `WireOpts` (nota 14 §4): extensiones del body.
#[derive(Debug, Clone, Default)]
pub struct WireOpts {
    pub thinking_budget: i64,
    pub user_id: String,
    pub mcp_servers: Vec<String>,
}

/// `MessagesBody`: el body de `/v1/messages`.
#[allow(clippy::too_many_arguments)]
pub fn messages_body(
    model: &str,
    system: &str,
    messages: &[ChatMessage],
    tools: &[serde_json::Value],
    tool_choice: &str,
    max_tokens: i64,
    stream: bool,
    reasoning_on: bool,
    opts: &WireOpts,
) -> Result<Vec<u8>, String> {
    let _ = reasoning_on;
    let mut body = serde_json::json!({
        "model": model,
        "messages": serialize_messages(messages),
        "stream": stream,
    });
    if !system.trim().is_empty() {
        body["system"] = serde_json::json!([{
            "type": "text",
            "text": system,
            // Sección estable → cache TTL largo (ephemeral 1h, nota 14).
            "cache_control": CacheControl { kind: "ephemeral".into(), ttl: "1h".into() },
        }]);
    }
    // max_tokens es OBLIGATORIO en /v1/messages (sin él, 400).
    body["max_tokens"] = serde_json::json!(if max_tokens > 0 { max_tokens } else { 8192 });
    if opts.thinking_budget > 0 {
        body["thinking"] = serde_json::json!({
            "type": "enabled",
            "budget_tokens": opts.thinking_budget,
        });
    }
    if !opts.user_id.trim().is_empty() {
        body["metadata"] = serde_json::json!({"user_id": opts.user_id});
    }
    if !opts.mcp_servers.is_empty() {
        body["mcp_servers"] = serde_json::json!(opts.mcp_servers);
    }
    if !tools.is_empty() {
        body["tools"] = serde_json::json!(serialize_tools(tools));
        let mut choice = tool_choice.trim().to_string();
        if choice.is_empty() {
            choice = "auto".to_string();
        }
        match choice.as_str() {
            "none" => {
                if let Some(obj) = body.as_object_mut() {
                    obj.remove("tools");
                }
            }
            "required" => body["tool_choice"] = serde_json::json!({"type": "any"}),
            _ => body["tool_choice"] = serde_json::json!({"type": "auto"}),
        }
    }
    serde_json::to_vec(&body).map_err(|e| e.to_string())
}

/// `SerializeMessages`: los mensajes al formato nativo anthropic.
pub fn serialize_messages(messages: &[ChatMessage]) -> Vec<AnthropicMessage> {
    let mut raw: Vec<AnthropicMessage> = Vec::with_capacity(messages.len());
    for m in messages {
        let role = m.role.trim().to_lowercase();
        if role == "tool" {
            // La API no conoce «tool»: el tool_result viaja en un USER que
            // responde al tool_use del asistente.
            let mut tool_content: serde_json::Value = serde_json::Value::String(m.text_content());
            if has_image_parts(m) {
                let mut blocks: Vec<ContentBlock> = Vec::new();
                let txt = m.text_content();
                if !txt.is_empty() {
                    blocks.push(ContentBlock {
                        kind: "text".into(),
                        text: txt,
                        ..Default::default()
                    });
                }
                for part in &m.parts {
                    if part.part_type == "image_url"
                        && part
                            .image_url
                            .as_ref()
                            .is_some_and(|u| u.url.starts_with("data:"))
                    {
                        let (media, data) = split_data_url(&part.image_url.as_ref().unwrap().url);
                        blocks.push(ContentBlock {
                            kind: "image".into(),
                            source: Some(ImageSource {
                                kind: "base64".into(),
                                media_type: media,
                                data,
                            }),
                            ..Default::default()
                        });
                    }
                }
                tool_content = serde_json::to_value(blocks).unwrap_or_default();
            }
            raw.push(AnthropicMessage {
                role: "user".into(),
                content: vec![ContentBlock {
                    kind: "tool_result".into(),
                    tool_use_id: m.tool_call_id.clone(),
                    content: Some(tool_content),
                    cache_control: Some(CacheControl {
                        kind: "ephemeral".into(),
                        ttl: String::new(),
                    }),
                    ..Default::default()
                }],
            });
            continue;
        }
        if role != "user" && role != "assistant" && role != "system" {
            continue;
        }
        if role == "system" {
            // System a mitad de lista → texto de user.
            let txt = m.text_content().trim().to_string();
            if !txt.is_empty() {
                raw.push(AnthropicMessage {
                    role: "user".into(),
                    content: vec![ContentBlock {
                        kind: "text".into(),
                        text: format!("[Instrucción del sistema] {txt}"),
                        ..Default::default()
                    }],
                });
            }
            continue;
        }
        let mut blocks: Vec<ContentBlock> =
            Vec::with_capacity(2 + m.parts.len() + m.tool_calls.len());
        if !m.parts.is_empty() {
            for part in &m.parts {
                if part.part_type == "image_url"
                    && part
                        .image_url
                        .as_ref()
                        .is_some_and(|u| u.url.starts_with("data:"))
                {
                    let (media, data) = split_data_url(&part.image_url.as_ref().unwrap().url);
                    blocks.push(ContentBlock {
                        kind: "image".into(),
                        source: Some(ImageSource {
                            kind: "base64".into(),
                            media_type: media,
                            data,
                        }),
                        ..Default::default()
                    });
                } else if let Some(text) = part.text.as_ref().filter(|t| !t.trim().is_empty()) {
                    blocks.push(ContentBlock {
                        kind: "text".into(),
                        text: text.clone(),
                        ..Default::default()
                    });
                }
            }
        }
        let text = m.content.trim().to_string();
        if !text.is_empty() {
            blocks.push(ContentBlock {
                kind: "text".into(),
                text,
                ..Default::default()
            });
        }
        if role == "assistant" {
            for call in &m.tool_calls {
                let input: serde_json::Value = serde_json::from_str(call.function.arguments.trim())
                    .unwrap_or_else(|_| serde_json::json!({"raw": call.function.arguments}));
                blocks.push(ContentBlock {
                    kind: "tool_use".into(),
                    id: call.id.clone(),
                    name: call.function.name.clone(),
                    input: Some(input),
                    ..Default::default()
                });
            }
        }
        raw.push(AnthropicMessage {
            role,
            content: blocks,
        });
    }
    // Fusión de users consecutivos: los tool_result seguidos viajan en UN
    // mensaje user.
    let mut out: Vec<AnthropicMessage> = Vec::with_capacity(raw.len());
    for m in raw {
        let n = out.len();
        if n > 0 && out[n - 1].role == "user" && m.role == "user" {
            out[n - 1].content.extend(m.content);
            continue;
        }
        out.push(m);
    }
    out
}

/// `SerializeTools`.
pub fn serialize_tools(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut out = Vec::with_capacity(tools.len());
    for tool in tools {
        let Some(fn_obj) = tool.get("function").and_then(|f| f.as_object()) else {
            continue;
        };
        let name = fn_obj.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let desc = fn_obj
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let params = fn_obj
            .get("parameters")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_else(|| {
                serde_json::from_str(r#"{"type":"object","properties":{}}"#).unwrap()
            });
        out.push(serde_json::json!({
            "name": name,
            "description": desc,
            "input_schema": params,
            "cache_control": CacheControl { kind: "ephemeral".into(), ttl: String::new() },
        }));
    }
    out
}

/// `SplitDataURL`: `data:<mediatype>;base64,<payload>` en dos.
pub fn split_data_url(data_url: &str) -> (String, String) {
    let rest = data_url.strip_prefix("data:").unwrap_or(data_url);
    let Some(comma) = rest.find(',') else {
        return (String::new(), rest.to_string());
    };
    let meta = rest[..comma].trim_end_matches(";base64").to_string();
    (meta, rest[comma + 1..].to_string())
}

/// `SSEState` del wire anthropic.
#[derive(Debug, Default)]
pub struct AnthropicSSEState {
    pub id: String,
    pub content: String,
    pub reasoning: String,
    calls: std::collections::HashMap<i32, AccumToolCall>,
    /// index → el tipo de bloque que corre (text/thinking/tool_use).
    cursor: std::collections::HashMap<i32, String>,
    pub stop_reason: String,
    pub usage: AnthropicUsage,
}

impl AnthropicSSEState {
    /// `NewSSEState`.
    pub fn new() -> Self {
        Self {
            calls: std::collections::HashMap::new(),
            cursor: std::collections::HashMap::new(),
            ..Default::default()
        }
    }

    /// `Consume`: los eventos `content_block_*` / `message_*` (nota 07).
    pub fn consume(&mut self, data: &str) {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return;
        }
        #[derive(serde::Deserialize)]
        struct ContentBlockIn {
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default)]
            id: String,
            #[serde(default)]
            name: String,
            #[serde(default)]
            input: Option<serde_json::Value>,
        }
        #[derive(serde::Deserialize, Default)]
        struct Delta {
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default)]
            text: String,
            #[serde(default)]
            thinking: String,
            #[serde(default)]
            #[allow(dead_code)] // firma del replay; no se muestra (como el Go)
            signature: String,
            #[serde(default, rename = "partial_json")]
            partial_json: String,
            #[serde(default, rename = "stop_reason")]
            stop_reason: String,
        }
        #[derive(serde::Deserialize, Default)]
        struct MessageIn {
            #[serde(default)]
            #[allow(dead_code)] // el id del mensaje solo lo usa message_start
            id: String,
            #[serde(default)]
            #[allow(dead_code)] // el usage de message_start lo pisa message_delta
            usage: AnthropicUsage,
        }
        #[derive(serde::Deserialize)]
        struct Event {
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default)]
            index: Option<i32>,
            #[serde(default)]
            content_block: Option<ContentBlockIn>,
            #[serde(default)]
            delta: Delta,
            #[serde(default)]
            message: MessageIn,
            #[serde(default)]
            usage: AnthropicUsage,
        }
        let Ok(evt) = serde_json::from_str::<Event>(trimmed) else {
            return;
        };
        match evt.kind.as_str() {
            "message_start" => self.id = evt.message.id,
            "content_block_start" => {
                let Some(block) = evt.content_block else {
                    return;
                };
                let idx = evt.index.unwrap_or(0);
                match block.kind.as_str() {
                    "text" => {
                        self.cursor.insert(idx, "text".into());
                    }
                    "thinking" | "redacted_thinking" => {
                        self.cursor.insert(idx, "thinking".into());
                    }
                    "tool_use" => {
                        self.cursor.insert(idx, "tool_use".into());
                        if !block.name.is_empty() {
                            self.calls.insert(
                                idx,
                                AccumToolCall {
                                    id: block.id.clone(),
                                    name: block.name.clone(),
                                    ..Default::default()
                                },
                            );
                        }
                        if let Some(input) = block.input {
                            let call = self.calls.entry(idx).or_default();
                            if call.id.is_empty() {
                                call.id = block.id.clone();
                            }
                            if call.name.is_empty() {
                                call.name = block.name.clone();
                            }
                            if let Ok(raw) = serde_json::to_string(&input) {
                                call.args_buf.push_str(&raw);
                                call.saw_args = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                let idx = evt.index.unwrap_or(0);
                match evt.delta.kind.as_str() {
                    "text_delta" => {
                        if !evt.delta.text.is_empty() {
                            self.content.push_str(&evt.delta.text);
                        }
                    }
                    "thinking_delta" => {
                        if !evt.delta.thinking.is_empty() {
                            self.reasoning.push_str(&evt.delta.thinking);
                        }
                    }
                    "signature_delta" => {
                        // Firma para verificar el replay; no se muestra.
                    }
                    "input_json_delta" => {
                        if let Some(call) = self.calls.get_mut(&idx) {
                            call.args_buf.push_str(&evt.delta.partial_json);
                            call.saw_args = true;
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some(idx) = evt.index {
                    self.cursor.remove(&idx);
                }
            }
            "message_delta" => {
                if !evt.delta.stop_reason.is_empty() {
                    self.stop_reason = evt.delta.stop_reason.clone();
                }
                if evt.usage.input_tokens > 0 || evt.usage.output_tokens > 0 {
                    self.usage = evt.usage;
                }
            }
            "message_stop" | "error" => {}
            _ => {}
        }
    }

    /// `ToolCalls`: por índice ordenado, con los defaults del Go.
    pub fn tool_calls(&self) -> Vec<estarus_rules::types_chat::ChatToolCall> {
        let mut keys: Vec<i32> = self.calls.keys().copied().collect();
        keys.sort();
        let mut out = Vec::with_capacity(keys.len());
        for (i, idx) in keys.iter().enumerate() {
            let Some(call) = self.calls.get(idx) else {
                continue;
            };
            let mut args = call.args_buf.clone();
            if args.trim().is_empty() {
                args = "{}".to_string();
            }
            let mut id = call.id.clone();
            if id.is_empty() {
                id = estarus_rules::tool_parse::new_tool_call_id(i as i32);
            }
            out.push(estarus_rules::types_chat::ChatToolCall {
                id,
                call_type: "function".to_string(),
                index: i as i32,
                function: estarus_rules::types_chat::ChatToolCallFunction {
                    name: call.name.clone(),
                    arguments: args,
                },
            });
        }
        out
    }
}

fn has_image_parts(m: &ChatMessage) -> bool {
    m.parts
        .iter()
        .any(|p| p.part_type == "image_url" && p.image_url.is_some())
}

/// `CountTextTokensEstimate`: la estimación char/4 compartida (runes).
pub fn count_text_tokens_estimate(text: &str) -> i64 {
    let n = text.trim().chars().count() as i64;
    if n <= 0 {
        return 0;
    }
    (n + 3) / 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types_chat::{ChatContentPart, ChatImageURL, ChatToolCallFunction};

    #[test]
    fn test_serialize_messages_y_fusion() {
        // tool_result dentro de user + fusión de users consecutivos.
        let msgs = vec![
            ChatMessage {
                role: "system".into(),
                content: "reglas".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "assistant".into(),
                tool_calls: vec![estarus_rules::types_chat::ChatToolCall {
                    id: "c1".into(),
                    call_type: "function".into(),
                    index: 0,
                    function: ChatToolCallFunction {
                        name: "read_file".into(),
                        arguments: r#"{"path":"a.md"}"#.into(),
                    },
                }],
                ..Default::default()
            },
            ChatMessage {
                role: "tool".into(),
                content: "contenido".into(),
                tool_call_id: "c1".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "user".into(),
                content: "sigue".into(),
                ..Default::default()
            },
        ];
        let out = serialize_messages(&msgs);
        // system → user instrucción; assistant; tool(user)+user fusionados.
        assert_eq!(out.len(), 3, "tool_result y user se fusionan");
        assert_eq!(out[0].role, "user");
        assert!(out[0].content[0]
            .text
            .starts_with("[Instrucción del sistema]"));
        assert_eq!(out[1].role, "assistant");
        assert_eq!(out[1].content[0].kind, "tool_use");
        assert_eq!(out[1].content[0].input.as_ref().unwrap()["path"], "a.md");
        assert_eq!(out[2].role, "user");
        assert_eq!(out[2].content.len(), 2, "tool_result + el texto del user");
        assert_eq!(out[2].content[0].kind, "tool_result");
        assert_eq!(out[2].content[0].tool_use_id, "c1");
    }

    #[test]
    fn test_serialize_messages_imagen_en_tool() {
        // La captura de control viaja como bloque image base64 (refino 0.0.81).
        let msgs = vec![ChatMessage {
            role: "tool".into(),
            content: "captura".into(),
            tool_call_id: "c1".into(),
            parts: vec![ChatContentPart {
                part_type: "image_url".into(),
                image_url: Some(ChatImageURL {
                    url: "data:image/png;base64,AAAA".into(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        }];
        let out = serialize_messages(&msgs);
        let tool_result = &out[0].content[0];
        let content = tool_result.content.as_ref().unwrap();
        let blocks = content.as_array().unwrap();
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[1]["type"], "image");
        assert_eq!(blocks[1]["source"]["media_type"], "image/png");
        assert_eq!(blocks[1]["source"]["data"], "AAAA");
    }

    #[test]
    fn test_messages_body() {
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let tools = vec![serde_json::json!({
            "type": "function",
            "function": {"name": "grep", "description": "busca", "parameters": {"type": "object"}}
        })];
        let body = serde_json::from_slice::<serde_json::Value>(
            &messages_body(
                "claude",
                "reglas del taller",
                &msgs,
                &tools,
                "",
                0,
                true,
                false,
                &WireOpts {
                    thinking_budget: 2048,
                    user_id: "usuario-1".into(),
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(body["max_tokens"], 8192, "obligatorio en /v1/messages");
        assert_eq!(body["thinking"]["budget_tokens"], 2048);
        assert_eq!(body["metadata"]["user_id"], "usuario-1");
        let system = body["system"].as_array().unwrap();
        assert_eq!(system[0]["cache_control"]["ttl"], "1h");
        let t = body["tools"].as_array().unwrap();
        assert_eq!(t[0]["name"], "grep");
        assert!(
            t[0].get("function").is_none(),
            "van planas con input_schema"
        );
        assert_eq!(body["tool_choice"]["type"], "auto");
        // tool_choice none quita las tools.
        let body = serde_json::from_slice::<serde_json::Value>(
            &messages_body(
                "claude",
                "",
                &msgs,
                &tools,
                "none",
                4096,
                false,
                false,
                &WireOpts::default(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(body.get("tools").is_none());
        assert_eq!(body["max_tokens"], 4096);
    }

    #[test]
    fn test_sse_state() {
        // Espejo del Consume de /v1/messages: bloques text/thinking/tool_use
        // con sus deltas y el message_delta con usage.
        let mut state = AnthropicSSEState::new();
        state.consume(r#"{"type":"message_start","message":{"id":"m1"}}"#);
        state.consume(
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}"#,
        );
        state.consume(r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"pensando"}}"#);
        state.consume(r#"{"type":"content_block_stop","index":0}"#);
        state.consume(r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"c1","name":"write_file"}}"#);
        let args1 = serde_json::json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pa"}}).to_string();
        let args2 = serde_json::json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"th\":\"a.md\"}"}}).to_string();
        state.consume(&args1);
        state.consume(&args2);
        state.consume(r#"{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"hola"}}"#);
        state.consume(r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"input_tokens":15,"output_tokens":8}}"#);
        assert_eq!(state.id, "m1");
        assert_eq!(state.content, "hola");
        assert_eq!(state.reasoning, "pensando");
        assert_eq!(state.stop_reason, "tool_use");
        assert_eq!(state.usage.input_tokens, 15);
        let calls = state.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "c1");
        assert_eq!(calls[0].function.name, "write_file");
        assert_eq!(calls[0].function.arguments, r#"{"path":"a.md"}"#);
        // Sin args → "{}" y ID sintético.
        let mut state2 = AnthropicSSEState::new();
        state2.consume(r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"grep"}}"#);
        let calls = state2.tool_calls();
        assert_eq!(calls[0].function.arguments, "{}");
        assert!(
            calls[0].id.starts_with("call_"),
            "ID sintético: {}",
            calls[0].id
        );
    }

    #[test]
    fn test_split_data_url() {
        let (media, data) = split_data_url("data:image/jpeg;base64,QUJD");
        assert_eq!(media, "image/jpeg");
        assert_eq!(data, "QUJD");
        // Sin ;base64 explícito.
        let (media, data) = split_data_url("data:image/png,xyz");
        assert_eq!(media, "image/png");
        assert_eq!(data, "xyz");
        // Sin coma.
        let (media, data) = split_data_url("data:solo");
        assert_eq!(media, "");
        assert_eq!(data, "solo");
    }

    #[test]
    fn test_count_text_tokens_estimate() {
        assert_eq!(count_text_tokens_estimate(""), 0);
        assert_eq!(count_text_tokens_estimate("hola mundo"), 3); // 10 runes → (10+3)/4
        assert_eq!(count_text_tokens_estimate("abc"), 1);
    }
}
