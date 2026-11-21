//! El contexto del modo Chat, port de `chat_context.go` +
//! `model_harness_profiles.go`. El system prompt multi-sección al estilo
//! ZCode: identidad, contrato del harness, guía, entorno y gestión de
//! contexto, más el addenda por familia de modelo.

use std::sync::OnceLock;

use estarus_rules::types_chat::ChatMessage;

use super::prompt::identity_prompt;

/// `chatSystemPrompt`.
pub fn chat_system_prompt(model: &str, cwd: &str) -> String {
    let identity = identity_prompt();
    let harness = "HARNES:\n\
- El texto que escribes fuera de una llamada de herramienta se muestra al usuario como markdown.\n\
- Las herramientas corren tras el modo de permisos seleccionado; una llamada denegada significa que el usuario la declined — ajustate, no la repite verbatim.\n\
- Las etiquetas <system-reminder> las inyecta el harness, no el usuario; las hooks pueden interceptar llamadas: trata su salida como feedback del usuario.\n\
- Prefiri las herramientas dedicadas de archivo/búsqueda sobre comandos de shell cuando aplique; las llamadas de herramientas independientes pueden ir en paralelo.\n\
- Cita el código como archivo:línea — es clickable.\n\
- Para razonamiento interno usa marcadores <thinking>...</thinking>; cuando la respuesta final deba destacarse, prefija `Response:` a esa parte. Nunca dejale planes internos, meta-razonamiento ni borradores como mensaje visible.\n\
- Esta sesión es conversacional: no afirmes haber modificado archivos ni ejecutado herramientas. Sólo el mensaje final al usuario va visible.";
    let guidance = "# Guía de sesión\n\
- Idioma obligatorio: piensa en español y habla al usuario en español, con claridad y concisión; el código de los archivos puede ir en inglés.\n\
- Narra tu progreso: antes de una herramienta, una frase corta en español de lo que vas a hacer; al cerrar un bloque de trabajo, una línea con lo conseguido y el siguiente paso.";
    let cm = "# Context management\n\
Cuando la conversación crece, partes del historial pueden compactarse o resumirse; si esto ocurre, continúa sin envolverte ni cerrar la tarea prematuramente.";
    let mut parts = vec![
        identity,
        harness.to_string(),
        guidance.to_string(),
        chat_environment_block(model, cwd),
        cm.to_string(),
    ];
    let addenda = harness_model_addenda(model);
    if !addenda.is_empty() {
        parts.push(addenda);
    }
    let instructions = crate::stores::instructions::InstructionsStore::new();
    instructions.start();
    let user_block = crate::stores::instructions::user_instructions_block(&instructions.content());
    if !user_block.is_empty() {
        parts.push(user_block);
    }
    parts.join("\n\n")
}

/// `chatEnvironmentBlock` (nota 08): cwd, git, plataforma, shell, OS y modelo.
pub fn chat_environment_block(model: &str, cwd: &str) -> String {
    let cwd = cwd.trim();
    let git = if !cwd.is_empty() && super::git::is_git_repository(cwd) {
        "si"
    } else {
        "no"
    };
    #[cfg(target_os = "windows")]
    let platform = "win32";
    #[cfg(not(target_os = "windows"))]
    let platform = "linux";
    let mut b =
        String::from("# Environment\nYou have been invoked in the following environment:\n");
    if cwd.is_empty() {
        b.push_str(
            "- Primary working directory: (ninguna — sin carpeta de trabajo seleccionada)\n",
        );
    } else {
        b.push_str(&format!("- Primary working directory: {cwd}\n"));
    }
    b.push_str(&format!("- Is a git repository: {git}\n"));
    b.push_str(&format!("- Platform: {platform}\n"));
    b.push_str(&format!("- Shell: {}\n", chat_shell()));
    b.push_str(&format!(
        "- OS Version: {} {}\n",
        chat_os_version(),
        std::env::consts::ARCH
    ));
    if !model.is_empty() {
        b.push_str(&format!("- You are powered by the model named {model}\n"));
    }
    b.trim().to_string()
}

/// `chatShell`.
fn chat_shell() -> &'static str {
    if cfg!(target_os = "windows") {
        "Git Bash"
    } else {
        "sh"
    }
}

/// `chatOSVersion`: `cmd /c ver` una vez, cacheado; si falla, el GOOS.
pub fn chat_os_version() -> String {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            if !cfg!(target_os = "windows") {
                return std::env::consts::OS.to_string();
            }
            let mut cmd = std::process::Command::new("cmd");
            cmd.arg("/c").arg("ver");
            super::native_tools::apply_hide_window(&mut cmd);
            let Ok(output) = cmd.output() else {
                return std::env::consts::OS.to_string();
            };
            let raw = String::from_utf8_lossy(&output.stdout);
            let raw = raw.trim().strip_prefix("Microsoft ").unwrap_or(raw.trim());
            if raw.is_empty() {
                std::env::consts::OS.to_string()
            } else {
                raw.to_string()
            }
        })
        .clone()
}

/// `harnessModelAddenda` (`model_harness_profiles.go`): la primera familia
/// que acierta gana; el default no añade nada.
pub fn harness_model_addenda(model_id: &str) -> String {
    let id = model_id.trim().to_lowercase();
    if id.is_empty() {
        return String::new();
    }
    let contains_any = |needles: &[&str]| needles.iter().any(|n| id.contains(n));
    if contains_any(&["qwen3", "qwen-3", "qwen 3"]) {
        return "# Perfil del modelo (Qwen3)\n\
- Actúa, no narres: tu primera respuesta de una tarea de archivo DEBE contener una llamada. Si en dos turnos seguidos no hubo ninguna, asume que toca una herramienta ya, aunque repitas una lectura corta.\n\
- Cuando el prompt pida pruebas, tests o «demuestra», ejecuta el comando de prueba en el turno. Una prueba escrita sin ejecutar no cierra el objetivo.\n\
- Antes de parchear un archivo, léelo en el mismo turno si no lo tienes fresco en la memoria del historial. No parchees texto que no has visto en disco.\n\
- Piensa en corto (2-4 frases) antes de cada herramienta; si el plan crece, ejecuta el primer trozo y sigue en el siguiente paso."
            .to_string();
    }
    if contains_any(&["deepseek"]) {
        return "# Perfil del modelo (DeepSeek)\n\
- Si una llamada de herramienta falló, no la repitas idéntica: cambia el argumento o la herramienta.\n\
- Ejecuta las pruebas que el prompt pida antes de cerrar «hecho»."
            .to_string();
    }
    String::new()
}

/// `chatDateReminderMessage`: el `<system-reminder>` de la fecha, fresco por turno.
pub fn chat_date_reminder_message() -> ChatMessage {
    let now = crate::stores::now_rfc3339();
    // La fecha del Go va en formato 2006-01-02; el sello RFC3339 la trae.
    let date = now.split('T').next().unwrap_or("").to_string();
    ChatMessage {
        role: "user".to_string(),
        content: format!(
            "<system-reminder>\n\
As you answer the user's questions, you can use the following context:\n\
# currentDate\n\
Today's date is {date}.\n\n\
IMPORTANT: este contexto puede o no ser relevante para tus tareas; no responde a él a menos que sea muy relevante.\n\
</system-reminder>"
        ),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_prompt_secciones() {
        let prompt = chat_system_prompt("qwen3-8b", "");
        assert!(prompt.contains("HARNES:"));
        assert!(prompt.contains("# Guía de sesión"));
        assert!(prompt.contains("# Environment"));
        assert!(prompt.contains("# Context management"));
        assert!(prompt.contains("qwen3-8b"));
        assert!(prompt.contains("# Perfil del modelo (Qwen3)"));
    }

    #[test]
    fn test_entorno_sin_carpeta() {
        let env = chat_environment_block("m1", "");
        assert!(env.contains("(ninguna — sin carpeta de trabajo seleccionada)"));
        assert!(env.contains("Platform:"));
        let env2 = chat_environment_block("", "C:\\prj");
        assert!(env2.contains("C:\\prj"));
    }

    #[test]
    fn test_addenda_por_familia() {
        assert!(harness_model_addenda("QWEN3-8B").contains("Qwen3"));
        assert!(harness_model_addenda("deepseek-chat").contains("DeepSeek"));
        assert!(harness_model_addenda("llama3").is_empty());
        assert!(harness_model_addenda("").is_empty());
    }

    #[test]
    fn test_date_reminder() {
        let msg = chat_date_reminder_message();
        assert_eq!(msg.role, "user");
        assert!(msg.content.contains("# currentDate"));
        assert!(msg.content.contains("Today's date is "));
    }
}
