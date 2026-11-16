//! Espejo 1:1 de `internal/estaruscore/rules/done.go`.
//!
//! Criterios de «fecho»: les tareas d'archivu zarren cuando'loxetivu en discu
//! ta zarráu (ensin marcador continue / chatarra de truncáu). L'HTML amás
//! necesita `</html>` empareyáu.

use crate::types::{AgentToolStep, TaskKind, TaskSpec};
use crate::types_chat::CoworkMessage;

pub fn resolve_target_file(spec: &TaskSpec, steps: &[AgentToolStep]) -> String {
    // El trabayu frescu del turnu manda (docs-0170, 12/10, multi-archivu): con
    // seis ficheros nel encargu, spec.TargetFile quedaba zarráu en
    // css/estilu.css dende'l primer sync del CSS y el zarru honestu señalaba
    // esi CSS completu cuando quien siguir abiertu yera contacto.html. Si esti
    // turnu terminó escribiendo otru fichero, esi ye l'oxetivu actual —
    // ShouldContinueFileBuild yá trataba asina'l discu; el resolver agora va
    // pareyu. Sin escritures nel turnu («continúa»), cai al oxetivu guardáu.
    let p = crate::loop_helpers::last_write_path_from_steps(steps);
    if !p.is_empty() && std::fs::metadata(&p).is_ok() {
        return p;
    }
    let p = spec.target_file.trim().to_string();
    if !p.is_empty() && std::fs::metadata(&p).is_ok() {
        return p;
    }
    let p = last_file_path_from_steps(steps);
    if !p.is_empty() {
        return p;
    }
    let dir = spec.target_dir.trim().to_string();
    if !dir.is_empty() && crate::task_spec::prompt_looks_like_html(&spec.display_prompt()) {
        let html = crate::fs_helpers::find_existing_html_in_dir(&dir);
        if !html.is_empty() {
            return html;
        }
    }
    String::new()
}

/// `HistoryWroteTargetFile` diz si un turnu ANTERIOR d'esta sesión dexó una
/// escritura con ésitu del fichere oxetivu (write_file / edit_file /
/// apply_patch). Ye la pieza que permite zarrar una xera nun turnu de
/// continuación («continua»): el trabayu yá ta en discu d'un turnu previu y el
/// turnu actual namás verifica, asina qu'esixir una escritura NUEVA vetaría
/// zarra lexítimos («nenguna escritura terminó correutamente» sobre un ficheru
/// que de xuru ta completu). La comparación de rutes ye exacta tres
/// normalizar separadores y caixa (Windows).
pub fn history_wrote_target_file(
    spec: &TaskSpec,
    steps: &[AgentToolStep],
    history: &[CoworkMessage],
) -> bool {
    let target = resolve_target_file(spec, steps);
    let target = target.trim().replace('\\', "/").to_lowercase();
    if target.is_empty() {
        return false;
    }
    for msg in history {
        if !msg.role.eq_ignore_ascii_case("tool") {
            continue;
        }
        match crate::natives::normalize_native_tool_name(msg.tool_name.as_deref().unwrap_or(""))
            .as_str()
        {
            crate::natives::NATIVE_TOOL_WRITE_FILE
            | crate::natives::NATIVE_TOOL_EDIT_FILE
            | crate::natives::NATIVE_TOOL_APPLY_PATCH
            | "fs_write" => {}
            _ => continue,
        }
        if !crate::loop_helpers::tool_result_succeeded(&msg.content) {
            continue;
        }
        // La ruta del fichere escritu va nel propiu conteníu (write_file la
        // trae en «Ruta: …»; apply_patch en «Parche aplicáu … en <ruta>»),
        // asina que s'estrae col mesmu estrayidor que usen los pasos del turnu.
        let p = crate::runtime_helpers::extract_path_from_tool_content(&msg.content);
        let p = p.trim().replace('\\', "/").to_lowercase();
        if !p.is_empty() && p == target {
            return true;
        }
    }
    false
}

pub fn last_file_path_from_steps(steps: &[AgentToolStep]) -> String {
    for step in steps.iter().rev() {
        match crate::natives::normalize_native_tool_name(&step.name).as_str() {
            crate::natives::NATIVE_TOOL_READ_FILE
            | crate::natives::NATIVE_TOOL_WRITE_FILE
            | crate::natives::NATIVE_TOOL_EDIT_FILE
            | crate::natives::NATIVE_TOOL_APPLY_PATCH
            | "fs_write" => {}
            _ => continue,
        }
        let p = crate::runtime_helpers::extract_path_from_tool_content(&step.content);
        if !p.is_empty() && std::fs::metadata(&p).is_ok() {
            return p;
        }
    }
    let p = crate::loop_helpers::last_write_path_from_steps(steps);
    if !p.is_empty() && std::fs::metadata(&p).is_ok() {
        return p;
    }
    String::new()
}

pub fn file_looks_complete(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let body = raw.trim();
    if body.is_empty() {
        return false;
    }
    let lower = body.to_lowercase();
    if crate::partial::text_has_continue_marker(body) || lower.contains("[truncated_by_max_tokens]")
    {
        return false;
    }
    let htmlish = crate::task_spec::looks_like_html_path(path)
        || lower.contains("<html")
        || lower.contains("<!doctype");
    if htmlish {
        if body.chars().count() < 40 {
            return false;
        }
        // Esqueletu (style/script inline vacíos) ≠ archivu termináu: un HTML
        // recortáu pol llímite de tokens zarra les etiquetes pero non
        // contendría nunca una fueya d'estilos nin un guión en blancu.
        return lower.contains("<html")
            && lower.contains("</html>")
            && !text_looks_skeleton_lower(&lower);
    }
    body.chars().count() >= 8
}

/// `FileLooksSkeleton` — HTML estructuralmente cerráu pero manifiestamente a
/// medies construir: les etiquetes tán empareyaes, pero los bloques inline
/// `<style>`/`<script>` (ensin `src`) tán vacíos. Ye la buella d'una
/// respuesta cortada pol llímite de tokens, non d'un archivu termináu.
pub fn file_looks_skeleton(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    text_looks_skeleton_lower(&raw.to_lowercase())
}

/// `TextLooksSkeleton` ye la versión sobre testu en memoria de la comprobación
/// d'esqueletu: HTML estructuralmente cerráu pero con `<style>`/`<script>`
/// inline vacíos. El harness úsalu enantes de «finalizar» un artículu:
/// quíta-y el marcador a un esqueletu volvía invisible pa TaskDone y pa'l
/// reviewer (fallu 11/10, orbe-partícules).
pub fn text_looks_skeleton(text: &str) -> bool {
    text_looks_skeleton_lower(&text.to_lowercase())
}

fn text_looks_skeleton_lower(lower: &str) -> bool {
    inline_tag_empty(lower, "style")
        || inline_tag_empty(lower, "script")
        || js_leaked_into_style(lower)
        || !crate::partial::placeholder_comment_in(lower).is_empty()
}

/// `FileHasEmptyInlineStyle` diz si l'HTML en discu tien dalgun bloque
/// `<style>` inline vacíu. Ye la buella del sonéu 11/10 (pensado-limpio-0149):
/// el modelo metió too el CSS nel <script> porque la directiva INCOMPLETU lo
/// llamaba al únicu marcador visible, y quedó sintaxis JS muerta + fueya
/// d'estilos en blanco. La directiva del write albierta cuando lo ve.
pub fn file_has_empty_inline_style(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    inline_tag_empty(&raw.to_lowercase(), "style")
}

/// `FileHasJSInStyle` diz si l'HTML en discu tien JavaScript filtráu dientro
/// del bloque <style>. Ver JSLeakedIntoStyleBlock.
pub fn file_has_js_in_style(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    js_leaked_into_style(&raw.to_lowercase())
}

/// `JSLeakedIntoStyleBlock` diz si JavaScript cayó dientro del <style>. Ye la
/// buella del sonéu lab-0156 (12/10): l'esqueletu del write punxo'l marcador
/// /* CONTINUE */ na fueya CSS y la directiva INCOMPLETU obligaba a parchear
/// esautamente contra esi marcador, asina que'l setup y el tecláu del xuegu
/// vertieron «const N=15… getElementById… addEventListener…» nel <style>.
/// El documentu queda sintácticamente cerráu (por eso FileLooksComplete
/// tragaba con él) pero col JS muertu: el navegador pinta'l marcu y la lóxica
/// nun arranca xamás. Solo dan la señal la API del DOM y les funciones — una
/// fueya CSS lexíxima nunca invoke «document.», «window.», «addEventListener»
/// nin defina «function».
pub fn js_leaked_into_style_block(text: &str) -> bool {
    js_leaked_into_style(&text.to_lowercase())
}

fn js_leaked_into_style(lower: &str) -> bool {
    let mut lower = lower;
    loop {
        let start = match lower.find("<style") {
            Some(i) => i,
            None => return false,
        };
        let open_end = match lower[start..].find('>') {
            Some(i) => i,
            None => return false,
        };
        let body_start = start + open_end + 1;
        let close_idx = match lower[body_start..].find("</style") {
            Some(i) => i,
            None => return false,
        };
        let body = &lower[body_start..body_start + close_idx];
        if body.contains("addeventlistener")
            || body.contains("function ")
            || body.contains("document.")
            || body.contains("window.")
        {
            return true;
        }
        lower = &lower[body_start + close_idx..];
    }
}

/// `inlineTagEmpty` informa d'un bloque `<tag …> … </tag>` con cuerpu en blancu
/// (solo espacios). `<script src=…>` non cuenta: la referencia esterna ye una
/// decisión lexítima d'un archivu completu.
fn inline_tag_empty(lower: &str, tag: &str) -> bool {
    let open = format!("<{tag}");
    let closing = format!("</{tag}>");
    let mut lower = lower;
    loop {
        let pos = match lower.find(&open) {
            Some(i) => i,
            None => return false,
        };
        let start = pos + open.len();
        let next_char = lower.as_bytes().get(start).copied();
        if let Some(c) = next_char {
            let c = c as char;
            if c != '>' && c != ' ' && c != '\t' && c != '\n' && c != '\r' {
                // «<stylesheets>», «<scripting>»: non ye la etiqueta buscada
                lower = &lower[start..];
                continue;
            }
        }
        let attr_end = match lower[start..].find('>') {
            Some(i) => i,
            None => return false,
        };
        let attrs = &lower[start..start + attr_end];
        let body_start = start + attr_end + 1;
        let idx = match lower[body_start..].find(&closing) {
            Some(i) => i,
            None => return false,
        };
        let mut body: String = lower[body_start..body_start + idx].trim().to_string();
        // Un bloque cujo únicu cuerpu ye'l marcador CONTINUE ye un güecu
        // diferíu, non conteníu: sonéu 11/10 «orbe-css-0151b», l'esqueletu
        // dexó'l marcador dientro del <style> y l'avísu «el CSS va nel
        // <style>» non pitaba porque'l bloque paecía pobláu.
        body = strip_continue_markers(&body).trim().to_string();
        let next = body_start + idx + closing.len();
        if body.is_empty() {
            if tag == "script" && attrs.contains("src") {
                lower = &lower[next..];
                continue;
            }
            return true;
        }
        lower = &lower[next..];
    }
}

/// Equivalente a `EstarusContinueFlexRe.ReplaceAllString(body, "")`.
fn strip_continue_markers(body: &str) -> String {
    let mut s = body.to_string();
    for m in [
        crate::partial::ESTARUS_CONTINUE_HTML,
        "<!-- ESTARUS_CONTINUE -->",
        crate::partial::ESTARUS_CONTINUE_CODE,
        "/* ESTARUS_CONTINUE */",
        crate::partial::ESTARUS_CONTINUE_LINE,
        "// ESTARUS_CONTINUE",
        crate::partial::ESTARUS_CONTINUE_HASH,
        "# ESTARUS_CONTINUE",
    ] {
        while let Some(i) = s.to_lowercase().find(&m.to_lowercase()) {
            let rest = s[i + m.len()..].to_string();
            s = format!("{}{}", &s[..i], rest);
        }
    }
    s
}

/// `FileTaskDiskOpen` diz si l'oxetivu d'un turnu de ficheros sigue abiertu
/// nel discu: marcador CONTINUE / recorte, hermanos del encargu ensin
/// escribir, o cable muertu (manexador que invoca una función inexistente).
/// Úsase enantes de confiar nel stop del modelu, seya cual seya'l veredictu
/// del verificador: «Passed» del LLM non puede tapar una evidencia
/// determinista. (csv2-0166: un grafico.html col <script> en blancu sobre
/// «// CONTINUE» cerró «done» porque la rama reviewerDone creyó'l Passed sin
/// mirar el discu.)
pub fn file_task_disk_open(spec: &TaskSpec, steps: &[AgentToolStep]) -> bool {
    let path = resolve_target_file(spec, steps);
    if path.is_empty() {
        return false;
    }
    if !file_looks_complete(&path) {
        return true;
    }
    if !crate::goal::goal_missing_sibling_files(spec, &path).is_empty() {
        return true;
    }
    if !crate::goal::fix_wires_dead_functions(&path).is_empty() {
        return true;
    }
    // conv-bid-0175 (13/10, 0.1.75): parche güe que dexa'l JS con paréntesis
    // ensin cerrar — forma impecable, sintaxis muerta, «Listo» que nun arranca.
    if !crate::goal::fix_unbalanced_script_blocks(&path).is_empty() {
        return true;
    }
    // orbe-partícules (11/10, session-d152d68a, v0.1.90): canvas con eventos
    // pero sin bucle vivu — documentu impecable, orbe inerte, «ok» falsu.
    if !crate::goal::fix_unstarted_canvas_engine(
        &path,
        &format!("{}\n{}", spec.goal_text, spec.display_prompt()),
    )
    .is_empty()
    {
        return true;
    }
    // medusa-abisal (15/10, v0.1.93): funciones güérfanes con cero
    // temporizadores — el motor nun se dispara nunca.
    !crate::goal::fix_dead_render_engine(&path).is_empty()
}

/// `CloseEvidenceMissing` diz, habiendo'l usuario pidíu DEMOSTRAR con
/// execución, si'l turnu va zarrar sin una sola execución con salida
/// (v0.1.79, B3/C2: «execútalos» con tests escritos pero sin correr, y el
/// «done» pasó sin más). Solo pesa cuando spec.ExecutionExpected — sin esa
/// pallabra'l motor nun puede someteter a examen nenguna xera.
pub fn close_evidence_missing(spec: &TaskSpec, steps: &[AgentToolStep]) -> (bool, String) {
    if !spec.execution_expected {
        return (false, String::new());
    }
    for step in steps {
        if !step_looks_execution(step) {
            continue;
        }
        if execution_step_succeeded(step) {
            return (false, String::new());
        }
    }
    (
        true,
        "Se pidió demostrar ejecutando y el turno no ejecutó nada".to_string(),
    )
}

/// Reconoz les ferramientes que PRUEBEN executando (run_*, task_output, test
/// runners), non les que editen.
fn step_looks_execution(step: &AgentToolStep) -> bool {
    matches!(
        crate::natives::normalize_native_tool_name(&step.name).as_str(),
        crate::natives::NATIVE_TOOL_RUN_POWERSHELL
            | crate::natives::NATIVE_TOOL_RUN_CMD
            | crate::natives::NATIVE_TOOL_TASK_START
            | crate::natives::NATIVE_TOOL_TASK_OUTPUT
    )
}

/// «La execución ocurrió y devolvió salida aprovechable» — un fallu executando
/// non demuestra nada: les marques son les del executador
/// (agent_exec_tools.go): «Error:», «Salida (con error):», «sin salida», el
/// llímite de tiempu.
fn execution_step_succeeded(step: &AgentToolStep) -> bool {
    let c = step.content.trim();
    if c.is_empty() {
        return false;
    }
    let lower = c.to_lowercase();
    for m in [
        "error:",
        "salida (con error)",
        "sin salida",
        "tiempo límite",
        "generación detenida",
    ] {
        if lower.contains(m) {
            return false;
        }
    }
    true
}

pub fn task_done(spec: &TaskSpec, steps: &[AgentToolStep]) -> bool {
    // v0.1.79 (B3/C2): si se pidió demostrar executando, sin una execución
    // con salida non hay «hechu» en nenguna rama — nin en goal mode.
    if spec.execution_expected {
        let (missing, _) = close_evidence_missing(spec, steps);
        if missing {
            return false;
        }
    }
    match spec.kind {
        TaskKind::Clarify | TaskKind::Inspect | TaskKind::None => false, // les xeres de namás llectura finen cola so primera respuesta de testu válida, non con mutaciones
        TaskKind::FileCreate | TaskKind::FileFix => {
            if spec.goal_mode {
                return crate::goal::goal_verified(spec, steps);
            }
            let path = resolve_target_file(spec, steps);
            if path.is_empty() {
                return false;
            }
            if crate::write_guard::file_regressed(&path, steps) {
                return false;
            }
            if !file_looks_complete(&path) {
                return false;
            }
            if crate::salvage::enhance_goals_missing(spec, &path) {
                return false;
            }
            if crate::salvage::mutation_substance_missing(spec, steps, &path) {
                return false;
            }
            // calendario-0172 (12/10, 0.1.73): en no-goal la ruta taba ciega al
            // cable muertu — GoalVerified mira y TaskDone non. Un calendariu
            // con eventsFor/setEvents llamaes y nunca definíes cerraba «Listo»
            // sin verificador. Equí non hai discu que dicir «incompletu» (el
            // documentu tien forma), pero ReferenceError nel primer render non
            // ye «hechu».
            if !crate::goal::fix_wires_dead_functions(&path).is_empty() {
                return false;
            }
            // conv-bid-0175 (13/10, 0.1.75): mesmu motivu qu'enriba, agora na
            // rama no-goal — el balance ensin cerrar non ye «Listo».
            if !crate::goal::fix_unbalanced_script_blocks(&path).is_empty() {
                return false;
            }
            // orbe-partícules (11/10, session-d152d68a, v0.1.90): canvas
            // cableado pero ensin requestAnimationFrame — en no-goal tamién ye
            // «abiertu».
            if !crate::goal::fix_unstarted_canvas_engine(
                &path,
                &format!("{}\n{}", spec.goal_text, spec.display_prompt()),
            )
            .is_empty()
            {
                return false;
            }
            // medusa-abisal (15/10, v0.1.93): funciones güérfanes sin
            // temporizador.
            if !crate::goal::fix_dead_render_engine(&path).is_empty() {
                return false;
            }
            // Fix tasks: need at least a successful mutating step this turn OR
            // file already complete after read+patch.
            if spec.kind == TaskKind::FileFix {
                if crate::turn_intent::steps_contain_file_write_work(steps) {
                    return !crate::loop_helpers::should_continue_file_build(steps);
                }
                // File already complete on disk and we only inspected — not
                // "done" for a fix request unless we also mutated. Keep going
                // until patch or the user cancels.
                return crate::turn_intent::steps_contain_file_write_work(steps)
                    && !crate::loop_helpers::should_continue_file_build(steps);
            }
            crate::turn_intent::steps_contain_file_write_work(steps)
                && !crate::loop_helpers::should_continue_file_build(steps)
        }
        _ => false,
    }
}

pub fn honest_stop_message(spec: &TaskSpec, steps: &[AgentToolStep], reason: &str) -> String {
    let path = resolve_target_file(spec, steps);
    let mut b = String::new();
    b.push_str("No se terminó.");
    if !path.is_empty() && file_looks_complete(&path) {
        b.push_str(" Archivo en disco: ");
        b.push_str(&path);
        b.push('.');
    } else if !path.is_empty() {
        b.push_str(" El archivo sigue incompleto en: ");
        b.push_str(&path);
        b.push('.');
        let missing = crate::goal::goal_missing_reason(spec, &path);
        if !missing.is_empty() {
            b.push_str(" Falta: ");
            b.push_str(&missing);
            b.push('.');
        }
    } else if spec.is_file_task() {
        b.push_str(" No quedó el archivo pedido en la carpeta.");
    } else {
        b.push_str(" No pude terminar la tarea.");
    }
    if !reason.trim().is_empty() {
        b.push(' ');
        b.push_str(reason.trim());
    }
    b.push_str(" Revisa Acciones.");
    b.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::natives::{NATIVE_TOOL_APPLY_PATCH, NATIVE_TOOL_WRITE_FILE};

    // Helper del paquete Go (loop_helpers_units_test.go:13).
    fn step(name: &str, content: &str) -> AgentToolStep {
        AgentToolStep {
            name: name.to_string(),
            title: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    // writeFileForRulesTest (loop_helpers_units_test.go:383).
    fn write_file_for_rules_test(path: &str, content: &str) {
        std::fs::write(path, content).unwrap();
    }

    // Modelos de HTML (v90_canvas_engine_test.go y v93_dead_engine_test.go).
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

    // Batería 26: el lazo de decisión de «hecho» (done.go:358). Hasta aquí solo
    // se ejercitaban la entrada y la rama goal; las ocho puertas de disco y los
    // dos cierres por escritura estaban sin cubrir.

    // TestTaskDoneEjecucionEsperada fija el pre-requisito del lazo
    // (done.go:361): sin ejecución con salida no hay «hecho» en ninguna rama,
    // ni en goal mode.
    #[test]
    fn test_task_done_ejecucion_esperada() {
        let dir = crate::tests_support::temp_dir("done_exec");
        let p = format!("{}\\c.html", dir);
        write_file_for_rules_test(&p, ORB_WITH_LOOP);
        let escrito = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {p}"),
        )];

        // Con la salida del comando: la prueba anterior (archivo completo)
        // cierra.
        let con = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html con canvas".to_string(),
            target_file: p.clone(),
            execution_expected: true,
            ..Default::default()
        };
        let mut con_prueba = vec![step("run_powershell", "3 pruebas OK")];
        con_prueba.extend(escrito.clone());
        assert!(
            task_done(&con, &con_prueba),
            "con prueba ejecutada y archivo completo debe cerrar"
        );
        // Sin el paso de ejecución, la misma prueba queda en falta.
        assert!(
            !task_done(&con, &escrito),
            "sin ejecución con salida no hay hecho"
        );
        // Ejecución que falló: también es falta de evidencia.
        let mut con_error = vec![step("run_powershell", "Error: no existe")];
        con_error.extend(escrito.clone());
        assert!(
            !task_done(&con, &con_error),
            "el error del comando no cuenta como evidencia"
        );
        // La misma exigencia aplica a la rama goal: el archivo completo no
        // basta.
        let goal = TaskSpec {
            kind: TaskKind::FileCreate,
            goal_mode: true,
            prompt: "crea un html con canvas".to_string(),
            target_file: p.clone(),
            execution_expected: true,
            ..Default::default()
        };
        assert!(
            !task_done(&goal, &escrito),
            "goal mode sin ejecución tampoco cierra"
        );
        assert!(
            task_done(&goal, &con_prueba),
            "goal mode con evidencia y archivo verificado sí cierra"
        );
    }

    // TestTaskDoneTareasDeSoloLecturaYDesconocidas: los cuatro «no» directos
    // del switch (done.go:367 y done.go:421).
    #[test]
    fn test_task_done_tareas_de_solo_lectura_y_desconocidas() {
        let dir = crate::tests_support::temp_dir("done_ro");
        let p = format!("{}\\c.html", dir);
        write_file_for_rules_test(&p, ORB_WITH_LOOP);
        let escrito = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {p}"),
        )];
        for kind in [
            TaskKind::Clarify,
            TaskKind::Inspect,
            TaskKind::None,
            TaskKind::General,
        ] {
            let spec = TaskSpec {
                kind,
                prompt: "mira el html".to_string(),
                target_file: p.clone(),
                ..Default::default()
            };
            assert!(
                !task_done(&spec, &escrito),
                "kind {kind:?} no debe cerrar por TaskDone"
            );
        }
    }

    // TestTaskDoneRamaNoGoalSinRuta y las ocho puertas de disco
    // (done.go:373-410): cada puerta con su muestra, en el orden en que el
    // lazo las consulta.
    #[test]
    fn test_task_done_rama_no_goal_sin_ruta() {
        let dir = crate::tests_support::temp_dir("done_doors");

        // Puerta 1: nada resuelto (sin TargetFile y sin pasos) → no hecho.
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html".to_string(),
                    ..Default::default()
                },
                &[]
            ),
            "sin ruta ni pasos no hay hecho"
        );

        // Puerta 2: regresión — la lectura midió 12000 caracteres y en disco
        // queda un fichero de 40 bytes.
        let regresado = format!("{}\\regresado.html", dir);
        write_file_for_rules_test(&regresado, "<html><body>fin</body></html>");
        let pasos = vec![
            step(
                "read_file",
                &format!("Contenido completo (12000 caracteres)\nRuta: {regresado}"),
            ),
            step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {regresado}"),
            ),
        ];
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html".to_string(),
                    target_file: regresado.clone(),
                    ..Default::default()
                },
                &pasos
            ),
            "la sobrescritura destructiva no es hecho"
        );

        // Puerta 3: el marcador de continuación en disco.
        let abierto = format!("{}\\abierto.html", dir);
        write_file_for_rules_test(&abierto, &format!("{ORB_WIRED_NO_LOOP}<!-- CONTINUE -->"));
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html".to_string(),
                    target_file: abierto.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {abierto}")
                )]
            ),
            "el marcador CONTINUE deja el archivo abierto"
        );

        // Puerta 4: el objetivo de «mejorar» sin las piezas pedidas.
        let sin_musica = format!("{}\\sin-musica.md", dir);
        write_file_for_rules_test(
            &sin_musica,
            "# Notas del trabajo\nUn par de líneas sueltas.",
        );
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileFix,
                    prompt: "crea notas.md con música".to_string(),
                    target_file: sin_musica.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {sin_musica}")
                )]
            ),
            "falta la pieza pedida en la consigna"
        );

        // Puerta 5: mutación exigida y ninguna escritura terminada bien.
        let notas = format!("{}\\notas.md", dir);
        write_file_for_rules_test(&notas, "# Notas\nContenido suficiente para el mínimo.");
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileFix,
                    prompt: "mas contenido en notas.md".to_string(),
                    target_file: notas.clone(),
                    ..Default::default()
                },
                &[step(
                    "read_file",
                    &format!("Contenido (41 caracteres)\nRuta: {notas}")
                )]
            ),
            "sin mutación con éxito no hay hecho"
        );

        // Puerta 6: cable muerto (onclick a calc con function calcular).
        let muerto = format!("{}\\muerto.html", dir);
        write_file_for_rules_test(
            &muerto,
            r#"<!DOCTYPE html><html><body>
<button onclick="calc('C')">C</button>
<script>
function calcular(operador) { return 1 }
</script></body></html>"#,
        );
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea una calculadora".to_string(),
                    target_file: muerto.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {muerto}")
                )]
            ),
            "el cable muerto no es hecho"
        );

        // Puerta 7: bloque de script desbalanceado (sin cerrar el paréntesis
        // del oyente; las demás puertas callan sobre esta muestra).
        let roto = format!("{}\\roto.html", dir);
        write_file_for_rules_test(
            &roto,
            r#"<!DOCTYPE html><html><body><script>
(function () {
  var UNITS = { m: 1 };
  els.fromValue.addEventListener("input",
  const UNITS = { m: 1 };
})();
</script></body></html>"#,
        );
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html".to_string(),
                    target_file: roto.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {roto}")
                )]
            ),
            "el script desbalanceado no es hecho"
        );

        // Puerta 8: motor de lienzo sin arrancar (eventos conectados y
        // física, pero ni un requestAnimationFrame).
        let inerte = format!("{}\\inerte.html", dir);
        write_file_for_rules_test(&inerte, ORB_WIRED_NO_LOOP_PHYSICS);
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html con canvas".to_string(),
                    target_file: inerte.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {inerte}")
                )]
            ),
            "el canvas sin requestAnimationFrame no es hecho"
        );

        // Puerta 9: funciones huérfanas sin temporizador.
        let huerfano = format!("{}\\huerfano.html", dir);
        write_file_for_rules_test(&huerfano, MEDUSA_PATTERN);
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html con canvas".to_string(),
                    target_file: huerfano.clone(),
                    ..Default::default()
                },
                &[step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {huerfano}")
                )]
            ),
            "el motor apagado no es hecho"
        );
    }

    // TestTaskDoneCierrePorEscritura fija los dos últimos retornos
    // (done.go:412 y done.go:420): el alta con su escritura y el arreglo que
    // solo leyó.
    #[test]
    fn test_task_done_cierre_por_escritura() {
        let dir = crate::tests_support::temp_dir("done_close");
        let completo = format!("{}\\completo.html", dir);
        write_file_for_rules_test(&completo, ORB_WITH_LOOP);
        let escrito = vec![step(
            "write_file",
            &format!("Archivo escrito correctamente.\nRuta: {completo}"),
        )];

        // Alta de archivo: puerta a puerta en silencio y con escritura → hecho.
        assert!(
            task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html con canvas".to_string(),
                    target_file: completo.clone(),
                    ..Default::default()
                },
                &escrito
            ),
            "alta completa con escritura debe cerrar"
        );
        // Arreglo con su escritura: mismo cierre por la rama de fix.
        assert!(
            task_done(
                &TaskSpec {
                    kind: TaskKind::FileFix,
                    prompt: "arregla el html".to_string(),
                    target_file: completo.clone(),
                    ..Default::default()
                },
                &escrito
            ),
            "arreglo con escritura debe cerrar"
        );
        // Arreglo que solo leyó: sin escritura nueva en el turno, no cierra.
        assert!(
            !task_done(
                &TaskSpec {
                    kind: TaskKind::FileFix,
                    prompt: "arregla el html".to_string(),
                    target_file: completo.clone(),
                    ..Default::default()
                },
                &[step(
                    "read_file",
                    &format!("Contenido (300 caracteres)\nRuta: {completo}")
                )]
            ),
            "el fix sin escritura queda abierto"
        );
        // Con el archivo completo en disco, el paso truncado de detrás no deja
        // el turno abierto (la primera regla de ShouldContinueFileBuild es el
        // disco).
        let pasos = vec![
            step(
                "read_file",
                &format!("Contenido (300 caracteres)\nRuta: {completo}"),
            ),
            step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {completo}"),
            ),
            step("edit_file", "No se ejecutó"),
        ];
        assert!(
            task_done(
                &TaskSpec {
                    kind: TaskKind::FileCreate,
                    prompt: "crea un html con canvas".to_string(),
                    target_file: completo.clone(),
                    ..Default::default()
                },
                &pasos
            ),
            "el último paso truncado deja la construcción abierta"
        );
    }

    // El caso real del 04/10/2026 (sesión «Quiero que crees un html nuevo»):
    // el agente escribió croma.html y lo verificó en un turno, el turno se
    // cortó, el usuario dijo «continua» y el turno siguiente solo LEYÓ el
    // archivo (ya estaba completo) antes de dar la tarea por terminada. El
    // veto de mutación solo miraba el turno actual y vetoó un cierre legítimo
    // con «ninguna escritura terminó correctamente».

    #[test]
    fn test_history_wrote_target_file_permite_continuacion_legitima() {
        let dir = crate::tests_support::temp_dir("hist_cont");
        let path = format!("{}\\croma.html", dir);
        std::fs::write(&path, "<!DOCTYPE html><html><body>completo</body></html>").unwrap();
        let spec = TaskSpec {
            target_file: path.clone(),
            ..Default::default()
        };
        let history = vec![
            CoworkMessage {
                role: "user".to_string(),
                content: "Continua".to_string(),
                ..Default::default()
            },
            // Escritura del esqueleto en el turno anterior (write_file real).
            CoworkMessage {
                role: "tool".to_string(),
                tool_name: Some("write_file".to_string()),
                content: format!("Escrito correctamente: 3051 bytes en {path}.\nRuta: {path}"),
                ..Default::default()
            },
            // El gran parche de CSS/JS del turno anterior.
            CoworkMessage {
                role: "tool".to_string(),
                tool_name: Some("apply_patch".to_string()),
                content: format!("Parche aplicado: 1 fragmento(s) en {path}."),
                ..Default::default()
            },
            // Verificación del turno actual: solo lectura, ninguna escritura.
            CoworkMessage {
                role: "tool".to_string(),
                tool_name: Some("read_file".to_string()),
                content: format!("Contenido de {path} (1375 líneas):\n…"),
                ..Default::default()
            },
        ];
        assert!(
            history_wrote_target_file(&spec, &[], &history),
            "una continuación sobre un archivo ya escrito por la sesión debe poder cerrarse"
        );
    }

    #[test]
    fn test_history_wrote_target_file_rechaza_otros_ficheros() {
        let dir = crate::tests_support::temp_dir("hist_otro");
        let target = format!("{}\\nuevo.html", dir);
        std::fs::write(&target, "<html></html>").unwrap();
        let otro = format!("{}\\otro.html", dir);
        let spec = TaskSpec {
            target_file: target.clone(),
            ..Default::default()
        };
        let history = vec![CoworkMessage {
            role: "tool".to_string(),
            tool_name: Some("write_file".to_string()),
            content: format!("Escrito correctamente: 100 bytes en {otro}.\nRuta: {otro}"),
            ..Default::default()
        }];
        assert!(
            !history_wrote_target_file(&spec, &[], &history),
            "una escritura de OTRO fichero no autoriza cerrar la tarea del fichero nuevo"
        );
    }

    #[test]
    fn test_history_wrote_target_file_ignora_escrituras_fallidas() {
        let dir = crate::tests_support::temp_dir("hist_fallo");
        let path = format!("{}\\croma.html", dir);
        std::fs::write(&path, "<html></html>").unwrap();
        let spec = TaskSpec {
            target_file: path.clone(),
            ..Default::default()
        };
        let history = vec![CoworkMessage {
            role: "tool".to_string(),
            tool_name: Some("edit_file".to_string()),
            content: format!("Error: No se encontró old_string.\nRuta: {path}"),
            ..Default::default()
        }];
        assert!(
            !history_wrote_target_file(&spec, &[], &history),
            "un intento fallido del turno anterior no cuenta como escritura con éxito"
        );
    }

    #[test]
    fn test_history_wrote_target_file_sin_objetivo() {
        let spec = TaskSpec::default();
        let history = vec![CoworkMessage {
            role: "tool".to_string(),
            tool_name: Some("write_file".to_string()),
            content: "Escrito correctamente: 1 bytes en X.\nRuta: X".to_string(),
            ..Default::default()
        }];
        assert!(
            !history_wrote_target_file(&spec, &[], &history),
            "sin fichero objetivo no hay nada que autorizar"
        );
    }

    // TestJSLeakedIntoStyleBlock fija la detección del sondeo lab-0156 (12/10,
    // 0.1.56): el esqueleto dejó el marcador CONTINUE dentro del <style> y la
    // directiva INCOMPLETO obligaba a parchear exactamente contra ese marcador,
    // así que el setup y el teclado del laberinto vertieron el JS dentro de la
    // hoja CSS. El documento queda sintácticamente cerrado y FileLooksComplete
    // lo tragaba; aquí lo pillamos por la API del DOM (document./window./
    // addEventListener/function) fuera del <script>.
    #[test]
    fn test_js_leaked_into_style_block() {
        // Subtest Go «JS leaked inside style as in lab-0156».
        let doc = r#"<html><head><style>
  :root{ --bg:#0f1220 }
  *{box-sizing:border-box}
/* const N = 15; */
const canvas = document.getElementById('board');
const ctx = canvas.getContext('2d');
let grid = [];
</style></head><body>
<canvas id="board"></canvas>
<script>
function resize(){ draw(); }
</script>
</body></html>"#;
        assert!(
            js_leaked_into_style_block(doc),
            "lab-0156 pattern must be detected as leaked JS, got false"
        );
        // FileLooksComplete tiene que decir «no terminado» para este archivo.
        let dir = crate::tests_support::temp_dir("js_leak");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, doc).unwrap();
        assert!(
            !file_looks_complete(&p),
            "FileLooksComplete must reject JS-in-style, got true"
        );
        assert!(
            file_has_js_in_style(&p),
            "FileHasJSInStyle must flag the file, got false"
        );
        // IncompleteMutationReason tiene que dar la directiva correctiva.
        let spec = TaskSpec {
            kind: TaskKind::FileCreate,
            goal_text: "laberinto".to_string(),
            ..Default::default()
        };
        let steps = vec![AgentToolStep {
            name: "apply_patch".to_string(),
            title: "Parche".to_string(),
            content: format!("Parche aplicado: 1 fragmento(s) en index.html. Ruta: {p}"),
            ..Default::default()
        }];
        let reason = crate::salvage::incomplete_mutation_reason(&spec, &steps);
        assert!(
            !reason.is_empty(),
            "IncompleteMutationReason must guide the model, got empty"
        );

        // Subtest Go «legit CSS stays clean».
        let doc = r#"<html><head>
<style>
  body { background: #fff; }
  @media (min-width: 600px) { body { font-size: 16px; } }
  /* hoja limpia: solo reglas, sin código */
</style>
</head><body>
<div>hola</div>
<script>
function hola(){ document.querySelector('div').textContent='hola'; }
hola();
</script>
</body></html>"#;
        assert!(
            !js_leaked_into_style_block(doc),
            "legit CSS must not be flagged, got true"
        );
        let dir = crate::tests_support::temp_dir("js_clean");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, doc).unwrap();
        assert!(
            file_looks_complete(&p),
            "legit single-file HTML must stay complete, got false"
        );
    }

    // docs-0170: multi-archivo «index.html, css/estilo.css, js/menu.js + tres
    // páginas». El ancla spec.TargetFile clausaba el objetivo en css/estilo.css
    // aunque este turno escribiese y dejase abierto contacto.html: el cierre
    // honesto señalaba el CSS completo mientras el marcador CONTINUE vivía en
    // otro sitio. El resolver debe preguntar antes por el trabajo del propio
    // turno.

    #[test]
    fn test_resolve_target_file_prefers_turn_write() {
        let dir = crate::tests_support::temp_dir("resolve_turn");
        let css = format!("{}\\css", dir);
        std::fs::create_dir_all(&css).unwrap();
        let st = format!("{}\\estilo.css", css);
        std::fs::write(&st, "body{margin:0}\n").unwrap();
        let contacto = format!("{}\\contacto.html", dir);
        std::fs::write(&contacto, "<html><body><main>form</main></body></html>").unwrap();
        let steps = vec![
            AgentToolStep {
                name: NATIVE_TOOL_WRITE_FILE.to_string(),
                content: format!("Escrito correctamente: 339 bytes\nRuta: {st}"),
                ..Default::default()
            },
            AgentToolStep {
                name: NATIVE_TOOL_APPLY_PATCH.to_string(),
                content: format!("Parche aplicado: 1 fragmento\nRuta: {st}"),
                ..Default::default()
            },
            AgentToolStep {
                name: NATIVE_TOOL_WRITE_FILE.to_string(),
                content: format!("Escrito correctamente: 868 bytes\nRuta: {contacto}"),
                ..Default::default()
            },
        ];
        let spec = TaskSpec {
            target_file: st,
            ..Default::default()
        };
        assert_eq!(
            resolve_target_file(&spec, &steps),
            contacto,
            "el último fichero escrito del turno debe mandar"
        );
    }

    #[test]
    fn test_resolve_target_file_continuation_keeps_spec_target() {
        // Turno «continúa» sin escrituras: se mantiene el objetivo guardado.
        let dir = crate::tests_support::temp_dir("resolve_keep");
        let idx = format!("{}\\index.html", dir);
        std::fs::write(&idx, "<html><body>contenido real</body></html>").unwrap();
        let spec = TaskSpec {
            target_file: idx.clone(),
            ..Default::default()
        };
        assert_eq!(
            resolve_target_file(&spec, &[]),
            idx,
            "sin escrituras del turno debe mandar spec.TargetFile"
        );
    }

    // TestFileTaskDiskOpenRespectsMarker (csv2-0166, 12/10): el verificador dio
    // «Passed» sobre un grafico.html cuyo <script> era solo «// CONTINUE» — el
    // harness cerró «done» con el motor de dibujo vacío. La nueva señal
    // compartida FileTaskDiskOpen debe decir ABIERTO pese al Passed, para que
    // la rama reviewerDone ya no pueda saltarse el disco.
    #[test]
    fn test_file_task_disk_open_respects_marker() {
        let dir = crate::tests_support::temp_dir("disk_open");
        let path = format!("{}\\grafico.html", dir);

        // Abierto: etiquetas cerradas pero el script sigue colgado del
        // marcador.
        std::fs::write(
            &path,
            "<!DOCTYPE html>\n<html><head><style>.a{}</style></head><body><canvas></canvas>\n<script>\n// CONTINUE\n</script>\n</body></html>\n",
        )
        .unwrap();
        let spec = TaskSpec {
            goal_mode: true,
            goal_text: "gráfico de barras en canvas".to_string(),
            ..Default::default()
        };
        let steps = vec![step(
            "write_file",
            &format!("Escrito correctamente: 200 bytes en {path}\nRuta: {path}"),
        )];
        assert!(
            file_task_disk_open(&spec, &steps),
            "con marcador CONTINUE el disco está abierto, no puede cerrar «done»"
        );

        // Cerrado: sin marcador, contenido completo, un solo fichero pedido.
        std::fs::write(
            &path,
            "<!DOCTYPE html>\n<html><head><style>.a{}</style></head><body><canvas></canvas>\n<script>\nfor(const b of bars){draw(b)}\n</script>\n</body></html>\n",
        )
        .unwrap();
        assert!(
            !file_task_disk_open(&spec, &steps),
            "con el archivo completo no hay que empujar: el Passed puede cerrarse"
        );

        // Abierto: hermanos del encargo sin escribir (mismo defecto, otra
        // huella).
        let index = format!("{}\\index.html", dir);
        std::fs::write(
            &index,
            "<!DOCTYPE html><html><head><title>P</title></head><body><p>contenido de la pagina suficiente para el umbral</p></body></html>",
        )
        .unwrap();
        let spec2 = TaskSpec {
            goal_mode: true,
            goal_text: "crea index.html y catalogo.html".to_string(),
            ..Default::default()
        };
        let steps_index = vec![step(
            "write_file",
            &format!("Escrito correctamente: 21 bytes en {index}\nRuta: {index}"),
        )];
        assert!(
            file_task_disk_open(&spec2, &steps_index),
            "catalogo.html faltando deja el disco abierto"
        );
        let catalogo = format!("{}\\catalogo.html", dir);
        std::fs::write(
            &catalogo,
            "<!DOCTYPE html><html><head><title>P</title></head><body><p>contenido de la pagina suficiente para el umbral</p></body></html>",
        )
        .unwrap();
        assert!(
            !file_task_disk_open(&spec2, &steps_index),
            "con los dos escritos, silencio"
        );

        // Abierto: cable muerto (manejador que llama función inexistente).
        let wired = format!("{}\\boton.html", dir);
        std::fs::write(
            &wired,
            "<html><body><button onclick=\"salvar()\">ok</button><script>function guarda(){}</script></body></html>\n",
        )
        .unwrap();
        let steps_wired = vec![step(
            "write_file",
            &format!("Escrito correctamente: 84 bytes en {wired}\nRuta: {wired}"),
        )];
        assert!(
            file_task_disk_open(
                &TaskSpec {
                    goal_mode: true,
                    ..Default::default()
                },
                &steps_wired
            ),
            "el onclick con función muerta deja el disco abierto"
        );
    }
    // — chat_result_units_test.go —

    const COMPLETO_HTML: &str = "<!DOCTYPE html><html><head><style>body{margin:0}</style></head><body><main>Portada con contenido suficiente.</main><script>console.log(1)</script></body></html>";

    #[test]
    fn test_esqueleto_y_estilo_vacio() {
        let dir = crate::tests_support::temp_dir("done_skel");
        let lleno = format!("{}\\lleno.html", dir);
        let oseo = format!("{}\\oseo.html", dir);
        std::fs::write(&lleno, COMPLETO_HTML).unwrap();
        std::fs::write(
            &oseo,
            "<!DOCTYPE html><html><head><style></style></head><body><main>x</main></body></html>",
        )
        .unwrap();
        assert!(!file_looks_skeleton(&lleno));
        assert!(file_looks_skeleton(&oseo));
        assert!(!file_looks_skeleton(&format!("{}\\inexistente.html", dir)));
        assert!(!file_has_empty_inline_style(&lleno));
        assert!(file_has_empty_inline_style(&oseo));
        assert!(text_looks_skeleton("<style></style><script></script>"));
    }

    #[test]
    fn test_close_evidence_missing() {
        // Sin execution_expected nada pesa.
        let (missing, _) = close_evidence_missing(&TaskSpec::default(), &[]);
        assert!(!missing);
        // Con demanda y cero ejecuciones: falta.
        let spec = TaskSpec {
            execution_expected: true,
            ..Default::default()
        };
        let (missing, why) = close_evidence_missing(&spec, &[]);
        assert!(missing && why.contains("no ejecutó nada"), "{why}");
        // Ejecución con salida: suficiente.
        let ok = vec![crate::types::AgentToolStep {
            name: crate::natives::NATIVE_TOOL_RUN_POWERSHELL.to_string(),
            content: "3 pruebas OK".to_string(),
            ..Default::default()
        }];
        let (missing, _) = close_evidence_missing(&spec, &ok);
        assert!(!missing);
        // Un fallo ejecutando no demuestra nada.
        let fail = vec![crate::types::AgentToolStep {
            name: crate::natives::NATIVE_TOOL_RUN_POWERSHELL.to_string(),
            content: "Error: no existe".to_string(),
            ..Default::default()
        }];
        let (missing, _) = close_evidence_missing(&spec, &fail);
        assert!(missing);
        // Las ediciones no cuentan como ejecución.
        let (missing, _) = close_evidence_missing(
            &spec,
            &[crate::types::AgentToolStep {
                name: crate::natives::NATIVE_TOOL_WRITE_FILE.to_string(),
                content: "escrito".to_string(),
                ..Default::default()
            }],
        );
        assert!(missing);
    }

    #[test]
    fn test_honest_stop_message_tres_ramas() {
        let dir = crate::tests_support::temp_dir("done_honest");
        // Rama 1: tarea de archivo con el objetivo COMPLETO en disco.
        let completo = format!("{}\\index.html", dir);
        std::fs::write(&completo, COMPLETO_HTML).unwrap();
        let msg = honest_stop_message(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: completo.clone(),
                ..Default::default()
            },
            &[],
            "El modelo paró.",
        );
        assert!(msg.starts_with("No se terminó."), "{msg}");
        assert!(msg.contains("Archivo en disco:"));
        assert!(msg.contains("El modelo paró."));
        assert!(msg.ends_with("Revisa Acciones."));
        // Rama 2: objetivo EXISTENTE pero ABIERTO (sin </html>).
        let abierto = format!("{}\\abierto.html", dir);
        std::fs::write(&abierto, "<!DOCTYPE html><html><main>aquí").unwrap();
        let msg = honest_stop_message(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: abierto.clone(),
                ..Default::default()
            },
            &[],
            "",
        );
        assert!(msg.contains("El archivo sigue incompleto en:"), "{msg}");
        assert!(msg.contains(&abierto));
        // Rama sin objetivo en disco.
        let msg = honest_stop_message(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: format!("{}\no-esta.html", dir),
                ..Default::default()
            },
            &[],
            "",
        );
        assert!(
            msg.contains("No quedó el archivo pedido en la carpeta."),
            "{msg}"
        );
        // Rama 3: tarea sin archivo.
        let msg = honest_stop_message(
            &TaskSpec {
                kind: crate::types::TaskKind::None,
                ..Default::default()
            },
            &[],
            "Sin más.",
        );
        assert!(msg.contains("No pude terminar la tarea."));
        assert!(msg.contains("Sin más."));
    }

    // — sigue_construccion_units_test.go —

    #[test]
    fn test_file_looks_skeleton_sin_ruta() {
        assert!(!file_looks_skeleton(""));
        assert!(!file_looks_skeleton("   "));
        let dir = crate::tests_support::temp_dir("done_skel2");
        assert!(!file_looks_skeleton(&format!("{}\no-esta.html", dir)));
        let sepia = format!("{}\\sepia.html", dir);
        std::fs::write(
            &sepia,
            "<html><head><style></style></head><body><p>uno</p></body></html>",
        )
        .unwrap();
        assert!(
            file_looks_skeleton(&sepia),
            "la hoja de estilos en blanco es esqueleto"
        );
        let llena = format!("{}\\llena.html", dir);
        std::fs::write(&llena, "<html><head><style>h1{color:red}</style></head><body><p>uno</p><script>const n=1;</script></body></html>").unwrap();
        assert!(
            !file_looks_skeleton(&llena),
            "los bloques poblados cierran el esqueleto"
        );
    }

    // — json_narracion_units_test.go —

    #[test]
    fn test_resolve_target_file_caminos_de_disco() {
        let dir = crate::tests_support::temp_dir("done_resolve");
        let a = format!("{}\\a.html", dir);
        let b = format!("{}\\b.html", dir);
        std::fs::write(&a, "<html><body>aa</body></html>").unwrap();
        std::fs::write(&b, "<html><body>bb</body></html>").unwrap();

        // Camino 1: la escritura fresca del turno manda sobre el spec.
        let frescas = vec![
            crate::types::AgentToolStep {
                name: "write_file".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {a}"),
                ..Default::default()
            },
            crate::types::AgentToolStep {
                name: "write_file".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {b}"),
                ..Default::default()
            },
        ];
        assert_eq!(
            resolve_target_file(
                &TaskSpec {
                    target_file: a.clone(),
                    ..Default::default()
                },
                &frescas
            ),
            b
        );
        // Camino 2: sin escrituras del turno, el objetivo guardado.
        assert_eq!(
            resolve_target_file(
                &TaskSpec {
                    target_file: a.clone(),
                    ..Default::default()
                },
                &[]
            ),
            a
        );
        // Camino 3: la escritura del turno apunta a un fichero borrado.
        let borrado = format!("{}\\borrado.html", dir);
        let basurero = vec![
            crate::types::AgentToolStep {
                name: "write_file".to_string(),
                content: format!("Archivo escrito correctamente.\nRuta: {borrado}"),
                ..Default::default()
            },
            crate::types::AgentToolStep {
                name: "read_file".to_string(),
                content: format!("Contenido completo de {b} (2 líneas)"),

                ..Default::default()
            },
        ];
        assert_eq!(resolve_target_file(&TaskSpec::default(), &basurero), b);
        // Camino 4: la carpeta objetivo con un encargo de HTML da su índice.
        let nido = crate::tests_support::temp_dir("done_nido");
        std::fs::write(
            format!("{}\\otro.html", nido),
            "<html><body>x</body></html>",
        )
        .unwrap();
        std::fs::write(
            format!("{}\\index.html", nido),
            "<html><body>x</body></html>",
        )
        .unwrap();
        let spec_nido = TaskSpec {
            prompt: "crea una página html con orbe".to_string(),
            target_dir: nido.clone(),
            ..Default::default()
        };
        assert_eq!(
            resolve_target_file(&spec_nido, &[]),
            format!("{}\\index.html", nido)
        );
        assert_eq!(
            resolve_target_file(
                &TaskSpec {
                    prompt: "resume el texto".to_string(),
                    target_dir: nido.clone(),
                    ..Default::default()
                },
                &[]
            ),
            ""
        );
        assert_eq!(resolve_target_file(&TaskSpec::default(), &[]), "");
        assert_eq!(
            resolve_target_file(
                &TaskSpec {
                    target_dir: nido.clone(),
                    create_hint: "orbe en html".to_string(),
                    ..Default::default()
                },
                &[]
            ),
            format!("{}\\index.html", nido)
        );
    }
    // — descartes_y_cables_units_test.go —

    #[test]
    fn test_history_wrote_target_file_descarta_no_mutantes() {
        let dir = crate::tests_support::temp_dir("done_histwrote");
        let p = format!("{}\\index.html", dir);
        std::fs::write(&p, "<html><head><style>body{margin:0}</style></head><body><p>uno dos tres cuatro cinco seis</p><script>const n=1;</script></body></html>").unwrap();
        let spec = TaskSpec {
            kind: crate::types::TaskKind::FileCreate,
            target_file: p.clone(),
            ..Default::default()
        };
        let exito = format!("Archivo escrito correctamente.\nRuta: {p}");
        let msg = |role: &str, content: &str, tool: &str| crate::types_chat::CoworkMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_name: if tool.is_empty() {
                None
            } else {
                Some(tool.to_string())
            },
            ..Default::default()
        };
        let solo_lecturas = vec![msg(
            "tool",
            "Contenido (20 caracteres)\nRuta: ",
            crate::natives::NATIVE_TOOL_READ_FILE,
        )];
        let mut solo_lecturas = solo_lecturas;
        solo_lecturas[0].content = format!("Contenido (20 caracteres)\nRuta: {p}");
        assert!(!history_wrote_target_file(&spec, &[], &solo_lecturas));
        let mixto = vec![
            msg(
                "tool",
                &format!("Contenido (20 caracteres)\nRuta: {p}"),
                crate::natives::NATIVE_TOOL_READ_FILE,
            ),
            msg("tool", &exito, crate::natives::NATIVE_TOOL_WRITE_FILE),
        ];
        assert!(history_wrote_target_file(&spec, &[], &mixto));
        assert!(history_wrote_target_file(
            &spec,
            &[],
            &[msg("tool", &exito, "fs_write")]
        ));
        assert!(!history_wrote_target_file(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                ..Default::default()
            },
            &[],
            &mixto
        ));
    }
    // — spec_rutas_units_test.go —

    #[test]
    fn test_last_file_path_from_steps_rutas() {
        let dir = crate::tests_support::temp_dir("done_lastruta");
        let a = format!("{}\\a.html", dir);
        let b = format!("{}\\b.html", dir);
        std::fs::write(&a, "<html><body>aa</body></html>").unwrap();
        std::fs::write(&b, "<html><body>bb</body></html>").unwrap();
        let mk = |name: &str, content: &str| crate::types::AgentToolStep {
            name: name.to_string(),
            title: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        assert_eq!(
            last_file_path_from_steps(&[mk("run_powershell", "3 pruebas OK")]),
            ""
        );
        assert_eq!(
            last_file_path_from_steps(&[mk(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {a}")
            )]),
            a
        );
        assert_eq!(
            last_file_path_from_steps(&[mk("read_file", &format!("Contenido de {b}"))]),
            b
        );
        let mixto = vec![mk(
            "write_file",
            &format!("Contenido de {}\\no-existe.html\nRuta: {a}", dir),
        )];
        assert_eq!(last_file_path_from_steps(&mixto), a);
        assert_eq!(
            last_file_path_from_steps(&[mk("write_file", "Archivo escrito correctamente.")]),
            ""
        );
        assert_eq!(
            last_file_path_from_steps(&[
                mk(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {a}")
                ),
                mk("edit_file", &format!("Parche aplicado.\nRuta: {b}")),
            ]),
            b
        );
    }
    // — puertas_disco_units_test.go —

    #[test]
    fn test_file_task_disk_open_tres_puertas() {
        let dir = crate::tests_support::temp_dir("done_puertas");
        assert!(!file_task_disk_open(&TaskSpec::default(), &[]));
        let muerto = format!("{}\\muerto.html", dir);
        std::fs::write(
            &muerto,
            "<html><body><p>uno</p><script>const a=[1,2;</script></body></html>",
        )
        .unwrap();
        assert!(file_task_disk_open(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: muerto.clone(),
                ..Default::default()
            },
            &[]
        ));
        let inerte = format!("{}\\inerte.html", dir);
        std::fs::write(&inerte, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');let n=0;window.addEventListener('click',function(){n=n+1;});</script></body></html>").unwrap();
        assert!(file_task_disk_open(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: inerte.clone(),
                goal_text: "orbe con partículas".to_string(),
                ..Default::default()
            },
            &[]
        ));
        let vivo = format!("{}\\vivo.html", dir);
        std::fs::write(&vivo, "<html><body><canvas id=\"c\"></canvas><script>const ctx=document.getElementById('c').getContext('2d');let n=0;function pinta(){ctx.fillRect(0,0,n,n);requestAnimationFrame(pinta);}window.addEventListener('click',function(){n=n+1;});pinta();</script></body></html>").unwrap();
        assert!(!file_task_disk_open(
            &TaskSpec {
                kind: crate::types::TaskKind::FileCreate,
                target_file: vivo.clone(),
                goal_text: "orbe con partículas".to_string(),
                ..Default::default()
            },
            &[]
        ));
    }
    // — restos_guardas_units_test.go —

    #[test]
    fn test_execution_step_succeeded_vacuo() {
        let mk = |content: &str| AgentToolStep {
            name: crate::natives::NATIVE_TOOL_RUN_POWERSHELL.to_string(),
            content: content.to_string(),
            ..Default::default()
        };
        assert!(!execution_step_succeeded(&mk("")));
        assert!(!execution_step_succeeded(&mk("   ")));
        assert!(execution_step_succeeded(&mk("Salida:\n3")));
        for c in [
            "Error: 1",
            "Salida (con error):\nnada",
            "sin salida",
            "tiempo límite alcanzado",
            "generación detenida",
        ] {
            assert!(
                !execution_step_succeeded(&mk(c)),
                "{c:?} debe fallar la puerta"
            );
        }
    }
}
