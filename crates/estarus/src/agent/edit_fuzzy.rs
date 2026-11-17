//! Emparejamiento de ediciones estilo Pi/LocalStudio, port de
//! `Estarus/internal/estarus/agent_edit_fuzzy.go`: primero exacto, luego
//! fuzzy (espacios finales, comillas/guiones inteligentes, espacios
//! especiales normalizados).

use super::TextReplacement;

/// `normalizeForFuzzyMatch`: espacios finales por línea + comillas/guiones
/// y espacios unicode canónicos.
pub fn normalize_for_fuzzy_match(text: &str) -> String {
    // (Rust garantiza UTF-8 válido, así que el ToValidUTF8 de Go es un no-op.)
    let mut out = text.replace("\r\n", "\n");
    if out
        .lines()
        .any(|l| l.ends_with(|c: char| c.is_whitespace()))
    {
        let lines: Vec<String> = out
            .split('\n')
            .map(|l| l.trim_end_matches(|c: char| c.is_whitespace()).to_string())
            .collect();
        out = lines.join("\n");
    }
    out.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' => '-',
            '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2004}' | '\u{2005}' | '\u{2006}'
            | '\u{2007}' | '\u{2008}' | '\u{2009}' | '\u{200A}' | '\u{202F}' | '\u{205F}'
            | '\u{3000}' => ' ',
            c => c,
        })
        .collect()
}

/// `stripBOM`: separa el BOM UTF-8 del contenido.
pub fn strip_bom(content: &str) -> (String, &str) {
    if let Some(rest) = content.strip_prefix('\u{FEFF}') {
        return ("\u{FEFF}".to_string(), rest);
    }
    (String::new(), content)
}

/// `detectLineEnding`: CRLF si el primer salto con `\r\n` gana al primer `\n`.
pub fn detect_line_ending(content: &str) -> &'static str {
    if let Some(i) = content.find("\r\n") {
        match content.find('\n') {
            None => return "\r\n",
            Some(j) if i <= j => return "\r\n",
            _ => {}
        }
    }
    "\n"
}

/// `normalizeToLF`.
pub fn normalize_to_lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `restoreLineEndings`.
pub fn restore_line_endings(text: &str, ending: &str) -> String {
    if ending == "\r\n" {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    }
}

/// El emparejamiento encontrado (`editMatch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditMatch {
    pub index: usize,
    pub length: usize,
    pub fuzzy: bool,
}

/// `countFuzzyOccurrences`.
pub fn count_fuzzy_occurrences(content: &str, old_text: &str) -> usize {
    if old_text.is_empty() {
        return 0;
    }
    let n = content.matches(old_text).count();
    if n > 0 {
        return n;
    }
    normalize_for_fuzzy_match(content)
        .matches(&normalize_for_fuzzy_match(old_text))
        .count()
}

/// `findEditMatch`: exacto primero, fuzzy después (los índices del fuzzy son
/// sobre el texto normalizado).
pub fn find_edit_match(content: &str, old_text: &str) -> Option<EditMatch> {
    if old_text.is_empty() {
        return None;
    }
    if let Some(i) = content.find(old_text) {
        return Some(EditMatch {
            index: i,
            length: old_text.len(),
            fuzzy: false,
        });
    }
    let norm_c = normalize_for_fuzzy_match(content);
    let norm_o = normalize_for_fuzzy_match(old_text);
    let i = norm_c.find(&norm_o)?;
    Some(EditMatch {
        index: i,
        length: norm_o.len(),
        fuzzy: true,
    })
}

/// `applyPiStyleEdits`: aplica los recambios al modo LocalStudio/Pi — todos
/// contra la misma base, normalización fuzzy cuando toca, recambio en orden
/// inverso de índices.
pub fn apply_pi_style_edits(
    original: &str,
    edits: &[TextReplacement],
    replace_all: bool,
) -> Result<String, String> {
    let (bom, text) = strip_bom(original);
    let ending = detect_line_ending(text);
    let base = normalize_to_lf(text);

    if edits.len() == 1 && replace_all {
        let ed = &edits[0];
        if ed.old.is_empty() {
            return Err("old_string no puede estar vacío".to_string());
        }
        let n = count_fuzzy_occurrences(&base, &ed.old);
        if n == 0 {
            return Err(
                "no se encontró el texto a sustituir; old_string debe coincidir exactamente, incluidos espacios y saltos de línea"
                    .to_string(),
            );
        }
        let next = if base.contains(&ed.old) {
            base.replace(&ed.old, &ed.new)
        } else {
            normalize_for_fuzzy_match(&base).replace(&normalize_for_fuzzy_match(&ed.old), &ed.new)
        };
        return Ok(format!("{bom}{}", restore_line_endings(&next, ending)));
    }

    struct Planned {
        new: String,
        m: EditMatch,
    }
    let mut need_norm = false;
    let mut planned: Vec<Planned> = Vec::with_capacity(edits.len());
    for (i, ed) in edits.iter().enumerate() {
        if ed.old.is_empty() {
            return Err(format!("edits[{i}].old_string no puede estar vacío"));
        }
        let n = count_fuzzy_occurrences(&base, &ed.old);
        if n == 0 {
            return Err(format!(
                "no se encontró edits[{i}]; old_string debe coincidir exactamente, incluidos espacios y saltos de línea"
            ));
        }
        if n > 1 {
            return Err(format!(
                "edits[{i}] aparece {n} veces; old_string debe ser único"
            ));
        }
        let Some(m) = find_edit_match(&base, &ed.old) else {
            return Err(format!(
                "no se encontró edits[{i}]; old_string debe coincidir exactamente, incluidos espacios y saltos de línea"
            ));
        };
        need_norm |= m.fuzzy;
        planned.push(Planned {
            new: ed.new.clone(),
            m,
        });
    }

    let mut work = base.clone();
    if need_norm {
        work = normalize_for_fuzzy_match(&base);
        // Rematch contra el contenido normalizado para índices consistentes.
        let mut rematch: Vec<Planned> = Vec::with_capacity(planned.len());
        for (i, ed) in edits.iter().enumerate() {
            let Some(m) = find_edit_match(&work, &ed.old) else {
                return Err(format!(
                    "no se encontró edits[{i}] tras normalizar el texto"
                ));
            };
            rematch.push(Planned {
                new: ed.new.clone(),
                m,
            });
        }
        planned = rematch;
    }

    // Del final al principio para que los offsets anteriores sigan válidos.
    planned.sort_by_key(|ed| std::cmp::Reverse(ed.m.index));
    let mut next = work.clone();
    for ed in &planned {
        let m = &ed.m;
        if m.index + m.length > next.len() {
            return Err("edit range out of bounds".to_string());
        }
        next.replace_range(m.index..m.index + m.length, &ed.new);
    }
    if next == work {
        return Err("el recambio no cambió el archivo".to_string());
    }
    Ok(format!("{bom}{}", restore_line_endings(&next, ending)))
}
