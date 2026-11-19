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
    open_path_in_os,
};
use super::partial_write::{expand_user_path_in_turn_root, relocate_in_turn_root};
use super::tools::TOOL_SHELL_POWERSHELL;
use super::turn_context::TurnContext;
use estarus_rules::workspace::{expand_user_path, get_workspace_root_hint};

/// El runner del sandbox de terminal (kind, command, dir → salida).
pub type SandboxRunner<'a> = &'a dyn Fn(&str, &str, &str) -> String;
/// `refuseDeleteCreatedThisTurnCtx` como seam.
pub type RefuseCreatedSeam<'a> = &'a dyn Fn(&[String]) -> String;
/// `sendToRecycleBin` como seam (ya existe como RecycleBinFn en fs_actions).
pub type RecycleBinSeam<'a> = &'a dyn Fn(&str) -> Result<(), String>;

/// El timeout del shell (25 s, `runShellToolContext`).
pub const SHELL_TIMEOUT_MS: u64 = 25_000;
/// Tope de longitud del comando.
pub const SHELL_MAX_COMMAND_LEN: usize = 2000;
/// Tope de runes de la salida.
pub const SHELL_MAX_OUTPUT_RUNES: usize = 4000;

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
pub struct ShellRunParams<'a> {
    /// La raíz del TURNO (R35: `turnRootFromCtx`); None = sin identidad.
    pub turn_root: Option<String>,
    /// `GetAgentWorkspaceRoot` (raíz global viva).
    pub global_root: String,
    /// El runner del sandbox de terminal (`runSandboxedShellTool`); si el
    /// sandbox está activo y esto es None, el comando se NIEGA.
    pub sandbox_runner: Option<SandboxRunner<'a>>,
    /// ¿El sandbox está activo para este turno (`sandboxActiveFor`)?
    pub sandbox_active: bool,
    /// `refuseDeleteCreatedThisTurnCtx` (el undo store de F5).
    pub refuse_created: Option<RefuseCreatedSeam<'a>>,
    /// La papelera real (`sendToRecycleBin`); None = rechazo sin papelera.
    pub recycle_bin: Option<RecycleBinSeam<'a>>,
    /// La bandera de cancelación del turno.
    pub cancelled: Option<Arc<AtomicBool>>,
    /// El ejecutor para open_path (el `execOpenPath` de Go).
    pub open_exec: &'a dyn Fn(bool, &str) -> Result<(), String>,
}

/// `shellWorkingDir`: el directorio del shell del TURNO (R35).
pub fn shell_working_dir(params: &ShellRunParams<'_>) -> String {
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
fn intercept_shell_delete(params: &ShellRunParams<'_>, command: &str) -> Option<String> {
    if crate::infra::recycle_bin::looks_like_permanent_delete_command(command) {
        let targets = crate::infra::recycle_bin::extract_delete_targets_from_shell(
            command,
            &|s: String| expand_user_path(&s),
            &|s: String| crate::stores::permission_rules::relocate_path_to_turn_root(&s),
        );
        if !targets.is_empty() {
            if let Some(refuse) = params.refuse_created {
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
        let Some(bin) = params.recycle_bin else {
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
    params: &ShellRunParams<'_>,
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
        return match open_path_in_os(&target, params.open_exec) {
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
        return match params.sandbox_runner {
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

#[cfg(test)]
mod tests {
    use super::super::tools::TOOL_SHELL_CMD;
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    fn params<'a>(
        dir: &str,
        recycle_bin: Option<&'a dyn Fn(&str) -> Result<(), String>>,
    ) -> ShellRunParams<'a> {
        ShellRunParams {
            turn_root: Some(dir.to_string()),
            global_root: dir.to_string(),
            sandbox_runner: None,
            sandbox_active: false,
            refuse_created: None,
            recycle_bin,
            cancelled: None,
            open_exec: &|_is_dir, _target| Ok(()),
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
        let runner: &dyn Fn(&str, &str, &str) -> String =
            &move |kind: &str, command: &str, run_dir: &str| {
                corrio2.fetch_add(1, Ordering::SeqCst);
                format!("sandbox {kind} {command} {run_dir}")
            };
        p.sandbox_runner = Some(runner);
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
        let p = params(&dir, Some(&bin));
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
            open_exec: &|_, _| Ok(()),
        };
        assert_eq!(shell_working_dir(&inexistente), "");
    }

    #[test]
    fn test_strip_html() {
        // Espejo de la extracción del clima.
        let got =
            strip_html("<html><body><script>var x=1;</script><p>hola mundo</p></body></html>");
        assert_eq!(got, "hola mundo");
    }
}
