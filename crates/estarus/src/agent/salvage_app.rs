//! Salvamento de Pensó con código sin aplicar, port de
//! `Estarus/internal/estarus/agent_salvage_app.go` (`harnessApplyThoughtChunk`):
//! si el modelo planeó código en el «Pensó» pero nunca llamó apply_patch, el
//! harness aplica el trozo él mismo. La escritura va por el pipeline completo
//! (el despacho lo inyecta el orquestador F8); sin despacho escribe directo,
//! como la rama `a == nil` de Go.

use estarus_rules::done::resolve_target_file;
use estarus_rules::natives::NATIVE_TOOL_WRITE_FILE;
use estarus_rules::salvage::{extract_thought_code_chunk, insert_html_script_chunk};
use estarus_rules::task_spec::{ensure_canonical_html_target, is_bare_desktop_index_html};
use estarus_rules::types::{AgentToolStep, TaskSpec};

/// El seam de despacho del orquestador: nombre de herramienta + args JSON →
/// paso (el `executeNativeToolContext` de Go, con permisos, hooks y bitácora).
pub type ToolDispatch<'a> = &'a mut (dyn FnMut(&str, &str) -> AgentToolStep + 'static);

/// El seam de `forceRewriteCorruptedHTML` del orquestador (F8).
pub type ForceRewriteSeam<'a> = &'a dyn Fn(&TaskSpec) -> Vec<AgentToolStep>;

/// La variante con el contexto del turno (la que ata undo/aviso del App).
pub type ForceRewriteCtxSeam<'a> =
    &'a dyn Fn(&crate::agent::turn_context::TurnContext, &TaskSpec) -> Vec<AgentToolStep>;

/// `harnessApplyThoughtChunk`.
pub fn harness_apply_thought_chunk(
    spec: &TaskSpec,
    thought: &str,
    dispatch: Option<ToolDispatch<'_>>,
) -> Vec<AgentToolStep> {
    let mut spec = spec.clone();
    ensure_canonical_html_target(&mut spec);
    let mut path = spec.target_file.trim().to_string();
    if path.is_empty() || is_bare_desktop_index_html(&path) {
        path = resolve_target_file(&spec, &[]);
    }
    if path.is_empty() || is_bare_desktop_index_html(&path) {
        return Vec::new();
    }
    let chunk = extract_thought_code_chunk(thought);
    if chunk.is_empty() {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let (next, inserted) = insert_html_script_chunk(&raw, &chunk);
    if !inserted || next == raw {
        return Vec::new();
    }
    let args = serde_json::json!({"path": path, "content": next}).to_string();
    let Some(dispatch) = dispatch else {
        // Sin App (la rama `a == nil` de Go): escritura directa.
        if std::fs::write(&path, &next).is_err() {
            return Vec::new();
        }
        return vec![AgentToolStep {
            name: NATIVE_TOOL_WRITE_FILE.to_string(),
            title: "Escribir archivo".to_string(),
            content: format!("Harness aplicó un trozo del pensamiento.\nRuta: {path}"),
            preview: Some(
                std::path::Path::new(&path)
                    .file_name()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default(),
            ),
            ..Default::default()
        }];
    };
    let step = dispatch(NATIVE_TOOL_WRITE_FILE, &args);
    if step.content.trim().to_lowercase().starts_with("error") {
        return Vec::new();
    }
    let mut step = step;
    step.content = format!(
        "{}\nHarness: trozo sacado de Pensó aplicado automáticamente.",
        step.content.trim()
    );
    vec![step]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;
    use estarus_rules::types::{TaskKind, TaskSpec};

    #[test]
    fn test_harness_apply_thought_chunk_sin_app() {
        // Espejo de TestV2HarnessApplyThoughtChunk (rama sin despacho).
        let dir = temp_dir("salvage_chunk");
        let path = format!("{dir}\\index.html");
        std::fs::write(&path, "<!DOCTYPE html><html><body><h1>x</h1></body></html>").unwrap();
        let thought = "Patch 4: music\n```javascript\nlet audioCtx = null;\nconst PENTA = [261.63, 293.66];\nfunction setupMusic(){ audioCtx = new AudioContext(); }\n```\nPatch 5: petals";
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            target_file: path.clone(),
            ..Default::default()
        };
        let steps = harness_apply_thought_chunk(&spec, thought, None);
        assert!(!steps.is_empty(), "expected harness patch from thought");
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            raw.contains("AudioContext") || raw.contains("audioCtx"),
            "music chunk not applied: {raw}"
        );
    }

    #[test]
    fn test_harness_apply_thought_chunk_con_despacho() {
        // La variante con despacho inyectado: el pipeline recibe la llamada y
        // el paso sale enriquecido con la nota del harness.
        let dir = temp_dir("salvage_dispatch");
        let path = format!("{dir}\\index.html");
        std::fs::write(&path, "<!DOCTYPE html><html><body><h1>x</h1></body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            target_file: path.clone(),
            ..Default::default()
        };
        let thought = "```javascript\nfunction setupMusic(){ audioCtx = new AudioContext(); }\nconst PENTA = [261.63, 293.66];\nfunction playNote(freq){ const osc = audioCtx.createOscillator(); osc.frequency.value = freq; }\n```";
        let llamadas: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let llamadas2 = llamadas.clone();
        let steps = harness_apply_thought_chunk(
            &spec,
            thought,
            Some(&mut move |name: &str, args: &str| {
                llamadas2
                    .lock()
                    .unwrap()
                    .push((name.to_string(), args.to_string()));
                // El despacho escribe de verdad (el pipeline real: write_file).
                let args_v: serde_json::Value = serde_json::from_str(args).unwrap();
                let p = args_v["path"].as_str().unwrap();
                let c = args_v["content"].as_str().unwrap();
                std::fs::write(p, c).unwrap();
                AgentToolStep {
                    name: name.to_string(),
                    title: "Escribir archivo".to_string(),
                    content: format!("Escrito: {p}\nRuta: {p}"),
                    ..Default::default()
                }
            }),
        );
        let registro = llamadas.lock().unwrap();
        assert_eq!(registro.len(), 1);
        assert_eq!(registro[0].0, NATIVE_TOOL_WRITE_FILE);
        assert_eq!(steps.len(), 1);
        assert!(steps[0].content.contains("Harness: trozo sacado de Pensó"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("audioCtx"), "chunk no aplicado: {raw}");
    }

    #[test]
    fn test_harness_no_aplica_sin_codigo() {
        let dir = temp_dir("salvage_vacio");
        let path = format!("{dir}\\index.html");
        std::fs::write(&path, "<!DOCTYPE html><html><body>ok</body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            target_file: path.clone(),
            ..Default::default()
        };
        let steps = harness_apply_thought_chunk(&spec, "Voy a pensar el CSS.", None);
        assert!(steps.is_empty(), "sin bloque de código no hay rescate");
    }
}
