//! Espejo 1:1 de `internal/estaruscore/rules/loop_helpers.go`.

use crate::chat_result;
use crate::natives;
use crate::types::AgentToolStep;
use crate::types_chat::CoworkMessage;

pub fn sanitize_tool_calls_for_history(
    calls: &[crate::types_chat::ChatToolCall],
) -> Vec<crate::types_chat::ChatToolCall> {
    calls
        .iter()
        .map(|call| {
            let mut out = call.clone();
            let args = call.function.arguments.trim();
            if natives::tool_args_json_complete(args) {
                return out;
            }
            let mut path = crate::stream_args::peek_write_file_args(args)
                .map(|(p, _)| p)
                .unwrap_or_default();
            if path.is_empty() {
                path = crate::stream_args::regexp_must_find_path(args).unwrap_or_default();
            }
            if !path.is_empty() {
                out.function.arguments =
                    format!(r#"{{"path":"{}","_truncated":true}}"#, json_escape(&path));
            } else {
                out.function.arguments = r#"{"_truncated":true}"#.to_string();
            }
            out
        })
        .collect()
}

pub fn json_escape(s: &str) -> String {
    let out = serde_json::to_string(s).unwrap_or_default();
    if out.len() >= 2 && out.starts_with('"') {
        out[1..out.len() - 1].to_string()
    } else {
        out
    }
}

pub fn tool_step_quiet_in_ui(step: &AgentToolStep) -> bool {
    if natives::normalize_native_tool_name(&step.name) == "thought" {
        return false;
    }
    if tool_result_succeeded(&step.content) {
        return false;
    }
    let c = step.content.to_lowercase();
    if c.contains("escritura parcial")
        || c.contains("edición parcial")
        || c.contains("parche parcial")
    {
        return false;
    }
    tool_result_looks_truncated(&step.content)
}

pub fn last_step_is_incomplete_tool_json(steps: &[AgentToolStep]) -> bool {
    match steps.last() {
        Some(s) => tool_result_looks_truncated(&s.content),
        None => false,
    }
}

/// `LastFileMutationCarriesBuildDirective` dice si la ÚLTIMA escritura del turno
/// todavía colgó la directiva de continuación del harness («INCOMPLETO …
/// apply_patch ahora» de appendBuildFollowup, o «Continúa el archivo…» de
/// failTruncatedToolCall). Es el fotograma de obra en vuelo (html-orbe, fallo
/// 0.1.46: «finalizar» saltó justo entre dos directivas y quitó el marcador
/// dejando el JS muerto, invisible para TaskDone): mientras la última escritura
/// siga pidiendo hunks, el documento NO está en su recta final y
/// finalizeClosedArtifact debe esperar. Si la última mutación ya no arrastra
/// directiva, la obra dejó de estar en vuelo y el harness puede cerrar el
/// marcador huérfano.
pub fn last_file_mutation_carries_build_directive(steps: &[AgentToolStep]) -> bool {
    for step in steps.iter().rev() {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let c = step.content.to_lowercase();
        return c.contains("incompleto. no escribas un mensaje final")
            || c.contains("continúa el archivo. no te detengas");
    }
    false
}

pub fn has_unresolved_incomplete_tool(steps: &[AgentToolStep]) -> bool {
    let mut last_incomplete: i64 = -1;
    let mut last_ok: i64 = -1;
    for (i, step) in steps.iter().enumerate() {
        if tool_result_looks_truncated(&step.content) {
            last_incomplete = i as i64;
        }
        if tool_result_succeeded(&step.content) {
            last_ok = i as i64;
        }
    }
    last_incomplete >= 0 && last_incomplete > last_ok
}

pub fn tool_result_looks_truncated(content: &str) -> bool {
    let c = content.to_lowercase();
    c.contains("was not executed")
        || c.contains("no se ejecutó")
        || c.contains("output token limit")
        || c.contains("límite de tokens")
        || c.contains("límite de salida")
        || c.contains("truncated")
        || c.contains("incompleto")
        || c.contains("incompleta")
        || c.contains("faltan old_string")
        || c.contains("re-issue the tool call")
        || c.contains("vuelve a emitirla")
        || c.contains("se cortó por el límite")
        || c.contains("no te detengas")
        || c.contains("could not find")
        || c.contains("oldtext must match")
        || c.contains("texto a sustituir")
}

pub fn tool_result_succeeded(content: &str) -> bool {
    let c = content.to_lowercase();
    c.contains("successfully wrote")
        || c.contains("successfully replaced")
        || c.contains("successfully applied")
        || c.contains("archivo escrito correctamente")
        || c.contains("archivo editado correctamente")
        || c.contains("escrito correctamente")
        || c.contains("editado correctamente")
        || c.contains("parche aplicado")
        || c.contains("partial write committed")
        || c.contains("partial edit committed")
        || c.contains("partial patch committed")
        || c.contains("escritura parcial")
        || c.contains("edición parcial")
        || c.contains("parche parcial")
        // org-0162: las acciones fs dicen «Renombrado correctamente.»,
        // «Enviado a la Papelera de reciclaje» y «Carpeta creada…». Sin estas
        // frases el guarda daba por inexistente un renombrado/borrado ya hecho
        // en disco y el turno cerraba «solo devolviste texto».
        || c.contains("renombrado correctamente")
        || c.contains("enviado a la papelera")
        || c.contains("carpeta creada")
}

pub fn last_write_path_from_steps(steps: &[AgentToolStep]) -> String {
    for step in steps.iter().rev() {
        if step.name != natives::NATIVE_TOOL_WRITE_FILE
            && step.name != natives::NATIVE_TOOL_EDIT_FILE
            && step.name != natives::NATIVE_TOOL_APPLY_PATCH
        {
            continue;
        }
        for line in step.content.split('\n') {
            let line = line.trim();
            if let Some(idx) = line.find("Ruta:") {
                let rest = &line[idx + "Ruta:".len()..];
                return rest
                    .trim()
                    .trim_matches(|c: char| c == '.' || c == ' ' || c == '\t')
                    .to_string();
            }
        }
    }
    String::new()
}

pub fn is_file_mutating_tool(name: &str) -> bool {
    matches!(
        natives::normalize_native_tool_name(name).as_str(),
        natives::NATIVE_TOOL_WRITE_FILE
            | natives::NATIVE_TOOL_EDIT_FILE
            | natives::NATIVE_TOOL_APPLY_PATCH
    )
}

pub fn should_continue_file_build(steps: &[AgentToolStep]) -> bool {
    // El disco es la verdad (paridad ZCode): si el archivo objetivo ya está
    // estructuralmente cerrado en disco, el trabajo está listo, aunque los
    // últimos pasos dejaran errores de parche contra un marcador que ya no
    // existe o textos de «parcial» — sin esto, un turno con el archivo completo
    // se parama en bucle pidiendo «apply_patch al marcador CONTINUE» y terminava
    // en «No se terminó» con el archivo listo en disco.
    let lp = last_write_path_from_steps(steps);
    if !lp.is_empty() && crate::done::file_looks_complete(&lp) {
        return false;
    }
    let lp = last_write_path_from_steps(steps);
    if crate::partial::file_has_continue_marker(&lp) {
        return true;
    }
    if has_unresolved_incomplete_tool(steps) || last_step_is_incomplete_tool_json(steps) {
        return true;
    }
    for step in steps.iter().rev() {
        if !is_file_mutating_tool(&step.name) {
            continue;
        }
        let c = step.content.to_lowercase();
        if tool_result_looks_truncated(&step.content)
            || crate::partial::text_has_continue_marker(&step.content)
            || c.contains("escritura parcial")
            || c.contains("edición parcial")
            || c.contains("parche parcial")
        {
            return true;
        }
        if step.content.trim_start().starts_with("Error:") {
            if crate::write_guard::is_file_build_policy_refuse(&step.content) {
                continue;
            }
            if !c.contains("denegó") && !c.contains("denego") {
                return true;
            }
        }
        return false;
    }
    false
}

pub fn should_keep_agent_turn_going(
    prompt: &str,
    recap: &str,
    steps: &[AgentToolStep],
    history: &[CoworkMessage],
) -> bool {
    if crate::turn_intent::looks_like_clarifying_question(prompt) {
        return false;
    }
    if should_continue_file_build(steps) {
        return true;
    }
    if chat_result::looks_like_asks_for_tool_output(recap) {
        return true;
    }
    if crate::turn_intent::file_task_still_open(prompt, history, steps) {
        return true;
    }
    if steps_contain_mutating_work(steps) {
        return false;
    }
    if crate::turn_intent::turn_needs_agent_tools(prompt, history) {
        return true;
    }
    chat_result::looks_like_intent_to_start_work(recap)
        || chat_result::looks_like_asks_to_continue(recap)
}

pub fn trailing_search_steps(steps: &[AgentToolStep]) -> i32 {
    let mut n: i32 = 0;
    for step in steps.iter().rev() {
        let name = natives::normalize_native_tool_name(&step.name);
        match name.as_str() {
            "thought" => continue,
            natives::NATIVE_TOOL_GREP
            | natives::NATIVE_TOOL_FIND
            | natives::NATIVE_TOOL_READ_FILE
            | natives::NATIVE_TOOL_LIST_DIR
            | natives::NATIVE_TOOL_WEB_SEARCH
            | natives::NATIVE_TOOL_WEB_FETCH => n += 1,
            _ => return n,
        }
    }
    n
}

pub fn steps_contain_mutating_work(steps: &[AgentToolStep]) -> bool {
    for step in steps {
        let name = natives::normalize_native_tool_name(&step.name);
        let mut hit = false;
        match name.as_str() {
            natives::NATIVE_TOOL_WRITE_FILE
            | natives::NATIVE_TOOL_EDIT_FILE
            | natives::NATIVE_TOOL_APPLY_PATCH
            | natives::NATIVE_TOOL_CREATE_FOLDER
            | natives::NATIVE_TOOL_DELETE_PATH
            | natives::NATIVE_TOOL_RENAME_PATH => hit = true,
            "fs_write" | "fs_mkdir" | "fs_delete" | "fs_rename" => hit = true,
            _ => {}
        }
        if !hit {
            continue;
        }
        if step.content.trim_start().starts_with("ERROR") {
            continue;
        }
        if tool_result_looks_truncated(&step.content) && !tool_result_succeeded(&step.content) {
            continue;
        }
        return true;
    }
    false
}

pub fn prompt_needs_agent_tools(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    if crate::fs_helpers::wants_create_file(&lower)
        || crate::fs_helpers::wants_create_folder(&lower)
        || crate::fs_helpers::wants_delete_path(&lower)
        || crate::fs_helpers::wants_rename_path(&lower)
        || crate::fs_helpers::wants_modify_file(&lower)
    {
        return true;
    }
    let has_place = lower.contains("carpeta")
        || lower.contains("folder")
        || lower.contains("escritorio")
        || lower.contains("desktop")
        || lower.contains("c:\\")
        || lower.contains("c:/");
    let has_act = lower.contains("mira")
        || lower.contains("revisa")
        || lower.contains("crea")
        || lower.contains("haz")
        || lower.contains("abre")
        || lower.contains("lista")
        || lower.contains("voxel")
        || lower.contains("escena")
        || lower.contains("html");
    has_place && has_act
}

pub fn is_transcript_only_step(name: &str) -> bool {
    natives::normalize_native_tool_name(name) == "thought"
}

pub fn steps_contain_user_visible_work(steps: &[AgentToolStep]) -> bool {
    for step in steps {
        if is_transcript_only_step(&step.name) {
            continue;
        }
        if tool_step_quiet_in_ui(step) {
            continue;
        }
        return true;
    }
    false
}

pub fn incomplete_file_user_summary(prompt: &str, steps: &[AgentToolStep]) -> String {
    let lower = prompt.trim().to_lowercase();
    let modify_only = crate::fs_helpers::wants_modify_file(&lower)
        && !crate::fs_helpers::wants_create_file(&lower);
    if modify_only {
        if crate::turn_intent::steps_contain_file_write_work(steps)
            && should_continue_file_build(steps)
        {
            return "El archivo quedó a medias; hay que seguir editándolo.".to_string();
        }
        return "No pude terminar de arreglar el archivo. El trabajo no está terminado."
            .to_string();
    }
    if crate::turn_intent::steps_contain_file_write_work(steps) && should_continue_file_build(steps)
    {
        return "El archivo está a medias; hay que seguir editándolo.".to_string();
    }
    if steps_contain_user_visible_work(steps) {
        return "Todavía falta el archivo pedido: el trabajo no está terminado.".to_string();
    }
    "Todavía no hay un archivo en disco. El trabajo no está terminado.".to_string()
}

pub fn cursor_style_user_summary(steps: &[AgentToolStep]) -> String {
    let (lines, last_path) = cursor_style_tool_tally(steps);
    if lines.is_empty() {
        return "Hecho.".to_string();
    }
    let mut b = String::from("Hecho.\n");
    b.push_str(&lines);
    if !last_path.is_empty() {
        b.push_str("\n\nArchivo: ");
        b.push_str(&last_path);
    }
    b.trim().to_string()
}

pub fn canceled_user_summary(steps: &[AgentToolStep]) -> String {
    let (lines, last_path) = cursor_style_tool_tally(steps);
    let mut b = String::from("Cancelado. El trabajo no se terminó.");
    if !lines.is_empty() {
        b.push_str("\n\nHasta aquí:\n");
        b.push_str(&lines);
    }
    if !last_path.is_empty() {
        b.push_str("\n\nArchivo: ");
        b.push_str(&last_path);
    }
    b.trim().to_string()
}

pub fn cursor_style_tool_tally(steps: &[AgentToolStep]) -> (String, String) {
    struct Tally {
        title: String,
        path: String,
        n: i32,
    }
    let mut order: Vec<String> = Vec::new();
    let mut counts: Vec<(String, Tally)> = Vec::new();
    let mut last_path = String::new();
    for step in steps {
        if is_transcript_only_step(&step.name) || tool_step_quiet_in_ui(step) {
            continue;
        }
        if tool_result_looks_truncated(&step.content) && !tool_result_succeeded(&step.content) {
            continue;
        }
        let mut title = step.title.trim().to_string();
        if title.is_empty() {
            title = step.name.clone();
        }
        let mut path = String::new();
        for line in step.content.split('\n') {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("Ruta:") {
                path = rest.trim().to_string();
                break;
            }
        }
        let key = format!("{title}\x00{path}");
        if let Some((_, item)) = counts.iter_mut().find(|(k, _)| *k == key) {
            item.n += 1;
            continue;
        }
        counts.push((key.clone(), Tally { title, path, n: 1 }));
        order.push(key);
        let p = counts.last().unwrap().1.path.clone();
        if !p.is_empty() {
            last_path = p;
        }
    }
    if order.is_empty() {
        return (String::new(), last_path);
    }
    let mut b = String::new();
    for key in &order {
        let item = &counts.iter().find(|(k, _)| k == key).unwrap().1;
        b.push('•');
        b.push(' ');
        b.push_str(&item.title);
        if item.n > 1 {
            b.push_str(" ×");
            b.push_str(&item.n.to_string());
        }
        if !item.path.is_empty() {
            b.push_str(" — ");
            b.push_str(&item.path);
        }
        b.push('\n');
    }
    (b.trim().to_string(), last_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            title: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_sanitize_tool_calls_for_history_tres_ramas() {
        let mk = |id: &str, name: &str, args: &str| crate::types_chat::ChatToolCall {
            id: id.to_string(),
            call_type: "function".to_string(),
            function: crate::types_chat::ChatToolCallFunction {
                name: name.to_string(),
                arguments: args.to_string(),
            },
            ..Default::default()
        };
        let complete = mk("1", "write_file", r#"{"path":"a.html","content":"hola"}"#);
        let broken = mk(
            "2",
            "write_file",
            r#"{"path":"a.html","content":"<!DOCTYPE html>"#,
        );
        let no_path = mk("3", "list_dir", r#"{"content":"hola"#);
        let escaped = mk("4", "write_file", r#"{"path":"C:\\t\\a.html","content":"x"#);

        let out = sanitize_tool_calls_for_history(&[complete, broken, no_path, escaped]);
        assert_eq!(out.len(), 4);
        assert_eq!(
            out[0].function.arguments,
            r#"{"path":"a.html","content":"hola"}"#
        );
        assert_eq!(
            out[1].function.arguments,
            r#"{"path":"a.html","_truncated":true}"#
        );
        assert_eq!(out[2].function.arguments, r#"{"_truncated":true}"#);
        assert_eq!(
            out[3].function.arguments,
            r#"{"path":"C:\\t\\a.html","_truncated":true}"#
        );
    }

    #[test]
    fn test_json_escape_simple() {
        assert_eq!(json_escape("a\"b"), "a\\\"b");
        assert_eq!(json_escape("l1\nl2"), "l1\\nl2");
        assert_eq!(json_escape(""), "");
    }

    #[test]
    fn test_tool_step_quiet_in_ui_y_clasificadores() {
        assert!(!tool_step_quiet_in_ui(&AgentToolStep {
            name: "thought".to_string(),
            content: "pienso".to_string(),
            ..Default::default()
        }));
        assert!(!tool_step_quiet_in_ui(&step(
            "write_file",
            "Archivo escrito correctamente"
        )));
        assert!(!tool_step_quiet_in_ui(&step(
            "write_file",
            "Escritura parcial de 30 bytes"
        )));
        assert!(tool_step_quiet_in_ui(&step(
            "read_file",
            "No se ejecutó por el límite de tokens"
        )));
        assert!(tool_result_looks_truncated(
            "INCOMPLETO. No escribas un mensaje final"
        ));
        assert!(!tool_result_looks_truncated(
            "Archivo editado correctamente"
        ));
        assert!(tool_result_succeeded("Parche aplicado"));
        assert!(tool_result_succeeded("Renombrado correctamente."));
        assert!(tool_result_succeeded("Enviado a la Papelera de reciclaje"));
        assert!(tool_result_succeeded("Carpeta creada en x"));
        assert!(!tool_result_succeeded("No se ejecutó"));
    }

    #[test]
    fn test_last_step_is_incomplete_y_has_unresolved() {
        assert!(!last_step_is_incomplete_tool_json(&[]));
        assert!(last_step_is_incomplete_tool_json(&[
            step("write_file", "Archivo escrito correctamente"),
            step("edit_file", "No se ejecutó"),
        ]));
        assert!(!last_step_is_incomplete_tool_json(&[
            step("edit_file", "No se ejecutó"),
            step("write_file", "Archivo escrito correctamente"),
        ]));
        // éxito posterior resuelve la incompleta
        assert!(!has_unresolved_incomplete_tool(&[
            step("edit_file", "No se ejecutó"),
            step("write_file", "Archivo escrito correctamente"),
        ]));
        assert!(has_unresolved_incomplete_tool(&[
            step("write_file", "Archivo escrito correctamente"),
            step("edit_file", "No se ejecutó"),
        ]));
        assert!(!has_unresolved_incomplete_tool(&[]));
    }

    #[test]
    fn test_last_file_mutation_carries_build_directive() {
        assert!(last_file_mutation_carries_build_directive(&[
            step("read_file", "Contenido (5 caracteres)"),
            step(
                "write_file",
                "INCOMPLETO. No escribas un mensaje final hasta cerrar el archivo."
            ),
        ]));
        assert!(last_file_mutation_carries_build_directive(&[step(
            "apply_patch",
            "Continúa el archivo. No te detengas."
        )]));
        assert!(!last_file_mutation_carries_build_directive(&[
            step("write_file", "Archivo escrito correctamente"),
            step("read_file", "INCOMPLETO no es mutación"),
        ]));
        assert!(!last_file_mutation_carries_build_directive(&[step(
            "list_dir",
            "3 archivos"
        )]));
    }

    #[test]
    fn test_last_write_path_from_steps() {
        let steps = vec![
            step(
                "write_file",
                "Archivo escrito correctamente.\nRuta: C:\\t\\primero.html",
            ),
            step("list_dir", "sin ruta"),
            step(
                "edit_file",
                "Archivo editado correctamente.\nRuta: C:\\t\\ultimo.html.",
            ),
        ];
        assert_eq!(last_write_path_from_steps(&steps), r"C:\t\ultimo.html");
        assert_eq!(
            last_write_path_from_steps(&[step("list_dir", "3 archivos")]),
            ""
        );
        assert_eq!(last_write_path_from_steps(&[]), "");
    }

    #[test]
    fn test_is_file_mutating_tool_y_transcript_only() {
        for n in [
            "write_file",
            "write",
            "edit_file",
            "edit",
            "apply_patch",
            "patch",
        ] {
            assert!(is_file_mutating_tool(n), "{n} debe ser mutante");
        }
        for n in ["read_file", "list_dir", "grep", "thought"] {
            assert!(!is_file_mutating_tool(n), "{n} no es mutante");
        }
        assert!(is_transcript_only_step("thought"));
        assert!(!is_transcript_only_step("read_file"));
        assert!(steps_contain_user_visible_work(&[
            step("thought", "pienso"),
            step("list_dir", "3 archivos")
        ]));
        assert!(!steps_contain_user_visible_work(&[step(
            "thought", "pienso"
        )]));
    }

    #[test]
    fn test_should_continue_file_build_ramas() {
        let dir = crate::tests_support::temp_dir("lh_continue");

        // 1) Disco completo → cierra aunque el último paso esté truncado.
        let completo = format!("{}\\c.html", dir);
        std::fs::write(
            &completo,
            "<!DOCTYPE html><html><body>contenido estable y cerrado</body></html>",
        )
        .unwrap();
        assert!(!should_continue_file_build(&[
            step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {completo}")
            ),
            step("edit_file", "No se ejecutó"),
        ]));

        // 2) Marcador CONTINUE en disco → continuar.
        let con_marker = format!("{}\\m.html", dir);
        std::fs::write(
            &con_marker,
            "<!DOCTYPE html><html><body>x<!-- CONTINUE --></body></html>",
        )
        .unwrap();
        assert!(should_continue_file_build(&[step(
            "write_file",
            &format!("Escritura parcial.\nRuta: {con_marker}")
        )]));

        // 3) Último paso truncado sin marcador en disco → continuar.
        assert!(should_continue_file_build(&[step(
            "write_file",
            "No se ejecutó"
        )]));

        // 4) Error normal en la última mutación → continuar; policy-refuse se salta.
        assert!(should_continue_file_build(&[
            step("write_file", "Archivo escrito correctamente."),
            step("edit_file", "Error: fallo raro al sustituir"),
        ]));
        assert!(!should_continue_file_build(&[
            step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {completo}")
            ),
            step(
                "edit_file",
                "Error: Prohibido crear scene.js: el objetivo es un único archivo HTML."
            ),
        ]));

        // 5) Sin pasos → no continuar.
        assert!(!should_continue_file_build(&[]));
    }

    #[test]
    fn test_should_keep_agent_turn_going_ramas() {
        let dir = crate::tests_support::temp_dir("lh_keep");

        assert!(!should_keep_agent_turn_going(
            "¿qué error dio?",
            "dio 3",
            &[],
            &[]
        ));

        let marker = format!("{}\\k.html", dir);
        std::fs::write(&marker, "<html><body>1<!-- CONTINUE --></body></html>").unwrap();
        assert!(should_keep_agent_turn_going(
            "crea un html",
            "sigo",
            &[step(
                "write_file",
                &format!("Escritura parcial.\nRuta: {marker}")
            )],
            &[]
        ));

        let closed = format!("{}\\c2.html", dir);
        std::fs::write(&closed, "<!DOCTYPE html><html><body>cerrado</body></html>").unwrap();
        assert!(should_keep_agent_turn_going(
            "crea un archivo html",
            "necesito la salida de lectura",
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {closed}")
            )],
            &[]
        ));
        assert!(!should_keep_agent_turn_going(
            "crea un archivo html",
            "Listo, archivo creado.",
            &[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {closed}")
            )],
            &[]
        ));
        assert!(should_keep_agent_turn_going(
            "voxel",
            "Voy a crear el archivo ahora",
            &[],
            &[]
        ));
    }

    #[test]
    fn test_trailing_search_steps_y_steps_contain_mutating_work() {
        let got = trailing_search_steps(&[
            step("write_file", "Archivo escrito correctamente"),
            step("list_dir", "3"),
            step("thought", "pienso"),
            step("grep", "2 coincidencias"),
        ]);
        assert_eq!(got, 2);
        assert_eq!(trailing_search_steps(&[step("run_cmd", "ok")]), 0);
        assert!(steps_contain_mutating_work(&[step(
            "fs_write",
            "Archivo escrito correctamente"
        )]));
        assert!(!steps_contain_mutating_work(&[step(
            "fs_write",
            "ERROR: no se pudo"
        )]));
        assert!(!steps_contain_mutating_work(&[step(
            "write_file",
            "INCOMPLETO. No escribas un mensaje final"
        )]));
        assert!(!steps_contain_mutating_work(&[step(
            "read_file",
            "Contenido (4 caracteres)"
        )]));
    }

    #[test]
    fn test_prompt_needs_agent_tools() {
        assert!(prompt_needs_agent_tools("crea un archivo html"));
        assert!(prompt_needs_agent_tools("mira la carpeta apuntes"));
        assert!(!prompt_needs_agent_tools("gracias"));
    }

    #[test]
    fn test_incomplete_file_user_summary_cuatro_ramas() {
        let dir = crate::tests_support::temp_dir("lh_summary");
        let marker = format!("{}\\i.html", dir);
        std::fs::write(&marker, "<html><body>parte<!-- CONTINUE --></body></html>").unwrap();
        assert_eq!(
            incomplete_file_user_summary(
                "arregla el html",
                &[step(
                    "write_file",
                    &format!("Escritura parcial.\nRuta: {marker}")
                )]
            ),
            "El archivo quedó a medias; hay que seguir editándolo."
        );
        assert_eq!(
            incomplete_file_user_summary("arregla el html", &[]),
            "No pude terminar de arreglar el archivo. El trabajo no está terminado."
        );
        assert_eq!(
            incomplete_file_user_summary(
                "crea un archivo html",
                &[step(
                    "write_file",
                    &format!("Escritura parcial.\nRuta: {marker}")
                )]
            ),
            "El archivo está a medias; hay que seguir editándolo."
        );
        assert_eq!(
            incomplete_file_user_summary(
                "crea un archivo html",
                &[step("read_file", "Contenido (4 caracteres)")]
            ),
            "Todavía falta el archivo pedido: el trabajo no está terminado."
        );
        assert_eq!(
            incomplete_file_user_summary("crea un archivo html", &[]),
            "Todavía no hay un archivo en disco. El trabajo no está terminado."
        );
    }

    #[test]
    fn test_cursor_style_y_cancelado_summaries() {
        let mk = |title: &str, content: &str| AgentToolStep {
            name: if title == "Escribir" {
                "write_file".to_string()
            } else {
                "edit_file".to_string()
            },
            title: title.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let (lines, last_path) = cursor_style_tool_tally(&[
            step("thought", "pienso"),
            mk(
                "Escribir",
                "Archivo escrito correctamente.\nRuta: C:\\t\\a.html",
            ),
            mk(
                "Escribir",
                "Archivo escrito correctamente.\nRuta: C:\\t\\a.html",
            ),
            mk("", "Archivo editado correctamente.\nRuta: C:\\t\\b.txt"),
        ]);
        assert!(lines.contains("Escribir ×2"), "{lines}");
        assert!(lines.contains("edit_file"), "{lines}");
        assert!(lines.contains("— C:\\t\\a.html"), "{lines}");
        assert_eq!(last_path, r"C:\t\b.txt");
        assert_eq!(cursor_style_user_summary(&[]), "Hecho.");
        let got = cursor_style_user_summary(&[mk(
            "Escribir",
            "Archivo escrito correctamente.\nRuta: C:\\t\\a.html",
        )]);
        assert!(
            got.starts_with("Hecho.\n• Escribir — C:\\t\\a.html"),
            "{got}"
        );
        let canc = canceled_user_summary(&[mk(
            "Escribir",
            "Archivo escrito correctamente.\nRuta: C:\\t\\a.html",
        )]);
        assert!(
            canc.starts_with("Cancelado. El trabajo no se terminó."),
            "{canc}"
        );
        assert!(canc.contains("Hasta aquí:"));
        assert!(canc.contains("Archivo: C:\\t\\a.html"));
        assert_eq!(
            canceled_user_summary(&[]),
            "Cancelado. El trabajo no se terminó."
        );
    }
    // — sigue_construccion_units_test.go —

    #[test]
    fn test_should_continue_file_build_cuatro_ramas() {
        // El paso que no muta se descarta.
        assert!(!should_continue_file_build(&[step(
            crate::natives::NATIVE_TOOL_GREP,
            "3 coincidencias en 1 archivo"
        )]));
        // La forma «parche parcial» del corte.
        assert!(should_continue_file_build(&[step(
            crate::natives::NATIVE_TOOL_APPLY_PATCH,
            "Parche parcial, faltan llaves."
        )]));
        for c in [
            "Escritura parcial del contenido.",
            "Edición parcial, falta el pie.",
            "<!-- CONTINUE -->",
        ] {
            assert!(should_continue_file_build(&[step(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                c
            )]));
        }
        // El refuse de política no cuenta como error de construcción.
        assert!(!should_continue_file_build(&[step(
            crate::natives::NATIVE_TOOL_WRITE_FILE,
            "Error: prohibido crear scene.js: el objetivo es un único archivo HTML."
        )]));
        // El error de verdad, sí.
        assert!(should_continue_file_build(&[step(
            crate::natives::NATIVE_TOOL_APPLY_PATCH,
            "Error: no se encontró el old_string."
        )]));
        // El archivo ya cerrado en disco corta la construcción.
        let dir = crate::tests_support::temp_dir("lh_cuatro");
        let cerrado = format!("{}\\cerrado.html", dir);
        std::fs::write(
            &cerrado,
            "<html><body><p>uno</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        assert!(!should_continue_file_build(&[step(
            crate::natives::NATIVE_TOOL_WRITE_FILE,
            &format!("Archivo escrito correctamente.\nRuta: {cerrado}")
        )]));
    }

    #[test]
    fn test_should_keep_agent_turn_going_dos_puertas() {
        assert!(should_keep_agent_turn_going(
            "crea un html con orbe en el escritorio",
            "",
            &[],
            &[]
        ));
        assert!(should_keep_agent_turn_going(
            "mira la escena del voxel en el escritorio",
            "",
            &[],
            &[]
        ));
        let dir = crate::tests_support::temp_dir("lh_dos_puertas");
        let cerrado = format!("{}\\cerrado.html", dir);
        std::fs::write(
            &cerrado,
            "<html><body><p>uno</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        assert!(!should_keep_agent_turn_going(
            "crea un html con orbe en el escritorio",
            "Listo. Hoja cerrada.",
            &[step(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                &format!("Archivo escrito correctamente.\nRuta: {cerrado}")
            )],
            &[]
        ));
        assert!(!should_keep_agent_turn_going("¿qué errores?", "", &[], &[]));
        assert!(should_keep_agent_turn_going(
            "3",
            "Voy a crear el esqueleto con tres bloques.",
            &[],
            &[]
        ));
    }

    #[test]
    fn test_trailing_search_steps_agotado() {
        assert_eq!(
            trailing_search_steps(&[
                step(crate::natives::NATIVE_TOOL_GREP, "3 coincidencias"),
                step(crate::natives::NATIVE_TOOL_FIND, "2 nombres"),
                step("thought", "pienso"),
            ]),
            2
        );
        assert_eq!(
            trailing_search_steps(&[
                step(crate::natives::NATIVE_TOOL_GREP, "3 coincidencias"),
                step(
                    crate::natives::NATIVE_TOOL_WRITE_FILE,
                    "Archivo escrito correctamente."
                ),
                step(crate::natives::NATIVE_TOOL_GREP, "5 coincidencias"),
            ]),
            1
        );
        assert_eq!(trailing_search_steps(&[]), 0);
    }

    #[test]
    fn test_steps_contain_user_visible_work_silencioso() {
        assert!(steps_contain_user_visible_work(&[
            step("thought", "pienso"),
            step(crate::natives::NATIVE_TOOL_READ_FILE, "Lectura incompleta"),
            step(crate::natives::NATIVE_TOOL_LIST_DIR, "4 entradas listadas"),
        ]));
        assert!(!steps_contain_user_visible_work(&[
            step("thought", "pienso"),
            step(crate::natives::NATIVE_TOOL_READ_FILE, "Lectura incompleta"),
        ]));
        assert!(!steps_contain_user_visible_work(&[]));
    }
    #[test]
    fn test_cursor_style_tool_tally_paso_cortado() {
        let mk = |name: &str, title: &str, content: &str| AgentToolStep {
            name: name.to_string(),
            title: title.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        let pasos = vec![
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "escribir",
                "INCOMPLETO\nRuta: C:\\t\\a.html",
            ),
            mk(
                crate::natives::NATIVE_TOOL_WRITE_FILE,
                "escribir",
                "Escrito correctamente\nRuta: C:\\t\\a.html",
            ),
        ];
        let (resumen, ultima) = cursor_style_tool_tally(&pasos);
        assert_eq!(resumen.matches('\u{2022}').count(), 1, "{resumen}");
        assert!(resumen.contains("escribir"));
        assert_eq!(ultima, r"C:\t\a.html");
        let (resumen, ultima) = cursor_style_tool_tally(&[mk(
            crate::natives::NATIVE_TOOL_WRITE_FILE,
            "escribir",
            "INCOMPLETO\nRuta: C:\\t\\a.html",
        )]);
        assert!(resumen.is_empty() && ultima.is_empty());
        let (resumen, ultima) = cursor_style_tool_tally(&[mk("thought", "t", "ya está")]);
        assert!(resumen.is_empty() && ultima.is_empty());
    }
}
