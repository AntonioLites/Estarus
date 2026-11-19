//! Búsqueda web (DuckDuckGo), port de
//! `Estarus/internal/estarus/agent_web_search.go` completo: heurísticas de
//! consulta (motor puro) + la red F6 (`http_get_limited`, Instant Answer y
//! resultados HTML, con los parsers separados para testear con HTML canned).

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

// ---------------------------------------------------------------------------
// La red (F6): httpGetLimited + DuckDuckGo
// ---------------------------------------------------------------------------

/// `httpGetLimited` (agent_exec_tools.go): GET con las cabeceras del Go,
/// timeout de 15 s y lectura limitada. Devuelve el cuerpo o el error legible.
pub fn http_get_limited(raw_url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let lower = raw_url.trim().to_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("URL no válida".to_string());
    }
    let response = ureq::get(raw_url)
        .timeout(std::time::Duration::from_secs(15))
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36",
        )
        .set("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .set("Accept-Language", "es-ES,es;q=0.9,en;q=0.8")
        .call();
    let Ok(response) = response else {
        return Err("la petición falló".to_string());
    };
    let status = response.status();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let mut reader = response.into_reader();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() >= limit {
            buf.truncate(limit);
            break;
        }
    }
    Ok(buf)
}

pub fn url_query_escape_for(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `duckDuckGoInstant` con el cuerpo ya descargado (parse puro, testable).
pub fn duck_duck_go_instant_from(body: &str) -> String {
    #[derive(serde::Deserialize, Default)]
    struct Topic {
        #[serde(default, rename = "Text")]
        text: String,
        #[serde(default, rename = "FirstURL")]
        #[allow(dead_code)] // el Go la lee del JSON; el contexto solo usa Text
        first_url: String,
    }
    #[derive(serde::Deserialize, Default)]
    struct Payload {
        #[serde(default, rename = "AbstractText")]
        abstract_text: String,
        #[serde(default, rename = "AbstractURL")]
        abstract_url: String,
        #[serde(default, rename = "Heading")]
        heading: String,
        #[serde(default, rename = "Answer")]
        answer: String,
        #[serde(default, rename = "RelatedTopics")]
        related_topics: Vec<Topic>,
    }
    let Ok(payload) = serde_json::from_str::<Payload>(body) else {
        return String::new();
    };
    let mut b = String::new();
    if !payload.heading.is_empty() {
        b.push_str(&format!("- Título: {}\n", payload.heading));
    }
    if !payload.answer.is_empty() {
        b.push_str(&format!("- Respuesta: {}\n", payload.answer));
    }
    if !payload.abstract_text.is_empty() {
        b.push_str(&format!(
            "- Resumen: {}\n",
            crate::stores::truncate_runes(&payload.abstract_text, 500)
        ));
        if !payload.abstract_url.is_empty() {
            b.push_str(&format!("- Fuente: {}\n", payload.abstract_url));
        }
    }
    let mut count = 0;
    for topic in &payload.related_topics {
        if topic.text.trim().is_empty() {
            continue;
        }
        b.push_str(&format!(
            "- {}\n",
            crate::stores::truncate_runes(&topic.text, 180)
        ));
        count += 1;
        if count >= 4 {
            break;
        }
    }
    b
}

/// `duckDuckGoHTMLResults` con el HTML ya descargado (parse puro, testable).
pub fn duck_duck_go_html_results_from(html: &str) -> String {
    static TITLE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SNIPPET_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let title_re = TITLE_RE.get_or_init(|| {
        regex::Regex::new(
            r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>|<a[^>]*href="([^"]+)"[^>]*class="[^"]*result__a[^"]*"[^>]*>(.*?)</a>"#,
        )
        .unwrap()
    });
    let snippet_re = SNIPPET_RE.get_or_init(|| {
        regex::Regex::new(
            r#"(?is)<a[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</a>|<td[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</td>|<div[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</div>"#,
        )
        .unwrap()
    });
    let titles = title_re.captures_iter(html).take(12).collect::<Vec<_>>();
    if titles.is_empty() {
        return String::new();
    }
    let mut b = String::from("- Resultados de búsqueda:\n");
    let mut seen: Vec<String> = Vec::new();
    let mut n = 0;
    for m in titles {
        let (href_raw, title_raw) = if let Some(g) = m.get(1).filter(|g| !g.as_str().is_empty()) {
            (
                g.as_str().to_string(),
                m.get(2).map(|g| g.as_str()).unwrap_or("").to_string(),
            )
        } else {
            (
                m.get(3).map(|g| g.as_str()).unwrap_or("").to_string(),
                m.get(4).map(|g| g.as_str()).unwrap_or("").to_string(),
            )
        };
        let href = unwrap_duck_duck_go_redirect(&decode_basic_entities(href_raw.trim()));
        let title = strip_tags_keep_text(&decode_basic_entities(&title_raw));
        if title.is_empty() || href.is_empty() {
            continue;
        }
        if !href.starts_with("http://") && !href.starts_with("https://") {
            continue;
        }
        let key = title.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        n += 1;
        b.push_str(&format!(
            "  {}. {}\n     {}\n",
            n,
            crate::stores::truncate_runes(&title, 140),
            href
        ));
        if n >= 5 {
            break;
        }
    }
    if n == 0 {
        return String::new();
    }
    let snips: Vec<regex::Captures> = snippet_re.captures_iter(html).take(5).collect();
    if !snips.is_empty() {
        b.push_str("- Fragmentos:\n");
        for (i, snip) in snips.iter().enumerate() {
            let mut raw = snip.get(1).map(|g| g.as_str()).unwrap_or("").to_string();
            if raw.is_empty() {
                raw = snip.get(2).map(|g| g.as_str()).unwrap_or("").to_string();
            }
            let text = strip_tags_keep_text(&decode_basic_entities(&raw))
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            b.push_str(&format!(
                "  • {}\n",
                crate::stores::truncate_runes(&text, 220)
            ));
            if i >= 3 {
                break;
            }
        }
    }
    b
}

/// `duckDuckGoInstant` con red.
pub fn duck_duck_go_instant(query: &str) -> String {
    let endpoint = format!(
        "https://api.duckduckgo.com/?format=json&no_html=1&skip_disambig=1&q={}",
        url_query_escape_for(query)
    );
    match http_get_limited(&endpoint, 512 * 1024) {
        Ok(body) => duck_duck_go_instant_from(&String::from_utf8_lossy(&body)),
        Err(_) => String::new(),
    }
}

/// `duckDuckGoHTMLResults` con red.
pub fn duck_duck_go_html_results(query: &str) -> String {
    let endpoint = format!(
        "https://html.duckduckgo.com/html/?q={}",
        url_query_escape_for(query)
    );
    match http_get_limited(&endpoint, 700 * 1024) {
        Ok(body) => duck_duck_go_html_results_from(&String::from_utf8_lossy(&body)),
        Err(_) => String::new(),
    }
}

/// `buildWebSearchContextWithContext`: el contexto que llega al modelo cuando
/// la herramienta web_search corre (timeout 18 s en Go; aquí las dos llamadas
/// van seguidas, cada una con su propio límite).
pub fn build_web_search_context(prompt: &str) -> String {
    let query = prompt.trim();
    if query.is_empty() {
        return "Consulta vacía.".to_string();
    }
    // 1) Instant Answer (a menudo vacío para noticias/fechas).
    let instant = duck_duck_go_instant(query);
    // 2) Resultados HTML (estilo Local Studio: DuckDuckGo + texto legible).
    let html_results = duck_duck_go_html_results(query);

    let mut b = String::from(
        "Resultados web reales (ya ejecutados por Estarus; NO inventes curl/shell ni digas que no hay salida):\n",
    );
    b.push_str(&format!("- Consulta: {query}\n"));
    if !instant.is_empty() {
        b.push_str(&instant);
    }
    if !html_results.is_empty() {
        b.push_str(&html_results);
    }
    if instant.is_empty() && html_results.is_empty() {
        b.push_str("Sin resultados útiles. Di al usuario que no encontraste datos fiables y sugiere una fuente oficial.\n");
    } else {
        b.push_str("Responde con la mejor fecha/dato que puedas inferir de estos resultados y cita la fuente si hay URL.\n");
    }
    b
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
    fn test_parse_ddg_html_canned() {
        // El parse puro con un HTML canned (la red no entra en los tests).
        let html = r##"<div class="result">
<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Funo">Título &amp; Uno</a>
<a class="result__snippet" href="#">El <b>primer</b> fragmento.</a>
<a rel="nofollow" class="result__a" href="https://example.org/dos">Título dos</a>
<div class="result__snippet">Segundo fragmento.</div>
<a rel="nofollow" class="result__a" href="ftp://sin-esquema-web">Sin http</a>
</div>"##;
        let got = duck_duck_go_html_results_from(html);
        assert!(got.contains("Resultados de búsqueda"), "{got}");
        assert!(got.contains("Título & Uno"), "{got}");
        assert!(got.contains("https://example.org/uno"), "{got}");
        assert!(got.contains("1."), "{got}");
        // Sin http (ftp) fuera; el orden de los dos resultados web.
        assert!(!got.contains("ftp://"), "{got}");
        assert!(got.contains("Fragmentos"));
        assert!(got.contains("primer"), "{got}");
        assert!(got.contains("fragmento."), "{got}");
        // HTML sin resultados → vacío.
        assert_eq!(duck_duck_go_html_results_from("<div>nada</div>"), "");
    }

    #[test]
    fn test_parse_ddg_instant_canned() {
        let body = r#"{"Heading":"Fechas","Answer":"el 3 de marzo","AbstractText":"Resumen largo de la respuesta.","AbstractURL":"https://es.wikipedia.org/wiki/x","RelatedTopics":[{"Text":"tema uno"},{"Text":""},{"Text":"tema dos"}]}"#;
        let got = duck_duck_go_instant_from(body);
        assert!(got.contains("- Título: Fechas"), "{got}");
        assert!(got.contains("- Respuesta: el 3 de marzo"), "{got}");
        assert!(
            got.contains("- Fuente: https://es.wikipedia.org/wiki/x"),
            "{got}"
        );
        assert!(got.contains("- tema uno"), "{got}");
        assert!(
            got.contains("- tema dos"),
            "dos temas caben en el tope de 4: {got}"
        );
    }

    #[test]
    fn test_build_web_search_context_vacio() {
        assert_eq!(build_web_search_context("   "), "Consulta vacía.");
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
