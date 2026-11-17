//! Papelera y deteición de borráos permanentes, port 1:1 de
//! `Estarus/internal/estarus/infra/recycle_bin.go`.

use regex::Regex;

fn re_ps_remove_item() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)Remove-Item(?:\s+-[A-Za-z]+(?:\:\S+)?|\s+-[A-Za-z]+)*\s+(?:-LiteralPath\s+|-Path\s+|)?(?:"([^"]+)"|'([^']+)'|([^\s;|&]+))"#,
        )
        .unwrap()
    })
}

fn re_cmd_delete() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?:del|erase|rd|rmdir)\b(?:\s+/[a-z]+)*\s+(?:"([^"]+)"|'([^']+)'|([^\s&|]+))"#,
        )
        .unwrap()
    })
}

fn re_unix_rm() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)\brm\b(?:\s+-[a-zA-Z]+)*\s+(?:"([^"]+)"|'([^']+)'|([^\s;|&]+))"#).unwrap()
    })
}

fn re_leading_del() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(^|[;&|\n])\s*(del|erase|rd|rmdir)\b").unwrap())
}

fn re_leading_rm() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(^|[;&|\n])\s*rm\b").unwrap())
}

/// Detecta los borráos permanentes del shell.
pub fn looks_like_permanent_delete_command(command: &str) -> bool {
    let c = command.trim();
    if c.is_empty() {
        return false;
    }
    let lower = c.to_lowercase();
    if lower.contains("git rm") || lower.contains("git clean") {
        return false;
    }
    if lower.contains("remove-item") || lower.contains(" ri ") {
        return true;
    }
    if re_leading_del().is_match(lower.as_str()) {
        return true;
    }
    if re_leading_rm().is_match(lower.as_str()) {
        return true;
    }
    false
}

/// Saca los destinos de les órdenes de borráu. Los dos aduydas de rutes los
/// inxecta'l bridge pa nun crear ciclu d'importación.
pub fn extract_delete_targets_from_shell(
    command: &str,
    expand_user_path: &dyn Fn(String) -> String,
    relocate_path_to_turn_root: &dyn Fn(String) -> String,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let add = |raw: &str, seen: &mut Vec<String>, out: &mut Vec<String>| {
        let raw = raw.trim().trim_matches(|c| c == '"' || c == '\'');
        let raw = raw.trim_end_matches([';', ',']);
        if raw.is_empty() || raw == "." || raw == ".." || raw.starts_with('-') {
            return;
        }
        let path = relocate_path_to_turn_root(expand_user_path(raw.to_string()));
        if path.is_empty() || seen.iter().any(|s| s == &path.to_lowercase()) {
            return;
        }
        seen.push(path.to_lowercase());
        out.push(path);
    };
    for re in [re_ps_remove_item(), re_cmd_delete(), re_unix_rm()] {
        for caps in re.captures_iter(command) {
            for i in 1..=3 {
                if let Some(m) = caps.get(i) {
                    let s = m.as_str();
                    if !s.trim().is_empty() {
                        add(s, &mut seen, &mut out);
                        break;
                    }
                }
            }
        }
    }
    out
}

/// Formata'l resulto d'un unviu a la Papelera.
pub fn recycle_bin_success_message(path: &str, is_dir: bool) -> String {
    let kind = if is_dir { "carpeta" } else { "archivo" };
    let name = std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    format!(
        "Enviado a la Papelera de reciclaje ({kind} «{name}»).\nRuta original: {path}\nNo se ha borrado de forma permanente: el usuario puede restaurarlo o vaciar la Papelera."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_looks_like_permanent_delete_command() {
        for c in [
            r#"Remove-Item -LiteralPath "C:\a.txt""#,
            "1; ri -Force",
            r"del /Q C:\a.txt",
            "erase a.txt",
            r"rd /s /q C:\x",
            r"rmdir C:\x",
            "echo hola; rm -f a.txt",
        ] {
            assert!(
                looks_like_permanent_delete_command(c),
                "{c:?} ye borráu permanente"
            );
        }
        for c in [
            "",
            "   ",
            "git rm --cached x",
            "git clean -fd",
            "Get-Process",
            "Write-Host hola",
        ] {
            assert!(
                !looks_like_permanent_delete_command(c),
                "{c:?} nun ye borráu permanente"
            );
        }
    }

    #[test]
    fn test_extract_delete_targets_from_shell() {
        let expand = |p: String| -> String {
            if let Some(rest) = p.strip_prefix('~') {
                let rest = rest.trim_start_matches('/');
                return format!(r"C:\root\{rest}").replace('/', "\\");
            }
            p
        };
        let relocate = |p: String| -> String { p };

        let cmds = r#"Remove-Item -LiteralPath "C:\a.txt"; del /Q C:\b.txt; rm -f C:\c.txt ~"#;
        let got = extract_delete_targets_from_shell(cmds, &expand, &relocate);
        // Cada matcher captura un solu destín, asina que'l «~» tres el primeru cai.
        assert_eq!(got, vec![r"C:\a.txt", r"C:\b.txt", r"C:\c.txt"]);

        // El segundu destín del `rm` sal na so propia órden, y la aduyda tresforma'l «~».
        let got = extract_delete_targets_from_shell("rm -f ~/nota.md", &expand, &relocate);
        assert_eq!(got, vec![r"C:\root\nota.md"]);

        // Les flagues (-f), el «.» y los duplicaos nun salen; les comilles se limpian.
        let got =
            extract_delete_targets_from_shell(r"rm -rf 'C:\d.txt' . C:\d.txt", &expand, &relocate);
        assert_eq!(got, vec![r"C:\d.txt"]);

        // Una aduyda que devuelve cadena baleira tamién se descarta.
        let empty = |_p: String| -> String { String::new() };
        let got = extract_delete_targets_from_shell("rm x", &empty, &relocate);
        assert!(got.is_empty());
    }

    #[test]
    fn test_recycle_bin_success_message() {
        let file = recycle_bin_success_message(r"C:\proyeutu\nota.md", false);
        assert!(file.contains("(archivo «nota.md»)",));
        assert!(file.contains(r"Ruta original: C:\proyeutu\nota.md"));
        assert!(file.contains("restaurarlo"));
        let dir = recycle_bin_success_message(r"C:\proyeutu\carpeta", true);
        assert!(dir.contains("(carpeta «carpeta»)",));
    }
}
