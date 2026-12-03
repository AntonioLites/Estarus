//! Model config por proveedor+modelo (paridad ZCode v2/config.json, nota 10):
//! la configuración del wire (contextWindow, maxOutputTokens, reasoning) y la
//! selección de herramientas vive por modelo, NO global. El archivo se guarda en
//! `%APPDATA%\Estarus\model_configs.json` y es 100% opcional: si no hay entrada,
//! Estarus usa los valores hardcoded/probeados actuales (cero cambio de
//! comportamiento para usuarios sin config).
//!
//! Espejo 1:1 de `model_config_store.go`. Los métodos del `App` se portan como
//! funciones libres que reciben el store + el contexto (la indirección del
//! bridge llega en F8).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use serde_json::Value;

use crate::stores::data_dir;
use estarus_rules::natives::normalize_native_tool_name;

/// `ModelConfigFile`: documento raíz del store.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelConfigFile {
    #[serde(default)]
    pub providers: HashMap<String, ModelProviderConfig>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_provider_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_model: String,
}

/// `ModelProviderConfig`: un proveedor (motor) y sus modelos.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelProviderConfig {
    #[serde(default)]
    pub name: String,
    /// openai-compatible | anthropic | openai | estarus
    #[serde(default)]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<HashMap<String, Value>>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<HashMap<String, ModelEntryConfig>>,
}

/// El motor del harness que conduce el lazo del turno. Dos impls del seam
/// `ProviderAdapter` (F8): el nativo de Estarus y el `pi-ai` de Earendil como
/// segundo proveedor opcional. El lazo (core_turn) siempre es Rust; el motor
/// solo cambia la capa del wire. Default = Estarus (un solo proceso nativo).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HarnessEngine {
    /// El lazo nativo: `CompletionsProvider` (Rust, ureq + SSE).
    #[default]
    Estarus,
    /// El proveedor unificado `@earendil-works/pi-ai` vía sidecar Node.
    Pi,
}

impl HarnessEngine {
    /// Parseo tolerante como `normalizeProfile` del frontend: vacío/desconocido
    /// cae a Estarus. Acepta los alias que usa la UI.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "pi" => Self::Pi,
            _ => Self::Estarus,
        }
    }

    /// El string canónico que viaja en el JSON del store y por el puente.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Estarus => "estarus",
            Self::Pi => "pi",
        }
    }
}

/// `ModelEntryConfig`: configuración per-modelo.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelEntryConfig {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub context_window: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_output_tokens: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ModelReasoningConfig>,
    #[serde(default, skip_serializing_if = "is_default_tools")]
    pub tools: ModelToolsConfig,
    /// nil = se asume que sí (valores actuales).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    /// «confianza» | «red» | vacío (default: red).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub core_profile: String,
    /// Motor del harness: «estarus» | «pi» | vacío (= estarus). Espejo de
    /// `core_profile`: se guarda normalizado y se resuelve con `resolve_harness_engine`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub harness_engine: String,
}

/// `ModelReasoningConfig`: forma de ZCode (enabled/variants/default).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelReasoningConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_variant: String,
}

/// `ModelToolsConfig`: filtro del set de herramientas del wire.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModelToolsConfig {
    /// Si no vacío, solo estas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enabled: Vec<String>,
    /// Se quitan estas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disable: Vec<String>,
}

/// `ActiveModelConfigInfo`: vista resolvida para el modelo activo del turno.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ActiveModelConfigInfo {
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub provider_name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub context_window: i64,
    #[serde(default)]
    pub max_output_tokens: i64,
    #[serde(default)]
    pub reasoning_enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning_variant: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools_enabled: Vec<String>,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub configured: bool,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

fn is_default_tools(t: &ModelToolsConfig) -> bool {
    t.enabled.is_empty() && t.disable.is_empty()
}

/// El almacén (paridá de `modelConfigStore`).
pub struct ModelConfigStore {
    path: PathBuf,
    docs: RwLock<ModelConfigFile>,
}

impl ModelConfigStore {
    /// Paridá de `newModelConfigStore`: `%APPDATA%\Estarus\model_configs.json`.
    pub fn new() -> Self {
        Self {
            path: data_dir().join("model_configs.json"),
            docs: RwLock::new(ModelConfigFile::default()),
        }
    }

    /// Constructor con ruta explícita (para tests, como el APPDATA de Go).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            docs: RwLock::new(ModelConfigFile::default()),
        }
    }

    pub fn data_path(&self) -> &std::path::Path {
        &self.path
    }

    /// Paridá de `start`: si no hay archivo, siembra desde el catálogo empaquetado;
    /// si lo hay, lo lee (JSON roto → conserva el estado vacío seguro).
    pub fn start(&self) {
        if !file_exists(&self.path) {
            if let Some(seed) = bundled_model_configs_file() {
                *self.docs.write().unwrap() = seed;
                let _ = self.save_locked();
                return;
            }
        }
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        if let Ok(doc) = serde_json::from_slice::<ModelConfigFile>(&raw) {
            *self.docs.write().unwrap() = doc;
        }
    }

    /// Paridá de `saveLocked`: escribe el documento con indentación.
    fn save_locked(&self) -> Result<(), String> {
        let raw = {
            let d = self.docs.read().unwrap();
            serde_json::to_vec_pretty(&*d).map_err(|e| e.to_string())?
        };
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&self.path, raw).map_err(|e| e.to_string())
    }

    /// Paridá de `replace` (persist de un documento completo).
    pub fn replace(&self, doc: ModelConfigFile) -> Result<(), String> {
        *self.docs.write().unwrap() = doc;
        self.save_locked()
    }

    /// Paridá de `lookup`: entrada para (provider_key, model). `None` = sin
    /// override. El proveedor se localiza por `options.provider_key` o por name.
    pub fn lookup(
        &self,
        provider_key: &str,
        model_id: &str,
    ) -> (String, String, Option<ModelEntryConfig>) {
        let d = self.docs.read().unwrap();
        for (id, prov) in d.providers.iter() {
            if !prov.enabled {
                continue;
            }
            let key = provider_key_alias(prov);
            if !key.is_empty() && key != provider_key {
                continue;
            }
            if key.is_empty() && !equal_fold(&prov.name, provider_key) {
                continue;
            }
            if model_id.is_empty() {
                return (id.clone(), prov.name.clone(), None);
            }
            if let Some(models) = &prov.models {
                for (mid, cfg) in models.iter() {
                    if equal_fold(mid, model_id) || mid == model_id {
                        return (id.clone(), prov.name.clone(), Some(cfg.clone()));
                    }
                }
            }
            return (id.clone(), prov.name.clone(), None);
        }
        (String::new(), String::new(), None)
    }

    /// Paridá de `setCoreProfile`: fija «confianza»/«red» para (provider, model).
    pub fn set_core_profile(
        &self,
        provider_key: &str,
        model: &str,
        profile: &str,
    ) -> Result<(), String> {
        let profile = profile.trim().to_lowercase();
        if !profile.is_empty() && profile != "confianza" && profile != "trust" && profile != "red" {
            return Err("perfil no válido: usa «confianza» o «red»".to_string());
        }
        let mut d = self.docs.write().unwrap();
        let mut target_id = String::new();
        for (id, prov) in d.providers.iter() {
            if !prov.enabled {
                continue;
            }
            let key = provider_key_alias(prov);
            if (!key.is_empty() && key == provider_key)
                || (key.is_empty() && equal_fold(&prov.name, provider_key))
            {
                target_id = id.clone();
                break;
            }
        }
        if target_id.is_empty() {
            if model.trim().is_empty() {
                return Err("no hay modelo activo".to_string());
            }
            target_id = provider_key.to_string();
            let mut opts = HashMap::new();
            opts.insert(
                "provider_key".to_string(),
                Value::String(provider_key.to_string()),
            );
            d.providers.insert(
                target_id.clone(),
                ModelProviderConfig {
                    name: provider_key.to_string(),
                    kind: "openai-compatible".to_string(),
                    options: Some(opts),
                    enabled: true,
                    models: Some(HashMap::new()),
                },
            );
        }
        let prov = d
            .providers
            .get_mut(&target_id)
            .expect("proveedor creado arriba");
        let models = prov.models.get_or_insert_with(HashMap::new);
        let cfg = models.entry(model.to_string()).or_default();
        cfg.core_profile = profile;
        drop(d);
        self.save_locked()
    }

    /// Paridá de `setCoreProfile`: fija «estarus»/«pi» para (provider, model).
    /// Acepta los alias de la UI («Pi»/«pi», vacío → estarus); cualquier otro
    /// valor no reconocido devuelve error, igual que el perfil del core.
    pub fn set_harness_engine(
        &self,
        provider_key: &str,
        model: &str,
        engine: &str,
    ) -> Result<(), String> {
        let engine = engine.trim().to_lowercase();
        if !engine.is_empty() && engine != "estarus" && engine != "pi" {
            return Err("motor no válido: usa «estarus» o «pi»".to_string());
        }
        let mut d = self.docs.write().unwrap();
        let mut target_id = String::new();
        for (id, prov) in d.providers.iter() {
            if !prov.enabled {
                continue;
            }
            let key = provider_key_alias(prov);
            if (!key.is_empty() && key == provider_key)
                || (key.is_empty() && equal_fold(&prov.name, provider_key))
            {
                target_id = id.clone();
                break;
            }
        }
        if target_id.is_empty() {
            if model.trim().is_empty() {
                return Err("no hay modelo activo".to_string());
            }
            target_id = provider_key.to_string();
            let mut opts = HashMap::new();
            opts.insert(
                "provider_key".to_string(),
                Value::String(provider_key.to_string()),
            );
            d.providers.insert(
                target_id.clone(),
                ModelProviderConfig {
                    name: provider_key.to_string(),
                    kind: "openai-compatible".to_string(),
                    options: Some(opts),
                    enabled: true,
                    models: Some(HashMap::new()),
                },
            );
        }
        let prov = d
            .providers
            .get_mut(&target_id)
            .expect("proveedor creado arriba");
        let models = prov.models.get_or_insert_with(HashMap::new);
        let cfg = models.entry(model.to_string()).or_default();
        cfg.harness_engine = if engine.is_empty() {
            "estarus".to_string()
        } else {
            engine
        };
        drop(d);
        self.save_locked()
    }

    /// Paridá de `GetModelConfigs`.
    pub fn get_model_configs(&self) -> ModelConfigFile {
        self.docs.read().unwrap().clone()
    }
}

impl Default for ModelConfigStore {
    fn default() -> Self {
        Self::new()
    }
}

/// `providerKeyAlias`: el `provider_key`/`providerKey` en options.
fn provider_key_alias(prov: &ModelProviderConfig) -> String {
    if let Some(opts) = &prov.options {
        for k in ["provider_key", "providerKey"] {
            if let Some(Value::String(s)) = opts.get(k) {
                return s.trim().to_string();
            }
        }
    }
    String::new()
}

/// `strings.EqualFold`.
fn equal_fold(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Paridá de `activeModelConfigEntry`: entrada del modelo activo.
pub fn active_model_config_entry(
    store: &ModelConfigStore,
    provider_key: &str,
    model: &str,
) -> Option<ModelEntryConfig> {
    store.lookup(provider_key, model).2
}

/// Paridá de `GetActiveModelConfig`.
pub fn get_active_model_config(
    store: &ModelConfigStore,
    provider_key: &str,
    model: &str,
) -> ActiveModelConfigInfo {
    let mut vision_default = true;
    if let Some(detected) = detect_model_vision(model) {
        vision_default = detected;
    }
    let mut info = ActiveModelConfigInfo {
        provider_id: provider_key.to_string(),
        provider_name: provider_key.to_string(),
        model: model.to_string(),
        vision: vision_default,
        ..Default::default()
    };
    let (id, name, entry) = store.lookup(provider_key, model);
    if id.is_empty() && name.is_empty() && entry.is_none() {
        return info;
    }
    info.provider_id = id;
    if !name.is_empty() {
        info.provider_name = name;
    }
    let entry = match entry {
        Some(e) => e,
        None => return info,
    };
    info.configured = true;
    info.context_window = entry.context_window;
    info.max_output_tokens = entry.max_output_tokens;
    if let Some(r) = &entry.reasoning {
        info.reasoning_enabled = r.enabled;
        info.reasoning_variant = r.default_variant.clone();
    }
    if let Some(v) = entry.vision {
        info.vision = v;
    }
    info.tools_enabled = entry.tools.enabled.clone();
    info
}

/// Paridá de `applyModelToolConfig`: filtra las tools del wire.
pub fn apply_model_tool_config(
    entry: &ModelEntryConfig,
    tools: &[serde_json::Map<String, Value>],
) -> Vec<serde_json::Map<String, Value>> {
    if entry.tools.enabled.is_empty() && entry.tools.disable.is_empty() {
        return tools.to_vec();
    }
    let enabled_set: std::collections::HashSet<String> = entry
        .tools
        .enabled
        .iter()
        .map(|n| normalize_native_tool_name(n))
        .collect();
    let disabled_set: std::collections::HashSet<String> = entry
        .tools
        .disable
        .iter()
        .map(|n| normalize_native_tool_name(n))
        .collect();
    let mut out = Vec::new();
    for t in tools {
        let key = normalize_native_tool_name(&fn_name_of(t));
        if disabled_set.contains(&key) {
            continue;
        }
        if !enabled_set.is_empty() && !enabled_set.contains(&key) {
            continue;
        }
        out.push(t.clone());
    }
    if out.is_empty() {
        return tools.to_vec();
    }
    out
}

/// `fnNameOf`: el `function.name` de un tool del wire (OpenAI form).
pub fn fn_name_of(tool: &serde_json::Map<String, Value>) -> String {
    if let Some(Value::Object(fn_)) = tool.get("function") {
        if let Some(Value::String(name)) = fn_.get("name") {
            return name.clone();
        }
    }
    String::new()
}

/// Paridá de `resolveCoreProfile`: perfil EFECTIVO del modelo activo.
pub fn resolve_core_profile(entry: Option<&ModelEntryConfig>, model: &str) -> String {
    if let Some(e) = entry {
        match e.core_profile.trim().to_lowercase().as_str() {
            "confianza" | "trust" => return "confianza".to_string(),
            "red" => return "red".to_string(),
            _ => {}
        }
    }
    core_profile_auto(model)
}

/// Paridá de `resolveCoreProfile`: motor EFECTIVO del harness. Sin entrada o
/// valor vacío/desconocido → Estarus (el default). El lazo no cambia; solo el
/// proveedor del seam.
pub fn resolve_harness_engine(entry: Option<&ModelEntryConfig>) -> HarnessEngine {
    match entry {
        Some(e) => HarnessEngine::parse(&e.harness_engine),
        None => HarnessEngine::default(),
    }
}

/// `fileExists`.
fn file_exists(path: &std::path::Path) -> bool {
    match std::fs::metadata(path) {
        Ok(info) => info.is_file(),
        Err(_) => false,
    }
}

/// `bundledModelConfigsFile`: catálogo empaquetado, desde exe o cwd.
fn bundled_model_configs_file() -> Option<ModelConfigFile> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(
                dir.join("modules")
                    .join("catalog")
                    .join("model_configs_catalog.json"),
            );
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("modules")
                    .join("catalog")
                    .join("model_configs_catalog.json"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("modules")
                .join("catalog")
                .join("model_configs_catalog.json"),
        );
        candidates.push(
            cwd.join("..")
                .join("..")
                .join("modules")
                .join("catalog")
                .join("model_configs_catalog.json"),
        );
    }
    for path in candidates {
        let raw = match std::fs::read(&path) {
            Ok(raw) => raw,
            Err(_) => continue,
        };
        if let Ok(doc) = serde_json::from_slice::<ModelConfigFile>(&raw) {
            if !doc.providers.is_empty() {
                return Some(doc);
            }
        }
    }
    None
}

/// `detectModelVision`: visión por familia (tabla de reglas). `None` = sin opinión.
pub fn detect_model_vision(model_id: &str) -> Option<bool> {
    detect_model_capabilities(model_id).supports_images
}

struct ModelCapabilities {
    supports_images: Option<bool>,
    #[allow(dead_code)]
    context_window: i64,
    #[allow(dead_code)]
    max_output_tokens: i64,
}

/// `detectModelCapabilities`: primera regla que pone cada campo gana.
fn detect_model_capabilities(model_id: &str) -> ModelCapabilities {
    let id = model_id.trim().to_lowercase();
    let mut out = ModelCapabilities {
        supports_images: None,
        context_window: 0,
        max_output_tokens: 0,
    };
    if id.is_empty() {
        return out;
    }
    let mut vision_set = false;
    for (matches, images, ctx, out_tok) in capability_rules() {
        if !matches(&id) {
            continue;
        }
        if !vision_set {
            if let Some(v) = images {
                out.supports_images = Some(v);
                vision_set = true;
            }
        }
        if out.context_window == 0 && ctx > 0 {
            out.context_window = ctx;
        }
        if out.max_output_tokens == 0 && out_tok > 0 {
            out.max_output_tokens = out_tok;
        }
    }
    out
}

/// Tabla `capabilityRules` (más específica → más general). Devuelve tuplas
/// (matcher, supports_images, context_window, max_output_tokens).
type CapRule = (Box<dyn Fn(&str) -> bool>, Option<bool>, i64, i64);
fn capability_rules() -> Vec<CapRule> {
    vec![
        (
            box_contains(&["deepseek-v4-flash", "deepseek_v4_flash"]),
            Some(false),
            1_000_000,
            384_000,
        ),
        (
            box_contains(&["deepseek-v4-pro", "deepseek_v4_pro"]),
            Some(true),
            1_000_000,
            0,
        ),
        (box_prefix("deepseek-v4"), None, 1_000_000, 0),
        (box_contains(&["deepseek"]), Some(false), 0, 0),
        (box_contains(&["glm-5"]), None, 1_000_000, 0),
        (box_contains(&["glm"]), Some(false), 0, 0),
        (
            box_contains(&["kimi-latest", "kimi-vl", "moonshot-v1-vision"]),
            Some(true),
            0,
            0,
        ),
        (
            box_contains(&["kimi-k2", "kimi-think"]),
            Some(false),
            256_000,
            0,
        ),
        (box_contains(&["claude-2"]), Some(false), 0, 0),
        (
            box_contains(&[
                "claude-3",
                "claude-4",
                "claude-opus",
                "claude-sonnet",
                "claude-haiko",
            ]),
            Some(true),
            200_000,
            64_000,
        ),
        (
            box_contains(&[
                "gpt-4o",
                "gpt-41",
                "gpt-4.1",
                "gpt-5",
                "chatgpt-4o",
                "o1",
                "o3",
                "o4-mini",
            ]),
            Some(true),
            128_000,
            0,
        ),
        (
            box_contains(&["gpt-4-", "gpt-35", "gpt-3.5"]),
            Some(false),
            0,
            0,
        ),
        (
            box_contains(&["gemini-1.5", "gemini-2", "gemini-3"]),
            Some(true),
            1_000_000,
            0,
        ),
        (
            box_contains(&["qwen-vl", "qwen3-vl", "qwenvl"]),
            Some(true),
            0,
            0,
        ),
        (
            box_contains(&["qwen2.5-coder", "qwen3-coder", "qwencoder"]),
            Some(false),
            0,
            0,
        ),
        (
            box_contains(&[
                "-vision",
                "_vision",
                "moondream",
                "minicpm-v",
                "nvila",
                "molmo",
            ]),
            Some(true),
            0,
            0,
        ),
        (
            box_contains(&[
                "deepcoder",
                "nova2.5",
                "nova-2.5",
                "command-r",
                "phi-4",
                "gemma-3n",
            ]),
            Some(false),
            0,
            0,
        ),
    ]
}

fn box_contains(names: &[&'static str]) -> Box<dyn Fn(&str) -> bool> {
    let names: Vec<&'static str> = names.to_vec();
    Box::new(move |id: &str| names.iter().any(|n| id.contains(n)))
}

fn box_prefix(prefix: &'static str) -> Box<dyn Fn(&str) -> bool> {
    Box::new(move |id: &str| id.starts_with(prefix))
}

/// `CoreProfileAuto`: confianza si ≥30B, si no red.
pub fn core_profile_auto(model_id: &str) -> String {
    let name = match model_id.rfind(['/', '\\']) {
        Some(i) => &model_id[i + 1..],
        None => model_id,
    };
    if model_parameters_from_name(name) >= 30.0 {
        "confianza".to_string()
    } else {
        "red".to_string()
    }
}

/// `ModelParametersFromName`: cifra «B» del texto (tope 4000). 0 si no se sabe.
pub fn model_parameters_from_name(text: &str) -> f64 {
    let re = regex::Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*b\b").unwrap();
    if let Some(caps) = re.captures(&text.to_lowercase()) {
        if let Some(m) = caps.get(1) {
            if let Ok(params) = m.as_str().parse::<f64>() {
                if params > 0.0 && params < 4000.0 {
                    return params;
                }
            }
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn map(entries: Vec<(&str, Value)>) -> HashMap<String, Value> {
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    fn doc_one_provider() -> ModelConfigFile {
        let mut models = HashMap::new();
        models.insert(
            "test-model".to_string(),
            ModelEntryConfig {
                context_window: 64000,
                max_output_tokens: 16000,
                reasoning: Some(ModelReasoningConfig {
                    enabled: true,
                    variants: vec!["low".to_string()],
                    default_variant: "low".to_string(),
                }),
                tools: ModelToolsConfig {
                    enabled: vec!["read_file".to_string()],
                    disable: vec!["run_powershell".to_string()],
                },
                vision: None,
                core_profile: String::new(),
                harness_engine: String::new(),
            },
        );
        let mut providers = HashMap::new();
        providers.insert(
            "prov-test".to_string(),
            ModelProviderConfig {
                name: "Test Engine".to_string(),
                kind: "openai-compatible".to_string(),
                options: Some(map(vec![(
                    "provider_key",
                    Value::String("estarus".to_string()),
                )])),
                enabled: true,
                models: Some(models),
            },
        );
        ModelConfigFile {
            providers,
            ..Default::default()
        }
    }

    fn fixture_store(tag: &str, doc: ModelConfigFile) -> (String, ModelConfigStore) {
        let dir = temp_dir(tag);
        let path = std::path::PathBuf::from(&dir).join("model_configs.json");
        let s = ModelConfigStore::with_path(path);
        s.replace(doc).unwrap();
        (dir, s)
    }

    #[test]
    fn test_crud_persist() {
        let (_dir, s) = fixture_store("mc_crud", doc_one_provider());
        let path = s.data_path().to_path_buf();
        // Releitura desde disco: CRUD persistido e íntegro.
        let s2 = ModelConfigStore::with_path(path);
        s2.start();
        let (provider_id, name, entry) = s2.lookup("estarus", "TEST-MODEL");
        assert_eq!(provider_id, "prov-test");
        assert_eq!(name, "Test Engine");
        let entry = entry.expect("esperaba entrada del modelo");
        assert_eq!(entry.context_window, 64000);
        assert_eq!(entry.max_output_tokens, 16000);
        let r = entry.reasoning.expect("reasoning");
        assert!(r.enabled);
        assert_eq!(r.default_variant, "low");
    }

    #[test]
    fn test_lookup_fallback() {
        // Sin proveedores → sin entrada.
        let (_d, empty) = fixture_store("mc_empty", ModelConfigFile::default());
        assert!(empty.lookup("estarus", "anything").2.is_none());

        // Proveedor desactivado → no matched.
        let mut models = HashMap::new();
        models.insert(
            "deepseek-v4-flash".to_string(),
            ModelEntryConfig {
                context_window: 999999,
                ..Default::default()
            },
        );
        let mut providers = HashMap::new();
        providers.insert(
            "p".to_string(),
            ModelProviderConfig {
                name: "Centralita".to_string(),
                kind: "openai-compatible".to_string(),
                options: Some(map(vec![(
                    "provider_key",
                    Value::String("centralita".to_string()),
                )])),
                enabled: false,
                models: Some(models),
            },
        );
        let (_d, s) = fixture_store(
            "mc_disabled",
            ModelConfigFile {
                providers,
                ..Default::default()
            },
        );
        assert!(s.lookup("centralita", "deepseek-v4-flash").2.is_none());

        // Modelo sin entrada → proveedor matched, entry nil.
        let mut providers = HashMap::new();
        providers.insert(
            "p2".to_string(),
            ModelProviderConfig {
                name: "LM Studio".to_string(),
                kind: String::new(),
                options: Some(map(vec![(
                    "provider_key",
                    Value::String("lmstudio".to_string()),
                )])),
                enabled: true,
                models: Some(HashMap::new()),
            },
        );
        let (_d, s2) = fixture_store(
            "mc_nomp",
            ModelConfigFile {
                providers,
                ..Default::default()
            },
        );
        let (id, name, entry) = s2.lookup("lmstudio", "nope");
        assert_eq!(id, "p2");
        assert_eq!(name, "LM Studio");
        assert!(entry.is_none());
    }

    #[test]
    fn test_json_invalido_conserva_estado_seguro() {
        let dir = temp_dir("mc_broken");
        let path = std::path::PathBuf::from(&dir).join("model_configs.json");
        std::fs::write(&path, "{ roto").unwrap();
        let s = ModelConfigStore::with_path(path.clone());
        s.start();
        // docs inicializada (mapa vacío vale) y el fichero corrupto intacto.
        let _ = s.get_model_configs();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert_eq!(raw, "{ roto");
    }

    #[test]
    fn test_active_entry_aplica_limites() {
        let (_d, s) = fixture_store("mc_limits", doc_one_provider());
        let entry = active_model_config_entry(&s, "estarus", "test-model").unwrap();
        // modelContextWindow: la entrada manda si >= 2048 (doc_one_provider: 64000).
        assert_eq!(entry.context_window, 64000);
        assert_eq!(entry.max_output_tokens, 16000);
        // El doc del test Go (prov-e) trae límites distintos + reasoning OFF:
        let mut models = HashMap::new();
        models.insert(
            "test-model".to_string(),
            ModelEntryConfig {
                context_window: 72000,
                max_output_tokens: 20000,
                reasoning: Some(ModelReasoningConfig {
                    enabled: false,
                    variants: vec![],
                    default_variant: String::new(),
                }),
                ..Default::default()
            },
        );
        let mut providers = HashMap::new();
        providers.insert(
            "prov-e".to_string(),
            ModelProviderConfig {
                name: "Motor Estarus".to_string(),
                kind: "estarus".to_string(),
                options: Some(map(vec![(
                    "provider_key",
                    Value::String("estarus".to_string()),
                )])),
                enabled: true,
                models: Some(models),
            },
        );
        let (_d2, s2) = fixture_store(
            "mc_limits2",
            ModelConfigFile {
                providers,
                ..Default::default()
            },
        );
        let e2 = active_model_config_entry(&s2, "estarus", "test-model").unwrap();
        assert_eq!(e2.context_window, 72000);
        assert_eq!(e2.max_output_tokens, 20000);
        assert!(!e2.reasoning.as_ref().unwrap().enabled);
    }

    #[test]
    fn test_sin_store_fallback() {
        // Sin entrada por-modelo, el default del contexto es 131072 (como el App).
        let dir = temp_dir("mc_none");
        let s =
            ModelConfigStore::with_path(std::path::PathBuf::from(&dir).join("model_configs.json"));
        // sin start ni replace: lookup no matchea → fallback.
        let (_, _, entry) = s.lookup("estarus", "x");
        assert!(entry.is_none());
        // resolve_core_profile sin entrada usa autodetección.
        assert_eq!(resolve_core_profile(None, "qwen3-coder-30b"), "confianza");
        assert_eq!(resolve_core_profile(None, "gemma-3n-e4b"), "red");
    }

    #[test]
    fn test_apply_tools_filter() {
        let mut models = HashMap::new();
        models.insert(
            "m".to_string(),
            ModelEntryConfig {
                tools: ModelToolsConfig {
                    enabled: vec!["read_file".to_string(), "grep".to_string()],
                    disable: vec![],
                },
                ..Default::default()
            },
        );
        let mut providers = HashMap::new();
        providers.insert(
            "p".to_string(),
            ModelProviderConfig {
                name: "Motor Estarus".to_string(),
                kind: String::new(),
                options: Some(map(vec![(
                    "provider_key",
                    Value::String("estarus".to_string()),
                )])),
                enabled: true,
                models: Some(models),
            },
        );
        let (_d, s) = fixture_store(
            "mc_tools",
            ModelConfigFile {
                providers,
                ..Default::default()
            },
        );
        let entry = active_model_config_entry(&s, "estarus", "m").unwrap();
        let tools: Vec<serde_json::Map<String, Value>> =
            ["read_file", "grep", "write_file", "apply_patch"]
                .iter()
                .map(|id| {
                    let mut fnmap = serde_json::Map::new();
                    fnmap.insert("name".to_string(), Value::String(id.to_string()));
                    let mut t = serde_json::Map::new();
                    t.insert("function".to_string(), Value::Object(fnmap));
                    t
                })
                .collect();
        let filtered = apply_model_tool_config(&entry, &tools);
        let names: Vec<String> = filtered.iter().map(fn_name_of).collect();
        assert!(names.contains(&"read_file".to_string()));
        assert!(names.contains(&"grep".to_string()));
        assert!(!names.contains(&"write_file".to_string()));
        assert!(!names.contains(&"apply_patch".to_string()));
    }

    #[test]
    fn test_get_active_model_config_vision_y_config() {
        let (_d, s) = fixture_store("mc_active", doc_one_provider());
        // modelo con config → configured + límites + reasoning del doc.
        let info = get_active_model_config(&s, "estarus", "test-model");
        assert!(info.configured);
        assert_eq!(info.context_window, 64000);
        assert!(info.reasoning_enabled);
        // modelo sin entrada pero con nombre reconocible → vision por familia.
        let info2 = get_active_model_config(&s, "estarus", "deepseek-v4-pro");
        assert!(!info2.configured);
        assert!(info2.vision, "deepseek-v4-pro ve imágenes");
        let info3 = get_active_model_config(&s, "estarus", "deepseek-v4-flash");
        assert!(!info3.vision, "flash es text-only");
    }

    #[test]
    fn test_set_core_profile() {
        let dir = temp_dir("mc_profile");
        let s =
            ModelConfigStore::with_path(std::path::PathBuf::from(&dir).join("model_configs.json"));
        // Crea proveedor si no existe (con modelo activo).
        s.set_core_profile("estarus", "qwen3-coder-30b", "confianza")
            .unwrap();
        let doc = s.get_model_configs();
        let prov = doc.providers.get("estarus").unwrap();
        let cfg = prov
            .models
            .as_ref()
            .unwrap()
            .get("qwen3-coder-30b")
            .unwrap();
        assert_eq!(cfg.core_profile, "confianza");
        // Perfil inválido → error.
        assert!(s.set_core_profile("estarus", "m", "raro").is_err());
    }

    #[test]
    fn test_harness_engine_parse_y_default() {
        // Default y parseo tolerante (espejo de normalizeProfile).
        assert_eq!(HarnessEngine::default(), HarnessEngine::Estarus);
        assert_eq!(HarnessEngine::parse(""), HarnessEngine::Estarus);
        assert_eq!(HarnessEngine::parse("estarus"), HarnessEngine::Estarus);
        assert_eq!(HarnessEngine::parse("  Pi "), HarnessEngine::Pi);
        assert_eq!(HarnessEngine::parse("PI"), HarnessEngine::Pi);
        assert_eq!(HarnessEngine::parse("raro"), HarnessEngine::Estarus);
        // El string canónico que viaja por el puente.
        assert_eq!(HarnessEngine::Estarus.as_str(), "estarus");
        assert_eq!(HarnessEngine::Pi.as_str(), "pi");
    }

    #[test]
    fn test_resolve_harness_engine() {
        // Sin entrada → default.
        assert_eq!(resolve_harness_engine(None), HarnessEngine::Estarus);
        let mut e = ModelEntryConfig::default();
        assert_eq!(resolve_harness_engine(Some(&e)), HarnessEngine::Estarus);
        e.harness_engine = "pi".to_string();
        assert_eq!(resolve_harness_engine(Some(&e)), HarnessEngine::Pi);
        e.harness_engine = "desconocido".to_string();
        assert_eq!(resolve_harness_engine(Some(&e)), HarnessEngine::Estarus);
    }

    #[test]
    fn test_set_harness_engine() {
        let dir = temp_dir("mc_harness");
        let s =
            ModelConfigStore::with_path(std::path::PathBuf::from(&dir).join("model_configs.json"));
        // Crea proveedor si no existe (como set_core_profile).
        s.set_harness_engine("estarus", "qwen3-coder-30b", "pi")
            .unwrap();
        let doc = s.get_model_configs();
        let cfg = doc
            .providers
            .get("estarus")
            .unwrap()
            .models
            .as_ref()
            .unwrap()
            .get("qwen3-coder-30b")
            .unwrap();
        assert_eq!(cfg.harness_engine, "pi");
        // Vacío → normaliza a «estarus».
        s.set_harness_engine("estarus", "qwen3-coder-30b", "")
            .unwrap();
        let doc = s.get_model_configs();
        let cfg = doc
            .providers
            .get("estarus")
            .unwrap()
            .models
            .as_ref()
            .unwrap()
            .get("qwen3-coder-30b")
            .unwrap();
        assert_eq!(cfg.harness_engine, "estarus");
        // Motor inválido → error (misma forma que el perfil del core).
        assert!(s.set_harness_engine("estarus", "m", "raro").is_err());
    }

    #[test]
    fn test_detect_vision_y_params() {
        assert_eq!(detect_model_vision("gpt-4o"), Some(true));
        assert_eq!(detect_model_vision("deepseek"), Some(false));
        assert_eq!(detect_model_vision(""), None);
        assert_eq!(model_parameters_from_name("qwen3-coder-30b"), 30.0);
        assert_eq!(model_parameters_from_name("gemma-3n-e4b"), 4.0);
        assert_eq!(model_parameters_from_name("sin numero"), 0.0);
        assert_eq!(model_parameters_from_name("9999b"), 0.0); // tope 4000
        assert_eq!(core_profile_auto("folder/otro-32b"), "confianza");
    }
}
