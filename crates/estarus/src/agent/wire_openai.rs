//! El wire openai-responses, port de
//! `Estarus/internal/estarus/wires/wire_openai.go`: POST `/v1/responses` con
//! `input` como items (mensajes + function_call/function_call_output),
//! `instructions` = system, tools con `{type:"function"}`, eventos SSE
//! `response.output_*` y usage en `response.completed`. El POST con reintentos
//! lo hace el transporte del proveedor; aquí el body, el estado SSE y los
//! parsers puros.

use estarus_rules::types_chat::ChatMessage;

/// `OpenaiUsage`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
pub struct OpenaiUsage {
    #[serde(default, rename = "input_tokens")]
    pub input_tokens: i64,
    #[serde(default, rename = "output_tokens")]
    pub output_tokens: i64,
    #[serde(default, rename = "total_tokens")]
    pub total_tokens: i64,
}

/// `OpenaiOutputItem`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct OpenaiOutputItem {
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub id: String,
    #[serde(default, rename = "call_id")]
    pub call_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default)]
    pub content: Vec<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    pub status: String,
}

/// `AccumToolCall`.
#[derive(Debug, Clone, Default)]
pub struct AccumToolCall {
    pub id: String,
    pub name: String,
    pub args_buf: String,
    pub saw_args: bool,
}

fn has_image_parts(m: &ChatMessage) -> bool {
    m.parts
        .iter()
        .any(|p| p.part_type == "image_url" && p.image_url.is_some())
}

/// `OpenaiResponsesSerializeInput`: los mensajes a items del Responses API.
/// Los system se pliegan en `instructions` por el caller.
pub fn openai_responses_serialize_input(messages: &[ChatMessage]) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::with_capacity(messages.len());
    for m in messages {
        let role = m.role.trim().to_lowercase();
        match role.as_str() {
            "system" => {
                // Plegado en instructions; se salta aquí.
            }
            "tool" => {
                let mut output: serde_json::Value = serde_json::Value::String(m.text_content());
                // Capturas de control: output como array de partes.
                if has_image_parts(m) {
                    let mut parts: Vec<serde_json::Value> = Vec::new();
                    let txt = m.text_content();
                    if !txt.is_empty() {
                        parts.push(serde_json::json!({"type": "input_text", "text": txt}));
                    }
                    for part in &m.parts {
                        if let Some(url) = part
                            .image_url
                            .as_ref()
                            .filter(|_| part.part_type == "image_url")
                        {
                            parts.push(serde_json::json!({
                                "type": "input_image",
                                "image_url": url.url,
                            }));
                        }
                    }
                    output = serde_json::Value::Array(parts);
                }
                let call_id = if m.tool_call_id.is_empty() {
                    "call_unknown"
                } else {
                    &m.tool_call_id
                };
                out.push(serde_json::json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": output,
                }));
            }
            "assistant" => {
                let mut content: Vec<serde_json::Value> = Vec::with_capacity(1);
                let text = m.content.trim();
                if !text.is_empty() {
                    content.push(serde_json::json!({"type": "output_text", "text": text}));
                }
                if !content.is_empty() {
                    out.push(serde_json::json!({"role": "assistant", "content": content}));
                }
                // Las llamadas van como items function_call justo después del
                // mensaje assistant al que pertenecen.
                for call in &m.tool_calls {
                    let call_id = if call.id.is_empty() {
                        "call_unknown"
                    } else {
                        &call.id
                    };
                    let args = call.function.arguments.trim();
                    let args = if args.is_empty() { "{}" } else { args };
                    out.push(serde_json::json!({
                        "type": "function_call",
                        "call_id": call_id,
                        "name": call.function.name,
                        "arguments": args,
                    }));
                }
            }
            _ => {
                // user
                let mut content: Vec<serde_json::Value> = Vec::new();
                let text = m.content.trim();
                if !text.is_empty() {
                    content.push(serde_json::json!({"type": "input_text", "text": text}));
                }
                for part in &m.parts {
                    if let Some(url) = part
                        .image_url
                        .as_ref()
                        .filter(|_| part.part_type == "image_url")
                    {
                        content.push(serde_json::json!({
                            "type": "input_image",
                            "image_url": url.url,
                        }));
                    } else if !part.text.clone().unwrap_or_default().trim().is_empty() {
                        content.push(serde_json::json!({
                            "type": "input_text",
                            "text": part.text.clone().unwrap_or_default(),
                        }));
                    }
                }
                if content.is_empty() {
                    content.push(serde_json::json!({"type": "input_text", "text": ""}));
                }
                out.push(serde_json::json!({"role": "user", "content": content}));
            }
        }
    }
    out
}

/// `OpenaiResponsesTools`.
pub fn openai_responses_tools(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    if tools.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(tools.len());
    for tool in tools {
        let Some(fn_obj) = tool.get("function").and_then(|f| f.as_object()) else {
            continue;
        };
        let name = fn_obj.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if name.is_empty() {
            continue;
        }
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
            "type": "function",
            "name": name,
            "description": desc,
            "parameters": params,
        }));
    }
    out
}

/// `OpenaiResponsesBody`: el body de la petición.
pub fn openai_responses_body(
    model: &str,
    instructions: &str,
    messages: &[ChatMessage],
    tools: &[serde_json::Value],
    tool_choice: &str,
    max_tokens: i64,
    stream: bool,
    reasoning_on: bool,
) -> Result<Vec<u8>, String> {
    let mut body = serde_json::json!({
        "model": model,
        "input": openai_responses_serialize_input(messages),
        "stream": stream,
    });
    if !instructions.trim().is_empty() {
        body["instructions"] = serde_json::json!(instructions);
    }
    if max_tokens > 0 {
        body["max_output_tokens"] = serde_json::json!(max_tokens);
    }
    body["reasoning"] = serde_json::json!({"effort": if reasoning_on { "high" } else { "low" }});
    let ts = openai_responses_tools(tools);
    if !ts.is_empty() {
        body["tools"] = serde_json::Value::Array(ts);
        match tool_choice.trim() {
            "none" => {
                if let Some(obj) = body.as_object_mut() {
                    obj.remove("tools");
                }
            }
            "required" => body["tool_choice"] = serde_json::json!("required"),
            _ => body["tool_choice"] = serde_json::json!("auto"),
        }
    }
    serde_json::to_vec(&body).map_err(|e| e.to_string())
}

/// `OpenaiSSEState`: acumula un stream `/v1/responses`.
#[derive(Debug)]
pub struct OpenaiSSEState {
    pub id: String,
    pub content: String,
    pub reasoning: String,
    /// Por item_id / call_id.
    calls: std::collections::HashMap<String, AccumToolCall>,
    call_order: Vec<String>,
    pub stop_reason: String,
    pub usage: OpenaiUsage,
}

impl Default for OpenaiSSEState {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenaiSSEState {
    /// `NewOpenaiSSEState`.
    pub fn new() -> Self {
        Self {
            id: String::new(),
            content: String::new(),
            reasoning: String::new(),
            calls: std::collections::HashMap::new(),
            call_order: Vec::new(),
            stop_reason: String::new(),
            usage: OpenaiUsage::default(),
        }
    }

    /// `Consume`: lee un fragmento `data:` del stream SSE.
    pub fn consume(&mut self, data: &str) {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return;
        }
        #[derive(serde::Deserialize, Default)]
        struct Item {
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default)]
            id: String,
            #[serde(default, rename = "call_id")]
            call_id: String,
            #[serde(default)]
            name: String,
            #[serde(default)]
            arguments: String,
        }
        #[derive(serde::Deserialize, Default)]
        struct Response {
            #[serde(default)]
            id: String,
            #[serde(default)]
            status: String,
            #[serde(default)]
            usage: OpenaiUsage,
        }
        #[derive(serde::Deserialize, Default)]
        struct Event {
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default, rename = "item_id")]
            item_id: String,
            #[serde(default)]
            delta: String,
            #[serde(default)]
            item: Item,
            #[serde(default)]
            response: Response,
        }
        let Ok(evt) = serde_json::from_str::<Event>(trimmed) else {
            return;
        };
        match evt.kind.as_str() {
            "response.created" => self.id = evt.response.id,
            "response.output_text.delta" => {
                if !evt.delta.is_empty() {
                    self.content.push_str(&evt.delta);
                }
            }
            "response.reasoning_summary.delta" => {
                if !evt.delta.is_empty() {
                    self.reasoning.push_str(&evt.delta);
                }
            }
            "response.function_call_arguments.delta" => {
                let key = if evt.item_id.is_empty() {
                    "call"
                } else {
                    &evt.item_id
                };
                let call = self
                    .calls
                    .entry(key.to_string())
                    .or_insert_with(|| AccumToolCall {
                        id: key.to_string(),
                        ..Default::default()
                    });
                if !self.call_order.iter().any(|k| k == key) {
                    self.call_order.push(key.to_string());
                }
                call.args_buf.push_str(&evt.delta);
                call.saw_args = true;
            }
            "response.output_item.done" => {
                if evt.item.kind == "function_call" {
                    let key = if evt.item.id.is_empty() {
                        &evt.item.call_id
                    } else {
                        &evt.item.id
                    };
                    let key = if key.is_empty() { "call" } else { key };
                    let call = self
                        .calls
                        .entry(key.to_string())
                        .or_insert_with(|| AccumToolCall {
                            id: key.to_string(),
                            ..Default::default()
                        });
                    if !self.call_order.iter().any(|k| k == key) {
                        self.call_order.push(key.to_string());
                    }
                    if !evt.item.name.is_empty() {
                        call.name = evt.item.name.clone();
                    }
                    if !evt.item.call_id.is_empty() {
                        call.id = evt.item.call_id.clone();
                    }
                    if !evt.item.arguments.is_empty() {
                        call.args_buf = evt.item.arguments.clone();
                        call.saw_args = true;
                    }
                }
            }
            "response.completed" => {
                self.stop_reason = evt.response.status.clone();
                if evt.response.usage.input_tokens > 0 || evt.response.usage.output_tokens > 0 {
                    self.usage = evt.response.usage;
                }
            }
            "error" => {
                // Los eventos de error inline; el HTTP status ya se manejó.
            }
            _ => {}
        }
    }

    /// `ToolCalls`: las llamadas acumuladas, en orden de llegada con el
    /// fallback del Go (keys ordenadas alfabéticamente).
    pub fn tool_calls(&self) -> Vec<estarus_rules::types_chat::ChatToolCall> {
        let mut keys = self.call_order.clone();
        keys.sort();
        let mut out = Vec::with_capacity(keys.len());
        for (i, key) in keys.iter().enumerate() {
            let Some(call) = self.calls.get(key) else {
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

/// `FlattenOpenaiOutput`: el texto y el razonamiento de los items de salida
/// (el camino no-stream del wire).
pub fn flatten_openai_output(items: &[OpenaiOutputItem]) -> (String, String) {
    let mut text = String::new();
    let mut think = String::new();
    for item in items {
        match item.kind.as_str() {
            "message" => {
                for block in &item.content {
                    let kind = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    let value = block.get("text").and_then(|v| v.as_str()).unwrap_or("");
                    match kind {
                        "output_text" => {
                            if !value.is_empty() {
                                text.push_str(value);
                            }
                        }
                        "reasoning" | "summary_text" => {
                            if !value.is_empty() {
                                think.push_str(value);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "reasoning" => {
                for block in &item.content {
                    let value = block.get("text").and_then(|v| v.as_str()).unwrap_or("");
                    if !value.is_empty() {
                        think.push_str(value);
                    }
                }
            }
            _ => {}
        }
    }
    (text, think)
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types_chat::{ChatContentPart, ChatImageURL, ChatToolCallFunction};

    #[test]
    fn test_serialize_input() {
        // Espejo del contrato del Responses API: tool → function_call_output,
        // assistant con tool_calls → function_call items, user con partes.
        let msgs = vec![
            ChatMessage {
                role: "system".into(),
                content: "reglas".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "user".into(),
                content: "haz la web".into(),
                ..Default::default()
            },
            ChatMessage {
                role: "assistant".into(),
                tool_calls: vec![estarus_rules::types_chat::ChatToolCall {
                    id: "c1".into(),
                    call_type: "function".into(),
                    index: 0,
                    function: ChatToolCallFunction {
                        name: "write_file".into(),
                        arguments: r#"{"path":"a.md"}"#.into(),
                    },
                }],
                ..Default::default()
            },
            ChatMessage {
                role: "tool".into(),
                content: "hecho".into(),
                tool_call_id: "c1".into(),
                ..Default::default()
            },
        ];
        let items = openai_responses_serialize_input(&msgs);
        // El assistant sin texto no emite item: solo su function_call.
        assert_eq!(items.len(), 3, "system plegado fuera");
        assert_eq!(items[0]["role"], "user");
        assert_eq!(items[1]["type"], "function_call");
        assert_eq!(items[1]["call_id"], "c1");
        assert_eq!(items[2]["type"], "function_call_output");
        assert_eq!(items[2]["call_id"], "c1");
        assert_eq!(items[2]["output"], "hecho");
        // Sin tool_call_id → call_unknown.
        let sin_id = vec![ChatMessage {
            role: "tool".into(),
            content: "x".into(),
            ..Default::default()
        }];
        let items = openai_responses_serialize_input(&sin_id);
        assert_eq!(items[0]["call_id"], "call_unknown");
    }

    #[test]
    fn test_serialize_input_user_con_imagen_y_assistant_vacio() {
        let user = ChatMessage {
            role: "user".into(),
            content: "mira".into(),
            parts: vec![ChatContentPart {
                part_type: "image_url".into(),
                text: None,
                image_url: Some(ChatImageURL {
                    url: "data:image/png;base64,AAA".into(),
                }),
            }],
            ..Default::default()
        };
        let assistant_vacio = ChatMessage {
            role: "assistant".into(),
            content: "   ".into(),
            ..Default::default()
        };
        let items = openai_responses_serialize_input(&[user, assistant_vacio]);
        assert_eq!(items.len(), 1, "assistant sin texto ni calls no emite item");
        let content = items[0]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "input_text");
        assert_eq!(content[1]["type"], "input_image");
    }

    #[test]
    fn test_tools_y_body() {
        let tools = vec![serde_json::json!({
            "type": "function",
            "function": {"name": "grep", "description": "busca", "parameters": {"type": "object"}}
        })];
        let converted = openai_responses_tools(&tools);
        assert_eq!(converted[0]["type"], "function");
        assert_eq!(converted[0]["name"], "grep");
        assert!(
            converted[0].get("function").is_none(),
            "la herramienta del wire va plana"
        );

        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hola".into(),
            ..Default::default()
        }];
        let body = serde_json::from_slice::<serde_json::Value>(
            &openai_responses_body("m1", "reglas", &msgs, &tools, "", 4096, true, true).unwrap(),
        )
        .unwrap();
        assert_eq!(body["model"], "m1");
        assert_eq!(body["stream"], true);
        assert_eq!(body["max_output_tokens"], 4096);
        assert_eq!(body["instructions"], "reglas");
        assert_eq!(body["reasoning"]["effort"], "high");
        assert_eq!(body["tool_choice"], "auto");
        // tool_choice none quita las herramientas.
        let body = serde_json::from_slice::<serde_json::Value>(
            &openai_responses_body("m1", "", &msgs, &tools, "none", 0, false, false).unwrap(),
        )
        .unwrap();
        assert!(body.get("tools").is_none());
        assert_eq!(body["reasoning"]["effort"], "low");
    }

    #[test]
    fn test_sse_state_consume_y_tool_calls() {
        // Espejo de OpenaiSSEState.Consume: deltas de texto/razonamiento,
        // arguments por item_id, output_item.done que pisa, completed con usage.
        let mut state = OpenaiSSEState::new();
        state.consume(r#"{"type":"response.created","response":{"id":"r1"}}"#);
        state.consume(r#"{"type":"response.output_text.delta","delta":"hola "}"#);
        state.consume(r#"{"type":"response.reasoning_summary.delta","delta":"pensando"}"#);
        state.consume(r##"{"type":"response.function_call_arguments.delta","item_id":"item1","delta":"{\"pa"}"##);
        state.consume(r#"{"type":"response.function_call_arguments.delta","item_id":"item1","delta":"th\":\"a.md\"}"}"#);
        state.consume(r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"item1","call_id":"call1","name":"write_file"}}"#);
        state.consume(r#"{"type":"response.completed","response":{"id":"r1","status":"completed","usage":{"input_tokens":9,"output_tokens":4}}}"#);
        state.consume(r#"{"type":"error","error":{"message":"ignorado"}}"#);
        assert_eq!(state.id, "r1");
        assert_eq!(state.content, "hola ");
        assert_eq!(state.reasoning, "pensando");
        assert_eq!(state.stop_reason, "completed");
        assert_eq!(state.usage.output_tokens, 4);
        let calls = state.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call1", "el done pisa el id");
        assert_eq!(calls[0].function.name, "write_file");
        assert_eq!(calls[0].function.arguments, r#"{"path":"a.md"}"#);
        // Sin args → "{}".
        let mut state2 = OpenaiSSEState::new();
        state2.consume(r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"i2","name":"grep"}}"#);
        let calls = state2.tool_calls();
        assert_eq!(calls[0].function.arguments, "{}");
        assert_eq!(
            calls[0].id, "i2",
            "el done trae el id del item: {}",
            calls[0].id
        );
    }

    #[test]
    fn test_flatten_output() {
        let items = vec![
            OpenaiOutputItem {
                kind: "message".into(),
                content: vec![
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
                        r#"{"type":"output_text","text":"texto"}"#,
                    )
                    .unwrap(),
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
                        r#"{"type":"summary_text","text":"resumen"}"#,
                    )
                    .unwrap(),
                ],
                ..Default::default()
            },
            OpenaiOutputItem {
                kind: "reasoning".into(),
                content: vec![
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
                        r#"{"text":"más pensamiento"}"#,
                    )
                    .unwrap(),
                ],
                ..Default::default()
            },
        ];
        let (text, think) = flatten_openai_output(&items);
        assert_eq!(text, "texto");
        assert_eq!(think, "resumenmás pensamiento");
    }
}
