//! Lletra que resume (cimiento de la familia Pi, hoja de ruta §5b;
//! constitución §3: «Contextu chico = respuesta rápida: lletra que resumeen
//! enantes que volcar archivos enteros»). Espejo 1:1 de
//! `internal/estaruscore/rules/read_digest.go`.

/// acopta'l resumen: nunca pasa d'esta cantidá de llinies, seya cual seya'l
/// tamañu del archivu.
const DIGEST_MAX_LINES: usize = 40;
/// recorte de cada llinia representativa.
const DIGEST_TRIM_RUNES: usize = 72;

/// Reconoz les llinies que definen la estructura d'un archivu (HTML, códigu,
/// Markdown, CSS, seiciones INI). La primera que apaez nun bloque lo
/// representa nel resumen.
fn is_structural(line: &str) -> bool {
    let t = line.trim_start();
    let rest = |p: &str| t.to_lowercase().starts_with(p);
    if rest("<h1") || rest("<h2") || rest("<h3") || rest("<h4") || rest("<h5") || rest("<h6") {
        return true;
    }
    if rest("<title") || rest("<section") || rest("<div") || rest("<script") {
        return true;
    }
    for tag in [
        "</body", "<body", "</head", "<head", "</main", "<main", "</header", "<header", "</footer",
        "<footer", "</nav", "<nav",
    ] {
        if t.to_lowercase().starts_with(tag) {
            return true;
        }
    }
    for kw in [
        "func ",
        "type ",
        "package ",
        "import ",
        "class ",
        "def ",
        "function ",
        "const ",
        "export ",
    ] {
        if t.starts_with(kw) {
            return true;
        }
    }
    // #{1,3} : cabecera Markdown
    if t.starts_with('#') {
        let n = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=3).contains(&n) {
            return true;
        }
    }
    // [\w+] : seición INI
    if let Some(inner) = t.strip_prefix('[') {
        if let Some(close) = inner.find(']') {
            let inside = &inner[..close];
            if !inside.is_empty()
                && inside
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return true;
            }
        }
    }
    // .[\w-]+ \s* { : selector CSS
    if let Some(inner) = t.strip_prefix('.') {
        let n = inner
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let mut i = n;
        let mut ok_word = n > 0;
        while i < inner.len() && inner.as_bytes()[i] == b'-' {
            let m = inner[i + 1..]
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if m == 0 {
                ok_word = false;
                break;
            }
            i += 1 + m;
        }
        if ok_word && i <= inner.len() {
            let rest = inner[i..].trim_start();
            if rest.starts_with('{') {
                return true;
            }
        }
    }
    false
}

/// Devuelve'l resume estructural del archivu: una llinia
/// «L<a>-L<b> · <representante>» por bloque. Los bloques crecen pa que'l
/// resume quepa siempre en `DIGEST_MAX_LINES` llinies.
pub fn digest_file(text: &str) -> String {
    let norm = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let lines: Vec<&str> = norm.split('\n').collect();
    let mut block_size = (lines.len() + DIGEST_MAX_LINES - 1) / DIGEST_MAX_LINES.max(1);
    if DIGEST_MAX_LINES == 0 {
        block_size = 1;
    }
    if block_size < 1 {
        block_size = 1;
    }
    let mut out = String::new();
    let mut start = 0usize;
    while start < lines.len() {
        let mut end = start + block_size;
        if end > lines.len() {
            end = lines.len();
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!(
            "L{}-L{} · {}",
            start + 1,
            end,
            digest_representative(&lines[start..end])
        ));
        start = end;
    }
    out
}

/// Elixe la llinia que representa a un bloque: el primer rasgu estructural;
/// si nun hai, la primera llinia con conteníu; si'l bloque ta vacíu, dícese
/// claro.
fn digest_representative(lines: &[&str]) -> String {
    for line in lines {
        if is_structural(line) {
            return digest_trim(line);
        }
    }
    for line in lines {
        if !line.trim().is_empty() {
            return digest_trim(line);
        }
    }
    "(vacío)".to_string()
}

fn digest_trim(line: &str) -> String {
    let t = line.trim();
    let runes: Vec<char> = t.chars().collect();
    if runes.len() > DIGEST_TRIM_RUNES {
        let s: String = runes[..DIGEST_TRIM_RUNES].iter().collect();
        format!("{s}…")
    } else {
        t.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // — salidas_minimas_units_test.go —

    #[test]
    fn test_digest_trim_tope() {
        assert_eq!(digest_trim("  corta  "), "corta");
        let larga = "k".repeat(DIGEST_TRIM_RUNES + 40);
        let got = digest_trim(&larga);
        assert!(got.ends_with('\u{2026}'), "{got:?}");
        assert_eq!(got.chars().count(), DIGEST_TRIM_RUNES + 1);
        assert!(got.starts_with("kkkk"));
        assert_eq!(
            digest_trim(&"k".repeat(DIGEST_TRIM_RUNES)).chars().count(),
            DIGEST_TRIM_RUNES
        );
    }
}

#[cfg(test)]
mod tests2 {
    use super::*;

    // — read_digest_test.go —

    #[test]
    fn test_digest_file_estructura() {
        let mut lineas: Vec<String> = Vec::with_capacity(120);
        for i in 1..=120 {
            if i % 10 == 0 {
                lineas.push(format!("func helper{i}() {{"));
            } else {
                lineas.push(format!("x := {i} // relleno"));
            }
        }
        let digest = digest_file(&lineas.join("\n"));
        let partes: Vec<&str> = digest.split('\n').collect();
        assert_eq!(partes.len(), 40, "120 líneas → 40 bloques: {digest:?}");
        assert!(
            partes[0].starts_with("L1-L3 · x := 1 // relleno"),
            "{}",
            partes[0]
        );
        assert!(
            partes[3].starts_with("L10-L12 · func helper10() {"),
            "{}",
            partes[3]
        );
        assert!(partes[39].starts_with("L118-L120 ·"), "{}", partes[39]);
    }

    #[test]
    fn test_digest_file_grande() {
        let mut lineas: Vec<String> = Vec::with_capacity(5000);
        for i in 1..=5000 {
            lineas.push(format!("línea {i} con contenido de relleno estable"));
        }
        let digest = digest_file(&lineas.join("\n"));
        let partes: Vec<&str> = digest.split('\n').collect();
        assert_eq!(partes.len(), 40);
        assert!(partes[0].starts_with("L1-L125 · línea 1 "), "{}", partes[0]);
        assert!(
            partes[39].starts_with("L4876-L5000 · línea 4876 "),
            "{}",
            partes[39]
        );
    }

    #[test]
    fn test_digest_file_casos() {
        let html = "<!DOCTYPE html>\n<html>\n\n\n<h1>Portada</h1>\n<p>texto</p>\n</html>\n";
        let digest = digest_file(html);
        assert!(digest.contains("<h1>Portada</h1>"), "{digest:?}");
        let vacio = digest_file("\n\n\n\n");
        assert!(vacio.contains("(vacío)"), "{vacio:?}");
        assert_eq!(digest_file("uno\r\ndos\r\n"), digest_file("uno\ndos\n"));
        let md = "# Título\n\nintro\n\n## Sección\n\nmás texto\n";
        assert!(digest_file(md).contains("# Título"));
        assert!(digest_file(md).contains("## Sección"));
    }
    // — puertas_disco_units_test.go —

    #[test]
    fn test_digest_file_bloques_desiguales() {
        let mut items: Vec<String> = vec!["<!doctype html>".to_string()];
        for i in 1..41 {
            let n = i % 3 + 1;
            items.push(format!("linea {}", "x".repeat(n)));
        }
        let got = digest_file(&items.join("\n"));
        let lineas: Vec<&str> = got.split('\n').collect();
        assert_eq!(lineas.len(), 21, "{got:?}");
        assert!(
            lineas[0].starts_with("L1-L2 · <!doctype html>"),
            "{}",
            lineas[0]
        );
        assert!(lineas[20].starts_with("L41-L41 · "), "{}", lineas[20]);
        assert_eq!(digest_file("una sola línea"), "L1-L1 · una sola línea");
        assert!(digest_file("\n\n").contains("(vacío)"));
        assert_eq!(
            digest_file("\u{feff}<h1>titulo</h1>"),
            "L1-L1 · <h1>titulo</h1>"
        );
    }
}
