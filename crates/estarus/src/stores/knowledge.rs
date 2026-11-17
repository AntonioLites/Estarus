//! Biblioteca de conocimiento (Vault de Markdown), port 1:1 de
//! `knowledge_store.go` + `knowledge_daily.go` + `knowledge_stats.go`.
//!
//! Índice en directo del vault (nodos, aristas y menciones), notas del día y
//! cifras de la barra de estado. Los métodos del `App` se portan como funciones
//! libres que reciben el store (la indirección del bridge llega en F8).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use crate::stores::{data_dir, format_rfc3339};

/// `KnowledgeNode`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct KnowledgeNode {
    pub id: String,
    pub title: String,
    pub path: String,
    pub folder: String,
    pub kind: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub modified: String,
    pub size: i64,
    pub preview: String,
}

/// `KnowledgeEdge`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KnowledgeEdge {
    pub source: String,
    pub target: String,
}

/// `KnowledgeMention`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KnowledgeMention {
    pub source: String,
    pub target: String,
}

/// `KnowledgeGraph`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct KnowledgeGraph {
    #[serde(rename = "vault_path")]
    pub vault_path: String,
    #[serde(default)]
    pub nodes: Vec<KnowledgeNode>,
    #[serde(default)]
    pub edges: Vec<KnowledgeEdge>,
    #[serde(default)]
    pub mentions: Vec<KnowledgeMention>,
}

/// `KnowledgeDocument`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct KnowledgeDocument {
    pub path: String,
    pub title: String,
    pub content: String,
}

/// `CreateNoteRequest`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CreateNoteRequest {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub content: String,
}

/// `VaultStats`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VaultStats {
    pub files: usize,
    pub words: usize,
    pub chars: usize,
}

/// `knowledgeStore`.
pub struct KnowledgeStore {
    data_dir: PathBuf,
    config_path: PathBuf,
    vault_path: RwLock<String>,
}

impl KnowledgeStore {
    /// Paridá de `newKnowledgeStore`.
    pub fn new() -> Self {
        let dir = data_dir();
        Self {
            config_path: dir.join("knowledge.json"),
            data_dir: dir.clone(),
            vault_path: RwLock::new(dir.join("Vault").to_string_lossy().to_string()),
        }
    }

    /// Constructor con carpeta de datos explícita (para tests).
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            config_path: dir.join("knowledge.json"),
            data_dir: dir.clone(),
            vault_path: RwLock::new(dir.join("Vault").to_string_lossy().to_string()),
        }
    }

    pub fn vault_path(&self) -> String {
        self.vault_path.read().unwrap().clone()
    }

    /// Paridá de `start`.
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(payload) = std::fs::read_to_string(&self.config_path) {
            #[derive(serde::Deserialize)]
            struct Cfg {
                #[serde(default)]
                vault_path: String,
            }
            if let Ok(cfg) = serde_json::from_str::<Cfg>(&payload) {
                if !cfg.vault_path.is_empty() {
                    *self.vault_path.write().unwrap() = cfg.vault_path;
                }
            }
        }
        let vault = self.vault_path();
        let _ = std::fs::create_dir_all(&vault);
        if Path::new(&vault) == self.data_dir.join("Vault").as_path() {
            let _ = self.seed_default_vault();
        }
    }

    /// Paridá de `saveConfig`.
    pub fn save_config(&self) -> Result<(), String> {
        let vault = self.vault_path();
        let mut doc = serde_json::Map::new();
        doc.insert("vault_path".to_string(), serde_json::Value::String(vault));
        let payload = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(&self.config_path, payload).map_err(|e| e.to_string())
    }

    /// Paridá de `seed_default_vault`.
    pub fn seed_default_vault(&self) -> Result<(), String> {
        let vault = self.vault_path();
        let marker = Path::new(&vault).join(".estarus-initialized");
        if marker.exists() {
            return Ok(());
        }
        let notes: Vec<(&str, &str)> = vec![
            (
                "Estarus.md",
                "---\ntipo: core\ntags: [estarus, sistema]\n---\n# Estarus\n\nEstarus es el núcleo local creado por [[AntonioLites]] para reunir proyectos, herramientas e inteligencia.\n\n## Módulos\n\n- [[MapaLeads]]\n- [[Video Studio]]\n- [[Biblioteca de conocimiento]]\n",
            ),
            (
                "Identidad/AntonioLites.md",
                "---\ntipo: persona\ntags: [identidad, creador]\n---\n# AntonioLites\n\nCreador de [[Estarus]] y responsable del proyecto [[Agencia web local]].\n",
            ),
            (
                "Proyectos/Agencia web local.md",
                "---\ntipo: proyecto\nestado: activo\ntags: [agencia, clientes]\n---\n# Agencia web local\n\nProyecto para conseguir clientes mediante [[MapaLeads]], crear páginas web y mantener una relación comercial organizada.\n\nLos resultados importantes pueden convertirse en notas de [[Leads]].\n",
            ),
            (
                "Módulos/MapaLeads.md",
                "---\ntipo: modulo\nestado: activo\ntags: [leads, mapas]\n---\n# MapaLeads\n\nHerramienta de prospección conectada con [[Agencia web local]] y [[Biblioteca de conocimiento]].\n",
            ),
            (
                "Módulos/Video Studio.md",
                "---\ntipo: modulo\nestado: activo\ntags: [video, creatividad]\n---\n# Video Studio\n\nEspacio para importar vídeos, preparar clips y generar fichas conectadas con [[Biblioteca de conocimiento]].\n",
            ),
            (
                "Biblioteca/Biblioteca de conocimiento.md",
                "---\ntipo: biblioteca\ntags: [conocimiento, markdown, obsidian]\n---\n# Biblioteca de conocimiento\n\nMemoria abierta de [[Estarus]]. Sus archivos Markdown pueden abrirse también en Obsidian y visualizarse como una constelación.\n",
            ),
            (
                "Leads/Leads.md",
                "---\ntipo: coleccion\ntags: [leads, seguimiento]\n---\n# Leads\n\nAquí vivirán las fichas de negocios descubiertos mediante [[MapaLeads]] y relacionados con [[Agencia web local]].\n",
            ),
        ];
        for (relative, content) in notes {
            let path = Path::new(&vault).join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if !path.exists() {
                std::fs::write(&path, content).map_err(|e| e.to_string())?;
            }
        }
        std::fs::write(&marker, "Estarus knowledge vault").map_err(|e| e.to_string())?;
        Ok(())
    }
}

impl Default for KnowledgeStore {
    fn default() -> Self {
        Self::new()
    }
}

// --- Regex (paridá exacta, verbatim) ---

fn link_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|[^\]]+)?\]\]").unwrap())
}

fn type_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r#"(?m)^(?:tipo|type):\s*["']?([^\n"'\r]+)"#).unwrap())
}

fn tags_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?m)^tags:\s*\[([^\]]*)\]").unwrap())
}

fn aliases_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?im)^aliases:\s*\[([^\]\n]*)\]").unwrap())
}

fn hidden_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?s)%%.*?%%").unwrap())
}

fn inline_tag_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(r"(?m)(?:^|[^\p{L}\p{N}_#])#([\p{L}\p{N}][\p{L}\p{N}_/\-]*)").unwrap()
    })
}

fn wiki_rename_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"\[\[([^\]|#]+)((?:#[^\]|]*)?)(\|[^\]]*)?\]\]").unwrap())
}

fn frontmatter_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?s)^---.*?\n---").unwrap())
}

fn code_block_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?s)```.*?```").unwrap())
}

fn inline_code_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"`[^`\n]+`").unwrap())
}

fn url_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?i)https?://\S+").unwrap())
}

// --- Funciones puras (espejo 1:1) ---

/// `titleMentions`.
pub fn title_mentions(text: &str, title: &str) -> bool {
    title_mentions_lower(&text.to_lowercase(), title)
}

/// `titleMentionsLower`.
pub fn title_mentions_lower(lower: &str, title: &str) -> bool {
    let needle = title.trim().to_lowercase();
    if needle.is_empty() {
        return false;
    }
    let lb = lower.as_bytes();
    let nb = needle.as_bytes();
    let mut start = 0usize;
    while start + nb.len() <= lb.len() {
        match find_bytes(&lb[start..], nb) {
            None => return false,
            Some(idx) => {
                let from = start + idx;
                let to = from + nb.len();
                if !is_wordy_byte(lower, from.wrapping_sub(1)) && !is_wordy_byte(lower, to) {
                    return true;
                }
                start = from + 1;
            }
        }
    }
    false
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `isWordyByte`.
fn is_wordy_byte(s: &str, i: usize) -> bool {
    let b = match s.as_bytes().get(i) {
        Some(b) => *b,
        None => return false,
    };
    if b >= 0x80 {
        return true;
    }
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
}

/// `stripHiddenComments`.
pub fn strip_hidden_comments(content: &str) -> String {
    hidden_re().replace_all(content, "").into_owned()
}

fn blank_same_len(m: &regex::Captures) -> String {
    " ".repeat(m.get(0).map_or(0, |g| g.as_str().len()))
}

/// `maskForLink`.
pub fn mask_for_link(content: &str) -> String {
    let out = frontmatter_re().replace_all(content, blank_same_len);
    let out = code_block_re().replace_all(&out, blank_same_len);
    let out = inline_code_re().replace_all(&out, blank_same_len);
    let out = hidden_re().replace_all(&out, blank_same_len);
    let out = link_re().replace_all(&out, blank_same_len);
    let out = url_re().replace_all(&out, blank_same_len);
    out.into_owned()
}

/// `lowerWithMap`.
fn lower_with_map(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut origin: Vec<usize> = Vec::with_capacity(text.len());
    for (bi, r) in text.char_indices() {
        for lc in r.to_lowercase() {
            let mut buf = [0u8; 4];
            let s = lc.encode_utf8(&mut buf);
            for _ in 0..s.len() {
                origin.push(bi);
            }
            out.push_str(s);
        }
    }
    (out, origin)
}

/// `firstPlainMention`.
pub fn first_plain_mention(content: &str, title: &str) -> Option<(usize, usize)> {
    first_plain_mention_any(content, &[title])
}

/// `firstPlainMentionAny`.
pub fn first_plain_mention_any(content: &str, names: &[&str]) -> Option<(usize, usize)> {
    let masked = mask_for_link(content);
    let (lower, origin) = lower_with_map(&masked);
    let lb = lower.as_bytes();
    let mut best_from: i64 = -1;
    let mut best_to: i64 = -1;
    for name in names {
        let needle = name.trim().to_lowercase();
        if needle.is_empty() {
            continue;
        }
        let nb = needle.as_bytes();
        let mut start = 0usize;
        while start + nb.len() <= lb.len() {
            match find_bytes(&lb[start..], nb) {
                None => break,
                Some(idx) => {
                    let from = start + idx;
                    let to = from + nb.len();
                    if !is_wordy_byte(&lower, from.wrapping_sub(1)) && !is_wordy_byte(&lower, to) {
                        if best_from < 0 || (from as i64) < best_from {
                            best_from = from as i64;
                            best_to = to as i64;
                        }
                        break;
                    }
                    start = from + 1;
                }
            }
        }
    }
    if best_from < 0 {
        return None;
    }
    let src_from = origin[best_from as usize];
    let mut src_to = origin[(best_to - 1) as usize];
    // El fin cubre el rune original completo.
    if let Some((_, size)) = content[src_to..].chars().next().map(|c| (c, c.len_utf8())) {
        src_to += size;
    }
    Some((src_from, src_to))
}

/// `normalizeKnowledgeID`.
pub fn normalize_knowledge_id(relative: &str) -> String {
    let value = relative.replace('\\', "/");
    let name = value.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(dot) if dot > 0 => {
            let base = &name[..dot];
            let parent = &value[..value.len() - name.len()];
            format!("{parent}{base}")
        }
        _ => value,
    }
}

/// `plainPreview`.
pub fn plain_preview(content: &str) -> String {
    static FM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let fm = FM.get_or_init(|| regex::Regex::new(r"(?s)^---\s*.*?---\s*").unwrap());
    let mut content = fm.replace_all(content, "").into_owned();
    content = strip_hidden_comments(&content);
    content = link_re().replace_all(&content, "$1").into_owned();
    static SYM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let sym = SYM.get_or_init(|| regex::Regex::new(r"[#>*_~\-]+").unwrap());
    content = sym.replace_all(&content, " ").into_owned();
    content = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = content.chars().count();
    if n > 180 {
        let cut: String = content.chars().take(180).collect();
        format!("{cut}…")
    } else {
        content
    }
}

/// `parseTags`.
pub fn parse_tags(content: &str) -> Vec<String> {
    let m = match tags_re().captures(content) {
        Some(m) => m,
        None => return Vec::new(),
    };
    let inner = m.get(1).map(|g| g.as_str()).unwrap_or("");
    inner
        .split(',')
        .map(|p| p.trim().trim_matches(|c| c == '"' || c == '\'' || c == ' '))
        .filter(|p| !p.is_empty())
        .map(|p| p.to_string())
        .collect()
}

/// `parseAliases`.
pub fn parse_aliases(content: &str) -> Vec<String> {
    let m = match aliases_re().captures(content) {
        Some(m) => m,
        None => return Vec::new(),
    };
    let inner = m.get(1).map(|g| g.as_str()).unwrap_or("");
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for part in inner.split(',') {
        let part = part
            .trim()
            .trim_matches(|c| c == '"' || c == '\'' || c == ' ');
        if part.is_empty() {
            continue;
        }
        let key = part.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        out.push(part.to_string());
    }
    out
}

/// `mergeNoteTags`.
pub fn merge_note_tags(base: &[String], extra: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for tag in base.iter().chain(extra.iter()) {
        let tag = tag
            .trim_matches(|c| c == '#' || c == '.' || c == '/' || c == '-' || c == '_' || c == ' ')
            .to_lowercase();
        if tag.is_empty() || !seen.insert(tag.clone()) {
            continue;
        }
        out.push(tag);
    }
    out
}

/// `inlineTags`.
pub fn inline_tags(content: &str) -> Vec<String> {
    let mut c = code_block_re().replace_all(content, " ").into_owned();
    c = inline_code_re().replace_all(&c, " ").into_owned();
    c = hidden_re().replace_all(&c, " ").into_owned();
    c = link_re().replace_all(&c, " ").into_owned();
    c = url_re().replace_all(&c, " ").into_owned();
    let mut out = Vec::new();
    for caps in inline_tag_re().captures_iter(&c) {
        if let Some(g) = caps.get(1) {
            out.push(g.as_str().to_string());
        }
    }
    out
}

/// `rewriteIncomingLinks`.
pub fn rewrite_incoming_links(content: &str, old_title: &str, new_title: &str) -> String {
    let old_key = normalize_knowledge_id(old_title.trim());
    let old_base = old_key.rsplit('/').next().unwrap_or("").to_lowercase();
    let matches: Vec<regex::Captures> = wiki_rename_re().captures_iter(content).collect();
    if matches.is_empty() {
        return content.to_string();
    }
    let positions: Vec<(usize, usize)> = wiki_rename_re()
        .find_iter(content)
        .map(|m| (m.start(), m.end()))
        .collect();
    let mut out = String::new();
    let mut last = 0usize;
    for (k, caps) in matches.iter().enumerate() {
        let target_raw = caps.get(1).map(|g| g.as_str().trim()).unwrap_or("");
        let anchor = caps.get(2).map(|g| g.as_str()).unwrap_or("");
        let alias = caps.get(3).map(|g| g.as_str()).unwrap_or("");
        if target_raw.is_empty() {
            continue;
        }
        let (start, end) = positions[k];
        let target = normalize_knowledge_id(target_raw);
        let mut repl = caps.get(0).map(|g| g.as_str()).unwrap_or("").to_string();
        let t_base = target.rsplit('/').next().unwrap_or("").to_lowercase();
        if target.eq_ignore_ascii_case(&old_key) || t_base == old_base {
            let mut replacement = new_title.to_string();
            if let Some(slash) = target_raw.rfind('/') {
                replacement = format!("{}{}", &target_raw[..slash + 1], new_title);
            }
            repl = format!("[[{replacement}{anchor}{alias}]]");
        }
        out.push_str(&content[last..start]);
        out.push_str(&repl);
        last = end;
    }
    out.push_str(&content[last..]);
    out
}

/// `secureKnowledgePath`.
pub fn secure_knowledge_path(vault: &str, relative: &str) -> Result<String, String> {
    let cleaned = clean_path(&relative.replace('\\', "/"));
    if cleaned.is_empty() || is_abs_path(&cleaned) || cleaned == "." || cleaned.starts_with("..") {
        return Err("ruta de nota no válida".to_string());
    }
    let joined = Path::new(vault).join(&cleaned);
    Ok(joined.to_string_lossy().to_string())
}

fn clean_path(p: &str) -> String {
    // filepath.Clean con separador '/'.
    let mut parts: Vec<&str> = Vec::new();
    let abs = p.starts_with('/');
    for seg in p.split('/') {
        match seg {
            "" => continue,
            "." => continue,
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if abs {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// `filepath.IsAbs` de Go: `/…`, `X:\…` o `X:/…` son absolutas.
fn is_abs_path(p: &str) -> bool {
    if p.starts_with('/') {
        return true;
    }
    let bs: Vec<char> = p.chars().collect();
    if bs.len() >= 3
        && bs[0].is_ascii_alphabetic()
        && bs[1] == ':'
        && (bs[2] == '/' || bs[2] == '\\')
    {
        return true;
    }
    false
}

/// `sanitizeNoteName`.
pub fn sanitize_note_name(value: &str) -> String {
    let value = value.trim();
    static C: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let c = C.get_or_init(|| regex::Regex::new(r"[\p{Cc}]+").unwrap());
    let value = c.replace_all(value, "").into_owned();
    static P: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let p = P.get_or_init(|| regex::Regex::new(r#"[<>:"/\\|?*]+"#).unwrap());
    let value = p.replace_all(&value, "-").into_owned();
    value.trim_matches(|c| c == '.' || c == ' ').to_string()
}

/// `trashFileName`.
pub fn trash_file_name(relative: &str, stamp: i64) -> String {
    let clean = clean_path(&relative.replace('\\', "/"));
    let mut name = clean.rsplit('/').next().unwrap_or("").to_string();
    if let Some(dot) = name.rfind('.') {
        if dot > 0 {
            name = name[..dot].to_string();
        }
    }
    if name.is_empty() {
        name = "nota".to_string();
    }
    format!("{name}-{}.md", to_base36(stamp))
}

fn to_base36(mut n: i64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const T: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut digits = Vec::new();
    while n > 0 {
        digits.push(T[(n % 36) as usize]);
        n /= 36;
    }
    digits.reverse();
    String::from_utf8(digits).unwrap()
}

/// `stripVaultNoteBody`.
pub fn strip_vault_note_body(raw: &str) -> String {
    let stripped = frontmatter_re().replace_all(raw.trim(), "").into_owned();
    strip_hidden_comments(&stripped)
}

/// `countWordsAndChars`.
pub fn count_words_and_chars(text: &str) -> (usize, usize) {
    let mut words = 0usize;
    let mut chars = 0usize;
    let mut in_word = false;
    let mut has_alnum = false;
    for r in text.chars() {
        if r.is_whitespace() {
            if in_word && has_alnum {
                words += 1;
            }
            in_word = false;
            has_alnum = false;
            continue;
        }
        chars += 1;
        if !in_word {
            in_word = true;
            has_alnum = false;
        }
        if r.is_alphabetic() || r.is_numeric() {
            has_alnum = true;
        }
    }
    if in_word && has_alnum {
        words += 1;
    }
    (words, chars)
}

// --- Recorrido del vault (espejo de filepath.WalkDir, orden lexicográfico) ---

fn walk_md(vault: &Path, skip_hidden: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = vec![vault.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<(String, bool)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_dir = e.path().is_dir();
                entries.push((name, is_dir));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, is_dir) in entries {
            let path = dir.join(&name);
            if is_dir {
                if skip_hidden && name.starts_with('.') {
                    continue;
                }
                stack.push(path);
            } else if name.to_lowercase().ends_with(".md")
                && !(skip_hidden && name.starts_with('.'))
            {
                out.push(path);
            }
        }
    }
    out
}

/// `graph`.
pub fn graph(store: &KnowledgeStore) -> Result<KnowledgeGraph, String> {
    let vault = store.vault_path();
    let vault_path = Path::new(&vault);
    let mut nodes: Vec<KnowledgeNode> = Vec::new();
    let mut contents: BTreeMap<String, String> = BTreeMap::new();
    let mut by_title: HashMap<String, String> = HashMap::new();

    let mut stack: Vec<PathBuf> = vec![vault_path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<(String, bool)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_dir = e.path().is_dir();
                entries.push((name, is_dir));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, is_dir) in entries {
            let path = dir.join(&name);
            if is_dir {
                if path != vault_path && name.starts_with('.') {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if !name.to_lowercase().ends_with(".md") {
                continue;
            }
            let relative = path
                .strip_prefix(vault_path)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let payload = match std::fs::read_to_string(&path) {
                Ok(p) => p,
                Err(_) => continue,
            };
            let info = std::fs::metadata(&path).ok();
            let id = normalize_knowledge_id(&relative);
            let base = relative.rsplit('/').next().unwrap_or("");
            let title = base
                .rsplit_once('.')
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| base.to_string());
            let mut kind = "nota".to_string();
            if let Some(m) = type_re().captures(&payload) {
                if let Some(g) = m.get(1) {
                    kind = g.as_str().trim().to_lowercase();
                }
            } else if let Some(slash) = relative.rfind('/') {
                let folder = &relative[..slash];
                if let Some(parent) = folder.rsplit('/').next() {
                    if !parent.is_empty() {
                        kind = parent.to_lowercase();
                    }
                }
            }
            let modified = info
                .as_ref()
                .and_then(|i| i.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| format_rfc3339(d.as_secs() as i64))
                .unwrap_or_default();
            let size = info.map(|i| i.len() as i64).unwrap_or(0);
            let tags = merge_note_tags(&parse_tags(&payload), &inline_tags(&payload));
            nodes.push(KnowledgeNode {
                id: id.clone(),
                title: title.clone(),
                path: relative.clone(),
                folder: relative
                    .rsplit_once('/')
                    .map(|(f, _)| f.to_string())
                    .unwrap_or_else(|| ".".to_string()),
                kind,
                tags,
                aliases: parse_aliases(&payload),
                modified,
                size,
                preview: plain_preview(&payload),
            });
            contents.insert(id.clone(), payload);
            by_title.insert(title.to_lowercase(), id);
        }
    }
    nodes.sort_by(|a, b| a.title.cmp(&b.title));

    // Índice de aliases.
    let mut by_alias: HashMap<String, String> = HashMap::new();
    for node in &nodes {
        for alias in &node.aliases {
            let key = alias.trim().to_lowercase();
            if key.is_empty() || key.eq_ignore_ascii_case(&node.title) {
                continue;
            }
            if by_title.contains_key(&key) {
                continue;
            }
            by_alias.entry(key).or_insert_with(|| node.id.clone());
        }
    }

    // Aristas.
    let mut edges: Vec<KnowledgeEdge> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (source, content) in contents.iter() {
        for caps in link_re().captures_iter(content) {
            if let Some(g) = caps.get(1) {
                let raw = g.as_str().trim();
                let mut target = normalize_knowledge_id(raw);
                if !contents.contains_key(&target) {
                    let base = raw.rsplit('/').next().unwrap_or("").to_lowercase();
                    target = by_title.get(&base).cloned().unwrap_or_default();
                }
                if target.is_empty() || !contents.contains_key(&target) {
                    target = by_alias
                        .get(&raw.trim().to_lowercase())
                        .cloned()
                        .unwrap_or_default();
                }
                if target.is_empty() || &target == source {
                    continue;
                }
                let key = format!("{source}\u{2192}{target}");
                if seen.insert(key) {
                    edges.push(KnowledgeEdge {
                        source: source.clone(),
                        target,
                    });
                }
            }
        }
    }

    // Menciones.
    let mut mentions: Vec<KnowledgeMention> = Vec::new();
    for node in &nodes {
        let masked = contents
            .get(&node.id)
            .map(|c| mask_for_link(c))
            .unwrap_or_default();
        let stripped = masked.to_lowercase();
        for other in &nodes {
            if other.id == node.id
                || seen.contains(&format!("{}\u{2192}{}", node.id, other.id))
                || seen.contains(&format!("{}\u{2192}{}", other.id, node.id))
            {
                continue;
            }
            let mut names: Vec<&str> = vec![other.title.as_str()];
            names.extend(other.aliases.iter().map(|a| a.as_str()));
            let mut hit = false;
            for name in names {
                if name.trim().len() < 3 {
                    continue;
                }
                if title_mentions_lower(&stripped, name) {
                    hit = true;
                    break;
                }
            }
            if hit {
                mentions.push(KnowledgeMention {
                    source: node.id.clone(),
                    target: other.id.clone(),
                });
            }
        }
    }

    Ok(KnowledgeGraph {
        vault_path: vault,
        nodes,
        edges,
        mentions,
    })
}

// --- Métodos del App (funciones libres, puente en F8) ---

/// `GetKnowledgeGraph`.
pub fn get_knowledge_graph(store: &KnowledgeStore) -> Result<KnowledgeGraph, String> {
    graph(store)
}

/// `SelectKnowledgeVault` (sin el diálogo del sistema operativo, que llega en F8):
/// fija la ruta y persiste.
pub fn select_knowledge_vault(
    store: &KnowledgeStore,
    path: &str,
) -> Result<KnowledgeGraph, String> {
    if !path.is_empty() {
        *store.vault_path.write().unwrap() = path.to_string();
        store.save_config()?;
    }
    graph(store)
}

/// `ReadKnowledgeNote`.
pub fn read_knowledge_note(
    store: &KnowledgeStore,
    relative: &str,
) -> Result<KnowledgeDocument, String> {
    let vault = store.vault_path();
    let path = secure_knowledge_path(&vault, relative)?;
    let payload = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let base = relative.replace('\\', "/");
    let base = base.rsplit('/').next().unwrap_or("");
    let title = base
        .rsplit_once('.')
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| base.to_string());
    Ok(KnowledgeDocument {
        path: relative.replace('\\', "/"),
        title,
        content: payload,
    })
}

/// Contador de temporales (paridá de `vaultTmpCounter`).
static VAULT_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// `writeVaultFileAtomic`.
pub fn write_vault_file_atomic(path: &str, payload: &[u8]) -> Result<(), String> {
    let n = VAULT_TMP_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = format!("{path}.tmp-{n}-{nanos}");
    std::fs::write(&tmp, payload).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

/// `SaveKnowledgeNote`.
pub fn save_knowledge_note(
    store: &KnowledgeStore,
    relative: &str,
    content: &str,
) -> Result<(), String> {
    let vault = store.vault_path();
    let path = secure_knowledge_path(&vault, relative)?;
    write_vault_file_atomic(&path, content.as_bytes())
}

/// `LinkKnowledgeMention`.
pub fn link_knowledge_mention(
    store: &KnowledgeStore,
    relative: &str,
    target_title: &str,
) -> Result<(), String> {
    let doc = read_knowledge_note(store, relative)?;
    let title = target_title.trim();
    let mut names: Vec<String> = vec![title.to_string()];
    if let Ok(g) = graph(store) {
        for node in &g.nodes {
            if node.title.trim().eq_ignore_ascii_case(title) {
                names.extend(node.aliases.iter().cloned());
                break;
            }
        }
    }
    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let (from, to) = match first_plain_mention_any(&doc.content, &refs) {
        Some(r) => r,
        None => return Ok(()),
    };
    let patched = format!(
        "{}[[{}]]{}",
        &doc.content[..from],
        title,
        &doc.content[to..]
    );
    save_knowledge_note(store, relative, &patched)
}

/// `RenameKnowledgeNote`.
pub fn rename_knowledge_note(
    store: &KnowledgeStore,
    relative: &str,
    new_title: &str,
) -> Result<KnowledgeDocument, String> {
    let title = sanitize_note_name(new_title);
    if title.is_empty() {
        return Err("escribe un nombre para la nota".to_string());
    }
    let vault = store.vault_path();
    let old_path = secure_knowledge_path(&vault, relative)?;
    if !Path::new(&old_path).exists() {
        return Err("la nota no existe".to_string());
    }
    let old_relative = clean_path(&relative.replace('\\', "/"));
    let (dir, base) = match old_relative.rfind('/') {
        Some(i) => (
            old_relative[..i].to_string(),
            old_relative[i + 1..].to_string(),
        ),
        None => (String::new(), old_relative.clone()),
    };
    let _ = base;
    let mut new_relative = format!("{title}.md");
    if !dir.is_empty() && dir != "." {
        new_relative = format!("{dir}/{new_relative}");
    }
    let new_path = secure_knowledge_path(&vault, &new_relative)?;
    if Path::new(&new_path).exists() {
        return Err("ya existe una nota con ese nombre".to_string());
    }
    let old_base = old_relative.rsplit('/').next().unwrap_or("");
    let old_title = old_base
        .rsplit_once('.')
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| old_base.to_string());
    std::fs::rename(&old_path, &new_path).map_err(|e| e.to_string())?;
    let vault_path = Path::new(&vault);
    for path in walk_md(vault_path, true) {
        if let Ok(payload) = std::fs::read_to_string(&path) {
            let rewritten = rewrite_incoming_links(&payload, &old_title, &title);
            if rewritten != payload {
                let _ = write_vault_file_atomic(&path.to_string_lossy(), rewritten.as_bytes());
            }
        }
    }
    read_knowledge_note(store, &new_relative)
}

/// `DeleteKnowledgeNote`.
pub fn delete_knowledge_note(store: &KnowledgeStore, relative: &str) -> Result<(), String> {
    let vault = store.vault_path();
    if vault.trim().is_empty() {
        return Err("esbilla primero la bóveda".to_string());
    }
    let path = secure_knowledge_path(&vault, relative)?;
    if !Path::new(&path).exists() {
        return Err("la nota no existe".to_string());
    }
    let trash_dir = Path::new(&vault).join(".Trash");
    std::fs::create_dir_all(&trash_dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let target = trash_dir.join(trash_file_name(relative, stamp));
    if target.exists() {
        return Err("ya hay una entrada con esi nome na papelera".to_string());
    }
    std::fs::rename(&path, &target).map_err(|e| e.to_string())
}

/// `CreateKnowledgeNote`.
pub fn create_knowledge_note(
    store: &KnowledgeStore,
    request: &CreateNoteRequest,
) -> Result<KnowledgeDocument, String> {
    let title = sanitize_note_name(&request.title);
    if title.is_empty() {
        return Err("escribe un nombre para la nota".to_string());
    }
    let folder = request
        .folder
        .replace('\\', "/")
        .trim_matches('/')
        .to_string();
    let relative = if folder.is_empty() {
        format!("{title}.md")
    } else {
        format!("{folder}/{title}.md")
    };
    let vault = store.vault_path();
    let path = secure_knowledge_path(&vault, &relative)?;
    if let Some(parent) = Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if Path::new(&path).exists() {
        return Err("ya existe una nota con ese nombre".to_string());
    }
    let mut kind = sanitize_note_name(&request.kind).to_lowercase();
    if kind.is_empty() {
        kind = "nota".to_string();
    }
    let content = format!(
        "---\ntipo: {kind}\ntags: []\n---\n# {title}\n\n{}\n",
        request.content.trim()
    );
    write_vault_file_atomic(&path, content.as_bytes())?;
    Ok(KnowledgeDocument {
        path: relative,
        title,
        content,
    })
}

/// `OpenKnowledgeInObsidian` (sin abrir el navegador, que llega en F8).
pub fn open_knowledge_in_obsidian(
    store: &KnowledgeStore,
    relative: &str,
) -> Result<String, String> {
    let vault = store.vault_path();
    let path = secure_knowledge_path(&vault, relative)?;
    Ok(format!("obsidian://open?path={}", urlencode(&path)))
}

fn urlencode(s: &str) -> String {
    s.replace(' ', "%20")
}

/// `GetVaultStats`.
pub fn get_vault_stats(store: &KnowledgeStore) -> Result<VaultStats, String> {
    let vault = store.vault_path();
    if vault.trim().is_empty() {
        return Err("bóveda_no_selecta".to_string());
    }
    let vault_path = Path::new(&vault);
    let mut stats = VaultStats::default();
    for path in walk_md(vault_path, true) {
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 4_194_304 {
                continue;
            }
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            stats.files += 1;
            let (w, c) = count_words_and_chars(&strip_vault_note_body(&raw));
            stats.words += w;
            stats.chars += c;
        }
    }
    Ok(stats)
}

// --- Nota del día (knowledge_daily.go) ---

const DAILY_NOTE_FOLDER: &str = "Diario";
const DAILY_TEMPLATE_RELATIVE: &str = "Diario/Plantía.md";

/// `dailyNoteBody`.
pub fn daily_note_body(vault: &str, date: &str) -> String {
    let frontmatter = "---\ntipo: nota\ntags: []\n---\n";
    if let Ok(path) = secure_knowledge_path(vault, DAILY_TEMPLATE_RELATIVE) {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            let mut text = raw.trim().to_string();
            if !text.is_empty() {
                text = text.replace("{{date}}", date);
                text = text.replace("{{título}}", date);
                text = text.replace("{{title}}", date);
                if !text.starts_with("---") {
                    text = format!("{frontmatter}{text}\n");
                }
                return format!("{text}\n");
            }
        }
    }
    format!("{frontmatter}# {date}\n\n")
}

/// `OpenDailyNote`.
pub fn open_daily_note(store: &KnowledgeStore) -> Result<KnowledgeDocument, String> {
    let date = current_iso_date();
    let relative = format!("{DAILY_NOTE_FOLDER}/{date}.md");
    let vault = store.vault_path();
    let path = secure_knowledge_path(&vault, &relative)?;
    if !Path::new(&path).exists() {
        if let Some(parent) = Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let content = daily_note_body(&vault, &date);
        std::fs::write(&path, content).map_err(|e| e.to_string())?;
    }
    read_knowledge_note(store, &relative)
}

fn current_iso_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // AAAA-MM-DD a partir del RFC3339.
    let rfc = format_rfc3339(secs);
    rfc.split('T').next().unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn store_in(tag: &str) -> (String, KnowledgeStore) {
        let dir = temp_dir(tag);
        let s = KnowledgeStore::with_dir(std::path::PathBuf::from(&dir));
        (dir, s)
    }

    #[test]
    fn test_normalize_and_pure_helpers() {
        assert_eq!(
            normalize_knowledge_id("Proyectos/Nota.md"),
            "Proyectos/Nota"
        );
        assert_eq!(normalize_knowledge_id("Nota.md"), "Nota");
        assert_eq!(normalize_knowledge_id("sin_ext"), "sin_ext");
        // title_mentions con fronteras de palabra.
        assert!(title_mentions("hola Estarus fin", "Estarus"));
        assert!(!title_mentions("Estaruses", "Estarus"));
        // plain_preview: quita frontmatter, enlaces, símbolos.
        let pv = plain_preview("---\ntipo: nota\n---\n# Hola [[Mundo]]\ntexto");
        assert!(pv.contains("Hola"));
        assert!(pv.contains("Mundo"));
        assert!(!pv.contains("---"));
        // parse_tags / parse_aliases.
        assert_eq!(parse_tags("tags: [a, b ,\"c\"]"), vec!["a", "b", "c"]);
        assert_eq!(parse_aliases("aliases: [x, Y, x]"), vec!["x", "Y"]);
    }

    #[test]
    fn test_inline_tags_and_merge() {
        assert_eq!(
            inline_tags("hola #alfa y #beta-2 fin"),
            vec!["alfa", "beta-2"]
        );
        // código y URLs no cuentan.
        assert_eq!(inline_tags("`#no` https://x/y#frag #si"), vec!["si"]);
        let merged = merge_note_tags(
            &["A".to_string(), "b".to_string()],
            &["b".to_string(), "c".to_string()],
        );
        assert_eq!(merged, vec!["a", "b", "c"]);
    }

    #[test]
    fn test_strip_and_mask() {
        assert_eq!(strip_hidden_comments("a %%oculto%% b"), "a  b");
        let masked = mask_for_link("---\nt: x\n---\ntexto [[N]] y https://a/b");
        // lo enmascarado son espacios del mismo tamaño.
        assert_eq!(
            masked.len(),
            "---\nt: x\n---\ntexto [[N]] y https://a/b".len()
        );
    }

    #[test]
    fn test_first_plain_mention() {
        let content = "El modelo Estarus mola. Estarus otra vez.";
        let (from, to) = first_plain_mention(content, "Estarus").unwrap();
        assert_eq!(&content[from..to], "Estarus");
        assert!(first_plain_mention("nada aqui", "Xyz").is_none());
    }

    #[test]
    fn test_rewrite_incoming_links() {
        let c = "ver [[Viejo]] y [[Carpeta/Viejo#ap|Alias]] y [[Otro]]";
        let r = rewrite_incoming_links(c, "Viejo", "Nuevo");
        assert!(r.contains("[[Nuevo]]"));
        assert!(r.contains("[[Carpeta/Nuevo#ap|Alias]]"));
        assert!(r.contains("[[Otro]]"));
    }

    #[test]
    fn test_secure_path_y_name() {
        assert_eq!(
            secure_knowledge_path("V", "a/b.md").unwrap(),
            format!("V{}a/b.md", std::path::MAIN_SEPARATOR_STR)
        );
        // filepath.Clean colapsa «../out.md» a «out.md» (como en Go);
        // el error lo da el «..» a secas y las rutas absolutas.
        assert_eq!(
            secure_knowledge_path("V", "../out.md").unwrap(),
            format!("V{}out.md", std::path::MAIN_SEPARATOR_STR)
        );
        assert!(secure_knowledge_path("V", "..").is_err());
        assert!(secure_knowledge_path("V", "/abs.md").is_err());
        assert_eq!(sanitize_note_name(" Mi:Nota "), "Mi-Nota");
        let t = trash_file_name("Proy/Nota.md", 35);
        assert_eq!(t, "Nota-z.md");
    }

    #[test]
    fn test_count_words_chars() {
        let (w, c) = count_words_and_chars("hola   mundo\n—  fin");
        assert_eq!(w, 3);
        assert!(c >= "hola mundo fin".replace(' ', "").len());
    }

    #[test]
    fn test_graph_seed_y_menciones() {
        let (_dir, s) = store_in("kn_graph");
        s.start();
        let g = get_knowledge_graph(&s).unwrap();
        // Nodos del vault sembrado.
        let ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(ids.contains(&"Estarus"), "nodos: {ids:?}");
        assert!(ids.contains(&"Identidad/AntonioLites"));
        // Arista desde Estarus hacia AntonioLites (enlace wiki).
        assert!(g
            .edges
            .iter()
            .any(|e| e.source == "Estarus" && e.target == "Identidad/AntonioLites"));
    }

    #[test]
    fn test_crud_notas_y_diario() {
        let (_dir, s) = store_in("kn_crud");
        s.start();
        // Create.
        let doc = create_knowledge_note(
            &s,
            &CreateNoteRequest {
                title: "Mi Nota".to_string(),
                folder: "Proyectos".to_string(),
                kind: "proyecto".to_string(),
                content: "cuerpo".to_string(),
            },
        )
        .unwrap();
        assert_eq!(doc.path, "Proyectos/Mi Nota.md");
        assert!(doc.content.contains("tipo: proyecto"));
        // Read.
        let read = read_knowledge_note(&s, "Proyectos/Mi Nota.md").unwrap();
        assert!(read.content.contains("cuerpo"));
        // Rename reescribe enlaces.
        let renamed = rename_knowledge_note(&s, "Proyectos/Mi Nota.md", "Otra").unwrap();
        assert_eq!(renamed.title, "Otra");
        // Delete a la papelera.
        delete_knowledge_note(&s, "Proyectos/Otra.md").unwrap();
        assert!(read_knowledge_note(&s, "Proyectos/Otra.md").is_err());
        // Nota del día.
        let daily = open_daily_note(&s).unwrap();
        assert!(daily.path.starts_with("Diario/"));
        assert!(daily.content.contains("tipo: nota"));
        // stats.
        let stats = get_vault_stats(&s).unwrap();
        assert!(stats.files >= 1);
    }

    #[test]
    fn test_vault_no_selecta() {
        let s = KnowledgeStore::with_dir(std::path::PathBuf::new());
        *s.vault_path.write().unwrap() = String::new();
        assert!(get_vault_stats(&s).is_err());
    }
}
