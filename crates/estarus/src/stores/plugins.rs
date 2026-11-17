//! Plugins / marketplace (nota 24). Port 1:1 de `plugins_store.go` + la parte
//! pura de `plugins_runtime.go` (instalación desde paquete, marketplaces, zip).
//!
//! Un plugin es un paquete con manifest plugin.json {name, version,
//! description, author{name}, license, skills, commands, mcpServers,
//! userConfig}. La verificación de integridad usa un seed
//! (".estarus-plugin-seed.json") con SHA-256 + marketplace, mirando el
//! ".zcode-plugin-seed.json" de ZCode. Precedencia: usuario > plugin >
//! bundled.

use std::collections::BTreeMap;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::stores::{data_dir, truncate_runes};

pub const PLUGIN_NOT_FOUND: &str = "plugin no encontrada";

pub const PLUGIN_SOURCE_USER: &str = "user";
pub const PLUGIN_SOURCE_BUNDLED: &str = "bundled";

/// El plugin.json de un plugin. El campo `tools` (opcional) permite a un
/// módulo contribuir HERRAMIENTAS NATIVAS/Schema al wire del modelo, al lado
/// de skills/commands/mcpServers (paridad ZCode: los plugins NO declaran
/// tools; Estarus sí lo permite — vía MCP sería la otra vía).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginManifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: PluginAuthor,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(rename = "mcpServers", default)]
    pub mcp_servers: Vec<McpServerSpec>,
    #[serde(default)]
    pub tools: Vec<PluginToolSpec>,
    #[serde(
        rename = "userConfig",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub user_config: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginAuthor {
    #[serde(default)]
    pub name: String,
}

/// Definición de una herramienta contribuida por un plugin. El schema sigue el
/// formato wire de ZCode (09-tools-full.md): name + description +
/// input_schema (JSON Schema draft 2020-12). `side_effect` marca la
/// herramienta como mutante → prohibida en modo plan pre-aprobación y en
/// tareas de inspección readonly (respetando el gate de plan/aprobación).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginToolSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(
        rename = "input_schema",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub input_schema: Option<serde_json::Map<String, serde_json::Value>>,
    /// opcional: comando a ejecutar (stdout = resultado)
    #[serde(default)]
    pub command: String,
    #[serde(rename = "side_effect", default)]
    pub side_effect: bool,
    #[serde(rename = "needs_approval", default)]
    pub needs_approval: bool,
}

/// Vista pública de una herramienta contribuida por plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginToolInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub plugin: String,
    #[serde(rename = "side_effect", default)]
    pub side_effect: bool,
    #[serde(rename = "needs_approval", default)]
    pub needs_approval: bool,
}

/// Vista pública de un plugin descubierto/instalado.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    /// user | bundled
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(rename = "mcp_servers", default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_server_specs: Vec<McpServerSpec>,
    #[serde(
        rename = "seed_hash",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub seed_hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marketplace: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpServerSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketplaceInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(rename = "added_at", default, skip_serializing_if = "String::is_empty")]
    pub added_at: String,
}

/// Entrada del catálogo remoto de un marketplace.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketplacePlugin {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    #[serde(rename = "package_url", default)]
    pub package_url: String,
    #[serde(default)]
    pub sha256: String,
}

/// Respuesta de un marketplace remoto (JSON).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketplaceListing {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub plugins: Vec<MarketplacePlugin>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginsSettingsFile {
    /// Plugins desactivados explícitamente (por defecto un plugin está
    /// activo). Semántica: ausente de la lista = activo.
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub marketplaces: Vec<MarketplaceInfo>,
}

#[derive(Debug, Default)]
struct PluginsInner {
    plugins: BTreeMap<String, PluginInfo>,
    settings: PluginsSettingsFile,
    listings: BTreeMap<String, MarketplaceListing>,
}

/// Descubre plugins en dos raíces (usuario `%APPDATA%\Estarus\plugins` +
/// bundled modules/plugins), guarda estados (enabled) y marketplaces en
/// plugins-settings.json, y verifica la integridad con el seed SHA-256.
pub struct PluginsStore {
    user_dir: PathBuf,
    settings_path: PathBuf,
    inner: RwLock<PluginsInner>,
}

impl PluginsStore {
    /// Paridá de `newPluginsStore`.
    pub fn new() -> Self {
        Self::with_base(data_dir())
    }

    /// Constructor con la base (`...\Estarus`) explícita para los tests.
    pub fn with_base(base: PathBuf) -> Self {
        Self::with_paths(
            base.join("Estarus").join("plugins"),
            base.join("Estarus").join("plugins-settings.json"),
        )
    }

    /// Constructor con las dos rutas explícitas (los tests de Go asignan
    /// `userDir` y `settingsPath` a mano).
    pub fn with_paths(user_dir: PathBuf, settings_path: PathBuf) -> Self {
        Self {
            user_dir,
            settings_path,
            inner: RwLock::new(PluginsInner::default()),
        }
    }

    pub fn user_dir(&self) -> &Path {
        &self.user_dir
    }

    pub fn settings_path(&self) -> &Path {
        &self.settings_path
    }

    /// Paridá de `start`: settings + raíz bundled + raíz del usuario.
    pub fn start(&self) {
        self.load_settings();
        if let Some(root) = find_bundled_plugins_root() {
            self.scan_root(&root, PLUGIN_SOURCE_BUNDLED);
        }
        let _ = std::fs::create_dir_all(&self.user_dir);
        self.scan_root(&self.user_dir, PLUGIN_SOURCE_USER);
        // F8: `refreshPluginToolRegistry(s.contributedToolDefs())` — el
        // registro de tools de plugins del agente llega con el runtime
        // (agent_plugin_tools.go).
    }

    /// Paridá de `loadSettings`.
    pub fn load_settings(&self) {
        let raw = match std::fs::read(&self.settings_path) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        if let Ok(cfg) = serde_json::from_slice::<PluginsSettingsFile>(&raw) {
            self.inner.write().unwrap().settings = cfg;
        }
    }

    /// Paridá de `saveSettings`: JSON indentado a settingsPath (los llamadores
    /// de Go ya llevan el mutex; aquí el guard lo toma cada método).
    fn save_settings(&self, settings: &PluginsSettingsFile) -> Result<(), String> {
        let raw = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        if let Some(parent) = self.settings_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.settings_path, raw).map_err(|e| e.to_string())
    }

    /// Paridá de `scanRoot`: explora root/<name>/plugin.json y registra cada
    /// plugin válido. La raíz escaneada última gana (precedencia usuario >
    /// bundled).
    pub fn scan_root(&self, root: &Path, source: &str) {
        let entries = match std::fs::read_dir(root) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let folder = entry.file_name().to_string_lossy().to_string();
            let name = folder.trim().to_lowercase();
            if !plugin_name_valid(&name) {
                continue;
            }
            let manifest_path = root.join(&folder).join("plugin.json");
            let raw = match std::fs::read(&manifest_path) {
                Ok(raw) => raw,
                Err(_) => continue,
            };
            let mut manifest: PluginManifest = match serde_json::from_slice(&raw) {
                Ok(manifest) => manifest,
                Err(_) => continue,
            };
            manifest.name = manifest.name.trim().to_lowercase();
            if manifest.name.is_empty() || manifest.name != name {
                continue;
            }
            if manifest.version.trim().is_empty() {
                continue;
            }
            let dir = root.join(&folder);
            let (seed_hash, marketplace) = read_plugin_seed_at(&dir);
            let info = PluginInfo {
                name: manifest.name.clone(),
                version: manifest.version.trim().to_string(),
                description: truncate_runes(&manifest.description, 1024),
                author: manifest.author.name.trim().to_string(),
                license: manifest.license.trim().to_string(),
                source: source.to_string(),
                path: dir.to_string_lossy().to_string(),
                enabled: false,
                mcp_server_specs: manifest.mcp_servers,
                seed_hash,
                marketplace,
            };
            self.inner
                .write()
                .unwrap()
                .plugins
                .insert(info.name.clone(), info);
        }
    }

    /// Paridá de `list`: plugins descubiertos (bundled + usuario) con su
    /// estado activo, ordenados por nombre.
    pub fn list(&self) -> Vec<PluginInfo> {
        let inner = self.inner.read().unwrap();
        let mut infos: Vec<PluginInfo> = inner.plugins.values().cloned().collect();
        for info in infos.iter_mut() {
            info.enabled = is_enabled_locked(&inner.settings, &info.name);
        }
        infos.sort_by_key(|a| a.name.to_lowercase());
        infos
    }

    /// Paridá de `resolve` (plugins_runtime.go).
    pub fn resolve(&self, name: &str) -> Option<PluginInfo> {
        let name = name.trim().to_lowercase();
        self.inner.read().unwrap().plugins.get(&name).cloned()
    }

    /// Paridá de `setEnabled`.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> Result<(), String> {
        let name = name.trim().to_lowercase();
        let mut inner = self.inner.write().unwrap();
        if !inner.plugins.contains_key(&name) {
            return Err(PLUGIN_NOT_FOUND.to_string());
        }
        let mut kept: Vec<String> = inner
            .settings
            .disabled
            .iter()
            .filter(|item| !item.eq_ignore_ascii_case(&name))
            .cloned()
            .collect();
        if !enabled {
            kept.push(name);
        }
        inner.settings.disabled = kept;
        let settings = inner.settings.clone();
        drop(inner);
        self.save_settings(&settings)
    }

    /// Paridá de `contributedSkillDirs`: dirs de skills de los plugins activos.
    pub fn contributed_skill_dirs(&self) -> Vec<String> {
        let inner = self.inner.read().unwrap();
        let mut out = Vec::new();
        for info in inner.plugins.values() {
            if !is_enabled_locked(&inner.settings, &info.name) {
                continue;
            }
            let dir = Path::new(&info.path).join("skills");
            if dir_exists(&dir) {
                out.push(dir.to_string_lossy().to_string());
            }
        }
        out
    }

    /// Paridá de `contributedCommandDirs`: dirs de comandos de los plugins
    /// activos.
    pub fn contributed_command_dirs(&self) -> Vec<String> {
        let inner = self.inner.read().unwrap();
        let mut out = Vec::new();
        for info in inner.plugins.values() {
            if !is_enabled_locked(&inner.settings, &info.name) {
                continue;
            }
            let dir = Path::new(&info.path).join("commands");
            if dir_exists(&dir) {
                out.push(dir.to_string_lossy().to_string());
            }
        }
        out
    }

    /// Paridá de `pluginMCPServers`: servidores MCP declarados por plugins
    /// activos.
    pub fn plugin_mcp_servers(&self) -> Vec<McpServerSpec> {
        let inner = self.inner.read().unwrap();
        let mut out = Vec::new();
        for info in inner.plugins.values() {
            if !is_enabled_locked(&inner.settings, &info.name) {
                continue;
            }
            out.extend(info.mcp_server_specs.iter().cloned());
        }
        out
    }

    /// Paridá de `contributedToolDefs`: herramientas declaradas por los
    /// plugins activos. Re-lectura del manifest a disco (los manifest no se
    /// guardan en memoria completos).
    pub fn contributed_tool_defs(&self) -> Vec<PluginToolSpec> {
        let inner = self.inner.read().unwrap();
        let mut out = Vec::new();
        for info in inner.plugins.values() {
            if !is_enabled_locked(&inner.settings, &info.name) {
                continue;
            }
            let raw = match std::fs::read(Path::new(&info.path).join("plugin.json")) {
                Ok(raw) => raw,
                Err(_) => continue,
            };
            let manifest: PluginManifest = match serde_json::from_slice(&raw) {
                Ok(manifest) => manifest,
                Err(_) => continue,
            };
            for mut t in manifest.tools {
                if t.name.trim().is_empty() {
                    continue;
                }
                if t.input_schema.is_none() {
                    let mut schema = serde_json::Map::new();
                    schema.insert(
                        "type".to_string(),
                        serde_json::Value::String("object".to_string()),
                    );
                    schema.insert(
                        "properties".to_string(),
                        serde_json::Value::Object(serde_json::Map::new()),
                    );
                    t.input_schema = Some(schema);
                }
                out.push(t);
            }
        }
        out
    }

    /// Paridá de `pluginToolView`: vista pública de las herramientas
    /// contribuidas por plugins activos (bridge ListPluginTools para la UI),
    /// con el nombre del plugin que la declara.
    pub fn plugin_tool_view(&self) -> Vec<PluginToolInfo> {
        let inner = self.inner.read().unwrap();
        let mut out = Vec::new();
        for info in inner.plugins.values() {
            if !is_enabled_locked(&inner.settings, &info.name) {
                continue;
            }
            let raw = match std::fs::read(Path::new(&info.path).join("plugin.json")) {
                Ok(raw) => raw,
                Err(_) => continue,
            };
            let manifest: PluginManifest = match serde_json::from_slice(&raw) {
                Ok(manifest) => manifest,
                Err(_) => continue,
            };
            for t in manifest.tools {
                let name = t.name.trim().to_string();
                if name.is_empty() {
                    continue;
                }
                out.push(PluginToolInfo {
                    name,
                    description: t.description,
                    plugin: info.name.clone(),
                    side_effect: t.side_effect,
                    needs_approval: t.needs_approval,
                });
            }
        }
        out
    }

    // --- plugins_runtime.go: los tests de Go usan `&App{plugins: s}` como
    // mero portador; en Rust los métodos cuelgan del store (la indirección del
    // bridge llega en F8). ---

    /// Paridá de `InstallPluginURL`: instala un plugin desde un ZIP https:// o
    /// file:// verificando SHA-256 (si sha256 no está vacío). El paquete debe
    /// contener plugin.json en la raíz.
    pub fn install_plugin_url(
        &self,
        install_url: &str,
        sha256: &str,
    ) -> Result<PluginInfo, String> {
        if install_url.trim().is_empty() {
            return Err("especifica una URL del paquete del plugin".to_string());
        }
        // Go escribe el ZIP a un temp y lo reabre; aquí el paquete viaja en
        // memoria (mismo flujo, un paso de disco menos).
        let raw = fetch_url_bytes(install_url)?;
        let sum = hex::encode(Sha256::digest(&raw));
        let expect = sha256.trim().to_lowercase();
        if !expect.is_empty() && !sum.eq_ignore_ascii_case(&expect) {
            return Err(
                "el hash SHA-256 del plugin no coincide; instalación cancelada".to_string(),
            );
        }

        // El ZIP debe contener plugin.json en la raíz para conocer el nombre.
        let name = zip_manifest_name_from_reader(std::io::Cursor::new(&raw))?;
        // Los paquetes de plugin llevan la carpeta del plugin en la raíz; se
        // descomprime a la raíz del usuario para que la carpeta del plugin
        // quede como userDir/<name>/.
        std::fs::create_dir_all(&self.user_dir).map_err(|e| e.to_string())?;
        let dest = self.user_dir.join(&name);
        let _ = std::fs::remove_dir_all(&dest);
        unzip_module_reader(std::io::Cursor::new(&raw), &self.user_dir)?;
        let mut seed = serde_json::Map::new();
        seed.insert("hash".to_string(), serde_json::Value::String(sum));
        seed.insert("version".to_string(), serde_json::json!(1));
        seed.insert(
            "plugin".to_string(),
            serde_json::Value::String(name.clone()),
        );
        seed.insert(
            "source".to_string(),
            serde_json::Value::String("zip".to_string()),
        );
        seed.insert(
            "installedAt".to_string(),
            serde_json::Value::String(crate::stores::now_rfc3339()),
        );
        let raw_seed = serde_json::to_vec_pretty(&seed).unwrap_or_default();
        let _ = std::fs::write(dest.join(".estarus-plugin-seed.json"), raw_seed);

        self.scan_root(&self.user_dir, PLUGIN_SOURCE_USER);
        // F8: `a.syncPluginContributions()` — resincroniza skills/comandos/mcp
        // en los stores correspondientes (plugins_runtime.go).
        self.resolve(&name)
            .ok_or_else(|| PLUGIN_NOT_FOUND.to_string())
    }

    /// Paridá de `InstallPlugin`: instala por nombre desde el catálogo de un
    /// marketplace ya refrescado (RefreshMarketplace).
    pub fn install_plugin(&self, name: &str) -> Result<PluginInfo, String> {
        let name = name.trim().to_lowercase();
        let inner = self.inner.read().unwrap();
        let mut found: Option<MarketplacePlugin> = None;
        for listing in inner.listings.values() {
            for item in &listing.plugins {
                if item.name.eq_ignore_ascii_case(&name) {
                    found = Some(item.clone());
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        drop(inner);
        match found {
            Some(item) => self.install_plugin_url(&item.package_url, &item.sha256),
            None => Err(format!(
                "plugin «{name}» no encontrada en ningún marketplace; refresca un marketplace primero"
            )),
        }
    }

    /// Paridá de `RemovePlugin`: quita un plugin instalado por el usuario (el
    /// bundled no se toca, se marca no-activo solo si hace falta).
    pub fn remove_plugin(&self, name: &str) -> Result<(), String> {
        let name = name.trim().to_lowercase();
        let info = self.inner.read().unwrap().plugins.get(&name).cloned();
        let info = match info {
            Some(info) => info,
            None => return Err(PLUGIN_NOT_FOUND.to_string()),
        };
        if info.source != PLUGIN_SOURCE_USER {
            // Bundled: no se borra, se desactiva (preserva el paquete).
            return self.set_enabled(&name, false);
        }
        let _ = std::fs::remove_dir_all(self.user_dir.join(&info.name));
        self.inner.write().unwrap().plugins.remove(&name);
        // F8: `a.syncPluginContributions()`.
        Ok(())
    }

    /// Paridá de `ListMarketplaces`: marketplaces añadidos por el usuario.
    pub fn list_marketplaces(&self) -> Vec<MarketplaceInfo> {
        self.inner.read().unwrap().settings.marketplaces.clone()
    }

    /// Paridá de `AddMarketplace`: registra un marketplace por nombre + URL
    /// (JSON con {name, plugins:[...]}). El listado se refresca al momento.
    pub fn add_marketplace(
        &self,
        name: &str,
        market_url: &str,
    ) -> Result<Vec<MarketplacePlugin>, String> {
        let name = name.trim();
        let market_url = market_url.trim();
        if name.is_empty() || market_url.is_empty() {
            return Err("nombre y URL del marketplace obligatorios".to_string());
        }
        let plugins = self.refresh_marketplace(name, market_url)?;
        let mut inner = self.inner.write().unwrap();
        let mut found = false;
        for item in inner.settings.marketplaces.iter_mut() {
            if item.url.eq_ignore_ascii_case(market_url) {
                item.name = name.to_string();
                found = true;
                break;
            }
        }
        if !found {
            inner.settings.marketplaces.push(MarketplaceInfo {
                name: name.to_string(),
                url: market_url.to_string(),
                added_at: today_utc(),
            });
        }
        let settings = inner.settings.clone();
        drop(inner);
        self.save_settings(&settings)?;
        Ok(plugins)
    }

    /// Paridá de `RemoveMarketplace`: quita un marketplace de la lista.
    pub fn remove_marketplace(&self, market_url: &str) -> Result<(), String> {
        let mut inner = self.inner.write().unwrap();
        inner
            .settings
            .marketplaces
            .retain(|item| !item.url.eq_ignore_ascii_case(market_url));
        inner.listings.remove(market_url);
        let settings = inner.settings.clone();
        drop(inner);
        self.save_settings(&settings)
    }

    /// Paridá de `RefreshMarketplace`: descarga el catálogo remoto y lo
    /// cachea. Devuelve la lista de plugins del catálogo.
    pub fn refresh_marketplace(
        &self,
        name: &str,
        market_url: &str,
    ) -> Result<Vec<MarketplacePlugin>, String> {
        let trimmed = market_url.trim();
        let scheme = trimmed.split("://").next().unwrap_or("").to_lowercase();
        if scheme != "https" && scheme != "http" && scheme != "file" {
            return Err("el marketplace debe ser una URL http(s):// o file://".to_string());
        }
        let raw = fetch_url_bytes(market_url)?;
        let mut listing: MarketplaceListing = serde_json::from_slice(&raw)
            .map_err(|_| "el marketplace devolvió un JSON inválido".to_string())?;
        // El nombre del catalogo puede venir del remote o del nombre dado por
        // el usuario.
        if listing.name.trim().is_empty() {
            listing.name = name.to_string();
        }
        self.inner
            .write()
            .unwrap()
            .listings
            .insert(trimmed.to_string(), listing.clone());
        Ok(listing.plugins)
    }

    /// Paridá de `ListMarketplacePlugins`: catálogo cacheado de un marketplace.
    pub fn list_marketplace_plugins(&self, market_url: &str) -> Vec<MarketplacePlugin> {
        let inner = self.inner.read().unwrap();
        inner
            .listings
            .get(market_url.trim())
            .map(|l| l.plugins.clone())
            .unwrap_or_default()
    }
}

impl Default for PluginsStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Paridá de `isEnabledLocked`.
fn is_enabled_locked(settings: &PluginsSettingsFile, name: &str) -> bool {
    !settings
        .disabled
        .iter()
        .any(|item| item.eq_ignore_ascii_case(name))
}

/// Paridá de `readPluginSeedAt`: lee el seed de integridad
/// ".estarus-plugin-seed.json" del dir de un plugin (hash + marketplace, nota
/// 24).
pub fn read_plugin_seed_at(dir: &Path) -> (String, String) {
    let raw = match std::fs::read(dir.join(".estarus-plugin-seed.json")) {
        Ok(raw) => raw,
        Err(_) => return (String::new(), String::new()),
    };
    #[derive(Deserialize)]
    struct Seed {
        #[serde(default)]
        hash: String,
        #[serde(default)]
        marketplace: String,
    }
    match serde_json::from_slice::<Seed>(&raw) {
        Ok(seed) => (
            seed.hash.trim().to_string(),
            seed.marketplace.trim().to_string(),
        ),
        Err(_) => (String::new(), String::new()),
    }
}

/// Paridá de `candidateBundledRoots`.
pub fn candidate_bundled_roots() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("modules").join("plugins"));
            candidates.push(dir.join("..").join("..").join("modules").join("plugins"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("modules").join("plugins"));
        candidates.push(cwd.join("..").join("..").join("modules").join("plugins"));
    }
    candidates
}

/// Paridá de `findBundledPluginsRoot`: localiza la raíz de plugins empaquetadas
/// con la app (módulo modules/plugins), espíritu exacto de
/// findBundledSkillsRoot.
pub fn find_bundled_plugins_root() -> Option<PathBuf> {
    for path in candidate_bundled_roots() {
        let abs = abs_path(&path);
        if std::fs::metadata(&abs).map(|m| m.is_dir()).unwrap_or(false) {
            return Some(abs);
        }
    }
    None
}

/// Paridá de `pluginNameValid`.
pub fn plugin_name_valid(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    name.chars()
        .all(|r| r.is_ascii_lowercase() || r.is_ascii_digit() || r == '.' || r == '_' || r == '-')
}

/// Paridá de `dirExists`.
pub fn dir_exists(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

/// `filepath.Abs` de Go: hace la ruta absoluta contra el cwd si es relativa.
fn abs_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    }
}

/// Fecha UTC de hoy en formato `2006-01-02` (paridad del addedAt de
/// AddMarketplace).
fn today_utc() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    crate::stores::format_rfc3339(now.as_secs() as i64)[..10].to_string()
}

// --- helpers del runtime (plugins_runtime.go) ---

/// Paridá de `openPluginSource` + `fetchURLBytes` sobre file://; las URL
/// http(s) se descargan por el subsistema de red (F8; los tests de Go
/// ejercitan solo file://).
pub fn fetch_url_bytes(source_url: &str) -> Result<Vec<u8>, String> {
    let trimmed = source_url.trim();
    if let Some(rest) = strip_scheme(trimmed, "file") {
        let path = file_url_path(rest);
        return std::fs::read(&path).map_err(|_| format!("no se pudo abrir {path}"));
    }
    let scheme = trimmed.split("://").next().unwrap_or("").to_lowercase();
    if scheme == "https" || scheme == "http" {
        return Err(
            "la descarga http(s) del plugin llega con el subsistema de red (F8)".to_string(),
        );
    }
    Err("el paquete del plugin debe ser http(s):// o file://".to_string())
}

/// Quita el prefijo `scheme://` (case-insensitive).
fn strip_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = format!("{scheme}://");
    if url.len() >= prefix.len() && url[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        Some(&url[prefix.len()..])
    } else {
        None
    }
}

/// Resolución del path de una URL file:// (paridad de la rama file:// de Go:
/// `parsed.Host + parsed.Path` cuando el host no es localhost — así llega
/// `file://C:/...` en Windows).
fn file_url_path(rest: &str) -> String {
    if let Some(idx) = rest.find('/') {
        let (host, path) = rest.split_at(idx);
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return format!("{host}{path}");
        }
        return path.to_string();
    }
    rest.to_string()
}

/// Paridá de `zipRootManifestName`: lee plugin.json de la raíz del ZIP para
/// conocer el nombre canónico del plugin (compara también con el nombre de la
/// carpeta de la raíz si solo hay una).
pub fn zip_root_manifest_name(zip_path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    zip_manifest_name_from_reader(file)
}

fn zip_manifest_name_from_reader<R: Read + Seek>(reader: R) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let mut root = String::new();
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = file.name().to_string();
        // Go pasa el nombre por filepath.Clean antes de trocear; en Windows
        // eso convierte '/' a '\', así que la raíz rara vez se extrae allí.
        // Aquí se usa '/' (el separador del propio formato ZIP).
        if let Some(idx) = name.find('/') {
            if root.is_empty() {
                root = name[..idx].to_string();
            }
        }
        let base = name.rsplit('/').next().unwrap_or(&name);
        if base == "plugin.json" {
            let mut raw = Vec::new();
            let mut limited = file.take(512 * 1024);
            if limited.read_to_end(&mut raw).is_ok() {
                if let Ok(manifest) = serde_json::from_slice::<PluginManifest>(&raw) {
                    if !manifest.name.is_empty() {
                        return Ok(manifest.name.trim().to_lowercase());
                    }
                }
            }
        }
    }
    if !root.is_empty() && plugin_name_valid(&root.to_lowercase()) {
        return Ok(root.to_lowercase());
    }
    Err("el paquete del plugin no contiene plugin.json en la raíz".to_string())
}

/// Paridá de `infra.UnzipModule` (pure_bridge.go → infra/entitlements.go):
/// descomprime un ZIP saltándose las entradas que escapan del destino.
pub fn unzip_module(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    unzip_module_reader(file, dest)
}

fn unzip_module_reader<R: Read + Seek>(reader: R, dest: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = clean_zip_name(file.name());
        // Go: `strings.HasPrefix(name, "..") || filepath.IsAbs(name)` → skip.
        if name.starts_with("..") || is_absolute_name(&name) {
            continue;
        }
        let target = dest.join(&name);
        if !target.starts_with(dest) {
            continue;
        }
        if file.is_dir() {
            let _ = std::fs::create_dir_all(&target);
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut out = match std::fs::File::create(&target) {
            Ok(out) => out,
            Err(e) => return Err(e.to_string()),
        };
        if std::io::copy(&mut file, &mut out).is_err() {
            return Err(format!("no se pudo descomprimir {name}"));
        }
    }
    Ok(())
}

/// Normalización de nombres de entrada ZIP (paridad de `filepath.Clean` + el
/// filtro de escapes de `UnzipModule`).
fn clean_zip_name(name: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                if stack.is_empty() {
                    // Escapa del destino: el prefijo ".." hace que se salte.
                    stack.push("..");
                    break;
                }
                stack.pop();
            }
            _ => stack.push(part),
        }
    }
    stack.join("/")
}

fn is_absolute_name(name: &str) -> bool {
    if name.starts_with('/') || name.starts_with('\\') {
        return true;
    }
    // Letra de unidad estilo Windows ("C:/...").
    let bytes = name.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;
    use std::io::Write as _;

    /// Paridá de `writePluginManifest`: crea root/<name>/plugin.json.
    fn write_plugin_manifest(root: &Path, name: &str, manifest: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("plugin.json");
        std::fs::write(&path, manifest).expect("write manifest");
        dir
    }

    /// Escribe un ZIP con entradas de texto (paridad de zip.NewWriter de los
    /// tests de Go).
    fn write_test_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = std::fs::File::create(path).expect("create zip");
        let mut w = zip::ZipWriter::new(file);
        for (name, content) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("start file");
            w.write_all(content.as_bytes()).expect("zip write");
        }
        w.finish().expect("finish zip");
    }

    /// Store aislado en temp (paridad de `&App{plugins: newPluginsStore()}` con
    /// `userDir`/`settingsPath` reasignados en los tests de Go).
    fn test_store(tag: &str) -> PluginsStore {
        PluginsStore::with_base(PathBuf::from(temp_dir(tag)))
    }

    /// Espejo de `TestPluginDiscoveryAndPrecedence`.
    #[test]
    fn test_plugin_discovery_and_precedence() {
        let root = PathBuf::from(temp_dir("plg_disc_root"));
        let user_root = root.join("user");
        let _ = std::fs::create_dir_all(&user_root);

        write_plugin_manifest(
            &root,
            "alpha",
            r#"{"name":"alpha","version":"0.1.0","description":"Bundled alpha","author":{"name":"A"}}"#,
        );
        write_plugin_manifest(
            &root,
            "beta",
            r#"{"name":"beta","version":"0.2.0","description":"Bundled beta"}"#,
        );
        // Conflicto: "beta" también en el usuario → el usuario gana.
        write_plugin_manifest(
            &user_root,
            "beta",
            r#"{"name":"beta","version":"0.9.0","description":"User beta","license":"MIT"}"#,
        );

        let s = PluginsStore::with_paths(
            user_root.clone(),
            std::path::PathBuf::from(temp_dir("plg_disc_settings")).join("plugins-settings.json"),
        );
        s.scan_root(&root, PLUGIN_SOURCE_BUNDLED);
        s.start();

        let beta = s.resolve("beta").expect("beta registrada");
        assert_eq!(
            beta.source, PLUGIN_SOURCE_USER,
            "el usuario debía ganar sobre bundled"
        );
        assert_eq!(beta.version, "0.9.0");
        let alpha = s.resolve("alpha").expect("alpha registrada");
        assert_eq!(
            alpha.source, PLUGIN_SOURCE_BUNDLED,
            "alpha bundled no descubierto"
        );
    }

    /// Espejo de `TestPluginManifestValidationSkipsInvalid`.
    #[test]
    fn test_plugin_manifest_validation_skips_invalid() {
        let root = PathBuf::from(temp_dir("plg_valid"));
        write_plugin_manifest(
            &root,
            "ok",
            r#"{"name":"ok","version":"1.0.0","description":"Ok"}"#,
        );
        // Sin version → se descarta.
        write_plugin_manifest(
            &root,
            "noversion",
            r#"{"name":"noversion","description":"No version"}"#,
        );
        // Nombre del manifest no coincide con la carpeta → se descarta.
        write_plugin_manifest(&root, "folder", r#"{"name":"other","version":"1.0.0"}"#);
        // Carpeta con nombre inválido → se descarta.
        write_plugin_manifest(
            &root,
            "Bad Name!",
            r#"{"name":"bad name!","version":"1.0.0"}"#,
        );

        let s = test_store("plg_valid_app");
        s.scan_root(&root, PLUGIN_SOURCE_BUNDLED);
        assert!(s.resolve("ok").is_some(), "ok debía registrarse");
        assert!(s.resolve("noversion").is_none(), "sin version se descarta");
        assert!(
            s.resolve("other").is_none(),
            "nombre no coincide se descarta"
        );
        assert!(
            s.resolve("bad name!").is_none(),
            "nombre inválido se descarta"
        );
    }

    /// Espejo de `TestPluginSeedRead`.
    #[test]
    fn test_plugin_seed_read() {
        let root = PathBuf::from(temp_dir("plg_seed"));
        let dir = write_plugin_manifest(
            &root,
            "seedplugin",
            r#"{"name":"seedplugin","version":"1.0.0","description":"Seed"}"#,
        );
        let seed = r#"{"hash":"abc123","marketplace":"estarus-bundled","plugin":"seedplugin","version":1}"#;
        std::fs::write(dir.join(".estarus-plugin-seed.json"), seed).expect("write seed");
        let (hash, marketplace) = read_plugin_seed_at(&dir);
        assert_eq!(hash, "abc123");
        assert_eq!(marketplace, "estarus-bundled");
    }

    /// Espejo de `TestPluginEnableDisableAndContributions`.
    #[test]
    fn test_plugin_enable_disable_and_contributions() {
        let root = PathBuf::from(temp_dir("plg_contrib"));
        let dir = write_plugin_manifest(
            &root,
            "contrib",
            r#"{"name":"contrib","version":"1.0.0","description":"Contrib"}"#,
        );
        let _ = std::fs::create_dir_all(dir.join("skills").join("s1"));
        std::fs::write(
            dir.join("skills").join("s1").join("SKILL.md"),
            "---\nname: s1\ndescription: Skill 1\n---\n",
        )
        .expect("write skill");
        let _ = std::fs::create_dir_all(dir.join("commands"));
        std::fs::write(
            dir.join("commands").join("c1.md"),
            "---\ndescription: Comando 1\n---\nCuerpo",
        )
        .expect("write command");

        let s = test_store("plg_contrib_app");
        s.scan_root(&root, PLUGIN_SOURCE_USER);
        let got = s.contributed_skill_dirs();
        assert_eq!(got.len(), 1, "skill dirs incorrectas: {got:?}");
        assert!(got[0].contains("skills"));
        let got = s.contributed_command_dirs();
        assert_eq!(got.len(), 1, "command dirs incorrectas: {got:?}");
        assert!(got[0].contains("commands"));
        // Desactivar → cero contribuciones.
        s.set_enabled("contrib", false).expect("setEnabled");
        let got = s.contributed_skill_dirs();
        assert!(got.is_empty(), "plugin desactivado aún contribuye: {got:?}");
    }

    /// Espejo de `TestPluginZipRootName`.
    #[test]
    fn test_plugin_zip_root_name() {
        let zip_path = PathBuf::from(temp_dir("plg_zipname")).join("pkg.zip");
        write_test_zip(
            &zip_path,
            &[("mypkg/plugin.json", r#"{"name":"mypkg","version":"1.0.0"}"#)],
        );
        let name = zip_root_manifest_name(&zip_path).expect("nombre del zip");
        assert_eq!(name, "mypkg", "nombre inesperado: {name:?}");
    }

    /// Espejo de `TestInstallPluginFromFileZip`.
    #[test]
    fn test_install_plugin_from_file_zip() {
        // Construye un ZIP con plugin.json + contenido (descifrado skill).
        let src_dir = PathBuf::from(temp_dir("plg_inst_src"));
        let zip_path = src_dir.join("pkg.zip");
        write_test_zip(
            &zip_path,
            &[
                (
                    "demo/plugin.json",
                    r#"{"name":"demo","version":"1.2.3","description":"Demo plugin","skills":["demo-skill"]}"#,
                ),
                (
                    "demo/skills/demo-skill/SKILL.md",
                    "---\nname: demo-skill\ndescription: Skill demo\n---\nContenido",
                ),
            ],
        );

        let s = test_store("plg_inst_app");
        let _ = std::fs::create_dir_all(s.user_dir());

        let install_url = format!("file://{}", zip_path.to_string_lossy().replace('\\', "/"));
        let info = s
            .install_plugin_url(&install_url, "")
            .expect("instalación file://");
        assert_eq!(info.name, "demo");
        assert_eq!(info.version, "1.2.3");
        assert!(
            Path::new(&info.path)
                .join(".estarus-plugin-seed.json")
                .exists(),
            "seed no escrito"
        );
        assert!(
            dir_exists(&Path::new(&info.path).join("skills").join("demo-skill")),
            "contenido del zip no descomprimido"
        );
    }

    /// Espejo de `TestInstallPluginHashMismatch`.
    #[test]
    fn test_install_plugin_hash_mismatch() {
        let zip_path = PathBuf::from(temp_dir("plg_hash")).join("pkg.zip");
        write_test_zip(
            &zip_path,
            &[("x/plugin.json", r#"{"name":"x","version":"1.0.0"}"#)],
        );

        let s = test_store("plg_hash_app");
        let install_url = format!("file://{}", zip_path.to_string_lossy().replace('\\', "/"));
        let err = s
            .install_plugin_url(&install_url, &"0".repeat(64))
            .expect_err("se debía fallar por hash");
        assert!(err.contains("SHA-256"), "error inesperado: {err:?}");
    }

    /// Espejo de `TestMarketplaceAddRefreshAndInstall`.
    #[test]
    fn test_marketplace_add_refresh_and_install() {
        // ZIP del plugin.
        let zip_path = PathBuf::from(temp_dir("plg_mkt_zip")).join("pkg.zip");
        write_test_zip(
            &zip_path,
            &[(
                "d1/plugin.json",
                r#"{"name":"d1","version":"1.0.0","description":"D1"}"#,
            )],
        );

        // Marketplace remoto (file://) apuntando al ZIP.
        let market_path = PathBuf::from(temp_dir("plg_mkt_json")).join("market.json");
        let body = format!(
            r#"{{"name":"test-mkt","plugins":[{{"name":"d1","version":"1.0.0","description":"D1","package_url":"file://{}"}}]}}"#,
            zip_path.to_string_lossy().replace('\\', "/")
        );
        std::fs::write(&market_path, body).expect("write market");

        let s = test_store("plg_mkt_app");
        let market_url = format!(
            "file://{}",
            market_path.to_string_lossy().replace('\\', "/")
        );
        let plugins = s
            .refresh_marketplace("test-mkt", &market_url)
            .expect("refresh marketplace");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "d1", "catálogo inesperado");

        let info = s.install_plugin("d1").expect("install desde marketplace");
        assert_eq!(info.name, "d1");
        assert_eq!(info.marketplace, "", "el marketplace no debía sellarse");
        // El seed de una instalación zip lleva source=zip.
        let seed_raw =
            std::fs::read_to_string(Path::new(&info.path).join(".estarus-plugin-seed.json"))
                .expect("seed legible");
        assert!(
            seed_raw.contains(r#""source": "zip""#),
            "seed zip inesperado: {seed_raw}"
        );
    }

    /// Espejo de `TestMarketplacesSettingsPersist`.
    #[test]
    fn test_marketplaces_settings_persist() {
        let market_path = PathBuf::from(temp_dir("plg_sett_mkt")).join("market.json");
        std::fs::write(&market_path, r#"{"name":"m","plugins":[]}"#).expect("write market");
        let base = PathBuf::from(temp_dir("plg_sett_base"));
        let s = PluginsStore::with_base(base);
        let market_url = format!(
            "file://{}",
            market_path.to_string_lossy().replace('\\', "/")
        );

        s.add_marketplace("mi-mercado", &market_url)
            .expect("add marketplace");
        let got = s.list_marketplaces();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "mi-mercado", "marketplace no guardado");

        // Re-insta un store nuevo y verifica que lee el mismo settings.
        let s2 =
            PluginsStore::with_paths(s.user_dir().to_path_buf(), s.settings_path().to_path_buf());
        s2.load_settings();
        let settings = s2.inner.read().unwrap().settings.clone();
        assert_eq!(settings.marketplaces.len(), 1);
        assert_eq!(
            settings.marketplaces[0].name, "mi-mercado",
            "settings no persisten"
        );

        s.remove_marketplace(&market_url)
            .expect("remove marketplace");
        assert!(s.list_marketplaces().is_empty(), "marketplace no removido");
    }

    /// Espejo de `TestListPluginsSorts`.
    #[test]
    fn test_list_plugins_sorts() {
        let root = PathBuf::from(temp_dir("plg_sort"));
        write_plugin_manifest(
            &root,
            "zeta",
            r#"{"name":"zeta","version":"1.0.0","description":"Z"}"#,
        );
        write_plugin_manifest(
            &root,
            "alpha",
            r#"{"name":"alpha","version":"1.0.0","description":"A"}"#,
        );
        let s = test_store("plg_sort_app");
        s.scan_root(&root, PLUGIN_SOURCE_BUNDLED);
        let got = s.list();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].name, "alpha", "lista no ordenada");
        assert_eq!(got[1].name, "zeta", "lista no ordenada");
    }
}
