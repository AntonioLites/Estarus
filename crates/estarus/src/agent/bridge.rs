//! Las herramientas «fuera de casa», port de
//! `Estarus/internal/estarus/agent_bridge_tools.go` (parte pura) y del pie del
//! taller remoto de `remote_workshop.go`. Cuando el usuario da acceso desde el
//! panel de Conexiones, el turno recibe ssh_list, ssh_run y github_api; sin
//! ese permiso no se ofrecen. El despacho real (`execBridgeTool`, ssh real,
//! REST) va con F8; aquí el struct `RemoteHost`, los descriptores OpenAI, las
//! etiquetas y los dos pies de sesión.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::infra::github::GithubAccountEntry;

/// `bridgeToolSSHList`.
pub const BRIDGE_TOOL_SSH_LIST: &str = "ssh_list";
/// `bridgeToolSSHRun`.
pub const BRIDGE_TOOL_SSH_RUN: &str = "ssh_run";
/// `bridgeToolGitHub`.
pub const BRIDGE_TOOL_GITHUB: &str = "github_api";

/// `RemoteHost` (remote_ssh.go): una máquina del panel de Conexiones.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RemoteHost {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: i64,
    #[serde(default)]
    pub user: String,
    #[serde(default, rename = "key_path")]
    pub key_path: String,
    #[serde(default, rename = "key_exists")]
    pub key_exists: bool,
    /// ssh_config | manual
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub reachable: bool,
    #[serde(default, rename = "latency_ms")]
    pub latency_ms: i64,
    #[serde(default, rename = "last_error")]
    pub last_error: String,
    #[serde(default, rename = "last_checked_at")]
    pub last_checked_at: String,
    #[serde(default, rename = "remote_hostname")]
    pub remote_hostname: String,
    #[serde(default, rename = "remote_os")]
    pub remote_os: String,
    #[serde(default, rename = "remote_home")]
    pub remote_home: String,
    #[serde(default, rename = "uptime_seconds")]
    pub uptime_seconds: i64,
    /// El usuario dejó usar esta máquina al asistente; sin esto el puente
    /// rechaza el host.
    #[serde(default, rename = "ai_access")]
    pub ai_access: bool,
}

/// `bridgeToolTitle`: la etiqueta humana de la lista de actividad.
pub fn bridge_tool_title(name: &str) -> String {
    match name {
        BRIDGE_TOOL_SSH_LIST => "Máquinas SSH".to_string(),
        BRIDGE_TOOL_SSH_RUN => "Comando en máquina remota".to_string(),
        BRIDGE_TOOL_GITHUB => "GitHub".to_string(),
        _ => name.to_string(),
    }
}

/// `isBridgeTool`.
pub fn is_bridge_tool(name: &str) -> bool {
    matches!(
        name,
        BRIDGE_TOOL_SSH_LIST | BRIDGE_TOOL_SSH_RUN | BRIDGE_TOOL_GITHUB
    )
}

fn github_api_def() -> Value {
    crate::agent::tools_kit::openai_function_tool(
        BRIDGE_TOOL_GITHUB,
        "Llama a la API REST de GitHub con la cuenta que el usuario tiene activa. path empieza por / (ej. /user, /repos/usuario/repo, /user/repos). body es JSON para POST/PATCH/PUT.",
        json!({
            "type": "object",
            "properties": {
                "method": {"type": "string", "enum": ["GET", "POST", "PATCH", "PUT", "DELETE"], "description": "Método HTTP (por defecto GET)"},
                "path": {"type": "string", "description": "Ruta de la API, empezando por /"},
                "body": {"type": "string", "description": "Cuerpo JSON (solo métodos de escritura)"},
            },
            "required": ["path"],
        }),
    )
}

/// `bridgeToolDefs`: los descriptores de las conexiones autorizadas. Vacío si
/// no hay nada permitido.
pub fn bridge_tool_defs(hosts: &[RemoteHost], account: bool) -> Vec<Value> {
    let mut out = Vec::with_capacity(3);
    if !hosts.is_empty() {
        let names: Vec<String> = hosts
            .iter()
            .map(|h| format!("{} ({})", remote_display_name(h), h.host))
            .collect();
        out.push(crate::agent::tools_kit::openai_function_tool(
            BRIDGE_TOOL_SSH_LIST,
            &format!(
                "Lista las máquinas remotas (SSH) que el usuario autorizó a usar, con su estado: {}",
                names.join(", ")
            ),
            json!({"type": "object", "properties": {}}),
        ));
        out.push(crate::agent::tools_kit::openai_function_tool(
            BRIDGE_TOOL_SSH_RUN,
            &format!(
                "Ejecuta un comando en una máquina remota autorizada y devuelve su salida, como si el usuario estuviera delante de ella. Si no está conectada, se conecta sola. Máquinas: {}",
                names.join(", ")
            ),
            json!({
                "type": "object",
                "properties": {
                    "host": {"type": "string", "description": "Nombre, dirección o id de la máquina (obligatorio si hay varias)"},
                    "command": {"type": "string", "description": "Comando a ejecutar (shell del equipo remoto)"},
                },
                "required": ["command"],
            }),
        ));
    }
    if account {
        out.push(github_api_def());
    }
    out
}

/// `remoteWorkshopToolDefs`: la caja de un chat con taller remoto — el destino
/// ya lo eligió el usuario, así que ssh_run no pide host y corre ya dentro de
/// la carpeta del taller (el lazo añade el `cd`).
pub fn remote_workshop_tool_defs(host: &RemoteHost, dir: &str, account: bool) -> Vec<Value> {
    let mut out = vec![crate::agent::tools_kit::openai_function_tool(
        BRIDGE_TOOL_SSH_RUN,
        &format!(
            "Trabajas EN la máquina «{}» ({}), carpeta de trabajo {}. Ejecuta aquí los comandos: cada uno corre ya parado en esa carpeta, con la shell del equipo remoto — no pongas cd salvo que quieras moverte dentro del equipo. Es TU ÚNICA mano sobre ese equipo; no hay herramientas locales en este turno.",
            remote_display_name(host),
            bridge_user_label(host),
            dir
        ),
        json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "Comando para la shell del equipo remoto"},
            },
            "required": ["command"],
        }),
    )];
    if account {
        out.push(github_api_def());
    }
    out
}

/// `bridgeUserLabel`: «user@host» (o solo host si no hay usuario).
pub fn bridge_user_label(host: &RemoteHost) -> String {
    if !host.user.trim().is_empty() {
        format!("{}@{}", host.user, host.host)
    } else {
        host.host.clone()
    }
}

/// `remoteDisplayName`: si hay identidad verificada (hostname del equipo o
/// nombre en el tailnet) manda esa; el alias de ssh_config queda como ruta
/// técnica y ssh_run sigue aceptando ambos nombres.
pub fn remote_display_name(host: &RemoteHost) -> String {
    let live = host.remote_hostname.trim();
    if !live.is_empty() && !live.eq_ignore_ascii_case(&host.name) {
        return live.to_string();
    }
    host.name.clone()
}

/// `bridgeStateLabel`: en una línea, ¿la máquina está viva?
pub fn bridge_state_label(host: &RemoteHost) -> String {
    if !host.connected {
        return "sin conectar".to_string();
    }
    let os = short_remote_os_name(&host.remote_os);
    if !os.is_empty() {
        return format!("conectada ({os})");
    }
    "conectada".to_string()
}

/// `shortRemoteOSName`: recorta el ruido del «uname -a».
pub fn short_remote_os_name(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    raw.split_whitespace().next().unwrap_or(raw).to_string()
}

/// `bridgeSessionFooter`: le dice al modelo, en el system prompt, qué puede
/// tocar.
pub fn bridge_session_footer(hosts: &[RemoteHost], account: Option<&GithubAccountEntry>) -> String {
    if hosts.is_empty() && account.map(|a| a.id.is_empty()).unwrap_or(true) {
        return String::new();
    }
    let mut b = String::from(
        "\nConexiones autorizadas por el usuario (trabaja en ellas como en su propio ordenador):",
    );
    for host in hosts {
        let name = remote_display_name(host);
        b.push_str(&format!(
            "\n- Máquina «{}»: {} · {}. Usa ssh_run con host={}.",
            name,
            bridge_user_label(host),
            bridge_state_label(host),
            name
        ));
    }
    if let Some(account) = account {
        if !account.id.is_empty() {
            b.push_str(&format!(
                "\n- GitHub: cuenta @{}. Usa github_api (path empieza por /) para leer y escribir en su nombre; para clonar o push usa git en la carpeta de trabajo.",
                account.login
            ));
        }
    }
    b
}

/// `remoteWorkshopFooter` (remote_workshop.go): describe el taller remoto en
/// el system prompt: máquina, carpeta y el hecho de que las manos son ssh_run.
pub fn remote_workshop_footer(
    host: &RemoteHost,
    dir: &str,
    account: Option<&GithubAccountEntry>,
) -> String {
    let mut b = format!(
        "\n[Taller remoto] Este chat trabaja DENTRO de la máquina «{}» ({} · {}) por SSH.\nCarpeta de trabajo: {}\n- Usa ssh_run para todo, sin argumento host: cada comando ya corre dentro de esa carpeta, con la shell del equipo remoto.",
        remote_display_name(host),
        bridge_user_label(host),
        bridge_state_label(host),
        dir
    );
    b.push_str("\n- NO tienes herramientas sobre este ordenador local (read_file, write_file, shell, git local…): no las llames, no existen en este turno.");
    b.push_str("\n- Lee con cat, busca con grep -rn, navega con ls/find, edita con sed/patch/python3 y usa git como si estuvieras delante.");
    b.push_str(
        "\n- Trabaja con rutas relativas dentro de la carpeta o absolutas del equipo remoto.",
    );
    if let Some(account) = account {
        if !account.id.is_empty() {
            b.push_str(&format!(
                "\n- GitHub: cuenta @{} con github_api (path empieza por /).",
                account.login
            ));
        }
    }
    b
}

/// `remoteStateLabel` para el panel; el estado del tailnet y del cliente SSH.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TailscalePeer {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub direct: bool,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TailscaleStatus {
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub running: bool,
    #[serde(default, rename = "self_name")]
    pub self_name: String,
    #[serde(default, rename = "self_ip")]
    pub self_ip: String,
    #[serde(default)]
    pub peers: Vec<TailscalePeer>,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteCommandResult {
    #[serde(default, rename = "host_id")]
    pub host_id: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    #[serde(default, rename = "exit_code")]
    pub exit_code: i32,
    #[serde(default, rename = "duration_ms")]
    pub duration_ms: i64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub error: String,
}

// ---------------------------------------------------------------------------
// ssh_config (remote_ssh.go): descubrimiento de equipos
// ---------------------------------------------------------------------------

/// `remoteHostID`: `host:puerto` en minúsculas.
pub fn remote_host_id(host: &str, port: i64) -> String {
    format!("{}:{}", host.trim().to_lowercase(), port)
}

/// `remoteFileExists`.
pub fn remote_file_exists(path: &str) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// `remoteLocalUser`: el nombre de la carpeta HOME (o `root`).
pub fn remote_local_user() -> String {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            let base = std::path::Path::new(trimmed)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if !base.is_empty() && base != "." {
                return base;
            }
        }
    }
    "root".to_string()
}

/// `remoteFirstIdentity`: la primera IdentityFile con ~ y los comodines.
pub fn remote_first_identity(value: &str) -> String {
    let first = value.split('\n').next().unwrap_or("").trim().to_string();
    if first.is_empty() {
        return String::new();
    }
    let mut first = first.replace("%r", "").replace("%u", "");
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if first.starts_with('~') && !home.is_empty() {
        let rest = first
            .trim_start_matches('~')
            .trim_start_matches('/')
            .to_string();
        first = std::path::Path::new(&home)
            .join(rest)
            .to_string_lossy()
            .to_string();
    }
    first.trim().to_string()
}

/// `remoteParseConfig`: lee un ssh_config devolviendo los Host declarados,
/// resolviendo Include. La opción global (antes del primer Host) vale pa todos.
pub fn remote_parse_config(path: &str) -> Vec<RemoteHost> {
    let mut seen = std::collections::HashSet::new();
    parse_config_inner(path, 0, &mut seen)
}

struct Block {
    names: Vec<String>,
    options: std::collections::HashMap<String, String>,
}

fn flush_blocks(
    blocks: &[Block],
    globals: &std::collections::HashMap<String, String>,
    hosts: &mut Vec<RemoteHost>,
) {
    for block in blocks {
        for name in &block.names {
            if name.is_empty() || name.contains('*') || name.contains('?') {
                continue;
            }
            let mut opt: std::collections::HashMap<String, String> = globals.clone();
            for (k, v) in &block.options {
                opt.insert(k.clone(), v.clone());
            }
            let mut port: i64 = 22;
            if let Some(p) = opt.get("port") {
                if let Ok(n) = p.trim().parse::<i64>() {
                    if n > 0 {
                        port = n;
                    }
                }
            }
            let mut host = opt
                .get("hostname")
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if host.is_empty() {
                host = name.clone();
            }
            hosts.push(RemoteHost {
                id: remote_host_id(&host, port),
                name: name.clone(),
                host,
                port,
                user: opt
                    .get("user")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default(),
                key_path: remote_first_identity(
                    opt.get("identityfile").map(|s| s.as_str()).unwrap_or(""),
                ),
                source: "ssh_config".to_string(),
                ..Default::default()
            });
        }
    }
}

fn parse_config_inner(
    path: &str,
    depth: i32,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<RemoteHost> {
    if path.is_empty() || depth > 5 {
        return Vec::new();
    }
    let clean = std::path::Path::new(path)
        .components()
        .collect::<std::path::PathBuf>()
        .to_string_lossy()
        .to_string();
    if !seen.insert(clean.clone()) {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read_to_string(&clean) else {
        return Vec::new();
    };

    let mut hosts: Vec<RemoteHost> = Vec::new();
    let mut globals: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut blocks: Vec<Block> = Vec::new();
    // `current`: índice del bloque abierto (None = sección global).
    let mut current: Option<usize> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Separa key/value por '=' o por el primer espacio.
        let (key, value) = if let Some((k, v)) = trimmed.split_once('=') {
            (k, v)
        } else if let Some(idx) = trimmed.find(' ') {
            (&trimmed[..idx], &trimmed[idx + 1..])
        } else {
            continue;
        };
        let key = key.trim().to_lowercase();
        let value = value.trim().trim_matches('"').to_string();

        match key.as_str() {
            "host" => {
                flush_blocks(&blocks, &globals, &mut hosts);
                blocks.clear();
                blocks.push(Block {
                    names: value.split_whitespace().map(|s| s.to_string()).collect(),
                    options: std::collections::HashMap::new(),
                });
                current = Some(blocks.len() - 1);
            }
            "include" => {
                for inc in expand_includes(&clean, &value) {
                    hosts.extend(parse_config_inner(&inc, depth + 1, seen));
                }
            }
            _ => match current {
                None => {
                    globals.insert(key, value);
                }
                Some(idx) => {
                    if key == "identityfile" {
                        if let Some(existing) = blocks[idx].options.get("identityfile").cloned() {
                            blocks[idx]
                                .options
                                .insert("identityfile".into(), format!("{existing}\n{value}"));
                            continue;
                        }
                    }
                    blocks[idx].options.insert(key, value);
                }
            },
        }
    }
    flush_blocks(&blocks, &globals, &mut hosts);
    hosts
}

/// `remoteExpandIncludes`: resuelve el patrón contra el dir del config, contra
/// el dir del dir, y tal cual; si no hay glob, stat directo.
fn expand_includes(config_path: &str, pattern: &str) -> Vec<String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Vec::new();
    }
    let mut pattern = pattern.to_string();
    if pattern.starts_with('~') {
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            if !home.is_empty() {
                pattern = std::path::Path::new(&home)
                    .join(pattern.trim_start_matches('~').trim_start_matches('/'))
                    .to_string_lossy()
                    .to_string();
            }
        }
    }
    let abs = std::path::Path::new(&pattern).is_absolute();
    let mut candidates: Vec<String> = Vec::new();
    if !abs {
        let dir = std::path::Path::new(config_path)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        candidates.push(dir.join(&pattern).to_string_lossy().to_string());
        if let Some(grand) = dir.parent() {
            candidates.push(grand.join(&pattern).to_string_lossy().to_string());
        }
    }
    candidates.push(pattern.clone());

    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for cand in candidates {
        let matches = glob_lite(&cand);
        if matches.is_empty() {
            if std::fs::metadata(&cand).is_ok() {
                push_unique_file(&mut out, &mut seen, cand);
            }
            continue;
        }
        for m in matches {
            push_unique_file(&mut out, &mut seen, m);
        }
    }
    out
}

fn push_unique_file(
    out: &mut Vec<String>,
    seen: &mut std::collections::HashSet<String>,
    path: String,
) {
    let Ok(meta) = std::fs::metadata(&path) else {
        return;
    };
    if meta.is_dir() || seen.contains(&path) {
        return;
    }
    seen.insert(path.clone());
    out.push(path);
}

/// Glob-lite sobre el directorio padre (suficiente pa Include del ssh_config).
fn glob_lite(pattern: &str) -> Vec<String> {
    let p = std::path::Path::new(pattern);
    let Some(name) = p.file_name().map(|s| s.to_string_lossy().to_string()) else {
        return Vec::new();
    };
    let dir = p
        .parent()
        .map(|x| x.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    // Sin wildcard: stat directo.
    if !name.contains('*') && !name.contains('?') {
        return if std::fs::metadata(pattern).is_ok() {
            vec![pattern.to_string()]
        } else {
            Vec::new()
        };
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        if let Some(n) = e.file_name().to_str() {
            if glob_match(&name, n) {
                out.push(e.path().to_string_lossy().to_string());
            }
        }
    }
    out
}

fn glob_match(pat: &str, s: &str) -> bool {
    // matcher recursivo simple pa * y ?.
    fn go(p: &[u8], w: &[u8]) -> bool {
        match (p.first(), w.first()) {
            (None, None) => true,
            (Some(b'*'), _) => {
                for k in 0..=w.len() {
                    if go(&p[1..], &w[k..]) {
                        return true;
                    }
                }
                false
            }
            (Some(b'?'), Some(_)) => go(&p[1..], &w[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &w[1..]),
            _ => false,
        }
    }
    go(pat.as_bytes(), s.as_bytes())
}

/// `remotePathCD`: protege la ruta del `cd` (paridad del Go con `$HOME`).
pub fn remote_path_cd(path: &str) -> String {
    match path {
        "~" => "\"$HOME\"".to_string(),
        _ => {
            if let Some(rest) = path.strip_prefix("~/") {
                format!("\"$HOME\"{}", remote_shell_quote(&format!("/{rest}")))
            } else {
                remote_shell_quote(path)
            }
        }
    }
}

/// `remoteShellQuote`: `'...'` con los `'` escapados.
pub fn remote_shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `clipBridgeText`: recorta la salida al tope de runes.
pub fn clip_bridge_text(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let head: String = text.chars().take(limit).collect();
    format!("{head}\n… (salida recortada)")
}

/// `remoteExplainSSHError`: traduce los fallos típicos a mensajes accionables.
pub fn explain_ssh_error(msg: &str) -> String {
    if msg.contains("unable to authenticate") || msg.contains("no auth way") {
        return format!("el servidor rechazó la clave (usuario o clave incorrectos): {msg}");
    }
    if msg.contains("connection refused") {
        return format!("puerto SSH cerrado: {msg}");
    }
    if msg.contains("no route to host") || msg.contains("unreachable") {
        return format!("sin ruta al equipo (¿Tailscale levantado y el Spark encendido?): {msg}");
    }
    if msg.contains("timeout") || msg.contains("deadline exceeded") {
        return format!("tiempo de espera agotado: {msg}");
    }
    msg.to_string()
}

/// `githubAPICallWithBody`: REST con cuerpo JSON opcional (25 s, tope 2 MB).
pub fn github_api_call_with_body(
    method: &str,
    url: &str,
    token: &str,
    body: &str,
) -> Result<(String, u16), String> {
    let mut req = ureq::request(method, url);
    req = req
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &format!("Estarus/{}", crate::APP_VERSION))
        .set("X-GitHub-Api-Version", "2022-11-28");
    if !body.is_empty() {
        req = req.set("Content-Type", "application/json");
    }
    if !token.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", token.trim()));
    }
    let resp = match if body.is_empty() {
        req.call()
    } else {
        req.send_string(body)
    } {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let payload = read_limited(r.into_reader(), 2 << 20);
            return Ok((payload, code));
        }
        Err(e) => return Err(e.to_string()),
    };
    let code = resp.status();
    let payload = read_limited(resp.into_reader(), 2 << 20);
    Ok((payload, code))
}

fn read_limited<R: std::io::Read>(mut resp: R, limit: usize) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        match resp.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                let room = limit.saturating_sub(buf.len());
                buf.extend_from_slice(&tmp[..n.min(room)]);
                if buf.len() >= limit {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

// ---------------------------------------------------------------------------
// El store remoto (remote_ssh.go): equipos manuales + autorización de la IA.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteHostConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: i64,
    #[serde(default)]
    pub user: String,
    #[serde(default, rename = "key_path")]
    pub key_path: String,
}

/// La config persistente del store (Manual + AIAccess).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<RemoteHostConfig>,
    #[serde(default, rename = "ai_access", skip_serializing_if = "Vec::is_empty")]
    pub ai_access: Vec<String>,
}

impl RemoteConfig {
    /// `aiAccess`: ¿la IA puede usar esta máquina?
    pub fn ai_access_for(&self, host_id: &str) -> bool {
        self.ai_access.iter().any(|id| id == host_id)
    }

    /// `setAIAccess`: añade o quita una máquina de la lista autorizada.
    pub fn set_ai_access(&mut self, host_id: &str, enabled: bool) {
        self.ai_access.retain(|id| id != host_id);
        if enabled {
            self.ai_access.push(host_id.to_string());
        }
    }
}

/// El store de conexiones (`remoteStore`): config en disco + sesiones vivas.
pub struct RemoteStore {
    pub data_path: std::path::PathBuf,
    pub cfg: RemoteConfig,
    /// Sesión viva por id de máquina (nodo de la conexión: el hostname remoto).
    pub sessions: std::collections::HashMap<String, LiveSession>,
}

/// Una conexión SSH viva (lo que `remoteSession` guarda de cara a la UI).
#[derive(Debug, Clone, Default)]
pub struct LiveSession {
    pub connected_at_ms: i64,
    pub remote_hostname: String,
    pub remote_os: String,
    pub remote_home: String,
    pub uptime_seconds: i64,
}

impl RemoteStore {
    pub fn new(data_path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            data_path: data_path.into(),
            cfg: RemoteConfig::default(),
            sessions: std::collections::HashMap::new(),
        }
    }

    /// `start`: carga el JSON si existe.
    pub fn start(&mut self) {
        if let Some(parent) = self.data_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(payload) = std::fs::read_to_string(&self.data_path) {
            if let Ok(cfg) = serde_json::from_str::<RemoteConfig>(&payload) {
                self.cfg = cfg;
            }
        }
    }

    /// `saveLocked`: escribe el JSON con 0600.
    pub fn save(&self) -> std::io::Result<()> {
        let payload = serde_json::to_string_pretty(&self.cfg).map_err(std::io::Error::other)?;
        std::fs::write(&self.data_path, payload)
    }
}

/// El config path del ssh_config (`remoteConfigPath`).
pub fn remote_config_path() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return String::new();
    }
    let p = std::path::Path::new(&home).join(".ssh").join("config");
    if p.exists() {
        p.to_string_lossy().to_string()
    } else {
        String::new()
    }
}

/// `remoteKnownHostsPath`.
pub fn remote_known_hosts_path() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return String::new();
    }
    std::path::Path::new(&home)
        .join(".ssh")
        .join("known_hosts")
        .to_string_lossy()
        .to_string()
}

/// `remoteDiscoverHosts`: junta los manuales (prioridad) con los del ssh_config,
/// deduplicando por id y rellenando usuario/clave.
pub fn remote_discover_hosts(store: &RemoteStore) -> Vec<RemoteHost> {
    let mut by_id: std::collections::HashMap<String, RemoteHost> = std::collections::HashMap::new();

    for item in &store.cfg.manual {
        if item.host.is_empty() {
            continue;
        }
        let port = if item.port > 0 { item.port } else { 22 };
        let id = if item.id.is_empty() {
            remote_host_id(&item.host, port)
        } else {
            item.id.clone()
        };
        by_id.insert(
            id.clone(),
            RemoteHost {
                id,
                name: item.name.clone(),
                host: item.host.clone(),
                port,
                user: item.user.clone(),
                key_path: item.key_path.clone(),
                source: "manual".to_string(),
                ..Default::default()
            },
        );
    }

    for host in remote_parse_config(&remote_config_path()) {
        by_id.entry(host.id.clone()).or_insert(host);
    }

    let mut hosts: Vec<RemoteHost> = by_id.into_values().collect();
    for host in hosts.iter_mut() {
        if host.user.is_empty() {
            host.user = remote_local_user();
        }
        if host.name.is_empty() {
            host.name = host.host.clone();
        }
        host.key_exists = !host.key_path.is_empty() && remote_file_exists(&host.key_path);
    }
    hosts.sort_by(|a, b| a.name.cmp(&b.name));
    hosts
}

/// `remotePeerOnline` sobre un `TailscaleStatus` (nombre o IP).
pub fn remote_peer_online(status: &TailscaleStatus, host: &str) -> (bool, bool) {
    let target = host.trim().to_lowercase();
    for peer in &status.peers {
        if peer.name.eq_ignore_ascii_case(&target) || peer.ip.eq_ignore_ascii_case(&target) {
            return (peer.online, true);
        }
    }
    (false, false)
}

/// `remotePeerName`: el nombre actual en el tailnet (o vacío).
pub fn remote_peer_name(status: &TailscaleStatus, host: &str) -> String {
    let target = host.trim().to_lowercase();
    for peer in &status.peers {
        if peer.name.eq_ignore_ascii_case(&target) || peer.ip.eq_ignore_ascii_case(&target) {
            return peer.name.trim().to_string();
        }
    }
    String::new()
}

/// `remoteVerifiedHost`: rellena la identidad verificada si el tailnet la da.
pub fn remote_verified_host(mut host: RemoteHost, status: &TailscaleStatus) -> RemoteHost {
    if !host.remote_hostname.trim().is_empty() {
        return host;
    }
    let live = remote_peer_name(status, &host.host);
    if !live.is_empty() && !live.eq_ignore_ascii_case(&host.name) {
        host.remote_hostname = live;
    }
    host
}

/// `remoteHostByID`: busca por id, nombre o dirección (con identidad verificada).
pub fn remote_host_by_id(
    store: &RemoteStore,
    host_id: &str,
    status: &TailscaleStatus,
) -> Option<RemoteHost> {
    let target = host_id.trim();
    for host in remote_discover_hosts(store) {
        if host.id == target || host.name == target || host.host == target {
            return Some(remote_verified_host(host, status));
        }
    }
    None
}

/// El timeout del comando remoto (paridad `remoteCommandTimeout` del Go).
const REMOTE_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

/// `runRemoteCommandFromCtx` sobre el binario `ssh` del sistema: BatchMode sin
/// prompts, `-p` del puerto, `-i` de la clave. Si la primera tentativa muere
/// (caída del host), se reintenta UNA vez con una conexión nueva (paridad Go).
pub fn remote_run_command(host: &RemoteHost, command: &str) -> RemoteCommandResult {
    let command = command.trim().to_string();
    if command.is_empty() {
        return RemoteCommandResult {
            host_id: host.id.clone(),
            command,
            exit_code: -1,
            error: "el comando está vacío".to_string(),
            ..Default::default()
        };
    }
    if host.host.trim().is_empty() {
        return RemoteCommandResult {
            host_id: host.id.clone(),
            command,
            exit_code: -1,
            error: "la máquina no tiene dirección".to_string(),
            ..Default::default()
        };
    }
    let mut result = ssh_attempt(host, &command);
    if !result.ok && result.exit_code == -1 && !result.error.is_empty() {
        result = ssh_attempt(host, &command);
    }
    result
}

/// Una tentativa del binario `ssh` con su reloj y su acotación de 90 s.
fn ssh_attempt(host: &RemoteHost, command: &str) -> RemoteCommandResult {
    let start = std::time::Instant::now();
    let mut cmd = std::process::Command::new("ssh");
    cmd.arg("-o").arg("BatchMode=yes");
    cmd.arg("-o").arg("ConnectTimeout=10");
    let port = if host.port > 0 { host.port } else { 22 };
    cmd.arg("-p").arg(port.to_string());
    if !host.key_path.trim().is_empty() {
        cmd.arg("-i").arg(host.key_path.trim());
    }
    let target = if host.user.trim().is_empty() {
        host.host.trim().to_string()
    } else {
        format!("{}@{}", host.user.trim(), host.host.trim())
    };
    cmd.arg(target).arg(command);
    crate::agent::native_tools::apply_hide_window(&mut cmd);
    match spawn_limited(&mut cmd) {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            let exit_code = out.status.code().unwrap_or(-1);
            RemoteCommandResult {
                host_id: host.id.clone(),
                command: command.to_string(),
                stdout,
                stderr,
                exit_code,
                duration_ms: start.elapsed().as_millis() as i64,
                ok: exit_code == 0,
                error: String::new(),
            }
        }
        Err(e) => RemoteCommandResult {
            host_id: host.id.clone(),
            command: command.to_string(),
            exit_code: -1,
            duration_ms: start.elapsed().as_millis() as i64,
            error: e,
            ..Default::default()
        },
    }
}

/// `wait_with_output` con acotación: si el proceso no responde en 90 s, se
/// mata y se reporta el timeout (paridad del `time.After` del Go).
fn spawn_limited(cmd: &mut std::process::Command) -> Result<std::process::Output, String> {
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    let child = cmd.spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(REMOTE_COMMAND_TIMEOUT) {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("el comando ha superado 90 s".to_string()),
    }
}

// ---------------------------------------------------------------------------
// execBridgeTool: el despacho de las 3 herramientas del puente.
// ---------------------------------------------------------------------------

fn fail_step(name: &str, msg: &str) -> estarus_rules::types::AgentToolStep {
    crate::agent::native_tools::tool_fail(name, msg)
}

/// El despacho real de las herramientas del puente (`execBridgeTool`). Los
/// `authorized` son las máquinas con `ai_access` (como `remoteAuthorizedHosts`).
/// `github` es la cuenta activa (None = sin cuenta). `run_remote` es el seam del
/// cliente SSH (host_id, comando) → (stdout, stderr, exit_code, err).
pub fn exec_bridge_tool(
    name: &str,
    args: &serde_json::Map<String, serde_json::Value>,
    authorized: &[RemoteHost],
    github: Option<&GithubAccountEntry>,
    run_remote: &dyn Fn(&str, &str) -> RemoteCommandResult,
    remote_turn: Option<(&RemoteHost, &str)>,
) -> estarus_rules::types::AgentToolStep {
    match name {
        BRIDGE_TOOL_SSH_LIST => {
            if authorized.is_empty() {
                return fail_step(
                    name,
                    "no hay máquinas autorizadas. Pídele al usuario que dé acceso desde Conexiones.",
                );
            }
            let mut b = String::new();
            for host in authorized {
                let mut estado = bridge_state_label(host);
                if host.connected && !host.remote_hostname.is_empty() {
                    estado += &format!(" · {}", host.remote_hostname);
                }
                b.push_str(&format!(
                    "{} — {} · id={} · {}\n",
                    host.name,
                    bridge_user_label(host),
                    host.id,
                    estado
                ));
            }
            estarus_rules::types::AgentToolStep {
                name: name.to_string(),
                title: bridge_tool_title(name),
                content: b.trim().to_string(),
                ..Default::default()
            }
        }
        BRIDGE_TOOL_SSH_RUN => {
            let command = estarus_rules::natives::string_arg(args, &["command"])
                .trim()
                .to_string();
            if command.is_empty() {
                return fail_step(name, "falta el comando");
            }
            // Taller remoto: el destino del chat manda (sin host, con cd).
            if let Some((host, dir)) = remote_turn {
                let full = if dir.is_empty() {
                    command.clone()
                } else {
                    format!("cd {} && {}", remote_path_cd(dir), command)
                };
                let result = run_remote(&host.id, &full);
                let body = bridge_join_out(&result);
                if !result.error.is_empty() && body.is_empty() {
                    return fail_step(name, &result.error);
                }
                let content = if body.is_empty() {
                    "(sin salida)".to_string()
                } else {
                    body
                };
                return estarus_rules::types::AgentToolStep {
                    name: name.to_string(),
                    title: bridge_tool_title(name),
                    content: clip_bridge_text(
                        &format!("[{} {}] $ {}\n{}", host.name, dir, command, content),
                        24000,
                    ),
                    preview: Some(command),
                    ..Default::default()
                };
            }
            if authorized.is_empty() {
                return fail_step(
                    name,
                    "no hay máquinas autorizadas. Pídele al usuario que dé acceso desde Conexiones.",
                );
            }
            let wanted = estarus_rules::natives::string_arg(args, &["host"])
                .trim()
                .to_string();
            let mut target = authorized[0].clone();
            if !wanted.is_empty() {
                match authorized.iter().find(|h| {
                    h.name == wanted
                        || h.host == wanted
                        || h.id == wanted
                        || h.remote_hostname == wanted
                }) {
                    Some(h) => target = h.clone(),
                    None => {
                        return fail_step(
                            name,
                            &format!("la máquina {wanted:?} no está autorizada o no existe"),
                        )
                    }
                }
            } else if authorized.len() > 1 {
                let names: Vec<String> = authorized.iter().map(|h| h.name.clone()).collect();
                return fail_step(
                    name,
                    &format!(
                        "hay varias máquinas; indica host. Disponibles: {}",
                        names.join(", ")
                    ),
                );
            }
            let result = run_remote(&target.id, &command);
            let body = bridge_join_out(&result);
            if !result.error.is_empty() {
                if !body.is_empty() {
                    return fail_step(name, &body);
                }
                return fail_step(name, &result.error);
            }
            let content = if body.is_empty() {
                "(sin salida)".to_string()
            } else {
                body
            };
            estarus_rules::types::AgentToolStep {
                name: name.to_string(),
                title: bridge_tool_title(name),
                content: clip_bridge_text(
                    &format!("[{}] $ {}\n{}", target.name, command, content),
                    24000,
                ),
                preview: Some(command),
                ..Default::default()
            }
        }
        BRIDGE_TOOL_GITHUB => {
            let Some(account) = github.filter(|a| !a.id.is_empty()) else {
                return fail_step(
                    name,
                    "sin cuenta de GitHub autorizada. Pídele al usuario que conecte y dé acceso desde Conexiones.",
                );
            };
            let path = estarus_rules::natives::string_arg(args, &["path"])
                .trim()
                .to_string();
            if path.is_empty() || !path.starts_with('/') || path.contains("://") {
                return fail_step(name, "path debe empezar por / (ruta de la API, sin URL)");
            }
            let mut method = estarus_rules::natives::string_arg(args, &["method"])
                .trim()
                .to_uppercase();
            if method.is_empty() {
                method = "GET".to_string();
            }
            let body = estarus_rules::natives::string_arg(args, &["body"])
                .trim()
                .to_string();
            let url = format!("{}{path}", crate::infra::github::API_BASE);
            let (payload, status) =
                match github_api_call_with_body(&method, &url, &account.token, &body) {
                    Ok(v) => v,
                    Err(e) => return fail_step(name, &e),
                };
            if status >= 400 {
                return fail_step(
                    name,
                    &format!(
                        "GitHub respondió {status}: {}",
                        clip_bridge_text(payload.trim(), 900)
                    ),
                );
            }
            estarus_rules::types::AgentToolStep {
                name: name.to_string(),
                title: bridge_tool_title(name),
                content: clip_bridge_text(
                    &format!("{method} {path} → {status}\n{}", payload.trim()),
                    24000,
                ),
                preview: Some(format!("{method} {path}")),
                ..Default::default()
            }
        }
        _ => fail_step(name, "herramienta desconocida"),
    }
}

/// Combina stdout+stderr del resultado (como el Go).
fn bridge_join_out(result: &RemoteCommandResult) -> String {
    let mut body = result.stdout.trim().to_string();
    let err = result.stderr.trim();
    if !err.is_empty() {
        body = format!("{body}\n{err}").trim().to_string();
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_spark() -> RemoteHost {
        RemoteHost {
            id: "h1".into(),
            name: "Spark".into(),
            host: "100.0.0.5".into(),
            user: "estarus".into(),
            connected: true,
            remote_os: "Linux aarch64".into(),
            ..Default::default()
        }
    }

    #[test]
    fn test_bridge_tool_defs_solo_lo_permitido() {
        // Espejo de TestBridgeToolDefsOnlyForWhatIsAllowed.
        assert!(bridge_tool_defs(&[], false).is_empty());
        let defs = bridge_tool_defs(&[host_spark()], false);
        assert_eq!(defs.len(), 2, "una máquina permitida → 2 herramientas");
        let defs = bridge_tool_defs(&[host_spark()], true);
        assert_eq!(defs.len(), 3, "máquina y GitHub → 3 herramientas");
        let names: Vec<String> = defs
            .iter()
            .map(|d| {
                d["function"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert!(names.contains(&BRIDGE_TOOL_SSH_LIST.to_string()));
        assert!(names.contains(&BRIDGE_TOOL_SSH_RUN.to_string()));
        assert!(names.contains(&BRIDGE_TOOL_GITHUB.to_string()));
    }

    #[test]
    fn test_bridge_session_footer_menciona_lo_que_puede_tocar() {
        // Espejo de TestBridgeSessionFooterMentionsWhatItMayTouch.
        assert_eq!(bridge_session_footer(&[], None), "");
        assert_eq!(
            bridge_session_footer(&[], Some(&GithubAccountEntry::default())),
            "",
            "cuenta sin id no cuenta"
        );
        let hosts = vec![host_spark()];
        let account = GithubAccountEntry {
            id: "gh-kaioshi".into(),
            login: "kaioshi".into(),
            ..Default::default()
        };
        let footer = bridge_session_footer(&hosts, Some(&account));
        for want in [
            "Spark",
            "estarus@100.0.0.5",
            "ssh_run",
            "kaioshi",
            "github_api",
        ] {
            assert!(footer.contains(want), "al pie le falta {want}:\n{footer}");
        }
        // El estado live con el OS recortado.
        assert!(footer.contains("conectada (Linux)"), "{footer}");
    }

    #[test]
    fn test_remote_workshop_footer_y_defs() {
        let dir = "/home/estarus/taller";
        let defs = remote_workshop_tool_defs(&host_spark(), dir, false);
        assert_eq!(defs.len(), 1);
        let desc = defs[0]["function"]["description"].as_str().unwrap();
        assert!(desc.contains("Trabajas EN la máquina «Spark»"), "{desc}");
        assert!(desc.contains(dir));
        assert!(desc.contains("estarus@100.0.0.5"));
        assert!(remote_workshop_tool_defs(&host_spark(), dir, true).len() == 2);

        let account = GithubAccountEntry {
            id: "gh".into(),
            login: "kaioshi".into(),
            ..Default::default()
        };
        let footer = remote_workshop_footer(&host_spark(), dir, Some(&account));
        assert!(footer.contains("[Taller remoto]"));
        assert!(footer.contains("Carpeta de trabajo: /home/estarus/taller"));
        assert!(footer.contains("NO tienes herramientas sobre este ordenador local"));
        assert!(footer.contains("github_api"));
        assert!(footer.contains("@kaioshi"));
        // Sin cuenta, sin línea de GitHub.
        let footer2 = remote_workshop_footer(&host_spark(), dir, None);
        assert!(!footer2.contains("github_api"));
    }

    #[test]
    fn test_etiquetas_y_titles() {
        assert_eq!(bridge_tool_title(BRIDGE_TOOL_SSH_LIST), "Máquinas SSH");
        assert_eq!(
            bridge_tool_title(BRIDGE_TOOL_SSH_RUN),
            "Comando en máquina remota"
        );
        assert_eq!(bridge_tool_title(BRIDGE_TOOL_GITHUB), "GitHub");
        assert_eq!(bridge_tool_title("otra"), "otra");
        assert!(is_bridge_tool(BRIDGE_TOOL_SSH_RUN));
        assert!(!is_bridge_tool("read_file"));
        // La identidad verificada manda sobre el alias.
        let mut h = host_spark();
        h.remote_hostname = "spark-tailnet".into();
        assert_eq!(remote_display_name(&h), "spark-tailnet");
        // Salvo cuando coincide con el alias.
        h.remote_hostname = "Spark".into();
        assert_eq!(remote_display_name(&h), "Spark");
        // Sin conectar.
        let mut off = host_spark();
        off.connected = false;
        assert_eq!(bridge_state_label(&off), "sin conectar");
        assert_eq!(short_remote_os_name("  Linux aarch64 x86 "), "Linux");
        assert_eq!(short_remote_os_name(""), "");
        // bridge_user_label sin usuario.
        let sin_user = RemoteHost {
            name: "n".into(),
            host: "1.2.3.4".into(),
            ..Default::default()
        };
        assert_eq!(bridge_user_label(&sin_user), "1.2.3.4");
    }

    #[test]
    fn test_remote_host_roundtrip_json() {
        // El struct viaja por el wire del panel de Conexiones.
        let h = host_spark();
        let payload = serde_json::to_string(&h).unwrap();
        assert!(payload.contains(r#""remote_hostname""#));
        assert!(payload.contains(r#""ai_access""#));
        let back: RemoteHost = serde_json::from_str(&payload).unwrap();
        assert_eq!(back, h);
    }

    // --- helpers puros (remote_ssh.go) ---

    #[test]
    fn test_clip_bridge_text_y_quotes() {
        // clipBridgeText: sin corte por debajo del tope, con pie por encima.
        assert_eq!(clip_bridge_text("hola", 10), "hola");
        let long = clip_bridge_text("abcdefghij", 4);
        assert_eq!(long, "abcd\n… (salida recortada)");
        // remoteShellQuote y remotePathCD (paridad del Go).
        assert_eq!(remote_shell_quote("abc"), "'abc'");
        assert_eq!(remote_shell_quote("a'b"), r"'a'\''b'");
        assert_eq!(remote_path_cd("~"), "\"$HOME\"");
        assert_eq!(remote_path_cd("~/code"), r#""$HOME"'/code'"#);
        assert_eq!(remote_path_cd("/x"), "'/x'");
    }

    #[test]
    fn test_explain_ssh_error() {
        // Espejo de TestRemoteExplainSSHErrorIsActionable.
        assert!(
            explain_ssh_error("ssh: handshake failed: unable to authenticate")
                .contains("rechazó la clave")
        );
        assert!(explain_ssh_error("dial tcp: connect: connection refused").contains("cerrado"));
        assert!(explain_ssh_error("dial tcp: connect: no route to host").contains("Tailscale"));
        assert!(explain_ssh_error("dial tcp: i/o timeout").contains("agotado"));
    }

    #[test]
    fn test_remote_host_id_y_local_user() {
        assert_eq!(remote_host_id("100.0.0.5", 22), "100.0.0.5:22");
        assert_eq!(remote_host_id("  HOST  ", 2222), "host:2222");
        // remote_local_user nunca vacío.
        assert!(!remote_local_user().is_empty());
    }

    fn write_home(body: &str, include_body: &str) -> String {
        let home = crate::tests_support::temp_dir("bridge_home");
        let ssh_dir = std::path::Path::new(&home).join(".ssh");
        let _ = std::fs::create_dir_all(&ssh_dir);
        let mut config = body.to_string();
        if !include_body.is_empty() {
            let inc_dir = std::path::Path::new(&home).join("sshconf");
            let _ = std::fs::create_dir_all(&inc_dir);
            let inc_path = inc_dir.join("extra_config");
            let _ = std::fs::write(&inc_path, include_body);
            config = format!(
                "Include \"{}\"\n{}",
                inc_path.to_string_lossy().replace('\\', "/"),
                body
            );
        }
        let _ = std::fs::write(ssh_dir.join("config"), config);
        home
    }

    #[test]
    fn test_remote_parse_config_reads_hosts() {
        // Espejo de TestRemoteParseConfigReadsHostOptions.
        let _lock = crate::tests_support::env_lock();
        let body = "Host spark spark2\n  HostName 100.120.239.48\n  User estarus\n  Port 2222\n  IdentityFile ~/claves/spark_key\n\nHost *\n  ServerAliveInterval 30\n";
        let home = write_home(body, "");
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("HOME", &home);
        let path = std::path::Path::new(&home).join(".ssh").join("config");
        let hosts = remote_parse_config(&path.to_string_lossy());
        assert_eq!(hosts.len(), 2, "Host * no cuenta: {hosts:?}");
        for host in &hosts {
            assert!(host.name == "spark" || host.name == "spark2");
            assert_eq!(host.host, "100.120.239.48");
            assert_eq!(host.user, "estarus");
            assert_eq!(host.port, 2222);
            assert!(host.key_path.ends_with("spark_key"), "{}", host.key_path);
            assert!(!host.key_path.starts_with('~'));
        }
    }

    #[test]
    fn test_remote_parse_config_resolves_include() {
        // Espejo de TestRemoteParseConfigResolvesInclude.
        let _lock = crate::tests_support::env_lock();
        let body = "Host localbox\n  HostName 127.0.0.1\n  User local\n";
        let inc = "Host nanomachine1\n  Hostname 100.120.239.48\n  User estarus\n  IdentityFile \"C:\\\\Users\\\\otro\\\\nvsync.key\"\n";
        let home = write_home(body, inc);
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("HOME", &home);
        let path = std::path::Path::new(&home).join(".ssh").join("config");
        let hosts = remote_parse_config(&path.to_string_lossy());
        let by_name: std::collections::HashMap<String, RemoteHost> =
            hosts.into_iter().map(|h| (h.name.clone(), h)).collect();
        assert!(by_name.contains_key("localbox"));
        let spark = by_name.get("nanomachine1").expect("Include no resolvió");
        assert_eq!(spark.user, "estarus");
        assert_eq!(spark.host, "100.120.239.48");
        assert!(spark.key_path.ends_with("nvsync.key"), "{}", spark.key_path);
    }

    #[test]
    fn test_remote_parse_config_ignores_include_loops() {
        // Espejo de TestRemoteParseConfigIgnoresIncludeLoops.
        let _lock = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("bridge_loop");
        let path = std::path::Path::new(&dir).join("config");
        let body = format!(
            "Include \"{}\"\nHost solo\n  HostName 10.0.0.9\n",
            path.to_string_lossy().replace('\\', "/")
        );
        let _ = std::fs::write(&path, body);
        let hosts = remote_parse_config(&path.to_string_lossy());
        assert_eq!(hosts.len(), 1, "{hosts:?}");
        assert_eq!(hosts[0].name, "solo");
    }

    #[test]
    fn test_remote_discover_y_por_identidad() {
        // Espejo de TestRemoteDiscoverFillsUserAndKeyExists y las de identidad.
        let _lock = crate::tests_support::env_lock();
        let body = "Host spark\n  HostName 100.120.239.48\n  IdentityFile ~/.ssh/id_ed25519\n";
        let home = write_home(body, "");
        let _ = std::fs::write(
            std::path::Path::new(&home).join(".ssh").join("id_ed25519"),
            "clave",
        );
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("HOME", &home);
        let store = RemoteStore::new(std::path::Path::new(&home).join("remote.json"));
        let hosts = remote_discover_hosts(&store);
        assert_eq!(hosts.len(), 1, "{hosts:?}");
        let got = &hosts[0];
        assert!(!got.user.is_empty(), "el usuario se rellena");
        assert!(got.key_exists, "KeyExists con la clave en disco");
        assert_eq!(got.id, "100.120.239.48:22");

        // identidad verificada: el tailnet manda sobre el alias.
        let st = TailscaleStatus {
            installed: true,
            running: true,
            peers: vec![TailscalePeer {
                name: "estarus-control".into(),
                ip: "100.120.239.48".into(),
                os: "linux".into(),
                online: true,
                direct: true,
            }],
            ..Default::default()
        };
        let (online, known) = remote_peer_online(&st, "100.120.239.48");
        assert!(online && known);
        let verified = remote_verified_host(got.clone(), &st);
        assert_eq!(verified.remote_hostname, "estarus-control");
        // remoteHostByID por id con identidad.
        let found = remote_host_by_id(&store, "100.120.239.48:22", &st).unwrap();
        assert_eq!(found.remote_hostname, "estarus-control");
        // sin peer → alias.
        let st_empty = TailscaleStatus {
            installed: true,
            running: true,
            ..Default::default()
        };
        let alias = remote_verified_host(got.clone(), &st_empty);
        assert_eq!(alias.remote_hostname, "");
    }

    #[test]
    fn test_remote_store_manual_persists() {
        // Espejo de TestRemoteManualHostWinsAndPersists.
        let _lock = crate::tests_support::env_lock();
        let body = "Host spark\n  HostName 100.120.239.48\n  User delconfig\n";
        let home = write_home(body, "");
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("HOME", &home);
        let json = std::path::Path::new(&home).join("remote.json");
        let mut store = RemoteStore::new(&json);
        store.cfg.manual.push(RemoteHostConfig {
            id: remote_host_id("100.120.239.48", 22),
            name: "Spark prioritario".into(),
            host: "100.120.239.48".into(),
            port: 22,
            user: "delmanual".into(),
            key_path: String::new(),
        });
        store.save().unwrap();
        let hosts = remote_discover_hosts(&store);
        assert_eq!(hosts.len(), 1, "dedup por id: {hosts:?}");
        assert_eq!(hosts[0].user, "delmanual");
        assert_eq!(hosts[0].source, "manual");

        // reload: sobrevive.
        let mut store2 = RemoteStore::new(&json);
        store2.start();
        let found = remote_discover_hosts(&store2);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Spark prioritario");

        // borrar el manual → vuelve el de config.
        store2.cfg.manual.clear();
        let back = remote_discover_hosts(&store2);
        assert_eq!(back[0].user, "delconfig");
    }

    #[test]
    fn test_exec_bridge_ssh_list_y_run() {
        // ssh_list con máquinas, ssh_run con host y taller remoto.
        let authorized = vec![RemoteHost {
            id: "100.0.0.5:22".into(),
            name: "Spark".into(),
            host: "100.0.0.5".into(),
            user: "estarus".into(),
            connected: true,
            remote_os: "Linux aarch64".into(),
            ..Default::default()
        }];
        let mk = |pairs: &[(&str, &str)]| -> serde_json::Map<String, serde_json::Value> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string())))
                .collect()
        };
        let run = |_id: &str, _c: &str| RemoteCommandResult {
            stdout: "hola".into(),
            stderr: String::new(),
            exit_code: 0,
            ..Default::default()
        };
        // ssh_list
        let step = exec_bridge_tool(
            BRIDGE_TOOL_SSH_LIST,
            &mk(&[]),
            &authorized,
            None,
            &run,
            None,
        );
        assert!(step.content.contains("Spark"), "{}", step.content);
        assert!(step.content.contains("estarus@100.0.0.5"));
        // ssh_run sin host (una sola máquina)
        let step = exec_bridge_tool(
            BRIDGE_TOOL_SSH_RUN,
            &mk(&[("command", "echo hola")]),
            &authorized,
            None,
            &run,
            None,
        );
        assert!(
            step.content.contains("[Spark] $ echo hola"),
            "{}",
            step.content
        );
        assert!(step.content.contains("hola"));
        // ssh_run sin comando
        let step = exec_bridge_tool(
            BRIDGE_TOOL_SSH_RUN,
            &mk(&[("command", "   ")]),
            &authorized,
            None,
            &run,
            None,
        );
        assert!(
            step.content.contains("Falta el comando"),
            "{}",
            step.content
        );
        // sin máquinas autorizadas
        let step = exec_bridge_tool(BRIDGE_TOOL_SSH_LIST, &mk(&[]), &[], None, &run, None);
        assert!(
            step.content.contains("No hay máquinas autorizadas"),
            "{}",
            step.content
        );
    }

    #[test]
    fn test_exec_bridge_ssh_run_taller_remoto_con_cd() {
        // El taller remoto mete el cd delante y usa el id de la máquina.
        let host = RemoteHost {
            id: "100.0.0.5:22".into(),
            name: "Spark".into(),
            host: "100.0.0.5".into(),
            user: "estarus".into(),
            ..Default::default()
        };
        let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let cap = captured.clone();
        let run = move |_id: &str, c: &str| {
            *cap.lock().unwrap() = c.to_string();
            RemoteCommandResult {
                stdout: "ok".into(),
                stderr: "warn".into(),
                exit_code: 0,
                ..Default::default()
            }
        };
        let mk: serde_json::Map<String, serde_json::Value> = [("command", "ls")]
            .iter()
            .map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string())))
            .collect();
        let step = exec_bridge_tool(
            BRIDGE_TOOL_SSH_RUN,
            &mk,
            std::slice::from_ref(&host),
            None,
            &run,
            Some((&host, "/home/estarus/taller")),
        );
        // El cd va con la ruta protegida.
        let got = captured.lock().unwrap().clone();
        assert!(got.starts_with("cd '/home/estarus/taller' && ls"), "{got}");
        assert!(step.content.contains("ok\nwarn"), "{}", step.content);
        assert!(step.content.contains("[Spark /home/estarus/taller] $ ls"));
    }
}
