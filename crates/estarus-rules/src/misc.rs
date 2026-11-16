//! Espejo 1:1 de `internal/estaruscore/rules/misc.go`.

/// Primer valor non vacíu (trim), o `""`.
pub fn first_non_empty(values: &[&str]) -> String {
    for value in values {
        let t = value.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    String::new()
}

/// Limpia el destín del journal de turnu: quita comentes, prefijos de volcáu,
/// la llinia de metadatos « (N caracteres)» y el puntu final.
pub fn clean_turn_journal_target(path: &str) -> String {
    let mut path = path
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string();
    for pref in ["Contenido completo de ", "Contenido de "] {
        if let Some(rest) = path.strip_prefix(pref) {
            path = rest.to_string();
        }
    }
    if let Some(idx) = path.find('\n') {
        path = path[..idx].trim().to_string();
    }
    if let Some(idx) = path.rfind(" (") {
        if idx > 0 {
            let meta = path[idx + 2..].to_lowercase();
            if meta.contains("caracter") || meta.contains("línea") || meta.contains("linea") {
                path = path[..idx].trim().to_string();
            }
        }
    }
    if path.ends_with('.') {
        path = path[..path.len() - 1].to_string();
    }
    if path.is_empty() {
        return String::new();
    }
    clean_path(&path)
}

/// `filepath.Clean` en versión mínima pa rutes del journal.
pub fn clean_path(path: &str) -> String {
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let mut p = path.replace('\\', "/");
    let drive = if let Some(i) = p.find(":/") {
        let d = p[..i + 2].to_string();
        p = p[i + 2..].to_string();
        Some(d)
    } else {
        None
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    let mut out = stack.join(&sep.to_string());
    if let Some(d) = drive {
        // «C:\\a» → caltién el separador tres la lletra
        out = if out.is_empty() {
            format!("{}.", d.trim_end_matches(&sep.to_string()))
        } else {
            format!(
                "{}{}",
                d.trim_end_matches('/'),
                if sep == '\\' { "\\" } else { "/" }
            ) + &out
        };
    } else if path.starts_with('/') {
        out = format!("/{}", out);
    }
    if out.is_empty() {
        ".".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TestCleanTurnJournalTargetRecortes fija el limpiador de rutas del
    /// diario (misc.go:17): el prefijo de lectura, el corte por primera
    /// línea, el meta de caracteres/líneas, las comillas, el punto final y el
    /// vacío.
    #[test]
    fn test_clean_turn_journal_target_recortes() {
        // Comillas peladas y punto final fuera. El pelado es de una sola
        // pasada: si detrás de la comilla de cierre hay punto, la comilla
        // queda (misc.go:18).
        assert_eq!(
            clean_turn_journal_target(r#""C:\a\b.html""#),
            clean_path_pub(r"C:\\a\\b.html"),
            "comillas"
        );
        assert_eq!(
            clean_turn_journal_target(r#""C:\a\b.html"."#),
            r#"C:\a\b.html""#,
            "comilla y punto"
        );
        // El prefijo de la lectura, en sus dos formas.
        assert_eq!(
            clean_turn_journal_target("Contenido completo de C:\\a\\b.html"),
            clean_path_pub(r"C:\\a\\b.html"),
            "prefijo completo"
        );
        assert_eq!(
            clean_turn_journal_target("Contenido de C:\\a\\c.txt"),
            clean_path_pub(r"C:\\a\\c.txt"),
            "prefijo simple"
        );
        // El corte por primera línea (misc.go:21): lo que sigue al salto
        // estorba.
        let multilinea =
            "Contenido completo de C:\\a\\b.html (12 caracteres)\nRuta: C:\\a\\otro.html";
        assert_eq!(
            clean_turn_journal_target(multilinea),
            clean_path_pub(r"C:\\a\\b.html"),
            "debe quedar la primera línea"
        );
        // El meta de líneas también se pela (el de «caracteres» está arriba).
        assert_eq!(
            clean_turn_journal_target(r"C:\\a\\b.html (3 líneas)"),
            clean_path_pub(r"C:\\a\\b.html"),
            "el meta de líneas"
        );
        // El vacío sigue vacío (misc.go:31).
        assert_eq!(clean_turn_journal_target("   "), "", "solo espacios");
        // Un meta que no es de recuento se conserva.
        assert_eq!(
            clean_turn_journal_target(r"C:\\a\\b.html (utf8)"),
            clean_path_pub(r"C:\\a\\b.html (utf8)"),
            "el meta ajeno se conserva"
        );
    }

    /// `filepath.Clean` de las expectativas Go: aquí el limpiador equivalente
    /// es el de workspace (misc.rs trae el suyo privado).
    fn clean_path_pub(p: &str) -> String {
        crate::workspace::clean_path(p)
    }
}
