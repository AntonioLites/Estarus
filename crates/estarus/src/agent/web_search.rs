//! Búsqueda web (DuckDuckGo), port de
//! `Estarus/internal/estarus/agent_web_search.go`. Las funciones con red
//! (`duckDuckGoInstant`, `duckDuckGoHTMLResults`, el contexto completo) van
//! con el subsistema de red (F6); aquí el motor puro y las heurísticas de
//! consulta.

use estarus_rules::types_chat::ChatMessage;

use super::tool_steps::needs_web_tool;

/// `resolveWebSearchQuery`: escoge la mejor consulta del prompt o del
/// historial reciente (el usuario dice «sí» tras pedirle el modelo buscar).
pub fn resolve_web_search_query(prompt: &str, history: &[ChatMessage]) -> Option<String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return None;
    }
    if needs_web_tool(prompt) {
        return Some(compact_search_query(prompt));
    }
    if is_search_affirmation(prompt) {
        let prev = last_searchable_user_prompt(history);
        if !prev.is_empty() {
            return Some(compact_search_query(&prev));
        }
        if assistant_asked_to_search(history) {
            let prev = last_user_question(history);
            if !prev.is_empty() {
                return Some(compact_search_query(&prev));
            }
        }
    }
    None
}

/// `isSearchAffirmation`.
pub fn is_search_affirmation(prompt: &str) -> bool {
    let lower = prompt.trim().to_lowercase();
    let lower = lower.trim_matches(|c| c == '.' || c == '!' || c == '¡' || c == '¿' || c == '?');
    const AFFIRM: [&str; 19] = [
        "si",
        "sí",
        "ok",
        "vale",
        "claro",
        "adelante",
        "busca",
        "buscar",
        "hazlo",
        "sí busca",
        "si busca",
        "sí, busca",
        "si, busca",
        "yes",
        "yep",
        "go",
        "dale",
        "de acuerdo",
        "por favor busca",
    ];
    if AFFIRM.contains(&lower) {
        return true;
    }
    const EXTRA: [&str; 3] = ["busca en internet", "sí, en internet", "si, en internet"];
    if EXTRA.contains(&lower) {
        return true;
    }
    if lower.chars().count() <= 28 && (lower.contains("busca") || lower.contains("internet")) {
        return true;
    }
    false
}

/// `assistantAskedToSearch`.
pub fn assistant_asked_to_search(history: &[ChatMessage]) -> bool {
    for (i, msg) in history.iter().enumerate().rev() {
        if msg.role != "assistant" {
            continue;
        }
        let lower = msg.content.to_lowercase();
        if ["internet", "buscar", "búsqueda", "busqueda"]
            .iter()
            .any(|h| lower.contains(h))
        {
            return true;
        }
        if i < history.len().saturating_sub(3) {
            break;
        }
    }
    false
}

/// `lastSearchableUserPrompt`.
pub fn last_searchable_user_prompt(history: &[ChatMessage]) -> String {
    for msg in history.iter().rev() {
        if msg.role != "user" {
            continue;
        }
        if is_search_affirmation(&msg.content) {
            continue;
        }
        if needs_web_tool(&msg.content) || looks_like_factual_question(&msg.content) {
            return msg.content.trim().to_string();
        }
    }
    String::new()
}

/// `lastUserQuestion`.
pub fn last_user_question(history: &[ChatMessage]) -> String {
    for msg in history.iter().rev() {
        if msg.role != "user" {
            continue;
        }
        if is_search_affirmation(&msg.content) {
            continue;
        }
        let text = msg.content.trim();
        if !text.is_empty() {
            return text.to_string();
        }
    }
    String::new()
}

/// `looksLikeFactualQuestion`.
pub fn looks_like_factual_question(prompt: &str) -> bool {
    let lower = prompt.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    const HINTS: [&str; 18] = [
        "cuándo",
        "cuando",
        "qué día",
        "que dia",
        "fecha",
        "próximo",
        "proximo",
        "eclipse",
        "partido",
        "resultado",
        "quién ganó",
        "quien gano",
        "a qué hora",
        "a que hora",
        "dónde queda",
        "donde queda",
        "cuánto cuesta",
        "cuanto cuesta",
    ];
    // (El Go lleva además «versión actual»/«version actual»; van fuera del array
    // literal para no pasarse de tamaño, misma lista.)
    const HINTS2: [&str; 2] = ["versión actual", "version actual"];
    if HINTS.iter().chain(HINTS2.iter()).any(|h| lower.contains(h)) {
        return true;
    }
    lower.contains('?') && lower.chars().count() >= 12
}

/// `compactSearchQuery`: quita el «busca en internet:» inicial.
pub fn compact_search_query(prompt: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?is)^\s*(busca(?:r)?(?:\s+en\s+internet)?|search)\s*[:\-]?\s*")
            .unwrap()
    });
    let clean = re.replace(prompt.trim(), "").trim().to_string();
    if clean.is_empty() {
        return prompt.trim().to_string();
    }
    clean
}

/// `unwrapDuckDuckGoRedirect`: resuelve los `//duckduckgo.com/l/?uddg=...`.
pub fn unwrap_duck_duck_go_redirect(href: &str) -> String {
    let mut href = href.trim().to_string();
    if href.is_empty() {
        return String::new();
    }
    if href.starts_with("//") {
        href = format!("https:{href}");
    }
    // Paridad del `url.Parse` de Go: extrae el parámetro `uddg` de la query.
    let (base, query) = match href.split_once('?') {
        Some((b, q)) => (b, q),
        None => return href,
    };
    let _ = base;
    for pair in query.split('&') {
        if let Some(value) = pair.strip_prefix("uddg=") {
            let decoded = percent_decode(value);
            return if decoded.is_empty() {
                value.to_string()
            } else {
                decoded
            };
        }
    }
    href
}

/// `url.QueryUnescape` mínimo (los valores de DDG no traen `+` como espacio).
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    out.push(byte);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// `stripTagsKeepText`.
pub fn strip_tags_keep_text(input: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(?is)<[^>]+>").unwrap());
    re.replace_all(input, " ").trim().to_string()
}

/// `decodeBasicEntities`.
pub fn decode_basic_entities(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage {
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_resolve_web_search_query_affirmation() {
        let history = vec![
            msg("user", "Cuando es el eclipse aqui en españa"),
            msg("assistant", "¿Quieres que lo busque en internet?"),
        ];
        let query =
            resolve_web_search_query("sí", &history).expect("expected search on affirmation");
        assert!(
            query.to_lowercase().contains("eclipse"),
            "unexpected query {query:?}"
        );
    }

    #[test]
    fn test_needs_web_tool_eclipse() {
        assert!(
            needs_web_tool("Cuando es el eclipse aqui en españa"),
            "eclipse question should trigger web tool"
        );
    }

    #[test]
    fn test_compact_search_query_y_afirmaciones() {
        assert_eq!(compact_search_query("busca eclipse 2027"), "eclipse 2027");
        assert_eq!(compact_search_query("buscar: eclipse"), "eclipse");
        assert_eq!(compact_search_query("search internet hoy"), "internet hoy");
        assert_eq!(
            compact_search_query("busca en internet"),
            "busca en internet"
        );
        assert!(is_search_affirmation("sí"));
        assert!(is_search_affirmation("¡vale!"));
        assert!(is_search_affirmation("busca en internet"));
        assert!(!is_search_affirmation("¿qué hora es?"));
    }

    #[test]
    fn test_unwrap_redirect_y_limpieza() {
        let href = "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fa%3Fb%3D1";
        assert_eq!(
            unwrap_duck_duck_go_redirect(href),
            "https://example.org/a?b=1"
        );
        assert_eq!(
            unwrap_duck_duck_go_redirect("https://example.org/x"),
            "https://example.org/x"
        );
        assert_eq!(
            strip_tags_keep_text("<b>hola</b> mundo"),
            "hola  mundo".trim()
        );
        assert_eq!(decode_basic_entities("a&amp;b&nbsp;c"), "a&b c");
    }
}
