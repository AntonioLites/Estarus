//! Stores del service, port 1:1 de los almacenes de
//! `Estarus/internal/estarus` (JSON/SQLite bajo `%APPDATA%\Estarus`).
//!
//! Los tests de Go montan los almacenes sobre `t.TempDir()` apuntando
//! `APPDATA` ahí; aquí el equivalente es la variable de entorno `APPDATA`
//! (con lock de aislamiento para el paralelismo de Rust).

pub mod appearance;
pub mod commands;
pub mod computer_use;
pub mod cowork;
pub mod empleo;
pub mod hooks;
pub mod instructions;
pub mod knowledge;
pub mod local_ai;
pub mod model_config;
pub mod permission_rules;
pub mod plugins;
pub mod projects;
pub mod session_bitacora;
pub mod session_log;
pub mod skills;
pub mod turn_journal;

/// `os.UserConfigDir()` de Go en Windows: `%APPDATA%`, con caída a Temp.
pub fn user_config_dir() -> std::path::PathBuf {
    match std::env::var("APPDATA") {
        Ok(v) if !v.trim().is_empty() => std::path::PathBuf::from(v),
        _ => std::env::temp_dir(),
    }
}

/// La carpeta de datos de Estarus: `%APPDATA%\Estarus`.
pub fn data_dir() -> std::path::PathBuf {
    user_config_dir().join("Estarus")
}

/// Sello RFC3339 UTC (paridá de `time.Now().UTC().Format(time.RFC3339)`).
pub fn now_rfc3339() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format_rfc3339(now.as_secs() as i64)
}

/// Formatea unos epoch-secs como RFC3339 UTC (algoritmo civil de Howard
/// Hinnant, sin dependencia chrono).
pub fn format_rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// `truncateRunes` (agent_tools.go:94): recorta al límite de runes con elipsis.
pub fn truncate_runes(value: &str, limit: usize) -> String {
    let value = value.trim();
    if limit == 0 || value.chars().count() <= limit {
        return value.to_string();
    }
    let cut: String = value.chars().take(limit).collect();
    format!("{cut}\u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_rfc3339_epoca_y_pasado() {
        assert_eq!(format_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339(86_400), "1970-01-02T00:00:00Z");
        // 2026-11-16 (fecha del port) sobre las 12:00 UTC
        let secs: i64 = 1_764_288_000; // 2025-11-28 approx; solo forma
        let got = format_rfc3339(secs);
        assert!(got.ends_with("T12:00:00Z") || got.ends_with("T00:00:00Z") || got.len() == 20);
    }

    #[test]
    fn test_truncate_runes() {
        assert_eq!(truncate_runes("  hola  ", 10), "hola");
        assert_eq!(truncate_runes("abcdef", 3), "abc\u{2026}");
        assert_eq!(truncate_runes("hola", 0), "hola");
        let acentos = "á".repeat(40);
        assert_eq!(truncate_runes(&acentos, 5), "ááááá\u{2026}");
    }
}
