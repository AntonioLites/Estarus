//! El reviewer semántico del objetivo, port de
//! `Estarus/internal/estarus/agent_reviewer_app.go` (`runGoalReviewer`): una
//! llamada SIN herramientas que audita el transcripto del turno y devuelve
//! SOLO JSON (paridad ZCode v4 «goal_completion_verification»).
//!
//! El montaje del prompt es puro; la llamada al proveedor va como seam
//! (`complete`) que el orquestador F8 conecta a `agentProvider().CompleteTools`
//! con su timeout de 45 s.

use estarus_rules::done::resolve_target_file;
use estarus_rules::goal::goal_missing_reason;
use estarus_rules::reviewer::{goal_reviewer_steps_summary, GoalReviewerVerdict};
use estarus_rules::types::AgentToolStep;
use estarus_rules::types::TaskSpec;
use estarus_rules::types_chat::ChatMessage;

/// La llamada al proveedor del reviewer (sin herramientas): devuelve el
/// content del resultado o `None` si falló (en Go, `err != nil` → sin
/// veredicto).
pub type ReviewerComplete<'a> = &'a mut dyn FnMut(&[ChatMessage]) -> Option<String>;

/// El system del reviewer, verbatim del Go.
pub const GOAL_REVIEWER_SYSTEM: &str = "Actúa como verificador de finalización del objetivo del usuario (goal_completion_verification en ZCode). Decide si el objetivo activo de la sesión está REALMENTE completo del punto de vista del usuario, revisando las acciones ejecutadas y el estado en disco. Si el objetivo está completo devuelve {\"passed\":true,\"reason\":\"...\"}. Si falta algo devuelve {\"passed\":false,\"reason\":\"qué falta, en español\",\"nextAction\":\"instrucción concreta en español para que el agente continúe hacia el objetivo\"}. Devuelve SOLO un objeto JSON válido sin markdown, sin comentarios ni texto adicional.";

/// `goalReviewerVerdict` → parse de la respuesta.
pub fn parse_verdict(content: &str) -> Option<GoalReviewerVerdict> {
    estarus_rules::reviewer::parse_goal_reviewer_result(content)
}

/// `runGoalReviewer` con la llamada al proveedor inyectada. `None` si el
/// proveedor falló (en Go, `ok == false`).
pub fn run_goal_reviewer_with(
    spec: &TaskSpec,
    steps: &[AgentToolStep],
    base_messages: &[ChatMessage],
    recap: &str,
    complete: ReviewerComplete<'_>,
) -> Option<GoalReviewerVerdict> {
    let messages = goal_reviewer_messages(spec, steps, base_messages, recap);
    let result = complete(&messages)?;
    parse_verdict(&result)
}

/// El montaje del prompt del reviewer (el `strings.Builder` del Go).
pub fn goal_reviewer_messages(
    spec: &TaskSpec,
    steps: &[AgentToolStep],
    base_messages: &[ChatMessage],
    recap: &str,
) -> Vec<ChatMessage> {
    let path = resolve_target_file(spec, steps);
    let mut b = String::from("Objetivo activo de la sesión: ");
    let goal = spec.goal_text.trim();
    if !goal.is_empty() {
        b.push_str(goal);
    } else {
        b.push_str(spec.display_prompt().trim());
    }
    if !path.is_empty() {
        b.push_str("\nArchivo destino: ");
        b.push_str(&path);
    }
    b.push_str("\n\nAcciones ejecutadas en este turno:\n");
    b.push_str(&goal_reviewer_steps_summary(steps));
    let reason = goal_missing_reason(spec, &path);
    if !reason.is_empty() {
        b.push_str("\n\nEstado en disco (posibles carencias): ");
        b.push_str(&reason);
    } else if !path.is_empty() {
        b.push_str("\n\nEl archivo en disco no presenta carencias detectables.");
    }
    // turn2-0160: el reviewer solo veía «apply_patch: Parche aplicado: 1
    // fragmento(s)» — un parche cosmético pasaba por cumplido. Se le muestra
    // el archivo real (capado) para que el veredicto se apoye en el contenido.
    if !path.is_empty() {
        if let Ok(raw) = std::fs::read(&path) {
            let raw = String::from_utf8_lossy(&raw).to_string();
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                b.push_str("\n\nContenido actual del archivo (puede estar recortado):\n```\n");
                b.push_str(&estarus_rules::partial::truncate_head_chars(trimmed, 6000));
                b.push_str("\n```");
            }
        }
    }
    let recap = recap.trim();
    if !recap.is_empty() {
        b.push_str("\n\nÚltima respuesta del modelo: ");
        b.push_str(recap);
    }
    let mut messages = base_messages.to_vec();
    messages.push(ChatMessage {
        role: "system".to_string(),
        content: GOAL_REVIEWER_SYSTEM.to_string(),
        ..Default::default()
    });
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: b,
        ..Default::default()
    });
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;
    use estarus_rules::types::{TaskKind, TaskSpec};

    #[test]
    fn test_run_goal_reviewer_scripted_no_tools() {
        // Espejo de TestRunGoalReviewerScriptedNoTools: el provider grabado
        // devuelve el veredicto y no debe llevar herramientas.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            goal_mode: true,
            goal_text: "Web con timeline de Mesopotamia".to_string(),
            ..Default::default()
        };
        let steps = vec![AgentToolStep {
            name: estarus_rules::natives::NATIVE_TOOL_APPLY_PATCH.to_string(),
            content: "OK\nRuta: index.html".to_string(),
            ..Default::default()
        }];
        let base = vec![ChatMessage {
            role: "user".to_string(),
            content: "crea la web".to_string(),
            ..Default::default()
        }];
        let mut carried_tools: Option<Vec<ChatToolMarker>> = None;
        let verdict = run_goal_reviewer_with(&spec, &steps, &base, "Listo.", &mut |msgs| {
            carried_tools = Some(
                msgs.iter()
                    .filter(|m| m.role == "tool")
                    .map(|_| ChatToolMarker)
                    .collect(),
            );
            Some(
                "{\"passed\":false,\"reason\":\"Falta timeline\",\"nextAction\":\"añade la timeline\"}"
                    .to_string(),
            )
        });
        let verdict = verdict.expect("reviewer scripted debe parsear el veredicto");
        assert!(!verdict.passed);
        assert_eq!(verdict.reason, "Falta timeline");
        assert_eq!(verdict.next_action, "añade la timeline");
        assert!(
            carried_tools.unwrap().is_empty(),
            "el reviewer no debe llevar herramientas"
        );
    }

    /// Marcador de tipología para el checker del test (sin dependencias).
    struct ChatToolMarker;

    #[test]
    fn test_prompt_del_reviewer_con_archivo() {
        // El prompt muestra el objetivo, el destino, las acciones y el cuerpo
        // real del archivo capado a 6000 runes (turn2-0160).
        let dir = temp_dir("reviewer_prompt");
        let path = format!("{dir}\\index.html");
        std::fs::write(&path, "<!DOCTYPE html><html><body>ok</body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            goal_mode: true,
            goal_text: "Web con timeline".to_string(),
            target_file: path.clone(),
            ..Default::default()
        };
        let steps = vec![AgentToolStep {
            name: "apply_patch".to_string(),
            content: "Parche aplicado\nRuta: index.html".to_string(),
            ..Default::default()
        }];
        let msgs = goal_reviewer_messages(&spec, &steps, &[], "Listo.");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "system");
        assert!(msgs[0].content.contains("goal_completion_verification"));
        let user = &msgs[1].content;
        assert!(user.contains("Objetivo activo de la sesión: Web con timeline"));
        assert!(user.contains("Archivo destino: "));
        assert!(user.contains("Acciones ejecutadas en este turno:"));
        assert!(user.contains("Contenido actual del archivo"));
        assert!(user.contains("ok</body>"));
        assert!(user.contains("Última respuesta del modelo: Listo."));
    }

    #[test]
    fn test_prompt_sin_archivo_sin_recap() {
        let spec = TaskSpec {
            kind: TaskKind::General,
            prompt: "explica X".to_string(),
            ..Default::default()
        };
        let msgs = goal_reviewer_messages(&spec, &[], &[], "   ");
        let user = &msgs[1].content;
        assert!(user.contains("explica X"), "caer al display prompt");
        assert!(!user.contains("Archivo destino"));
        assert!(
            !user.contains("Última respuesta del modelo"),
            "recap vacío fuera"
        );
    }
}
