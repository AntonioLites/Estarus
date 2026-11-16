//! Espejo 1:1 de `internal/estaruscore/rules/reviewer.go`.

use crate::types::AgentToolStep;
use crate::types_chat::ChatToolsResult;

/// Llímite de reintentos del reviewer d'oxetivu (paridá ZCode
/// «goal_completion_verification»). ZCode ye ilimitáu; equí pon un cap de
/// seguridá per encima del cual acéptase'l stop del modelu.
pub const MAX_GOAL_REVIEWER_ROUNDS: i32 = 5;

/// El JSON que devuelve'l reviewer (ZCode v4 formatu):
/// `{"passed": bool, "reason": string, "nextAction": string}`.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct GoalReviewerVerdict {
    pub passed: bool,
    #[serde(default)] // Go: campo ausente = cadena vacía
    pub reason: String,
    #[serde(rename = "nextAction", default)]
    pub next_action: String,
}

/// Enumera les salíes de la política del reviewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalReviewerAction {
    /// l'oxetivu ta completu → el turnu termina con ésitu.
    Done,
    /// falta daqué → reinyectar «Continúa trabajando…» y siguir.
    Continue,
    /// el reviewer nun ta disponible / superáu'l llímite → confía nel stop
    /// del modelu (nunca bloquia'l turnu).
    TrustStop,
}

/// Reporta si l'última ronda model terminó llimpiu («finish reason = stop»
/// ensin llamaes de ferramientes).
pub fn model_stopped(result: &ChatToolsResult) -> bool {
    if !result.tool_calls.is_empty() {
        return false;
    }
    // finish_reason=length significa respuesta truncada: deixamos que'l
    // maquinariu de nudge empuxe más, non lo aceptemos como «done».
    if result.finish_reason == "length" {
        return false;
    }
    true
}

/// `true` cuando la ronda nun dejó NADA al llazu — ensin conteníu, ensin
/// razonamientu y ensin llamaes — y amás el motor nun emitió nada nel wire
/// (`GeneratedRunes==0`) o solo emitió dexeneración repetitiva que la
/// política de seguridá strippeó por completu (`safety_repetition`).
pub fn looks_like_empty_motor_report(result: &ChatToolsResult) -> bool {
    if !result.tool_calls.is_empty() {
        return false;
    }
    if !result.content.trim().is_empty() || !result.reasoning.trim().is_empty() {
        return false;
    }
    result.generated_runes == 0 || result.finish_reason == "safety_repetition"
}

/// Aplica la política del reviewer ensin rede (función pura, probada en
/// tests): llímite d'iteraciones, fallu de parse/rede y veredictu.
pub fn decide_goal_reviewer_action(
    verdict: &GoalReviewerVerdict,
    ok: bool,
    reviewer_rounds: i32,
) -> GoalReviewerAction {
    if !ok || reviewer_rounds >= MAX_GOAL_REVIEWER_ROUNDS {
        return GoalReviewerAction::TrustStop;
    }
    if verdict.passed {
        return GoalReviewerAction::Done;
    }
    GoalReviewerAction::Continue
}

/// Construye'l mensaxe de reinyección (ZCode v4: «Continue working toward
/// the active session goal. {nextAction}»).
pub fn goal_reviewer_nudge(next_action: &str) -> String {
    let mut next = next_action.trim().to_string();
    if next.is_empty() {
        next = "revisá el estáu en discu y aplica los cambios que falten pa cumplir l'oxetivu."
            .to_string();
    }
    format!("Continúa trabajando hacia l'oxetivu activu de la sesión. {next}")
}

/// Resume los pasos del turnu (compactu) pa'l payload del reviewer: nome ·
/// títulu · preview cortáu.
pub fn goal_reviewer_steps_summary(steps: &[AgentToolStep]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut shown = 0usize;
    for s in steps.iter().rev() {
        if shown >= 12 {
            break;
        }
        let name = s.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let mut line = format!("- {name}");
        let title = s.title.trim();
        if !title.is_empty() {
            line.push_str(": ");
            line.push_str(title);
        }
        let mut preview = s.content.trim().to_string();
        let pr: Vec<char> = preview.chars().collect();
        if pr.len() > 160 {
            let cut: String = pr[..160].iter().collect();
            preview = format!("{cut}…");
        }
        if !preview.is_empty() {
            line.push_str(" — ");
            line.push_str(&preview);
        }
        parts.push(line);
        shown += 1;
    }
    let out = parts.join("\n");
    if out.trim().is_empty() {
        "(sin aiciones rexistraes)".to_string()
    } else {
        out
    }
}

/// Estrae'l oxetivu JSON del testu del reviewer (tolera fences de markdown y
/// testu de barras) y valida que tenga la clave «passed». Basura ⇒ ok=false.
pub fn parse_goal_reviewer_result(content: &str) -> Option<GoalReviewerVerdict> {
    let mut raw = content.trim().to_string();
    if let Some(r) = raw.strip_prefix("```json") {
        raw = r.to_string();
    } else if let Some(r) = raw.strip_prefix("```") {
        raw = r.to_string();
    }
    if let Some(r) = raw.strip_suffix("```") {
        raw = r.trim().to_string();
    }
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end <= start {
        return None;
    }
    let obj = &raw[start..=end];
    serde_json::from_str(obj).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types_chat::{ChatToolCall, ChatToolCallFunction};

    // Helper call(name) del paquete Go (reviewer_units_test.go:12).
    fn call(name: &str) -> ChatToolCall {
        ChatToolCall {
            id: "c1".to_string(),
            call_type: "function".to_string(),
            function: ChatToolCallFunction {
                name: name.to_string(),
                arguments: "{}".to_string(),
            },
            ..Default::default()
        }
    }

    // Batería de contratos de reviewer.go (0.1.116): el reviewer de objetivo
    // sin red — la señal de stop del modelo, el fusible del pinchazo, la
    // política y el parseo del veredicto JSON. Fijan conducta medida, sin
    // tocar el lazo.

    #[test]
    fn test_model_stopped() {
        assert!(
            model_stopped(&ChatToolsResult {
                content: "Listo.".to_string(),
                finish_reason: "stop".to_string(),
                ..Default::default()
            }),
            "stop sin llamadas es modelo parado"
        );
        assert!(
            !model_stopped(&ChatToolsResult {
                content: "x".to_string(),
                tool_calls: vec![call("list_dir")],
                finish_reason: "tool_calls".to_string(),
                ..Default::default()
            }),
            "con llamadas no está parado"
        );
        // finish_reason=length es truncación: el nudge empuja, no es done.
        assert!(
            !model_stopped(&ChatToolsResult {
                content: "parcial".to_string(),
                finish_reason: "length".to_string(),
                ..Default::default()
            }),
            "length no es stop"
        );
        // Un finish_reason ausente sin llamadas sigue siendo stop.
        assert!(
            model_stopped(&ChatToolsResult {
                content: "y".to_string(),
                ..Default::default()
            }),
            "sin finish_reason con contenido cuenta"
        );
    }

    #[test]
    fn test_looks_like_empty_motor_report() {
        // Pinchazo de Centralita: 200 con SSE vacío — cero absoluto.
        assert!(
            looks_like_empty_motor_report(&ChatToolsResult::default()),
            "todo cero es reporte vacío"
        );
        // Con contenido o razonamiento no está vacío.
        assert!(
            !looks_like_empty_motor_report(&ChatToolsResult {
                content: "hola".to_string(),
                ..Default::default()
            }),
            "con contenido no es vacío"
        );
        assert!(
            !looks_like_empty_motor_report(&ChatToolsResult {
                reasoning: "pienso".to_string(),
                ..Default::default()
            }),
            "con razonamiento no es vacío"
        );
        // Length de verdad (GeneratedRunes>0): NO es vacío (rama de nudges del
        // Objetivo lo trata); el disfraz lo pilla safety_repetition.
        assert!(
            !looks_like_empty_motor_report(&ChatToolsResult {
                finish_reason: "length".to_string(),
                generated_runes: 42,
                ..Default::default()
            }),
            "length con runas emitidas no es vacío"
        );
        assert!(
            looks_like_empty_motor_report(&ChatToolsResult {
                finish_reason: "length".to_string(),
                generated_runes: 0,
                ..Default::default()
            }),
            "length con cero absoluto es vacío"
        );
        assert!(
            looks_like_empty_motor_report(&ChatToolsResult {
                finish_reason: "safety_repetition".to_string(),
                generated_runes: 30,
                ..Default::default()
            }),
            "degeneración strippeada es vacío"
        );
        // Con llamadas, nunca vacío.
        assert!(
            !looks_like_empty_motor_report(&ChatToolsResult {
                tool_calls: vec![call("read_file")],
                ..Default::default()
            }),
            "con llamadas no es vacío"
        );
    }

    #[test]
    fn test_decide_goal_reviewer_action() {
        // Fallo de red/parseo o límite: confía en el stop del modelo.
        assert_eq!(
            decide_goal_reviewer_action(
                &GoalReviewerVerdict {
                    passed: true,
                    ..Default::default()
                },
                false,
                0
            ),
            GoalReviewerAction::TrustStop,
            "ok=false → trust stop"
        );
        assert_eq!(
            decide_goal_reviewer_action(
                &GoalReviewerVerdict::default(),
                true,
                MAX_GOAL_REVIEWER_ROUNDS
            ),
            GoalReviewerAction::TrustStop,
            "límite → trust stop"
        );
        // Veredicto pasado → done; no pasado → continue.
        assert_eq!(
            decide_goal_reviewer_action(
                &GoalReviewerVerdict {
                    passed: true,
                    ..Default::default()
                },
                true,
                4
            ),
            GoalReviewerAction::Done,
            "passed → done"
        );
        assert_eq!(
            decide_goal_reviewer_action(
                &GoalReviewerVerdict {
                    passed: false,
                    reason: "falta js".to_string(),
                    ..Default::default()
                },
                true,
                4
            ),
            GoalReviewerAction::Continue,
            "no passed → continue"
        );
        // El límite es exacto: en rounds=4 sigue la política, en 5 ya no.
        assert_eq!(
            decide_goal_reviewer_action(
                &GoalReviewerVerdict {
                    passed: false,
                    ..Default::default()
                },
                true,
                MAX_GOAL_REVIEWER_ROUNDS - 1
            ),
            GoalReviewerAction::Continue,
            "rounds=4 sigue la política"
        );
    }

    #[test]
    fn test_goal_reviewer_nudge() {
        // Nota de port: las cadenas cara al usuario van en asturiano en la
        // línea Rust (misma estructura que la Go, léxico traducido).
        let got = goal_reviewer_nudge("añade el <script> que falta.");
        assert_eq!(
            got,
            "Continúa trabajando hacia l'oxetivu activu de la sesión. añade el <script> que falta.",
            "con nextAction: {got}"
        );
        // Sin nextAction: la directiva por defecto.
        let got = goal_reviewer_nudge("   ");
        assert!(
            got.starts_with("Continúa trabajando hacia l'oxetivu activu de la sesión. ")
                && got.contains("revisá el estáu en discu"),
            "sin nextAction: {got}"
        );
    }

    #[test]
    fn test_goal_reviewer_steps_summary() {
        assert_eq!(
            goal_reviewer_steps_summary(&[]),
            "(sin aiciones rexistraes)",
            "sin pasos"
        );
        // Nombre · título · preview; el nombre vacío se salta; los últimos 12,
        // en orden inverso de inserción (i--).
        let steps = vec![
            AgentToolStep {
                name: "".to_string(),
                title: "ignorado".to_string(),
                content: "x".to_string(),
                ..Default::default()
            },
            AgentToolStep {
                name: "write_file".to_string(),
                title: "Escribir".to_string(),
                content: "Archivo escrito correctamente.".to_string(),
                ..Default::default()
            },
            AgentToolStep {
                name: "list_dir".to_string(),
                content: "y".repeat(200),
                ..Default::default()
            },
        ];
        let got = goal_reviewer_steps_summary(&steps);
        assert!(got.starts_with("- list_dir — "), "resumen: {got}");
        assert!(
            got.contains("- write_file: Escribir — Archivo escrito correctamente."),
            "resumen: {got}"
        );
        // Preview clipado a 160+elipsis.
        assert!(
            got.contains(&format!("{}…", "y".repeat(160))) && !got.contains(&"y".repeat(161)),
            "clip del preview: {got}"
        );
        // Más de 12: solo los últimos doce (i desde el final).
        let mut muchos: Vec<AgentToolStep> = Vec::new();
        for i in 0..15 {
            muchos.push(AgentToolStep {
                name: format!("t{}", (b'A' + i as u8) as char),
                content: "ok".to_string(),
                ..Default::default()
            });
        }
        let got = goal_reviewer_steps_summary(&muchos);
        let n = got.matches('\n').count() + 1;
        assert_eq!(n, 12, "máximo 12 líneas, tengo {n} en {got}");
        assert!(
            got.starts_with("- tO — ok"),
            "va del final hacia atrás: {got}"
        );
        // Pasos con nombre en blanco no cuentan para el cupo.
        let got = goal_reviewer_steps_summary(&[
            AgentToolStep {
                name: "   ".to_string(),
                title: "t".to_string(),
                content: "x".to_string(),
                ..Default::default()
            },
            AgentToolStep {
                name: "grep".to_string(),
                content: "2 coincidencias".to_string(),
                ..Default::default()
            },
        ]);
        assert_eq!(got, "- grep — 2 coincidencias", "nombre en blanco fuera");
    }

    #[test]
    fn test_parse_goal_reviewer_result() {
        // JSON limpio.
        let v = parse_goal_reviewer_result(
            r#"{"passed": true, "reason": "todo en disco", "nextAction": ""}"#,
        )
        .expect("limpio");
        assert!(v.passed && v.reason == "todo en disco", "limpio: {v:?}");
        // Con fence de markdown.
        let v = parse_goal_reviewer_result(
            "```json\n{\"passed\": false, \"reason\": \"falta js\", \"nextAction\": \"añade el script\"}\n```",
        )
        .expect("fence json");
        assert!(
            !v.passed && v.next_action == "añade el script",
            "fence json: {v:?}"
        );
        // Con texto de barras alrededor.
        assert!(
            parse_goal_reviewer_result("Veredicto: {\"passed\": true} fin").is_some(),
            "tolera texto alrededor"
        );
        // Basura → ok=false.
        for s in ["", "sin json", "{", "}", "}{", "{\"passed\":"] {
            assert!(parse_goal_reviewer_result(s).is_none(), "{s} es basura");
        }
    }
    #[test]
    fn test_parse_goal_reviewer_result_basura() {
        assert!(parse_goal_reviewer_result("{\"passed\": true}").is_some());
        assert!(parse_goal_reviewer_result("```json\n{\"passed\": false}\n```").is_some());
        assert!(parse_goal_reviewer_result("sin llaves").is_none());
        assert!(parse_goal_reviewer_result("} {").is_none());
        assert!(parse_goal_reviewer_result("{ basura }").is_none());
        assert!(parse_goal_reviewer_result("").is_none());
    }
}
