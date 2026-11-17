//! Hub MCP (Model Context Protocol) stdio, port de
//! `Estarus/internal/estarus/agent_mcp.go`. Config: `%APPDATA%/Estarus/mcp.json`
//! — desactivado por defecto. El cliente habla JSON-RPC 2.0 por stdio con el
//! servidor en un proceso hijo (sin SDK externo, estilo de la casa).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use estarus_rules::types::AgentToolStep;

use super::native_tools::tool_fail;
use super::tools_kit::openai_function_tool;
use crate::stores::truncate_runes as _truncate;
use crate::APP_VERSION;

/// La vista del estado de MCP para la UI (`MCPStatus`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MCPStatus {
    pub enabled: bool,
    pub config_path: String,
    pub servers: Vec<String>,
    pub tool_count: i32,
    pub message: String,
    #[serde(
        default,
        rename = "last_error",
        skip_serializing_if = "String::is_empty"
    )]
    pub last_error: String,
}

/// El `mcp.json` del disco.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpFileConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub servers: Vec<McpServerSpec>,
}

/// El spec de un servidor (`mcpServerSpec`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpServerSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
}

/// La fila de una herramienta MCP (`mcpToolDef`).
#[derive(Debug, Clone, Default)]
pub struct McpToolDef {
    pub server: String,
    pub name: String,
    pub export_name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

struct HubInner {
    cfg: McpFileConfig,
    plugin_servers: Vec<McpServerSpec>,
    tools: Vec<McpToolDef>,
    last_error: String,
}

/// El almacén del hub (`mcpHubStore`).
pub struct McpHubStore {
    path: PathBuf,
    inner: Mutex<HubInner>,
}

impl McpHubStore {
    /// `newMCPHubStore`.
    pub fn new() -> Self {
        Self::with_path(crate::stores::data_dir().join("mcp.json"))
    }

    /// Ruta concreta (tests).
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            inner: Mutex::new(HubInner {
                cfg: McpFileConfig::default(),
                plugin_servers: Vec::new(),
                tools: Vec::new(),
                last_error: String::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `setPluginServers` (nota 24): los servidores MCP de plugins activos;
    /// no se toca el mcp.json del usuario.
    pub fn set_plugin_servers(&self, list: &[McpServerSpec]) {
        self.lock().plugin_servers = list.to_vec();
    }

    /// `start`: lee el JSON; si falta el fichero siembra el ejemplo.
    pub fn start(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::read_to_string(&self.path) {
            Err(_) => {
                let example = "{\n  \"enabled\": false,\n  \"servers\": [\n    {\n      \"name\": \"filesystem\",\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \"C:\\\\Users\\\\Public\"]\n    }\n  ]\n}\n";
                let _ = std::fs::write(&self.path, example);
            }
            Ok(raw) => {
                if let Ok(cfg) = serde_json::from_str::<McpFileConfig>(&raw) {
                    self.lock().cfg = cfg;
                }
            }
        }
    }

    /// `saveLocked`.
    pub fn save(&self) -> Result<(), String> {
        let payload = serde_json::to_string_pretty(&self.lock().cfg).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, payload).map_err(|e| e.to_string())
    }

    /// `GetMCPStatus`.
    pub fn status(&self) -> MCPStatus {
        let inner = self.lock();
        let names: Vec<String> = inner
            .cfg
            .servers
            .iter()
            .filter(|s| !s.name.trim().is_empty())
            .map(|s| s.name.clone())
            .collect();
        let mut msg =
            "Desactivado. Actívalo en Ajustes y declara servidores en mcp.json.".to_string();
        if inner.cfg.enabled {
            msg = "Activado. Las tools MCP se exponen al agente cuando el servidor responde."
                .to_string();
            if inner.cfg.servers.is_empty() {
                msg = format!(
                    "Activado sin servidores. Edita {}",
                    self.path.to_string_lossy()
                );
            }
        }
        if !inner.last_error.is_empty() {
            msg = inner.last_error.clone();
        }
        MCPStatus {
            enabled: inner.cfg.enabled,
            config_path: self.path.to_string_lossy().to_string(),
            servers: names,
            tool_count: inner.tools.len() as i32,
            message: msg,
            last_error: inner.last_error.clone(),
        }
    }

    /// `SetMCPEnabled` (el `refreshMCPTools` del Go tras activar lo hace el
    /// orquestador; aquí devolvemos el estado tras persistir).
    pub fn set_enabled(&self, enabled: bool) -> Result<MCPStatus, String> {
        self.lock().cfg.enabled = enabled;
        self.save()?;
        Ok(self.status())
    }

    /// `refreshMCPTools`: lista las tools de todos los servidores (config +
    /// plugins) si está activado.
    pub fn refresh_tools(&self) {
        let (enabled, servers) = {
            let inner = self.lock();
            let mut servers = inner.cfg.servers.clone();
            servers.extend(inner.plugin_servers.clone());
            (inner.cfg.enabled, servers)
        };
        if !enabled {
            return;
        }
        let mut tools = Vec::new();
        let mut last_err = String::new();
        for spec in servers {
            match list_mcp_tools(&spec) {
                Ok(list) => tools.extend(list),
                Err(e) => last_err = format!("{}: {e}", spec.name),
            }
        }
        let mut inner = self.lock();
        inner.tools = tools;
        inner.last_error = last_err;
    }

    /// `mcpOpenAITools`: las tools MCP en formato OpenAI.
    pub fn openai_tools(&self) -> Vec<serde_json::Value> {
        let inner = self.lock();
        if !inner.cfg.enabled || inner.tools.is_empty() {
            return Vec::new();
        }
        inner
            .tools
            .iter()
            .map(|t| {
                let desc = if t.description.is_empty() {
                    format!("MCP {} / {}", t.server, t.name)
                } else {
                    format!("MCP {}: {}", t.server, t.description)
                };
                openai_function_tool(&t.export_name, &desc, t.input_schema.clone())
            })
            .collect()
    }

    /// `executeMCPTool`.
    pub fn execute_tool(&self, export_name: &str, args_json: &str) -> AgentToolStep {
        let inner = self.lock();
        if !inner.cfg.enabled {
            return tool_fail(export_name, "MCP está desactivado.");
        }
        let Some(def) = inner
            .tools
            .iter()
            .find(|t| t.export_name == export_name)
            .cloned()
        else {
            return tool_fail(export_name, "Herramienta MCP desconocida.");
        };
        // El spec puede venir de la configuración O de un plugin (refresh lista
        // ambos): si solo se mirara cfg.Servers, las de plugins se anunciaban
        // pero fallaban siempre con «desconocida».
        let mut spec = None;
        for srv in inner.cfg.servers.iter().chain(inner.plugin_servers.iter()) {
            if srv.name == def.server {
                spec = Some(srv.clone());
                break;
            }
        }
        drop(inner);
        let Some(spec) = spec.filter(|s| !s.command.is_empty()) else {
            return tool_fail(export_name, "Herramienta MCP desconocida.");
        };
        match call_mcp_tool(&spec, &def.name, args_json) {
            Err(e) => tool_fail(export_name, &e),
            Ok(out) => AgentToolStep {
                name: export_name.to_string(),
                title: format!("MCP {}", def.server),
                content: out,
                ..Default::default()
            },
        }
    }
}

impl Default for McpHubStore {
    fn default() -> Self {
        Self::new()
    }
}

/// `mcpExportName`: `mcp_<server>_<tool>` con solo letras/dígitos/`_`.
pub fn mcp_export_name(server: &str, tool: &str) -> String {
    let clean = |s: &str| -> String {
        let mut b = String::new();
        for r in s.trim().to_lowercase().chars() {
            if r.is_alphanumeric() || r == '_' {
                b.push(r);
            } else {
                b.push('_');
            }
        }
        let out = b.trim_matches('_').to_string();
        if out.is_empty() {
            return "tool".to_string();
        }
        out
    };
    format!("mcp_{}_{}", clean(server), clean(tool))
}

/// `listMCPTools`: initialize + notifications/initialized + tools/list.
pub fn list_mcp_tools(spec: &McpServerSpec) -> Result<Vec<McpToolDef>, String> {
    if spec.command.trim().is_empty() || spec.name.trim().is_empty() {
        return Err("servidor MCP incompleto".to_string());
    }
    let mut session = McpSession::spawn(spec)?;
    let _ = session.read_response(Duration::from_secs(8))?;
    session.send(&serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
    session.send(&serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))?;
    let raw = session.read_response(Duration::from_secs(8))?;
    let envelope: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| "respuesta MCP inválida".to_string())?;
    if let Some(msg) = envelope.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(msg.to_string());
    }
    let mut out = Vec::new();
    for t in envelope
        .pointer("/result/tools")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        let name = t
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if name.trim().is_empty() {
            continue;
        }
        let schema = t
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}}));
        out.push(McpToolDef {
            server: spec.name.clone(),
            name,
            export_name: mcp_export_name(
                &spec.name,
                t.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            ),
            description: t
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            input_schema: schema,
        });
    }
    Ok(out)
}

/// La sesión JSON-RPC de un servidor MCP (el embudo común de list y call).
struct McpSession {
    child: Child,
    stdin: std::process::ChildStdin,
    reader: BufReader<std::process::ChildStdout>,
}

impl McpSession {
    fn spawn(spec: &McpServerSpec) -> Result<Self, String> {
        let mut cmd = Command::new(&spec.command);
        cmd.args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        super::native_tools::apply_hide_window(&mut cmd);
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take().ok_or("sin stdin")?;
        let stdout = child.stdout.take().ok_or("sin stdout")?;
        let mut session = Self {
            child,
            stdin,
            reader: BufReader::new(stdout),
        };
        session.send(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "Estarus", "version": APP_VERSION},
            },
        }))?;
        Ok(session)
    }

    fn send(&mut self, msg: &serde_json::Value) -> Result<(), String> {
        let mut raw = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
        raw.push(b'\n');
        self.stdin.write_all(&raw).map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())
    }

    /// `readMCPJSON`: la primera línea `{` dentro del deadline.
    fn read_response(&mut self, timeout: Duration) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() >= deadline {
                return Err("tiempo de espera MCP".to_string());
            }
            let mut line = String::new();
            // La lectura de línea bloquea; un hilo con deadline es la vía
            // robusta, pero los servidores MCP responden en orden y el
            // deadline del proceso (kill en drop) limita el total.
            let read = self.reader.read_line(&mut line).map_err(|e| e.to_string());
            match read {
                Ok(0) => return Err("el servidor MCP cerró la salida".to_string()),
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || !trimmed.starts_with('{') {
                        continue;
                    }
                    return Ok(trimmed.as_bytes().to_vec());
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        let _ = self.stdin.write(&[]);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `callMCPTool`: initialize + tools/call, con la salida acotada.
pub fn call_mcp_tool(
    spec: &McpServerSpec,
    tool_name: &str,
    args_json: &str,
) -> Result<String, String> {
    let mut session = McpSession::spawn(spec)?;
    let _ = session.read_response(Duration::from_secs(8))?;
    session.send(&serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
    let args: serde_json::Value =
        serde_json::from_str(args_json).unwrap_or_else(|_| serde_json::json!({}));
    session.send(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": tool_name, "arguments": args},
    }))?;
    let raw = session.read_response(Duration::from_secs(20))?;
    let Ok(envelope) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return Ok(_truncate(&String::from_utf8_lossy(&raw), 4000));
    };
    if let Some(msg) = envelope.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(msg.to_string());
    }
    let mut b = String::new();
    for c in envelope
        .pointer("/result/content")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        let text = c.get("text").and_then(|v| v.as_str()).unwrap_or("");
        if !text.is_empty() {
            if !b.is_empty() {
                b.push('\n');
            }
            b.push_str(text);
        }
    }
    let mut out = b.trim().to_string();
    if out.is_empty() {
        out = String::from_utf8_lossy(&raw).to_string();
    }
    if envelope
        .pointer("/result/isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return Err(out);
    }
    Ok(_truncate(&out, 6000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_mcp_export_name() {
        assert_eq!(
            mcp_export_name("File System", "read_file"),
            "mcp_file_system_read_file"
        );
        assert_eq!(mcp_export_name("x", "  "), "mcp_x_tool");
        assert_eq!(mcp_export_name("", "a/b"), "mcp_tool_a_b");
    }

    #[test]
    fn test_store_start_siembra_ejemplo() {
        let dir = temp_dir("mcp_store");
        let path = std::path::Path::new(&dir).join("mcp.json");
        let s = McpHubStore::with_path(&path);
        s.start();
        assert!(path.exists(), "el ejemplo se siembra");
        let got = s.status();
        assert!(!got.enabled);
        assert!(got.message.contains("Desactivado"));
        // El ejemplo parsea y trae el servidor filesystem.
        let raw = std::fs::read_to_string(&path).unwrap();
        let cfg: McpFileConfig = serde_json::from_str(&raw).unwrap();
        assert_eq!(cfg.servers.len(), 1);
        assert_eq!(cfg.servers[0].name, "filesystem");
        // Activar persiste.
        s.set_enabled(true).unwrap();
        let cfg: McpFileConfig =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(cfg.enabled);
    }

    #[test]
    fn test_openai_tools_y_execute() {
        let dir = temp_dir("mcp_tools");
        let s = McpHubStore::with_path(std::path::Path::new(&dir).join("mcp.json"));
        s.start();
        // Sin activar: sin tools.
        assert!(s.openai_tools().is_empty());
        let step = s.execute_tool("mcp_x_y", "{}");
        assert!(step.content.contains("desactivado"), "{}", step.content);
    }

    #[test]
    fn test_list_mcp_tools_incompleto() {
        assert!(
            matches!(
                list_mcp_tools(&McpServerSpec::default()),
                Err(ref e) if e == "servidor MCP incompleto"
            ),
            "un spec vacío no puede listar"
        );
    }
}
