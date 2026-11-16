//! Espejo 1:1 de `internal/estaruscore/rules/tool_parse.go`.
//!
//! Parseu de llamaes a ferramienta dende'l testu del modelu: bloques
//! `<tool_call>`, variantes `<invoke>`, objetos JSON sueltos, llamaes
//! textales `[(call: …)]` y vallas de consola.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::natives;
use crate::types_chat::{ChatToolCall, ChatToolCallFunction};

fn tool_call_block_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<tool_call>([\s\S]*?)</tool_call>").unwrap())
}

// Go's regexp has no backreferences; accept quoted or bare names separately.
fn invoke_block_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r#"(?is)<invoke\s+name=(?:"([^"]+)"|'([^']+)'|([^\s>]+))[^>]*>([\s\S]*?)</invoke>"#,
        )
        .unwrap()
    })
}

fn function_name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<function(?:=|\s+name=)([^>\s]+)[^>]*>").unwrap())
}

fn arguments_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<arguments>([\s\S]*?)</arguments>").unwrap())
}

fn parameter_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?is)<parameter(?:\s+name=|=)([^>\s]+)>([\s\S]*?)</parameter>").unwrap()
    })
}

fn powershell_fence_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)```(?:powershell|pwsh|ps1)\s*\n([\s\S]*?)```").unwrap())
}

fn cmd_fence_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)```(?:cmd|bat|shell|bash)\s*\n([\s\S]*?)```").unwrap())
}

fn tool_tag_strip_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?is)</?(?:tool_call|arguments|arg_value|arg_key|invoke|function|parameter)(?:[=\s][^>]*)?>",
        )
        .unwrap()
    })
}

fn dangling_tool_call_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<tool_call>[\s\S]*$").unwrap())
}

// textCallRe: llamadas escritas como texto plano («[(call: apply_patch)]»,
// sesión d152d68a 14/10: el turno cerró con la llamada en el mensaje visible
// y cero ejecución porque ningún parser la reconocía). Solo se aceptan
// nombres que NormalizeNativeToolName conoce, para no tragarse texto normal;
// args opcionales tras «;» pueden ser JSON.
fn text_call_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?is)\[\(\s*(?:call|tool_call)\s*[:=]\s*([A-Za-z][A-Za-z0-9_.\-]*)\s*(?:;\s*([\s\S]*?)\s*)?\)\]",
        )
        .unwrap()
    })
}

pub fn new_tool_call_id(index: i32) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let x = nanos.rotate_left(17) ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    // 6 bytes aleatorios en Go → 12 dígitos hex aquí.
    format!("call_{:012x}_{}", x & 0xFFFF_FFFF_FFFF, index)
}

pub fn parse_tool_calls_from_content(content: &str) -> Vec<ChatToolCall> {
    let content = content.trim();
    if content.is_empty() {
        return Vec::new();
    }
    let mut calls: Vec<ChatToolCall> = Vec::new();

    for caps in tool_call_block_re().captures_iter(content) {
        let block = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let mut name = String::new();
        if let Some(fm) = function_name_re().captures(block) {
            if let Some(m) = fm.get(1) {
                name = m
                    .as_str()
                    .trim_matches(|c| c == '"' || c == '\'')
                    .to_string();
            }
        }
        let mut args_raw = String::new();
        if let Some(am) = arguments_re().captures(block) {
            if let Some(m) = am.get(1) {
                args_raw = m.as_str().trim().to_string();
            }
        }
        let args_map = parse_parameter_blocks(block);
        if name.is_empty() {
            if let Some(rec) = tool_call_record_from_json(block) {
                calls.push(build_chat_tool_call(
                    &rec.name,
                    &rec.args,
                    calls.len() as i32,
                ));
            }
            continue;
        }
        if !args_raw.is_empty() {
            let coerced = coerce_args_json(&Value::String(args_raw));
            calls.push(build_chat_tool_call(&name, &coerced, calls.len() as i32));
        } else if let Some(map) = &args_map {
            let raw = serde_json::to_string(map).unwrap_or_else(|_| "{}".to_string());
            calls.push(build_chat_tool_call(&name, &raw, calls.len() as i32));
        } else {
            calls.push(build_chat_tool_call(&name, "{}", calls.len() as i32));
        }
    }

    if calls.is_empty() {
        for caps in invoke_block_re().captures_iter(content) {
            let g1 = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let g2 = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let g3 = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let name = crate::misc::first_non_empty(&[g1, g2, g3])
                .trim()
                .to_string();
            let args_map = parse_parameter_blocks(caps.get(4).map(|m| m.as_str()).unwrap_or(""));
            if name.is_empty() {
                continue;
            }
            let mut raw = match &args_map {
                Some(map) => serde_json::to_string(map).unwrap_or_else(|_| "null".to_string()),
                None => "null".to_string(),
            };
            if raw == "null" {
                raw = "{}".to_string();
            }
            calls.push(build_chat_tool_call(&name, &raw, calls.len() as i32));
        }
    }

    if calls.is_empty() {
        calls.extend(parse_json_object_tool_calls(content));
    }

    if calls.is_empty() {
        // Llamadas textuales «[(call: apply_patch; {"path":"…","hunk":"…"})]» —
        // el formato que en la sesión d152d68a se quedaba como mensaje final.
        for caps in text_call_re().captures_iter(content) {
            let name = caps
                .get(1)
                .map(|m| m.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if !natives::is_known_native_tool_name(&name) {
                continue;
            }
            let args_raw = caps
                .get(2)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_default();
            if args_raw.is_empty() {
                calls.push(build_chat_tool_call(&name, "{}", calls.len() as i32));
                continue;
            }
            // args: JSON válido si no, key=value o ruta suelta.
            if serde_json::from_str::<Value>(&args_raw).is_ok() {
                let coerced = coerce_args_json(&Value::String(args_raw));
                calls.push(build_chat_tool_call(&name, &coerced, calls.len() as i32));
            } else {
                let parsed = parse_text_args(&args_raw);
                calls.push(build_chat_tool_call(&name, &parsed, calls.len() as i32));
            }
        }
    }

    if calls.is_empty() {
        // Models that only invent shell fences — treat as executable tool calls.
        for caps in powershell_fence_re().captures_iter(content) {
            let cmd = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
            if cmd.is_empty() || looks_like_commentary_only(cmd) {
                continue;
            }
            let mut map = serde_json::Map::new();
            map.insert("command".to_string(), Value::String(cmd.to_string()));
            let raw = serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string());
            calls.push(build_chat_tool_call(
                natives::NATIVE_TOOL_RUN_POWERSHELL,
                &raw,
                calls.len() as i32,
            ));
        }
        for caps in cmd_fence_re().captures_iter(content) {
            let cmd = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
            if cmd.is_empty() || looks_like_commentary_only(cmd) {
                continue;
            }
            let mut map = serde_json::Map::new();
            map.insert("command".to_string(), Value::String(cmd.to_string()));
            let raw = serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string());
            calls.push(build_chat_tool_call(
                natives::NATIVE_TOOL_RUN_CMD,
                &raw,
                calls.len() as i32,
            ));
        }
    }

    calls
}

// parseTextArgs convierte el tramo de args de una llamada textual (no-JSON) en
// un objeto JSON: key=value separados por espacios/; si no hay «=», se trata
// como ruta/consulta suelta para esa herramienta.
fn parse_text_args(raw: &str) -> String {
    let fields: Vec<&str> = raw
        .split([';', '\n'])
        .filter(|f| !f.trim().is_empty())
        .collect();
    let mut args = serde_json::Map::new();
    for f in fields {
        let f = f.trim();
        let (k, v) = match f.split_once('=') {
            Some(pair) => pair,
            None => continue,
        };
        let key = k.trim().to_string();
        let val = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        args.insert(key, Value::String(val));
    }
    if args.is_empty() {
        // Sin pares key=value: una ruta o consulta. La reparte la coerción.
        return coerce_args_json(&Value::String(raw.to_string()));
    }
    serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string())
}

pub fn looks_like_raw_tool_payload(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_lowercase();
    if lower.contains("<tool_call") || lower.contains("<invoke") {
        return true;
    }
    if text_call_re().is_match(&lower) {
        return true;
    }
    if t.starts_with('{')
        && (lower.contains("\"arguments\"")
            || lower.contains("\"tool_calls\"")
            || lower.contains("\"function\""))
    {
        return true;
    }
    false
}

pub fn strip_tool_calls_from_content(content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    let cleaned = tool_call_block_re().replace_all(content, "");
    let cleaned = invoke_block_re().replace_all(&cleaned, "");
    let cleaned = powershell_fence_re().replace_all(&cleaned, "");
    let cleaned = cmd_fence_re().replace_all(&cleaned, "");
    let cleaned = dangling_tool_call_re().replace_all(&cleaned, "");
    let cleaned = tool_tag_strip_re().replace_all(&cleaned, "");
    // Las llamadas textales «[(call: …)]» van fuera del mensaje visible: si
    // van acompañadas de ejecución, el texto de la llamada no se muestra
    // nunca (d152d68a: «[(call: apply_patch)]» salió al usuario como final).
    let cleaned = text_call_re().replace_all(&cleaned, "");
    cleaned.trim().to_string()
}

// StripInventedWebScrapeFences removes fake curl/wget search scripts the model
// sometimes pastes instead of using Estarus web_search results.
pub fn strip_invented_web_scrape_fences(content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    static FENCE: OnceLock<Regex> = OnceLock::new();
    let fence_re = FENCE.get_or_init(|| {
        Regex::new(r"(?is)```(?:cmd|bat|shell|bash|sh|zsh)?\s*\n([\s\S]*?)```").unwrap()
    });
    let out = fence_re.replace_all(content, |caps: &regex::Captures| {
        let block = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        let lower = block.to_lowercase();
        let looks_like_scrape = (lower.contains("curl")
            || lower.contains("wget")
            || lower.contains("invoke-webrequest"))
            && (lower.contains("google.")
                || lower.contains("duckduckgo.")
                || lower.contains("bing.")
                || lower.contains("search?q=")
                || lower.contains("grep -op")
                || lower.contains("grep -o"));
        if looks_like_scrape {
            String::new()
        } else {
            block.to_string()
        }
    });
    out.trim().to_string()
}

pub fn build_chat_tool_call(name: &str, args_json: &str, index: i32) -> ChatToolCall {
    let mut call = ChatToolCall {
        id: new_tool_call_id(index),
        call_type: "function".to_string(),
        index,
        function: ChatToolCallFunction::default(),
    };
    call.function.name = natives::normalize_native_tool_name(name);
    call.function.arguments = args_json.trim().to_string();
    if call.function.arguments.is_empty() {
        call.function.arguments = "{}".to_string();
    }
    call
}

pub struct ToolCallRecord {
    pub name: String,
    pub args: String,
}

pub fn tool_call_record_from_json(block: &str) -> Option<ToolCallRecord> {
    let start = block.find('{')?;
    let raw = extract_balanced_json(&block[start..]);
    if raw.is_empty() {
        return None;
    }
    let obj: serde_json::Map<String, Value> = match serde_json::from_str(&raw) {
        Ok(Value::Object(map)) => map,
        _ => return None,
    };
    let name = natives::string_arg(&obj, &["name", "tool", "function"])
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let args = obj
        .get("arguments")
        .or_else(|| obj.get("args"))
        .or_else(|| obj.get("parameters"))
        .cloned()
        .unwrap_or(Value::Null);
    Some(ToolCallRecord {
        name,
        args: coerce_args_json(&args),
    })
}

pub fn parse_json_object_tool_calls(content: &str) -> Vec<ChatToolCall> {
    let mut calls: Vec<ChatToolCall> = Vec::new();
    let mut cursor = 0usize;
    while cursor < content.len() {
        let rel = match content[cursor..].find('{') {
            Some(r) => r,
            None => break,
        };
        let start = cursor + rel;
        let raw = extract_balanced_json(&content[start..]);
        if raw.is_empty() {
            cursor = start + 1;
            continue;
        }
        if let Some(rec) = tool_call_record_from_json(&raw) {
            calls.push(build_chat_tool_call(
                &rec.name,
                &rec.args,
                calls.len() as i32,
            ));
        }
        cursor = start + raw.len();
    }
    calls
}

pub fn parse_parameter_blocks(block: &str) -> Option<serde_json::Map<String, Value>> {
    let mut args = serde_json::Map::new();
    let mut found = false;
    for caps in parameter_re().captures_iter(block) {
        let key = caps
            .get(1)
            .map(|m| m.as_str().trim_matches(|c| c == '"' || c == '\''))
            .unwrap_or("")
            .to_string();
        if key.is_empty() {
            continue;
        }
        found = true;
        let val = caps
            .get(2)
            .map(|m| m.as_str().trim())
            .unwrap_or("")
            .to_string();
        if val.starts_with('{') || val.starts_with('[') {
            if let Ok(parsed) = serde_json::from_str::<Value>(&val) {
                args.insert(key, parsed);
                continue;
            }
        }
        args.insert(key, Value::String(val));
    }
    if found {
        Some(args)
    } else {
        None
    }
}

pub fn coerce_args_json(value: &Value) -> String {
    match value {
        Value::String(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return "{}".to_string();
            }
            if serde_json::from_str::<Value>(trimmed).is_ok() {
                return trimmed.to_string();
            }
            let mut map = serde_json::Map::new();
            map.insert("path".to_string(), Value::String(trimmed.to_string()));
            map.insert("command".to_string(), Value::String(trimmed.to_string()));
            map.insert("query".to_string(), Value::String(trimmed.to_string()));
            serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string())
        }
        Value::Null => "{}".to_string(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
    }
}

pub fn extract_balanced_json(input: &str) -> String {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return String::new();
    }
    let open = bytes[0];
    if open != b'{' && open != b'[' {
        return String::new();
    }
    let close_ch: u8 = if open == b'[' { b']' } else { b'}' };
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaping = false;
    for i in 0..bytes.len() {
        let ch = bytes[i];
        if in_string {
            if escaping {
                escaping = false;
                continue;
            }
            if ch == b'\\' {
                escaping = true;
                continue;
            }
            if ch == b'"' {
                in_string = false;
            }
            continue;
        }
        if ch == b'"' {
            in_string = true;
            continue;
        }
        if ch == open {
            depth += 1;
            continue;
        }
        if ch == close_ch {
            depth -= 1;
            if depth == 0 {
                return input[..i + 1].to_string();
            }
        }
    }
    String::new()
}

pub fn looks_like_commentary_only(cmd: &str) -> bool {
    let lower = cmd.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    let mut codeish = 0;
    for line in lower.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        codeish += 1;
    }
    codeish == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Etiquetas del vocabulario de herramientas, montadas por fragmentos.
    fn tg(n: &str) -> String {
        format!("<{n}>")
    }
    fn cl(n: &str) -> String {
        format!("</{n}>")
    }

    #[test]
    fn test_parse_tool_calls_from_content_bloque() {
        assert!(parse_tool_calls_from_content("   ").is_empty());
        let input = tg("tool_call")
            + &tg("function=read_file")
            + &tg("arguments")
            + r#"{"path":"index.html"}"#
            + &cl("arguments")
            + &cl("tool_call")
            + &tg("tool_call")
            + &tg("function name=list_dir")
            + &tg("arguments")
            + r#"{"path":"."}"#
            + &cl("arguments")
            + &cl("tool_call");
        let calls = parse_tool_calls_from_content(&input);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_READ_FILE);
        assert_eq!(calls[0].function.arguments, r#"{"path":"index.html"}"#);
        assert_eq!(calls[1].function.name, natives::NATIVE_TOOL_LIST_DIR);
        assert_eq!(calls[1].index, 1);
        let calls = parse_tool_calls_from_content(
            &(tg("tool_call")
                + &tg("function=cat")
                + &tg("arguments")
                + r#"{"path":"a"}"#
                + &cl("arguments")
                + &cl("tool_call")),
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_READ_FILE);
    }

    #[test]
    fn test_parse_tool_calls_from_content_parameters() {
        let input = tg("tool_call")
            + &tg("function=write_file")
            + &tg(r#"parameter name="path""#)
            + "a.txt"
            + &cl("parameter")
            + &tg(r#"parameter name="content""#)
            + "hola"
            + &cl("parameter")
            + &cl("tool_call");
        let calls = parse_tool_calls_from_content(&input);
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].function.arguments,
            r#"{"content":"hola","path":"a.txt"}"#
        );
        let calls = parse_tool_calls_from_content(
            &(tg("tool_call") + &tg("function=find") + &cl("tool_call")),
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.arguments, "{}");
    }

    #[test]
    fn test_parse_tool_calls_from_content_sin_nombre() {
        let calls = parse_tool_calls_from_content(
            &(tg("tool_call")
                + r#"{"name":"list_dir","arguments":{"path":"x"}}"#
                + &cl("tool_call")),
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_LIST_DIR);
        assert_eq!(calls[0].function.arguments, r#"{"path":"x"}"#);
        let got =
            parse_tool_calls_from_content(&(tg("tool_call") + r#"{"otro":1}"# + &cl("tool_call")));
        assert!(got.is_empty());
    }

    #[test]
    fn test_parse_tool_calls_from_content_invoke_y_fences() {
        let calls = parse_tool_calls_from_content(
            &(tg(r#"invoke name="read_file""#)
                + &tg(r#"parameter name="path""#)
                + "a.txt"
                + &cl("parameter")
                + &cl("invoke")),
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.arguments, r#"{"path":"a.txt"}"#);
        let calls = parse_tool_calls_from_content(&(tg("invoke name=list_dir") + &cl("invoke")));
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.arguments, "{}");
        // Contrato medido: con name="" la alternativa «bare» del regex captura
        // las dos comillas, así que el nombre queda en los dos caracteres.
        let got = parse_tool_calls_from_content(&(tg(r#"invoke name="""#) + &cl("invoke")));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].function.name, r#""""#);
        assert_eq!(got[0].function.arguments, "{}");
        // Nombre en blanco (solo espacios): la llamada se descarta.
        let got = parse_tool_calls_from_content(&(tg(r#"invoke name=" ""#) + &cl("invoke")));
        assert!(got.is_empty());
        // Primer objeto desbalanceado: el cursor avanza y rescata el siguiente.
        let calls = parse_tool_calls_from_content("{abc {\"name\":\"find\",\"args\":{}}");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_FIND);
        assert_eq!(calls[0].function.arguments, "{}");

        // Fences de consola: powershell y cmd, cada uno con su herramienta.
        let calls =
            parse_tool_calls_from_content("```powershell\nGet-ChildItem\n```\n```cmd\ndir\n```");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_RUN_POWERSHELL);
        assert_eq!(
            calls[0].function.arguments,
            r#"{"command":"Get-ChildItem"}"#
        );
        assert_eq!(calls[1].function.name, natives::NATIVE_TOOL_RUN_CMD);
        assert_eq!(calls[1].function.arguments, r#"{"command":"dir"}"#);
        // Comentario puro y fence vacío: nada.
        assert!(parse_tool_calls_from_content("```powershell\n# solo comentario\n```").is_empty());
        assert!(parse_tool_calls_from_content("```powershell\n\n```").is_empty());
        assert!(parse_tool_calls_from_content("```cmd\n# solo comentario\n```").is_empty());
    }

    #[test]
    fn test_tool_call_record_from_json_ramas() {
        assert!(tool_call_record_from_json("sin llaves").is_none());
        assert!(tool_call_record_from_json("{abc").is_none());
        assert!(tool_call_record_from_json("{a:1}").is_none());
        assert!(tool_call_record_from_json("{\"name\":").is_none());
        assert!(tool_call_record_from_json("{\"otro\":1}").is_none());
        for body in [
            r#"{"name":"read_file","arguments":{"path":"a"}}"#,
            r#"{"tool":"read_file","args":{"path":"a"}}"#,
            r#"{"function":"read_file","parameters":{"path":"a"}}"#,
        ] {
            let rec = tool_call_record_from_json(body)
                .unwrap_or_else(|| panic!("{} debe dar registro", body));
            assert_eq!(rec.name, natives::NATIVE_TOOL_READ_FILE);
            assert_eq!(rec.args, r#"{"path":"a"}"#);
        }
        let rec = tool_call_record_from_json(r#"{"name":"list_dir"}"#).unwrap();
        assert_eq!(rec.args, "{}");
        let rec = tool_call_record_from_json(r#"{"name":"find","arguments":"hola.txt"}"#).unwrap();
        assert_eq!(
            rec.args,
            r#"{"command":"hola.txt","path":"hola.txt","query":"hola.txt"}"#
        );
    }

    #[test]
    fn test_coerce_args_json_ramas() {
        assert_eq!(coerce_args_json(&Value::Null), "{}");
        assert_eq!(coerce_args_json(&Value::String("   ".to_string())), "{}");
        assert_eq!(
            coerce_args_json(&Value::String(" {\"a\":1} ".to_string())),
            r#"{"a":1}"#
        );
        assert_eq!(
            coerce_args_json(&Value::String("index.html".to_string())),
            r#"{"command":"index.html","path":"index.html","query":"index.html"}"#
        );
        let mut map = serde_json::Map::new();
        map.insert("b".to_string(), Value::Number(serde_json::Number::from(1)));
        map.insert("a".to_string(), Value::Number(serde_json::Number::from(2)));
        assert_eq!(coerce_args_json(&Value::Object(map)), r#"{"a":2,"b":1}"#);
    }

    #[test]
    fn test_parse_parameter_blocks_ramas() {
        assert!(parse_parameter_blocks("sin nada").is_none());
        assert!(parse_parameter_blocks(&(tg(r#"parameter name="""#) + &cl("parameter"))).is_none());
        let got = parse_parameter_blocks(
            &(tg(r#"parameter name="data""#)
                + r#"{"a":1}"#
                + &cl("parameter")
                + &tg(r#"parameter name="l""#)
                + "[1,2]"
                + &cl("parameter")),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            r#"{"data":{"a":1},"l":[1,2]}"#
        );
        // JSON invalido dentro del parameter: se queda como texto.
        let got =
            parse_parameter_blocks(&(tg(r#"parameter name="data""#) + "{a:1}" + &cl("parameter")))
                .unwrap();
        assert_eq!(serde_json::to_string(&got).unwrap(), r#"{"data":"{a:1}"}"#);
        // Forma de clave directa sin name.
        let got =
            parse_parameter_blocks(&(tg("parameter=path") + "a.txt" + &cl("parameter"))).unwrap();
        assert_eq!(serde_json::to_string(&got).unwrap(), r#"{"path":"a.txt"}"#);
    }

    #[test]
    fn test_looks_like_commentary_only_ramas() {
        assert!(looks_like_commentary_only(""));
        assert!(looks_like_commentary_only("  \n# hola\n// adiós\n"));
        assert!(!looks_like_commentary_only("# hola\ndir"));
        assert!(!looks_like_commentary_only("dir"));
    }

    #[test]
    fn test_strip_invented_web_scrape_fences_ramas() {
        assert_eq!(strip_invented_web_scrape_fences(""), "");
        let got = strip_invented_web_scrape_fences(
            "Texto\n```bash\ncurl https://google.com/search?q=x\n```",
        );
        assert_eq!(got, "Texto");
        let got = strip_invented_web_scrape_fences(
            "```shell\nInvoke-WebRequest https://duckduckgo.com/?q=x\n```fin",
        );
        assert_eq!(got, "fin");
        let got = strip_invented_web_scrape_fences("```\nwget https://bing.com\n```");
        assert_eq!(got, "");
        for input in [
            "```json\n{\"a\":1}\n```",
            "```powershell\nGet-ChildItem\n```",
        ] {
            let got = strip_invented_web_scrape_fences(input);
            assert_eq!(got, input.trim());
        }
        // Sin verbo de scrape no se toca, aunque lleve grep -o.
        let got = strip_invented_web_scrape_fences("```\ngrep -o 'a' f.txt\n```");
        assert!(!got.is_empty());
    }

    #[test]
    fn test_extract_balanced_json_ramas() {
        assert_eq!(extract_balanced_json(""), "");
        assert_eq!(extract_balanced_json("abc"), "");
        assert_eq!(extract_balanced_json("[1,2] resto"), "[1,2]");
        assert_eq!(
            extract_balanced_json(r#"{"a":"\""} resto"#),
            r#"{"a":"\""}"#
        );
        assert_eq!(extract_balanced_json("{\"a\":1"), "");
        // String escapado sin cerrar.
        assert_eq!(extract_balanced_json("{\"a\":\"\\"), "");
    }

    #[test]
    fn test_build_chat_tool_call_y_args_sueltos() {
        let call = build_chat_tool_call("read_file", "   ", 3);
        assert_eq!(call.function.arguments, "{}");
        assert_eq!(call.call_type, "function");
        assert_eq!(call.index, 3);
        assert!(call.id.starts_with("call_"));
        assert!(call.id.ends_with("_3"));

        // Args textuales: el campo sin igual se descarta y el resto entra.
        let calls = parse_tool_calls_from_content("[(call: read_file; path=a.txt; suelto)]");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.arguments, r#"{"path":"a.txt"}"#);
        // Sin ningun par key=value: la coerción del tramo completo.
        let calls = parse_tool_calls_from_content("[(call: find; hola.txt)]");
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].function.arguments,
            r#"{"command":"hola.txt","path":"hola.txt","query":"hola.txt"}"#
        );
    }

    #[test]
    fn test_strip_y_looks_like_raw_payload_ramas() {
        assert_eq!(strip_tool_calls_from_content(""), "");
        assert!(!strip_tool_calls_from_content("Hola.\n```powershell\ndir\n```").is_empty());
        assert!(looks_like_raw_tool_payload(&tg("tool_call")));
        assert!(looks_like_raw_tool_payload(
            &(tg(r#"invoke name="find""#) + &cl("invoke"))
        ));
        assert!(looks_like_raw_tool_payload(r#"{"function":"read_file"}"#));
        assert!(!looks_like_raw_tool_payload("   "));
        assert!(!looks_like_raw_tool_payload("prosa normal"));
    }

    // agent_v89_text_calls_test.go — regresión sesión d152d68a (14/10/2026,
    // turnos «orbe-particulas»): el modelo emitió la llamada como texto plano
    // «[(call: apply_patch)]» y ningún parser la reconocía.
    #[test]
    fn test_parse_text_plain_tool_call_v89() {
        let calls =
            parse_tool_calls_from_content("Voy a aplicar el parche ahora.\n[(call: apply_patch)]");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_APPLY_PATCH);
        assert_eq!(calls[0].function.arguments, "{}");
    }

    #[test]
    fn test_parse_text_plain_tool_call_with_args_v89() {
        let calls = parse_tool_calls_from_content(
            r#"[(call: read_file; {"path":"index.html","start_line":5,"line_count":10})]"#,
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_READ_FILE);
        assert_eq!(
            calls[0].function.arguments,
            r#"{"path":"index.html","start_line":5,"line_count":10}"#
        );
    }

    #[test]
    fn test_parse_text_plain_tool_call_key_equals_v89() {
        let calls =
            parse_tool_calls_from_content("[(call: write_file; path=hola.txt; content=hola)]");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, natives::NATIVE_TOOL_WRITE_FILE);
        assert_eq!(
            calls[0].function.arguments,
            r#"{"content":"hola","path":"hola.txt"}"#
        );
    }

    #[test]
    fn test_parse_text_plain_ignores_unknown_tool_v89() {
        // El nombre debe existir de verdad: «hola» en prosa normal no es una
        // llamada y no se puede tragar texto inocente.
        let calls = parse_tool_calls_from_content(
            "La función hola(x) no existe, no puedo [(call: hola; x=1)]",
        );
        assert!(calls.is_empty());
    }

    #[test]
    fn test_strip_text_plain_tool_call_v89() {
        let got = strip_tool_calls_from_content(
            "Aquí tienes el arreglo.\n[(call: apply_patch; {\"path\":\"a\"})]",
        );
        assert_eq!(got, "Aquí tienes el arreglo.");
    }

    #[test]
    fn test_looks_like_raw_tool_payload_text_plain_v89() {
        assert!(looks_like_raw_tool_payload("[(call: apply_patch)]"));
        assert!(!looks_like_raw_tool_payload(
            "[(1,1), (1,-1), (1,0)] son coordenadas"
        ));
    }
}
