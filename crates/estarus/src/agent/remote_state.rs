//! La vista de conexiones para la UI: estado de equipos, Tailscale y el
//! taller remoto, port de la API de `remote_ssh.go` y `remote_workshop.go`.
//! El transporte es el `ssh` del sistema (BatchMode, F8-IVd) — el cliente
//! nativo con TOFU de huellas del Go llega con la fase del motor SSH.

use std::net::TcpStream;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::bridge::{
    remote_config_path, remote_discover_hosts, remote_file_exists, remote_known_hosts_path,
    remote_path_cd, remote_peer_online, remote_run_command, remote_verified_host, LiveSession,
    RemoteCommandResult, RemoteHost, RemoteStore, TailscalePeer, TailscaleStatus,
};

/// El timeout de la sonda TCP (`remoteDialTimeout`).
const REMOTE_DIAL_TIMEOUT: Duration = Duration::from_secs(8);
/// El tope de entradas remotas (`remoteListLimit`).
const REMOTE_LIST_LIMIT: usize = 600;
/// El separador del ssh_target (`remoteTargetSep`).
pub const REMOTE_TARGET_SEP: &str = "::";
/// El comando de identidad del Go (`remoteInfoCommand`).
const REMOTE_INFO_COMMAND: &str =
    "echo \"$HOSTNAME\"; uname -srmo; echo \"$HOME\"; awk '{print int($1)}' /proc/uptime 2>/dev/null || echo 0";

/// El estado de conexiones que pinta el panel (`RemoteState`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteState {
    pub hosts: Vec<RemoteHost>,
    pub tailscale: TailscaleStatus,
    #[serde(rename = "ssh_client")]
    pub ssh_client: String,
    #[serde(rename = "ssh_config_path")]
    pub ssh_config_path: String,
    #[serde(rename = "known_hosts_path")]
    pub known_hosts_path: String,
    #[serde(rename = "connected_count")]
    pub connected_count: i64,
    pub message: String,
}

/// Una entrada del listado remoto (`RemoteEntry`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "is_dir")]
    pub is_dir: bool,
    pub size: i64,
    #[serde(rename = "modified_at")]
    pub modified_at: String,
}

/// El listado de una carpeta remota (`RemoteListing`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteListing {
    #[serde(rename = "host_id")]
    pub host_id: String,
    pub path: String,
    pub parent: String,
    pub exists: bool,
    pub truncated: bool,
    pub dirs: i64,
    pub files: i64,
    pub entries: Vec<RemoteEntry>,
    pub error: String,
}

/// El «git status» remoto de la pestaña Cambios (`RemoteGitStatus`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteGitStatus {
    #[serde(rename = "host_id")]
    pub host_id: String,
    pub path: String,
    #[serde(rename = "is_repo")]
    pub is_repo: bool,
    pub branch: String,
    pub entries: Vec<String>,
    pub clean: bool,
    pub error: String,
}

/// El binario `tailscale` (`tailscaleCLI`): PATH + las rutas habituales.
fn tailscale_cli() -> String {
    if which_exists("tailscale") {
        return "tailscale".to_string();
    }
    for candidate in [
        "C:\\Program Files\\Tailscale\\tailscale.exe",
        "C:\\Program Files (x86)\\Tailscale\\tailscale.exe",
    ] {
        if remote_file_exists(candidate) {
            return candidate.to_string();
        }
    }
    String::new()
}

/// `exec.LookPath` sin depender de `which` crate.
fn which_exists(bin: &str) -> bool {
    let path = std::env::var("PATH").unwrap_or_default();
    if cfg!(windows) {
        let exts: Vec<String> = std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
            .split(';')
            .map(|s| s.to_lowercase())
            .collect();
        for dir in path.split(';') {
            if dir.is_empty() {
                continue;
            }
            for ext in &exts {
                let candidate = format!("{dir}\\{bin}{ext}");
                if remote_file_exists(&candidate) {
                    return true;
                }
            }
        }
        return false;
    }
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        if remote_file_exists(&format!("{dir}/{bin}")) {
            return true;
        }
    }
    false
}

/// El documento de `tailscale status --json` (lo que se usa del schema).
#[derive(Debug, Default, Deserialize)]
struct TailscaleStatusDoc {
    #[serde(default)]
    backend_state: String,
    #[serde(default)]
    self_: Option<TailscaleSelfDoc>,
    #[serde(default)]
    peer: std::collections::HashMap<String, TailscalePeerDoc>,
}

#[derive(Debug, Default, Deserialize)]
struct TailscaleSelfDoc {
    #[serde(default, rename = "HostName")]
    host_name: String,
    #[serde(default, rename = "TailscaleIPs")]
    tailscale_ips: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct TailscalePeerDoc {
    #[serde(default, rename = "HostName")]
    host_name: String,
    #[serde(default, rename = "DNSName")]
    dns_name: String,
    #[serde(default, rename = "OS")]
    os: String,
    #[serde(default, rename = "Online")]
    online: bool,
    #[serde(default, rename = "TailscaleIPs")]
    tailscale_ips: Vec<String>,
    #[serde(default, rename = "CurAddr")]
    cur_addr: String,
}

/// `remoteTailscaleStatus`: consulta el cliente local de Tailscale.
pub fn remote_tailscale_status() -> TailscaleStatus {
    let bin = tailscale_cli();
    if bin.is_empty() {
        return TailscaleStatus {
            message: "Tailscale no está instalado en este equipo.".to_string(),
            ..Default::default()
        };
    }
    let mut cmd = std::process::Command::new(&bin);
    cmd.args(["status", "--json"]);
    super::native_tools::apply_hide_window(&mut cmd);
    let Ok(output) = cmd.output() else {
        return TailscaleStatus {
            installed: true,
            message: "Tailscale no responde.".to_string(),
            ..Default::default()
        };
    };
    if !output.status.success() && output.stdout.is_empty() {
        return TailscaleStatus {
            installed: true,
            message: "Tailscale no responde.".to_string(),
            ..Default::default()
        };
    }
    let Ok(doc) = serde_json::from_slice::<TailscaleStatusDoc>(&output.stdout) else {
        return TailscaleStatus {
            installed: true,
            message: "No se pudo leer el estado de Tailscale.".to_string(),
            ..Default::default()
        };
    };
    let mut status = TailscaleStatus {
        installed: true,
        running: doc.backend_state.eq_ignore_ascii_case("Running"),
        ..Default::default()
    };
    if let Some(self_doc) = &doc.self_ {
        status.self_name = self_doc.host_name.clone();
        if let Some(ip) = self_doc.tailscale_ips.first() {
            status.self_ip = ip.clone();
        }
    }
    for peer in doc.peer.values() {
        let mut name = peer.host_name.clone();
        if name.is_empty() {
            name = peer.dns_name.trim_end_matches('.').to_string();
            if let Some(index) = name.find('.') {
                if index > 0 {
                    name = name[..index].to_string();
                }
            }
        }
        status.peers.push(TailscalePeer {
            name,
            ip: peer.tailscale_ips.first().cloned().unwrap_or_default(),
            os: peer.os.clone(),
            online: peer.online,
            direct: !peer.cur_addr.trim().is_empty(),
        });
    }
    status
        .peers
        .sort_by_key(|p| (!p.online, p.name.to_lowercase()));
    status.message = if !status.running {
        format!(
            "Tailscale está instalado pero parado ({}). Levántalo para alcanzar el Spark.",
            doc.backend_state
        )
    } else if status.peers.is_empty() {
        "Tailnet conectado, sin otros equipos visibles.".to_string()
    } else {
        format!(
            "Tailnet conectado · {} equipo(s) visibles.",
            status.peers.len()
        )
    };
    status
}

/// `remoteSSHClientVersion`: la versión del OpenSSH del sistema, una vez.
pub fn remote_ssh_client_version() -> String {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            let mut cmd = std::process::Command::new("ssh");
            cmd.arg("-V");
            super::native_tools::apply_hide_window(&mut cmd);
            let Ok(output) = cmd.output() else {
                return String::new();
            };
            // ssh -V escribe en stderr.
            let text = String::from_utf8_lossy(&output.stderr);
            text.trim().to_string()
        })
        .clone()
}

/// `remoteProbeTCP`: cuánto tarda montar solo la conexión TCP.
pub fn remote_probe_tcp(host: &str, port: i64) -> (bool, i64) {
    use std::net::ToSocketAddrs;
    let start = std::time::Instant::now();
    let addrs = match (host, port as u16).to_socket_addrs() {
        Ok(addrs) => addrs.collect::<Vec<_>>(),
        Err(_) => return (false, 0),
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, REMOTE_DIAL_TIMEOUT).is_ok() {
            return (true, start.elapsed().as_millis() as i64);
        }
    }
    (false, 0)
}

/// `GetRemoteState`: equipos descubiertos, Tailscale y qué sesiones viven.
pub fn remote_state(store: &mut RemoteStore) -> RemoteState {
    let mut hosts = remote_discover_hosts(store);
    let tailscale = remote_tailscale_status();

    // Reconcilia la autorización con lo que existe AHORA: ids que ya no salen
    // del ssh_config fresco dejan de estar autorizados.
    let known: std::collections::HashSet<String> = hosts.iter().map(|h| h.id.clone()).collect();
    let before = store.cfg.ai_access.len();
    store.cfg.ai_access.retain(|id| known.contains(id));
    if store.cfg.ai_access.len() != before {
        let _ = store.save();
    }
    for host in hosts.iter_mut() {
        host.ai_access = store.cfg.ai_access_for(&host.id);
        if let Some(session) = store.sessions.get(&host.id) {
            host.connected = true;
            host.reachable = true;
            host.last_error.clear();
            host.last_checked_at = crate::stores::format_rfc3339(session.connected_at_ms / 1000);
        }
    }
    for host in hosts.iter_mut() {
        *host = remote_verified_host(host.clone(), &tailscale);
    }
    let mut connected: i64 = 0;
    for host in hosts.iter_mut() {
        if host.connected {
            connected += 1;
            continue;
        }
        let (online, known_peer) = remote_peer_online(&tailscale, &host.host);
        if known_peer {
            host.reachable = online;
            if online {
                host.last_error.clear();
            } else if tailscale.running {
                host.last_error = "apagado en el tailnet".to_string();
            }
        }
    }
    let message = if hosts.is_empty() {
        "No hay equipos SSH configurados. Añade uno o declara un Host en ~/.ssh/config.".to_string()
    } else if !tailscale.running {
        tailscale.message.clone()
    } else {
        format!(
            "{} equipo(s) disponibles · {} conectado(s).",
            hosts.len(),
            connected
        )
    };
    RemoteState {
        hosts,
        tailscale,
        ssh_client: remote_ssh_client_version(),
        ssh_config_path: remote_config_path(),
        known_hosts_path: remote_known_hosts_path(),
        connected_count: connected,
        message,
    }
}

/// `remoteHostByID` con el error del Go.
fn host_by_id(store: &mut RemoteStore, host_id: &str) -> Result<RemoteHost, String> {
    let target = host_id.trim();
    let status = remote_tailscale_status();
    remote_discover_hosts(store)
        .into_iter()
        .find(|h| h.id == target || h.name == target || h.host == target)
        .map(|h| remote_verified_host(h, &status))
        .ok_or_else(|| format!("equipo \"{target}\" no encontrado"))
}

/// `remoteCollectInfo` sobre el `ssh` del sistema: HOSTNAME, uname, $HOME y
/// el uptime de /proc.
fn remote_collect_info(host: &RemoteHost) -> (String, String, String, i64) {
    let result = remote_run_command(host, REMOTE_INFO_COMMAND);
    if !result.ok {
        return (String::new(), String::new(), String::new(), 0);
    }
    let flat = result.stdout.replace('\r', "");
    let lines: Vec<&str> = flat.split('\n').collect();
    let pick = |index: usize| -> String {
        lines
            .get(index)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let uptime = pick(3).parse::<i64>().unwrap_or(0);
    (pick(0), pick(1), pick(2), uptime)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// `markHostFailure`: anota por qué un equipo no conectó.
fn mark_host_failure(state: &mut RemoteState, host_id: &str, err: &str) {
    for host in state.hosts.iter_mut() {
        if host.id == host_id {
            host.last_error = err.to_string();
            host.last_checked_at = crate::stores::format_rfc3339(now_millis() / 1000);
            state.message = format!("No se pudo conectar a {}: {}", host.name, err);
            return;
        }
    }
    state.message = err.to_string();
}

/// `ConnectRemote`: llena la identidad del equipo y deja la sesión viva.
pub fn connect_remote(store: &mut RemoteStore, host_id: &str) -> Result<RemoteState, String> {
    let host = host_by_id(store, host_id)?;
    if store.sessions.contains_key(&host.id) {
        return Ok(remote_state(store));
    }
    let (hostname, os_name, home, uptime) = remote_collect_info(&host);
    if hostname.is_empty() && os_name.is_empty() {
        let err = "no hubo respuesta del equipo (¿clave de SSH autorizada?)";
        let mut state = remote_state(store);
        mark_host_failure(&mut state, &host.id, err);
        return Err(state.message);
    }
    store.sessions.insert(
        host.id.clone(),
        LiveSession {
            connected_at_ms: now_millis(),
            remote_hostname: hostname.clone(),
            remote_os: os_name.clone(),
            remote_home: home.clone(),
            uptime_seconds: uptime,
        },
    );
    let _ = store.save();
    let mut state = remote_state(store);
    for candidate in state.hosts.iter_mut() {
        if candidate.id != host.id {
            continue;
        }
        candidate.connected = true;
        candidate.reachable = true;
        candidate.remote_hostname = hostname.clone();
        candidate.remote_os = os_name.clone();
        candidate.remote_home = home.clone();
        candidate.uptime_seconds = uptime;
        candidate.last_error.clear();
        candidate.last_checked_at = crate::stores::format_rfc3339(now_millis() / 1000);
    }
    state.message = format!("Conectado a {}.", host.name);
    Ok(state)
}

/// `DisconnectRemote`.
pub fn disconnect_remote(store: &mut RemoteStore, host_id: &str) -> Result<RemoteState, String> {
    store.sessions.remove(host_id.trim());
    let _ = store.save();
    let mut state = remote_state(store);
    state.message = "Desconectado.".to_string();
    Ok(state)
}

/// `ProbeRemoteHost`: ¿responde el puerto y en cuánto?
pub fn probe_remote_host(store: &mut RemoteStore, host_id: &str) -> Result<RemoteState, String> {
    let host = host_by_id(store, host_id)?;
    let (reachable, latency) = remote_probe_tcp(&host.host, host.port);
    let mut state = remote_state(store);
    for candidate in state.hosts.iter_mut() {
        if candidate.id != host.id {
            continue;
        }
        candidate.reachable = reachable;
        candidate.latency_ms = latency;
        candidate.last_checked_at = crate::stores::format_rfc3339(now_millis() / 1000);
        if reachable {
            candidate.last_error.clear();
        } else {
            candidate.last_error = format!("puerto {} sin respuesta", host.port);
        }
    }
    state.message = if reachable {
        format!("{} responde en {} ms.", host.name, latency)
    } else {
        format!("{} no responde por el puerto {}.", host.name, host.port)
    };
    Ok(state)
}

/// `RunRemoteCommand` del panel: comando puntual sobre el `ssh` del sistema.
/// El resultado viaja siempre (el panel enseña stdout/stderr/exit); solo el
/// equipo desconocido o el comando vacío son error.
pub fn run_remote_command_ui(
    store: &mut RemoteStore,
    host_id: &str,
    command: &str,
) -> Result<RemoteCommandResult, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("el comando está vacío".to_string());
    }
    let host = host_by_id(store, host_id)?;
    Ok(remote_run_command(&host, command))
}

/// `AddRemoteHost`: guarda un equipo añadido a mano.
pub fn add_remote_host(
    store: &mut RemoteStore,
    name: &str,
    host: &str,
    user: &str,
    port: i64,
    key_path: &str,
) -> Result<RemoteState, String> {
    let host_addr = host.trim();
    if host_addr.is_empty() {
        return Err("falta la dirección o el nombre del equipo".to_string());
    }
    let port = if port <= 0 || port > 65535 { 22 } else { port };
    let name = if name.trim().is_empty() {
        host_addr
    } else {
        name.trim()
    };
    let key_path = key_path.trim();
    if !key_path.is_empty() && !remote_file_exists(key_path) {
        return Err(format!("la clave {key_path} no existe"));
    }
    let id = super::bridge::remote_host_id(host_addr, port);
    let entry = super::bridge::RemoteHostConfig {
        id: id.clone(),
        name: name.to_string(),
        host: host_addr.to_string(),
        port,
        user: user.trim().to_string(),
        key_path: key_path.to_string(),
    };
    if let Some(existing) = store.cfg.manual.iter_mut().find(|e| e.id == id) {
        *existing = entry;
    } else {
        store.cfg.manual.push(entry);
    }
    store.save().map_err(|e| e.to_string())?;
    let mut state = remote_state(store);
    state.message = format!("Equipo {name} añadido.");
    Ok(state)
}

/// `RemoveRemoteHost`: olvida un equipo manual; los del ssh_config se avisan.
pub fn remove_remote_host(store: &mut RemoteStore, host_id: &str) -> Result<RemoteState, String> {
    host_by_id(store, host_id)?;
    store.sessions.remove(host_id.trim());
    let found = store.cfg.manual.iter().position(|e| e.id == host_id.trim());
    if let Some(index) = found {
        store.cfg.manual.remove(index);
    }
    store.save().map_err(|e| e.to_string())?;
    let mut state = remote_state(store);
    if found.is_none() {
        state.message =
            "Ese equipo viene de ~/.ssh/config: quítalo de ahí para que desaparezca.".to_string();
        return Ok(state);
    }
    state.message = "Equipo olvidado.".to_string();
    Ok(state)
}

/// `SetRemoteAIAccess`: el interruptor «IA» de un equipo.
pub fn set_remote_ai_access(
    store: &mut RemoteStore,
    host_id: &str,
    enabled: bool,
) -> Result<RemoteState, String> {
    let host = host_by_id(store, host_id)?;
    store.cfg.set_ai_access(&host.id, enabled);
    store.save().map_err(|e| e.to_string())?;
    let mut state = remote_state(store);
    state.message = if enabled {
        format!("La IA puede usar {}.", host.name)
    } else {
        format!("La IA ya no puede usar {}.", host.name)
    };
    Ok(state)
}

/// `remoteJoin`: pega un nombre a la carpeta remota sin duplicar barras.
fn remote_join(dir: &str, name: &str) -> String {
    if dir == "/" {
        return format!("/{name}");
    }
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

/// `remotePosixParent`.
fn remote_posix_parent(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() {
        return String::new();
    }
    match dir.rfind('/') {
        None => String::new(),
        Some(0) => "/".to_string(),
        Some(index) => dir[..index].to_string(),
    }
}

/// `parseRemoteFindOutput`: líneas «tipo\ttamaño\tmtime\tnombre».
fn parse_remote_find_output(output: &str) -> (Vec<RemoteEntry>, String, bool) {
    let mut entries = Vec::new();
    let mut pwd = String::new();
    let mut parsed = true;
    for (index, raw) in output.replace("\r\n", "\n").split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if index == 0 {
            pwd = line.to_string();
            continue;
        }
        let fields: Vec<&str> = line.splitn(4, '\t').collect();
        // find sin -printf suelta el formato literal o líneas sin tabs.
        if fields.len() < 4 || !fields[0].contains(['d', 'f', 'l']) {
            parsed = false;
            break;
        }
        let name = fields[3];
        if name.is_empty() {
            parsed = false;
            break;
        }
        let size = fields[1].trim().parse::<i64>().unwrap_or(0);
        let mut modified = String::new();
        if !fields[2].is_empty() {
            if let Ok(seconds) = fields[2].trim().parse::<f64>() {
                if seconds > 0.0 {
                    modified = crate::stores::format_rfc3339(seconds as i64);
                }
            }
        }
        entries.push(RemoteEntry {
            name: name.to_string(),
            path: remote_join(&pwd, name),
            is_dir: fields[0] == "d",
            size,
            modified_at: modified,
        });
    }
    if pwd.is_empty() || (!parsed && !entries.is_empty()) {
        entries.clear();
    }
    (entries, pwd, parsed)
}

/// `sortRemoteEntries`: carpetas primero, alfabético.
fn sort_remote_entries(entries: Vec<RemoteEntry>) -> Vec<RemoteEntry> {
    let mut dirs: Vec<RemoteEntry> = entries.iter().filter(|e| e.is_dir).cloned().collect();
    let mut files: Vec<RemoteEntry> = entries.iter().filter(|e| !e.is_dir).cloned().collect();
    dirs.sort_by_key(|e| e.name.to_lowercase());
    files.sort_by_key(|e| e.name.to_lowercase());
    dirs.extend(files);
    dirs
}

/// `ListRemoteDir`: el panel «Archivos» remoto (find GNU + fallback POSIX).
pub fn list_remote_dir(
    store: &mut RemoteStore,
    host_id: &str,
    dir: &str,
) -> Result<RemoteListing, String> {
    let mut listing = RemoteListing {
        host_id: host_id.to_string(),
        ..Default::default()
    };
    let host = match host_by_id(store, host_id) {
        Ok(h) => h,
        Err(e) => {
            listing.error = e.clone();
            return Err(e);
        }
    };
    if !store.cfg.ai_access_for(&host.id) {
        let message = format!("{} no tiene el permiso «IA» activado.", host.name);
        listing.error = message.clone();
        return Err(message);
    }
    let mut target = dir.trim().to_string();
    if target.is_empty() {
        let home = host.remote_home.trim();
        target = if home.is_empty() {
            ".".to_string()
        } else {
            home.to_string()
        };
    }
    let quoted = remote_path_cd(&target);
    let primary = format!(
        "cd {quoted} 2>/dev/null || exit 3\npwd\nfind . -maxdepth 1 -mindepth 1 -printf '%y\\t%s\\t%T@\\t%f\\n' 2>/dev/null"
    );
    let mut result = remote_run_command(&host, &primary);
    if result.exit_code == -1 && !result.error.is_empty() && !result.ok {
        listing.error = result.error.clone();
        return Err(result.error);
    }
    let (mut entries, mut pwd, parsed) = parse_remote_find_output(&result.stdout);
    if result.exit_code == 3 {
        let message = format!("La carpeta ya no existe en {}.", host.name);
        listing.error = message.clone();
        return Err(message);
    }
    if !parsed {
        // Sin find GNU: bucle POSIX. Sin fechas (se queda en vacío).
        let fallback = format!(
            "cd {quoted} 2>/dev/null || exit 3\npwd\nfor f in * .[!.]* ..?*; do\n  [ -e \"$f\" ] || [ -L \"$f\" ] || continue\n  if [ -d \"$f\" ]; then printf 'd\\t0\\t\\t%s\\n' \"$f\"\n  elif [ -f \"$f\" ]; then s=$(wc -c <\"$f\" 2>/dev/null | tr -dc 0-9); printf 'f\\t%s\\t\\t%s\\n' \"$s\" \"$f\"\n  fi\ndone"
        );
        result = remote_run_command(&host, &fallback);
        if result.exit_code == 3 {
            let message = format!("La carpeta ya no existe en {}.", host.name);
            listing.error = message.clone();
            return Err(message);
        }
        let (e, p, _) = parse_remote_find_output(&result.stdout);
        entries = e;
        pwd = p;
    }
    listing.path = pwd;
    listing.exists = true;
    listing.parent = remote_posix_parent(&listing.path);
    for entry in &entries {
        if entry.is_dir {
            listing.dirs += 1;
        } else {
            listing.files += 1;
        }
    }
    if entries.len() > REMOTE_LIST_LIMIT {
        entries.truncate(REMOTE_LIST_LIMIT);
        listing.truncated = true;
    }
    listing.entries = sort_remote_entries(entries);
    Ok(listing)
}

/// `GetRemoteGitStatus`: el git de la carpeta remota para «Cambios».
pub fn get_remote_git_status(
    store: &mut RemoteStore,
    host_id: &str,
    dir: &str,
) -> Result<RemoteGitStatus, String> {
    let mut status = RemoteGitStatus {
        host_id: host_id.to_string(),
        clean: true,
        ..Default::default()
    };
    let host = match host_by_id(store, host_id) {
        Ok(h) => h,
        Err(e) => {
            status.error = e.clone();
            return Err(e);
        }
    };
    if !store.cfg.ai_access_for(&host.id) {
        status.error = format!("{} no tiene el permiso «IA» activado.", host.name);
        return Err(status.error);
    }
    let target = if dir.trim().is_empty() {
        ".".to_string()
    } else {
        dir.trim().to_string()
    };
    let quoted = remote_path_cd(&target);
    let command = format!(
        "cd {quoted} 2>/dev/null || exit 3\ngit rev-parse --is-inside-work-tree >/dev/null 2>&1 || exit 4\ngit rev-parse --abbrev-ref HEAD 2>/dev/null\ngit status --porcelain=v1 2>/dev/null"
    );
    let result = remote_run_command(&host, &command);
    if result.exit_code == 3 {
        status.error = format!("La carpeta no existe en {}.", host.name);
        return Err(status.error);
    }
    if result.exit_code == 4 {
        status.path = target;
        return Ok(status); // carpeta normal, sin repo: la UI lo dice con calma
    }
    for (index, raw) in result.stdout.replace("\r\n", "\n").split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if index == 0 {
            status.branch = line.to_string();
            status.is_repo = true;
            continue;
        }
        status.entries.push(line.to_string());
        status.clean = false;
    }
    status.path = target;
    Ok(status)
}

/// `encodeRemoteTarget`: `host_id::carpeta` dentro del ssh_target de la sesión.
pub fn encode_remote_target(host_id: &str, dir: &str) -> String {
    format!("{}{}{}", host_id.trim(), REMOTE_TARGET_SEP, dir.trim())
}

/// `parseRemoteTarget`.
pub fn parse_remote_target(target: &str) -> Option<(String, String)> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    let (host_id, dir) = target.split_once(REMOTE_TARGET_SEP)?;
    let host_id = host_id.trim();
    if host_id.is_empty() {
        return None;
    }
    Some((host_id.to_string(), dir.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_remote_target() {
        assert_eq!(
            parse_remote_target("host-1::/home/yo/proyecto"),
            Some(("host-1".to_string(), "/home/yo/proyecto".to_string()))
        );
        assert_eq!(parse_remote_target(""), None);
        assert_eq!(parse_remote_target("sin-separador"), None);
        assert_eq!(parse_remote_target("::/ruta"), None);
    }

    #[test]
    fn test_encode_target() {
        assert_eq!(encode_remote_target("h1", "/a/b"), "h1::/a/b");
    }

    #[test]
    fn test_remote_join_y_parent() {
        assert_eq!(remote_join("/", "x"), "/x");
        assert_eq!(remote_join("/home/yo/", "x"), "/home/yo/x");
        assert_eq!(remote_posix_parent("/home/yo"), "/home");
        assert_eq!(remote_posix_parent("/home"), "/");
        assert_eq!(remote_posix_parent("rel"), "");
    }

    #[test]
    fn test_parse_find_output() {
        let out = "/home/yo\nd\t4096\t1700000000\tcarpeta\nf\t120\t1700000001.5\tarchivo.txt\n";
        let (entries, pwd, parsed) = parse_remote_find_output(out);
        assert!(parsed);
        assert_eq!(pwd, "/home/yo");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].path, "/home/yo/carpeta");
        assert_eq!(entries[1].size, 120);
        assert!(!entries[1].modified_at.is_empty());
        // find sin -printf: el formato literal no es un listado.
        let (_, _, parsed) = parse_remote_find_output("/ruta\n%y\t%s\t%T@\t%f\n");
        assert!(!parsed);
    }

    #[test]
    fn test_sort_remote_entries() {
        let out = "/x\nf\t1\t\tb.txt\nd\t2\t\ta\nd\t3\t\tc\n";
        let (entries, _, _) = parse_remote_find_output(out);
        let sorted = sort_remote_entries(entries);
        assert!(sorted[0].is_dir);
        assert_eq!(sorted[0].name, "a");
        assert!(sorted.iter().last().unwrap().name == "b.txt");
    }

    #[test]
    fn test_probe_tcp_muerto() {
        // El puerto 1 en localhost casi seguro está cerrado: no responde.
        let (reachable, _) = remote_probe_tcp("127.0.0.1", 1);
        assert!(!reachable);
    }

    #[test]
    fn test_add_remove_host_manual() {
        let dir = std::env::temp_dir().join(format!("estarus_rs_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut store = RemoteStore::new(dir.join("remote.json"));
        store.start();
        let state = add_remote_host(&mut store, "Casa", "casa.example", "yo", 22, "").unwrap();
        assert!(state.message.contains("añadido"));
        let state = add_remote_host(&mut store, "Casa2", "casa.example", "yo", 2222, "").unwrap();
        assert!(state.message.contains("añadido"));
        assert_eq!(store.cfg.manual.len(), 2);
        let state = set_remote_ai_access(&mut store, "casa.example:22", true).unwrap();
        assert!(state.message.contains("La IA puede usar"));
        assert!(store.cfg.ai_access_for("casa.example:22"));
        let state = remove_remote_host(&mut store, "casa.example:22").unwrap();
        assert_eq!(state.message, "Equipo olvidado.");
        assert_eq!(store.cfg.manual.len(), 1);
        // Un id del ssh_config que no está en manual: el aviso del Go.
        let state = remove_remote_host(&mut store, "no-existe:22");
        assert!(state.is_err() || state.unwrap().message.contains("~/.ssh/config"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_disconnect_y_state_vacio() {
        let dir = std::env::temp_dir().join(format!("estarus_rs_test2_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut store = RemoteStore::new(dir.join("remote.json"));
        store.start();
        let state = disconnect_remote(&mut store, "x").unwrap();
        assert_eq!(state.message, "Desconectado.");
        let state = remote_state(&mut store);
        // El mensaje exacto depende del ssh_config de la máquina; lo que no
        // cambia es que sin sesiones no hay nada conectado.
        assert_eq!(state.connected_count, 0);
        assert!(state.hosts.iter().all(|h| !h.connected));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
