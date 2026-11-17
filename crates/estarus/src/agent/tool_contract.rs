//! Contrato de salida de herramientas, port de
//! `Estarus/internal/estarus/agent_tool_contract.go` (paridad pragmática del
//! output schema de DeepSeek Harness): el modelo nunca ve un resultado vacío
//! ni desbordado.

use estarus_rules::natives::normalize_native_tool_name;

/// `toolResultMaxRunes`.
pub const TOOL_RESULT_MAX_RUNES: usize = 64 * 1024;

/// `applyToolResultContract`: normaliza la salida de cualquier herramienta.
pub fn apply_tool_result_contract(name: &str, result: &str) -> String {
    let name = normalize_native_tool_name(name);
    if result.trim().is_empty() {
        return format!(
            "[{name} terminó sin salida: la operación no devolvió contenido. \
             Si esperabas datos, revisa la ruta o los argumentos y reintenta de otra forma.]"
        );
    }
    if result.chars().count() > TOOL_RESULT_MAX_RUNES {
        format!(
            "{}\n[contrato de salida: resultado recortado al límite de {} caracteres]",
            super::truncate_head_chars(result, TOOL_RESULT_MAX_RUNES),
            TOOL_RESULT_MAX_RUNES
        )
    } else {
        result.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contrato_salida_herramientas() {
        let got = apply_tool_result_contract("read_file", "   \n\t ");
        assert!(
            got.starts_with("[read_file terminó sin salida"),
            "un resultado vacío debía canjearse por aviso: {got:?}"
        );
        assert_eq!(
            apply_tool_result_contract("grep", "resultados normales"),
            "resultados normales",
            "un resultado normal debía pasar intacto"
        );
        let long = "x".repeat(70_000);
        let got = apply_tool_result_contract("find", &long);
        assert!(
            got.chars().count() <= 64 * 1024 + 200,
            "el resultado gigante debía recortarse ({} runes)",
            got.chars().count()
        );
        assert!(
            got.ends_with("caracteres]"),
            "el recorte debía llevar aviso del contrato"
        );
    }
}
