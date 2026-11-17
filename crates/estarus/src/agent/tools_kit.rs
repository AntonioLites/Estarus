//! El kit de esquemas OpenAI de las herramientas, port de la parte de
//! esquemas de `Estarus/internal/estarus/agent_native_tools.go` (lines
//! 19-352) y de `gitToolDefs` (agent_git.go).
//!
//! El `openaiToolsForSession` de Go mezcla stores del App (skills, computer
//! use, plugins, MCP, taller remoto); aquí es una función libre con un struct
//! de opciones — el orquestador (F8) rellena lo que tenga activo.

use std::collections::HashSet;

use serde_json::{json, Value};

use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_OPEN_PATH, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_READ_SKILL,
    NATIVE_TOOL_RENAME_PATH, NATIVE_TOOL_RUN_CMD, NATIVE_TOOL_RUN_POWERSHELL,
    NATIVE_TOOL_TASK_OUTPUT, NATIVE_TOOL_TASK_START, NATIVE_TOOL_TASK_STOP, NATIVE_TOOL_WEB_FETCH,
    NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
};

use super::tools::{
    session_has_tool, TOOL_SHELL_CMD, TOOL_SHELL_POWERSHELL, TOOL_WEB_FETCH, TOOL_WEB_SEARCH,
};
use super::{NATIVE_TOOL_GIT_CLONE, NATIVE_TOOL_GIT_PULL, NATIVE_TOOL_GIT_PUSH};

/// `openaiFunctionTool`: el envoltorio estándar `{type: function, function: …}`.
pub fn openai_function_tool(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": parameters,
        },
    })
}

/// El nombre de la función dentro de la herramienta envuelta.
pub fn tool_name_of(tool: &Value) -> String {
    tool.pointer("/function/name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Las opciones de composición de la superficie de herramientas del turno.
#[derive(Debug, Clone, Default)]
pub struct ToolKitOptions<'a> {
    pub session_tools: &'a [String],
    /// El catálogo de skills no está vacío (read_skill viaja con «### Skills»).
    pub has_skills: bool,
    /// El interruptor maestro de Control del ordenador está ON.
    pub computer_active: bool,
    /// PTC (run_code) ofrecido (modo confianza).
    pub run_code_offered: bool,
    /// Las herramientas extra: git (defs del módulo git), plugins, MCP,
    /// bridge y el taller remoto — en el orden del Go.
    pub git_defs: Vec<Value>,
    pub computer_defs: Vec<Value>,
    pub plugin_defs: Vec<Value>,
    pub mcp_defs: Vec<Value>,
    pub bridge_defs: Vec<Value>,
    pub run_code_schema: Option<Value>,
    /// El turno es remoto: (host, dir) — retira las herramientas locales.
    pub remote_target: Option<(String, String)>,
}

/// `openaiToolsForSession`: la superficie completa del turno.
pub fn openai_tools_for_session(opts: &ToolKitOptions<'_>) -> Vec<Value> {
    let tools = opts.session_tools;
    let mut out: Vec<Value> = Vec::with_capacity(16);
    let shell_ok =
        session_has_tool(tools, TOOL_SHELL_CMD) || session_has_tool(tools, TOOL_SHELL_POWERSHELL);
    if shell_ok {
        out.push(openai_function_tool(
            NATIVE_TOOL_CREATE_FOLDER,
            "Crea una carpeta en el disco (mkdir). Usa rutas absolutas o escritorio/descargas/documentos.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Ruta de la carpeta a crear"},
                },
                "required": ["path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_DELETE_PATH,
            "Mueve un archivo o carpeta a la Papelera de reciclaje. Solo si el usuario pide borrar. Prohibido usarlo sobre un archivo o carpeta que acabas de crear en este turno.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Ruta a borrar"},
                },
                "required": ["path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_RENAME_PATH,
            "Renombra o mueve un archivo/carpeta.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Ruta actual"},
                    "new_path": {"type": "string", "description": "Nueva ruta"},
                },
                "required": ["path", "new_path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_LIST_DIR,
            "Lista el contenido de un directorio.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Directorio a listar"},
                },
                "required": ["path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_GREP,
            "Search file contents for a pattern. Returns matching lines with paths and line numbers. Skips .git/node_modules. Truncated to 100 matches or 50KB.",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Search pattern (regex or literal)"},
                    "path": {"type": "string", "description": "Directory or file to search"},
                    "glob": {"type": "string", "description": "Filter files, e.g. '*.html'"},
                    "ignore_case": {"type": "boolean"},
                    "literal": {"type": "boolean", "description": "Treat pattern as literal string"},
                    "context": {"type": "number", "description": "Lines of context around matches"},
                    "limit": {"type": "number", "description": "Max matches (default 100)"},
                },
                "required": ["pattern"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_FIND,
            "Find files by glob pattern. Returns paths relative to the search directory. Skips .git/node_modules. Truncated to 1000 results or 50KB.",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Glob, e.g. '*.html' or '**/*.js'"},
                    "path": {"type": "string", "description": "Directory to search"},
                    "limit": {"type": "number", "description": "Max results (default 1000)"},
                },
                "required": ["pattern"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_READ_FILE,
            "Lee un archivo de texto local. En revisiones usa el contexto disponible del modelo: devuelve el archivo completo si cabe o una vista estructurada adaptativa; usa start_line/line_count para rangos concretos.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Ruta del archivo"},
                    "start_line": {"type": "number", "description": "Primera línea, empezando en 1"},
                    "line_count": {"type": "number", "description": "Número de líneas a devolver"},
                    "mode": {"type": "string", "enum": ["edit", "review"], "description": "review para inspeccionar sin editar"},
                },
                "required": ["path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_WRITE_FILE,
            "Write content to a file. Creates the file if it doesn't exist. Use ONLY for a NEW scaffold of the target file (usually one index.html). NEVER create scene.js / scene2.js / extra CSS when the user asked for a single HTML. NEVER write_file again on a file that already has <!-- CONTINUE --> or /* CONTINUE */ — grow it with apply_patch replacing ONLY that marker. Do not use <!--SCENE--> as a continue marker.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to the file to write (relative or absolute)"},
                    "content": {"type": "string", "description": "Content to write to the file"},
                },
                "required": ["path", "content"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_EDIT_FILE,
            "Edit a file with exact search/replace. NEVER call this with only path. You MUST include old_string+new_string, or edits[]. Keep old_string tiny and unique (prefer the CONTINUE marker).",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to the file to edit (relative or absolute). Required."},
                    "file_path": {"type": "string", "description": "Alias of path (Claude/Cursor style)"},
                    "old_string": {"type": "string", "description": "Exact text to replace. Required unless using edits[]."},
                    "new_string": {"type": "string", "description": "Replacement text. Required unless using edits[]."},
                    "replace_all": {"type": "boolean", "description": "If true (single edit only), replace all occurrences"},
                    "anchor": {"type": "string", "description": "Ancla 'L12-L14·ab12cd34' de la línea «Anclas:» del read_file. Sustituye el bloque anclado; con old_string dentro del bloque, solo cambia ese trozo."},
                    "edits": {
                        "type": "array",
                        "description": "One or more targeted replacements matched against the original file (not after earlier edits)",
                        "items": {
                            "type": "object",
                            "properties": {
                                "oldText": {"type": "string"},
                                "newText": {"type": "string"},
                                "old_string": {"type": "string"},
                                "new_string": {"type": "string"},
                            },
                        },
                    },
                },
                "required": ["path"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_APPLY_PATCH,
            "Cursor apply_patch: ONE small search/replace per call. Prefer this over write_file/edit_file for growing files. Copy old_string EXACTLY from the previous tool result (usually <!-- CONTINUE -->). new_string = next ~20 lines + the same marker at the end until the file is finished. Con «anchor» (una ancla de la línea «Anclas:» del read_file) sustituyes el bloque entero sin copiar old_string.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File to patch"},
                    "file_path": {"type": "string", "description": "Alias of path"},
                    "old_string": {"type": "string", "description": "Exact text to replace (single-hunk form)"},
                    "new_string": {"type": "string", "description": "Replacement text (single-hunk form)"},
                    "anchor": {"type": "string", "description": "Ancla 'L12-L14·ab12cd34' de la línea «Anclas:» del read_file. Sustituye el bloque anclado entero; old_string es opcional."},
                    "hunks": {
                        "type": "array",
                        "description": "Small unique replacements. Required unless using old_string/new_string or patch.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "old_string": {"type": "string"},
                                "new_string": {"type": "string"},
                                "oldText": {"type": "string"},
                                "newText": {"type": "string"},
                            },
                            "required": ["old_string", "new_string"],
                        },
                    },
                    "patch": {
                        "type": "string",
                        "description": "Optional SEARCH/REPLACE blocks: <<<<<<< SEARCH\\nold\\n=======\\nnew\\n>>>>>>> REPLACE (can repeat)",
                    },
                },
                "required": ["path", "old_string", "new_string"],
            }),
        ));
        out.push(openai_function_tool(
            NATIVE_TOOL_OPEN_PATH,
            "Abre una carpeta en el Explorador, un archivo (p. ej. HTML en el navegador) o una URL con la app predeterminada de Windows. ÚSALO para abrir carpetas/HTML; no uses start/cmd (fallan o hacen timeout).",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Ruta de carpeta/archivo o URL http(s)"},
                },
                "required": ["path"],
            }),
        ));
        if session_has_tool(tools, TOOL_SHELL_POWERSHELL) {
            out.push(openai_function_tool(
                NATIVE_TOOL_RUN_POWERSHELL,
                "Ejecuta un comando en PowerShell y devuelve la salida. Para abrir carpetas/HTML usa open_path.",
                json!({
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "Comando PowerShell"},
                    },
                    "required": ["command"],
                }),
            ));
        }
        if session_has_tool(tools, TOOL_SHELL_CMD) {
            out.push(openai_function_tool(
                NATIVE_TOOL_RUN_CMD,
                "Ejecuta un comando en cmd.exe y devuelve la salida. Para abrir carpetas/HTML usa open_path (no uses start).",
                json!({
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "Comando cmd"},
                    },
                    "required": ["command"],
                }),
            ));
        }
        out.extend(opts.git_defs.iter().cloned());
    }
    if session_has_tool(tools, TOOL_WEB_SEARCH) {
        out.push(openai_function_tool(
            NATIVE_TOOL_WEB_SEARCH,
            "Busca información actual en internet.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Consulta de búsqueda"},
                },
                "required": ["query"],
            }),
        ));
    }
    if session_has_tool(tools, TOOL_WEB_FETCH) {
        out.push(openai_function_tool(
            NATIVE_TOOL_WEB_FETCH,
            "Lee el contenido de una URL HTTPS.",
            json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "URL a leer"},
                },
                "required": ["url"],
            }),
        ));
    }
    // read_skill SOLO con catálogo: con el catálogo vacío el modelo la llamaba
    // 3 veces y degeneraba en bucle de todo_write (sess_session-e1492cac).
    if opts.has_skills {
        out.push(openai_function_tool(
            NATIVE_TOOL_READ_SKILL,
            "Lee el contenido completo de una skill por nombre. Úsala cuando una skill listada en la sección «### Skills» te encaje para la tarea; devuelve el body del SKILL.md (instrucciones, guardrails y scripts).",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Nombre de la skill (p. ej. google-maps-scraper)"},
                },
                "required": ["name"],
            }),
        ));
    }
    out.extend(kit_tool_defs());
    if opts.computer_active {
        // Control del ordenador: solo con el botón maestro ON.
        out.extend(opts.computer_defs.iter().cloned());
    }
    out.extend(opts.plugin_defs.iter().cloned());
    out.extend(opts.mcp_defs.iter().cloned());
    // Conexiones autorizadas (nota 13): con taller remoto ssh_run viaja sin
    // host y las manos locales se retiran.
    if opts.remote_target.is_some() {
        out = remote_filter_open_ai_tools(&out);
        return out;
    }
    out.extend(opts.bridge_defs.iter().cloned());
    if opts.run_code_offered {
        // PTC (run_code de DeepSeek Harness): el modelo compone herramientas
        // en un programa JS que corre en una sola ronda.
        if let Some(schema) = &opts.run_code_schema {
            out.push(schema.clone());
        }
    }
    out
}

/// `remoteFilterOpenAITools`: en turno remoto, fuera lo que toca el equipo
/// local.
pub fn remote_filter_open_ai_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter(|t| !remote_retired_local_tool(&tool_name_of(t)))
        .cloned()
        .collect()
}

/// `remoteRetiredLocalTool`: las herramientas que solo mandan sobre este
/// ordenador; en un chat con taller remoto no deben ni verse.
pub fn remote_retired_local_tool(name: &str) -> bool {
    let normalized = normalize_native_tool_name(name);
    match normalized.as_str() {
        NATIVE_TOOL_CREATE_FOLDER
        | NATIVE_TOOL_DELETE_PATH
        | NATIVE_TOOL_RENAME_PATH
        | NATIVE_TOOL_LIST_DIR
        | NATIVE_TOOL_GREP
        | NATIVE_TOOL_FIND
        | NATIVE_TOOL_READ_FILE
        | NATIVE_TOOL_WRITE_FILE
        | NATIVE_TOOL_EDIT_FILE
        | NATIVE_TOOL_APPLY_PATCH
        | NATIVE_TOOL_OPEN_PATH
        | NATIVE_TOOL_RUN_POWERSHELL
        | NATIVE_TOOL_RUN_CMD
        | TOOL_SHELL_POWERSHELL
        | TOOL_SHELL_CMD
        | "git_status"
        | "git_diff"
        | "git_commit"
        | NATIVE_TOOL_GIT_CLONE
        | NATIVE_TOOL_GIT_PULL
        | NATIVE_TOOL_GIT_PUSH
        | NATIVE_TOOL_TASK_START
        | NATIVE_TOOL_TASK_STOP
        | NATIVE_TOOL_TASK_OUTPUT
        | "subagent" => return true,
        _ => {}
    }
    COMPUTER_USE_TOOLS.contains(&normalized.as_str())
}

/// `computerUseToolNames`: las 11 tools de control del ordenador (los nombres
/// del init() de Go; con el botón maestro ON pasan SIEMPRE el filtro del lazo).
pub const COMPUTER_USE_TOOLS: [&str; 11] = [
    "screen_size",
    "list_windows",
    "capture_app",
    "screenshot",
    "cursor_position",
    "move_mouse",
    "click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
];

/// `kitToolDefs`: las herramientas del kit de acciones (nota 09) expuestas
/// siempre: subagentes, todos, tareas en background y pregunta al usuario.
pub fn kit_tool_defs() -> Vec<Value> {
    vec![
        openai_function_tool(
            "subagent",
            "Lanza un subagente para una subtarea compleja o de investigación. Devuelve la conclusión del subagente como resultado.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "La tarea para el subagente"},
                    "description": {"type": "string", "description": "Descripción corta de la subtarea"},
                    "subagent_profile": {"type": "string", "enum": ["general-purpose", "explore"], "description": "Perfil: explore = solo lectura"},
                },
                "required": ["prompt"],
            }),
        ),
        openai_function_tool(
            "todo_write",
            "Escribe la lista de todos del plan de trabajo. Úsala al inicio y al actualizar las tareas; los todos se muestran en la UI.",
            json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "content": {"type": "string", "description": "La tarea"},
                                "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
                                "priority": {"type": "string", "enum": ["high", "medium", "low"]},
                            },
                        },
                    },
                },
                "required": ["todos"],
            }),
        ),
        openai_function_tool(
            "todo_read",
            "Lee la lista de todos del plan de trabajo actual.",
            json!({
                "type": "object",
                "properties": {},
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_TASK_START,
            "Ejecuta un comando en background y devuelve un id task_… para consultarla (task_output) o terminarla (task_stop). No bloquea el turno.",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Comando a ejecutar en background"},
                    "shell": {"type": "string", "enum": ["cmd", "powershell"], "description": "Shell del comando (default cmd)"},
                },
                "required": ["command"],
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_TASK_STOP,
            "Termina una tarea en background por id.",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "Id task_… de la tarea"},
                },
                "required": ["id"],
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_TASK_OUTPUT,
            "Lee la salida actual de una tarea en background por id.",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "Id task_… de la tarea"},
                },
                "required": ["id"],
            }),
        ),
        openai_function_tool(
            "ask_user",
            "Pide al usuario una decisión estructurada (pregunta + opciones). El turno se pausa hasta que el usuario responde; devuelve la respuesta como resultado.",
            json!({
                "type": "object",
                "properties": {
                    "question": {"type": "string", "description": "La pregunta para el usuario"},
                    "options": {
                        "type": "array",
                        "description": "Opciones de respuesta (2-4; el usuario puede dar «Otra»)",
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": {"type": "string"},
                                "description": {"type": "string"},
                            },
                        },
                    },
                    "multiSelect": {"type": "boolean", "description": "Permite selección múltiple"},
                },
                "required": ["question"],
            }),
        ),
    ]
}

/// `gitToolDefs` (agent_git.go).
pub fn git_tool_defs() -> Vec<Value> {
    vec![
        openai_function_tool(
            "git_status",
            "Git status of the workspace root (or path). Read-only.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Repo or subdirectory (optional; defaults to workspace root)"},
                },
            }),
        ),
        openai_function_tool(
            "git_diff",
            "Git diff (unstaged + staged summary). Read-only.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Repo path (optional)"},
                    "staged": {"type": "boolean", "description": "If true, only staged diff"},
                },
            }),
        ),
        openai_function_tool(
            "git_commit",
            "Create a git commit in the workspace. Only when the user asked to commit. Stages specified paths (or -A if omitted).",
            json!({
                "type": "object",
                "properties": {
                    "message": {"type": "string", "description": "Commit message"},
                    "path": {"type": "string", "description": "Repo path (optional)"},
                    "paths": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Files to stage. Empty = git add -A",
                    },
                },
                "required": ["message"],
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_GIT_CLONE,
            "Clone a GitHub repository into the workspace. Requires the GitHub token (Ajustes → GitHub). The token is never stored in the repo config.",
            json!({
                "type": "object",
                "properties": {
                    "repo_url": {"type": "string", "description": "Repository URL (https://github.com/org/repo or org/repo)"},
                    "target_dir": {"type": "string", "description": "Destination folder (optional; defaults to a folder named like the repo under the workspace root)"},
                },
                "required": ["repo_url"],
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_GIT_PULL,
            "Pull (git pull --ff-only) the repository of the project folder. Requires the GitHub token.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Repo path (optional)"},
                },
            }),
        ),
        openai_function_tool(
            NATIVE_TOOL_GIT_PUSH,
            "Push (git push) the repository of the project folder. Requires the GitHub token. Only when the user asked to push.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Repo path (optional)"},
                },
            }),
        ),
    ]
}

/// La vista de nombres (para tests y filtros de sesión).
pub fn names_of(tools: &[Value]) -> HashSet<String> {
    tools.iter().map(tool_name_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_openai_tools_for_session_basico() {
        let tools: Vec<String> = ["web_search", "web_fetch"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let opts = ToolKitOptions {
            session_tools: &tools,
            ..Default::default()
        };
        let got = openai_tools_for_session(&opts);
        let names = names_of(&got);
        // Sin shell ni git ni skills: solo web + el kit siempre.
        assert!(names.contains("web_search") && names.contains("web_fetch"));
        assert!(names.contains("subagent") && names.contains("todo_write"));
        assert!(names.contains("ask_user"));
        assert!(!names.contains("write_file"), "sin shell no hay FS");
        assert!(!names.contains("git_status"));
        assert!(
            !names.contains("read_skill"),
            "sin catálogo no va read_skill"
        );
    }

    #[test]
    fn test_openai_tools_shell_completo() {
        let tools: Vec<String> = ["shell_powershell", "shell_cmd"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let opts = ToolKitOptions {
            session_tools: &tools,
            git_defs: git_tool_defs(),
            has_skills: true,
            computer_active: true,
            run_code_offered: true,
            run_code_schema: Some(openai_function_tool(
                crate::agent::NATIVE_TOOL_RUN_CODE,
                "run_code",
                json!({}),
            )),
            ..Default::default()
        };
        let got = openai_tools_for_session(&opts);
        let names = names_of(&got);
        for esperada in [
            NATIVE_TOOL_WRITE_FILE,
            NATIVE_TOOL_APPLY_PATCH,
            NATIVE_TOOL_GREP,
            NATIVE_TOOL_RUN_POWERSHELL,
            NATIVE_TOOL_RUN_CMD,
            NATIVE_TOOL_READ_SKILL,
            NATIVE_TOOL_GIT_CLONE,
        ] {
            assert!(names.contains(esperada), "falta {esperada}: {names:?}");
        }
        // PowerShell solo con su tool de sesión: sin ella no va.
        let solo_cmd = vec![TOOL_SHELL_CMD.to_string()];
        let got = openai_tools_for_session(&ToolKitOptions {
            session_tools: &solo_cmd,
            ..Default::default()
        });
        let names = names_of(&got);
        assert!(names.contains(NATIVE_TOOL_RUN_CMD));
        assert!(
            !names.contains(NATIVE_TOOL_RUN_POWERSHELL),
            "sin PowerShell no va run_powershell"
        );
    }

    #[test]
    fn test_remote_filter() {
        let tools: Vec<String> = ["shell_powershell", "web_search"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let opts = ToolKitOptions {
            session_tools: &tools,
            git_defs: git_tool_defs(),
            remote_target: Some(("host".into(), "/taller".into())),
            ..Default::default()
        };
        let got = openai_tools_for_session(&opts);
        let names = names_of(&got);
        assert!(names.contains("ssh_run") || !names.contains("write_file"));
        assert!(!names.contains("write_file"), "en remoto no hay FS local");
        assert!(!names.contains("git_status"), "en remoto no hay git local");
        assert!(names.contains("web_search"), "la web sobrevive");
        assert!(names.contains("ask_user"), "el kit sobrevive");
    }

    #[test]
    fn test_tool_name_of() {
        let tool = openai_function_tool("demo", "prueba", json!({}));
        assert_eq!(tool_name_of(&tool), "demo");
    }
}
