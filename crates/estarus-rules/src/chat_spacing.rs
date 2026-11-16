//! Reparación conservadora d'espaciáu pa modelos que omiten espacios na
//! prosa n'español. Espejo 1:1 de `internal/estaruscore/rules/chat_spacing.go`.
//! NUNCA mutila testu sanu, rutes Windows nin nomes d'archivu.

/// Solo puntuación de fin de frase qu'abre una frase nueva (non estensiones
/// d'archivu).
#[allow(dead_code)] // paridad: cap de pegado de frases del Go
const GLUE_SENTENCE_CAP: &[(char, &[char])] = &[('!', &[])];

fn is_upper_letter(c: char) -> bool {
    c.is_uppercase()
}

fn is_latin_letter(c: char) -> bool {
    // lletres llatines con sobrenomes espublicaos + ñ
    c.is_ascii_alphabetic()
        || matches!(
            c,
            'Á' | 'É'
                | 'Í'
                | 'Ó'
                | 'Ú'
                | 'Ü'
                | 'á'
                | 'é'
                | 'í'
                | 'ó'
                | 'ú'
                | 'ü'
                | 'ñ'
                | 'Ñ'
                | '¿'
                | '¡'
        )
}

/// Reconstrúi'l testu inserting espacios nes juntes típiques.
fn apply_glue_rules(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        out.push(chars[i]);
        if i + 1 < chars.len() {
            let a = chars[i];
            let b = chars[i + 1];
            let glue = match a {
                '!' | '?' | '…' => is_latin_letter(b),
                '.' => is_upper_letter(b),
                _ => false,
            } || ((a.is_ascii_alphabetic() || is_latin_letter(a))
                && (b == '(' || b == '[' || b == '{' || b == '<'));
            if glue {
                out.push(' ');
            }
        }
        i += 1;
    }
    out
}

/// Nimeru de lletres y espacios (ensin contar el restu).
fn count_letters_spaces(s: &str) -> (usize, usize) {
    let mut letters = 0usize;
    let mut spaces = 0usize;
    for r in s.chars() {
        if r.is_whitespace() {
            spaces += 1;
        } else if r.is_alphabetic() {
            letters += 1;
        }
    }
    (letters, spaces)
}

pub fn needs_glue_repair(s: &str) -> bool {
    let (letters, spaces) = count_letters_spaces(s);
    if letters < 28 {
        return false;
    }
    (spaces as f64) < (letters as f64) * 0.08
}

pub fn looks_like_path_or_filename(s: &str) -> bool {
    if s.contains('/') || s.contains('\\') {
        return true;
    }
    if s.contains(':') && s.chars().count() >= 2 {
        if let Some(first) = s.chars().next() {
            if first.is_alphabetic() {
                return true;
            }
        }
    }
    let lower = s.to_lowercase();
    [
        ".html", ".htm", ".js", ".css", ".json", ".tsx", ".ts", ".go", ".py", ".md", ".txt",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Arregla los espacios que faltan na prosa llatina/española ensin tocar los
/// bloques de códigu cercaos, les rutes nin les frases yá sanes.
pub fn repair_assistant_spacing(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    if s.trim().is_empty() {
        return s;
    }
    // estremar en partes: [non-fence, fence, non-fence, fence, …]
    let mut parts: Vec<String> = Vec::new();
    let mut fences: Vec<String> = Vec::new();
    let mut rest = s.as_str();
    loop {
        match find_fence(rest) {
            Some((start, end)) => {
                parts.push(rest[..start].to_string());
                fences.push(rest[start..end].to_string());
                rest = &rest[end..];
            }
            None => {
                parts.push(rest.to_string());
                break;
            }
        }
    }
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        out.push_str(&repair_prose_spacing(part));
        if i < fences.len() {
            out.push_str(&fences[i]);
        }
    }
    out
}

/// Atopa la siguiente cerca ``` … ``` y devuelve'l rangu.
fn find_fence(s: &str) -> Option<(usize, usize)> {
    let open = s.find("```")?;
    let close_rel = s[open + 3..].find("```")?;
    Some((open, open + 3 + close_rel + 3))
}

fn repair_prose_spacing(s: &str) -> String {
    // Puntuación segura (nunca «index. html»).
    let mut s = apply_glue_rules(s);
    if !needs_glue_repair(&s) {
        return s;
    }
    // Solo na rama de espaciáu rotu: parte nes fronteres de mayúscula y
    // re-inventa les secuencies. La prosa sana nunca llega equí, asina que
    // identificadores como WebGL / npmInstall / ListoAntonio queden intactos.
    s = split_lower_upper(&s);
    let mut out = String::new();
    let mut run = String::new();
    for r in s.chars() {
        if r.is_alphabetic() {
            run.push(r);
            continue;
        }
        flush_run(&mut out, &mut run);
        out.push(r);
    }
    flush_run(&mut out, &mut run);
    out
}

fn flush_run(out: &mut String, run: &mut String) {
    if run.is_empty() {
        return;
    }
    let raw = std::mem::take(run);
    if raw.chars().count() >= 8 && !looks_like_path_or_filename(&raw) {
        out.push_str(&split_glued_latin_run(&raw));
    } else {
        out.push_str(&raw);
    }
}

fn split_lower_upper(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        out.push(*c);
        if i + 1 < chars.len() {
            let a = chars[i];
            let b = chars[i + 1];
            if (a.is_ascii_lowercase() || matches!(a, 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ü' | 'ñ'))
                && is_upper_letter(b)
            {
                out.push(' ');
            }
        }
    }
    out
}

/// Lléxicu español pa segmentar secuencies pegaes. NUNCA se permiten
/// divisiones d'una sola lletra («o» estrociaba Listo/Antonio/disco), salvu
/// «y».
fn spanish_glue_lexicon() -> Vec<String> {
    const WORDS: &[&str] = &[
        "expandiendo",
        "esqueleto",
        "mínimamente",
        "minimo",
        "mínimo",
        "archivo",
        "carpeta",
        "escena",
        "voxel",
        "html",
        "javascript",
        "después",
        "despues",
        "entonces",
        "también",
        "tambien",
        "ahora",
        "luego",
        "primero",
        "segundo",
        "empezar",
        "empiezo",
        "empezaré",
        "crearé",
        "creare",
        "crear",
        "creado",
        "creando",
        "escrito",
        "escribo",
        "añadir",
        "añadiré",
        "añadire",
        "vacía",
        "vacia",
        "lleno",
        "lista",
        "listar",
        "abrir",
        "abro",
        "usando",
        "usar",
        "marcador",
        "único",
        "unico",
        "pequeño",
        "pequeno",
        "grande",
        "contenido",
        "proyecto",
        "herramienta",
        "llamada",
        "respuesta",
        "continuar",
        "continuo",
        "continuo",
        "siguiente",
        "anterior",
        "pagoda",
        "jardín",
        "jardin",
        "cerezo",
        "música",
        "musica",
        "generar",
        "generaré",
        "generare",
        "voy",
        "está",
        "principal",
        "renderer",
        "sistema",
        "cámaras",
        "camara",
        "cámara",
        "render",
        "instanced",
        "meshes",
        "mesh",
        "instance",
        "color",
        "colores",
        "script",
        "scripts",
        "función",
        "funcion",
        "funciones",
        "variable",
        "variables",
        "objeto",
        "objetos",
        "geometría",
        "geometria",
        "material",
        "luces",
        "luz",
        "sombra",
        "sombras",
        "animación",
        "animacion",
        "audio",
        "sonido",
        "para",
        "por",
        "con",
        "sin",
        "sobre",
        "entre",
        "desde",
        "hasta",
        "hacia",
        "según",
        "como",
        "cuando",
        "donde",
        "porque",
        "aunque",
        "mientras",
        "antes",
        "que",
        "qué",
        "quien",
        "cual",
        "cuales",
        "una",
        "unos",
        "unas",
        "los",
        "las",
        "del",
        "el",
        "la",
        "un",
        "de",
        "en",
        "se",
        "su",
        "sus",
        "lo",
        "le",
        "les",
        "me",
        "te",
        "nos",
        "ya",
        "sí",
        "si",
        "no",
        "más",
        "mas",
        "muy",
        "tan",
        "todo",
        "toda",
        "todos",
        "todas",
        "otro",
        "otra",
        "otros",
        "otras",
        "este",
        "esta",
        "esto",
        "estos",
        "estas",
        "ese",
        "esa",
        "aquel",
        "aquella",
        "hay",
        "ser",
        "son",
        "fue",
        "era",
        "es",
        "soy",
        "hacer",
        "hago",
        "hecho",
        "tiene",
        "tengo",
        "puede",
        "puedo",
        "debe",
        "debo",
        "quiere",
        "quiero",
        "dice",
        "digo",
        "ver",
        "veo",
        "dar",
        "doy",
        "ir",
        "va",
        "vamos",
        "ven",
        "aquí",
        "aqui",
        "allí",
        "alli",
        "ahí",
        "ahi",
        "bien",
        "mal",
        "nuevo",
        "nueva",
        "corto",
        "corta",
        "largo",
        "larga",
        "final",
        "inicio",
        "código",
        "codigo",
        "style",
        "body",
        "head",
        "canvas",
        "three",
        "webgl",
        "threejs",
        "luego",
        "y",
    ];
    let mut seen: Vec<String> = Vec::new();
    for w in WORDS {
        let w = w.trim().to_lowercase();
        if w.chars().count() < 2 && w != "y" {
            continue;
        }
        if w.is_empty() || seen.contains(&w) {
            continue;
        }
        seen.push(w);
    }
    seen.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    seen
}

pub fn split_glued_latin_run(run: &str) -> String {
    if run.chars().count() < 8 {
        return run.to_string();
    }
    let lexicon = spanish_glue_lexicon();
    let lower = run.to_lowercase();
    let lb: Vec<char> = lower.chars().collect();
    let rb: Vec<char> = run.chars().collect();
    struct Piece {
        start: usize,
        end: usize,
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut i = 0usize;
    while i < lb.len() {
        let mut best_end: i64 = -1;
        for word in &lexicon {
            let wc: Vec<char> = word.chars().collect();
            if !starts_with_chars(&lb, i, &wc) {
                continue;
            }
            let end = i + wc.len();
            if end >= lb.len() || fully_segmentable_from(&lb, end, &lexicon) {
                best_end = end as i64;
                break;
            }
        }
        if best_end > i as i64 {
            pieces.push(Piece {
                start: i,
                end: best_end as usize,
            });
            i = best_end as usize;
            continue;
        }
        if pieces.is_empty() {
            pieces.push(Piece {
                start: i,
                end: i + 1,
            });
        } else {
            pieces.last_mut().unwrap().end = i + 1;
        }
        i += 1;
    }
    if pieces.len() <= 1 {
        return run.to_string();
    }
    pieces
        .iter()
        .map(|p| rb[p.start..p.end].iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

fn starts_with_chars(hay: &[char], at: usize, word: &[char]) -> bool {
    if at + word.len() > hay.len() {
        return false;
    }
    hay[at..at + word.len()] == *word
}

/// Busca DFS con memoria: ¿puede segmentase dafechu `s[at..]` col llexicón?
fn fully_segmentable_from(s: &[char], at: usize, lexicon: &[String]) -> bool {
    if at == s.len() {
        return true;
    }
    let mut dead: Vec<bool> = vec![false; s.len() + 1];
    // pila de (índiz, próximu índiz del llexicón)
    let mut stack: Vec<(usize, usize)> = vec![(at, 0)];
    while !stack.is_empty() {
        let (i, next) = stack.last_mut().unwrap();
        let i = *i;
        let mut next = *next;
        if i == s.len() {
            return true;
        }
        if dead[i] {
            stack.pop();
            continue;
        }
        let mut advanced = false;
        while next < lexicon.len() {
            let wc: Vec<char> = lexicon[next].chars().collect();
            next += 1;
            if starts_with_chars(s, i, &wc) {
                let ni = i + wc.len();
                // actualizar next del frame actual
                stack.last_mut().unwrap().1 = next;
                stack.push((ni, 0));
                advanced = true;
                break;
            }
        }
        if !advanced {
            dead[i] = true;
            stack.pop();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Espejo del envoltorio Go `FullySegmentable` (chat_spacing.go:206): DFS
    /// con memoria sobre todo el run desde el índice 0.
    fn fully_segmentable(s: &str) -> bool {
        let chars: Vec<char> = s.chars().collect();
        fully_segmentable_from(&chars, 0, &spanish_glue_lexicon())
    }

    // TestNeedsGlueRepairRamas fija las cuatro ramas del detector de prosa
    // pegada (chat_spacing.go:70): texto corto, umbral exacto de 28 letras,
    // prosa sana con espacios y los dígitos, que no suman ni como letras ni
    // como espacios.
    #[test]
    fn test_needs_glue_repair_ramas() {
        assert!(!needs_glue_repair(""), "vacío no necesita reparación");
        // 27 letras: por debajo del umbral, aunque no haya ni un espacio.
        assert!(
            !needs_glue_repair(&"a".repeat(27)),
            "27 letras no alcanzan el umbral"
        );
        // 28 letras sin espacios: rama de densidad (spaces < letters*0.08).
        assert!(
            needs_glue_repair(&"a".repeat(28)),
            "28 letras pegadas sí necesitan reparación"
        );
        // Prosa sana: la proporción de espacios supera el 8%.
        let sano = "Este es el resultado final de la prueba con espacios";
        assert!(
            !needs_glue_repair(sano),
            "prosa sana no debe repararse: {sano:?}"
        );
        // Los dígitos y la puntuación no cuentan: 27 letras + 20 dígitos sigue abajo.
        assert!(
            !needs_glue_repair(&format!("{}12345678901234567890", "a".repeat(27))),
            "los dígitos no suman letras ni espacios"
        );
    }

    // TestLooksLikePathOrFilenameRamas cubre los tres recognitores de ruta
    // (chat_spacing.go:86): barras, unidad con dos puntos y lista de
    // extensiones (con la letra inicial no alfabética fuera y las mayúsculas
    // plegadas).
    #[test]
    fn test_looks_like_path_or_filename_ramas() {
        let casos = [
            ("docs/a", true),     // barra
            ("C:\\ws\\a", true),  // contra-barra
            ("C:", true),         // unidad: letra + dos puntos
            ("index.html", true), // extensión
            ("INDEX.HTML", true), // extensión en mayúsculas se pliega
            ("notas.txt", true),  // txt de compañía
            ("hola", false),      // palabra suelta
            ("1:", false),        // dos puntos con inicial no alfabética
            ("html", false),      // la extensión sin punto no cuenta
        ];
        for (input, want) in casos {
            assert_eq!(
                looks_like_path_or_filename(input),
                want,
                "looks_like_path_or_filename({input:?}), quería {want}"
            );
        }
    }

    // TestRepairAssistantSpacingFenceYCRLF fija los tres contratos del
    // envoltorio (chat_spacing.go:104): el CRLF normalizado a LF, el fence de
    // código intacto y los dos caminos del vacío.
    #[test]
    fn test_repair_assistant_spacing_fence_y_crlf() {
        // CRLF → LF en la primera pasada.
        let got = repair_assistant_spacing("Uno.\r\nDos.");
        assert!(!got.contains('\r'), "quedó CR en {got:?}");
        assert!(got.contains("Uno.\nDos."), "LF no conservado: {got:?}");

        // El fence viaja tal cual; la prosa de alrededor se pega por su cuenta.
        let fence_in = "Mira:\n```html\n<body>Voycrear</body>\n```\nListo.";
        let fence_out = repair_assistant_spacing(fence_in);
        assert!(
            fence_out.contains("```html\n<body>Voycrear</body>\n```"),
            "fence mutado: {fence_out:?}"
        );
        assert!(
            fence_out.starts_with("Mira:\n"),
            "prosa previa desplazada: {fence_out:?}"
        );

        // Vacío y solo-espacios: salida idéntica, sin normalizar.
        assert_eq!(repair_assistant_spacing(""), "", "vacío");
        assert_eq!(repair_assistant_spacing("   "), "   ", "solo espacios");
    }

    // TestRepairProseSpacingPuntuacion fija las tres sustituciones seguras de
    // puntuación (chat_spacing.go:123-125) y que la rama corta (menos de 28
    // letras) NO parte los camelCase ni las extensiones.
    #[test]
    fn test_repair_prose_spacing_puntuacion() {
        // `!` `?` `…` + mayúscula, y `.` + mayúscula.
        let got = repair_prose_spacing("¡Hola!Esto está.Bien");
        assert_eq!(got, "¡Hola! Esto está. Bien", "puntuación pegada: {got:?}");
        // Letra + paréntesis/llave/corchete abierto.
        let got = repair_prose_spacing("voxel(instanced) meshes{a}");
        assert_eq!(
            got, "voxel (instanced) meshes {a}",
            "letra+paréntesis: {got:?}"
        );
        // Rama corta (needs_glue_repair=false): solo las sustituciones de
        // puntuación. El punto de «index.html» va seguido de minúscula → no
        // cuenta; y la frontera de caja «lEs» NO se parte fuera de la rama densa.
        let corto = "index.htmlEs WebGL";
        let got = repair_prose_spacing(corto);
        assert_eq!(got, corto, "rama corta debe dejarlo intacto: {got:?}");
        // Con el punto delante de una mayúscula, sí entra el espacio.
        let got = repair_prose_spacing("index.html.Escriboahora");
        assert_eq!(got, "index.html. Escriboahora", "punto+mayúscula: {got:?}");
        // Los puntos de «Uno. Dos. Tres» no se tocan si ya vienen con espacio.
        let got = repair_prose_spacing("Uno. Dos. Tres");
        assert_eq!(got, "Uno. Dos. Tres", "prosa sana inalterada: {got:?}");
    }

    // TestRepairProseSpacingGluedRun ejerce la rama densa completa: partición
    // por frontera de caja y segmentación por léxico sobre el texto del lazo
    // real.
    #[test]
    fn test_repair_prose_spacing_glued_run() {
        let input = "Lacarpetaestávacía.VoycrearelarchivoHTMLconlaescenavoxel.";
        assert!(needs_glue_repair(input), "el in debe ser denso");
        let got = repair_prose_spacing(input);
        for want in [
            "La carpeta está vacía",
            "Voy crear el archivo",
            "HTML con la escena voxel",
        ] {
            assert!(got.contains(want), "falta {want:?} en {got:?}");
        }
        assert!(!got.contains("Voycrear"), "run sin segmentar: {got:?}");

        // Dos no-letras seguidas: el segundo flush no tiene run pendiente (rama vacía).
        let doble = "Lacarpetaestávacía!!VoycrearelarchivoHTMLconlaescenavoxel.";
        let got = repair_prose_spacing(doble);
        assert!(
            got.contains("!!"),
            "las dos exclamaciones deben seguir juntas: {got:?}"
        );
        assert!(
            got.contains("La carpeta está vacía"),
            "run previo no segmentado: {got:?}"
        );

        // Run de menos de 8 letras entre dígitos: se devuelve crudo (sin
        // segmentar), mientras los runs largos sí pasan por el léxico.
        let cortes = "1Lacarpeta2está3vacía4voycrearelarchivo";
        let got = repair_prose_spacing(cortes);
        assert!(
            got.contains("2está3"),
            "el run corto debe quedar tal cual: {got:?}"
        );
        assert!(
            got.contains("La carpeta") && got.contains("voy crear el archivo"),
            "los runs largos deben segmentarse: {got:?}"
        );
    }

    // TestSplitGluedLatinRunRamas cubre las cuatro salidas del segmentador
    // (chat_spacing.go:159): corto, dos piezas limpias, una sola pieza y la
    // rama de prefijo sin palabra que se fusiona con la pieza anterior.
    #[test]
    fn test_split_glued_latin_run_ramas() {
        // <8 runes: devolución directa sin tocar.
        assert_eq!(split_glued_latin_run("abc"), "abc", "corto");
        // Dos palabras del léxico → dos piezas.
        assert_eq!(
            split_glued_latin_run("archivovoxel"),
            "archivo voxel",
            "dos piezas"
        );
        // Sin ninguna palabra (solo «w»): una única pieza → el run tal cual.
        assert_eq!(split_glued_latin_run("wwwwwwwww"), "wwwwwwwww", "una pieza");
        // Prefijo huérfano «xyz» + palabra: la pieza huérfana se fusiona y
        // luego entra la palabra.
        assert_eq!(
            split_glued_latin_run("xyzarchivo"),
            "xyz archivo",
            "fusión de pieza huérfana"
        );
        // Mayúsculas del original conservadas en cada pieza.
        assert_eq!(
            split_glued_latin_run("HTMLconlaescena"),
            "HTML con la escena",
            "cajas conservadas"
        );
    }

    // TestFullySegmentableRamas fija el memotizado de pila (chat_spacing.go:206):
    // el vacío, una cadena segmentable y los dos caminos de rechazo (letra
    // inicial sin palabra y palabra que muere al final).
    #[test]
    fn test_fully_segmentable_ramas() {
        assert!(fully_segmentable(""), "vacío es segmentable");
        assert!(
            fully_segmentable("archivovoxel"),
            "archivo+voxel segmentable"
        );
        assert!(
            !fully_segmentable("xyzq"),
            "sin palabra para la inicial: no segmentable"
        );
        // «archivo» sí existe pero la «x» final no arranca palabra → el dead[] corta.
        assert!(
            !fully_segmentable("archivox"),
            "sobra una x al final: no segmentable"
        );
        // Backtracking con memoria: primero cae la palabra larga («lista») y el
        // segundo camino (la → tan) reencuentra el índice ya marcado como muerto.
        assert!(
            !fully_segmentable("listan"),
            "lista+n no es segmentable (la n final muere)"
        );
        assert!(fully_segmentable("lista"), "lista sí es palabra del léxico");
        // Reencuentra un índice ya muerto: primero cae «meshes» y el camino
        // «mesh» + «es» vuelve al mismo 6 (la rama dead[] de la pila).
        assert!(
            !fully_segmentable("meshesq"),
            "mesh(es)+q no es segmentable (la q final muere)"
        );
    }
    #[test]
    fn test_split_glued_latin_run_despega() {
        assert_eq!(split_glued_latin_run("elya"), "elya");
        assert_eq!(split_glued_latin_run("elahoraya"), "el ahora ya");
        assert_eq!(split_glued_latin_run("xyzuvwqrs"), "xyzuvwqrs");
    }
}
