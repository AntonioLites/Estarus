//! El presupuesto de búsquedas del turno, port de
//! `Estarus/internal/estarus/agent_search_budget.go` (Hermes/OpenCode-style):
//! unas pocas búsquedas y a editar — los nudges no bastaban.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value;

use estarus_rules::loop_helpers::tool_result_succeeded;
use estarus_rules::natives::{
    normalize_native_tool_name, string_arg, NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_EDIT_FILE,
    NATIVE_TOOL_FIND, NATIVE_TOOL_GREP, NATIVE_TOOL_LIST_DIR, NATIVE_TOOL_READ_FILE,
    NATIVE_TOOL_WEB_FETCH, NATIVE_TOOL_WEB_SEARCH, NATIVE_TOOL_WRITE_FILE,
};
use estarus_rules::types::{
    AgentToolStep, MAX_FILE_READS_PER_TURN, MAX_INSPECT_SEARCHES, MAX_INSPECT_TOOLS,
    MAX_SEARCH_WITHOUT_EDIT,
};

use super::tools_kit::tool_name_of;

/// El presupuesto del turno (`searchTurnBudget`).
pub struct SearchTurnBudget {
    inner: Mutex<BudgetInner>,
}

#[derive(Default)]
struct BudgetInner {
    armed: bool,
    inspect: bool,
    calls: i32,
    web_calls: i32,
    tool_calls: i32,
    last: String,
    repeat: i32,
    shown: bool,
    seen: std::collections::HashSet<String>,
    /// Lecturas/búsquedas fallidas repetidas con la misma ruta — el freno
    /// contra bucles de read_file «ruta no encontrada» (falla real del 29/09:
    /// 11 relecturas idénticas). Un fallo de OTRO turno no condena los
    /// reintentos legítimos de este (A2); y con fallos acumulados el dedupe
    /// «ya tienes ese resultado» se levanta.
    read_failures: HashMap<String, i32>,
}

/// `readFailureKey`: normaliza (herramienta, ruta/patrón/consulta). web desde
/// el bug 11/10: el lazo quemó 65 búsquedas idénticas sin breaker.
pub fn read_failure_key(
    name: &str,
    args: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    let n = normalize_native_tool_name(name);
    match n.as_str() {
        NATIVE_TOOL_READ_FILE | NATIVE_TOOL_LIST_DIR | NATIVE_TOOL_GREP | NATIVE_TOOL_FIND => {
            let path = string_arg(
                args,
                &[
                    "path",
                    "file_path",
                    "directory",
                    "dir",
                    "pattern",
                    "query",
                    "q",
                    "glob",
                ],
            )
            .trim()
            .to_lowercase();
            if path.is_empty() {
                return None;
            }
            Some(format!("{n}|{path}"))
        }
        NATIVE_TOOL_WEB_SEARCH => {
            let q = string_arg(args, &["query", "q", "search", "pregunta"])
                .trim()
                .to_lowercase();
            if q.is_empty() {
                return None;
            }
            Some(format!("{n}|{q}"))
        }
        NATIVE_TOOL_WEB_FETCH => {
            let u = string_arg(args, &["url", "link", "href"])
                .trim()
                .to_lowercase();
            if u.is_empty() {
                return None;
            }
            Some(format!("{n}|{u}"))
        }
        _ => None,
    }
}

impl SearchTurnBudget {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(BudgetInner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BudgetInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `noteReadFailure`.
    pub fn note_read_failure(&self, name: &str, args: &serde_json::Map<String, serde_json::Value>) {
        let Some(key) = read_failure_key(name, args) else {
            return;
        };
        *self.lock().read_failures.entry(key).or_insert(0) += 1;
    }

    /// `blockRepeatedReadFailure`: la MISMA lectura ya falló dos veces —
    /// repetirla no cambia el resultado; hay que cambiar de enfoque.
    pub fn block_repeated_read_failure(
        &self,
        name: &str,
        args: &serde_json::Map<String, serde_json::Value>,
    ) -> String {
        let inner = self.lock();
        let Some(key) = read_failure_key(name, args) else {
            return String::new();
        };
        if inner.read_failures.get(&key).copied().unwrap_or(0) < 2 {
            return String::new();
        }
        let n = normalize_native_tool_name(name);
        if n == NATIVE_TOOL_WEB_SEARCH || n == NATIVE_TOOL_WEB_FETCH {
            return "Esta misma búsqueda web ya falló 2 veces. NO la repitas: cambia los términos, abre una URL concreta con web_fetch, o di al usuario que no encontraste datos fiables y usa lo que ya sabes para completar la tarea.".to_string();
        }
        "Esta misma llamada ya falló 2 veces y la ruta NO existe. NO la repitas: llama list_dir sobre la carpeta de trabajo para ver las rutas reales, o escribe el archivo con write_file si toca crearlo.".to_string()
    }

    /// `reset`.
    pub fn reset(&self) {
        let mut inner = self.lock();
        *inner = BudgetInner::default();
    }

    /// `arm`.
    pub fn arm(&self, on: bool, inspect: bool) {
        let mut inner = self.lock();
        *inner = BudgetInner {
            armed: on,
            inspect,
            seen: std::collections::HashSet::new(),
            read_failures: HashMap::new(),
            ..Default::default()
        };
    }

    /// `exhausted`.
    pub fn exhausted(&self) -> bool {
        let inner = self.lock();
        let limit = if inner.inspect {
            MAX_INSPECT_SEARCHES
        } else {
            MAX_SEARCH_WITHOUT_EDIT
        };
        inner.armed && inner.calls >= limit
    }

    /// `webExhausted` (en inspección la cuota va casada con «exhausted»).
    pub fn web_exhausted(&self) -> bool {
        let inner = self.lock();
        if inner.inspect {
            inner.armed && inner.calls >= MAX_INSPECT_SEARCHES
        } else {
            inner.armed && inner.web_calls >= MAX_SEARCH_WITHOUT_EDIT
        }
    }

    /// `inspectionExhausted`.
    pub fn inspection_exhausted(&self) -> bool {
        let inner = self.lock();
        inner.armed && inner.inspect && inner.tool_calls >= MAX_INSPECT_TOOLS
    }

    /// `noteMutation`: la mutación abre la ventana LOCAL pero NO devuelve la
    /// cuota web (medusa-abisal: «parche→busco el siguiente bloque→parche»).
    pub fn note_mutation(&self) {
        let mut inner = self.lock();
        inner.calls = 0;
        inner.tool_calls = 0;
        inner.last = String::new();
        inner.repeat = 0;
        inner.shown = false;
        inner.seen.clear();
    }

    /// `refuseFileTaskToolRepeat`.
    pub fn refuse_file_task_tool_repeat(
        &self,
        name: &str,
        args: &serde_json::Map<String, serde_json::Value>,
    ) -> String {
        let mut inner = self.lock();
        if !inner.armed || inner.inspect {
            return String::new();
        }
        let n = normalize_native_tool_name(name);
        if !matches!(
            n.as_str(),
            NATIVE_TOOL_READ_FILE
                | NATIVE_TOOL_GREP
                | NATIVE_TOOL_FIND
                | NATIVE_TOOL_WEB_SEARCH
                | NATIVE_TOOL_WEB_FETCH
        ) {
            return String::new();
        }
        let path = string_arg(
            args,
            &[
                "path",
                "file_path",
                "directory",
                "dir",
                "url",
                "link",
                "href",
            ],
        )
        .trim()
        .to_lowercase();
        let detail = match n.as_str() {
            NATIVE_TOOL_GREP | NATIVE_TOOL_FIND => {
                normalize_search_pattern(&string_arg(args, &["pattern", "query", "q", "glob"]))
            }
            NATIVE_TOOL_READ_FILE => [
                string_arg(args, &["start_line", "startLine", "offset"]),
                string_arg(args, &["line_count", "lineCount", "limit"]),
                string_arg(args, &["mode"]),
            ]
            .join(":"),
            NATIVE_TOOL_WEB_SEARCH => {
                canonical_search_key(&string_arg(args, &["query", "q", "search", "pregunta"]))
            }
            _ => string_arg(args, &["url", "link", "href"]),
        };
        let key = format!("{n}|{path}|{}", detail.to_lowercase());
        // A2: con fallos acumulados en esa clave, el «ya tienes ese resultado»
        // es mentira — se deja repetir.
        if let Some(fail_key) = read_failure_key(name, args) {
            if inner.read_failures.get(&fail_key).copied().unwrap_or(0) > 0 {
                return String::new();
            }
        }
        if inner.seen.contains(&key) {
            return "No se repite: ya tienes ese resultado. Llama apply_patch o edit_file AHORA con un cambio concreto.".to_string();
        }
        if inner.tool_calls >= MAX_FILE_READS_PER_TURN {
            return "Presupuesto de lectura/búsqueda agotado en este turno. Llama apply_patch o edit_file AHORA.".to_string();
        }
        inner.seen.insert(key);
        inner.tool_calls += 1;
        String::new()
    }

    /// `refuseInspectionToolRepeat`.
    pub fn refuse_inspection_tool_repeat(
        &self,
        name: &str,
        args: &serde_json::Map<String, serde_json::Value>,
    ) -> String {
        let mut inner = self.lock();
        if !inner.armed || !inner.inspect {
            return String::new();
        }
        let n = normalize_native_tool_name(name);
        if !matches!(
            n.as_str(),
            NATIVE_TOOL_READ_FILE
                | NATIVE_TOOL_LIST_DIR
                | NATIVE_TOOL_GREP
                | NATIVE_TOOL_FIND
                | NATIVE_TOOL_WEB_SEARCH
                | NATIVE_TOOL_WEB_FETCH
        ) {
            return String::new();
        }
        let path = string_arg(
            args,
            &[
                "path",
                "file_path",
                "directory",
                "dir",
                "url",
                "link",
                "href",
            ],
        )
        .trim()
        .to_lowercase();
        let detail = match n.as_str() {
            NATIVE_TOOL_GREP | NATIVE_TOOL_FIND | NATIVE_TOOL_WEB_SEARCH => {
                normalize_search_pattern(&string_arg(
                    args,
                    &["pattern", "query", "q", "glob", "search", "pregunta"],
                ))
            }
            NATIVE_TOOL_READ_FILE => [
                string_arg(args, &["start_line", "startLine", "offset"]),
                string_arg(args, &["line_count", "lineCount", "limit"]),
            ]
            .join(":"),
            _ => string_arg(args, &["url", "link", "href"]),
        };
        let key = format!("{n}|{path}|{}", detail.to_lowercase());
        if let Some(fail_key) = read_failure_key(name, args) {
            if inner.read_failures.get(&fail_key).copied().unwrap_or(0) > 0 {
                return String::new();
            }
        }
        if inner.seen.contains(&key) {
            return "No se repite: esa inspección ya se ejecutó. Usa el resultado disponible y responde al usuario.".to_string();
        }
        if inner.tool_calls >= MAX_INSPECT_TOOLS {
            return "Presupuesto de inspección agotado. Usa los resultados disponibles y responde al usuario.".to_string();
        }
        inner.seen.insert(key);
        inner.tool_calls += 1;
        String::new()
    }

    /// `refuseSearchSpam`.
    pub fn refuse_search_spam(&self, name: &str, pattern: &str) -> String {
        let n = normalize_native_tool_name(name);
        if !counts_as_search_tool(&n) {
            return String::new();
        }
        let mut inner = self.lock();
        if !inner.armed {
            return String::new();
        }
        let key = normalize_search_pattern(pattern);
        if !key.is_empty() && key == inner.last {
            inner.repeat += 1;
        } else {
            inner.last = key.clone();
            inner.repeat = 1;
        }
        let web = n == NATIVE_TOOL_WEB_SEARCH || n == NATIVE_TOOL_WEB_FETCH;
        inner.calls += 1;
        if web {
            inner.web_calls += 1;
        }
        let dup = inner.repeat >= 2 && !key.is_empty();
        let limit = if inner.inspect {
            MAX_INSPECT_SEARCHES
        } else {
            MAX_SEARCH_WITHOUT_EDIT
        };
        let mut over = inner.calls > limit;
        if web && !inner.inspect {
            // La cuota web es por turno, no por parche (medusa-abisal).
            over = over || inner.web_calls > MAX_SEARCH_WITHOUT_EDIT;
        }
        if !dup && !over {
            return String::new();
        }
        if inner.shown {
            return "no se ejecutó: límite de búsquedas".to_string();
        }
        inner.shown = true;
        if inner.inspect {
            if dup {
                return "Ya buscaste ese patrón. Usa el resultado disponible y responde al usuario.".to_string();
            }
            return "Presupuesto de búsquedas de inspección agotado. Responde con lo que ya has leído.".to_string();
        }
        if dup {
            if web {
                return "Ya ejecutaste esa llamada web y el resultado no va a cambiar. NO la repitas: cambia los términos, abre otra URL, o escribe ya con write_file/apply_patch lo que falte.".to_string();
            }
            return "Ya buscaste ese patrón. PARA de usar grep/find. Llama apply_patch o edit_file ahora.".to_string();
        }
        if web {
            return "Límite de búsquedas en este turno. PROHIBIDO web_search y web_fetch. Llama write_file, apply_patch o edit_file YA con un cambio concreto.".to_string();
        }
        "Límite de búsquedas en este turno. PROHIBIDO grep/find. Llama apply_patch o edit_file ahora.".to_string()
    }

    /// `toolsForAgentRound`: la superficie se recorta según el presupuesto.
    pub fn tools_for_agent_round(&self, base: &[Value]) -> Vec<Value> {
        if self.inspection_exhausted() {
            return Vec::new();
        }
        if self.web_exhausted() {
            // Solo las búsquedas web «saben» a contexto nuevo gratis: si se
            // agotan, el modelo tiene que escribir; las lecturas locales
            // siguen disponibles.
            return hide_web_tools(base);
        }
        if self.exhausted() {
            return hide_search_tools(base);
        }
        base.to_vec()
    }

    /// `noteSuccessfulFileMutationFrom`.
    pub fn note_successful_file_mutation_from(&self, step: &AgentToolStep) {
        if !tool_result_succeeded(&step.content) {
            return;
        }
        match normalize_native_tool_name(&step.name).as_str() {
            NATIVE_TOOL_WRITE_FILE | NATIVE_TOOL_EDIT_FILE | NATIVE_TOOL_APPLY_PATCH => {
                self.note_mutation()
            }
            _ => {}
        }
    }
}

impl Default for SearchTurnBudget {
    fn default() -> Self {
        Self::new()
    }
}

/// `countsAsSearchTool` (web desde el bug 11/10).
pub fn counts_as_search_tool(n: &str) -> bool {
    matches!(
        n,
        NATIVE_TOOL_GREP | NATIVE_TOOL_FIND | NATIVE_TOOL_WEB_SEARCH | NATIVE_TOOL_WEB_FETCH
    )
}

/// `normalizeSearchPattern`.
pub fn normalize_search_pattern(raw: &str) -> String {
    let mut p = raw.trim().to_lowercase();
    p = p.replace("\\\\s", " ");
    p.trim_matches(|c| {
        matches!(
            c,
            '"' | '<'
                | '>'
                | '/'
                | '='
                | '['
                | ']'
                | '('
                | ')'
                | '{'
                | '}'
                | '.'
                | '*'
                | '+'
                | '?'
                | '\\'
        )
    })
    .to_string()
}

/// `canonicalSearchKey`: palabras en orden estable (d152d68a: «buscar X en
/// español», «busca X», «X español» eran claves distintas del mismo contenido).
pub fn canonical_search_key(p: &str) -> String {
    let p = normalize_search_pattern(p);
    if p.is_empty() {
        return p;
    }
    let mut words: Vec<&str> = p.split_whitespace().collect();
    words.sort_unstable();
    words.join(" ")
}

/// `hideWebTools`: quita solo web_search/web_fetch; las lecturas locales
/// siguen visibles para ver el efecto de los parches.
pub fn hide_web_tools(tools: &[Value]) -> Vec<Value> {
    let out: Vec<Value> = tools
        .iter()
        .filter(|t| {
            !matches!(
                normalize_native_tool_name(&tool_name_of(t)).as_str(),
                NATIVE_TOOL_WEB_SEARCH | NATIVE_TOOL_WEB_FETCH
            )
        })
        .cloned()
        .collect();
    if out.is_empty() {
        return tools.to_vec();
    }
    out
}

/// `hideSearchTools`: quita grep/find/web y deja el resto.
pub fn hide_search_tools(tools: &[Value]) -> Vec<Value> {
    let out: Vec<Value> = tools
        .iter()
        .filter(|t| {
            !matches!(
                normalize_native_tool_name(&tool_name_of(t)).as_str(),
                NATIVE_TOOL_GREP
                    | NATIVE_TOOL_FIND
                    | NATIVE_TOOL_WEB_SEARCH
                    | NATIVE_TOOL_WEB_FETCH
            )
        })
        .cloned()
        .collect();
    if out.is_empty() {
        return tools.to_vec();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(pairs: &[(&str, &str)]) -> serde_json::Map<String, serde_json::Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string())))
            .collect()
    }

    #[test]
    fn test_read_failure_key_y_freno() {
        let a = args(&[("path", " C:\\X\\nota.md ")]);
        let key = read_failure_key(NATIVE_TOOL_READ_FILE, &a).unwrap();
        assert!(key.starts_with("read_file|c:"));
        let b = SearchTurnBudget::new();
        b.note_read_failure(NATIVE_TOOL_READ_FILE, &a);
        assert_eq!(b.block_repeated_read_failure(NATIVE_TOOL_READ_FILE, &a), "");
        b.note_read_failure(NATIVE_TOOL_READ_FILE, &a);
        assert!(
            b.block_repeated_read_failure(NATIVE_TOOL_READ_FILE, &a)
                .contains("NO la repitas"),
            "a la tercera, fuera"
        );
        // La web lleva su propio mensaje.
        let web = args(&[("query", "eclipse")]);
        b.note_read_failure(NATIVE_TOOL_WEB_SEARCH, &web);
        b.note_read_failure(NATIVE_TOOL_WEB_SEARCH, &web);
        assert!(b
            .block_repeated_read_failure(NATIVE_TOOL_WEB_SEARCH, &web)
            .contains("búsqueda web"));
        // Herramientas fuera del freno no tienen clave.
        assert!(read_failure_key("write_file", &a).is_none());
    }

    #[test]
    fn test_refuse_search_spam_duplicado() {
        let b = SearchTurnBudget::new();
        b.arm(true, false);
        assert_eq!(b.refuse_search_spam(NATIVE_TOOL_GREP, "patron"), "");
        assert!(
            b.refuse_search_spam(NATIVE_TOOL_GREP, "patron")
                .contains("Ya buscaste ese patrón"),
            "el duplicado se corta"
        );
        // La tercera vuelve al aviso corto (ya mostrado).
        assert_eq!(
            b.refuse_search_spam(NATIVE_TOOL_GREP, "patron"),
            "no se ejecutó: límite de búsquedas"
        );
    }

    #[test]
    fn test_presupuesto_busquedas() {
        let b = SearchTurnBudget::new();
        b.arm(true, false);
        // MAX_SEARCH_WITHOUT_EDIT = 4 búsquedas sin editar.
        for i in 0..4 {
            assert_eq!(
                b.refuse_search_spam(NATIVE_TOOL_FIND, &format!("p{i}")),
                "",
                "la búsqueda {i} pasa"
            );
        }
        // La quinta se corta con PROHIBIDO.
        assert!(b
            .refuse_search_spam(NATIVE_TOOL_FIND, "p4")
            .contains("PROHIBIDO grep/find"));
        assert!(b.exhausted());
        // La mutación abre la ventana local, no la web.
        b.note_mutation();
        assert!(!b.exhausted());
    }

    #[test]
    fn test_cuota_web_por_turno() {
        let b = SearchTurnBudget::new();
        b.arm(true, false);
        for i in 0..4 {
            let _ = b.refuse_search_spam(NATIVE_TOOL_WEB_SEARCH, &format!("q{i}"));
        }
        // La mutación NO devuelve la cuota web (medusa-abisal).
        b.note_mutation();
        assert!(
            b.refuse_search_spam(NATIVE_TOOL_WEB_SEARCH, "q4")
                .contains("PROHIBIDO web_search"),
            "la web no se rescata tras parchear"
        );
    }

    #[test]
    fn test_refuse_file_task_repeat_y_canonical() {
        let b = SearchTurnBudget::new();
        b.arm(true, false);
        let a = args(&[("path", "C:\\x\\a.html")]);
        assert_eq!(
            b.refuse_file_task_tool_repeat(NATIVE_TOOL_READ_FILE, &a),
            ""
        );
        assert!(b
            .refuse_file_task_tool_repeat(NATIVE_TOOL_READ_FILE, &a)
            .contains("No se repite"));
        // canonicalSearchKey: palabras ordenadas.
        // El orden de palabras se estabiliza (el bug d152d68a era «buscar X
        // en español» vs «X español» — mismas palabras, claves distintas).
        assert_eq!(
            canonical_search_key("buscar el eclipse en español"),
            canonical_search_key("el eclipse buscar español en")
        );
        // Palabras distintas siguen distintas (no hay stemming).
        assert_ne!(
            canonical_search_key("busca el eclipse en español"),
            canonical_search_key("buscar el eclipse en español")
        );
        assert_eq!(normalize_search_pattern(" \"<a>+\" "), "a");
    }

    #[test]
    fn test_tools_for_agent_round() {
        let b = SearchTurnBudget::new();
        b.arm(true, false);
        let base = vec![
            openai_tool("grep"),
            openai_tool("web_search"),
            openai_tool("write_file"),
        ];
        // Sin agotar: tal cual.
        assert_eq!(b.tools_for_agent_round(&base).len(), 3);
        // Agotadas las búsquedas: quedan las no-búsqueda.
        for i in 0..MAX_SEARCH_WITHOUT_EDIT {
            let _ = b.refuse_search_spam(NATIVE_TOOL_FIND, &format!("p{i}"));
        }
        let got = b.tools_for_agent_round(&base);
        let names: Vec<String> = got.iter().map(tool_name_of).collect();
        assert!(names.contains(&"write_file".to_string()));
        assert!(!names.contains(&"grep".to_string()));
        // En inspección agotada: sin herramientas.
        let b2 = SearchTurnBudget::new();
        b2.arm(true, true);
        for i in 0..MAX_INSPECT_TOOLS {
            let _ = b2.refuse_inspection_tool_repeat(
                NATIVE_TOOL_READ_FILE,
                &args(&[("path", &format!("f{i}"))]),
            );
        }
        assert!(b2.tools_for_agent_round(&base).is_empty());
    }

    fn openai_tool(name: &str) -> Value {
        serde_json::json!({
            "type": "function",
            "function": {"name": name, "description": "", "parameters": {}},
        })
    }
}
