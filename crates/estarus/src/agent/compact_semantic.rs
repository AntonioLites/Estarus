//! Compactación semántica, port de
//! `Estarus/internal/estarus/agent_compact_semantic.go` (paridad del
//! compaction provider de DeepSeek Harness): cuando la mecánica no basta, el
//! propio modelo redacta un resumen fiel del tramo antiguo. Cualquier fallo
//! (motor ausente, timeout, texto vacío) degrada al recorte mecánico — el
//! resumen es una mejora, nunca un requisito.
//!
//! Las funciones con App (`compactAgentTurnMessages`, `semanticHistorySummary`,
//! la caché por turno y el evento de bitácora) van con el lazo del turno
//! (F5.7); aquí vive la clave de tramo, que es lo que comparten.

use estarus_rules::types_chat::ChatMessage;

/// `compactionSpanKey`: identifica el tramo colapsado (hash FNV-1a del rol y
/// el contenido recortado de cada mensaje): mismo tramo → mismo resumen.
pub fn compaction_span_key(dropped: &[ChatMessage]) -> String {
    let mut b = String::new();
    for m in dropped {
        b.push_str(&m.role);
        b.push('|');
        b.push_str(&super::truncate_head_chars(&m.text_content(), 200));
        b.push('\n');
    }
    let mut hash: u64 = 14_695_981_039_346_656_037;
    for by in b.as_bytes() {
        hash ^= u64::from(*by);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("{hash:016x}")
}
