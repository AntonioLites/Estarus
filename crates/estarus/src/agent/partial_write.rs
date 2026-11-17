//! Escrituras truncadas y rescates por marcador, port de
//! `Estarus/internal/estarus/agent_partial_write.go`: cuando una llamada se
//! corta por el límite de tokens, el trozo útil se compromete y el modelo
//! sigue desde el marcador CONTINUE — los HTML gigantes terminan en rondas,
//! no fallando la misma llamada eternamente.
//!
//! Los helpers compartidos (`chunk_from_edit_args`, `strip_all_continue_markers`,
//! `looks_like_truncation_junk`…) viven en `native_tools`.

use estarus_rules::done::{file_has_empty_inline_style, js_leaked_into_style_block};
use estarus_rules::loop_helpers::is_file_mutating_tool;
use estarus_rules::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_EDIT_FILE,
    NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::partial::{
    continue_marker_for_path, continue_marker_in, continue_slots, edit_hint_from_file,
};
use estarus_rules::stream_args::{
    peek_write_file_args, regexp_must_find_path, unquote_partial_json_string,
};
use estarus_rules::task_spec::looks_like_html_path;
use estarus_rules::types::AgentToolStep;
use estarus_rules::workspace::expand_user_path;

use super::native_tools::{
    chunk_from_edit_args, collect_edit_replacements, file_add_diff, looks_like_full_document,
    looks_like_truncation_junk, resolve_tool_file_path, strip_all_continue_markers, tool_fail,
    unified_replace_diff, useful_patch_payload,
};
use super::policy::relocate_path_to_root;
use super::TurnContext;

pub const ESTARUS_CONTINUE_HTML: &str = "<!-- CONTINUE -->";
pub const ESTARUS_CONTINUE_CODE: &str = "/* CONTINUE */";
pub const TRUNCATION_JUNK_TOKEN: &str = "[TRUNCATED_BY_MAX_TOKENS]";

/// R35: expandir y reubicar en la raíz del turno.
pub fn relocate_in_turn_root(ctx: &TurnContext, path: &str) -> String {
    let path = expand_user_path_in_turn_root(ctx, path);
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => relocate_path_to_root(&root, &path),
        _ => crate::stores::permission_rules::relocate_path_to_turn_root(&path),
    }
}

/// `expandUserPathCtxFree` con TurnContext.
pub fn expand_user_path_in_turn_root(ctx: &TurnContext, raw: &str) -> String {
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => {
            estarus_rules::workspace::expand_user_path_root(raw, &root)
        }
        _ => expand_user_path(raw),
    }
}

/// `continueMarkerForPath`.
pub fn marker_for_path(path: &str) -> String {
    continue_marker_for_path(path).to_string()
}

/// `continueMarkerFromDisk`: el marcador vivo en el disco; si no hay, el
/// canónico por extensión.
pub fn continue_marker_from_disk(path: &str) -> String {
    let path = path.trim();
    if let Ok(data) = std::fs::read_to_string(path) {
        let marker = continue_marker_in(&data);
        if !marker.is_empty() {
            return marker;
        }
    }
    marker_for_path(path)
}

/// `continueSlotsText`: el texto del archivo para enumerar huecos.
pub fn continue_slots_text(path: &str) -> String {
    std::fs::read_to_string(path.trim()).unwrap_or_default()
}

/// `fileSizeOf`.
pub fn file_size_of(path: &str) -> u64 {
    let path = path.trim();
    if path.is_empty() {
        return 0;
    }
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// `fileContainsTruncationJunk`.
pub fn file_contains_truncation_junk(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    std::fs::read_to_string(path)
        .map(|data| looks_like_truncation_junk(&data))
        .unwrap_or(false)
}

/// `scrubTruncationPlaceholders`.
pub fn scrub_truncation_placeholders(path: &str) {
    let path = path.trim();
    if path.is_empty() {
        return;
    }
    let Ok(data) = std::fs::read_to_string(path) else {
        return;
    };
    if !looks_like_truncation_junk(&data) {
        return;
    }
    let next = data
        .replace(&format!("{TRUNCATION_JUNK_TOKEN}\n"), "")
        .replace(TRUNCATION_JUNK_TOKEN, "");
    let _ = std::fs::write(path, next);
}

/// `refuseTruncationJunkCtx`.
pub fn refuse_truncation_junk(ctx: &TurnContext, name: &str, path: &str) -> AgentToolStep {
    let path = relocate_in_turn_root(ctx, &expand_user_path_in_turn_root(ctx, path));
    scrub_truncation_placeholders(&path);
    tool_fail(
        name,
        "El parche venía cortado. No lo apliqué. Llama apply_patch con UN trozo de código real (~20 líneas) sustituyendo SOLO el marcador de continuación.",
    )
}

/// `trailingJunkMutations`.
pub fn trailing_junk_mutations(steps: &[AgentToolStep]) -> i32 {
    let mut n = 0;
    for step in steps.iter().rev() {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let blob = format!(
            "{}\n{}",
            step.content,
            step.details.clone().unwrap_or_default()
        );
        if looks_like_truncation_junk(&blob) || blob.to_lowercase().contains("venía cortado") {
            n += 1;
            continue;
        }
        break;
    }
    n
}

/// `chunkClosesDocument`.
pub fn chunk_closes_document(chunk: &str) -> bool {
    chunk.to_lowercase().contains("</html>")
}

/// `keepContinueMarker`.
pub fn keep_continue_marker(chunk: &str, marker: &str) -> String {
    let chunk = chunk.trim_end_matches(['\r', '\n']);
    if chunk.is_empty() {
        return marker.to_string();
    }
    if chunk.contains(marker) || chunk_closes_document(chunk) {
        return chunk.to_string();
    }
    format!("{chunk}\n{marker}\n")
}

/// `applyChunkAtContinueMarker`: el trozo entra en el PRIMER hueco del
/// documento; los demás siguen vivos. Devuelve `(next, marker)`.
pub fn apply_chunk_at_continue_marker(original: &str, chunk: &str) -> Option<(String, String)> {
    let marker = continue_marker_in(original);
    if marker.is_empty() {
        return None;
    }
    let chunk = chunk.trim();
    if chunk.is_empty() || chunk == marker || !useful_patch_payload(chunk) {
        return None;
    }
    let idx = original.find(&marker)?;
    let head = &original[..idx];
    let tail = &original[idx + marker.len()..];
    let body = strip_all_continue_markers(chunk);
    let neu = if chunk_closes_document(chunk) {
        body.trim_end_matches(['\r', '\n']).to_string()
    } else if tail.contains(&marker) {
        // Queda otro hueco con su marcador vivo: no se proclama otro.
        body
    } else {
        format!("{body}\n{marker}\n")
    };
    Some((format!("{head}{neu}{tail}"), marker))
}

/// `commitChunkAtMarkerCtx`: el rescate por debajo del write truncado y del
/// patch fallido.
pub fn commit_chunk_at_marker(
    ctx: &TurnContext,
    path: &str,
    chunk: &str,
    tool_name: &str,
) -> Option<AgentToolStep> {
    let path = relocate_in_turn_root(ctx, &expand_user_path_in_turn_root(ctx, path.trim()));
    if path.is_empty() || chunk.trim().is_empty() || !useful_patch_payload(chunk) {
        return None;
    }
    let original = std::fs::read_to_string(&path).ok()?;
    let (next, marker) = apply_chunk_at_continue_marker(&original, chunk)?;
    if next == original {
        return None;
    }
    // audio-0172: si el trozo es JavaScript y el <style> estaba limpio, el
    // rescate lo corruptearía; se niega y el parche normal sale en el reintento.
    if looks_like_html_path(&path)
        && !js_leaked_into_style_block(&original)
        && js_leaked_into_style_block(&next)
    {
        return None;
    }
    std::fs::write(&path, &next).ok()?;
    let mut name = normalize_native_tool_name(tool_name);
    if name.is_empty() {
        name = NATIVE_TOOL_APPLY_PATCH.to_string();
    }
    let (title, ok_msg) = if name == NATIVE_TOOL_EDIT_FILE {
        (
            "Editar archivo".to_string(),
            format!("Editado correctamente: 1 bloque(s) en {path}.\nRuta: {path}"),
        )
    } else {
        (
            "Aplicar parche".to_string(),
            format!("Parche aplicado: 1 fragmento(s) en {path}.\nRuta: {path}"),
        )
    };
    Some(AgentToolStep {
        name,
        title,
        content: ok_msg,
        details: Some(unified_replace_diff(
            &base_name(&path),
            &marker,
            &keep_continue_marker(&strip_all_continue_markers(chunk), &marker),
        )),
        ..Default::default()
    })
}

/// `chunkFromFailedEdits`: los trozos útiles de un lote de recambios fallido.
pub fn chunk_from_failed_edits(edits: &[crate::agent::TextReplacement]) -> String {
    let mut b = String::new();
    for ed in edits {
        let chunk = ed.new.trim();
        if chunk.is_empty() || chunk == ESTARUS_CONTINUE_HTML || chunk == ESTARUS_CONTINUE_CODE {
            continue;
        }
        if !b.is_empty() {
            b.push('\n');
        }
        b.push_str(chunk.trim_end_matches(['\r', '\n']));
    }
    b.trim().to_string()
}

/// `failEditMismatch`.
pub fn fail_edit_mismatch(name: &str, path: &str) -> AgentToolStep {
    let name = normalize_native_tool_name(name);
    let mut title = super::approval::tool_approval_title(&name);
    if title.is_empty() || title == name {
        title = "Herramienta".to_string();
    }
    let mut content = "No se encontró old_string en el archivo (debe coincidir exactamente, incluidos espacios). No te detengas y no expliques esto al usuario. Vuelve a llamar apply_patch sustituyendo SOLO el marcador de continuación con UN trozo pequeño.".to_string();
    let hint = edit_hint_from_file(path);
    if !hint.is_empty() {
        content += &format!("\n{hint}");
    }
    if !path.is_empty() {
        content += &format!("\nRuta: {path}");
    }
    AgentToolStep {
        name,
        title,
        content,
        ..Default::default()
    }
}

/// `recoverEditAtMarker`.
pub fn recover_edit_at_marker(path: &str, chunk: &str) -> Option<crate::agent::TextReplacement> {
    let chunk = chunk.trim();
    if path.is_empty() || chunk.is_empty() {
        return None;
    }
    let original = std::fs::read_to_string(path).ok()?;
    let marker = continue_marker_in(&original);
    if marker.is_empty() {
        return None;
    }
    let neu = keep_continue_marker(chunk, &marker);
    Some(crate::agent::TextReplacement::new(marker, neu))
}

/// `fillEditArgsFromMarkerOrContent`: inyecta old/new desde el marcador vivo
/// si la llamada no trae recambios.
pub fn fill_edit_args_from_marker_or_content(
    args: &mut serde_json::Map<String, serde_json::Value>,
    path: &str,
) {
    if !collect_edit_replacements(args).is_empty() {
        return;
    }
    let chunk = chunk_from_edit_args(args);
    if looks_like_full_document(&chunk) {
        return;
    }
    if let Some(rec) = recover_edit_at_marker(path, &chunk) {
        args.insert("old_string".into(), serde_json::Value::String(rec.old));
        args.insert("new_string".into(), serde_json::Value::String(rec.new));
    }
}

/// `editArgsReady`.
pub fn edit_args_ready(args: &serde_json::Map<String, serde_json::Value>, path: &str) -> bool {
    if !collect_edit_replacements(args).is_empty() {
        return true;
    }
    let chunk = chunk_from_edit_args(args);
    !path.is_empty() && looks_like_full_document(&chunk)
}

/// `insertContinueMarkerBeforeClose`: el marcador va ANTES del primer cierre
/// del documento, no debajo (sondeo 11/10 «orbe-css-0150»).
pub fn insert_continue_marker_before_close(content: &str, marker: &str) -> String {
    let lower = content.to_lowercase();
    let idx = lower.rfind("</body>").or_else(|| lower.rfind("</html>"));
    match idx {
        None => format!("{content}\n{marker}\n"),
        Some(idx) => format!("{}{}\n{}", &content[..idx], marker, &content[idx..]),
    }
}

/// `withBuildFollowup`.
pub fn with_build_followup(mut step: AgentToolStep, path: &str) -> AgentToolStep {
    step.content = append_build_followup(&step.content, path);
    step
}

/// `dedupeTailCloses`: la cola duplicada `</body></html></body></html>` del
/// modelo, solo en HTML y solo la cola.
pub fn dedupe_tail_closes(path: &str, html: &str) -> String {
    if !looks_like_html_path(path) {
        return html.to_string();
    }
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?is)(</body>\s*</html>)\s*</body>\s*</html>\s*$").unwrap()
    });
    re.replace_all(html, "$1\n").to_string()
}

/// `appendBuildFollowup`: el aviso de INCOMPLETO con los huecos vivos.
pub fn append_build_followup(content: &str, path: &str) -> String {
    let path = path.trim();
    let content = content.trim_end_matches('\n');
    if path.is_empty() {
        return content.to_string();
    }
    let mut b = String::from(content);
    b.push('\n');
    if !content.contains("Ruta:") {
        b.push_str("Ruta: ");
        b.push_str(path);
        b.push('\n');
    }
    if estarus_rules::partial::file_has_continue_marker(path) {
        b.push_str("INCOMPLETO. No escribas un mensaje final. Llama apply_patch ahora con UN hunk pequeño.\n");
        // v2-A1: con varios huecos no se dicta UN marcador canónico — se lista
        // cada hueco con su sitio.
        let slots = continue_slots(&continue_slots_text(path));
        if slots.len() > 1 {
            for s in slots {
                b.push_str(&format!(
                    "- {} (línea {}, dentro de {})\n",
                    s.marker, s.line, s.site
                ));
            }
            b.push_str("Elige el hueco que corresponda al contenido del trozo: old_string = ese marcador exacto, NO el primero del archivo.\n");
        } else {
            let marker = continue_marker_from_disk(path);
            if !marker.is_empty() {
                b.push_str("old_string DEBE ser exactamente:\n");
                b.push_str(&marker);
                b.push('\n');
            }
        }
        // El marcador suele caer en el <script>; parchear CSS ahí rompe el JS.
        if file_has_empty_inline_style(path) {
            b.push_str("Si el trozo es CSS, va dentro del bloque <style> del <head> (o del body), nunca dentro del <script>.\n");
        }
    }
    b.trim().to_string()
}

/// `maybeAnchorIncompleteWrite`: un HTML sin cierre y sin marcador queda
/// sembrado con su marcador por extensión.
pub fn maybe_anchor_incomplete_write(path: &str, content: &str) -> String {
    if content.trim().is_empty() || !continue_marker_in(content).is_empty() {
        return content.to_string();
    }
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let lower = content.to_lowercase();
    let htmlish =
        ext == ".html" || ext == ".htm" || lower.contains("<html") || lower.contains("<!doctype");
    if !htmlish || lower.contains("</html>") {
        return content.to_string();
    }
    format!(
        "{}\n{}\n",
        content.trim_end_matches(['\r', '\n']),
        marker_for_path(path)
    )
}

/// `failMissingEditPayload`.
pub fn fail_missing_edit_payload(name: &str, path: &str) -> AgentToolStep {
    let name = normalize_native_tool_name(name);
    let mut title = super::approval::tool_approval_title(&name);
    if title.is_empty() || title == name {
        title = "Herramienta".to_string();
    }
    let mut content = "La llamada está incompleta: faltan old_string/new_string o hunks[]. No te detengas y no expliques esto al usuario. Vuelve a llamar apply_patch con UN hunk pequeño y argumentos completos. Nunca envíes solo path.".to_string();
    let hint = edit_hint_from_file(path);
    if !hint.is_empty() {
        content += &format!("\n{hint}");
    }
    if !path.is_empty() {
        content += &format!("\nRuta: {path}");
    }
    AgentToolStep {
        name,
        title,
        content,
        ..Default::default()
    }
}

/// `commitPartialWriteFileCtx`: el rescate del write cortado.
pub fn commit_partial_write_file(
    ctx: &TurnContext,
    args_json: &str,
    fallback_path: &str,
) -> Option<AgentToolStep> {
    // El Option del port ya codifica el `ok` de Go.
    let (peeked_path, content) = peek_write_file_args(args_json).unwrap_or_default();
    let mut path = peeked_path;
    if path.is_empty() {
        path = expand_user_path_in_turn_root(ctx, fallback_path);
    }
    let path = relocate_in_turn_root(ctx, &path);
    if path.is_empty() || content.len() < 40 || looks_like_truncation_junk(&content) {
        return None;
    }
    let marker = marker_for_path(&path);
    let body = insert_continue_marker_before_close(
        strip_all_continue_markers(&content).trim_end_matches(['\r', '\n']),
        &marker,
    );
    if let Some(parent) = std::path::Path::new(&path).parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    std::fs::write(&path, &body).ok()?;
    Some(AgentToolStep {
        name: NATIVE_TOOL_WRITE_FILE.to_string(),
        title: "Escribir archivo (parcial)".to_string(),
        content: format!(
            "Escritura parcial: {} bytes en {path} (se cortó por el límite de tokens). \
             El archivo termina con el marcador {marker}. Continúa editando: sustituye SOLO ese marcador por el siguiente trozo \
             y deja el marcador al final hasta terminar; luego quítalo.\nRuta: {path}",
            body.len()
        ),
        details: Some(file_add_diff(&base_name(&path), &body)),
        ..Default::default()
    })
}

/// `commitPartialEditFileCtx`: el rescate del edit cortado.
pub fn commit_partial_edit_file(
    ctx: &TurnContext,
    args_json: &str,
    fallback_path: &str,
) -> Option<AgentToolStep> {
    if super::native_tools::args_json_complete(args_json) {
        return None;
    }
    let (mut path, old_text, new_text, ok) = peek_edit_file_args(ctx, args_json);
    if path.is_empty() {
        path = expand_user_path_in_turn_root(ctx, fallback_path);
    }
    if !ok
        || path.is_empty()
        || old_text.is_empty()
        || new_text.len() < 40
        || looks_like_truncation_junk(&new_text)
    {
        return None;
    }
    let path = relocate_in_turn_root(ctx, &expand_user_path_in_turn_root(ctx, &path));
    let original = std::fs::read_to_string(&path).ok()?;
    if original.matches(&old_text).count() != 1 {
        return None;
    }
    let marker = marker_for_path(&path);
    // Si el modelo ya estaba a media obra, su marcador anterior se suelta.
    let new_body = format!("{}\n{marker}\n", new_text.trim_end_matches(['\r', '\n']));
    let next = original.replacen(&old_text, &new_body, 1);
    if next == original {
        return None;
    }
    std::fs::write(&path, &next).ok()?;
    Some(AgentToolStep {
        name: NATIVE_TOOL_EDIT_FILE.to_string(),
        title: "Editar archivo (parcial)".to_string(),
        content: format!(
            "Edición parcial en {path} (se cortó por el límite de tokens). \
             La zona sustituida termina ahora con el marcador {marker}. Continúa editando: sustituye SOLO ese marcador \
             por el siguiente trozo (mantén el marcador hasta terminar y luego quítalo).\nRuta: {path}",
        ),
        details: Some(unified_replace_diff(&base_name(&path), &old_text, &new_body)),
        ..Default::default()
    })
}

/// `peekEditFileArgsCtx`: los tres campos de la edición, tolerando JSON
/// truncado (con `UnquotePartialJSONString`).
pub fn peek_edit_file_args(ctx: &TurnContext, raw: &str) -> (String, String, String, bool) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (String::new(), String::new(), String::new(), false);
    }
    if let Ok(full) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) {
        let path = resolve_tool_file_path(ctx, &full, "");
        let edits = collect_edit_replacements(&full);
        if edits.len() == 1 && !edits[0].old.is_empty() {
            return (path, edits[0].old.clone(), edits[0].new.clone(), true);
        }
    }
    let path = regexp_must_find_path(raw).unwrap_or_default();
    let old_text = peek_json_string_field(raw, &["old_string", "oldString", "oldText", "old"]);
    let (new_text, _) =
        peek_json_string_field_partial(raw, &["new_string", "newString", "newText", "new"]);
    if old_text.is_empty() || new_text.is_empty() {
        return (path, old_text, new_text, false);
    }
    (path, old_text, new_text, true)
}

/// `peekJSONStringField`.
pub fn peek_json_string_field(raw: &str, keys: &[&str]) -> String {
    peek_json_string_field_partial(raw, keys).0
}

/// `peekJSONStringFieldPartial`.
pub fn peek_json_string_field_partial(raw: &str, keys: &[&str]) -> (String, bool) {
    for key in keys {
        let needle = format!("\"{key}\"");
        let Some(idx) = raw.find(&needle) else {
            continue;
        };
        let rest = &raw[idx..];
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let rest = rest[colon + 1..].trim();
        if !rest.starts_with('"') {
            continue;
        }
        return unquote_partial_json_string(rest);
    }
    (String::new(), true)
}

fn base_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|b| b.to_string_lossy().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TextReplacement;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_apply_chunk_at_continue_marker() {
        let original = "<html>
<style>/* CONTINUE */</style>
<script>/* CONTINUE */</script>
</html>";
        let (next, marker) = apply_chunk_at_continue_marker(original, "  .x { color: red; }  ")
            .expect("el primer hueco recibe el trozo");
        assert_eq!(marker, "/* CONTINUE */");
        // El trozo entra en el PRIMER marcador (el del <style>); el del <script>
        // sigue vivo y el trozo re-abre su hueco.
        // Go: si la cola ya trae un marcador vivo (el del <script>), el trozo
        // entra sin proclamar otro — los huecos restantes siguen llenos.
        assert!(next.contains("<style>.x { color: red; }</style>"), "{next}");
        assert!(next.contains("<script>/* CONTINUE */</script>"));
        // Con documento cerrado en el trozo, no se re-abre marcador.
        let original = "<html><!-- CONTINUE --></html>";
        let (next, _) = apply_chunk_at_continue_marker(original, "todo </html>").unwrap();
        assert!(!next.contains("CONTINUE"), "{next}");
        // Trozo inútil → None.
        assert!(apply_chunk_at_continue_marker(original, "  ").is_none());
    }

    #[test]
    fn test_insert_continue_marker_before_close() {
        let got =
            insert_continue_marker_before_close("<html><body>x</body></html>", "<!-- CONTINUE -->");
        assert_eq!(
            got,
            "<html><body>x<!-- CONTINUE -->
</body></html>"
        );
        let got = insert_continue_marker_before_close("<html>x</html>", "<!-- CONTINUE -->");
        assert_eq!(
            got,
            "<html>x<!-- CONTINUE -->
</html>"
        );
        let got = insert_continue_marker_before_close("sin cierre", "<!-- CONTINUE -->");
        assert_eq!(
            got,
            "sin cierre
<!-- CONTINUE -->
"
        );
    }

    #[test]
    fn test_keep_continue_marker() {
        assert_eq!(
            keep_continue_marker("", "<!-- CONTINUE -->"),
            "<!-- CONTINUE -->"
        );
        assert_eq!(
            keep_continue_marker("ya trae <!-- CONTINUE -->", "<!-- CONTINUE -->"),
            "ya trae <!-- CONTINUE -->"
        );
        assert_eq!(
            keep_continue_marker("cerrado </html>", "<!-- CONTINUE -->"),
            "cerrado </html>"
        );
        assert_eq!(
            keep_continue_marker("trozo", "/* CONTINUE */"),
            "trozo
/* CONTINUE */
"
        );
    }

    #[test]
    fn test_append_build_followup_con_marcador() {
        let dir = temp_dir("pw_follow");
        let path = std::path::Path::new(&dir)
            .join("index.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(&path, "<html><body><!-- CONTINUE --></body></html>").unwrap();
        let got = append_build_followup("Escribiendo...", &path);
        assert!(got.contains("Ruta: "), "{got}");
        assert!(got.contains("INCOMPLETO. No escribas un mensaje final."));
        assert!(got.contains("old_string DEBE ser exactamente:"));
        assert!(got.contains("<!-- CONTINUE -->"));
        // Sin marcador en disco: no hay aviso de INCOMPLETO.
        let path2 = std::path::Path::new(&dir)
            .join("otro.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(&path2, "<html>ok</html>").unwrap();
        let got = append_build_followup("Echo.", &path2);
        assert!(!got.contains("INCOMPLETO"));
    }

    #[test]
    fn test_peek_edit_file_args() {
        let ctx = TurnContext::default();
        let (path, old, new, ok) = peek_edit_file_args(
            &ctx,
            r#"{"path":"a.html","old_string":"x","new_string":"y"}"#,
        );
        assert!(ok && old == "x" && new == "y");
        assert!(path.contains("a.html"), "{path}");
        // JSON truncado: los campos se pescan a mano.
        let truncado = r#"{"path":"b.html","old_string":"marcador","new_string":"trozo largu";}"#;
        let (path, old, new, ok) = peek_edit_file_args(&ctx, truncado);
        // Go: con old y new recuperados del JSON parcial, ok=true.
        assert!(ok);
        assert_eq!(old, "marcador");
        assert_eq!(new, "trozo largu");
        assert!(path.contains("b.html"), "{path}");
    }

    #[test]
    fn test_dedupe_tail_closes() {
        let dup = "<html><body></body></html></body></html>";
        assert_eq!(
            dedupe_tail_closes("x.html", dup),
            "<html><body></body></html>
"
        );
        // Sin la cola duplicada, tal cual.
        let ok = "<html><body></body></html>";
        assert_eq!(dedupe_tail_closes("x.html", ok), ok);
        // En no-HTML no toca nada.
        assert_eq!(dedupe_tail_closes("x.txt", dup), dup);
    }

    #[test]
    fn test_maybe_anchor_incomplete_write() {
        let got = maybe_anchor_incomplete_write("x.html", "<html><body>medio");
        assert!(
            got.ends_with(
                "<!-- CONTINUE -->
"
            ),
            "{got}"
        );
        // Cerrado: tal cual.
        assert_eq!(
            maybe_anchor_incomplete_write("x.html", "<html>ok</html>"),
            "<html>ok</html>"
        );
        // Sin marcador ya presente: tal cual.
        let con = "<html><!-- CONTINUE --></html>";
        assert_eq!(maybe_anchor_incomplete_write("x.html", con), con);
    }

    #[test]
    fn test_chunk_from_failed_edits() {
        let edits = vec![
            TextReplacement::new("a", "  trozo uno  "),
            TextReplacement::new("b", "<!-- CONTINUE -->"),
            TextReplacement::new(
                "c",
                "trozo dos
",
            ),
        ];
        assert_eq!(
            chunk_from_failed_edits(&edits),
            "trozo uno
trozo dos"
        );
    }

    #[test]
    fn test_commit_chunk_at_marker_real() {
        let dir = temp_dir("pw_commit");
        let path = std::path::Path::new(&dir)
            .join("page.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(&path, "<html><style><!-- CONTINUE --></style></html>").unwrap();
        let ctx = TurnContext::default();
        let step = commit_chunk_at_marker(&ctx, &path, ".x { margin: 0; }", "apply_patch")
            .expect("el rescate aplica");
        assert_eq!(step.title, "Aplicar parche");
        assert!(step.content.contains("Parche aplicado"), "{}", step.content);
        let data = std::fs::read_to_string(&path).unwrap();
        assert!(data.contains(
            ".x { margin: 0; }
<!-- CONTINUE -->"
        ));
        // Un trozo JS sobre un <style> limpio se niega (audio-0172): el
        // rescate devuelve None y el parche normal sale en el reintento.
        std::fs::write(&path, "<html><style><!-- CONTINUE --></style></html>").unwrap();
        let step = commit_chunk_at_marker(
            &ctx,
            &path,
            "document.addEventListener('click', go);",
            "apply_patch",
        );
        assert!(
            step.is_none(),
            "un JS en el <style> limpio se niega: {:?}",
            step.map(|s| s.content)
        );
        // Y un trozo CSS normal sí se aplica.
        let step = commit_chunk_at_marker(&ctx, &path, ".x { margin: 0; }", "apply_patch");
        assert!(step.is_some(), "un CSS entra por el rescate");
    }
}
