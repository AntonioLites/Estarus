//! Espejo 1:1 de `internal/estaruscore/rules/goal.go`.

use std::sync::OnceLock;

use regex::Regex;

use crate::types::{AgentToolStep, AgentTurnOptions, TaskKind, TaskSpec};
use crate::types_chat::CoworkMessage;

/// `LooksLikeRunUntilDone` detecta instrucciones explícitas de «no pares» nel
/// prompt del usuariu.
pub fn looks_like_run_until_done(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "no pares",
        "no pare",
        "sin parar",
        "hasta terminar",
        "hasta acabar",
        "hazlo todo",
        "haz todo",
        "termínalo todo",
        "terminalo todo",
        "no me preguntes",
        "no preguntes",
        "sin interrupciones",
        "de una vez",
        "en un solo turno",
        "no te detengas",
        "no te pares",
        "don't stop",
        "until done",
        "do it all",
        "without stopping",
    ];
    for m in markers {
        if lower.contains(m) {
            return true;
        }
    }
    false
}

pub fn apply_goal_to_spec(spec: &mut TaskSpec, opts: &AgentTurnOptions) {
    if spec.is_inspect_task() || spec.kind == TaskKind::Clarify || spec.kind == TaskKind::None {
        spec.goal_mode = false;
        spec.goal_text = String::new();
        return;
    }
    if opts.goal_mode || looks_like_run_until_done(&spec.user_asked) {
        spec.goal_mode = true;
        if !opts.goal_text.trim().is_empty() {
            spec.goal_text = opts.goal_text.trim().to_string();
        } else if spec.goal_text.trim().is_empty() {
            spec.goal_text = spec.display_prompt().trim().to_string();
        }
    }
}

/// `ApplyPlanToSpec` copia las banderas de modo-plan nel spec de la tarea. Les
/// mutaciones queden gated (menú de ferramientes + ejecución) fasta que
/// l'usuariu apruebe'l plan de la tarea.
pub fn apply_plan_to_spec(spec: &mut TaskSpec, opts: &AgentTurnOptions) {
    spec.plan_mode = opts.plan_mode;
    spec.plan_approved = opts.plan_approved;
    spec.plan_text = opts.plan_text.trim().to_string();
    spec.edits_disabled = opts.edits_disabled;
}

pub fn goal_has_placeholders(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return true;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return true,
    };
    let lower = raw.to_lowercase();
    let bad = [
        "@@next@@",
        "[truncated",
        "lorem ipsum",
        "todo:",
        "tbd",
        "pendiente de",
        "añadir aquí",
        "anadir aqui",
    ];
    for b in bad {
        if lower.contains(b) {
            return true;
        }
    }
    // «placeholder» como atributu d'un <input> nun ye marcador: los güecos
    // reales van vacíos o col meandru del propiu borrador. Contener pallabra a
    // secas flagaba pendientes.html llexítimu con
    // placeholder="¿Qué hay que hacer?" (todo-0167, 12/10): GoalVerified
    // falseaba cola app terminada y el lazu quemó les 64 rondes. Quítense
    // primero los contextos llexítimos (atributu con testu, pseudo-elementu
    // CSS «::placeholder») y, si la pallabra sobrevive, yera un güecu.
    if lower.contains("placeholder") {
        let mut bad_flag = false;
        let mut rest = String::new();
        let re = placeholder_attr_re();
        let mut last = 0usize;
        for caps in re.captures_iter(&lower) {
            let whole = caps.get(0).unwrap();
            rest.push_str(&lower[last..whole.start()]);
            rest.push(' ');
            if let Some(inner) = caps.get(1) {
                let v = inner
                    .as_str()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .trim()
                    .to_string();
                if v.is_empty() || v == "..." || v == "…" || v.starts_with("todo:") {
                    bad_flag = true;
                }
            }
            last = whole.end();
        }
        rest.push_str(&lower[last..]);
        let rest = rest.replace("::placeholder", " ");
        if bad_flag || rest.contains("placeholder") {
            return true;
        }
    }
    // Un corte real de max-tokens dexa la elipsis AL FINAL del archivu. Una
    // «...» dientro d'un docstring o del códigu ye notación llexítima: el
    // sondéu numéricu 12/10 perdió un fibonacci.py correutu y completu porque
    // su índiz «fib(2)=1, ...» vivía en 692 runes y el umbral de 2500 lu
    // llamaba marcador → GoalVerified falseaba y el lazu agotaba 64 rondes
    // sobre un trabayu yá bien fechu. Solo importa'l final.
    let t = lower.trim();
    if t.ends_with("...") || t.ends_with('…') {
        return true;
    }
    false
}

fn placeholder_attr_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r#"placeholder\s*=\s*("[^"]*"|'[^']*')|placeholder\s*:\s*[^;]+"#).unwrap()
    })
}

pub struct GoalCheck {
    pub ask: &'static [&'static str],
    pub has: &'static [&'static str],
}

pub fn goal_checklist_missing(spec: &TaskSpec, path: &str) -> Vec<String> {
    let path = path.trim();
    if path.is_empty() {
        return vec!["archivo objetivo en disco".to_string()];
    }
    let goal_seed = format!("{}\n{}", spec.goal_text.trim(), spec.display_prompt());
    if !crate::task_spec::prompt_looks_like_html(&goal_seed)
        && !crate::task_spec::looks_like_html_path(path)
    {
        return Vec::new();
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return vec!["lectura del archivo".to_string()],
    };
    let mut body = raw.to_lowercase();
    let mut goal = spec.goal_text.trim().to_lowercase();
    if goal.is_empty() {
        goal = spec.display_prompt().to_lowercase();
    }
    // site2-0165: «tabla con 5 libros» pedíase pa catalogo.html y el checklist
    // solo escrutaba index.html — el «falta <table>» yera falsu positivu y el
    // lazu agotaba rondes sobre un sitiu completu. Cada token de ficheru del
    // encargu que esista nel discu suma su conteníu al escrutiniu.
    for caps in goal_file_token_re().captures_iter(&goal) {
        let m1 = caps.get(1).unwrap().as_str().to_string();
        let sib = crate::workspace::join_paths(&[&crate::workspace::parent_of_pub(path), &m1]);
        if sib.eq_ignore_ascii_case(path) {
            continue;
        }
        if let Ok(b) = std::fs::read_to_string(&sib) {
            if b.len() < 65536 {
                body.push('\n');
                body.push_str(&b.to_lowercase());
            }
        }
    }
    let checks: Vec<GoalCheck> = vec![
        GoalCheck {
            ask: &["timeline", "línea de tiempo", "linea de tiempo", "cronolog"],
            has: &["timeline", "cronolog", "línea de tiempo", "linea de tiempo"],
        },
        GoalCheck {
            ask: &["footer", "pie de página", "pie de pagina"],
            has: &["footer", "<footer", "pie de"],
        },
        GoalCheck {
            ask: &["menú", "menu", "navegación", "navegacion", "nav "],
            has: &["<nav", "navbar", "menu", "naveg"],
        },
        GoalCheck {
            ask: &["javascript", " js ", "script", "interactiv"],
            has: &["<script", "addeventlistener", "function "],
        },
        GoalCheck {
            ask: &["css", "estilo", "diseño", "diseno"],
            has: &["<style", ".css", "stylesheet"],
        },
        GoalCheck {
            ask: &["imagen", "image", "galer", "foto"],
            has: &["<img", "background-image", "gallery"],
        },
        GoalCheck {
            ask: &["música", "musica", "audio", "sonido"],
            has: &["audiocontext", "<audio", "sound", "oscillator"],
        },
        GoalCheck {
            ask: &["mapa", "map "],
            has: &["<map", "leaflet", "openstreetmap", "google.maps"],
        },
        GoalCheck {
            ask: &["tabla", "table"],
            has: &["<table", "grid-template"],
        },
        // Fallo html-orbe (0.1.46): «un orbe animado con botón para reiniciar»
        // cerrábase done=true con 0 requestAnimationFrame, 0 listeners y 0
        // botones. Pedir movimientu tien esixencia en discu, como'l restu:
        // animación → dalgun motor vivu (rAF, temporizador, keyframes,
        // transition CSS); botón/pulsar → dalgún cable real, non solo <button>
        // decorativu ensin handler.
        GoalCheck {
            ask: &[
                "animad",
                "animaci",
                "animar",
                "movimiento",
                "partícula",
                "particula",
                "moviend",
            ],
            has: &[
                "requestanimationframe",
                "setinterval",
                "settimeout",
                "keyframes",
                "transition:",
                "transition ",
            ],
        },
        GoalCheck {
            ask: &[
                "botón",
                "boton",
                "pulsar",
                "pulsa",
                "clic",
                "click",
                "reiniciar",
                "toggle",
                "encender",
                "apagar",
            ],
            has: &[
                "onclick",
                "addeventlistener",
                "onchange",
                "oninput",
                "checkbox",
                "type=\"button\"",
                "type='button'",
                "<button",
            ],
        },
        // turn2-0160 (control dos-turnos, 0.1.60): «Añade ahora un historial
        // debajo del contador con fecha y hora» cerró «done» con un parche que
        // solo traía'l CSS: sin <ul>/<li> nin push() nin Date(). Nengún ask
        // token tocaba estes dos clases de funcionalidá.
        GoalCheck {
            ask: &["historial", "historia del", "log de valores"],
            has: &["<ul", "<ol", "<li", "<table", ".push(", "<dl"],
        },
        GoalCheck {
            ask: &[
                "fecha y hora",
                "fecha/hora",
                "fecha y la hora",
                "con fecha",
                "timestamp",
                "marca de tiempo",
            ],
            has: &[
                "datetime",
                "new date",
                "todatestring",
                "tolocalestring",
                "totime(",
                "<time",
            ],
        },
    ];
    let mut missing: Vec<String> = Vec::new();
    for c in &checks {
        let mut asked = false;
        for a in c.ask {
            if goal.contains(a) {
                asked = true;
                break;
            }
        }
        if !asked {
            continue;
        }
        let mut found = false;
        for h in c.has {
            if body.contains(h) {
                found = true;
                break;
            }
        }
        if !found {
            missing.push(c.ask[0].to_string());
        }
    }
    missing
}

/// `FixWiresDeadFunctions`: nel xéneru «arréglala» (fix-0162), el modelu
/// parchegó los onclick pa llamar a calc() pero escaeció renombrar function
/// calcular. L'archivu quedó «con bona pinta» pa'l verificador y l'usuariu nun
/// puede nin pulsar. Regla determinista: si dalgun on* del HTML invoca
/// nombre(...) y esi nome nun ta definíu en nengún bloque <script> inline, hai
/// güecu. Estensión calendario-0172: les funciones llamaes dende'l cuerpu del
/// <script> y nunca definíes. El códigu sueltu del cuerpu NON se sentencia
/// (csv2-0166). Con <script src> non se sentencia: la definición podría tar
/// fuera del archivu.
pub fn fix_wires_dead_functions(path: &str) -> String {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    let lower = text.to_lowercase();
    if !lower.contains("<script") || !lower.contains("on") {
        return String::new();
    }
    let mut calls: Vec<String> = Vec::new();
    let mut defines: Vec<String> = Vec::new();
    let mut bodies: Vec<(String, String)> = Vec::new();
    for caps in handler_re().captures_iter(&text) {
        let Some(v) = caps.get(1) else { continue };
        let v = v.as_str().to_lowercase();
        for cm in bare_call_re().captures_iter(&v) {
            let name = match cm.get(2) {
                Some(m) => m.as_str().to_string(),
                None => continue,
            };
            // (1+[^.]) evita acusar métodu de global del navegador
            // (location.reload, history.back, document.write...).
            if matches!(
                name.as_str(),
                "alert"
                    | "confirm"
                    | "prompt"
                    | "console"
                    | "location"
                    | "history"
                    | "if"
                    | "while"
                    | "for"
                    | "switch"
                    | "return"
                    | "function"
                    | "typeof"
                    | "void"
                    | "delete"
            ) {
                continue;
            }
            if !calls.iter().any(|c| c == &name) {
                calls.push(name);
            }
        }
    }
    let blocks: Vec<String> = script_re()
        .captures_iter(&text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect();
    if blocks.is_empty() {
        return String::new();
    }
    for block in &blocks {
        let body = strip_js_comments_and_strings(block);
        js_collect_bodies(&body, &mut defines, &mut bodies);
        for dm in js_definition_re().captures_iter(&body) {
            for gi in 1..=3 {
                if let Some(d) = dm.get(gi) {
                    let d = d.as_str();
                    if !d.is_empty() {
                        push_define_into(&mut defines, d);
                    }
                }
            }
        }
        for dm in js_param_arrow_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                for im in ident_re().find_iter(p.as_str()) {
                    push_define_into(&mut defines, im.as_str());
                }
            }
        }
        for dm in js_arrow_param_one_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                push_define_into(&mut defines, p.as_str());
            }
        }
        for dm in js_var_decl_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                for im in ident_re().find_iter(p.as_str()) {
                    push_define_into(&mut defines, im.as_str());
                }
            }
        }
        for dm in js_method_shorthand_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                let name = p.as_str().to_lowercase();
                if !js_keyword_or_global(&name) {
                    push_define_into(&mut defines, &name);
                }
            }
        }
        for dm in js_window_assign_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                push_define_into(&mut defines, p.as_str());
            }
        }
        for dm in js_catch_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                push_define_into(&mut defines, p.as_str());
            }
        }
        for dm in js_for_of_re().captures_iter(&body) {
            if let Some(p) = dm.get(1) {
                push_define_into(&mut defines, p.as_str());
            }
        }
    }
    let is_defined = |name: &str| defines.iter().any(|d| d == name);
    if external_re().is_match(&text) {
        // Con librería esterna, cualquier definición puede vivir fuera del
        // archivu: el cuerpu del <script> non se sentencia. Solo sobrevive la
        // señal segura de fix-0162, l'atributu on* del HTML.
        for name in &calls {
            if is_defined(name) || js_keyword_or_global(name) {
                continue;
            }
            return format!(
                "el manejador del archivo llama a «{name}()» y esa función no existe en ningún <script> (el arreglo quedó a medias)"
            );
        }
        return String::new();
    }
    // Raíz del recorridu: los nombres invocaos pols disparadores reales.
    let mut roots: Vec<String> = calls.clone();
    for block in &blocks {
        let stripped = strip_js_comments_and_strings(block);
        roots.extend(js_wire_roots(&stripped));
    }
    for name in &roots {
        if let Some(dead) = dead_wire_walk(name, &bodies, &defines) {
            return format!(
                "el cable del archivo llama a «{dead}()» y esa función no existe en ningún <script> (el documento quedó con funciones sin definir: hay que escribirlas, no solo llamarlas)"
            );
        }
    }
    String::new()
}

fn handler_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r#"(?i)\bon(?:click|change|input|submit|keypress|keydown|keyup|dblclick|load|focus|blur|contextmenu)\s*=\s*"([^"]*)""#)
            .unwrap()
    })
}

fn script_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("(?is)<script[^>]*>(.*?)</script>").unwrap())
}

fn external_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)<script[^>]*\ssrc=").unwrap())
}

fn bare_call_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(^|[^.\w$])([a-z_$][\w$]*)\s*\(").unwrap())
}

fn ident_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Za-z_$][\w$]*").unwrap())
}

fn js_definition_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)function\s*\*?\s*([A-Za-z_$][\w$]*)\s*\(([^)]*)\)|([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?function").unwrap()
    })
}

fn js_param_arrow_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\(([^()]*)\)\s*=>").unwrap())
}

fn js_arrow_param_one_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:^|[^.\w$\)])([A-Za-z_$][\w$]*)\s*=>").unwrap())
}

fn js_var_decl_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:const|let|var)\s+([^=;\n]+)=").unwrap())
}

fn js_method_shorthand_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Za-z_$][\w$]*)\s*\([^()]*\)\s*\{").unwrap())
}

fn js_window_assign_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?:window|this|globalThis)\s*\.\s*([A-Za-z_$][\w$]*)\s*=").unwrap()
    })
}

fn js_catch_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"catch\s*\(\s*([A-Za-z_$][\w$]*)").unwrap())
}

fn js_for_of_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"for\s*\(\s*(?:const|let|var)?\s*([A-Za-z_$][\w$]*)\s+(?:in|of)").unwrap()
    })
}

/// `FixUnbalancedScriptBlocks`: el JS del archivu quedó sintácticamente muertu
/// por un empalme a medies. En conv-bid-0175 (13/10/2026) el modelu escribió
/// l'archivu cortáu («Escritura parcial») y lu remachó con apply_patch: el
/// parche ancló dientro del güecu y dexó un bloque `els.fromValue
/// .addEventListener("input",` ensin cerrar pegáu a una segunda definición
/// `const UNITS = {`. La sintaxis quedó rota (paréntesis abiertos que nunca se
/// cierren) pero la forma del documentu impecable. Regla determinista: en cada
/// bloque <script> inline, tres quitar cadenas/comentarios/regex, un contador
/// de paréntesis, llaves y corchetes que queda abiertu ye'l parche güeru. Con
/// `<script src=` non se sentencia.
pub fn fix_unbalanced_script_blocks(path: &str) -> String {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    if !text.to_lowercase().contains("<script") {
        return String::new();
    }
    if external_re().is_match(&text) {
        return String::new();
    }
    let nested_open_re = nested_open_script_re();
    for caps in script_re().captures_iter(&text) {
        let Some(inner) = caps.get(1) else { continue };
        let stripped = strip_js_comments_and_strings(inner.as_str());
        if let Some(bal) = js_bracket_balance(&stripped) {
            return format!(
                "el JavaScript del archivo quedó con un {bal} sin cerrar (el último parche empalmó código donde faltaba, la app no arranca: hay que coser el bloque sin cerrar antes de dar por hecha la página)"
            );
        }
        // v82-A4-sondéu (14/10/2026, v0.1.83): la otra forma del empalme
        // rotu — el rewrite pegó'l testu literal «<script>» del HTML vieyu
        // dientro del cuerpu del bloque. Los paréntesis queden perfectos y el
        // balance non lu ve, pero'l navegador truena en «Unexpected token '<'».
        if nested_open_re.is_match(&stripped) {
            return "el JavaScript del archivo contiene una etiqueta <script> pegada dentro del código (texto del documento que acabó en el bloque: hay que quitarlo, la app no arranca)".to_string();
        }
    }
    String::new()
}

fn nested_open_script_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)<script\b[^>]*>").unwrap())
}

/// `FixUnstartedCanvasEngine` — orbe-partículas (11/10, session-d152d68a,
/// v0.1.90): una app de canvas con sus oyentes bien pegaos pero SIN nin un
/// bucle vivu. Regla estructural: <canvas> usáu (getContext) + aneyáu a
/// eventos + nenguna primitiva de movimientu = motor ensin arrancar. Exixe una
/// señal perceptible de movimientu: nel oxetivu del encargu o na física del
/// propiu archivu.
pub fn fix_unstarted_canvas_engine(path: &str, goal_text: &str) -> String {
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return String::new(),
    };
    let lower = raw.to_lowercase();
    if !lower.contains("canvas") {
        return String::new();
    }
    if !canvas_engine_use_re().is_match(&lower) {
        return String::new();
    }
    if !canvas_wired_re().is_match(&lower) {
        return String::new();
    }
    if canvas_live_loop_re().is_match(&lower) {
        return String::new();
    }
    // Sin señal de movimientu nin nel encargu nin nel archivu, puede ser un
    // llienzu que repinta en cada eventu: l'encargu manda, non la estructura.
    if !canvas_motion_in_goal_re().is_match(goal_text)
        && !canvas_motion_in_file_re().is_match(&lower)
    {
        return String::new();
    }
    "el canvas tiene los eventos conectados pero ningún bucle que lo mueva: falta el requestAnimationFrame (o setInterval) que repinte cada fotograma — tal cual, la pantalla queda quieta entre eventos".to_string()
}

fn canvas_engine_use_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(?i)<canvas[^>]*>|\bgetcontext\s*\(\s*["']?"#).unwrap())
}

fn canvas_wired_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)addeventlistener|\bon(?:pointer|mouse|key|touch|wheel|click)\b").unwrap()
    })
}

fn canvas_live_loop_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)requestanimationframe|setinterval\(|settimeout\(").unwrap())
}

fn canvas_motion_in_goal_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)part[ií]cul|animaci|animad|animar|movimiento|rotaci|orbit|gravedad|velocidad|orbe|rebota|flota|latido|pulsea|fluido").unwrap()
    })
}

fn canvas_motion_in_file_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)velocidad|graved|gravit|aceler|particul|orbit|rebota|latido").unwrap()
    })
}

/// `FixDeadRenderEngine` — medusa-abisal (15/10/2026, v0.1.93): hai canvas,
/// hai oyentes, y hai funciones de dibuxu bien escrites que naide llama: cada
/// una apaez una sola vegada nel documentu — su propia definición — y cero
/// primitives JS vives. Determinista: canvas+oyentes, cero temporizadores JS,
/// y una función declarada nel <script> cuya única apaición con «(» ye su
/// definición. Con <script src> non se sentencia.
pub fn fix_dead_render_engine(path: &str) -> String {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    let lower = text.to_lowercase();
    if !canvas_engine_use_re().is_match(&lower) || !canvas_wired_re().is_match(&lower) {
        return String::new();
    }
    if canvas_live_loop_re().is_match(&lower) {
        return String::new();
    }
    if !lower.contains("<script") {
        return String::new();
    }
    if external_re().is_match(&text) {
        return String::new(); // la definición puede estar fuera del archivo
    }
    for caps in script_re().captures_iter(&text) {
        let Some(inner) = caps.get(1) else { continue };
        let body = strip_js_comments_and_strings(inner.as_str());
        let lbody = body.to_lowercase();
        let mut seen: Vec<String> = Vec::new();
        for dm in dead_def_re().captures_iter(&body) {
            let mut name = dm
                .get(1)
                .map(|m| m.as_str())
                .or_else(|| dm.get(2).map(|m| m.as_str()))
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            name = name.to_lowercase();
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            // Tola forma de definición dexa'l nome exactly una sola vez
            // («function f(» o «const f = ...»). Cualquier usu — llamada con
            // «f(», referencia suelta como callback, pasu por oxetu — suma al
            // menos una más. Uno solo = la propia definición ye tol que hai:
            // güérfana.
            let word_re = word_re(&name);
            let n = word_re.find_iter(&lbody).count();
            if n <= 1 {
                return "el canvas tiene funciones declaradas que nadie llama y ningún bucle que las repita: el motor está apagado (falta llamarlas desde requestAnimationFrame/setInterval o desde los oyentes)".to_string();
            }
        }
    }
    String::new()
}

fn dead_def_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\bfunction\s+([a-z_$][\w$]*)\s*\(|\b(?:const|let|var)\s+([a-z_$][\w$]*)\s*=\s*(?:function\b|async\s*\([^)]*\)\s*=>|\([^)]*\)\s*(?:=>|\{))").unwrap()
    })
}

fn word_re(name: &str) -> Regex {
    Regex::new(&format!(r"\b{}\b", regex::escape(name))).unwrap()
}

/// `js_bracket_balance`: contador determinista de (, { y [ nel códigu yá sin
/// cadenas, comentarios nin regex. Si dalgun grupu cierra NEGATIVU, el bloque
/// venía recosíu por arriba; si queda positivu, por embaxo. «sin cerrar» solo
/// cuando'l saldo final non ye cero.
pub fn js_bracket_balance(s: &str) -> Option<String> {
    let (mut p, mut k, mut r) = (0i64, 0i64, 0i64);
    for b in s.bytes() {
        match b {
            b'(' => p += 1,
            b')' => p -= 1,
            b'{' => k += 1,
            b'}' => k -= 1,
            b'[' => r += 1,
            b']' => r -= 1,
            _ => {}
        }
    }
    if p != 0 {
        Some("paréntesis".to_string())
    } else if k != 0 {
        Some("llave".to_string())
    } else if r != 0 {
        Some("corchete".to_string())
    } else {
        None
    }
}

/// `dead_wire_walk`: dende un nome invocáu por un disparador, recorre los
/// cuerpos de les funciones definíes. El primer nome llibre que se llama y non
/// ta definíu (nin ye global del navegador) ye'l cable muertu.
fn push_define_into(defines: &mut Vec<String>, name: &str) {
    let n = name.to_lowercase();
    if !n.is_empty() && !defines.iter().any(|d| d == &n) {
        defines.push(n);
    }
}

fn dead_wire_walk(start: &str, bodies: &[(String, String)], defines: &[String]) -> Option<String> {
    let mut queue: Vec<String> = vec![start.to_string()];
    let mut visited: Vec<String> = Vec::new();
    while !queue.is_empty() {
        let name = queue.remove(0);
        if visited.contains(&name) {
            continue;
        }
        visited.push(name.clone());
        if js_keyword_or_global(&name) {
            continue;
        }
        if !defines.contains(&name) {
            return Some(name);
        }
        let body = match bodies.iter().find(|(k, _)| *k == name) {
            Some((_, b)) => b.as_str(),
            None => "",
        };
        for cm in bare_call_re().captures_iter(body) {
            if let Some(m) = cm.get(2) {
                queue.push(m.as_str().to_lowercase());
            }
        }
    }
    None
}

fn js_wire_site_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)set(?:timeout|interval)\s*\(|addEventListener\s*\(").unwrap())
}

/// `js_wire_roots`: pa cada listener/temporizador, los nombres invocaos
/// dientro del callback y el manejador con nome pasáu como referencia.
fn js_wire_roots(stripped: &str) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for m in js_wire_site_re().find_iter(stripped) {
        let bytes = stripped.as_bytes();
        let mut depth = 1i32;
        let mut i = m.end();
        while i < bytes.len() && depth > 0 {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            i += 1;
        }
        let args = &stripped[m.end()..i.min(stripped.len())];
        for cm in bare_call_re().captures_iter(args) {
            if let Some(c) = cm.get(2) {
                roots.push(c.as_str().to_lowercase());
            }
        }
        let named = js_named_callback(args);
        if !named.is_empty() {
            roots.push(named);
        }
    }
    roots
}

/// `js_named_callback`: cuando'l callback del wire site ye solo un
/// identificador (« , closeDay») y non una flecha con cuerpu.
fn js_named_callback(args: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r"^\s*,?\s*(?:async\s+)?([A-Za-z_$][\w$]*)\s*$").unwrap());
    match re.captures(args) {
        Some(caps) => caps[1].to_lowercase(),
        None => String::new(),
    }
}

/// `js_collect_bodies`: cuerpu (yá sin cadenas nin comentarios) de cada
/// definición pa poder travesalu nel recorridu. Añade a defines lo que tope.
fn js_collect_bodies(
    stripped: &str,
    defines: &mut Vec<String>,
    bodies: &mut Vec<(String, String)>,
) {
    let add =
        |name: &str, body: &str, defines: &mut Vec<String>, bodies: &mut Vec<(String, String)>| {
            let n = name.to_lowercase();
            if n.is_empty() || js_keyword_or_global(&n) {
                return;
            }
            if !defines.contains(&n) {
                defines.push(n.clone());
            }
            if !bodies.iter().any(|(k, _)| *k == n) && !body.is_empty() {
                bodies.push((n, body.to_string()));
            }
        };
    for m in js_func_decl_body_re().captures_iter(stripped) {
        let name = m.get(1).map(|x| x.as_str()).unwrap_or("");
        if let Some(p) = m.get(1) {
            add(name, &js_body_after(stripped, p.end()), defines, bodies);
        }
    }
    for m in js_func_expr_body_re().captures_iter(stripped) {
        let name = m.get(1).map(|x| x.as_str()).unwrap_or("");
        if let Some(p) = m.get(1) {
            add(name, &js_body_after(stripped, p.end()), defines, bodies);
        }
    }
    for m in js_arrow_assign_body_re().captures_iter(stripped) {
        let name = m.get(1).map(|x| x.as_str()).unwrap_or("");
        if let Some(p) = m.get(1) {
            add(name, &js_body_after(stripped, p.end()), defines, bodies);
        }
    }
    for m in js_method_body_re().captures_iter(stripped) {
        let name = m.get(1).map(|x| x.as_str()).unwrap_or("");
        if let Some(p) = m.get(1) {
            add(name, &js_balanced_block(stripped, p.end()), defines, bodies);
        }
    }
}

fn js_func_decl_body_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)function\s*\*?\s*([A-Za-z_$][\w$]*)\s*\([^()]*\)").unwrap())
}

fn js_func_expr_body_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?function\s*\*?\s*\([^()]*\)").unwrap()
    })
}

fn js_arrow_assign_body_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?(?:\([^()]*\)|[A-Za-z_$][\w$]*)\s*=>")
            .unwrap()
    })
}

fn js_method_body_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:^|[^.\w$])([A-Za-z_$][\w$]*)\s*\([^()]*\)\s*\{").unwrap())
}

/// `js_body_after`: tres el paréntesis d'una firma, el bloque { ... } o, si
/// sigue «=>» (flecha corta), la espresión fasta'l primer ; en profundidá 0.
fn js_body_after(s: &str, idx: usize) -> String {
    let bytes = s.as_bytes();
    let mut idx = idx;
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t' | b'\n' | b'\r') {
        idx += 1;
    }
    if idx >= bytes.len() {
        return String::new();
    }
    if bytes[idx] == b'{' {
        return js_balanced_block(s, idx);
    }
    if idx + 1 < bytes.len() && bytes[idx] == b'=' && bytes[idx + 1] == b'>' {
        idx += 2;
        while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t' | b'\n' | b'\r') {
            idx += 1;
        }
        if idx < bytes.len() && bytes[idx] == b'{' {
            return js_balanced_block(s, idx);
        }
    }
    js_expr_until_semi(s, idx)
}

fn js_balanced_block(s: &str, open_idx: usize) -> String {
    let bytes = s.as_bytes();
    if open_idx >= bytes.len() || bytes[open_idx] != b'{' {
        return String::new();
    }
    let mut depth = 0i32;
    for i in open_idx..bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return s[open_idx + 1..i].to_string();
                }
            }
            _ => {}
        }
    }
    String::new()
}

fn js_expr_until_semi(s: &str, idx: usize) -> String {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    for i in idx..bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' => {
                if depth == 0 {
                    return s[idx..i].to_string();
                }
                depth -= 1;
            }
            b'}' if depth == 0 => {
                return s[idx..i].to_string();
            }
            b'}' => {
                depth -= 1;
            }
            b';' if depth == 0 => {
                return s[idx..i].to_string();
            }
            _ => {}
        }
    }
    s[idx..].to_string()
}

fn js_keyword_or_global(name: &str) -> bool {
    matches!(
        name,
        "if" | "while"
            | "for"
            | "switch"
            | "catch"
            | "return"
            | "function"
            | "typeof"
            | "void"
            | "delete"
            | "new"
            | "do"
            | "try"
            | "await"
            | "of"
            | "in"
            | "else"
            | "async"
            | "yield"
            | "arguments"
            | "this"
            | "super"
            | "instanceof"
            | "let"
            | "const"
            | "var"
            | "case"
            | "default"
            | "debugger"
            | "throw"
            | "finally"
            | "alert"
            | "confirm"
            | "prompt"
            | "console"
            | "parseint"
            | "parsefloat"
            | "isnan"
            | "isfinite"
            | "decodeuricomponent"
            | "encodeuricomponent"
            | "settimeout"
            | "setinterval"
            | "cleartimeout"
            | "clearinterval"
            | "requestanimationframe"
            | "cancelanimationframe"
            | "json"
            | "math"
            | "number"
            | "string"
            | "boolean"
            | "array"
            | "object"
            | "date"
            | "regexp"
            | "error"
            | "typeerror"
            | "rangeerror"
            | "promise"
            | "map"
            | "set"
            | "weakmap"
            | "weakset"
            | "symbol"
            | "proxy"
            | "reflect"
            | "bigint"
            | "window"
            | "document"
            | "globalthis"
            | "navigator"
            | "location"
            | "history"
            | "localstorage"
            | "sessionstorage"
            | "fetch"
            | "btoa"
            | "atob"
            | "structuredclone"
            | "queuemicrotask"
            | "setimmediate"
            | "mimetype"
            | "audiocontext"
            | "webkv"
    )
}

/// `strip_js_comments_and_strings` dexa l'esqueletu del códigu sin les tripes
/// de los comentarios y les cadenes: «hsl(15,70%,55%)» que vive nun template
/// string nun ye una llamada, y «/* function fake() */» tampoco. Los literales
/// «/…/» tamién van fuera: en calendario-0172, la esc(/[&<>"]/g) con su
/// comilla dientro del patrón facía que'l llector de cadenes se tragara'l
/// documentu enteru — el mesmu erru de semántica que'l sondéu.
pub fn strip_js_comments_and_strings(code: &str) -> String {
    let bytes = code.as_bytes();
    let mut b = String::with_capacity(code.len());
    let n = bytes.len();
    let mut last: u8 = 0; // último byte real emitíu: decide si «/» ye regex o división
    let mut i = 0usize;
    while i < n {
        let c = bytes[i];
        if c == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            match code[i..].find('\n') {
                Some(j) => i += j,
                None => i = n,
            }
            continue;
        }
        if c == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            match code[i + 2..].find("*/") {
                Some(j) => i += j + 4,
                None => i = n,
            }
            continue;
        }
        if c == b'/' && is_regex_start(last) {
            if let Some(end) = scan_regex_literal(code, i) {
                b.push_str("  ");
                i = end;
                while i < n && bytes[i] >= b'a' && bytes[i] <= b'z' {
                    i += 1;
                }
                last = b' ';
                continue;
            }
        }
        if c == b'"' || c == b'\'' || c == b'`' {
            let q = c;
            i += 1;
            while i < n {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        b.push(c as char);
        if c > b' ' {
            last = c;
        }
        i += 1;
    }
    b
}

/// `is_regex_start`: «/» abre un literal cuando va en posición de operandu
/// (detrás de «(», «,», «=>», un operador o'l principiu); detrás de
/// identificador, «)» o dixítu ye división.
fn is_regex_start(last: u8) -> bool {
    matches!(
        last,
        0 | b'('
            | b','
            | b'='
            | b';'
            | b'{'
            | b'['
            | b'!'
            | b'&'
            | b'|'
            | b'?'
            | b':'
            | b'+'
            | b'-'
            | b'*'
            | b'%'
            | b'^'
            | b'~'
    )
}

/// `scan_regex_literal`: dende la «/» d'apertura fasta la de zarru, respetando
/// les clases [ ... ]; si nun hai zarru fasta'l fin de llinia, yera división.
fn scan_regex_literal(code: &str, start: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut in_class = false;
    let mut j = start + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 1,
            b'\n' => return None,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => {
                return Some(j + 1);
            }
            _ => {}
        }
        j += 1;
    }
    None
}

pub fn goal_missing_reason(spec: &TaskSpec, path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return "crear o localizar el archivo objetivo".to_string();
    }
    if crate::partial::file_has_continue_marker(path) {
        return "quitar CONTINUE y seguir editando".to_string();
    }
    if crate::done::file_has_js_in_style(path) {
        return "sacar el JavaScript del <style> al bloque <script> (los parches del marcador CSS volcaron el código en la hoja de estilos)".to_string();
    }
    if !crate::done::file_looks_complete(path) {
        if crate::task_spec::looks_like_html_path(path) {
            return "HTML cerrado y coherente".to_string();
        }
        return "archivo cerrado (sin marcador de continuación)".to_string();
    }
    if goal_has_placeholders(path) {
        return "sustituir placeholders y secciones «...»".to_string();
    }
    let r = crate::salvage::launcher_expansion_reason(spec, path);
    if !r.is_empty() {
        return r;
    }
    if crate::salvage::enhance_goals_missing(spec, path) {
        return "elementos pedidos en el objetivo (p. ej. audio o efectos)".to_string();
    }
    // orbe-partículas (11/10, session-d152d68a, v0.1.90): el embite del oxetivu
    // tien que nombrar el güecu exautu — «el canvas ta inerte, falta'l bucle» —
    // en vez d'un «sigue trabajando» xenéricu que'l modelu repite.
    let r = fix_unstarted_canvas_engine(
        path,
        &format!("{}\n{}", spec.goal_text, spec.display_prompt()),
    );
    if !r.is_empty() {
        return r;
    }
    // medusa-abisal (15/10, 0.1.93): canvas con funciones güérfanes y cero
    // temporizadores — el embite tien que nombrar el motor apagáu.
    let r = fix_dead_render_engine(path);
    if !r.is_empty() {
        return r;
    }
    let miss = goal_checklist_missing(spec, path);
    if !miss.is_empty() {
        return miss.join(", ");
    }
    let miss = goal_missing_sibling_files(spec, path);
    if !miss.is_empty() {
        return format!(
            "los archivos hermanos del encargo, que no existen todavía: {}",
            miss.join(", ")
        );
    }
    let dead = fix_wires_dead_functions(path);
    if !dead.is_empty() {
        return dead;
    }
    // v2-A4 (v0.1.82): el frenu del mode Oxetivu ya non traga col parche güeru;
    // que la parada honesta esplique tamién el empalme rotu.
    let bal = fix_unbalanced_script_blocks(path);
    if !bal.is_empty() {
        return bal;
    }
    if let Ok(raw) = std::fs::read_to_string(path) {
        if spec.goal_text.to_lowercase().contains("complet") && raw.chars().count() < 400 {
            return "más contenido (el archivo es demasiado corto para «completo»)".to_string();
        }
    }
    String::new()
}

pub fn goal_verified(spec: &TaskSpec, steps: &[AgentToolStep]) -> bool {
    if !spec.goal_mode {
        return true;
    }
    let path = crate::done::resolve_target_file(spec, steps);
    if path.is_empty() {
        return false;
    }
    if crate::partial::file_has_continue_marker(&path) || !crate::done::file_looks_complete(&path) {
        return false;
    }
    if goal_has_placeholders(&path) {
        return false;
    }
    if crate::salvage::enhance_goals_missing(spec, &path) {
        return false;
    }
    if !goal_checklist_missing(spec, &path).is_empty() {
        return false;
    }
    if !goal_missing_sibling_files(spec, &path).is_empty() {
        return false;
    }
    if !fix_wires_dead_functions(&path).is_empty() {
        return false;
    }
    // v2-A4 (14/10/2026, v0.1.82): conv-bid-0175 puso'l balance JS na rama
    // non-goal de TaskDone y en el guarda del reviewer (FileTaskDiskOpen),
    // pero'l árbitru del mode Oxetivu seguía ciegu: na batería v2 el quiz que
    // el parche dexó con una llave sin cerrar cerró «Listo» por esta vía. Un
    // <script> con sintaxis muerta nun ye oxetivu cumplíu, equí tampoqui.
    if !fix_unbalanced_script_blocks(&path).is_empty() {
        return false;
    }
    if spec.is_file_task() && !crate::turn_intent::steps_contain_file_write_work(steps) {
        return false;
    }
    true
}

// `goal_file_token_re` / `goal_ask_verb_re` sofiten la llista del oxetivu
// multi-archivu (sondéu multi-0157, 12/10, segunda metá del mesmu encargu):
// «crea tres cosas: matematicas.py, su test_matematicas.py y README.md» cerró
// «done» habiendo escritu solo unu — cada verificador escrutaba UN path (el
// últimu escritu) y los hermanos pedíos yeren invisibles, con o sin marcador.
// site-0164 destapó'l güecu de la enumeración con comas: «Crea un sitio web
// con index.html (portada), catalogo.html (…) y contacto.html (…)!» — el verbu
// vive solo xuntu al primer token, y cola ventana ±80 los demás teníense por
// referencia pasiva. Agora'l verbu vale si apaez a la IZQUIERDA del token,
// dientro de la mesma cláusula (300 runes, cortada en fin de frase), y el
// marcador enumeráu «(N)» sigue pidiendo cercanía ±80.
fn goal_file_token_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)((?:[a-z][a-z0-9_\-.]*/)?[a-z][a-z0-9_\-.]*\.(?:py|md|txt|json|csv|ya?ml|toml|html?|xml|css|jsg?|ts))\b")
            .unwrap()
    })
}

fn goal_verb_left_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)(crea|cren?|escrib[ia]|a[nñ]ad[ei]|nuev[ae]|genera[rs]?|guarda[rs]?|hazlo|implementa|monta|prepara)")
            .unwrap()
    })
}

fn goal_enum_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\(\s*\d+\s*\)").unwrap())
}

/// `goal_file_ext_dot_re`: «.»+estensión (mesmu vocabulariu que
/// `goal_file_token_re`). En `goal_clause_start` un puntu asin NON cierra
/// cláusula — ye parte del nome d'un ficheru (site-0164: «con index.html
/// (portada), catalogo.html» cortaba nel puntu de index.html y el verbu «crea»
/// quedaba fuera de la ventana).
fn goal_file_ext_dot_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\.(?:py|md|txt|json|csv|ya?ml|toml|html?|xml|css|jsg?|ts)\b").unwrap()
    })
}

/// `goal_clause_start`: principiu de la cláusula que contién al token en `pos`
/// — el puntu más cercanu a la izquierda (fin de frase), afitáu a 300 runes pa
/// que un verbu lloñe non cuente.
fn goal_clause_start(runes: &[char], pos: usize) -> usize {
    let mut start = pos.saturating_sub(300);
    if start > pos {
        start = pos;
    }
    let mut i = pos;
    while i > start {
        i -= 1;
        if runes[i] == '\n' {
            return i + 1;
        }
        if runes[i] == '.' {
            let end = (i + 16).min(runes.len());
            let s: String = runes[i..end].iter().collect();
            if !goal_file_ext_dot_re().is_match(&s) {
                return i + 1;
            }
        }
    }
    start
}

/// `GoalMissingSiblingFiles` diz qué ficheros pedía'l oxetivu y nun esisten
/// xuntu al yá escritu. Actívase solo na buella d'una tarea multi-archivu a
/// medies: dos o más nomes suenen a encargu (verbu de creación o ítem
/// enumeráu «(1)» «(2)») y AL MENOS unu ta en discu.
pub fn goal_missing_sibling_files(spec: &TaskSpec, path: &str) -> Vec<String> {
    let path = path.trim();
    if path.is_empty() {
        return Vec::new();
    }
    let mut goal = spec.goal_text.trim().to_lowercase();
    if goal.is_empty() {
        goal = spec.display_prompt().to_lowercase();
    }
    if goal.is_empty() {
        return Vec::new();
    }
    let dir = crate::workspace::parent_of_pub(path);
    let mut seen: Vec<String> = Vec::new();
    let mut asked: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for caps in goal_file_token_re().captures_iter(&goal) {
        let Some(g1) = caps.get(1) else { continue };
        let full = g1.as_str().to_string();
        let name = base_name(&full).to_lowercase();
        if seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        // ¿petición? dos señales: (a) verbu de creación a la izquierda dientro
        // de la mesma cláusula — asina la enumeración «con index.html, y
        // catalogo.html» suma tolos nomes anque'l verbu solo roce al primeru;
        // (b) ítem enumeráu «(N)» cerca del token (ventana ±80, el mesmu radio
        // que usaba goalAskVerbRe). Referencia pasiva = nenguna.
        let idx = match goal.find(&name) {
            Some(i) => i,
            None => continue,
        };
        let runes: Vec<char> = goal.chars().collect();
        let mut hi = idx + name.chars().count() + 80;
        if hi > runes.len() {
            hi = runes.len();
        }
        let left: String = runes[goal_clause_start(&runes, idx)..idx].iter().collect();
        let near: String = runes[goal_clause_start(&runes, idx)..hi].iter().collect();
        let is_ask = goal_verb_left_re().is_match(&left) || goal_enum_re().is_match(&near);
        if !is_ask {
            continue;
        }
        asked.push(name.clone());
        let sibling = crate::workspace::join_paths(&[&dir, &full]);
        if std::fs::metadata(&sibling).is_err() {
            missing.push(name);
        }
    }
    if asked.len() < 2 || missing.is_empty() || missing.len() == asked.len() {
        return Vec::new();
    }
    missing
}

fn base_name(p: &str) -> String {
    let norm = p.replace('\\', "/");
    let t = norm.trim_end_matches('/');
    match t.rfind('/') {
        Some(i) if i + 1 < t.len() => t[i + 1..].to_string(),
        _ => t.to_string(),
    }
}

pub fn should_retract_and_continue(
    spec: &TaskSpec,
    recap: &str,
    steps: &[AgentToolStep],
    history: &[CoworkMessage],
    prompt: &str,
) -> bool {
    if !spec.goal_mode || !spec.is_file_task() {
        return false;
    }
    if goal_verified(spec, steps) {
        return false;
    }
    let recap = recap.trim();
    if recap.is_empty() {
        return true;
    }
    if crate::chat_result::looks_like_asks_to_continue(recap)
        || crate::chat_result::looks_like_intent_to_start_work(recap)
        || crate::chat_result::looks_like_work_narration(recap)
    {
        return true;
    }
    if looks_like_intermediate_recap(recap) {
        return true;
    }
    crate::loop_helpers::should_keep_agent_turn_going(prompt, recap, steps, history)
}

pub fn looks_like_intermediate_recap(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "qué falta",
        "que falta",
        "qué quedó",
        "que quedo",
        "qué quedó hecho",
        "que quedo hecho",
        "en progreso",
        "parcialmente",
        "aún falta",
        "aun falta",
        "todavía falta",
        "todavia falta",
        "siguiente paso",
        "próximo paso",
        "proximo paso",
        "what's left",
        "what is left",
    ];
    for m in markers {
        if lower.contains(m) {
            return true;
        }
    }
    false
}

pub fn goal_continue_nudge(spec: &TaskSpec, steps: &[AgentToolStep]) -> String {
    let mut msg = "Modo Objetivo activo: el usuario NO debe escribir «continúa». Llama apply_patch o write_file AHORA hasta cumplir el objetivo. Prohibido pedir confirmación.".to_string();
    if !spec.goal_text.trim().is_empty() {
        msg += "\nObjetivo: ";
        msg.push_str(&crate::runtime_helpers::clip_err(&spec.goal_text, 420));
    }
    let path = crate::done::resolve_target_file(spec, steps);
    if !path.is_empty() {
        msg += "\nArchivo: ";
        msg.push_str(&path);
        let hint = crate::partial::edit_hint_from_file(&path);
        if !hint.is_empty() {
            msg.push('\n');
            msg.push_str(&hint);
        }
    }
    let reason = goal_missing_reason(spec, &path);
    if !reason.is_empty() {
        msg.push_str("\nVerificación automática — falta: ");
        msg.push_str(&reason);
        msg.push('.');
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{TaskKind, TaskSpec};

    fn write_tmp(tag: &str, name: &str, body: &str) -> String {
        let dir = crate::tests_support::temp_dir(tag);
        let p = format!("{}\\{}", dir, name);
        std::fs::write(&p, body).unwrap();
        p
    }

    // v2-A4: the model deleted the `function render() {` header and left the body.
    #[test]
    fn test_a4_broken_splice_is_detected() {
        let content = r#"<!DOCTYPE html>
<html lang="es"><head><title>Quiz</title></head><body>
<script>
var idx = 0, score = 0, answered = false;
var quiz = document.getElementById("quiz");
var next = document.getElementById("next");
q.opts.forEach(function (o, i) {
    var d = document.createElement("div");
    d.onclick = function () {
      if (answered) { return; }
      answered = true;
      if (i === q.a) { score++; }
    };
    opts.appendChild(d);
});
if (hint) { hint.classList.add("hidden"); }
next.textContent = (idx === QUESTIONS.length - 1) ? "Ver resultado" : "Siguiente";
}
next.onclick = function () {
  idx = idx + 1;
  if (idx < QUESTIONS.length) {
    render();
  } else {
    quiz.classList.add("hidden");
  }
};
render();
</script>
</body></html>"#;
        let p = write_tmp("goal_a4", "index.html", content);
        let reason = fix_unbalanced_script_blocks(&p);
        assert!(
            !reason.is_empty(),
            "A4 spliced script must be detected as unbalanced"
        );
    }

    // fix-0162: «arréglala» y el modelo parcheó los onclick para llamar a calc()
    // pero dejó function calcular.
    #[test]
    fn test_fix_wires_dead_functions() {
        let broken = r#"<!DOCTYPE html><html><body>
<button onclick="calc('C')">C</button>
<button onclick="calc('7')">7</button>
<script>
function calcular(operador) { return 1 }
</script></body></html>"#;
        let p = write_tmp("goal_wires", "broken.html", broken);
        let reason = fix_wires_dead_functions(&p);
        assert!(
            !reason.is_empty(),
            "onclick calc() con function calcular debe acusar hueco"
        );

        let fixed = r#"<!DOCTYPE html><html><body>
<button onclick="calc('C')">C</button>
<script>
const calc = (op) => op;
</script></body></html>"#;
        let p = write_tmp("goal_wires", "fixed.html", fixed);
        assert!(fix_wires_dead_functions(&p).is_empty());

        let plain = r#"<!DOCTYPE html><html><body><h1>Hola</h1><script>console.log('hola')</script></body></html>"#;
        let p = write_tmp("goal_wires", "plain.html", plain);
        assert!(fix_wires_dead_functions(&p).is_empty());

        let globals = r#"<!DOCTYPE html><html><body>
<button onclick="alert('hola'); location.reload()">Pica</button>
<script>function nada() {}</script></body></html>"#;
        let p = write_tmp("goal_wires", "globals.html", globals);
        assert!(fix_wires_dead_functions(&p).is_empty());
    }

    fn write_wires_doc(body: &str) -> String {
        let dir = crate::tests_support::temp_dir("goal_wires_body");
        let p = format!("{}\\a.html", dir);
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn test_fix_wires_dead_functions_script_body_dead_calls() {
        let p = write_wires_doc(
            r#"<html><head><title>t</title></head><body><div id="x"></div>
<script>
const $ = s => document.querySelector(s);
function drawList(){ const evs = eventsFor("2026-10-12").slice(); }
function add(){ setEvents("2026-10-12", evs); }
document.addEventListener("click", drawList);
</script></body></html>"#,
        );
        assert!(!fix_wires_dead_functions(&p).is_empty());
    }

    #[test]
    fn test_fix_wires_dead_functions_unreachable_innocent() {
        let p = write_wires_doc(
            r#"<html><body><canvas></canvas>
<script>
for(const b of bars){draw(b)}
</script></body></html>"#,
        );
        assert!(fix_wires_dead_functions(&p).is_empty());
    }

    #[test]
    fn test_fix_wires_dead_functions_hsl_inside_strings() {
        let p = write_wires_doc(
            r#"<html><head><style>body{color:red}</style><script>
const palette = "hsl(15,70%,55%) rgba(0,0,0,.5)";
function paint(){ document.body.style.color = palette; }
</script></head><body></body></html>"#,
        );
        assert!(fix_wires_dead_functions(&p).is_empty());
    }

    #[test]
    fn test_fix_wires_dead_functions_script_src_innocent() {
        let p = write_wires_doc(
            r#"<html><head><script src="lib.js"></script><script>
on('go', main);
</script></head><body></body></html>"#,
        );
        assert!(fix_wires_dead_functions(&p).is_empty());
    }

    #[test]
    fn test_fix_wires_dead_functions_params_define() {
        let p = write_wires_doc(
            r#"<html><head><script>
function run(fn){ fn(1); }
const { helper } = window.utils;
[1,2].map(n => n + 1);
</script></head><body></body></html>"#,
        );
        assert!(fix_wires_dead_functions(&p).is_empty());
    }

    #[test]
    fn test_fix_unbalanced_script_detects_broken_splice() {
        let content = r#"<!DOCTYPE html><html><body><script>
(function () {
  var UNITS = { m: 1 };
  els.fromValue.addEventListener("input",
  const UNITS = { m: 1 };
  update();
})();
</script></body></html>"#;
        let p = write_tmp("goal_balance", "conv.html", content);
        let msg = fix_unbalanced_script_blocks(&p);
        assert!(
            !msg.is_empty(),
            "el bloque recosido sin cerrar debe detectarse"
        );
        assert!(
            msg.contains("par\u{e9}ntesis") || msg.contains("llave") || msg.contains("corchete"),
            "mensaje debe nombrar el grupo desbalanceado: {msg}"
        );
    }

    #[test]
    fn test_fix_unbalanced_script_ignores_well_formed() {
        let content = r#"<!DOCTYPE html><html><body><script>
// comentario con ( paréntesis
var s = "cadena con { llaves y ( paréntesis y [ corchetes";
function go() { if (x) { return [1, 2]; } }
go();
</script></body></html>"#;
        let p = write_tmp("goal_balance", "ok.html", content);
        assert_eq!(fix_unbalanced_script_blocks(&p), "");
    }

    #[test]
    fn test_fix_unbalanced_script_skips_external_script() {
        let content = r#"<!DOCTYPE html><html><body><script src="app.js"></script><script>
var x = "no tiene por qué cerrar (";
</script></body></html>"#;
        let p = write_tmp("goal_balance", "ext.html", content);
        assert_eq!(fix_unbalanced_script_blocks(&p), "");
    }

    #[test]
    fn test_fix_unbalanced_script_balanced_string_braces() {
        let content = r#"<!DOCTYPE html><html><body><script>
var tpl = "hola {mundo} adios (x) [y]";
console.log(tpl);
</script></body></html>"#;
        let p = write_tmp("goal_balance", "str.html", content);
        assert_eq!(fix_unbalanced_script_blocks(&p), "");
    }

    // turn2-0160: «Añade ahora un historial debajo del contador…» cerraba
    // «done» con un apply_patch que solo traía el CSS.
    #[test]
    fn test_goal_checklist_missing_history_and_timestamp() {
        let goal_spec = |text: &str| TaskSpec {
            kind: TaskKind::FileFix,
            prompt: text.to_string(),
            goal_mode: true,
            goal_text: text.to_string(),
            ..Default::default()
        };
        let ask = "Añade ahora un historial debajo del contador que muestre cada valor al que se ha movido, con fecha y hora";

        let css_only = r#"<!DOCTYPE html><html><head><style>.log li{background:red}</style></head><body><div class="count">0</div><script>let n=0;document.getElementById('plus').onclick=()=>{n+=1;render()};</script></body></html>"#;
        let p = write_tmp("goal_history", "css-only.html", css_only);
        let miss = goal_checklist_missing(&goal_spec(ask), &p);
        assert!(
            !miss.is_empty(),
            "el CSS-only del control tendría que ser incompleto"
        );

        let full = r#"<!DOCTYPE html><html><head><style>.log li{background:red}</style></head><body><div class="count">0</div><ul id="log"></ul><script>let n=0;const hist=[];const plus=()=>{n++;hist.push({v:n,t:new Date()});document.getElementById('log').innerHTML=hist.map(h=>'<li>'+h.v+' <time>'+h.t.toLocaleString()+'</time></li>').join('')}</script></body></html>"#;
        let p = write_tmp("goal_history", "full.html", full);
        assert!(goal_checklist_missing(&goal_spec(ask), &p).is_empty());

        let no_history = "Crea una página con un formulario de registro de usuario";
        let p = write_tmp(
            "goal_history",
            "registro.html",
            r#"<!DOCTYPE html><html><head><style>form{color:blue}</style></head><body><form><input type="text"><input type="submit"></form></body></html>"#,
        );
        assert!(goal_checklist_missing(&goal_spec(no_history), &p).is_empty());
    }

    // todo-0167: <input placeholder="¿Qué hay que hacer?"> es una app legítima.
    #[test]
    fn test_goal_has_placeholders_attribute_ok() {
        let pad = "<p>contenido real de la página para que no quede vacía</p>";
        let p = write_tmp(
            "goal_ph_attr",
            "legit.html",
            &format!(
                r#"<html><body><input placeholder="¿Qué hay que hacer?" maxlength="200">{pad}</body></html>"#
            ),
        );
        assert!(
            !goal_has_placeholders(&p),
            "placeholder con texto legítimo no es marcador"
        );
        let p = write_tmp(
            "goal_ph_attr",
            "vacio.html",
            &format!(r#"<html><body><input placeholder="" maxlength="200">{pad}</body></html>"#),
        );
        assert!(
            goal_has_placeholders(&p),
            "placeholder vacío es el hueco del borrador"
        );
        let p = write_tmp(
            "goal_ph_attr",
            "suelta.html",
            &format!("<html><body><p>esto aún es un placeholder de ejemplo</p>{pad}</body></html>"),
        );
        assert!(
            goal_has_placeholders(&p),
            "la palabra suelta en texto sigue siendo marcador"
        );
        let p = write_tmp(
            "goal_ph_attr",
            "lorem.html",
            "<html><body><p>lorem ipsum</p></body></html>",
        );
        assert!(goal_has_placeholders(&p), "lorem ipsum intacto");
        let p = write_tmp(
            "goal_ph_attr",
            "css.html",
            &format!(
                "<html><style>::placeholder{{color:#999}}</style><body><input>{pad}</body></html>"
            ),
        );
        assert!(
            !goal_has_placeholders(&p),
            "::placeholder en CSS es legítimo"
        );
    }

    // 12/10: solo la elipsis del FINAL del archivo cuenta como marcador.
    #[test]
    fn test_goal_has_placeholders_trailing_ellipsis_only() {
        let p = write_tmp(
            "goal_ph_ell",
            "fibonacci.py",
            "# fibonacci\n# Índice: fib(0)=0, fib(1)=1, fib(2)=1, ...\ndef fib(n):\n    a, b = 0, 1\n    for _ in range(n):\n        a, b = b, a + b\n    return a\n",
        );
        assert!(
            !goal_has_placeholders(&p),
            "docstring con «...» interior no es marcador"
        );

        let p = write_tmp(
            "goal_ph_ell",
            "corte.md",
            "<html>\n  <body>\n    <div>contenido hasta aquí y corte de tokens ...",
        );
        assert!(
            goal_has_placeholders(&p),
            "archivo recortado en «...» final debe ser marcador"
        );

        let p = write_tmp(
            "goal_ph_ell",
            "eof.txt",
            "introducción con una lista de cosas válidas y útiles\ncontinúa la idea hasta aquí …\n",
        );
        assert!(
            goal_has_placeholders(&p),
            "«…» con whitespace final debe ser marcador"
        );

        for marker in ["<!-- @@NEXT@@ -->", "TODO: falta esto", "Lorem ipsum dolor"] {
            let p = write_tmp("goal_ph_ell", "m.txt", &format!("header\n{marker}\nfooter"));
            assert!(
                goal_has_placeholders(&p),
                "marcador {marker:?} debe flagear"
            );
        }
    }

    // v2-A4: GoalVerified también coser el balance JS en modo objetivo.
    #[test]
    fn test_goal_verified_blocks_unbalanced_script_v82() {
        let body = r#"<!DOCTYPE html>
<html><body>
<div id="quiz"></div>
<script>
var idx = 0;
  quiz.forEach(function(q){ render(); });
}
</script>
</body></html>
"#;
        let dir = crate::tests_support::temp_dir("goal_v82");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, body).unwrap();
        let steps = vec![
            crate::types::AgentToolStep {
                name: "read_file".to_string(),
                content: format!("Contenido de {p}"),
                ..Default::default()
            },
            crate::types::AgentToolStep {
                name: "edit_file".to_string(),
                content: format!("Editado correctamente: 1 bloque(s) en {p}"),
                ..Default::default()
            },
        ];
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            goal_mode: true,
            target_file: p.clone(),
            goal_text: "Arregla la página".to_string(),
            ..Default::default()
        };
        assert!(!crate::done::task_done(&spec, &steps));
        assert!(!goal_missing_reason(&spec, &p).is_empty());
        // y su reverso: un bloque balanceado en modo objetivo sigue cerrando
        let body_ok = r#"<!DOCTYPE html>
<html><body>
<div id="quiz"></div>
<script>
function render() {
  document.getElementById("quiz").textContent = idx;
}
</script>
</body></html>
"#;
        std::fs::write(&p, body_ok).unwrap();
        assert!(crate::done::task_done(&spec, &steps));
    }

    // v82-A4-sondeo: la segunda forma del empalme roto («<script>» pegado
    // dentro del cuerpo del bloque JS).
    #[test]
    fn test_goal_verified_blocks_script_tag_leaked_into_js_v83() {
        let leak = r#"<!DOCTYPE html>
<html><body>
<div id="quiz"></div>
<script>
var final = document.getElementById("final");
<script>
var QUESTIONS = [
  { q: "¿Cual es el planeta mas cercano al Sol?", opts: ["Mercurio"], a: 0 }
];
</script>
</body></html>
"#;
        let dir = crate::tests_support::temp_dir("goal_v83");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, leak).unwrap();
        let steps = vec![
            crate::types::AgentToolStep {
                name: "read_file".to_string(),
                content: format!("Contenido de {p}"),
                ..Default::default()
            },
            crate::types::AgentToolStep {
                name: "edit_file".to_string(),
                content: format!("Editado correctamente: 1 bloque(s) en {p}"),
                ..Default::default()
            },
        ];
        let spec = TaskSpec {
            kind: TaskKind::FileFix,
            goal_mode: true,
            target_file: p.clone(),
            goal_text: "Arregla la página".to_string(),
            ..Default::default()
        };
        assert!(!crate::done::task_done(&spec, &steps));
        let reason = goal_missing_reason(&spec, &p);
        assert!(reason.contains("script"), "{reason}");
        // Falso positivo a raya: un script dinámico legítimo NO frena.
        let clean = r#"<!DOCTYPE html>
<html><body>
<script>
var s = document.createElement("script");
s.textContent = "<script>alert(1)<\/script>";
document.head.appendChild(s);
</script>
</body></html>
"#;
        std::fs::write(&p, clean).unwrap();
        assert!(crate::done::task_done(&spec, &steps));
    }

    // turn2-0157/0159: la segunda petición de una sesión debe reconocerse
    // como petición NUEVA para refrescar el objetivo pegajoso.
    #[test]
    fn test_looks_like_new_task_request_refreshes_goal() {
        let new_asks = [
            "Perfecto. Añade ahora un historial debajo del contador con los valores anteriores",
            "Añade un botón de reinicio al contador",
            "Crea una carpeta con un README.md y un index.html",
            "Cambia el color de fondo del HTML",
            "Modifica el archivo principal y añade validación",
            "Crea el archivo index.html con un formulario",
        ];
        for p in new_asks {
            assert!(
                crate::turn_intent::looks_like_new_task_request(p),
                "debe ser petición nueva: {p:?}"
            );
        }
        let keeps = [
            "continúa",
            "Continúa, que vas bien",
            "sigue adelante",
            "gracias, quedó muy bien",
            "Perfecto. Gracias.",
            "Entonces ¿qué sigue?",
            "",
        ];
        for p in keeps {
            assert!(
                !crate::turn_intent::looks_like_new_task_request(p),
                "NO debe ser petición nueva: {p:?}"
            );
        }
    }

    // — v90_canvas_engine_test.go —

    const ORB_WIRED_NO_LOOP: &str = r#"<!DOCTYPE html>
<html><head><title>Orbe</title></head><body>
<canvas id="stage"></canvas>
<script>
const ctx = document.getElementById('stage').getContext('2d');
addEventListener('pointermove', e => { mx = e.clientX; });
addEventListener('keydown', e => { if (e.key === 'g') setShape('galaxia'); });
addEventListener('resize', () => resize());
function setShape(s){ }
function draw(){ ctx.clearRect(0,0,w,h); }
</script></body></html>"#;

    const ORB_WITH_LOOP: &str = r#"<!DOCTYPE html>
<html><head><title>Orbe</title></head><body>
<canvas id="stage"></canvas>
<script>
const ctx = document.getElementById('stage').getContext('2d');
addEventListener('pointermove', e => { mx = e.clientX; });
function draw(){ ctx.clearRect(0,0,w,h); }
function loop(){ draw(); requestAnimationFrame(loop); }
requestAnimationFrame(loop);
</script></body></html>"#;

    const STATIC_CHART_CANVAS: &str = r#"<!DOCTYPE html>
<html><head><title>Barras</title></head><body>
<canvas id="chart"></canvas>
<script>
const ctx = document.getElementById('chart').getContext('2d');
for (const bar of bars) draw(bar);
</script></body></html>"#;

    const EVENTS_NO_CANVAS: &str = r#"<!DOCTYPE html>
<html><head><title>Menú</title></head><body>
<button>ok</button>
<script>
document.querySelector('button').addEventListener('click', openMenu);
function openMenu(){ }
</script></body></html>"#;

    const PAINT_NO_LOOP: &str = r#"<!DOCTYPE html>
<html><head><title>Lienzo</title></head><body>
<canvas id="pad"></canvas>
<script>
const ctx = document.getElementById('pad').getContext('2d');
let down = false;
addEventListener('pointerdown', e => { down = true; ctx.moveTo(e.offsetX, e.offsetY); });
addEventListener('pointermove', e => { if (down) { ctx.lineTo(e.offsetX, e.offsetY); ctx.stroke(); } });
addEventListener('pointerup', () => { down = false; });
</script></body></html>"#;

    const ORB_WIRED_NO_LOOP_PHYSICS: &str = r#"<!DOCTYPE html>
<html><head><title>Orbe</title></head><body>
<canvas id="stage"></canvas>
<script>
const ctx = document.getElementById('stage').getContext('2d');
let puntos = [];
addEventListener('pointermove', e => { empujar(e); });
function empujar(e){ }
function paso(){ for (const p of puntos) { p.velocidad += gravedad; } }
</script></body></html>"#;

    fn write_rule_file(tag: &str, name: &str, content: &str) -> String {
        let dir = crate::tests_support::temp_dir(tag);
        let p = format!("{}\\{}", dir, name);
        std::fs::write(&p, content).unwrap();
        p
    }

    fn write_steps_for(path: &str) -> Vec<crate::types::AgentToolStep> {
        vec![crate::types::AgentToolStep {
            name: "write_file".to_string(),
            content: format!("Escrito correctamente: 400 bytes en {path}\nRuta: {path}"),
            ..Default::default()
        }]
    }

    #[test]
    fn test_unstarted_canvas_engine_fires_on_inert_orb() {
        let orbe_goal = "orbe de partículas interactivo";
        let path = write_rule_file("goal_v90", "index.html", ORB_WIRED_NO_LOOP);
        assert!(
            !fix_unstarted_canvas_engine(&path, orbe_goal).is_empty(),
            "canvas con eventos y sin bucle debe denunciarse"
        );
        assert!(crate::done::file_task_disk_open(
            &TaskSpec {
                goal_mode: true,
                goal_text: orbe_goal.to_string(),
                ..Default::default()
            },
            &write_steps_for(&path),
        ));
        let loop_path = write_rule_file("goal_v90", "orbe-loop.html", ORB_WITH_LOOP);
        assert!(fix_unstarted_canvas_engine(&loop_path, orbe_goal).is_empty());
        assert!(!crate::done::file_task_disk_open(
            &TaskSpec {
                goal_mode: true,
                goal_text: orbe_goal.to_string(),
                ..Default::default()
            },
            &write_steps_for(&loop_path),
        ));
        let static_path = write_rule_file("goal_v90", "static.html", STATIC_CHART_CANVAS);
        assert!(fix_unstarted_canvas_engine(&static_path, orbe_goal).is_empty());
        let menu_path = write_rule_file("goal_v90", "menu.html", EVENTS_NO_CANVAS);
        assert!(fix_unstarted_canvas_engine(&menu_path, orbe_goal).is_empty());
    }

    #[test]
    fn test_unstarted_canvas_engine_does_not_fire_on_static_paint() {
        let paint = write_rule_file("goal_v90", "lienzo.html", PAINT_NO_LOOP);
        let goal = "haz un lienzo de dibujo para pintar con el ratón en lienzo.html";
        assert!(fix_unstarted_canvas_engine(&paint, goal).is_empty());
        assert!(!crate::done::file_task_disk_open(
            &TaskSpec {
                goal_mode: true,
                goal_text: goal.to_string(),
                ..Default::default()
            },
            &write_steps_for(&paint),
        ));
        let fis = write_rule_file("goal_v90", "fisica.html", ORB_WIRED_NO_LOOP_PHYSICS);
        assert!(
            !fix_unstarted_canvas_engine(&fis, "una pantalla con rebotes en fisica.html")
                .is_empty(),
            "con velocidad/gravedad en el archivo sin bucle, el motor está caído"
        );
    }

    #[test]
    fn test_goal_missing_reason_names_dead_canvas_engine() {
        let path = write_rule_file("goal_v90", "index.html", ORB_WIRED_NO_LOOP);
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "orbe de partículas interactivo".to_string(),
            ..Default::default()
        };
        assert!(!goal_missing_reason(&spec, &path).is_empty());
        let nudge = goal_continue_nudge(&spec, &write_steps_for(&path));
        assert!(nudge.contains("requestAnimationFrame"), "{nudge}");
    }

    // — v93_dead_engine_test.go —

    const MEDUSA_PATTERN: &str = r#"<!DOCTYPE html>
<html><head><title>Medusa</title>
<style>h1{letter-spacing:.2em;transition:.18s}</style></head><body>
<canvas id="c"></canvas>
<script>
const ctx = document.getElementById('c').getContext('2d');
const jelly = [];
addEventListener('pointermove', e => { M.x = e.clientX; });
addEventListener('resize', resize);
function resize(){ W = innerWidth; H = innerHeight; }
function newBell(){ return { x: 0, y: 0 }; }
function addJelly(){ jelly.push(newBell()); }
function drawBell(j){ ctx.arc(j.x, j.y, 1, 0, 6); }
</script></body></html>"#;

    const MEDUSA_ALIVE: &str = r#"<!DOCTYPE html>
<html><head><title>Medusa</title>
<style>h1{letter-spacing:.2em;transition:.18s}</style></head><body>
<canvas id="c"></canvas>
<script>
const ctx = document.getElementById('c').getContext('2d');
const jelly = [];
addEventListener('pointermove', e => { M.x = e.clientX; });
addEventListener('resize', resize);
function resize(){ W = innerWidth; H = innerHeight; }
function newBell(){ return { x: 0, y: 0 }; }
function addJelly(){ jelly.push(newBell()); }
function drawBell(j){ ctx.arc(j.x, j.y, 1, 0, 6); }
function frame(){ for (const j of jelly) drawBell(j); requestAnimationFrame(frame); }
frame();
</script></body></html>"#;

    #[test]
    fn test_v93_dead_render_engine_fires_on_medusa_pattern() {
        let path = write_rule_file("goal_v93", "medusa-abisal.html", MEDUSA_PATTERN);
        assert!(
            !fix_dead_render_engine(&path).is_empty(),
            "funciones huérfanas + cero temporizadores: el motor está apagado"
        );
        let alive = write_rule_file("goal_v93", "medusa-viva.html", MEDUSA_ALIVE);
        assert!(fix_dead_render_engine(&alive).is_empty());
    }

    #[test]
    fn test_v93_css_transition_no_longer_masks_engine() {
        let inert_css_masked = r#"<!DOCTYPE html>
<html><head><title>Orbe</title><style>h1{transition:.18s}</style></head><body>
<canvas id="stage"></canvas>
<script>
const ctx = document.getElementById('stage').getContext('2d');
addEventListener('pointermove', e => { mx = e.clientX; });
function draw(){ ctx.clearRect(0, 0, w, h); }
draw();
</script></body></html>"#;
        let p = write_rule_file("goal_v93", "masked.html", inert_css_masked);
        let goal = "orbe de partículas interactivo";
        assert!(
            !fix_unstarted_canvas_engine(&p, goal).is_empty(),
            "un transition CSS del rótulo no puede enmascarar un canvas sin bucle"
        );
    }

    #[test]
    fn test_v93_dead_engine_integrations() {
        let path = write_rule_file("goal_v93", "medusa-abisal.html", MEDUSA_PATTERN);
        let goal = "haz una medusa abisal en medusa-abisal.html";
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: goal.to_string(),
            ..Default::default()
        };
        assert!(crate::done::file_task_disk_open(
            &spec,
            &write_steps_for(&path)
        ));
        let reason = goal_missing_reason(&spec, &path);
        assert!(!reason.is_empty());
        assert!(reason.contains("nadie llama"), "{reason}");
    }

    // — goal_units_test.go —

    #[test]
    fn test_looks_like_run_until_done() {
        for s in [
            "hazlo todo",
            "no pares",
            "sin parar",
            "en un solo turno",
            "no te detengas",
            "don't stop",
            "until done",
            "do it all",
            "no me preguntes",
        ] {
            assert!(looks_like_run_until_done(s), "{s:?} es run-until-done");
        }
        for s in ["", "hola", "¿qué error dio?"] {
            assert!(!looks_like_run_until_done(s), "{s:?} no es run-until-done");
        }
    }

    #[test]
    fn test_apply_goal_to_spec() {
        // Inspect/clarify/none desactivan el modo incluso con opts.goal_mode.
        for k in [TaskKind::Inspect, TaskKind::Clarify, TaskKind::None] {
            let mut spec = TaskSpec {
                kind: k,
                prompt: "x".to_string(),
                goal_mode: true,
                goal_text: "viejo".to_string(),
                ..Default::default()
            };
            apply_goal_to_spec(
                &mut spec,
                &crate::types::AgentTurnOptions {
                    goal_mode: true,
                    goal_text: "nuevo".to_string(),
                    ..Default::default()
                },
            );
            assert!(
                !spec.goal_mode && spec.goal_text.is_empty(),
                "{k:?} no admite modo objetivo"
            );
        }

        // Tarea de archivo con opts.goal_mode: el goal_text de opts manda.
        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html".to_string(),
            ..Default::default()
        };
        apply_goal_to_spec(
            &mut spec,
            &crate::types::AgentTurnOptions {
                goal_mode: true,
                goal_text: "  pegar el objetivo  ".to_string(),
                ..Default::default()
            },
        );
        assert!(spec.goal_mode && spec.goal_text == "pegar el objetivo");

        // Sin opts.goal_mode pero con marcador en user_asked: activo.
        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html".to_string(),
            user_asked: "hazlo todo".to_string(),
            ..Default::default()
        };
        apply_goal_to_spec(&mut spec, &crate::types::AgentTurnOptions::default());
        assert!(spec.goal_mode && spec.goal_text == "crea un html");

        // GoalText previo en el spec se conserva si opts no trae uno.
        let mut spec = TaskSpec {
            kind: TaskKind::FileFix,
            prompt: "arregla el html".to_string(),
            goal_text: "previo".to_string(),
            user_asked: "no pares".to_string(),
            ..Default::default()
        };
        apply_goal_to_spec(&mut spec, &crate::types::AgentTurnOptions::default());
        assert!(spec.goal_mode && spec.goal_text == "previo");

        // Sin marcador ni opts: el modo no se enciende.
        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html".to_string(),
            user_asked: "crea un html".to_string(),
            ..Default::default()
        };
        apply_goal_to_spec(&mut spec, &crate::types::AgentTurnOptions::default());
        assert!(!spec.goal_mode);
    }

    #[test]
    fn test_apply_plan_to_spec() {
        let mut spec = TaskSpec::default();
        apply_plan_to_spec(
            &mut spec,
            &crate::types::AgentTurnOptions {
                plan_mode: true,
                plan_approved: true,
                plan_text: "  el plan  ".to_string(),
                edits_disabled: true,
                ..Default::default()
            },
        );
        assert!(
            spec.plan_mode
                && spec.plan_approved
                && spec.plan_text == "el plan"
                && spec.edits_disabled
        );
    }

    #[test]
    fn test_goal_has_placeholders_casos() {
        let dir = crate::tests_support::temp_dir("goal_units_ph");
        assert!(goal_has_placeholders(""));
        assert!(goal_has_placeholders(&format!("{}\no-existe.html", dir)));
        for c in [
            "@@NEXT@@",
            "x [truncated_by_max_tokens] y",
            "LOREM IPSUM",
            "TBD",
        ] {
            let p = write_tmp("goal_units_ph", "m.html", c);
            assert!(goal_has_placeholders(&p), "{c:?} es marcador");
        }
        let p = write_tmp(
            "goal_units_ph",
            "a.html",
            r#"<input placeholder="¿Qué hay que hacer?">"#,
        );
        assert!(!goal_has_placeholders(&p), "atributo con texto es legítimo");
        let p = write_tmp("goal_units_ph", "b.html", r#"<input placeholder="">"#);
        assert!(goal_has_placeholders(&p), "atributo vacío es hueco");
        let p = write_tmp("goal_units_ph", "c.html", "input::placeholder{color:red}");
        assert!(!goal_has_placeholders(&p), "pseudo-elemento CSS legítimo");
        let p = write_tmp("goal_units_ph", "d.py", "fib(2)=1, ... \nprint('fin')");
        assert!(
            !goal_has_placeholders(&p),
            "elipsis interior es notación legítima"
        );
        let p = write_tmp(
            "goal_units_ph",
            "e.html",
            "<html><body>contenido</body></html>…",
        );
        assert!(goal_has_placeholders(&p), "elipsis final es corte real");
    }

    #[test]
    fn test_fix_wires_dead_functions_casos() {
        let dir = crate::tests_support::temp_dir("goal_units_wires");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        let p = write("a.html", "<html><body>hola</body></html>");
        assert_eq!(fix_wires_dead_functions(&p), "");
        let p = write(
            "b.html",
            r#"<html><body><button onclick="calc()">n</button>
<script>function calc(){return 1;}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&p), "");
        let p = write(
            "c.html",
            r#"<html><body><button onclick="calcular()">n</button>
<script>function otra(){} </script></body></html>"#,
        );
        let got = fix_wires_dead_functions(&p);
        assert!(
            got.contains("«calcular()»") && got.contains("sin definir"),
            "{got}"
        );
        let p = write(
            "d.html",
            r#"<html><body><button onclick="alert(1);location.reload()">n</button>
<script>function f(){}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&p), "");
        let p = write(
            "e.html",
            r#"<html><body><button onclick="mu()">n</button>
<script src="lib.js"></script><script>const x=1;</script></body></html>"#,
        );
        let got = fix_wires_dead_functions(&p);
        assert!(
            got.contains("«mu()»"),
            "con src solo acusa el atributo: {got}"
        );
        let p = write(
            "f.html",
            r#"<html><body><div id="z"></div>
<script src="lib.js"></script><script>document.getElementById('z').addEventListener('click',()=>{otras()} );
function otras(){}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&p), "");
        let p = write(
            "g.html",
            r#"<html><body>
<script>const n=1;document.addEventListener('click',()=>{missing()});</script></body></html>"#,
        );
        let got = fix_wires_dead_functions(&p);
        assert!(
            got.contains("«missing()»") && got.contains("sin definir"),
            "{got}"
        );
        let p = write(
            "h.html",
            r#"<html><body>
<script>const bars=[1];for(const b of bars){draw(b)}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&p), "");
    }

    #[test]
    fn test_fix_unbalanced_y_canvas_y_dead_render() {
        let dir = crate::tests_support::temp_dir("goal_units_unbal");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        let p = write(
            "a.html",
            r#"<html><body><script>const a=(1;</script></body></html>"#,
        );
        assert!(fix_unbalanced_script_blocks(&p).contains("par\u{e9}ntesis"));
        let p = write(
            "b.html",
            r#"<html><body><script>const a={x:1;</script></body></html>"#,
        );
        assert!(fix_unbalanced_script_blocks(&p).contains("llave"));
        let p = write(
            "c.html",
            r#"<html><body><script>const a=[1,2;</script></body></html>"#,
        );
        assert!(fix_unbalanced_script_blocks(&p).contains("corchete"));
        let p = write(
            "d.html",
            "<html><body><script>const a=1;\n<script>const b=2;</script></body></html>",
        );
        assert!(fix_unbalanced_script_blocks(&p).contains("etiqueta <script> pegada"));
        let p = write(
            "e.html",
            r#"<html><body><script src="x.js"></script><script>const a=(1;</script></body></html>"#,
        );
        assert_eq!(fix_unbalanced_script_blocks(&p), "");
        let p = write("f.html", "<html><body>texto</body></html>");
        assert_eq!(fix_unbalanced_script_blocks(&p), "");
        let p = write(
            "g.html",
            r#"<html><body><canvas id="c"></canvas>
<script>const ctx=document.getContext('2d');document.addEventListener('click',()=>{draw()});
function draw(){ctx.fillRect(0,0,1,1);}</script></body></html>"#,
        );
        let got = fix_unstarted_canvas_engine(&p, "orbe con partículas");
        assert!(got.contains("requestAnimationFrame"), "{got}");
        let p = write(
            "h.html",
            r#"<html><body><canvas id="c"></canvas>
<script>requestAnimationFrame(function f(){});document.addEventListener('click',()=>{});</script></body></html>"#,
        );
        assert_eq!(fix_unstarted_canvas_engine(&p, "dibuja el lienzo"), "");
        let p = write(
            "i.html",
            r#"<html><body><canvas id="c"></canvas>
<script>document.addEventListener('click',()=>{});</script></body></html>"#,
        );
        assert_eq!(
            fix_unstarted_canvas_engine(&p, "pinta el lienzo al pulsar"),
            ""
        );
        assert_eq!(
            fix_unstarted_canvas_engine(&format!("{}\\i.html", dir), "x"),
            ""
        );
        let p = write(
            "j.html",
            r#"<html><body><canvas id="c"></canvas>
<script>document.addEventListener('click',()=>{});function addJelly(){}</script></body></html>"#,
        );
        let got = fix_dead_render_engine(&p);
        assert!(got.contains("motor está apagado"), "{got}");
        let p = write(
            "k.html",
            r#"<html><body><canvas id="c"></canvas>
<script src="x.js"></script><script>document.addEventListener('click',()=>{});function addJelly(){}</script></body></html>"#,
        );
        assert_eq!(fix_dead_render_engine(&p), "");
    }

    #[test]
    fn test_helpers_js_internos() {
        assert_eq!(js_bracket_balance("(){}[]"), None);
        assert_eq!(
            js_bracket_balance("(").map(|s| s.contains("par\u{e9}ntesis")),
            Some(true)
        );
        assert_eq!(
            js_bracket_balance("{").map(|s| s.contains("llave")),
            Some(true)
        );
        assert_eq!(
            js_bracket_balance("[").map(|s| s.contains("corchete")),
            Some(true)
        );
        for n in [
            "if",
            "for",
            "alert",
            "requestanimationframe",
            "json",
            "fetch",
        ] {
            assert!(js_keyword_or_global(n), "{n} es global/keyword");
        }
        assert!(!js_keyword_or_global("mifuncion"));
        assert_eq!(
            strip_js_comments_and_strings("a=1; // nota\nb=2;"),
            "a=1; \nb=2;"
        );
        assert_eq!(
            strip_js_comments_and_strings("a=1; /* nota */ b=2;"),
            "a=1;  b=2;"
        );
        assert_eq!(
            strip_js_comments_and_strings("const s = \"hola\";"),
            "const s = ;"
        );
        assert!(
            strip_js_comments_and_strings("const esc = /[&<>\"/]/g; const n = 5;")
                .contains("const n")
                || strip_js_comments_and_strings("const esc = /[&<>\"]/g; const n = 5;")
                    .contains("const n"),
            "regex con comilla no se traga el documento"
        );
        assert!(is_regex_start(0) && is_regex_start(b'(') && is_regex_start(b'='));
        assert!(!is_regex_start(b'a') && !is_regex_start(b')') && !is_regex_start(b'5'));
        match scan_regex_literal("/[a-z/]+/ resto", 0) {
            Some(end) => assert_eq!(end, 9),
            None => panic!("clase con barra debe cerrar"),
        }
        assert!(scan_regex_literal("/ sin cerrar\nresto", 0).is_none());
        assert_eq!(js_expr_until_semi("1+2; resto", 0), "1+2");
        assert_eq!(js_expr_until_semi("(1+2))", 0), "(1+2)");
        assert_eq!(js_expr_until_semi("abc}", 0), "abc");
        assert_eq!(js_body_after("function f(){ x() }", 12), " x() ");
        assert!(js_body_after("f = () => y()", 6).contains("y()"));
        assert_eq!(js_body_after("x => 42;", 5), "42");
        assert_eq!(js_body_after("x", 5), "");
        assert_eq!(js_named_callback(" , closeDay"), "closeday");
        assert_eq!(js_named_callback("(e)=>e.val"), "");
    }

    #[test]
    fn test_goal_missing_reason_ramas() {
        let dir = crate::tests_support::temp_dir("goal_units_reason");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        assert_eq!(
            goal_missing_reason(&TaskSpec::default(), ""),
            "crear o localizar el archivo objetivo"
        );
        let p = write("m.html", "<html><body>x<!-- CONTINUE --></body></html>");
        assert_eq!(
            goal_missing_reason(&TaskSpec::default(), &p),
            "quitar CONTINUE y seguir editando"
        );
        let p = write(
            "s.html",
            "<html><body><style>function f(){}</style></body></html>",
        );
        assert!(goal_missing_reason(&TaskSpec::default(), &p).contains("sacar el JavaScript"));
        let p = write("t.html", "<html><body>par");
        assert_eq!(
            goal_missing_reason(&TaskSpec::default(), &p),
            "HTML cerrado y coherente"
        );
        let p = write("u.txt", "par");
        assert_eq!(
            goal_missing_reason(&TaskSpec::default(), &p),
            "archivo cerrado (sin marcador de continuación)"
        );
        let p = write(
            "v.html",
            "<!DOCTYPE html><html><body>@@NEXT@@ contenido largo aqui</body></html>",
        );
        assert!(goal_missing_reason(&TaskSpec::default(), &p).contains("sustituir placeholders"));
        let spec = TaskSpec {
            goal_text: "haz un footer".to_string(),
            ..Default::default()
        };
        let p = write(
            "w.html",
            "<!DOCTYPE html><html><body>contenido estable cerrado</body></html>",
        );
        assert_eq!(goal_missing_reason(&spec, &p), "footer");
        let spec = TaskSpec {
            goal_text: "haz un footer".to_string(),
            ..Default::default()
        };
        let p = write(
            "x.html",
            "<!DOCTYPE html><html><body>contenido estable <footer>f</footer></body></html>",
        );
        assert_eq!(goal_missing_reason(&spec, &p), "");
        let p = write(
            "y.html",
            r#"<html><body><button onclick="mu()">n</button><script>const a=1;</script></html>"#,
        );
        assert!(goal_missing_reason(&TaskSpec::default(), &p).contains("«mu()»"));
        let p = write(
            "z.html",
            r#"<html><body><script>const a=(1;</script></html>"#,
        );
        assert!(goal_missing_reason(&TaskSpec::default(), &p).contains("par\u{e9}ntesis"));
        let spec = TaskSpec {
            goal_text: "página completa".to_string(),
            ..Default::default()
        };
        let p = write("c.html", "<!DOCTYPE html><html><body>corto</body></html>");
        assert!(goal_missing_reason(&spec, &p).contains("demasiado corto"));
    }

    #[test]
    fn test_goal_missing_sibling_files_huella_multi() {
        let dir = crate::tests_support::temp_dir("goal_units_multi");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        let p = write("index.html", "<html>ok</html>");
        let spec = TaskSpec {
            goal_text: "crea index.html, catalogo.html y contacto.html".to_string(),
            ..Default::default()
        };
        let got = goal_missing_sibling_files(&spec, &p);
        assert_eq!(got.len(), 2);
        write("catalogo.html", "<html>ok</html>");
        write("contacto.html", "<html>ok</html>");
        assert!(goal_missing_sibling_files(&spec, &p).is_empty());
        assert!(goal_missing_sibling_files(&spec, "").is_empty());
        assert!(goal_missing_sibling_files(&TaskSpec::default(), &p).is_empty());
        let spec_one = TaskSpec {
            goal_text: "crea index.html".to_string(),
            ..Default::default()
        };
        assert!(goal_missing_sibling_files(&spec_one, &p).is_empty());
    }

    #[test]
    fn test_goal_verified_ramas() {
        let dir = crate::tests_support::temp_dir("goal_units_verified");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        let write_steps = |p: &str| {
            vec![crate::types::AgentToolStep {
                name: "write_file".to_string(),
                title: "w".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {p}"),
                ..Default::default()
            }]
        };
        assert!(goal_verified(&TaskSpec::default(), &[]));
        let p = write(
            "ok.html",
            "<!DOCTYPE html><html><body>contenido estable cerrado</body></html>",
        );
        let spec = TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        assert!(goal_verified(&spec, &write_steps(&p)));
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                ..Default::default()
            },
            &[]
        ));
        let p = write("mc.html", "<html><body>x<!-- CONTINUE --></body></html>");
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                target_file: p.clone(),
                ..Default::default()
            },
            &[]
        ));
        let p = write(
            "nw.html",
            "<!DOCTYPE html><html><body>contenido estable</body></html>",
        );
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                kind: TaskKind::FileCreate,
                target_file: p.clone(),
                ..Default::default()
            },
            &[]
        ));
        let p = write(
            "dw.html",
            r#"<html><body><button onclick="mu()">n</button><script>const a=1;</script></html>"#,
        );
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                target_file: p.clone(),
                ..Default::default()
            },
            &write_steps(&p)
        ));
        let p = write(
            "ba.html",
            r#"<html><body><script>const a=(1;</script></html>"#,
        );
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                target_file: p.clone(),
                ..Default::default()
            },
            &write_steps(&p)
        ));
    }

    #[test]
    fn test_should_retract_and_continue_y_recap() {
        let dir = crate::tests_support::temp_dir("goal_units_retract");
        let write = |name: &str, content: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, content).unwrap();
            p
        };
        assert!(!should_retract_and_continue(
            &TaskSpec::default(),
            "x",
            &[],
            &[],
            "x"
        ));
        assert!(!should_retract_and_continue(
            &TaskSpec {
                goal_mode: true,
                kind: TaskKind::General,
                ..Default::default()
            },
            "x",
            &[],
            &[],
            "x"
        ));
        let p = write(
            "ok.html",
            "<!DOCTYPE html><html><body>contenido estable cerrado</body></html>",
        );
        let spec = TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        let steps = vec![crate::types::AgentToolStep {
            name: "write_file".to_string(),
            title: "w".to_string(),
            content: format!("Archivo escrito correctamente.\nRuta: {p}"),
            ..Default::default()
        }];
        assert!(!should_retract_and_continue(
            &spec,
            "Listo.",
            &steps,
            &[],
            "crea un html"
        ));
        let p = write("mc.html", "<html><body>x<!-- CONTINUE --></body></html>");
        let spec = TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        assert!(should_retract_and_continue(
            &spec,
            "",
            &[],
            &[],
            "crea un html"
        ));
        assert!(should_retract_and_continue(
            &spec,
            "Dime «continúa».",
            &[],
            &[],
            "crea un html"
        ));
        assert!(should_retract_and_continue(
            &spec,
            "Voy a crear el archivo ahora.",
            &[],
            &[],
            "crea un html"
        ));
        assert!(should_retract_and_continue(
            &spec,
            "Qué falta: el footer.",
            &[],
            &[],
            "crea un html"
        ));
        for s in [
            "qué falta",
            "en progreso",
            "todavía falta",
            "siguiente paso",
            "what's left",
        ] {
            assert!(looks_like_intermediate_recap(s), "{s:?} es intermedio");
        }
        assert!(!looks_like_intermediate_recap(""));
        assert!(!looks_like_intermediate_recap("Listo."));
    }

    #[test]
    fn test_goal_continue_nudge() {
        let dir = crate::tests_support::temp_dir("goal_units_nudge");
        let p = format!("{}\\n.html", dir);
        std::fs::write(&p, "<html><body>x<!-- CONTINUE --></body></html>").unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "hacer la escena".to_string(),
            target_file: p.clone(),
            ..Default::default()
        };
        let steps = vec![crate::types::AgentToolStep {
            name: "write_file".to_string(),
            title: "w".to_string(),
            content: format!("Escritura parcial.\nRuta: {p}"),
            ..Default::default()
        }];
        let got = goal_continue_nudge(&spec, &steps);
        assert!(got.starts_with("Modo Objetivo activo"), "{got}");
        assert!(got.contains("Objetivo: hacer la escena"), "{got}");
        assert!(got.contains(&format!("Archivo: {p}")), "{got}");
        assert!(
            got.contains("Verificación automática — falta: quitar CONTINUE"),
            "{got}"
        );
    }
    // — sigue_construccion_units_test.go —

    #[test]
    fn test_fix_unstarted_canvas_engine_sin_disco_y_sin_oyentes() {
        let dir = crate::tests_support::temp_dir("goal_canvas2");
        // El fichero ausente no puede acusar nada.
        assert_eq!(
            fix_unstarted_canvas_engine(&format!("{}\no-esta.html", dir), "orbe con partículas"),
            ""
        );
        // La palabra «canvas» suelta, sin la etiqueta, no abre la puerta.
        let palabra = format!("{}\\palabra.html", dir);
        std::fs::write(
            &palabra,
            "<html><body><p>el canvas del fondo</p></body></html>",
        )
        .unwrap();
        assert_eq!(
            fix_unstarted_canvas_engine(&palabra, "orbe con partículas"),
            ""
        );
        // El lienzo sin ningún oyente no tiene motor que reprochar.
        let estatico = format!("{}\\estatico.html", dir);
        std::fs::write(&estatico, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');ctx.fillRect(0,0,1,1);</script></body></html>").unwrap();
        assert_eq!(
            fix_unstarted_canvas_engine(&estatico, "orbe con partículas"),
            ""
        );
        // Con el oyente puesto y cero temporizadores, la puerta muerde.
        let vivo = format!("{}\\vivo.html", dir);
        std::fs::write(&vivo, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');let n=0;window.addEventListener('click',function(){n=n+1;});</script></body></html>").unwrap();
        assert!(!fix_unstarted_canvas_engine(&vivo, "orbe con partículas").is_empty());
        // El mismo archivo, con el encargo sin señal de movimiento, queda libre.
        assert_eq!(
            fix_unstarted_canvas_engine(&vivo, "el lienzo con el cuadro"),
            ""
        );
    }
    // — cortes_y_umbrales_units_test.go —

    #[test]
    fn test_fix_unbalanced_script_blocks_sin_fichero() {
        let dir = crate::tests_support::temp_dir("goal_cortes");
        assert_eq!(
            fix_unbalanced_script_blocks(&format!("{}\no-existe.html", dir)),
            ""
        );
        let sin_script = format!("{}\\sin-script.html", dir);
        std::fs::write(&sin_script, "<html><body><p>prosa</p></body></html>").unwrap();
        assert_eq!(fix_unbalanced_script_blocks(&sin_script), "");
        let externo = format!("{}\\externo.html", dir);
        std::fs::write(&externo, r#"<html><body><script src="a.js"></script><script>function f(){ const n = 1; </script></body></html>"#).unwrap();
        assert_eq!(fix_unbalanced_script_blocks(&externo), "");
        let roto = format!("{}\\roto.html", dir);
        std::fs::write(
            &roto,
            r#"<html><body><script>function f(){ const n = 1;</script></body></html>"#,
        )
        .unwrap();
        assert!(fix_unbalanced_script_blocks(&roto).contains("sin cerrar"));
    }

    #[test]
    fn test_goal_missing_sibling_files_nombre_repetido() {
        let dir = crate::tests_support::temp_dir("goal_cortes");
        let hoja = format!("{}\\index.html", dir);
        std::fs::write(&hoja, "<html><body><p>uno dos tres</p></body></html>").unwrap();
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html sencillo con index.html, catalogo.html y catalogo.html"
                .to_string(),
            ..Default::default()
        };
        let got = goal_missing_sibling_files(&spec, &hoja);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], "catalogo.html");
        std::fs::write(
            format!("{}\\catalogo.html", dir),
            "<html><body><p>dos</p></body></html>",
        )
        .unwrap();
        assert!(goal_missing_sibling_files(&spec, &hoja).is_empty());
        assert!(goal_missing_sibling_files(&spec, "").is_empty());
        assert!(goal_missing_sibling_files(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                ..Default::default()
            },
            &hoja
        )
        .is_empty());
    }

    #[test]
    fn test_strip_js_comments_and_strings_sin_cierre() {
        assert_eq!(
            strip_js_comments_and_strings("const a = 1; // sin salto"),
            "const a = 1; "
        );
        assert_eq!(
            strip_js_comments_and_strings("const a = 1; /* sin cierre"),
            "const a = 1; "
        );
        assert_eq!(
            strip_js_comments_and_strings(
                "const a = 1; // salto\nconst b = 2; /* bloque */ const c = 3;"
            ),
            "const a = 1; \nconst b = 2;  const c = 3;"
        );
        assert!(
            strip_js_comments_and_strings("const s = \"hola mundo\"; const n = 1;")
                .contains("const n = 1;")
        );
        assert!(strip_js_comments_and_strings("const d = 4 / 2;").contains("4 / 2"));
    }
    #[test]
    fn test_dead_wire_walk_repeticas_y_flechas() {
        let dir = crate::tests_support::temp_dir("goal_cables");
        let cuerpo = concat!(
            r#"<html><head><style>body{margin:0}</style></head><body>"#,
            r#"<button onclick="uno()">1</button><button onclick="dos()">2</button>"#,
            r#"<script>"#,
            r#"function uno(){ pinta(); calc(); }"#,
            r#"function dos(){ calc(); }"#,
            r#"function pinta(){ calc(); }"#,
            r#"function calc(){ const q = m({a:1}); }"#,
            r#"const t = () => calc();"#,
            r#"const u = () => m({b:2});"#,
            r#"const m = (o) => o;"#,
            r#"const v = function(){ calc(); };"#,
            r#"</script></body></html>"#,
        );
        let p = format!("{}\\cables.html", dir);
        std::fs::write(&p, cuerpo).unwrap();
        assert_eq!(fix_wires_dead_functions(&p), "");
        let suelto = cuerpo.replacen(
            "function dos(){ calc(); }",
            "function dos(){ rojito(); }",
            1,
        );
        let q = format!("{}\\suelto.html", dir);
        std::fs::write(&q, &suelto).unwrap();
        let got = fix_wires_dead_functions(&q);
        assert!(got.contains("rojito"), "{got}");
        let flecha = format!("{}\\flecha.html", dir);
        std::fs::write(
            &flecha,
            concat!(
                r#"<html><head><style>body{margin:0}</style></head><body>"#,
                r#"<button onclick="pinta()">1</button><script>function pinta() => { calc(); }"#,
                r#"function calc(){ const n = 1; }</script></body></html>"#,
            ),
        )
        .unwrap();
        assert_eq!(fix_wires_dead_functions(&flecha), "");
    }

    /// TestGoalClauseStartSeparadores (infer_anclas_units_test.go) fija los
    /// dos cortes del principio de cláusula (goal.go:981): el salto de línea
    /// y el punto que no es de extensión.
    #[test]
    fn test_goal_clause_start_separadores() {
        let alfa_beta: Vec<char> = "alfa\nbeta".chars().collect();
        // El corte por salto de línea (goal.go:987).
        assert_eq!(
            goal_clause_start(&alfa_beta, 6),
            5,
            "el salto debe cortar en el 5"
        );

        let alfa_punto: Vec<char> = "alfa. beta".chars().collect();
        // El corte por punto de frase (goal.go:990): el punto no es de
        // extensión.
        assert_eq!(
            goal_clause_start(&alfa_punto, 7),
            5,
            "el punto de frase debe cortar en el 5"
        );

        let abcdef: Vec<char> = "abcdef".chars().collect();
        // Sin separador en la ventana, manda el arranque de la ventana.
        assert_eq!(
            goal_clause_start(&abcdef, 3),
            0,
            "sin separador, la ventana arranca en 0"
        );

        let ficha: Vec<char> = "x ficha.html y".chars().collect();
        // La extensión no corta: el punto de «ficha.html» no es fin de frase.
        assert_eq!(
            goal_clause_start(&ficha, 12),
            0,
            "el punto de la extensión no corta"
        );
    }
    #[test]
    fn test_scan_regex_literal_escape_y_fin() {
        match scan_regex_literal("/a\\/b/", 0) {
            Some(end) => assert_eq!(end, 6),
            None => panic!("la barra escapada no cierra el literal"),
        }
        match scan_regex_literal("/[a/]b/", 0) {
            Some(end) => assert_eq!(end, 7),
            None => panic!("la clase con barra"),
        }
        assert!(scan_regex_literal("/abc", 0).is_none());
        assert!(scan_regex_literal("/a\nb/", 0).is_none());
    }
    // — peldano_bajo_units_test.go —

    #[test]
    fn test_fix_wires_dead_functions_sin_fichero() {
        let dir = crate::tests_support::temp_dir("goal_peldano");
        assert_eq!(
            fix_wires_dead_functions(&format!("{}\no-existe.html", dir)),
            ""
        );
        let mk = |name: &str, body: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, body).unwrap();
            p
        };
        let vivo = mk(
            "vivo.html",
            r#"<html><body><button onclick="pintar()">x</button><script>function pintar(){const n=1;}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&vivo), "");
        let muerto = mk(
            "muerto.html",
            r#"<html><body><button onclick="pintar()">x</button><script>const n = 1;</script></body></html>"#,
        );
        assert!(!fix_wires_dead_functions(&muerto).is_empty());
        let sin_cierre = mk(
            "sin-cierre.html",
            r#"<html><body><button onclick="pintar()">x</button><script>const n = 1;</body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&sin_cierre), "");
        let alias = mk(
            "alias.html",
            r#"<html><head><style>body{margin:0}</style></head><body><button onclick="pintar()">x</button><script>window.pintar = function(){try{const n = 1;}catch(err){const m = 2;}};</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&alias), "");
        let externo = mk(
            "externo.html",
            r#"<html><head><style>body{margin:0}</style></head><body><button onclick="pintar()">x</button><script src="three.min.js"></script><script>function pintar(){const n = 1;}</script></body></html>"#,
        );
        assert_eq!(fix_wires_dead_functions(&externo), "");
        let huerfano = mk(
            "huerfano.html",
            r#"<html><head><style>body{margin:0}</style></head><body><button onclick="pintar()">x</button><script src="three.min.js"></script><script>const n = 1;</script></body></html>"#,
        );
        let got = fix_wires_dead_functions(&huerfano);
        assert!(got.contains("pintar"), "{got}");
        let suelto = mk("suelto.html", r#"<html><body><p>prosa</p></body></html>"#);
        assert_eq!(fix_wires_dead_functions(&suelto), "");
    }

    #[test]
    fn test_should_retract_and_continue_delega_en_el_lazo() {
        let dir = crate::tests_support::temp_dir("goal_peldano2");
        let p = format!("{}\\mc.html", dir);
        std::fs::write(&p, "<html><body>x<!-- CONTINUE --></body></html>").unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        let recap = "Tres bloques, dos mallas y un fondo azul";
        assert!(should_retract_and_continue(
            &spec,
            recap,
            &[],
            &[],
            "crea un html"
        ));
        let cerrada = format!("{}\\cerrada.html", dir);
        std::fs::write(&cerrada, r#"<html><head><style>body{margin:0}</style></head><body><button onclick="pintar()">x</button><script>const n = 1;</script></body></html>"#).unwrap();
        let c_errado = TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: cerrada.clone(),
            ..Default::default()
        };
        assert!(!should_retract_and_continue(
            &c_errado,
            recap,
            &[crate::types::AgentToolStep {
                name: crate::natives::NATIVE_TOOL_EDIT_FILE.to_string(),
                content: format!("Archivo editado correctamente.\nRuta: {cerrada}"),
                ..Default::default()
            }],
            &[],
            "crea un html"
        ));
        assert!(should_retract_and_continue(
            &c_errado,
            recap,
            &[],
            &[],
            "crea un html"
        ));
    }
    #[test]
    fn test_js_balanced_block_sin_cierre() {
        assert_eq!(js_balanced_block("function f(){ a", 12), "");
        assert_eq!(js_balanced_block("let x = {a:1}; y", 8), "a:1");
        assert_eq!(js_balanced_block("abc", 0), "");
        assert_eq!(js_balanced_block("{}", 5), "");
    }
    // — puertas_disco_units_test.go —

    #[test]
    fn test_goal_checklist_missing_cuatro_cortes() {
        let got = goal_checklist_missing(&TaskSpec::default(), "");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], "archivo objetivo en disco");
        let dir = crate::tests_support::temp_dir("goal_puertas");
        let txt = format!("{}\\notas.txt", dir);
        std::fs::write(&txt, "uno dos tres").unwrap();
        assert!(goal_checklist_missing(
            &TaskSpec {
                goal_text: "uno dos tres".to_string(),
                ..Default::default()
            },
            &txt
        )
        .is_empty());
        let got = goal_checklist_missing(
            &TaskSpec {
                goal_text: "orbe".to_string(),
                ..Default::default()
            },
            &format!("{}\no-esta.html", dir),
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], "lectura del archivo");
        let hoja = format!("{}\\ficha.html", dir);
        std::fs::write(
            &hoja,
            "<html><body><p>uno</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        std::fs::write(format!("{}\\extra.md", dir), "sin tabla: solo texto").unwrap();
        let miss = goal_checklist_missing(
            &TaskSpec {
                goal_text: "crea ficha.html con una tabla, crea notas.json y crea extra.md"
                    .to_string(),
                ..Default::default()
            },
            &hoja,
        );
        assert_eq!(miss.len(), 1, "{miss:?}");
        assert_eq!(miss[0], "tabla");
        std::fs::write(
            format!("{}\\extra.md", dir),
            "<table><tr><td>1</td></tr></table>",
        )
        .unwrap();
        assert!(goal_checklist_missing(
            &TaskSpec {
                goal_text: "crea ficha.html con una tabla y crea extra.md".to_string(),
                ..Default::default()
            },
            &hoja
        )
        .is_empty());
        assert!(!goal_checklist_missing(
            &TaskSpec {
                goal_text: "haz una tabla simple".to_string(),
                ..Default::default()
            },
            &hoja
        )
        .is_empty());
    }

    #[test]
    fn test_goal_verified_vetos_de_disco() {
        let dir = crate::tests_support::temp_dir("goal_vetos");
        let con_marcador = format!("{}\\marca.html", dir);
        std::fs::write(
            &con_marcador,
            "<html><body><p>TBD</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        assert!(!goal_verified(
            &TaskSpec {
                goal_mode: true,
                kind: TaskKind::FileCreate,
                target_file: con_marcador.clone(),
                ..Default::default()
            },
            &[]
        ));
        let redonda = format!("{}\\redonda.html", dir);
        std::fs::write(
            &redonda,
            "<html><body><p>uno</p><script>const n=1;</script></body></html>",
        )
        .unwrap();
        let base = |prompt: &str, goal: &str| TaskSpec {
            goal_mode: true,
            kind: TaskKind::FileCreate,
            target_file: redonda.clone(),
            prompt: prompt.to_string(),
            goal_text: goal.to_string(),
            ..Default::default()
        };
        assert!(!goal_verified(&base("añade música al lienzo", ""), &[]));
        assert!(!goal_verified(&base("haz una tabla simple", ""), &[]));
        assert!(!goal_verified(
            &base("", "crea redonda.html y crea notas.json"),
            &[]
        ));
        assert!(goal_verified(
            &TaskSpec {
                goal_mode: true,
                kind: TaskKind::FileFix,
                target_file: redonda.clone(),
                prompt: "pinta el orbe".to_string(),
                ..Default::default()
            },
            &[crate::types::AgentToolStep {
                name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {redonda}"),
                ..Default::default()
            }]
        ));
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_goal_missing_reason_con_launcher_y_audios() {
        let dir = crate::tests_support::temp_dir("goal_nudge");
        let hoja = format!("{}\\index.html", dir);
        std::fs::write(&hoja, "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>").unwrap();
        assert_eq!(
            goal_missing_reason(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    ..Default::default()
                },
                ""
            ),
            "crear o localizar el archivo objetivo"
        );
        assert!(!goal_missing_reason(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "haz un html con un launcher de 3 proyectos".to_string(),
                ..Default::default()
            },
            &hoja
        )
        .is_empty());
        assert!(!goal_missing_reason(
            &TaskSpec {
                kind: TaskKind::FileFix,
                prompt: "añade música al html".to_string(),
                ..Default::default()
            },
            &hoja
        )
        .is_empty());
        let got = goal_missing_reason(
            &TaskSpec {
                kind: TaskKind::FileCreate,
                prompt: "crea un html sencillo: index.html y catalogo.html".to_string(),
                ..Default::default()
            },
            &hoja,
        );
        assert!(got.contains("catalogo.html"), "{got}");
        assert_eq!(
            goal_missing_reason(
                &TaskSpec {
                    kind: TaskKind::FileFix,
                    prompt: "mejora el html".to_string(),
                    ..Default::default()
                },
                &hoja
            ),
            ""
        );
    }
    #[test]
    fn test_fix_dead_render_engine_sin_script_y_motor_vivo() {
        let dir = crate::tests_support::temp_dir("goal_restos");
        let mk = |name: &str, body: &str| {
            let p = format!("{}\\{}", dir, name);
            std::fs::write(&p, body).unwrap();
            p
        };
        assert_eq!(fix_dead_render_engine(&format!("{}\no-esta.html", dir)), "");
        let sin_guiones = mk(
            "sin-guiones.html",
            r#"<html><body><canvas id="c" onclick="1"></canvas></body></html>"#,
        );
        assert_eq!(fix_dead_render_engine(&sin_guiones), "");
        let huerfana = mk(
            "huerfana.html",
            r#"<html><body><canvas id="c" onclick="1"></canvas><script>const ctx=document.getElementById('c').getContext('2d');function draw(){ctx.fillRect(0,0,1,1);}</script></body></html>"#,
        );
        assert!(!fix_dead_render_engine(&huerfana).is_empty());
        let vivo = mk(
            "vivo.html",
            r#"<html><body><canvas id="c"></canvas><script>const ctx=document.getElementById('c').getContext('2d');const d=()=>{ctx.fillRect(0,0,1,1);};d();const d=()=>{ctx.fillRect(1,1,1,1);};window.addEventListener('click',function(){d();});</script></body></html>"#,
        );
        assert_eq!(fix_dead_render_engine(&vivo), "");
    }
}
