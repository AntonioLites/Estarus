import pathlib

# 1) exec_tools.rs: DispatchParams sin lifetime (Arc'd closures)
p = pathlib.Path("crates/estarus/src/agent/exec_tools.rs")
t = p.read_text(encoding="utf-8")
old_types = """pub type SandboxRunner<'a> = &'a dyn Fn(&str, &str, &str) -> String;

pub type RefuseCreatedSeam<'a> = &'a dyn Fn(&[String]) -> String;

pub type RecycleBinSeam<'a> = &'a dyn Fn(&str) -> Result<(), String>;"""
new_types = """pub type SandboxRunner = std::sync::Arc<dyn Fn(&str, &str, &str) -> String + Send>;

pub type RefuseCreatedSeam = std::sync::Arc<dyn Fn(&[String]) -> String + Send>;

pub type RecycleBinSeam = std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send>;"""
assert old_types in t, "types"
t = t.replace(old_types, new_types)

# ShellRunParams: lifetime → Arc'd
old_params = """pub struct ShellRunParams<'a> {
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
    pub open_exec: &'a dyn Fn(bool, &str) -> Result<(), String>,"""
new_params = """pub struct ShellRunParams {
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
    pub cancelled: Option<Arc<AtomicBool>>,"""
assert old_params in t, "params"
t = t.replace(old_params, new_params)

# quitar el open_exec field
t = t.replace('    /// El ejecutor para open_path (el `execOpenPath` de Go).\n    pub open_exec: &\'a dyn Fn(bool, &str) -> Result<(), String>,\n', "")

# run_shell_tool ya no recibe open_exec del params
t = t.replace("crate::agent::open_path::open_path_in_os_default(target)", "open_path_exec_default(false, &target)")

# fix params() en tests
t = t.replace("""    fn params<'a>(dir: &str, recycle_bin: Option<RecycleBinSeam<'a>>) -> ShellRunParams<'a> {
        ShellRunParams {
            turn_root: Some(dir.to_string()),
            global_root: dir.to_string(),
            sandbox_runner: None,
            sandbox_active: false,
            refuse_created: None,
            recycle_bin,
            cancelled: None,
            open_exec: &|_, _| Ok(()),
        }
    }""",
"""    fn params(dir: &str, recycle_bin: Option<RecycleBinSeam>) -> ShellRunParams {
        ShellRunParams {
            turn_root: Some(dir.to_string()),
            global_root: dir.to_string(),
            sandbox_runner: None,
            sandbox_active: false,
            refuse_created: None,
            recycle_bin,
            cancelled: None,
        }
    }""")

# fix test del sandbox runner
t = t.replace("""        let corrio2 = corrio.clone();
        let runner: &dyn Fn(&str, &str, &str) -> String =
            &move |kind: &str, command: &str, run_dir: &str| {
                corrio2.fetch_add(1, Ordering::SeqCst);
                format!("sandbox {kind} {command} {run_dir}")
            };
        p.sandbox_runner = Some(runner);""",
"""        let corrio2 = corrio.clone();
        p.sandbox_runner = Some(std::sync::Arc::new(move |kind: &str, command: &str, run_dir: &str| {
            corrio2.fetch_add(1, Ordering::SeqCst);
            format!("sandbox {kind} {command} {run_dir}")
        }));""")

# añadir open_path_exec_default como pub si no existe
if "pub fn open_path_exec_default" not in t:
    t = t.replace("/// `shellCommandBlocked`: los comandos que nunca corren.",
"""/// El ejecutor de open_path por defecto (abre con la app del sistema).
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

/// `shellCommandBlocked`: los comandos que nunca corren.""")

p.write_text(t, encoding="utf-8")
print("ok")
