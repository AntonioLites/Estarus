//! Sandbox de la terminal del agente, port 1:1 de `sandbox_windows.go`: token
//! RESTRINGIDO derivado del proceso (DISABLE_MAX_PRIVILEGE + SIDs al mínimo),
//! etiqueta de integridad BAJA (Windows niega escribir fuera por la política de
//! integridad obligatoria), y redirección de cachés (npm/pip/cargo/go/TMP) a una
//! subcarpeta del proyecto que hereda la etiqueta Baja. Fail-closed: si el token
//! o `icacls` fallan, el comando se NIEGA.

use std::collections::HashMap;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, FALSE, HANDLE, HANDLE_FLAG_INHERIT, PSID,
    TRUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, CreateWellKnownSid, GetTokenInformation, SetTokenInformation,
    TokenIntegrityLevel, TokenUser, WinBuiltinUsersSid, WinLowLabelSid, WinWorldSid,
    DISABLE_MAX_PRIVILEGE, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::ReadFile;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken, TerminateProcess,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOW,
};

// ---------------------------------------------------------------------------
// Constantes (sandbox_windows.go const block)
// ---------------------------------------------------------------------------

const SANDBOX_OUTPUT_MAX_RUNES: usize = 4000;
const SANDBOX_COMMAND_MAX_RUNES: usize = 2000;
/// 25 s, `sandboxTimeout`.
const SANDBOX_TIMEOUT_MS: u32 = 25_000;

/// Etiqueta ya aplicada por raíz (`sandboxLabelCache`).
static LABEL_CACHE: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// Interruptor de Ajustes (`sandboxEnabled` / Get/SetSandboxState)
// ---------------------------------------------------------------------------

fn sandbox_config_path() -> String {
    let base = crate::stores::user_config_dir();
    base.join("Estarus")
        .join("sandbox.json")
        .to_string_lossy()
        .to_string()
}

/// `sandboxEnabled`: por defecto ACTIVO; `ESTARUS_SANDBOX=off` lo apaga.
pub fn sandbox_enabled() -> bool {
    if let Ok(raw) = std::env::var("ESTARUS_SANDBOX") {
        let v = raw.trim().to_lowercase();
        if !v.is_empty() {
            return !(v == "0" || v == "off" || v == "false" || v == "no");
        }
    }
    let path = sandbox_config_path();
    match std::fs::read_to_string(&path) {
        Ok(payload) => serde_json::from_str::<SandboxConfig>(&payload)
            .map(|c| c.enabled)
            .unwrap_or(true),
        Err(_) => true,
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct SandboxConfig {
    #[serde(default)]
    enabled: bool,
}

/// `GetSandboxState`.
pub fn get_sandbox_state() -> bool {
    sandbox_enabled()
}

/// `SetSandboxState`.
pub fn set_sandbox_state(enabled: bool) -> Result<(), String> {
    let path = sandbox_config_path();
    let dir = std::path::Path::new(&path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let payload = serde_json::to_string_pretty(&SandboxConfig { enabled })
        .map_err(|e| format!("no se pudo guardar el ajuste del sandbox: {e}"))?;
    if std::fs::create_dir_all(&dir).is_err() {
        return Err("no se pudo resolver la carpeta de configuración".to_string());
    }
    std::fs::write(&path, payload)
        .map_err(|_| "no se pudo guardar el ajuste del sandbox".to_string())
}

/// `sandboxActiveFor`: manda en ask/project; el resto (autónomo, sin turno) no.
pub fn sandbox_active_for(permission: &str) -> bool {
    match permission {
        "ask" | "project" => sandbox_enabled(),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Etiqueta de integridad Baja de la carpeta de trabajo
// ---------------------------------------------------------------------------

/// `ensureWorkspaceLowLabel`: marca la raíz con integridad Baja (icacls + herencia).
pub(crate) fn ensure_workspace_low_label(root: &str) -> Result<(), String> {
    let root = root.trim();
    if root.is_empty() {
        return Err("sin carpeta de trabajo".to_string());
    }
    if let Some(guard) = LABEL_CACHE.lock().ok().filter(|g| g.is_some()) {
        if let Some(cache) = guard.as_ref() {
            if cache.get(root).copied().unwrap_or(false) {
                return Ok(());
            }
        }
    }
    let meta =
        std::fs::metadata(root).map_err(|_| "la carpeta de trabajo no existe".to_string())?;
    if !meta.is_dir() {
        return Err("la carpeta de trabajo no existe".to_string());
    }
    // (CI)(OI) = contenedores y objetos heredan; L = integridad baja.
    let mut cmd = std::process::Command::new("icacls.exe");
    cmd.args([root, "/setintegritylevel", "(CI)(OI)L"]);
    super::native_tools::apply_hide_window(&mut cmd);
    match cmd.output() {
        Ok(out) => {
            let combined = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !out.status.success() {
                return Err(format!(
                    "icacls: {}: {combined}",
                    out.status.code().unwrap_or(-1)
                ));
            }
            let mut cache = LABEL_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let map = cache.get_or_insert_with(HashMap::new);
            map.insert(root.to_string(), true);
            Ok(())
        }
        Err(e) => Err(format!("icacls: {e}")),
    }
}

// ---------------------------------------------------------------------------
// Token restringido (CreateRestrictedToken + integridad Baja)
// ---------------------------------------------------------------------------

/// `buildSandboxToken`: privilegios al mínimo + restricción a [usuario, Everyone,
/// Users] + integridad Baja. Devuelve el HANDLE del token restringido.
fn build_sandbox_token() -> Result<HANDLE, String> {
    // 1) Token del proceso.
    let mut current: HANDLE = 0;
    let access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY;
    if unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut current) } == FALSE {
        return Err(format!("OpenProcessToken: {}", unsafe { GetLastError() }));
    }

    // 2) SID del usuario del token (GetTokenInformation TokenUser); el búfer ha
    //    de vivir mientras se use el PSID.
    let mut tu_len: u32 = 0;
    let tu_buf: Vec<u8>;
    let user_sid: PSID;
    unsafe {
        if GetTokenInformation(current, TokenUser, std::ptr::null_mut(), 0, &mut tu_len) == FALSE {
            CloseHandle(current);
            return Err(format!("GetTokenInformation(size): {}", GetLastError()));
        }
        let mut b = vec![0u8; tu_len as usize];
        if GetTokenInformation(
            current,
            TokenUser,
            b.as_mut_ptr() as *mut _,
            tu_len,
            &mut tu_len,
        ) == FALSE
        {
            CloseHandle(current);
            return Err(format!("GetTokenInformation: {}", GetLastError()));
        }
        let tu = *(b.as_ptr() as *const TOKEN_USER);
        user_sid = tu.User.Sid;
        tu_buf = b;
    }
    let _ = &tu_buf; // mantiene el búfer vivo hasta aquí

    // 3) SIDs conocidos (Everyone, Users) + Baja (para la etiqueta).
    let (everyone_buf, everyone) = well_known_sid(WinWorldSid)?;
    let (users_buf, users) = well_known_sid(WinBuiltinUsersSid)?;
    let (low_buf, low) = well_known_sid(WinLowLabelSid)?;

    let restrict = [
        SID_AND_ATTRIBUTES {
            Sid: user_sid,
            Attributes: 0,
        },
        SID_AND_ATTRIBUTES {
            Sid: everyone,
            Attributes: 0,
        },
        SID_AND_ATTRIBUTES {
            Sid: users,
            Attributes: 0,
        },
    ];

    let mut restricted: HANDLE = 0;
    let ok = unsafe {
        CreateRestrictedToken(
            current,
            DISABLE_MAX_PRIVILEGE,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            3,
            restrict.as_ptr(),
            &mut restricted,
        )
    };
    unsafe {
        CloseHandle(current);
    }
    if ok == FALSE {
        return Err(format!("CreateRestrictedToken: {}", unsafe {
            GetLastError()
        }));
    }

    // 4) Integridad Baja (sin ella el token restringido escribiría en todo).
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: low,
            Attributes: 0,
        },
    };
    let ok = unsafe {
        SetTokenInformation(
            restricted,
            TokenIntegrityLevel,
            &label as *const _ as *const _,
            std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32,
        )
    };
    // Los búferes de los SIDs ya no se necesitan.
    let _ = (&tu_buf, &everyone_buf, &users_buf, &low_buf);
    if ok == FALSE {
        unsafe {
            CloseHandle(restricted);
        }
        return Err(format!("SetTokenInformation(integrity): {}", unsafe {
            GetLastError()
        }));
    }
    Ok(restricted)
}

/// Búfer + PSID de un SID conocido (el búfer ha de vivir mientras el PSID se usa).
fn well_known_sid(kind: i32) -> Result<(Vec<u8>, PSID), String> {
    let mut len: u32 = 0;
    unsafe {
        if CreateWellKnownSid(kind, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) == FALSE {
            return Err(format!("CreateWellKnownSid(size): {}", GetLastError()));
        }
        let mut buf: Vec<u8> = vec![0u8; len as usize];
        let psid = buf.as_mut_ptr() as PSID;
        if CreateWellKnownSid(kind, std::ptr::null_mut(), psid, &mut len) == FALSE {
            return Err(format!("CreateWellKnownSid: {}", GetLastError()));
        }
        Ok((buf, psid))
    }
}

// ---------------------------------------------------------------------------
// Entorno Unicode redirigido
// ---------------------------------------------------------------------------

fn sandbox_env_redirections(base: &mut HashMap<String, String>, root: &str, sub: &str) {
    let sandbox_home = std::path::Path::new(root).join(sub);
    let tmp = sandbox_home.join("tmp");
    let caches: [(&str, std::path::PathBuf); 12] = [
        ("TMP", tmp.clone()),
        ("TEMP", tmp.clone()),
        ("TMPDIR", tmp.clone()),
        ("npm_config_cache", sandbox_home.join("npm-cache")),
        ("PIP_CACHE_DIR", sandbox_home.join("pip-cache")),
        ("GOCACHE", sandbox_home.join("go-build")),
        ("GOENV", sandbox_home.join("go").join("env")),
        ("GOPATH", sandbox_home.join("go")),
        ("GOTMPDIR", tmp.clone()),
        (
            "GOMODCACHE",
            sandbox_home.join("go").join("pkg").join("mod"),
        ),
        ("CARGO_HOME", sandbox_home.join("cargo")),
        ("XDG_CACHE_HOME", sandbox_home.join("cache")),
    ];
    let extra = [
        ("HF_HOME", sandbox_home.join("huggingface")),
        ("MPLCONFIGDIR", sandbox_home.join("mpl")),
    ];
    for (k, v) in caches.iter().chain(extra.iter()) {
        let s = v.to_string_lossy().to_string();
        base.insert((*k).to_string(), s.clone());
        let _ = std::fs::create_dir_all(&s);
    }
}

fn current_env_map() -> HashMap<String, String> {
    let mut env = HashMap::new();
    for (k, v) in std::env::vars() {
        env.insert(k, v);
    }
    env
}

/// `buildUnicodeEnvBlock`: entradas `key=value\0` ordenadas + doble cero final.
fn build_unicode_env_block(env: &HashMap<String, String>) -> Vec<u16> {
    let mut keys: Vec<&String> = env.keys().collect();
    keys.sort();
    let mut block: Vec<u16> = Vec::new();
    for k in keys {
        let entry = format!("{k}={}\0", env[k]);
        block.extend(entry.encode_utf16());
    }
    block.push(0);
    block
}

// ---------------------------------------------------------------------------
// Ejecución sandboxeada
// ---------------------------------------------------------------------------

/// `sandboxCmdline`: la línea del hijo según el shell.
fn sandbox_cmdline(kind: &str, command: &str) -> String {
    if kind == crate::agent::tools::TOOL_SHELL_POWERSHELL {
        format!(
            "\"powershell.exe\" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command {}",
            escape_arg(command)
        )
    } else {
        format!("\"cmd.exe\" /C {}", escape_arg(command))
    }
}

/// `syscall.EscapeArg` del Go (Windows CommandLineToArgvW): una corrida de N
/// barras seguida de `"` → 2N+1 barras + `"`; seguida de otro carácter → N barras
/// + el carácter; barras finales → 2N. Todo entrecomillado.
fn escape_arg(s: &str) -> String {
    if s.is_empty() {
        return "\"\"".to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut i = 0usize;
    while i < chars.len() {
        let mut bs = 0usize;
        while i < chars.len() && chars[i] == '\\' {
            bs += 1;
            i += 1;
        }
        if i < chars.len() {
            if chars[i] == '"' {
                for _ in 0..(2 * bs + 1) {
                    out.push('\\');
                }
                out.push('"');
            } else {
                for _ in 0..bs {
                    out.push('\\');
                }
                out.push(chars[i]);
            }
            i += 1;
        } else {
            // Barras finales: se doblan.
            for _ in 0..(2 * bs) {
                out.push('\\');
            }
        }
    }
    out.push('"');
    out
}

/// `runSandboxedCommand` (con timeout de 25 s como el Go).
fn run_sandboxed_command(kind: &str, command: &str, work_dir: &str) -> Result<String, String> {
    if command.chars().count() > SANDBOX_COMMAND_MAX_RUNES {
        return Ok("Comando demasiado largo.".to_string());
    }
    let token = build_sandbox_token()?;

    let mut env = current_env_map();
    sandbox_env_redirections(&mut env, work_dir, ".estarus");

    let cmdline16 = to_utf16_ptr(&sandbox_cmdline(kind, command));
    let dir16 = to_utf16_ptr(work_dir);
    let env_block = build_unicode_env_block(&env);

    // Pipes heredables.
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: TRUE,
    };
    let mut stdout_r: HANDLE = 0;
    let mut stdout_w: HANDLE = 0;
    let mut stdin_r: HANDLE = 0;
    let mut stdin_w: HANDLE = 0;
    if unsafe { CreatePipe(&mut stdout_r, &mut stdout_w, &sa, 0) } == FALSE {
        unsafe { CloseHandle(token) };
        return Err(format!("pipe stdout: {}", unsafe { GetLastError() }));
    }
    if unsafe { CreatePipe(&mut stdin_r, &mut stdin_w, &sa, 0) } == FALSE {
        unsafe {
            CloseHandle(stdout_r);
            CloseHandle(stdout_w);
            CloseHandle(token);
        }
        return Err(format!("pipe stdin: {}", unsafe { GetLastError() }));
    }
    unsafe {
        SetHandleInformation(stdout_w, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        SetHandleInformation(stdin_r, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    }

    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpReserved: std::ptr::null_mut(),
        lpDesktop: std::ptr::null_mut(),
        lpTitle: std::ptr::null_mut(),
        dwX: 0,
        dwY: 0,
        dwXSize: 0,
        dwYSize: 0,
        dwXCountChars: 0,
        dwYCountChars: 0,
        dwFillAttribute: 0,
        dwFlags: STARTF_USESTDHANDLES,
        wShowWindow: 0,
        cbReserved2: 0,
        lpReserved2: std::ptr::null_mut(),
        hStdInput: stdin_r,
        hStdOutput: stdout_w,
        hStdError: stdout_w,
    };
    let mut pi = PROCESS_INFORMATION {
        hProcess: 0,
        hThread: 0,
        dwProcessId: 0,
        dwThreadId: 0,
    };

    let ok = unsafe {
        CreateProcessAsUserW(
            token,
            std::ptr::null(),
            cmdline16.as_ptr() as *mut _,
            std::ptr::null(),
            std::ptr::null(),
            TRUE,
            CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            env_block.as_ptr() as *const _,
            dir16.as_ptr(),
            &si,
            &mut pi,
        )
    };
    if ok == FALSE {
        unsafe {
            CloseHandle(stdout_r);
            CloseHandle(stdout_w);
            CloseHandle(stdin_r);
            CloseHandle(stdin_w);
            CloseHandle(token);
        }
        return Err(format!("CreateProcessAsUser: {}", unsafe {
            GetLastError()
        }));
    }
    // Cerramos los extremos nuestros para que el hijo sea el dueño heredado.
    unsafe {
        CloseHandle(stdout_w);
        CloseHandle(stdin_r);
    }

    // Lector del pipe en un hilo; el proceso se espera con timeout.
    let reader_r = stdout_r;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut read: u32 = 0;
            let r = unsafe {
                ReadFile(
                    reader_r,
                    chunk.as_mut_ptr(),
                    4096,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if read > 0 {
                buf.extend_from_slice(&chunk[..read as usize]);
            }
            if r == FALSE || read == 0 {
                break;
            }
        }
        buf
    });

    let wait = unsafe { WaitForSingleObject(pi.hProcess, SANDBOX_TIMEOUT_MS) };
    let timed_out = wait != WAIT_OBJECT_0;
    if timed_out {
        unsafe {
            TerminateProcess(pi.hProcess, 1);
            WaitForSingleObject(pi.hProcess, 1000);
        }
    }
    // Fuerza el EOF del lector y recoge el último bloque.
    unsafe {
        CloseHandle(stdout_r);
    }
    let bytes = reader.join().unwrap_or_default();
    unsafe {
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        CloseHandle(token);
    }

    let mut text = String::from_utf8_lossy(&bytes).trim().to_string();
    if text.chars().count() > SANDBOX_OUTPUT_MAX_RUNES {
        let head: String = text.chars().take(SANDBOX_OUTPUT_MAX_RUNES).collect();
        text = format!("{head}…");
    }
    if timed_out {
        return Ok("El comando superó el tiempo límite del sandbox (25s).".to_string());
    }
    if text.is_empty() {
        return Ok("Comando ejecutado sin salida.".to_string());
    }
    Ok(text)
}

fn to_utf16_ptr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `runSandboxedShellTool`: la vía del shell cuando el sandbox manda.
pub fn run_sandboxed_shell_tool(kind: &str, command: &str, work_dir: &str) -> String {
    let root = work_dir.trim().to_string();
    if root.is_empty() {
        return "Error: el sandbox necesita una carpeta de trabajo activa (chip «Elegir carpeta»)."
            .to_string();
    }
    if let Err(e) = ensure_workspace_low_label(&root) {
        return format!(
            "Error: sandbox no disponible ({e}). El comando NO se ejecutó. Usa «Acceso completo» o apaga el sandbox en Ajustes si lo necesitas."
        );
    }
    match run_sandboxed_command(kind, command, &root) {
        Ok(out) => out,
        Err(e) => format!("Error: sandbox no disponible ({e}). El comando NO se ejecutó."),
    }
}

// ---------------------------------------------------------------------------
// Tests espejo de `sandbox_windows_test.go`
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sandbox_active_for_permiso() {
        // Espejo de TestSandboxActivoPorPermiso.
        std::env::remove_var("ESTARUS_SANDBOX");
        assert!(sandbox_active_for("ask"));
        assert!(sandbox_active_for("project"));
        assert!(!sandbox_active_for("autonomous"));
        assert!(!sandbox_active_for(""));
        // ESTARUS_SANDBOX=off apaga todo.
        std::env::set_var("ESTARUS_SANDBOX", "off");
        assert!(!sandbox_active_for("ask"));
        std::env::remove_var("ESTARUS_SANDBOX");
    }

    #[test]
    fn test_sandbox_config_persiste() {
        // Espejo de TestSandboxConfigPersiste.
        let _lock = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("sandbox_cfg");
        std::env::set_var("APPDATA", &dir);
        std::env::remove_var("ESTARUS_SANDBOX");
        set_sandbox_state(false).unwrap();
        assert!(!get_sandbox_state());
        set_sandbox_state(true).unwrap();
        assert!(get_sandbox_state());
    }

    #[test]
    fn test_sandbox_cmdline_y_escape() {
        // Paridad de sandboxCmdline y EscapeArg.
        assert_eq!(escape_arg(""), "\"\"");
        assert_eq!(escape_arg("abc"), "\"abc\"");
        assert_eq!(escape_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(escape_arg("a\\b"), "\"a\\b\"");
        // La vía powershell lleva el prefijo completo (kind = la const del kit).
        let ps = sandbox_cmdline(crate::agent::tools::TOOL_SHELL_POWERSHELL, "dir");
        assert!(ps.starts_with("\"powershell.exe\" -NoProfile"), "{ps}");
        assert!(ps.contains("-Command \"dir\""), "{ps}");
        let cm = sandbox_cmdline(crate::agent::tools::TOOL_SHELL_CMD, "echo hola");
        assert!(cm.starts_with("\"cmd.exe\" /C"), "{cm}");
        assert!(cm.contains("\"echo hola\""), "{cm}");
    }

    #[test]
    fn test_unicode_env_block() {
        // El bloque va ordenado y termina en doble cero.
        let mut env = HashMap::new();
        env.insert("B".to_string(), "2".to_string());
        env.insert("A".to_string(), "1".to_string());
        let block = build_unicode_env_block(&env);
        let s: String = String::from_utf16_lossy(&block);
        // Dos entradas terminadas en \0 más el cero final → 3 nulos.
        assert_eq!(s.matches('\0').count(), 3);
        assert!(s.starts_with("A=1\0B=2\0"), "{s:?}");
    }

    #[test]
    fn test_sandbox_comando_dentro_y_fuera() {
        // Espejo de TestSandboxComandoDentroYFuera (integración real, salta si
        // la jaula no es viable en este runner — como el t.Skipf del Go).
        let dir = crate::tests_support::temp_dir("sandbox_real");
        let root = std::path::Path::new(&dir).join("raiz");
        let _ = std::fs::create_dir_all(&root);
        let root_s = root.to_string_lossy().to_string();
        if ensure_workspace_low_label(&root_s).is_err() {
            return; // icacls no disponible → skip.
        }
        let probe = run_sandboxed_shell_tool("cmd", "echo sandbox-ping-ok", &root_s);
        if !probe.contains("sandbox-ping-ok") {
            return; // la jaula no es viable aquí → skip.
        }
        // DENTRO: escribe y lee dentro de la raíz etiquetada.
        let out = run_sandboxed_shell_tool(
            "cmd",
            "echo dentro > dentro.txt && type dentro.txt",
            &root_s,
        );
        assert!(out.contains("dentro"), "{out}");
        let inside = root.join("dentro.txt");
        let data = std::fs::read_to_string(&inside).unwrap_or_default();
        assert!(data.contains("dentro"), "{data}");
        // FUERA: cmd intenta escribir en el padre (integridad Media).
        let outside = std::path::Path::new(&dir).join("escape.txt");
        let outside_s = outside.to_string_lossy().to_string();
        let _ = run_sandboxed_shell_tool(
            "cmd",
            &format!("echo escape > {}", escape_arg(&outside_s)),
            &root_s,
        );
        assert!(
            !outside.exists(),
            "el sandbox NO bloqueó la escritura fuera"
        );
    }
}
