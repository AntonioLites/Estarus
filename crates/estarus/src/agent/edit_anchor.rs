//! Pegamento del cimiento «edición por anclas» (familia Pi, hoja de ruta §5a),
//! port de `Estarus/internal/estarus/agent_edit_anchor.go`: cuando la llamada
//! de edición trae un ancla que resuelve contra el disco, el bloque anclado
//! REESCRIBE el `old_string` del trozo y la edición se aplica aunque el texto
//! copiado sea chapucero. Si el ancla no resuelve no interviene.

use super::{edit_fuzzy::normalize_for_fuzzy_match, TextReplacement};
use estarus_rules::anchors::resolve_anchor;

/// `resolveAnchorEdit`: reescribe `edits[0]` in situ cuando el ancla resuelve.
/// Con `old` dentro del bloque sustituye solo ese trozo; si el old no está
/// (o no se copió), el bloque entero es el recambio.
pub fn resolve_anchor_edit(original: &str, anchor: &str, edits: &mut [TextReplacement]) {
    if edits.len() != 1 {
        return;
    }
    let Some((_, _, seg)) = resolve_anchor(original, anchor) else {
        return;
    };
    let ed = &mut edits[0];
    if !ed.old.is_empty() {
        if let Some(neu) = replace_once_in_segment(&seg, &ed.old, &ed.new) {
            *ed = TextReplacement::new(seg, neu);
            return;
        }
    }
    *ed = TextReplacement::new(seg, ed.new.clone());
}

/// `replaceOnceInSegment`: busca el trozo copiado dentro del bloque anclado
/// (exacto primero, fuzzy después) y devuelve el bloque con ese trozo
/// sustituido. `None` si el trozo no está en el bloque.
pub fn replace_once_in_segment(seg: &str, old_text: &str, neu: &str) -> Option<String> {
    if old_text.is_empty() {
        return None;
    }
    if let Some(i) = seg.find(old_text) {
        let mut out = String::with_capacity(seg.len() + neu.len());
        out.push_str(&seg[..i]);
        out.push_str(neu);
        out.push_str(&seg[i + old_text.len()..]);
        return Some(out);
    }
    let nseg = normalize_for_fuzzy_match(seg);
    let nold = normalize_for_fuzzy_match(old_text);
    if nold.is_empty() {
        return None;
    }
    let i = nseg.find(&nold)?;
    let mut out = String::with_capacity(nseg.len() + neu.len());
    out.push_str(&nseg[..i]);
    out.push_str(neu);
    out.push_str(&nseg[i + nold.len()..]);
    Some(out)
}
