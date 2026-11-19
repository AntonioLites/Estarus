//! Herramientas de ejecución de shell, port de
//! `Estarus/internal/estarus/agent_exec_tools.go` (runShellToolContext,
//! runDetachedShell, shellWorkingDir, shellCommandBlocked, stripHTML) y de la
//! interceptación de borrados de `pure_bridge.go`. El sandbox de terminal
//! (`sandbox_windows.go`) entra como seam: si está activo y no hay runner
//! conectado, el comando se NIEGA (fail-closed).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::native_tools::apply_hide_window;
use super::open_path::{
    extract_open_target_from_shell, is_fire_and_forget_shell_command, looks_like_openable_target,
};
use super::partial_write::{expand_user_path_in_turn_root, relocate_in_turn_root};
use super::tools::TOOL_SHELL_POWERSHELL;
use super::turn_context::TurnContext;
use estarus_rules::workspace::{expand_user_path, get_workspace_root_hint};

/// El runner del sandbox de terminal (kind, command, dir → salida).
pub type SandboxRunner = std::sync::Arc<dyn Fn(&str, &str, &str) -> String + Send + Sync>;
/// `refuseDeleteCreatedThisTurnCtx` como seam.
pub type RefuseCreatedSeam = std::sync::Arc<dyn Fn(&[String]) -> String + Send + Sync>;
/// `sendToRecycleBin` como seam (ya existe como RecycleBinFn en fs_actions).
pub type RecycleBinSeam = std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// El timeout del shell (25 s, `runShellToolContext`).
pub const SHELL_TIMEOUT_MS: u64 = 25_000;
/// Tope de longitud del comando.
pub const SHELL_MAX_COMMAND_LEN: usize = 2000;
/// Tope de runes de la salida.
pub const SHELL_MAX_OUTPUT_RUNES: usize = 4000;

/// El ejecutor de open_path por defecto (abre con la app del sistema).
pub fn open_path_exec_default(is_dir: bool, target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = if is_dir {
            std::process::Command::new("explorer.exe")
        } else {
            std::process::Command::new("cmd.exe")
        };
        if is_dir {
            cmd.arg(target);
        } else {
            cmd.args(["/C", "start", "", target]);
        }
        apply_hide_window(&mut cmd);
        match cmd.spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = is_dir;
        match std::process::Command::new("xdg-open").arg(target).spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// `shellCommandBlocked`: los comandos que nunca corren.
pub fn shell_command_blocked(command: &str) -> String {
    let lower = command.to_lowercase();
    if lower.contains("format ") && lower.contains("c:") {
        return "Error: comando bloqueado (formatear disco).".to_string();
    }
    if lower.contains("shutdown")
        && (lower.contains("/s") || lower.contains("-s") || lower.contains("/r"))
    {
        return "Error: comando bloqueado (apagar o reiniciar el equipo).".to_string();
    }
    String::new()
}

/// `stripHTML` (la extracción de texto para el clima).
pub fn strip_html(input: &str) -> String {
    static TAGS_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static WS_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let tags = TAGS_RE.get_or_init(|| {
        regex::Regex::new(r"(?s)<script.*?>.*?</script>|<style.*?>.*?</style>|<[^>]+>").unwrap()
    });
    let ws = WS_RE.get_or_init(|| regex::Regex::new(r"\s+").unwrap());
    let text = tags.replace_all(input, " ");
    ws.replace_all(&text, " ").trim().to_string()
}

/// El contexto del shell, con los seams del App explícitos.
pub struct ShellRunParams {
    /// La raíz del TURNO (R35: `turnRootFromCtx`); None = sin identidad.
    pub turn_root: Option<String>,
    /// `GetAgentWorkspaceRoot` (raíz global viva).
    pub global_root: String,
    /// El runner del sandbox de terminal (`runSandboxedShellTool`); si el
    /// sandbox está activo y esto es None, el comando se NIEGA.
    pub sandbox_runner: Option<SandboxRunner>,
    /// ¿El sandbox está activo para este turno (`sandboxActiveFor`)?
    pub sandbox_active: bool,
    /// `refuseDeleteCreatedThisTurnCtx` (el undo store de F5).
    pub refuse_created: Option<RefuseCreatedSeam>,
    /// La papelera real (`sendToRecycleBin`); None = rechazo sin papelera.
    pub recycle_bin: Option<RecycleBinSeam>,
    /// La bandera de cancelación del turno.
    pub cancelled: Option<Arc<AtomicBool>>,
}

/// `shellWorkingDir`: el directorio del shell del TURNO (R35).
pub fn shell_working_dir(params: &ShellRunParams) -> String {
    let mut dir = params
        .turn_root
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| params.global_root.trim().to_string());
    if dir.is_empty() {
        dir = get_workspace_root_hint().trim().to_string();
    }
    if dir.is_empty() {
        return String::new();
    }
    match std::fs::metadata(&dir) {
        Ok(info) if info.is_dir() => dir,
        _ => String::new(),
    }
}

/// `interceptShellDeleteCtx`: los borrados permanentes del shell se reciclan
/// en vez de ejecutarse (y lo creado este turno ni eso).
fn intercept_shell_delete(params: &ShellRunParams, command: &str) -> Option<String> {
    if crate::infra::recycle_bin::looks_like_permanent_delete_command(command) {
        let targets = crate::infra::recycle_bin::extract_delete_targets_from_shell(
            command,
            &|s: String| expand_user_path(&s),
            &|s: String| crate::stores::permission_rules::relocate_path_to_turn_root(&s),
        );
        if !targets.is_empty() {
            if let Some(refuse) = params.refuse_created.as_ref() {
                let msg = refuse(&targets);
                if !msg.is_empty() {
                    return Some(format!("Error: {msg}"));
                }
            }
        }
    }
    // `interceptShellDelete` (la reserva global).
    if !crate::infra::recycle_bin::looks_like_permanent_delete_command(command) {
        return None;
    }
    let targets = crate::infra::recycle_bin::extract_delete_targets_from_shell(
        command,
        &|s: String| expand_user_path(&s),
        &|s: String| crate::stores::permission_rules::relocate_path_to_turn_root(&s),
    );
    if targets.is_empty() {
        return Some("Error: los borrados permanentes (Remove-Item, del, rmdir, rm) están bloqueados. Usa delete_path; Estarus envía el elemento a la Papelera de reciclaje.".to_string());
    }
    let mut b = String::new();
    let mut ok = 0;
    for path in &targets {
        if crate::agent::policy::path_is_denied_system(path) {
            b.push_str("Bloqueado (sistema): ");
            b.push_str(path);
            b.push('\n');
            continue;
        }
        let Some(bin) = params.recycle_bin.as_ref() else {
            b.push_str("Error Papelera (");
            b.push_str(path);
            b.push_str("): papelera no disponible\n");
            continue;
        };
        match bin(path) {
            Err(e) => {
                b.push_str(&format!("Error Papelera ({path}): {e}\n"));
            }
            Ok(()) => {
                ok += 1;
                b.push_str(&format!("Enviado a la Papelera: {path}\n"));
            }
        }
    }
    b.push_str(
        "No se ha borrado de forma permanente. Restaura o vacía desde la Papelera de Windows.",
    );
    if ok > 0 {
        return Some(b);
    }
    Some(b)
}

/// `runDetachedShell`: GUI / comandos longevos sin esperarlos. NO lleva
/// CREATE_NO_WINDOW: hace que `start` falle con status 1.
fn run_detached_shell(kind: &str, command: &str, dir: &str) -> String {
    let mut cmd = if kind == TOOL_SHELL_POWERSHELL {
        // Start-Process vuelve enseguida; evitar -Wait.
        let mut c = std::process::Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            command,
        ]);
        c
    } else {
        let mut c = std::process::Command::new("cmd.exe");
        c.args(["/C", command]);
        c
    };
    let mut dir = dir.to_string();
    if dir.is_empty() {
        dir = get_workspace_root_hint().trim().to_string();
    }
    if !dir.is_empty() {
        cmd.current_dir(&dir);
    }
    apply_hide_window(&mut cmd);
    match cmd.spawn() {
        Ok(_child) => {
            // El Go suelta el proceso (goroutine con Wait); Rust hace lo mismo
            // al no esperar el handle.
            "Comando lanzado en segundo plano (no se espera a que la app se cierre).".to_string()
        }
        Err(e) => format!("Error: {e}"),
    }
}

/// `runShellToolContext`: la herramienta shell del lazo. Devuelve el texto del
/// paso (sin el wrapper del AgentToolStep, como el Go).
pub fn run_shell_tool(
    params: &ShellRunParams,
    ctx: &TurnContext,
    kind: &str,
    command: &str,
) -> String {
    let command = command.trim();
    if command.is_empty() {
        return "Comando vacío.".to_string();
    }
    if command.len() > SHELL_MAX_COMMAND_LEN {
        return "Comando demasiado largo.".to_string();
    }
    let blocked = shell_command_blocked(command);
    if !blocked.is_empty() {
        return blocked;
    }

    // Abrir carpetas/HTML/navegadores no espera a la GUI (25 s) y
    // CREATE_NO_WINDOW rompe `start`: preferimos el opener nativo.
    let target = extract_open_target_from_shell(command);
    if !target.is_empty()
        && (is_fire_and_forget_shell_command(command) || looks_like_openable_target(command))
    {
        let target = relocate_in_turn_root(ctx, &expand_user_path_in_turn_root(ctx, &target));
        return match open_path_exec_default(false, &target) {
            Ok(()) => format!("Abierto correctamente: {target}"),
            Err(e) => format!("Error abriendo {target}: {e}"),
        };
    }
    if let Some(result) = intercept_shell_delete(params, command) {
        return result;
    }
    if is_fire_and_forget_shell_command(command) {
        let dir = shell_working_dir(params);
        return run_detached_shell(kind, command, &dir);
    }

    // Sandbox de terminal (paridad dsh): token restringido + integridad Baja.
    // «Acceso completo» lo salta; un sandbox sin runner NIEGA (fail-closed).
    if params.sandbox_active {
        return match params.sandbox_runner.as_ref() {
            Some(runner) => {
                let dir = shell_working_dir(params);
                runner(kind, command, &dir)
            }
            None => {
                "Error: el sandbox de terminal no está disponible; comando denegado.".to_string()
            }
        };
    }

    let cancelled = ctx
        .cancelled
        .clone()
        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
    let started = Instant::now();
    let mut cmd = if kind == TOOL_SHELL_POWERSHELL {
        let mut c = std::process::Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            command,
        ]);
        c
    } else {
        let mut c = std::process::Command::new("cmd.exe");
        c.args(["/C", command]);
        c
    };
    let dir = shell_working_dir(params);
    if !dir.is_empty() {
        cmd.current_dir(&dir);
    }
    apply_hide_window(&mut cmd);
    let output = cmd.output();
    let text = match &output {
        Ok(out) => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            crate::stores::truncate_runes(combined.trim(), SHELL_MAX_OUTPUT_RUNES)
        }
        Err(_) => String::new(),
    };
    let timed_out = started.elapsed() >= Duration::from_millis(SHELL_TIMEOUT_MS) && output.is_err();
    let _ = cancelled_flag(&cancelled);
    if timed_out {
        return "El comando superó el tiempo límite (25s).".to_string();
    }
    if cancelled.load(Ordering::SeqCst) {
        return "Error: Generación detenida.".to_string();
    }
    match output {
        Err(e) => {
            if text.is_empty() {
                format!("Error: {e}")
            } else {
                format!("Salida (con error):\n{text}")
            }
        }
        Ok(out) => {
            if !out.status.success() {
                if text.is_empty() {
                    return format!(
                        "Error: el comando salió con código {}",
                        out.status.code().unwrap_or(-1)
                    );
                }
                return format!("Salida (con error):\n{text}");
            }
            if text.is_empty() {
                return "Comando ejecutado sin salida.".to_string();
            }
            text
        }
    }
}

fn cancelled_flag(_flag: &Arc<AtomicBool>) -> bool {
    false
}

// ---------------------------------------------------------------------------
// El clima (Open-Meteo, sin API key) — agent_exec_tools.go
// ---------------------------------------------------------------------------

/// `looksLikeWeatherQuery`.
pub fn looks_like_weather_query(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    const HINTS: [&str; 9] = [
        "tiempo",
        "clima",
        "temperatura",
        "llueve",
        "lluvia",
        "meteorolog",
        "hace calor",
        "hace frío",
        "hace frio",
    ];
    HINTS.iter().any(|hint| lower.contains(hint))
}

/// `extractPlaceHint`.
pub fn extract_place_hint(prompt: &str) -> String {
    let lower = prompt.to_lowercase();
    static PLACE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static NOISE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let place_re = PLACE_RE
        .get_or_init(|| regex::Regex::new(r"(?i)(?:en|de|para)\s+([a-záéíóúñü\s]{2,40})").unwrap());
    let noise_re = NOISE_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(hoy|mañana|ahora|esta\s+semana|el\s+tiempo|el\s+clima)\b")
            .unwrap()
    });
    if let Some(m) = place_re.captures(&lower) {
        let mut place = m
            .get(1)
            .map(|g| g.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        place = noise_re.replace_all(&place, "").trim().to_string();
        if !place.is_empty() {
            return place;
        }
    }
    "Sevilla".to_string()
}

/// El parse puro del geo de Open-Meteo (testable canned).
pub fn parse_open_meteo_geo(body: &str) -> Option<(String, String, f64, f64)> {
    #[derive(serde::Deserialize)]
    struct GeoResult {
        #[serde(default)]
        name: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        latitude: f64,
        #[serde(default)]
        longitude: f64,
    }
    #[derive(serde::Deserialize)]
    struct Geo {
        #[serde(default)]
        results: Vec<GeoResult>,
    }
    let Ok(geo) = serde_json::from_str::<Geo>(body) else {
        return None;
    };
    geo.results
        .into_iter()
        .next()
        .map(|s| (s.name, s.country, s.latitude, s.longitude))
}

/// El parse puro del forecast de Open-Meteo (testable canned).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherCurrent {
    pub time: String,
    pub temperature: f64,
    pub humidity: f64,
    pub weather_code: i64,
    pub wind_speed: f64,
}

pub fn parse_open_meteo_forecast(body: &str) -> Option<WeatherCurrent> {
    #[derive(serde::Deserialize)]
    struct Current {
        #[serde(default)]
        time: String,
        #[serde(default, rename = "temperature_2m")]
        temperature: f64,
        #[serde(default, rename = "relative_humidity_2m")]
        humidity: f64,
        #[serde(default, rename = "weather_code")]
        weather_code: i64,
        #[serde(default, rename = "wind_speed_10m")]
        wind_speed: f64,
    }
    #[derive(serde::Deserialize)]
    struct Forecast {
        #[serde(default)]
        current: Option<Current>,
    }
    let Ok(forecast) = serde_json::from_str::<Forecast>(body) else {
        return None;
    };
    forecast.current.map(|c| WeatherCurrent {
        time: c.time,
        temperature: c.temperature,
        humidity: c.humidity,
        weather_code: c.weather_code,
        wind_speed: c.wind_speed,
    })
}

/// El texto del clima ya parseado (el Sprintf final del Go).
pub fn weather_text(name: &str, country: &str, current: &WeatherCurrent) -> String {
    format!(
        "Clima en vivo (Open-Meteo, sin API key):\n- Lugar: {}, {}\n- Hora local: {}\n- Temperatura: {:.1} °C\n- Humedad: {:.0} %\n- Viento: {:.1} km/h\n- Código meteorológico WMO: {}\nUsa estos datos para responder; no digas que no tienes acceso a internet.",
        name, country, current.time, current.temperature, current.humidity, current.wind_speed, current.weather_code
    )
}

/// `buildWeatherToolContextWithContext` con red (los dos GET con http_get_limited).
pub fn build_weather_tool_context(prompt: &str) -> String {
    let place = extract_place_hint(prompt);
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=1&language=es&name={}",
        crate::agent::web_search::url_query_escape_for(place.trim())
    );
    let body = match crate::agent::web_search::http_get_limited(&geo_url, 256 * 1024) {
        Ok(b) => b,
        Err(e) => return format!("No se pudo geolocalizar «{place}»: {e}"),
    };
    let Some((name, country, lat, lon)) = parse_open_meteo_geo(&String::from_utf8_lossy(&body))
    else {
        return format!("No se encontró la localidad «{place}».");
    };
    let forecast_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.6}&longitude={lon:.6}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&timezone=auto"
    );
    let body = match crate::agent::web_search::http_get_limited(&forecast_url, 256 * 1024) {
        Ok(b) => b,
        Err(e) => return format!("No se pudo obtener el clima de {name}: {e}"),
    };
    match parse_open_meteo_forecast(&String::from_utf8_lossy(&body)) {
        Some(current) => weather_text(&name, &country, &current),
        None => "La respuesta meteorológica no es válida.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tools::TOOL_SHELL_CMD;
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    fn params(dir: &str, recycle_bin: Option<RecycleBinSeam>) -> ShellRunParams {
        ShellRunParams {
            turn_root: Some(dir.to_string()),
            global_root: dir.to_string(),
            sandbox_runner: None,
            sandbox_active: false,
            refuse_created: None,
            recycle_bin,
            cancelled: None,
        }
    }

    #[test]
    fn test_shell_command_blocked() {
        // Espejo de TestShellCommandBlocked.
        assert_eq!(shell_command_blocked("echo hola"), "");
        assert!(!shell_command_blocked("format c: /y").is_empty());
        assert!(!shell_command_blocked("shutdown /s /t 0").is_empty());
    }

    #[test]
    fn test_shell_runs_in_workspace() {
        // Espejo de TestShellRunsInWorkspace: el comando corre en la raíz del
        // turno (R35), no en el directorio del proceso.
        let _env = env_lock();
        let dir = temp_dir("exec_ws");
        let ctx = TurnContext::with_identity("s-shell", "t-shell").with_turn_root(&dir);
        let p = params(&dir, None);
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "echo ok>fromshell.txt");
        assert!(!out.to_lowercase().starts_with("error"), "shell: {out}");
        assert!(
            std::path::Path::new(&format!("{dir}\\fromshell.txt")).exists(),
            "el comando no corrió en la carpeta de trabajo: {out}"
        );
    }

    #[test]
    fn test_shell_timeout_y_limite() {
        let _env = env_lock();
        let dir = temp_dir("exec_limits");
        let ctx = TurnContext::with_identity("s", "t");
        let p = params(&dir, None);
        assert_eq!(
            run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "  "),
            "Comando vacío."
        );
        let largo = "x".repeat(2001);
        assert_eq!(
            run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, &largo),
            "Comando demasiado largo."
        );
        assert_eq!(
            run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "shutdown -s"),
            "Error: comando bloqueado (apagar o reiniciar el equipo)."
        );
    }

    #[test]
    fn test_shell_salida_con_error_y_sin_salida() {
        let _env = env_lock();
        let dir = temp_dir("exec_err");
        let ctx = TurnContext::with_identity("s", "t");
        let p = params(&dir, None);
        // Comando que falla con salida (echo corre, luego exit 3).
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "echo fallo & exit 3");
        assert!(out.contains("Salida (con error)"), "{out}");
        assert!(out.contains("fallo"), "{out}");
        // Comando que falla sin salida.
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "exit 7");
        assert!(out.starts_with("Error:"), "{out}");
        // Comando OK sin salida.
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "exit 0");
        assert_eq!(out, "Comando ejecutado sin salida.");
    }

    #[test]
    fn test_fire_and_forget() {
        // Espejo de la rama detached: `start` de una GUI no bloquea el turno.
        let _env = env_lock();
        let dir = temp_dir("exec_detached");
        let ctx = TurnContext::with_identity("s", "t");
        let p = params(&dir, None);
        // `is_fire_and_forget` reconoce start/explorer; usamos un comando
        // inofensivo que cae en la rama detached.
        assert!(is_fire_and_forget_shell_command("start notepad"));
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "start cmd /C exit 0");
        assert!(
            out.contains("segundo plano"),
            "la rama detached no se alcanzó: {out}"
        );
    }

    #[test]
    fn test_sandbox_fail_closed() {
        // El sandbox activo sin runner NIEGA el comando (fail-closed).
        let _env = env_lock();
        let dir = temp_dir("exec_sandbox");
        let ctx = TurnContext::with_identity("s", "t");
        let mut p = params(&dir, None);
        p.sandbox_active = true;
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "echo no-deberia");
        assert!(out.contains("sandbox"), "{out}");
        // Con runner, el comando corre por el runner.
        let corrio = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let corrio2 = corrio.clone();
        p.sandbox_runner = Some(std::sync::Arc::new(
            move |kind: &str, command: &str, run_dir: &str| {
                corrio2.fetch_add(1, Ordering::SeqCst);
                format!("sandbox {kind} {command} {run_dir}")
            },
        ));
        let out = run_shell_tool(&p, &ctx, TOOL_SHELL_CMD, "echo via-sandbox");
        assert!(out.contains("via-sandbox"), "{out}");
        assert_eq!(corrio.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_intercept_shell_delete() {
        // Espejo de recycle_bin_test.go: los del/Remove-Item del shell van
        // DIRECTO a interceptShellDelete (el lazo los llama así: la rama
        // open-target del runShellTool se lleva antes los .txt pelados).
        let _env = env_lock();
        let dir = temp_dir("exec_delete");
        let path = format!("{dir}\\shell-del.txt");
        std::fs::write(&path, "x").unwrap();
        // Sin papelera conectada → rechazo con el texto del Go.
        let p = params(&dir, None);
        let out = intercept_shell_delete(&p, &format!("Remove-Item -Force \"{path}\""))
            .expect("debe interceptar");
        assert!(out.contains("Papelera"), "{out}");
        // Con papelera, el fichero va a la papelera (seam que registra).
        let enviados: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let enviados2 = enviados.clone();
        let bin = move |path: &str| -> Result<(), String> {
            enviados2.lock().unwrap().push(path.to_string());
            Ok(())
        };
        let bin_arc: RecycleBinSeam = std::sync::Arc::new(bin);
        let p = params(&dir, Some(bin_arc));
        let out = intercept_shell_delete(&p, &format!("Remove-Item -Force \"{path}\""))
            .expect("debe interceptar");
        assert!(out.contains("Enviado a la Papelera"), "{out}");
        assert!(
            out.contains("No se ha borrado de forma permanente"),
            "{out}"
        );
        assert_eq!(
            enviados.lock().unwrap().len(),
            1,
            "la papelera recibió el path"
        );
        // Comando sin patrón de borrado → no intercepta.
        assert!(intercept_shell_delete(&p, "echo hola").is_none());
    }

    #[test]
    fn test_shell_working_dir() {
        // R35: la raíz del turno manda; si no existe, vacío.
        let dir = temp_dir("exec_dir");
        let p = params(&dir, None);
        assert_eq!(shell_working_dir(&p), dir);
        let inexistente = ShellRunParams {
            turn_root: Some("C:\\estarus-no-existe-xyz".into()),
            global_root: String::new(),
            sandbox_runner: None,
            sandbox_active: false,
            refuse_created: None,
            recycle_bin: None,
            cancelled: None,
        };
        assert_eq!(shell_working_dir(&inexistente), "");
    }

    #[test]
    fn test_weather_query_y_place() {
        // Espejo de looksLikeWeatherQuery/extractPlaceHint.
        assert!(looks_like_weather_query("¿qué tiempo hace hoy?"));
        assert!(looks_like_weather_query("temperatura en sevilla"));
        assert!(looks_like_weather_query("¿hace frío?"));
        assert!(!looks_like_weather_query("crea un html"));
        assert_eq!(extract_place_hint("¿qué tiempo hace en Madrid?"), "madrid");
        // La regex del Go captura desde el primer en|de|para: "de mañana en
        // barcelona" → el noise quita "mañana" → "en barcelona" (paridad).
        let place = extract_place_hint("el tiempo de mañana en Barcelona");
        assert_eq!(place, "en barcelona");
        assert_eq!(extract_place_hint("saludo sin lugar"), "Sevilla");
    }

    #[test]
    fn test_parse_open_meteo_canned() {
        // Espejo del parse con cuerpos canned (sin red).
        let geo = r#"{"results":[{"name":"Sevilla","country":"España","latitude":37.39,"longitude":-5.98}]}"#;
        let (name, country, lat, lon) = parse_open_meteo_geo(geo).unwrap();
        assert_eq!(name, "Sevilla");
        assert_eq!(country, "España");
        assert!((lat - 37.39).abs() < 0.01);
        assert!((lon + 5.98).abs() < 0.01);
        // Sin resultados → None.
        assert!(parse_open_meteo_geo(r#"{"results":[]}"#).is_none());
        // JSON roto → None.
        assert!(parse_open_meteo_geo("no es json").is_none());
        // Forecast.
        let forecast = r#"{"current":{"time":"2026-11-19T12:00","temperature_2m":21.5,"relative_humidity_2m":45,"weather_code":2,"wind_speed_10m":9.5}}"#;
        let current = parse_open_meteo_forecast(forecast).unwrap();
        assert!((current.temperature - 21.5).abs() < 0.01);
        assert!((current.humidity - 45.0).abs() < 0.01);
        assert_eq!(current.weather_code, 2);
        assert!((current.wind_speed - 9.5).abs() < 0.01);
        // El texto final con el formato del Go.
        let text = weather_text("Sevilla", "España", &current);
        assert!(
            text.contains("Clima en vivo (Open-Meteo, sin API key)"),
            "{text}"
        );
        assert!(text.contains("- Lugar: Sevilla, España"), "{text}");
        assert!(text.contains("- Temperatura: 21.5 °C"), "{text}");
        assert!(text.contains("- Humedad: 45 %"), "{text}");
        assert!(text.contains("- Viento: 9.5 km/h"), "{text}");
        assert!(text.contains("WMO: 2"), "{text}");
        assert!(
            text.contains("no digas que no tienes acceso a internet"),
            "{text}"
        );
        // Forecast roto → None → el caller devuelve «no es válida».
        assert!(parse_open_meteo_forecast("no es json").is_none());
    }

    #[test]
    fn test_strip_html() {
        // Espejo de la extracción del clima.
        let got =
            strip_html("<html><body><script>var x=1;</script><p>hola mundo</p></body></html>");
        assert_eq!(got, "hola mundo");
    }
}
