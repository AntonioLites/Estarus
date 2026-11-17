//! El cierre del artículo del lado del harness, port de
//! `Estarus/internal/estarus/agent_finalize.go`: cuando el modelo dejó
//! residuos de continuación (marcador CONTINUE / junk de truncación) pero el
//! archivo ya está estructuralmente cerrado, se quitan y se cierra el
//! documento — alineado con ZCode, que no usa marcadores.

use estarus_rules::done::{resolve_target_file, text_looks_skeleton};
use estarus_rules::goal::{fix_dead_render_engine, fix_unstarted_canvas_engine};
use estarus_rules::loop_helpers::last_file_mutation_carries_build_directive;
use estarus_rules::partial::{placeholder_comment_in, text_has_continue_marker};
use estarus_rules::task_spec::looks_like_html_path;
use estarus_rules::types::{AgentToolStep, TaskSpec};

use super::native_tools::{looks_like_truncation_junk, strip_all_continue_markers};

/// El token del junk de truncación (agent_partial_write.go; también en
/// native_tools/partial_write — misma constante).
pub const TRUNCATION_JUNK_TOKEN: &str = "[TRUNCATED_BY_MAX_TOKENS]";

/// `finalizeClosedArtifact`: devuelve (pasos, true) si quitó o cerró algo.
pub fn finalize_closed_artifact(
    spec: &TaskSpec,
    steps: &[AgentToolStep],
) -> (Vec<AgentToolStep>, bool) {
    let path = resolve_target_file(spec, steps);
    if path.is_empty() {
        return (steps.to_vec(), false);
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return (steps.to_vec(), false);
    };
    let body = raw.trim().to_string();
    if !text_has_continue_marker(&body) && !looks_like_truncation_junk(&body) {
        return (steps.to_vec(), false);
    }
    // El hueco propio del modelo («<!-- SCRIPT -->» donde aún no existe el
    // bloque, reloj-0169) no es cosa del finalizar: mientras falte el bloque
    // que anuncia, hay obra en vuelo, no documento cerrado.
    if !placeholder_comment_in(&body).is_empty() {
        return (steps.to_vec(), false);
    }
    // Obra en vuelo (fallo html-orbe, 0.1.46): mientras la ÚLTIMA escritura del
    // turno siga colgada del apply_patch, el lazo de parcheo está activo y
    // faltan hunks por aterrizar. El marcador intacto sigue empujando los
    // apply_patch (ShouldContinueFileBuild, disco verdad).
    if estarus_rules::partial::file_has_continue_marker(&path)
        && last_file_mutation_carries_build_directive(steps)
    {
        return (steps.to_vec(), false);
    }
    // medusa-abisal (15/10, v0.1.93): que el finalizar no meta por la puerta
    // de atrás lo que la puerta de objetivo aún ve incompleto.
    if !fix_unstarted_canvas_engine(
        &path,
        &format!("{}\n{}", spec.goal_text, spec.display_prompt()),
    )
    .is_empty()
        || !fix_dead_render_engine(&path).is_empty()
    {
        return (steps.to_vec(), false);
    }

    let mut cleaned = strip_all_continue_markers(&body).trim().to_string();
    cleaned = cleaned
        .replace(&format!("{TRUNCATION_JUNK_TOKEN}\n"), "")
        .replace(TRUNCATION_JUNK_TOKEN, "")
        .trim()
        .to_string();

    let lower = cleaned.to_lowercase();
    let htmlish =
        looks_like_html_path(&path) || lower.contains("<html") || lower.contains("<!doctype");
    if htmlish {
        // Esqueleto (style/script inline vacíos): aunque las etiquetas estén
        // cerradas, el contenido sigue a medio construir — es la huella de una
        // respuesta recortada (fallo 11/10 orbe-partículas). No lo finalizamos.
        if text_looks_skeleton(&cleaned) {
            return (steps.to_vec(), false);
        }
        if !lower.contains("<html") && !lower.contains("<!doctype") {
            return (steps.to_vec(), false);
        }
        if !lower.contains("</html>") {
            if !lower.contains("</body>") && !lower.contains("</script>") {
                return (steps.to_vec(), false); // sigue a medias
            }
            cleaned = format!("{cleaned}\n</html>");
        }
        if cleaned.chars().count() < 40 {
            return (steps.to_vec(), false);
        }
    } else if cleaned.chars().count() < 200 {
        // Código pequeño: probablemente sigue en crecimiento.
        return (steps.to_vec(), false);
    }

    if cleaned == body {
        return (steps.to_vec(), false);
    }
    if std::fs::write(&path, &cleaned).is_err() {
        return (steps.to_vec(), false);
    }
    let step = AgentToolStep {
        name: "finalizar".to_string(),
        title: "Articulo finalizado".to_string(),
        content: format!(
            "El harness terminó el articulo: se quitó el marcador de continuación y se cerró el documento. Archivo: {path}"
        ),
        ..Default::default()
    };
    let mut steps = steps.to_vec();
    steps.push(step);
    (steps, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_finalize_quita_marcador_en_html_cerrado() {
        let dir = temp_dir("finalize_ok");
        let path = std::path::Path::new(&dir)
            .join("index.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(
            &path,
            "<!DOCTYPE html>\n<html><body><h1>Hola</h1>\n<!-- CONTINUE -->\n</body></html>",
        )
        .unwrap();
        let spec = TaskSpec {
            target_file: path.clone(),
            ..Default::default()
        };
        let (steps, ok) = finalize_closed_artifact(&spec, &[]);
        assert!(ok, "el cierre debía quitar el marcador");
        assert!(steps.iter().any(|s| s.name == "finalizar"));
        let data = std::fs::read_to_string(&path).unwrap();
        assert!(!data.contains("CONTINUE"), "{data}");
        assert!(data.contains("</body></html>"));
    }

    #[test]
    fn test_finalize_no_toca_obra_en_vuelo() {
        let dir = temp_dir("finalize_wip");
        let path = std::path::Path::new(&dir)
            .join("index.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(
            &path,
            "<!DOCTYPE html>\n<html><body><h1>Hola</h1>\n<!-- CONTINUE -->",
        )
        .unwrap();
        let spec = TaskSpec {
            target_file: path.clone(),
            ..Default::default()
        };
        // La última mutación arrastra directiva de construcción: el lazo de
        // parcheo sigue activo, el finalizar no entra.
        let steps = vec![AgentToolStep {
            name: "apply_patch".into(),
            content: "INCOMPLETO: falta el bloque del canvas".into(),
            ..Default::default()
        }];
        let (_, ok) = finalize_closed_artifact(&spec, &steps);
        assert!(!ok, "con obra en vuelo no se cierra");
        assert!(std::fs::read_to_string(&path).unwrap().contains("CONTINUE"));
    }

    #[test]
    fn test_finalize_esqueleto_y_sin_marcador() {
        let dir = temp_dir("finalize_skel");
        let path = std::path::Path::new(&dir)
            .join("index.html")
            .to_string_lossy()
            .to_string();
        // Esqueleto vacío: no se cierra aunque traiga marcador.
        std::fs::write(&path, "<!DOCTYPE html>\n<html><head><style></style></head>\n<body>\n<!-- CONTINUE -->\n</body></html>")
            .unwrap();
        let spec = TaskSpec {
            target_file: path.clone(),
            ..Default::default()
        };
        let (_, ok) = finalize_closed_artifact(&spec, &[]);
        assert!(!ok, "un esqueleto vacío no se cierra");
        // Sin marcador ni junk: fuera.
        let path2 = std::path::Path::new(&dir)
            .join("limpio.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(&path2, "<!DOCTYPE html>\n<html><body>listo</body></html>").unwrap();
        let spec2 = TaskSpec {
            target_file: path2,
            ..Default::default()
        };
        assert!(!finalize_closed_artifact(&spec2, &[]).1);
    }
}
