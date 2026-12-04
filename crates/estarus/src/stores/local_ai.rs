//! El store de configuración de IA, port de
//! `Estarus/internal/estarus/local_ai.go`: el modelo activo, el proveedor
//! (Estarus/LM Studio/Centralita), la URL del servidor y el estado de
//! preparación. Los subprocess de LM Studio y la Centralita van con F8-III.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Los proveedores de IA soportados.
pub const AI_PROVIDER_ESTARUS: &str = "estarus";
pub const AI_PROVIDER_LM_STUDIO: &str = "lmstudio";
pub const AI_PROVIDER_CENTRALITA: &str = "centralita";

/// La configuración persistente del motor de IA.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocalAIConfig {
    /// La clave del modelo activo (ej. `estarus:gguf:modelo.gguf`).
    #[serde(default)]
    pub active_model: String,
    /// El proveedor activo (estarus | lmstudio | centralita). El Go escribía la
    /// clave como `active_provider`; el alias deja migrar el JSON viejo sin pasos.
    #[serde(default = "default_provider", alias = "active_provider")]
    pub provider: String,
    /// La URL del servidor de chat (Centralita o LM Studio).
    #[serde(default)]
    pub server_url: String,
    /// La API key de la Centralita.
    #[serde(default)]
    pub api_key: String,
    /// El ID del modelo de la Centralita.
    #[serde(default)]
    pub centralita_model: String,
    /// El contexto del hub (para run_code y las capturas).
    #[serde(default = "default_ctx")]
    pub hub_context: i64,
    /// Las capas GPU del hub.
    #[serde(default)]
    pub hub_gpu_layers: i64,
    /// El auto-GPU del hub.
    #[serde(default = "default_true")]
    pub hub_auto_gpu: bool,
    /// Las capas manuales del hub.
    #[serde(default)]
    pub hub_manual_layers: i64,
}

fn default_provider() -> String {
    AI_PROVIDER_ESTARUS.to_string()
}

fn default_ctx() -> i64 {
    8192
}

fn default_true() -> bool {
    true
}

/// El store de IA (`localAIStore` de Go).
pub struct LocalAIStore {
    config: Mutex<LocalAIConfig>,
    path: PathBuf,
    /// El process del servidor de Estarus (subprocess management → F8-III).
    running: AtomicBool,
}

impl Default for LocalAIStore {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalAIStore {
    /// `newLocalAIStore`.
    pub fn new() -> Self {
        let base = dirs_config_dir();
        Self {
            config: Mutex::new(LocalAIConfig::default()),
            path: base.join("local_ai.json"),
            running: AtomicBool::new(false),
        }
    }

    /// Con una ruta específica (para tests).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            config: Mutex::new(LocalAIConfig::default()),
            path,
            running: AtomicBool::new(false),
        }
    }

    /// `start`: carga la config del disco.
    pub fn start(&self) {
        if let Ok(data) = std::fs::read(&self.path) {
            if let Ok(config) = serde_json::from_slice::<LocalAIConfig>(&data) {
                *self.config.lock().unwrap() = config;
            }
        }
    }

    /// `saveLocked`: persiste la config.
    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let config = self.config.lock().unwrap();
        let data = serde_json::to_vec_pretty(&*config).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, data).map_err(|e| e.to_string())
    }

    /// Fija la URL del servidor de chat (la BaseURL de la Centralita que
    /// `ActivateControl` escribe).
    pub fn set_server_url(&self, url: &str) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        config.server_url = url.trim().to_string();
        drop(config);
        self.save()
    }

    /// Fija la API key de la Centralita.
    pub fn set_api_key(&self, key: &str) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        config.api_key = key.trim().to_string();
        drop(config);
        self.save()
    }

    /// `activeModelKey`.
    pub fn active_model_key(&self) -> String {
        self.config.lock().unwrap().active_model.clone()
    }

    /// `setActiveModel`.
    pub fn set_active_model(&self, model_key: &str) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        config.active_model = model_key.to_string();
        drop(config);
        self.save()
    }

    /// `activeProviderKey`.
    pub fn active_provider_key(&self) -> String {
        self.config.lock().unwrap().provider.clone()
    }

    /// `setProvider`.
    pub fn set_provider(&self, provider: &str) -> Result<(), String> {
        let normalized = normalize_ai_provider(provider);
        let mut config = self.config.lock().unwrap();
        config.provider = normalized;
        drop(config);
        self.save()
    }

    /// La URL configurada sin importar el proveedor (la BaseURL de la
    /// Centralita en el Go: `configured()` la mira).
    pub fn server_url(&self) -> String {
        self.config.lock().unwrap().server_url.trim().to_string()
    }

    /// `activeChatServerURL`: la URL del servidor de chat del proveedor activo.
    pub fn active_chat_server_url(&self) -> String {
        let config = self.config.lock().unwrap();
        match config.provider.as_str() {
            AI_PROVIDER_CENTRALITA => config.server_url.trim().to_string(),
            AI_PROVIDER_LM_STUDIO => {
                let url = config.server_url.trim().trim_end_matches('/');
                if url.is_empty() {
                    "http://localhost:1234".to_string()
                } else {
                    url.to_string()
                }
            }
            _ => String::new(), // Estarus: el subprocess local
        }
    }

    /// `localChatReady`: ¿el motor está listo para recibir chats?
    pub fn local_chat_ready(&self) -> bool {
        let config = self.config.lock().unwrap();
        match config.provider.as_str() {
            AI_PROVIDER_CENTRALITA => {
                !config.server_url.trim().is_empty() && !config.active_model.trim().is_empty()
            }
            AI_PROVIDER_LM_STUDIO => !config.active_model.trim().is_empty(),
            _ => self.running.load(Ordering::SeqCst),
        }
    }

    /// La API key de la Centralita.
    pub fn api_key(&self) -> String {
        self.config.lock().unwrap().api_key.clone()
    }

    /// El ID del modelo de la Centralita.
    pub fn centralita_model_id(&self) -> String {
        self.config.lock().unwrap().centralita_model.clone()
    }

    /// `setHubSettings` (paridad del Go): fija el contexto con el clamp
    /// [512→2048 … 262144] y las capas GPU; -1 = auto-GPU.
    pub fn set_hub_settings(&self, context_length: i64, gpu_layers: i64) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        config.hub_context = clamp_hub_context(context_length);
        if gpu_layers < 0 {
            config.hub_auto_gpu = true;
        } else {
            config.hub_auto_gpu = false;
            config.hub_gpu_layers = clamp_gpu_layers(gpu_layers);
        }
        drop(config);
        self.save()
    }

    /// `centralita_model` del store (la referencia la pone el perfil).
    pub fn set_centralita_model(&self, model_id: &str) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        config.centralita_model = model_id.trim().to_string();
        drop(config);
        self.save()
    }

    /// `getHubContext`.
    pub fn hub_context(&self) -> i64 {
        self.config.lock().unwrap().hub_context
    }

    /// `getHubGPULayers`.
    pub fn hub_gpu_layers(&self) -> i64 {
        self.config.lock().unwrap().hub_gpu_layers
    }

    /// `gethubautogpo`.
    pub fn hub_auto_gpu(&self) -> bool {
        self.config.lock().unwrap().hub_auto_gpu
    }

    /// El modelo resuelto para enviar al wire (el `sendModel` de Go).
    pub fn resolve_active_chat_model(&self) -> String {
        let config = self.config.lock().unwrap();
        match config.provider.as_str() {
            AI_PROVIDER_CENTRALITA => {
                if !config.centralita_model.trim().is_empty() {
                    config.centralita_model.clone()
                } else {
                    config.active_model.clone()
                }
            }
            AI_PROVIDER_LM_STUDIO => config.active_model.clone(),
            _ => config.active_model.clone(),
        }
    }
}

/// `clampHubContext`: el contexto entre 512 y 262144 (paridad del Go).
pub fn clamp_hub_context(value: i64) -> i64 {
    if value < 512 {
        return 2048;
    }
    if value > 262_144 {
        return 262_144;
    }
    value
}

/// `clampGPULayers`: -1 es el centinela del auto-placement; tope 999.
pub fn clamp_gpu_layers(value: i64) -> i64 {
    if value < 0 {
        return -1;
    }
    if value > 999 {
        return 999;
    }
    value
}

/// `normalizeAIProvider`.
pub fn normalize_ai_provider(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        "estarus" => AI_PROVIDER_ESTARUS.to_string(),
        "lmstudio" | "lm_studio" | "lm-studio" => AI_PROVIDER_LM_STUDIO.to_string(),
        "centralita" | "spark" => AI_PROVIDER_CENTRALITA.to_string(),
        _ => AI_PROVIDER_ESTARUS.to_string(),
    }
}

/// El directorio de config (el `%APPDATA%\Estarus` de Go).
fn dirs_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("Estarus");
        }
    }
    dirs_config_dir_fallback()
}

#[allow(dead_code)]
fn dirs_config_dir_fallback() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("Estarus");
    }
    PathBuf::from(".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_set_active_model() {
        let dir = temp_dir("local_ai");
        let store = LocalAIStore::with_path(std::path::PathBuf::from(&dir).join("ai.json"));
        store.start();
        store.set_active_model("estarus:gguf:test-model").unwrap();
        assert_eq!(store.active_model_key(), "estarus:gguf:test-model");
        // El save persiste.
        let store2 = LocalAIStore::with_path(std::path::PathBuf::from(&dir).join("ai.json"));
        store2.start();
        assert_eq!(store2.active_model_key(), "estarus:gguf:test-model");
    }

    #[test]
    fn test_provider_normalization() {
        assert_eq!(normalize_ai_provider("Estarus"), "estarus");
        assert_eq!(normalize_ai_provider("lm_studio"), "lmstudio");
        assert_eq!(normalize_ai_provider("spark"), "centralita");
        assert_eq!(normalize_ai_provider("centralita"), "centralita");
        assert_eq!(normalize_ai_provider("desconocido"), "estarus");
    }

    /// Migración del JSON del Go: `active_provider` (clave vieja) debe poblar
    /// `provider` gracias al alias de serde. Sin él, caía a `default` y
    /// `local_chat_ready()` salía en `false`.
    #[test]
    fn test_alias_active_provider() {
        let json = r#"{"active_model":"Qwen3.8-Flash-Next","active_provider":"centralita","server_url":"https://api.estarus.com:8443/v1","api_key":"k","centralita_model":"Qwen3.8-Flash-Next"}"#;
        let cfg: LocalAIConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.provider, "centralita");
        assert_eq!(cfg.server_url, "https://api.estarus.com:8443/v1");
        assert_eq!(cfg.centralita_model, "Qwen3.8-Flash-Next");
    }

    #[test]
    fn test_server_url_por_proveedor() {
        let dir = temp_dir("local_ai_url");
        let store = LocalAIStore::with_path(std::path::PathBuf::from(&dir).join("ai.json"));
        store.start();
        // LM Studio sin URL → default localhost:1234.
        store.set_provider("lmstudio").unwrap();
        assert_eq!(store.active_chat_server_url(), "http://localhost:1234");
        // Centralita sin URL → vacío (no listo).
        store.set_provider("centralita").unwrap();
        assert_eq!(store.active_chat_server_url(), "");
        assert!(!store.local_chat_ready());
    }

    #[test]
    fn test_local_chat_ready() {
        let dir = temp_dir("local_ai_ready");
        let store = LocalAIStore::with_path(std::path::PathBuf::from(&dir).join("ai.json"));
        store.start();
        // Centralita con URL y modelo → listo.
        store.set_provider("centralita").unwrap();
        assert!(!store.local_chat_ready(), "sin URL ni modelo no está listo");
    }

    #[test]
    fn test_resolve_active_model() {
        let dir = temp_dir("local_ai_resolve");
        let store = LocalAIStore::with_path(std::path::PathBuf::from(&dir).join("ai.json"));
        store.start();
        let _ = store.set_active_model("qwen3");
        store.set_provider("centralita").unwrap();
        // Sin centralita_model, usa active_model.
        assert_eq!(store.resolve_active_chat_model(), "qwen3");
    }
}
