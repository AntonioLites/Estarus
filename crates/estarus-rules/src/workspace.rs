//! Espejo 1:1 de `internal/estaruscore/rules/workspace.go`.
//!
//! Pista global de raíz del workspace + espansión de rutes d'usuariu.

use std::sync::RwLock;

static WORKSPACE_HINT: RwLock<String> = RwLock::new(String::new());
static USERS_ROOT_FOR_TESTS: RwLock<String> = RwLock::new(String::new());

pub fn set_workspace_root_hint(path: &str) {
    *WORKSPACE_HINT.write().unwrap() = path.trim().to_string();
}

pub fn get_workspace_root_hint() -> String {
    WORKSPACE_HINT.read().unwrap().clone()
}

/// `SetUsersProfilesRootForTests` redirixe'l contenedor de perfiles pa los
/// tests d'otros paquetes. Non lu usa'l códigu de producción.
pub fn set_users_profiles_root_for_tests(root: &str) {
    *USERS_ROOT_FOR_TESTS.write().unwrap() = root.trim().to_string();
}

fn users_root_for_tests() -> String {
    USERS_ROOT_FOR_TESTS.read().unwrap().clone()
}

fn is_dir(p: &str) -> bool {
    !p.is_empty() && std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// Devuelve la carpeta que contién los perfiles d'usuariu (el pá de
/// `%USERPROFILE%` en Windows, el pá de `/home/<usuariu>` en Unix) o "" si
/// nun se pue determinar.
fn users_profiles_root() -> String {
    let test_root = users_root_for_tests();
    if !test_root.is_empty() {
        return if is_dir(&test_root) {
            test_root
        } else {
            String::new()
        };
    }
    let mut roots: Vec<String> = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(parent_of(&home));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            roots.push(parent_of(&profile));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for root in roots {
        let root = clean_path(&root);
        if root.is_empty() || root == "." || seen.contains(&root) {
            continue;
        }
        seen.push(root.clone());
        if is_dir(&root) {
            return root;
        }
    }
    String::new()
}

/// Repara rutes absolutes cola carpeta de perfil d'usuariu mal trescrita: un
/// nome de perfil con espacios intercalaos reescríbese a la variante ensin
/// espacios SOLO cuando la ruta orixinal non esiste en discu y la corregida
/// sí. Sin coincidencia, la ruta devuélvese intacta.
fn repair_miswritten_user_folder(path: &str) -> String {
    let clean = clean_path(path);
    if is_dir(&clean) || std::fs::metadata(&clean).is_ok() {
        return clean;
    }
    let root = users_profiles_root();
    if root.is_empty() {
        return clean;
    }
    let rel = match relative_to(&root, &clean) {
        Some(r) => r,
        None => return clean,
    };
    if rel.is_empty() || rel == "." || rel == ".." {
        return clean;
    }
    let rel_norm = rel.replace('\\', "/");
    let mut it = rel_norm.splitn(2, '/');
    let profile = it.next().unwrap_or("");
    let rest = it.next().unwrap_or("");
    if !profile.contains(' ') {
        return clean;
    }
    for variant in [profile.replace(' ', ""), profile.replace(' ', "_")] {
        if variant.is_empty() || variant == profile {
            continue;
        }
        let mut candidate = join_paths(&[&root, &variant]);
        if !rest.is_empty() {
            candidate = join_paths(&[&candidate, &rest.replace('/', "\\")]);
        }
        if std::fs::metadata(&candidate).is_ok() {
            return clean_path(&candidate);
        }
    }
    clean
}

/// Espande una ruta usando la pista global de raíz (semántica histórica).
pub fn expand_user_path(raw: &str) -> String {
    expand_user_path_root(raw, &get_workspace_root_hint())
}

/// `ExpandUserPath` cola raíz apoyada nel parámetru (R35 anti-regresión: el
/// turnu pasa la so propia raíz, lleida de la política por sesión, nunca de la
/// pista global compartida. root == "" equivale a «sesión sabida ensin
/// carpeta»: les relatives caen nel escritorio, xamás na pista global que
/// otru turnu pudo escribir).
pub fn expand_user_path_root(raw: &str, root: &str) -> String {
    let root = root.trim();
    let mut raw = raw.trim().to_string();
    if raw.is_empty() {
        return String::new();
    }
    raw = raw.trim_matches(|c| c == '"' || c == '\'').to_string();
    // Refuga bloques JSON que s'espayaron pola ruta (viste como Desktop\{"path":...}).
    if raw.starts_with('{') || raw.contains("{\"path\"") {
        match crate::stream_args::regexp_must_find_path(&raw) {
            Some(m) => raw = m,
            None => return String::new(),
        }
    }
    let raw_norm = raw.replace('/', "\\");
    raw = raw_norm;
    let lower = raw.to_lowercase();

    // Nomes relatives pelados so carpetes conocíes: "escritorio\foo".
    let prefixes: &[(&[&str], &dyn Fn() -> String)] = &[
        (&["escritorio\\", "desktop\\"], &|| user_desktop_dir()),
        (&["descargas\\", "downloads\\"], &|| user_downloads_dir()),
        (&["documentos\\", "documents\\"], &|| {
            let home = home_dir().unwrap_or_default();
            join_paths(&[&home, "Documents"])
        }),
    ];
    for (keys, dir) in prefixes {
        for key in keys.iter() {
            if lower.starts_with(key) {
                let rest = &raw[key.len()..];
                return clean_path(&join_paths(&[&dir(), rest]));
            }
        }
    }

    if raw.starts_with("~\\") || raw.starts_with("~/") {
        let home = home_dir().unwrap_or_default();
        return clean_path(&join_paths(&[&home, &raw[2..]]));
    }
    if lower.starts_with("%userprofile%\\") {
        let profile = std::env::var("USERPROFILE").unwrap_or_default();
        return clean_path(&join_paths(&[&profile, &raw["%userprofile%\\".len()..]]));
    }
    if lower.starts_with("$env:userprofile\\") {
        let profile = std::env::var("USERPROFILE").unwrap_or_default();
        return clean_path(&join_paths(&[&profile, &raw["$env:userprofile\\".len()..]]));
    }

    if is_abs_path(&raw) {
        return clean_path(&repair_miswritten_user_folder(&raw));
    }
    // Ruta relativa → raíz del workspace cuando hai proyeutu/carpete
    // lligada, sinón l'escritoriu.
    if !root.is_empty() {
        return clean_path(&join_paths(&[root, &raw]));
    }
    clean_path(&join_paths(&[&user_desktop_dir(), &raw]))
}

// — Helpers de rutes (equivalentes mínimos de path/filepath) —

fn home_dir() -> Option<String> {
    if let Ok(p) = std::env::var("USERPROFILE") {
        if !p.is_empty() {
            return Some(p);
        }
    }
    std::env::var("HOME").ok().filter(|s| !s.is_empty())
}

fn parent_of(p: &str) -> String {
    let norm = p.replace('\\', "/");
    let t = norm.trim_end_matches('/');
    let parent = match t.rfind('/') {
        Some(i) if i > 0 => t[..i].to_string(),
        Some(0) => "/".to_string(),
        _ => String::new(),
    };
    if parent.is_empty() {
        return parent;
    }
    // Go filepath.Dir conserva el separador del sistema: una ruta con barra
    // invertida (Windows) devuelve el padre también con barra invertida.
    if p.contains('\\') {
        parent.replace('/', "\\")
    } else {
        parent
    }
}

/// Pá de una ruta (`filepath.Dir`).
pub fn parent_of_pub(p: &str) -> String {
    parent_of(p)
}

pub fn join_paths(parts: &[&str]) -> String {
    let mut out = String::new();
    for p in parts {
        let piece = p.replace('/', "\\");
        let piece = piece.trim_matches('\\');
        if piece.is_empty() {
            continue;
        }
        if out.is_empty() {
            out = piece.to_string();
        } else {
            let base = out.trim_end_matches('\\');
            out = format!("{base}\\{piece}");
        }
    }
    out
}

/// Limpia una ruta: resolución de `.`/`..`, barra final, etc.
pub fn clean_path(path: &str) -> String {
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let mut p = path.replace('\\', "/");
    let drive = if let Some(i) = p.find(":/") {
        let d = p[..i + 2].to_string();
        p = p[i + 2..].to_string();
        Some(d)
    } else {
        None
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    let joined = stack.join(&sep.to_string());
    if let Some(d) = drive {
        let prefix = d.trim_end_matches('/');
        if joined.is_empty() {
            format!("{prefix}.{sep}")
        } else {
            format!("{prefix}{sep}{joined}")
        }
    } else if path.starts_with('/') {
        if joined.is_empty() {
            "/".to_string()
        } else {
            format!("/{joined}")
        }
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

fn is_abs_path(p: &str) -> bool {
    // Go filepath.IsAbs: «/x» y «\x» son absolutas; «C:x» (unidad sin
    // separador) es relativa al directorio actual de esa unidad.
    p.starts_with('/')
        || p.starts_with('\\')
        || (p.len() >= 3
            && p.as_bytes()[1] == b':'
            && (p.as_bytes()[2] == b'\\' || p.as_bytes()[2] == b'/')
            && p.as_bytes()[0].is_ascii_alphabetic())
}

fn relative_to(root: &str, target: &str) -> Option<String> {
    let root_n = root.replace('\\', "/");
    let target_n = target.replace('\\', "/");
    let rn: Vec<&str> = root_n.trim_matches('/').split('/').collect();
    let tn: Vec<&str> = target_n.trim_matches('/').split('/').collect();
    if rn.len() > tn.len() {
        return None;
    }
    for i in 0..rn.len() {
        if !rn[i].eq_ignore_ascii_case(tn[i]) {
            return None;
        }
    }
    Some(tn[rn.len()..].join("\\"))
}

// — Directorios d'usuariu (espejo de fs_helpers.go) —

pub fn user_desktop_dir() -> String {
    let home = home_dir().unwrap_or_default();
    let mut candidates: Vec<String> = Vec::new();
    if !home.is_empty() {
        for sub in [
            &["Desktop"][..],
            &["Escritorio"][..],
            &["OneDrive", "Desktop"][..],
            &["OneDrive", "Escritorio"][..],
        ] {
            let mut parts: Vec<&str> = vec![home.as_str()];
            parts.extend(sub);
            candidates.push(join_paths(&parts));
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            candidates.push(join_paths(&[&profile, "Desktop"]));
            candidates.push(join_paths(&[&profile, "Escritorio"]));
        }
    }
    for path in &candidates {
        if is_dir(path) {
            return path.clone();
        }
    }
    if !home.is_empty() {
        return join_paths(&[&home, "Desktop"]);
    }
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    join_paths(&[&profile, "Desktop"])
}

pub fn user_downloads_dir() -> String {
    let home = home_dir().unwrap_or_default();
    for path in [
        join_paths(&[&home, "Downloads"]),
        join_paths(&[&home, "Descargas"]),
        join_paths(&[
            &std::env::var("USERPROFILE").unwrap_or_default(),
            "Downloads",
        ]),
    ] {
        if is_dir(&path) {
            return path;
        }
    }
    let desktop = user_desktop_dir();
    let parent = parent_of(&desktop);
    join_paths(&[&parent, "Downloads"])
}

pub fn resolve_known_folder(lower: &str) -> String {
    if lower.contains("escritorio") || lower.contains("desktop") {
        user_desktop_dir()
    } else if lower.contains("descargas") || lower.contains("downloads") {
        user_downloads_dir()
    } else if lower.contains("documentos") || lower.contains("documents") {
        let home = home_dir().unwrap_or_default();
        let path = join_paths(&[&home, "Documents"]);
        if is_dir(&path) {
            path
        } else {
            join_paths(&[&home, "Documentos"])
        }
    } else {
        // Les mutaciones por defecto caen nel escritorio — asina lu formulen
        // los usuarios nel día a día n'Estarus.
        user_desktop_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Los tests tocan la global USERS_ROOT_FOR_TESTS: se serializan.

    /// Equivalente a t.Cleanup en perfilesFalsos: restablece la raíz de
    /// perfiles aunque el test pánicamente falle.
    struct RootGuard;

    impl Drop for RootGuard {
        fn drop(&mut self) {
            set_users_profiles_root_for_tests("");
        }
    }

    /// perfilesFalsos redirige la raíz de perfiles a una carpeta temporal con
    /// un perfil «JaneDoe» (el que existe en disco) y deja sin crear «Jane
    /// Doe» (la variante con espacio que transcribe mal el modelo). Nunca
    /// toca %USERPROFILE% real.
    fn perfiles_falsos(tag: &str) -> (String, String, RootGuard) {
        let root = crate::tests_support::temp_dir(tag);
        let real_dir = format!("{}\\JaneDoe\\Escritorio\\proyecto", root);
        std::fs::create_dir_all(&real_dir).unwrap();
        std::fs::write(format!("{}\\main.js", real_dir), "console.log(1);").unwrap();
        set_users_profiles_root_for_tests(&root);
        (root, real_dir, RootGuard)
    }

    #[test]
    fn test_expand_user_path_repara_perfil_con_espacios() {
        let _g = crate::tests_support::env_lock();
        // La pista global arranca vacía para no desviar el despacho.
        set_workspace_root_hint("");
        let (root, real_dir, _guard) = perfiles_falsos("ws_repair");
        let mal = format!(
            "{}\\main.js",
            format_args!("{}\\Jane Doe\\Escritorio\\proyecto", root)
        );
        let got = expand_user_path(&mal);
        let want = format!("{}\\main.js", real_dir);
        assert_eq!(
            got, want,
            "ruta mal escrita sin reparar: {got} quiere {want}"
        );
        assert!(
            std::fs::metadata(&got).is_ok(),
            "la ruta reparada debe existir en disco: {got}"
        );
    }

    #[test]
    fn test_expand_user_path_no_toca_rutas_reales() {
        let _g = crate::tests_support::env_lock();
        set_workspace_root_hint("");
        let (root, real_dir, _guard) = perfiles_falsos("ws_notouch");
        // La ruta que SÍ existe se devuelve intacta (nada de adivinar).
        let existente = format!("{}\\main.js", real_dir);
        assert_eq!(
            expand_user_path(&existente),
            existente,
            "ruta existente reescrita"
        );
        // Perfil con espacios cuya variante corregida tampoco existe → intacta.
        let inventada = format_args!(
            "{}\\x.txt",
            format_args!("{}\\Jane Doe\\Escritorio\\nada", root)
        )
        .to_string();
        assert_eq!(
            expand_user_path(&inventada),
            clean_path(&inventada),
            "ruta sin corrección posible reescrita"
        );
        // Perfil sin espacios → intacta.
        let otra =
            format_args!("{}\\y.txt", format_args!("{}\\JaneDoe\\Descargas", root)).to_string();
        assert_eq!(
            expand_user_path(&otra),
            clean_path(&otra),
            "ruta fuera del patrón reescrita"
        );
    }
    // — spec_rutas_units_test.go —

    #[test]
    fn test_expand_user_path_root_prefijos() {
        let _guard = crate::tests_support::env_lock();
        let home = std::env::var("USERPROFILE")
            .unwrap_or_else(|_| std::env::var("HOME").unwrap_or_default());
        let bs = '\\';
        // Vacío o solo espacios → cadena vacía.
        assert_eq!(expand_user_path_root("   ", "C:\\x"), "");
        // JSON filtrado como ruta: sale el valor de "path".
        assert_eq!(
            expand_user_path_root(r#"{"path":"sub/a.html"}"#, "C:\\workspace"),
            crate::misc::clean_path(&format!("C:{bs}workspace{bs}sub{bs}a.html"))
        );
        assert_eq!(expand_user_path_root(r#"{"otro":1}"#, ""), "");
        let escritorio = crate::misc::clean_path(&format!("{}{}nota.html", user_desktop_dir(), bs));
        assert_eq!(
            expand_user_path_root("escritorio\\nota.html", ""),
            escritorio
        );
        assert_eq!(expand_user_path_root("Desktop\\nota.html", ""), escritorio);
        let descargas = crate::misc::clean_path(&format!("{}{}a.txt", user_downloads_dir(), bs));
        assert_eq!(expand_user_path_root("descargas\\a.txt", ""), descargas);
        let documentos = crate::misc::clean_path(&format!("{home}{bs}Documents{bs}b.md"));
        assert_eq!(expand_user_path_root("documentos\\b.md", ""), documentos);
        let casa = crate::misc::clean_path(&format!("{home}{bs}c.html"));
        for raw in [
            "~\\c.html",
            "~/c.html",
            "%userprofile%\\c.html",
            "$env:USERPROFILE\\c.html",
        ] {
            assert_eq!(expand_user_path_root(raw, ""), casa, "{raw}");
        }
        assert_eq!(
            expand_user_path_root("C:\\workspace\\f.html", ""),
            crate::misc::clean_path("C:\\workspace\\f.html")
        );
        assert_eq!(
            expand_user_path_root("g.html", "C:\\workspace"),
            crate::misc::clean_path("C:\\workspace\\g.html")
        );
        assert_eq!(
            expand_user_path_root("h.html", ""),
            crate::misc::clean_path(&format!("{}{}h.html", user_desktop_dir(), bs))
        );
        assert_eq!(
            expand_user_path_root("C:/workspace/i.html", ""),
            crate::misc::clean_path("C:\\workspace\\i.html")
        );
        assert_eq!(
            expand_user_path_root("\"C:\\workspace\\j.html\"", ""),
            crate::misc::clean_path("C:\\workspace\\j.html")
        );
    }
    // — recaps_hints_units_test.go —

    #[test]
    fn test_users_profiles_root_dos_ramas() {
        let _guard = crate::tests_support::env_lock();

        // El contenedor puesto y en disco: manda tal cual.
        let dir = crate::tests_support::temp_dir("ws_profiles");
        set_users_profiles_root_for_tests(&dir);
        assert_eq!(users_profiles_root(), dir);
        // El contenedor puesto pero inexistente: la puerta pelada.
        set_users_profiles_root_for_tests(&format!("{}\\no-esta", dir));
        assert_eq!(users_profiles_root(), "");
        // Sin redireccionar, el padre del perfil.
        set_users_profiles_root_for_tests("");
        std::env::set_var("HOME", "");
        std::env::set_var("USERPROFILE", &dir);
        assert_eq!(users_profiles_root(), crate::workspace::parent_of_pub(&dir));
        // Sin raíz transitable.
        std::env::set_var("USERPROFILE", format!("{}\\no-esta\\tampoco", dir));
        assert_eq!(users_profiles_root(), "");
        // El perfil vacío tampoco da raíz.
        std::env::set_var("USERPROFILE", "");
        assert_eq!(users_profiles_root(), "");
        set_users_profiles_root_for_tests("");
    }
    // — resumen_y_nudge_units_test.go —

    #[test]
    fn test_repair_miswritten_user_folder_tres_cortes() {
        let _guard = crate::tests_support::env_lock();
        let bs = '\\';
        let dir = crate::tests_support::temp_dir("ws_repair2");
        set_users_profiles_root_for_tests(&dir);

        let perfil = format!("{}{bs}John Smith", dir);
        let _ = std::fs::create_dir_all(format!("{perfil}{bs}Desktop"));
        let js = format!("{perfil}{bs}Desktop{bs}main.js");
        std::fs::write(&js, "const n=1;").unwrap();
        assert_eq!(repair_miswritten_user_folder(&js), clean_path(&js));
        let _ = std::fs::create_dir_all(format!("{}{bs}JohnSmith", dir));
        std::fs::write(format!("{}{bs}JohnSmith{bs}notas.js", dir), "const m=2;").unwrap();
        let suelta = format!("{perfil}{bs}notas.js");
        assert_eq!(
            repair_miswritten_user_folder(&suelta),
            clean_path(&format!("{}{bs}JohnSmith{bs}notas.js", dir))
        );
        let noesta = format!("{perfil}{bs}no-esta.js");
        assert_eq!(repair_miswritten_user_folder(&noesta), clean_path(&noesta));
        assert_eq!(
            repair_miswritten_user_folder("D:\\x.js"),
            clean_path("D:\\x.js")
        );
        set_users_profiles_root_for_tests(&format!("{}{bs}no-existe", dir));
        assert_eq!(repair_miswritten_user_folder(&suelta), clean_path(&suelta));
        set_users_profiles_root_for_tests("");
    }
}
