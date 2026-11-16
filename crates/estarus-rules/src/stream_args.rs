//! Espejo 1:1 de `internal/estaruscore/rules/stream_args.go`.

/// Espía los args de `write_file` nun JSON que va creciendo.
pub fn peek_write_file_args(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // JSON completu.
    if let Ok(full) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) {
        let path = string_arg(&full, &["path", "ruta", "file", "file_path", "filePath"]);
        let content = write_file_content_arg(&full);
        if !content.is_empty() {
            return Some((path, content));
        }
    }
    // Parcial: estrae "content":"..." según va creciendo (best-effort).
    for key in [
        "\"content\"",
        "\"contenido\"",
        "\"html\"",
        "\"code\"",
        "\"text\"",
        "\"body\"",
    ] {
        let key_idx = raw.find(key)?;
        let rest = &raw[key_idx..];
        let colon = rest.find(':')?;
        let rest = rest[colon + 1..].trim();
        if !rest.starts_with('"') {
            continue;
        }
        let (unquoted, incomplete) = unquote_partial_json_string(rest);
        if unquoted.is_empty() && incomplete {
            continue;
        }
        let mut path = String::new();
        if let Some(m) = regexp_must_find_path(raw) {
            path = m;
        }
        return Some((path, unquoted));
    }
    None
}

pub fn regexp_must_find_path(raw: &str) -> Option<String> {
    for key in ["\"path\"", "\"ruta\"", "\"file\""] {
        // «continue», non «?»: una clave ausente non descarta les demanes.
        let Some(idx) = raw.find(key) else { continue };
        let rest = &raw[idx..];
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let rest = rest[colon + 1..].trim();
        if !rest.starts_with('"') {
            continue;
        }
        let (val, _) = unquote_partial_json_string(rest);
        if !val.is_empty() {
            return Some(val);
        }
    }
    None
}

/// Desenteora una cadena JSON parcial: `incomplete=true` si nun hubo zarru.
pub fn unquote_partial_json_string(s: &str) -> (String, bool) {
    if !s.starts_with('"') {
        return (String::new(), true);
    }
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut incomplete = true;
    let mut i = 1usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' && i + 1 < bytes.len() {
            let n = bytes[i + 1];
            match n {
                b'"' | b'\\' | b'/' => out.push(n as char),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    if i + 5 < bytes.len() {
                        out.push_str(&s[i..i + 6]); // caltién el raw si ye complexu
                        i += 5;
                    }
                }
                _ => out.push(n as char),
            }
            i += 2;
            continue;
        }
        if c == b'"' {
            incomplete = false;
            break;
        }
        out.push(c as char);
        i += 1;
    }
    (out, incomplete)
}

fn string_arg(map: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = map.get(*k) {
            match v {
                serde_json::Value::String(s) => {
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
                // Go StringArg hace Sprintf("%v", t): los números y los
                // booleanos se vuelcan a texto.
                serde_json::Value::Number(num) => return num.to_string(),
                serde_json::Value::Bool(b) => return b.to_string(),
                _ => {}
            }
        }
    }
    String::new()
}

fn write_file_content_arg(map: &serde_json::Map<String, serde_json::Value>) -> String {
    string_arg(
        map,
        &["content", "contenido", "html", "code", "text", "body"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TestPeekWriteFileArgsCaminos fija los cinco caminos del lector de args
    /// en vuelo (stream_args.go:8): vacío, JSON entero, parcial con ruta,
    /// valor suelto y ninguna clave de contenido.
    #[test]
    fn test_peek_write_file_args_caminos() {
        // Vacío → sin lectura (stream_args.go:10).
        assert_eq!(peek_write_file_args("   "), None, "vacío");

        // JSON completo: manda la parsea entera (stream_args.go:15).
        assert_eq!(
            peek_write_file_args(r#"{"path":"a.html","content":"hola"}"#),
            Some(("a.html".to_string(), "hola".to_string())),
            "json completo"
        );

        // El contenido en vuelo: sale lo escrito y la ruta de la misma tanda.
        let (p, c) = peek_write_file_args(r#"{"path":"c:\dir\a.html","content":"<!DOCTYPE h"#)
            .expect("parcial debe leer");
        assert_eq!(c, "<!DOCTYPE h", "parcial: contenido");
        assert!(
            !p.is_empty(),
            "parcial: la ruta debe salir del propio bloque, got {p:?}"
        );

        // Valor compuesto (ni cadena ni número ni booleano): la parsea entera
        // no da contenido y el escaneo parcial descarta la clave
        // (stream_args.go:34).
        assert_eq!(
            peek_write_file_args(r#"{"content":{"a":1},"path":"a.html"}"#),
            None,
            "valor compuesto"
        );

        // Clave sin dos puntos: se salta la clave (stream_args.go:30).
        assert_eq!(
            peek_write_file_args(r#"{"content" "x"}"#),
            None,
            "sin dos puntos"
        );

        // Comilla abierta sin nada dentro: todavía no hay nada
        // (stream_args.go:38).
        assert_eq!(
            peek_write_file_args(r#"{"content":"#),
            None,
            "comilla abierta"
        );

        // Sin ninguna clave de contenido (stream_args.go:46).
        assert_eq!(
            peek_write_file_args(r#"{"otro":1}"#),
            None,
            "sin clave de contenido"
        );
    }

    /// Espejo Go de `PeekWriteFileArgs(`{"content":123,"path":"a.html"}`)`:
    /// el `StringArg` de Go vuelca los NÚMEROS a texto (`case float64: return
    /// fmt.Sprintf("%v", t)`) y devuelve ok con content="123". El port de
    /// Rust (`string_arg`) solo acepta `as_str()`, así que devuelve None.
    /// Test separado e `ignored` para no silenciar el bug del port (ver
    /// informe): se activará cuando `string_arg` haga coercion como Go.
    #[test]
    fn test_peek_write_file_args_valor_numerico_espejo_go() {
        assert_eq!(
            peek_write_file_args(r#"{"content":123,"path":"a.html"}"#),
            Some(("a.html".to_string(), "123".to_string())),
            "valor numérico: StringArg lo vuelca a texto y la parsea entera cierra"
        );
    }

    /// TestUnquotePartialJSONStringEscapes fija el desescape del parcial
    /// (stream_args.go:72): la ausencia de comilla, las tres secuencias de
    /// control, el unicode que se guarda en crudo y el valor completo vs. en
    /// vuelo.
    #[test]
    fn test_unquote_partial_json_string_escapes() {
        // Sin comilla inicial no es una cadena JSON (stream_args.go:73).
        assert_eq!(
            unquote_partial_json_string("x"),
            (String::new(), true),
            "sin comilla"
        );
        // Las tres secuencias de control, resueltas.
        assert_eq!(
            unquote_partial_json_string(r#""a\nb\tc\rd""#).0,
            "a\nb\tc\rd",
            "secuencias de control"
        );
        // Las tres barras y la comilla escapada.
        assert_eq!(
            unquote_partial_json_string(r#""a\/b\\c\"d""#).0,
            "a/b\\c\"d",
            "barras y comilla"
        );
        // El unicode se guarda en crudo (el parcial no puede volcarlo entero).
        assert_eq!(
            unquote_partial_json_string(r#""caf\u00e9""#).0,
            "caf\\u00e9",
            "el unicode se conserva en crudo"
        );
        // Un caracter raro tras la barra: sale el caracter, sin la barra.
        assert_eq!(
            unquote_partial_json_string(r#""a\'b""#).0,
            "a'b",
            "escape desconocido"
        );
        // Cerrada = completa; sin cerrar = en vuelo.
        let (_, incompleta) = unquote_partial_json_string(r#""lista""#);
        assert!(!incompleta, "con comilla final no está incompleta");
        assert_eq!(
            unquote_partial_json_string(r#""en vuelo"#),
            ("en vuelo".to_string(), true),
            "sin comilla final"
        );
    }

    /// TestRegexpMustFindPathClaves fija el lector de rutas del JSON en vuelo
    /// (stream_args.go:49): las tres claves que acepta y los dos descartes.
    #[test]
    fn test_regexp_must_find_path_claves() {
        for raw in [
            r#"{"path":"a.html"}"#,
            r#"{"ruta":"a.html"}"#,
            r#"{"file":"a.html"}"#,
        ] {
            assert_eq!(
                regexp_must_find_path(raw),
                Some("a.html".to_string()),
                "{raw}"
            );
        }
        // La clave sin dos puntos se descarta (stream_args.go:57).
        assert_eq!(regexp_must_find_path(r#"{"path"}"#), None, "sin dos puntos");
        // El valor sin comilla también (stream_args.go:61).
        assert_eq!(
            regexp_must_find_path(r#"{"path":x}"#),
            None,
            "valor sin comilla"
        );
        // El desescape de las barras duplicadas.
        assert_eq!(
            regexp_must_find_path(r#"{"path":"c:\\dir\\a.html"}"#),
            Some("c:\\dir\\a.html".to_string()),
            "barras escapadas"
        );
        assert_eq!(regexp_must_find_path("sin nada"), None, "sin clave");
    }
}
