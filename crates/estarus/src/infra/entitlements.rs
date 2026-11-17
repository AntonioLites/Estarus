//! Permisos y catálogu de módulos, port 1:1 de
//! `Estarus/internal/estarus/infra/entitlements.go`.
//!
//! L'estáu de permisos xunta'l rol local del asientu colos features del
//! asientu na Centralita. El `ModuleStore` guarda'l catálogu local de módulos.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// L'estáu de permisos del asientu (`infra.EntitlementsState`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EntitlementsState {
    pub role: String,
    #[serde(rename = "can_use_local_engines")]
    pub can_use_local_engines: bool,
    #[serde(rename = "can_use_lab_tools")]
    pub can_use_lab_tools: bool,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default, rename = "seat_features")]
    pub seat_features: Vec<String>,
    #[serde(default)]
    pub modules: Vec<ModuleStatus>,
    #[serde(default)]
    pub message: String,
    /// account | seat | admin
    #[serde(default)]
    pub source: String,
}

/// La vista d'un módulu pa la UI (`infra.ModuleStatus`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModuleStatus {
    pub feature: String,
    pub name: String,
    pub version: String,
    pub installed: bool,
    pub allowed: bool,
    #[serde(rename = "needs_download")]
    pub needs_download: bool,
    #[serde(default)]
    pub message: String,
}

/// La fila del catálogu con estáu d'instaladura (`infra.ModuleMeta`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModuleMeta {
    pub feature: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "package_url", default)]
    pub package_url: String,
    #[serde(rename = "sha256", default)]
    pub sha256: String,
    pub installed: bool,
    #[serde(rename = "install_path", default)]
    pub install_path: String,
}

/// La forma del `catalog.json` del discu.
#[derive(Debug, Default, serde::Deserialize)]
struct ModulesCatalogFile {
    #[serde(default)]
    modules: Vec<CatalogItem>,
}

#[derive(Debug, Default, serde::Deserialize)]
struct CatalogItem {
    #[serde(default)]
    feature: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default, rename = "package_url")]
    package_url: String,
    #[serde(default, rename = "sha256")]
    sha256: String,
}

/// Almacén local del catálogu de módulos del asientu (`infra.ModuleStore`).
pub struct ModuleStore {
    data_dir: PathBuf,
    registry: RwLock<HashMap<String, ModuleMeta>>,
}

impl ModuleStore {
    /// Equivalente a `NewModuleStore`: constrúi l'almacén cola carpeta resuelta.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            registry: RwLock::new(HashMap::new()),
        }
    }

    /// Prepara la carpeta y carga'l catálogu.
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        self.load_local_registry();
    }

    /// Lée `catalog.json` y reconstrúi'l rexistru.
    pub fn load_local_registry(&self) {
        let catalog_path = self.data_dir.join("catalog.json");
        let payload = match std::fs::read_to_string(&catalog_path) {
            Ok(p) => p,
            Err(_) => {
                // Siembra un catálogu baleru; l'alministrador suelta paquetes dempués.
                let _ = std::fs::write(&catalog_path, "{\n  \"modules\": []\n}\n");
                return;
            }
        };
        let Ok(file) = serde_json::from_str::<ModulesCatalogFile>(&payload) else {
            return;
        };
        let mut registry = self.registry.write().unwrap_or_else(|e| e.into_inner());
        for item in file.modules {
            let feature = item.feature.trim().to_lowercase();
            if feature.is_empty() {
                continue;
            }
            let path = self.data_dir.join(&feature);
            let installed = path.exists();
            registry.insert(
                feature,
                ModuleMeta {
                    feature: item.feature.trim().to_lowercase(),
                    name: item.name,
                    version: item.version,
                    package_url: item.package_url,
                    sha256: item.sha256.trim().to_lowercase(),
                    installed,
                    install_path: path.to_string_lossy().to_string(),
                },
            );
        }
    }

    /// Devuelve la vista d'un módulu pal estáu de permisos dadu.
    pub fn status_for(&self, feature: &str, allowed: bool) -> ModuleStatus {
        let feature = feature.trim().to_lowercase();
        let meta = {
            let reg = self.registry.read().unwrap_or_else(|e| e.into_inner());
            reg.get(&feature).cloned()
        };
        let ok = meta.is_some();
        let name = match &meta {
            Some(m) if !m.name.is_empty() => m.name.clone(),
            _ => feature.clone(),
        };
        let version = meta.as_ref().map(|m| m.version.clone()).unwrap_or_default();
        let package_url = meta
            .as_ref()
            .map(|m| m.package_url.clone())
            .unwrap_or_default();

        let dir = self.data_dir.join(&feature);
        let installed = ok && dir.exists();
        // Como en Go: ensin fila nel catálogu, la carpeta tamién cunta.
        let installed = installed || (!ok && dir.exists());

        let mut st = ModuleStatus {
            feature,
            name,
            version,
            installed,
            allowed,
            needs_download: allowed && !installed && ok && !package_url.is_empty(),
            message: String::new(),
        };
        if !allowed {
            st.message = "Sin permiso en el asiento".to_string();
        } else if st.needs_download {
            st.message = "Permiso concedido: descarga el módulo para usarlo".to_string();
        } else if installed {
            st.message = "Listo".to_string();
        } else if allowed {
            st.message = "Permiso concedido (módulo embebido o pendiente de catálogo)".to_string();
        }
        st
    }

    /// Baxa y descomprime'l ZIP del módulu validando'l hash.
    pub fn install_package(&self, meta: ModuleMeta) -> Result<(), String> {
        let url = meta.package_url.trim().to_string();
        let scheme = url.split("://").next().unwrap_or("").to_lowercase();
        if scheme != "https" && scheme != "file" {
            return Err("el paquete del módulo debe ser una URL https:// o file://".to_string());
        }
        let _ = std::fs::create_dir_all(&self.data_dir);
        let tmp_zip = self.data_dir.join(format!("{}.download.zip", meta.feature));

        let raw: Vec<u8> = if scheme == "file" {
            let path = file_url_path(&url);
            std::fs::read(&path).map_err(|_| format!("no se pudo abrir {path}"))?
        } else {
            crate::stores::plugins::fetch_url_bytes(&url).map_err(|e| e.to_string())?
        };

        let sum = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(&raw);
            hex::encode(hasher.finalize())
        };
        let expect = meta.sha256.trim().to_lowercase();
        if !expect.is_empty() && !sum.eq_ignore_ascii_case(&expect) {
            let _ = std::fs::remove_file(&tmp_zip);
            return Err("el hash SHA-256 del módulo no coincide; descarga cancelada".to_string());
        }
        let _ = std::fs::write(&tmp_zip, &raw);

        let dest = self.data_dir.join(&meta.feature);
        let _ = std::fs::remove_dir_all(&dest);
        if let Err(e) = unzip_module(&tmp_zip, &dest) {
            let _ = std::fs::remove_dir_all(&dest);
            let _ = std::fs::remove_file(&tmp_zip);
            return Err(e);
        }
        let _ = std::fs::remove_file(&tmp_zip);

        let mut meta = meta;
        meta.installed = true;
        meta.install_path = dest.to_string_lossy().to_string();
        self.registry
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(meta.feature.clone(), meta.clone());
        let marca = format!(
            "{{\"feature\":\"{}\",\"version\":\"{}\",\"sha256\":\"{}\"}}\n",
            meta.feature, meta.version, sum
        );
        let _ = std::fs::write(dest.join("INSTALLED.json"), marca);
        Ok(())
    }
}

/// Descomprime un ZIP con busca de camín seguro (`UnzipModule`).
pub fn unzip_module(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let raw = entry.mangled_name();
        let name = raw.to_string_lossy().replace('\\', "/");
        let cleaned = normalize_zip_name(&name);
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            continue;
        }
        if cleaned.starts_with("../") || Path::new(&cleaned).is_absolute() {
            continue;
        }
        let target = dest.join(&cleaned);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&target);
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// `filepath.Clean` simplificáu pa nomes internos del ZIP.
fn normalize_zip_name(name: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for p in name.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// `DefaultDataDir`: resuelve `%LOCALAPPDATA%` (o la alternativa estándar) y
/// apila la subcarpeta pedida, como fixo'l restu d'almacenes.
pub fn default_data_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("LOCALAPPDATA") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => crate::stores::user_config_dir(),
    };
    base.join("Estarus").join(sub)
}

/// Xunta llistes de permisos ensin duplicaos (`MergeFeatures`).
pub fn merge_features(base: &[String], extra: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for list in [base, extra] {
        for f in list {
            let f = f.trim().to_lowercase();
            if f.is_empty() || seen.iter().any(|s| s == &f) {
                continue;
            }
            seen.push(f.clone());
            out.push(f);
        }
    }
    out
}

/// Aceita solo un nome sueltu de catálogu: ensin separadores, ensin `.` ni `..`.
pub fn valid_module_feature(feature: &str) -> bool {
    if feature.is_empty() || feature == "." || feature == ".." {
        return false;
    }
    !feature.contains('/') && !feature.contains('\\')
}

/// Resolución del camín d'una URL `file://` (paridá de la rama file:// de Go:
/// `Host + Path` cuando l'host nun ye localhost — así llega `file://C:/...`).
fn file_url_path(url: &str) -> String {
    let rest = if url.len() >= 7 && url[..7].eq_ignore_ascii_case("file://") {
        &url[7..]
    } else {
        url
    };
    match rest.find('/') {
        Some(idx) => {
            let (host, path) = rest.split_at(idx);
            if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
                path.to_string()
            } else {
                format!("{host}{path}")
            }
        }
        None => rest.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_module_store_y_local_dir() {
        let _lock = env_lock();
        let dir = temp_dir("ent_dir");
        let m = ModuleStore::new(&dir);
        assert!(m
            .registry
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty());

        // %LOCALAPPDATA% controláu: la subcarpeta apíase.
        std::env::set_var("LOCALAPPDATA", &dir);
        let got = default_data_dir("mods")
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            got.ends_with(&format!("{}/Estarus/mods", dir.replace('\\', "/"))),
            "DefaultDataDir con LOCALAPPDATA: {got}"
        );
        // Ensin LOCALAPPDATA cai en UserConfigDir.
        std::env::set_var("LOCALAPPDATA", "");
        let got = default_data_dir("mods")
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            got.ends_with("Estarus/mods"),
            "DefaultDataDir ensin LOCALAPPDATA: {got}"
        );
    }

    #[test]
    fn test_module_store_catalogu_y_estau() {
        let _lock = env_lock();
        let dir = temp_dir("ent_catalog");

        // Primer Start ensin catalog.json: siembra l'únicu ficheru.
        let m = ModuleStore::new(&dir);
        m.start();
        assert!(std::fs::metadata(std::path::Path::new(&dir).join("catalog.json")).is_ok());

        // Catálogu con tres módulos: ún instaláu, otru non y ún ensin nome.
        let catalogo = r#"{"modules":[
          {"feature":"Alpha","name":"Alfa","version":"1.0","package_url":"https://x/a.zip","sha256":"  AB  "},
          {"feature":"beta","name":"","version":"2","package_url":"https://x/b.zip","sha256":"cd"},
          {"feature":"","name":" ensin alta"}]}"#;
        std::fs::write(std::path::Path::new(&dir).join("catalog.json"), catalogo).unwrap();
        std::fs::create_dir_all(std::path::Path::new(&dir).join("alpha")).unwrap();
        let m = ModuleStore::new(&dir);
        m.start();
        {
            let reg = m.registry.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(reg.len(), 2, "el nome bueu nun se da d'alta");
            let alpha = reg.get("alpha").unwrap();
            assert!(alpha.installed && alpha.name == "Alfa" && alpha.sha256 == "ab");
            assert!(alpha
                .install_path
                .to_lowercase()
                .contains(&format!("alpha").to_lowercase()));
            assert!(!reg.get("beta").unwrap().installed);
        }
        // El JSON corruptu nun reventa'l Start.
        std::fs::write(std::path::Path::new(&dir).join("catalog.json"), "{").unwrap();
        let corruptu = ModuleStore::new(&dir);
        corruptu.start();
        assert_eq!(
            corruptu
                .registry
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .len(),
            0,
            "con catálogu illegal el rexistru queda baleru"
        );
    }

    #[test]
    fn test_module_store_status_for() {
        let _lock = env_lock();
        let dir = temp_dir("ent_status");
        std::fs::write(
            std::path::Path::new(&dir).join("catalog.json"),
            r#"{"modules":[{"feature":"uno","name":"Uno","version":"1","package_url":"https://x/uno.zip","sha256":"ab"},
               {"feature":"dos","name":"Dos","version":"2","package_url":"","sha256":"cd"},
               {"feature":"cuatro","name":"Cuatro","version":"4","package_url":"https://x/cuatro.zip","sha256":"ef"}]}"#,
        )
        .unwrap();
        std::fs::create_dir_all(std::path::Path::new(&dir).join("uno")).unwrap();
        let m = ModuleStore::new(&dir);
        m.start();

        let st = m.status_for(" UNO ", true);
        assert!(st.installed && st.name == "Uno" && st.message == "Listo" && !st.needs_download);
        // Con package_url y ensin carpeta: pide descarga.
        let st = m.status_for("cuatro", true);
        assert!(
            !st.installed && st.needs_download && st.message.contains("descarga el módulo"),
            "permitíu con descarga pendiente: {st:?}"
        );
        // Ensin package_url queda como pendiente de catálogu.
        let st = m.status_for("dos", true);
        assert!(
            !st.installed && !st.needs_download && st.message.contains("pendiente de catálogo"),
            "módulu ensin package_url: {st:?}"
        );
        let st = m.status_for("uno", false);
        assert!(!st.allowed && st.message == "Sin permiso en el asiento");
        // nun ta'l catálogu pero la carpeta esiste: módulu embebíu, yá instaláu.
        std::fs::create_dir_all(std::path::Path::new(&dir).join("tres")).unwrap();
        let st = m.status_for("tres", true);
        assert!(st.installed && !st.needs_download && st.message == "Listo");
        // nun ta en nengún sitiu pero ta permitíu: pendiente de catálogu.
        let st = m.status_for("cinco", true);
        assert!(
            !st.installed && !st.needs_download && st.message.contains("pendiente de catálogo"),
            "módulu ensin catálogu nin carpeta: {st:?}"
        );
    }

    fn build_module_zip(path: &std::path::Path) -> Vec<u8> {
        use std::io::Write;
        let file = std::fs::File::create(path).unwrap();
        let mut w = zip::ZipWriter::new(file);
        let opts: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for name in ["README.md", "nesto/nidiu.txt", "../fugitivu.txt"] {
            w.start_file(name, opts).unwrap();
            w.write_all(name.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        std::fs::read(path).unwrap()
    }

    #[test]
    fn test_module_store_install_package_y_unzip() {
        let _lock = env_lock();
        let dir = temp_dir("ent_install");

        let zip_path = std::path::Path::new(&dir).join("modulo.zip");
        let raw = build_module_zip(&zip_path);
        let sum = {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(&raw);
            hex::encode(h.finalize())
        };

        let m = ModuleStore::new(&dir);
        m.install_package(ModuleMeta {
            feature: "demo".into(),
            name: "Demo".into(),
            version: "1".into(),
            package_url: format!("file://{}", zip_path.to_string_lossy().replace('\\', "/")),
            sha256: sum.clone(),
            installed: false,
            install_path: String::new(),
        })
        .unwrap();
        assert!(m.status_for("demo", true).installed);
        let marca = std::fs::read_to_string(
            std::path::Path::new(&dir)
                .join("demo")
                .join("INSTALLED.json"),
        )
        .unwrap();
        assert!(
            marca.contains(r#""feature":"demo""#) && marca.contains(&sum),
            "{marca}"
        );
        assert!(std::fs::metadata(
            std::path::Path::new(&dir)
                .join("demo")
                .join("nesto")
                .join("nidiu.txt")
        )
        .is_ok());

        // Hash que nun concuerda: descarga cancelada.
        let err = m.install_package(ModuleMeta {
            feature: "demo".into(),
            package_url: format!("file://{}", zip_path.to_string_lossy().replace('\\', "/")),
            sha256: "00".repeat(32),
            ..Default::default()
        });
        assert!(err.is_err(), "un hash malu tien que cancelar la descarga");
        // Esquema non admitíu.
        assert!(m
            .install_package(ModuleMeta {
                feature: "demo".into(),
                package_url: "http://x/modulo.zip".into(),
                ..Default::default()
            })
            .is_err());
        // Ficheru inexistente.
        assert!(m
            .install_package(ModuleMeta {
                feature: "demo".into(),
                package_url: format!("file://{}/non.zip", dir.replace('\\', "/")),
                ..Default::default()
            })
            .is_err());
        // Unzip direutu sobre un ZIP corruptu.
        let corruptu = std::path::Path::new(&dir).join("corruptu.zip");
        std::fs::write(&corruptu, "non ye un zip").unwrap();
        assert!(unzip_module(&corruptu, &std::path::Path::new(&dir).join("x")).is_err());
    }

    #[test]
    fn test_aduydes_de_permisos() {
        let xuntes = merge_features(
            &[" A ".into(), "".into(), "b".into()],
            &["B".into(), "c".into(), "  ".into()],
        );
        assert_eq!(
            xuntes,
            vec!["a", "b", "c"],
            "MergeFeatures deduplica y minúsculiza"
        );
        let vaciu = merge_features(&[], &[]);
        assert!(vaciu.is_empty(), "MergeFeatures devuelve llista, non nil");
        for malu in ["", ".", "..", "a/b", r"a\b"] {
            assert!(
                !valid_module_feature(malu),
                "{malu:?} nun ye un nome válidu"
            );
        }
        for buenu in ["a", "mod_1", "9"] {
            assert!(valid_module_feature(buenu), "{buenu:?} ye un nome válidu");
        }
    }
}
