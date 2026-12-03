//! El motor de Pi (`@earendil-works/pi-ai`) como segundo `impl ProviderAdapter`.
//! El ladocar JS embebido (`pi-sidecar.js`) habla con Node vía stdin/stdout
//! y normaliza a chat-completions. El lazo lo pone `core_turn.rs`.

use std::io::{BufReader, Read, Write};
use std::process::{Command, Stdio};

use estarus_rules::chat_result::ChatResult;
use estarus_rules::types_chat::{ChatMessage, ChatToolCall, ChatToolsResult};

use super::native_tools::apply_hide_window;
use super::provider_adapter::ProviderAdapter;
use super::turn_context::TurnContext;
use super::wires::build_chat_completions_payload;

/// El ladocar JS embebido: 1 JSON por stdin → 1 JSON por stdout.
const PI_SIDECAR_JS: &str = include_str!("pi-sidecar.js");

/// El proveedor de Pi detrás del seam. Mismo estado que `CompletionsProvider`,
/// sin transporte ureq: la llamada la hace el proceso Node del ladocar.
pub struct PiProvider {
    /// La URL del motor (sin `/chat/completions`).
    pub server_url: String,
    /// El token Bearer (Centralita).
    pub auth: String,
    /// Si el wire debe incluir `reasoning_content`.
    pub reasoning_enabled: bool,
    /// El timeout por ronda, en ms (informativo para el ladocar).
    pub round_timeout_ms: u64,
}

impl PiProvider {
    /// Espejo del constructor de `CompletionsProvider`: mismo estado mínimo.
    pub fn new(
        server_url: &str,
        auth: &str,
        reasoning_enabled: bool,
        round_timeout_ms: u64,
    ) -> Self {
        Self {
            server_url: server_url.trim_end_matches('/').to_string(),
            auth: auth.to_string(),
            reasoning_enabled,
            round_timeout_ms,
        }
    }

    /// Una ida y vuelta JSON por el ladocar: 1 hijo Node por turno (spawn →
    /// stdin → stdout hasta EOF → wait). Sin estado entre turnos. `node -e` con
    /// `--input-type=module` y cwd en `frontend/` para que resuelva el bare
    /// specifier `@earendil-works/pi-ai` desde su `node_modules`.
    fn rpc(&self, request: &serde_json::Value) -> Result<String, String> {
        let payload = serde_json::to_string(request).map_err(|e| e.to_string())?;
        let mut cmd = Command::new("node");
        cmd.arg("--input-type=module")
            .arg("-e")
            .arg(PI_SIDECAR_JS)
            .current_dir(frontend_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_hide_window(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("node no disponible: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.as_bytes())
                .map_err(|e| format!("stdin Pi: {e}"))?;
            stdin.flush().map_err(|e| format!("flush Pi: {e}"))?;
            drop(stdin);
        }
        let mut out = String::new();
        if let Some(stdout) = child.stdout.as_mut() {
            BufReader::new(stdout)
                .read_to_string(&mut out)
                .map_err(|e| format!("stdout Pi: {e}"))?;
        }
        let status = child.wait().map_err(|e| format!("espera Pi: {e}"))?;
        if !status.success() {
            let mut err = String::new();
            if let Some(stderr) = child.stderr.as_mut() {
                let _ = stderr.read_to_string(&mut err);
            }
            return Err(format!("Pi salió con {:?}: {}", status.code(), err.trim()));
        }
        if out.trim().is_empty() {
            return Err("Pi no devolvió respuesta".to_string());
        }
        Ok(out)
    }
}

/// La carpeta `frontend/` desde el cwd actual (el crate o la raíz): sube hasta
/// ver `frontend/package.json`; ahí vive `node_modules` para el import del
/// ladocar. Si no aparece, deja el cwd tal cual.
fn frontend_dir() -> std::path::PathBuf {
    let start = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mut dir: &std::path::Path = &start;
    loop {
        let fe = dir.join("frontend");
        if fe.join("package.json").is_file() {
            return fe;
        }
        match dir.parent() {
            Some(p) => dir = p,
            None => return std::path::PathBuf::from("."),
        }
    }
}

/// La petición que espera el ladocar: model + messages + tools + tool_choice,
/// más el `server_url`/`auth` que Pi necesita para construir el wire.
#[allow(clippy::too_many_arguments)] // misma forma que el trait
fn build_request(
    server_url: &str,
    auth: &str,
    model: &str,
    messages: &[ChatMessage],
    temperature: f64,
    max_tokens: i64,
    tools: &[serde_json::Value],
    tool_choice: &str,
    reasoning_enabled: bool,
) -> serde_json::Value {
    let mut payload = build_chat_completions_payload(
        model,
        messages,
        temperature,
        max_tokens,
        false,
        reasoning_enabled,
    );
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "server_url".into(),
            serde_json::Value::String(server_url.to_string()),
        );
        obj.insert("auth".into(), serde_json::Value::String(auth.to_string()));
        obj.insert(
            "reasoning_enabled".into(),
            serde_json::Value::Bool(reasoning_enabled),
        );
        if !tools.is_empty() {
            obj.insert("tools".into(), serde_json::Value::Array(tools.to_vec()));
            obj.insert(
                "tool_choice".into(),
                serde_json::Value::String(tool_choice.to_string()),
            );
        }
    }
    payload
}

/// El mismo JSON del wire pelado a `ChatToolsResult` (forma chat-completions).
#[derive(serde::Deserialize, Default)]
struct PiMessage {
    #[serde(default)]
    content: String,
    #[serde(default, rename = "reasoning_content")]
    reasoning_content: String,
    #[serde(default)]
    tool_calls: Vec<ChatToolCall>,
}
#[derive(serde::Deserialize, Default)]
struct PiChoice {
    #[serde(default)]
    message: PiMessage,
    #[serde(default)]
    finish_reason: String,
}
#[derive(serde::Deserialize, Default)]
struct PiUsage {
    #[serde(default)]
    prompt_tokens: i32,
    #[serde(default)]
    completion_tokens: i32,
}
#[derive(serde::Deserialize)]
struct PiResponse {
    #[serde(default)]
    choices: Vec<PiChoice>,
    #[serde(default)]
    usage: Option<PiUsage>,
}

impl ProviderAdapter for PiProvider {
    fn complete(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        temperature: f64,
        max_tokens: i32,
    ) -> Result<ChatResult, String> {
        let req = build_request(
            &self.server_url,
            &self.auth,
            model,
            messages,
            temperature,
            max_tokens as i64,
            &[],
            "auto",
            self.reasoning_enabled,
        );
        let raw = self.rpc(&req)?;
        if ctx.is_cancelled() {
            return Err("generación detenida".to_string());
        }
        super::wires::parse_chat_completions_result(&raw, self.reasoning_enabled)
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
        let req = build_request(
            &self.server_url,
            &self.auth,
            model,
            messages,
            temperature,
            max_tokens as i64,
            tools,
            tool_choice,
            self.reasoning_enabled,
        );
        let raw = self.rpc(&req)?;
        if ctx.is_cancelled() {
            return Err("generación detenida".to_string());
        }
        let resp: PiResponse =
            serde_json::from_str(&raw).map_err(|e| format!("JSON de Pi inválido: {e}"))?;
        let choice = resp
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| "Pi devolvió una respuesta vacía".to_string())?;
        let mut out = ChatToolsResult {
            content: choice.message.content,
            reasoning: choice.message.reasoning_content,
            tool_calls: choice.message.tool_calls,
            finish_reason: choice.finish_reason,
            ..Default::default()
        };
        if let Some(usage) = resp.usage {
            if usage.prompt_tokens > 0 {
                out.prompt_tokens = usage.prompt_tokens;
            }
            if usage.completion_tokens > 0 {
                out.completion_tokens = usage.completion_tokens;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pi_provider_shape() {
        let p = PiProvider::new("http://127.0.0.1:11434/v1", "", true, 600_000);
        assert_eq!(p.server_url, "http://127.0.0.1:11434/v1");
        assert_eq!(p.auth, "");
        assert!(p.reasoning_enabled);
        assert_eq!(p.round_timeout_ms, 600_000);
        assert!(
            !PI_SIDECAR_JS.is_empty(),
            "el ladocar JS debe estar embebido"
        );
    }

    #[test]
    fn test_build_request_con_tools() {
        let req = build_request(
            "http://x/v1",
            "k",
            "qwen3",
            &[],
            0.7,
            512,
            &[serde_json::json!({"type":"function","function":{"name":"read_file"}})],
            "required",
            true,
        );
        assert_eq!(req["model"], "qwen3");
        assert_eq!(req["temperature"], 0.7);
        assert_eq!(req["max_tokens"], 512);
        assert_eq!(req["server_url"], "http://x/v1");
        assert_eq!(req["auth"], "k");
        assert_eq!(req["tool_choice"], "required");
        assert!(req["tools"].is_array());
    }

    /// Test e2e del ladocar con un servidor OpenAI-compatible real (Ollama en
    /// 11434, LM Studio en 1234). Necesita `node` ≥22 en PATH + el servidor
    /// levantado y el paquete `@earendil-works/pi-ai` instalado en `frontend/`.
    /// Se ejecuta con `cargo test -- --include-ignored`.
    #[test]
    #[ignore = "necesita node ≥22 + un motor local en 11434 + npm i en frontend"]
    fn test_pi_provider_complete_e2e() {
        let mut p = PiProvider::new("http://127.0.0.1:11434/v1", "", true, 600_000);
        let ctx = TurnContext::with_identity("test_pi", "turn_1").with_agent_model("qwen3-30b");
        let r = p
            .complete(
                &ctx,
                "qwen3-30b",
                &[ChatMessage {
                    role: "user".into(),
                    content: "Di «hola» en una palabra.".into(),
                    ..Default::default()
                }],
                0.2,
                64,
            )
            .expect("complete OK");
        assert!(!r.content.is_empty());
    }
}
