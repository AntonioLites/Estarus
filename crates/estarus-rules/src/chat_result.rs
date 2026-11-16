//! Espejo 1:1 de `internal/estaruscore/rules/chat_result.go`.

use crate::chat_spacing::repair_assistant_spacing;
use crate::partial::text_has_continue_marker;

/// Resultáu d'un turnu: conteníu visible + razonamientu + usu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatResult {
    pub content: String,
    pub reasoning: String,
    /// usu reportáu pol motor (bloque usage del wire) cuando esiste; 0 = non
    /// reportáu y el caller estima. Los graba SOLO el despachador (P0-1:
    /// antes wire y despachador grababen cada unu y la contabilidad salía
    /// duplicada).
    pub prompt_tokens: i32,
    pub completion_tokens: i32,
}

const THINK_OPEN: &[&str] = &[
    "<think>",
    "<thinking>",
    "<redacted_thinking>",
    "<reasoning>",
];
const THINK_CLOSE: &[&str] = &[
    "</think>",
    "</thinking>",
    "</redacted_thinking>",
    "</reasoning>",
];

#[allow(dead_code)] // paridad: usada por variantes del Go
fn contains_ignore_case(hay: &str, needle: &str) -> bool {
    let h = hay.to_lowercase();
    let n = needle.to_lowercase();
    h.contains(&n)
}

fn remove_ignore_case(mut s: String, needle: &str) -> String {
    let nl = needle.to_lowercase();
    loop {
        let lower = s.to_lowercase();
        match lower.find(&nl) {
            Some(i) => {
                s = format!("{}{}", &s[..i], &s[i + needle.len()..]);
            }
            None => break,
        }
    }
    s
}

pub fn strip_think_tags(s: &str) -> String {
    let mut s = s.to_string();
    for t in THINK_OPEN.iter().chain(THINK_CLOSE.iter()) {
        s = remove_ignore_case(s, t);
    }
    s.trim().to_string()
}

/// Atopa toles marques «Response:» / «Respuesta:» / «Final answer:» /
/// «Final respuesta:» al principiu de cada llinia (equivalente a
/// `(?im)^(?:Response|Respuesta|Final(?:\s+answer)?|Final\s+respuesta)\s*:\s*`).
/// Devuelve rangos [start,end) en caracteres.
fn find_response_marks(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for line in text.split('\n') {
        let pos = 0usize; // desplazamientu de caractere dientro de la llinia
        let lower = line.to_lowercase();
        let lchars: Vec<char> = lower.chars().collect();
        let lc: String = lchars.iter().collect();
        for prefix in [
            "final respuesta",
            "final answer",
            "respuesta",
            "response",
            "final",
        ] {
            if lc.starts_with(prefix) {
                let mut i = prefix.chars().count();
                let chars: Vec<char> = line.chars().collect();
                while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                    i += 1;
                }
                if i < chars.len() && chars[i] == ':' {
                    i += 1;
                    while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                        i += 1;
                    }
                    out.push((offset, offset + i));
                    break;
                }
            }
        }
        let _ = pos;
        offset += line.chars().count() + 1;
    }
    out
}

/// `^(?:(?:NC|CW|Q)\d+:\s*)+` — cabeceres internes que'l modelu filtró al
/// testu visible. Solo al principiu, pa que una frase llexítima con «NC1» en
/// mediu non se deforme.
fn strip_internal_tag_prefix(text: &str) -> String {
    let mut rest = text.to_string();
    loop {
        let t = rest.trim_start();
        let mut consumed = 0usize;
        let mut matched = false;
        for pre in ["NC", "CW", "Q"] {
            if let Some(r) = t.strip_prefix(pre) {
                let digits_len = r.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits_len > 0 {
                    let after = &r[digits_len..];
                    if let Some(after2) = after.strip_prefix(':') {
                        let ws = after2.chars().take_while(|c| c.is_whitespace()).count();
                        consumed = pre.chars().count() + digits_len + 1 + ws;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            break;
        }
        let chars: Vec<char> = rest.chars().collect();
        let lead_ws = rest.chars().take_while(|c| c.is_whitespace()).count();
        let total = lead_ws + consumed;
        rest = chars[total.min(chars.len())..].iter().collect();
    }
    rest
}

pub fn finalize_assistant_text(content: &str, reasoning: &str) -> ChatResult {
    let mut content = content.trim().to_string();
    let mut reasoning = reasoning.trim().to_string();

    if content.is_empty() && !reasoning.is_empty() {
        // Dellos modelos de pensamientu enllenen namás reasoning_content.
        let split = split_thinking_from_answer(&reasoning);
        if !split.content.is_empty() || !split.reasoning.is_empty() {
            return ChatResult {
                content: repair_assistant_spacing(&strip_think_tags(&split.content)),
                reasoning: strip_think_tags(&split.reasoning),
                prompt_tokens: 0,
                completion_tokens: 0,
            };
        }
        return ChatResult {
            content: repair_assistant_spacing(&strip_think_tags(&reasoning)),
            reasoning: String::new(),
            prompt_tokens: 0,
            completion_tokens: 0,
        };
    }

    let split = split_thinking_from_answer(&content);
    if !split.reasoning.is_empty() {
        if !reasoning.is_empty() {
            reasoning = format!("{reasoning}\n\n{}", split.reasoning)
                .trim()
                .to_string();
        } else {
            reasoning = split.reasoning.clone();
        }
        content = split.content.clone();
    }
    ChatResult {
        content: repair_assistant_spacing(&strip_think_tags(&content)),
        reasoning: strip_think_tags(&reasoning),
        prompt_tokens: 0,
        completion_tokens: 0,
    }
}

fn first_index_ignore_case(hay: &str, needles: &[&str]) -> Option<(usize, usize)> {
    let lower = hay.to_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for n in needles {
        let nl = n.to_lowercase();
        if let Some(i) = lower.find(&nl) {
            // Índices en CARACTERES: los callers parten con slices de char
            // (el byte index del lower descolaría tras una tilde).
            let start = lower[..i].chars().count();
            let cand = (start, start + nl.chars().count());
            // la primer coincidencia nel testu orixinal manda
            if best.is_none() || cand.0 < best.unwrap().0 {
                best = Some(cand);
            }
        }
    }
    best
}

pub fn split_thinking_from_answer(raw: &str) -> ChatResult {
    let raw = raw.trim().to_string();
    if raw.is_empty() {
        return ChatResult::default();
    }

    // Bloques <thinking>…</thinking> (Qwen / simigantes). La etiqueta
    // d'apertura puede faltar.
    if let Some((_, end)) = first_index_ignore_case(&raw, THINK_OPEN) {
        let chars: Vec<char> = raw.chars().collect();
        let after: String = chars[end..].iter().collect();
        if let Some((cstart, cend)) = first_index_ignore_case(&after, THINK_CLOSE) {
            let thinking = strip_think_tags(after[..cstart].trim());
            let answer = strip_think_tags(after[cend..].trim());
            if !answer.is_empty() {
                return ChatResult {
                    content: clean_quoted_answer(&answer),
                    reasoning: thinking,
                    ..Default::default()
                };
            }
            if !thinking.is_empty() {
                return ChatResult {
                    content: String::new(),
                    reasoning: thinking,
                    ..Default::default()
                };
            }
        } else {
            let thinking = strip_think_tags(after.trim());
            if !thinking.is_empty() {
                return ChatResult {
                    content: String::new(),
                    reasoning: thinking,
                    ..Default::default()
                };
            }
        }
    }

    if let Some((cstart, cend)) = first_index_ignore_case(&raw, THINK_CLOSE) {
        let chars: Vec<char> = raw.chars().collect();
        let thinking = strip_think_tags(chars[..cstart].iter().collect::<String>().trim());
        let answer = strip_think_tags(chars[cend..].iter().collect::<String>().trim());
        if !answer.is_empty() {
            return ChatResult {
                content: clean_quoted_answer(&answer),
                reasoning: thinking,
                ..Default::default()
            };
        }
        if !thinking.is_empty() {
            return ChatResult {
                content: String::new(),
                reasoning: thinking,
                ..Default::default()
            };
        }
    }

    // Marques explícites «Response:» / «Respuesta:».
    let marks = find_response_marks(&raw);
    if !marks.is_empty() {
        // Prefier la última marca pa que'l testu de planificación quede en
        // thinking.
        let (start, end) = *marks.last().unwrap();
        let chars: Vec<char> = raw.chars().collect();
        let thinking: String = chars[..start].iter().collect();
        let thinking = thinking.trim().to_string();
        let answer_src: String = chars[end..].iter().collect();
        let answer = clean_quoted_answer(answer_src.trim());
        if !answer.is_empty() && !thinking.is_empty() {
            return ChatResult {
                content: answer,
                reasoning: thinking,
                ..Default::default()
            };
        }
    }

    // Contractu conservador (estilu ZCode): ensin marca explícita, tola salida
    // ye la respuesta visible. El razonamientu vien solo de bloques explícitos.
    ChatResult {
        content: strip_think_tags(&raw),
        ..Default::default()
    }
}

pub fn looks_like_spanish_user_facing(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('¿') || trimmed.contains('¡') {
        return true;
    }
    let lower = format!(" {} ", trimmed.to_lowercase());
    if lower.trim().starts_with("soy ") {
        return true;
    }
    let mut es = 0;
    for word in [
        " el ", " la ", " de ", " que ", " con ", " una ", " por ", " para ", " como ", " en ",
    ] {
        es += lower.matches(word).count();
    }
    es >= 2
}

pub fn strip_echoed_assistant(text: &str, previous: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let text = text.trim().to_string();
    let previous = previous.replace("\r\n", "\n");
    let previous = previous.trim().to_string();
    if text.is_empty() || previous.is_empty() {
        return text;
    }
    if text == previous {
        return text;
    }
    if let Some(rest) = text.strip_prefix(&previous) {
        let rest = rest.trim().to_string();
        if !rest.is_empty() {
            return rest;
        }
    }
    let prev_chars: Vec<char> = previous.chars().collect();
    if prev_chars.len() >= 48 {
        let prefix: String = prev_chars[..48].iter().collect();
        if let Some(after) = text.strip_prefix(&prefix) {
            if let Some(idx) = after.find("\n\n") {
                if idx > 0 && idx < 800 {
                    let rest = after[idx + 2..].trim().to_string();
                    if !rest.is_empty() && !rest.starts_with(&prefix) {
                        return rest;
                    }
                }
            }
        }
    }
    text
}

pub fn clean_quoted_answer(answer: &str) -> String {
    let mut answer = answer.trim().to_string();
    let chars: Vec<char> = answer.chars().collect();
    if chars.len() >= 2
        && ((chars[0] == '"' && *chars.last().unwrap() == '"')
            || (chars[0] == '\'' && *chars.last().unwrap() == '\''))
    {
        answer = chars[1..chars.len() - 1]
            .iter()
            .collect::<String>()
            .trim()
            .to_string();
    }
    // Quítase la llinia «Response: …» duplicada si'l modelu la ecosó dos vegaes.
    let marks = find_response_marks(&answer);
    if let Some((0, end)) = marks.first() {
        let chars: Vec<char> = answer.chars().collect();
        let rest: String = chars[*end..].iter().collect();
        answer = clean_quoted_answer(rest.trim());
    }
    answer.trim().to_string()
}

pub fn take_user_recap(text: &str) -> String {
    let text = text.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    let lower = text.to_lowercase();
    if looks_like_asks_to_continue(&text) {
        return text;
    }
    let mut idx: i64 = -1;
    for mark in ["listo.", "hecho."] {
        if let Some(i) = lower.rfind(mark) {
            let i = i as i64;
            if i > idx {
                idx = i;
            }
        }
    }
    if let Some(i) = lower.rfind("he creado") {
        let i = i as i64;
        let rest = lower[i as usize + "he creado".len()..].trim().to_string();
        let rest_all = lower[i as usize..].trim().to_string();
        let _ = rest;
        if !rest_all.contains("ningún")
            && !rest_all.contains("ningun")
            && !rest_all.starts_with("he creado no")
            && i > idx
        {
            idx = i;
        }
    }
    if idx > 0 {
        let chars: Vec<char> = text.chars().collect();
        return chars[idx as usize..]
            .iter()
            .collect::<String>()
            .trim()
            .to_string();
    }
    text
}

pub fn dedupe_repeated_recap(text: &str) -> String {
    let text = text.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    let lower = text.to_lowercase();
    let mut first = lower.find("listo.");
    let mut last = lower.rfind("listo.");
    if first.is_none() {
        first = lower.find("hecho.");
        last = lower.rfind("hecho.");
    }
    if let (Some(f), Some(l)) = (first, last) {
        if l > f {
            let fc: Vec<char> = text.chars().collect();
            let a: String = fc[f..l].iter().collect();
            let b: String = fc[l..].iter().collect();
            if recaps_overlap(a.trim(), b.trim()) {
                return b.trim().to_string();
            }
        }
    }
    text
}

pub fn repetition_run_start(text: &str) -> i64 {
    let runes: Vec<char> = text.chars().collect();
    if runes.len() < 24 {
        return -1;
    }
    for period in 1..=128usize {
        let mut cycles = 8usize;
        if period <= 4 {
            cycles = 12;
        }
        // Ciclos llargos (1..90 na letanía «(1,1)/(1,-1)…» del 11/10): el
        // períodu puede superar los 32 runes, asina que pídense menos vueltes
        // pa que'l fusible de seguridá en streaming non tarde mil runes en
        // disparase.
        if period > 32 {
            cycles = 6;
        }
        let span = period * cycles;
        if runes.len() < span {
            continue;
        }
        let mut start = runes.len() - span;
        let mut repeated = true;
        for i in (start + period)..runes.len() {
            if runes[i] != runes[i - period] {
                repeated = false;
                break;
            }
        }
        if !repeated {
            continue;
        }
        while start > 0
            && start - 1 + period < runes.len()
            && runes[start - 1] == runes[start - 1 + period]
        {
            start -= 1;
        }
        return start as i64;
    }
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut seen: Vec<(String, usize)> = Vec::new();
    let mut rune_offset = 0usize;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.chars().count() >= 12 {
            let cnt = match seen.iter_mut().find(|(s, _)| s == trimmed) {
                Some(entry) => {
                    entry.1 += 1;
                    entry.1
                }
                None => {
                    seen.push((trimmed.to_string(), 1));
                    1
                }
            };
            if cnt >= 4 {
                return rune_offset as i64;
            }
        }
        rune_offset += line.chars().count() + 1;
    }
    -1
}

pub fn looks_like_repetition_runaway(text: &str) -> bool {
    repetition_run_start(text) >= 0
}

/// Filtro del tornáu: si'l testu remata nuna ristra repetitiva, devuelve la
/// parte sana que sobrevive (baleira si'l testu enteru yera letanía — la del
/// 11/10, «(1,1)/(1,-1)…» ×90, que llegaba a la pantalla como respuesta final
/// y cerraba'l turnu «done»). Lo contrario al testu devuélvese intactu.
pub fn strip_degenerate_loop(text: &str) -> String {
    if !looks_like_repetition_runaway(text) {
        return text.trim().to_string();
    }
    let (stripped, _) = strip_repetition_tail(text);
    stripped.trim().to_string()
}

pub fn strip_repetition_tail(text: &str) -> (String, bool) {
    let start = repetition_run_start(text);
    if start < 0 {
        return (text.trim().to_string(), false);
    }
    let runes: Vec<char> = text.chars().collect();
    let mut start = start as usize;
    if start > runes.len() {
        start = runes.len();
    }
    (
        runes[..start].iter().collect::<String>().trim().to_string(),
        true,
    )
}

pub fn sanitize_user_facing_assistant_text(text: &str) -> String {
    let mut text = strip_think_tags(text).trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    text = strip_internal_tag_prefix(&text).trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    let (t, _repeated) = strip_repetition_tail(&text);
    text = t;
    if text.is_empty() {
        return String::new();
    }
    // El tail duplicáu quítase; el testu restante nunca se blanquea.
    const MAX_VISIBLE_RUNES: usize = 6000;
    let runes: Vec<char> = text.chars().collect();
    if runes.len() > MAX_VISIBLE_RUNES {
        let cut: String = runes[..MAX_VISIBLE_RUNES].iter().collect();
        text = format!("{}…", cut.trim());
    }
    text
}

pub fn recaps_overlap(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b || a.contains(b) || b.contains(a) {
        return true;
    }
    const PREFIX_LEN: usize = 48;
    let ar: Vec<char> = a.chars().collect();
    let br: Vec<char> = b.chars().collect();
    if ar.len() < PREFIX_LEN || br.len() < PREFIX_LEN {
        return false;
    }
    ar[..PREFIX_LEN] == br[..PREFIX_LEN]
}

pub fn looks_like_done_recap(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.contains("ningún archivo")
        || lower.contains("ningun archivo")
        || lower.contains("no he creado")
        || looks_like_asks_to_continue(text)
    {
        return false;
    }
    lower.starts_with("listo")
        || lower.starts_with("hecho")
        || lower.starts_with("he creado")
        || lower.starts_with("he editado")
        || lower.starts_with("he escrito")
}

pub fn looks_like_harness_leak(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("la tarea con herramientas ya terminó")
        || lower.contains("the task with tools")
        || lower.contains("regla 12")
        || lower.contains("regla 9")
        || text_has_continue_marker(text)
        || lower.contains("max_tokens")
        || (lower.contains("prohibido narrar") && lower.contains("resumen"))
}

pub fn looks_like_asks_to_continue(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "dime 'adelante'",
        "dime “adelante”",
        "dime \"adelante\"",
        "dime adelante",
        "dime «adelante»",
        "dime 'continúa'",
        "dime 'continua'",
        "dime \"continúa\"",
        "dime \"continua\"",
        "dime continúa",
        "dime continua",
        "dime que continúe",
        "dime que continue",
        "dime que siga",
        "dime que sigas",
        "dime «continúa»",
        "dime que sí",
        "dime que si",
        "confírmame",
        "confirmame",
        "estoy listo para generar",
        "estoy listo para crear",
        "lo creo ahora mismo",
        "¿sigo?",
        "quieres que lo cree",
        "shall i proceed",
        "say the word",
        "si quieres que continúe",
        "si quieres que continue",
        "dime y lo escribo",
    ];
    if markers.iter().any(|m| lower.contains(m)) {
        return true;
    }
    looks_like_asks_for_tool_output(&lower)
}

/// Diz si'l testu paez un resume/zarru final del turnu de trabayu (recap del
/// usuariu ZCode), y NON una narración intermediaria a mitá del fluxu.
/// Heurísticu conservador: prefiere devolver `false` (pidir resume) sobre
/// `true` con duldes.
pub fn looks_like_final_summary(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "listo",
        "hecho",
        "he hecho",
        "he creado",
        "he escrito",
        "he terminado",
        "terminado",
        "completado",
        "resumen",
        "cambios aplicados",
        "en resumen",
        "resultado:",
        "nota:",
        "para abrirlo",
        "aquí va el resumen",
        "he aplicado",
        "se creó",
        "se completó",
        "la tarea est listo",
        "todo listo",
        "lista",
        "he dejado",
        "he generado",
    ];
    if markers.iter().any(|m| lower.contains(m)) {
        return true;
    }
    // Un zarru final suele tener estructura de llista/bullets y NON ser una
    // sola frase curta de progresu.
    if lower.contains("\n-") || lower.contains("\n*") || text.contains("\r\n-") {
        return true;
    }
    false
}

pub fn looks_like_asks_for_tool_output(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "salida de lectura",
        "necesito la salida",
        "necesito el conteníu",
        "pégame el",
        "pegame el",
        "pásame l'archivu",
        "pasame l'archivu",
        "pégame el conteníu",
        "pegame el conteníu",
        "el output de",
        "nun tengo'l conteníu",
        "non puedo lleer",
        "lléilu tú y pégamelu",
        "read output",
        "paste the file",
        "send me the contents",
        "contenidu de llectura",
        "necesito que me pases",
        "pega equí",
        "pega aqui",
        "pega'l html",
        "pásame'l html",
        "pasame'l html",
        "fai una d'estes",
        "faigh una d'estes",
        "te genero un",
        "te genero el",
        "non puedo «arreglalu» inventando",
        "non puedo arreglalu inventando",
    ];
    markers.iter().any(|m| lower.contains(m))
}

pub fn looks_like_short_spoken_comment(text: &str) -> bool {
    let t = strip_think_tags(text).trim().to_string();
    if t.is_empty()
        || looks_like_harness_leak(&t)
        || looks_like_english_tool_narration(&t)
        || looks_like_raw_tool_payload(&t)
    {
        return false;
    }
    let n = t.chars().count();
    if !(8..=220).contains(&n) {
        return false;
    }
    if t.matches('\n').count() > 2 {
        return false;
    }
    let lower = t.to_lowercase();
    if lower.contains("excelente proyeutu") || lower.contains("estou llistu pa") {
        return false;
    }
    for prefix in ["voy a ", "sigo ", "agora ", "empiezo ", "continuo "] {
        if lower.starts_with(prefix) {
            return true;
        }
    }
    looks_like_spanish_user_facing(&t) && !looks_like_done_recap(&t) && n <= 160
}

pub fn looks_like_intent_to_start_work(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || looks_like_done_recap(text) {
        return false;
    }
    if looks_like_asks_to_continue(text) {
        return true;
    }
    let lower = text.to_lowercase();
    let markers = [
        "voy a crear",
        "voy a revisar",
        "voy a mirar",
        "voy a abrir",
        "voy a listar",
        "voy a generar",
        "primero reviso",
        "primero voy",
        "primero miro",
        "déjame",
        "dejame ",
        "let me start",
        "let me check",
        "let me list",
        "first, let me",
        "first let me",
        "excelente proyeutu",
        "estou llistu pa",
    ];
    markers.iter().any(|m| lower.contains(m))
}

pub fn looks_like_work_narration(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || looks_like_done_recap(text) {
        return false;
    }
    let lower = text.to_lowercase();
    let markers = [
        "oops",
        "let me ",
        "let's ",
        "i'll ",
        "i will ",
        "i need to",
        "there's only",
        "only one file",
        "voy a verificar",
        "voy a abrir",
        "voy a llamar",
        "voy a crear",
        "voy a revisar",
        "primero reviso",
        "l'archivu ta completu",
        "l'archivu ta incompletu",
        "apply_patch",
        "write_file",
        "estarus_continue",
        "<!-- continue -->",
    ];
    markers.iter().any(|m| lower.contains(m))
}

pub fn looks_like_english_tool_narration(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let markers = [
        "oops",
        "let me ",
        "let's ",
        "i'll ",
        "i will ",
        "i need to",
        "there's only",
        "only one file",
        "let's read",
    ];
    if markers.iter().any(|m| lower.contains(m)) {
        return true;
    }
    looks_primarily_english(text)
}

fn english_function_words() -> Vec<&'static str> {
    vec![
        "the", "and", "to", "of", "is", "are", "was", "were", "has", "have", "had", "been", "will",
        "would", "with", "for", "from", "this", "that", "these", "those", "your", "you", "not",
        "it", "its", "as", "at", "by", "on", "or", "an", "be", "all", "can", "now", "done",
        "created", "updated", "added", "fixed", "made", "ran", "file", "files", "ready",
        "complete", "next", "here", "what", "when", "how", "out", "up", "about", "into", "over",
        "just", "also", "working", "please", "let", "i", "we", "i've", "i'll", "i'm", "don't",
        "doesn't",
    ]
}

fn spanish_function_words() -> Vec<&'static str> {
    vec![
        "el",
        "la",
        "los",
        "las",
        "un",
        "una",
        "y",
        "o",
        "de",
        "del",
        "al",
        "que",
        "con",
        "para",
        "por",
        "sin",
        "es",
        "son",
        "fue",
        "está",
        "estan",
        "esta",
        "este",
        "estos",
        "estas",
        "he",
        "ha",
        "hemos",
        "han",
        "mi",
        "tu",
        "su",
        "lo",
        "se",
        "ya",
        "muy",
        "más",
        "mas",
        "pero",
        "como",
        "agora",
        "luego",
        "todo",
        "todos",
        "toda",
        "llistu",
        "llista",
        "archivu",
        "archivos",
        "creé",
        "creáu",
        "actualizáu",
        "añadíu",
        "añadí",
        "corregí",
        "correxíu",
        "executé",
        "sigue",
        "siguiente",
        "falta",
        "equí",
        "asina",
        "tamién",
        "tambien",
        "según",
        "ente",
        "sobre",
        "fasta",
        "dende",
        "hai",
        "puedo",
        "pues",
        "voi",
        "fechu",
        "llistáu",
        "funciona",
        "versión",
        "pruebes",
    ]
}

/// Diz si un testu del modelu ta n'inglés y por tanto debe pasar pela
/// traducción al español. Puntúa families de pallabres función tres quitar
/// bloques de códigu, y trata los diacríticos españoles (á é í ó ú ñ ¿ ¡)
/// como evidencia fuerte d'español.
pub fn looks_primarily_english(text: &str) -> bool {
    let mut sample = text.to_lowercase();
    // El códigu non vota: fuera fences y llinies claramente téuniques.
    if let Some(i) = sample.find("```") {
        if let Some(j) = sample[i + 3..].find("```") {
            sample = format!("{} {}", &sample[..i], &sample[i + 3 + j + 3..]);
        } else {
            sample = sample[..i].to_string();
        }
    }
    let mut en = 0i32;
    let mut es = 0i32;
    let mut current = String::new();
    {
        let flush = |current: &mut String, en: &mut i32, es: &mut i32| {
            let word = current
                .trim_matches(|c| c == '\'' || c == '´' || c == '`')
                .to_string();
            current.clear();
            if word.is_empty() {
                return;
            }
            if english_function_words().contains(&word.as_str()) {
                *en += 1;
            }
            if spanish_function_words().contains(&word.as_str()) {
                *es += 1;
            }
            if word.chars().count() >= 2 && word.ends_with("'s") {
                *en += 2;
            }
        };
        for r in sample.chars() {
            let is_word = r == '\'' || r.is_alphabetic() || r.is_numeric();
            if is_word {
                current.push(r);
                continue;
            }
            flush(&mut current, &mut en, &mut es);
            match r {
                'á' | 'é' | 'í' | 'ó' | 'ú' | 'ñ' | '¿' | '¡' => es += 3,
                _ => {}
            }
        }
        flush(&mut current, &mut en, &mut es);
    }
    en >= 2 && en >= es * 2
}

/// Detecta'l testu que ye eco del prompt INTERNU de compactación
/// (agent_compact_semantic: «Resume esta conversación anterior:» y
/// chat_compact: «Resume esta conversación de trabayu n'español…»). Son
/// cuerdes privatives del harness: nengún resume llexítimu pa'l usuariu les
/// usa xamás.
pub fn looks_like_compaction_echo(content: &str) -> bool {
    let c = content.to_lowercase();
    c.contains("resume esta conversación anterior")
        || c.contains("resume esta conversación de trabajo")
}

/// Detecta'l «pensar en claru» de modelos tipu Qwen cuando'l pensamientu
/// cuele como respuesta: munches llinies que principien con marcadores de
/// dulda/planéu y nenguna estructura de resume. Fallu real del 29/09: dos
/// hores de deliberación entregadas al usuariu como respuesta final.
pub fn looks_like_deliberation_monologue(content: &str) -> bool {
    let trimmed = content.trim();
    if trimmed.chars().count() < 300 {
        return false;
    }
    let markers = [
        "espera",
        "en realidá",
        "hmm",
        "voi a ",
        "déixame",
        "nota:",
        "en cualquier casu",
        "el camín más seguru",
        "non puedo verificálu",
        "doyme cuenta de que",
        "necesito tener curiáu",
    ];
    let lines: Vec<&str> = trimmed.split('\n').collect();
    let mut hits = 0usize;
    let mut checked = 0usize;
    for line in lines {
        let lower = line.trim().to_lowercase();
        if lower.is_empty() {
            continue;
        }
        checked += 1;
        if markers.iter().any(|m| lower.starts_with(m)) {
            hits += 1;
        }
    }
    checked >= 8 && hits * 100 / checked.max(1) >= 30
}

pub fn looks_like_raw_tool_payload(text: &str) -> bool {
    let t = text.trim();
    if t.len() >= 2 && t.starts_with('{') && t.ends_with('}') {
        serde_json::from_str::<serde_json::Value>(t).is_ok()
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tg(n: &str) -> String {
        format!("<{n}>")
    }
    fn cl(n: &str) -> String {
        format!("</{n}>")
    }
    fn first_runes(s: &str, n: usize) -> String {
        s.chars().take(n).collect()
    }

    #[test]
    fn test_looks_primarily_english() {
        let cases: Vec<(&str, &str, bool)> = vec![
            ("recap corto inglés", "Done. I've updated the file.", true),
            ("recap medio inglés", "I've created the index.html and added your styles. Everything is ready.", true),
            ("inglés con rutas", "Fixed the bug in src/app.ts and ran the tests. All working now.", true),
            ("apóstrofes", "It doesn't work yet, I'll continue with the next step.", true),
            ("español clásico", "Listo. He actualizado el archivo y he ejecutado las pruebas.", false),
            ("español con términos técnicos", "Listo. Creé el proyecto React en la carpeta y el build pasa sin errores.", false),
            ("español con tilde", "Corregí el error de la versión anterior; aquí está el resumen.", false),
            ("español con código embebido", "Listo, el archivo quedó así:\n```html\n<div>hello</div>\n```\n¿Quieres que siga con el CSS?", false),
            ("vacío", "", false),
            ("solo rutas y código", "```go\nfunc main() {}\n```", false),
        ];
        for (name, text, want) in cases {
            assert_eq!(looks_primarily_english(text), want, "{name}: {text:?}");
        }
    }

    // litaniaReal es la letanía numérica que el modelo sacó como respuesta
    // final el 11/10 («(1,1)/(1,-1)/(-1,1)…» en bloques de ocho coordenadas).
    fn litania_real(bloques: usize) -> String {
        let bloque =
            "- (1,1)\n- (1,-1)\n- (-1,1)\n- (-1,-1)\n- (1,0)\n- (-1,0)\n- (0,1)\n- (0,-1)\n";
        bloque.repeat(bloques)
    }

    #[test]
    fn test_repetition_run_start_detecta_litania_de_ciclos_largos() {
        assert!(repetition_run_start(&litania_real(12)) >= 0);
        assert!(
            repetition_run_start(
                "Listo. Creé la página con el orbe y los partículas y la dejé lista."
            ) < 0
        );
    }

    #[test]
    fn test_strip_degenerate_loop_deja_vacia_la_letania_pura() {
        assert_eq!(strip_degenerate_loop(&litania_real(30)).trim(), "");
        let sano = "Listo. El orbe quedó funcionando.";
        let got = strip_degenerate_loop(&format!("{sano}\n{}", litania_real(30)));
        assert!(
            got.contains("El orbe quedó funcionando"),
            "{:?}",
            first_runes(&got, 120)
        );
        assert_eq!(strip_degenerate_loop(sano), sano.trim());
    }

    #[test]
    fn test_sanitize_strips_internal_tag_prefix() {
        assert_eq!(
            sanitize_user_facing_assistant_text(
                "NC1: I need to stop searching and apply the patch directly."
            ),
            "I need to stop searching and apply the patch directly."
        );
        assert_eq!(
            sanitize_user_facing_assistant_text("NC1: NC2: ya está la página lista."),
            "ya está la página lista."
        );
        let keep = "Copié index.html a NC1_backup.html y quedó funcionando.";
        assert_eq!(sanitize_user_facing_assistant_text(keep), keep);
        assert_eq!(
            sanitize_user_facing_assistant_text("  Listo. Todo en orden.  "),
            "Listo. Todo en orden."
        );
    }

    #[test]
    fn test_finalize_assistant_text_ramas() {
        let got = finalize_assistant_text("", "");
        assert!(got.content.is_empty() && got.reasoning.is_empty());
        let got = finalize_assistant_text("   ", "   ");
        assert!(got.content.is_empty() && got.reasoning.is_empty());

        // Solo razonamiento, sin marcador: el texto completo pasa al content.
        let got = finalize_assistant_text("", "Solo razonamiento");
        assert_eq!(got.content, "Solo razonamiento");
        assert_eq!(got.reasoning, "");
        // Solo razonamiento con bloque: se parte en razonamiento + respuesta.
        let got = finalize_assistant_text("", &(tg("thinking") + "P" + &cl("thinking") + "R"));
        assert_eq!(got.content, "R");
        assert_eq!(got.reasoning, "P");
        // Bloque vacío: las dos mitades caen.
        let got = finalize_assistant_text("", &(tg("thinking") + &cl("thinking")));
        assert!(got.content.is_empty() && got.reasoning.is_empty());

        // Con content: el razonamiento del wire se fusiona con el del bloque.
        let got = finalize_assistant_text(
            &(tg("thinking") + "P" + &cl("thinking") + "respuesta"),
            "base",
        );
        assert_eq!(got.content, "respuesta");
        assert_eq!(got.reasoning, "base\n\nP");
        // Sin razonamiento del wire: manda el del bloque.
        let got =
            finalize_assistant_text(&(tg("thinking") + "P" + &cl("thinking") + "respuesta"), "");
        assert_eq!(got.content, "respuesta");
        assert_eq!(got.reasoning, "P");

        // Prosa plana con razonamiento del wire: ninguno de los dos se parte.
        let got = finalize_assistant_text("texto plano", "razon");
        assert_eq!(got.content, "texto plano");
        assert_eq!(got.reasoning, "razon");

        // Marcador «Respuesta:»: la planificación se queda en el razonamiento.
        let got = finalize_assistant_text("Plan: 1\nRespuesta: hola", "");
        assert_eq!(got.content, "hola");
        assert_eq!(got.reasoning, "Plan: 1");

        // El content pasa por el reparador de espaciado (rama densa).
        let got = finalize_assistant_text("Lacarpetaestávacía.Voycrearelarchivo", "");
        assert!(
            got.content.contains("La carpeta está vacía"),
            "{:?}",
            got.content
        );
    }

    #[test]
    fn test_looks_like_spanish_user_facing_ramas() {
        assert!(!looks_like_spanish_user_facing(""));
        assert!(!looks_like_spanish_user_facing("   "));
        assert!(looks_like_spanish_user_facing("¿Qué tal?"));
        assert!(looks_like_spanish_user_facing("¡Listo!"));
        assert!(looks_like_spanish_user_facing("Soy el modelo"));
        assert!(!looks_like_spanish_user_facing("soy."));
        assert!(looks_like_spanish_user_facing("el la"));
        assert!(!looks_like_spanish_user_facing("el uno"));
        assert!(!looks_like_spanish_user_facing("the cat"));
    }

    #[test]
    fn test_strip_echoed_assistant_ramas() {
        assert_eq!(strip_echoed_assistant("", "x"), "");
        assert_eq!(strip_echoed_assistant("hola", ""), "hola");
        assert_eq!(strip_echoed_assistant("Hola\r\nmundo", ""), "Hola\nmundo");
        assert_eq!(strip_echoed_assistant("Hola", "Hola"), "Hola");
        assert_eq!(strip_echoed_assistant("Hola mundo", "Hola"), "mundo");
        assert_eq!(strip_echoed_assistant("Adiós", "Hola"), "Adiós");

        let prev60 = "a".repeat(60);
        let text = format!("{}\n\nresto", "a".repeat(50));
        assert_eq!(strip_echoed_assistant(&text, &prev60), "resto");
        let dup = format!("{}\n\n{} fin", "a".repeat(48), "a".repeat(48));
        assert_eq!(strip_echoed_assistant(&dup, &prev60), dup);
        let lejos = format!("{}{}\n\nfin", "a".repeat(48), "b".repeat(800));
        assert_eq!(strip_echoed_assistant(&lejos, &prev60), lejos);
    }

    #[test]
    fn test_looks_like_compaction_echo_ramas() {
        assert!(looks_like_compaction_echo(
            "Resume esta conversación anterior:"
        ));
        assert!(looks_like_compaction_echo(
            "RESUME ESTA CONVERSACIÓN DE TRABAJO en español"
        ));
        assert!(!looks_like_compaction_echo(""));
        assert!(!looks_like_compaction_echo("Otra cosa"));
    }

    #[test]
    fn test_looks_like_deliberation_monologue_ramas() {
        assert!(!looks_like_deliberation_monologue(""));
        assert!(!looks_like_deliberation_monologue("Espera, reviso."));

        let marker = "Espera, reviso el estado del disco del archivo.\n";
        let plain = "Linea de contenido normal del resumen final del trabajo.\n";

        assert!(looks_like_deliberation_monologue(&marker.repeat(10)));
        assert!(!looks_like_deliberation_monologue(
            &(marker.repeat(2) + &plain.repeat(6))
        ));
        assert!(looks_like_deliberation_monologue(
            &(marker.repeat(7) + plain)
        ));
        let pocos = format!("{}\n", marker.repeat(4)) + &plain.repeat(4);
        assert!(looks_like_deliberation_monologue(&pocos));
        let largo =
            "Espera, reviso el estado del disco del archivo y sigo con el resto del trabajo.\n";
        assert!(!looks_like_deliberation_monologue(&largo.repeat(5)));
    }

    #[test]
    fn test_take_user_recap_contratos() {
        assert_eq!(take_user_recap(""), "");
        assert_eq!(
            take_user_recap("Primero reviso. Listo. Todo en su sitio."),
            "Listo. Todo en su sitio."
        );
        assert_eq!(take_user_recap("¿sigo?"), "¿sigo?");
        assert!(take_user_recap("Documento de tres frases normales.").contains("Documento"));
    }

    #[test]
    fn test_dedupe_repeated_recap_y_recaps_overlap() {
        assert_eq!(dedupe_repeated_recap(""), "");
        assert_eq!(
            dedupe_repeated_recap("Listo. Archivo creado. Listo. Archivo creado."),
            "Listo. Archivo creado."
        );
        assert_eq!(
            dedupe_repeated_recap("Listo. Una sola vez."),
            "Listo. Una sola vez."
        );
        assert!(recaps_overlap("listo. ya está", "listo. ya está"));
        assert!(recaps_overlap("listo. ya está el archivo", "ya está"));
        assert!(!recaps_overlap("uno", "dos"));
        let p = "x".repeat(50);
        let q = format!("{p}cola-distinta");
        assert!(recaps_overlap(&p, &q));
    }

    #[test]
    fn test_clasificadores_de_cierre() {
        assert!(looks_like_done_recap("Listo: los dos archivos creados."));
        assert!(looks_like_done_recap("Hecho."));
        assert!(looks_like_done_recap("He creado el html."));
        assert!(!looks_like_done_recap("No he creado nada"));
        assert!(!looks_like_done_recap("¿sigo?"));
        assert!(!looks_like_done_recap(""));
        assert!(looks_like_asks_to_continue("Dime «adelante» para seguir."));
        assert!(!looks_like_asks_to_continue("Listo, dos archivos."));
        assert!(looks_like_asks_for_tool_output(
            "Pégame el contenido del html."
        ));
        assert!(!looks_like_asks_for_tool_output("Listo."));
        assert!(looks_like_final_summary("Listo: índice y datos creados."));
        assert!(looks_like_final_summary("Cambios:\n- índice\n- datos"));
        assert!(!looks_like_final_summary("voy a crear"));
        assert!(looks_like_intent_to_start_work(
            "Voy a crear el html ahora."
        ));
        assert!(!looks_like_intent_to_start_work("Listo."));
        assert!(looks_like_short_spoken_comment("Voy a listar la carpeta."));
        assert!(!looks_like_short_spoken_comment(""));
        assert!(!looks_like_short_spoken_comment(&"x".repeat(300)));
        assert!(looks_like_harness_leak("max_tokens agotado"));
        assert!(looks_like_harness_leak("Regla 12 aplicada"));
        assert!(!looks_like_harness_leak("Listo. Todo en su sitio."));
    }

    #[test]
    fn test_split_thinking_from_answer() {
        let r = split_thinking_from_answer("");
        assert!(r.content.is_empty() && r.reasoning.is_empty());
        let r = split_thinking_from_answer("<think>pienso</think>Respuesta final");
        assert_eq!(r.reasoning, "pienso");
        assert_eq!(r.content, "Respuesta final");
        let r = split_thinking_from_answer("texto plano sin etiquetas");
        assert_eq!(r.content, "texto plano sin etiquetas");
        assert_eq!(r.reasoning, "");
        let r = split_thinking_from_answer("Plan breve.\nRespuesta: hola");
        assert_eq!(r.reasoning, "Plan breve.");
        assert_eq!(r.content, "hola");
    }

    #[test]
    fn test_clean_quoted_answer() {
        assert_eq!(clean_quoted_answer("\"hola\""), "hola");
        assert_eq!(clean_quoted_answer("'hola'"), "hola");
        assert_eq!(clean_quoted_answer("Response: mundo"), "mundo");
        assert_eq!(clean_quoted_answer("normal"), "normal");
    }
    // — json_narracion_units_test.go —

    #[test]
    fn test_sanitize_user_facing_cuatro_cortes() {
        assert_eq!(sanitize_user_facing_assistant_text(""), "");
        assert_eq!(sanitize_user_facing_assistant_text("   "), "");
        assert_eq!(
            sanitize_user_facing_assistant_text("<thinking></thinking>"),
            ""
        );
        assert_eq!(sanitize_user_facing_assistant_text("NC1: "), "");
        assert_eq!(
            sanitize_user_facing_assistant_text("<thinking>NC7:</thinking>"),
            ""
        );
        assert_eq!(sanitize_user_facing_assistant_text(&"abc".repeat(12)), "");
        // Corte 4: el tope de los 6000 runes.
        let mut largo = String::new();
        for i in 1..=1500 {
            largo.push_str(&i.to_string());
            largo.push('-');
        }
        let justo: String = largo.chars().take(6000).collect();
        assert_eq!(sanitize_user_facing_assistant_text(&justo), justo);
        let cortado =
            sanitize_user_facing_assistant_text(&largo.chars().take(6001).collect::<String>());
        assert!(
            cortado.ends_with('…'),
            "{:?}",
            cortado.chars().rev().take(3).collect::<String>()
        );
        assert_eq!(cortado.chars().count(), 6001);
        assert!(cortado.starts_with("1-2-3-"));
    }

    #[test]
    fn test_looks_like_english_tool_narration_marcos() {
        assert!(!looks_like_english_tool_narration(""));
        assert!(!looks_like_english_tool_narration("   "));
        for s in [
            "Oops, the file is ready",
            "Let me check the CSS",
            "I will add the styles",
            "There's only one file here",
        ] {
            assert!(
                looks_like_english_tool_narration(s),
                "{s:?} debería acusar por marcador"
            );
        }
        assert!(looks_like_english_tool_narration(
            "The canvas is ready with its loop"
        ));
        assert!(!looks_like_english_tool_narration(
            "La página quedó lista con su orbe"
        ));
    }
    // — salidas_minimas_units_test.go —

    #[test]
    fn test_split_thinking_sin_respuesta() {
        let got = split_thinking_from_answer("<thinking>primero el razonamiento</thinking>");
        assert!(got.content.is_empty() && got.reasoning == "primero el razonamiento");
        let got = split_thinking_from_answer("<thinking>el razonamiento en vuelo");
        assert!(got.content.is_empty() && got.reasoning == "el razonamiento en vuelo");
        let got = split_thinking_from_answer("lo que pens\u{e9}</thinking> y esta es la respuesta");
        assert_eq!(got.reasoning, "lo que pens\u{e9}");
        assert!(got.content.starts_with("y esta es la respuesta"));
        let got = split_thinking_from_answer("solo razon</thinking>");
        assert!(got.content.is_empty() && got.reasoning == "solo razon");
        let got = split_thinking_from_answer("<thinking></thinking>");
        assert!(got.content.is_empty() && got.reasoning.is_empty());
    }

    #[test]
    fn test_looks_like_work_narration_marcos() {
        assert!(!looks_like_work_narration(""));
        assert!(!looks_like_work_narration("   "));
        for s in [
            "Voy a verificar el archivo",
            "Oops, let me read it",
            "Llamo a write_file con el esqueleto",
            "Ponemos <!-- CONTINUE --> al final",
        ] {
            assert!(looks_like_work_narration(s), "{s:?} debería acusar");
        }
        assert!(looks_like_work_narration(
            "Voy a abrir el archivo y luego apply_patch"
        ));
        assert!(!looks_like_work_narration("La página quedó lista"));
    }
    // — recaps_hints_units_test.go —

    #[test]
    fn test_take_user_recap_tres_cortes() {
        assert_eq!(take_user_recap("   "), "");
        assert_eq!(take_user_recap("¿sigo?"), "¿sigo?");
        assert_eq!(
            take_user_recap("Listo. He creado ficha.html con el orbe."),
            "He creado ficha.html con el orbe."
        );
        let negado = "Listo. He creado no sé qué falta.";
        assert_eq!(take_user_recap(negado), negado);
        let ningun = "Hecho. He creado ningun bloque extra.";
        assert_eq!(take_user_recap(ningun), ningun);
        let una = "Hecho. La hoja quedó con tres bloques.";
        assert_eq!(dedupe_repeated_recap(una), una);
        let dos = "Listo. Ficha con tres bloques. Listo. Ficha con tres bloques.";
        assert_eq!(dedupe_repeated_recap(dos), "Listo. Ficha con tres bloques.");
    }

    #[test]
    fn test_strip_repetition_tail_sin_run() {
        let (got, recortado) = strip_repetition_tail("alfa beta");
        assert!(!recortado);
        assert_eq!(got, "alfa beta");
        let letania = format!("1234{}", "ab ".repeat(12));
        let (got, recortado) = strip_repetition_tail(&letania);
        assert!(recortado, "la letanía debe avisar del recorte");
        assert_eq!(got, "1234");
    }
    // — peldano_bajo_units_test.go —

    #[test]
    fn test_looks_primarily_english_fence_y_sufijo() {
        assert!(looks_primarily_english(
            "The file is ready\n```js\nconst oscillator = 1; hsl = 2;\n```"
        ));
        assert!(looks_primarily_english(
            "The file is ready and complete\n```js\nconst a = 1;"
        ));
        assert!(looks_primarily_english("the user's file is here"));
        assert!(!looks_primarily_english(
            "El archivo está listo y el canvas también"
        ));
        assert!(!looks_primarily_english(""));
    }
    // — peldano_medio_units_test.go y remate_del_peldano_units_test.go —

    #[test]
    fn test_repetition_run_start_cuatro_lineas_iguales() {
        let texto = "linea repetida\n".repeat(4);
        assert_eq!(repetition_run_start(&texto), 3 * (14 + 1));
        assert_eq!(
            repetition_run_start("linea repetida\nlinea repetida\nlinea repetida"),
            -1
        );
        assert_eq!(repetition_run_start("abcd"), -1);
        assert!(repetition_run_start("(1,1)(1,1)(1,1)(1,1)(1,1)(1,1)(1,1)(1,1)") >= 0);
    }
    // — puertas_disco_units_test.go —

    #[test]
    fn test_recaps_overlap_prefijo() {
        assert!(!recaps_overlap("", "el listado quedó con tres bloques"));
        assert!(!recaps_overlap("el listado quedó con tres bloques", ""));
        let pref = "ab ".repeat(16);
        assert_eq!(pref.chars().count(), 48);
        assert!(recaps_overlap(
            &format!("{pref} uno"),
            &format!("{pref} dos")
        ));
        assert!(!recaps_overlap(
            &format!("{pref} uno"),
            &format!("xy {pref}")
        ));
        assert!(!recaps_overlap("alfa uno", "beta dos"));
        assert!(recaps_overlap(
            "el listado quedó con tres bloques",
            "el listado"
        ));
    }

    #[test]
    fn test_comentario_habladito_ramas() {
        assert!(!looks_like_short_spoken_comment("uno\ndos\ntres\ncuatro"));
        assert!(!looks_like_short_spoken_comment("Excelente proyecto"));
        assert!(!looks_like_short_spoken_comment("Estoy listo para"));
        assert!(looks_like_short_spoken_comment(
            "Tres secciones: el listado, la cabecera y el pie."
        ));
        assert!(looks_like_short_spoken_comment(
            "Voy a revisar los tres bloques."
        ));
        assert!(looks_like_intent_to_start_work("¿sigo?"));
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_looks_like_final_summary_vacuo() {
        assert!(!looks_like_final_summary(""));
        assert!(!looks_like_final_summary("   "));
        assert!(looks_like_final_summary(
            "Listo. He creado la hoja del orbe."
        ));
        assert!(looks_like_final_summary(
            "los tres bloques:\n- orbe\n- partículas"
        ));
        assert!(!looks_like_final_summary("tres cuarenta y dos"));
    }
}
