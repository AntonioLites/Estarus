//! Herramientas contribuidas por plugins, port de
//! `Estarus/internal/estarus/agent_plugin_tools.go`: registro de flags que
//! consumen los gates, el wire OpenAI (`pluginOpenAITools`), la resolución por
//! nombre y el despacho (`execPluginTool`: comando con ESTARUS_TOOL_ARGS o
//! herramienta solo-dato). El gate de plan de `execNativeToolCore` lo conecta
//! el orquestador F8.

use estarus_rules::types::AgentToolStep;

use std::collections::HashMap;
use std::sync::RwLock;

/// La vista interna de una herramienta de plugin (`pluginToolFlag`):
/// sideEffect marca escritura (prohibida en modo plan pre-aprobación).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PluginToolFlag {
    pub side_effect: bool,
    pub needs_approval: bool,
}

/// El spec declarado por el plugin es el del store (`pluginToolSpec` del
/// plugins_store.go): una sola definición para wire, gates y despacho.
pub use crate::stores::plugins::PluginToolSpec;

static PLUGIN_TOOL_FLAGS: RwLock<Option<HashMap<String, PluginToolFlag>>> = RwLock::new(None);

/// `refreshPluginToolRegistry`: reconstruye el registro (nombres normalizados).
/// Lo llama la sincronización de plugins (enabled/instalación) y
/// `pluginOpenAITools` en cada exposición al modelo.
pub fn refresh_plugin_tool_registry(defs: &[PluginToolSpec]) {
    let mut map = HashMap::new();
    for def in defs {
        let name = estarus_rules::natives::normalize_native_tool_name(&def.name);
        if name.is_empty() {
            continue;
        }
        map.insert(
            name,
            PluginToolFlag {
                side_effect: def.side_effect,
                needs_approval: def.needs_approval,
            },
        );
    }
    *PLUGIN_TOOL_FLAGS.write().unwrap_or_else(|e| e.into_inner()) = Some(map);
}

/// `pluginToolSideEffect`: `(side_effect, es_de_plugin)`.
pub fn plugin_tool_side_effect(name: &str) -> (bool, bool) {
    let guard = PLUGIN_TOOL_FLAGS.read().unwrap_or_else(|e| e.into_inner());
    let map = guard.as_ref();
    match map.and_then(|m| m.get(&estarus_rules::natives::normalize_native_tool_name(name))) {
        Some(flag) => (flag.side_effect, true),
        None => (false, false),
    }
}

/// `pluginToolNeedsApproval`: el manifiesto del plugin puede declarar
/// needs_approval — un plugin que pide permiso no puede quedarse sin la
/// tarjeta de permiso (0.1.1).
pub fn plugin_tool_needs_approval(name: &str) -> bool {
    let guard = PLUGIN_TOOL_FLAGS.read().unwrap_or_else(|e| e.into_inner());
    guard
        .as_ref()
        .and_then(|m| m.get(&estarus_rules::natives::normalize_native_tool_name(name)))
        .map(|f| f.needs_approval)
        .unwrap_or(false)
}

/// `pluginOpenAITools`: las herramientas contribuidas por plugins activos en
/// formato OpenAI-compatible. Se inyecta delante de las MCP para que una
/// herramienta de plugin y una MCP del mismo nombre no colidan (el registro
/// de plugin gana en el despacho). El wire y el gate de plan comparten la
/// misma fuente: cada exposición resincroniza el registro de flags.
pub fn plugin_open_ai_tools(
    store: Option<&crate::stores::plugins::PluginsStore>,
) -> Vec<serde_json::Value> {
    let Some(store) = store else {
        return Vec::new();
    };
    let defs = store.contributed_tool_defs();
    refresh_plugin_tool_registry(&defs);
    defs.iter()
        .map(|def| {
            let params = def
                .input_schema
                .clone()
                .unwrap_or_else(serde_json::Map::new);
            crate::agent::tools_kit::openai_function_tool(
                &def.name,
                &def.description,
                serde_json::Value::Object(params),
            )
        })
        .collect()
}

/// `resolvePluginTool`: busca una definición por nombre normalizado.
pub fn resolve_plugin_tool(
    store: Option<&crate::stores::plugins::PluginsStore>,
    name: &str,
) -> Option<PluginToolSpec> {
    let store = store?;
    let target = estarus_rules::natives::normalize_native_tool_name(name);
    store
        .contributed_tool_defs()
        .into_iter()
        .find(|def| estarus_rules::natives::normalize_native_tool_name(&def.name) == target)
}

/// `execPluginTool`: la herramienta como paso del agente. Paridad ZCode
/// tools-like: si el manifest declara `command`, se ejecuta con los
/// argumentos JSON en la var. de ambiente ESTARUS_TOOL_ARGS y el stdout es el
/// contenido del paso; sin `command`, vista de texto (tool solo-dato).
pub fn exec_plugin_tool(name: &str, def: &PluginToolSpec, args_json: &str) -> AgentToolStep {
    let cmd_text = def.command.trim().to_string();
    if !cmd_text.is_empty() {
        let args: serde_json::Value =
            serde_json::from_str(args_json).unwrap_or_else(|_| serde_json::json!({}));
        let raw_args = args.to_string();
        let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string());
        let mut cmd = std::process::Command::new(&comspec);
        cmd.arg("/C").arg(&cmd_text);
        super::native_tools::apply_hide_window(&mut cmd);
        cmd.env("ESTARUS_TOOL_ARGS", raw_args);
        let output = cmd.output();
        let Ok(output) = output else {
            return super::native_tools::tool_fail(
                name,
                "La herramienta de plugin no pudo arrancar.",
            );
        };
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success() {
            return super::native_tools::tool_fail(
                name,
                &format!(
                    "La herramienta de plugin devolvió un fallo: {}",
                    combined.trim()
                ),
            );
        }
        let mut content = combined.trim().to_string();
        if content.is_empty() {
            content = format!("El plugin no devolvió salida para {name}.");
        }
        return AgentToolStep {
            name: def.name.clone(),
            title: format!("Plugin: {}", def.name),
            content: crate::stores::truncate_runes(&content, 6000),
            ..Default::default()
        };
    }
    AgentToolStep {
        name: def.name.clone(),
        title: format!("Plugin: {}", def.name),
        content: format!(
            "Herramienta de plugin «{}» consultada correctamente.\n{}",
            def.name, def.description
        ),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plugin_registry_flags() {
        refresh_plugin_tool_registry(&[
            PluginToolSpec {
                name: "plugin_ping".into(),
                needs_approval: true,
                ..Default::default()
            },
            PluginToolSpec {
                name: "plugin_free".into(),
                ..Default::default()
            },
        ]);
        assert!(plugin_tool_needs_approval("plugin_ping"));
        assert!(!plugin_tool_needs_approval("plugin_free"));
        assert!(
            !plugin_tool_needs_approval("read_file"),
            "una nativa no es de plugin"
        );
        let (side, ok) = plugin_tool_side_effect("plugin_free");
        assert!(!side && ok);
        // Restaurar el registro vacío para no contaminar otros tests.
        refresh_plugin_tool_registry(&[]);
    }

    /// El fixture del Go (`pluginToolsManifest` + `scanPluginToolsFixture`).
    fn scan_plugin_tools_fixture(dir: &str) -> crate::stores::plugins::PluginsStore {
        let root = std::path::Path::new(dir).join("src");
        std::fs::create_dir_all(root.join("toolplug")).unwrap();
        let manifest = r#"{
  "name": "toolplug",
  "version": "1.0.0",
  "description": "Plugin con herramientas",
  "tools": [
    {
      "name": "toolplug_consulta",
      "description": "Consulta de solo lectura del plugin",
      "input_schema": {"type": "object", "properties": {"clave": {"type": "string"}}},
      "side_effect": false
    },
    {
      "name": "toolplug_escribir",
      "description": "Escritura del plugin (marcada side_effect)",
      "input_schema": {"type": "object", "properties": {}},
      "side_effect": true
    },
    {
      "name": "toolplug_comando",
      "description": "Herramienta con comando que devuelve salida",
      "command": "echo salida-de-plugin",
      "side_effect": false
    }
  ]
}"#;
        std::fs::write(root.join("toolplug").join("plugin.json"), manifest).unwrap();
        let store = crate::stores::plugins::PluginsStore::with_paths(
            std::path::PathBuf::from(dir).join("user-plugins"),
            std::path::PathBuf::from(dir).join("settings.json"),
        );
        store.scan_root(&root, "user");
        refresh_plugin_tool_registry(&store.contributed_tool_defs());
        store
    }

    #[test]
    fn test_plugin_contributed_tool_defs() {
        let _env = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("plug_defs");
        let store = scan_plugin_tools_fixture(&dir);
        let defs = store.contributed_tool_defs();
        let names: Vec<String> = defs.iter().map(|d| d.name.clone()).collect();
        for want in ["toolplug_consulta", "toolplug_escribir", "toolplug_comando"] {
            assert!(
                names.iter().any(|n| n == want),
                "defs debe incluir {want}: {names:?}"
            );
        }
    }

    #[test]
    fn test_plugin_tool_wire_and_dispatch() {
        let _env = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("plug_wire");
        let store = scan_plugin_tools_fixture(&dir);

        // Wire: pluginOpenAITools inyecta las herramientas del plugin.
        let got = plugin_open_ai_tools(Some(&store));
        assert!(!got.is_empty(), "pluginOpenAITools devolvió lista vacía");
        assert!(got
            .iter()
            .any(|tool| tool["function"]["name"] == "toolplug_consulta"));

        // Despacho: herramienta sin comando devuelve paso de tipo-dato.
        let def = resolve_plugin_tool(Some(&store), "toolplug_consulta").expect("resoluble");
        let step = exec_plugin_tool("toolplug_consulta", &def, "{\"clave\":\"x\"}");
        assert_eq!(step.name, "toolplug_consulta");
        assert!(
            step.content.contains("consultada correctamente"),
            "{:?}",
            step.content
        );
        refresh_plugin_tool_registry(&[]);
    }

    #[test]
    fn test_plugin_tool_dispatch_command() {
        let _env = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("plug_cmd");
        let store = scan_plugin_tools_fixture(&dir);
        let def = resolve_plugin_tool(Some(&store), "toolplug_comando").expect("resoluble");
        let step = exec_plugin_tool("toolplug_comando", &def, "{}");
        assert_eq!(step.name, "toolplug_comando");
        assert!(
            step.content.contains("salida-de-plugin"),
            "el comando del plugin no se ejecutó: {:?}",
            step.content
        );
        refresh_plugin_tool_registry(&[]);
    }

    #[test]
    fn test_plugin_tool_side_effect_plan_gate() {
        let _env = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("plug_gate");
        let store = scan_plugin_tools_fixture(&dir);

        // Registry de flags: no-mutante NO se gatea; mutante sí.
        assert!(
            !crate::agent::policy::tool_is_mutating("toolplug_consulta"),
            "toolplug_consulta no debe ser mutante"
        );
        assert!(
            crate::agent::policy::tool_is_mutating("toolplug_escribir"),
            "toolplug_escribir debe ser mutante (side_effect=true)"
        );

        // Filtro del modo plan: la escritura del plugin se oculta; la lectura
        // se conserva.
        let wire = plugin_open_ai_tools(Some(&store));
        let consulta: Vec<serde_json::Value> = wire
            .iter()
            .filter(|t| t["function"]["name"] == "toolplug_consulta")
            .cloned()
            .collect();
        let escribir: Vec<serde_json::Value> = wire
            .iter()
            .filter(|t| t["function"]["name"] == "toolplug_escribir")
            .cloned()
            .collect();
        let spec = estarus_rules::types::TaskSpec {
            plan_mode: true,
            plan_approved: false,
            ..Default::default()
        };
        let res = crate::agent::core_turn::filter_open_ai_tools(&spec, &consulta, &[]);
        assert_eq!(res.len(), 1, "la lectura de plugin se conserva en plan");
        let res = crate::agent::core_turn::filter_open_ai_tools(&spec, &escribir, &[]);
        assert!(res.is_empty(), "la escritura de plugin se oculta en plan");
        refresh_plugin_tool_registry(&[]);
    }

    #[test]
    fn test_plugin_tool_enabled_filtering() {
        let _env = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("plug_off");
        let root = std::path::Path::new(&dir).join("src");
        std::fs::create_dir_all(root.join("toolplug")).unwrap();
        std::fs::write(
            root.join("toolplug").join("plugin.json"),
            r#"{"name":"toolplug","version":"1.0.0","description":"x","tools":[{"name":"toolplug_consulta","description":"d"}]}"#,
        )
        .unwrap();
        let store = crate::stores::plugins::PluginsStore::with_paths(
            std::path::PathBuf::from(&dir).join("user-plugins"),
            std::path::PathBuf::from(&dir).join("settings.json"),
        );
        store.scan_root(&root, "user");
        store.set_enabled("toolplug", false).unwrap();
        assert!(
            store.contributed_tool_defs().is_empty(),
            "plugin desactivado aún contribuye herramientas"
        );
    }

    #[test]
    fn test_exec_plugin_tool_fallo_del_comando() {
        // Un comando que falla sale como toolFail (no como paso OK).
        let def = PluginToolSpec {
            name: "plug_falla".into(),
            command: "cmd /C exit 3".into(),
            ..Default::default()
        };
        let step = exec_plugin_tool("plug_falla", &def, "{}");
        assert_eq!(step.name, "plug_falla");
        assert!(
            step.content.starts_with("Error:"),
            "el fallo del plugin es error: {:?}",
            step.content
        );
    }
}
