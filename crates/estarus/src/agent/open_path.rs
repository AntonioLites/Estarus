//! Apertura de rutas y URLs con el manejador por defecto, port de
//! `Estarus/internal/estarus/agent_open_path.go`. El lanzamiento real
//! (`startOpenPathProcess` con explorer/rundll32 y CREATE_NO_WINDOW) llega
//! con el subsistema nativo de Windows (F7); aquí el enrutado, la extracción
//! del objetivo del shell y las heurísticas de fire-and-forget.

use estarus_rules::workspace::expand_user_path;

/// El lanzamiento sustituible en pruebas (en Go, `openPathExec`).
/// `is_dir` + `target`.
pub type OpenPathExec<'a> = &'a dyn Fn(bool, &str) -> Result<(), String>;

/// `openPathInOS`: abre carpeta, fichero o URL con el manejador por defecto
/// sin esperar a que la app salga.
pub fn open_path_in_os(raw: &str, exec: OpenPathExec<'_>) -> Result<(), String> {
    let mut target = raw.trim().to_string();
    if target.is_empty() {
        return Err("ruta vacía".to_string());
    }
    let lower = target.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
    {
        return exec(false, &target);
    }
    target = expand_user_path(&target);
    let info = std::fs::metadata(&target).map_err(|e| e.to_string())?;
    if info.is_dir() {
        return exec(true, &target);
    }
    exec(false, &target)
}

/// `isFireAndForgetShellCommand`: las órdenes que abren una GUI no bloquean
/// el `CombinedOutput` hasta salir.
pub fn is_fire_and_forget_shell_command(command: &str) -> bool {
    let lower = command.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.starts_with("start ")
        || lower == "start"
        || lower.starts_with("start-process")
        || lower.starts_with("invoke-item")
        || lower.starts_with("ii ")
        || lower.starts_with("explorer ")
        || lower.starts_with("explorer.exe")
        || (lower.contains("rundll32") && lower.contains("fileprotocolhandler"))
    {
        return true;
    }
    const GUI_BINS: [&str; 9] = [
        "brave.exe",
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "opera.exe",
        "notepad.exe",
        "code.exe",
        "cursor.exe",
        "vlc.exe",
    ];
    GUI_BINS.iter().any(|bin| lower.contains(bin))
}

fn re(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).unwrap()
}

/// `extractOpenTargetFromShell`: el objetivo que el shell abrió.
pub fn extract_open_target_from_shell(command: &str) -> String {
    let command = command.trim();
    if command.is_empty() {
        return String::new();
    }
    let re_start_quoted = re(r#"(?i)^\s*start\s+(?:""\s+)?(?:"([^"]+)"|'([^']+)'|(\S+))\s*$"#);
    let re_explorer_path =
        re(r#"(?i)^\s*(?:explorer(?:\.exe)?)\s+(?:"([^"]+)"|'([^']+)'|(.+))\s*$"#);
    let re_start_process =
        re(r#"(?i)start-process\s+(?:-filepath\s+)?(?:"([^"]+)"|'([^']+)'|(\S+))"#);
    let re_invoke_item = re(r#"(?i)(?:invoke-item|ii)\s+(?:"([^"]+)"|'([^']+)'|(\S+))"#);
    for re_i in [
        &re_start_quoted,
        &re_explorer_path,
        &re_start_process,
        &re_invoke_item,
    ] {
        if let Some(m) = re_i.captures(command) {
            for g in m.iter().skip(1).flatten() {
                let g = g.as_str().trim();
                if !g.is_empty() && g != r#""""# {
                    return strip_shell_path_noise(g);
                }
            }
        }
    }
    let re_browser = re(r"(?i)(?:brave|chrome|msedge|firefox|opera)(?:\.exe)?");
    let re_quoted_file = re(
        r#"(?i)(?:"([^"]+\.(?:html?|pdf|txt|md|png|jpe?g|gif|webp|mp[34]))"|'([^']+\.(?:html?|pdf|txt|md|png|jpe?g|gif|webp|mp[34]))')"#,
    );
    if re_browser.is_match(command) {
        let all: Vec<_> = re_quoted_file.captures_iter(command).collect();
        if let Some(m) = all.last() {
            for g in m.iter().skip(1).flatten() {
                if !g.as_str().trim().is_empty() {
                    return strip_shell_path_noise(g.as_str());
                }
            }
        }
    }
    // Ruta / URL desnuda como orden entera.
    if looks_like_openable_target(command) {
        return strip_shell_path_noise(command);
    }
    String::new()
}

/// `stripShellPathNoise`.
pub fn strip_shell_path_noise(s: &str) -> String {
    let s = s.trim().trim_matches(|c| c == '"' || c == '\'');
    s.trim().to_string()
}

/// `looksLikeOpenableTarget`.
pub fn looks_like_openable_target(s: &str) -> bool {
    let s = s.trim().trim_matches(|c| c == '"' || c == '\'');
    if s.is_empty() {
        return false;
    }
    let lower = s.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
    {
        // Paridad de `url.Parse`: presencia de esquema + algo tras él.
        return true;
    }
    if s.contains(['\n', ';', '&', '|', '<', '>']) {
        return false;
    }
    let abs = std::path::Path::new(s).is_absolute();
    if abs || lower.starts_with("escritorio\\") || lower.starts_with("desktop\\") {
        return true;
    }
    let ext = std::path::Path::new(s)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        ".html"
            | ".htm"
            | ".pdf"
            | ".txt"
            | ".md"
            | ".png"
            | ".jpg"
            | ".jpeg"
            | ".gif"
            | ".webp"
            | ".mp4"
            | ".mp3"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn exec_recording(
        opened: std::sync::Arc<std::sync::Mutex<Vec<(bool, String)>>>,
    ) -> OpenPathExec<'static> {
        // El ejecutor de prueba registra y no lanza procesos reales.
        let leaked: &'static std::sync::Arc<std::sync::Mutex<Vec<(bool, String)>>> =
            Box::leak(Box::new(opened));
        Box::leak(Box::new(move |is_dir: bool, target: &str| {
            leaked.lock().unwrap().push((is_dir, target.to_string()));
            Ok(())
        })) as &'static dyn Fn(bool, &str) -> Result<(), String>
    }

    #[test]
    fn test_open_path_in_os() {
        let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let exec = exec_recording(std::sync::Arc::clone(&opened));
        // URL → manejador sin carpeta.
        open_path_in_os("https://example.org", exec).unwrap();
        // Carpeta → is_dir true.
        let dir = temp_dir("open_dir");
        open_path_in_os(&dir, exec).unwrap();
        // Fichero → is_dir false.
        let file = std::path::Path::new(&dir)
            .join("a.html")
            .to_string_lossy()
            .to_string();
        std::fs::write(&file, "x").unwrap();
        open_path_in_os(&file, exec).unwrap();
        // Ruta vacía → error; inexistente → error.
        assert_eq!(open_path_in_os("  ", exec), Err("ruta vacía".to_string()));
        assert!(open_path_in_os("C:\\no\\esiste.html", exec).is_err());
        let got = opened.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                (false, "https://example.org".to_string()),
                (true, expand_user_path(&dir)),
                (false, expand_user_path(&file)),
            ]
        );
    }

    #[test]
    fn test_fire_and_forget() {
        for cmd in [
            "start index.html",
            "start",
            "Start-Process -FilePath \"a.html\"",
            "Invoke-Item b.html",
            "ii c.html",
            "explorer.exe C:\\tmp",
            "rundll32 url.dll,FileProtocolHandler https://x",
            "brave.exe https://x",
        ] {
            assert!(is_fire_and_forget_shell_command(cmd), "{cmd}");
        }
        assert!(!is_fire_and_forget_shell_command("echo hola"));
        assert!(!is_fire_and_forget_shell_command(""));
    }

    #[test]
    fn test_extract_open_target() {
        assert_eq!(
            extract_open_target_from_shell("start \"a b.html\""),
            "a b.html"
        );
        assert_eq!(
            extract_open_target_from_shell("explorer C:\\tmp"),
            "C:\\tmp"
        );
        assert_eq!(
            extract_open_target_from_shell("Start-Process -FilePath 'x.html'"),
            "x.html"
        );
        assert_eq!(extract_open_target_from_shell("ii nota.md"), "nota.md");
        assert_eq!(
            extract_open_target_from_shell("brave.exe \"https://example.org/a.html\""),
            "https://example.org/a.html"
        );
        assert_eq!(
            extract_open_target_from_shell("https://x.io"),
            "https://x.io"
        );
        assert_eq!(extract_open_target_from_shell("echo hola"), "");
        assert_eq!(extract_open_target_from_shell("  "), "");
    }
}
