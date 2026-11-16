//! Contratos del turno del motor — espejo 1:1 de `internal/estaruscore/rules/types.go`.

use serde::{Deserialize, Serialize};

/// paso observable de ejecución de una herramienta, compartido por el bucle nativo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentToolStep {
    pub name: String,
    pub title: String,
    /// resultado cara al LLM (corto, como LocalStudio/Pi)
    pub content: String,
    /// solo UI (diffs); nunca vuelve al modelo
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// etiqueta estable solo UI (comando, ruta, patrón)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// data URLs (image/png) de las herramientas de captura de pantalla
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentTurnPhase {
    #[serde(rename = "thinking")]
    Thinking,
    #[serde(rename = "calling_tools")]
    CallingTools,
    #[serde(rename = "executing")]
    Executing,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TaskKind {
    #[serde(rename = "none")]
    #[default]
    None,
    #[serde(rename = "clarify")]
    Clarify,
    #[serde(rename = "inspect")]
    Inspect,
    #[serde(rename = "file_create")]
    FileCreate,
    #[serde(rename = "file_fix")]
    FileFix,
    #[serde(rename = "general")]
    General,
}

/// Se infiere una sola vez al inicio del turno y dirige la política + los checks de done.
#[derive(Debug, Clone, Default)]
pub struct TaskSpec {
    pub kind: TaskKind,
    pub prompt: String,
    /// prompt pendiente de create/fix dende la historia cuando es follow-up
    pub create_hint: String,
    pub target_dir: String,
    /// ruta absoluta cuando se conoce
    pub target_file: String,
    /// false para file create/fix: el shell no puede editar archivos
    pub allow_shell: bool,
    /// el usuario pidió DEMOSTRAR con ejecución: cerrar «hecho» exige al menos
    /// una ejecución con salida. Independiente de AllowShell.
    pub execution_expected: bool,
    /// texto original del usuario neste turno
    pub user_asked: String,
    /// estilo ZCode: verifica l'oxetivu y auto-sigue sin preguntar
    pub goal_mode: bool,
    /// oxetivu persistente de la sesión (prompt del usuario o turno anterior)
    pub goal_text: String,
    /// PlanMode xera les mutaciones tres l'aprobación del plan.
    pub plan_mode: bool,
    pub plan_approved: bool,
    pub plan_text: String,
    /// interruptor «Modificación» del composer apagáu: les ferramientes
    ///_mutating_ tán invisibles y refugase su execución (agenti read-only).
    pub edits_disabled: bool,
    /// evita que una petición que implica cambios en discu escape pela vía
    /// xenérica de testu solu.
    pub mutation_expected: bool,
    /// calculáu dende'l contextu del modelu activu tres montar el prompt.
    pub inspect_read_token_budget: i32,
}

impl TaskSpec {
    pub fn is_file_task(&self) -> bool {
        self.kind == TaskKind::FileCreate || self.kind == TaskKind::FileFix
    }

    pub fn is_inspect_task(&self) -> bool {
        self.kind == TaskKind::Inspect
    }

    pub fn display_prompt(&self) -> String {
        if !self.create_hint.trim().is_empty() {
            return self.create_hint.clone();
        }
        self.prompt.clone()
    }
}

/// Flags del harness a nivel de sesión pa un únicu turno.
#[derive(Debug, Clone, Default)]
pub struct AgentTurnOptions {
    pub goal_mode: bool,
    pub goal_text: String,
    pub plan_mode: bool,
    pub plan_approved: bool,
    pub plan_text: String,
    pub edits_disabled: bool,
    pub session_id: String,
    pub turn_id: String,
}

/// Emitese a la UI por cada aniciu/fin de ferramienta (execución observable).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolEvent {
    pub id: String,
    /// start | end
    pub phase: String,
    pub name: String,
    pub title: String,
    /// comando, ruta, patrón — estable en Acciones
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Resultáu estructuráu de `AgentRuntime.RunTurn`.
#[derive(Debug, Clone, Default)]
pub struct TurnResult {
    pub session_id: String,
    pub turn_id: String,
    pub content: String,
    pub reasoning: String,
    pub steps: Vec<AgentToolStep>,
    pub phase: Option<AgentTurnPhase>,
    pub task_done: bool,
    /// cancel | done | failed | clarify | timeout
    pub stop_reason: String,
}

// Detección de atascos namás — non una cuota de pasos. El turno sigue hasta
// done, cancel o estos fusibles.
pub const MAX_CONSECUTIVE_ERRORS: i32 = 3;
pub const MAX_EMPTY_NUDGES: i32 = 4;
pub const MAX_THOUGHT_ONLY_ROUNDS: i32 = 6;
pub const MAX_SHELL_PER_TURN: i32 = 6;
pub const MAX_SEARCH_WITHOUT_EDIT: i32 = 4;
pub const MAX_INSPECT_TOOLS: i32 = 4;
pub const MAX_INSPECT_SEARCHES: i32 = 2;
pub const MAX_INSPECT_ROUNDS: i32 = 3;
pub const MAX_AGENT_ROUNDS: i32 = 64;
pub const MAX_INCOMPLETE_MUTATION_NUDGES: i32 = 6;
pub const MAX_LAUNCHER_STALL_ROUNDS: i32 = 40;
pub const MAX_FILE_READS_PER_TURN: i32 = 8;
/// freno del modo Objetivo/plan aprobáu
pub const MAX_GOAL_CONTINUE_NUDGES: i32 = 8;
/// llímite d'esploración readonly pre-plan
pub const MAX_PLAN_EXPLORE_ROUNDS: i32 = 6;
/// Mesma tanda entera executada que falla igual, consecutiva y ensin nada
/// distintu en mediu — nudge en 3, parada honesta en 4 (paridá OpenHands
/// stuck_detector action_error).
pub const MAX_IDENTICAL_FAIL_ROUNDS: i32 = 4;
/// Nun una tarea d'archivu que AINDA nun escribió nada: nº de rondas seguides
/// con llamaes pero ensin una sola mutación con ésitu — nudge en 7, parada
/// honesta en 10 (paridá OpenHands stuck_detector alternating, umbral 6; aquí
/// más holgáu porque la llectura previa llexítima tamién cuenta). En cuanto
/// hay UNA mutación llexítima el freno se desarma.
pub const MAX_NON_MUTATING_FILE_ROUNDS: i32 = 10;
