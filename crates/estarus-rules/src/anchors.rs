//! Anclas d'edición (cimientos de la familia Pi, hoja de ruta §5a). Espejo
//! 1:1 de `internal/estaruscore/rules/anchors.go`. El `read_file` d'edición
//! enumera bloques de llinies con un hash de verificación («Anclas:
//! L1-L40·a1b2c3d4 …») y les ferramientes d'edición acepten «anchor» pa
//! señalar un bloque ensin copiar old_string al pie de la lletra.

use std::fmt::Write as _;

/// tamañu de bloque del índiz «Anclas:».
const ANCHOR_BLOCK_LINES: usize = 40;
/// perbaxo d'esto'l volcáu ye curtiu, la copia exacta nun suele fallar y nun
/// se paga'l costu de contextu del índiz.
const ANCHOR_MIN_LINES: usize = 60;
/// acopta l'índiz (constitución §3, contextu chico).
const ANCHOR_MAX_BLOCKS: usize = 24;

/// Admite copies llixeramente descuidaes del ancla: «L41-L80·a1b2cd34»,
/// «l41-l80:AB12CD34», «L41 - L80 a1b2cd34». Sin hash nun hai ancla.
fn anchor_re_caps(s: &str) -> Option<(String, Option<String>, String)> {
    let t = s.trim();
    let rest = t
        .strip_prefix('L')
        .or_else(|| t.strip_prefix('l'))
        .unwrap_or(t);
    let rest = rest.trim_start();
    let (start_s, rest) = split_digits(rest)?;
    let rest = rest.trim_start();
    let mut end_s: Option<String> = None;
    let mut body = rest;
    if let Some(r) = rest
        .strip_prefix('-')
        .or_else(|| rest.strip_prefix('–'))
        .or_else(|| rest.strip_prefix('—'))
    {
        let r = r.trim_start();
        let r = r
            .strip_prefix('L')
            .or_else(|| r.strip_prefix('l'))
            .unwrap_or(r)
            .trim_start();
        let (e, r2) = split_digits(r)?;
        end_s = Some(e);
        body = r2.trim_start();
    }
    let body =
        body.trim_start_matches(|c: char| matches!(c, '·' | '•' | ':' | '|') || c.is_whitespace());
    let body = body.trim_end();
    if body.is_empty() || !is_hex(body) || body.len() < 6 || body.len() > 32 {
        return None;
    }
    Some((start_s, end_s, body.to_string()))
}

fn split_digits(s: &str) -> Option<(String, &str)> {
    let n = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if n == 0 {
        return None;
    }
    Some((s[..n].to_string(), &s[n..]))
}

fn is_hex(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || (b'A'..=b'F').contains(&b))
}

/// Señala un rangu de llinies (1-indexáu, estremos incluyíos) col hash de
/// verificación del segmentu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub start: i32,
    pub end: i32,
    pub hash: String,
}

/// Formatea el ancla tal como la copia el modelu.
pub fn anchor_string(a: &Anchor) -> String {
    if a.start == a.end {
        format!("L{}·{}", a.start, a.hash)
    } else {
        format!("L{}-L{}·{}", a.start, a.end, a.hash)
    }
}

/// Lle el ancla que manda'l modelu.
pub fn parse_anchor(s: &str) -> Option<Anchor> {
    let (start_s, end_s, hash) = anchor_re_caps(s)?;
    let start: i32 = start_s.parse().ok()?;
    if start < 1 {
        return None;
    }
    let mut end = start;
    if let Some(es) = end_s {
        end = es.parse().ok()?;
        if end < start {
            return None;
        }
    }
    Some(Anchor {
        start,
        end,
        hash: hash.to_lowercase(),
    })
}

/// Deixa'l testu en LF y ensin BOM, la forma na que'l motor cuenta llinies.
fn anchor_normalize_lf(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

/// Devuelve les llinies [start,end] (1-indexaes, estremos incluyíos) tal cual
/// tán nel archivu (solo normalizaes a LF).
pub fn line_segment(text: &str, start: i32, end: i32) -> Option<String> {
    if start < 1 || end < start {
        return None;
    }
    let normalized = anchor_normalize_lf(text);
    let lines: Vec<&str> = normalized.split('\n').collect();
    let (start, end) = (start as usize, end as usize);
    if start > lines.len() || end > lines.len() {
        return None;
    }
    Some(lines[start - 1..end].join("\n"))
}

/// Verificador del bloque: FNV-32a en 8 díxitos hex sobre la forma canónica
/// (LF y ensin espacios al final de cada llinia).
pub fn segment_hash(seg: &str) -> String {
    let lines: Vec<String> = anchor_normalize_lf(seg)
        .split('\n')
        .map(|l| l.trim_end_matches([' ', '\t']).to_string())
        .collect();
    let joined = lines.join("\n");
    let mut h: u32 = 0x811c_9dc5;
    for b in joined.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    let mut out = String::new();
    write!(&mut out, "{h:08x}").unwrap();
    out
}

/// Valida'l ancla contra'l testu actual del discu: el rangu debe esistir y el
/// hash debe coincidir. Devuelve el segmentu exactu.
pub fn resolve_anchor(text: &str, anchor: &str) -> Option<(i32, i32, String)> {
    let a = parse_anchor(anchor)?;
    let seg = line_segment(text, a.start, a.end)?;
    if segment_hash(&seg) != a.hash {
        return None;
    }
    Some((a.start, a.end, seg))
}

/// Parte'l testu en bloques de `ANCHOR_BLOCK_LINES` llinies col so hash. Si
/// l'índiz nun cabe enteru devuelve `None`: meyor sin anclas que anclas a
/// medies.
pub fn anchor_blocks(text: &str) -> Option<Vec<Anchor>> {
    let normalized = anchor_normalize_lf(text);
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.len() <= ANCHOR_MIN_LINES {
        return None;
    }
    if lines.len().div_ceil(ANCHOR_BLOCK_LINES) > ANCHOR_MAX_BLOCKS {
        return None;
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < lines.len() {
        let mut end = start + ANCHOR_BLOCK_LINES;
        if end > lines.len() {
            end = lines.len();
        }
        let seg = lines[start..end].join("\n");
        out.push(Anchor {
            start: (start + 1) as i32,
            end: end as i32,
            hash: segment_hash(&seg),
        });
        start = end;
    }
    Some(out)
}

/// La llinia «Anclas: …» que'l `read_file` d'edición amiesta al volcáu cuando
/// l'archivu ye llargu ("" n'archivos curtios o truncados).
pub fn anchors_hint(text: &str) -> String {
    match anchor_blocks(text) {
        None => String::new(),
        Some(blocks) => {
            let parts: Vec<String> = blocks.iter().map(anchor_string).collect();
            format!("\nAnclas: {}", parts.join(" · "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_anchor_anclas() {
        let cases: Vec<(&str, Option<Anchor>)> = vec![
            (
                "L1-L40·a1b2c3d4",
                Some(Anchor {
                    start: 1,
                    end: 40,
                    hash: "a1b2c3d4".to_string(),
                }),
            ),
            (
                "L41-L80:9F2C1A0B",
                Some(Anchor {
                    start: 41,
                    end: 80,
                    hash: "9f2c1a0b".to_string(),
                }),
            ),
            (
                "L12·deadbeef",
                Some(Anchor {
                    start: 12,
                    end: 12,
                    hash: "deadbeef".to_string(),
                }),
            ),
            (
                "l41 - l80 ab12cd34",
                Some(Anchor {
                    start: 41,
                    end: 80,
                    hash: "ab12cd34".to_string(),
                }),
            ),
            (
                "41-80·ab12cd34",
                Some(Anchor {
                    start: 41,
                    end: 80,
                    hash: "ab12cd34".to_string(),
                }),
            ),
            // Sin hash no hay ancla: las líneas solas no acreditan el contenido.
            ("L12", None),
            ("L12-L14", None),
            ("", None),
            ("L0-L40·a1b2c3d4", None),
            ("L40-L12·a1b2c3d4", None),
            ("L12-L14·xyz", None),
            ("bloque 41", None),
            ("L41-L80·a1b2c3d4 sobra", None),
        ];
        for (input, want) in cases {
            let got = parse_anchor(input);
            assert_eq!(
                got.is_some(),
                want.is_some(),
                "ParseAnchor({input}) ok={}, want {}",
                got.is_some(),
                want.is_some()
            );
            if let Some(w) = want {
                assert_eq!(
                    got,
                    Some(w.clone()),
                    "ParseAnchor({input}) = {:?}, want {:?}",
                    got,
                    w
                );
            }
        }
    }

    #[test]
    fn test_segment_hash_estable() {
        let a = segment_hash("línea 1\nlínea 2\n");
        let b = segment_hash("línea 1\r\nlínea 2   \n");
        assert_eq!(
            a, b,
            "CRLF y espacios finales deben dar el mismo hash: {a} vs {b}"
        );
        assert_eq!(a.len(), 8, "hash debe ser 8 hex, got {a}");
        assert_ne!(
            a,
            segment_hash("línea 1\nlínea DOS\n"),
            "contenido distinto debe dar hash distinto"
        );
    }

    #[test]
    fn test_line_segment_rango() {
        let texto = "uno\ndos\ntres\ncuatro";
        let seg = line_segment(texto, 2, 3);
        assert_eq!(seg, Some("dos\ntres".to_string()), "bloque 2-3");
        let seg = line_segment(texto, 4, 4);
        assert_eq!(seg, Some("cuatro".to_string()), "línea única");
        assert!(
            line_segment(texto, 3, 9).is_none(),
            "rango que se sale no debe resolver"
        );
        assert!(line_segment(texto, 0, 2).is_none(), "línea 0 no existe");
        let seg = line_segment("\u{feff}uno\ndos", 1, 2);
        assert_eq!(seg, Some("uno\ndos".to_string()), "BOM debe ignorarse");
    }

    #[test]
    fn test_resolve_anchor_contra_disco() {
        let mut lineas: Vec<String> = Vec::with_capacity(100);
        for i in 1..=100 {
            lineas.push(format!("línea {}{}", "x".repeat(i % 7), i));
        }
        let texto = lineas.join("\n");
        let blocks =
            anchor_blocks(&texto).expect("un archivo de 100 líneas debe dar bloques de anclas");
        assert!(
            blocks[0].start == 1 && blocks[0].end == 40,
            "primer bloque debe ser L1-L40: {:?}",
            blocks[0]
        );
        for b in &blocks {
            let a = anchor_string(b);
            let got = resolve_anchor(&texto, &a);
            assert!(
                got.is_some() && !got.as_ref().unwrap().2.is_empty(),
                "el ancla {a} debe resolver contra el disco"
            );
        }
        // El archivo cambia dentro del segundo bloque: ese ancla ya no resuelve;
        // el resto del índice sigue siendo válido.
        lineas[45] = "línea 46 EDITADA".to_string();
        let texto2 = lineas.join("\n");
        assert!(
            resolve_anchor(&texto2, &anchor_string(&blocks[1])).is_none(),
            "el ancla de un bloque editado no debe resolver"
        );
        assert!(
            resolve_anchor(&texto2, &anchor_string(&blocks[0])).is_some(),
            "el ancla de un bloque intacto debe seguir resolviendo"
        );
        assert!(
            resolve_anchor(&texto, &format!("{}ff", anchor_string(&blocks[1]))).is_none(),
            "hash manipulado no debe resolver"
        );
    }

    #[test]
    fn test_anchors_hint_formato() {
        let lineas: Vec<String> = (1..=100).map(|i| format!("línea {}", i)).collect();
        let hint = anchors_hint(&lineas.join("\n"));
        assert!(
            hint.starts_with("\nAnclas: L1-L40·"),
            "hint inesperado: {hint}"
        );
        assert!(
            hint.contains("L81-L100·"),
            "el último bloque debe cubrir el final: {hint}"
        );
        for parte in hint.strip_prefix("\nAnclas: ").unwrap().split(" · ") {
            assert!(
                parse_anchor(parte).is_some(),
                "el hint debe producir anclas que el motor sepa leer: {parte}"
            );
        }
        assert_eq!(
            anchors_hint("una\ndos\ntres\n"),
            "",
            "archivo corto no debe llevar índice de anclas"
        );
        let largas: Vec<String> = (1..=1000).map(|i| format!("línea {}", i)).collect();
        assert_eq!(
            anchors_hint(&largas.join("\n")),
            "",
            "índice que no cabe entero debe omitirse"
        );
    }

    /// TestAnchorStringFormas (args_anclas_units_test.go) fija los dos
    /// formatos del ancla (anchors.go:42): la línea suelta y el rango, tal
    /// como los copia el modelo.
    #[test]
    fn test_anchor_string_formas() {
        assert_eq!(
            anchor_string(&Anchor {
                start: 41,
                end: 41,
                hash: "ab12cd34".to_string()
            }),
            "L41·ab12cd34",
            "línea suelta"
        );
        assert_eq!(
            anchor_string(&Anchor {
                start: 41,
                end: 80,
                hash: "ab12cd34".to_string()
            }),
            "L41-L80·ab12cd34",
            "rango"
        );
        // Idempotencia con el lector: lo que formatea el 42 lo lee el 50.
        for a in [
            Anchor {
                start: 1,
                end: 1,
                hash: "ffffff".to_string(),
            },
            Anchor {
                start: 7,
                end: 9,
                hash: "0a1b2c".to_string(),
            },
        ] {
            let parsed = parse_anchor(&anchor_string(&a));
            assert!(
                parsed.as_ref() == Some(&a),
                "ida y vuelta roto: {:?} -> {:?}",
                a,
                parsed
            );
        }
    }

    /// TestResolveAnchorTresCortes (infer_anclas_units_test.go) fija las tres
    /// validaciones del ancla contra el disco (anchors.go:103): el
    /// ParseAnchor, el rango inexistente y el hash.
    #[test]
    fn test_resolve_anchor_tres_cortes() {
        let texto = "línea uno\nlínea dos\nlínea tres";

        // Ancla legítima: sale el segmento exacto con sus extremos.
        let hash2 = segment_hash("línea dos");
        let got = resolve_anchor(
            texto,
            &anchor_string(&Anchor {
                start: 2,
                end: 2,
                hash: hash2.clone(),
            }),
        );
        assert_eq!(
            got,
            Some((2, 2, "línea dos".to_string())),
            "ancla legítima: {:?}",
            got
        );
        // Corte 1 (anchors.go:105): el ancla no se lee.
        assert!(
            resolve_anchor(texto, "no-es-un-ancla").is_none(),
            "sin forma de ancla no hay lectura"
        );
        // Corte 2 (anchors.go:109): el rango no existe en el texto.
        assert!(
            resolve_anchor(
                texto,
                &anchor_string(&Anchor {
                    start: 9,
                    end: 9,
                    hash: hash2
                }),
            )
            .is_none(),
            "el rango fuera del texto no puede validar"
        );
        // Corte 3 (anchors.go:112): el hash no corresponde al segmento.
        assert!(
            resolve_anchor(
                texto,
                &anchor_string(&Anchor {
                    start: 1,
                    end: 1,
                    hash: "ffffff".to_string()
                }),
            )
            .is_none(),
            "el hash desfasado debe vetarse"
        );
        // El rango multilínea con su hash completo.
        let rango = "línea uno\nlínea dos\nlínea tres";
        let got = resolve_anchor(
            texto,
            &anchor_string(&Anchor {
                start: 1,
                end: 3,
                hash: segment_hash(rango),
            }),
        );
        assert_eq!(
            got,
            Some((1, 3, rango.to_string())),
            "el rango de tres líneas: {:?}",
            got
        );
    }
}
