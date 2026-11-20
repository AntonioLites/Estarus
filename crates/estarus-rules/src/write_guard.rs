//! Espejo 1:1 de `internal/estaruscore/rules/write_guard.go`.
//!
//! Negaciones de escritura destructiva y contadores del lazo de archivo. Las
//! cadenas aquí son las que el modelo lee como toolFail y las que deciden los
//! frenos de construcción.

use std::sync::OnceLock;

use regex::Regex;

use crate::loop_helpers::{is_file_mutating_tool, should_continue_file_build};
use crate::natives::{normalize_native_tool_name, NATIVE_TOOL_READ_FILE};
use crate::partial::{file_has_continue_marker, text_has_continue_marker};
use crate::runtime_helpers::extract_path_from_tool_content;
use crate::types::{AgentToolStep, TaskSpec};

pub fn re_scene_companion_file() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^scene\d*\.(js|ts|mjs|cjs)$").unwrap())
}

pub const MIN_BYTES_TO_PROTECT_CONTINUE_FILE: i64 = 1200;
pub const MAX_CONTINUE_FOLLOWUPS_BEFORE_STOP: usize = 16;
pub const MAX_COMPANION_JS_BEFORE_STOP: usize = 2;
pub const MAX_DISTINCT_MUTATION_PATHS: usize = 4;
pub const MAX_MUTATION_PATH_HOPS: usize = 6;

pub fn re_read_file_char_count() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\((\d+)\s+caracteres").unwrap())
}

pub const MIN_BASELINE_BYTES_FOR_REGRESSION: i64 = 8000;
pub const DESTRUCTIVE_SHRINK_RATIO: f64 = 0.45;
pub const MIN_EXISTING_BYTES_FOR_GUARD: i64 = 4096;
pub const TINY_REWRITE_MAX_BYTES: i64 = 2048;

// — Helpers de ruta locales (filepath.Clean/Base/Ext sobre rutas Windows) —

fn base(path: &str) -> String {
    let norm = path.replace('/', "\\");
    let trimmed = norm.trim_end_matches('\\');
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.rfind('\\') {
        Some(i) => trimmed[i + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

fn ext(path: &str) -> String {
    let name = base(path);
    match name.rfind('.') {
        Some(i) => name[i..].to_lowercase(),
        None => String::new(),
    }
}

fn norm_path(p: &str) -> String {
    crate::workspace::clean_path(&crate::workspace::expand_user_path(p)).to_lowercase()
}

// LargestReadSizeForPath returns the biggest on-disk size hint seen in read_file
// results for path during this turn (from "Contenido … (NNNN caracteres)").
pub fn largest_read_size_for_path(steps: &[AgentToolStep], path: &str) -> i64 {
    let want = norm_path(path);
    if want.is_empty() {
        return 0;
    }
    let mut max = 0i64;
    for step in steps {
        if normalize_native_tool_name(&step.name) != NATIVE_TOOL_READ_FILE {
            continue;
        }
        let c = step.content.trim().to_string();
        if c.is_empty() || c.starts_with("Error:") {
            continue;
        }
        if !c.starts_with("Contenido ") && !c.starts_with("Contenido completo") {
            continue;
        }
        let step_path = extract_path_from_tool_content(&step.content);
        if step_path.is_empty() {
            continue;
        }
        if norm_path(&step_path) != want {
            continue;
        }
        let n = parse_read_file_size_hint(&step.content);
        if n > max {
            max = n;
        }
    }
    if max > 0 {
        return max;
    }
    if let Ok(info) = std::fs::metadata(path) {
        if !info.is_dir() {
            return info.len() as i64;
        }
    }
    0
}

pub fn parse_read_file_size_hint(content: &str) -> i64 {
    let caps = match re_read_file_char_count().captures(content) {
        Some(c) => c,
        None => return 0,
    };
    let n: i64 = match caps.get(1).and_then(|m| m.as_str().parse().ok()) {
        Some(n) => n,
        None => return 0,
    };
    if n <= 0 {
        return 0;
    }
    n
}

pub fn existing_file_bytes(path: &str) -> i64 {
    match std::fs::metadata(path) {
        Ok(info) if !info.is_dir() => info.len() as i64,
        _ => 0,
    }
}

// RefuseDestructiveOverwrite blocks write_file when it would replace a large
// existing file with a much smaller body (typical agent regression).
pub fn refuse_destructive_overwrite(
    path: &str,
    new_content: &str,
    spec: &TaskSpec,
    created_this_turn: bool,
) -> String {
    let path = path.trim();
    if path.is_empty() || created_this_turn {
        return String::new();
    }
    let existing = existing_file_bytes(path);
    if existing < MIN_EXISTING_BYTES_FOR_GUARD {
        return String::new();
    }
    let new_size = new_content.chars().count() as i64;
    if new_size >= existing {
        return String::new();
    }
    let extension = ext(path);
    let is_html = extension == ".html" || extension == ".htm";
    let strict = spec.is_file_task() || spec.mutation_expected;
    if !strict && !is_html {
        return String::new();
    }
    let threshold = (existing as f64 * DESTRUCTIVE_SHRINK_RATIO) as i64;
    if new_size > threshold && !(existing > 20000 && new_size < TINY_REWRITE_MAX_BYTES) {
        return String::new();
    }
    format!(
        "Prohibido sobrescribir {}: el archivo existente tiene {} bytes y la escritura nueva solo {}. Usa apply_patch o edit_file para cambios parciales; no reemplaces todo el archivo.",
        base(path),
        existing,
        new_size
    )
}

pub fn prompt_wants_single_html_file(spec: &TaskSpec) -> bool {
    let p = spec.display_prompt().to_lowercase();
    if p.is_empty() {
        return false;
    }
    if p.contains("varios archivos")
        || p.contains("multi archivo")
        || p.contains("módulo")
        || p.contains("modulo")
    {
        return false;
    }
    for marker in [
        "un solo archivo",
        "un único archivo",
        "un unico archivo",
        "todo en un",
        "pegar todo",
        "un html",
        "único html",
        "unico html",
    ] {
        if p.contains(marker) {
            return true;
        }
    }
    false
}

pub fn looks_like_scene_companion_path(path: &str) -> bool {
    re_scene_companion_file().is_match(&base(path))
}

pub fn new_content_looks_finished(path: &str, new_content: &str) -> bool {
    let body = new_content.trim();
    if body.is_empty() || text_has_continue_marker(body) {
        return false;
    }
    let lower = body.to_lowercase();
    if lower.contains("[truncated_by_max_tokens]") {
        return false;
    }
    let htmlish = crate::task_spec::looks_like_html_path(path)
        || lower.contains("<html")
        || lower.contains("<!doctype");
    if htmlish {
        return lower.contains("<html") && lower.contains("</html>") && body.chars().count() >= 40;
    }
    body.chars().count() >= 80 && !body.trim().ends_with('{')
}

// RefuseContinueFileRewrite blocks write_file that would wipe a file already
// growing via CONTINUE (created-this-turn included — that was the voxel loop).
pub fn refuse_continue_file_rewrite(path: &str, new_content: &str) -> String {
    let path = path.trim();
    if path.is_empty() || !file_has_continue_marker(path) {
        return String::new();
    }
    let existing = existing_file_bytes(path);
    if existing < MIN_BYTES_TO_PROTECT_CONTINUE_FILE {
        return String::new();
    }
    if new_content_looks_finished(path, new_content)
        && new_content.chars().count() as i64 >= existing
    {
        return String::new();
    }
    format!(
        "Prohibido write_file sobre {}: ya está a medio construir con marcador CONTINUE ({} bytes). Llama apply_patch sustituyendo SOLO el marcador. No reescribas el archivo entero.",
        base(path),
        existing
    )
}

pub fn refuse_fragmented_companion_write(path: &str, spec: &TaskSpec) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let base_name = base(path);
    let extension = ext(path);
    let scene = looks_like_scene_companion_path(path);
    let single = prompt_wants_single_html_file(spec);
    if !scene && !single {
        return String::new();
    }
    if !scene
        && extension != ".js"
        && extension != ".css"
        && extension != ".ts"
        && extension != ".mjs"
    {
        return String::new();
    }
    let mut target = spec.target_file.trim().to_string();
    if target.is_empty() {
        target = "index.html".to_string();
    }
    format!(
        "Prohibido crear {}: el objetivo es un único archivo HTML. Inserta el código en {} con apply_patch (marcador CONTINUE). No abras scene.js ni scene2.js.",
        base_name,
        base(&target)
    )
}

pub fn is_file_build_policy_refuse(content: &str) -> bool {
    let c = content.to_lowercase();
    c.contains("prohibido crear ")
        || c.contains("prohibido write_file sobre")
        || c.contains("prohibido sobrescribir")
}

// samePath dice si dos rutas señalan el mismo archivo, comparando tras
// limpiar separadores y mayúsculas (Windows).
fn same_path(a: &str, b: &str) -> bool {
    norm_path(a) == norm_path(b)
}

pub fn unique_mutation_paths(steps: &[AgentToolStep]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for step in steps {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let p = extract_path_from_tool_content(&step.content);
        if p.is_empty() {
            continue;
        }
        let key = norm_path(&p);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(p);
    }
    out
}

pub fn companion_js_mutation_count(steps: &[AgentToolStep]) -> usize {
    let mut n = 0;
    for p in unique_mutation_paths(steps) {
        if looks_like_scene_companion_path(&p) || ext(&p).eq_ignore_ascii_case(".js") {
            let name = base(&p).to_lowercase();
            if name.starts_with("scene") || name.contains("scene") {
                n += 1;
            }
        }
    }
    n
}

pub fn continue_followup_count(steps: &[AgentToolStep]) -> usize {
    let mut n = 0;
    for step in steps {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let lower = step.content.to_lowercase();
        if step.content.contains("INCOMPLETO")
            || lower.contains("escritura parcial")
            || lower.contains("parche parcial")
        {
            n += 1;
        }
    }
    n
}

pub fn mutation_path_hop_count(steps: &[AgentToolStep]) -> usize {
    let mut last = String::new();
    let mut hops = 0;
    for step in steps {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let p = extract_path_from_tool_content(&step.content);
        if p.is_empty() {
            continue;
        }
        let key = norm_path(&p);
        if !last.is_empty() && last != key {
            hops += 1;
        }
        last = key;
    }
    hops
}

pub fn file_build_runaway_reason(spec: &TaskSpec, steps: &[AgentToolStep]) -> String {
    if companion_js_mutation_count(steps) >= MAX_COMPANION_JS_BEFORE_STOP {
        return "El agente fragmentaba el trabajo en varios .js (scene.js, scene2.js…) en vez de un solo HTML. Pare el bucle.".to_string();
    }
    let paths = unique_mutation_paths(steps);
    if prompt_wants_single_html_file(spec) && paths.len() >= MAX_DISTINCT_MUTATION_PATHS {
        return "Demasiados archivos distintos en un turno que pedía un único HTML. Pare el bucle."
            .to_string();
    }
    if mutation_path_hop_count(steps) >= MAX_MUTATION_PATH_HOPS && should_continue_file_build(steps)
    {
        return "El trabajo saltaba de archivo en archivo sin cerrar ninguno. Pare para no quedarme en bucle.".to_string();
    }
    if continue_followup_count(steps) >= MAX_CONTINUE_FOLLOWUPS_BEFORE_STOP {
        return "Demasiados parches CONTINUE sin cerrar el archivo. Pare para no generar código infinito.".to_string();
    }
    let mut refuses = 0;
    for step in steps {
        if is_file_mutating_tool(&step.name) && is_file_build_policy_refuse(&step.content) {
            refuses += 1;
        }
    }
    if refuses >= 3 {
        return "Se rechazaron varias escrituras fragmentadas. Pare: consolida en un solo HTML."
            .to_string();
    }
    String::new()
}

pub fn file_regressed(path: &str, steps: &[AgentToolStep]) -> bool {
    !file_regressed_reason(path, steps).is_empty()
}

pub fn file_regressed_reason(path: &str, steps: &[AgentToolStep]) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let mut baseline = largest_read_size_for_path(steps, path);
    if baseline < MIN_BASELINE_BYTES_FOR_REGRESSION {
        baseline = existing_file_bytes_from_steps(steps, path);
    }
    if baseline < MIN_BASELINE_BYTES_FOR_REGRESSION {
        return String::new();
    }
    let current = existing_file_bytes(path);
    if current == 0 {
        return "El archivo objetivo ya no existe o no se pudo leer.".to_string();
    }
    if current >= (baseline as f64 * DESTRUCTIVE_SHRINK_RATIO) as i64 {
        return String::new();
    }
    format!(
        "El archivo quedó demasiado pequeño ({} bytes; antes ~{}). Probable sobrescritura destructiva.",
        current, baseline
    )
}

pub fn existing_file_bytes_from_steps(steps: &[AgentToolStep], path: &str) -> i64 {
    // Before any mutation, the largest successful read is our baseline.
    largest_read_size_for_path(steps, path)
}

pub fn task_aware_user_summary(spec: &TaskSpec, steps: &[AgentToolStep], path: &str) -> String {
    let reason = file_regressed_reason(path, steps);
    if !reason.is_empty() {
        return format!(
            "No he podido completar la tarea: {reason} Si Estarus guardó una copia, usa «Deshacer cambios» en ese archivo."
        );
    }
    if spec.is_file_task()
        && spec.mutation_expected
        && !crate::turn_intent::steps_contain_successful_file_mutation(steps)
    {
        if crate::fs_helpers::steps_already_have_successful_read(steps) {
            return "He leído el archivo pero no he aplicado cambios en disco. Envía «continúa» para que siga editando.".to_string();
        }
        return "No he podido modificar el archivo todavía.".to_string();
    }
    if !path.is_empty() && spec.is_file_task() {
        let reason = crate::salvage::incomplete_mutation_reason(spec, steps);
        if !reason.is_empty() {
            return reason;
        }
        if crate::turn_intent::steps_contain_successful_file_mutation(steps) {
            let (added, removed) = crate::salvage::net_mutation_stats(steps);
            let mutated = unique_mutation_paths(steps);
            // El cierre debe nombrar lo que se tocó, no lo que se resolvió
            // como objetivo: el objetivo puede venir pegado de haber LEÍDO
            // el archivo (ResolveTargetFile) y, si la escritura fue en otro
            // sitio, «Cambios aplicados en index.js» afirmaría algo falso
            // (sondeo «inspeccion-0153»: se escribió en __analysis_note.md y
            // se cerró nombrando index.js).
            let mut head = base(path);
            if !mutated.is_empty() && !same_path(path, &mutated[0]) {
                head = base(&mutated[0]);
            }
            let mut b = String::new();
            b.push_str("Listo.\nCambios aplicados en ");
            b.push_str(&head);
            b.push('.');
            if added + removed > 0 {
                b.push_str(&format!(
                    " (+{} / \u{2212}{} caracteres en parches).",
                    added, removed
                ));
            }
            let paths = unique_mutation_paths(steps);
            if !paths.is_empty() {
                b.push_str("\nArchivos del turno: ");
                for (i, p) in paths.iter().enumerate() {
                    if i > 0 {
                        b.push_str(", ");
                    }
                    b.push_str(&base(p));
                }
                b.push('.');
            }
            let (lines, _last_path) = crate::loop_helpers::cursor_style_tool_tally(steps);
            if !lines.is_empty() {
                b.push_str("\nAcciones del turno:\n");
                b.push_str(&lines);
            }
            return b.trim().to_string();
        }
    }
    if spec.is_inspect_task() {
        return "He revisado el archivo. Si necesitas más detalle, pregunta algo concreto."
            .to_string();
    }
    let (lines, last_path) = crate::loop_helpers::cursor_style_tool_tally(steps);
    if lines.is_empty() {
        return "Listo.".to_string();
    }
    let mut b = String::new();
    b.push_str("Resumen del turno:\n");
    b.push_str(&lines);
    if !last_path.is_empty() {
        b.push_str("\n\nArchivo: ");
        b.push_str(&last_path);
    }
    b.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TaskKind;

    fn write_on_disk(tag: &str, name: &str, body: &str) -> String {
        let dir = crate::tests_support::temp_dir(tag);
        let p = format!("{}\\{}", dir, name);
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn test_largest_read_size_y_bytes() {
        assert_eq!(
            parse_read_file_size_hint("Contenido de x.html (1234 caracteres)"),
            1234
        );
        assert_eq!(parse_read_file_size_hint("sin pista"), 0);
        let dir = crate::tests_support::temp_dir("wg_reads");
        let p = write_on_disk("wg_reads", "x.html", "contenido");
        let steps = vec![AgentToolStep {
            name: NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (123 caracteres)\nRuta: {p}"),
            ..Default::default()
        }];
        assert_eq!(largest_read_size_for_path(&steps, &p), 123);
        // Sin tanda: el tamaño en disco (9 bytes de "contenido").
        assert_eq!(largest_read_size_for_path(&[], &p), 9);
        // Los fallos de lectura no aportan pista.
        let fail = vec![AgentToolStep {
            name: NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Error: ruta no encontrada\nRuta: {p}"),
            ..Default::default()
        }];
        assert_eq!(largest_read_size_for_path(&fail, &p), 9);
        assert_eq!(existing_file_bytes(&p), 9);
        assert_eq!(existing_file_bytes(&dir), 0); // un directorio no cuenta
        assert_eq!(existing_file_bytes_from_steps(&steps, &p), 123);
    }

    #[test]
    fn test_refuse_destructive_overwrite_umbrales() {
        let grande = "x".repeat(5000);
        let p = write_on_disk("wg_overwrite", "index.html", &grande);
        let strict = TaskSpec {
            kind: TaskKind::FileCreate,
            ..Default::default()
        };
        let msg = refuse_destructive_overwrite(&p, &"y".repeat(100), &strict, false);
        assert!(msg.contains("Prohibido sobrescribir index.html"));
        assert_eq!(
            refuse_destructive_overwrite(&p, &"y".repeat(3000), &strict, false),
            ""
        );
        assert_eq!(
            refuse_destructive_overwrite(&p, &grande, &strict, false),
            ""
        );
        assert_eq!(refuse_destructive_overwrite(&p, "y", &strict, true), "");
        // .txt en spec no-estricto queda fuera del guard.
        let txt = write_on_disk("wg_overwrite", "notas.txt", &grande);
        assert_eq!(
            refuse_destructive_overwrite(&txt, "y", &TaskSpec::default(), false),
            ""
        );
        assert_eq!(refuse_destructive_overwrite("", "y", &strict, false), "");
    }

    #[test]
    fn test_prompt_wants_single_html_file_y_escena() {
        let solo = |p: &str| TaskSpec {
            prompt: p.to_string(),
            ..Default::default()
        };
        assert!(prompt_wants_single_html_file(&solo(
            "créame un html de una portada, un solo archivo"
        )));
        assert!(prompt_wants_single_html_file(&solo(
            "haz un html con todo en un fichero"
        )));
        assert!(!prompt_wants_single_html_file(&solo(
            "varios archivos, uno por sección"
        )));
        assert!(!prompt_wants_single_html_file(&solo("")));
        assert!(looks_like_scene_companion_path("scene.js"));
        assert!(looks_like_scene_companion_path(&format!(
            "{}\\scene2.mjs",
            crate::tests_support::temp_dir("wg_scene")
        )));
        assert!(!looks_like_scene_companion_path("index.html"));
    }

    #[test]
    fn test_new_content_looks_finished() {
        let html = "<!DOCTYPE html><html><head><style>body{margin:0}</style></head><body><main>contenido con letras suficientes para el minimo</main><script>console.log(1)</script></body></html>";
        assert!(new_content_looks_finished("x.html", html));
        assert!(!new_content_looks_finished(
            "x.html",
            &format!("{html}<!-- CONTINUE -->")
        ));
        assert!(!new_content_looks_finished("x.html", ""));
        assert!(new_content_looks_finished("x.js", &"a".repeat(100)));
        assert!(!new_content_looks_finished(
            "x.js",
            &format!("{}{{", "a".repeat(100))
        ));
        assert!(!new_content_looks_finished("x.js", &"a".repeat(50)));
    }

    #[test]
    fn test_refuse_continue_file_rewrite_y_fragmentada() {
        let dir = crate::tests_support::temp_dir("wg_continue");
        // Archivo con marcador y ≥1200 bytes.
        let marcado = format!(
            "<!DOCTYPE html><html><head><style>body{{margin:0}}</style></head><body><main>{}</main><!-- CONTINUE --><script>console.log(1)</script></body></html>",
            "x".repeat(1300)
        );
        let p = write_on_disk("wg_continue", "pagoda.html", &marcado);
        let msg = refuse_continue_file_rewrite(&p, &"y".repeat(50));
        assert!(msg.contains("Prohibido write_file sobre pagoda.html"));
        assert!(msg.contains("apply_patch"));
        // Contenido completo (html cerrado ≥40 runes y mayor que el existente) pasa.
        let completo = format!(
            "<!DOCTYPE html><html><head><style>body{{margin:0}}</style></head><body><main>{}></main><script>console.log(1)</script></body></html>",
            "y".repeat(1430)
        );
        assert_eq!(refuse_continue_file_rewrite(&p, &completo), "");
        let corto = write_on_disk(
            "wg_continue",
            "corto.html",
            "<html><main>hola</main><!-- CONTINUE --></html>",
        );
        assert_eq!(refuse_continue_file_rewrite(&corto, "y"), "");
        assert_eq!(
            refuse_continue_file_rewrite(&format!("{}\\no-existe.html", dir), "y"),
            ""
        );
        // Compañeros fragmentados (write_guard.go:179).
        let unico = TaskSpec {
            prompt: "créame un html de una portada en un solo archivo".to_string(),
            ..Default::default()
        };
        let msg = refuse_fragmented_companion_write(&format!("{}\\estilo.css", dir), &unico);
        assert!(msg.contains("Prohibido crear estilo.css"));
        let msg =
            refuse_fragmented_companion_write(&format!("{}\\scene.js", dir), &TaskSpec::default());
        assert!(msg.contains("Prohibido crear scene.js"));
        assert_eq!(
            refuse_fragmented_companion_write(&format!("{}\\datos.txt", dir), &unico),
            ""
        );
        assert!(is_file_build_policy_refuse(&refuse_continue_file_rewrite(
            &p, "y"
        )));
        assert!(!is_file_build_policy_refuse("Escrito correctamente"));
    }

    fn w(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_contadores_de_construccion() {
        // Rutas de mutación distintas (dedupe por ruta limpiada).
        let steps = vec![
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito correctamente\nRuta: C:\\trabajo\\a.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito correctamente\nRuta: C:\\trabajo\\a.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_EDIT_FILE,
                "Editado\nRuta: C:\\trabajo\\b.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_READ_FILE,
                "Contenido\nRuta: C:\\trabajo\\c.html",
            ), // no muta
        ];
        assert_eq!(unique_mutation_paths(&steps).len(), 2);
        // Compañeros scene*.{js,ts,mjs,cjs} contados aparte.
        let js_steps = vec![
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\scene.js",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\scene2.mjs",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\index.html",
            ),
        ];
        assert_eq!(companion_js_mutation_count(&js_steps), 2);
        // Seguimientos CONTINUE (INCOMPLETO / parcial).
        let cont_steps = vec![
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "INCOMPLETO\nRuta: C:\\t\\a.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escritura parcial: 800 bytes\nRuta: C:\\t\\a.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito correctamente\nRuta: C:\\t\\a.html",
            ),
        ];
        assert_eq!(continue_followup_count(&cont_steps), 2);
        // Saltos entre rutas (a,b,a = 2 hops).
        let hop_steps = vec![
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\a.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\b.html",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\a.html",
            ),
        ];
        assert_eq!(mutation_path_hop_count(&hop_steps), 2);
    }

    #[test]
    fn test_file_build_runaway_reason_ramas() {
        // Rama 1: dos compañeros scene → parada.
        let js = vec![
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\scene.js",
            ),
            w(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\scene2.mjs",
            ),
        ];
        let reason = file_build_runaway_reason(&TaskSpec::default(), &js);
        assert!(reason.contains("fragmentaba"));
        // Rama 2: cuatro rutas distintas con prompt de único HTML.
        let unico = TaskSpec {
            prompt: "un solo archivo html".to_string(),
            ..Default::default()
        };
        let muchos: Vec<AgentToolStep> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| {
                w(
                    crate::natives::NATIVE_TOOL_WRITE_FILE,
                    &format!("Escrito\nRuta: C:\\t\\{n}.html"),
                )
            })
            .collect();
        let reason = file_build_runaway_reason(&unico, &muchos);
        assert!(reason.contains("Demasiados archivos distintos"));
        // Rama 3: dieciséis seguimientos CONTINUE → código infinito.
        let quince: Vec<AgentToolStep> = (0..16)
            .map(|_| {
                w(
                    crate::natives::NATIVE_TOOL_WRITE_FILE,
                    "INCOMPLETO\nRuta: C:\\t\\a.html",
                )
            })
            .collect();
        let reason = file_build_runaway_reason(&TaskSpec::default(), &quince);
        assert!(reason.contains("Demasiados parches CONTINUE"));
        // Rama 4: tres negaciones → consolidar.
        let refuses: Vec<AgentToolStep> = (0..3)
            .map(|_| {
                w(
                    crate::natives::NATIVE_TOOL_WRITE_FILE,
                    "Prohibido sobrescribir a.html: el archivo existente…",
                )
            })
            .collect();
        let reason = file_build_runaway_reason(&TaskSpec::default(), &refuses);
        assert!(reason.contains("Se rechazaron varias escrituras"));
        // Sin exceso: sin motivo.
        assert_eq!(
            file_build_runaway_reason(
                &TaskSpec::default(),
                &[w(
                    crate::natives::NATIVE_TOOL_WRITE_FILE,
                    "Escrito\nRuta: C:\\t\\a.html"
                )]
            ),
            ""
        );
    }

    #[test]
    fn test_file_regressed() {
        // Con baseline de lectura ≥8000 y el archivo en disco mucho menor.
        let p = write_on_disk("wg_regress", "index.html", &"x".repeat(300));
        let steps = vec![AgentToolStep {
            name: NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (9000 caracteres)\nRuta: {p}"),
            ..Default::default()
        }];
        let reason = file_regressed_reason(&p, &steps);
        assert!(reason.contains("demasiado pequeño"));
        assert!(reason.contains("300 bytes"));
        assert!(reason.contains("~9000"));
        assert!(file_regressed(&p, &steps));
        // Sin baseline (lectura pequeña): no pesa.
        let chicos = vec![AgentToolStep {
            name: NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (100 caracteres)\nRuta: {p}"),
            ..Default::default()
        }];
        assert_eq!(file_regressed_reason(&p, &chicos), "");
        // Archivo borrado: existe la razón «ya no existe».
        let dir = crate::tests_support::temp_dir("wg_regress");
        let q = format!("{}\\borrado.html", dir);
        let steps_q = vec![AgentToolStep {
            name: NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (9000 caracteres)\nRuta: {q}"),
            ..Default::default()
        }];
        let reason = file_regressed_reason(&q, &steps_q);
        assert!(reason.contains("ya no existe"));
        assert_eq!(file_regressed_reason("", &steps), "");
    }

    // write_guard_test.go — regresión del sondeo «inspeccion-0153».
    #[test]
    fn test_task_aware_user_summary_nombra_archivos_escritos_no_leidos() {
        let dir = crate::tests_support::temp_dir("wg_summary");
        let note = format!("{}\\__analysis_note.md", dir);
        std::fs::write(&note, "placeholder").unwrap();
        let index = format!("{}\\index.js", dir);
        std::fs::write(&index, "// nada nuevo").unwrap();
        let steps = vec![
            AgentToolStep {
                name: "read_file".to_string(),
                content: format!("Contenido de {index}:\n// Punto de entrada"),
                ..Default::default()
            },
            AgentToolStep {
                name: "write_file".to_string(),
                content: format!("Escrito correctamente: 11 bytes en {note}.\nRuta: {note}"),
                ..Default::default()
            },
        ];
        // El objetivo del spec es index.js (resuelto por haberse leído), pero la
        // escritura fue en la nota.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            mutation_expected: true,
            target_file: index.clone(),
            ..Default::default()
        };
        let got = task_aware_user_summary(&spec, &steps, &index);
        assert!(!got.contains("Cambios aplicados en index.js"));
        assert!(got.contains("__analysis_note.md"));
    }
    // — sigue_construccion_units_test.go —

    #[test]
    fn test_refuse_fragmented_companion_write_dos_cortes() {
        // Sin ruta no hay acompañante que refuse.
        assert_eq!(
            refuse_fragmented_companion_write("", &TaskSpec::default()),
            ""
        );
        // Ni acompañante de escena ni encargo de hoja única: sin refuse.
        assert_eq!(
            refuse_fragmented_companion_write(
                "otro.txt",
                &TaskSpec {
                    prompt: "dos mil tres".to_string(),
                    ..Default::default()
                }
            ),
            ""
        );
        // El acompañante de escena, con su aviso de cosido.
        assert!(!refuse_fragmented_companion_write(
            "scene2.js",
            &TaskSpec {
                prompt: "haz la escena".to_string(),
                ..Default::default()
            }
        )
        .is_empty());
        // La hoja única con su CSS al lado, también.
        assert!(!refuse_fragmented_companion_write(
            "estilo.css",
            &TaskSpec {
                prompt: "todo en un único html".to_string(),
                ..Default::default()
            }
        )
        .is_empty());
        // La propia hoja no pasa del primer filtro de extensión.
        assert_eq!(
            refuse_fragmented_companion_write(
                "index.html",
                &TaskSpec {
                    prompt: "dos mil tres".to_string(),
                    ..Default::default()
                }
            ),
            ""
        );
    }
    // — cortes_y_umbrales_units_test.go —

    #[test]
    fn test_largest_read_size_for_path_sin_ruta() {
        let p = r"C:\t\index.html";
        assert_eq!(largest_read_size_for_path(&[], ""), 0);
        assert_eq!(
            largest_read_size_for_path(
                &[AgentToolStep {
                    name: crate::natives::NATIVE_TOOL_READ_FILE.to_string(),
                    content: format!("Contenido (9000 caracteres)\nRuta: {p}"),
                    ..Default::default()
                }],
                "   "
            ),
            0
        );
        let mk = |name: &str, content: &str| AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let mut pasos = vec![
            mk(
                crate::natives::NATIVE_TOOL_LIST_DIR,
                &format!("Contenido (9000 caracteres)\nRuta: {p}"),
            ),
            mk(crate::natives::NATIVE_TOOL_READ_FILE, ""),
            mk(
                crate::natives::NATIVE_TOOL_READ_FILE,
                &format!("Error: sin acceso\nRuta: {p}"),
            ),
            mk(
                crate::natives::NATIVE_TOOL_READ_FILE,
                &format!("prosa suelta\nRuta: {p}"),
            ),
            mk(
                crate::natives::NATIVE_TOOL_READ_FILE,
                "Otro fichero sin ruta",
            ),
        ];
        assert_eq!(largest_read_size_for_path(&pasos, p), 0);
        pasos.push(mk(
            crate::natives::NATIVE_TOOL_READ_FILE,
            &format!("Contenido (1200 caracteres)\nRuta: {p}"),
        ));
        assert_eq!(largest_read_size_for_path(&pasos, p), 1200);
    }

    #[test]
    fn test_refuse_destructive_overwrite_fichero_pequeno() {
        let dir = crate::tests_support::temp_dir("guard_cortes");
        assert_eq!(
            refuse_destructive_overwrite("", "x", &TaskSpec::default(), false),
            ""
        );
        let chico = format!("{}\\chico.json", dir);
        std::fs::write(&chico, r#"{"a":1}"#).unwrap();
        assert_eq!(
            refuse_destructive_overwrite(&chico, "{}", &TaskSpec::default(), true),
            ""
        );
        assert_eq!(
            refuse_destructive_overwrite(
                &chico,
                "{}",
                &TaskSpec {
                    kind: crate::types::TaskKind::FileFix,
                    ..Default::default()
                },
                false
            ),
            ""
        );
        let grande = format!("{}\\grande.json", dir);
        std::fs::write(&grande, "x".repeat(9000)).unwrap();
        assert!(!refuse_destructive_overwrite(
            &grande,
            "{}",
            &TaskSpec {
                kind: crate::types::TaskKind::FileFix,
                ..Default::default()
            },
            false
        )
        .is_empty());
        assert_eq!(
            refuse_destructive_overwrite(
                &grande,
                &"x".repeat(9000),
                &TaskSpec {
                    kind: crate::types::TaskKind::FileFix,
                    ..Default::default()
                },
                false
            ),
            ""
        );
    }
    #[test]
    fn test_file_build_runaway_saltos_de_ruta() {
        // El detector normaliza rutas leyendo el hogar (%USERPROFILE%): sin el
        // lock, un test paralelo que lo cambia envenena la cuenta de archivos.
        let _g = crate::tests_support::env_lock();
        let mk = |n: &str| AgentToolStep {
            name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
            // El Go firma `C:\t\` (carpeta «t»); aquí `\t` literal, no tabulación.
            content: format!("Escritura parcial: 800 bytes\nRuta: C:\\t\\{n}.html"),
            ..Default::default()
        };
        let pasos: Vec<AgentToolStep> = ["a", "b", "a", "b", "a", "b", "a"]
            .iter()
            .map(|n| mk(n))
            .collect();
        let reason = file_build_runaway_reason(
            &TaskSpec {
                prompt: "haz un html del orbe".to_string(),
                ..Default::default()
            },
            &pasos,
        );
        assert!(reason.contains("saltaba de archivo en archivo"), "{reason}");
        let dir = crate::tests_support::temp_dir("guard_saltos");
        let p = format!("{}\\a.html", dir);
        std::fs::write(&p, "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>").unwrap();
        assert_eq!(
            file_build_runaway_reason(
                &TaskSpec {
                    prompt: "haz un html del orbe".to_string(),
                    ..Default::default()
                },
                &[AgentToolStep {
                    name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
                    content: format!("Escrito correctamente\nRuta: {p}"),
                    ..Default::default()
                }]
            ),
            ""
        );
    }
    // — spec_rutas_units_test.go —

    fn step_named(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            title: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_task_aware_user_summary_cinco_ramas() {
        let dir = crate::tests_support::temp_dir("wg_rutas");
        // 1) Regresión.
        let regresado = format!("{}\\regresado.html", dir);
        std::fs::write(&regresado, "<html><body>fin</body></html>").unwrap();
        let queja = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::FileFix,
                prompt: "arregla el html".to_string(),
                target_file: regresado.clone(),
                ..Default::default()
            },
            &[
                step_named(
                    "read_file",
                    &format!("Contenido completo (12000 caracteres)\nRuta: {regresado}"),
                ),
                step_named(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {regresado}"),
                ),
            ],
            &regresado,
        );
        assert!(
            queja.starts_with("No he podido completar la tarea:"),
            "{queja}"
        );

        // 2) Mutación pedida, solo se leyó.
        let fijado = format!("{}\\fijado.html", dir);
        std::fs::write(&fijado, "<!DOCTYPE html><html><head><title>Orbe</title></head><body><canvas id=\"stage\"></canvas><script>const ctx = document.getElementById('stage').getContext('2d');function loop(){ requestAnimationFrame(loop); }requestAnimationFrame(loop);</script></body></html>").unwrap();
        let spec = TaskSpec {
            kind: crate::types::TaskKind::FileFix,
            prompt: "mas contenido en fijado.html".to_string(),
            target_file: fijado.clone(),
            mutation_expected: true,
            ..Default::default()
        };
        let leido = task_aware_user_summary(
            &spec,
            &[step_named(
                "read_file",
                &format!("Contenido de {fijado} (300 caracteres)"),
            )],
            &fijado,
        );
        assert!(
            leido.starts_with("He leído el archivo pero no he aplicado cambios"),
            "{leido}"
        );
        // 3) Sin ningún paso.
        assert_eq!(
            task_aware_user_summary(&spec, &[], &fijado),
            "No he podido modificar el archivo todavía."
        );

        // 4) Cierre por escritura.
        let escrito = AgentToolStep {
            name: "write_file".to_string(),
            title: "write_file".to_string(),
            content: format!("Archivo escrito correctamente.\nRuta: {fijado}"),
            details: Some("+<!DOCTYPE html><html><body>x</body></html>\n-olda\n".to_string()),
            ..Default::default()
        };
        let cierre = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                prompt: "crea un html con canvas".to_string(),
                target_file: fijado.clone(),
                ..Default::default()
            },
            std::slice::from_ref(&escrito),
            &fijado,
        );
        assert!(
            cierre.starts_with("Listo.\nCambios aplicados en fijado.html."),
            "{cierre}"
        );
        assert!(cierre.contains("caracteres en parches"));
        assert!(cierre.contains("Archivos del turno: fijado.html"));
        assert!(cierre.contains("Acciones del turno:"));
        let otro = format!("{}\\otro.html", dir);
        std::fs::write(&otro, "<html><body>otro</body></html>").unwrap();
        let got = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::FileFix,
                prompt: "arregla el html".to_string(),
                target_file: fijado.clone(),
                ..Default::default()
            },
            &[AgentToolStep {
                name: "write_file".to_string(),
                title: "write_file".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {otro}"),
                ..Default::default()
            }],
            &fijado,
        );
        assert!(got.contains("Cambios aplicados en otro.html"), "{got}");
        let dos = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                prompt: "crea un html con canvas".to_string(),
                target_file: fijado.clone(),
                ..Default::default()
            },
            &[
                escrito,
                AgentToolStep {
                    name: "edit_file".to_string(),
                    title: "edit_file".to_string(),
                    content: format!("Parche aplicado.\nRuta: {otro}"),
                    details: Some("-def\n+ghi\n".to_string()),
                    ..Default::default()
                },
            ],
            &fijado,
        );
        assert!(
            dos.contains("Archivos del turno: fijado.html, otro.html"),
            "{dos}"
        );
        // 5) La razón de mutación incompleta manda.
        let got = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::FileFix,
                prompt: "launcher".to_string(),
                ..Default::default()
            },
            &[],
            &format!("{}\\no-existe.html", dir),
        );
        assert!(got.starts_with("Falta: "), "{got}");

        // 6) Los dos remates.
        assert_eq!(
            task_aware_user_summary(
                &TaskSpec {
                    kind: crate::types::TaskKind::Inspect,
                    prompt: "revisa el html".to_string(),
                    ..Default::default()
                },
                &[],
                &fijado
            ),
            "He revisado el archivo. Si necesitas más detalle, pregunta algo concreto."
        );
        assert_eq!(
            task_aware_user_summary(
                &TaskSpec {
                    kind: crate::types::TaskKind::General,
                    prompt: "hola".to_string(),
                    ..Default::default()
                },
                &[],
                ""
            ),
            "Listo."
        );
        let resumen = task_aware_user_summary(
            &TaskSpec {
                kind: crate::types::TaskKind::General,
                prompt: "hola".to_string(),
                ..Default::default()
            },
            &[step_named(
                "list_files",
                &format!("2 archivos.\nRuta: {fijado}"),
            )],
            "",
        );
        assert!(resumen.starts_with("Resumen del turno:"), "{resumen}");
        assert!(resumen.contains(&format!("Archivo: {fijado}")));
    }
    // — recaps_hints_units_test.go —

    #[test]
    fn test_parse_read_file_size_hint_cero() {
        assert_eq!(
            parse_read_file_size_hint("Archivo leído (123 caracteres)"),
            123
        );
        assert_eq!(parse_read_file_size_hint("Archivo leído (0 caracteres)"), 0);
        assert_eq!(parse_read_file_size_hint("Archivo leído correctamente."), 0);
        assert_eq!(parse_read_file_size_hint(""), 0);
    }

    #[test]
    fn test_continue_followup_count_paso_no_mutante() {
        let mk = |name: &str, content: &str| AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let steps = vec![
            mk(crate::natives::NATIVE_TOOL_READ_FILE, "INCOMPLETO"),
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escritura parcial del contenido.",
            ),
            mk(
                crate::natives::NATIVE_TOOL_EDIT_FILE,
                "Parche parcial, faltan llaves.",
            ),
            mk(
                crate::natives::NATIVE_TOOL_APPLY_PATCH,
                "Parche aplicado. INCOMPLETO",
            ),
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Archivo escrito correctamente.\nRuta: a.html",
            ),
        ];
        assert_eq!(continue_followup_count(&steps), 3);
        assert_eq!(continue_followup_count(&[]), 0);
    }
    // — peldano_bajo_units_test.go —

    #[test]
    fn test_mutation_path_hop_count_paso_no_mutante() {
        let mk = |name: &str, content: &str| AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let steps = vec![
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\a.html",
            ),
            mk(
                crate::natives::NATIVE_TOOL_READ_FILE,
                "Contenido (12 caracteres)\nRuta: C:\\t\\lectura.txt",
            ),
            mk(
                crate::natives::NATIVE_TOOL_EDIT_FILE,
                "Archivo editado correctamente.\nRuta: C:\\t\\b.html",
            ),
        ];
        assert_eq!(mutation_path_hop_count(&steps), 1);
        let sin_ruta = vec![
            mk(crate::natives::NATIVE_TOOL_WRITE_FILE, "Escrito"),
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito\nRuta: C:\\t\\a.html",
            ),
        ];
        assert_eq!(mutation_path_hop_count(&sin_ruta), 0);
        assert_eq!(mutation_path_hop_count(&[]), 0);
    }

    #[test]
    fn test_file_regressed_reason_sin_regresion() {
        let dir = crate::tests_support::temp_dir("guard_peldano");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, "x".repeat(9000)).unwrap();
        let steps = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (9000 caracteres)\nRuta: {p}"),
            ..Default::default()
        }];
        assert_eq!(file_regressed_reason(&p, &steps), "");
        assert!(!file_regressed(&p, &steps));
        let chico = format!("{}\\chico.html", dir);
        std::fs::write(&chico, "y".repeat(300)).unwrap();
        let chicos = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (9000 caracteres)\nRuta: {chico}"),
            ..Default::default()
        }];
        let reason = file_regressed_reason(&chico, &chicos);
        assert!(reason.contains("300 bytes"), "{reason}");
        let pesena = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_READ_FILE.to_string(),
            content: format!("Contenido (100 caracteres)\nRuta: {chico}"),
            ..Default::default()
        }];
        assert_eq!(file_regressed_reason(&chico, &pesena), "");
    }
    #[test]
    fn test_new_content_looks_finished_truncado() {
        assert!(!new_content_looks_finished(
            "index.html",
            "<html><body><p>uno</p></body></html> [truncated_by_max_tokens]"
        ));
        assert!(!new_content_looks_finished("index.html", "   "));
        assert!(!new_content_looks_finished(
            "index.html",
            "<html><body><p>uno</p><!-- CONTINUE --></body></html>"
        ));
        assert!(new_content_looks_finished(
            "index.html",
            "<html><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>"
        ));
        assert!(!new_content_looks_finished("datos.json", "{"));
    }
    #[test]
    fn test_largest_read_size_for_path_descartes() {
        let dir = crate::tests_support::temp_dir("guard_restos");
        let notas = format!("{}\\notas.txt", dir);
        std::fs::write(&notas, "hola").unwrap();
        let mk = |content: &str| AgentToolStep {
            name: crate::natives::NATIVE_TOOL_READ_FILE.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        assert_eq!(largest_read_size_for_path(&[], ""), 0);
        let pasos = vec![
            mk("Leído sin prefijo de contenido."),
            mk("Contenido (sin ruta)"),
            mk("Error: no existe."),
            mk(&format!("Contenido (120 caracteres)\nRuta: {notas}")),
        ];
        assert_eq!(largest_read_size_for_path(&pasos, &notas), 120);
        assert_eq!(
            largest_read_size_for_path(&[mk("Contenido (sin ruta)")], &notas),
            4
        );
        let grep_pasos = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_GREP.to_string(),
            content: format!("Contenido (120 caracteres)\nRuta: {notas}"),
            ..Default::default()
        }];
        assert_eq!(largest_read_size_for_path(&grep_pasos, &notas), 4);
    }
}
