//! Grep y find sobre el disco, port de
//! `Estarus/internal/estarus/agent_grep_find.go`. R35: las rutas relativas se
//! apoyan en la raíz del TURNO (del TurnContext), no en la pista global.

use std::io::BufRead;
use std::path::Path;

use estarus_rules::natives::{string_arg, NATIVE_TOOL_FIND, NATIVE_TOOL_GREP};
use estarus_rules::types::AgentToolStep;
use estarus_rules::workspace::expand_user_path;

use super::native_tools::{bool_arg, default_tool_search_path, int_arg, tool_fail};
use super::policy::relocate_path_to_root;
use super::TurnContext;

pub const GREP_DEFAULT_LIMIT: i32 = 100;
/// Los modelos pasan limit:10 a menudo; las búsquedas siguen inspeccionables.
pub const GREP_MIN_LIMIT: i32 = 40;
pub const GREP_MAX_LINE_CHARS: usize = 500;
pub const GREP_MAX_OUTPUT_BYTES: usize = 50 * 1024;
pub const FIND_DEFAULT_LIMIT: i32 = 1000;
pub const FIND_MAX_OUTPUT_BYTES: usize = 50 * 1024;
pub const MAX_TRAILING_SEARCHES_BEFORE_NUDGE: i32 = 8;

const SKIP_DIR_NAMES: [&str; 12] = [
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    ".next",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    "venv",
    ".cache",
    ".turbo",
];

/// `expandUserPathCtxFree` con TurnContext.
fn expand_user_path_ctx(ctx: &TurnContext, raw: &str) -> String {
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => {
            estarus_rules::workspace::expand_user_path_root(raw, &root)
        }
        _ => expand_user_path(raw),
    }
}

/// `relocatePathToRootCtxFree` con TurnContext: sin raíz sembrada, la pista
/// global (semántica vieja).
fn relocate_path_ctx(ctx: &TurnContext, path: &str) -> String {
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => relocate_path_to_root(&root, path),
        _ => crate::stores::permission_rules::relocate_path_to_turn_root(path),
    }
}

fn default_search_path_ctx(ctx: &TurnContext) -> String {
    match ctx.turn_root() {
        Some(root) if !root.is_empty() => root,
        _ => default_tool_search_path(),
    }
}

/// `executeGrepToolContext`.
pub fn execute_grep_tool(
    ctx: &TurnContext,
    args: &serde_json::Map<String, serde_json::Value>,
) -> AgentToolStep {
    let pattern = string_arg(
        args,
        &[
            "pattern",
            "query",
            "q",
            "text",
            "texto",
            "search",
            "search_term",
            "term",
            "patron",
            "regex",
        ],
    );
    if pattern.is_empty() {
        // Respaldo robusto: un grep con solo un glob pasa a find para que el
        // turno siga sin error duro en el rejistro.
        let fallback_glob = string_arg(args, &["glob", "include", "file_glob", "filename_glob"]);
        if !fallback_glob.trim().is_empty() {
            let mut find_args = serde_json::Map::new();
            find_args.insert("pattern".into(), serde_json::Value::String(fallback_glob));
            find_args.insert(
                "path".into(),
                serde_json::Value::String(string_arg(args, &["path", "ruta", "dir", "directory"])),
            );
            find_args.insert(
                "limit".into(),
                serde_json::Value::from(int_arg(args, FIND_DEFAULT_LIMIT, &["limit", "max"])),
            );
            return execute_find_tool(ctx, &find_args);
        }
        return AgentToolStep {
            name: NATIVE_TOOL_GREP.to_string(),
            title: "Buscar en archivos".to_string(),
            content: "Búsqueda omitida: faltó el patrón de texto (pattern/query).".to_string(),
            ..Default::default()
        };
    }
    let mut search_path = relocate_path_ctx(
        ctx,
        &expand_user_path_ctx(
            ctx,
            &string_arg(args, &["path", "ruta", "dir", "directory"]),
        ),
    );
    if search_path.is_empty() {
        search_path = default_search_path_ctx(ctx);
    }
    let glob_pat = string_arg(args, &["glob", "include"]).trim().to_string();
    let ignore_case = bool_arg(args, &["ignore_case", "ignoreCase", "i"]);
    let literal = bool_arg(args, &["literal", "fixed"]);
    let context_n = int_arg(args, 0, &["context", "C"]);
    let mut limit = int_arg(args, GREP_DEFAULT_LIMIT, &["limit", "max"]);
    if limit < 1 {
        limit = GREP_DEFAULT_LIMIT;
    }
    let limit = limit.clamp(GREP_MIN_LIMIT, GREP_DEFAULT_LIMIT);

    // El regex de Go (RE2) y el crate regex comparten sintaxis básica; el
    // QuoteMeta del literal es equivalente a regex::escape.
    let compiled = if literal {
        let esc = regex::escape(&pattern);
        regex::Regex::new(&if ignore_case {
            format!("(?i){esc}")
        } else {
            esc
        })
    } else {
        regex::Regex::new(&if ignore_case {
            format!("(?i){pattern}")
        } else {
            pattern.clone()
        })
    };
    let re = match compiled {
        Ok(r) => r,
        Err(e) => return tool_fail(NATIVE_TOOL_GREP, &format!("Regex inválido: {e}")),
    };
    let Ok(info) = std::fs::metadata(&search_path) else {
        return tool_fail(NATIVE_TOOL_GREP, "no se pudo acceder a la ruta de búsqueda");
    };

    let mut b = String::new();
    let mut matches = 0;
    let mut truncated = false;
    let mut lines_truncated = false;

    let mut scan_file = |path: &Path, rel: &str, b: &mut String| -> bool {
        let Ok(f) = std::fs::File::open(path) else {
            return true;
        };
        let reader = std::io::BufReader::with_capacity(64 * 1024, f);
        let mut ring: Vec<String> = Vec::new();
        let mut line_no = 0;
        for line in reader.lines() {
            let Ok(line) = line else { continue };
            line_no += 1;
            if line.contains('\u{FFFD}') {
                continue;
            }
            if re.is_match(&line) {
                if context_n > 0 && !ring.is_empty() {
                    let first = line_no - ring.len();
                    for (i, prev) in ring.iter().enumerate() {
                        b.push_str(&format!(
                            "{rel}:{}-{}\n",
                            first + i,
                            truncate_grep_line(prev, &mut lines_truncated)
                        ));
                    }
                    ring.clear();
                }
                b.push_str(&format!(
                    "{rel}:{line_no}:{}\n",
                    truncate_grep_line(&line, &mut lines_truncated)
                ));
                matches += 1;
                if b.len() >= GREP_MAX_OUTPUT_BYTES || matches >= limit {
                    return false;
                }
            } else if context_n > 0 {
                ring.push(line);
                if ring.len() > context_n as usize {
                    let cut = ring.len() - context_n as usize;
                    ring.drain(..cut);
                }
            }
        }
        true
    };

    if !info.is_dir() {
        let rel = Path::new(&search_path)
            .file_name()
            .map(|b| b.to_string_lossy().to_string())
            .unwrap_or_default();
        let finished = scan_file(Path::new(&search_path), &rel, &mut b);
        if !finished {
            truncated = true;
        }
    } else {
        'walk: for entry in walk_files(Path::new(&search_path)) {
            if ctx.is_cancelled() {
                break 'walk;
            }
            if truncated {
                break;
            }
            let path = entry;
            let rel = to_slash_rel(Path::new(&search_path), &path);
            let base = path
                .file_name()
                .map(|b| b.to_string_lossy().to_string())
                .unwrap_or_default();
            if !glob_pat.is_empty()
                && !match_simple_glob(&glob_pat, &base)
                && !match_simple_glob(&glob_pat, &rel)
            {
                continue;
            }
            if !scan_file(&path, &rel, &mut b) {
                truncated = true;
                break 'walk;
            }
        }
    }
    if ctx.is_cancelled() || truncated {
        // El Go corta con «Generación detenida» por ctx; el truncado devuelve
        // el aviso en el contenido (se añade más abajo).
    }
    if ctx.is_cancelled() {
        return tool_fail(NATIVE_TOOL_GREP, "Generación detenida.");
    }

    if matches == 0 {
        return AgentToolStep {
            name: NATIVE_TOOL_GREP.to_string(),
            title: "Buscar en archivos".to_string(),
            content: "No hay coincidencias.".to_string(),
            ..Default::default()
        };
    }
    let mut out = b.trim_end_matches('\n').to_string();
    if truncated {
        out += &format!("\n[Recortado: límite de {limit} coincidencias o de tamaño]");
    }
    if lines_truncated {
        out += "\n[Recortado: algunas líneas son demasiado largas]";
    }
    AgentToolStep {
        name: NATIVE_TOOL_GREP.to_string(),
        title: "Buscar en archivos".to_string(),
        content: out,
        ..Default::default()
    }
}

/// `executeFindToolContext`.
pub fn execute_find_tool(
    ctx: &TurnContext,
    args: &serde_json::Map<String, serde_json::Value>,
) -> AgentToolStep {
    let pattern = string_arg(args, &["pattern", "glob", "query"]);
    if pattern.is_empty() {
        return tool_fail(NATIVE_TOOL_FIND, "Falta pattern (glob).");
    }
    let mut search_path = relocate_path_ctx(
        ctx,
        &expand_user_path_ctx(
            ctx,
            &string_arg(args, &["path", "ruta", "dir", "directory"]),
        ),
    );
    if search_path.is_empty() {
        search_path = default_search_path_ctx(ctx);
    }
    let mut limit = int_arg(args, FIND_DEFAULT_LIMIT, &["limit", "max"]);
    if limit < 1 {
        limit = FIND_DEFAULT_LIMIT;
    }
    let Ok(info) = std::fs::metadata(&search_path) else {
        return tool_fail(NATIVE_TOOL_FIND, "no se pudo acceder a la ruta de búsqueda");
    };
    if !info.is_dir() {
        return tool_fail(NATIVE_TOOL_FIND, "path debe ser un directorio");
    }

    let mut b = String::new();
    let mut count = 0;
    let mut truncated = false;
    for path in walk_files(Path::new(&search_path)) {
        if ctx.is_cancelled() {
            break;
        }
        if truncated {
            break;
        }
        let rel = to_slash_rel(Path::new(&search_path), &path);
        let base = path
            .file_name()
            .map(|b| b.to_string_lossy().to_string())
            .unwrap_or_default();
        if !match_simple_glob(&pattern, &rel) && !match_simple_glob(&pattern, &base) {
            continue;
        }
        b.push_str(&rel);
        b.push('\n');
        count += 1;
        if count >= limit || b.len() >= FIND_MAX_OUTPUT_BYTES {
            truncated = true;
            break;
        }
    }
    if ctx.is_cancelled() {
        return tool_fail(NATIVE_TOOL_FIND, "Generación detenida.");
    }

    if count == 0 {
        return AgentToolStep {
            name: NATIVE_TOOL_FIND.to_string(),
            title: "Buscar archivos".to_string(),
            content: "No se encontraron archivos.".to_string(),
            ..Default::default()
        };
    }
    let mut out = b.trim_end_matches('\n').to_string();
    if truncated {
        out += &format!("\n[Recortado: límite de {limit} resultados o de tamaño]");
    }
    AgentToolStep {
        name: NATIVE_TOOL_FIND.to_string(),
        title: "Buscar archivos".to_string(),
        content: out,
        ..Default::default()
    }
}

/// `truncateGrepLine`.
pub fn truncate_grep_line(line: &str, flagged: &mut bool) -> String {
    let runes: Vec<char> = line.chars().collect();
    if runes.len() <= GREP_MAX_LINE_CHARS {
        return line.to_string();
    }
    *flagged = true;
    let cut: String = runes[..GREP_MAX_LINE_CHARS].iter().collect();
    format!("{cut}\u{2026}")
}

/// `toSlashRel`.
pub fn to_slash_rel(root: &Path, full: &Path) -> String {
    match full.strip_prefix(root) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => full.to_string_lossy().replace('\\', "/"),
    }
}

/// `matchSimpleGlob`: soporta `*`, `?` y `**` (cualquier profundidad).
pub fn match_simple_glob(pattern: &str, name: &str) -> bool {
    let pattern = pattern.trim().replace('\\', "/");
    let name = name.replace('\\', "/");
    if pattern.is_empty() {
        return true;
    }
    if !pattern.contains("**") {
        // El `path.Match` de Go; en Rust, traducción a regex con QuoteMeta.
        return glob_regex(&pattern)
            .map(|re| re.is_match(&name))
            .unwrap_or(false)
            || glob_regex(&pattern)
                .map(|re| re.is_match(base_of(&name)))
                .unwrap_or(false);
    }
    // El `**` pasa a regex simple (case-insensitive, como en Go).
    let mut b = String::from("^");
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            b.push_str(".*");
            i += 2;
            if i < chars.len() && chars[i] == '/' {
                i += 1;
            }
            continue;
        }
        match chars[i] {
            '*' => b.push_str("[^/]*"),
            '?' => b.push_str("[^/]"),
            c => b.push_str(&regex::escape(&c.to_string())),
        }
        i += 1;
    }
    b.push('$');
    match regex::Regex::new(&format!("(?i){b}")) {
        Ok(re) => re.is_match(&name),
        Err(_) => false,
    }
}

fn base_of(name: &str) -> &str {
    match name.rfind('/') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// Traducción del glob simple (`*`/`?`) a regex anclada (paridad de
/// `filepath.Match` de Go para los casos usados por las herramientas).
fn glob_regex(pattern: &str) -> Option<regex::Regex> {
    let mut b = String::from("^");
    for c in pattern.chars() {
        match c {
            '*' => b.push_str("[^/]*"),
            '?' => b.push_str("[^/]"),
            '[' | ']' | '\\' | '^' | '$' | '.' | '|' | '(' | ')' | '{' | '}' | '+' => {
                b.push_str(&regex::escape(&c.to_string()))
            }
            c => b.push(c),
        }
    }
    b.push('$');
    regex::Regex::new(&b).ok()
}

/// El recorrido de `filepath.WalkDir` en orden léxico por directorio.
fn walk_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut dirs: Vec<std::path::PathBuf> = Vec::new();
        let mut files: Vec<std::path::PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if SKIP_DIR_NAMES.contains(&name.as_str()) {
                    continue;
                }
                dirs.push(path);
            } else if path.is_file() {
                files.push(path);
            }
        }
        dirs.sort();
        files.sort();
        out.extend(files);
        stack.extend(dirs.into_iter().rev());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn args(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn test_match_simple_glob() {
        assert!(match_simple_glob("*.html", "index.html"));
        // El Go casa además por el basename: *.html vale para sub/dir/index.html.
        assert!(match_simple_glob("*.html", "sub/dir/index.html"));
        assert!(match_simple_glob("**/*.html", "sub/dir/index.html"));
        assert!(match_simple_glob("**/*.html", "index.html"));
        assert!(match_simple_glob("src/*.rs", "src/main.rs"));
        assert!(!match_simple_glob("src/*.rs", "src/sub/main.rs"));
        assert!(match_simple_glob("a?c", "abc"));
        assert!(!match_simple_glob("a?c", "abbc"));
        assert!(match_simple_glob("", "cualquiera"));
        // El match simple de Go es case-sensitive (solo el regex de ** lleva (?i)).
        assert!(
            !match_simple_glob("*.HTML", "index.Html"),
            "el match simple es case-sensitive"
        );
    }

    #[test]
    fn test_truncate_grep_line() {
        let mut flagged = false;
        assert_eq!(truncate_grep_line("corto", &mut flagged), "corto");
        assert!(!flagged);
        let larga = "x".repeat(600);
        let got = truncate_grep_line(&larga, &mut flagged);
        assert!(flagged);
        assert_eq!(got.chars().count(), GREP_MAX_LINE_CHARS + 1);
        assert!(got.ends_with('\u{2026}'));
    }

    #[test]
    fn test_execute_grep_tool() {
        let dir = temp_dir("grep_run");
        let dir = dir.replace('\\', "/");
        std::fs::write(format!("{dir}/uno.txt"), "hola eclipse\nadios\n").unwrap();
        std::fs::create_dir_all(format!("{dir}/node_modules")).unwrap();
        std::fs::write(format!("{dir}/node_modules/x.txt"), "eclipse oculto\n").unwrap();

        let ctx = TurnContext::with_identity("", "").with_turn_root(dir.as_str());
        let a = args(&[
            ("pattern", serde_json::json!("eclipse")),
            ("path", serde_json::json!(&dir)),
        ]);
        let step = execute_grep_tool(&ctx, &a);
        assert_eq!(step.title, "Buscar en archivos");
        assert!(
            step.content.contains("uno.txt:1:hola eclipse"),
            "{}",
            step.content
        );
        assert!(
            !step.content.contains("node_modules"),
            "los skip dirs se excluyen: {}",
            step.content
        );

        // Con glob filtra.
        let a = args(&[
            ("pattern", serde_json::json!("eclipse")),
            ("path", serde_json::json!(&dir)),
            ("glob", serde_json::json!("*.txt")),
        ]);
        assert!(execute_grep_tool(&ctx, &a).content.contains("uno.txt"));
        // Sin patrón: mensaje propio.
        let a = args(&[]);
        assert!(execute_grep_tool(&ctx, &a)
            .content
            .contains("Búsqueda omitida"));
        // Con solo glob → find.
        let a = args(&[
            ("glob", serde_json::json!("*.txt")),
            ("path", serde_json::json!(&dir)),
        ]);
        let step = execute_grep_tool(&ctx, &a);
        assert_eq!(
            step.title, "Buscar archivos",
            "el grep sin patrón pasa a find"
        );
        // Límite bajo se sube al mínimo (GREP_MIN_LIMIT).
        let a = args(&[
            ("pattern", serde_json::json!("eclipse")),
            ("path", serde_json::json!(&dir)),
            ("limit", serde_json::json!(5)),
        ]);
        let _ = execute_grep_tool(&ctx, &a);
    }

    #[test]
    fn test_execute_find_tool() {
        let dir = temp_dir("find_run");
        let dir = dir.replace('\\', "/");
        std::fs::write(format!("{dir}/index.html"), "<p>x</p>").unwrap();
        std::fs::create_dir_all(format!("{dir}/sub")).unwrap();
        std::fs::write(format!("{dir}/sub/otro.html"), "y").unwrap();

        let ctx = TurnContext::with_identity("", "").with_turn_root(dir.as_str());
        let a = args(&[
            ("pattern", serde_json::json!("*.html")),
            ("path", serde_json::json!(&dir)),
        ]);
        let step = execute_find_tool(&ctx, &a);
        assert!(step.content.contains("index.html"));
        assert!(step.content.contains("sub/otro.html"));
        // Sin patrón → fallo.
        assert!(execute_find_tool(&ctx, &args(&[]))
            .content
            .starts_with("Error:"));
        // Path no directorio → fallo.
        let a = args(&[
            ("pattern", serde_json::json!("*.html")),
            ("path", serde_json::json!(format!("{dir}/index.html"))),
        ]);
        assert!(execute_find_tool(&ctx, &a).content.starts_with("Error:"));
    }
}
