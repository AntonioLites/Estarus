//! Espejo 1:1 de `internal/estaruscore/rules/turn_intent.go`.
//!
//! Clasificadores de intención que deciden si el lazo sigue, reanuda o
//! responde: go-ahead, continuación implícita, pregunta aclaratoria, pivote de
//! charla, y las puertas de historial (obra abierta, prompt pegajoso).

use crate::fs_helpers::{
    extract_absolute_dir_from_prompt, extract_folder_name, wants_create_file, wants_modify_file,
};
use crate::loop_helpers::{
    last_write_path_from_steps, prompt_needs_agent_tools, should_continue_file_build,
    tool_result_looks_truncated, tool_result_succeeded,
};
use crate::natives::{
    normalize_native_tool_name, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_CREATE_FOLDER,
    NATIVE_TOOL_DELETE_PATH, NATIVE_TOOL_EDIT_FILE, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP,
    NATIVE_TOOL_READ_FILE, NATIVE_TOOL_RENAME_PATH, NATIVE_TOOL_WRITE_FILE,
};
use crate::task_spec::{
    extract_file_path_from_text, file_exists, last_html_path_from_history, prompt_names_build_file,
};
use crate::types::AgentToolStep;
use crate::types_chat::CoworkMessage;

fn strip_go_ahead_punct(t: &str) -> String {
    t.chars()
        .filter(|c| {
            !matches!(
                c,
                '¡' | '!' | '¿' | '?' | '.' | ',' | '“' | '”' | '\'' | '"' | '«' | '»'
            )
        })
        .collect()
}

pub fn looks_like_go_ahead(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return false;
    }
    let t = strip_go_ahead_punct(&t).trim().to_string();
    let t = t
        .replace("adelane", "adelante")
        .replace("adelamte", "adelante")
        .replace("adelente", "adelante");
    match t.as_str() {
        "adelante" | "ok" | "vale" | "sí" | "si" | "yes" | "go" | "hazlo" | "sigue"
        | "continua" | "continúa" | "procede" | "dale" | "vamos" | "go ahead" | "do it"
        | "hazlo ya" | "sigue adelante" | "prueba" | "prueba ahora" | "pruébalo" | "pruebalo"
        | "inténtalo" | "intentalo" | "intenta ahora" | "try now" | "retry" => return true,
        _ => {}
    }
    if t.starts_with("prueba ") || t.starts_with("inténtalo") || t.starts_with("intentalo") {
        return true;
    }
    // "continua de nuevo", "continúa por favor", etc.
    if t.starts_with("continua")
        || t.starts_with("continúa")
        || t.contains(" continua")
        || t.contains(" continúa")
    {
        return true;
    }
    t.contains("adelante") || t.contains("go ahead")
}

pub fn looks_like_asks_where_is_the_file(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let asks_where = lower.contains("dónde") || lower.contains("donde") || lower.contains("falta");
    let asks_file =
        lower.contains("archivo") || lower.contains("html") || lower.contains("fichero");
    asks_where && asks_file
}

pub fn looks_like_chit_chat_pivot(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    for marker in [
        "gracias",
        "thanks",
        "poema",
        "chiste",
        "quién te",
        "quien te",
        "hola",
        "buenos días",
        "buenas tardes",
        "buenas noches",
    ] {
        if lower.contains(marker) {
            return true;
        }
    }
    false
}

// LooksLikeNewTaskRequest detects a fresh task ask that must supersede the
// sticky session objective. turn2-0157/0159: «Perfecto. Añade ahora un
// historial debajo del contador…» heredaba el objetivo del turno 1. Solo una
// petición nueva con intención de mutación refresca el objetivo; «sigue»,
// «gracias», «continúa» y las reanudaciones mantienen el pegajoso.
pub fn looks_like_new_task_request(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if !prompt_needs_agent_tools(t) {
        return false;
    }
    if looks_like_go_ahead(t)
        || looks_like_implicit_continue(t)
        || looks_like_chit_chat_pivot(t)
        || looks_like_clarifying_question(t)
    {
        return false;
    }
    true
}

pub fn looks_like_clarifying_question(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed == "?"
        || looks_like_go_ahead(trimmed)
        || looks_like_implicit_continue(trimmed)
    {
        return false;
    }
    if looks_like_asks_where_is_the_file(trimmed) {
        return false;
    }
    let lower = trimmed.to_lowercase();
    if wants_create_file(&lower) || wants_modify_file(&lower) {
        return false;
    }
    let markers = [
        "qué error",
        "que error",
        "qué fall",
        "que fall",
        "errores",
        "explica",
        "explícame",
        "explicame",
        "por qué",
        "porque ",
        "qué pasó",
        "que paso",
        "qué hiciste",
        "que hiciste",
        "cuáles son",
        "cuales son",
        "qué significa",
        "que significa",
        "detalla",
        "más info",
        "mas info",
        "qué es eso",
        "que es eso",
        "por qué paraste",
        "porque paraste",
        "qué repetía",
        "que repetia",
        "what error",
        "which error",
        "why did",
        "what happened",
    ];
    for marker in markers {
        if lower.contains(marker) {
            return true;
        }
    }
    if trimmed.ends_with('?') && trimmed.chars().count() <= 72 {
        return true;
    }
    false
}

pub fn looks_like_implicit_continue(text: &str) -> bool {
    let stripped: String = text
        .trim()
        .chars()
        .filter(|c| !matches!(c, '?' | '!' | '¿' | '.' | ',' | '…' | ' '))
        .collect();
    let t = stripped.trim().to_lowercase();
    if t.is_empty() {
        return false;
    }
    match t.as_str() {
        "entonces" | "yahora" | "ybien" | "sigue" | "siguiente" | "continua" | "continúa"
        | "adelante" | "ok" | "vale" | "bien" | "aver" | "retry" | "reintenta" | "otra vez" => true,
        _ => t.starts_with("continua") || t.starts_with("continúa"),
    }
}

pub fn looks_like_explicit_explain_request(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    for marker in [
        "explica",
        "explícame",
        "explicame",
        "por qué",
        "porque ",
        "porque?",
        "qué error",
        "que error",
        "qué fall",
        "que fall",
        "qué pasó",
        "que paso",
        "qué hiciste",
        "que hiciste",
        "qué significa",
        "que significa",
        "what error",
        "why did",
        "what happened",
    ] {
        if lower.contains(marker) {
            return true;
        }
    }
    false
}

pub fn history_has_open_file_work(history: &[CoworkMessage]) -> bool {
    let mut path = last_html_path_from_history(history);
    if path.is_empty() {
        for message in history.iter().rev() {
            if message.role != "tool" && message.role != "assistant" {
                continue;
            }
            let p = extract_file_path_from_text(&message.content);
            if !p.is_empty() && crate::task_spec::looks_like_html_path(&p) {
                path = p;
                break;
            }
        }
    }
    if path.is_empty() {
        return false;
    }
    let mut had_file_tools = false;
    for message in history.iter().rev() {
        if message.role != "tool" {
            continue;
        }
        let name = normalize_native_tool_name(message.tool_name.as_deref().unwrap_or(""));
        match name.as_str() {
            NATIVE_TOOL_READ_FILE
            | NATIVE_TOOL_GREP
            | NATIVE_TOOL_FIND
            | NATIVE_TOOL_APPLY_PATCH
            | NATIVE_TOOL_EDIT_FILE
            | NATIVE_TOOL_WRITE_FILE
            | "fs_write" => {
                had_file_tools = true;
            }
            _ => {}
        }
        if had_file_tools {
            break;
        }
    }
    if !had_file_tools {
        return false;
    }
    for message in history.iter().rev() {
        if message.role != "assistant" {
            continue;
        }
        let lower = message.content.trim().to_lowercase();
        if lower.is_empty() {
            continue;
        }
        for marker in [
            "no se terminó",
            "no se termino",
            "revisa acciones",
            "continúa",
            "continua",
            "límite de seguridad",
            "limite de seguridad",
            "no quedó el archivo",
            "no quedo el archivo",
            "parche fue demasiado pequeño",
            "objetivo sigue sin cumplirse",
        ] {
            if lower.contains(marker) {
                return true;
            }
        }
        return false;
    }
    true
}

pub fn should_resume_file_work_instead_of_clarify(user: &str, history: &[CoworkMessage]) -> bool {
    if !history_has_open_file_work(history) {
        return false;
    }
    if looks_like_go_ahead(user) || looks_like_implicit_continue(user) {
        return true;
    }
    if looks_like_explicit_explain_request(user) {
        return false;
    }
    let trimmed = user.trim();
    if trimmed.ends_with('?') && trimmed.chars().count() <= 32 {
        return true;
    }
    false
}

pub fn history_needs_agent_tools(history: &[CoworkMessage]) -> bool {
    for message in history.iter().rev() {
        if message.role != "user" {
            continue;
        }
        if prompt_needs_agent_tools(&message.content) {
            return true;
        }
    }
    false
}

pub fn pending_create_prompt(prompt: &str, history: &[CoworkMessage]) -> String {
    let lower = prompt.trim().to_lowercase();
    // "continua" / "?" must keep the folder-named task, not a later "añade música" alone.
    if looks_like_go_ahead(prompt) || looks_like_implicit_continue(prompt) || prompt.trim() == "?" {
        let prior = prior_file_task_prompt(history);
        if !prior.is_empty() {
            let enhance = last_enhance_follow_up(history);
            if !enhance.is_empty() {
                return format!("{prior}\n\n[Seguimiento]: {enhance}")
                    .trim()
                    .to_string();
            }
            return prior;
        }
    }
    if wants_create_file(&lower) || wants_modify_file(&lower) {
        // Follow-ups like "añádele música" still wantModifyFile, but must NOT
        // replace the earlier prompt that named the folder (Hermes: sticky task context).
        if file_task_names_destination(prompt, &lower) {
            return prompt.to_string();
        }
        let prior = prior_file_task_prompt(history);
        if !prior.is_empty() {
            let joined = format!("{prior}\n\n[Seguimiento]: {}", prompt.trim());
            return joined.trim().to_string();
        }
        return prompt.to_string();
    }
    for message in history.iter().rev() {
        if message.role != "user" {
            continue;
        }
        let h = message.content.to_lowercase();
        if !(wants_create_file(&h) || wants_modify_file(&h)) {
            continue;
        }
        if file_task_names_destination(&message.content, &h) {
            return message.content.clone();
        }
        let prior = prior_file_task_prompt(history);
        if !prior.is_empty() {
            let joined = format!("{prior}\n\n[Seguimiento]: {}", message.content.trim());
            return joined.trim().to_string();
        }
        return message.content.clone();
    }
    prompt.to_string()
}

pub fn last_enhance_follow_up(history: &[CoworkMessage]) -> String {
    for message in history.iter().rev() {
        if message.role != "user" {
            continue;
        }
        if looks_like_go_ahead(&message.content)
            || looks_like_implicit_continue(&message.content)
            || looks_like_clarifying_question(&message.content)
        {
            continue;
        }
        let lower = message.content.to_lowercase();
        if (crate::task_spec::looks_like_enhance_follow_up(&message.content)
            || wants_modify_file(&lower))
            && !file_task_names_destination(&message.content, &lower)
        {
            return message.content.trim().to_string();
        }
    }
    String::new()
}

pub fn file_task_names_destination(prompt: &str, lower: &str) -> bool {
    if !extract_absolute_dir_from_prompt(prompt).is_empty() {
        return true;
    }
    if !extract_folder_name(prompt, lower).is_empty() {
        return true;
    }
    false
}

pub fn prior_file_task_prompt(history: &[CoworkMessage]) -> String {
    for message in history.iter().rev() {
        if message.role != "user" {
            continue;
        }
        let h = message.content.to_lowercase();
        if !(wants_create_file(&h) || wants_modify_file(&h)) {
            continue;
        }
        if file_task_names_destination(&message.content, &h)
            || !crate::task_spec::sticky_html_path_from_history(history).is_empty()
        {
            return message.content.clone();
        }
    }
    String::new()
}

pub fn turn_needs_agent_tools(prompt: &str, history: &[CoworkMessage]) -> bool {
    if looks_like_clarifying_question(prompt) {
        return false;
    }
    if prompt_needs_agent_tools(prompt) {
        return true;
    }
    if !history_needs_agent_tools(history) {
        return false;
    }
    if looks_like_chit_chat_pivot(prompt) {
        return false;
    }
    if looks_like_go_ahead(prompt) || looks_like_asks_where_is_the_file(prompt) {
        return true;
    }
    if prompt.trim().chars().count() <= 48
        && wants_create_file(&pending_create_prompt(prompt, history).to_lowercase())
    {
        return true;
    }
    false
}

pub fn agent_round_requires_tools(building: bool, needs_tools: bool, wrote_file: bool) -> bool {
    building || (needs_tools && !wrote_file)
}

// StepsContainFileWriteWork responde «¿se ESCRIBIÓ contenido en disco?» (el
// encargo pidió una página/archivo; una carpeta vacía no lo satisface — pin
// TestGoAheadFollowUpKeepsFileTask: mkdir no cierra una tarea create-html).
pub fn steps_contain_file_write_work(steps: &[AgentToolStep]) -> bool {
    steps.iter().any(file_write_step_succeeded)
}

fn file_write_step_succeeded(step: &AgentToolStep) -> bool {
    match normalize_native_tool_name(&step.name).as_str() {
        NATIVE_TOOL_WRITE_FILE | NATIVE_TOOL_EDIT_FILE | NATIVE_TOOL_APPLY_PATCH | "fs_write" => {
            tool_result_succeeded(&step.content)
        }
        _ => false,
    }
}

// StepsContainSuccessfulFileMutation responde «¿CAMBIÓ el disco?» — incluye
// renombrar, borrar y crear carpetas, además de escribir. org-0162: tres
// fs_rename y un delete_path ejecutados y el guarda de MutationExpected decía
// «el modelo solo devolvió texto» porque solo entendía de escrituras.
// (StepsContainFileWriteWork sigue mirando SOLO escrituras: son preguntas
// distintas, no una delegación.)
pub fn steps_contain_successful_file_mutation(steps: &[AgentToolStep]) -> bool {
    for step in steps {
        let name = normalize_native_tool_name(&step.name);
        match name.as_str() {
            NATIVE_TOOL_CREATE_FOLDER | NATIVE_TOOL_DELETE_PATH | NATIVE_TOOL_RENAME_PATH => {
                if tool_result_succeeded(&step.content) {
                    return true;
                }
            }
            _ => {
                if file_write_step_succeeded(step) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn prompt_wants_file_on_disk(prompt: &str, history: &[CoworkMessage]) -> bool {
    let mut src = pending_create_prompt(prompt, history).trim().to_lowercase();
    if src.is_empty() {
        src = prompt.trim().to_lowercase();
    }
    wants_create_file(&src) || wants_modify_file(&src)
}

pub fn file_task_still_open(
    prompt: &str,
    history: &[CoworkMessage],
    steps: &[AgentToolStep],
) -> bool {
    if should_continue_file_build(steps) {
        return true;
    }
    // User is asking about prior work — answer; don't pretend the build is still the active order.
    if looks_like_clarifying_question(prompt) {
        return false;
    }
    if !prompt_wants_file_on_disk(prompt, history) {
        return false;
    }
    !steps_contain_file_write_work(steps)
}

// FileBuildVisiblyOpen es la puerta de los turnos de clase genérica: informa
// de si queda trabajo de archivo manifiestamente a medio hacer en disco.
pub fn file_build_visibly_open(
    prompt: &str,
    history: &[CoworkMessage],
    steps: &[AgentToolStep],
) -> bool {
    // El charla-pivot no corta cuando el nombre del destino está en el
    // enunciado («buscador de chistes, en chistes.html»): hay una escritura
    // bajo sospecha, no una broma.
    if (looks_like_chit_chat_pivot(prompt) && !prompt_names_build_file(&prompt.to_lowercase()))
        || looks_like_clarifying_question(prompt)
        || looks_like_asks_where_is_the_file(prompt)
    {
        return false;
    }
    for step in steps {
        let c = step.content.trim();
        let lower = c.to_lowercase();
        if c.starts_with("ERROR")
            || c.starts_with("Error")
            || lower.contains("escritura parcial")
            || lower.contains("edición parcial")
            || lower.contains("parche parcial")
            || tool_result_looks_truncated(&step.content)
        {
            return false; // el turno ya se rindió o falló: empujar rellena el contexto
        }
    }
    let mut path = last_write_path_from_steps(steps);
    if path.is_empty() {
        path = last_html_path_from_history(history);
    }
    if path.is_empty() || !file_exists(&path) {
        return false;
    }
    // v0.1.94 (E5 «chistes», clase TaskNone/TaskGeneral): FileLooksComplete
    // solo ve marcadores, esqueletos y recortes. Aquí las puertas
    // deterministas del disco tienen que venir a esta puerta: marcador
    // CONTINUE, balance muerto, motor inerte.
    if !crate::done::file_looks_complete(&path) {
        return true;
    }
    if !crate::goal::fix_unbalanced_script_blocks(&path).is_empty() {
        return true;
    }
    if !crate::goal::fix_dead_render_engine(&path).is_empty() {
        return true;
    }
    if !crate::goal::fix_unstarted_canvas_engine(&path, prompt).is_empty() {
        return true;
    }
    false
}

pub fn prior_tool_context_from_history(history: &[CoworkMessage]) -> String {
    let mut lines: Vec<String> = Vec::with_capacity(8);
    let mut wrote = false;
    for message in history {
        if message.role != "tool" {
            continue;
        }
        let name = normalize_native_tool_name(message.tool_name.as_deref().unwrap_or(""));
        if name.is_empty() || name == "thought" {
            continue;
        }
        let mut title = message
            .tool_title
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            title = name.clone();
        }
        let mut clip = message.content.trim().to_string();
        let runes: Vec<char> = clip.chars().collect();
        if runes.len() > 360 {
            clip = runes[..360].iter().collect::<String>() + "…";
        }
        lines.push(format!("- {title}: {clip}"));
        match name.as_str() {
            NATIVE_TOOL_WRITE_FILE
            | NATIVE_TOOL_EDIT_FILE
            | NATIVE_TOOL_APPLY_PATCH
            | "fs_write"
                if !clip.to_lowercase().starts_with("error") =>
            {
                wrote = true;
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    if lines.len() > 8 {
        lines = lines[lines.len() - 8..].to_vec();
    }
    let mut b = String::new();
    b.push_str("Acciones de turnos anteriores (ya ejecutadas; no las repitas si no hace falta):\n");
    for line in &lines {
        b.push_str(line);
        b.push('\n');
    }
    if !wrote {
        b.push_str("No hay ningún archivo escrito todavía. Si el usuario pidió crear uno, llama write_file ahora. Prohibido responder solo «Listo.».\n");
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::natives::NATIVE_TOOL_DELETE_PATH;

    fn msg(role: &str, content: &str, tool_name: &str) -> CoworkMessage {
        CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_name: if tool_name.is_empty() {
                None
            } else {
                Some(tool_name.to_string())
            },
            ..Default::default()
        }
    }

    fn step(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_looks_like_go_ahead_ramifications() {
        for s in [
            "adelante",
            "ok",
            "vale",
            "sí",
            "prueba ahora",
            "continua de nuevo",
            "go ahead",
            "OK.",
            "¡vale!",
            "inténtalo",
            "hazlo ya",
        ] {
            assert!(looks_like_go_ahead(s), "{s} es go-ahead");
        }
        for s in ["", "xyz", "¿qué error dio?"] {
            assert!(!looks_like_go_ahead(s), "{s} no es go-ahead");
        }
        // Erratas típicas plegadas (líneas 18-20).
        for s in ["adelane", "adelamte", "adelente"] {
            assert!(looks_like_go_ahead(s), "{s} plegada a adelante");
        }
    }

    #[test]
    fn test_clasificadores_cortos() {
        assert!(looks_like_asks_where_is_the_file("¿dónde está el archivo?"));
        assert!(looks_like_asks_where_is_the_file("donde queda el html"));
        assert!(!looks_like_asks_where_is_the_file("¿dónde?"));
        assert!(!looks_like_asks_where_is_the_file("el archivo"));
        for s in [
            "gracias",
            "hola",
            "buenos días",
            "cuéntame un chiste",
            "who are you? quién te crees",
        ] {
            assert!(looks_like_chit_chat_pivot(s), "{s} es charla");
        }
        assert!(!looks_like_chit_chat_pivot("crea un html"));
        assert!(!looks_like_chit_chat_pivot(""));
        assert!(looks_like_implicit_continue("sigue"));
        assert!(looks_like_implicit_continue("continua por favor"));
        assert!(looks_like_implicit_continue("entonces"));
        // Contrato medido: el replacer quita los espacios ANTES del switch, así
        // que la entrada "otra vez" (con espacio) es inalcanzable → false.
        assert!(!looks_like_implicit_continue("otra vez"));
        assert!(!looks_like_implicit_continue(""));
        assert!(!looks_like_implicit_continue("xyz"));
        for s in [
            "explica",
            "¿por qué falló?",
            "qué error dio",
            "what happened",
        ] {
            assert!(
                looks_like_explicit_explain_request(s),
                "{s} pide explicación"
            );
        }
        assert!(!looks_like_explicit_explain_request("xyz"));
        assert!(!looks_like_explicit_explain_request(""));
    }

    #[test]
    fn test_clarify_y_nueva_tarea() {
        assert!(looks_like_clarifying_question("¿qué error dio?"));
        assert!(looks_like_clarifying_question("explica el fallo"));
        assert!(looks_like_clarifying_question("¿más info?"));
        // «?» suelta, dónde-está y verbos de mutación NO son aclaratorias.
        assert!(!looks_like_clarifying_question("?"));
        assert!(!looks_like_clarifying_question("¿dónde está el archivo?"));
        assert!(!looks_like_clarifying_question("crea un archivo html"));
        assert!(!looks_like_clarifying_question("arregla el html"));
        // Pregunta larga (>72 runes) sin marcador: no.
        let larga = format!("{}?", "x".repeat(80));
        assert!(!looks_like_clarifying_question(&larga));
        // Nueva tarea: petición con verbos que no sea go-ahead/charla/pregunta.
        assert!(looks_like_new_task_request(
            "crea un html en la carpeta apuntes"
        ));
        for s in ["", "sigue", "gracias", "¿qué error dio?"] {
            assert!(!looks_like_new_task_request(s), "{s} no es tarea nueva");
        }
    }

    #[test]
    fn test_agent_round_requires_tools() {
        assert!(agent_round_requires_tools(true, false, true));
        assert!(agent_round_requires_tools(false, true, false));
        assert!(!agent_round_requires_tools(false, true, true));
        assert!(!agent_round_requires_tools(false, false, false));
    }

    #[test]
    fn test_historias_abiertas_y_reanudacion() {
        let dir = crate::tests_support::temp_dir("turn_intent_historias");
        let html_path = format!("{}\\index.html", dir);
        std::fs::write(
            &html_path,
            "<!DOCTYPE html><html><body>cerrado</body></html>",
        )
        .unwrap();
        let abierta = vec![
            msg("user", &format!("crea un html en la carpeta {dir}"), ""),
            msg("tool", "Contenido (7 caracteres)", "read_file"),
            msg(
                "tool",
                &format!("Archivo escrito correctamente.\nRuta: {html_path}"),
                "write_file",
            ),
            msg("assistant", "No se terminó la tarea.", ""),
        ];
        assert!(history_has_open_file_work(&abierta));
        let cerrada = vec![
            msg("user", &format!("crea un html en la carpeta {dir}"), ""),
            msg(
                "tool",
                &format!("Archivo escrito correctamente.\nRuta: {html_path}"),
                "write_file",
            ),
            msg("assistant", "Listo. Archivo cerrado.", ""),
        ];
        assert!(!history_has_open_file_work(&cerrada));
        assert!(!history_has_open_file_work(&[msg(
            "user",
            "¿qué hora es?",
            ""
        )]));
        // Historia con herramienta de archivo pero SIN assistant de cierre: abierta.
        let sin_assistant = vec![
            msg("user", &format!("crea un html en la carpeta {dir}"), ""),
            msg(
                "tool",
                &format!("Archivo escrito correctamente.\nRuta: {html_path}"),
                "write_file",
            ),
        ];
        assert!(history_has_open_file_work(&sin_assistant));
        // Herramienta de solo-lectura con assistant sin marcador: no abierta.
        assert!(!history_has_open_file_work(&vec![
            msg("user", &format!("crea un html en la carpeta {dir}"), ""),
            msg("tool", "3 archivos", "list_dir"),
            msg("assistant", "Listo.", ""),
        ]));
        // Reanudación: sobre historia abierta.
        assert!(should_resume_file_work_instead_of_clarify(
            "sigue", &abierta
        ));
        assert!(should_resume_file_work_instead_of_clarify(
            "¿qué hay?",
            &abierta
        ));
        assert!(!should_resume_file_work_instead_of_clarify(
            "explica el fallo",
            &abierta
        ));
        assert!(!should_resume_file_work_instead_of_clarify("sigue", &[]));
    }

    #[test]
    fn test_history_needs_prompt_wants_file_on_disk() {
        let h = vec![
            msg("user", "¿qué hora es?", ""),
            msg("assistant", "Las tres.", ""),
            msg("user", "crea un archivo html", ""),
        ];
        assert!(history_needs_agent_tools(&h));
        assert!(!history_needs_agent_tools(&[
            msg("user", "gracias", ""),
            msg("assistant", "", "")
        ]));
        assert!(prompt_wants_file_on_disk("añádele música", &h));
        assert!(!prompt_wants_file_on_disk("gracias", &[]));
    }

    #[test]
    fn test_pending_create_prompt_pegajoso() {
        let prior = "crea un html en la carpeta apuntes";
        let h = vec![
            msg("user", prior, ""),
            msg("assistant", "Listo.", ""),
            msg("user", "añade música", ""),
        ];
        // Go-ahead: devuelve el previo con el seguimiento pegado.
        assert_eq!(
            pending_create_prompt("continúa", &h),
            format!("{prior}\n\n[Seguimiento]: añade música")
        );
        // El propio prompt con destino nombrado manda sobre el historial.
        assert_eq!(
            pending_create_prompt("crea un html en la carpeta notas", &[]),
            "crea un html en la carpeta notas"
        );
        // Seguimiento sin destino: previo + seguimiento.
        assert_eq!(
            pending_create_prompt("mejora el estilo", &h),
            format!("{prior}\n\n[Seguimiento]: mejora el estilo")
        );
        // Sin historial, el propio prompt.
        assert_eq!(pending_create_prompt("hola", &[]), "hola");
        // '?' suelta conserva la tarea previa.
        assert_eq!(
            pending_create_prompt("?", &h),
            format!("{prior}\n\n[Seguimiento]: añade música")
        );
        // Prompt sin verbos de archivo: busca el último user con verbo y lo
        // devuelve tal cual si no hay previo con destino.
        let h_sin_destino = vec![
            msg("user", "¿qué hora es?", ""),
            msg("user", "crea un archivo html", ""),
        ];
        assert_eq!(
            pending_create_prompt("x", &h_sin_destino),
            "crea un archivo html"
        );
    }

    #[test]
    fn test_last_enhance_follow_up_y_file_task_names_destination() {
        let h = vec![
            msg("user", "crea un html en la carpeta apuntes", ""),
            msg("user", "sigue", ""),
            msg("user", "añade música", ""),
        ];
        assert_eq!(last_enhance_follow_up(&h), "añade música");
        assert_eq!(last_enhance_follow_up(&[msg("user", "gracias", "")]), "");
        assert!(file_task_names_destination(
            "crea un html en la carpeta apuntes",
            "crea un html en la carpeta apuntes"
        ));
        assert!(!file_task_names_destination("hola", "hola"));
    }

    #[test]
    fn test_turn_needs_agent_tools_ramas() {
        assert!(!turn_needs_agent_tools("¿qué error dio?", &[]));
        assert!(turn_needs_agent_tools("crea un html", &[]));
        let h = vec![msg("user", "crea un html en la carpeta apuntes", "")];
        assert!(!turn_needs_agent_tools("gracias", &h));
        assert!(turn_needs_agent_tools("sigue", &h));
        assert!(turn_needs_agent_tools("y ahora", &h));
        assert!(!turn_needs_agent_tools("xyz", &[]));
    }

    #[test]
    fn test_file_task_still_open_y_file_build_visibly_open() {
        let dir = crate::tests_support::temp_dir("turn_intent_still_open");
        let con_marker = format!("{}\\m.html", dir);
        let sin_cerrar = "<!DOCTYPE html><html><body>parte<!-- CONTINUE --></body></html>";
        let completo = "<!DOCTYPE html><html><body>contenido estable y cerrado</body></html>";
        std::fs::write(&con_marker, sin_cerrar).unwrap();
        assert!(file_task_still_open(
            "crea un html",
            &[],
            &[step(
                "write_file",
                &format!("Escritura parcial.\nRuta: {con_marker}")
            )],
        ));
        assert!(!file_task_still_open("¿qué error dio?", &[], &[]));
        assert!(!file_task_still_open("gracias", &[], &[]));
        assert!(!file_task_still_open(
            "crea un html",
            &[],
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {}\\c.html", dir)
            )],
        ));
        // FileBuildVisiblyOpen por el camino del disco:
        assert!(file_build_visibly_open(
            "haz la escena",
            &[],
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {con_marker}")
            )],
        ));
        let cerrado_path = format!("{}\\cerrado.html", dir);
        assert!(!file_build_visibly_open(
            "haz la escena",
            &[],
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {cerrado_path}")
            )],
        ));
        std::fs::write(&cerrado_path, completo).unwrap();
        assert!(!file_build_visibly_open(
            "haz la escena",
            &[],
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {cerrado_path}")
            )],
        ));
        assert!(!file_build_visibly_open(
            "haz la escena",
            &[],
            &[step("write_file", "Error: no se pudo escribir")],
        ));
        assert!(!file_build_visibly_open("gracias", &[], &[]));
        // Ruta del último paso inexistente en disco → no abierta.
        assert!(!file_build_visibly_open(
            "haz la escena",
            &[],
            &[step(
                "write_file",
                &format!(
                    "Archivo escrito correctamente.\nRuta: {}\\no-existe.html",
                    dir
                )
            )],
        ));
        // Charla PERO con nombre de destino: sigue la puerta del disco.
        assert!(file_build_visibly_open(
            "gracias, en escena.html",
            &[],
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {con_marker}")
            )],
        ));
    }

    #[test]
    fn test_prior_tool_context_from_history() {
        // Sin tools: cadena vacía.
        assert_eq!(
            prior_tool_context_from_history(&[msg("user", "hola", "")]),
            ""
        );
        // Solo lectura: cabecera + líneas + nota de «no hay archivo escrito».
        let h = vec![
            msg("tool", "3 archivos", "thought"),
            msg("tool", "3 archivos", "list_dir"),
            msg("tool", "Contenido (4 caracteres)", "read_file"),
        ];
        let got = prior_tool_context_from_history(&h);
        assert!(got.starts_with("Acciones de turnos anteriores"));
        assert!(got.contains("- list_dir: 3 archivos"));
        assert!(!got.contains("thought"));
        assert!(got.contains("No hay ningún archivo escrito todavía"));
        // Con escritura con éxito: sin nota; thought fuera; recorte a 8 y a 360.
        let mut many: Vec<CoworkMessage> = Vec::new();
        for _ in 0..10 {
            many.push(msg("tool", "ok", "list_dir"));
        }
        many.push(msg("tool", "Archivo escrito correctamente.", "write_file"));
        let got = prior_tool_context_from_history(&many);
        assert!(!got.contains("No hay ningún archivo escrito"));
        let n = got.matches('\n').count() - 1;
        assert_eq!(n, 8);
        let largo = "x".repeat(400);
        let got = prior_tool_context_from_history(&[msg("tool", &largo, "grep")]);
        assert!(got.contains("…\n"));
        assert!(!got.contains(&"x".repeat(361)));
    }

    // fs_mutation_steps_test.go — org-0162.
    #[test]
    fn test_fs_actions_count_as_successful_mutations() {
        let steps = vec![
            step("fs_rename", "Renombrado correctamente.\nDe: .../IMG_0001.jpg\nA: .../foto-1.jpg\nConfirma al usuario en español."),
            step("fs_rename", "Renombrado correctamente.\nDe: .../IMG_0002.jpg\nA: .../foto-2.jpg\nConfirma al usuario en español."),
            step(NATIVE_TOOL_DELETE_PATH, "Enviado a la Papelera de reciclaje (archivo «notas.txt»). Ruta original: .../notas.txt\nConfirma al usuario en español."),
        ];
        assert!(steps_contain_successful_file_mutation(&steps));
        assert!(!steps_contain_successful_file_mutation(&[step(
            "fs_rename",
            "ERROR al renombrar a.jpg → b.jpg: acceso denegado"
        )]));
        assert!(!steps_contain_successful_file_mutation(&[step(
            "read_file",
            "Contenido de ..."
        )]));
    }
    // — descartes_y_cables_units_test.go —

    #[test]
    fn test_looks_like_go_ahead_con_prefijo() {
        for s in ["prueba con el canvas", "inténtalo ya", "intentalo ahora"] {
            assert!(looks_like_go_ahead(s), "{s:?} es go-ahead por prefijo");
        }
        assert!(looks_like_go_ahead("dale"));
        assert!(looks_like_go_ahead("sigue adelante"));
        assert!(looks_like_go_ahead("continua de nuevo"));
        assert!(!looks_like_go_ahead(""));
        assert!(!looks_like_go_ahead("tres cuarenta y dos"));
    }

    #[test]
    fn test_history_has_open_file_work_sin_herramientas() {
        let msg = |role: &str, content: &str, tool: &str| CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_name: if tool.is_empty() {
                None
            } else {
                Some(tool.to_string())
            },
            ..Default::default()
        };
        let sin_herramientas = vec![msg("assistant", "Creado C:\t\\apuntes\\index.html", "")];
        assert!(!history_has_open_file_work(&sin_herramientas));
        let con_herramientas = vec![
            msg("user", "crea un html en la carpeta apuntes", ""),
            msg(
                "tool",
                "Archivo escrito correctamente.\nRuta: C:\t\\apuntes\\index.html",
                crate::natives::NATIVE_TOOL_WRITE_FILE,
            ),
        ];
        assert!(history_has_open_file_work(&con_herramientas));
        let con_asistente_vacio = vec![
            msg("user", "crea un html en la carpeta apuntes", ""),
            msg(
                "tool",
                "Archivo escrito correctamente.\nRuta: C:\t\\apuntes\\index.html",
                crate::natives::NATIVE_TOOL_WRITE_FILE,
            ),
            msg("assistant", "", ""),
        ];
        assert!(history_has_open_file_work(&con_asistente_vacio));
        assert!(!history_has_open_file_work(&[]));
    }

    /// TestPromptWantsFileOnDiskCaeAlPrompt (infer_anclas_units_test.go) fija
    /// el salto del historial al propio prompt (turn_intent.go:391) cuando el
    /// pending llega vacío.
    #[test]
    fn test_prompt_wants_file_on_disk_cae_al_prompt() {
        // El historial con el mensaje pelado no aporta nada y manda el prompt.
        let sin_nada = vec![CoworkMessage {
            role: "user".to_string(),
            content: "   ".to_string(),
            ..Default::default()
        }];
        assert!(
            prompt_wants_file_on_disk("crea un archivo", &sin_nada),
            "debe caer al prompt y leer la creación"
        );
        // Con el pending del historial, ese manda (el prompt pelado no lo toca).
        let con_pending = vec![CoworkMessage {
            role: "user".to_string(),
            content: "modifica el css".to_string(),
            ..Default::default()
        }];
        assert!(
            prompt_wants_file_on_disk("y ahora", &con_pending),
            "el pending del historial manda"
        );
        // Ni una cosa ni la otra: las dos fuentes vacías dan false.
        assert!(
            !prompt_wants_file_on_disk("", &[]),
            "sin fuentes no hay petición"
        );
        assert!(
            !prompt_wants_file_on_disk("¿qué es un canvas?", &[]),
            "una pregunta conceptual no pide fichero"
        );
    }

    /// TestV94OpenMarkersBlockDoneAnyClass (v94_named_file_test.go, pendiente
    /// A): el cierre «done» en una clase NO-file tiene que negarse cuando el
    /// archivo bajo construcción quedó abierto. FileBuildVisiblyOpen es la
    /// puerta del lazo para esa vía; cubre marcador CONTINUE y balance muerto.
    #[test]
    fn test_v94_open_markers_block_done_any_class() {
        let dir = crate::tests_support::temp_dir("ti_v94open");
        let path = format!("{}\\{}", dir, "chistes.html");
        // HTML cerrado por fuera pero con el array abierto dentro del <script>
        // y un marcador CONTINUE: la forma engaña a FileLooksComplete, no al
        // detector de balance.
        let broken = "<!DOCTYPE html>\n<html><head><title>Chistes</title><style>\nbody { font-family: sans-serif; } /* CONTINUE */\n</style></head>\n<body><main>Buscador\n<!-- CONTINUE -->\n</main>\n<script>\nconst jokes = [\n</script>\n</body></html>\n";
        std::fs::write(&path, broken).unwrap();
        let steps = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
            content: format!("Escrito correctamente: 210 bytes en {path}.\nRuta: {path}"),
            ..Default::default()
        }];
        assert!(
            file_build_visibly_open(
                "una pagina html con un buscador de chistes, en chistes.html",
                &[],
                &steps
            ),
            "chistes.html abierto (marcadores + script desbalanceado) debe impedir el cierre 'done'"
        );

        // Un HTML sano con un solo marcador consumido: ya no está abierto.
        let closed = "<!DOCTYPE html>\n<html><head><title>Lista</title><style>\nbody { color: #222; background: #fafafa; font-family: sans-serif; }\n</style></head>\n<body><main>Lista de la compra: leche, pan, huevos, café y aceite.</main>\n<script>\nfunction sumar(a, b) { return a + b; }\n</script>\n</body></html>\n";
        let path2 = format!("{}\\{}", dir, "lista.html");
        std::fs::write(&path2, closed).unwrap();
        let steps2 = vec![AgentToolStep {
            name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
            content: format!("Escrito correctamente: 180 bytes en {path2}.\nRuta: {path2}"),
            ..Default::default()
        }];
        assert!(
            !file_build_visibly_open("haz una lista de la compra en lista.html", &[], &steps2),
            "lista.html cerrado y sano no debe estar abierto (el cierre 'done' debe poder ocurrir)"
        );
    }
    #[test]
    fn test_asks_where_is_the_file_vacio() {
        assert!(!looks_like_asks_where_is_the_file(""));
        assert!(!looks_like_asks_where_is_the_file("   "));
        for s in [
            "¿dónde está el archivo?",
            "donde queda el html",
            "falta el html",
        ] {
            assert!(
                looks_like_asks_where_is_the_file(s),
                "{s:?} debería preguntar por la ruta"
            );
        }
        assert!(!looks_like_asks_where_is_the_file("¿dónde?"));
        assert!(!looks_like_asks_where_is_the_file("el archivo"));
    }
    #[test]
    fn test_turn_needs_agent_tools_prompt_largo() {
        let h = vec![msg("user", "crea un html en la carpeta apuntes", "")];
        let largo =
            "los tres bloques del trabajo anterior quedan descritos en la nota anterior misma";
        assert!(largo.chars().count() > 48);
        assert!(!turn_needs_agent_tools(largo, &h));
        assert!(turn_needs_agent_tools("sigue", &h));
    }
    // — peldano_medio_units_test.go —

    #[test]
    fn test_should_resume_file_work_sin_pregunta() {
        let msg = |role: &str, content: &str, tool: &str| CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_name: if tool.is_empty() {
                None
            } else {
                Some(tool.to_string())
            },
            ..Default::default()
        };
        let historial = vec![
            msg("user", "crea un html del orbe en la carpeta MiProyecto", ""),
            msg(
                "tool",
                "Contenido (20 caracteres)\nRuta: C:\\proyecto\\index.html",
                "read_file",
            ),
            msg("assistant", "no se terminó la hoja", ""),
        ];
        assert!(history_has_open_file_work(&historial));
        assert!(!should_resume_file_work_instead_of_clarify(
            "el orbe con tres capas",
            &historial
        ));
        assert!(should_resume_file_work_instead_of_clarify(
            "y el orbe?",
            &historial
        ));
        assert!(should_resume_file_work_instead_of_clarify(
            "vale", &historial
        ));
        assert!(!should_resume_file_work_instead_of_clarify(
            "qué falló?",
            &historial
        ));
        assert!(!should_resume_file_work_instead_of_clarify(
            "y el orbe?",
            &[]
        ));
    }

    #[test]
    fn test_last_enhance_follow_up_salta_avances() {
        let msg2 = |role: &str, content: &str| CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        assert_eq!(
            last_enhance_follow_up(&[msg2("user", "añade música"), msg2("user", "vale")]),
            "añade música"
        );
        assert_eq!(
            last_enhance_follow_up(&[msg2("user", "añade música al html")]),
            "añade música al html"
        );
        assert_eq!(
            last_enhance_follow_up(&[msg2(
                "user",
                "crea un html del orbe en la carpeta MiProyecto"
            )]),
            ""
        );
        assert_eq!(last_enhance_follow_up(&[msg2("assistant", "listo.")]), "");
    }
    // — puertas_disco_units_test.go —

    #[test]
    fn test_file_build_visibly_open_puertas() {
        let dir = crate::tests_support::temp_dir("ti_puertas");
        let mk_step = |content: &str| AgentToolStep {
            name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let msgm = |role: &str, content: &str, tool: &str| CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_name: if tool.is_empty() {
                None
            } else {
                Some(tool.to_string())
            },
            ..Default::default()
        };
        let pegada = format!("{}\\pegada.html", dir);
        std::fs::write(
            &pegada,
            "<html><body><p>uno</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        let historial = vec![
            msgm("user", "crea un html con orbe en el escritorio", ""),
            msgm(
                "tool",
                &format!("Archivo escrito correctamente.\nRuta: {pegada}"),
                "write_file",
            ),
        ];
        assert!(!file_build_visibly_open("el orbe", &historial, &[]));
        let cojo = format!("{}\\cojo.html", dir);
        std::fs::write(
            &cojo,
            "<html><body><p>uno</p><script>const a=[1,2;</script></body></html>",
        )
        .unwrap();
        assert!(file_build_visibly_open(
            "el orbe",
            &[],
            &[mk_step(&format!(
                "Archivo escrito correctamente.\nRuta: {cojo}"
            ))]
        ));
        let huerfana = format!("{}\\huerfana.html", dir);
        std::fs::write(&huerfana, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');function drawBell(){ctx.fillRect(0,0,1,1);}window.addEventListener('click',function(){ctx.clearRect(0,0,1,1);});</script></body></html>").unwrap();
        assert!(file_build_visibly_open(
            "el lienzo",
            &[],
            &[mk_step(&format!(
                "Archivo escrito correctamente.\nRuta: {huerfana}"
            ))]
        ));
        let inerte = format!("{}\\inerte.html", dir);
        std::fs::write(&inerte, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');let n=0;window.addEventListener('click',function(){n=n+1;});</script></body></html>").unwrap();
        assert!(file_build_visibly_open(
            "orbe con partículas",
            &[],
            &[mk_step(&format!(
                "Archivo escrito correctamente.\nRuta: {inerte}"
            ))]
        ));
        assert!(!file_build_visibly_open("¿qué errores?", &historial, &[]));
    }
    // — restos_guardas_units_test.go —

    #[test]
    fn test_looks_like_new_task_request_cuatro_negadas() {
        assert!(!looks_like_new_task_request("hola, el html de la carpeta"));
        assert!(!looks_like_new_task_request(
            "adelante, la lista del escritorio"
        ));
        assert!(!looks_like_new_task_request("¿qué errores?"));
        assert!(looks_like_new_task_request(
            "crea un html del orbe en la carpeta MiProyecto"
        ));
        assert!(!looks_like_new_task_request("  "));
    }

    #[test]
    fn test_pending_create_prompt_recorre_historia() {
        let msg = |role: &str, content: &str| CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let with_destino = vec![
            msg("user", "crea un html del orbe en la carpeta MiProyecto"),
            msg("user", "¿qué errores?"),
        ];
        assert_eq!(
            pending_create_prompt("¿qué errores?", &with_destino),
            "crea un html del orbe en la carpeta MiProyecto"
        );
        let sin_destino = vec![
            msg("user", "crea un html del orbe en la carpeta MiProyecto"),
            msg("user", "añade música"),
        ];
        let got = pending_create_prompt("¿qué errores?", &sin_destino);
        assert!(
            got.starts_with("crea un html del orbe en la carpeta MiProyecto"),
            "{got}"
        );
        assert!(got.contains("[Seguimiento]: añade música"), "{got}");
        let got = pending_create_prompt("¿qué errores?", &[msg("user", "¿qué errores?")]);
        assert_eq!(got, "¿qué errores?");
    }
}
