//! El registro de herramientas del lazo, port de
//! `Estarus/internal/estarus/agent_tools.go`: los módulos de producto que el
//! agente puede consultar y los bloques de prompt compartidos.

use estarus_rules::types::AgentToolStep;

/// Las claves de los módulos de producto (los literales `toolVaultRead`… de Go;
/// `web_search`/`web_fetch` y los shell vienen de exec_tools).
pub const TOOL_VAULT_READ: &str = "vault_read";
pub const TOOL_VIDEO_READ: &str = "video_read";
pub const TOOL_LEADS_READ: &str = "leads_read";
pub const TOOL_AUTOMATIONS_READ: &str = "automations_read";
pub const TOOL_EMPLEO_READ: &str = "empleo_read";
pub const TOOL_READ_SKILL: &str = "read_skill";
pub const TOOL_WEB_SEARCH: &str = "web_search";
pub const TOOL_WEB_FETCH: &str = "web_fetch";
pub const TOOL_SHELL_CMD: &str = "shell_cmd";
pub const TOOL_SHELL_POWERSHELL: &str = "shell_powershell";

/// `knownAgentTools`: la descripción por módulo.
pub fn known_agent_tools() -> Vec<(&'static str, &'static str)> {
    vec![
        (TOOL_VAULT_READ, "Leer la Biblioteca de conocimiento"),
        (TOOL_VIDEO_READ, "Consultar la librería de Video Studio"),
        (
            TOOL_LEADS_READ,
            "Consultar pestañas y favoritos de MapaLeads",
        ),
        (TOOL_AUTOMATIONS_READ, "Consultar automatizaciones locales"),
        (TOOL_EMPLEO_READ, "Consultar perfil y tracker de Empleo"),
        (
            TOOL_READ_SKILL,
            "Leer el contenido completo de una skill por nombre",
        ),
    ]
}

/// `agentToolOrder`.
pub fn agent_tool_order() -> Vec<&'static str> {
    vec![
        TOOL_VAULT_READ,
        TOOL_VIDEO_READ,
        TOOL_LEADS_READ,
        TOOL_AUTOMATIONS_READ,
        TOOL_EMPLEO_READ,
        TOOL_READ_SKILL,
    ]
}

/// ¿El nombre es de los módulos de producto?
pub fn is_known_agent_tool(tool: &str) -> bool {
    known_agent_tools().iter().any(|(id, _)| *id == tool)
}

/// `nativeLoopSessionTools`.
pub fn native_loop_session_tools() -> Vec<&'static str> {
    vec![
        TOOL_WEB_SEARCH,
        TOOL_WEB_FETCH,
        TOOL_SHELL_CMD,
        TOOL_SHELL_POWERSHELL,
        "git_status",
        "git_diff",
        "git_commit",
    ]
}

/// `normalizeToolList`: solo acepta ids de módulo, sin duplicados.
pub fn normalize_tool_list(tools: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(tools.len());
    for tool in tools {
        let tool = tool.trim().to_lowercase();
        if !is_known_agent_tool(&tool) || seen.contains(&tool) {
            continue;
        }
        seen.push(tool.clone());
        out.push(tool);
    }
    out
}

/// `mergeAgentToolLists`: conserva los módulos de producto y las nativas del
/// lazo (normalizeToolList NO compone la superficie de ejecución).
pub fn merge_agent_tool_lists(groups: &[&[String]]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for tools in groups {
        for tool in *tools {
            let tool = tool.trim().to_lowercase();
            if tool.is_empty() || seen.contains(&tool) {
                continue;
            }
            if !is_known_agent_tool(&tool) {
                let native = native_loop_session_tools()
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&tool));
                if !native {
                    continue;
                }
            }
            seen.push(tool.clone());
            out.push(tool);
        }
    }
    out
}

/// `sessionHasTool`.
pub fn session_has_tool(tools: &[String], tool: &str) -> bool {
    let tool = tool.trim().to_lowercase();
    tools.iter().any(|item| item.eq_ignore_ascii_case(&tool))
}

/// `skillsPromptBlock`: la sección «### Skills» del system prompt (la
/// descripción de read_skill remite a ella).
pub fn skills_prompt_block(skills: &[SkillSummary]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut b = String::from("### Skills\n");
    b.push_str("Skills disponibles (lee el body con read_skill si una te sirve para la tarea):\n");
    for skill in skills {
        b.push_str("- ");
        b.push_str(&skill.name);
        b.push_str(" — ");
        let mut detail = crate::stores::truncate_runes(&skill.when_to_use, 250);
        if detail.is_empty() {
            detail = crate::stores::truncate_runes(&skill.description, 180);
        }
        b.push_str(&detail);
        b.push('\n');
    }
    b
}

/// Lo que el bloque necesita de una skill (el Go usa el store completo).
pub struct SkillSummary {
    pub name: String,
    pub when_to_use: String,
    pub description: String,
}

/// `computerUsePromptBlock`: observa → actúa → verifica. Viaja SOLO con el
/// interruptor maestro ON.
pub fn computer_use_prompt_block() -> String {
    let mut b = String::from("### Pantalla y control\n");
    b.push_str("Tienes control del ordenador (el usuario lo ha activado en Ajustes): SÍ puedes mover el ratón, hacer click, arrastrar, scrollear, teclear y capturar la pantalla con tus herramientas. Nunca digas que no puedes controlarlo: llama a la herramienta.\n");
    b.push_str("- OBSERVA antes de actuar: screenshot (pantalla completa) o capture_app (una ventana), y usa las imágenes que recibes en los resultados.\n");
    b.push_str("- Para abrir un archivo o carpeta usa open_path; para señalar algo en pantalla, move_mouse/click.\n");
    b.push_str("- ACTÚA con move_mouse/click/drag/scroll/type_text/press_key. Las coordenadas son píxeles absolutos del ESCRITORIO VIRTUAL completo (todas las pantallas juntas; 0,0 arriba-izquierda); ante la duda llama screen_size, que lista cada monitor con su rango.\n");
    b.push_str("- MULTI-MONITOR: las capturas abarcan TODAS las pantallas y llegan REDUCIDAS. Cada resultado de captura te da la escala exacta: multiplica las posiciones que midas en la imagen por esa escala; no fijes límites por una sola pantalla.\n");
    b.push_str("- VERIFICA tras cada acción relevante con otra screenshot antes de seguir; si algo no salió, ajusta en lugar de repetir a ciegas.\n");
    b.push_str("- Para localizar una app usa list_windows (trae la posición y tamaño de cada ventana) y luego capture_app por su id o título (su resultado te da el origen para sumar al medir dentro de la ventana).\n");
    b.push_str("- CAPA SEMÁNTICA (UIA): `get_app_state` lee la lista de elementos de una ventana con su índice `eN` y devuelve `state_id`; `press_element`, `set_element_value` y `scroll_element` actúan por elemento (más fiable que el píxel). Prefiere siempre el elemento a11y; si no hay o el patrón falla, cae al camino de píxeles (move_mouse/click).\n");
    b.push_str("- No teclees ni hagas click a menos que la tarea del usuario lo pida.\n");
    b
}

/// `ListAgentTools` (la vista del selector de la UI).
pub fn list_agent_tools() -> Vec<AgentToolStep> {
    let _ = AgentToolStep::default();
    native_loop_session_tools()
        .into_iter()
        .map(|id| AgentToolStep {
            name: id.to_string(),
            title: known_agent_tools()
                .into_iter()
                .find(|(k, _)| *k == id)
                .map(|(_, label)| label.to_string())
                .unwrap_or_else(|| id.to_string()),
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_y_merge() {
        let got = normalize_tool_list(&[
            " Vault_Read ".into(),
            "vault_read".into(),
            "web_search".into(),
            "".into(),
        ]);
        assert_eq!(got, vec!["vault_read"], "solo módulos, sin duplicados");
        let nativas = vec!["web_search".to_string()];
        let modulo = vec!["vault_read".to_string()];
        let got = merge_agent_tool_lists(&[&nativas, &modulo]);
        assert!(got.contains(&"web_search".to_string()));
        assert!(got.contains(&"vault_read".to_string()));
        // Una nativa fuera del lazo (p. ej. delete_path) no entra por el merge.
        let extra = vec!["delete_path".to_string()];
        assert!(!merge_agent_tool_lists(&[&extra]).contains(&"delete_path".to_string()));
    }

    #[test]
    fn test_session_has_tool() {
        let tools = vec!["Web_Search".to_string()];
        assert!(session_has_tool(&tools, " web_search "));
        assert!(!session_has_tool(&tools, "grep"));
    }

    #[test]
    fn test_skills_prompt_block() {
        assert_eq!(skills_prompt_block(&[]), "");
        let got = skills_prompt_block(&[SkillSummary {
            name: "crear-html".into(),
            when_to_use: "cuando el usuario pida una web".into(),
            description: String::new(),
        }]);
        assert!(got.starts_with("### Skills\n"));
        assert!(got.contains("- crear-html — cuando el usuario pida una web"));
    }

    #[test]
    fn test_computer_use_prompt_block() {
        let got = computer_use_prompt_block();
        assert!(got.starts_with("### Pantalla y control\n"));
        assert!(got.contains("OBSERVA antes de actuar"));
        assert!(got.contains("MULTI-MONITOR"));
        assert!(got.contains("CAPA SEMÁNTICA (UIA)"));
    }

    #[test]
    fn test_list_agent_tools() {
        let got = list_agent_tools();
        assert_eq!(got.len(), 7);
        assert!(got
            .iter()
            .any(|s| s.name == "web_search" && s.title == "web_search"));
        // Los git van con su nombre como label (el Go deja id si no hay label).
        assert!(got
            .iter()
            .any(|s| s.name == "git_status" && s.title == "git_status"));
    }
}
