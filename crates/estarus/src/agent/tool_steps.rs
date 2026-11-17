//! Preparación de pasos y detección de tool web, port de
//! `Estarus/internal/estarus/agent_tool_steps.go` (lo vivo del archivo tras
//! R26) y de la heurística de tiempo de `agent_exec_tools.go`.

use estarus_rules::types::AgentToolStep;

/// `looksLikeWeatherQuery` (agent_exec_tools.go).
pub fn looks_like_weather_query(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    const HINTS: [&str; 9] = [
        "tiempo",
        "clima",
        "temperatura",
        "llueve",
        "lluvia",
        "meteorolog",
        "hace calor",
        "hace frío",
        "hace frio",
    ];
    HINTS.iter().any(|h| lower.contains(h))
}

/// `needsWebTool`.
pub fn needs_web_tool(prompt: &str) -> bool {
    if looks_like_weather_query(prompt) {
        return true;
    }
    let clean = prompt.trim();
    let lower = clean.to_lowercase();
    const GREETINGS: [&str; 10] = [
        "hola",
        "buenas",
        "buenos días",
        "buenos dias",
        "hey",
        "hi",
        "hello",
        "qué tal",
        "que tal",
        "gracias",
    ];
    for g in GREETINGS {
        if lower == g
            || lower.starts_with(&format!("{g} "))
            || lower.starts_with(&format!("{g}!"))
            || lower.starts_with(&format!("{g},"))
        {
            return false;
        }
    }
    if super::web_search::is_search_affirmation(clean) {
        // Se maneja via historial en resolveWebSearchQuery.
        return false;
    }
    if super::web_search::looks_like_factual_question(clean) {
        return true;
    }
    if clean.chars().count() < 16 && !clean.contains('?') {
        return false;
    }
    const HINTS: [&str; 20] = [
        "busca",
        "buscar",
        "internet",
        "web",
        "noticias",
        "quién es",
        "quien es",
        "qué es",
        "que es",
        "precio",
        "actual",
        "hoy",
        "wikipedia",
        "http://",
        "https://",
        "cuándo",
        "cuando",
        "fecha",
        "próximo",
        "proximo",
    ];
    // (El Go añade «eclipse» como pista; misma lista.)
    if lower.contains("eclipse") {
        return true;
    }
    HINTS.iter().any(|h| lower.contains(h))
}

/// `formatToolStepsForPrompt`: los resultados reales de herramientas ya
/// ejecutadas, para sembrarlos en el prompt.
pub fn format_tool_steps_for_prompt(steps: &[AgentToolStep]) -> String {
    if steps.is_empty() {
        return String::new();
    }
    let mut b = String::from(
        "Resultados reales de herramientas ya ejecutadas (úsalos; no digas que no tienes acceso):\n\n",
    );
    for step in steps {
        b.push_str("### ");
        b.push_str(&step.title);
        b.push('\n');
        b.push_str(&step.content);
        b.push_str("\n\n");
    }
    b
}
