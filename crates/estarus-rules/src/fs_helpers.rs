//! Espejo 1:1 de `internal/estaruscore/rules/fs_helpers.go`.

use std::sync::OnceLock;

use regex::Regex;

use crate::types::{AgentToolStep, TaskSpec};
use crate::workspace;

fn base(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let t = norm.trim_end_matches('/');
    match t.rfind('/') {
        Some(i) if i + 1 < t.len() => t[i + 1..].to_string(),
        Some(0) if t.len() > 1 => t[1..].to_string(),
        Some(0) => "/".to_string(),
        Some(i) => t[i + 1..].to_string(),
        None => t.to_string(),
    }
}

fn parent(path: &str) -> String {
    workspace::parent_of_pub(path)
}

fn is_dir(p: &str) -> bool {
    !p.is_empty() && std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

fn abs_dir_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r#"(?i)[a-z]:\\(?:[^\\/:*?" <>|\r\n]+\\)*[^\\/:*?"<>|\r\n]+"#)
            .or_else(|_| {
                Regex::new(r#"(?i)[a-z]:[\\/](?:[^\\/:*?" <>|\r\n]+[\\/])*[^\\/:*?"<>|\r\n]+"#)
            })
            .unwrap()
    })
}

fn folder_patterns() -> &'static Vec<Regex> {
    static R: OnceLock<Vec<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        [
            r#"(?i)(?:carpeta|directorio|folder)\s+(?:en\s+(?:el\s+|la\s+)?|del\s+|de\s+(?:el\s+)?)?(?:escritorio|desktop|descargas|downloads|documentos|documents)\s+(?:llamad[oa]\s+|named\s+|que\s+se\s+llame\s+)?["“«]?([A-Za-z0-9][A-Za-z0-9._-]{2,80})"#,
            r#"(?i)(?:carpeta|directorio|folder)\s+(?:que\s+se\s+)?(?:llame|llamada|llamado|named?)\s+["“«]?([A-Za-z0-9][A-Za-z0-9._-]{2,80})"#,
            r#"(?i)llamad[oa]\s+["“«]?([A-Za-z0-9][A-Za-z0-9._-]{2,80})"#,
            r#"(?i)\ben\s+(?:la\s+)?(?:carpeta|folder)\s+["“«]?([A-Za-z0-9][A-Za-z0-9._-]{2,80})"#,
        ]
        .iter()
        .map(|p| Regex::new(p).unwrap())
        .collect()
    })
}

fn quoted_name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"["“«]([A-Za-z0-9][A-Za-z0-9._-]{2,80})["”»]"#).unwrap())
}

fn named_target_patterns() -> &'static Vec<Regex> {
    static R: OnceLock<Vec<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        [
            r#"(?i)["“«]([^"”»]{1,80})["”»]"#,
            r#"(?i)\b(?:llame|llamada|llamado|nombre|named?)\s+["“]?([^\s"'”»?]{1,80})["”]?"#,
            r#"(?i)\b(?:archivo|file)\s+(?:que\s+se\s+)?(?:llame|llamada|llamado)?\s*["“]?([^\s"'”»?]{1,80})["”]?"#,
        ]
        .iter()
        .map(|p| Regex::new(p).unwrap())
        .collect()
    })
}

pub fn extract_absolute_dir_from_prompt(prompt: &str) -> String {
    let mut best = String::new();
    for m in abs_dir_re().find_iter(prompt) {
        let raw = m.as_str();
        let trimmed = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let mut p = workspace::clean_path(trimmed);
        let mut base_name = base(&p);
        if looks_like_file_name(&base_name) {
            p = parent(&p);
            base_name = base(&p);
        }
        if p.is_empty() || p == "." || is_stop_word_name(&base_name) {
            continue;
        }
        if is_dir(&p) {
            if p.len() > best.len() {
                best = p.clone();
            }
            continue;
        }
        if !base_name.contains('.') && base_name.chars().count() >= 3 && p.len() > best.len() {
            best = p.clone();
        }
    }
    best
}

pub fn looks_like_file_name(name: &str) -> bool {
    let ext = match name.rfind('.') {
        Some(i) => name[i..].to_lowercase(),
        None => return false,
    };
    matches!(
        ext.as_str(),
        ".html"
            | ".htm"
            | ".css"
            | ".js"
            | ".ts"
            | ".tsx"
            | ".jsx"
            | ".json"
            | ".md"
            | ".txt"
            | ".py"
            | ".go"
            | ".ps1"
            | ".bat"
            | ".xml"
            | ".svg"
            | ".png"
            | ".jpg"
            | ".jpeg"
            | ".gif"
            | ".webp"
    )
}

pub fn extract_folder_name(prompt: &str, _lower: &str) -> String {
    // El código incrustado (``` … ```) no lleva destinos: son datos del
    // ejemplo. (Sondeo codigo-prompt-0177, 13/10/2026.)
    let prompt = strip_fenced_code(prompt);
    let prompt = prompt.as_str();
    let lower = prompt.to_lowercase();
    let _ = lower.as_str();
    let lower = lower.as_str();
    if !extract_absolute_dir_from_prompt(prompt).is_empty() {
        let abs = extract_absolute_dir_from_prompt(prompt);
        let name = sanitize_path_leaf(&base(&abs));
        if !name.is_empty() && !is_stop_word_name(&name) {
            return name;
        }
    }
    let _ = lower;
    for re in folder_patterns() {
        for caps in re.captures_iter(prompt) {
            let Some(g1) = caps.get(1) else { continue };
            let name = sanitize_path_leaf(g1.as_str());
            if name.is_empty() || is_stop_word_name(&name) || name.contains('.') {
                continue;
            }
            return name;
        }
    }
    // Comillas sueltas con pista de nombre cerca: «…» que va DESPUÉS de
    // «… llamada/llamada/nombrada …» es nombre; prosa entrecomillada no.
    for caps in quoted_name_re().captures_iter(prompt) {
        let Some(whole) = caps.get(0) else { continue };
        let Some(name_g) = caps.get(1) else { continue };
        let before_from = whole.start().saturating_sub(60);
        if !carpet_naming_hint(&prompt[before_from..name_g.end()]) {
            continue;
        }
        let name = sanitize_path_leaf(name_g.as_str());
        if !name.is_empty()
            && !is_stop_word_name(&name)
            && !name.contains('.')
            && looks_like_folder_leaf(&name)
        {
            return name;
        }
    }
    // Fallback heredado (0.0.77): nombre ADYACENTE a «carpeta» para sintaxis
    // rara que los patrones no cazan. Solo el primer campo con forma de nombre
    // tras una cadena de stop-words; al primer campo de contenido sin forma de
    // nombre se corta la búsqueda.
    if let Some(idx) = lower.find("carpeta") {
        for field in prompt[idx + "carpeta".len()..].split_whitespace() {
            let clean = field.trim_matches(|c: char| {
                c == ' '
                    || c == '\t'
                    || c == '.'
                    || c == ','
                    || c == ':'
                    || c == ';'
                    || c == '!'
                    || c == '?'
                    || c == '('
                    || c == ')'
                    || c == '«'
                    || c == '»'
                    || c == '"'
                    || c == '“'
                    || c == '”'
                    || c == '\''
            });
            if clean.is_empty() || is_stop_word_name(clean) {
                continue;
            }
            let name = sanitize_path_leaf(clean);
            if name.is_empty()
                || is_stop_word_name(&name)
                || name.contains('.')
                || looks_like_file_name(&name)
                || !looks_like_folder_leaf(&name)
            {
                break; // prosa, no un nombre: la búsqueda muere aquí
            }
            if name.chars().count() < 8 {
                break;
            }
            return name;
        }
    }
    String::new()
}

/// `carpetNamingHint`: el trozo de prompt que antecede al entrecomillado
/// contiene una pista de que lo entrecomillado es el nombre del destino.
fn carpet_naming_hint(before: &str) -> bool {
    let l = before.to_lowercase();
    for hint in [
        "llam",
        "llám",
        "nombr",
        "carpeta",
        "directorio",
        "folder",
        "proyecto",
    ] {
        if l.contains(hint) {
            return true;
        }
    }
    false
}

/// `stripFencedCode`: quita los bloques de código del prompt (cercados por
/// ``` en cualquier lengua, o ` entrecomillado corto) sustituyéndolos por
/// espacios para que las posiciones del resto no se muevan.
pub fn strip_fenced_code(prompt: &str) -> String {
    let bytes = prompt.as_bytes();
    let mut b = String::with_capacity(prompt.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if prompt[i..].starts_with("```") {
            if let Some(end) = prompt[i + 3..].find("```") {
                b.push_str(&" ".repeat(3 + end + 3));
                i += 3 + end + 3;
            } else {
                // sin cierre: hasta el final
                b.push_str(&" ".repeat(prompt.len() - i));
                return b;
            }
            continue;
        }
        if bytes[i] == b'`' {
            if let Some(end) = prompt[i + 1..].find('`') {
                if end < 80 {
                    b.push_str(&" ".repeat(end + 2));
                    i += end + 2;
                    continue;
                }
            }
        }
        b.push(prompt[i..].chars().next().unwrap());
        i += prompt[i..].chars().next().unwrap().len_utf8();
    }
    b
}

/// `LooksLikeFolderLeaf` exige forma de nombre de ruta (solo letras, dígito,
/// punto, guion, bajo) y corta por tamaño: palabras de prosa normales caen.
pub fn looks_like_folder_leaf(name: &str) -> bool {
    if name.is_empty() || name.chars().count() > 64 {
        return false;
    }
    for r in name.chars() {
        if r.is_alphanumeric() {
            continue;
        }
        if r == '.' || r == '-' || r == '_' {
            continue;
        }
        return false;
    }
    true
}

pub fn resolve_create_destination(prompt: &str, workspace_root: &str) -> String {
    resolve_create_destination_at(prompt, workspace_root, &workspace::user_desktop_dir())
}

pub fn resolve_create_destination_at(
    prompt: &str,
    workspace_root: &str,
    desktop_dir: &str,
) -> String {
    let prompt = prompt.trim().to_string();
    let prompt = prompt.as_str();
    let lower = prompt.to_lowercase();
    let lower = lower.as_str();
    if !extract_absolute_dir_from_prompt(prompt).is_empty() {
        return extract_absolute_dir_from_prompt(prompt);
    }
    let folder = extract_folder_name(prompt, lower);
    if !folder.is_empty() {
        let mut base = desktop_dir.to_string();
        if lower.contains("descargas") || lower.contains("downloads") {
            base = workspace::user_downloads_dir();
        } else if lower.contains("documentos") || lower.contains("documents") {
            let home = home_dir();
            base = workspace::join_paths(&[&home, "Documents"]);
        } else if lower.contains("escritorio") || lower.contains("desktop") {
            base = desktop_dir.to_string();
        } else {
            let wr = workspace_root.trim();
            if !wr.is_empty() {
                // Idempotencia (sondeo codigo-prompt-0177): si la raíz ya
                // termina en la carpeta, devolverla limpia.
                if base_name_eq_fold(wr, &folder) {
                    return workspace::clean_path(wr);
                }
                return workspace::join_paths(&[wr, &folder]);
            }
        }
        return workspace::join_paths(&[&base, &folder]);
    }
    let wr = workspace_root.trim();
    if !wr.is_empty() {
        return wr.to_string();
    }
    if !desktop_dir.is_empty() {
        return desktop_dir.to_string();
    }
    workspace::resolve_known_folder(lower)
}

fn base_name_eq_fold(path: &str, folder: &str) -> bool {
    base(path).eq_ignore_ascii_case(folder)
}

fn home_dir() -> String {
    if let Ok(p) = std::env::var("USERPROFILE") {
        if !p.is_empty() {
            return p;
        }
    }
    std::env::var("HOME").unwrap_or_default()
}

pub fn extract_named_target(prompt: &str, lower: &str) -> String {
    if !extract_folder_name(prompt, lower).is_empty() {
        return extract_folder_name(prompt, lower);
    }
    for re in named_target_patterns() {
        if let Some(caps) = re.captures(prompt) {
            if let Some(g1) = caps.get(1) {
                let name = sanitize_path_leaf(g1.as_str());
                if !name.is_empty() && !is_stop_word_name(&name) {
                    return name;
                }
            }
        }
    }
    String::new()
}

pub fn sanitize_path_leaf(value: &str) -> String {
    let mut value = value.trim().to_string();
    value = value
        .trim_matches(|c: char| {
            matches!(
                c,
                '"' | '“' | '”' | '«' | '»' | '\'' | '.' | ',' | ';' | ':' | '!' | '?'
            )
        })
        .to_string();
    value = value.trim().to_string();
    if value.is_empty() {
        return String::new();
    }
    let mut b = String::with_capacity(value.len());
    for r in value.chars() {
        match r {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => continue,
            _ => {
                if r.is_control() {
                    continue;
                }
                b.push(r);
            }
        }
    }
    b.trim().to_string()
}

pub fn is_stop_word_name(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "en" | "el"
            | "la"
            | "una"
            | "un"
            | "de"
            | "del"
            | "al"
            | "por"
            | "para"
            | "con"
            | "escritorio"
            | "desktop"
            | "carpeta"
            | "directorio"
            | "folder"
            | "archivo"
            | "file"
            | "llamada"
            | "llamado"
            | "llame"
            | "nombre"
            | "ahora"
            | "aqui"
            | "aquí"
            | "esto"
            | "esta"
            | "este"
            | "esa"
            | "ese"
            | "ella"
            | "dentro"
            | "quiero"
            | "hagas"
            | "mira"
            | "revisa"
            | "portatil"
            | "portátil"
            | "trabajo"
            | "escena"
            | "voxel"
    )
}

pub fn wants_create_folder(lower: &str) -> bool {
    let create_hints = [
        "crea",
        "crear",
        "créame",
        "creame",
        "hazme",
        "hacer",
        "genera",
        "mkdir",
        "nueva carpeta",
        "nuevo directorio",
    ];
    let folder_hints = ["carpeta", "directorio", "folder", "dir "];
    let mut has_create = false;
    let mut has_folder = false;
    for hint in create_hints {
        if lower.contains(hint) {
            has_create = true;
            break;
        }
    }
    for hint in folder_hints {
        if lower.contains(hint) {
            has_folder = true;
            break;
        }
    }
    has_create && has_folder
}

pub fn wants_delete_path(lower: &str) -> bool {
    let delete_hints = [
        "borra", "borrar", "elimina", "eliminar", "quita", "quitar", "delete", "rmdir", "rm ",
    ];
    let target_hints = ["carpeta", "directorio", "folder", "archivo", "file"];
    let mut has_delete = false;
    let mut has_target = false;
    for hint in delete_hints {
        if lower.contains(hint) {
            has_delete = true;
            break;
        }
    }
    for hint in target_hints {
        if lower.contains(hint) {
            has_target = true;
            break;
        }
    }
    has_delete && has_target
}

pub fn wants_rename_path(lower: &str) -> bool {
    (lower.contains("renombra")
        || lower.contains("renome")
        || lower.contains("rename")
        || lower.contains("cambiar el nombre"))
        && (lower.contains("carpeta")
            || lower.contains("archivo")
            || lower.contains("folder")
            || lower.contains("file"))
}

pub fn wants_create_file(lower: &str) -> bool {
    // Plegado de acentos, igual que en los clasificadores de task_spec.
    let lower = crate::task_spec::fold_spanish_accents(lower);
    let lower = lower.as_str();
    let create_hints = [
        "crea", "crear", "hazme", "hacer", "genera", "escribe", "guardar", "guarda", "write",
        "save",
    ];
    let file_hints = [
        "archivo",
        "file",
        "html",
        "htm",
        "pagina",
        "plugin",
        "aplicacion",
        "programa",
        "proyecto",
        ".html",
        ".htm",
        ".js",
        ".ts",
        ".tsx",
        ".css",
        ".json",
        ".md",
        ".txt",
        ".py",
        ".go",
        ".ps1",
        ".bat",
    ];
    let mut has_create = false;
    let mut has_file = false;
    let genera_re = regex_genera_re();
    for hint in create_hints {
        if hint == "genera" {
            // Do not match "generada/generado" ("música generada por ti").
            if !genera_re.is_match(lower) {
                continue;
            }
        }
        if lower.contains(hint) {
            has_create = true;
            break;
        }
    }
    for hint in file_hints {
        if lower.contains(hint) {
            has_file = true;
            break;
        }
    }
    // "crea una carpeta" is not a file write. "crea un html en la carpeta X" is.
    if lower.contains("carpeta") || lower.contains("folder") || lower.contains("directorio") {
        let dotted_ext_re = regex_dotted_ext_re();
        let has_typed_file = lower.contains("archivo")
            || lower.contains("file")
            || lower.contains("html")
            || lower.contains("htm")
            || lower.contains("pagina")
            || lower.contains("plugin")
            || lower.contains("aplicacion")
            || lower.contains("programa")
            || lower.contains("proyecto")
            || dotted_ext_re.is_match(lower);
        if !has_typed_file {
            return false;
        }
    }
    has_create && has_file
}

fn regex_genera_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bgenera(?:r|me)?\b").unwrap())
}

fn regex_dotted_ext_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\.\w{1,8}\b").unwrap())
}

pub fn wants_modify_file(lower: &str) -> bool {
    let lower = crate::task_spec::fold_spanish_accents(lower);
    let lower = lower.as_str();
    let hints = [
        "añade",
        "agrega",
        "agregale",
        "cambia",
        "modifica",
        "edita",
        "actualiza",
        "ponle",
        "metale",
        "musica",
        "audio",
        "cancion",
        "sonido",
        "arregl",
        "corrupto",
        "corrupta",
        "funcional",
        "mejora",
        "estilo",
        "css",
        "animacion",
    ];
    for hint in hints {
        let folded = crate::task_spec::fold_spanish_accents(hint);
        if lower.contains(&folded) {
            return true;
        }
    }
    false
}

pub fn extract_best_fence_for_file(content: &str, filename: &str) -> (String, String) {
    let content = content.replace("\r\n", "\n");
    let fence_re = fence_re();
    let mut matches: Vec<(String, String)> = Vec::new();
    for caps in fence_re.captures_iter(&content) {
        let g1 = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
        let g2 = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
        matches.push((g1, g2));
    }
    if matches.is_empty() {
        // Model often streams a final fence without closing ``` — still salvage it.
        if let Some(caps) = fence_open_re().captures(&content) {
            let g1 = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let g2 = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
            if !g2.trim().is_empty() {
                matches = vec![(g1, g2)];
            }
        }
    }
    if matches.is_empty() {
        return (String::new(), String::new());
    }
    let ext = match filename.rfind('.') {
        Some(i) => filename[i + 1..].to_lowercase(),
        None => String::new(),
    };
    let want: &[&str] = match ext.as_str() {
        "html" | "htm" => &["html", "htm"],
        "css" => &["css"],
        "js" => &["js", "javascript"],
        "ts" => &["ts", "typescript"],
        "tsx" => &["tsx"],
        "jsx" => &["jsx"],
        "json" => &["json"],
        "md" => &["md", "markdown"],
        "py" => &["py", "python"],
        "go" => &["go"],
        "ps1" => &["powershell", "ps1", "pwsh"],
        "bat" => &["bat", "cmd"],
        "txt" => &["text", "txt"],
        "svg" => &["svg", "xml"],
        "xml" => &["xml"],
        _ => &[],
    };
    let mut best = String::new();
    let mut best_lang = String::new();
    let mut best_score: i64 = -1;
    for (meta_raw, code_raw) in matches {
        let meta = meta_raw.trim().to_string();
        let lang = meta
            .split_whitespace()
            .next()
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let code = code_raw.strip_suffix('\n').unwrap_or(&code_raw).to_string();
        if code.trim().is_empty() {
            continue;
        }
        let mut score = code.len() as i64;
        for w in want {
            if lang == *w || meta.to_lowercase().contains(&filename.to_lowercase()) {
                score += 100000;
                break;
            }
        }
        if score > best_score {
            best_score = score;
            best = code;
            best_lang = lang;
        }
    }
    (best, best_lang)
}

fn fence_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("(?s)```([^\\n`]*)\\n(.*?)```").unwrap())
}

fn fence_open_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("(?s)```([^\\n`]*)\\n(.*)$").unwrap())
}

pub fn find_existing_html_in_dir(dir: &str) -> String {
    let dir = dir.trim();
    if dir.is_empty() {
        return String::new();
    }
    let mut entries: Vec<std::fs::DirEntry> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.flatten().collect(),
        Err(_) => return String::new(),
    };
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_string());
    let mut fallback = String::new();
    for entry in entries {
        if entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let ext = match name.rfind('.') {
            Some(i) => name[i..].to_lowercase(),
            None => continue,
        };
        if ext != ".html" && ext != ".htm" {
            continue;
        }
        let full = workspace::join_paths(&[dir, &name]);
        if name.eq_ignore_ascii_case("index.html") || name.eq_ignore_ascii_case("index.htm") {
            return full;
        }
        if fallback.is_empty() {
            fallback = full;
        }
    }
    fallback
}

pub fn steps_already_have_successful_read(steps: &[AgentToolStep]) -> bool {
    for step in steps {
        if crate::natives::normalize_native_tool_name(&step.name)
            != crate::natives::NATIVE_TOOL_READ_FILE
        {
            continue;
        }
        let c = step.content.to_lowercase();
        if c.trim_start().starts_with("error") {
            continue;
        }
        if c.contains("contenido de") || crate::loop_helpers::tool_result_succeeded(&step.content) {
            return true;
        }
    }
    false
}

pub fn html_looks_agent_corrupted(content: &str) -> bool {
    let c = content.to_lowercase();
    if c.is_empty() {
        return false;
    }
    let hard = [
        "<style>...</style>",
        "<div id=\"ui\">...</div>",
        "// everything",
        "three.min.js cdn",
        "@@next@@",
        "i'll write it section",
        "i will write it section",
        "the file is corrupted",
        "the cleanest approach",
        "apply_patch chunks",
        "let me grep",
        "section by section",
    ];
    let mut hits = 0;
    for m in hard {
        if c.contains(m) {
            hits += 1;
        }
    }
    if c.contains("<style>...</style>") || c.contains("// everything") {
        return true;
    }
    hits >= 2
}

/// `PrintableText` reporta si un texto parece legible UTF-8: se rechaza solo si
/// contiene demasiados runes de reemplazamiento (U+FFFD, texto binário).
pub fn printable_text(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    let mut invalid = 0;
    for r in text.chars() {
        if r == '\u{FFFD}' {
            invalid += 1;
        }
    }
    invalid < 8
}

/// TaskSpec no usa más helpers aquí; el parámetro `spec` en funciones de
/// salvamento vive en `salvage.rs`.
#[allow(dead_code)]
fn _spec_marker(_s: &TaskSpec) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types_chat::CoworkMessage;

    // Los tests que tocan %USERPROFILE% se serializan: el equivalente Go
    // (t.Setenv) también prohíbe el paralelismo dentro del paquete.

    /// Restaura %USERPROFILE% al terminar el test aunque pánicamente falle
    /// (equivalente a t.Cleanup de Go).
    struct EnvGuard(Option<String>);

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var("USERPROFILE", v),
                None => std::env::remove_var("USERPROFILE"),
            }
        }
    }

    fn set_user_profile(dir: &str) -> EnvGuard {
        let old = std::env::var("USERPROFILE").ok();
        std::env::set_var("USERPROFILE", dir);
        EnvGuard(old)
    }

    fn step(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    fn mkdir_for_fs_helpers_test(p: &str) {
        std::fs::create_dir_all(p).unwrap();
    }

    fn write_for_fs_helpers(dir: &str, name: &str, content: &str) {
        let p = format!("{}\\{}", dir, name);
        std::fs::write(&p, content).unwrap();
    }

    /// TestResolveKnownFolderRutas cubre las cuatro ramas del despachador de
    /// carpetas conocidas (fs_helpers.go:55): escritorio, descargas, documentos
    /// y default. El hogar se fija con USERPROFILE para no tocar el disco real.
    #[test]
    fn test_resolve_known_folder_rutas() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("fs_known");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Desktop"));
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Downloads"));
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Documents"));
        let _env = set_user_profile(&dir);

        assert_eq!(
            workspace::resolve_known_folder("escritorio"),
            format!("{}\\{}", dir, "Desktop"),
            "escritorio"
        );
        assert_eq!(
            workspace::resolve_known_folder("desktop"),
            format!("{}\\{}", dir, "Desktop"),
            "desktop"
        );
        assert_eq!(
            workspace::resolve_known_folder("descargas"),
            format!("{}\\{}", dir, "Downloads"),
            "descargas"
        );
        assert_eq!(
            workspace::resolve_known_folder("downloads"),
            format!("{}\\{}", dir, "Downloads"),
            "downloads"
        );
        assert_eq!(
            workspace::resolve_known_folder("documentos"),
            format!("{}\\{}", dir, "Documents"),
            "documentos con Documents en disco"
        );
        // Default: palabra suelta → escritorio.
        assert_eq!(
            workspace::resolve_known_folder("cosas"),
            format!("{}\\{}", dir, "Desktop"),
            "default"
        );

        // Rama de fallback: sin Documents en disco, documentos cae a «Documentos».
        let dir2 = crate::tests_support::temp_dir("fs_known_fb");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir2, "Desktop"));
        let _env2 = set_user_profile(&dir2);
        assert_eq!(
            workspace::resolve_known_folder("documentos"),
            format!("{}\\{}", dir2, "Documentos"),
            "documentos sin Documents"
        );
        // Descargas sin carpeta: Join(Desktop, "..", "Downloads") limpio.
        assert_eq!(
            workspace::resolve_known_folder("descargas"),
            format!("{}\\{}", dir2, "Downloads"),
            "descargas con fallback"
        );
    }

    /// TestExtractNamedTargetRamas cubre la prioridad del nombre de carpeta
    /// sobre los patrones sueltos y las comillas/nombre con verbo
    /// (fs_helpers.go:299).
    #[test]
    fn test_extract_named_target_ramas() {
        // Carpeta con nombre manda (patrón «carpeta llamada X»).
        assert_eq!(
            extract_named_target(
                "Crea una carpeta llamada proyecto2026",
                "crea una carpeta llamada proyecto2026"
            ),
            "proyecto2026",
            "folder-name"
        );
        // Sin carpeta: comillas sueltas.
        let quoted = "El archivo se llama \"triangulo\" ahora";
        assert_eq!(
            extract_named_target(quoted, &quoted.to_lowercase()),
            "triangulo",
            "quoted"
        );
        // Sin comillas: verbo de nombre.
        assert_eq!(
            extract_named_target("Archivo llamado puzzle01", "archivo llamado puzzle01"),
            "puzzle01",
            "named"
        );
        // Todo stop-word / sin forma → vacío.
        assert_eq!(
            extract_named_target("la carpeta", "la carpeta"),
            "",
            "sin nombre"
        );
    }

    /// TestStepsAlreadyHaveSuccessfulReadCasos cubre las cuatro ramas del
    /// sondeo de lectura previa (fs_helpers.go:554): pista «contenido de»,
    /// éxito, error con prefijo fuera, y herramientas que no son read_file
    /// ignoradas.
    #[test]
    fn test_steps_already_have_successful_read_casos() {
        assert!(
            !steps_already_have_successful_read(&[]),
            "nil debe dar false"
        );
        assert!(
            steps_already_have_successful_read(&[step(
                "read_file",
                "Contenido de index.html:\n<!DOCTYPE html>"
            )]),
            "pista «contenido de» debe contar"
        );
        assert!(
            steps_already_have_successful_read(&[step("cat", "archivo escrito correctamente")]),
            "éxito sin pista debe contar (cat se normaliza)"
        );
        assert!(
            !steps_already_have_successful_read(&[step("read", "error: no existe el archivo")]),
            "prefijo error debe descartarse"
        );
        // El error se salta solo esa entrada; una lectura buena posterior manda.
        assert!(
            steps_already_have_successful_read(&[
                step("read", "error: no existe"),
                step("read_file", "Contenido de a.txt: hola"),
            ]),
            "lectura buena tras un error debe contar"
        );
        assert!(
            !steps_already_have_successful_read(&[step(
                "write_file",
                "archivo escrito correctamente"
            )]),
            "write_file no es una lectura"
        );
    }

    /// TestHtmlLooksAgentCorruptedRamas cubre el detector de degeneración del
    /// modelo (fs_helpers.go:570): vacío, marcador duro inmediato, umbral de
    /// dos golpes y un solo golpe blando.
    #[test]
    fn test_html_looks_agent_corrupted_ramas() {
        assert!(!html_looks_agent_corrupted(""), "vacío no está corrupto");
        assert!(
            html_looks_agent_corrupted("<style>...</style>"),
            "marcador duro <style>...</style> debe dar true"
        );
        assert!(
            html_looks_agent_corrupted("// everything"),
            "marcador duro // everything debe dar true"
        );
        assert!(
            html_looks_agent_corrupted("@@next@@ y let me grep"),
            "dos golpes duros deben dar true"
        );
        assert!(
            !html_looks_agent_corrupted("@@next@@"),
            "un solo golpe blando no debe dar true"
        );
        assert!(
            !html_looks_agent_corrupted("<!DOCTYPE html>\n<html><body>hola</body></html>"),
            "HTML bien formado no debe dar true"
        );
    }

    /// TestPrintableTextRamas: U+FFFD tolerado hasta 7, al octavo se rechaza
    /// (fs_helpers.go:605), y el vacío pasa.
    #[test]
    fn test_printable_text_ramas() {
        assert!(printable_text(""), "vacío es imprimible");
        assert!(
            printable_text("hola mundo 123"),
            "texto normal es imprimible"
        );
        assert!(
            printable_text(&"\u{FFFD}".repeat(7)),
            "7 reemplazamientos caben (<8)"
        );
        assert!(
            !printable_text(&"\u{FFFD}".repeat(8)),
            "8 reemplazamientos se rechazan"
        );
    }

    /// TestFindExistingHTMLInDirRamas sube la cobertura del buscador de HTML:
    /// index manda, cualquier .html/.htm es respaldo, los directorios y otras
    /// extensiones se ignoran.
    #[test]
    fn test_find_existing_html_in_dir_ramas() {
        assert_eq!(find_existing_html_in_dir(""), "", "dir vacío");
        let missing = format!(
            "{}\\{}",
            crate::tests_support::temp_dir("fs_html_miss"),
            "inexistente"
        );
        assert_eq!(find_existing_html_in_dir(&missing), "", "dir inexistente");

        let dir = crate::tests_support::temp_dir("fs_html");
        for n in ["notas.txt", "b.html", "a.html"] {
            write_for_fs_helpers(&dir, n, "x");
        }
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "sub"));
        let got = find_existing_html_in_dir(&dir);
        assert_eq!(base(&got), "a.html", "fallback al primer html: {got}");

        let dir2 = crate::tests_support::temp_dir("fs_html_idx");
        write_for_fs_helpers(&dir2, "z.html", "x");
        write_for_fs_helpers(&dir2, "index.html", "<!DOCTYPE html>");
        let got = find_existing_html_in_dir(&dir2);
        assert_eq!(base(&got), "index.html", "index.html manda: {got}");

        let dir3 = crate::tests_support::temp_dir("fs_html_htm");
        write_for_fs_helpers(&dir3, "index.htm", "<!DOCTYPE html>");
        let got = find_existing_html_in_dir(&dir3);
        assert_eq!(base(&got), "index.htm", "index.htm vale: {got}");
    }

    /// TestStripFencedCodeYFenceSinCierre ejercita el recortador de código y
    /// el rescate de fences sin cierre del extractor mejor.
    #[test]
    fn test_strip_fenced_code_y_fence_sin_cierre() {
        // Inline corto entre backticks se plegó a espacios; el resto se conserva.
        let strip = strip_fenced_code("hola `inline` fin");
        assert!(!strip.contains("inline"), "inline debía irse: {strip}");
        assert!(
            strip.starts_with("hola") && strip.ends_with("fin"),
            "prosa conservada: {strip}"
        );
        // Fence sin cierre: el extractor abierto lo rescata igual.
        let (body, lang) =
            extract_best_fence_for_file("intro\n```js\nconst a=1;\n```", "script.js");
        assert!(
            body == "const a=1;" && lang == "js",
            "fence cerrado: body={body} lang={lang}"
        );
        let (body, lang) = extract_best_fence_for_file("```json\n{\"a\":1}", "data.json");
        assert!(
            lang == "json" && body.contains("\"a\""),
            "fence sin cierre: body={body} lang={lang}"
        );
        // El lenguaje que coincide con el destino gana por encima del más largo.
        let (body, _) = extract_best_fence_for_file(
            "```text\nxxxxxxx\n```\n```html\n<div/>\n```",
            "index.html",
        );
        assert_eq!(
            body, "<div/>",
            "coincidencia de lenguaje debe ganar: {body}"
        );
        // Vacío sin fences.
        let (b, l) = extract_best_fence_for_file("sin nada", "a.js");
        assert!(b.is_empty() && l.is_empty(), "sin fences: {b} {l}");
    }

    /// TestResolveCreateDestinationAtRamas cubre las ramas del destino de
    /// creación (fs_helpers.go:258): carpeta+escritorio, idempotencia del doble
    /// nido, bases descargas/documentos, y las caídas a
    /// workspaceRoot/desktopDir/known-folder.
    #[test]
    fn test_resolve_create_destination_at_ramas() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("fs_dest");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Desktop"));
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Downloads"));
        let _env = set_user_profile(&dir);

        // Carpeta con nombre sobre el escritorio explícito.
        let got = resolve_create_destination_at(
            "Crea una carpeta llamada proyecto2026 en el escritorio",
            "",
            &dir,
        );
        assert_eq!(
            got,
            format!("{}\\{}", dir, "proyecto2026"),
            "escritorio: {got}"
        );

        // Idempotencia: el workspaceRoot ya termina en la carpeta → sin doble nido.
        let wr = format!("{}\\{}", dir, "persona2");
        let got = resolve_create_destination_at("Crea una carpeta llamada persona2", &wr, &dir);
        assert_eq!(got, workspace::clean_path(&wr), "idempotencia: {got}");
        // workspaceRoot sin la carpeta → Join normal.
        let got = resolve_create_destination_at("Crea una carpeta llamada persona2", &dir, &dir);
        assert_eq!(got, format!("{}\\{}", dir, "persona2"), "join wr: {got}");

        // Descargas: base real del sistema; se comprueba el leaf.
        let got = resolve_create_destination_at(
            "Crea una carpeta llamada proyecto2026 en descargas",
            "",
            "",
        );
        assert_eq!(base(&got), "proyecto2026", "descargas: {got}");

        // Sin carpeta con nombre: manda workspaceRoot.
        assert_eq!(
            resolve_create_destination_at("hola", "C:\\ws", &dir),
            "C:\\ws",
            "sin folder usa wr"
        );
        // Sin folder ni wr: desktopDir explícito.
        assert_eq!(
            resolve_create_destination_at("hola", "", &dir),
            dir,
            "sin wr usa desktopDir"
        );
        // Sin nada: cae al despachador de carpetas conocidas.
        assert_eq!(
            resolve_create_destination_at("hola", "", ""),
            format!("{}\\{}", dir, "Desktop"),
            "sin desktopDir cae a known-folder"
        );
    }

    /// Guarda y restaura %USERPROFILE% y %HOME% a la vez: el port de Rust lee
    /// HOME como respaldo del hogar (Go en Windows solo mira USERPROFILE),
    /// así que el respaldo pelado de UserDesktopDir exige vaciar las dos.
    struct HomeEnvGuard(Option<String>, Option<String>);

    impl Drop for HomeEnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var("USERPROFILE", v),
                None => std::env::remove_var("USERPROFILE"),
            }
            match self.1.take() {
                Some(v) => std::env::set_var("HOME", v),
                None => std::env::remove_var("HOME"),
            }
        }
    }

    fn set_home_env(userprofile: Option<&str>, home: Option<&str>) -> HomeEnvGuard {
        let up = std::env::var("USERPROFILE").ok();
        match userprofile {
            Some(v) => std::env::set_var("USERPROFILE", v),
            None => std::env::remove_var("USERPROFILE"),
        }
        let h = std::env::var("HOME").ok();
        match home {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
        HomeEnvGuard(up, h)
    }

    // — spec_rutas_units_test.go (TestExpandUserPathRootPrefijos y
    // TestUserDesktopDirRespaldos; colocados aquí por el ENV_LOCK compartido
    // con los tests que tocan %USERPROFILE%) —

    /// TestExpandUserPathRootPrefijos fija las salidas del expandedor
    /// (workspace.go:130): vacío, JSON filtrado, los tres prefijos de carpeta
    /// conocida, las cuatro formas de casa, la absoluta y las dos relativas.
    /// El perfil es sintético (USERPROFILE apuntando a una carpeta temporal
    /// con Desktop/Downloads/Documents) para no depender del disco real.
    #[test]
    fn test_expand_user_path_root_prefijos() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("ws_expand");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Desktop"));
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Downloads"));
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Documents"));
        let _env = set_user_profile(&dir);

        let escritorio = crate::workspace::clean_path(&format!("{}\\{}", dir, "Desktop"));
        let descargas = crate::workspace::clean_path(&format!("{}\\{}", dir, "Downloads"));
        let documentos = crate::workspace::clean_path(&format!("{}\\{}", dir, "Documents"));

        // Vacío o solo espacios → cadena vacía (workspace.go:133).
        assert_eq!(
            crate::workspace::expand_user_path_root("   ", "C:\\x"),
            "",
            "vacío"
        );
        // JSON que se filtró como ruta: sale el valor de "path". El desescape
        // JSON se come el separador del lector de unidades (sondeo:
        // «C:\docs\a.html» llega como «C:docsa.html»), por eso el caso limpio
        // usa ruta relativa.
        assert_eq!(
            crate::workspace::expand_user_path_root(r#"{"path":"sub/a.html"}"#, "C:\\workspace"),
            crate::workspace::clean_path(r"C:\workspace\sub\a.html"),
            "json con path"
        );
        // JSON sin ninguna clave de ruta → se descarta (workspace.go:142).
        assert_eq!(
            crate::workspace::expand_user_path_root(r#"{"otro":1}"#, ""),
            "",
            "json sin path"
        );

        assert_eq!(
            crate::workspace::expand_user_path_root("escritorio\\nota.html", ""),
            crate::workspace::clean_path(&format!("{}\\nota.html", escritorio)),
            "escritorio"
        );
        assert_eq!(
            crate::workspace::expand_user_path_root("Desktop\\nota.html", ""),
            crate::workspace::clean_path(&format!("{}\\nota.html", escritorio)),
            "desktop"
        );
        assert_eq!(
            crate::workspace::expand_user_path_root("descargas\\a.txt", ""),
            crate::workspace::clean_path(&format!("{}\\a.txt", descargas)),
            "descargas"
        );
        assert_eq!(
            crate::workspace::expand_user_path_root("documentos\\b.md", ""),
            crate::workspace::clean_path(&format!("{}\\b.md", documentos)),
            "documentos"
        );
        // Las cuatro formas de casa caen en el mismo sitio.
        let casa = crate::workspace::clean_path(&format!("{}\\c.html", dir));
        for raw in [
            "~\\c.html",
            "~/c.html",
            "%userprofile%\\c.html",
            "$env:USERPROFILE\\c.html",
        ] {
            assert_eq!(
                crate::workspace::expand_user_path_root(raw, ""),
                casa,
                "{raw}: quería {casa}"
            );
        }
        // Absoluta: solo se limpia.
        assert_eq!(
            crate::workspace::expand_user_path_root("C:\\workspace\\f.html", ""),
            crate::workspace::clean_path(r"C:\workspace\f.html"),
            "absoluta"
        );
        // Relativa con raíz de proyecto → dentro de la raíz.
        assert_eq!(
            crate::workspace::expand_user_path_root("g.html", "C:\\workspace"),
            crate::workspace::clean_path(r"C:\workspace\g.html"),
            "relativa con raíz"
        );
        // Relativa sin raíz (sesión sabida sin carpeta) → escritorio, nunca la
        // pista global.
        assert_eq!(
            crate::workspace::expand_user_path_root("h.html", ""),
            crate::workspace::clean_path(&format!("{}\\h.html", escritorio)),
            "relativa sin raíz"
        );
        // Las barras diagonales se convierten en invertidas.
        assert_eq!(
            crate::workspace::expand_user_path_root("C:/workspace/i.html", ""),
            crate::workspace::clean_path(r"C:\workspace\i.html"),
            "barras"
        );
        // Las comillas que envuelven la ruta se pelan.
        assert_eq!(
            crate::workspace::expand_user_path_root(r#""C:\workspace\j.html""#, ""),
            crate::workspace::clean_path(r"C:\workspace\j.html"),
            "comillas"
        );
    }

    /// Espejo Go del caso JSON con unidad de TestExpandUserPathRootPrefijos:
    /// `ExpandUserPathRoot(`{"path":"C:\docs\a.html"}`, "")` debe caer al
    /// escritorio porque «C:docsa.html» es RELATIVA para filepath.IsAbs de Go
    /// (unidad sin separador = drive-relative). El port de Rust
    /// (`is_abs_path` en workspace.rs) da `C:docsa.html` por absoluta
    /// (`bytes[1] == ':'`) y la devuelve sin pegar al escritorio. Test
    /// separado e `ignored` para no silenciar el bug del port (ver informe).
    #[test]
    fn test_expand_user_path_root_json_con_unidad_espejo_go() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("ws_expand_jd");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Desktop"));
        let _env = set_user_profile(&dir);
        let escritorio = crate::workspace::clean_path(&format!("{}\\{}", dir, "Desktop"));
        assert_eq!(
            crate::workspace::expand_user_path_root(r#"{"path":"C:\docs\a.html"}"#, ""),
            crate::workspace::clean_path(&format!("{}\\C:docsa.html", escritorio)),
            "json con unidad, sin raíz"
        );
    }

    /// TestUserDesktopDirRespaldos fija el primer respaldo del escritorio
    /// (fs_helpers.go:35) cuando ningún candidato está en disco y la
    /// preferencia del candidato real. (El respaldo 2 — vaciar el perfil — va
    /// al espejo ignorado: vaciar %USERPROFILE%/%HOME% en pleno yacimiento
    /// rompe a los demás tests paralelos que las leen; en Go t.Setenv
    /// serializa el paquete entero, en Rust no hay mecanismo equivalente.)
    #[test]
    fn test_user_desktop_dir_respaldos() {
        let _g = crate::tests_support::env_lock();
        // Respaldo 1: hay home pero ninguno de los cuatro candidatos existe →
        // la unión pelada con «Desktop».
        let dir = crate::tests_support::temp_dir("ws_desk1");
        {
            let _env = set_user_profile(&dir);
            assert_eq!(
                crate::workspace::user_desktop_dir(),
                crate::workspace::clean_path(&format!("{}\\Desktop", dir)),
                "el respaldo con home"
            );
            // El candidato real manda sobre el respaldo cuando existe.
            mkdir_for_fs_helpers_test(&format!("{}\\{}", dir, "Desktop"));
            write_for_fs_helpers(&dir, "Desktop\\x.txt", "x");
            assert_eq!(
                crate::workspace::user_desktop_dir(),
                crate::workspace::clean_path(&format!("{}\\Desktop", dir)),
                "el candidato de la 31"
            );
        }
    }

    /// Espejo Go del respaldo 2 de TestUserDesktopDirRespaldos
    /// (fs_helpers.go:38): sin home ni perfil → la unión con el perfil vacío.
    /// Vaciar %USERPROFILE% y %HOME% (el port de Rust también consulta %HOME%)
    /// deja el proceso sin hogar mientras corre, y los demás tests del
    /// binario paralelo que las leen se rompen; por eso va `ignored` (en Go
    /// t.Setenv serializa el paquete entero). Ver informe.
    #[test]
    #[ignore = "AISLAMIENTO DE TESTS: vaciar %USERPROFILE%/%HOME% rompe los tests paralelos que leen el hogar (Go serializa con t.Setenv; Rust no tiene equivalente)"]
    fn test_user_desktop_dir_respaldos_sin_hogar_espejo_go() {
        let _g = crate::tests_support::env_lock();
        let _env = set_home_env(None, None);
        assert_eq!(
            crate::workspace::user_desktop_dir(),
            "Desktop",
            "sin home ni perfil"
        );
    }

    /// TestStickyHTMLPathFromHistoryCaminos (args_anclas_units_test.go) fija
    /// el pegajoso del historial (task_spec.go:409) y el corte por carpeta
    /// del de la 403. El caso del índice pelado usa un perfil sintético
    /// (escritorio temporal) en vez del escritorio real de Go.
    #[test]
    fn test_sticky_html_path_from_history_caminos() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("ts_stickypath");
        let a = format!("{}\\{}", dir, "a.html");
        write_for_fs_helpers(&dir, "a.html", "<html><body>aa</body></html>");
        let con_ruta = vec![CoworkMessage {
            role: "tool".to_string(),
            content: format!("Archivo escrito correctamente.\nRuta: {a}"),
            tool_name: Some("write_file".to_string()),
            ..Default::default()
        }];
        // Un candidato legible sale directo (task_spec.go:412).
        assert_eq!(
            crate::task_spec::sticky_html_path_from_history(&con_ruta),
            a,
            "el candidato legible"
        );
        // Sin candidatos, el vacío (task_spec.go:419).
        assert_eq!(
            crate::task_spec::sticky_html_path_from_history(&[]),
            "",
            "sin historial"
        );
        let solo_hola = vec![CoworkMessage {
            role: "user".to_string(),
            content: "hola".to_string(),
            ..Default::default()
        }];
        assert_eq!(
            crate::task_spec::sticky_html_path_from_history(&solo_hola),
            "",
            "sin ruta en el historial"
        );
        // El índice pelado del escritorio es el único caso que cae al respaldo
        // de candidates[0] (task_spec.go:416).
        let dir2 = crate::tests_support::temp_dir("ts_stickypath_d");
        mkdir_for_fs_helpers_test(&format!("{}\\{}", dir2, "Desktop"));
        let _env = set_user_profile(&dir2);
        let bare = format!("{}\\Desktop\\index.html", dir2);
        std::fs::write(&bare, "<html><body>x</body></html>").unwrap();
        let pelado = vec![CoworkMessage {
            role: "tool".to_string(),
            content: format!("Archivo escrito correctamente.\nRuta: {bare}"),
            tool_name: Some("write_file".to_string()),
            ..Default::default()
        }];
        assert_eq!(
            crate::task_spec::sticky_html_path_from_history(&pelado),
            bare,
            "el índice pelado sale por el respaldo"
        );
        // Y el de la 403: con la carpeta nombrada en el encargo y sin
        // candidatos, el pegajoso no salta al índice del escritorio.
        let nombrada = vec![CoworkMessage {
            role: "user".to_string(),
            content: "crea un html con canvas en la carpeta alfa28".to_string(),
            ..Default::default()
        }];
        assert_eq!(
            crate::task_spec::last_html_path_from_history(&nombrada),
            "",
            "con carpeta nombrada y sin candidatos, nada"
        );
        assert_eq!(
            crate::task_spec::last_html_path_from_history(&con_ruta),
            a,
            "sin carpeta nombrada manda el candidato"
        );
    }

    // — nombres_estilos_units_test.go (nombres de ruta de fs_helpers.go) —

    /// TestLooksLikeFolderLeafFormas fija la forma de hoja de ruta
    /// (fs_helpers.go:239): el vacío, el tope de 64 runes y los caracteres
    /// admitidos.
    #[test]
    fn test_looks_like_folder_leaf_formas() {
        assert!(!looks_like_folder_leaf(""), "el vacío no es hoja");
        assert!(
            !looks_like_folder_leaf(&"a".repeat(65)),
            "más de 64 runes no es hoja"
        );
        assert!(
            looks_like_folder_leaf(&"a".repeat(64)),
            "64 runes justos sí"
        );
        for ok in ["alfa28", "mi_carpeta-1", "ficha.html", "2026"] {
            assert!(looks_like_folder_leaf(ok), "{ok} debería ser hoja");
        }
        // Los caracteres fuera del alfabeto de ruta cortan (fs_helpers.go:247).
        for no in ["mi carpeta", "a/b", "c:\\a", "si:n", "x(y"] {
            assert!(!looks_like_folder_leaf(no), "{no} no debería ser hoja");
        }
    }

    /// TestExtractNamedTargetTresPatrones fija el extractor del nombre
    /// (fs_helpers.go:299): la prioridad de la carpeta, las comillas
    /// tipográficas, los dos verbos de nombre y el descarte de las palabras
    /// sueltas.
    #[test]
    fn test_extract_named_target_tres_patrones() {
        // La carpeta extraída manda sobre cualquier otra forma
        // (fs_helpers.go:300).
        assert_eq!(
            extract_named_target(
                "crea un html en la carpeta proyecto-alfa",
                "crea un html en la carpeta proyecto-alfa"
            ),
            "proyecto-alfa",
            "la carpeta"
        );
        // Comillas tipográficas (patrón 1).
        assert_eq!(
            extract_named_target("crea «bitacora.md» ahora", "crea «bitacora.md» ahora"),
            "bitacora.md",
            "comillas"
        );
        assert_eq!(
            extract_named_target(r#"crea "ficha.md" ahora"#, r#"crea "ficha.md" ahora"#),
            "ficha.md",
            "comillas rectas"
        );
        // El verbo de nombre suelto (patrón 2).
        assert_eq!(
            extract_named_target(
                "crea un html que se llame registro",
                "crea un html que se llame registro"
            ),
            "registro",
            "llame"
        );
        // La palabra suelta no vale como nombre y la función sigue probando
        // patrones.
        let ahora = extract_named_target(
            "crea un archivo que se llame ahora",
            "crea un archivo que se llame ahora",
        );
        assert_ne!(ahora, "ahora", "«ahora» es palabra suelta: {ahora}");
        // Sin ninguna forma, el vacío.
        assert_eq!(extract_named_target("hola", "hola"), "", "sin forma");
    }

    /// TestSanitizePathLeafRecortes fija el saneado de la hoja
    /// (fs_helpers.go:319): el vacío, los caracteres de ruta que se quitan y
    /// los de control.
    #[test]
    fn test_sanitize_path_leaf_recortes() {
        assert_eq!(sanitize_path_leaf("  "), "", "solo espacios");
        // Las comillas y los puntos suspensivos de los extremos, fuera.
        assert_eq!(sanitize_path_leaf("«ficha.md». "), "ficha.md", "extremos");
        // Los separadores y los prohibidos se quitan por dentro
        // (fs_helpers.go:329).
        assert_eq!(
            sanitize_path_leaf(r"ca\r\pe:1?*<>|"),
            "carpe1",
            "prohibidos"
        );
        // Los caracteres de control tampoco pasan (fs_helpers.go:332); el
        // espacio intermedio no es control y se conserva.
        assert_eq!(sanitize_path_leaf("a\tb\n c"), "ab c", "control");
    }

    /// TestExtractAbsoluteDirFromPromptCuatroCaminos fija el extractor de la
    /// 75: la ruta de fichero (que cede a su directorio), la palabra suelta,
    /// el directorio en disco y el respaldo sin estat. La igualdad pelada del
    /// primer caso va al espejo ignorado (parent_of del port devuelve el
    /// directorio cedido con barras normales).
    #[test]
    fn test_extract_absolute_dir_from_prompt_cuatro_caminos() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("fs_absdir");
        // El fichero con extensión cede a su directorio (fs_helpers.go:82);
        // se compara normalizando separadores (ver espejo ignorado).
        assert_eq!(
            extract_absolute_dir_from_prompt(&format!("guárdalo en {}\\ficha.txt", dir))
                .replace('/', "\\"),
            dir.replace('/', "\\"),
            "el fichero cede al directorio"
        );
        // La palabra suelta no vale (fs_helpers.go:86): el escritorio pelado
        // cae.
        assert_eq!(
            extract_absolute_dir_from_prompt(&format!(
                "guárdalo en {}",
                crate::workspace::clean_path(&crate::workspace::user_desktop_dir())
            )),
            "",
            "«desktop» es palabra suelta"
        );
        // Directorio inexistente: pasa por su hoja de 3+ runes sin punto
        // (fs_helpers.go:95).
        assert_eq!(
            extract_absolute_dir_from_prompt("guárdalo en E:\\no-existe\\bitacora"),
            crate::workspace::clean_path(r"E:\no-existe\bitacora"),
            "el respaldo sin estat"
        );
        // Con dos rutas, manda la más larga.
        let got = extract_absolute_dir_from_prompt(&format!(
            "en {dir} y también en {}\\sub",
            crate::workspace::clean_path(&dir)
        ));
        assert!(
            got.starts_with(&crate::workspace::clean_path(&dir)),
            "debe mandar la más larga: {got}"
        );
        // Sin ninguna forma, el vacío.
        assert_eq!(extract_absolute_dir_from_prompt("sin nada"), "", "sin ruta");
    }

    /// Espejo Go exacto del caso «el fichero cede a su directorio» de
    /// TestExtractAbsoluteDirFromPromptCuatroCaminos (fs_helpers.go:82): en
    /// Go `filepath.Dir` devuelve separadores de Windows y la igualdad pelada
    /// con la carpeta pasa. El port de Rust (`parent_of` en fs_helpers.rs /
    /// workspace.rs) deja el padre con barras normales («C:/…»). Test
    /// separado e `ignored` para no silenciar el bug del port (ver informe).
    #[test]
    fn test_extract_absolute_dir_fichero_cede_espejo_go() {
        let dir = crate::tests_support::temp_dir("fs_absdir_go");
        assert_eq!(
            extract_absolute_dir_from_prompt(&format!("guárdalo en {}\\ficha.txt", dir)),
            crate::workspace::clean_path(&dir),
            "el fichero cede al directorio"
        );
    }
    // — quoted_prose_test.go y quoted_prose2_test.go —

    #[test]
    fn test_prose_quoted_not_folder_name() {
        let prompt = "Crea quiz.html: una app de estudio con feedback inmediato al pulsar una opción, botón «siguiente» y pantalla final con la nota. Todo en un archivo, sin imágenes externas.";
        assert_eq!(extract_folder_name(prompt, &prompt.to_lowercase()), "");
        let spec = crate::task_spec::infer_task_spec(prompt, &[], "C:\\workspace");
        assert_eq!(spec.target_dir, "C:\\workspace");
        assert!(spec.target_file.ends_with("quiz.html"));
        assert!(!spec.target_file.to_lowercase().contains("siguiente"));
    }

    #[test]
    fn test_quoted_name_with_hint_still_works() {
        let prompt = "Crea una página web en la carpeta del proyecto, que se llame «mi-pagina»";
        assert!(
            !extract_folder_name(prompt, &prompt.to_lowercase()).is_empty(),
            "«mi-pagina» con pista «llame» sí es nombre"
        );
    }

    #[test]
    fn test_fenced_code_not_destination() {
        let prompt = "Crea agenda.html: una agenda de contactos. El formato es:\n```json\n{ \"nombre\": \"persona\", \"email\": \"persona@x.example\" }\n```\nTodo en el mismo archivo.";
        let spec = crate::task_spec::infer_task_spec(prompt, &[], "C:\\workspace");
        assert_eq!(spec.target_dir, "C:\\workspace");
        assert!(!spec.target_file.to_lowercase().contains("persona"));
    }

    #[test]
    fn test_double_folder_idempotent() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        let dest = resolve_create_destination_at(
            "hazlo en la carpeta proyecto, un html",
            "C:\\workspace\\proyecto",
            "C:\\x",
        );
        assert!(
            !dest.eq_ignore_ascii_case("C:\\workspace\\proyecto\\proyecto"),
            "doble nido: {dest}"
        );
        assert!(
            dest.eq_ignore_ascii_case("C:\\workspace\\proyecto"),
            "esperada la carpeta sin repetir: {dest}"
        );
    }

    // — recaps_hints_units_test.go —

    #[test]
    fn test_wants_create_folder_y_delete_path() {
        assert!(wants_create_folder("crea una carpeta alfa"));
        assert!(wants_create_folder("nueva carpeta"));
        assert!(!wants_create_folder("carpeta"));
        assert!(!wants_create_folder("crea"));
        assert!(!wants_create_folder(""));
        assert!(wants_delete_path("borra la carpeta alfa"));
        assert!(wants_delete_path("elimina el archivo"));
        assert!(!wants_delete_path("quita"));
        assert!(!wants_delete_path("archivo"));
        assert!(!wants_delete_path(""));
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_resolve_create_destination_en_documentos() {
        let _guard = crate::tests_support::env_lock();
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        if home.is_empty() {
            return; // sin perfil de usuario en el entorno de pruebas
        }
        let bs = '\\';
        let got = resolve_create_destination_at(
            "crea un html del orbe en la carpeta de documentos llamada MiProyecto",
            "",
            "",
        );
        let want = format!("{home}{bs}Documents{bs}MiProyecto");
        assert_eq!(
            crate::misc::clean_path(&got),
            crate::misc::clean_path(&want),
            "la base de documentos: {got}"
        );
        let got = resolve_create_destination_at(
            "crea un html del orbe en la carpeta de descargas llamada MiProyecto",
            "",
            "",
        );
        assert_eq!(
            crate::misc::clean_path(&got),
            crate::misc::clean_path(&format!(
                "{}{bs}MiProyecto",
                crate::workspace::user_downloads_dir()
            ))
        );
        let got = resolve_create_destination_at(
            "crea un html del orbe en la carpeta del escritorio llamada MiProyecto",
            "",
            "C:\\desk",
        );
        assert_eq!(got, format!("C:{bs}desk{bs}MiProyecto"));
        let got = resolve_create_destination_at(
            "crea un html del orbe en la carpeta MiProyecto",
            "C:\\wr",
            "",
        );
        assert_eq!(got, format!("C:{bs}wr{bs}MiProyecto"));
        let got = resolve_create_destination_at(
            "crea un html del orbe en la carpeta MiProyecto",
            "C:\\wr\\MiProyecto",
            "",
        );
        assert_eq!(got, format!("C:{bs}wr{bs}MiProyecto"));
        let got = resolve_create_destination_at("haz un html del orbe", "C:\\wr", "C:\\desk");
        assert_eq!(got, format!("C:{bs}wr"));
        let got = resolve_create_destination_at("haz un html del orbe", "", "C:\\desk");
        assert_eq!(got, format!("C:{bs}desk"));
        let got = resolve_create_destination_at("crea un html en C:\\wr\\fija", "otra", "otra2");
        assert_eq!(got, format!("C:{bs}wr{bs}fija"));
    }
}
