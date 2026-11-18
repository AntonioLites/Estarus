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
}
