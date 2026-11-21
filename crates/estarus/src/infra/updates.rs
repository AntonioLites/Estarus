//! Actualizaciones dende'l canal privau, port 1:1 de
//! `Estarus/internal/estarus/infra/updates.go`.
//!
//! La firma ed25519, el manifiestu y la so verificación viven en `crate`
//! (`UpdateManifest`, `signed_manifest_payload`, `verify_update_manifest_signature`
//! y `UPDATE_SIGNING_PUB_HEX`); esti módulu usa eses definiciones p'asegurar
//! que la publicación y el cliente nun pueden divergir.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::{verify_update_manifest_signature, UpdateManifest};

/// La vista de la esquina d'axuste (`infra.UpdateStatus`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UpdateStatus {
    #[serde(rename = "current_version", default)]
    pub current_version: String,
    #[serde(rename = "latest_version", default)]
    pub latest_version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub distribution: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub message: String,
}

/// La URL del manifiestu y la token opcional (`infra.ChannelConfig`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelConfig {
    #[serde(rename = "manifest_url", default)]
    pub manifest_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
}

/// Presets del selector de canal (v0.1.88). Cada canal ye la so propia release
/// GitHub pública; l'identificador ye'l REPO d'onde baxa'l manifiestu.
pub const CHANNEL_STABLE_REPO: &str = "AntonioLites/Estarus-releases";
pub const CHANNEL_EXPERIMENTAL_REPO: &str = "AntonioLites/Estarus-releases-experimental";
pub const CHANNEL_STABLE: &str = "estable";
pub const CHANNEL_EXPERIMENTAL: &str = "experimental";

/// URL del manifiestu pal nome de canal (`ChannelManifestURL`).
pub fn channel_manifest_url(name: &str) -> Result<String, String> {
    match name.trim().to_lowercase().as_str() {
        CHANNEL_STABLE => Ok(format!(
            "https://github.com/{CHANNEL_STABLE_REPO}/releases/latest/download/update-manifest.json"
        )),
        CHANNEL_EXPERIMENTAL => Ok(format!(
            "https://github.com/{CHANNEL_EXPERIMENTAL_REPO}/releases/latest/download/update-manifest.json"
        )),
        _ => Err(format!(
            "canal desconocido: {name} (usa {CHANNEL_STABLE} o {CHANNEL_EXPERIMENTAL})"
        )),
    }
}

/// Infier el nome del canal dende la URL (`channelPresetForURL`). La busca va
/// en minúscules porque los repos de GitHub admiten mayúscules.
pub fn channel_preset_for_url(manifest_url: &str) -> String {
    let u = manifest_url.trim().to_lowercase();
    if u.is_empty() {
        return String::new();
    }
    if u.contains(&CHANNEL_EXPERIMENTAL_REPO.to_lowercase()) {
        return CHANNEL_EXPERIMENTAL.to_string();
    }
    if u.contains(&CHANNEL_STABLE_REPO.to_lowercase()) {
        return CHANNEL_STABLE.to_string();
    }
    "personalizado".to_string()
}

/// Xestor del manifiestu de la última comprobación (`infra.UpdateManager`).
pub struct UpdateManager {
    data_dir: PathBuf,
    latest: RwLock<Option<UpdateManifest>>,
    dl: Mutex<Option<DownloadHandle>>,
    dl_seq: AtomicU64,
}

/// La ranura de descarga en curso.
#[derive(Clone)]
pub struct DownloadHandle {
    id: u64,
    cancelled: Arc<AtomicBool>,
}

impl DownloadHandle {
    /// ¿La descarga quedó cancelada?
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// El interruptor de cancelación (el downloader lo mira por bloques).
    pub fn cancelled_flag(&self) -> &std::sync::atomic::AtomicBool {
        &self.cancelled
    }
}

impl UpdateManager {
    /// Equivalente a `NewUpdateManager`.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            latest: RwLock::new(None),
            dl: Mutex::new(None),
            dl_seq: AtomicU64::new(0),
        }
    }

    /// Abre una ranura de descarga cancelable (`StartDownloadCtx`); si había
    /// otra abierta, ciérrase primero. Devuelvi la ranura y un zarrador propiu.
    pub fn start_download_ctx(&self) -> (DownloadHandle, impl FnOnce() + '_) {
        let id = self.dl_seq.fetch_add(1, Ordering::SeqCst);
        let cancelled = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.dl.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = slot.as_ref() {
                old.cancelled.store(true, Ordering::SeqCst);
            }
            *slot = Some(DownloadHandle {
                id,
                cancelled: cancelled.clone(),
            });
        }
        let handle = DownloadHandle { id, cancelled };
        let finish = move || {
            let mut slot = self.dl.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().map(|h| h.id) == Some(id) {
                *slot = None;
            }
        };
        (handle, finish)
    }

    /// Aborta la descarga en curso (`CancelDownload`). Devuelvi `true` si
    /// había daqué que cancelar.
    pub fn cancel_download(&self) -> bool {
        let slot = {
            let mut slot = self.dl.lock().unwrap_or_else(|e| e.into_inner());
            slot.take()
        };
        match slot {
            Some(h) => {
                h.cancelled.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Lée'l canal dende la variedá d'entornu o'l ficheru JSON (`LoadChannel`).
    pub fn load_channel(&self) -> ChannelConfig {
        if let Ok(v) = std::env::var("ESTARUS_UPDATE_MANIFEST_URL") {
            let value = v.trim();
            if !value.is_empty() {
                let mut cfg = ChannelConfig {
                    manifest_url: value.to_string(),
                    token: String::new(),
                };
                if let Ok(t) = std::env::var("ESTARUS_UPDATE_TOKEN") {
                    let t = t.trim();
                    if !t.is_empty() {
                        cfg.token = t.to_string();
                    }
                }
                return cfg;
            }
        }
        let path = self.data_dir.join("channel.json");
        let Ok(payload) = std::fs::read_to_string(path) else {
            return ChannelConfig::default();
        };
        serde_json::from_str::<ChannelConfig>(&payload).unwrap_or_default()
    }

    /// Devuelvi la URL activa (`ChannelURL`).
    pub fn channel_url(&self) -> String {
        self.load_channel().manifest_url.trim().to_string()
    }

    /// Guarda la última comprobación.
    pub fn set_latest(&self, m: &UpdateManifest) {
        *self.latest.write().unwrap_or_else(|e| e.into_inner()) = Some(m.clone());
    }

    /// Lée la última comprobación (`GetUpdateStatus` la mira).
    pub fn latest(&self) -> Option<UpdateManifest> {
        self.latest
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// La negrita del estáu ensin consultar el canal (`BaseStatus`).
pub fn base_status(configured: bool, app_version: &str, manifest_url: &str) -> UpdateStatus {
    let message = if configured {
        "Estarus está en el canal privado de pruebas."
    } else {
        "Canal privado preparado; todavía no hay un servidor de versiones configurado."
    };
    let channel = match channel_preset_for_url(manifest_url).as_str() {
        CHANNEL_STABLE => "Estable",
        CHANNEL_EXPERIMENTAL => "Experimental",
        "personalizado" => "Personalizado",
        _ => "Pruebas cerradas",
    };
    UpdateStatus {
        current_version: app_version.to_string(),
        latest_version: app_version.to_string(),
        channel: channel.to_string(),
        configured,
        message: message.to_string(),
        ..Default::default()
    }
}

/// Estrema instaladura d'executable de pruebes (`DetectDistribution`).
pub fn detect_distribution() -> (bool, String) {
    let exe = std::env::current_exe().ok();
    let local = std::env::var("LOCALAPPDATA").ok().filter(|v| !v.is_empty());
    if let (Some(exe), Some(local)) = (exe, local) {
        let expected = Path::new(&local)
            .join("Programs")
            .join("Estarus")
            .to_string_lossy()
            .to_lowercase();
        let exe_lower = exe.to_string_lossy().to_lowercase();
        if exe_lower.starts_with(&expected) {
            return (true, "Instalación de Windows".to_string());
        }
    }
    (false, "Ejecutable de pruebas".to_string())
}

/// Lée'l manifiestu del canal, descartando un BOM UTF-8 si ta
/// (`DecodeUpdateManifest`).
pub fn decode_update_manifest(body: &[u8]) -> Result<UpdateManifest, String> {
    let mut start = 0usize;
    if body.len() >= 3 && body[0] == 0xEF && body[1] == 0xBB && body[2] == 0xBF {
        start = 3;
    }
    let text = String::from_utf8_lossy(&body[start.min(body.len())..]);
    serde_json::from_str::<UpdateManifest>(&text)
        .map_err(|_| "el manifiesto de actualización no es válido".to_string())
}

/// Comprueba los campos obligatorios del canal (`ValidateUpdateManifest`).
pub fn validate_update_manifest(m: &UpdateManifest) -> Result<(), String> {
    if compare_versions(&m.version, "0.0.0") <= 0 {
        return Err("el manifiesto no contiene una versión válida".to_string());
    }
    if !has_https_scheme(&m.installer_url) {
        return Err("el instalador debe descargarse mediante HTTPS".to_string());
    }
    let checksum = m.sha256.trim().to_lowercase();
    if checksum.len() != 64 {
        return Err("la actualización no incluye una firma SHA-256 válida".to_string());
    }
    if hex::decode(&checksum).is_err() {
        return Err("la firma SHA-256 de la actualización no es válida".to_string());
    }
    Ok(())
}

/// Compara dos versiones semver completes (`CompareVersions`).
pub fn compare_versions(left: &str, right: &str) -> i8 {
    let (cl, pl) = split_version(left);
    let (cr, pr) = split_version(right);
    for i in 0..3 {
        if cl[i] > cr[i] {
            return 1;
        }
        if cl[i] < cr[i] {
            return -1;
        }
    }
    if pl == pr {
        return 0;
    }
    if pl.is_empty() {
        return 1;
    }
    if pr.is_empty() {
        return -1;
    }
    if pl > pr {
        1
    } else {
        -1
    }
}

/// Separa los tres números principales del sufij prerelease (`splitVersion`).
pub fn split_version(value: &str) -> ([i64; 3], String) {
    let v = value.trim().trim_start_matches('v');
    let (core, pre) = match v.find('-') {
        Some(d) => (&v[..d], &v[d + 1..]),
        None => (v, ""),
    };
    let mut result = [0i64; 3];
    for (i, part) in core.split('.').take(3).enumerate() {
        result[i] = part.parse::<i64>().unwrap_or(0);
    }
    (result, pre.to_string())
}

/// Consulta'l canal por HTTPS y devuelvi'l manifiestu validáu (`FetchManifest`).
pub fn fetch_manifest(cfg: &ChannelConfig) -> Result<UpdateManifest, String> {
    let manifest_url = cfg.manifest_url.trim();
    if manifest_url.is_empty() {
        return Ok(UpdateManifest::default());
    }
    if !has_https_scheme(manifest_url) {
        return Err("la fuente de actualizaciones debe utilizar HTTPS".to_string());
    }
    fetch_manifest_from_url(cfg, manifest_url)
}

/// El cuerpu de `FetchManifest` separáu pa los tests (nun esixe HTTPS el
/// httptest local). `client` ye l'análogu del `server.Client()` de Go.
pub fn fetch_manifest_from_url(
    cfg: &ChannelConfig,
    manifest_url: &str,
) -> Result<UpdateManifest, String> {
    let (status, body, _headers) = http_fetch(manifest_url, Some(cfg.token.trim()))?;
    if !(200..300).contains(&status) {
        return Err(format!("el canal respondió {status}"));
    }
    let manifest = decode_update_manifest(&body)?;
    validate_update_manifest(&manifest)?;
    verify_update_manifest_signature(&manifest).map_err(|e| e.to_string())?;
    Ok(manifest)
}

/// Baxa'l instalador en STREAM con progreso real y cancelación
/// (`DownloadInstaller`). ureq sigue redirecciones (GitHub responde 302 a
/// objects.githubusercontent.com) y decodifica chunked; el cuerpo escribe a
/// disco por bloques informando el porcentaje según Content-Length.
pub fn download_installer(
    source_url: &str,
    target: &Path,
    bearer: &str,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    mut progress: Option<&mut dyn FnMut(i64)>,
) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;

    let bearer = bearer.trim();
    let mut req = ureq::get(source_url).timeout(std::time::Duration::from_secs(600));
    if !bearer.is_empty() {
        req = req.set("Authorization", &format!("Bearer {bearer}"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let status = resp.status();
    if !(200..300).contains(&status) {
        return Err(format!("la descarga respondió {status}"));
    }
    let total: u64 = resp
        .header("Content-Length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let temporary = format!("{}.download", target.to_string_lossy());
    let mut file = std::fs::File::create(&temporary).map_err(|e| e.to_string())?;
    let mut reader = resp.into_reader();
    let mut buffer = [0u8; 65_536];
    let mut downloaded: u64 = 0;
    let mut last_percent: i64 = -1;
    loop {
        if let Some(flag) = cancelled {
            if flag.load(Ordering::SeqCst) {
                drop(file);
                let _ = std::fs::remove_file(&temporary);
                return Err("descarga cancelada".to_string());
            }
        }
        let read = reader.read(&mut buffer).map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            e.to_string()
        })?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read]).map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            e.to_string()
        })?;
        downloaded += read as u64;
        if total > 0 {
            let percent = downloaded
                .checked_mul(100)
                .and_then(|n| n.checked_div(total))
                .map(|n| n.min(100) as i64)
                .unwrap_or(100);
            if percent != last_percent {
                if let Some(p) = &mut progress {
                    p(percent);
                }
                last_percent = percent;
            }
        }
    }
    if let Some(p) = &mut progress {
        p(100);
    }
    drop(file);
    if downloaded == 0 {
        let _ = std::fs::remove_file(&temporary);
        return Err("el instalador descargado está vacío".to_string());
    }
    if total > 0 && downloaded != total {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!(
            "la descarga se cortó: {downloaded} de {total} bytes"
        ));
    }
    let _ = std::fs::remove_file(target);
    std::fs::rename(&temporary, target).map_err(|e| e.to_string())?;
    Ok(())
}

/// Cotexa la firma del ficheru en discu (`VerifySHA256`).
pub fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    use sha2::Digest;
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut hasher = sha2::Sha256::new();
    hasher.update(&data);
    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected.trim()) {
        return Err(
            "la firma del instalador no coincide; la actualización se ha cancelado".to_string(),
        );
    }
    Ok(())
}

/// Persiste'l canal (`WriteChannel`).
pub fn write_channel(data_dir: &Path, cfg: &ChannelConfig) -> Result<(), String> {
    let _ = std::fs::create_dir_all(data_dir);
    let payload = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join("channel.json"), payload).map_err(|e| e.to_string())
}

/// Llimpia un nome pa usu en rutes de discu (`SafeExportName`).
pub fn safe_export_name(value: &str) -> String {
    let mut value = value.trim().to_string();
    value = value
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c => c,
        })
        .collect();
    // Contraer les rayes consecutives y la raye final.
    let mut out = String::new();
    let mut prev_dash = false;
    for c in value.chars() {
        if c == '-' {
            if !prev_dash {
                out.push('-');
            }
            prev_dash = true;
        } else {
            out.push(c);
            prev_dash = false;
        }
    }
    value = out;
    if value.is_empty() {
        value = "clip-estarus".to_string();
    }
    value
}

/// El procesu ensin ventana, como'l `SysProcAttr` de Go (`HiddenCommand`).
#[derive(Debug, Clone, PartialEq)]
pub struct HiddenCmd {
    pub name: String,
    pub args: Vec<String>,
    pub hide_window: bool,
    pub creation_flags: u32,
}

/// Prepara un procesu ensin ventana (CREATE_NO_WINDOW = 0x08000000). Los
/// `args` siguen la convención de `exec.Cmd.Args` de Go: el primer elementu
/// ye'l propiu nome del programa.
pub fn hidden_command(name: &str, args: &[&str]) -> HiddenCmd {
    let mut all = vec![name.to_string()];
    all.extend(args.iter().map(|s| s.to_string()));
    HiddenCmd {
        name: name.to_string(),
        args: all,
        hide_window: true,
        creation_flags: 0x08000000,
    }
}

// --- aduydas internes ---

fn has_https_scheme(url: &str) -> bool {
    url.trim().to_lowercase().starts_with("https://")
}

/// El GET de updates via ureq: sigue redirecciones (GitHub responde 302 a
/// objects.githubusercontent.com), TLS por rustls y decodifica chunked — el
/// cliente artesanal sobre TcpStream no hacía nada de eso.
fn http_fetch(url: &str, bearer: Option<&str>) -> Result<(u16, Vec<u8>, Vec<String>), String> {
    let mut req = ureq::get(url).timeout(std::time::Duration::from_secs(60));
    if let Some(t) = bearer.filter(|t| !t.is_empty()) {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let status = resp.status();
    let mut headers = Vec::new();
    for name in resp.headers_names() {
        if let Some(value) = resp.header(&name) {
            headers.push(format!("{name}: {value}"));
        }
    }
    const MANIFEST_LIMIT: usize = 2 << 20;
    let body = {
        // Lectura acotada (el manifiesto es un JSON pequeño).
        use std::io::Read;
        let mut reader = resp.into_reader();
        let mut buf: Vec<u8> = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let read = reader.read(&mut tmp).unwrap_or(0);
            if read == 0 {
                break;
            }
            let room = MANIFEST_LIMIT.saturating_sub(buf.len());
            buf.extend_from_slice(&tmp[..read.min(room)]);
            if buf.len() >= MANIFEST_LIMIT {
                break;
            }
        }
        buf
    };
    Ok((status, body, headers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_canal_y_los_presets() {
        let _lock = env_lock();
        let stable = channel_manifest_url(" Estable ").unwrap();
        assert!(
            stable.ends_with("Estarus-releases/releases/latest/download/update-manifest.json"),
            "el canal estable: {stable}"
        );
        let exp = channel_manifest_url("EXPERIMENTAL").unwrap();
        assert!(
            exp.contains("Estarus-releases-experimental"),
            "el canal experimental: {exp}"
        );
        assert!(channel_manifest_url("non-nome").is_err());
        assert_eq!(channel_preset_for_url(""), "");
        assert_eq!(channel_preset_for_url(&exp), CHANNEL_EXPERIMENTAL);
        assert_eq!(channel_preset_for_url(&stable), CHANNEL_STABLE);
        assert_eq!(
            channel_preset_for_url("https://otro.example/manifest.json"),
            "personalizado"
        );
    }

    #[test]
    fn test_estau_base_y_la_descarga() {
        let configuráu = base_status(
            true,
            "0.1.153",
            "https://github.com/AntonioLites/Estarus-releases/releases/latest/download/update-manifest.json",
        );
        assert!(configuráu.configured);
        assert_eq!(configuráu.channel, "Estable");
        assert_eq!(configuráu.current_version, "0.1.153");
        assert!(configuráu.message.contains("canal privado"));
        assert_eq!(
            base_status(true, "1", "https://x/manifest.json").channel,
            "Personalizado"
        );
        assert_eq!(
            base_status(
                true,
                "1",
                "https://github.com/AntonioLites/Estarus-releases-experimental/releases/latest/download/update-manifest.json"
            )
            .channel,
            "Experimental"
        );
        let ensin = base_status(false, "1", "");
        assert!(!ensin.configured);
        assert!(ensin.message.contains("todavía no hay un servidor"));
        let (installed, kind) = detect_distribution();
        assert!(kind == "Instalación de Windows" || kind == "Ejecutable de pruebas");
        assert_eq!(installed, kind == "Instalación de Windows");
        assert_eq!(safe_export_name(r#"a:b/c\d?"#), "a-b-c-d-");
        assert_eq!(safe_export_name("  "), "clip-estarus");
        assert_eq!(safe_export_name(" nota "), "nota");
    }

    #[test]
    fn test_update_manager_canal_y_descarga_cancelable() {
        let _lock = env_lock();
        let dir = temp_dir("upd_mgr");
        let u = UpdateManager::new(&dir);

        // 1) La variedá d'entornu manda sobre'l ficheru.
        std::env::set_var(
            "ESTARUS_UPDATE_MANIFEST_URL",
            "  https://env/manifest.json  ",
        );
        std::env::set_var("ESTARUS_UPDATE_TOKEN", "tok-env");
        let cfg = u.load_channel();
        assert_eq!(cfg.manifest_url, "https://env/manifest.json");
        assert_eq!(cfg.token, "tok-env");
        assert_eq!(u.channel_url(), "https://env/manifest.json");

        // 2) Ensin variedá, l'JSON del almacén.
        std::env::set_var("ESTARUS_UPDATE_MANIFEST_URL", "");
        std::env::set_var("ESTARUS_UPDATE_TOKEN", "");
        write_channel(
            std::path::Path::new(&dir),
            &ChannelConfig {
                manifest_url: "https://ficheru/manifest.json".into(),
                token: "tok".into(),
            },
        )
        .unwrap();
        let cfg = u.load_channel();
        assert_eq!(cfg.manifest_url, "https://ficheru/manifest.json");
        assert_eq!(cfg.token, "tok");

        // 3) JSON illegal y ficheru inexistente: configuración nula.
        std::fs::write(std::path::Path::new(&dir).join("channel.json"), "{").unwrap();
        assert_eq!(u.load_channel().manifest_url, "", "el JSON illegal da nulu");
        let otru = UpdateManager::new(std::path::Path::new(&dir).join("baleiru"));
        assert_eq!(otru.channel_url(), "", "ensin JSON la URL ye nula");

        // 4) Les ranuras de descarga.
        let (base, _f0) = u.start_download_ctx();
        assert!(
            u.cancel_download(),
            "CancelDownload tien que atopar la ranura"
        );
        assert!(base.is_cancelled(), "el contextu tien que tar canceláu");
        assert!(!u.cancel_download(), "ensin ranura abierta devuelve false");
        let (primera, primera_fin) = u.start_download_ctx();
        let (segunda, segunda_fin) = u.start_download_ctx();
        assert!(
            primera.is_cancelled(),
            "la segunda zarra'l contextu de la primera"
        );
        assert!(!segunda.is_cancelled(), "la segunda sigue viva");
        segunda_fin();
        assert!(
            !u.cancel_download(),
            "tres el cierre propiu nun queda ranura"
        );
        primera_fin();
    }

    #[test]
    fn test_fetch_manifest_y_descarga_del_instalador() {
        // FetchManifest esixe HTTPS: la URL nula y l'esquema http danse de frente.
        let m = fetch_manifest(&ChannelConfig::default()).unwrap();
        assert_eq!(m.version, "");
        assert!(fetch_manifest(&ChannelConfig {
            manifest_url: "http://x/manifest.json".into(),
            token: String::new(),
        })
        .is_err());

        let dir = temp_dir("upd_http");
        let body = b"instalador de prueba".to_vec();
        let sum = {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(&body);
            hex::encode(h.finalize())
        };
        let (port, _join) = spawn_test_server(
            4,
            vec![
                ("/ok".to_string(), 200, body.clone()),
                ("/vacio".to_string(), 200, vec![]),
                ("/non".to_string(), 404, vec![]),
            ],
        );

        let target = std::path::Path::new(&dir).join("Estarus-Setup.exe");
        let mut progresu: Vec<i64> = Vec::new();
        download_installer(
            &format!("http://127.0.0.1:{port}/ok"),
            &target,
            " tok ",
            None,
            Some(&mut |p: i64| progresu.push(p)),
        )
        .unwrap();
        let got = std::fs::read(&target).unwrap();
        assert_eq!(got, body);
        assert!(
            !progresu.is_empty() && *progresu.last().unwrap() == 100,
            "el porcentaxe: {progresu:?}"
        );
        assert!(verify_sha256(&target, &format!("{sum}\n")).is_ok());
        assert!(verify_sha256(&target, &"00".repeat(32)).is_err());
        assert!(verify_sha256(std::path::Path::new(&dir).join("non.zip").as_path(), "ab").is_err());

        assert!(download_installer(
            &format!("http://127.0.0.1:{port}/vacio"),
            &std::path::Path::new(&dir).join("vacio.exe"),
            "",
            None,
            None
        )
        .is_err());
        assert!(download_installer(
            &format!("http://127.0.0.1:{port}/non"),
            &std::path::Path::new(&dir).join("non.exe"),
            "",
            None,
            None
        )
        .is_err());
        assert!(download_installer(
            "http://127.0.0.1:9/non.zip",
            &std::path::Path::new(&dir).join("x"),
            "",
            None,
            None
        )
        .is_err());

        // El Bearer viaxa na descarga.
        download_installer(
            &format!("http://127.0.0.1:{port}/ok"),
            &std::path::Path::new(&dir).join("Estarus-Setup2.exe"),
            "tok",
            None,
            None,
        )
        .unwrap();

        let _ = _join;
    }

    #[test]
    #[ignore = "red real: solo se corre a mano con -- --ignored"]
    fn test_canal_real_e2e() {
        // La cadena completa contra el canal público: manifiesto (302 + firma)
        // → instalador en stream (redirect + sha256) → verificación.
        let cfg = ChannelConfig {
            manifest_url:
                "https://github.com/AntonioLites/Estarus-releases/releases/latest/download/update-manifest.json"
                    .into(),
            token: String::new(),
        };
        let manifest = fetch_manifest(&cfg).unwrap();
        assert!(!manifest.version.is_empty());
        assert!(!manifest.installer_url.is_empty());
        let dir = temp_dir("upd_real");
        let target = std::path::Path::new(&dir).join("Estarus-Setup.exe");
        download_installer(&manifest.installer_url, &target, "", None, None).unwrap();
        verify_sha256(&target, &manifest.sha256).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hidden_command_y_versiones() {
        let cmd = hidden_command("go", &["version"]);
        assert_eq!(cmd.name, "go");
        assert_eq!(cmd.args, vec!["go".to_string(), "version".to_string()]);
        assert!(cmd.hide_window);
        assert_eq!(cmd.creation_flags, 0x08000000);

        assert_eq!(compare_versions("0.1.153", "0.1.153"), 0);
        assert_eq!(compare_versions("v0.1.9", "0.1.10"), -1);
        assert_eq!(compare_versions("0.1.15-test", "0.1.14"), 1);
        assert_eq!(compare_versions("0.1.15", "0.1.15-test"), 1);
        assert_eq!(compare_versions("0.1.15-b", "0.1.15-a"), 1);
        assert_eq!(compare_versions("", "0.0.1"), -1);
        let (core, pre) = split_version(" v1.2.3-rc1 ");
        assert_eq!(core, [1, 2, 3]);
        assert_eq!(pre, "rc1");
        let (core, pre) = split_version("7");
        assert_eq!(core, [7, 0, 0]);
        assert!(pre.is_empty());
    }

    #[test]
    fn test_manifiestu_del_canal_los_campos_obligaos() {
        let buenu = UpdateManifest {
            version: "0.1.153".into(),
            installer_url: "https://github.com/AntonioLites/Estarus-releases/releases/download/v0.1.153/Estarus-Setup.exe".into(),
            sha256: "ab".repeat(32),
            notes: String::new(),
            signature: String::new(),
        };
        assert!(validate_update_manifest(&buenu).is_ok());
        let mut m = buenu.clone();
        m.version = "".into();
        assert!(validate_update_manifest(&m).is_err());
        let mut m = buenu.clone();
        m.installer_url = "http://x/Estarus-Setup.exe".into();
        assert!(validate_update_manifest(&m).is_err());
        let mut m = buenu.clone();
        m.sha256 = "abcd".into();
        assert!(validate_update_manifest(&m).is_err());
        let mut m = buenu;
        m.sha256 = "zz".repeat(32);
        assert!(validate_update_manifest(&m).is_err());

        // El llector: con BOM, ensin BOM y illegal.
        let con_bom = format!("\u{FEFF}{}", r#"{"version":"0.1.153","sha256":"ab"}"#);
        let m = decode_update_manifest(con_bom.as_bytes()).unwrap();
        assert_eq!(m.version, "0.1.153");
        let m = decode_update_manifest(r#"{"version":"0.1.153"}"#.as_bytes()).unwrap();
        assert_eq!(m.version, "0.1.153");
        assert!(decode_update_manifest(b"{").is_err());
    }

    #[test]
    fn test_p13_verify_update_manifest_signature() {
        let m = UpdateManifest {
            version: "0.1.43".into(),
            installer_url: "https://github.com/AntonioLites/Estarus-releases/releases/download/v0.1.43/Estarus-Setup.exe".into(),
            sha256: "ab".repeat(32),
            notes: "prueba".into(),
            signature: String::new(),
        };
        // Sin firma → erru.
        assert!(verify_update_manifest_signature(&m).is_err());

        // Firma de ceros non válida.
        let mut ceros = m.clone();
        ceros.signature = base64_std(&[0u8; 64]);
        assert!(!verify_update_manifest_signature(&ceros).unwrap());
    }

    #[test]
    fn test_p13_fetch_manifest_rejects_unsigned() {
        // Base de prueba con clave real del canal pa la firma.
        let manifest_json = r#"{"version":"0.1.43","installer_url":"https://canal.example/Estarus-Setup.exe","sha256":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef"}"#;
        let (port, join) = spawn_test_server(
            1,
            vec![(
                "/signed".to_string(),
                200,
                manifest_json.as_bytes().to_vec(),
            )],
        );
        let cfg = ChannelConfig {
            manifest_url: format!("http://127.0.0.1:{port}/signed"),
            token: String::new(),
        };
        // Esti manifiestu nun lleva firma → recházase.
        assert!(fetch_manifest_from_url(&cfg, &cfg.manifest_url).is_err());
        let _ = join;
    }

    // --- servidor de prueba (equivalente a httptest.NewServer) ---

    fn spawn_test_server(
        requests: usize,
        routes: Vec<(String, u16, Vec<u8>)>,
    ) -> (u16, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let join = std::thread::spawn(move || {
            // `requests` peticiones exactes: el bucle tien llende fixa, asina
            // que'l xoin remata (a diferencia del iterador `incoming()`, que
            // nun fina nunca y bloquiaría'l procesu de test).
            for _ in 0..requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n_read = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n_read]);
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let (status, body) = match routes.iter().find(|(p, _, _)| *p == path) {
                    Some((_, s, b)) => (*s, b.clone()),
                    None => (404, vec![]),
                };
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    _ => "Status",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (port, join)
    }

    fn base64_std(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        let mut i = 0;
        while i + 2 < bytes.len() {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
            out.push(T[(n >> 18) as usize % 64] as char);
            out.push(T[(n >> 12) as usize % 64] as char);
            out.push(T[(n >> 6) as usize % 64] as char);
            out.push(T[n as usize % 64] as char);
            i += 3;
        }
        let rem = bytes.len() - i;
        if rem == 1 {
            let n = (bytes[i] as u32) << 16;
            out.push(T[(n >> 18) as usize % 64] as char);
            out.push(T[(n >> 12) as usize % 64] as char);
            out.push_str("==");
        } else if rem == 2 {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(T[(n >> 18) as usize % 64] as char);
            out.push(T[(n >> 12) as usize % 64] as char);
            out.push(T[(n >> 6) as usize % 64] as char);
            out.push('=');
        }
        out
    }
}
