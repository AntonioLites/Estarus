//! Herramientas nativas (parte pura), port de
//! `Estarus/internal/estarus/agent_native_tools.go`. El despacho con estado
//! (`executeNativeToolContext`, `execNativeToolCore`, los gates) va con el
//! orquestador del service; aquí viven los parsers de parche, los recortes de
//! prompt y los helpers de argumentos que todo el resto consume.

use estarus_rules::anchors::anchors_hint;
use estarus_rules::natives::{
    normalize_native_tool_name, string_arg, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP,
    NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_READ_FILE, NATIVE_TOOL_READ_SKILL, NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::partial::continue_marker_in;
use estarus_rules::read_digest::digest_file;
use estarus_rules::types::AgentToolStep;
use estarus_rules::workspace::expand_user_path;

use super::approval::tool_approval_title;
use super::TurnContext;

/// `intArg` (agent_grep_find.go): el primer entero que aparezca entre las
/// claves. Los valores en cadena también valen.
pub fn int_arg(args: &serde_json::Map<String, serde_json::Value>, def: i32, keys: &[&str]) -> i32 {
    for key in keys {
        match args.get(*key) {
            Some(serde_json::Value::Number(n)) => {
                if let Some(v) = n.as_i64() {
                    return v as i32;
                }
                if let Some(v) = n.as_f64() {
                    return v as i32;
                }
            }
            Some(serde_json::Value::String(s)) => {
                if let Ok(v) = s.trim().parse::<i64>() {
                    return v as i32;
                }
                if let Ok(v) = s.trim().parse::<f64>() {
                    return v as i32;
                }
            }
            _ => {}
        }
    }
    def
}

/// `capitalizeSpanish` (user_errors.go).
pub fn capitalize_spanish(s: &str) -> String {
    let s = s.trim();
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// La flag `CREATE_NO_WINDOW` de los procesos lanzados por el agente (el
/// `SysProcAttr{HideWindow: true, CreationFlags: 0x08000000}` de Go).
pub fn apply_hide_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// `toolFail` completo: título por herramienta + error capitalizado.
pub fn tool_fail(name: &str, msg: &str) -> AgentToolStep {
    let normalized = normalize_native_tool_name(name);
    let mut title = tool_approval_title(name);
    if title.is_empty() || title == normalized {
        title = "Herramienta".to_string();
    }
    AgentToolStep {
        name: name.to_string(),
        title,
        content: format!("Error: {}", capitalize_spanish(msg.trim())),
        ..Default::default()
    }
}

/// `describeOSPathError`: el error crudo del SO se convierte en directiva
/// accionable en español (falla real 06/10). El resto de errores, tal cual.
pub fn describe_os_path_error(path: &str, msg: &str, is_dir: bool) -> String {
    let lower = msg.to_lowercase();
    let missing = lower.contains("cannot find the path")
        || lower.contains("cannot find the file")
        || lower.contains("file does not exist")
        || msg.contains("no puede encontrar la ruta")
        || msg.contains("no existe")
        || lower.contains("system cannot find the file")
        || lower.contains("el sistema no puede encontrar");
    if !missing {
        return msg.to_string();
    }
    if is_dir {
        format!(
            "La carpeta «{path}» no existe (revisa la ruta por si tiene erratas). \
             No la repitas con esta ruta: lista la carpeta padre con list_dir, \
             o escribe el archivo con write_file si toca crearlo."
        )
    } else {
        format!(
            "El archivo «{path}» no existe en esa ruta (revisa la ruta por si tiene erratas). \
             No la repitas con esta ruta: lista la carpeta padre con list_dir o find, \
             o escribe el archivo con write_file si es nuevo."
        )
    }
}

// --- recortes de prompt (lecturas que resumen, constitución §3, Pi §5b) ---

/// `clipFileForEditPrompt`: el volcado de un archivo para el prompt de edición.
/// Largo → índice de anclas; corto → texto completo; plan → sin empuje de
/// apply_patch.
pub fn clip_file_for_edit_prompt(path: &str, text: &str, planning: bool) -> String {
    let limit = if path.to_lowercase().ends_with(".html") || path.to_lowercase().ends_with(".htm") {
        14_000
    } else {
        8_000
    };
    let hint = if !planning {
        anchors_hint(text)
    } else {
        String::new()
    };
    let anchor_nota = if !hint.is_empty() {
        "\nPara editar un bloque: «anchor» con una ancla de «Anclas:» + «new_string» (sustituye el bloque entero; con old_string dentro del bloque solo cambia ese trozo)."
    } else {
        ""
    };
    if text.chars().count() <= limit {
        // Fase de plan: la cola no empuja apply_patch (escritura prohibida
        // pre-aprobación); empuja la propuesta del plan (paridad ZCode).
        let mut note = "\nNo pidas este archivo al usuario. Si está recortado, llama grep o vuelve a read_file.".to_string();
        if planning {
            note += "\nEstás en modo plan: propone el plan con <!--PLAN--> cuando tengas lo necesario; aún no se han hecho cambios.";
        } else if estarus_rules::partial::file_has_continue_marker(path) {
            // El empujón apply_patch solo tiene sentido con hueco abierto;
            // con lectura completa y documento cerrado, la cola era ruido.
            note += " Luego apply_patch al marcador CONTINUE.";
        }
        return format!("Contenido de {path}:\n{text}{hint}{note}{anchor_nota}");
    }
    // Lectura que resume: del archivo que no cabe se muestra la estructura
    // completa —una línea por bloque—; el contenido exacto va por rango.
    let mut note = "\nNo pidas este archivo al usuario. Para localizar algo, llama grep; para ver líneas concretas, read_file con start_line y line_count.".to_string();
    if planning {
        note += "\nEstás en modo plan: propone el plan con <!--PLAN--> cuando tengas lo necesario; aún no se han hecho cambios.";
    } else {
        note += " Luego edita: por ancla, o con el old_string exacto del rango que pediste.";
    }
    format!(
        "Contenido de {path} ({} líneas; lectura que resume):\n{}{}{}",
        text.matches('\n').count() + 1,
        digest_file(text),
        hint,
        note.to_string() + anchor_nota
    )
}

/// `inspectionReadTokenBudget`.
pub fn inspection_read_token_budget(context_window: i32, prompt_tokens: i32) -> i32 {
    let context_window = if context_window <= 0 {
        32_768
    } else {
        context_window
    };
    let prompt_tokens = prompt_tokens.max(0);
    // Sitio para el sistema/historial y una respuesta final sustanciosa.
    let mut reserve = context_window / 3;
    if reserve < 4096 {
        reserve = 4096;
    }
    let mut available = context_window - prompt_tokens - reserve;
    if available < 2048 {
        available = 2048;
    }
    available
}

/// `clipFileForReviewPrompt`: la vista adaptada al presupuesto de tokens.
pub fn clip_file_for_review_prompt(
    path: &str,
    text: &str,
    args: &serde_json::Map<String, serde_json::Value>,
    token_budget: i32,
) -> String {
    let token_budget = token_budget.max(2048);
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut start_line = int_arg(args, 1, &["start_line", "startLine", "offset"]);
    let line_count = int_arg(args, 0, &["line_count", "lineCount", "limit"]);
    if start_line < 1 {
        start_line = 1;
    }
    let range_requested = start_line > 1 || line_count > 0;
    if range_requested {
        let start = (start_line - 1) as usize;
        if start >= lines.len() {
            return format!(
                "Contenido de {path}: el rango empieza en la línea {start_line}, pero el archivo tiene {} líneas.",
                lines.len()
            );
        }
        let mut end = lines.len();
        if line_count > 0 && start + (line_count as usize) < end {
            end = start + line_count as usize;
        }
        let body = lines[start..end].join("\n");
        let header = format!(
            "Contenido de {path} (líneas {}-{} de {}):\n",
            start + 1,
            end,
            lines.len()
        );
        let _ = start_line;
        if crate::infra::usage::estimate_text_tokens(&format!("{header}{body}")) as i32
            <= token_budget
        {
            return format!("{header}{body}");
        }
        let budget = token_budget - crate::infra::usage::estimate_text_tokens(&header) as i32;
        return format!("{header}{}", adaptive_review_excerpt(&body, None, budget));
    }

    let runes: Vec<char> = text.chars().collect();
    let header = format!(
        "Contenido completo de {path} ({} caracteres, {} líneas):\n",
        runes.len(),
        lines.len()
    );
    if crate::infra::usage::estimate_text_tokens(&format!("{header}{text}")) as i32 <= token_budget
    {
        return format!(
            "Contenido completo de {path} ({} caracteres, {} líneas):\n{text}",
            runes.len(),
            lines.len()
        );
    }

    let outline = review_structure_outline(&lines);
    let mut excerpt_budget =
        token_budget - crate::infra::usage::estimate_text_tokens(&outline) as i32 - 220;
    if excerpt_budget < 1024 {
        excerpt_budget = 1024;
    }
    let excerpt = adaptive_review_excerpt(text, Some(&runes), excerpt_budget);
    format!(
        "Contenido de {path} ({} caracteres, {} líneas; vista adaptada al contexto disponible: {token_budget} tokens).\n\
         Índice estructural:\n{outline}\n\n{excerpt}\n\
         Usa start_line y line_count solo si necesitas comprobar un hueco concreto.",
        runes.len(),
        lines.len()
    )
}

/// `adaptiveReviewExcerpt`: cabeza y cola proporcionadas al presupuesto.
pub fn adaptive_review_excerpt(text: &str, runes: Option<&[char]>, token_budget: i32) -> String {
    let owned: Vec<char>;
    let runes: &[char] = match runes {
        Some(r) => r,
        None => {
            owned = text.chars().collect();
            &owned
        }
    };
    let token_budget = token_budget.max(256);
    let max_runes = (token_budget as usize) * 4;
    if max_runes >= runes.len() {
        return text.to_string();
    }
    let head_n = max_runes * 3 / 5;
    let tail_n = max_runes - head_n;
    if head_n < 1 || tail_n < 1 {
        return runes[..max_runes].iter().collect();
    }
    let head: String = runes[..head_n].iter().collect();
    let tail: String = runes[runes.len() - tail_n..].iter().collect();
    format!("--- inicio ---\n{head}\n...\n--- final ---\n{tail}")
}

/// `reviewStructureOutline`: los hitos HTML/estructurales del archivo.
pub fn review_structure_outline(lines: &[&str]) -> String {
    let mut b = String::new();
    let mut count = 0;
    for (i, line) in lines.iter().enumerate() {
        let lower = line.to_lowercase();
        let landmark = [
            "<title", "<h1", "<h2", "<h3", "<section", "<nav", "<script", "<style", "<canvas",
            "<form",
        ]
        .iter()
        .any(|m| lower.contains(m));
        if !landmark {
            continue;
        }
        b.push_str(&format!(
            "L{}: {}\n",
            i + 1,
            crate::stores::truncate_runes(line.trim(), 180)
        ));
        count += 1;
        if count >= 60 {
            b.push_str("… índice limitado a 60 hitos\n");
            break;
        }
    }
    if count == 0 {
        return "Sin hitos HTML/estructurales detectados.".to_string();
    }
    b.trim().to_string()
}

/// `fileRangeRequested`.
pub fn file_range_requested(args: &serde_json::Map<String, serde_json::Value>) -> bool {
    let start_line = int_arg(args, 1, &["start_line", "startLine", "offset"]);
    let line_count = int_arg(args, 0, &["line_count", "lineCount", "limit"]);
    start_line > 1 || line_count > 0
}

/// `inspectionToolAllowed`.
pub fn inspection_tool_allowed(name: &str) -> bool {
    matches!(
        normalize_native_tool_name(name).as_str(),
        NATIVE_TOOL_READ_FILE
            | NATIVE_TOOL_LIST_DIR
            | NATIVE_TOOL_GREP
            | NATIVE_TOOL_FIND
            | NATIVE_TOOL_READ_SKILL
    )
}

// --- parsers de parche (recambios) ---

/// `collectEditReplacements`: los recambios del payload de edición, de las
/// cuatro claves de lista, del parche en texto o de las parejas old/new.
pub fn collect_edit_replacements(
    args: &serde_json::Map<String, serde_json::Value>,
) -> Vec<crate::agent::TextReplacement> {
    let mut out: Vec<crate::agent::TextReplacement> = Vec::new();
    for key in ["edits", "hunks", "replacements", "changes"] {
        out.extend(replacements_from_value(args.get(key)));
        if !out.is_empty() {
            return out;
        }
    }
    let patch = string_arg(args, &["patch", "diff"]);
    if !patch.is_empty() {
        let from_patch = parse_search_replace_blocks(&patch);
        if !from_patch.is_empty() {
            return from_patch;
        }
        let from_patch = parse_cursor_patch(&patch);
        if !from_patch.is_empty() {
            return from_patch;
        }
        return parse_unified_diff_hunks(&patch);
    }
    let old = string_arg(
        args,
        &[
            "old_string",
            "oldString",
            "old_str",
            "old",
            "oldText",
            "search",
            "original",
            "before",
            "target",
        ],
    );
    let neu = string_arg(
        args,
        &[
            "new_string",
            "newString",
            "new_str",
            "new",
            "newText",
            "replace",
            "replacement",
            "after",
            "with",
        ],
    );
    // Ancla sin old_string: el bloque anclado hará de old_string cuando resuelva.
    let anchor = string_arg(args, &["anchor", "ancla"]);
    if !old.is_empty() || (!anchor.trim().is_empty() && !neu.is_empty()) {
        out.push(crate::agent::TextReplacement::new(old, neu));
    }
    out
}

/// `replacementsFromValue` sobre un `Value` de JSON.
pub fn replacements_from_value(
    v: Option<&serde_json::Value>,
) -> Vec<crate::agent::TextReplacement> {
    let Some(v) = v else {
        return Vec::new();
    };
    match v {
        serde_json::Value::Array(items) => {
            let mut out = Vec::new();
            for raw in items {
                out.extend(replacements_from_value(Some(raw)));
            }
            out
        }
        serde_json::Value::Object(t) => {
            let old = string_arg(
                t,
                &[
                    "old_string",
                    "oldString",
                    "old_str",
                    "oldText",
                    "old",
                    "search",
                    "original",
                    "before",
                    "target",
                ],
            );
            let neu = string_arg(
                t,
                &[
                    "new_string",
                    "newString",
                    "new_str",
                    "newText",
                    "new",
                    "replace",
                    "replacement",
                    "after",
                    "with",
                ],
            );
            if !old.is_empty() {
                return vec![crate::agent::TextReplacement::new(old, neu)];
            }
            let mut out = Vec::new();
            for (_, item) in t {
                out.extend(replacements_from_value(Some(item)));
            }
            out
        }
        serde_json::Value::String(t) => {
            let s = t.trim();
            if s.is_empty() {
                return Vec::new();
            }
            if s.starts_with('{') || s.starts_with('[') {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(s) {
                    return replacements_from_value(Some(&parsed));
                }
            }
            let from_patch = parse_search_replace_blocks(s);
            if !from_patch.is_empty() {
                return from_patch;
            }
            let from_patch = parse_cursor_patch(s);
            if !from_patch.is_empty() {
                return from_patch;
            }
            parse_unified_diff_hunks(s)
        }
        _ => Vec::new(),
    }
}

/// `parseCursorPatch`: el formato `*** Begin Patch` / `*** Update File`.
pub fn parse_cursor_patch(patch: &str) -> Vec<crate::agent::TextReplacement> {
    if !patch.contains("*** Begin Patch") && !patch.contains("*** Update File") {
        return Vec::new();
    }
    parse_plus_minus_hunks(patch, true)
}

/// `parseUnifiedDiffHunks`.
pub fn parse_unified_diff_hunks(patch: &str) -> Vec<crate::agent::TextReplacement> {
    if !patch.contains("@@") && !patch.contains("--- ") {
        return Vec::new();
    }
    parse_plus_minus_hunks(patch, false)
}

/// `parsePlusMinusHunks`: el motor común de los dos formatos de diff.
pub fn parse_plus_minus_hunks(
    patch: &str,
    skip_file_headers: bool,
) -> Vec<crate::agent::TextReplacement> {
    let mut old_lines: Vec<&str> = Vec::new();
    let mut new_lines: Vec<&str> = Vec::new();
    let mut out: Vec<crate::agent::TextReplacement> = Vec::new();
    let flush = |old_lines: &mut Vec<&str>,
                 new_lines: &mut Vec<&str>,
                 out: &mut Vec<crate::agent::TextReplacement>| {
        let old = old_lines.join("\n");
        let old = old.strip_suffix('\n').unwrap_or(&old);
        let neu = new_lines.join("\n");
        let neu = neu.strip_suffix('\n').unwrap_or(&neu);
        if !old.trim().is_empty() {
            out.push(crate::agent::TextReplacement::new(old, neu));
        }
        old_lines.clear();
        new_lines.clear();
    };
    let normalized = patch.replace("\r\n", "\n");
    for line in normalized.split('\n') {
        if skip_file_headers
            && (line.starts_with("***")
                || line.starts_with("@@")
                || line.starts_with("diff ")
                || line.starts_with("index "))
        {
            flush(&mut old_lines, &mut new_lines, &mut out);
            continue;
        }
        if line.starts_with("@@")
            || line.starts_with("diff ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
        {
            flush(&mut old_lines, &mut new_lines, &mut out);
            continue;
        }
        if let Some(rest) = line.strip_prefix('-') {
            old_lines.push(rest);
        } else if let Some(rest) = line.strip_prefix('+') {
            new_lines.push(rest);
        } else if let Some(rest) = line.strip_prefix(' ') {
            old_lines.push(rest);
            new_lines.push(rest);
        }
    }
    flush(&mut old_lines, &mut new_lines, &mut out);
    out
}

/// `parseSearchReplaceBlocks`: los bloques `<<<<<<< SEARCH` / `=======` /
/// `>>>>>>> REPLACE` (el formato de la edición por búsqueda).
pub fn parse_search_replace_blocks(patch: &str) -> Vec<crate::agent::TextReplacement> {
    const BEGIN: &str = "<<<<<<< SEARCH";
    const MID: &str = "=======";
    const END: &str = ">>>>>>> REPLACE";
    let mut out = Vec::new();
    let mut rest = patch;
    while let Some(bi) = rest.find(BEGIN) {
        rest = &rest[bi + BEGIN.len()..];
        rest = rest.trim_start_matches("\r\n").trim_start_matches('\n');
        let Some(mi) = rest.find(MID) else {
            break;
        };
        let mut old = &rest[..mi];
        rest = &rest[mi + MID.len()..];
        rest = rest.trim_start_matches("\r\n").trim_start_matches('\n');
        let Some(ei) = rest.find(END) else {
            break;
        };
        let mut neu = &rest[..ei];
        rest = &rest[ei + END.len()..];
        old = old.trim_end_matches("\r\n").trim_end_matches('\n');
        neu = neu.trim_end_matches("\r\n").trim_end_matches('\n');
        if !old.is_empty() {
            out.push(crate::agent::TextReplacement::new(old, neu));
        }
    }
    out
}

/// `stripAllContinueMarkers`: quita todos los marcadores de continuación.
pub fn strip_all_continue_markers(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..8 {
        let marker = continue_marker_in(&text);
        if marker.is_empty() {
            break;
        }
        text = text.replace(&marker, "");
    }
    text
}

/// `looksLikeTruncationJunk` (agent_partial_write.go).
pub fn looks_like_truncation_junk(s: &str) -> bool {
    s.contains("TRUNCATED_BY_MAX_TOKENS")
}

/// `usefulPatchPayload`.
pub fn useful_patch_payload(s: &str) -> bool {
    if looks_like_truncation_junk(s) {
        return false;
    }
    let t = strip_all_continue_markers(s);
    let t = t.trim();
    !t.is_empty()
}

/// `materializeMissingFileFromEdits`: un solo retazo grande con el ancla vieja
/// vacía, diminuta o contenida en el nuevo → el «old» describe el documento
/// entero: se crea el fichero con el nuevo, no hay edición.
pub fn materialize_missing_file_from_edits(
    edits: &[crate::agent::TextReplacement],
) -> Option<String> {
    if edits.len() != 1 {
        return None;
    }
    let ed = &edits[0];
    if !useful_patch_payload(&ed.new) || ed.new.trim().len() < 200 {
        return None;
    }
    let old_trim = ed.old.trim();
    if old_trim.is_empty() {
        return Some(ed.new.clone());
    }
    if old_trim.len() <= 80 && ed.new.contains(&ed.old) {
        return Some(ed.new.clone());
    }
    None
}

/// `writeMissingFileFromPatch`: crear la carpeta y el archivo que el parche
/// describía, reportado como escritura (no como parche sobre el vacío).
pub fn write_missing_file_from_patch(name: &str, path: &str, content: &str) -> AgentToolStep {
    if let Some(parent) = std::path::Path::new(path).parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return tool_fail(name, &e.to_string());
        }
    }
    if let Err(e) = std::fs::write(path, content) {
        return tool_fail(name, &e.to_string());
    }
    AgentToolStep {
        name: NATIVE_TOOL_WRITE_FILE.to_string(),
        title: "Escribir archivo".to_string(),
        content: format!(
            "Archivo creado desde el parche (no existía): {} bytes en {path}.\nRuta: {path}",
            content.len()
        ),
        details: Some(file_add_diff(
            &std::path::Path::new(path)
                .file_name()
                .map(|b| b.to_string_lossy().to_string())
                .unwrap_or_default(),
            content,
        )),
        ..Default::default()
    }
}

// --- argumentos y rutas ---

/// `parseToolArgsMap`: tolerante con JSON doblemente codificado y con el
/// argumento que llega como cadena suelta.
pub fn parse_tool_args_map(raw: &str) -> serde_json::Map<String, serde_json::Value> {
    let raw = raw.trim();
    if raw.is_empty() {
        return serde_json::Map::new();
    }
    if let Ok(as_map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) {
        return normalize_nested_tool_args(as_map);
    }
    // JSON como cadena: "{\"path\":\"...\"}"
    if let Ok(as_string) = serde_json::from_str::<String>(raw) {
        let as_string = as_string.trim().to_string();
        if !as_string.is_empty() && as_string.starts_with('{') {
            if let Ok(nested) =
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&as_string)
            {
                return normalize_nested_tool_args(nested);
            }
            return serde_json::Map::new();
        }
        if !as_string.is_empty() {
            let mut m = serde_json::Map::new();
            for key in ["path", "command", "query", "content"] {
                m.insert(
                    key.to_string(),
                    serde_json::Value::String(as_string.clone()),
                );
            }
            return m;
        }
        return serde_json::Map::new();
    }
    if raw.starts_with('{') {
        return serde_json::Map::new();
    }
    let mut m = serde_json::Map::new();
    for key in ["path", "command", "query"] {
        m.insert(key.to_string(), serde_json::Value::String(raw.to_string()));
    }
    m
}

/// `normalizeNestedToolArgs`: los modelos a veces meten el objeto entero
/// dentro de «path».
pub fn normalize_nested_tool_args(
    mut args: serde_json::Map<String, serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    if let Some(serde_json::Value::String(p)) = args.get("path") {
        let p = p.trim();
        if p.starts_with('{') {
            if let Ok(nested) =
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(p)
            {
                let np = string_arg(
                    &nested,
                    &[
                        "path",
                        "file_path",
                        "filePath",
                        "ruta",
                        "file",
                        "folder",
                        "directory",
                    ],
                );
                if !np.is_empty() {
                    args.insert("path".into(), serde_json::Value::String(np));
                } else {
                    args.remove("path");
                }
                for (k, v) in nested {
                    args.entry(k).or_insert(v);
                }
            }
        }
    }
    args
}

/// `boolArg`.
pub fn bool_arg(args: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> bool {
    for key in keys {
        match args.get(*key) {
            Some(serde_json::Value::Bool(b)) => return *b,
            Some(serde_json::Value::String(s)) => {
                let s = s.trim().to_lowercase();
                if matches!(s.as_str(), "true" | "yes" | "sí" | "1") {
                    return true;
                }
                if matches!(s.as_str(), "false" | "no" | "0") {
                    return false;
                }
            }
            Some(serde_json::Value::Number(n)) if n.as_i64() == Some(1) => return true,
            _ => {}
        }
    }
    false
}

/// `chunkFromEditArgs` (agent_partial_write.go).
pub fn chunk_from_edit_args(args: &serde_json::Map<String, serde_json::Value>) -> String {
    string_arg(
        args,
        &[
            "content",
            "contenido",
            "html",
            "code",
            "text",
            "body",
            "new_string",
            "newString",
            "newText",
            "new",
            "replacement",
            "chunk",
            "insert",
        ],
    )
}

/// `looksLikeFullDocument`.
pub fn looks_like_full_document(chunk: &str) -> bool {
    let s = chunk.trim().to_lowercase();
    if s.len() < 40 {
        return false;
    }
    s.starts_with("<!doctype") || s.starts_with("<html")
}

/// `toolFilePathArgCtx` (la variante sin App, R35): con raíz del turno si el
/// ctx la trae; sin ella, semántica vieja (pista global).
pub fn tool_file_path_arg(
    ctx: &TurnContext,
    args: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let raw = string_arg(
        args,
        &[
            "path",
            "file_path",
            "filePath",
            "filepath",
            "ruta",
            "file",
            "filename",
            "target",
            "folder",
            "directory",
            "dir",
            "workspace",
            "cwd",
        ],
    );
    match ctx.turn_root() {
        Some(root) => estarus_rules::workspace::expand_user_path_root(&raw, &root),
        None => expand_user_path(&raw),
    }
}

/// `defaultToolSearchPath` (agent_native_tools.go:1495): el escritorio del
/// usuario.
pub fn default_tool_search_path() -> String {
    estarus_rules::workspace::user_desktop_dir()
}

/// La variante con TurnContext (R35): la raíz del turno manda.
pub fn default_tool_search_path_ctx(ctx: &TurnContext) -> String {
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => root,
        Some(_) => default_tool_search_path(),
        None => default_tool_search_path(),
    }
}

/// `relocatePathToTurnRoot` (agent_native_tools.go:1506).
pub fn relocate_path_to_turn_root(path: &str) -> String {
    crate::stores::permission_rules::relocate_path_to_turn_root(path)
}

/// `resolveToolFilePathCtx`: el path resuelto, con fallback a la última ruta
/// escrita (el «reutiliza el archivo que acabas de escribir»).
pub fn resolve_tool_file_path(
    ctx: &TurnContext,
    args: &serde_json::Map<String, serde_json::Value>,
    fallback_path: &str,
) -> String {
    let mut p = tool_file_path_arg(ctx, args);
    if p.is_empty() {
        p = fallback_path.trim().to_string();
        if !p.is_empty() {
            p = match ctx.turn_root() {
                Some(root) if !root.is_empty() => {
                    estarus_rules::workspace::expand_user_path_root(&p, &root)
                }
                _ => expand_user_path(&p),
            };
        }
    }
    p
}

// --- diffs para el detalle UI ---

/// `fileAddDiff`: diff unificado de «archivo nuevo» (todo +).
pub fn file_add_diff(filename: &str, content: &str) -> String {
    let mut out = format!("--- /dev/null\n+++ {filename}\n");
    let mut count = 0;
    for line in content.replace("\r\n", "\n").split('\n') {
        out.push_str(&format!("+{line}\n"));
        count += 1;
        if count >= 400 {
            out.push_str("@@ recorte del diff UI (400+ líneas) @@\n");
            break;
        }
    }
    out
}

/// `unifiedReplaceDiff`: diff unificado de recambio old→new.
pub fn unified_replace_diff(filename: &str, old_str: &str, new_str: &str) -> String {
    let mut out = format!("--- {filename}\n+++ {filename}\n");
    let old_norm = old_str.replace("\r\n", "\n");
    let new_norm = new_str.replace("\r\n", "\n");
    let mut old_lines = old_norm.split('\n').peekable();
    let mut new_lines = new_norm.split('\n').peekable();
    let mut count = 0;
    loop {
        let (o, n) = (old_lines.peek(), new_lines.peek());
        match (o, n) {
            (Some(&o), Some(&n)) if o == n => {
                out.push_str(&format!(" {o}\n"));
                old_lines.next();
                new_lines.next();
            }
            (Some(&o), _) => {
                out.push_str(&format!("-{o}\n"));
                old_lines.next();
            }
            (_, Some(&n)) => {
                out.push_str(&format!("+{n}\n"));
                new_lines.next();
            }
            (None, None) => break,
        }
        count += 1;
        if count >= 800 {
            out.push_str("@@ recorte del diff UI (800+ líneas) @@\n");
            break;
        }
    }
    out
}

/// El `tool_args_json_complete` del Go viene de rules natives; se reexporta
/// para que los despachos lo encuentren aquí.
pub use estarus_rules::natives::tool_args_json_complete as args_json_complete;

#[cfg(test)]

mod tests {
    use super::*;
    use crate::agent::TextReplacement;

    #[test]
    fn test_parse_search_replace_blocks() {
        let patch = "preamble
<<<<<<< SEARCH
uno
dos
=======
UNO
DOS
>>>>>>> REPLACE
";
        let got = parse_search_replace_blocks(patch);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].old,
            "uno
dos"
        );
        assert_eq!(
            got[0].new,
            "UNO
DOS"
        );
        // Bloques vacíos no se dan de alta.
        let vacio = "<<<<<<< SEARCH
=======
nuevo
>>>>>>> REPLACE";
        assert!(parse_search_replace_blocks(vacio).is_empty());
    }

    #[test]
    fn test_parse_plus_minus_y_formats() {
        let diff = "@@ -1,2 +1,2 @@
- viejo
+ nuevo
 contexto
";
        let got = parse_unified_diff_hunks(diff);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].old,
            " viejo
contexto"
        );
        assert_eq!(
            got[0].new,
            " nuevo
contexto"
        );
        // Sin @@ ni --- : no es un diff.
        assert!(parse_unified_diff_hunks("texto plano").is_empty());
        // El cursor patch pide cabeceras explícitas.
        assert_eq!(
            parse_cursor_patch(
                "*** Begin Patch
-x
+y
"
            )
            .len(),
            1
        );
        assert!(parse_cursor_patch(
            "-x
+y
"
        )
        .is_empty());
    }

    #[test]
    fn test_collect_edit_replacements() {
        let mut args = serde_json::Map::new();
        args.insert(
            "edits".into(),
            serde_json::json!([{"old_string": "a", "new_string": "b"}]),
        );
        assert_eq!(
            collect_edit_replacements(&args),
            vec![TextReplacement::new("a", "b")]
        );
        // Sin lista: de old/new.
        let mut args2 = serde_json::Map::new();
        args2.insert("old_string".into(), serde_json::json!("viejo"));
        args2.insert("new_string".into(), serde_json::json!("nuevo"));
        assert_eq!(
            collect_edit_replacements(&args2),
            vec![TextReplacement::new("viejo", "nuevo")]
        );
        // Ancla sin old: entra con old vacío.
        let mut args3 = serde_json::Map::new();
        args3.insert("anchor".into(), serde_json::json!(" ancla "));
        args3.insert("new_string".into(), serde_json::json!("x"));
        let got = collect_edit_replacements(&args3);
        assert_eq!(got.len(), 1);
        assert!(got[0].old.is_empty() && got[0].new == "x");
    }

    #[test]
    fn test_parse_tool_args_map_tolerante() {
        let got = parse_tool_args_map(r#"{"path": "a.html"}"#);
        assert_eq!(got["path"], "a.html");
        // Doble codificación.
        let got = parse_tool_args_map(r#""{\"path\": \"b.html\"}""#);
        assert_eq!(got["path"], "b.html");
        // Cadena suelta.
        let got = parse_tool_args_map("c.txt");
        assert_eq!(got["path"], "c.txt");
        assert_eq!(got["command"], "c.txt");
        // JSON roto.
        assert!(parse_tool_args_map("{roto").is_empty());
        // Objeto entero dentro de "path".
        let got =
            parse_tool_args_map(r#"{"path": "{\"path\": \"real.html\", \"content\": \"x\"}"}"#);
        assert_eq!(got["path"], "real.html");
        assert_eq!(got["content"], "x");
    }

    #[test]
    fn test_materialize_missing_file_from_edits() {
        let grande = "x".repeat(250);
        let edits = vec![TextReplacement::new("", grande.clone())];
        assert_eq!(
            materialize_missing_file_from_edits(&edits),
            Some(grande.clone())
        );
        let edits = vec![TextReplacement::new("x", format!("{grande}y"))];
        assert!(materialize_missing_file_from_edits(&edits).is_some());
        let edits = vec![
            TextReplacement::new("", grande.clone()),
            TextReplacement::new("", grande),
        ];
        assert!(materialize_missing_file_from_edits(&edits).is_none());
    }

    #[test]
    fn test_strip_markers_y_junk() {
        let texto = "a
<!-- ESTARUS_CONTINUE -->
b";
        let limpio = strip_all_continue_markers(texto);
        assert!(limpio.contains("a") && limpio.contains("b"));
        assert!(!limpio.contains("ESTARUS_CONTINUE"));
        assert!(looks_like_truncation_junk("x [TRUNCATED_BY_MAX_TOKENS]"));
        assert!(!useful_patch_payload("[TRUNCATED_BY_MAX_TOKENS]"));
        assert!(useful_patch_payload(" contenido real "));
    }

    #[test]
    fn test_clip_file_for_edit_prompt() {
        let corto = "una
dos
tres
";
        let out = clip_file_for_edit_prompt("corto.md", corto, false);
        assert!(out.starts_with("Contenido de corto.md:"));
        assert!(out.contains("No pidas este archivo al usuario."));
        let out = clip_file_for_edit_prompt("corto.md", corto, true);
        assert!(out.contains("modo plan"));
        assert!(!out.contains("apply_patch al marcador CONTINUE"));
        let largo = (0..2000)
            .map(|i| format!("linea {i}"))
            .collect::<Vec<_>>()
            .join(
                "
",
            );
        let out = clip_file_for_edit_prompt("largo.md", &largo, false);
        assert!(out.contains("lectura que resume"));
        assert!(out.contains("start_line"));
    }

    #[test]
    fn test_inspection_read_token_budget() {
        assert_eq!(inspection_read_token_budget(0, 0), 21_846);
        assert_eq!(inspection_read_token_budget(4096, 0), 2048);
        assert_eq!(inspection_read_token_budget(32768, 0), 21_846);
        assert_eq!(inspection_read_token_budget(32768, -5), 21_846);
    }

    #[test]
    fn test_adaptive_review_excerpt() {
        let texto: String = (0..1000).map(|i| format!("{i},")).collect();
        let out = adaptive_review_excerpt(&texto, None, 100);
        assert!(out.starts_with("--- inicio ---"));
        assert!(out.contains("--- final ---"));
        assert_eq!(adaptive_review_excerpt("hola", None, 5000), "hola");
    }

    #[test]
    fn test_describe_os_path_error() {
        let got = describe_os_path_error(
            r"C:\no\esiste.txt",
            "El sistema no puede encontrar la ruta especificada.",
            false,
        );
        assert!(got.contains("no existe en esa ruta"), "{got}");
        let got = describe_os_path_error(r"C:\no\carpeta", "cannot find the path", true);
        assert!(got.contains("La carpeta"), "{got}");
        assert_eq!(
            describe_os_path_error("x", "permiso denegado", false),
            "permiso denegado"
        );
    }

    #[test]
    fn test_args_helpers() {
        let mut args = serde_json::Map::new();
        args.insert("line_count".into(), serde_json::json!("12"));
        args.insert("double".into(), serde_json::json!(true));
        args.insert("double_str".into(), serde_json::json!(" yes "));
        assert_eq!(int_arg(&args, 0, &["line_count"]), 12);
        assert!(bool_arg(&args, &["double"]));
        assert!(bool_arg(&args, &["double_str"]));
        assert!(!bool_arg(&args, &["falta"]));
        assert!(args_json_complete(r#"{"a":1}"#));
        assert!(!args_json_complete(r#"{"a":"#));
    }

    #[test]
    fn test_diffs_ui() {
        let got = file_add_diff("nuevo.html", "<p>hola</p>");
        assert!(got.starts_with(
            "--- /dev/null
+++ nuevo.html
"
        ));
        assert!(got.contains("+<p>hola</p>"));
        let got = unified_replace_diff(
            "a.txt", "uno
dos", "uno
DOS",
        );
        assert!(got.contains("-dos") && got.contains("+DOS") && got.contains(" uno"));
    }

    #[test]
    fn test_tool_fail_y_capitalize() {
        let step = tool_fail("write_file", "la ruta es invalida");
        assert_eq!(step.title, "Escribir archivo");
        assert_eq!(step.content, "Error: La ruta es invalida");
        let step = tool_fail("desconocida", "algo fallo");
        assert_eq!(step.title, "Herramienta");
        assert_eq!(capitalize_spanish(" hola "), "Hola");
    }
}
