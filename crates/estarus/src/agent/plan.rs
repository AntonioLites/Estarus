//! El modo plan del agente, port de `Estarus/internal/estarus/agent_plan.go`.
//!
//! La persistencia (propuesta + fecha límite en la sesión) corre sobre el
//! `CoworkStore` de F3 con `with_session_mut`. El gate admite varias
//! propuestas pendientes en paralelo (una por sesión): cambiar de vista,
//! varias sesiones o un reinicio no pierden una aprobación pendiente.
//! `executeApprovedPlan`, `spanishPlan` y `runPlanTurn` van con el orquestador
//! (F8) porque dependen del proveedor y del lazo.

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use estarus_rules::plan::{PendingPlanState, PlanProposal};
use std::time::Duration;

use crate::stores::cowork::{CoworkStore, PLAN_APPROVAL_TIMEOUT_SECS};

/// El plan se puede aprobar cuando el usuario vuelva (paridad ZCode): 24 h
/// cubre «cerró Estarus y vuelvo luego».
pub fn plan_approval_timeout_secs() -> u64 {
    PLAN_APPROVAL_TIMEOUT_SECS as u64
}

struct PendingPlanApproval {
    reply: mpsc::Sender<bool>,
}

/// El gate de aprobaciones (`planApprovalGate`), pendientes por sesión.
pub struct PlanApprovalGate {
    inner: Mutex<HashMap<String, PendingPlanApproval>>,
}

impl PlanApprovalGate {
    /// `newPlanApprovalGate`.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, PendingPlanApproval>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `registerPlanApproval` (R62): si la sesión ya tenía un waiter aparcado,
    /// se cierra primero como «reemplazada» — al sobrescribir, el anterior se
    /// quedaba huérfano hasta las 24 h esperando una tarjeta que ya no estaba.
    pub fn register(&self, session_id: &str, reply: mpsc::Sender<bool>) {
        let previous = {
            let mut inner = self.lock();
            let prev = inner.get(session_id).map(|p| p.reply.clone());
            inner.insert(session_id.to_string(), PendingPlanApproval { reply });
            prev
        };
        if let Some(reply) = previous {
            let _ = reply.send(false); // reemplazada: se cierra como rechazo
        }
    }

    /// `resolvePlanPending` (dueño-en-dueño: solo se borra si sigue siendo el suyo).
    pub fn resolve(&self, session_id: &str) -> Option<mpsc::Sender<bool>> {
        self.lock().remove(session_id).map(|p| p.reply)
    }

    /// `ResolveAgentPlanApproval` (la decisión de la UI). Devuelve la respuesta
    /// enviada al waiter, si había.
    pub fn resolve_agent_plan_approval(&self, session_id: &str, approve: bool) -> bool {
        let session_id = session_id.trim();
        if let Some(reply) = self.resolve(session_id) {
            let _ = reply.send(approve);
            return true;
        }
        false
    }
}

impl Default for PlanApprovalGate {
    fn default() -> Self {
        Self::new()
    }
}

/// `sessionPlanMode`: ¿el toggle del plan está ON en la sesión?
pub fn session_plan_mode(store: &CoworkStore, session_id: &str) -> bool {
    store
        .sessions_snapshot()
        .iter()
        .any(|s| s.id == session_id && s.plan_mode)
}

/// `sessionPlanApproval` (el estado persistido de la sesión).
pub fn session_plan_approval(store: &CoworkStore, session_id: &str) -> (bool, String) {
    for s in store.sessions_snapshot() {
        if s.id == session_id {
            return (s.plan_approved, s.plan_text.clone());
        }
    }
    (false, String::new())
}

/// La propuesta persistida (`PlanSessionRecord` interno del Go) — serializable
/// para el campo `plan_proposal` de la sesión.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredPlanProposal {
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

impl StoredPlanProposal {
    fn from_proposal(plan: &PlanProposal) -> Self {
        serde_json::from_value(serde_json::to_value(plan).unwrap_or_default()).unwrap_or_default()
    }

    /// El reverso: del JSON persistido al PlanProposal (lo usará el
    /// orquestador para re-ejecutar planes aprobados tras reinicio, F8).
    #[allow(dead_code)]
    fn to_proposal(&self) -> PlanProposal {
        serde_json::from_value(serde_json::to_value(self).unwrap_or_default()).unwrap_or_default()
    }
}

/// `persistSessionPlan`: guarda (pendiente o aprobado) el plan en la sesión,
/// con fecha límite si sigue pendiente.
pub fn persist_session_plan(
    store: &CoworkStore,
    session_id: &str,
    plan: &PlanProposal,
    approved: bool,
) {
    let proposal_json =
        serde_json::to_string(&StoredPlanProposal::from_proposal(plan)).unwrap_or_default();
    let expires_at = if approved {
        0
    } else {
        // `UnixMilli` de Go: la fecha límite viaja en milisegundos.
        now_millis() + PLAN_APPROVAL_TIMEOUT_SECS * 1000
    };
    let raw = plan.raw.trim().to_string();
    store.with_session_mut(session_id, &mut |s| {
        s.plan_approved = approved;
        s.plan_text = raw.clone();
        s.plan_proposal = proposal_json.clone();
        s.plan_expires_at = expires_at;
    });
}

/// `clearPendingPlan` (rechazo o expiración).
pub fn clear_pending_plan(store: &CoworkStore, session_id: &str) {
    store.with_session_mut(session_id, &mut |s| {
        s.plan_proposal = String::new();
        s.plan_expires_at = 0;
        s.plan_text = String::new();
        s.plan_approved = false;
    });
}

/// `resetPlanAfterCompletion` (paridad ZCode: plan mode es per-turno; NO toca
/// `plan_mode`, el toggle del usuario se conserva).
pub fn reset_plan_after_completion(store: &CoworkStore, session_id: &str) {
    store.with_session_mut(session_id, &mut |s| {
        s.plan_approved = false;
        s.plan_text = String::new();
        s.plan_proposal = String::new();
        s.plan_expires_at = 0;
    });
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// `pendingSessionPlan`: la propuesta pendiente no expirada, si existe.
pub fn pending_session_plan(store: &CoworkStore, session_id: &str) -> Option<PlanProposal> {
    let now = now_millis();
    for s in store.sessions_snapshot() {
        if s.id != session_id || !s.plan_mode || s.plan_approved {
            continue;
        }
        if s.plan_expires_at <= 0 || s.plan_expires_at <= now {
            continue;
        }
        let mut proposal: PlanProposal = serde_json::from_str(&s.plan_proposal).unwrap_or_default();
        if proposal.raw.is_empty() {
            proposal.raw = s.plan_text.clone();
        }
        return Some(proposal);
    }
    None
}

/// `PendingPlanStates`: las propuestas pendientes no expiradas (la UI
/// restaura tarjetas/barra tras reiniciar Estarus).
pub fn pending_plan_states(store: &CoworkStore) -> Vec<PendingPlanState> {
    let now = now_millis();
    let mut out = Vec::new();
    for s in store.sessions_snapshot() {
        if !s.plan_mode || s.plan_approved {
            continue;
        }
        if s.plan_expires_at <= 0 || s.plan_expires_at <= now {
            continue;
        }
        let mut proposal: PlanProposal = serde_json::from_str(&s.plan_proposal).unwrap_or_default();
        if proposal.raw.is_empty() {
            proposal.raw = s.plan_text.clone();
        }
        out.push(PendingPlanState {
            session_id: s.id.clone(),
            turn_id: s.active_turn_id.clone(),
            plan: proposal,
        });
    }
    out
}

/// `GetPendingPlan` (binding): la propuesta pendiente de una sesión, o `None`.
pub fn get_pending_plan(store: &CoworkStore, session_id: &str) -> Option<PendingPlanState> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return None;
    }
    pending_plan_states(store)
        .into_iter()
        .find(|state| state.session_id == session_id)
}

/// `awaitPlanApproval` sin App: emite el plan a la UI y espera la decisión.
/// `can_emit_events` false (tests/headless) → aprobación inmediata — nunca
/// bloqueamos el turno 24 h sin salida. `wait_left_secs` limita la espera a lo
/// que queda de la propuesta persistida (caso reinicio); 0 usa el plazo completo.
/// Devuelve `Err` si el turno quedó cancelado (el Stop de Go cierra la espera).
#[allow(clippy::too_many_arguments)]
pub fn await_plan_approval(
    gate: &PlanApprovalGate,
    store: Option<&CoworkStore>,
    can_emit_events: bool,
    session_id: &str,
    turn_id: &str,
    plan: &PlanProposal,
    is_cancelled: impl Fn() -> bool,
    wait_left_secs: u64,
) -> Result<bool, String> {
    let session_id = session_id.trim().to_string();
    // Sin UI que pueda clickar «Aprobar»: la aprobación es inmediata.
    if !can_emit_events {
        return Ok(true);
    }
    let (tx, rx) = mpsc::channel();
    gate.register(&session_id, tx);

    // El evento de UI solo con contexto válido (tests/headless lo ignoran).
    if can_emit_events {
        super::turn_context::emit_turn_event(
            &super::TurnContext::with_identity(&session_id, turn_id),
            "agent:plan-approval",
            serde_json::json!({
                "session_id": session_id,
                "turn_id": turn_id,
                "plan": plan,
            }),
        );
    }

    // La espera se limita a lo que queda de la propuesta si fue persistida antes.
    let mut wait = if wait_left_secs == 0 {
        PLAN_APPROVAL_TIMEOUT_SECS as u64
    } else {
        wait_left_secs
    };
    if let Some(store) = store {
        for s in store.sessions_snapshot() {
            if s.id == session_id && s.plan_expires_at > 0 {
                let left = (s.plan_expires_at - now_millis()) / 1000;
                if left <= 0 {
                    wait = 0;
                } else if (left as u64) < wait {
                    wait = left as u64;
                }
                break;
            }
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(wait);
    loop {
        if is_cancelled() {
            gate.resolve(&session_id);
            return Err("generación detenida".to_string());
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok(approved) => {
                gate.resolve(&session_id);
                return Ok(approved);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                gate.resolve(&session_id);
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::cowork::CoworkStore;
    use crate::tests_support::temp_dir;

    fn store_at(dir: &str) -> CoworkStore {
        let s = CoworkStore::with_dir(std::path::Path::new(dir).join("cowork"));
        s.set_sessions_for_tests(vec![crate::stores::cowork::CoworkSession {
            id: "ses-1".to_string(),
            plan_mode: true,
            ..Default::default()
        }]);
        s
    }

    fn proposal() -> PlanProposal {
        PlanProposal {
            raw: "<!--PLAN-->\nObjetivo: crear notas.md\nPasos:\n- escribir\nArchivos:\n- notas.md"
                .to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_persist_y_pending_plan() {
        let dir = temp_dir("plan_persist");
        let s = store_at(&dir);
        // Persistir pendiente: con fecha límite.
        persist_session_plan(&s, "ses-1", &proposal(), false);
        assert!(!session_plan_approval(&s, "ses-1").0);
        let pending = pending_session_plan(&s, "ses-1").expect("la propuesta pendiente vive");
        assert!(pending.raw.contains("notas.md"));
        assert!(get_pending_plan(&s, "ses-1").is_some());
        // La expiración corta: PendingPlanStates pierde la propuesta vieja.
        persist_session_plan(&s, "ses-1", &proposal(), false);
        clear_pending_plan(&s, "ses-1");
        assert!(pending_session_plan(&s, "ses-1").is_none());
        assert!(get_pending_plan(&s, "ses-1").is_none());
        // Aprobada: se guarda sin fecha y pending no la ve.
        persist_session_plan(&s, "ses-1", &proposal(), true);
        assert!(session_plan_approval(&s, "ses-1").0);
        assert!(pending_session_plan(&s, "ses-1").is_none());
    }

    #[test]
    fn test_reset_after_completion_no_toca_plan_mode() {
        let dir = temp_dir("plan_reset");
        let s = store_at(&dir);
        persist_session_plan(&s, "ses-1", &proposal(), false);
        reset_plan_after_completion(&s, "ses-1");
        assert!(!session_plan_approval(&s, "ses-1").0);
        assert!(session_plan_mode(&s, "ses-1"), "el toggle se conserva");
        assert!(pending_plan_states(&s).is_empty());
    }

    #[test]
    fn test_pending_plan_states_varias_sesiones() {
        let dir = temp_dir("plan_states");
        let s = CoworkStore::with_dir(std::path::Path::new(&dir).join("cowork"));
        s.set_sessions_for_tests(vec![
            crate::stores::cowork::CoworkSession {
                id: "a".into(),
                plan_mode: true,
                ..Default::default()
            },
            crate::stores::cowork::CoworkSession {
                id: "b".into(),
                plan_mode: true,
                active_turn_id: "turn-b".into(),
                ..Default::default()
            },
            // Sesión sin plan mode: nunca entra.
            crate::stores::cowork::CoworkSession {
                id: "c".into(),
                ..Default::default()
            },
        ]);
        persist_session_plan(&s, "a", &proposal(), false);
        persist_session_plan(&s, "b", &proposal(), false);
        let states = pending_plan_states(&s);
        assert_eq!(states.len(), 2);
        assert!(states
            .iter()
            .any(|p| p.session_id == "b" && p.turn_id == "turn-b"));
        // GetPendingPlan por sesión.
        assert!(get_pending_plan(&s, "a").is_some());
        assert!(get_pending_plan(&s, "c").is_none());
    }

    #[test]
    fn test_gate_register_reemplaza_al_anterior() {
        let gate = PlanApprovalGate::new();
        let (tx1, rx1) = mpsc::channel();
        gate.register("ses", tx1);
        // Un segundo registro cierra el primero como rechazo (R62).
        let (tx2, rx2) = mpsc::channel();
        gate.register("ses", tx2);
        assert_eq!(rx1.recv_timeout(Duration::from_millis(100)), Ok(false));
        // La decisión de la UI llega al vivo.
        assert!(gate.resolve_agent_plan_approval("ses", true));
        assert_eq!(rx2.recv_timeout(Duration::from_millis(100)), Ok(true));
        // Sin waiter: la decisión no llega a nadie (el orquestador revisa la
        // propuesta persistida y la ejecuta o limpia).
        assert!(!gate.resolve_agent_plan_approval("ses", true));
    }

    #[test]
    fn test_await_sin_ui_aprueba_inmediato() {
        let gate = PlanApprovalGate::new();
        let got = await_plan_approval(
            &gate,
            None,
            false, // sin eventos → tests/headless: inmediato
            "ses",
            "turn",
            &proposal(),
            || false,
            0,
        );
        assert_eq!(got, Ok(true));
    }

    #[test]
    fn test_await_cancelacion() {
        let gate = PlanApprovalGate::new();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&cancelled);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let got = await_plan_approval(
            &gate,
            None,
            true,
            "ses",
            "turn",
            &proposal(),
            || cancelled.load(std::sync::atomic::Ordering::SeqCst),
            30,
        );
        assert!(got.is_err(), "el Stop cierra la espera con error");
    }
}
