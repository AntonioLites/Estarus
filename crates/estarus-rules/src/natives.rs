//! Nomes de ferramientes natives compatibles con OpenAI usaes nel bucle
//! nativu. Espejo 1:1 de `internal/estaruscore/rules/natives.go`.

pub const NATIVE_TOOL_CREATE_FOLDER: &str = "create_folder";
pub const NATIVE_TOOL_DELETE_PATH: &str = "delete_path";
pub const NATIVE_TOOL_RENAME_PATH: &str = "rename_path";
pub const NATIVE_TOOL_LIST_DIR: &str = "list_dir";
pub const NATIVE_TOOL_READ_FILE: &str = "read_file";
pub const NATIVE_TOOL_WRITE_FILE: &str = "write_file";
pub const NATIVE_TOOL_EDIT_FILE: &str = "edit_file";
pub const NATIVE_TOOL_APPLY_PATCH: &str = "apply_patch";
pub const NATIVE_TOOL_OPEN_PATH: &str = "open_path";
pub const NATIVE_TOOL_GREP: &str = "grep";
pub const NATIVE_TOOL_FIND: &str = "find";
pub const NATIVE_TOOL_RUN_POWERSHELL: &str = "run_powershell";
pub const NATIVE_TOOL_RUN_CMD: &str = "run_cmd";
pub const NATIVE_TOOL_WEB_SEARCH: &str = "web_search";
pub const NATIVE_TOOL_WEB_FETCH: &str = "web_fetch";
pub const NATIVE_TOOL_READ_SKILL: &str = "read_skill";
pub const NATIVE_TOOL_GIT_STATUS: &str = "git_status";
pub const NATIVE_TOOL_GIT_DIFF: &str = "git_diff";
pub const NATIVE_TOOL_GIT_COMMIT: &str = "git_commit";
pub const NATIVE_TOOL_SUBAGENT: &str = "subagent";
pub const NATIVE_TOOL_TODO_WRITE: &str = "todo_write";
pub const NATIVE_TOOL_TODO_READ: &str = "todo_read";
pub const NATIVE_TOOL_TASK_START: &str = "task_start";
pub const NATIVE_TOOL_TASK_STOP: &str = "task_stop";
pub const NATIVE_TOOL_TASK_OUTPUT: &str = "task_output";
pub const NATIVE_TOOL_ASK_USER: &str = "ask_user";

/// Control del ordenador (refino 0.0.81, Windows nativu; vocabulariu CUA).
pub const NATIVE_TOOL_SCREEN_SIZE: &str = "screen_size";
pub const NATIVE_TOOL_LIST_WINDOWS: &str = "list_windows";
pub const NATIVE_TOOL_CAPTURE_APP: &str = "capture_app";
pub const NATIVE_TOOL_SCREENSHOT: &str = "screenshot";
pub const NATIVE_TOOL_CURSOR_POSITION: &str = "cursor_position";
pub const NATIVE_TOOL_MOVE_MOUSE: &str = "move_mouse";
pub const NATIVE_TOOL_CLICK: &str = "click";
pub const NATIVE_TOOL_DRAG: &str = "drag";
pub const NATIVE_TOOL_SCROLL: &str = "scroll";
pub const NATIVE_TOOL_TYPE_TEXT: &str = "type_text";
pub const NATIVE_TOOL_PRESS_KEY: &str = "press_key";

/// Nomes de ferramientes que'l motor executa de verdá (tres normalizar).
const KNOWN_TOOLS: &[&str] = &[
    NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH,
    NATIVE_TOOL_RENAME_PATH,
    NATIVE_TOOL_LIST_DIR,
    NATIVE_TOOL_READ_FILE,
    NATIVE_TOOL_WRITE_FILE,
    NATIVE_TOOL_EDIT_FILE,
    NATIVE_TOOL_APPLY_PATCH,
    NATIVE_TOOL_OPEN_PATH,
    NATIVE_TOOL_GREP,
    NATIVE_TOOL_FIND,
    NATIVE_TOOL_RUN_POWERSHELL,
    NATIVE_TOOL_RUN_CMD,
    NATIVE_TOOL_WEB_SEARCH,
    NATIVE_TOOL_WEB_FETCH,
    NATIVE_TOOL_READ_SKILL,
    NATIVE_TOOL_GIT_STATUS,
    NATIVE_TOOL_GIT_DIFF,
    NATIVE_TOOL_GIT_COMMIT,
    NATIVE_TOOL_SUBAGENT,
    NATIVE_TOOL_TODO_WRITE,
    NATIVE_TOOL_TODO_READ,
    NATIVE_TOOL_TASK_START,
    NATIVE_TOOL_TASK_STOP,
    NATIVE_TOOL_TASK_OUTPUT,
    NATIVE_TOOL_ASK_USER,
    NATIVE_TOOL_SCREEN_SIZE,
    NATIVE_TOOL_LIST_WINDOWS,
    NATIVE_TOOL_CAPTURE_APP,
    NATIVE_TOOL_SCREENSHOT,
    NATIVE_TOOL_CURSOR_POSITION,
    NATIVE_TOOL_MOVE_MOUSE,
    NATIVE_TOOL_CLICK,
    NATIVE_TOOL_DRAG,
    NATIVE_TOOL_SCROLL,
    NATIVE_TOOL_TYPE_TEXT,
    NATIVE_TOOL_PRESS_KEY,
    // run_code vive solo nel llau estarus (agent_ptc.rs) y normalize non lu
    // toca; reconózse igualmente como ferramienta real.
    "run_code",
];

pub fn normalize_native_tool_name(name: &str) -> String {
    let mut name = name.trim().to_lowercase();
    if let Some(r) = name.strip_prefix("functions.") {
        name = r.to_string();
    }
    if let Some(r) = name.strip_prefix("tool.") {
        name = r.to_string();
    }
    let n: &str = &name;
    match n {
        "mkdir" | "create_directory" | "create-folder" | "fs_mkdir" | "bash_mkdir" => {
            NATIVE_TOOL_CREATE_FOLDER.to_string()
        }
        "rm" | "delete" | "delete_file" | "remove_path" | "fs_delete" => {
            NATIVE_TOOL_DELETE_PATH.to_string()
        }
        "mv" | "rename" | "move" | "fs_rename" => NATIVE_TOOL_RENAME_PATH.to_string(),
        "ls" | "dir" | "list_directory" | "list-dir" => NATIVE_TOOL_LIST_DIR.to_string(),
        "grep" | "rg" | "search_files" => NATIVE_TOOL_GREP.to_string(),
        "find" | "glob" | "find_files" => NATIVE_TOOL_FIND.to_string(),
        "read" | "cat" | "read_text" => NATIVE_TOOL_READ_FILE.to_string(),
        "write" | "write_text" | "save_file" => NATIVE_TOOL_WRITE_FILE.to_string(),
        "edit" | "edit_file" | "apply_edit" | "str_replace" | "str_replace_editor" => {
            NATIVE_TOOL_EDIT_FILE.to_string()
        }
        "apply_patch" | "patch" | "applypatch" => NATIVE_TOOL_APPLY_PATCH.to_string(),
        "open" | "open_path" | "open_file" | "open_folder" | "reveal" | "show_in_explorer" => {
            NATIVE_TOOL_OPEN_PATH.to_string()
        }
        "powershell" | "shell_powershell" | "pwsh" | "bash" => {
            NATIVE_TOOL_RUN_POWERSHELL.to_string()
        }
        "shell" | "cmd" | "shell_cmd" | "terminal" => NATIVE_TOOL_RUN_CMD.to_string(),
        "search" | "websearch" | "duckduckgo" => NATIVE_TOOL_WEB_SEARCH.to_string(),
        "fetch" | "webfetch" | "browse" => NATIVE_TOOL_WEB_FETCH.to_string(),
        "git_status" | "git-status" | "gitstatus" => NATIVE_TOOL_GIT_STATUS.to_string(),
        "git_diff" | "git-diff" | "gitdiff" => NATIVE_TOOL_GIT_DIFF.to_string(),
        "git_commit" | "git-commit" | "gitcommit" => NATIVE_TOOL_GIT_COMMIT.to_string(),
        "subagent" | "agent" | "run_subagent" => NATIVE_TOOL_SUBAGENT.to_string(),
        "todo_write" | "todo" | "todos_write" => NATIVE_TOOL_TODO_WRITE.to_string(),
        "todo_read" | "todos_read" | "list_todos" => NATIVE_TOOL_TODO_READ.to_string(),
        "task_start" | "background_task" | "task" => NATIVE_TOOL_TASK_START.to_string(),
        "task_stop" | "stop_task" => NATIVE_TOOL_TASK_STOP.to_string(),
        "task_output" | "task_output_log" | "tasks" => NATIVE_TOOL_TASK_OUTPUT.to_string(),
        "ask_user" | "ask_user_question" | "askuserquestion" | "ask" => {
            NATIVE_TOOL_ASK_USER.to_string()
        }
        "computer_screenshot" | "screen_capture" | "capture_screen" | "pantalla" => {
            NATIVE_TOOL_SCREENSHOT.to_string()
        }
        "capture_window" | "window_capture" => NATIVE_TOOL_CAPTURE_APP.to_string(),
        "mouse_move" | "move_cursor" | "cursor_move" => NATIVE_TOOL_MOVE_MOUSE.to_string(),
        "left_click" | "right_click" | "middle_click" | "double_click" | "click_at" => {
            NATIVE_TOOL_CLICK.to_string()
        }
        "mouse_scroll" => NATIVE_TOOL_SCROLL.to_string(),
        "keyboard_type" => NATIVE_TOOL_TYPE_TEXT.to_string(),
        "hotkey" | "press_keys" | "key_press" => NATIVE_TOOL_PRESS_KEY.to_string(),
        _ => name,
    }
}

/// Diz si `raw` encaixa nuna ferramienta que'l motor executa de verdá. Les
/// llamaes escribees como testu —«[(call: apply_patch)]»— solo se parsean si
/// el nome ye real, pa non tragase prosa normal que casualmente lleve la forma.
pub fn is_known_native_tool_name(raw: &str) -> bool {
    KNOWN_TOOLS.contains(&normalize_native_tool_name(raw).as_str())
}

pub fn string_arg(args: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> String {
    for key in keys {
        if let Some(v) = args.get(*key) {
            match v {
                serde_json::Value::String(s) => {
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
                serde_json::Value::Number(num) => {
                    return num.to_string().trim().to_string();
                }
                serde_json::Value::Bool(b) => {
                    return if *b {
                        "true".to_string()
                    } else {
                        "false".to_string()
                    };
                }
                _ => {}
            }
        }
    }
    String::new()
}

pub fn tool_args_json_complete(raw: &str) -> bool {
    let raw = raw.trim();
    if raw.is_empty() {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(raw).is_ok()
}

pub fn write_file_content_arg(args: &serde_json::Map<String, serde_json::Value>) -> String {
    string_arg(
        args,
        &[
            "content",
            "contenido",
            "text",
            "body",
            "html",
            "code",
            "source",
            "data",
            "file_content",
            "fileContent",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // — salidas_minimas_units_test.go —

    #[test]
    fn test_tool_args_json_complete_ramas() {
        assert!(!tool_args_json_complete(""));
        assert!(!tool_args_json_complete("   "));
        assert!(tool_args_json_complete(
            r#"{"path":"a.html","content":"hola"}"#
        ));
        assert!(!tool_args_json_complete(
            r#"{"path":"a.html","content":"hola"#
        ));
        assert!(!tool_args_json_complete("sin forma de json"));
    }
    // — runtime_types_units_test.go —

    #[test]
    fn test_write_file_content_arg_ramas() {
        assert_eq!(write_file_content_arg(&serde_json::Map::new()), "");
        let mk = |pairs: &[(&str, serde_json::Value)]| {
            let mut m = serde_json::Map::new();
            for (k, v) in pairs {
                m.insert(k.to_string(), v.clone());
            }
            m
        };
        assert_eq!(
            write_file_content_arg(&mk(&[
                ("content", serde_json::Value::String("  hola  ".to_string())),
                ("text", serde_json::Value::String("otro".to_string())),
            ])),
            "hola"
        );
        assert_eq!(
            write_file_content_arg(&mk(&[(
                "contenido",
                serde_json::Value::String("es".to_string())
            )])),
            "es"
        );
        assert_eq!(
            write_file_content_arg(&mk(&[
                ("content", serde_json::Value::String("   ".to_string())),
                ("text", serde_json::Value::String("dos".to_string())),
            ])),
            "dos"
        );
        assert_eq!(
            write_file_content_arg(&mk(&[
                ("source", serde_json::json!(3.5)),
                ("data", serde_json::Value::String("x".to_string())),
            ])),
            "3.5"
        );
        assert_eq!(
            write_file_content_arg(&mk(&[("body", serde_json::Value::Bool(true))])),
            "true"
        );
        assert_eq!(
            write_file_content_arg(&mk(&[("otro", serde_json::json!(1))])),
            ""
        );
        assert_eq!(
            write_file_content_arg(&mk(&[("content", serde_json::json!(["x"]))])),
            ""
        );
    }

    #[test]
    fn test_normalize_native_tool_name_prefijos_y_default() {
        let casos = [
            (
                "  Functions.READ_FILE ",
                crate::natives::NATIVE_TOOL_READ_FILE,
            ),
            ("tool.ls", crate::natives::NATIVE_TOOL_LIST_DIR),
            (
                "functions.STR_REPLACE",
                crate::natives::NATIVE_TOOL_EDIT_FILE,
            ),
            (
                "tool.powershell",
                crate::natives::NATIVE_TOOL_RUN_POWERSHELL,
            ),
            ("cat", crate::natives::NATIVE_TOOL_READ_FILE),
            ("", ""),
            ("MiHerramienta", "miherramienta"),
        ];
        for (input, want) in casos {
            assert_eq!(normalize_native_tool_name(input), want, "{input:?}");
        }
        assert_eq!(normalize_native_tool_name("functions.tool.ls"), "list_dir");
        assert_eq!(
            normalize_native_tool_name("tool.functions.ls"),
            "functions.ls"
        );
    }

    #[test]
    fn test_normalize_native_tool_name_alias() {
        let casos = [
            ("mkdir", NATIVE_TOOL_CREATE_FOLDER),
            ("create-folder", NATIVE_TOOL_CREATE_FOLDER),
            ("rm", NATIVE_TOOL_DELETE_PATH),
            ("delete_file", NATIVE_TOOL_DELETE_PATH),
            ("mv", NATIVE_TOOL_RENAME_PATH),
            ("move", NATIVE_TOOL_RENAME_PATH),
            ("dir", NATIVE_TOOL_LIST_DIR),
            ("list-dir", NATIVE_TOOL_LIST_DIR),
            ("rg", NATIVE_TOOL_GREP),
            ("search_files", NATIVE_TOOL_GREP),
            ("glob", NATIVE_TOOL_FIND),
            ("read_text", NATIVE_TOOL_READ_FILE),
            ("save_file", NATIVE_TOOL_WRITE_FILE),
            ("str_replace", NATIVE_TOOL_EDIT_FILE),
            ("patch", NATIVE_TOOL_APPLY_PATCH),
            ("reveal", NATIVE_TOOL_OPEN_PATH),
            ("pwsh", NATIVE_TOOL_RUN_POWERSHELL),
            ("bash", NATIVE_TOOL_RUN_POWERSHELL),
            ("terminal", NATIVE_TOOL_RUN_CMD),
            ("duckduckgo", NATIVE_TOOL_WEB_SEARCH),
            ("browse", NATIVE_TOOL_WEB_FETCH),
            ("git-status", NATIVE_TOOL_GIT_STATUS),
            ("gitdiff", NATIVE_TOOL_GIT_DIFF),
            ("git-commit", NATIVE_TOOL_GIT_COMMIT),
            ("agent", NATIVE_TOOL_SUBAGENT),
            ("todos_write", NATIVE_TOOL_TODO_WRITE),
            ("list_todos", NATIVE_TOOL_TODO_READ),
            ("background_task", NATIVE_TOOL_TASK_START),
            ("stop_task", NATIVE_TOOL_TASK_STOP),
            ("task_output_log", NATIVE_TOOL_TASK_OUTPUT),
            ("askuserquestion", NATIVE_TOOL_ASK_USER),
            ("pantalla", NATIVE_TOOL_SCREENSHOT),
            ("window_capture", NATIVE_TOOL_CAPTURE_APP),
            ("move_cursor", NATIVE_TOOL_MOVE_MOUSE),
            ("double_click", NATIVE_TOOL_CLICK),
            ("mouse_scroll", NATIVE_TOOL_SCROLL),
            ("keyboard_type", NATIVE_TOOL_TYPE_TEXT),
            ("press_keys", NATIVE_TOOL_PRESS_KEY),
        ];
        for (input, want) in casos {
            assert_eq!(normalize_native_tool_name(input), want, "{input:?}");
        }
        for name in [
            NATIVE_TOOL_READ_FILE,
            NATIVE_TOOL_WRITE_FILE,
            NATIVE_TOOL_APPLY_PATCH,
            NATIVE_TOOL_RUN_POWERSHELL,
        ] {
            assert_eq!(
                normalize_native_tool_name(name),
                name,
                "idempotencia {name:?}"
            );
        }
    }
}
