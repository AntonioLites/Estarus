//! Espejo 1:1 de `internal/estaruscore/rules/partial.go`.
//!
//! Marcadores de continxencia del esqueletu y hints d'edición.

pub const ESTARUS_CONTINUE_HTML: &str = "<!-- CONTINUE -->";
pub const ESTARUS_CONTINUE_CODE: &str = "/* CONTINUE */";
pub const ESTARUS_CONTINUE_LINE: &str = "// CONTINUE";
pub const ESTARUS_CONTINUE_HASH: &str = "# CONTINUE";

/// CompactHintMaxChars ta duplicáu adrede dende'l paquete raíz
/// agent_compact (caltiénse equí pa que'l core `edit_hint_from_file` siga
/// autoconteníu).
pub const COMPACT_HINT_MAX_CHARS: usize = 800;

/// Recorte del hint compactu que usa `edit_hint_from_file`.
pub fn truncate_head_chars(s: &str, max: usize) -> String {
    if max < 32 || s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}…")
}

/// Escueye un marcador que'l modelu puede señalar con `edit_file`. El formatu
/// ye por llinguaxe: «/* CONTINUE */» nun .py ye sintaxis rota y el modelu
/// ignorábalu o reescribíalu (sondéu multi-0157), asina que los guiones de
/// llinia coyen «# CONTINUE» y los de bloque C-like «// CONTINUE».
pub fn continue_marker_for_path(path: &str) -> &'static str {
    let ext = match path.rfind('.') {
        Some(i) => path[i..].to_lowercase(),
        None => String::new(),
    };
    match ext.as_str() {
        ".html" | ".htm" | ".xml" | ".svg" | ".md" | ".txt" => ESTARUS_CONTINUE_HTML,
        ".py" | ".sh" | ".rb" | ".yml" | ".yaml" | ".toml" | ".r" => ESTARUS_CONTINUE_HASH,
        ".js" | ".mjs" | ".cjs" | ".ts" | ".jsx" | ".tsx" | ".go" | ".rs" | ".php" | ".kt"
        | ".swift" => ESTARUS_CONTINUE_LINE,
        _ => ESTARUS_CONTINUE_CODE,
    }
}

pub fn continue_marker_in(text: &str) -> String {
    for marker in [ESTARUS_CONTINUE_HTML, ESTARUS_CONTINUE_CODE] {
        if !marker.is_empty() && text.contains(marker) {
            return marker.to_string();
        }
    }
    // Los de llinia solo valen solos na so llinia (el regex flexible esíxelu):
    // un Contains peláu por «# CONTINUE nel títulu del comentariu» yera un
    // falsu positivu.
    if let Some(loc) = flex_re_first(text) {
        return loc.trim().to_string();
    }
    placeholder_comment_in(text)
}

/// `EstarusContinueFlexRe`: reconoce los tres formatos del marcador, incluyíos
/// los de comentariu de llinia. Implementación manual equivalente.
fn flex_re_first(text: &str) -> Option<String> {
    for line in text.split('\n') {
        let t = line.trim_end_matches('\r');
        let tt = t.trim_start_matches([' ', '\t']);
        if let Some(rest) = tt.strip_prefix("<!--") {
            let inner = rest.trim();
            let inner = inner.strip_suffix("-->").unwrap_or(inner).trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(tt.to_string());
            }
        } else if let Some(rest) = tt.strip_prefix("/*") {
            let inner = rest.trim();
            let inner = inner.strip_suffix("*/").unwrap_or(inner).trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(tt.to_string());
            }
        } else if let Some(rest) = tt.strip_prefix("//") {
            let inner = rest.trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(tt.to_string());
            }
        } else if let Some(rest) = tt.strip_prefix('#') {
            let inner = rest.trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(tt.to_string());
            }
        }
    }
    None
}

/// `htmlSkeletonPlaceholderRe` y `placeholder_comment_in` dan cabida al
/// marcador propiu del modelu: «<!-- SCRIPT -->» escritu como güecu cuando'l
/// bloque `<script>` inda nun esiste (reloj-0169, 12/10: reloj.html cerró
/// «done» col esqueletu y el güecu — nengún guarda conocía esa convención,
/// solo CONTINUE). Solo pita si'l bloque que anuncia falta: un «<!-- CSS -->»
/// nun páxina col so `<style>` ye decoración llexítima, non un trabayu a
/// medies.
pub fn placeholder_comment_in(text: &str) -> String {
    for line in text.split('\n') {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("<!--") {
            let inner = rest.trim();
            if let Some(inner) = inner.strip_suffix("-->") {
                let word = inner.trim().to_uppercase();
                let word = word.as_str();
                if matches!(
                    word,
                    "SCRIPT" | "SCRIPTS" | "CODE" | "APP" | "JS" | "CSS" | "STYLES" | "STYLE"
                ) {
                    let tag = if word == "CSS" || word == "STYLES" || word == "STYLE" {
                        "style"
                    } else {
                        "script"
                    };
                    if !text.to_lowercase().contains(&format!("<{tag}")) {
                        return t.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

pub fn text_has_continue_marker(text: &str) -> bool {
    !continue_marker_in(text).is_empty()
}

pub fn file_has_continue_marker(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    match std::fs::read_to_string(path) {
        Ok(data) => !continue_marker_in(&data).is_empty(),
        Err(_) => false,
    }
}

/// Huecu abiertu del esqueletu, con llinia y sitiu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinueSlot {
    pub marker: String,
    pub line: i32,
    /// `<style>`, `<script>` o'l documentu
    pub site: String,
}

/// Tolos güecos abiertos del testu, n'orde, con posición y el sitiu onde
/// viven. (v0.1.94 e2/e3: cada ocurrencia lleva la so posición propia; el
/// sitiu mide apertures ensin zarrar al llegar al marcador, y si les dos
/// cuelen —CSS filtráu dientro del JS— manda la etiqueta abierta más reciente,
/// la que realmente encierra'l trozu.)
pub fn locate_continue_slots(text: &str) -> Vec<ContinueSlot> {
    let mut out = Vec::new();
    let mut line = 1i32;
    let mut col = 0usize; // desplazamientu dientro de la llinia actual
                          // Iteramos calacter a calcter pa calcular llinies y sitios como'l Go.
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < bytes.len() {
        // detectar empiezu de marcador na posición i
        let rest: String = bytes[i..].iter().collect();
        let (matched, idx_line, _idx_col) = {
            let mut ml = 0usize;
            let mut mc = 0usize;
            let n = match flex_at(text, i) {
                Some(len) => {
                    ml = line as usize;
                    mc = col;
                    len
                }
                None => 0,
            };
            (n, ml, mc)
        };
        if matched > 0 {
            let marker: String = bytes[i..i + matched].iter().collect();
            let before: String = bytes[..i].iter().collect();
            let before_l = before.to_lowercase();
            let site = {
                let style_open =
                    last_index(&before_l, "<style") > last_index(&before_l, "</style>");
                let script_open =
                    last_index(&before_l, "<script") > last_index(&before_l, "</script>");
                if script_open && style_open {
                    if last_index(&before_l, "<script") > last_index(&before_l, "<style") {
                        "<script>".to_string()
                    } else {
                        "<style>".to_string()
                    }
                } else if script_open {
                    "<script>".to_string()
                } else if style_open {
                    "<style>".to_string()
                } else {
                    "documento".to_string()
                }
            };
            out.push(ContinueSlot {
                marker: marker.trim().to_string(),
                line: idx_line as i32,
                site,
            });
            // avanzar: les llinies nel bloque
            for c in &bytes[i..i + matched] {
                if *c == '\n' {
                    line += 1;
                    col = 0;
                } else {
                    col += 1;
                }
            }
            i += matched;
            continue;
        }
        if bytes[i] == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
        i += 1;
        let _ = &rest;
    }
    out
}

/// Midida del últimu índiz d'una subcadena (i indexáu de 0), -1 como non
/// atopada. Equivalente a `strings.LastIndex`.
fn last_index(hay: &str, needle: &str) -> i64 {
    match hay.rfind(needle) {
        Some(i) => i as i64,
        None => -1,
    }
}

/// Devuelve la llargor del marcador flexible na posición `i` de `text`, o 0.
fn flex_at(text: &str, i: usize) -> Option<usize> {
    let rest = &text[i..];
    let t = rest;
    // les dos variantes de bloque van cola llinia entera hasta --> o */
    if let Some(r) = t.strip_prefix("<!--") {
        if let Some(end) = r.find("-->") {
            let inner = r[..end].trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(4 + end + 3);
            }
        }
        return None;
    }
    if let Some(r) = t.strip_prefix("/*") {
        if let Some(end) = r.find("*/") {
            let inner = r[..end].trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(2 + end + 2);
            }
        }
        return None;
    }
    // llinia de comentariu: // o # fasta'l fin de llinia
    let line_end = t.find('\n').unwrap_or(t.len());
    let line = &t[..line_end];
    let ls = line.trim_end_matches('\r');
    for pre in ["//", "#"] {
        if let Some(r) = ls.strip_prefix(pre) {
            let inner = r.trim();
            let inner = inner.strip_prefix("ESTARUS_").unwrap_or(inner);
            if inner.eq_ignore_ascii_case("CONTINUE") {
                return Some(line.len() + if ls.len() < line.len() { 1 } else { 0 });
            }
        }
    }
    None
}

/// Güecos abiertos d'un testu, pa que nengún decorador del harness
/// (appendBuildFollowup y amigos) dicte «l'old_string canónigu» cuando queden
/// dellos — esa imposición ye l'ambigüedá de v2-A1.
pub fn continue_slots(text: &str) -> Vec<ContinueSlot> {
    locate_continue_slots(text)
}

/// Cuando hai más d'un güecu, «old_string DEBE ser exactamente X» ye xustamente
/// l'ambigüedá. Equí van tolos, y la orde ye esbillar por conteníu del trozu.
fn slots_hint_block(slots: &[ContinueSlot]) -> String {
    let mut b = format!(
        "Hay {} huecos abiertos: elige el que corresponda al contenido del trozo.\n",
        slots.len()
    );
    for s in slots {
        b.push_str(&format!(
            "- {} (línea {}, dentro de {})\n",
            s.marker, s.line, s.site
        ));
    }
    b.push_str("old_string = el marcador exacto del hueco que estás cosiendo (con su sintaxis de comentario), NO el primero del archivo. Si el parche no coincide, estás eligiendo el hueco equivocado.");
    b
}

pub fn edit_hint_from_file(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    let mut b = String::new();
    let slots = locate_continue_slots(&text);
    if slots.len() > 1 {
        b.push_str(&slots_hint_block(&slots));
    } else if let Some(marker) = {
        let m = continue_marker_in(&text);
        if m.is_empty() {
            None
        } else {
            Some(m)
        }
    } {
        b.push_str("old_string DEBE ser exactamente:\n");
        b.push_str(&marker);
        b.push_str("\nSiguiente apply_patch (copia el old_string al pie de la letra):\n");
        let example = serde_json::json!({
            "path": path,
            "old_string": marker,
            "new_string": format!("<div>siguiente trozo (~20 líneas)</div>\n{marker}"),
        });
        b.push_str(&example.to_string());
        b.push('\n');
    } else {
        b.push_str("Usa como old_string una línea única del final del archivo.\n");
        b.push_str("Si el read_file mostró «Anclas:», puedes editar por ancla sin copiar texto: {\"anchor\": \"L41-L80·ab12cd34\", \"new_string\": …}.\n");
    }
    let normalized = text.replace("\r\n", "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    if lines.len() > 12 {
        let n = lines.len();
        lines = lines[n - 12..].to_vec();
    }
    b.push_str("Final del archivo:\n");
    let mut tail = lines.join("\n");
    if COMPACT_HINT_MAX_CHARS > 0 {
        tail = truncate_head_chars(&tail, COMPACT_HINT_MAX_CHARS);
    }
    b.push_str(&tail);
    b.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::done::{file_looks_complete, text_looks_skeleton};
    use crate::goal::goal_missing_sibling_files;
    use crate::tests_support::temp_dir;
    use crate::types::TaskSpec;

    // ── continue_marker_line_test.go ────────────────────────────────────────
    // Sondeo multi-0157 (12/10): un encargo multi-archivo cerró «done» en 32 s
    // con solo el esqueleto Python y su `# CONTINUE` sin rellenar. El marcador
    // de comentario de línea era invisible para el regex flexible.

    #[test]
    fn test_continue_marker_hash_detected_in_text() {
        let py = "def suma(a, b):\n    return a + b\n\n# CONTINUE\n";
        assert!(
            text_has_continue_marker(py),
            "`# CONTINUE` debe reconocerse como marcador abierto"
        );
        assert_eq!(continue_marker_in(py), ESTARUS_CONTINUE_HASH);
        let js = "function a(){}\n// CONTINUE\n";
        assert!(
            text_has_continue_marker(js),
            "`// CONTINUE` debe reconocerse como marcador abierto"
        );
        assert_eq!(continue_marker_in(js), ESTARUS_CONTINUE_LINE);
    }

    #[test]
    fn test_continue_marker_line_variants() {
        for s in [
            "x\n#CONTINUE\n",
            "x\n#  CONTINUE\n",
            "x\n   # CONTINUE\n",
            "x\n// CONTINUE\n",
            "x\n# ESTARUS_CONTINUE\n",
            "x\n// ESTARUS_CONTINUE\n",
            "x\n# continue\n",
            "x\r\n# CONTINUE\r\n",
        ] {
            assert!(
                text_has_continue_marker(s),
                "no se reconoció el marcador en {s:?}"
            );
        }
    }

    #[test]
    fn test_continue_marker_line_no_false_positives() {
        // «# …» dentro de código o de un comentario normal no es un hueco diferido.
        for s in [
            "x = 1  # CONTINUE en línea: no, es comentario al final del código\n",
            "// CONTINUABLE no es marcador\n",
            "#!/usr/bin/env python\nprint(1)\n",
            "# comentario normal del archivo\n",
        ] {
            assert!(
                !text_has_continue_marker(s),
                "falso positivo de marcador en {s:?}"
            );
        }
    }

    #[test]
    fn test_continue_marker_for_path_language_aware() {
        let cases = [
            ("a.py", ESTARUS_CONTINUE_HASH),
            ("a.sh", ESTARUS_CONTINUE_HASH),
            ("a.yml", ESTARUS_CONTINUE_HASH),
            ("a.js", ESTARUS_CONTINUE_LINE),
            ("a.ts", ESTARUS_CONTINUE_LINE),
            ("a.go", ESTARUS_CONTINUE_LINE),
            ("a.html", ESTARUS_CONTINUE_HTML),
            ("a.md", ESTARUS_CONTINUE_HTML),
            ("a.c", ESTARUS_CONTINUE_CODE),
        ];
        for (path, want) in cases {
            assert_eq!(
                continue_marker_for_path(path),
                want,
                "continue_marker_for_path({path:?})"
            );
        }
    }

    #[test]
    fn test_python_skeleton_with_hash_marker_not_done() {
        let dir = temp_dir("cmline");
        let path = format!("{}\\{}", dir, "matematicas.py");
        let body = "def suma(a, b):\n    return a + b\n\n\ndef resta(a, b):\n    return a - b\n\n# CONTINUE\n";
        std::fs::write(&path, body).unwrap();
        assert!(
            file_has_continue_marker(&path),
            "esqueleto con `# CONTINUE` → debe verse el marcador en disco"
        );
        assert!(
            !file_looks_complete(&path),
            "esqueleto con `# CONTINUE` → NO puede verse completo (fallaba multi-0157)"
        );
        // Con el hueco cerrado, el archivo ya está listo: nada de falsos positivos.
        let closed = "def suma(a, b):\n    return a + b\n\n\ndef resta(a, b):\n    return a - b\n\n\ndef multiplica(a, b):\n    return a * b\n";
        std::fs::write(&path, closed).unwrap();
        assert!(
            !file_has_continue_marker(&path),
            "Python cerrado sin hueco → el marcador no debe aparecer"
        );
        assert!(
            file_looks_complete(&path),
            "Python completo sin marcador debe verse terminado"
        );
    }

    // ── segunda mitad del sondeo multi-0157: multi-archivo sin hermanos ────

    #[test]
    fn test_goal_missing_sibling_files() {
        let dir = temp_dir("gmsf1");
        let py = format!("{}\\{}", dir, "matematicas.py");
        std::fs::write(
            &py,
            "def suma(a,b): return a+b\n\ndef resta(a,b): return a-b\n\ndef multiplica(a,b): return a*b\n",
        )
        .unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "En una carpeta nueva, crea tres cosas: (1) matematicas.py con funciones suma, resta y multiplica; (2) test_matematicas.py con un test para cada función usando unittest; (3) README.md explicando cómo ejecutar los tests.".to_string(),
            ..Default::default()
        };
        let miss = goal_missing_sibling_files(&spec, &py);
        assert_eq!(miss.len(), 2, "deben faltar los dos hermanos, no {miss:?}");
        std::fs::write(
            format!("{}\\{}", dir, "test_matematicas.py"),
            "import unittest\n\nclass T(unittest.TestCase):\n    def test_suma(self):\n        pass\n",
        )
        .unwrap();
        std::fs::write(
            format!("{}\\{}", dir, "README.md"),
            "# Cómo ejecutar los tests\n\n`python -m unittest`\n",
        )
        .unwrap();
        let miss = goal_missing_sibling_files(&spec, &py);
        assert!(
            miss.is_empty(),
            "con los tres ficheros en disco no debe quedar nada: {miss:?}"
        );
    }

    #[test]
    fn test_goal_missing_sibling_files_no_false_positives() {
        let dir = temp_dir("gmsf2");
        let csv = format!("{}\\{}", dir, "mascotas.csv");
        std::fs::write(
            &csv,
            "nombre,edad\nBimba,4\nLuna,2\nCoco,7\nNube,3\nTobi,2\n",
        )
        .unwrap();
        // Un solo fichero pedido: la lista no tiene dos nombres, silencio.
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "convierte mascotas.json a mascotas.csv (cabecera, vacunado como si/no) y dime el promedio de edad".to_string(),
            ..Default::default()
        };
        let miss = goal_missing_sibling_files(&spec, &csv);
        assert!(
            miss.is_empty(),
            "conversión de un fichero no es multi-archivo: {miss:?}"
        );
        // Objetivo sin empezar: sin path escrito, ni se intenta.
        let miss = goal_missing_sibling_files(&spec, "");
        assert!(miss.is_empty(), "path vacío no es asunto: {miss:?}");
        // Ningún escrito: no hay huella «algunos sí, algunos no».
        let only_missing = TaskSpec {
            goal_mode: true,
            goal_text: "crea a.py y b.md, y explica z.txt".to_string(),
            ..Default::default()
        };
        let miss =
            goal_missing_sibling_files(&only_missing, &format!("{}\\{}", dir, "no-existe.md"));
        assert!(
            miss.is_empty(),
            "sin ninguno escrito no hay señal multi-archivo: {miss:?}"
        );
    }

    // TestGoalMissingSiblingFilesSubpaths (proj-0169, 12/10): «index.html,
    // css/estilo.css y js/app.js» cerraba «No se terminó» con las tres piezas
    // en su sitio — el token recortaba la carpeta y la guarda buscaba
    // estilo.css al lado del index, donde no vive.
    #[test]
    fn test_goal_missing_sibling_files_subpaths() {
        let dir = temp_dir("gmsf3");
        std::fs::create_dir_all(format!("{}\\css", dir)).unwrap();
        std::fs::create_dir_all(format!("{}\\js", dir)).unwrap();
        let idx = format!("{}\\{}", dir, "index.html");
        std::fs::write(&idx, "<!DOCTYPE html><html><head>hoja</head><body>portada del club de lectura tinta con historia y contenido para el umbral minimo</body><script src=js/app.js></script></html>").unwrap();
        std::fs::write(
            format!("{}\\css\\estilo.css", dir),
            "body{font:16px system-ui}",
        )
        .unwrap();
        std::fs::write(format!("{}\\js\\app.js", dir), "const d=new Date();").unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "Crea la web del club «Tinta» con tres ficheros: index.html (portada e historia), css/estilo.css (hoja enlazada) y js/app.js (script del próximo evento).".to_string(),
            ..Default::default()
        };
        let miss = goal_missing_sibling_files(&spec, &idx);
        assert!(
            miss.is_empty(),
            "con la carpeta enlazada no falta nada: {miss:?}"
        );
        std::fs::remove_file(format!("{}\\js\\app.js", dir)).unwrap();
        let miss = goal_missing_sibling_files(&spec, &idx);
        assert!(
            !miss.is_empty(),
            "con js/app.js borrado la guarda debe pitar"
        );
    }

    // site-0164: «Crea un sitio web con index.html (portada), catalogo.html (…) y
    // contacto.html (…)» — el verbo vive solo junto al primer token de la
    // enumeración y los demás no deben considerarse referencia pasiva.
    #[test]
    fn test_goal_missing_sibling_files_enumerated_list() {
        let dir = temp_dir("gmsf4");
        let idx = format!("{}\\{}", dir, "index.html");
        std::fs::write(&idx, "<html>ok</html>").unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "Crea un sitio web pequeño de la biblioteca «El Robledal» con index.html (portada), catalogo.html (tabla con 5 libros) y contacto.html (formulario). Las tres páginas enlazadas entre sí con la misma cabecera.".to_string(),
            ..Default::default()
        };
        let miss = goal_missing_sibling_files(&spec, &idx);
        assert_eq!(
            miss.len(),
            2,
            "faltan catalogo.html y contacto.html, no {miss:?}"
        );
        std::fs::write(format!("{}\\{}", dir, "catalogo.html"), "<html>ok</html>").unwrap();
        std::fs::write(format!("{}\\{}", dir, "contacto.html"), "<html>ok</html>").unwrap();
        let miss = goal_missing_sibling_files(&spec, &idx);
        assert!(
            miss.is_empty(),
            "con las tres páginas en disco no debe quedar nada: {miss:?}"
        );
    }

    // ── partial_v84_slots_test.go ───────────────────────────────────────────
    // v2-A1 (14/10/2026, v0.1.84): el esqueleto de dos huecos — «<!-‑ CONTINUE
    // -->» en el body y «/* CONTINUE */» en el script — le dictaba al modelo el
    // PRIMERO como old_string canónico. Regla: con dos o más huecos, el hint
    // lista todos (línea + sitio) y prohíbe elegir por orden.
    #[test]
    fn test_edit_hint_lists_every_continue_slot_v84() {
        let dir = temp_dir("v84a");
        let path = format!("{}\\{}", dir, "index.html");
        let skel = r#"<!DOCTYPE html>
<html><head>
<style>
.app { display:flex; }
/* CONTINUE */
</style>
</head>
<body>
<main class="app">
<!-- CONTINUE -->
</main>
<script>
(function(){
/* CONTINUE */
})();
</script>
</body></html>"#;
        std::fs::write(&path, skel).unwrap();
        let hint = edit_hint_from_file(&path);
        assert!(
            hint.contains("3 huecos abiertos"),
            "el hint debe enumerar los tres huecos, got:\n{hint}"
        );
        for want in ["<style>", "<script>", "documento", "NO el primero"] {
            assert!(
                hint.contains(want),
                "el hint debe contener {want:?}, got:\n{hint}"
            );
        }
        assert!(
            !hint.contains("DEBE ser exactamente"),
            "con varios huecos no puede imperar un único marcador canónico"
        );
    }

    // El caso de siempre: un solo hueco conserva el hint canónico exacto.
    #[test]
    fn test_edit_hint_single_slot_unchanged_v84() {
        let dir = temp_dir("v84b");
        let path = format!("{}\\{}", dir, "index.html");
        let skel = r#"<html><body><main>
<!-- CONTINUE -->
</main></body></html>"#;
        std::fs::write(&path, skel).unwrap();
        let hint = edit_hint_from_file(&path);
        assert!(
            hint.contains("old_string DEBE ser exactamente:\n<!-- CONTINUE -->"),
            "un hueco único debe mantener el hint exacto de siempre, got:\n{hint}"
        );
    }

    // ── placeholder_comment_marker_test.go ──────────────────────────────────
    // TestPlaceholderCommentMarker (reloj-0169, 12/10): el modelo dejó
    // «<!-- SCRIPT -->» como hueco cuando el bloque <script> aún no existe.
    #[test]
    fn test_placeholder_comment_marker() {
        let hollow = "<!DOCTYPE html><html><head><style>.reloj{width:440px}</style></head><body><canvas id=c></canvas>\n<!-- SCRIPT -->\n</body></html>";
        assert!(
            text_has_continue_marker(hollow),
            "<!-- SCRIPT --> solo en su línea sin bloque debe ser marcador"
        );
        // Comentario decorativo CON el bloque ya presente: silencio (no es hueco).
        let filled = "<!DOCTYPE html><html><head><style>.reloj{width:440px}</style></head><body><canvas id=c></canvas>\n<!-- SCRIPT -->\n<script>function tick(){}</script>\n</body></html>";
        assert!(
            !text_has_continue_marker(filled),
            "con el <script> ya escrito, el comentario decorativo no es hueco"
        );
        let style_hollow =
            "<html><head>\n<!-- CSS -->\n</head><body>página sin estilos todavía</body></html>";
        assert!(
            text_has_continue_marker(style_hollow),
            "<!-- CSS --> solo en su línea sin <style> también hueco"
        );
        let style_filled = "<html><head>\n<!-- CSS -->\n<style>body{margin:0}</style>\n</head><body>página legítima con separador decorativo</body></html>";
        assert!(
            !text_has_continue_marker(style_filled),
            "separador decorativo junto al <style> presente: silencio"
        );
        let plain =
            "<html><head><title>P</title></head><body><p>contenido completo</p></body></html>";
        assert!(
            !text_has_continue_marker(plain),
            "página normal sin huecos no puede pitar"
        );
        assert!(
            text_looks_skeleton(hollow),
            "el hueco propio también es esqueleto: finalizeClosedArtifact no lo puede cerrar a la fuerza"
        );
    }

    // ── v94_slots_test.go ───────────────────────────────────────────────────
    // TestV94ContinueSlotsTwins (e3/e5, v0.1.94): un esqueleto con «/* CONTINUE
    // */» en el <style> y otro idéntico en el <script> debe producir DOS huecos
    // distinguibles.
    #[test]
    fn test_v94_continue_slots_twins() {
        let skeleton = r#"<!DOCTYPE html>
<html><head>
<style>
/* CONTINUE */
</style>
</head>
<body>
<main>
<!-- CONTINUE -->
</main>
<script>
/* CONTINUE */
</script>
</body></html>
"#;
        let slots = continue_slots(skeleton);
        assert_eq!(
            slots.len(),
            3,
            "huecos={}, queremos 3: {slots:?}",
            slots.len()
        );
        // Orden de lectura: style, body-comment, script.
        assert_eq!(
            slots[0].site, "<style>",
            "hueco 0 sitio={:?}",
            slots[0].site
        );
        assert_eq!(
            slots[1].site, "documento",
            "hueco 1 sitio={:?}",
            slots[1].site
        );
        assert_eq!(
            slots[2].site, "<script>",
            "hueco 2 sitio={:?}",
            slots[2].site
        );
        // Los dos «/* CONTINUE */» gemelos ya no pueden compartir línea: es la
        // señal que el modelo usa para elegir el hueco que toca.
        assert_ne!(
            slots[0].line, slots[2].line,
            "huecos gemelos con misma línea ({}): la lista sigue sin distinguirlos",
            slots[0].line
        );
        assert_eq!(
            slots[0].marker, slots[2].marker,
            "marcadores gemelos deben ser idénticos en texto: {:?} vs {:?}",
            slots[0].marker, slots[2].marker
        );
    }

    // Un único hueco sigue reportando un solo sitio correcto (sin regresión).
    #[test]
    fn test_v94_continue_slots_single() {
        let text = "<html><head><style>\nbody { color: red; }\n/* CONTINUE */\n</style></head><body><p>hola</p></body></html>";
        let slots = continue_slots(text);
        assert!(
            slots.len() == 1 && slots[0].site == "<style>",
            "hueco único mal reportado: {slots:?}"
        );
    }
    // — runtime_types_units_test.go —

    #[test]
    fn test_truncate_head_chars_ramas() {
        assert_eq!(truncate_head_chars(&"a".repeat(50), 10), "a".repeat(50));
        assert_eq!(truncate_head_chars("corto", 40), "corto");
        let acentos = "á".repeat(40);
        assert_eq!(truncate_head_chars(&acentos, 40), acentos);
        assert_eq!(
            truncate_head_chars(&acentos, 39),
            format!("{}…", "á".repeat(39))
        );
    }
}
