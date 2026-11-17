//! Espejo 1:1 de `internal/estaruscore/rules/salvage.go`.
//!
//! Salvamentos de mutaciones incompletas: metas de follow-up sin cumplir
//! (música, pétalos…), contadores del launcher, estadísticas de diff y los
//! rescates del chunk de «Pensó».

use std::sync::OnceLock;

use regex::Regex;

use crate::loop_helpers::{should_continue_file_build, tool_result_succeeded};
use crate::types::{AgentToolStep, TaskSpec};

pub fn re_requested_add_count() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)(?:crea(?:me|r)?|añade|anade|agrega)\s+(\d{1,2})|(\d{1,2})\s+m[áa]s|unas?\s+(\d{1,2})|(\d{1,2})\s+(?:nuev|proyect|juego|cosa)").unwrap()
    })
}

// EnhanceGoalsMissing — follow-ups like "añade música" while the file still lacks them.
pub fn enhance_goals_missing(spec: &TaskSpec, path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(_) => return true,
    };
    let body = String::from_utf8_lossy(&raw).to_lowercase();
    let pl = spec.display_prompt().to_lowercase();
    let checks: &[(&str, &[&str])] = &[
        // El audio se acepta por cualquier implementación base (Web Audio,
        // <audio>, oscillator…), no solo la cadena literal «audiocontext»:
        // un modelo que implementó la música legítimamente no debe quedar en
        // bucle infinito de «falta música» (paridad con GoalChecklistMissing).
        (
            "musica",
            &[
                "audiocontext",
                "<audio",
                "new audio",
                "sound",
                "oscillator",
                "melody",
                "tone",
            ],
        ),
        (
            "música",
            &[
                "audiocontext",
                "<audio",
                "new audio",
                "sound",
                "oscillator",
                "melody",
                "tone",
            ],
        ),
        (
            "music",
            &[
                "audiocontext",
                "<audio",
                "new audio",
                "sound",
                "oscillator",
                "melody",
                "tone",
            ],
        ),
        ("petalo", &["petal"]),
        ("pétalo", &["petal"]),
        ("luciernaga", &["firefly"]),
        ("luciérnaga", &["firefly"]),
        ("firefl", &["firefly"]),
    ];
    for (ask, has_any) in checks {
        if !pl.contains(ask) {
            continue;
        }
        let found = has_any.iter().any(|h| body.contains(h));
        if !found {
            return true;
        }
    }
    if launcher_expansion_missing(spec, &String::from_utf8_lossy(&raw)) {
        return true;
    }
    false
}

pub fn requested_add_count(prompt: &str) -> i32 {
    if let Some(caps) = re_requested_add_count().captures(prompt.trim().to_lowercase().as_str()) {
        for i in 1..caps.len() {
            let group = match caps.get(i) {
                Some(g) if !g.as_str().is_empty() => g.as_str(),
                _ => continue,
            };
            if let Ok(n) = group.parse::<i32>() {
                if n > 0 && n <= 20 {
                    return n;
                }
            }
        }
    }
    0
}

pub fn prompt_wants_launcher_expansion(prompt: &str) -> bool {
    let pl = prompt.trim().to_lowercase();
    if pl.contains("launcher") || pl.contains("gui principal") {
        return true;
    }
    if requested_add_count(prompt) > 0 {
        for marker in ["proyect", "juego", "gui", "launcher", "cosa"] {
            if pl.contains(marker) {
                return true;
            }
        }
    }
    for marker in [
        "crea varias",
        "nuevas cosas",
        "nuevos juegos",
        "más cosas",
        "mas cosas",
    ] {
        if pl.contains(marker) {
            return true;
        }
    }
    if (pl.contains("más contenido") || pl.contains("mas contenido"))
        && (pl.contains("gui") || pl.contains("launcher") || pl.contains("proyect"))
    {
        return true;
    }
    false
}

pub fn count_launcher_active_projects(html: &str) -> i32 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?is)<button\b[^>]*>").unwrap());
    let mut n = 0;
    for tag in re.find_iter(html) {
        let lower = tag.as_str().to_lowercase();
        if !lower.contains("proj") {
            continue;
        }
        if lower.contains("soon") {
            continue;
        }
        n += 1;
    }
    n
}

pub fn count_launcher_soon_slots(html: &str) -> i32 {
    let lower = html.to_lowercase();
    let mut n = lower.matches("próximamente").count() as i32;
    if n == 0 {
        n = lower.matches("proximamente").count() as i32;
    }
    static SOON: OnceLock<Regex> = OnceLock::new();
    let soon_re =
        SOON.get_or_init(|| Regex::new(r#"(?is)class="[^"]*proj[^"]*soon[^"]*""#).unwrap());
    let soon_class = soon_re.find_iter(html).count() as i32;
    if soon_class > n {
        n = soon_class;
    }
    n
}

pub fn launcher_expansion_reason(spec: &TaskSpec, path: &str) -> String {
    let path = path.trim();
    let pl = spec.display_prompt().to_lowercase();
    if !prompt_wants_launcher_expansion(&pl) {
        return String::new();
    }
    if path.is_empty() {
        return "localizar el archivo con el launcher".to_string();
    }
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(_) => return "leer el archivo objetivo".to_string(),
    };
    launcher_expansion_reason_from_body(spec, &String::from_utf8_lossy(&raw))
}

pub fn launcher_expansion_reason_from_body(spec: &TaskSpec, body: &str) -> String {
    let pl = spec.display_prompt().to_lowercase();
    if !prompt_wants_launcher_expansion(&pl) {
        return String::new();
    }
    if !body.contains("launcher-grid") && !body.contains(r#"id="launcher""#) {
        if pl.contains("gui principal")
            || pl.contains("pantalla de inicio")
            || pl.contains("launcher")
        {
            return "añadir la pantalla de inicio / launcher pedida".to_string();
        }
        return String::new();
    }
    let requested = requested_add_count(&pl);
    let active = count_launcher_active_projects(body);
    let soon = count_launcher_soon_slots(body);
    if requested > 0 {
        if soon > 0 {
            return format!(
                "sustituir {soon} hueco(s) «Próximamente» por {requested} proyecto(s) nuevos (HTML, CSS, JS, data-proj y navegación)"
            );
        }
        let min_active = requested + 2;
        if active < min_active {
            return format!(
                "añadir {} proyecto(s) activos al launcher (botones .proj con data-proj, pantalla propia y JS)",
                min_active - active
            );
        }
        return String::new();
    }
    if soon > 0
        && (pl.contains("más") || pl.contains("mas") || pl.contains("nuev") || pl.contains("crea"))
    {
        return "sustituir los huecos «Próximamente» por proyectos/juegos reales en el launcher"
            .to_string();
    }
    String::new()
}

pub fn launcher_expansion_missing(spec: &TaskSpec, body: &str) -> bool {
    !launcher_expansion_reason_from_body(spec, body).is_empty()
}

pub fn net_mutation_stats(steps: &[AgentToolStep]) -> (i32, i32) {
    let mut added_runes = 0i32;
    let mut removed_runes = 0i32;
    for step in steps {
        if !tool_result_succeeded(&step.content) {
            continue;
        }
        match crate::natives::normalize_native_tool_name(&step.name).as_str() {
            crate::natives::NATIVE_TOOL_WRITE_FILE
            | crate::natives::NATIVE_TOOL_EDIT_FILE
            | crate::natives::NATIVE_TOOL_APPLY_PATCH
            | "fs_write" => {}
            _ => continue,
        }
        let mut blob = step.details.as_deref().unwrap_or("").to_string();
        if blob.trim().is_empty() {
            blob = step.content.clone();
        }
        for line in blob.split('\n') {
            let line = line.trim();
            if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('+') {
                added_runes += rest.chars().count() as i32;
            } else if let Some(rest) = line.strip_prefix('-') {
                removed_runes += rest.chars().count() as i32;
            }
        }
    }
    (added_runes, removed_runes)
}

pub fn prompt_expects_substantial_mutation(prompt: &str) -> bool {
    let pl = prompt.trim().to_lowercase();
    if requested_add_count(&pl) > 0 {
        return true;
    }
    for marker in [
        "más contenido",
        "mas contenido",
        "más cosas",
        "mas cosas",
        "crea varias",
        "nuevos proyectos",
        "nuevas cosas",
        "nuevos juegos",
        "gui principal",
        "pantalla de inicio",
    ] {
        if pl.contains(marker) {
            return true;
        }
    }
    crate::task_spec::looks_like_enhance_follow_up(prompt)
}

pub fn mutation_substance_missing(spec: &TaskSpec, steps: &[AgentToolStep], path: &str) -> bool {
    if !spec.is_file_task() && !spec.mutation_expected {
        return false;
    }
    if !prompt_expects_substantial_mutation(&spec.display_prompt()) {
        return false;
    }
    if !path.is_empty() {
        if let Ok(raw) = std::fs::read(path) {
            if launcher_expansion_missing(spec, &String::from_utf8_lossy(&raw)) {
                return true;
            }
        }
    }
    let (added, removed) = net_mutation_stats(steps);
    let has_diff_stats = added > 0 || removed > 0;
    const MIN_SUBSTANTIAL_RUNES: i32 = 80;
    if has_diff_stats
        && added < MIN_SUBSTANTIAL_RUNES
        && removed < MIN_SUBSTANTIAL_RUNES
        && (added + removed) < MIN_SUBSTANTIAL_RUNES
    {
        return true;
    }
    if !crate::turn_intent::steps_contain_successful_file_mutation(steps) {
        return true;
    }
    false
}

pub fn incomplete_mutation_reason(spec: &TaskSpec, steps: &[AgentToolStep]) -> String {
    let path = crate::done::resolve_target_file(spec, steps);
    let reason = crate::write_guard::file_regressed_reason(&path, steps);
    if !reason.is_empty() {
        return reason;
    }
    let reason = launcher_expansion_reason(spec, &path);
    if !reason.is_empty() {
        return format!("Falta: {reason}.");
    }
    if mutation_substance_missing(spec, steps, &path) {
        return "El último parche fue demasiado pequeño para lo pedido; hacen falta cambios grandes (HTML/CSS/JS completos).".to_string();
    }
    if !path.is_empty() && crate::done::file_has_js_in_style(&path) {
        return "JavaScript filtrado dentro del <style> (sondeo lab-0156: el marcador CONTINUE estaba en la hoja CSS y los parches volcaron el JS ahí). Borra del <style> todo lo que no sea CSS, mete ese código en el bloque <script> antes de </body> con apply_patch, y si hace falta un hueco nuevo, va en el <script>, no en el <style>.".to_string();
    }
    if !path.is_empty() && crate::partial::file_has_continue_marker(&path) {
        if crate::task_spec::looks_like_html_path(&path) {
            return "El archivo aún tiene el marcador CONTINUE: sigue con apply_patch sobre el mismo HTML, sin crear scene.js.".to_string();
        }
        // multi-0157: la versión HTML hablaba solo de HTML y asustaba al modelo
        // de una tarea con .py; el hueco CONTINUE existe en cualquier lenguaje.
        return "El archivo aún tiene el marcador CONTINUE: apply_patch sustituyéndolo por el trozo siguiente + el marcador, y no des por terminada la tarea hasta cerrar también los demás archivos del encargo.".to_string();
    }
    if should_continue_file_build(steps) {
        return "La escritura sigue incompleta. Un solo HTML; apply_patch al marcador CONTINUE."
            .to_string();
    }
    String::new()
}

pub fn launcher_patch_nudge(path: &str) -> String {
    let path = path.trim();
    let mut msg = "Parche concreto: sustituye UN botón `.proj.soon` del `launcher-grid` por un proyecto real ".to_string();
    msg.push_str("(`<button class=\"proj\" data-proj=\"nombre\">` + pantalla `<div id=\"nombre-screen\">` + CSS + JS). ");
    msg.push_str("Actualiza el listener de `.proj[data-proj]` para abrir/cerrar esa pantalla. ");
    msg.push_str("Repite hasta que no queden «Próximamente». Un apply_patch grande por proyecto.");
    if !path.is_empty() {
        msg.push_str(&format!(" Archivo: {path}"));
    }
    msg
}

pub fn should_keep_file_nudging(spec: &TaskSpec, steps: &[AgentToolStep]) -> bool {
    if !spec.is_file_task() {
        return false;
    }
    let path = crate::done::resolve_target_file(spec, steps);
    if path.is_empty() {
        return true;
    }
    if crate::partial::file_has_continue_marker(&path) || !crate::done::file_looks_complete(&path) {
        return true;
    }
    if enhance_goals_missing(spec, &path) {
        return true;
    }
    if mutation_substance_missing(spec, steps, &path) {
        return true;
    }
    // Fix/create turns must mutate at least once.
    !crate::turn_intent::steps_contain_file_write_work(steps)
}

pub fn extract_thought_code_chunk(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let (body, _) = crate::fs_helpers::extract_best_fence_for_file(text, "script.js");
    if body.chars().count() >= 60 {
        return body.trim().to_string();
    }
    let (body, _) = crate::fs_helpers::extract_best_fence_for_file(text, "index.html");
    if body.chars().count() >= 60 {
        return body.trim().to_string();
    }
    // Unfenced JS that models dump into Pensó (AudioContext / Three patches).
    let lower = text.to_lowercase();
    let markers = [
        "audiocontext",
        "const penta",
        "let audioc",
        "function setupmusic",
        "oscillator",
        "creategain",
    ];
    let mut start: isize = -1;
    for m in markers {
        if let Some(i) = lower.find(m) {
            if start < 0 || (i as isize) < start {
                start = i as isize;
            }
        }
    }
    if start < 0 {
        return String::new();
    }
    // Walk back to line start.
    let mut start = start as usize;
    while start > 0 && text.as_bytes()[start - 1] != b'\n' {
        start -= 1;
    }
    let chunk = text[start..].trim();
    if chunk.chars().count() < 60 {
        return String::new();
    }
    if chunk.chars().count() > 6000 {
        let runes: Vec<char> = chunk.chars().collect();
        return runes[..6000].iter().collect();
    }
    chunk.to_string()
}

pub fn insert_html_script_chunk(html: &str, chunk: &str) -> (String, bool) {
    let html = html.replace("\r\n", "\n");
    let chunk = chunk.trim();
    if chunk.is_empty() {
        return (html, false);
    }
    let sig_runes: Vec<char> = chunk.chars().collect();
    let mut sig_len = 48usize;
    if sig_runes.len() < sig_len {
        sig_len = sig_runes.len();
    }
    if sig_len >= 24 {
        let sig: String = sig_runes[..sig_len].iter().collect();
        if html.contains(&sig) {
            return (html, false);
        }
    }
    let marker = crate::partial::continue_marker_in(&html);
    if !marker.is_empty() {
        return (
            html.replacen(&marker, &format!("{chunk}\n{marker}"), 1),
            true,
        );
    }
    let mut wrapped = chunk.to_string();
    let low_chunk = chunk.to_lowercase();
    if !low_chunk.contains("<script")
        && !low_chunk.contains("<!doctype")
        && !low_chunk.contains("<html")
    {
        wrapped = format!("<script>\n{chunk}\n</script>\n");
    }
    let lower = html.to_lowercase();
    if let Some(idx) = lower.rfind("</body>") {
        return (format!("{}{}{}", &html[..idx], wrapped, &html[idx..]), true);
    }
    if let Some(idx) = lower.rfind("</html>") {
        return (format!("{}{}{}", &html[..idx], wrapped, &html[idx..]), true);
    }
    (format!("{html}\n{wrapped}"), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TaskKind;

    fn write_for_salvage(tag: &str, name: &str, content: &str) -> String {
        let dir = crate::tests_support::temp_dir(tag);
        let p = format!("{}\\{}", dir, name);
        std::fs::write(&p, content).unwrap();
        p
    }

    fn step(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    fn spec_prompt(p: &str) -> TaskSpec {
        TaskSpec {
            prompt: p.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_enhance_goals_missing_casos() {
        let dir = crate::tests_support::temp_dir("salvage_enhance");
        assert!(!enhance_goals_missing(&spec_prompt("musica"), ""));
        assert!(enhance_goals_missing(
            &spec_prompt("musica"),
            &format!("{}\\no-existe.html", dir)
        ));
        // Música pedida: sin implementación → falta; con cualquier base → OK.
        let p = write_for_salvage(
            "salvage_enhance",
            "a.html",
            "<!DOCTYPE html><html><body>contenido estable aqui</body></html>",
        );
        assert!(enhance_goals_missing(&spec_prompt("musica"), &p));
        let p = write_for_salvage(
            "salvage_enhance",
            "b.html",
            "<!DOCTYPE html><html><body><audio src=x></body></html>",
        );
        assert!(!enhance_goals_missing(&spec_prompt("musica"), &p));
        // Pétalo y luciérnaga por su token inglés.
        let p = write_for_salvage(
            "salvage_enhance",
            "c.html",
            "<!DOCTYPE html><html><body>petal</body></html>",
        );
        assert!(!enhance_goals_missing(&spec_prompt("petalo"), &p));
        assert!(enhance_goals_missing(&spec_prompt("luciérnaga"), &p));
        // Launcher sin la pantalla: pesa por la rama de expansión.
        let p = write_for_salvage(
            "salvage_enhance",
            "d.html",
            "<!DOCTYPE html><html><body>contenido largo estable</body></html>",
        );
        assert!(enhance_goals_missing(&spec_prompt("launcher"), &p));
        let p = write_for_salvage(
            "salvage_enhance",
            "e.html",
            "<!DOCTYPE html><html><body><div id=\"launcher\"></div></body></html>",
        );
        assert!(!enhance_goals_missing(&spec_prompt("launcher"), &p));
    }

    #[test]
    fn test_requested_add_count_cuatro_grupos() {
        let cases: Vec<(&str, i32)> = vec![
            ("crea 3", 3),
            ("añade 5", 5),
            ("agrega 7", 7),
            ("2 más", 2),
            ("unas 4", 4),
            ("3 nuevos proyectos", 3),
            ("hola", 0),
            ("crea 0", 0),
            ("crea 25", 0),
        ];
        for (input, want) in cases {
            assert_eq!(
                requested_add_count(input),
                want,
                "RequestedAddCount({input})"
            );
        }
    }

    #[test]
    fn test_prompt_wants_launcher_expansion_ramas() {
        for s in [
            "el launcher",
            "la gui principal",
            "crea 3 proyectos",
            "crea varias",
            "nuevos juegos",
            "más contenido en el gui",
            "más contenido y proyect",
        ] {
            assert!(prompt_wants_launcher_expansion(s), "{s} quiere expansión");
        }
        for s in ["", "hola", "3 más"] {
            assert!(
                !prompt_wants_launcher_expansion(s),
                "{s} no quiere expansión"
            );
        }
    }

    #[test]
    fn test_contadores_launcher() {
        let html = "<button class=\"proj\" data-proj=\"a\">A</button>\n<button class=\"proj soon\">S</button>\n<button>no</button>\n<button class=\"proj\" data-proj=\"b\">B</button>";
        assert_eq!(count_launcher_active_projects(html), 2);
        // Soon: «Próximamente» manda; si no, «proximamente»; y la clase soon si es mayor.
        assert_eq!(
            count_launcher_soon_slots("Próximamente <b>Próximamente</b>"),
            2
        );
        assert_eq!(count_launcher_soon_slots("proximamente"), 1);
        assert_eq!(
            count_launcher_soon_slots("class=\"proj soon\" otro class=\"proj soon\""),
            2
        );
        assert_eq!(count_launcher_soon_slots("nada"), 0);
    }

    #[test]
    fn test_launcher_expansion_reason_caminos() {
        let dir = crate::tests_support::temp_dir("salvage_launcher");
        // Sin pedirla: cadena vacía.
        assert_eq!(launcher_expansion_reason(&spec_prompt("hola"), "x"), "");
        // Sin path y con fichero ausente.
        assert_eq!(
            launcher_expansion_reason(&spec_prompt("launcher"), ""),
            "localizar el archivo con el launcher"
        );
        assert_eq!(
            launcher_expansion_reason(
                &spec_prompt("launcher"),
                &format!("{}\\no-existe.html", dir)
            ),
            "leer el archivo objetivo"
        );
        // Sin la rejilla: pide la pantalla.
        assert_eq!(
            launcher_expansion_reason_from_body(&spec_prompt("launcher"), "<html>x</html>"),
            "añadir la pantalla de inicio / launcher pedida"
        );
        // Con rejilla y pedido con huecos: sustituir N.
        let body_grid = "<div class=\"launcher-grid\"><button class=\"proj soon\">S</button></div>";
        let got = launcher_expansion_reason_from_body(&spec_prompt("crea 2 proyectos"), body_grid);
        assert!(got.contains("sustituir 1 hueco(s) «Próximamente» por 2 proyecto(s)"));
        // Con rejilla, sin soon, activos de menos: cuantifica los que faltan.
        let body_active = "<div class=\"launcher-grid\"><button class=\"proj\" data-proj=\"a\">A</button><button class=\"proj\" data-proj=\"b\">B</button></div>";
        let got =
            launcher_expansion_reason_from_body(&spec_prompt("crea 2 proyectos"), body_active);
        assert!(got.contains("añadir 2 proyecto(s) activos"));
        // Con los suficientes: sin queja.
        let body_full = format!("{body_active}<button class=\"proj\" data-proj=\"c\">C</button><button class=\"proj\" data-proj=\"d\">D</button>");
        assert_eq!(
            launcher_expansion_reason_from_body(&spec_prompt("crea 2 proyectos"), &body_full),
            ""
        );
        // Sin cantidad pedida pero con soon y marcador: la versión genérica.
        let got = launcher_expansion_reason_from_body(&spec_prompt("más cosas"), body_grid);
        assert!(got.contains("sustituir los huecos «Próximamente»"));
    }

    #[test]
    fn test_net_mutation_stats() {
        // Details con diff: cuenta +/- y salta las cabeceras.
        let steps = vec![
            AgentToolStep {
                name: "apply_patch".to_string(),
                title: "p".to_string(),
                content: "Parche aplicado".to_string(),
                details: Some("+++ a\n--- b\n@@ -1 +1 @@\n+holi\n-adi".to_string()),
                ..Default::default()
            },
            step("read_file", "Contenido (4 caracteres)\n+no cuenta"),
            step("write_file", "No se ejecutó"),
        ];
        let (added, removed) = net_mutation_stats(&steps);
        assert_eq!((added, removed), (4, 3));
        // Sin Details, el contenido hace de blob (las líneas +/- del recap cuentan).
        let steps = vec![AgentToolStep {
            name: "write_file".to_string(),
            title: "w".to_string(),
            content: "Archivo escrito correctamente.\n+abc\n-x".to_string(),
            ..Default::default()
        }];
        let (added, removed) = net_mutation_stats(&steps);
        assert_eq!((added, removed), (3, 1));
    }

    #[test]
    fn test_prompt_expects_substantial_mutation() {
        for s in [
            "crea 3",
            "más contenido",
            "nuevos juegos",
            "gui principal",
            "mejora",
        ] {
            assert!(
                prompt_expects_substantial_mutation(s),
                "{s} espera mutación sustancial"
            );
        }
        for s in ["", "hola", "¿qué error dio?"] {
            assert!(!prompt_expects_substantial_mutation(s), "{s} no la espera");
        }
    }

    #[test]
    fn test_mutation_substance_missing_ramas() {
        // Fuera de tarea de archivo sin mutación esperada: no pesa.
        assert!(!mutation_substance_missing(&TaskSpec::default(), &[], ""));
        // Dentro pero sin expectativa sustancial: no pesa.
        assert!(!mutation_substance_missing(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "hola".to_string(),
                ..Default::default()
            },
            &[],
            ""
        ));
        // Launcher sin rejilla: pesa antes que las stats (el prompt necesita
        // marcador de mutación sustancial: «más cosas» lo tiene).
        let p = write_for_salvage(
            "salvage_substance",
            "a.html",
            "<!DOCTYPE html><html><body>contenido largo estable</body></html>",
        );
        assert!(mutation_substance_missing(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "más cosas".to_string(),
                ..Default::default()
            },
            &[],
            &p
        ));
        // Diff pequeño con stats: pesa.
        let steps = vec![AgentToolStep {
            name: "apply_patch".to_string(),
            title: "p".to_string(),
            content: "Parche aplicado".to_string(),
            details: Some("+abc\n-x".to_string()),
            ..Default::default()
        }];
        assert!(mutation_substance_missing(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "3 más".to_string(),
                ..Default::default()
            },
            &steps,
            ""
        ));
        // Diff ≥80 con mutación con éxito: pasa.
        let grande = format!("+{}", "x".repeat(100));
        let steps = vec![AgentToolStep {
            name: "apply_patch".to_string(),
            title: "p".to_string(),
            content: "Parche aplicado".to_string(),
            details: Some(grande),
            ..Default::default()
        }];
        assert!(!mutation_substance_missing(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "3 más".to_string(),
                ..Default::default()
            },
            &steps,
            ""
        ));
        // Sin stats y sin mutación con éxito: pesa.
        assert!(mutation_substance_missing(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "3 más".to_string(),
                ..Default::default()
            },
            &[step("read_file", "Contenido (4 caracteres)")],
            ""
        ));
    }

    #[test]
    fn test_incomplete_mutation_reason_ramas() {
        let dir = crate::tests_support::temp_dir("salvage_incomplete");
        // Regresión cuantificada por la pista de lectura.
        let reg = format!("{}\\reg.html", dir);
        std::fs::write(&reg, "x".repeat(300)).unwrap();
        let steps = vec![
            step(
                "read_file",
                &format!("Contenido (9000 caracteres)\nRuta: {reg}"),
            ),
            step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {reg}"),
            ),
        ];
        let got = incomplete_mutation_reason(&TaskSpec::default(), &steps);
        assert!(got.contains("300 bytes; antes ~9000"), "{got}");
        // Launcher: prefijo «Falta: ».
        let p = write_for_salvage(
            "salvage_incomplete",
            "l.html",
            "<!DOCTYPE html><html><body>contenido largo estable</body></html>",
        );
        let steps = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {p}"),
        )];
        assert_eq!(
            incomplete_mutation_reason(&spec_prompt("launcher"), &steps),
            "Falta: añadir la pantalla de inicio / launcher pedida."
        );
        // Parche pequeño.
        let steps = vec![AgentToolStep {
            name: "apply_patch".to_string(),
            title: "p".to_string(),
            content: "Parche aplicado".to_string(),
            details: Some("+abc".to_string()),
            ..Default::default()
        }];
        let got = incomplete_mutation_reason(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "3 más".to_string(),
                ..Default::default()
            },
            &steps,
        );
        assert!(got.contains("demasiado pequeño"), "{got}");
        // JS en el <style>.
        let p = write_for_salvage(
            "salvage_incomplete",
            "s.html",
            "<!DOCTYPE html><html><body><style>function f(){}</style></body></html>",
        );
        let steps = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {p}"),
        )];
        let got = incomplete_mutation_reason(&TaskSpec::default(), &steps);
        assert!(
            got.contains("JavaScript filtrado dentro del <style>"),
            "{got}"
        );
        // CONTINUE en HTML y en no-HTML.
        let p = write_for_salvage(
            "salvage_incomplete",
            "m.html",
            "<!DOCTYPE html><html><body>parte<!-- CONTINUE --></body></html>",
        );
        let steps = vec![step(
            "write_file",
            &format!("Escritura parcial.\nRuta: {p}"),
        )];
        let got = incomplete_mutation_reason(&TaskSpec::default(), &steps);
        assert!(got.contains("sin crear scene.js"), "{got}");
        let p = write_for_salvage("salvage_incomplete", "n.txt", "trozo uno <!-- CONTINUE -->");
        let steps = vec![step(
            "write_file",
            &format!("Escritura parcial.\nRuta: {p}"),
        )];
        let got = incomplete_mutation_reason(&TaskSpec::default(), &steps);
        assert!(got.contains("los demás archivos del encargo"), "{got}");
        // Sin path: la rama ShouldContinueFileBuild.
        let steps = vec![step("edit_file", "No se ejecutó")];
        assert_eq!(
            incomplete_mutation_reason(&TaskSpec::default(), &steps),
            "La escritura sigue incompleta. Un solo HTML; apply_patch al marcador CONTINUE."
        );
        // Todo cerrado y sin quejas: cadena vacía.
        let p = write_for_salvage(
            "salvage_incomplete",
            "c.html",
            "<!DOCTYPE html><html><body>contenido estable y cerrado</body></html>",
        );
        let steps = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {p}"),
        )];
        assert_eq!(incomplete_mutation_reason(&TaskSpec::default(), &steps), "");
    }

    #[test]
    fn test_launcher_patch_nudge_y_should_keep_file_nudging() {
        let got = launcher_patch_nudge("C:\\t\\a.html");
        assert!(got.starts_with("Parche concreto:"));
        assert!(got.contains("Archivo: C:\\t\\a.html"));
        assert!(!launcher_patch_nudge("").contains("Archivo:"));

        let _dir = crate::tests_support::temp_dir("salvage_nudge");
        // Fuera de tarea de archivo: no empuja.
        assert!(!should_keep_file_nudging(&TaskSpec::default(), &[]));
        // Tarea de archivo sin path: empuja.
        assert!(should_keep_file_nudging(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                ..Default::default()
            },
            &[]
        ));
        // Con marcador CONTINUE: empuja.
        let p = write_for_salvage(
            "salvage_nudge",
            "m.html",
            "<!DOCTYPE html><html><body>parte<!-- CONTINUE --></body></html>",
        );
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        assert!(should_keep_file_nudging(&spec, &[]));
        // Cerrado y con escritura con éxito: no empuja.
        let p = write_for_salvage(
            "salvage_nudge",
            "c.html",
            "<!DOCTYPE html><html><body>contenido estable y cerrado</body></html>",
        );
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            prompt: "crea un archivo html".to_string(),
            ..Default::default()
        };
        let steps = vec![AgentToolStep {
            name: "write_file".to_string(),
            title: "w".to_string(),
            content: format!("Archivo escrito correctamente.\nRuta: {p}"),
            ..Default::default()
        }];
        assert!(!should_keep_file_nudging(&spec, &steps));
        // Cerrado pero con música pedida sin implementar: empuja.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            prompt: "musica".to_string(),
            ..Default::default()
        };
        assert!(should_keep_file_nudging(&spec, &steps));
    }

    #[test]
    fn test_extract_thought_code_chunk() {
        assert_eq!(extract_thought_code_chunk(""), "");
        // Valla con cuerpo ≥60.
        let codigo =
            "const N=15; const p=document.getElementById('x'); ctx.fillRect(0,0,10,10); let t=0;";
        let fence = format!("Pienso:\n```js\n{codigo}\n```");
        assert_eq!(extract_thought_code_chunk(&fence), codigo);
        // JS suelto sin valla por los marcadores del motor de audio.
        let suelto = "Nota: AudioContext crea el nodo: const ctx = new AudioContext(); ctx.resume(); gain.value = 1; oscillator.start(); listo.";
        let got = extract_thought_code_chunk(suelto);
        assert!(got.starts_with("Nota: AudioContext"), "{got}");
        assert!(got.contains("oscillator"));
        // Corto: no llega.
        assert_eq!(extract_thought_code_chunk("const a=1;"), "");
        // El recorte a 6000 es solo del camino sin valla (la valla devuelve el
        // cuerpo tal cual).
        let largo = format!("{} AudioContext", "y".repeat(6500));
        let got = extract_thought_code_chunk(&largo);
        assert_eq!(got.chars().count(), 6000);
    }

    #[test]
    fn test_insert_html_script_chunk() {
        let html = "<!DOCTYPE html><html><body>x</body></html>";
        // Chunk vacío: no toca nada.
        let (got, ok) = insert_html_script_chunk(html, "  ");
        assert!(!ok);
        assert_eq!(got, html);
        let chunk = "const N=15; document.getElementById('x').textContent=String(N);";
        // Inserción con envoltorio <script> antes de </body>.
        let (got, ok) = insert_html_script_chunk(html, chunk);
        assert!(ok);
        assert!(
            got.contains(&format!("<script>\n{chunk}\n</script>\n</body>")),
            "{got}"
        );
        // Duplicado por firma (48 runes): segunda pasada no inserta.
        let (got2, ok2) = insert_html_script_chunk(&got, chunk);
        assert!(!ok2);
        assert_eq!(got2, got);
        // Con marcador CONTINUE: se inserta justo delante, sin envoltorio.
        let con_marcador = "<!DOCTYPE html><html><body>parte<!-- CONTINUE --></body></html>";
        let (got, ok) = insert_html_script_chunk(con_marcador, chunk);
        assert!(ok);
        assert!(
            got.contains(&format!("{chunk}\n<!-- CONTINUE -->")),
            "{got}"
        );
        // Sin </body> pero con </html>: antes del cierre.
        let sin_body = "<html><p>hola</p></html>";
        let (got, ok) = insert_html_script_chunk(sin_body, chunk);
        assert!(ok);
        assert!(got.ends_with("</script>\n</html>"), "{got}");
        // Sin ninguno: al final.
        let (got, ok) = insert_html_script_chunk("<p>texto</p>", chunk);
        assert!(ok);
        assert!(got.ends_with(&format!("{chunk}\n</script>\n")), "{got}");
        // Chunk que ya trae <script>: sin doble envoltorio.
        let (got, _) = insert_html_script_chunk(
            "<html></html>",
            "<script>let q=1; q+=1; q+=2; q+=3; q+=4; q+=5; q+=6; q+=7; q+=8;</script>",
        );
        assert_eq!(got.matches("<script>").count(), 1, "{got}");
    }
    // — cortes_y_umbrales_units_test.go —

    #[test]
    fn test_insert_html_script_chunk_trozo_corto() {
        let hoja = "<html><body><p>uno</p><!-- CONTINUE --></body></html>";
        let (got, ok) = insert_html_script_chunk(hoja, "const n = 1;");
        assert!(ok && got.contains("const n = 1;"), "{got}");
        // El mismo trozo corto se vuelve a pegar: por debajo de los 24 runes
        // la señal no filtra.
        let (got2, ok2) = insert_html_script_chunk(&got, "const n = 1;");
        assert!(ok2, "el trozo de menos de 24 runes no filtra por señal");
        let _ = got2;
        // Ya con 24 runes o más, la señal compara.
        let largo = "const numero = 1; const letra = 'a';";
        let (segundo, ok2) = insert_html_script_chunk(hoja, largo);
        assert!(ok2 && segundo.contains(largo), "{segundo}");
        let (tercero, ok3) = insert_html_script_chunk(&segundo, largo);
        assert!(!ok3, "el trozo repetido no se vuelve a pegar");
        let _ = tercero;
        // Sin marcador, el javascript se viste con su <script>.
        let sin_marcador = "<html><body><p>uno</p></body></html>";
        let (got3, ok4) = insert_html_script_chunk(sin_marcador, "const m = 2;");
        assert!(ok4 && got3.contains("<script>"), "{got3}");
        // El chunk pelado, sin tocar.
        let (_, ok5) = insert_html_script_chunk(hoja, "   ");
        assert!(!ok5, "sin chunk, sin pegada");
    }
    // — descartes_y_cables_units_test.go —

    #[test]
    fn test_net_mutation_stats_descarta_no_mutantes() {
        let mk = |name: &str, content: &str, details: &str| AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            details: if details.is_empty() {
                None
            } else {
                Some(details.to_string())
            },
            ..Default::default()
        };
        let pasos = vec![
            mk(
                crate::natives::NATIVE_TOOL_READ_FILE,
                "Carpeta creada\n+9\n-9\nRuta: C:\t\\a.html",
                "",
            ),
            mk(
                crate::natives::NATIVE_TOOL_EDIT_FILE,
                "Archivo editado correctamente.\nRuta: C:\t\\a.html",
                "+abcde\n-fgh\n@@ -1,3 +1,3 @@\n+++ b/a.html\n--- a/a.html",
            ),
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "Escrito correctamente\n+wx\n-yz",
                "",
            ),
        ];
        let (anadidos, quitados) = net_mutation_stats(&pasos);
        assert_eq!((anadidos, quitados), (7, 5), "la cuenta neta");
        let (a, r) = net_mutation_stats(&[mk(
            crate::natives::NATIVE_TOOL_WRITE_FILE,
            "Error: sin cambios",
            "",
        )]);
        assert_eq!((a, r), (0, 0));
    }

    #[test]
    fn test_mutation_substance_missing_con_launcher() {
        let dir = crate::tests_support::temp_dir("salvage_launcher2");
        let hoja = format!("{}\\index.html", dir);
        std::fs::write(&hoja, "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>").unwrap();
        let con_launcher = TaskSpec {
            kind: crate::types::TaskKind::FileCreate,
            prompt: "haz un html con un launcher de 3 proyectos".to_string(),
            ..Default::default()
        };
        assert!(mutation_substance_missing(&con_launcher, &[], &hoja));
        let sin_pedido = TaskSpec {
            kind: crate::types::TaskKind::FileCreate,
            prompt: "no s\u{e9}".to_string(),
            ..Default::default()
        };
        assert!(!mutation_substance_missing(&sin_pedido, &[], &hoja));
        let pasos = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_EDIT_FILE.to_string(),
            content: "Archivo editado correctamente.".to_string(),
            details: Some(format!("{}\n{}", "x".repeat(90), "y".repeat(90))),
            ..Default::default()
        }];
        assert!(!mutation_substance_missing(&con_launcher, &pasos, ""));
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_should_keep_file_nudging_sin_sustancia() {
        let dir = crate::tests_support::temp_dir("salvage_nudge2");
        let hoja = format!("{}\\index.html", dir);
        std::fs::write(&hoja, "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            prompt: "mejora el html".to_string(),
            target_file: hoja.clone(),
            ..Default::default()
        };
        assert!(!should_keep_file_nudging(
            &TaskSpec {
                kind: TaskKind::Inspect,
                ..Default::default()
            },
            &[]
        ));
        assert!(should_keep_file_nudging(&spec, &[]));
        assert!(!should_keep_file_nudging(
            &spec,
            &[AgentToolStep {
                name: crate::natives::NATIVE_TOOL_EDIT_FILE.to_string(),
                content: format!("Archivo editado correctamente.\nRuta: {hoja}"),
                ..Default::default()
            }]
        ));
        assert!(should_keep_file_nudging(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "mejora el html".to_string(),
                ..Default::default()
            },
            &[]
        ));
    }

    #[test]
    fn test_extract_thought_code_chunk_hoja_y_sin_vallado() {
        assert_eq!(extract_thought_code_chunk(""), "");
        let hoja = "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>";
        let texto = format!("Pensó:\n```js\nconst a = 1;\n```\n```html\n{hoja}\n```");
        let got = extract_thought_code_chunk(&texto);
        assert!(got.contains("</html>"), "{got:?}");
        let sin_vallado = format!("const oscillator = 1; {}", "x".repeat(70));
        assert!(extract_thought_code_chunk(&sin_vallado).contains("oscillator"));
        assert_eq!(extract_thought_code_chunk("oscillator 1"), "");
        assert_eq!(extract_thought_code_chunk("prosa normal y corriente"), "");
    }
}
