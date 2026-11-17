//! La máquina de estados del turno, port de
//! `Estarus/internal/estarus/agent_turn_state.go` (hoja de ruta §4): el estado
//! por turno que antes eran diecisiete variables sueltas en el lazo. Los tres
//! métodos con decisión son invariables de comportamiento, auditables y
//! testables aparte del lazo.

use estarus_rules::natives::normalize_native_tool_name;
use estarus_rules::types::AgentToolStep;
use estarus_rules::types_chat::ChatToolCall;

/// El estado del turno (en Go, `coreTurnState`).
#[derive(Debug, Clone, Default)]
pub struct CoreTurnState {
    pub round_errors: i32,
    pub empty_nudges: i32,
    pub thought_only_rounds: i32,
    pub shell_count: i32,
    pub disable_think: bool,
    pub search_nudge_sent: bool,
    pub incomplete_mutation_nudges: i32,
    pub inspect_rounds: i32,
    pub inspect_final_nudge_sent: bool,
    pub reviewer_rounds: i32,
    pub goal_continue_rounds: i32,
    pub plan_explore_rounds: i32,
    pub plan_explore_nudge_sent: bool,
    pub tools_unsupported_tried: bool,
    pub last_batch_sig: String,
    pub batch_streak: i32,
    /// La tanda ANTERIOR con la misma firma entera fue fallos (A2, bitácora
    /// 06/10): un repetido tras fallos no es estancamiento — la racha se
    /// reinicia y la llamada se ejecuta.
    pub last_batch_failed: bool,
    /// Racha de la MISMA tanda ejecutada que falló ENTERA, consecutiva y sin
    /// nada distinto en medio (paridad OpenHands stuck_detector action_error:
    /// nudge en 3, stop en 4).
    pub last_fail_sig: String,
    pub fail_streak: i32,
    /// Rondas consecutivas con llamadas de herramienta en una tarea de archivo
    /// que todavía no escribió nada con éxito (paridad OpenHands alternating).
    pub non_mut_streak: i32,
    /// Caché del resumen semántico de compactación: mismo tramo colapsado →
    /// mismo resumen, sin nueva llamada al motor.
    pub compaction_key: String,
    pub compaction_summary: String,
    /// El usuario ya respondió una pregunta estructurada (ask_user) a mitad de
    /// turno: su respuesta es nueva instrucción y el cierre «clarify» deja de
    /// aplicar (bug 06/10).
    pub ask_answered: bool,
    /// Longitud de la lista de pasos cuando llegó la respuesta: sin NINGUNA
    /// herramienta desde entonces, el lazo empuja en vez de aceptar el cierre.
    pub ask_answered_at_steps: i32,
}

/// La firma de la tanda de la ronda para el rompe-firmas. El «thought» NO
/// entra (bug 11/10, session-d152d68a): el razonamiento encadenado traía
/// texto nuevo cada ronda y la firma jamás casaba. Se firma solo el trabajo
/// real; una tanda solo-pensamiento se sigue firmando completa.
pub fn batch_signature(calls: &[ChatToolCall]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(calls.len());
    let mut all: Vec<String> = Vec::with_capacity(calls.len());
    for call in calls {
        let cname = normalize_native_tool_name(&call.function.name);
        let piece = format!("{}({})", cname, call.function.arguments);
        all.push(piece.clone());
        if cname != "thought" {
            parts.push(piece);
        }
    }
    if parts.is_empty() {
        return all.join(" && ");
    }
    parts.join(" && ")
}

/// `isHookFailureStep` (hooks_runtime.go): el formato de paso fallido.
pub fn is_hook_failure_step(step: &AgentToolStep) -> bool {
    step.content.trim().starts_with("Error:")
}

impl CoreTurnState {
    /// `toolChoiceForRound`: ¿la ronda EXIGE herramientas? Solo en modo red y
    /// mientras el proveedor no haya demostrado que no sabe de herramientas;
    /// en modo confianza el modelo competente decide solo.
    pub fn tool_choice_for_round(&self, need_tools: bool, trust: bool) -> String {
        if need_tools && !self.tools_unsupported_tried && !trust {
            return "required".to_string();
        }
        String::new()
    }

    /// `takeShell`: cuenta una llamada de shell y dice si va bloqueada — sin
    /// permiso de shell o pasando el tope por turno, fuera.
    pub fn take_shell(&mut self, allow_shell: bool, limit: i32) -> bool {
        self.shell_count += 1;
        !allow_shell || self.shell_count > limit
    }

    /// `batchRepeated`: anota la firma de la tanda y dice si va por la tercera
    /// copia seguida (a la tercera, la tanda ya no se ejecuta). Solo corta
    /// tandas cuyo RESULTADO no cambia (éxito repetido): tras una tanda entera
    /// de fallos la racha se reinicia (A2, bitácora 06/10) — reintentar una
    /// ruta que falló puede resolver, p. ej. la ruta ya reparada por
    /// ExpandUserPath.
    pub fn batch_repeated(&mut self, sig: &str) -> bool {
        if sig.is_empty() || sig != self.last_batch_sig {
            self.batch_streak = 1;
            self.last_batch_sig = sig.to_string();
            self.last_batch_failed = false;
            return false;
        }
        if self.last_batch_failed {
            self.batch_streak = 1;
            return false;
        }
        self.batch_streak += 1;
        self.batch_streak >= 3
    }

    /// `noteBatchFails`: anota si la tanda ejecutada era toda fallos.
    pub fn note_batch_fails(&mut self, all_failed: bool) {
        self.last_batch_failed = all_failed;
    }

    /// `noteIdenticalFailures`: racha de tandas IDÉNTICAS que fallaron ENTERA
    /// (nudge en 3, parada en 4 — OpenHands action_error). Devuelve la racha
    /// actual (0 si se rompió: algún éxito o firma cambió).
    pub fn note_identical_failures(&mut self, sig: &str, all_failed: bool) -> i32 {
        if !all_failed || sig.is_empty() {
            self.last_fail_sig = String::new();
            self.fail_streak = 0;
            return 0;
        }
        if sig == self.last_fail_sig {
            self.fail_streak += 1;
        } else {
            self.last_fail_sig = sig.to_string();
            self.fail_streak = 1;
        }
        self.fail_streak
    }

    /// `noteNonMutatingRound`: ronda CON llamadas en una tarea de archivo sin
    /// una sola mutación con éxito en el turno. En cuanto el modelo escribe de
    /// verdad, la racha se apaga y el freno desaparece.
    pub fn note_non_mutating_round(&mut self, mutated: bool) -> i32 {
        if mutated {
            self.non_mut_streak = 0;
            return 0;
        }
        self.non_mut_streak += 1;
        self.non_mut_streak
    }
}

/// `batchAllFailed`: ¿la tanda ejecutada es SOLO pasos de error (prefijo
/// «Error:»)? Vacía cuenta como no-fallo: no se estanca sobre una tanda vacía.
pub fn batch_all_failed(batch: &[AgentToolStep]) -> bool {
    if batch.is_empty() {
        return false;
    }
    batch.iter().all(is_hook_failure_step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use estarus_rules::types::MAX_SHELL_PER_TURN;

    fn call(id: &str, name: &str, args: &str) -> ChatToolCall {
        ChatToolCall {
            id: id.to_string(),
            call_type: "function".to_string(),
            function: estarus_rules::types_chat::ChatToolCallFunction {
                name: name.to_string(),
                arguments: args.to_string(),
            },
            ..Default::default()
        }
    }

    #[test]
    fn test_turn_state_tool_choice() {
        let mut s = CoreTurnState::default();
        assert_eq!(s.tool_choice_for_round(true, false), "required");
        assert_eq!(
            s.tool_choice_for_round(true, true),
            "",
            "modo confianza no exige"
        );
        assert_eq!(
            s.tool_choice_for_round(false, false),
            "",
            "sin necesidad de herramientas"
        );
        s.tools_unsupported_tried = true;
        assert_eq!(
            s.tool_choice_for_round(true, false),
            "",
            "tras un reintento sin exigir, ya no"
        );
    }

    #[test]
    fn test_turn_state_shell_budget() {
        let mut s = CoreTurnState::default();
        // Sin AllowShell: la primera ya va bloqueada.
        assert!(s.take_shell(false, MAX_SHELL_PER_TURN));
        // Con AllowShell: MAX_SHELL_PER_TURN libres y la siguiente bloqueada.
        let mut s2 = CoreTurnState::default();
        for i in 0..MAX_SHELL_PER_TURN {
            assert!(
                !s2.take_shell(true, MAX_SHELL_PER_TURN),
                "shell {i} de {MAX_SHELL_PER_TURN} no debía bloquear"
            );
        }
        assert!(
            s2.take_shell(true, MAX_SHELL_PER_TURN),
            "pasado el tope, la shell bloquea"
        );
    }

    #[test]
    fn test_turn_state_batch_signature() {
        let mut s = CoreTurnState::default();
        assert!(
            !s.batch_repeated("read_file(a)"),
            "primera firma no es repetición"
        );
        assert!(
            !s.batch_repeated("read_file(a)"),
            "segunda copia aún se ejecuta"
        );
        assert!(
            s.batch_repeated("read_file(a)"),
            "a la tercera copia la tanda se corta"
        );
        // Una firma distinta reinicia la racha.
        assert!(
            !s.batch_repeated("grep(b)"),
            "otra herramienta reinicia la racha"
        );
    }

    // Regresión 11/10 (session-d152d68a): la firma NO debe contener el thought.
    #[test]
    fn test_batch_signature_ignores_thought() {
        let web = || call("w1", "web_search", r#"{"query":"hoyo negro"}"#);
        let thought = |text: &str| call("t1", "thought", &format!(r#"{{"thought":"{text}"}}"#));
        let sig_a = batch_signature(&[thought("primera"), web()]);
        let sig_b = batch_signature(&[thought("otra cosa distinta"), web()]);
        assert_eq!(sig_a, sig_b, "thought text must not change the signature");
        assert!(
            sig_a.contains("web_search(") && !sig_a.contains("thought("),
            "signature must carry the work only: {sig_a:?}"
        );
        // Una tanda solo-pensamiento se firma igualmente.
        let only = batch_signature(&[thought("x")]);
        assert!(
            only.contains("thought("),
            "thought-only batch must keep its signature"
        );
    }

    // A2 (bitácora 06/10): tandas idénticas CUYO RESULTADO FALLA no son
    // estancamiento. El rompe-firmas no atrapa el reintento que puede resolver.
    #[test]
    fn test_turn_state_batch_signature_resets_after_failures() {
        let mut s = CoreTurnState::default();
        let sig = r#"read_file("C:\\Users\\me\\Desktop\\neuro-viz\\index.html")"#;
        assert!(!s.batch_repeated(sig), "primera vez no es repetición");
        s.note_batch_fails(true); // primera tanda: ejecutada, entera falló
        s.note_batch_fails(true); // segunda tanda idéntica: vuelve a ejecutarse y falla
        assert!(
            !s.batch_repeated(sig),
            "tras fallos la racha se reinicia: el reintento se ejecuta"
        );
        // Con resultados que SÍ cambian (éxito repetido) el tope sigue vivo.
        let mut s2 = CoreTurnState::default();
        for i in 0..2 {
            assert!(
                !s2.batch_repeated("read_file(x)"),
                "copia {i} de un resultado exitoso no se corta aún"
            );
            s2.note_batch_fails(false);
        }
        assert!(
            s2.batch_repeated("read_file(x)"),
            "la tercera copia EXITOSA se corta"
        );
    }

    #[test]
    fn test_note_identical_failures_y_non_mutating() {
        let mut s = CoreTurnState::default();
        assert_eq!(s.note_identical_failures("sig_a", true), 1);
        assert_eq!(s.note_identical_failures("sig_a", true), 2);
        assert_eq!(s.note_identical_failures("sig_a", true), 3);
        // Un éxito rompe la racha.
        assert_eq!(s.note_identical_failures("sig_a", false), 0);
        // La racha de no-mutación se apaga al escribir de verdad.
        assert_eq!(s.note_non_mutating_round(false), 1);
        assert_eq!(s.note_non_mutating_round(false), 2);
        assert_eq!(s.note_non_mutating_round(true), 0);
    }

    #[test]
    fn test_batch_all_failed() {
        let paso = |content: &str| AgentToolStep {
            content: content.to_string(),
            ..Default::default()
        };
        assert!(!batch_all_failed(&[]), "vacía no es fallo");
        assert!(!batch_all_failed(&[paso("Error: no existe"), paso("ok")]));
        assert!(batch_all_failed(&[
            paso("Error: no existe"),
            paso("Error: nada")
        ]));
    }
}
