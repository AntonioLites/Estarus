//! PTC — Programmatic Tool Calling (`run_code`), port de
//! `Estarus/internal/estarus/agent_ptc.go`.
//!
//! El modelo escribe un pequeño programa JavaScript y el motor lo ejecuta en
//! UNA ronda, llamando a las herramientas como funciones síncronas de
//! `tools`. Aquí la parte pura: topes, schema OpenAI, nombres de herramientas
//! expuestas y el clamp de timeout. El executor (`execRunCodeTool`) va con el
//! orquestador F8: pide el despacho de herramientas y un runtime JS en Rust
//! (el `goja` de Go no tiene equivalente std).

use serde_json::{json, Value};

/// `nativeToolRunCode`.
pub const NATIVE_TOOL_RUN_CODE: &str = "run_code";
/// `ptcMaxCodeRunes`.
pub const PTC_MAX_CODE_RUNES: usize = 20_000;
/// `ptcMaxToolCalls`.
pub const PTC_MAX_TOOL_CALLS: usize = 200;
/// `ptcMaxResultBytes`.
pub const PTC_MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
/// `ptcDefaultTimeout` (60 s).
pub const PTC_DEFAULT_TIMEOUT_MS: u64 = 60_000;
/// `ptcMaxTimeout` (120 s).
pub const PTC_MAX_TIMEOUT_MS: u64 = 120_000;
/// `ptcMinTimeout` (50 ms).
pub const PTC_MIN_TIMEOUT_MS: u64 = 50;
/// `ptcMaxLogsRunes`.
pub const PTC_MAX_LOGS_RUNES: usize = 8_000;
/// `ptcMaxResultRunes`.
pub const PTC_MAX_RESULT_RUNES: usize = 8_000;

/// `runCodeSchema`: descriptor OpenAI con las instrucciones de uso (el modelo
/// aprende la API aquí; no se toca el prompt base).
pub fn run_code_schema() -> Value {
    crate::agent::tools_kit::openai_function_tool(
        NATIVE_TOOL_RUN_CODE,
        "Ejecuta un programa JavaScript que llama a las herramientas como funciones síncronas de `tools` y devuelve el resultado final en UNA sola ronda. Úsalo cuando necesites muchas lecturas/búsquedas/comparaciones (bucles, filtros, agregaciones): en vez de una ronda por herramienta, aquí todo el trabajo corre dentro del programa. Reglas: las llamadas son SÍNCRONAS (sin await); cada llamada devuelve `{ok, content, title, preview}`; usa `return` al final para el resultado; `console.log` está disponible. Topes: 60s de reloj, 200 llamadas. Solo herramientas de este turno están en `tools`.",
        json!({
            "type": "object",
            "properties": {
                "code": {
                    "type": "string",
                    "description": "Programa JavaScript (sin async/await). Ejemplo: const f = tools.read_file({path: \"a.md\"}); if (f.ok) { return f.content.length + \"\"; } return \"vacio\";",
                },
                "timeout_ms": {
                    "type": "integer",
                    "description": "Opcional. Límite de reloj del programa en ms (50..120000, por defecto 60000).",
                },
            },
            "required": ["code"],
        }),
    )
}

/// `ptcToolNames`: las herramientas expuestas al programa son EXACTAMENTE las
/// que el modelo ve este turno (menos run_code), para que los filtros de tarea
/// y de remoto manden igual dentro del programa que fuera. Recibe la lista
/// ya montada por el kit (`openaiToolsForSession`).
pub fn ptc_tool_names(tools: &[Value]) -> Vec<String> {
    let mut names = Vec::new();
    for descriptor in tools {
        let Some(fn_obj) = descriptor.get("function").and_then(Value::as_object) else {
            continue;
        };
        let name = fn_obj.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() || name == NATIVE_TOOL_RUN_CODE {
            continue;
        }
        names.push(name.to_string());
    }
    names
}

/// El clamp del `timeout_ms` del programa: default 60 s, techo 120 s, suelo
/// 50 ms. Devuelve el valor en ms.
pub fn clamp_ptc_timeout(timeout_ms: i64) -> u64 {
    if timeout_ms <= 0 {
        return PTC_DEFAULT_TIMEOUT_MS;
    }
    timeout_ms.clamp(PTC_MIN_TIMEOUT_MS as i64, PTC_MAX_TIMEOUT_MS as i64) as u64
}

/// `runCodeOffered`: puerta por confianza — el perfil del modelo activo dice
/// «confianza» (motor ≥30B o override del usuario). La resolución del perfil
/// vive en el store de config (F3): `resolve_core_profile`.
pub fn run_code_offered(profile: &str) -> bool {
    profile == "confianza"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_run_code_schema() {
        let schema = run_code_schema();
        let fn_obj = schema.get("function").unwrap().as_object().unwrap();
        assert_eq!(fn_obj.get("name").and_then(Value::as_str), Some("run_code"));
        let desc = fn_obj.get("description").and_then(Value::as_str).unwrap();
        assert!(desc.contains("UNA sola ronda"));
        assert!(desc.contains("60s de reloj, 200 llamadas"));
        let params = fn_obj.get("parameters").unwrap().as_object().unwrap();
        let props = params.get("properties").unwrap().as_object().unwrap();
        assert!(props.contains_key("code") && props.contains_key("timeout_ms"));
        assert_eq!(
            params.get("required").and_then(Value::as_array).unwrap(),
            &vec![json!("code")]
        );
    }

    #[test]
    fn test_ptc_tool_names_filtra_run_code() {
        let tools = vec![
            json!({"type":"function","function":{"name":"read_file","parameters":{}}}),
            json!({"type":"function","function":{"name":"run_code","parameters":{}}}),
            json!({"type":"function","function":{"name":"grep","parameters":{}}}),
            json!({"type":"function"}),
        ];
        let got = ptc_tool_names(&tools);
        assert_eq!(got, vec!["read_file".to_string(), "grep".to_string()]);
    }

    #[test]
    fn test_clamp_ptc_timeout() {
        assert_eq!(clamp_ptc_timeout(0), PTC_DEFAULT_TIMEOUT_MS);
        assert_eq!(clamp_ptc_timeout(-5), PTC_DEFAULT_TIMEOUT_MS);
        assert_eq!(clamp_ptc_timeout(150), 150);
        assert_eq!(clamp_ptc_timeout(10), PTC_MIN_TIMEOUT_MS);
        assert_eq!(clamp_ptc_timeout(500_000), PTC_MAX_TIMEOUT_MS);
    }

    #[test]
    fn test_run_code_offered_solo_con_confianza() {
        assert!(run_code_offered("confianza"));
        assert!(!run_code_offered("red"));
        assert!(!run_code_offered(""));
        assert!(!run_code_offered("otra"));
    }
}
