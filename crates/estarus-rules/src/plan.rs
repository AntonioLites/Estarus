//! Espejo 1:1 de `internal/estaruscore/rules/plan.go`.

use crate::chat_result::looks_primarily_english;

/// El plan estructuráu que produz un turnu de planificación pa revisión del
/// usuariu.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PlanProposal {
    pub objective: String,
    pub steps: Vec<String>,
    pub files: Vec<String>,
    pub raw: String,
}

/// La propuesta pendente espuesta a la UI (tamién tres un reiniciu): permite
/// restaurar la tarxeta/barra con botones persistentes.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PendingPlanState {
    pub session_id: String,
    pub turn_id: String,
    pub plan: PlanProposal,
}

pub fn plan_display_text(plan: &PlanProposal) -> String {
    let mut b = String::new();
    let objective = plan.objective.trim();
    if !objective.is_empty() {
        b.push_str("Objetivo: ");
        b.push_str(objective);
        b.push('\n');
    }
    if !plan.steps.is_empty() {
        b.push_str("Pasos:\n");
        for s in &plan.steps {
            b.push_str("- ");
            b.push_str(s);
            b.push('\n');
        }
    }
    if !plan.files.is_empty() {
        b.push_str("Archivos:\n");
        for f in &plan.files {
            b.push_str("- ");
            b.push_str(f);
            b.push('\n');
        }
    }
    if b.trim().is_empty() {
        return plan.raw.trim().to_string();
    }
    b.trim().to_string()
}

/// Ye una guía de test: reporta si la traducción fízose.
pub fn plan_needs_spanish(plan: &PlanProposal) -> bool {
    looks_primarily_english(&plan_display_text(plan))
}

/// Estrae'l bloque `<!--PLAN-->` d'un turnu del asistente. Ensin bloque, tou
/// el conteníu trátase como'l plan (fallback).
pub fn extract_plan_from_content(content: &str) -> PlanProposal {
    let raw = match plan_block_from_content(content) {
        Some(r) => r,
        None => {
            return PlanProposal {
                raw: content.trim().to_string(),
                ..Default::default()
            }
        }
    };
    let mut p = PlanProposal {
        raw: raw.clone(),
        ..Default::default()
    };
    let mut section = String::new();
    for line in raw.split('\n') {
        let t = line.trim().to_string();
        let lower = t.to_lowercase();
        let colon = t.find(':');
        if t.is_empty() {
            continue;
        }
        let key = |prefixes: &[&str]| -> bool {
            colon.is_some() && prefixes.iter().any(|p| lower.starts_with(p))
        };
        if key(&["obxectivo", "objetivo", "objective", "meta"]) {
            p.objective = t[colon.unwrap() + 1..].trim().to_string();
            section = "objective".to_string();
        } else if key(&["archivos", "files"]) {
            section = "files".to_string();
            for part in split_comma_list(&t[colon.unwrap() + 1..]) {
                p.files.push(part);
            }
        } else if key(&["pasos", "steps"]) {
            section = "steps".to_string();
            let rest = t[colon.unwrap() + 1..].trim();
            if !rest.is_empty() {
                p.steps.push(rest.to_string());
            }
        } else {
            match section.as_str() {
                "files" => p.files.push(t.clone()),
                "steps" => p.steps.push(trim_left_chars(&t, "-*0123456789. ")),
                _ => {
                    if p.objective.trim().is_empty() {
                        p.objective = t.clone();
                    } else if is_bullet_line(&t) {
                        p.steps.push(trim_left_chars(&t, "-* "));
                    } else if looks_like_file_ref(&t) {
                        p.files.push(t.clone());
                    }
                }
            }
        }
    }
    clean_list(&mut p.steps);
    clean_list(&mut p.files);
    p
}

pub fn plan_block_from_content(content: &str) -> Option<String> {
    const OPEN: &str = "<!--PLAN-->";
    let idx = content.find(OPEN)?;
    let start = idx + OPEN.len();
    let body = &content[start..];
    let end = body.find("-->").unwrap_or(body.len());
    let raw = body[..end].trim().to_string();
    if raw.is_empty() {
        None
    } else {
        Some(raw)
    }
}

pub fn split_comma_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

pub fn is_bullet_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('-') || t.starts_with('*') || t.starts_with('•')
}

pub fn looks_like_file_ref(line: &str) -> bool {
    let t = line.trim();
    let lower = t.to_lowercase();
    let has_slash = t.contains('/') || t.contains('\\');
    let dot_ext = [
        ".html", ".htm", ".css", ".js", ".tsx", ".ts", ".json", ".md", ".go", ".py", ".txt", ".php",
    ]
    .iter()
    .any(|ext| lower.contains(ext));
    has_slash || dot_ext || lower.starts_with("./") || lower.starts_with("../")
}

fn trim_left_chars(s: &str, chars: &str) -> String {
    let set: Vec<char> = chars.chars().collect();
    s.trim_start_matches(|c| set.contains(&c)).to_string()
}

pub fn clean_list(items: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for it in items.iter() {
        let it = it.trim().to_string();
        if it.is_empty() || seen.contains(&it) {
            continue;
        }
        seen.push(it.clone());
        out.push(it);
    }
    *items = out;
}

/// El prompt de la fase d'execución del plan aprobáu.
pub fn plan_execution_prompt(plan: &PlanProposal) -> String {
    format!(
        "El usuario aprobó el plan. Ejecútalo completo creando o modificando los archivos que indiques. No lo repetes: termina el trabajo.\n\n{}",
        plan.raw.trim()
    )
}

/// El mensaxe que'l llazu inyecta al modelu tres l'aprobación del plan: mesma
/// conversación, ensin reiniciu (paridá ZCode).
pub fn plan_approval_exec_nudge(plan: &PlanProposal) -> String {
    let mut msg = "El usuario aprobó el plan. Ejecútalo completo ahora, creando o modificando los archivos que indiques. No lo repetes: termina el trabajo. Prohibido pedir «¿continuo?» o confirmación.".to_string();
    let raw = plan.raw.trim();
    if !raw.is_empty() {
        msg.push_str("\n\nPlan aprobado:\n");
        msg.push_str(&crate::runtime_helpers::clip_err(raw, 4000));
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(objective: &str, steps: &[&str], files: &[&str], raw: &str) -> PlanProposal {
        PlanProposal {
            objective: objective.to_string(),
            steps: steps.iter().map(|s| s.to_string()).collect(),
            files: files.iter().map(|s| s.to_string()).collect(),
            raw: raw.to_string(),
        }
    }

    #[test]
    fn test_plan_display_text_bloques() {
        let full = plan_display_text(&proposal(
            "crear la página",
            &["listar", "escribir"],
            &["index.html"],
            "raw ignorado cuando hay estructura",
        ));
        let want =
            "Objetivo: crear la página\nPasos:\n- listar\n- escribir\nArchivos:\n- index.html";
        assert_eq!(full, want);
        assert_eq!(
            plan_display_text(&proposal("", &[], &[], "solo el crudo")),
            "solo el crudo"
        );
        assert_eq!(plan_display_text(&proposal("", &[], &[], "")), "");
        assert_eq!(
            plan_display_text(&proposal("  con espacios  ", &[], &[], "")),
            "Objetivo: con espacios"
        );
    }

    #[test]
    fn test_plan_needs_spanish() {
        let es = proposal("crear la página", &["listar la carpeta"], &[], "");
        assert!(!plan_needs_spanish(&es));
        let en = proposal("create the page", &["list the folder"], &[], "");
        assert!(plan_needs_spanish(&en));
    }

    #[test]
    fn test_plan_block_from_content() {
        let got = plan_block_from_content("intro <!--PLAN-->\nObjetivo: x\n--> resto");
        assert_eq!(got, Some("Objetivo: x".to_string()));
        let got = plan_block_from_content("<!--PLAN--> sin cierre");
        assert_eq!(got, Some("sin cierre".to_string()));
        assert_eq!(plan_block_from_content("sin bloque"), None);
        assert_eq!(plan_block_from_content("<!--PLAN-->-->"), None);
    }

    #[test]
    fn test_extract_plan_from_content_estructurado() {
        let content = "texto suelto\n<!--PLAN-->\nObjetivo: crear la escena\nPasos: primero listar\n- luego escribir\n2. por último cerrar\nArchivos: index.html, scene.js\nscene.css\n-->";
        let p = extract_plan_from_content(content);
        assert_eq!(p.objective, "crear la escena");
        let want_steps = ["primero listar", "luego escribir", "por último cerrar"];
        assert_eq!(p.steps.len(), want_steps.len());
        for (i, w) in want_steps.iter().enumerate() {
            assert_eq!(p.steps[i], *w, "paso {i}");
        }
        assert_eq!(p.files.len(), 3);
        assert_eq!(p.files[0], "index.html");
        assert_eq!(p.files[1], "scene.js");
        assert_eq!(p.files[2], "scene.css");
        assert!(p.raw.contains("Objetivo: crear la escena"));
    }

    #[test]
    fn test_extract_plan_from_content_sin_bloque_y_fallback() {
        let p = extract_plan_from_content("un párrafo suelto");
        assert_eq!(p.raw, "un párrafo suelto");
        assert!(p.objective.is_empty() && p.steps.is_empty());
        let p = extract_plan_from_content(
            "<!--PLAN-->\nHacer la página\n- listar\n- index.html\nnota: x\nscene.css\n-->",
        );
        assert_eq!(p.objective, "Hacer la página");
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.steps[0], "listar");
        assert_eq!(p.steps[1], "index.html");
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0], "scene.css");
        let p = extract_plan_from_content(
            "<!--PLAN-->\nobjective: go\nSteps: run\nFiles: a.md, b.md\n-->",
        );
        assert_eq!(p.objective, "go");
        assert_eq!(p.steps.len(), 1);
        assert_eq!(p.steps[0], "run");
        assert_eq!(p.files.len(), 2);
        let p = extract_plan_from_content("<!--PLAN-->\nPasos:\n- uno\n- dos\n-->");
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.steps[0], "uno");
        assert_eq!(p.steps[1], "dos");
        let p = extract_plan_from_content("<!--PLAN-->\nobxectivo: ir\n-->");
        assert_eq!(p.objective, "ir");
        let p = extract_plan_from_content("<!--PLAN-->\nmeta: vale\n-->");
        assert_eq!(p.objective, "vale");
        let p = extract_plan_from_content("<!--PLAN-->\nArchivos: a.md, a.md, b.md\n-->");
        assert_eq!(p.files.len(), 2);
    }

    #[test]
    fn test_split_comma_list_y_is_bullet_line() {
        let got = split_comma_list(" a , ,b ,, c ");
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], "a");
        assert_eq!(got[2], "c");
        let got = split_comma_list("solo");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], "solo");
        assert!(split_comma_list("  ").is_empty());
        for l in ["- uno", "* dos", "• tres", "  - cuatro"] {
            assert!(is_bullet_line(l), "{l:?} es viñeta");
        }
        for l in ["uno", "2. dos", ""] {
            assert!(!is_bullet_line(l), "{l:?} no es viñeta");
        }
    }

    #[test]
    fn test_looks_like_file_ref() {
        for l in [
            "index.html",
            "a/scene.js",
            r"C:\t\a.md",
            "./x.py",
            "../y.txt",
        ] {
            assert!(looks_like_file_ref(l), "{l:?} parece ref de archivo");
        }
        for l in ["crear la escena", "3 pasos", ""] {
            assert!(!looks_like_file_ref(l), "{l:?} no es ref de archivo");
        }
    }

    #[test]
    fn test_clean_list() {
        let mut items: Vec<String> = [" a ", "", "a", "b", "  ", "b"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        clean_list(&mut items);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], "a");
        assert_eq!(items[1], "b");
        let mut empty: Vec<String> = vec!["".to_string(), " ".to_string()];
        clean_list(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn test_plan_execution_prompt_y_approval_nudge() {
        let p = proposal("x", &[], &[], "Objetivo: x\nPasos:\n- uno");
        let exec = plan_execution_prompt(&p);
        assert!(exec.starts_with("El usuario aprobó el plan. Ejecútalo completo"));
        assert!(exec.ends_with("Objetivo: x\nPasos:\n- uno"));
        let nudge = plan_approval_exec_nudge(&p);
        assert!(nudge.starts_with("El usuario aprobó el plan. Ejecútalo completo ahora"));
        assert!(nudge.contains("Prohibido pedir «¿continuo?»"));
        assert!(nudge.contains("Plan aprobado:\nObjetivo: x"));
        let nudge_vacio = plan_approval_exec_nudge(&proposal("", &[], &[], "   "));
        assert!(!nudge_vacio.contains("Plan aprobado:"));
        let largo = plan_approval_exec_nudge(&proposal("", &[], &[], &"x".repeat(5000)));
        assert!(largo.ends_with('\u{2026}'));
        assert!(largo.len() > 4200 && largo.len() < 4250, "{}", largo.len());
    }
    // — remate_del_peldano_units_test.go —

    #[test]
    fn test_extract_plan_from_content_linea_en_blanco() {
        let content = "前\n<!--PLAN-->\nobjetivo: el orbe con partículas\n\narchivos: index.html, style.css\n\npasos: pintarlo\n-->\ntexto después";
        let plan = extract_plan_from_content(content);
        assert_eq!(plan.objective, "el orbe con partículas");
        assert_eq!(plan.files.len(), 2);
        assert_eq!(plan.files[0], "index.html");
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0], "pintarlo");
        assert!(!plan.raw.is_empty());
        assert!(!plan.raw.contains("texto después"));
        let suelto = extract_plan_from_content("sin bloque, solo prosa");
        assert_eq!(suelto.raw, "sin bloque, solo prosa");
        assert!(suelto.objective.is_empty());
    }
}
