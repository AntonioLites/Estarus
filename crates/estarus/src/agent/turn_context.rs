//! Identidad y contexto del turno, port de
//! `Estarus/internal/estarus/agent_turn_context.go`.
//!
//! El `context.Context` de Go lleva la identidad (sesión/turno), el spec, el
//! modelo y la raíz sembrada; aquí todo eso es un struct explícito
//! `TurnContext` que viaja por parámetro — lo mismo sin valores ocultos.

use std::sync::atomic::{AtomicU64, Ordering};

use estarus_rules::types::TaskSpec;
use estarus_runtime as runtime;

/// La identidad inmutable del turno (en Go, `turnIdentity`): mantiene los
/// eventos tardíos de un turno viejo atribuibles a su turno de origen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnIdentity {
    pub session_id: String,
    pub turn_id: String,
}

impl TurnIdentity {
    pub fn new(session_id: &str, turn_id: &str) -> Self {
        Self {
            session_id: session_id.trim().to_string(),
            turn_id: turn_id.trim().to_string(),
        }
    }

    /// ¿La identidad no trae nada (llamadas sintéticas, pruebas)?
    pub fn is_empty(&self) -> bool {
        self.session_id.is_empty() && self.turn_id.is_empty()
    }
}

/// El contexto del turno (el sustituto explícito de los context values de Go).
#[derive(Debug, Clone, Default)]
pub struct TurnContext {
    pub identity: TurnIdentity,
    pub task_spec: Option<TaskSpec>,
    /// El modelo activo del turno: el kit de acciones (subagent, preguntas)
    /// usa EL MISMO modelo, no un default global.
    pub agent_model: Option<String>,
    /// La raíz del turno sembrada (R35): el preview del stream viaja sin App
    /// y sin ella recae en la pista global.
    pub turn_root: Option<String>,
    /// El análogo de `ctx.Err()` de Go: la bandera de cancelación del turno.
    pub cancelled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl TurnContext {
    pub fn with_identity(session_id: &str, turn_id: &str) -> Self {
        Self {
            identity: TurnIdentity::new(session_id, turn_id),
            ..Default::default()
        }
    }

    pub fn with_agent_model(mut self, model: &str) -> Self {
        let model = model.trim().to_string();
        self.agent_model = if model.is_empty() { None } else { Some(model) };
        self
    }

    pub fn with_task_spec(mut self, spec: TaskSpec) -> Self {
        self.task_spec = Some(spec);
        self
    }

    pub fn with_turn_root(mut self, root: &str) -> Self {
        let root = root.trim().to_string();
        self.turn_root = Some(root);
        self
    }

    pub fn agent_model(&self) -> String {
        self.agent_model.clone().unwrap_or_default()
    }

    /// `turnRootFromContext`.
    pub fn turn_root(&self) -> Option<String> {
        self.turn_root.clone().filter(|r| !r.is_empty())
    }

    /// ¿El turno quedó cancelado (el `ctx.Err() != nil` de Go)?
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
            .as_ref()
            .map(|f| f.load(std::sync::atomic::Ordering::SeqCst))
            .unwrap_or(false)
    }
}

/// `runtimeEventSequence`: el orden correlacionado de los eventos.
static RUNTIME_EVENT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// `canEmitEvents`: ¿hay un runtime de UI real capaz de recibir eventos? El
/// shim de Tauri (F8/F9) pone el flag `wails_active` cuando arranca; en
/// contextos sin UI no se emite.
pub fn can_emit_events() -> bool {
    runtime::wails_active()
}

/// `emitTurnEvent`: el único escritor de eventos que usa el runtime del turno.
/// Los nombres de evento existentes se conservan por compatibilidad con la UI,
/// y cada payload va correlacionado y ordenado.
pub fn emit_turn_event(ctx: &TurnContext, name: &str, mut payload: serde_json::Value) {
    if let Some(obj) = payload.as_object_mut() {
        if !ctx.identity.session_id.is_empty() {
            obj.insert(
                "session_id".into(),
                serde_json::Value::String(ctx.identity.session_id.clone()),
            );
        }
        if !ctx.identity.turn_id.is_empty() {
            obj.insert(
                "turn_id".into(),
                serde_json::Value::String(ctx.identity.turn_id.clone()),
            );
        }
        obj.insert(
            "event_id".into(),
            serde_json::Value::from(RUNTIME_EVENT_SEQUENCE.fetch_add(1, Ordering::SeqCst) + 1),
        );
        obj.insert(
            "at".into(),
            serde_json::Value::String(crate::stores::now_rfc3339()),
        );
    }
    // El shim no-op de estarus-runtime (F8/F9 lo conectan a la ventana real).
    let _ = name;
    if can_emit_events() {
        runtime::events_emit(name, &[payload]);
    }
}
