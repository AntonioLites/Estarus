//! Herramientas de Git, port de `Estarus/internal/estarus/agent_git.go`.
//! Ejecutan el binario `git` real contra el repositorio de la carpeta del
//! TURNO (R35). El token de GitHub viaja por GIT_ASKPASS: nunca en la URL
//! remota ni en .git/config.

use std::path::Path;
use std::process::{Command, Stdio};

use estarus_rules::natives::{
    string_arg, NATIVE_TOOL_GIT_COMMIT, NATIVE_TOOL_GIT_DIFF, NATIVE_TOOL_GIT_STATUS,
};

// git_clone es un literal del paquete Go (agent_git.go); vive en el módulo raíz.
use super::NATIVE_TOOL_GIT_CLONE;
use estarus_rules::types::AgentToolStep;
use estarus_rules::workspace::{expand_user_path, user_desktop_dir};

use super::native_tools::tool_fail;
use super::policy::relocate_path_to_root;
use super::TurnContext;

/// `cleanGitRepoURL` (pure_bridge.go): HTTPS, SSH y «org/repo».
pub fn clean_git_repo_url(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    if raw.contains("://") || raw.starts_with("git@") {
        return raw.to_string();
    }
    format!("https://github.com/{}", raw.trim_start_matches('/'))
}

/// `repoBaseName`.
pub fn repo_base_name(repo_url: &str) -> String {
    let mut last = repo_url;
    if let Some(i) = last.rfind('/') {
        last = &last[i + 1..];
    }
    let last = last.strip_suffix(".git").unwrap_or(last);
    if last.is_empty() {
        return "repo".to_string();
    }
    last.to_string()
}

/// `gitWorkDirCtx` como función libre: la raíz del turno manda (R35), luego
/// la pista global y, si no hay nada, el escritorio.
pub fn git_work_dir(
    ctx: &TurnContext,
    args: &serde_json::Map<String, serde_json::Value>,
    default_root: &str,
) -> String {
    let mut path = match ctx.turn_root() {
        Some(root) if !root.is_empty() => relocate_path_to_root(
            &root,
            &expand_user_path(&string_arg(args, &["path", "directory", "dir", "cwd"])),
        ),
        _ => crate::stores::permission_rules::relocate_path_to_turn_root(&expand_user_path(
            &string_arg(args, &["path", "directory", "dir", "cwd"]),
        )),
    };
    if !path.is_empty() {
        if let Ok(info) = std::fs::metadata(&path) {
            if !info.is_dir() {
                path = Path::new(&path)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
        }
        return path;
    }
    if let Some(root) = ctx.turn_root() {
        let root = root.trim();
        if !root.is_empty() {
            return root.to_string();
        }
    }
    let root = default_root.trim();
    if !root.is_empty() {
        return root.to_string();
    }
    let hint = estarus_rules::workspace::get_workspace_root_hint();
    let hint = hint.trim();
    if !hint.is_empty() {
        return hint.to_string();
    }
    user_desktop_dir()
}

/// `runGit`: git acotado a 25 s, salida truncada a 8000 runes.
pub fn run_git(dir: &str, args: &[&str]) -> Result<String, String> {
    run_git_bounded(dir, "", 25, args)
}

/// `runGitWithAuth`: 300 s para las operaciones de red con token.
pub fn run_git_with_auth(dir: &str, token: &str, args: &[&str]) -> Result<String, String> {
    run_git_bounded(dir, token, 300, args)
}

/// `runGitBounded`: el proceso va sin ventana (CREATE_NO_WINDOW, la misma
/// flag de `HiddenCommand`) y el token viaja por GIT_ASKPASS.
pub fn run_git_bounded(
    dir: &str,
    token: &str,
    timeout_secs: u64,
    args: &[&str],
) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    super::native_tools::apply_hide_window(&mut cmd);
    let token = token.trim();
    let mut askpass_path: Option<std::path::PathBuf> = None;
    if !token.is_empty() {
        let askpass = std::env::temp_dir().join("estarus-git-askpass.sh");
        if std::fs::write(
            &askpass,
            "#!/bin/sh\nprintf '%s\\n' \"$ESTARUS_GIT_TOKEN\"\n",
        )
        .is_ok()
        {
            cmd.env("GIT_ASKPASS", &askpass);
            cmd.env("GIT_TERMINAL_PROMPT", "0");
            cmd.env("ESTARUS_GIT_TOKEN", token);
            askpass_path = Some(askpass);
        }
    }
    // Timeout por espera: matamos el hijo al agotar los segundos (paridad del
    // CommandContext de Go).
    let (out, err_text, timed_out) = wait_with_timeout(&mut cmd, timeout_secs);
    if let Some(path) = askpass_path {
        let _ = std::fs::remove_file(path);
    }
    if timed_out {
        return Err("git no respondió a tiempo".to_string());
    }
    let out = out.trim().to_string();
    let err_text = err_text.trim().to_string();
    if out.chars().count() > 8000 {
        let cut: String = out.chars().take(8000).collect();
        let out = format!("{cut}\u{2026}");
        return Ok(out);
    }
    if !err_text.is_empty() && out.is_empty() {
        return Err(err_text);
    }
    if out.is_empty() {
        return Ok("(sin salida)".to_string());
    }
    Ok(out)
}

/// Espera del hijo con límite (el `exec.CommandContext` de Go, en std puro).
fn wait_with_timeout(cmd: &mut Command, timeout_secs: u64) -> (String, String, bool) {
    use std::io::Read;
    let Ok(mut child) = cmd.spawn() else {
        return (String::new(), "no se pudo lanzar git".to_string(), false);
    };
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = stdout_pipe.as_mut() {
            let _ = p.read_to_string(&mut s);
        }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = stderr_pipe.as_mut() {
            let _ = p.read_to_string(&mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= std::time::Duration::from_secs(timeout_secs) {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return (String::new(), e.to_string(), false),
        }
    }
    let out = t_out.join().unwrap_or_default();
    let err = t_err.join().unwrap_or_default();
    (out, err, timed_out)
}

/// `isGitRepository`.
pub fn is_git_repository(dir: &str) -> bool {
    let dir = dir.trim();
    if dir.is_empty() {
        return false;
    }
    run_git(dir, &["rev-parse", "--is-inside-work-tree"]).is_ok()
}

/// `executeGitToolCtx` como función libre; el token llega del almacén GitHub
/// (el `githubToken()` de Go vive en el service).
#[allow(clippy::too_many_arguments)]
pub fn execute_git_tool(
    ctx: &TurnContext,
    name: &str,
    args: &serde_json::Map<String, serde_json::Value>,
    default_root: &str,
    github_token: &str,
) -> AgentToolStep {
    let dir = git_work_dir(ctx, args, default_root);
    if dir.is_empty() {
        return tool_fail(
            name,
            "No hay carpeta de trabajo. Vincula un proyecto o adjunta una carpeta.",
        );
    }
    // git_clone es el único que NO exige repositorio: su trabajo es crearlo.
    if name != NATIVE_TOOL_GIT_CLONE && !is_git_repository(&dir) {
        return tool_fail(
            name,
            &format!(
                "Esta carpeta no es un repositorio Git («{dir}»). No uses git_status ni git_diff aquí; edita el archivo directamente."
            ),
        );
    }
    match name {
        NATIVE_TOOL_GIT_STATUS => match run_git(&dir, &["status", "--short", "--branch"]) {
            Ok(out) => AgentToolStep {
                name: name.to_string(),
                title: "Estado de Git".to_string(),
                content: format!("Repositorio: {dir}\n{out}"),
                ..Default::default()
            },
            Err(e) => tool_fail(name, &e),
        },
        NATIVE_TOOL_GIT_DIFF => {
            let args_git: Vec<&str> =
                if crate::agent::native_tools::bool_arg(args, &["staged", "cached"]) {
                    vec!["diff", "--cached"]
                } else {
                    vec!["diff"]
                };
            match run_git(&dir, &args_git) {
                Ok(out) => AgentToolStep {
                    name: name.to_string(),
                    title: "Cambios de Git".to_string(),
                    content: format!("Repositorio: {dir}\n{out}"),
                    details: Some(out),
                    ..Default::default()
                },
                Err(e) => tool_fail(name, &e),
            }
        }
        NATIVE_TOOL_GIT_COMMIT => {
            let msg = string_arg(args, &["message", "msg", "commit_message"])
                .trim()
                .to_string();
            if msg.is_empty() {
                return tool_fail(name, "Falta el mensaje de commit.");
            }
            let add_args: Vec<String> = match args.get("paths").and_then(|v| v.as_array()) {
                Some(paths) if !paths.is_empty() => {
                    let mut out = vec!["add".to_string(), "--".to_string()];
                    for item in paths {
                        let s = item.as_str().unwrap_or("").trim().to_string();
                        if !s.is_empty() {
                            out.push(s);
                        }
                    }
                    out
                }
                _ => vec!["add".to_string(), "-A".to_string()],
            };
            let add_args_ref: Vec<&str> = add_args.iter().map(|s| s.as_str()).collect();
            if let Err(e) = run_git(&dir, &add_args_ref) {
                return tool_fail(name, &format!("git add: {e}"));
            }
            match run_git(&dir, &["commit", "-m", &msg]) {
                Ok(out) => AgentToolStep {
                    name: name.to_string(),
                    title: "Commit de Git".to_string(),
                    content: out,
                    ..Default::default()
                },
                Err(e) => tool_fail(name, &e),
            }
        }
        NATIVE_TOOL_GIT_CLONE => {
            let repo = clean_git_repo_url(&string_arg(args, &["repo_url", "url", "repo"]));
            if repo.is_empty() {
                return tool_fail(name, "Falta repo_url.");
            }
            if github_token.trim().is_empty() {
                return tool_fail(
                    name,
                    "Conecta GitHub primero en Ajustes → GitHub (token PAT).",
                );
            }
            let mut target = string_arg(args, &["target_dir", "dir", "dest"])
                .trim()
                .to_string();
            if target.is_empty() {
                target = format!("{}\\{}", dir, repo_base_name(&repo));
            }
            let parent = Path::new(&target)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| ".".to_string());
            match run_git_with_auth(&parent, github_token, &["clone", &repo, &target]) {
                Ok(out) => AgentToolStep {
                    name: name.to_string(),
                    title: "Clonar repositorio".to_string(),
                    content: out,
                    ..Default::default()
                },
                Err(e) => tool_fail(name, &e),
            }
        }
        "git_pull" => match run_git_with_auth(&dir, github_token, &["pull", "--ff-only"]) {
            Ok(out) => AgentToolStep {
                name: name.to_string(),
                title: "Actualizar repositorio (pull)".to_string(),
                content: out,
                ..Default::default()
            },
            Err(e) => tool_fail(name, &e),
        },
        "git_push" => match run_git_with_auth(&dir, github_token, &["push"]) {
            Ok(out) => AgentToolStep {
                name: name.to_string(),
                title: "Subir repositorio (push)".to_string(),
                content: out,
                ..Default::default()
            },
            Err(e) => tool_fail(name, &e),
        },
        _ => tool_fail(name, "Herramienta git desconocida."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_clean_git_repo_url_y_base_name() {
        assert_eq!(
            clean_git_repo_url("https://github.com/org/repo.git"),
            "https://github.com/org/repo.git"
        );
        assert_eq!(
            clean_git_repo_url("git@github.com:org/repo.git"),
            "git@github.com:org/repo.git"
        );
        assert_eq!(
            clean_git_repo_url("org/repo"),
            "https://github.com/org/repo"
        );
        assert_eq!(
            clean_git_repo_url("/org/repo"),
            "https://github.com/org/repo"
        );
        assert_eq!(clean_git_repo_url("  "), "");
        assert_eq!(repo_base_name("https://github.com/org/repo.git"), "repo");
        assert_eq!(repo_base_name("org/repo"), "repo");
        assert_eq!(repo_base_name(""), "repo");
    }

    #[test]
    fn test_git_work_dir_prioridad() {
        let dir = temp_dir("git_dir");
        let viva = std::path::Path::new(&dir).join("proyecto");
        std::fs::create_dir_all(&viva).unwrap();
        let viva = viva.to_string_lossy().to_string();
        let ctx = TurnContext::with_identity("", "").with_turn_root(&viva);
        // Sin path: la raíz del turno manda.
        assert_eq!(git_work_dir(&ctx, &serde_json::Map::new(), ""), viva);
        // Path a un fichero: su padre.
        let file = std::path::Path::new(&viva)
            .join("a.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&file, "x").unwrap();
        let mut args = serde_json::Map::new();
        args.insert("path".into(), serde_json::Value::String(file));
        assert_eq!(git_work_dir(&ctx, &args, ""), viva);
    }

    #[test]
    fn test_run_git_e_is_git_repository() {
        // git disponible y un repo real de prueba.
        let dir = temp_dir("git_repo");
        let dir_s = dir.replace('\\', "/");
        let _ = std::fs::create_dir_all(&dir_s);
        let init = run_git(&dir_s, &["init", "-q"]);
        match init {
            Ok(out) => {
                assert!(
                    out.contains("(sin salida)") || out.is_empty() || out.contains("Initialized")
                );
                assert!(is_git_repository(&dir_s));
                // status limpio funciona.
                let out = run_git(&dir_s, &["status", "--short", "--branch"]).unwrap();
                assert!(
                    out.contains("No commits yet")
                        || out.contains("main")
                        || out.contains("master")
                );
            }
            Err(e) => {
                // Entorno sin git: no es fallo del port, se salta.
                assert!(e.contains("git") || e.contains("no se pudo"), "{e}");
            }
        }
    }
}
