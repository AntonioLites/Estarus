//! Registro de herramientas contribuidas por plugins, port de
//! `Estarus/internal/estarus/agent_plugin_tools.go` (la parte del registro de
//! flags que consumen los gates libres). El resto del fichero — esquema
//! OpenAI y despacho — llega con F5.7e.

use std::collections::HashMap;
use std::sync::RwLock;

/// La vista interna de una herramienta de plugin (`pluginToolFlag`):
/// sideEffect marca escritura (prohibida en modo plan pre-aprobación).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PluginToolFlag {
    pub side_effect: bool,
    pub needs_approval: bool,
}

/// El spec declarado por el plugin (en Go, `pluginToolSpec`, campos usados aquí).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginToolSpec {
    pub name: String,
    #[serde(default)]
    pub command: String,
    pub side_effect: bool,
    pub needs_approval: bool,
}

static PLUGIN_TOOL_FLAGS: RwLock<Option<HashMap<String, PluginToolFlag>>> = RwLock::new(None);

/// `refreshPluginToolRegistry`: reconstruye el registro (nombres normalizados).
/// Lo llama la sincronización de plugins (enabled/instalación) y plugins_store.start.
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
}
