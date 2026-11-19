//! El motor de ronda en vivo, port de `Estarus/internal/estarus/ai_round_engine.go`
//! con `liveAnswerEmitter`, `emitChatHeartbeat` y `emitChatStats` de
//! `ai_stream_emit.go` y `liveWritePreview` de `ai_chat_tools_stream.go`.
//! Acumula una ronda de inferencia y decide qué pintar: deltas razonados por
//! Acciones y chat, heartbeat de «sigue trabajando», stats tok/s, preview de
//! escritura de archivos, fusible anti-repetición y corte del razonamiento
//! eterno. Los tres wires del Go alimentan ESTE motor.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use estarus_rules::chat_result::strip_repetition_tail;
use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_EDIT_FILE,
    NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::stream_args::{peek_write_file_args, regexp_must_find_path};
use estarus_rules::types_chat::{ChatToolCall, ChatToolCallFunction};

use super::turn_context::{emit_turn_event, TurnContext};
use super::wires;

/// `emitChatHeartbeat`.
fn emit_chat_heartbeat(ctx: &TurnContext, quiet_ms: i64) {
    emit_turn_event(
        ctx,
        "ai:chat-heartbeat",
        serde_json::json!({"quiet_ms": quiet_ms}),
    );
}

/// `emitChatStats` (tok/s estimado char/4).
fn emit_chat_stats(ctx: &TurnContext, rune_count: usize, elapsed_secs: f64) {
    if elapsed_secs < 0.02 || rune_count == 0 {
        return;
    }
    let tps = (rune_count as f64 / 4.0) / elapsed_secs;
    emit_turn_event(
        ctx,
        "ai:chat-stats",
        serde_json::json!({"tokens_per_second": tps, "tokens_estimated": true}),
    );
}

/// `liveAnswerEmitter`: parte el texto del modelo en Acciones (razonamiento)
/// y chat (respuesta) y emite solo el sufijo nuevo — o replace cuando el
/// punto de corte se mueve.
#[derive(Default)]
struct LiveAnswerEmitter {
    emitted_think: String,
    emitted_answer: String,
}

impl LiveAnswerEmitter {
    fn flush(&mut self, ctx: &TurnContext, accumulated: &str) {
        let split = estarus_rules::chat_result::finalize_assistant_text(accumulated, "");
        let mut think = split.reasoning.clone();
        let mut answer = split.content.clone();
        if !answer.trim().is_empty() {
            let safe_answer =
                estarus_rules::chat_result::sanitize_user_facing_assistant_text(&answer);
            if safe_answer.is_empty() {
                if think.trim().is_empty() {
                    think = answer.clone();
                } else {
                    think = format!("{}\n\n{}", think.trim(), answer).trim().to_string();
                }
                answer = String::new();
            } else {
                answer = safe_answer;
            }
        }
        let (safe_think, repeated) = strip_repetition_tail(&think);
        if repeated {
            think = safe_think;
        }
        let runes: Vec<char> = think.chars().collect();
        if runes.len() > 8000 {
            think = format!("{}…", runes[..8000].iter().collect::<String>());
        }
        if think != self.emitted_think {
            if think.starts_with(&self.emitted_think) {
                let delta = think[self.emitted_think.len()..].to_string();
                if !delta.is_empty() {
                    emit_turn_event(
                        ctx,
                        "ai:chat-reasoning-delta",
                        serde_json::json!({"delta": delta}),
                    );
                }
            } else if !self.emitted_think.is_empty() && self.emitted_think.starts_with(&think) {
                // El corte se movió atrás: el pensamiento más largo se queda.
            } else if !think.is_empty() {
                emit_turn_event(
                    ctx,
                    "ai:chat-reasoning-delta",
                    serde_json::json!({"delta": think, "replace": true}),
                );
                self.emitted_think = think.clone();
            }
            if think.chars().count() >= self.emitted_think.chars().count() {
                self.emitted_think = think;
            }
        }
        if answer != self.emitted_answer {
            if answer.starts_with(&self.emitted_answer) {
                let delta = answer[self.emitted_answer.len()..].to_string();
                if !delta.is_empty() {
                    emit_turn_event(ctx, "ai:chat-delta", serde_json::json!({"delta": delta}));
                }
            } else {
                emit_turn_event(
                    ctx,
                    "ai:chat-delta",
                    serde_json::json!({"delta": answer, "replace": true}),
                );
            }
            self.emitted_answer = answer;
        }
    }
}

/// `liveWritePreview`: la preview de escritura en vivo de
/// write_file/edit_file/apply_patch (eventos `ai:tool-progress` con diff).
#[derive(Default)]
pub struct LiveWritePreview {
    pub started: bool,
    path: String,
    emitted: usize,
    lang: String,
    closed: bool,
    last_emit: Option<Instant>,
    name: String,
}

impl LiveWritePreview {
    /// `ensure`.
    pub fn ensure(&mut self, ctx: &TurnContext, tool_name: &str, path: &str) {
        if self.closed {
            return;
        }
        let mut name = normalize_native_tool_name(tool_name);
        if name.is_empty() {
            name = NATIVE_TOOL_WRITE_FILE.to_string();
        }
        if !self.started {
            self.started = true;
            self.name = name.clone();
            self.path = path.to_string();
            self.emit(ctx, &name, path, "");
        }
    }

    /// `feed`.
    pub fn feed(&mut self, ctx: &TurnContext, tool_name: &str, args_json: &str) {
        if self.closed {
            return;
        }
        let mut name = normalize_native_tool_name(tool_name);
        let peeked = peek_write_file_args(args_json);
        let (mut path, content, ok) = match peeked {
            Some((path, content)) => (path, content, true),
            None => {
                let (path, content, ok) = peek_patch_preview_args(args_json);
                if name.is_empty() {
                    name = NATIVE_TOOL_APPLY_PATCH.to_string();
                }
                (path, content, ok)
            }
        };
        if ok && name.is_empty() {
            name = NATIVE_TOOL_WRITE_FILE.to_string();
        }
        if !ok {
            if path.is_empty() {
                path = regexp_must_find_path(args_json).unwrap_or_default();
            }
            if !path.is_empty() {
                self.ensure(ctx, &name, &path);
            }
            return;
        }
        if !self.started {
            self.started = true;
            self.path = path.clone();
            self.lang = guess_fence_lang(&path, &content);
            self.name = name.clone();
        }
        let grown = content.len() as i64 - self.emitted as i64;
        let quiet = self
            .last_emit
            .map(|t| t.elapsed() < Duration::from_millis(70))
            .unwrap_or(false);
        if self.last_emit.is_some() && grown < 80 && quiet {
            return;
        }
        self.emitted = content.len();
        self.emit(ctx, &name, &path, &content);
    }

    /// `emit` (R35: la ruta mostrada se reubica en la raíz del turno).
    fn emit(&mut self, ctx: &TurnContext, name: &str, path: &str, content: &str) {
        if self.closed {
            return;
        }
        self.last_emit = Some(Instant::now());
        let shown_root = ctx
            .turn_root()
            .unwrap_or_else(|| estarus_rules::workspace::get_workspace_root_hint());
        let mut shown_path = super::policy::relocate_path_to_root(&shown_root, path);
        if shown_path.is_empty() {
            shown_path = path.to_string();
        }
        let mut final_name = name.to_string();
        if final_name.is_empty() {
            final_name = self.name.clone();
        }
        if final_name.is_empty() {
            final_name = NATIVE_TOOL_WRITE_FILE.to_string();
        }
        let preview = if !content.trim().is_empty() {
            let base = std::path::Path::new(&shown_path)
                .file_name()
                .map(|b| b.to_string_lossy().to_string())
                .unwrap_or_default();
            super::native_tools::file_add_diff(&base, content)
        } else {
            String::new()
        };
        emit_turn_event(
            ctx,
            "ai:tool-progress",
            serde_json::json!({
                "name": final_name,
                "path": shown_path,
                "preview": preview,
                "status": "running",
                "draft": true,
            }),
        );
    }

    /// `close`.
    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// `peekPatchPreviewArgs`: el primer hunko old/new de un parche para la preview.
fn peek_patch_preview_args(raw: &str) -> (String, String, bool) {
    // La variante del Go reusa chunk_from_edit_args sobre args JSON de
    // apply_patch; para la preview basta el primer reemplazo pelado.
    let Ok(args) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (String::new(), String::new(), false);
    };
    let path = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let content = args
        .get("new_string")
        .or_else(|| args.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if path.is_empty() || content.is_empty() {
        return (path, content, false);
    }
    (path, content, true)
}

/// `guessFenceLang`.
fn guess_fence_lang(path: &str, content: &str) -> String {
    let _ = content;
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "html".to_string(),
        "css" => "css".to_string(),
        "js" | "mjs" | "cjs" => "javascript".to_string(),
        "ts" | "tsx" => "typescript".to_string(),
        "py" => "python".to_string(),
        "json" => "json".to_string(),
        "md" => "markdown".to_string(),
        _ => String::new(),
    }
}

/// Una llamada en acumulación del motor.
#[derive(Default, Clone)]
struct EngineAccumCall {
    id: String,
    name: String,
    args: String,
}

/// `roundLiveEngine`: acumula una ronda de inferencia en vivo. Ciclo de uso:
/// `new_round_live_engine` → `begin` → … `note_wire_finish`/`feed_reasoning`/
/// `feed_content`/`feed_tool_call` (los feed devuelven true si el fusible
/// triplicó) → `cut_cot_if_due` → `finish_stream`.
pub struct RoundLiveEngine {
    ctx: TurnContext,
    has_tools: bool,

    content: String,
    reasoning: String,
    pending_content: String,
    pending_reasoning: String,
    last_content_emit: Option<Instant>,
    last_reasoning_emit: Option<Instant>,
    finish_reason: String,
    safety_tripped: bool,
    streamed_runes: usize,
    last_stats_emit: Option<Instant>,
    stream_started: Option<Instant>,

    calls_by_index: HashMap<usize, EngineAccumCall>,
    write_preview: LiveWritePreview,
    live: LiveAnswerEmitter,

    last_activity: Arc<AtomicI64>,
    stop_beat: Arc<AtomicBool>,
}

impl RoundLiveEngine {
    /// `newRoundLiveEngine`.
    pub fn new(ctx: &TurnContext, has_tools: bool) -> Self {
        Self {
            ctx: ctx.clone(),
            has_tools,
            content: String::new(),
            reasoning: String::new(),
            pending_content: String::new(),
            pending_reasoning: String::new(),
            last_content_emit: None,
            last_reasoning_emit: None,
            finish_reason: String::new(),
            safety_tripped: false,
            streamed_runes: 0,
            last_stats_emit: None,
            stream_started: None,
            calls_by_index: HashMap::new(),
            write_preview: LiveWritePreview::default(),
            live: LiveAnswerEmitter::default(),
            last_activity: Arc::new(AtomicI64::new(0)),
            stop_beat: Arc::new(AtomicBool::new(false)),
        }
    }

    /// `Begin`: arranca el reloj y emite ai:chat-start.
    pub fn begin(&mut self) {
        self.stream_started = Some(Instant::now());
        emit_turn_event(&self.ctx, "ai:chat-start", serde_json::json!({}));
        self.last_activity.store(now_millis(), Ordering::SeqCst);
    }

    /// `StartHeartbeat`: el ticker de 2 s que emite ai:chat-heartbeat cuando
    /// la ronda lleva 2 s sin actividad visible. El caller SIEMPRE llama a
    /// `stop` (defer del Go).
    pub fn start_heartbeat(&self) {
        self.last_activity.store(now_millis(), Ordering::SeqCst);
        let stop = self.stop_beat.clone();
        let last = self.last_activity.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || loop {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let quiet = now_millis() - last.load(Ordering::SeqCst);
            if quiet >= 2000 {
                emit_chat_heartbeat(&ctx, quiet);
            }
        });
    }

    /// `Stop`: cierra el heartbeat (idempotente).
    pub fn stop(&self) {
        self.stop_beat.store(true, Ordering::SeqCst);
    }

    /// `NoteActivity`: refresca el reloj del heartbeat (una vez por chunk).
    pub fn note_activity(&self) {
        self.last_activity.store(now_millis(), Ordering::SeqCst);
    }

    /// `NoteWireFinish`.
    pub fn note_wire_finish(&mut self, reason: &str) {
        if !reason.is_empty() {
            self.finish_reason = reason.to_string();
        }
    }

    /// `emitStreamStats`.
    fn emit_stream_stats(&mut self) {
        if self.streamed_runes == 0 {
            return;
        }
        let elapsed = self
            .last_stats_emit
            .map(|t| t.elapsed() < Duration::from_millis(120))
            .unwrap_or(false);
        if self.last_stats_emit.is_some() && elapsed {
            return;
        }
        let elapsed_secs = self
            .stream_started
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        emit_chat_stats(&self.ctx, self.streamed_runes, elapsed_secs);
        self.last_stats_emit = Some(Instant::now());
    }

    /// `flushContent`.
    fn flush_content(&mut self, force: bool) {
        if self.pending_content.is_empty() {
            return;
        }
        let quiet = self
            .last_content_emit
            .map(|t| t.elapsed() < Duration::from_millis(12))
            .unwrap_or(false);
        if !force && self.pending_content.len() < 12 && quiet {
            return;
        }
        self.pending_content.clear();
        self.last_content_emit = Some(Instant::now());
        self.emit_stream_stats();
        // El payload de herramienta crudo NO se pinta en vivo: o el parser lo
        // convierte en llamada real, o el texto final sale entero al cerrar.
        if estarus_rules::tool_parse::looks_like_raw_tool_payload(&self.content) {
            return;
        }
        self.live.flush(&self.ctx, &self.content);
    }

    /// `flushReasoning`.
    fn flush_reasoning(&mut self, force: bool) {
        if self.pending_reasoning.is_empty() {
            return;
        }
        let quiet = self
            .last_reasoning_emit
            .map(|t| t.elapsed() < Duration::from_millis(16))
            .unwrap_or(false);
        if !force && self.pending_reasoning.len() < 8 && quiet {
            return;
        }
        emit_turn_event(
            &self.ctx,
            "ai:chat-reasoning-delta",
            serde_json::json!({"delta": self.pending_reasoning}),
        );
        self.emit_stream_stats();
        self.pending_reasoning.clear();
        self.last_reasoning_emit = Some(Instant::now());
    }

    /// `FeedReasoning`: acumula y pinta. Devuelve true si el fusible
    /// anti-repetición triplicó (romper el bucle de lectura).
    pub fn feed_reasoning(&mut self, delta: &str) -> bool {
        if delta.is_empty() {
            return false;
        }
        self.reasoning.push_str(delta);
        self.streamed_runes += delta.chars().count();
        self.note_activity();
        if estarus_rules::chat_result::looks_like_repetition_runaway(&self.reasoning) {
            self.finish_reason = "safety_repetition".to_string();
            self.safety_tripped = true;
            super::harness::emit_chat_status(&self.ctx, "Deteniendo una salida repetitiva…");
            return true;
        }
        // El Pensó sigue vivo durante todo el pensamiento: un tope pequeño de
        // UI congelaba el recuadro a media frase.
        if self.reasoning.chars().count() <= wires::MAX_AGENT_REASONING_UI_RUNES {
            self.pending_reasoning.push_str(delta);
            self.flush_reasoning(false);
        }
        false
    }

    /// `FeedContent`: acumula y pinta con la guarda anti-payload-crudo.
    pub fn feed_content(&mut self, delta: &str) -> bool {
        if delta.is_empty() {
            return false;
        }
        self.content.push_str(delta);
        self.streamed_runes += delta.chars().count();
        self.note_activity();
        if estarus_rules::chat_result::looks_like_repetition_runaway(&self.content) {
            self.finish_reason = "safety_repetition".to_string();
            self.safety_tripped = true;
            super::harness::emit_chat_status(&self.ctx, "Deteniendo una salida repetitiva…");
            return true;
        }
        self.pending_content.push_str(delta);
        self.flush_content(false);
        false
    }

    /// `FeedToolCall`: acumula la llamada (deltas de nombre y args) y alimenta
    /// la preview de escritura en vivo. El nombre va UNA sola vez; los args,
    /// por sufijo nuevo.
    pub fn feed_tool_call(&mut self, index: usize, id: &str, name: &str, args_delta: &str) {
        let (acc_name, acc_args_before, acc_args_after) = {
            let acc = self.calls_by_index.entry(index).or_default();
            if !id.is_empty() {
                acc.id = id.to_string();
            }
            if !name.is_empty() {
                acc.name = name.to_string();
            }
            if !args_delta.is_empty() {
                acc.args.push_str(args_delta);
            }
            (acc.name.clone(), String::new(), acc.args.clone())
        };
        if !name.is_empty() {
            self.streamed_runes += name.chars().count();
            let normal = normalize_native_tool_name(&acc_name);
            if normal == NATIVE_TOOL_WRITE_FILE {
                super::harness::emit_chat_status(&self.ctx, "Escribiendo archivo…");
                let path = regexp_must_find_path(&acc_args_before).unwrap_or_default();
                self.write_preview.ensure(&self.ctx, &normal, &path);
            }
            if normal == NATIVE_TOOL_EDIT_FILE || normal == NATIVE_TOOL_APPLY_PATCH {
                super::harness::emit_chat_status(&self.ctx, "Editando archivo…");
                let path = regexp_must_find_path(&acc_args_before).unwrap_or_default();
                self.write_preview.ensure(&self.ctx, &normal, &path);
            }
        }
        if !args_delta.is_empty() {
            self.streamed_runes += args_delta.chars().count();
            self.emit_stream_stats();
            let normal = normalize_native_tool_name(&acc_name);
            if normal == NATIVE_TOOL_WRITE_FILE
                || normal == NATIVE_TOOL_EDIT_FILE
                || normal == NATIVE_TOOL_APPLY_PATCH
            {
                self.write_preview.feed(&self.ctx, &normal, &acc_args_after);
            }
        }
        self.note_activity();
    }

    /// `CutCoTIfDue`: corta el razonamiento eterno (solo rondas con
    /// herramientas y sin llamadas). Devuelve true si cortó.
    pub fn cut_cot_if_due(&mut self) -> bool {
        if !wires::should_cut_agent_reasoning(
            self.has_tools,
            !self.calls_by_index.is_empty(),
            self.reasoning.chars().count(),
        ) {
            return false;
        }
        self.finish_reason = "stop".to_string();
        super::harness::emit_chat_status(&self.ctx, "Paso a escribir el archivo…");
        true
    }

    /// `FinishStream`: pinta lo pendiente, stats finales y cierra la preview.
    pub fn finish_stream(&mut self) {
        self.flush_reasoning(true);
        self.flush_content(true);
        let elapsed_secs = self
            .stream_started
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        emit_chat_stats(&self.ctx, self.streamed_runes, elapsed_secs);
        self.write_preview.close();
    }

    /// `RawContent` (crudo, antes de los saneos de los callers).
    pub fn raw_content(&self) -> &str {
        &self.content
    }

    /// `RawReasoning`.
    pub fn raw_reasoning(&self) -> &str {
        &self.reasoning
    }

    /// `FinishReason` (el último anotado: wire o fusible).
    pub fn finish_reason(&self) -> &str {
        &self.finish_reason
    }

    /// `SafetyTripped`.
    pub fn safety_tripped(&self) -> bool {
        self.safety_tripped
    }

    /// `GeneratedRunes` (runes CRUDOS de los deltas).
    pub fn generated_runes(&self) -> usize {
        self.streamed_runes
    }

    /// `PreviewStarted`.
    pub fn preview_started(&self) -> bool {
        self.write_preview.started
    }

    /// `ToolCalls`: las llamadas acumuladas por índice (orden natural), con
    /// los defaults de ID/args del bucle original.
    pub fn tool_calls(&self) -> Vec<ChatToolCall> {
        let mut calls = Vec::with_capacity(self.calls_by_index.len());
        for i in 0..self.calls_by_index.len() + 8 {
            let Some(acc) = self.calls_by_index.get(&i) else {
                continue;
            };
            let mut call = ChatToolCall {
                id: acc.id.clone(),
                call_type: "function".to_string(),
                index: i as i32,
                function: ChatToolCallFunction {
                    name: normalize_native_tool_name(&acc.name),
                    arguments: acc.args.clone(),
                },
            };
            if call.id.is_empty() {
                call.id = estarus_rules::tool_parse::new_tool_call_id(i as i32);
            }
            if !call.function.name.is_empty() {
                calls.push(call);
            }
        }
        calls
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> TurnContext {
        TurnContext::with_identity("s", "t")
    }

    #[test]
    fn test_feed_reasoning_y_content() {
        // Espejo del ciclo del motor: acumulación cruda, finish_reason del
        // fusible y generated_runes.
        let mut engine = RoundLiveEngine::new(&ctx(), true);
        engine.begin();
        assert!(!engine.feed_reasoning("pensando "));
        assert!(!engine.feed_reasoning("el plan"));
        assert!(!engine.feed_content("hola "));
        assert!(!engine.feed_content("mundo"));
        assert_eq!(engine.raw_reasoning(), "pensando el plan");
        assert_eq!(engine.raw_content(), "hola mundo");
        assert_eq!(
            engine.generated_runes(),
            "pensando el plan".len() + "hola mundo".len()
        );
        engine.finish_stream();
        assert_eq!(engine.finish_reason(), "");
        assert!(!engine.safety_tripped());
    }

    #[test]
    fn test_fusible_safety_repetition() {
        // Espejo de FeedContent: la salida repetitiva triplica el fusible.
        let mut engine = RoundLiveEngine::new(&ctx(), true);
        let mut disparado = false;
        for _ in 0..100 {
            if engine.feed_content(&"1234567890".repeat(3)) {
                disparado = true;
                break;
            }
        }
        assert!(disparado, "el fusible anti-repetición debía triplicar");
        assert_eq!(engine.finish_reason(), "safety_repetition");
        assert!(engine.safety_tripped());
    }

    #[test]
    fn test_tool_calls_por_index() {
        // Espejo de FeedToolCall + ToolCalls: id/nombre de la primera firma,
        // args concatenados, ID sintético si no llegó, orden por índice.
        let mut engine = RoundLiveEngine::new(&ctx(), true);
        engine.feed_tool_call(1, "", "grep", "{\"pattern\":\"a");
        engine.feed_tool_call(0, "c0", "write_file", "{\"path\":");
        engine.feed_tool_call(1, "", "", "b\"}");
        let calls = engine.tool_calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].index, 0);
        assert_eq!(calls[0].id, "c0");
        assert_eq!(calls[0].function.name, "write_file");
        assert_eq!(calls[1].function.name, "grep");
        assert_eq!(calls[1].function.arguments, "{\"pattern\":\"ab\"}");
        assert!(calls[1].id.starts_with("call_") || !calls[1].id.is_empty());
    }

    #[test]
    fn test_cut_cot() {
        // Espejo de CutCoTIfDue: solo con herramientas y sin llamadas, pasado
        // el tope de 4.200 runes, corta a «stop».
        let mut engine = RoundLiveEngine::new(&ctx(), true);
        assert!(!engine.cut_cot_if_due());
        let _ = engine.feed_reasoning(&"x".repeat(wires::MAX_AGENT_REASONING_RUNES + 10));
        assert!(engine.cut_cot_if_due());
        assert_eq!(engine.finish_reason(), "stop");
        // Con una llamada ya acumulada, no corta.
        let mut engine2 = RoundLiveEngine::new(&ctx(), true);
        let _ = engine2.feed_reasoning(&"x".repeat(wires::MAX_AGENT_REASONING_RUNES + 10));
        engine2.feed_tool_call(0, "c", "grep", "");
        assert!(!engine2.cut_cot_if_due());
    }

    #[test]
    fn test_heartbeat_para() {
        // El heartbeat se lanza y se para sin colgar (el defer Stop del Go).
        let mut engine = RoundLiveEngine::new(&ctx(), true);
        engine.begin();
        engine.start_heartbeat();
        std::thread::sleep(std::time::Duration::from_millis(120));
        engine.stop();
        // Una segunda llamada a stop es inofensiva.
        engine.stop();
    }

    #[test]
    fn test_live_write_preview_gates() {
        // La preview de escritura: ensure/feed/close con paths relativos y
        // close idempotente.
        let mut p = LiveWritePreview::default();
        let ctx = ctx();
        p.ensure(&ctx, "write_file", "index.html");
        assert!(p.started);
        p.feed(
            &ctx,
            "write_file",
            r#"{"path":"index.html","content":"<h1>hola</h1>"}"#,
        );
        p.close();
        p.feed(&ctx, "write_file", r#"{"path":"otro.html","content":"x"}"#);
        // Tras close, feed no rompe (guard del Go).
        assert!(p.started);
    }

    #[test]
    fn test_guess_fence_lang_y_patch_args() {
        assert_eq!(guess_fence_lang("a.html", ""), "html");
        assert_eq!(guess_fence_lang("b.js", ""), "javascript");
        assert_eq!(guess_fence_lang("c", ""), "");
        let (path, content, ok) =
            peek_patch_preview_args(r#"{"path":"x.html","new_string":"hola"}"#);
        assert!(ok);
        assert_eq!(path, "x.html");
        assert_eq!(content, "hola");
        let (_, _, ok) = peek_patch_preview_args("no es json");
        assert!(!ok);
    }
}
