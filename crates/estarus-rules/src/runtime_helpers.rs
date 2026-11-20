//! Espejo 1:1 de `internal/estaruscore/rules/runtime_helpers.go`.

use crate::partial;
use crate::task_spec;
use crate::types::{AgentToolStep, TaskSpec};
use crate::workspace;

pub fn clip_err(s: &str, max: usize) -> String {
    let s = s.trim();
    let runes: Vec<char> = s.chars().collect();
    if runes.len() <= max {
        return s.to_string();
    }
    let cut: String = runes[..max].iter().collect();
    format!("{cut}…")
}

pub fn extract_path_from_tool_content(content: &str) -> String {
    for line in content.split('\n') {
        let line = line.trim();
        if let Some(idx) = line.find("Ruta:") {
            let p = crate::misc::clean_turn_journal_target(&line[idx + "Ruta:".len()..]);
            if !p.is_empty() {
                return p;
            }
        }
        for prefix in ["Contenido completo de ", "Contenido de "] {
            if let Some(rest) = line.strip_prefix(prefix) {
                let p = crate::misc::clean_turn_journal_target(rest);
                if !p.is_empty() {
                    return p;
                }
            }
        }
    }
    String::new()
}

pub fn sync_spec_target_from_steps(spec: &mut TaskSpec, steps: &[AgentToolStep]) {
    let p = crate::done::resolve_target_file(spec, steps);
    if !p.is_empty() {
        spec.target_file = p.clone();
        spec.target_dir = workspace::parent_of_pub(&p);
    }
}

pub fn corrupt_rewrite_nudge(spec: &TaskSpec) -> String {
    let mut spec = spec.clone();
    task_spec::ensure_canonical_html_target(&mut spec);
    let mut path = spec.target_file.trim().to_string();
    if task_spec::is_bare_desktop_index_html(&path) {
        path = String::new();
    }
    let mut msg = "El HTML está CORRUPTO (texto de planificación mezclado, placeholders «...», @@NEXT@@). NO parchees el basurero. Llama write_file YA con un esqueleto corto (< 40 líneas) que sobrescriba el archivo, con <!-- CONTINUE --> al final. Luego apply_patch. Prohibido seguir pensando en inglés. Una frase y write_file.".to_string();
    if !path.is_empty() {
        msg.push_str(" Ruta: ");
        msg.push_str(&path);
    }
    msg
}

pub fn force_tool_nudge(spec: &TaskSpec, empty_nudges: i32) -> String {
    let mut spec = spec.clone();
    task_spec::ensure_canonical_html_target(&mut spec);
    let path = spec.target_file.trim().to_string();
    if !path.is_empty() {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if crate::fs_helpers::html_looks_agent_corrupted(&raw) {
                return corrupt_rewrite_nudge(&spec);
            }
        }
    }
    let mut msg = "STOP. Prohibido seguir planificando en Pensó. La siguiente respuesta DEBE ser una llamada a apply_patch (preferido) o write_file. Cero párrafos de análisis en inglés.".to_string();
    if !path.is_empty() && !task_spec::is_bare_desktop_index_html(&path) {
        msg.push_str(" Archivo: ");
        msg.push_str(&path);
        msg.push('.');
        let hint = partial::edit_hint_from_file(&path);
        if !hint.is_empty() {
            msg.push('\n');
            msg.push_str(&hint);
        }
    }
    let _ = empty_nudges;
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TaskKind;

    fn tg(n: &str) -> String {
        format!("<{n}>")
    }
    fn cl(n: &str) -> String {
        format!("</{n}>")
    }

    #[test]
    fn test_sync_spec_target_from_steps_ramas() {
        let dir = crate::tests_support::temp_dir("rt_sync");
        let p = format!("{}\\notas.md", dir);
        std::fs::write(&p, "# notas\n").unwrap();
        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("{dir}\nnotas.md"),
            ..Default::default()
        };
        sync_spec_target_from_steps(
            &mut spec,
            &[AgentToolStep {
                name: "write_file".to_string(),
                title: "w".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {p}"),
                ..Default::default()
            }],
        );
        assert_eq!(spec.target_file, p);
        assert_eq!(spec.target_dir, dir);
        let mut sin_pasos = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("{dir}\nnotas.md"),
            ..Default::default()
        };
        sync_spec_target_from_steps(&mut sin_pasos, &[]);
        assert!(sin_pasos.target_file.is_empty());
    }

    #[test]
    fn test_corrupt_rewrite_nudge_ramas() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("rt_corrupt");
        let p = format!("{}\\notas.md", dir);
        std::fs::write(&p, "# notas\n").unwrap();
        let msg = corrupt_rewrite_nudge(&TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("{dir}\nnotas.md"),
            target_file: p.clone(),
            ..Default::default()
        });
        assert!(msg.starts_with("El HTML está CORRUPTO"), "{msg}");
        assert!(msg.contains(&format!("Ruta: {p}")));
        assert!(msg.contains("@@NEXT@@"));
        assert!(msg.contains("CONTINUE"));
        let desktop = crate::workspace::user_desktop_dir();
        if desktop.trim().is_empty() {
            return;
        }
        let bare = corrupt_rewrite_nudge(&TaskSpec {
            target_file: format!("{desktop}\\index.html"),
            ..Default::default()
        });
        assert!(!bare.contains("Ruta:"));
    }

    #[test]
    fn test_force_tool_nudge_ramas() {
        let plan = force_tool_nudge(&TaskSpec::default(), 2);
        assert!(plan.starts_with("STOP."), "{plan}");
        assert!(!plan.contains("Archivo:"));

        let dir = crate::tests_support::temp_dir("rt_force");
        let p = format!("{}\\notas.md", dir);
        let body = format!(
            "# notas\n- un punto\n{}\n{}\n<!-- CONTINUE -->\n",
            tg("html"),
            cl("html")
        );
        std::fs::write(&p, body).unwrap();
        let with_file = force_tool_nudge(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: format!("{dir}\nnotas.md"),
                target_file: p.clone(),
                ..Default::default()
            },
            0,
        );
        assert!(with_file.contains(&format!("Archivo: {p}")), "{with_file}");
        let hint = crate::partial::edit_hint_from_file(&p);
        assert!(!hint.is_empty());
        assert!(with_file.contains(&hint), "{with_file}");

        let c = format!("{}\\c.html", dir);
        std::fs::write(&c, "<style>...</style>").unwrap();
        let corrupto = force_tool_nudge(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: format!("{dir}\nc.html"),
                target_file: c.clone(),
                ..Default::default()
            },
            1,
        );
        assert!(corrupto.starts_with("El HTML está CORRUPTO"), "{corrupto}");
    }
}
