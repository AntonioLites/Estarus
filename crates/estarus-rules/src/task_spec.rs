//! Espejo 1:1 de `internal/estaruscore/rules/task_spec.go`.

use std::sync::OnceLock;

use regex::Regex;

use crate::types::{TaskKind, TaskSpec};
use crate::types_chat::CoworkMessage;

/// `PromptNamesBuildFile` diz si'l enunci dexa'l destín COMO NOMBRE con
/// estensión («en chistes.html», «guarda datos.json»), sin necesidá de verbu.
/// Ye la señal del v0.1.94 (E5, probes «usuario normal»): «una pagina html con
/// un buscador de chistes…, en chistes.html» nun lllevaba nengún verbu de la
/// llista de WantsCreateFile y caía en TaskGeneral/TaskNone, asina que TaskDone
/// y FileTaskDiskOpen jamás consultaben les puertes de l'archivu y el turnu
/// cerraba «done» con marcadores CONTINUE en discu. Una petición solo con
/// estensión ensin otra intención (una pregunta «¿qué hay en x.html?» respóndese
/// por inspect) implica escritura.
pub fn prompt_names_build_file(lower: &str) -> bool {
    for ext in [
        ".html", ".htm", ".js", ".css", ".json", ".py", ".md", ".txt", ".ts", ".tsx",
    ] {
        if let Some(idx) = lower.find(ext) {
            if idx == 0 {
                continue;
            }
            // El carácter anterior al puntu tien de ser alfanuméricu: «2.3» o
            // «html.» al final de frase nun son un ficheru.
            let prev = lower.as_bytes()[idx - 1];
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || prev == b'_' || prev == b'-' {
                return true;
            }
        }
    }
    false
}

pub fn infer_task_spec(prompt: &str, history: &[CoworkMessage], workspace_root: &str) -> TaskSpec {
    let user = prompt.trim().to_string();
    let mut spec = TaskSpec {
        kind: TaskKind::General,
        prompt: user.clone(),
        user_asked: user.clone(),
        allow_shell: true,
        ..Default::default()
    };
    if crate::turn_intent::looks_like_clarifying_question(&user)
        && !crate::turn_intent::should_resume_file_work_instead_of_clarify(&user, history)
    {
        spec.kind = TaskKind::Clarify;
        spec.allow_shell = false;
        return spec;
    }
    let resume_file_work =
        crate::turn_intent::should_resume_file_work_instead_of_clarify(&user, history);
    if resume_file_work {
        spec.mutation_expected = true;
    }
    let mut inspect_request = looks_like_inspect_request(&user);
    let mutation_request =
        has_explicit_mutation_request(&user.to_lowercase()) || looks_like_enhance_follow_up(&user);
    // Una orden explícita «non toques nada» manda sobre los verbos sueltos que
    // apaecen na DESCRIPCIÓN: «qué le faltaría pa guardar historial» ye materia
    // d'análisis, non una petición d'escritura, y «sin tocar nengún archivu / no
    // crees nin modifiques» ciérrala. ensin esta cláusula'l «guarda» del enunci
    // promueve la llectura a tarea de creación con mutación esixida y el modelu,
    // obediente, dexa un «placeholder» nel workspace que naide pidió (sondéu
    // «inspeccion-0153», 12/10/2026). La cláusula solo vale cuando'l restu del
    // enunci nun pide de verdad una mutación («arregla X sin tocar lo demás» ye
    // fix, non llectura) y cuando la prohibición ye ABSOLUTA: «non escribas nada
    // hasta que te lo confirme» ye l'aplazamientu propiu del mode plan, non una
    // llectura — si non, el plan queda güecu y la escritura frenaríase col error
    // de «inspección solo llectura» en vez de «espera a que apruebe'l plan»
    // (sondéu «plan-0154», 12/10/2026).
    if !resume_file_work
        && !mutation_request
        && explicit_read_only_directive(&user.to_lowercase())
        && !deferred_until_approval(&user.to_lowercase())
    {
        inspect_request = true;
    }
    spec.mutation_expected = mutation_request || resume_file_work;
    let create_hint = crate::turn_intent::pending_create_prompt(&user, history);
    spec.create_hint = create_hint.clone();
    let mut src = create_hint.trim().to_lowercase();
    if src.is_empty() || inspect_request {
        src = user.to_lowercase();
    }
    let root = workspace_root.trim().to_string();

    // Sticky path dende Acciones previos / assistant (nunca saltar a
    // Desktop\index.html).
    let path = last_html_path_from_history(history);
    if !path.is_empty() {
        spec.target_file = path.clone();
        spec.target_dir = crate::workspace::parent_of_pub(&path);
    }

    let mut dest = crate::fs_helpers::resolve_create_destination(&create_hint, &root);
    if dest.is_empty() {
        dest = crate::fs_helpers::resolve_create_destination(&user, &root);
    }
    if spec.target_dir.is_empty() {
        spec.target_dir = dest.clone();
    }
    if inspect_request && spec.target_file.is_empty() && !root.is_empty() {
        let html = crate::fs_helpers::find_existing_html_in_dir(&root);
        if !html.is_empty() {
            spec.target_file = html.clone();
            spec.target_dir = crate::workspace::parent_of_pub(&html);
        }
    }
    if mutation_request && spec.target_file.is_empty() && !root.is_empty() {
        let html = crate::fs_helpers::find_existing_html_in_dir(&root);
        if !html.is_empty() {
            spec.target_file = html.clone();
            spec.target_dir = crate::workspace::parent_of_pub(&html);
        }
    }
    if spec.target_file.is_empty()
        && !dest.is_empty()
        && !is_bare_user_home_dir(&dest)
        && prompt_looks_like_html(&src)
    {
        let html = crate::fs_helpers::find_existing_html_in_dir(&dest);
        if !html.is_empty() {
            spec.target_file = html;
        }
    }
    ensure_canonical_html_target(&mut spec);

    if inspect_request {
        spec.kind = TaskKind::Inspect;
        spec.allow_shell = false;
        spec.create_hint = String::new();
        // Una inspección pide OPINIÓN, nunca cambios: el verbu de meyora de
        // «revisa y dime qué mejoraríes» nun convierte la llectura n'escritura
        // (bug de QA 01/10/2026: la valoración correuta descartábase por esixir
        // mutación que naide pidió).
        spec.mutation_expected = false;
    } else if !spec.target_file.is_empty()
        && file_exists(&spec.target_file)
        && (crate::fs_helpers::wants_modify_file(&src)
            || crate::fs_helpers::wants_create_file(&src)
            || mutation_request)
    {
        // HTML esistente de sticky history → enhance/fix, nunca «create» en Desktop.
        spec.kind = TaskKind::FileFix;
        spec.allow_shell = false;
    } else if crate::fs_helpers::wants_modify_file(&src)
        && !crate::fs_helpers::wants_create_file(&src)
    {
        spec.kind = TaskKind::FileFix;
        spec.allow_shell = false;
    } else if crate::fs_helpers::wants_create_file(&src)
        || crate::fs_helpers::wants_modify_file(&src)
    {
        if crate::fs_helpers::wants_create_file(&src) {
            spec.kind = TaskKind::FileCreate;
        } else {
            spec.kind = TaskKind::FileFix;
        }
        spec.allow_shell = false;
    } else if resume_file_work && !spec.target_file.is_empty() && file_exists(&spec.target_file) {
        spec.kind = TaskKind::FileFix;
        spec.allow_shell = false;
        spec.mutation_expected = true;
        if spec.create_hint.is_empty() {
            let prior = crate::turn_intent::prior_file_task_prompt(history);
            if !prior.is_empty() {
                spec.create_hint = format!("{prior}\n\n[Seguimiento]: {user}")
                    .trim()
                    .to_string();
            } else {
                spec.create_hint = format!(
                    "Continuar edición de {}\n\n[Seguimiento]: {}",
                    spec.target_file, user
                )
                .trim()
                .to_string();
            }
        }
    } else if prompt_names_build_file(&src)
        && !inspect_request
        && !crate::fs_helpers::wants_delete_path(&src)
        && (!mutation_request || spec.target_file.is_empty() || !file_exists(&spec.target_file))
    {
        // v0.1.94 (E5 «usuario normal»): «una pagina html con buscador de
        // chistes…, en chistes.html» — el destín ta NOMBRAO, nun fai falta
        // verbu: quien suelta'l ficheru ensin prohibir nada, pide que lo
        // escriban. Ye TaskFileCreate anque la charla «chiste» (casu abaxo) u
        // otres señales sueltes diríen lo contrario. Col ficheru yá en discu y
        // una mutación pedida, el casu d'arriba (sticky) lu manda a FileFix
        // antes de llegar equí; la rama solo actúa cuando nun hai nada que
        // arreglar.
        spec.kind = TaskKind::FileCreate;
        spec.allow_shell = false;
    } else if crate::turn_intent::looks_like_chit_chat_pivot(&user) {
        spec.kind = TaskKind::None;
        spec.allow_shell = false;
    } else {
        // Retoma'l trabayu incompletu de discu tres «continúa», «entonces?», etc.
        let mut handled = false;
        if resume_file_work || crate::turn_intent::looks_like_go_ahead(&user) {
            let prior = crate::turn_intent::prior_file_task_prompt(history);
            if !prior.is_empty() {
                spec.kind = TaskKind::FileFix;
                spec.allow_shell = false;
                spec.mutation_expected = true;
                if spec.create_hint.is_empty() {
                    spec.create_hint = format!("{prior}\n\n[Seguimiento]: {user}")
                        .trim()
                        .to_string();
                }
                handled = true;
            }
        }
        if !handled {
            // Enhance follow-ups ensin verbos create explícitos hereden
            // tamién la tarea d'archivu.
            let prior = crate::turn_intent::prior_file_task_prompt(history);
            if !prior.is_empty()
                && (crate::fs_helpers::wants_modify_file(&user.to_lowercase())
                    || looks_like_enhance_follow_up(&user))
            {
                spec.kind = TaskKind::FileFix;
                spec.allow_shell = false;
                if spec.create_hint.is_empty() {
                    spec.create_hint = format!("{prior}\n\n[Seguimiento]: {user}");
                }
            } else {
                spec.kind = TaskKind::General;
                spec.allow_shell = true;
            }
        }
    }
    // La esixencia d'escribir en discu va pol TIPO de tarea, non solo pol
    // verbu: los verbos de guarda («guarda», «escribe», «save») crean una
    // tarea d'archivu ensin cayer na llista de mutación esplícita, y el guardia
    // «done sin escritura» nun se disparaba (sondéu 12/10 «numeros-0152»:
    // cerró done=true con solo testu y ensin resultatu.txt). La inspección, que
    // yá se quitó la esixencia arriba, nun ye tarea d'archivu y queda intacta.
    if spec.is_file_task() {
        spec.mutation_expected = true;
    }
    // v0.1.79 (B3/C2): cuando l'usuariu amestó «y ejecuta/prueba» a una tarea
    // de trabayu, cerrar «fechu» va esixir una demostración executada. Solo
    // sobre tareas que mueven discu: una charla («dime cómo lo ejecutaría»)
    // nun puede quedar baxu esamen.
    if (spec.is_file_task() || spec.mutation_expected) && prompt_asks_execution(&user) {
        spec.execution_expected = true;
    }
    spec
}

/// `PromptAsksExecution` diz si'l enunci pide DEMOSTRAR con ejecución:
/// «ejecútalos», «y ejecuta los tests», «demuestra con una prueba», «prueba
/// que funciona», «correr el script». Van toos ataos al verbu de correr/
/// executar/probar, non al nome «prueba» sueltu (una «prueba» en plan de QA
/// nun ye una orden d'executar equí).
pub fn prompt_asks_execution(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    for m in [
        "ejecut", // ejecuta, ejecutar, ejecútalos, ejecutad, ejecución
        "demuestra",
        "hazlo correr",
        "haz correr",
        "correr el",
        "correr los",
        "corre el",
        "corre los",
        "prueba que",
        "pruébalo",
        "pruebalo",
        "prueba ahora",
        "lanza los test",
        "laza los test",
    ] {
        if lower.contains(m) {
            return true;
        }
    }
    false
}

/// `fold_spanish_accents` quita les tildes del español pa comparar nos
/// clasificadores: el marcador «cambia» nun atopaba a «cámbialo» porque la
/// tilde rompía'l substring, y el turnu de QA «Localízalo y cámbialo por 499.
/// Non crees archivos nuevos.» cayó n'inspección de solo llectura (batería
/// live 25/10/2026). Aplícase a testu Y marcadores por igual, asina les pareyes
/// manuales con y ensin tilde («créame»/«creame») pasen a ser redundantes. La
/// Ñ respétase: «año» nun ye «ano».
pub fn fold_spanish_accents(s: &str) -> String {
    s.replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace('ú', "u")
        .replace('à', "a")
        .replace('è', "e")
        .replace('ì', "i")
        .replace('ò', "o")
        .replace(['ù', 'ü'], "u")
}

/// `DeferredUntilApproval` diz si una prohibición d'escribir viene aplazada
/// «hasta que yo confirme» — el fala propia del mode plan, que pide un plan y
/// guarda la escritura pa dempués, non una prohibición de lleer.
pub fn deferred_until_approval(lower: &str) -> bool {
    let lower = fold_spanish_accents(lower);
    for m in [
        "hasta que te lo confirme",
        "hasta que lo confirme",
        "hasta que yo confirme",
        "hasta que te confirme",
        "hasta que apruebe",
        "hasta que lo apruebe",
        "antes de que te lo confirme",
        "no escribas hasta",
        "no escriba hasta",
        "hasta que te dé el ok",
        "después de tu confirmación",
    ] {
        if lower.contains(&fold_spanish_accents(m)) {
            return true;
        }
    }
    false
}

/// `ExplicitReadOnlyDirective` diz si l'usuariu zarró la puerta a les
/// escritures «na cara» del enunci: cláusules como «sin tocar ningún archivo»,
/// «no crees nin modifiques nada» o «solo infórmame». Van siempres lligaes a
/// una orden de mirar, non a una petición con forma de guarda.
pub fn explicit_read_only_directive(lower: &str) -> bool {
    let lower = fold_spanish_accents(lower);
    // v0.1.94: les NEGLACIONES esplícites («sin crear», «no lo arregles») van
    // equí pa que los sos verbos non copien a WantsCreateFile/HasExplicitMutation-
    // Request y sustraigan una tarea d'escritura que l'usuariu PROHIBIÓ. La
    // cláusula d'InferTaskSpec que consulta esta función yá la ciñe: solo apaga
    // cuando nun hai orden de mutación de verdad y la prohibición nun ye
    // l'aplazamientu del mode plan (DeferredUntilApproval).
    for m in [
        "sin tocar",
        "sin modific",
        "sin edit",
        "no toques",
        "no toque",
        "no modific",
        "no crees",
        "no cree",
        "no cambie",
        "no cambies",
        "solo lee",
        "solo lect",
        "solo inform",
        "solo muestr",
        "no escrib",
        "no guardar",
        "sin crear",
        "sin generar",
        "sin arreglar",
        "no lo arregl",
        "no arregl",
        "no lo toqu",
    ] {
        if lower.contains(m) {
            return true;
        }
    }
    false
}

pub fn looks_like_inspect_request(text: &str) -> bool {
    let lower = fold_spanish_accents(&text.trim().to_lowercase());
    if lower.is_empty() {
        return false;
    }
    if crate::fs_helpers::wants_create_file(&lower) || has_explicit_mutation_request(&lower) {
        return false;
    }
    let mut has_inspect_verb = false;
    for marker in [
        "lee ",
        "leelo",
        "leer ",
        "revisa ",
        "revisalo",
        "analiza ",
        "analizalo",
        "audita ",
        "inspecciona ",
        "dame tu opinion",
        "que te parece",
        "que opinas",
        "valora ",
    ] {
        if lower.contains(&fold_spanish_accents(marker)) {
            has_inspect_verb = true;
            break;
        }
    }
    if !has_inspect_verb {
        return false;
    }
    for marker in [
        "html", "archivo", "codigo", "proyecto", "carpeta", ".htm", ".js", ".css", ".json", ".md",
        ".txt", ".py", ".go",
    ] {
        if lower.contains(&fold_spanish_accents(marker)) {
            return true;
        }
    }
    false
}

pub fn has_explicit_mutation_request(lower: &str) -> bool {
    let lower = fold_spanish_accents(lower);
    for m in [
        "añade",
        "agrega",
        "cambia",
        "modifica",
        "edita",
        "actualiza",
        "ponle",
        "métale",
        "arregla",
        "corrige",
        "implementa",
        "reescribe",
        "elimina",
        "borra",
        "crea ",
        "créame",
        "haz ",
    ] {
        if lower.contains(&fold_spanish_accents(m)) {
            return true;
        }
    }
    false
}

pub fn file_exists(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    std::fs::metadata(path).is_ok()
}

pub fn looks_like_enhance_follow_up(text: &str) -> bool {
    let lower = fold_spanish_accents(&text.trim().to_lowercase());
    if lower.is_empty() {
        return false;
    }
    for m in [
        "añade",
        "agrega",
        "mas complejo",
        "haz mas",
        "mejora",
        "amplia",
        "mas contenido",
        "mas cosas",
        "crea varias",
        "crea unos",
        "crea unas",
        "pantalla de inicio",
        "musica",
        "entorno",
        "escena",
    ] {
        if lower.contains(&fold_spanish_accents(m)) {
            return true;
        }
    }
    false
}

pub fn is_bare_user_home_dir(dir: &str) -> bool {
    let dir = trim_seps(dir.trim());
    if dir.is_empty() {
        return true;
    }
    let desktop_dir = crate::workspace::user_desktop_dir();
    let downloads_dir = crate::workspace::user_downloads_dir();
    let desktop = trim_seps(desktop_dir.trim());
    let downloads = trim_seps(downloads_dir.trim());
    if !desktop.is_empty() && dir.eq_ignore_ascii_case(desktop) {
        return true;
    }
    if !downloads.is_empty() && dir.eq_ignore_ascii_case(downloads) {
        return true;
    }
    false
}

fn trim_seps(s: &str) -> &str {
    s.trim_end_matches(['\\', '/'])
}

pub fn last_html_path_from_history(history: &[CoworkMessage]) -> String {
    let prior = crate::turn_intent::prior_file_task_prompt(history);
    let mut folder = String::new();
    if !prior.is_empty() {
        folder =
            crate::fs_helpers::extract_folder_name(&prior, &prior.to_lowercase()).to_lowercase();
    }
    let candidates = sticky_html_path_candidates(history);
    for path in &candidates {
        let low = path.to_lowercase();
        if !folder.is_empty() && low.contains(&folder) {
            return path.clone();
        }
    }
    for path in &candidates {
        if !is_bare_desktop_index_html(path) {
            return path.clone();
        }
    }
    if !folder.is_empty() {
        // Nunca caer a Desktop\index.html cuando la tarea nomó una carpeta.
        return String::new();
    }
    if !candidates.is_empty() {
        return candidates[0].clone();
    }
    String::new()
}

pub fn sticky_html_path_from_history(history: &[CoworkMessage]) -> String {
    let candidates = sticky_html_path_candidates(history);
    for path in &candidates {
        if !is_bare_desktop_index_html(path) {
            return path.clone();
        }
    }
    if !candidates.is_empty() {
        return candidates[0].clone();
    }
    String::new()
}

pub fn sticky_html_path_candidates(history: &[CoworkMessage]) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    for msg in history.iter().rev() {
        let details = msg.details.clone().unwrap_or_default();
        let blob = format!("{}\n{}", msg.content, details);
        let path = extract_file_path_from_text(&blob);
        if path.is_empty() {
            continue;
        }
        if std::fs::metadata(&path).is_err() {
            continue;
        }
        candidates.push(path);
    }
    candidates
}

pub fn is_bare_desktop_index_html(path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() {
        return false;
    }
    let desktop = crate::workspace::user_desktop_dir().trim().to_string();
    if desktop.is_empty() {
        return false;
    }
    let base = base_name(path).to_lowercase();
    if base != "index.html" && base != "index.htm" {
        return false;
    }
    let parent = crate::workspace::parent_of_pub(path);
    let dir = trim_seps(parent.as_str()).trim();
    dir.eq_ignore_ascii_case(trim_seps(desktop.as_str()))
}

pub fn prompt_looks_like_html(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.trim().is_empty() {
        return false;
    }
    for h in [
        "html",
        ".htm",
        "página",
        "pagina",
        "sitio web",
        "página web",
        "pagina web",
        "escena",
        "webpage",
    ] {
        if lower.contains(h) {
            return true;
        }
    }
    false
}

fn named_file_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b([a-zA-Z0-9._-]+\.(html?|js|mjs|cjs|ts|tsx|jsx|css|json|md|txt|py|go|rs|ps1|bat|vue|svelte|php|java|kt|cs))\b").unwrap()
    })
}

pub fn extract_named_file_from_hint(hint: &str) -> String {
    named_file_re()
        .find(hint.trim())
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default()
}

/// `EnsureCanonicalHTMLTarget` caltién les escritures/llectures dientro de la
/// carpeta de proyeutu nomada. Les tareas HTML entá defaultien a index.html;
/// les otres tareas d'archivu nunca inventen un path HTML.
pub fn ensure_canonical_html_target(spec: &mut TaskSpec) {
    if spec.mutation_expected
        && looks_like_html_path(&spec.target_file)
        && file_exists(&spec.target_file)
    {
        spec.target_dir = crate::workspace::parent_of_pub(&spec.target_file);
        return;
    }
    let hint = spec.display_prompt();
    let lower = hint.to_lowercase();
    let folder = crate::fs_helpers::extract_folder_name(&hint, &lower);
    let root = spec.target_dir.trim().to_string();
    let dest = crate::fs_helpers::resolve_create_destination(&hint, &root);
    if dest.is_empty() {
        return;
    }
    if folder.is_empty() && is_bare_user_home_dir(&dest) {
        return;
    }
    if is_bare_desktop_index_html(&spec.target_file)
        || (!folder.is_empty()
            && !spec.target_file.is_empty()
            && !spec
                .target_file
                .to_lowercase()
                .contains(&folder.to_lowercase()))
    {
        spec.target_file = String::new();
    }
    if is_bare_user_home_dir(&dest) {
        return;
    }
    spec.target_dir = dest.clone();
    let named = extract_named_file_from_hint(&hint);
    if !named.is_empty() {
        spec.target_file = crate::workspace::join_paths(&[&dest, &base_name(&named)]);
        return;
    }
    if prompt_looks_like_html(&hint) {
        let html = crate::fs_helpers::find_existing_html_in_dir(&dest);
        if !html.is_empty() {
            spec.target_file = html;
            return;
        }
        if spec.target_file.trim().is_empty()
            || !spec
                .target_file
                .to_lowercase()
                .contains(&dest.to_lowercase())
        {
            spec.target_file = crate::workspace::join_paths(&[&dest, "index.html"]);
        }
        return;
    }
    if looks_like_html_path(&spec.target_file) {
        spec.target_file = String::new();
    }
    if !spec.target_file.is_empty()
        && !spec
            .target_file
            .to_lowercase()
            .contains(&dest.to_lowercase())
    {
        spec.target_file = String::new();
    }
}

pub fn extract_file_path_from_text(text: &str) -> String {
    for line in text.split('\n') {
        let line = line.trim();
        if let Some(idx) = line.find("Ruta:") {
            let p = line[idx + "Ruta:".len()..]
                .trim()
                .trim_matches(|c: char| c == '.' || c == ' ' || c == '\t')
                .to_string();
            if looks_like_code_path(&p) {
                return p;
            }
        }
        let lline = line.to_lowercase();
        if let Some(idx) = lline.find("archivo:") {
            let p = line[idx + "archivo:".len()..]
                .trim()
                .trim_matches(|c: char| c == '.' || c == ' ' || c == '\t' || c == '`')
                .to_string();
            if looks_like_code_path(&p) {
                return p;
            }
        }
    }
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r#"(?i)[a-z]:\\[^\s"'<>|*?]+"#).unwrap());
    if let Some(m) = re.find(text) {
        let s = m.as_str().to_string();
        if looks_like_code_path(&s) {
            return s;
        }
    }
    String::new()
}

pub fn looks_like_html_path(p: &str) -> bool {
    let p = p.trim();
    if p.is_empty() {
        return false;
    }
    let ext = ext_of(p);
    ext == ".html" || ext == ".htm"
}

pub fn looks_like_code_path(p: &str) -> bool {
    let p = p.trim();
    if p.is_empty() {
        return false;
    }
    let ext = ext_of(p);
    matches!(
        ext.as_str(),
        ".html"
            | ".htm"
            | ".js"
            | ".mjs"
            | ".cjs"
            | ".ts"
            | ".tsx"
            | ".jsx"
            | ".css"
            | ".json"
            | ".md"
            | ".txt"
            | ".py"
            | ".go"
            | ".rs"
            | ".ps1"
            | ".bat"
            | ".vue"
            | ".svelte"
            | ".php"
            | ".java"
            | ".kt"
            | ".cs"
            | ".xml"
            | ".svg"
    )
}

fn ext_of(p: &str) -> String {
    match p.rfind('.') {
        Some(i) => p[i..].to_lowercase(),
        None => String::new(),
    }
}

fn base_name(p: &str) -> String {
    let norm = p.replace('\\', "/");
    let t = norm.trim_end_matches('/');
    match t.rfind('/') {
        Some(i) if i + 1 < t.len() => t[i + 1..].to_string(),
        _ => t.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_infer_task_spec_inspeccion_no_pide_cambios() {
        let spec = infer_task_spec(
            "Revisa nota.html y dime en español qué mejorarías de la página. No cambies nada todavía.",
            &[],
            "",
        );
        assert!(spec.is_inspect_task(), "revisar/opinar debe ser inspección");
        assert!(
            !spec.mutation_expected,
            "una inspección nunca debe esperar mutaciones"
        );
    }

    #[test]
    fn test_infer_task_spec_mejora_si_pide_cambios() {
        let spec = infer_task_spec("Mejora carta.html: añade una sección de horario.", &[], "");
        assert!(
            spec.mutation_expected,
            "una petición de mejora explícita sí debe esperar mutación"
        );
        assert!(
            spec.is_file_task(),
            "mejorar un archivo debe ser tarea de archivo"
        );
    }

    #[test]
    fn test_infer_task_spec_no_toques_nada_gana_a_verbos_de_descripcion() {
        let spec = infer_task_spec(
            "Analiza el proyecto de esta carpeta sin tocar ningún archivo: explícame qué hace cada archivo, cómo fluye la lógica desde index.js y qué le faltaría a este contador para guardar un historial de turnos con fecha. No crees ni modifiques nada, solo infórmame.",
            &[],
            "E:\\workspace",
        );
        assert!(
            spec.is_inspect_task(),
            "analizar sin tocar debe ser inspección"
        );
        assert!(
            !spec.mutation_expected,
            "la orden explícita de no escribir nunca debe exigir mutación"
        );
    }

    #[test]
    fn test_infer_task_spec_no_toques_con_fix_sigue_siendo_fix() {
        let spec = infer_task_spec(
            "Arregla index.js para que acepte el argumento --sesion, sin tocar ningún otro archivo.",
            &[],
            "E:\\workspace",
        );
        assert!(
            spec.is_file_task(),
            "arreglar con prohibición parcial sigue siendo tarea de archivo"
        );
    }

    #[test]
    fn test_infer_task_spec_guarda_archivo_exige_mutacion() {
        let spec = infer_task_spec(
            "Usa run_code para calcular cuántos números de tres cifras hay. Guarda el resultado en resultado.txt y dime el número y la suma.",
            &[],
            "E:\\workspace",
        );
        assert!(
            spec.is_file_task(),
            "guardar un .txt pedido debe ser tarea de archivo"
        );
        assert!(
            spec.mutation_expected,
            "la tarea de archivo debe exigir la escritura en disco"
        );
    }

    #[test]
    fn test_infer_task_spec_plan_aplazado_no_es_solo_lectura() {
        let spec = infer_task_spec(
            "Quiero una página HTML de perfil llamada perfil.html: foto circular, biografía y enlaces. Primero planifícalo y no escribas nada hasta que te lo confirme.",
            &[],
            "E:\\workspace",
        );
        assert!(
            !spec.is_inspect_task(),
            "plan con confirmación pendiente no es inspección"
        );
        assert!(
            deferred_until_approval(
                "primero planifícalo y no escribas nada hasta que te lo confirme."
            ),
            "el habla aplazada del plan debe reconocerse como tal"
        );
    }

    #[test]
    fn test_infer_task_spec_cambialo_acentuado_es_fix_no_inspeccion() {
        assert!(
            has_explicit_mutation_request(
                "en inventario.md hay un precio equivocado: 999. localízalo y cámbialo por 499. no crees archivos nuevos."
            ),
            "«cámbialo» debe contar como mutación explícita pese a la tilde"
        );
        let spec = infer_task_spec(
            "En inventario.md hay un precio equivocado: 999. Localízalo y cámbialo por 499. No crees archivos nuevos.",
            &[],
            "E:\\workspace",
        );
        assert!(
            !spec.is_inspect_task(),
            "una corrección de precio es un fix, no una inspección"
        );
        assert!(
            spec.mutation_expected,
            "el fix pedido en disco debe exigir la escritura"
        );
    }

    #[test]
    fn test_infer_task_spec_lectura_acentuada_sigue_siendo_inspeccion() {
        assert!(
            !has_explicit_mutation_request(
                "¿qué opinas del inventario.md? solo léelo, no cambies nada."
            ),
            "«léelo / no cambies» no es mutación"
        );
        let spec = infer_task_spec(
            "¿Qué opinas del inventario.md? Solo léelo, no cambies nada.",
            &[],
            "E:\\workspace",
        );
        assert!(
            spec.is_inspect_task(),
            "leer y opinar sin cambiar sigue siendo inspección"
        );
    }

    // — Helpers compartidos de la batería —

    fn msg_user(content: &str) -> CoworkMessage {
        CoworkMessage {
            role: "user".to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    fn msg_tool(content: &str) -> CoworkMessage {
        CoworkMessage {
            role: "tool".to_string(),
            content: content.to_string(),
            tool_name: Some(crate::natives::NATIVE_TOOL_WRITE_FILE.to_string()),
            ..Default::default()
        }
    }

    fn msg_assistant(content: &str) -> CoworkMessage {
        CoworkMessage {
            role: "assistant".to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    fn step(name: &str, content: &str) -> crate::types::AgentToolStep {
        crate::types::AgentToolStep {
            name: name.to_string(),
            title: name.to_string(),
            content: content.to_string(),
            ..Default::default()
        }
    }

    fn write_file_for_rules_test(path: &str, content: &str) {
        std::fs::write(path, content).unwrap();
    }

    /// `orbWithLoop` de v90_canvas_engine_test.go: HTML con canvas y bucle
    /// requestAnimationFrame vivo.
    const ORB_WITH_LOOP: &str = "<!DOCTYPE html>\n<html><head><title>Orbe</title></head><body>\n<canvas id=\"stage\"></canvas>\n<script>\nconst ctx = document.getElementById('stage').getContext('2d');\naddEventListener('pointermove', e => { mx = e.clientX; });\nfunction draw(){ ctx.clearRect(0,0,w,h); }\nfunction loop(){ draw(); requestAnimationFrame(loop); }\nrequestAnimationFrame(loop);\n</script></body></html>";

    // — v94_named_file_test.go —

    /// TestV94NamedFileNoVerbIsFileCreate (E5 «usuario normal», v0.1.94): el
    /// enunciado no trae ningún verbo de la lista, pero deja el destino
    /// NOMBRADO. Antes caía en TaskNone (el «chistes» activaba charla) y las
    /// puertas del archivo jamás se consultaban.
    #[test]
    fn test_v94_named_file_no_verb_is_file_create() {
        let spec = infer_task_spec(
            "una pagina html con un buscador de chistes que muestre uno al pulsar un boton, en chistes.html",
            &[],
            "",
        );
        assert!(
            matches!(spec.kind, TaskKind::FileCreate),
            "kind={:?}, queremos file_create (destino nombrado sin verbo)",
            spec.kind
        );
        assert!(
            spec.is_file_task() && spec.mutation_expected,
            "debe ser tarea de archivo con mutación exigida: {:?}",
            spec
        );
    }

    /// TestV94NamedFileWithVerbStillFileCreate: la versión «con verbo»
    /// («haz un html en reloj.html») ya funcionaba y no puede haberse caído.
    #[test]
    fn test_v94_named_file_with_verb_still_file_create() {
        let spec = infer_task_spec(
            "haz un html simple con un reloj analogico en reloj.html",
            &[],
            "",
        );
        assert!(
            spec.is_file_task(),
            "kind={:?}, queremos tarea de archivo",
            spec.kind
        );
    }

    /// TestV94NamedFileInspectStaysReadOnly: una pregunta por el contenido
    /// («¿qué hay en index.html?») no puede convertirse en escritura por
    /// llevar el nombre del fichero: queda read-only, nunca file_create.
    #[test]
    fn test_v94_named_file_inspect_stays_read_only() {
        let spec = infer_task_spec("¿qué hay en index.html?", &[], "");
        assert!(
            !spec.is_file_task() && !spec.mutation_expected,
            "la pregunta por un fichero no puede exigir mutación, got kind={:?} mutation={}",
            spec.kind,
            spec.mutation_expected
        );
    }

    /// TestV94NegationSubtracted: «no lo arregles, déjalo» no es una petición
    /// de mutación (cláusula ExplicitReadOnlyDirective, v0.1.94).
    #[test]
    fn test_v94_negation_subtracted() {
        assert!(
            explicit_read_only_directive("no lo arregles, solo quiero verlo"),
            "«no lo arregles» debe reconocer prohibición explícita"
        );
        assert!(
            explicit_read_only_directive("revisa el html sin crear nada nuevo"),
            "«sin crear nada» debe reconocer prohibición explícita"
        );
    }

    // — nombres_estilos_units_test.go (PromptAsksExecution, task_spec.go:210) —

    /// TestPromptAsksExecutionMarcadores fija los marcadores de ejecución: el
    /// vacío, las familias de verbos y el nombre suelto.
    #[test]
    fn test_prompt_asks_execution_marcadores() {
        assert!(!prompt_asks_execution("   "), "el vacío no pide ejecución");
        for p in [
            "Ejecuta el script",
            "ejecutar los tests",
            "demuestra que funciona",
            "hazlo correr",
            "corre el script",
            "prueba que abre",
            "Pruébalo",
            "prueba ahora",
            "lanza los test",
        ] {
            assert!(prompt_asks_execution(p), "{p} debería pedir ejecución");
        }
        // El nombre suelto «prueba» y las preguntas conceptuales no piden
        // ejecución.
        for p in ["prueba", "¿qué es un canvas?", "hola"] {
            assert!(!prompt_asks_execution(p), "{p} no debería pedir ejecución");
        }
    }

    // — nombres_estilos_units_test.go (puertas de done.go; colocadas aquí
    // porque done.rs está fuera de límites para este agente) —

    /// TestFileHasEmptyInlineStyleFormas fija la puerta del hueco de estilos
    /// (done.go:159): el vacío, el fichero inexistente, la hoja poblada, el
    /// hueco, la etiqueta de otro nombre y los dos cortes por bloque mal
    /// cerrado.
    #[test]
    fn test_file_has_empty_inline_style_formas() {
        let dir = crate::tests_support::temp_dir("ts_style");
        let done = |p: &str| crate::done::file_has_empty_inline_style(p);
        assert!(!done("   "), "sin ruta no hay puerta");
        assert!(
            !done(&format!("{}\\{}", dir, "no-existe.html")),
            "sin fichero no hay puerta"
        );

        let poblado = format!("{}\\{}", dir, "poblado.html");
        write_file_for_rules_test(
            &poblado,
            "<!DOCTYPE html><html><head><style>h1{color:red}</style></head><body>x</body></html>",
        );
        assert!(!done(&poblado), "la hoja poblada no es hueco");

        let vacio = format!("{}\\{}", dir, "vacio.html");
        write_file_for_rules_test(
            &vacio,
            "<!DOCTYPE html><html><head><style>   </style></head><body>x</body></html>",
        );
        assert!(done(&vacio), "la hoja en blanco es hueco");

        // El marcador CONTINUE dentro del <style> cuenta como hueco diferido.
        let marcador = format!("{}\\{}", dir, "marcador.html");
        write_file_for_rules_test(
            &marcador,
            "<!DOCTYPE html><html><head><style><!-- CONTINUE --></style></head><body>x</body></html>",
        );
        assert!(done(&marcador), "el marcador solo es hueco diferido");

        // Las etiquetas de otro nombre no se confunden (done.go:241).
        let otro_nombre = format!("{}\\{}", dir, "otro.html");
        write_file_for_rules_test(
            &otro_nombre,
            "<!DOCTYPE html><html><head><stylesheets>x</stylesheets><style>h1{color:red}</style></head><body>x</body></html>",
        );
        assert!(
            !done(&otro_nombre),
            "«stylesheets» no es la etiqueta buscada"
        );

        // Sin el `>` de apertura no hay bloque (done.go:246).
        let sin_apertura = format!("{}\\{}", dir, "sin-apertura.html");
        write_file_for_rules_test(
            &sin_apertura,
            "<!DOCTYPE html><html><head><style h1{color:red}</head><body>x</body></html>",
        );
        assert!(!done(&sin_apertura), "sin apertura no hay bloque");

        // El `<style` final sin nada detrás no deja nada que leer (done.go:246).
        let sin_apertura2 = format!("{}\\{}", dir, "sin-apertura-2.html");
        write_file_for_rules_test(
            &sin_apertura2,
            "<!DOCTYPE html><html><body>x</body></html><style",
        );
        assert!(
            !done(&sin_apertura2),
            "sin `>` tras la apertura no hay bloque"
        );

        // Sin el cierre tampoco (done.go:252).
        let sin_cierre = format!("{}\\{}", dir, "sin-cierre.html");
        write_file_for_rules_test(
            &sin_cierre,
            "<!DOCTYPE html><html><head><style>h1{color:red}</head><body>x</body></html>",
        );
        assert!(!done(&sin_cierre), "sin cierre no hay bloque");
    }

    /// TestFileHasJSInStyleYMotor fija la puerta del JS filtrado (done.go:177
    /// y su lector done.go:203) y el salto del script con `src` en el
    /// esqueleto.
    #[test]
    fn test_file_has_js_in_style_y_motor() {
        let dir = crate::tests_support::temp_dir("ts_jsstyle");
        assert!(
            !crate::done::file_has_js_in_style("   "),
            "sin ruta no hay puerta"
        );
        assert!(
            !crate::done::file_has_js_in_style(&format!("{}\\{}", dir, "no-existe.html")),
            "sin fichero no hay puerta"
        );

        let css = format!("{}\\{}", dir, "css.html");
        write_file_for_rules_test(
            &css,
            "<!DOCTYPE html><html><head><style>h1{color:red}</style></head><body>x</body></html>",
        );
        assert!(
            !crate::done::file_has_js_in_style(&css),
            "una hoja legítima no filtra JS"
        );

        let filtrado = format!("{}\\{}", dir, "filtrado.html");
        write_file_for_rules_test(
            &filtrado,
            "<!DOCTYPE html><html><head><style>\nh1{color:red}\nconst N=15;\ndocument.getElementById('a').textContent = N;\naddEventListener('keydown', e => {});\nfunction calcular(){ }\n</style></head><body>x</body></html>",
        );
        assert!(
            crate::done::file_has_js_in_style(&filtrado),
            "el JS dentro del <style> debe acusar"
        );

        // Los dos cortes del lector (done.go:210 y 215): sin `>` y sin cierre.
        assert!(
            !crate::done::js_leaked_into_style_block("<style h1{color:red}"),
            "sin apertura no hay bloque"
        );
        assert!(
            !crate::done::js_leaked_into_style_block("<style>const N=15;</style"),
            "sin cierre no hay bloque"
        );
        // Con `>` pero sin el cierre de la hoja, el lector tampoco muerde.
        assert!(
            !crate::done::js_leaked_into_style_block("<style>const N=15;"),
            "sin </style> no hay bloque"
        );
        assert!(
            !crate::done::js_leaked_into_style_block("sin nada"),
            "sin etiqueta no hay bloque"
        );

        // El script con `src` no deja el documento en hueco: la etiqueta se
        // salta y el esqueleto lo da por bueno (done.go:263).
        let con_src = format!("{}\\{}", dir, "con-src.html");
        write_file_for_rules_test(
            &con_src,
            "<!DOCTYPE html><html><head><style>h1{color:red}</style></head><body><script src=\"a.js\"></script></body></html>",
        );
        assert!(
            !crate::done::file_looks_skeleton(&con_src),
            "el script con src no es hueco"
        );

        let sin_src = format!("{}\\{}", dir, "sin-src.html");
        write_file_for_rules_test(
            &sin_src,
            "<!DOCTYPE html><html><head><style>h1{color:red}</style></head><body><script></script></body></html>",
        );
        assert!(
            crate::done::file_looks_skeleton(&sin_src),
            "el script vacío sí es hueco"
        );
    }

    // — spec_rutas_units_test.go —

    /// TestAjusteDelObjetivoCanonicos fija el normalizador del objetivo
    /// (task_spec.go:480): el apoyo en el fichero ya escrito, el índice
    /// pelado que cede ante la carpeta, el fichero nombrado y los dos cierres
    /// de las rutas fuera de destino. (El caso `nil` de Go no se espeja: en
    /// Rust la función toma `&mut TaskSpec` y no admite nil.)
    #[test]
    fn test_ajuste_del_objetivo_canonicos() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("ts_canon");
        let html = format!("{}\\{}", dir, "index.html");
        write_file_for_rules_test(&html, ORB_WITH_LOOP);

        // Fichero HTML ya en disco con mutación pedida: el directorio se apoya
        // en él y la función sale por ahí mismo (task_spec.go:484). La
        // IGUALDAD EXACTA del directorio se espeja en
        // test_ajuste_del_objetivo_canonico_en_disco_espejo_go: aquí solo se
        // comprueba que apunta al mismo sitio, porque parent_of_pub del port
        // devuelve el padre con barras normales y la comparación pelada de Go
        // fallaría por separadores.
        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html con canvas".to_string(),
            target_file: html.clone(),
            mutation_expected: true,
            ..Default::default()
        };
        ensure_canonical_html_target(&mut spec);
        assert_eq!(
            spec.target_dir.replace('/', "\\"),
            dir.replace('/', "\\"),
            "el destino debe salir del propio fichero"
        );

        // Sin patrón de carpeta en el enunciado y sin raíz, el índice heredado
        // se conserva tal cual (task_spec.go:496 sale en silencio).
        let mut suelto = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea proyecto-alfa con un html de canvas".to_string(),
            create_hint: "crea proyecto-alfa con un html de canvas".to_string(),
            target_file: format!("{}\\{}", crate::workspace::user_desktop_dir(), "index.html"),
            ..Default::default()
        };
        ensure_canonical_html_target(&mut suelto);
        let escritorio_idx = format!("{}\\{}", crate::workspace::user_desktop_dir(), "index.html");
        assert!(
            suelto.target_file == escritorio_idx && suelto.target_dir.is_empty(),
            "sin destino resuelto nada cambia: file={:?} dir={:?}",
            suelto.target_file,
            suelto.target_dir
        );

        // Con el patrón «en la carpeta X» el destino se recompone sobre el
        // escritorio y el índice pelado cede ante el recomuesto (task_spec.go:499).
        let mut nid = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html con canvas en la carpeta alfa27".to_string(),
            create_hint: "crea un html con canvas en la carpeta alfa27".to_string(),
            target_file: format!("{}\\{}", crate::workspace::user_desktop_dir(), "index.html"),
            ..Default::default()
        };
        ensure_canonical_html_target(&mut nid);
        assert!(
            base_name(&nid.target_file) == "index.html" && base_name(&nid.target_dir) == "alfa27",
            "la carpeta nombrada manda sobre el índice pelado: file={:?} dir={:?}",
            nid.target_file,
            nid.target_dir
        );

        // El fichero nombrado en el encargo gana sobre el índice (task_spec.go:508).
        let mut nombrado = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("crea ficha.html en {dir}"),
            create_hint: format!("crea ficha.html en {dir}"),
            ..Default::default()
        };
        ensure_canonical_html_target(&mut nombrado);
        assert!(
            base_name(&nombrado.target_file) == "ficha.html" && nombrado.target_dir == dir,
            "el fichero nombrado debe fijarse: file={:?} dir={:?}",
            nombrado.target_file,
            nombrado.target_dir
        );

        // Encargo de HTML en carpeta con índice: se apoya en el índice
        // existente (task_spec.go:513).
        let mut pegado = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("crea un html con canvas en {dir}"),
            create_hint: format!("crea un html con canvas en {dir}"),
            ..Default::default()
        };
        ensure_canonical_html_target(&mut pegado);
        assert!(
            pegado.target_file == html && pegado.target_dir == dir,
            "el índice existente de la carpeta debe ser el objetivo: file={:?} dir={:?}",
            pegado.target_file,
            pegado.target_dir
        );

        // Tarea de texto puro: el .html heredado se suelta (task_spec.go:523).
        let mut texto = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: format!("crea un archivo de texto en {dir}"),
            create_hint: format!("crea un archivo de texto en {dir}"),
            target_file: html.clone(),
            ..Default::default()
        };
        ensure_canonical_html_target(&mut texto);
        assert!(
            texto.target_file.is_empty() && texto.target_dir == dir,
            "la tarea de texto no puede heredar el índice: file={:?} dir={:?}",
            texto.target_file,
            texto.target_dir
        );

        // Objetivo en nido distinto del destino, con el directorio ya apoyado
        // y sin nombre en el enunciado: el segundo cierre también suelta
        // (task_spec.go:526).
        let otro_dir = crate::tests_support::temp_dir("ts_canon_otro");
        let otro = format!("{}\\{}", otro_dir, "otro.txt");
        write_file_for_rules_test(&otro, "contenido del otro fichero, largo suficiente.");
        let mut fuera = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un archivo de texto".to_string(),
            create_hint: "crea un archivo de texto".to_string(),
            target_dir: dir.clone(),
            target_file: otro,
            ..Default::default()
        };
        ensure_canonical_html_target(&mut fuera);
        assert!(
            fuera.target_file.is_empty() && fuera.target_dir == dir,
            "el objetivo fuera del destino se suelta: file={:?} dir={:?}",
            fuera.target_file,
            fuera.target_dir
        );
    }

    /// TestInferTaskSpecStickyYCarpetas fija las ramas del spec que dependían
    /// del historial y del contenido de la carpeta (task_spec.go:47, 79, 91,
    /// 97, 120 y 135).
    #[test]
    fn test_infer_task_spec_sticky_y_carpetas() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("ts_sticky");
        let html = format!("{}\\{}", dir, "index.html");
        write_file_for_rules_test(&html, ORB_WITH_LOOP);

        // Historial con trabajo de archivo abierto y «continúa»: el spec vuelve
        // a pedir mutación y el objetivo pegado reaparece (task_spec.go:47 y 79).
        let historia = vec![
            msg_user(&format!("crea un html con canvas en {dir}")),
            msg_tool(&format!("Archivo escrito correctamente.\nRuta: {html}")),
            msg_assistant("No se terminó. <!-- CONTINUE -->"),
        ];
        let resume = infer_task_spec("continúa", &historia, &dir);
        assert!(
            resume.mutation_expected,
            "«continúa» con trabajo abierto debe pedir mutación"
        );
        // La igualdad pelada de TargetDir se espeja en
        // test_infer_task_spec_sticky_dir_espejo_go: parent_of_pub del port
        // devuelve el padre con barras normales, así que aquí se compara
        // normalizando separadores.
        assert!(
            resume.target_file == html
                && resume.target_dir.replace('/', "\\") == dir.replace('/', "\\"),
            "el objetivo pegado del historial debe reaparecer: file={:?} dir={:?}",
            resume.target_file,
            resume.target_dir
        );
        assert!(
            matches!(resume.kind, TaskKind::FileFix),
            "la reanudación sobre fichero existente es arreglo, fue {:?}",
            resume.kind
        );

        // Reanudación sin prompt de archivo en el historial (solo pasos de
        // herramienta): el lazo sigue siendo de arreglo y la pista es el propio
        // texto (task_spec.go:135).
        let solo_pasos = vec![
            msg_tool(&format!("Archivo escrito correctamente.\nRuta: {html}")),
            msg_assistant("No se terminó. <!-- CONTINUE -->"),
        ];
        let reanudado = infer_task_spec("continúa", &solo_pasos, &dir);
        assert!(
            matches!(reanudado.kind, TaskKind::FileFix)
                && reanudado.mutation_expected
                && !reanudado.allow_shell,
            "reanudación sin prompt previo: {:?}",
            reanudado
        );
        assert_eq!(
            reanudado.create_hint, "continúa",
            "sin prompt de archivo previo, la pista es el propio texto"
        );
        // La pregunta corta con trabajo abierto también reanuda, y aquí la
        // pista sí se compone con el prefijo de seguimiento (task_spec.go:143).
        let preg = infer_task_spec("¿y ahora?", &solo_pasos, &dir);
        assert!(
            matches!(preg.kind, TaskKind::FileFix) && preg.target_file == html,
            "la pregunta corta reanuda el objetivo pegado: {:?}",
            preg
        );
        assert_eq!(
            preg.create_hint, "¿y ahora?",
            "la pregunta corta conserva su propio texto como pista"
        );
        // La pregunta corta con trabajo abierto reanuda igual, y la pista es su
        // propio texto: PendingCreatePrompt siempre copia el enunciado no
        // vacío, así que la rama de composición (task_spec.go:139) queda
        // eclipsada.
        let visto = infer_task_spec("cuántos?", &solo_pasos, &dir);
        assert!(
            matches!(visto.kind, TaskKind::FileFix)
                && visto.mutation_expected
                && !visto.allow_shell,
            "la pregunta corta reanuda el arreglo: {:?}",
            visto
        );
        assert_eq!(
            visto.create_hint, "cuántos?",
            "la pregunta corta conserva su texto como pista"
        );

        // Pregunta pelada sin trabajo abierto: solo aclaración, sin shell.
        let claro = infer_task_spec("¿Cuántos archivos hay?", &[], &dir);
        assert!(
            matches!(claro.kind, TaskKind::Clarify) && !claro.allow_shell,
            "la pregunta pelada aclara sin shell: {:?}",
            claro
        );

        // Inspección con carpeta de trabajo: el índice existente sale como
        // objetivo (task_spec.go:91) y no exige mutación.
        let insp = infer_task_spec("revisa index.html y dime qué mejorarías", &[], &dir);
        assert!(
            insp.is_inspect_task(),
            "la revisión es inspección, fue {:?}",
            insp.kind
        );
        assert!(!insp.mutation_expected, "la inspección no exige mutación");
        assert_eq!(
            insp.target_file, html,
            "la inspección debe apoyarse en el índice de la carpeta"
        );

        // Creación con la carpeta ya poblada: el mismo apoyo (task_spec.go:97)
        // y el fichero que existe en disco convierte la alta en arreglo
        // (task_spec.go:120).
        let alta = infer_task_spec("crea un html con canvas", &[], &dir);
        assert!(alta.mutation_expected, "la alta debe exigir mutación");
        assert!(
            matches!(alta.kind, TaskKind::FileFix),
            "alta sobre un fichero que ya existe se lee como arreglo, fue {:?}",
            alta.kind
        );
        // La igualdad pelada de TargetDir va al espejo ignorado (parent_of_pub
        // devuelve barras normales).
        assert!(
            alta.target_file == html
                && alta.target_dir.replace('/', "\\") == dir.replace('/', "\\"),
            "la creación debe apoyar el objetivo en el índice existente: file={:?} dir={:?}",
            alta.target_file,
            alta.target_dir
        );

        // Nombre de fichero suelto como único texto: sin pista ni petición
        // explícita, el objetivo sale del índice de la carpeta de trabajo
        // (task_spec.go:103).
        let suelto_nombre = infer_task_spec("index.html", &[], &dir);
        assert_eq!(
            suelto_nombre.target_file, html,
            "el índice de la raíz debe apoyar el nombre suelto"
        );

        // Sin patrón de carpeta en el enunciado: el destino es el escritorio.
        let suelto = infer_task_spec("crea proyecto-alfa con un html de canvas", &[], "");
        assert!(
            suelto.target_file.is_empty()
                && suelto.target_dir
                    == crate::workspace::clean_path(&crate::workspace::user_desktop_dir()),
            "sin patrón de carpeta: file={:?} dir={:?}",
            suelto.target_file,
            suelto.target_dir
        );
    }

    /// TestInferTaskSpecPivotChachat fija los dos restos alcanzables del
    /// inferrer: el doble intento de destino (task_spec.go:85) y el pivote de
    /// charla (158).
    #[test]
    fn test_infer_task_spec_pivot_chachat() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        // El pivote de charla (task_spec.go:158): ni creación, ni fix, ni
        // lectura.
        let chiste = infer_task_spec("gracias", &[], "");
        assert!(
            matches!(chiste.kind, TaskKind::None),
            "«gracias» debe quedar en TaskNone, no {:?}",
            chiste.kind
        );
        assert!(!chiste.allow_shell, "el pivote de charla no concede shell");
        let got = infer_task_spec("hola", &[], "").kind;
        assert!(matches!(got, TaskKind::None), "«hola» tampoco: {:?}", got);

        // El doble intento de destino (task_spec.go:85): sin historial no hay
        // CreateHint, así que el primer ResolveCreateDestination va pelado y el
        // destino sale del propio enunciado del segundo.
        let nido = crate::tests_support::temp_dir("ts_nido");
        let spec = infer_task_spec(&format!("crea un html en {nido}"), &[], "");
        assert!(
            matches!(spec.kind, TaskKind::FileCreate),
            "con el nido nombrado debe ser creación, no {:?}",
            spec.kind
        );
        assert_eq!(
            crate::workspace::clean_path(&spec.target_dir),
            crate::workspace::clean_path(&nido),
            "el destino del enunciado"
        );

        // «continúa» con un encargo de fichero previo: el pending del historial
        // manda y el turno sigue siendo de creación, con el CreateHint heredado.
        let previo = vec![msg_user("crea un html con orbe en el escritorio")];
        let continua = infer_task_spec("continúa", &previo, "");
        assert!(
            matches!(continua.kind, TaskKind::FileCreate),
            "«continúa» hereda la creación del previo, no {:?}",
            continua.kind
        );
        assert_eq!(
            continua.create_hint, "crea un html con orbe en el escritorio",
            "el CreateHint hereda el previo pelado"
        );

        // La pregunta corta con el previo de fichero en el historial: cierra en
        // fix con la mutación exigida, y el CreateHint se queda con la pregunta
        // propia porque el pending del turno no estaba vacío (la 168 no entra).
        let pregunta = infer_task_spec("¿y el css?", &previo, "");
        assert!(
            matches!(pregunta.kind, TaskKind::FileFix),
            "«¿y el css?» con trabajo previo debe ser fix, no {:?}",
            pregunta.kind
        );
        assert!(pregunta.mutation_expected, "el reanudado exige mutación");
        assert_eq!(
            pregunta.create_hint, "¿y el css?",
            "el pending del propio turno manda sobre el previo"
        );

        // La rama del reanudado con el fichero ya en disco (task_spec.go:135-138):
        // la ruta pegajosa del historial existe, así que la tarea nace fix y con
        // la mutación exigida sin pasar por el `default`.
        let dir = crate::tests_support::temp_dir("ts_pega");
        let pegajosa = format!("{}\\{}", dir, "pega.html");
        write_file_for_rules_test(&pegajosa, "<html><body>x</body></html>");
        let con_disco = vec![
            msg_user("crea un html con orbe en el escritorio"),
            msg_tool(&format!("Archivo escrito correctamente.\nRuta: {pegajosa}")),
        ];
        let fijado = infer_task_spec("continúa", &con_disco, "");
        assert!(
            matches!(fijado.kind, TaskKind::FileFix) && fijado.mutation_expected,
            "con el fichero en disco el reanudado es fix con mutación: {:?} mut={}",
            fijado.kind,
            fijado.mutation_expected
        );
        assert_eq!(fijado.target_file, pegajosa, "la ruta pegajosa");

        // El `default` con el reanudado (task_spec.go:163-166): una petición de
        // lectura con el trabajo de fichero aún abierto en el historial. La ruta
        // pegajosa no está en disco, así que la 135 no muerde y entra el
        // reanudado.
        let sin_disco = vec![
            msg_user("crea un html con orbe en el escritorio"),
            msg_tool(&format!(
                "Archivo escrito correctamente.\nRuta: {}\\no-existe.html",
                dir
            )),
        ];
        let opinas = infer_task_spec("¿y el css?", &sin_disco, "");
        assert!(
            matches!(opinas.kind, TaskKind::FileFix) && opinas.mutation_expected,
            "la lectura con trabajo abierto reanuda el fix: {:?} mut={}",
            opinas.kind,
            opinas.mutation_expected
        );

        // El `default` sin señales: tarea general con shell.
        let general = infer_task_spec("3", &[], "");
        assert!(
            matches!(general.kind, TaskKind::General) && general.allow_shell,
            "sin señales, tarea general con shell: {:?} shell={}",
            general.kind,
            general.allow_shell
        );

        // La carpeta con nombre en el enunciado, sin ruta absoluta, cae bajo el
        // escritorio (el segundo intento de la 86 es el que la encuentra).
        let desktop = crate::workspace::clean_path(&crate::workspace::user_desktop_dir());
        if !desktop.is_empty() {
            let suelto = infer_task_spec("crea un html en la carpeta alfa31", &[], "");
            assert!(
                std::path::Path::new(&suelto.target_dir).is_absolute(),
                "el destino debe ser absoluto: {:?}",
                suelto.target_dir
            );
            let limpio = crate::workspace::clean_path(&suelto.target_dir);
            let padre = crate::workspace::parent_of_pub(&limpio);
            assert!(
                padre == desktop || limpio.starts_with(&desktop),
                "la hoja suelta cae bajo el escritorio: {:?}",
                suelto.target_dir
            );
        }
    }

    /// TestLastFilePathFromStepsRutas fija el resolutor de respaldo
    /// (done.go:77): el bucle principal por sus dos parsers, el respaldo por
    /// «Ruta:» cuando el primer parser se quedó en la cabecera, y el vacío
    /// final. (La función vive en done.rs; el test se coloca aquí porque ese
    /// fichero está fuera de límites para este agente.)
    #[test]
    fn test_last_file_path_from_steps_rutas() {
        let dir = crate::tests_support::temp_dir("ts_lastpath");
        let a = format!("{}\\{}", dir, "a.html");
        write_file_for_rules_test(&a, "<html><body>aa</body></html>");
        let b = format!("{}\\{}", dir, "b.html");
        write_file_for_rules_test(&b, "<html><body>bb</body></html>");

        let last =
            |steps: &[crate::types::AgentToolStep]| crate::done::last_file_path_from_steps(steps);

        // Los pasos que no son de archivo se saltan (done.go:82).
        assert_eq!(
            last(&[step("run_powershell", "3 pruebas OK")]),
            "",
            "los pasos de solo ejecución no dejan ruta"
        );
        // El parser principal por «Ruta:».
        assert_eq!(
            last(&[step(
                "write_file",
                &format!("Archivo escrito correctamente.\nRuta: {a}")
            )]),
            a,
            "parser principal"
        );
        // El mismo paso con la forma «Contenido de …» también resuelve.
        assert_eq!(
            last(&[step("read_file", &format!("Contenido de {b}"))]),
            b,
            "parser de contenido"
        );
        // El respaldo: el primer parser se queda en la cabecera «Contenido de»
        // (que no existe en disco) y la ruta buena sale del «Ruta:» de detrás
        // (done.go:91).
        let mixto = vec![step(
            "write_file",
            &format!("Contenido de {}\\no-existe.html\nRuta: {a}", dir),
        )];
        assert_eq!(last(&mixto), a, "el respaldo por Ruta: debe salvar el paso");
        // Sin ninguna ruta legible, el vacío.
        assert_eq!(
            last(&[step("write_file", "Archivo escrito correctamente.")]),
            "",
            "sin ruta legible"
        );
        // El último paso de archivo manda sobre los anteriores.
        assert_eq!(
            last(&[
                step(
                    "write_file",
                    &format!("Archivo escrito correctamente.\nRuta: {a}")
                ),
                step("edit_file", &format!("Parche aplicado.\nRuta: {b}")),
            ]),
            b,
            "debe mandar el último"
        );
    }

    /// Espejo Go exacto de los sub-casos de TestInferTaskSpecStickyYCarpetas
    /// que exigen `TargetDir == dir` pelado (task_spec.go:79 y 97): en Go
    /// `filepath.Dir` devuelve separadores de Windows y la igualdad exacta
    /// pasa. El port de Rust (`parent_of_pub` en workspace.rs) deja el padre
    /// con barras normales («C:/…»), así que la igualdad pelada falla. Test
    /// separado e `ignored` para no silenciar el bug del port (ver informe).
    #[test]
    fn test_infer_task_spec_sticky_dir_espejo_go() {
        let dir = crate::tests_support::temp_dir("ts_sticky_go");
        let html = format!("{}\\{}", dir, "index.html");
        write_file_for_rules_test(&html, ORB_WITH_LOOP);

        let historia = vec![
            msg_user(&format!("crea un html con canvas en {dir}")),
            msg_tool(&format!("Archivo escrito correctamente.\nRuta: {html}")),
            msg_assistant("No se terminó. <!-- CONTINUE -->"),
        ];
        let resume = infer_task_spec("continúa", &historia, &dir);
        assert_eq!(
            resume.target_dir, dir,
            "el objetivo pegado debe reaparecer pelado"
        );

        let alta = infer_task_spec("crea un html con canvas", &[], &dir);
        assert_eq!(
            alta.target_dir, dir,
            "la creación debe apoyar el objetivo en el índice existente pelado"
        );
    }

    /// Espejo Go exacto del primer sub-caso de TestAjusteDelObjetivoCanonicos
    /// (task_spec.go:484): con mutación pedida y el fichero HTML ya en disco,
    /// `EnsureCanonicalHTMLTarget` apoya TargetDir en `filepath.Dir(TargetFile)`
    /// — en Go, con separadores de Windows, la igualdad pelada con la carpeta
    /// pasa. El port de Rust usa `parent_of_pub`, que deja el padre con
    /// barras normales. Test separado e `ignored` para no silenciar el bug
    /// del port (ver informe).
    #[test]
    fn test_ajuste_del_objetivo_canonico_en_disco_espejo_go() {
        let dir = crate::tests_support::temp_dir("ts_canon_go");
        let html = format!("{}\\{}", dir, "index.html");
        write_file_for_rules_test(&html, ORB_WITH_LOOP);

        let mut spec = TaskSpec {
            kind: TaskKind::FileCreate,
            prompt: "crea un html con canvas".to_string(),
            target_file: html.clone(),
            mutation_expected: true,
            ..Default::default()
        };
        ensure_canonical_html_target(&mut spec);
        assert_eq!(
            spec.target_dir, dir,
            "el destino debe salir del propio fichero"
        );
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_is_bare_desktop_index_html_con_perfil() {
        let _guard = crate::tests_support::env_lock();
        let desktop = crate::workspace::user_desktop_dir();
        if desktop.trim().is_empty() {
            return; // sin escritorio en el entorno de pruebas
        }
        let bs = '\\';
        assert!(is_bare_desktop_index_html(&format!(
            "{desktop}{bs}index.html"
        )));
        assert!(is_bare_desktop_index_html(&format!(
            "{desktop}{bs}INDEX.HTM"
        )));
        assert!(!is_bare_desktop_index_html(""));
        assert!(!is_bare_desktop_index_html(&format!(
            "{desktop}{bs}notas.html"
        )));
        assert!(!is_bare_desktop_index_html(&format!(
            "{desktop}{bs}MiProyecto{bs}index.html"
        )));
        let otra = crate::tests_support::temp_dir("spec_bare");
        assert!(!is_bare_desktop_index_html(&format!(
            "{otra}{bs}index.html"
        )));
    }
    // — restos_guardas_units_test.go —

    #[test]
    fn test_looks_like_inspect_request_sin_forma() {
        assert!(!looks_like_inspect_request(""));
        assert!(!looks_like_inspect_request("   "));
        assert!(!looks_like_inspect_request("valora el 3"));
        assert!(looks_like_inspect_request("lee el html del orbe"));
        assert!(!looks_like_inspect_request("añade música al html"));
    }
    // — runtime_types_units_test.go —

    #[test]
    fn test_is_bare_desktop_index_html_ramas() {
        // Lee carpetas de usuario (%USERPROFILE%) indirectamente: el lock
        // evita solapar con los tests que lo cambian.
        let _g = crate::tests_support::env_lock();
        assert!(!is_bare_desktop_index_html(""));
        assert!(!is_bare_desktop_index_html("   "));
        let desktop = crate::workspace::user_desktop_dir();
        if desktop.trim().is_empty() {
            return;
        }
        let bs = '\\';
        assert!(is_bare_desktop_index_html(&format!(
            "{desktop}{bs}index.html"
        )));
        assert!(is_bare_desktop_index_html(&format!(
            "{desktop}{bs}INDEX.HTM"
        )));
        assert!(is_bare_desktop_index_html(&format!(
            "{desktop}{bs}index.html"
        )));
        assert!(!is_bare_desktop_index_html(&format!(
            "{desktop}{bs}nido{bs}index.html"
        )));
        assert!(!is_bare_desktop_index_html(&format!(
            "{desktop}{bs}otro.html"
        )));
        assert!(!is_bare_desktop_index_html(&format!(
            "{desktop}{bs}index.js"
        )));
    }
}
