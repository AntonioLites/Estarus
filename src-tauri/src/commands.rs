//! Los comandos Tauri del service, port de los métodos públicos del `App`
//! de Go que el frontend invoca via bridge. Cada `#[tauri::command]` es un
//! método que el frontend llama con `invoke("nombre_snake_case", { args })`.
//!
//! F8-II: los comandos del agente (run_agent_turn, cowork, taller, modelos).
//! F8-III: el bridge UI — updates, asiento, IA local, plan, todos, logs,
//! apariencia, «Modificación», media y previews. Conexiones/espacio de trabajo
//! e instrucciones/skills llegan con el siguiente parcial.

use estarus_rules::types::AgentTurnOptions;
use estarus_rules::types_chat::CoworkMessage;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// El estado compartido de la app (el `App` de Go). Tauri lo gestiona con
/// `State<Mutex<AppState>>`; el turno trabaja sobre un snapshot clonado.
#[derive(Clone)]
pub struct AppState {
    pub server_url: String,
    pub auth: String,
    pub provider_key: String,
    pub reasoning_enabled: bool,
    pub ctx_window: i32,
    pub active_model: String,
    pub workspace_root: String,
    pub sandbox_enabled: bool,
}

// ---------------------------------------------------------------------------
// F8-III: los singletons del bridge (en Go, campos del App).
// ---------------------------------------------------------------------------

/// Los turnos en curso (`coworkGenerations` del Go): la guarda global para
/// compact/rewind y el watchdog del chat.
static GENERATIONS: AtomicUsize = AtomicUsize::new(0);

/// El gate de aprobaciones de plan, compartido entre el turno y la UI.
static PLAN_GATE: OnceLock<estarus::agent::plan::PlanApprovalGate> = OnceLock::new();

/// Sujeta el contador de generaciones mientras el turno corre (drop = fin).
struct GenGuard;

impl GenGuard {
    fn new() -> Self {
        GENERATIONS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for GenGuard {
    fn drop(&mut self) {
        GENERATIONS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn plan_gate() -> &'static estarus::agent::plan::PlanApprovalGate {
    PLAN_GATE.get_or_init(estarus::agent::plan::PlanApprovalGate::new)
}

// La firma espeja el binding RunAgentTurn del Go (mismo orden de argumentos).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn run_agent_turn(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    session_id: String,
    turn_id: String,
    prompt: String,
    history: Vec<CoworkMessage>,
    tools: Vec<String>,
    permission: String,
    goal_mode: bool,
    goal_text: String,
    plan_mode: bool,
    plan_approved: bool,
    plan_text: String,
    edits_disabled: bool,
) -> Result<serde_json::Value, String> {
    let turn_goal = AgentTurnOptions {
        goal_mode,
        goal_text,
        plan_mode,
        plan_approved,
        plan_text,
        edits_disabled,
        session_id: session_id.clone(),
        turn_id: turn_id.clone(),
    };
    // El turno ocupa su ranura de generación (IsCoworkGenerating la mira).
    let _generation = GenGuard::new();
    let snapshot = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // El motor del harness del modelo activo (estarus | pi), resuelto del store.
    let mc = ModelConfigStore::new();
    mc.start();
    let harness_engine = resolve_harness_engine(
        active_model_config_entry(&mc, &snapshot.provider_key, &snapshot.active_model).as_ref(),
    )
    .as_str()
    .to_string();
    let result = estarus::agent::service::run_agent_turn(
        &snapshot.server_url,
        &snapshot.auth,
        &snapshot.provider_key,
        snapshot.reasoning_enabled,
        600_000, // 10 min por ronda
        snapshot.ctx_window,
        &snapshot.active_model,
        &snapshot.workspace_root,
        snapshot.sandbox_enabled,
        &session_id,
        &turn_id,
        &prompt,
        &history,
        &tools,
        &permission,
        turn_goal,
        &harness_engine,
    );
    Ok(serde_json::json!({
        "content": result.content,
        "steps": result.steps,
        "err": result.err,
    }))
}

#[tauri::command]
pub fn get_taller_rules() -> serde_json::Value {
    let view = estarus::agent::prompt::taller_rules_view();
    serde_json::json!({
        "title": view["title"],
        "markdown": view["markdown"],
        "note": view["note"],
    })
}

#[tauri::command]
pub fn list_agent_tools() -> Vec<serde_json::Value> {
    estarus::agent::computer_use::computer_tool_defs()
        .iter()
        .chain(estarus::agent::tools_kit::kit_tool_defs().iter())
        .cloned()
        .collect()
}

#[tauri::command]
pub fn get_app_version() -> String {
    estarus::APP_VERSION.to_string()
}

#[tauri::command]
pub fn get_workspace_root(state: tauri::State<'_, std::sync::Mutex<AppState>>) -> String {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .workspace_root
        .clone()
}

#[tauri::command]
pub fn set_workspace_root(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    path: String,
) -> Result<String, String> {
    // La política valida y crea la carpeta.
    let policy = estarus::agent::policy::AgentPolicyStore::new();
    let root = policy.set_workspace_root(&path)?;
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .workspace_root = root.clone();
    Ok(root)
}

#[tauri::command]
pub fn get_chat_reasoning_enabled(state: tauri::State<'_, std::sync::Mutex<AppState>>) -> bool {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .reasoning_enabled
}

#[tauri::command]
pub fn set_chat_reasoning_enabled(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    enabled: bool,
) -> Result<bool, String> {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .reasoning_enabled = enabled;
    Ok(enabled)
}

#[tauri::command]
pub fn get_sandbox_state(state: tauri::State<'_, std::sync::Mutex<AppState>>) -> bool {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .sandbox_enabled
}

#[tauri::command]
pub fn set_sandbox_state(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    enabled: bool,
) -> Result<bool, String> {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .sandbox_enabled = enabled;
    Ok(enabled)
}

// ---------------------------------------------------------------------------
// F8-III (parcial 1): el bridge UI — updates, asiento, IA local, plan, todos,
// logs, apariencia, «Modificación», media y previews. Paridad de los métodos
// del App de Go que consumen App.tsx / ConnectingSplash / ModelQuickPicker /
// MessageBody / UpdateModal / connectionPerm / appearance.
// ---------------------------------------------------------------------------

use estarus::infra::account::{
    self, AccountStore, FEATURE_CENTRALITA, FEATURE_GITHUB, FEATURE_LAB_TOOLS,
    FEATURE_LOCAL_ENGINES, FEATURE_SPARK, ROLE_ADMIN,
};
use estarus::infra::entitlements::{merge_features, EntitlementsState, ModuleStore};
use estarus::stores::local_ai::{LocalAIStore, AI_PROVIDER_CENTRALITA, AI_PROVIDER_LM_STUDIO};
use estarus::stores::model_config::{
    active_model_config_entry, resolve_core_profile, resolve_harness_engine, ModelConfigStore,
};
use std::path::PathBuf;

fn local_ai_store() -> LocalAIStore {
    let store = LocalAIStore::new();
    store.start();
    store
}

fn account_store() -> AccountStore {
    let mut store = AccountStore::new(account::default_data_path_for_account());
    store.start();
    store
}

/// `GetEntitlements`: rol + features + catálogo de módulos para la UI.
fn get_entitlements_impl() -> EntitlementsState {
    let acc = account_store();
    let role = acc.role_key();
    let mut features = vec!["chat".to_string()];
    let mut source = "account".to_string();
    // Los features del asiento (Centralita) llegan con el cliente Spark.
    let seat_feats: Vec<String> = Vec::new();
    if role == ROLE_ADMIN {
        source = "admin".to_string();
        let extra: Vec<String> = [
            FEATURE_CENTRALITA,
            "leads",
            "video",
            "empleo",
            "usage",
            "monitor",
            "agent_tools",
            "library",
            "projects",
            FEATURE_LOCAL_ENGINES,
            FEATURE_LAB_TOOLS,
            FEATURE_SPARK,
            FEATURE_GITHUB,
        ]
        .iter()
        .map(|f| f.to_string())
        .collect();
        features = merge_features(&features, &extra);
    }
    let tool_ids = [
        "leads",
        "video",
        "empleo",
        "usage",
        "monitor",
        "agent_tools",
    ];
    let modules = ModuleStore::new(estarus::infra::entitlements::default_data_dir("modules"));
    modules.start();
    let mut module_rows = Vec::new();
    for id in tool_ids {
        let allowed = features.iter().any(|f| f == id) || role == ROLE_ADMIN;
        module_rows.push(modules.status_for(id, allowed));
    }
    let message = if role == account::ROLE_USER {
        "Modo usuario: solo chat salvo herramientas concedidas por Centralita."
    } else {
        "Modo administrador: herramientas y motores locales disponibles."
    };
    EntitlementsState {
        can_use_local_engines: acc.has_feature(FEATURE_LOCAL_ENGINES),
        can_use_lab_tools: acc.has_feature(FEATURE_LAB_TOOLS),
        features,
        seat_features: seat_feats,
        modules: module_rows,
        message: message.to_string(),
        source,
        role,
    }
}

#[tauri::command]
pub fn get_entitlements() -> EntitlementsState {
    get_entitlements_impl()
}

/// `GetAccountState` (ConnectingSplash): el asiento visto desde los permisos.
#[tauri::command]
pub fn get_account_state() -> estarus::infra::account::AccountState {
    let ent = get_entitlements_impl();
    estarus::infra::account::AccountState {
        role: ent.role,
        can_use_local_engines: ent.can_use_local_engines,
        can_use_lab_tools: ent.can_use_lab_tools,
        features: ent.features,
        message: ent.message,
    }
}

/// `SetAgentWorkspaceRoot` (la misma política que el comando F8-II).
#[tauri::command]
pub fn set_agent_workspace_root(path: String) -> Result<String, String> {
    let policy = estarus::agent::policy::AgentPolicyStore::new();
    policy.set_workspace_root(&path)
}

/// `IsCoworkGenerating`: ¿hay algún turno con su ranura de generación?
#[tauri::command]
pub fn is_cowork_generating() -> bool {
    is_generating()
}

/// La guarda del cierre de ventana: >0 = hay una generación en marcha.
pub fn is_generating() -> bool {
    GENERATIONS.load(Ordering::SeqCst) > 0
}

/// `GetLocalAIState`: lo que el hub de IA muestra (ModelHubPanel/Picker).
fn get_local_ai_state_impl() -> serde_json::Value {
    let store = local_ai_store();
    let provider = store.active_provider_key();
    let server_url = store.active_chat_server_url();
    let acc = account_store();
    // La detección CUDA (desiredRuntimeKind del Go) llega con el motor local.
    serde_json::json!({
        "lmstudio_installed": false,
        "lmstudio_running": false,
        "estarus_installed": false,
        "estarus_running": false,
        "server_url": server_url,
        "active_provider": provider,
        "active_model": store.active_model_key(),
        "served_model_id": "",
        "hub_context": store.hub_context(),
        "hub_gpu_layers": store.hub_gpu_layers(),
        "hub_auto_gpu": store.hub_auto_gpu(),
        "applied_context": 0,
        "engine_note": "",
        "runtime_kind": "cpu",
        "models": [],
        "estarus_models": [],
        "lmstudio_models": [],
        "message": "",
        "account_role": acc.role_key(),
        "can_use_local_engines": acc.has_feature(FEATURE_LOCAL_ENGINES),
        "assigned_chip": "",
        "centralita_configured": !store.server_url().trim().is_empty(),
        "centralita_display_name": "",
        "chat_healthy": store.local_chat_ready(),
    })
}

#[tauri::command]
pub fn get_local_ai_state() -> serde_json::Value {
    get_local_ai_state_impl()
}

/// `UseCentralitaProvider`: conmuta al motor de la Centralita.
#[tauri::command]
pub fn use_centralita_provider() -> Result<serde_json::Value, String> {
    let store = local_ai_store();
    if store.server_url().trim().is_empty() {
        return Err("configura la Centralita antes de usarla".to_string());
    }
    store.set_provider(AI_PROVIDER_CENTRALITA)?;
    let model = store.centralita_model_id();
    if !model.trim().is_empty() {
        store.set_active_model(&model)?;
    }
    Ok(get_local_ai_state_impl())
}

/// El探测 común de `GetSparkAccountStatus`/`SyncSparkAccount` (paridad de
/// `spark_account.go:179`): GET `<base>/account` con el Bearer de la Centralita,
/// 8 s de margen. Sin endpoint, snapshot local honesto.
fn spark_account_status_impl() -> serde_json::Value {
    let store = local_ai_store();
    let base = store.active_chat_server_url();
    let key = store.api_key();
    let mut out = serde_json::json!({
        "id": "",
        "name": "",
        "email": "",
        "models": [],
        "model": store.resolve_active_chat_model(),
        "display_name": "",
        "message": if base.trim().is_empty() { "Sin endpoint Centralita/Spark configurado." } else { "" },
        "quota_exceeded": false,
        "healthy": false,
        "has_api_key": !key.trim().is_empty(),
        "base_url": base,
    });
    if base.trim().is_empty() {
        return out;
    }
    let url = format!("{}/account", base.trim_end_matches('/'));
    let mut req = ureq::get(&url).timeout(std::time::Duration::from_secs(8));
    if !key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", key.trim()));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(e) => {
            out["message"] = serde_json::json!(format!("Spark no responde: {e}"));
            return out;
        }
    };
    let status = resp.status();
    if status == 429 {
        out["quota_exceeded"] = serde_json::json!(true);
        out["remaining"] = serde_json::json!(0);
        out["message"] = serde_json::json!("Cuota de tokens agotada en Spark Control.");
        return out;
    }
    if !(200..300).contains(&status) {
        out["message"] = serde_json::json!(format!("Spark /account → HTTP {status}"));
        return out;
    }
    let body: serde_json::Value = match resp.into_json() {
        Ok(v) => v,
        Err(_) => {
            out["message"] = serde_json::json!("Respuesta /account inválida");
            return out;
        }
    };
    // Fusiona las claves del /account (id, name, email, tokens, models…).
    if let (Some(obj), Some(dst)) = (body.as_object(), out.as_object_mut()) {
        for (k, v) in obj {
            dst.insert(k.clone(), v.clone());
        }
    }
    // Las etiquetas del catálogo (`models` como objetos) se absorben a `model_labels`.
    let mut labels = serde_json::Map::new();
    if let Some(models) = body.get("models").and_then(|m| m.as_array()) {
        for item in models {
            let id = ["id", "model", "model_id"]
                .iter()
                .find_map(|k| item.get(*k).and_then(|v| v.as_str()))
                .map(str::trim)
                .unwrap_or("");
            let mut name = item
                .get("display_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                name = item
                    .get("owned_by")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
            if !id.is_empty() && !name.is_empty() {
                labels.insert(id.to_string(), serde_json::json!(name));
            }
        }
    }
    if !labels.is_empty() {
        out["model_labels"] = serde_json::Value::Object(labels);
    }
    out["base_url"] = serde_json::json!(base);
    out["has_api_key"] = serde_json::json!(!key.trim().is_empty());
    out["healthy"] = serde_json::json!(true);
    let unlimited = body
        .get("unlimited")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let remaining = body.get("remaining").and_then(|v| v.as_i64()).unwrap_or(-1);
    let budget = body
        .get("token_budget")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let quota = !unlimited && remaining <= 0 && budget > 0;
    out["quota_exceeded"] = serde_json::json!(quota);
    // El modelo fresco de la gateway mantiene sincronizado el store local.
    if let Some(model) = body.get("model").and_then(|v| v.as_str()) {
        if !model.trim().is_empty() {
            let store2 = local_ai_store();
            let _ = store2.set_active_model(model.trim());
            let _ = store2.set_centralita_model(model.trim());
        }
    }
    // El mensaje sigue la prioridad del Go.
    let infer_ready = body
        .get("infer_ready")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let model_id = out["model"].as_str().unwrap_or("").trim().to_string();
    let label = out
        .get("model_labels")
        .and_then(|m| m.get(&model_id))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let shown = if !label.is_empty() {
        label.clone()
    } else {
        out["display_name"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string()
    };
    out["message"] = serde_json::json!(if quota {
        "Cuota agotada (remaining 0).".to_string()
    } else if !infer_ready {
        "Spark sin motor: no hay modelo cargado (infer_ready=false).".to_string()
    } else if !active {
        "Cuenta Spark inactiva.".to_string()
    } else if unlimited {
        if shown.is_empty() {
            "Cuenta ilimitada".to_string()
        } else {
            format!("Cuenta ilimitada · {shown}")
        }
    } else if remaining >= 0 {
        if shown.is_empty() {
            format!("Restan {remaining} tokens")
        } else {
            format!("Restan {remaining} tokens · {shown}")
        }
    } else {
        String::new()
    });
    out
}

/// `GetSparkAccountStatus`: sondeo real del asiento Spark/Control.
#[tauri::command]
pub fn get_spark_account_status() -> serde_json::Value {
    spark_account_status_impl()
}

/// `SyncSparkAccount` (alias del anterior, como en el Go).
#[tauri::command]
pub fn sync_spark_account() -> serde_json::Value {
    spark_account_status_impl()
}

/// `SetEstarusHubSettings`: aplica los ajustes del hub con los clamps del Go.
#[tauri::command]
pub fn set_estarus_hub_settings(
    context_length: i64,
    gpu_layers: i64,
) -> Result<serde_json::Value, String> {
    let store = local_ai_store();
    store.set_hub_settings(context_length, gpu_layers)?;
    Ok(get_local_ai_state_impl())
}

/// `GetModelConfigs`: el documento del store de configs (paridad del Go:
/// `providers` nunca nulo).
#[tauri::command]
pub fn get_model_configs() -> serde_json::Value {
    let store = ModelConfigStore::new();
    store.start();
    serde_json::to_value(store.get_model_configs())
        .unwrap_or_else(|_| serde_json::json!({"providers": {}}))
}

/// `SaveModelConfig`: persiste el documento completo.
#[tauri::command]
pub fn save_model_config(doc: serde_json::Value) -> Result<(), String> {
    let parsed: estarus::stores::model_config::ModelConfigFile =
        serde_json::from_value(doc).map_err(|e| format!("documento no válido: {e}"))?;
    let store = ModelConfigStore::new();
    store.start();
    store.replace(parsed)
}

/// `GetActiveModelConfig`: la vista resuelta del modelo activo del turno.
#[tauri::command]
pub fn get_active_model_config() -> estarus::stores::model_config::ActiveModelConfigInfo {
    let store = ModelConfigStore::new();
    store.start();
    let local = local_ai_store();
    estarus::stores::model_config::get_active_model_config(
        &store,
        &local.active_provider_key(),
        &local.resolve_active_chat_model(),
    )
}

/// La carpeta de modelos del hub (`%LOCALAPPDATA%\Estarus\models`).
fn estarus_models_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| estarus::stores::data_dir());
    base.join("Estarus").join("models")
}

/// `GetEstarusModelsDir`: asegura la carpeta y devuelve su ruta.
#[tauri::command]
pub fn get_estarus_models_dir() -> String {
    let dir = estarus_models_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().to_string()
}

/// `OpenEstarusModelsFolder`: abre la carpeta en el explorador.
#[tauri::command]
pub fn open_estarus_models_folder() -> Result<(), String> {
    let dir = estarus_models_dir();
    if !dir.exists() {
        return Err("no hay carpeta de modelos".to_string());
    }
    let mut cmd = std::process::Command::new("explorer");
    cmd.arg(&dir);
    estarus::agent::native_tools::apply_hide_window(&mut cmd);
    let _ = cmd.status();
    Ok(())
}

/// `ImportEstarusModel`: elige un .gguf y lo copia a la carpeta del hub.
#[tauri::command]
pub fn import_estarus_model(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .add_filter("Modelos GGUF", &["gguf"])
        .blocking_pick_file();
    let source = match picked {
        Some(tauri_plugin_dialog::FilePath::Path(p)) => p.to_string_lossy().to_string(),
        Some(tauri_plugin_dialog::FilePath::Url(u)) => u.to_string(),
        None => String::new(),
    };
    import_gguf_into_models_dir(source)
}

/// `StartLMStudioServer`: arranca el servidor de LM Studio vía `lms`.
#[tauri::command]
pub fn start_lmstudio_server() -> Result<serde_json::Value, String> {
    let store = local_ai_store();
    // Detección del servidor (paridad de `lmStudioRunning`): /models 2xx-4xx.
    let running = ureq::get("http://127.0.0.1:1234/v1/models")
        .timeout(std::time::Duration::from_millis(1800))
        .call()
        .map(|r| (200..500).contains(&r.status()))
        .unwrap_or(false);
    if !running {
        let user = std::env::var("USERPROFILE").unwrap_or_default();
        let candidate = if user.is_empty() {
            "lms".to_string()
        } else {
            let p = PathBuf::from(&user)
                .join(".lmstudio")
                .join("bin")
                .join("lms.exe");
            if p.is_file() {
                p.to_string_lossy().to_string()
            } else {
                "lms".to_string()
            }
        };
        let mut cmd = std::process::Command::new(&candidate);
        cmd.args(["server", "start"]);
        estarus::agent::native_tools::apply_hide_window(&mut cmd);
        if let Ok(out) = cmd.output() {
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase()
                + &String::from_utf8_lossy(&out.stderr).to_lowercase();
            if !out.status.success() && !text.contains("running") {
                return Err(format!("no se pudo iniciar LM Studio: {}", text.trim()));
            }
        }
    }
    let _ = store.set_provider(AI_PROVIDER_LM_STUDIO);
    Ok(get_local_ai_state_impl())
}

/// `SetCentralitaWire`: cambia el protocolo del perfil activo.
#[tauri::command]
pub fn set_centralita_wire(wire: String) -> Result<serde_json::Value, String> {
    let kind = normalize_wire_kind(&wire);
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    let active = cfg.active_profile_id.trim().to_string();
    cfg.wire = kind.to_string();
    if cfg.profiles.is_empty() {
        // Sin perfiles, el wire global manda; el id activo se pone al crear el
        // primer perfil (paridad del Go).
        if active.is_empty() {
            cfg.active_profile_id = "profile_default".to_string();
        }
    } else {
        for p in cfg.profiles.iter_mut() {
            if active.is_empty() || p.id == active {
                p.wire = kind.to_string();
            }
        }
        if active.is_empty() {
            cfg.active_profile_id = cfg.profiles[0].id.clone();
        }
    }
    write_centralita_config(&path, &cfg)?;
    Ok(centralita_state_merged())
}

/// `ClearCentralitaAPIKey`: borra la clave del perfil activo (tamién nel
/// store del motor, que ye la que llee'l chat).
#[tauri::command]
pub fn clear_centralita_api_key() -> Result<serde_json::Value, String> {
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    cfg.api_key = String::new();
    let active = cfg.active_profile_id.trim().to_string();
    for p in cfg.profiles.iter_mut() {
        if active.is_empty() || p.id == active {
            p.api_key = String::new();
            if active.is_empty() {
                cfg.active_profile_id = p.id.clone();
            }
            break;
        }
    }
    write_centralita_config(&path, &cfg)?;
    let _ = local_ai_store().set_api_key("");
    Ok(centralita_state_merged())
}

/// `SelectCentralitaSparkProfile`: activa un perfil guardado.
#[tauri::command]
pub fn select_centralita_spark_profile(profile_id: String) -> Result<serde_json::Value, String> {
    let profile_id = profile_id.trim().to_string();
    if profile_id.is_empty() {
        return Err("indica el perfil".to_string());
    }
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    let found = cfg
        .profiles
        .iter()
        .position(|p| p.id == profile_id)
        .ok_or_else(|| "perfil no encontrado".to_string())?;
    let p = cfg.profiles[found].clone();
    cfg.active_profile_id = p.id.clone();
    cfg.base_url = p.base_url.trim().to_string();
    cfg.api_key = p.api_key.trim().to_string();
    if !p.model_id.trim().is_empty() {
        cfg.model_id = p.model_id.trim().to_string();
    }
    if !p.display_name.trim().is_empty() {
        cfg.display_name = p.display_name.trim().to_string();
    }
    if !p.wire.trim().is_empty() {
        cfg.wire = normalize_wire_kind(&p.wire).to_string();
    }
    write_centralita_config(&path, &cfg)?;
    let store = local_ai_store();
    let _ = store.set_provider(AI_PROVIDER_CENTRALITA);
    if !p.model_id.trim().is_empty() {
        let _ = store.set_active_model(p.model_id.trim());
        let _ = store.set_centralita_model(p.model_id.trim());
    }
    let _ = spark_account_status_impl();
    Ok(centralita_state_merged())
}

/// `DeleteCentralitaSparkProfile`: quita un perfil guardado y reactiva el
/// primero (paridad del Go).
#[tauri::command]
pub fn delete_centralita_spark_profile(profile_id: String) -> Result<serde_json::Value, String> {
    let profile_id = profile_id.trim().to_string();
    if profile_id.is_empty() {
        return Err("indica el perfil".to_string());
    }
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    let was_active = cfg.active_profile_id.trim() == profile_id;
    let before = cfg.profiles.len();
    cfg.profiles.retain(|p| p.id != profile_id);
    if cfg.profiles.len() == before {
        return Err("perfil no encontrado".to_string());
    }
    if was_active || cfg.active_profile_id.trim().is_empty() {
        if let Some(first) = cfg.profiles.first() {
            let first = first.clone();
            cfg.active_profile_id = first.id.clone();
            cfg.base_url = first.base_url.trim().to_string();
            cfg.api_key = first.api_key.trim().to_string();
            if !first.model_id.trim().is_empty() {
                cfg.model_id = first.model_id.trim().to_string();
            }
            if !first.display_name.trim().is_empty() {
                cfg.display_name = first.display_name.trim().to_string();
            }
        } else {
            cfg.active_profile_id = String::new();
            cfg.api_key = String::new();
            cfg.base_url = String::new();
            cfg.model_id = "estarus-central".to_string();
        }
    }
    write_centralita_config(&path, &cfg)?;
    Ok(centralita_state_merged())
}

/// El patrón de clave del onboarding del Go.
fn centralita_key_ok(key: &str) -> bool {
    let rest = match key.strip_prefix("sk-") {
        Some(r) => r,
        None => return false,
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `VerifyCentralitaConnection`: sonda URL + clave sin persistir nada
/// (paridad de `centralita_onboarding.go:185`).
#[tauri::command]
pub fn verify_centralita_connection(
    base_url: String,
    api_key: String,
) -> Result<serde_json::Value, String> {
    let base = match normalize_centralita_url(&base_url) {
        Ok(b) => b,
        Err(m) => {
            return Ok(serde_json::json!({
                "ok": false, "reason": "bad_url", "message": m, "base_url": "",
                "account_name": "", "account_email": "", "models": [], "model_count": 0,
                "tokens_used": -1, "token_budget": -1, "remaining": -1,
                "unlimited": false, "unlimited_until": "", "active": false
            }))
        }
    };
    let key = api_key.trim().to_string();
    let mut out = serde_json::json!({
        "ok": false, "reason": "", "message": "", "base_url": base,
        "account_name": "", "account_email": "", "models": [], "model_count": 0,
        "tokens_used": -1, "token_budget": -1, "remaining": -1,
        "unlimited": false, "unlimited_until": "", "active": false
    });
    if !key.is_empty() && !centralita_key_ok(&key) {
        out["reason"] = serde_json::json!("invalid_key");
        out["message"] = serde_json::json!(
            "La API key no tiene el formato de Estarus Control (sk-spark-…). Pídela a tu administrador, que la genera desde el panel."
        );
        return Ok(out);
    }
    // 1) /v1/models — pública: demuestra que la gateway vive.
    let models_url = format!("{base}/v1/models");
    let (status, models_val) = match probe_gateway_json(&models_url, &key) {
        None => {
            out["reason"] = serde_json::json!("unreachable");
            out["message"] = serde_json::json!(format!(
                "No se puede contactar con Estarus Control en {base}. Revisa la URL y tu conexión a internet."
            ));
            return Ok(out);
        }
        Some(v) => v,
    };
    if status >= 500 {
        out["reason"] = serde_json::json!("server_error");
        out["message"] = serde_json::json!(format!(
            "Estarus Control respondió con un error interno (HTTP {status}). Inténtalo en unos minutos."
        ));
        return Ok(out);
    }
    if status == 404 || status == 405 {
        out["reason"] = serde_json::json!("not_a_gateway");
        out["message"] = serde_json::json!(format!(
            "En {base} no hay una gateway de Estarus Control (respondió HTTP {status} a /v1/models)."
        ));
        return Ok(out);
    }
    let models: Vec<String> = models_val
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(|v| v.as_str()))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    out["models"] = serde_json::json!(models);
    out["model_count"] = serde_json::json!(models.len());
    if key.is_empty() {
        out["reason"] = serde_json::json!("missing_key");
        out["message"] = serde_json::json!(
            "La gateway responde, pero falta la API key. Pídela a tu administrador de Estarus Control."
        );
        return Ok(out);
    }
    // 2) /v1/account — protegida: la gateway decide sobre la key.
    let acc_url = format!("{base}/v1/account");
    let (acc_status, acc_val) = match probe_gateway_json(&acc_url, &key) {
        None => {
            out["reason"] = serde_json::json!("unreachable");
            out["message"] = serde_json::json!(format!(
                "No se puede contactar con Estarus Control en {base}. Revisa la URL y tu conexión a internet."
            ));
            return Ok(out);
        }
        Some(v) => v,
    };
    let code = auth_err_code(&acc_val);
    let fail = |reason: &str, message: String, out: &mut serde_json::Value| {
        out["reason"] = serde_json::json!(reason);
        out["message"] = serde_json::json!(message);
    };
    match acc_status {
        401 => {
            if code == "missing_api_key" {
                fail(
                    "missing_key",
                    "La gateway exige una API key; no se ha enviado ninguna.".to_string(),
                    &mut out,
                );
            } else {
                fail(
                    "invalid_key",
                    "La API key no es válida para esta gateway. Compruébala o pide a tu administrador que la regenere desde Estarus Control.".to_string(),
                    &mut out,
                );
            }
            return Ok(out);
        }
        403 => {
            fail(
                "user_disabled",
                "Tu cuenta está desactivada en Estarus Control. Pide a tu administrador que la reactive.".to_string(),
                &mut out,
            );
            return Ok(out);
        }
        402 => {
            fail(
                "quota_exceeded",
                "Has agotado los tokens asignados en Estarus Control. Pide a tu administrador que amplíe tu presupuesto.".to_string(),
                &mut out,
            );
            return Ok(out);
        }
        s if !(200..300).contains(&s) => {
            fail(
                "not_a_gateway",
                format!(
                    "Estarus Control respondió HTTP {s} a /v1/account; puede que la URL no apunte a la gateway correcta."
                ),
                &mut out,
            );
            return Ok(out);
        }
        _ => {}
    }
    // Éxito: absorbe los datos del asiento.
    let nombre = acc_val
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let email = acc_val
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let tokens_used = acc_val
        .get("tokens_used")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    let token_budget = acc_val
        .get("token_budget")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    let remaining = acc_val
        .get("remaining")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    let unlimited = acc_val
        .get("unlimited")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let unlimited_until = acc_val
        .get("unlimited_until")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let active_flag = acc_val
        .get("active")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    out["ok"] = serde_json::json!(true);
    out["reason"] = serde_json::json!("ok");
    out["account_name"] = serde_json::json!(nombre);
    out["account_email"] = serde_json::json!(email);
    out["tokens_used"] = serde_json::json!(tokens_used);
    out["token_budget"] = serde_json::json!(token_budget);
    out["remaining"] = serde_json::json!(remaining);
    out["unlimited"] = serde_json::json!(unlimited);
    out["unlimited_until"] = serde_json::json!(unlimited_until);
    out["active"] = serde_json::json!(active_flag);
    let who = if !nombre.is_empty() {
        nombre.clone()
    } else if !email.is_empty() {
        email.clone()
    } else {
        "cuenta".to_string()
    };
    out["message"] = serde_json::json!(if unlimited {
        if unlimited_until.is_empty() {
            format!("Conexión verificada: {who}, cuenta ilimitada.")
        } else {
            format!("Conexión verificada: {who}, cuenta ilimitada hasta {unlimited_until}.")
        }
    } else if remaining >= 0 {
        format!(
            "Conexión verificada: {who}, restan {} tokens.",
            format_token_total(remaining)
        )
    } else {
        format!("Conexión verificada: {who}.")
    });
    Ok(out)
}

#[tauri::command]
pub fn pending_plan_states() -> Vec<estarus_rules::plan::PendingPlanState> {
    let store = estarus::stores::cowork::CoworkStore::new();
    store.start();
    estarus::agent::plan::pending_plan_states(&store)
}

#[tauri::command]
pub fn get_pending_plan(session_id: String) -> Option<estarus_rules::plan::PendingPlanState> {
    let store = estarus::stores::cowork::CoworkStore::new();
    store.start();
    estarus::agent::plan::get_pending_plan(&store, &session_id)
}

/// `ResolveAgentPlanApproval`: la decisión de la UI llega al waiter del turno.
#[tauri::command]
pub fn resolve_agent_plan_approval(session_id: String, turn_id: String, approve: bool) -> bool {
    let _ = turn_id; // el gate resuelve por sesión (paridad Go)
    plan_gate().resolve_agent_plan_approval(&session_id, approve)
}

#[tauri::command]
pub fn list_session_todos(session_id: String) -> Vec<estarus_rules::types_chat::TodoItem> {
    estarus::stores::cowork::CoworkStore::new().session_todos_sqlite(&session_id)
}

#[tauri::command]
pub fn read_session_log(session_id: String, kind: String) -> String {
    estarus::stores::session_log::read_session_log(&session_id, &kind)
}

// -- apariencia (appearance.go → stores/appearance.rs en el crate) --

#[tauri::command]
pub fn get_appearance() -> serde_json::Value {
    let prefs = estarus::stores::appearance::load_appearance();
    serde_json::json!({ "glass": prefs.glass, "restart_required": false })
}

#[tauri::command]
pub fn set_appearance_glass(on: bool) -> serde_json::Value {
    if estarus::stores::appearance::save_glass(on).is_err() {
        return serde_json::json!({ "glass": !on, "restart_required": true });
    }
    serde_json::json!({ "glass": on, "restart_required": true })
}

/// `GlassEnabledAtStartup`: lo que main.rs mira antes de crear la ventana.
pub fn glass_enabled() -> bool {
    estarus::stores::appearance::glass_enabled()
}

// -- «Modificación» (chat_edits.go): %APPDATA%\Estarus\chat_edits.txt --

fn edits_disabled() -> bool {
    let Ok(raw) = std::fs::read_to_string(estarus::stores::data_dir().join("chat_edits.txt"))
    else {
        return false;
    };
    matches!(
        raw.trim().to_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

#[tauri::command]
pub fn get_edits_enabled() -> serde_json::Value {
    serde_json::json!({ "enabled": !edits_disabled() })
}

#[tauri::command]
pub fn set_edits_enabled(enabled: bool) -> Result<serde_json::Value, String> {
    let dir = estarus::stores::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let value = if enabled { "true" } else { "false" };
    std::fs::write(dir.join("chat_edits.txt"), format!("{value}\n")).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "enabled": enabled }))
}

// -- picker (ModelQuickPicker): proveedor y modelos --

/// `SetAIProvider`: conmuta el motor activo (estarus | lmstudio | centralita).
#[tauri::command]
pub fn set_ai_provider(provider: String) -> Result<serde_json::Value, String> {
    let normalized = estarus::stores::local_ai::normalize_ai_provider(&provider);
    if normalized == AI_PROVIDER_CENTRALITA {
        return use_centralita_provider();
    }
    let store = local_ai_store();
    store.set_provider(&normalized)?;
    Ok(get_local_ai_state_impl())
}

/// `UseLMStudioModel`: selecciona un modelo de LM Studio. La detección del
/// servidor lms llega con el motor local; aquí el store manda.
#[tauri::command]
pub fn use_lmstudio_model(model: String) -> serde_json::Value {
    let store = local_ai_store();
    let _ = store.set_provider(AI_PROVIDER_LM_STUDIO);
    let _ = store.set_active_model(&model);
    get_local_ai_state_impl()
}

/// `LoadLMStudioModel`: carga con contexto (el subprocess `lms load` llega con
/// el motor local); el contexto queda fijado en el hub.
#[tauri::command]
pub fn load_lmstudio_model(model: String, context_length: i64) -> serde_json::Value {
    // El contexto queda entre 2k y 256k (paridad del Go); el `lms load` real
    // llega con el motor local.
    let _context_length = context_length.clamp(2048, 262_144);
    let store = local_ai_store();
    let _ = store.set_provider(AI_PROVIDER_LM_STUDIO);
    let _ = store.set_active_model(&model);
    get_local_ai_state_impl()
}

/// `EnsureEstarusAIRuntime`: prepara el runtime del motor integrado (la
/// descarga/instalación del runtime llega con la fase del motor local).
#[tauri::command]
pub fn ensure_estarus_ai_runtime() -> Result<serde_json::Value, String> {
    Ok(get_local_ai_state_impl())
}

/// `StartEstarusAIServer`: arranca el servidor de chat con un GGUF (el
/// subprocess llega con el motor local; aquí se valida y se fija el modelo).
#[tauri::command]
pub fn start_estarus_ai_server(
    model: String,
    context_length: i64,
    gpu_layers: i64,
) -> Result<serde_json::Value, String> {
    let _ = gpu_layers; // el auto-GPU manda de momento
    if model.trim().is_empty() {
        return Err("selecciona un modelo primero".to_string());
    }
    if std::fs::metadata(&model).is_err() {
        let store = local_ai_store();
        let msg = if !store.server_url().trim().is_empty() {
            "No se encontró el modelo GGUF. Si usas la Centralita, elige ese motor en Modelos; no hace falta un archivo local."
        } else {
            "No se encontró el modelo GGUF."
        };
        return Err(msg.to_string());
    }
    let store = local_ai_store();
    let context_length = if context_length <= 0 {
        store.hub_context()
    } else {
        context_length
    };
    let _ = store.set_active_model(&model);
    let _ = context_length;
    Ok(get_local_ai_state_impl())
}

// -- perfil de EstarusCore (model_config_store.go) --

#[tauri::command]
pub fn get_agent_core_profile() -> String {
    let store = ModelConfigStore::new();
    store.start();
    let local = local_ai_store();
    let provider_key = local.active_provider_key();
    let model = local.resolve_active_chat_model();
    let entry = active_model_config_entry(&store, &provider_key, &model);
    resolve_core_profile(entry.as_ref(), &model)
}

#[tauri::command]
pub fn set_agent_core_profile(
    profile: String,
) -> Result<estarus::stores::model_config::ActiveModelConfigInfo, String> {
    let local = local_ai_store();
    let provider_key = local.active_provider_key();
    let model = local.resolve_active_chat_model();
    if model.trim().is_empty() {
        return Err("selecciona un modelo primero".to_string());
    }
    let store = ModelConfigStore::new();
    store.start();
    store.set_core_profile(&provider_key, &model, &profile)?;
    Ok(estarus::stores::model_config::get_active_model_config(
        &store,
        &provider_key,
        &model,
    ))
}

// -- motor del harness (ProviderAdapter: estarus | pi) --

#[tauri::command]
pub fn get_harness_engine() -> String {
    let store = ModelConfigStore::new();
    store.start();
    let local = local_ai_store();
    let provider_key = local.active_provider_key();
    let model = local.resolve_active_chat_model();
    let entry = active_model_config_entry(&store, &provider_key, &model);
    resolve_harness_engine(entry.as_ref()).as_str().to_string()
}

#[tauri::command]
pub fn set_harness_engine(
    engine: String,
) -> Result<estarus::stores::model_config::ActiveModelConfigInfo, String> {
    let local = local_ai_store();
    let provider_key = local.active_provider_key();
    let model = local.resolve_active_chat_model();
    if model.trim().is_empty() {
        return Err("selecciona un modelo primero".to_string());
    }
    let store = ModelConfigStore::new();
    store.start();
    store.set_harness_engine(&provider_key, &model, &engine)?;
    Ok(estarus::stores::model_config::get_active_model_config(
        &store,
        &provider_key,
        &model,
    ))
}

// -- media y previews (media_files.go / product/preview_live.go) --

/// 12 MiB: el tope del Go (`maxMediaDataBytes`).
const MAX_MEDIA_DATA_BYTES: u64 = 12 << 20;
/// 1 MiB: el tope del HTML de preview (`product.MaxPreviewHTML`).
const MAX_PREVIEW_HTML: usize = 1024 * 1024;

#[tauri::command]
pub fn read_media_data_url(path: String) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("ruta vacía".to_string());
    }
    let info = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if info.is_dir() {
        return Err("la ruta es una carpeta".to_string());
    }
    if info.len() == 0 || info.len() > MAX_MEDIA_DATA_BYTES {
        return Err("imagen demasiado grande o vacía".to_string());
    }
    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
    let mime = sniff_image_mime(&data)
        .map(|m| m.to_string())
        .or_else(|| mime_from_extension(&path).map(|m| m.to_string()));
    match mime {
        Some(m) => Ok(format!("data:{m};base64,{}", estarus::base64_encode(&data))),
        None => Err("el archivo no es una imagen compatible".to_string()),
    }
}

/// El sniff por magic bytes de `http.DetectContentType` para imágenes.
fn sniff_image_mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() > 12 && data.starts_with(b"RIFF") && data[8..12] == *b"WEBP" {
        Some("image/webp")
    } else if data.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

/// El fallback por extensión del Go: PNG/JPG/GIF/WebP/BMP/SVG.
fn mime_from_extension(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

#[tauri::command]
pub fn open_html_preview(html: String, filename: String) -> Result<String, String> {
    let content = truncate_at_char_boundary(&html, MAX_PREVIEW_HTML);
    let lower = content.trim().to_lowercase();
    let body = if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        content.to_string()
    } else {
        // Un HTML literal del agente no tiene <html> raíz; lo ponemos si falta.
        let mut b = String::from(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n</head>\n<body>\n",
        );
        b.push_str(content);
        if !content.trim_end().ends_with("</body>") {
            b.push_str("</body>");
        }
        if !content.trim_end().ends_with("</html>") {
            b.push_str("</html>");
        }
        b.push('\n');
        b
    };
    let dir = std::env::temp_dir().join("Estarus-preview");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(sanitize_preview_filename(&filename));
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    let shown = path.to_string_lossy().to_string();
    estarus::agent::exec_tools::open_path_exec_default(false, &shown)?;
    Ok(shown)
}

/// Corta a `max` bytes sin partir un carácter UTF-8 (el Go corta a ciegas).
fn truncate_at_char_boundary(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// `product.SanitizePreviewFilename`: nombre seguro para la carpeta temp.
fn sanitize_preview_filename(filename: &str) -> String {
    let mut name: String = filename
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || (c as u32) < 0x20
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    name = name
        .trim_matches(|c| c == '.' || c == ' ' || c == '-')
        .to_string();
    if name.is_empty() {
        name = "preview".to_string();
    }
    if !name.to_lowercase().ends_with(".html") {
        name.push_str(".html");
    }
    if name.len() > 96 {
        let start = nearest_char_boundary(&name, name.len() - 96);
        name = name[start..].to_string();
    }
    name
}

fn nearest_char_boundary(s: &str, mut index: usize) -> usize {
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// `OpenExternalURL`: el manejador del sistema (BrowserOpenURL del Go).
#[tauri::command]
pub fn open_external_url(url: String) {
    let _ = estarus::agent::exec_tools::open_path_exec_default(false, &url);
}

// ---------------------------------------------------------------------------
// F8-III (parcial 2): espacio de trabajo, cambios, instrucciones, skills,
// comandos, hooks y los cambios de la sesión. workspace_files/changes.go +
// instructions_store/skills_store/commands_runtime/hooks_store.
// ---------------------------------------------------------------------------

use estarus::agent::workspace_view as wsv;

/// Los proyectos como pares (nombre, working_dir) que la vista de workspace
/// necesita (los accesos rápidos y las raíces autorizadas).
fn project_pairs() -> Vec<(String, String)> {
    let store = estarus::stores::projects::ProjectStore::new();
    store.start();
    store
        .get_projects()
        .iter()
        .map(|p| (p.name.clone(), p.working_dir.clone()))
        .collect()
}

fn agent_workspace_root() -> String {
    estarus::agent::policy::AgentPolicyStore::new().get_workspace_root()
}

#[tauri::command]
pub fn get_agent_workspace_root() -> String {
    agent_workspace_root()
}

#[tauri::command]
pub fn list_workspace_roots() -> Vec<wsv::WorkspaceRoot> {
    wsv::list_workspace_roots(&agent_workspace_root(), &project_pairs())
}

#[tauri::command]
pub fn list_workspace_dir(path: String) -> wsv::WorkspaceListing {
    wsv::list_workspace_dir(&path, &agent_workspace_root(), &project_pairs())
}

#[tauri::command]
pub fn get_workspace_changes(working_dir: String) -> wsv::WorkspaceChanges {
    wsv::get_workspace_changes(
        &working_dir,
        &agent_workspace_root(),
        &project_pairs(),
        estarus::agent::undo::app_undo_store().list_changes(),
    )
}

#[tauri::command]
pub fn list_agent_changes() -> Vec<estarus::agent::undo::AgentChange> {
    estarus::agent::undo::app_undo_store().list_changes()
}

/// `OpenAgentPath`: carpeta, fichero o URL con el manejador del sistema.
#[tauri::command]
pub fn open_agent_path(path: String) -> Result<(), String> {
    estarus::agent::open_path::open_path_in_os(&path, &|is_dir, target| {
        estarus::agent::exec_tools::open_path_exec_default(is_dir, target)
    })
}

// -- instrucciones (instructions_store.go): AGENTS.md --

#[tauri::command]
pub fn get_user_instructions() -> String {
    let store = estarus::stores::instructions::InstructionsStore::new();
    store.start();
    store.content()
}

#[tauri::command]
pub fn set_user_instructions(text: String) -> Result<(), String> {
    let store = estarus::stores::instructions::InstructionsStore::new();
    store.start();
    store.save(&text)
}

#[tauri::command]
pub fn open_user_instructions() -> Result<(), String> {
    let store = estarus::stores::instructions::InstructionsStore::new();
    store.start();
    let path = store.ensure_file()?;
    estarus::agent::exec_tools::open_path_exec_default(false, &path.to_string_lossy())
}

// -- skills (skills_store.go) --

fn skills_store() -> estarus::stores::skills::SkillsStore {
    let plugins = estarus::stores::plugins::PluginsStore::new();
    plugins.start();
    let roots: Vec<std::path::PathBuf> = plugins
        .contributed_skill_dirs()
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    let store = estarus::stores::skills::SkillsStore::new();
    store.start(&roots);
    store
}

#[tauri::command]
pub fn list_skills() -> Vec<estarus::stores::skills::SkillInfo> {
    estarus::stores::skills::list_skills(Some(&skills_store()))
}

#[tauri::command]
pub fn read_skill(name: String) -> String {
    estarus::stores::skills::read_skill(Some(&skills_store()), &name)
}

// -- comandos «/» (commands_runtime.go) --

#[tauri::command]
pub fn list_commands() -> Vec<estarus::stores::commands::CommandInfo> {
    let plugins = estarus::stores::plugins::PluginsStore::new();
    plugins.start();
    let roots: Vec<std::path::PathBuf> = plugins
        .contributed_skill_dirs()
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    let store = estarus::stores::commands::CommandsStore::new();
    store.start(&roots);
    estarus::stores::commands::list_commands(Some(&store))
}

// -- hooks (hooks_store.go) --

#[tauri::command]
pub fn get_hooks_status() -> estarus::stores::hooks::HooksStatus {
    let store = estarus::stores::hooks::HooksStore::new();
    store.start();
    store.status()
}

#[tauri::command]
pub fn set_hooks_enabled(enabled: bool) -> Result<(), String> {
    let store = estarus::stores::hooks::HooksStore::new();
    store.start();
    store.set_hooks_enabled(enabled)
}

#[tauri::command]
pub fn open_hooks_config() -> Result<(), String> {
    let store = estarus::stores::hooks::HooksStore::new();
    store.start();
    let path = store.open_hooks_config()?;
    estarus::agent::exec_tools::open_path_exec_default(false, &path.to_string_lossy())
}

// ---------------------------------------------------------------------------
// F8-III (parcial 3): conexiones — equipos remotos (remote_ssh.go /
// remote_workshop.go). El transporte es el `ssh` del sistema del puerto.
// ---------------------------------------------------------------------------

use estarus::agent::bridge::RemoteStore;
use estarus::agent::remote_state as rs;

fn remote_store() -> RemoteStore {
    let mut store = RemoteStore::new(estarus::stores::data_dir().join("remote.json"));
    store.start();
    store
}

/// El equipo buscado con el error del Go (el host_by_id interno del módulo).
fn remote_host_or_err(
    store: &mut RemoteStore,
    host_id: &str,
) -> Result<estarus::agent::bridge::RemoteHost, String> {
    let status = rs::remote_tailscale_status();
    estarus::agent::bridge::remote_host_by_id(store, host_id, &status)
        .ok_or_else(|| format!("equipo \"{host_id}\" no encontrado"))
}

#[tauri::command]
pub fn get_remote_state() -> estarus::agent::remote_state::RemoteState {
    rs::remote_state(&mut remote_store())
}

#[tauri::command]
pub fn connect_remote(
    host_id: String,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::connect_remote(&mut remote_store(), &host_id)
}

#[tauri::command]
pub fn disconnect_remote(
    host_id: String,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::disconnect_remote(&mut remote_store(), &host_id)
}

#[tauri::command]
pub fn probe_remote_host(
    host_id: String,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::probe_remote_host(&mut remote_store(), &host_id)
}

#[tauri::command]
pub fn run_remote_command(
    host_id: String,
    command: String,
) -> Result<estarus::agent::bridge::RemoteCommandResult, String> {
    rs::run_remote_command_ui(&mut remote_store(), &host_id, &command)
}

#[tauri::command]
pub fn add_remote_host(
    name: String,
    host: String,
    user: String,
    port: i64,
    key_path: String,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::add_remote_host(&mut remote_store(), &name, &host, &user, port, &key_path)
}

#[tauri::command]
pub fn remove_remote_host(
    host_id: String,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::remove_remote_host(&mut remote_store(), &host_id)
}

/// `ResolveRemoteHostKey`: la TOFU de huellas llega con el cliente SSH propio;
/// con el `ssh` del sistema la confianza vive en ~/.ssh/known_hosts.
#[tauri::command]
pub fn resolve_remote_host_key(id: String, trust: bool) {
    let _ = (id, trust);
}

/// `PendingRemoteHostKey`: la pregunta TOFU pendiente, si la hay (R72). Sin
/// gate nativo todavía, nunca la hay: la UI recibe null y no monta tarjeta.
#[tauri::command]
pub fn pending_remote_host_key() -> Option<serde_json::Value> {
    None
}

/// `ActivateControl`: valida la clave contra Control y activa Centralita.
#[tauri::command]
pub fn activate_control(key: String) -> Result<serde_json::Value, String> {
    ghu::activate_control(&key)
}

#[tauri::command]
pub fn set_remote_ai_access(
    host_id: String,
    enabled: bool,
) -> Result<estarus::agent::remote_state::RemoteState, String> {
    rs::set_remote_ai_access(&mut remote_store(), &host_id, enabled)
}

/// `SetSessionRemoteTarget`: fija la carpeta del chat en el equipo remoto.
#[tauri::command]
pub fn set_session_remote_target(
    session_id: String,
    host_id: String,
    remote_path: String,
) -> Result<serde_json::Value, String> {
    let mut store = remote_store();
    let host = remote_host_or_err(&mut store, &host_id)?;
    if !store.cfg.ai_access_for(&host.id) {
        return Err(format!(
            "Activa antes el interruptor «IA» de {} en Conexiones para que la IA pueda trabajar allí.",
            host.name
        ));
    }
    // Conectar primero si la sesión no está viva (paridad del Go).
    if !store.sessions.contains_key(&host.id) {
        rs::connect_remote(&mut store, &host.id)?;
    }
    // La ruta canónica la pone el equipo: «cd» + «pwd» resuelven enlaces.
    let remote_path = remote_path.trim().to_string();
    let command = if remote_path.is_empty() {
        "pwd".to_string()
    } else {
        format!(
            "cd {} 2>/dev/null || exit 3\npwd",
            estarus::agent::bridge::remote_path_cd(&remote_path)
        )
    };
    let result = rs::run_remote_command_ui(&mut store, &host.id, &command)?;
    if result.exit_code == 3 {
        return Err(format!(
            "La carpeta {remote_path} no existe en {}.",
            host.name
        ));
    }
    if !result.ok {
        let mut message = result.stderr.trim().to_string();
        if message.is_empty() {
            message = result.error.trim().to_string();
        }
        if message.is_empty() {
            message = "no se pudo abrir la carpeta".to_string();
        }
        return Err(message);
    }
    let mut canonical = result.stdout.trim().to_string();
    for line in result.stdout.split('\n') {
        let line = line.trim();
        if line.starts_with('/') {
            canonical = line.to_string();
            break;
        }
    }
    if !canonical.starts_with('/') {
        return Err("el equipo no devolvió una ruta válida".to_string());
    }
    let target = rs::encode_remote_target(&host.id, &canonical);
    let cowork = estarus::stores::cowork::CoworkStore::new();
    let found = cowork.with_session_mut(&session_id, &mut |s| {
        s.ssh_target = target.clone();
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(serde_json::json!({ "session_id": session_id, "ssh_target": target }))
}

/// `ClearSessionRemoteTarget`: el chat vuelve al propio ordenador.
#[tauri::command]
pub fn clear_session_remote_target(session_id: String) -> Result<serde_json::Value, String> {
    let cowork = estarus::stores::cowork::CoworkStore::new();
    let found = cowork.with_session_mut(&session_id, &mut |s| {
        s.ssh_target.clear();
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(serde_json::json!({ "session_id": session_id, "ssh_target": "" }))
}

#[tauri::command]
pub fn list_remote_dir(
    host_id: String,
    dir: String,
) -> Result<estarus::agent::remote_state::RemoteListing, String> {
    rs::list_remote_dir(&mut remote_store(), &host_id, &dir)
}

#[tauri::command]
pub fn get_remote_git_status(
    host_id: String,
    dir: String,
) -> Result<estarus::agent::remote_state::RemoteGitStatus, String> {
    rs::get_remote_git_status(&mut remote_store(), &host_id, &dir)
}

// -- GitHub (github_accounts.go / github_connect.go) y Centralita --

use estarus::agent::github_ui as ghu;

#[tauri::command]
pub fn get_github_status() -> estarus::infra::github::GitHubStatus {
    ghu::get_github_status(&mut ghu::github_store())
}

#[tauri::command]
pub fn connect_github() -> Result<estarus::infra::github::GitHubStatus, String> {
    ghu::connect_github(&mut ghu::github_store())
}

#[tauri::command]
pub fn disconnect_github() -> Result<estarus::infra::github::GitHubStatus, String> {
    ghu::disconnect_github(&mut ghu::github_store())
}

#[tauri::command]
pub fn set_github_token(token: String) -> Result<estarus::infra::github::GitHubStatus, String> {
    ghu::set_github_token(&mut ghu::github_store(), &token)
}

#[tauri::command]
pub fn clear_github_token() -> Result<estarus::infra::github::GitHubStatus, String> {
    ghu::clear_github_token(&mut ghu::github_store())
}

#[tauri::command]
pub fn open_github_token_page() -> Result<(), String> {
    ghu::open_github_token_page()
}

#[tauri::command]
pub fn list_github_accounts() -> estarus::agent::github_ui::GitHubAccountsInfo {
    ghu::list_github_accounts(&mut ghu::github_store())
}

#[tauri::command]
pub fn add_github_account(
    token: String,
) -> Result<estarus::agent::github_ui::GitHubAccountsInfo, String> {
    ghu::add_github_account(&mut ghu::github_store(), &token)
}

#[tauri::command]
pub fn use_github_account(
    account_id: String,
) -> Result<estarus::infra::github::GitHubStatus, String> {
    ghu::use_github_account(&mut ghu::github_store(), &account_id)
}

#[tauri::command]
pub fn remove_github_account(
    account_id: String,
) -> Result<estarus::agent::github_ui::GitHubAccountsInfo, String> {
    ghu::remove_github_account(&mut ghu::github_store(), &account_id)
}

#[tauri::command]
pub fn set_github_ai_access(
    enabled: bool,
) -> Result<estarus::agent::github_ui::GitHubAccountsInfo, String> {
    ghu::set_github_ai_access(&mut ghu::github_store(), enabled)
}

#[tauri::command]
pub fn list_github_repos() -> Result<Vec<estarus::infra::github::GitHubRepo>, String> {
    ghu::list_github_repos(&ghu::github_store())
}

#[tauri::command]
pub fn get_centralita_state() -> serde_json::Value {
    centralita_state_merged()
}

/// `SetCentralitaConfig`: guarda URL + clave + modelo y conmuta a Centralita.
/// Paridad con el `activate_control_finish` para el flujo manual del panel.
/// Escribe nes dos fuentes (el `local_ai.json` del motor y el
/// `centralita.json` de perfiles) pa que la vista fusionada quede d'un piece.
#[tauri::command]
pub fn set_centralita_config(
    base_url: String,
    api_key: String,
    model_id: String,
    display_name: String,
) -> Result<serde_json::Value, String> {
    let store = estarus::stores::local_ai::LocalAIStore::new();
    store.start();
    if !base_url.trim().is_empty() {
        store.set_server_url(&base_url)?;
    }
    if !api_key.trim().is_empty() {
        store.set_api_key(&api_key)?;
    }
    store.set_provider(estarus::stores::local_ai::AI_PROVIDER_CENTRALITA)?;
    if !model_id.trim().is_empty() {
        store.set_active_model(&model_id)?;
        store.set_centralita_model(&model_id)?;
    }
    // El store de perfiles: la mesma semántica d'upsert del Go (clave igual →
    // refresca y activa; clave nueva → perfil nuevu; ensin clave → activa).
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    centralita_upsert(
        &mut cfg,
        base_url.trim(),
        api_key.trim(),
        model_id.trim(),
        display_name.trim(),
    );
    write_centralita_config(&path, &cfg)?;
    let mut state = centralita_state_merged();
    if state["message"].as_str().unwrap_or("").is_empty() {
        let nombre = if display_name.trim().is_empty() {
            model_id.trim()
        } else {
            display_name.trim()
        };
        state["message"] = serde_json::json!(format!("Centralita guardada ({nombre})."));
    }
    Ok(state)
}

// -- helpers del bloque Centralita / hub --

/// El camín del store de perfiles de la Centralita (`%APPDATA%\Estarus\centralita.json`).
fn centralita_store_path() -> PathBuf {
    estarus::stores::data_dir().join("centralita.json")
}

/// `sparkKeyHint` del Go: los 4 últimos (o «••••» si la clave ye curta).
fn spark_key_hint(key: &str) -> String {
    let key = key.trim();
    if key.is_empty() {
        return String::new();
    }
    if key.chars().count() <= 8 {
        return "••••".to_string();
    }
    let chars: Vec<char> = key.chars().collect();
    format!("…{}", chars[chars.len() - 4..].iter().collect::<String>())
}

/// La etiqueta curtia del modelo (paridá de `shortModelLabel` del Go): el
/// terciu final del camín.
fn short_model_label(model_id: &str) -> String {
    let id = model_id.trim();
    match id.rfind(['/', '\\']) {
        Some(i) => id[i + 1..].to_string(),
        None => id.to_string(),
    }
}

/// `publicProfilesLocked`: los perfiles pa la UI (ensin la clave pelada).
fn centralita_public_profiles(cfg: &CentralitaCfg) -> Vec<serde_json::Value> {
    let active = cfg.active_profile_id.trim().to_string();
    cfg.profiles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut name = p.name.trim().to_string();
            if name.is_empty() {
                name = short_model_label(&p.model_id);
            }
            if name.is_empty() || name == "IA Central" {
                name = "Cuenta Spark".to_string();
            }
            serde_json::json!({
                "id": p.id,
                "name": name,
                "base_url": p.base_url,
                "model_id": p.model_id,
                "display_name": p.display_name,
                "wire": normalize_wire_kind(&p.wire),
                "has_api_key": !p.api_key.trim().is_empty(),
                "key_hint": spark_key_hint(&p.api_key),
                "email": p.email,
                "account_id": p.account_id,
                "active": p.id == active || (active.is_empty() && i == 0),
            })
        })
        .collect()
}

/// `migrateLegacyProfileLocked`: si nun hai perfiles pero sí config global,
/// siembra'l primer perfil (paridá del Go). Devuelve `true` si camudó.
fn centralita_migrate_legacy(cfg: &mut CentralitaCfg) -> bool {
    if !cfg.profiles.is_empty() {
        return false;
    }
    if cfg.base_url.trim().is_empty() && cfg.api_key.trim().is_empty() {
        return false;
    }
    let id = format!("spark_{}", plane_token(5));
    let mut name = cfg.display_name.trim().to_string();
    if name.is_empty() || name == "IA Central" {
        name = "Cuenta Spark".to_string();
    }
    cfg.profiles.push(CentralitaProfileCfg {
        id: id.clone(),
        name,
        base_url: cfg.base_url.clone(),
        api_key: cfg.api_key.clone(),
        model_id: cfg.model_id.clone(),
        display_name: cfg.display_name.clone(),
        wire: cfg.wire.clone(),
        email: String::new(),
        account_id: String::new(),
    });
    cfg.active_profile_id = id;
    true
}

/// `applyActiveProfileLocked`: copia'l perfil activu al nivel global.
fn centralita_apply_active(cfg: &mut CentralitaCfg, p: &CentralitaProfileCfg) {
    cfg.active_profile_id = p.id.clone();
    cfg.base_url = p.base_url.trim().to_string();
    cfg.api_key = p.api_key.trim().to_string();
    if !p.model_id.trim().is_empty() {
        cfg.model_id = p.model_id.trim().to_string();
    }
    if !p.display_name.trim().is_empty() {
        cfg.display_name = p.display_name.trim().to_string();
    }
    if !p.wire.trim().is_empty() {
        cfg.wire = normalize_wire_kind(&p.wire).to_string();
    }
}

/// `upsertProfileLocked` del Go: mesmu clave → refresca y activa; clave nueva
/// → perfil nuevu; ensin clave → actualiza l'activu.
fn centralita_upsert(
    cfg: &mut CentralitaCfg,
    base_url: &str,
    api_key: &str,
    model_id: &str,
    display_name: &str,
) {
    let nombre_de = |p: &mut CentralitaProfileCfg| {
        p.base_url = base_url.to_string();
        if !api_key.is_empty() {
            p.api_key = api_key.to_string();
        }
        if !model_id.is_empty() {
            p.model_id = model_id.to_string();
        }
        if !display_name.is_empty() {
            p.display_name = display_name.to_string();
        }
    };
    if !api_key.is_empty() {
        if let Some(i) = cfg
            .profiles
            .iter()
            .position(|p| p.api_key.trim() == api_key)
        {
            nombre_de(&mut cfg.profiles[i]);
            let p = cfg.profiles[i].clone();
            centralita_apply_active(cfg, &p);
            return;
        }
        let id = format!("spark_{}", plane_token(5));
        let mut profile = CentralitaProfileCfg {
            id,
            name: format!("Spark {}", spark_key_hint(api_key)),
            base_url: base_url.to_string(),
            api_key: api_key.to_string(),
            model_id: model_id.to_string(),
            display_name: display_name.to_string(),
            wire: cfg.wire.clone(),
            email: String::new(),
            account_id: String::new(),
        };
        if profile.model_id.is_empty() {
            profile.model_id = cfg.model_id.trim().to_string();
        }
        if profile.display_name.is_empty() {
            profile.display_name = cfg.display_name.trim().to_string();
        }
        cfg.profiles.push(profile.clone());
        centralita_apply_active(cfg, &profile);
        return;
    }
    // Ensin clave nueva: actualiza l'activu (o'l primeru) y activa.
    let active_id = cfg.active_profile_id.trim().to_string();
    let idx = if active_id.is_empty() {
        Some(0)
    } else {
        cfg.profiles.iter().position(|p| p.id == active_id)
    };
    if let Some(i) = idx.filter(|i| *i < cfg.profiles.len()) {
        nombre_de(&mut cfg.profiles[i]);
        let p = cfg.profiles[i].clone();
        centralita_apply_active(cfg, &p);
    }
}

/// La vista fusionada del panel: el `local_ai.json` (motor) + el
/// `centralita.json` (perfiles). Una sola fonte d'hechos pa la UI.
fn centralita_state_merged() -> serde_json::Value {
    let store = local_ai_store();
    let path = centralita_store_path();
    let mut cfg = read_centralita_config(&path);
    if centralita_migrate_legacy(&mut cfg) {
        let _ = write_centralita_config(&path, &cfg);
    }
    // La config global del JSON de perfiles sigue al motor: si'l store local
    // tien datos y el JSON quedó atrás, sincronízase.
    let motor_url = store.server_url();
    let motor_key = store.api_key();
    if !motor_url.is_empty() && cfg.base_url.trim() != motor_url.trim() {
        cfg.base_url = motor_url.clone();
    }
    if !motor_key.is_empty() && cfg.api_key.trim() != motor_key.trim() {
        cfg.api_key = motor_key.clone();
    }
    let mut perfiles = centralita_public_profiles(&cfg);
    if perfiles.is_empty() && !motor_url.is_empty() {
        // Motor configuráu ensin perfiles: una vista mínima.
        perfiles.push(serde_json::json!({
            "id": cfg.active_profile_id,
            "name": "Cuenta Spark",
            "base_url": motor_url,
            "model_id": store.centralita_model_id(),
            "display_name": cfg.display_name,
            "wire": normalize_wire_kind(&cfg.wire),
            "has_api_key": !motor_key.is_empty(),
            "key_hint": spark_key_hint(&motor_key),
            "email": "",
            "account_id": "",
            "active": true,
        }));
    }
    let base_url = if cfg.base_url.trim().is_empty() {
        motor_url.clone()
    } else {
        cfg.base_url.trim().to_string()
    };
    let model_id = if cfg.model_id.trim().is_empty() {
        store.resolve_active_chat_model()
    } else {
        cfg.model_id.trim().to_string()
    };
    let configured = !base_url.trim().is_empty();
    let healthy = configured && ghu::probe_centralita(&base_url, &motor_key);
    let mut state = serde_json::json!({
        "configured": configured,
        "base_url": base_url,
        "model_id": model_id,
        "display_name": cfg.display_name,
        "wire": normalize_wire_kind(&cfg.wire),
        "has_api_key": !motor_key.trim().is_empty() || !cfg.api_key.trim().is_empty(),
        "healthy": healthy,
        "message": "",
        "assigned_chip": "",
        "active_profile_id": cfg.active_profile_id,
        "spark_profiles": perfiles,
    });
    if configured {
        state["message"] = serde_json::json!(if healthy {
            "Centralita alcanzable."
        } else {
            "Centralita configurada, pero nun respuende todavía."
        });
    } else {
        state["message"] = serde_json::json!(
            "Centralita ensin configurar. Indica la URL del Spark / Centralita n'axustes."
        );
    }
    state
}

/// La config persistente del store de perfiles de la Centralita.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CentralitaCfg {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    wire: String,
    #[serde(default)]
    active_profile_id: String,
    #[serde(default)]
    profiles: Vec<CentralitaProfileCfg>,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct CentralitaProfileCfg {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    wire: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    account_id: String,
}

fn read_centralita_config(path: &PathBuf) -> CentralitaCfg {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_centralita_config(path: &PathBuf, cfg: &CentralitaCfg) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let raw = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

/// `normalizeWireKind` (agent_wire.go): los tres protocolos soportados.
fn normalize_wire_kind(s: &str) -> &'static str {
    match s.trim().to_lowercase().as_str() {
        "anthropic" | "anthropic-messages" => "anthropic",
        "openai" | "openai-responses" | "responses" => "openai",
        _ => "openai-compatible",
    }
}

/// `normalizeCentralitaInputURL`: https:// por defecto, quita la `/v1` final,
/// valida el host. El error es el mensaje en cristiano del Go.
fn normalize_centralita_url(raw: &str) -> Result<String, String> {
    let mut url = raw.trim().to_string();
    if url.is_empty() {
        return Err("indica la URL de Estarus Control (ej. spark.midominicloud.com)".to_string());
    }
    if !url.contains("://") {
        url = format!("https://{url}");
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(
            "la URL debe empezar por https:// (o http:// para pruebas locales)".to_string(),
        );
    }
    while url.ends_with('/') {
        url.pop();
    }
    if url.to_lowercase().ends_with("/v1") {
        url.truncate(url.len() - 3);
        while url.ends_with('/') {
            url.pop();
        }
    }
    let host_part = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url.as_str(),
    };
    let host_part = match host_part.find('/') {
        Some(i) => &host_part[..i],
        None => host_part,
    };
    if host_part.is_empty() || (!host_part.contains('.') && !host_part.contains(':')) {
        return Err(format!(
            "la URL «{}» no parece una dirección válida",
            raw.trim()
        ));
    }
    Ok(url)
}

/// `centralitaProbe`: GET con Bearer → (status, JSON) o `None` si no responde.
fn probe_gateway_json(url: &str, key: &str) -> Option<(u16, serde_json::Value)> {
    let mut req = ureq::get(url).timeout(std::time::Duration::from_secs(10));
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = req.call().ok()?;
    let status = resp.status();
    let body: serde_json::Value = resp.into_json().unwrap_or(serde_json::Value::Null);
    Some((status, body))
}

/// `authErrCode`: el código del error de la gateway.
fn auth_err_code(parsed: &serde_json::Value) -> String {
    if let Some(err) = parsed.get("error") {
        if let Some(c) = err.get("code").and_then(|v| v.as_str()) {
            return c.trim().to_string();
        }
        if let Some(t) = err.get("type").and_then(|v| v.as_str()) {
            return t.trim().to_string();
        }
    }
    if let Some(c) = parsed.get("code").and_then(|v| v.as_str()) {
        return c.trim().to_string();
    }
    String::new()
}

/// `formatTokenTotal`: 1.234.567 con puntos de millar (el separador del Go).
fn format_token_total(n: i64) -> String {
    if n < 0 {
        return "—".to_string();
    }
    let digits = n.to_string();
    let lead = digits.len() % 3;
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (i - lead).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// La copia del GGUF a la carpeta de modelos (`importModel` del Go).
fn import_gguf_into_models_dir(source: String) -> Result<serde_json::Value, String> {
    let source = source.trim().to_string();
    if source.is_empty() {
        return Ok(get_local_ai_state_impl());
    }
    if !source.to_lowercase().ends_with(".gguf") {
        return Err("solo se admiten archivos .gguf".to_string());
    }
    let src = PathBuf::from(&source);
    if !src.is_file() {
        return Err("no se encontró el archivo GGUF".to_string());
    }
    let dir = estarus_models_dir();
    let _ = std::fs::create_dir_all(&dir);
    let dest = dir.join(src.file_name().ok_or("ruta sin nombre")?);
    if src != dest {
        std::fs::copy(&src, &dest).map_err(|e| format!("copia fallida: {e}"))?;
    }
    Ok(get_local_ai_state_impl())
}

// -- el plano Centralita (centralita_plane.go, consola de admin) --

/// El puerto de escucha por defecto del host (paridad del Go).
const DEFAULT_CENTRALITA_LISTEN: &str = "127.0.0.1:39300";

/// La ruta del store del plane (`%APPDATA%\Estarus\centralita_plane.json`).
fn plane_store_path() -> PathBuf {
    estarus::stores::data_dir().join("centralita_plane.json")
}

/// Token hex aleatorio (el `planeToken` del Go, sin rand: PRN del sistema).
fn plane_token(nbytes: usize) -> String {
    // Sin dependencia rand: tiempo + contador como semilla suficientemente
    // única para el identificador del plano local.
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut out = String::new();
    let mut seed = t ^ (nbytes as u64);
    let alphabet = "0123456789abcdef";
    for _ in 0..(nbytes * 2) {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let nibble = ((seed >> 33) as u8) & 0xF;
        out.push(alphabet.as_bytes()[nibble as usize] as char);
    }
    out
}

fn now_rfc3339() -> String {
    estarus::stores::now_rfc3339()
}

/// Lee el JSON del plane ({} si no existe o está roto).
fn read_plane(path: &PathBuf) -> serde_json::Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn write_plane(path: &PathBuf, data: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let raw = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

/// Siembra los defaults del plane (paridad de `ensureDefaultsLocked`).
fn plane_ensure_defaults(data: &mut serde_json::Value) {
    if data
        .get("listen_addr")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        data["listen_addr"] = serde_json::json!(DEFAULT_CENTRALITA_LISTEN);
    }
    if data
        .get("admin_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        data["admin_token"] = serde_json::json!(plane_token(12));
    }
    for key in ["seats", "workers", "profiles"] {
        if !data.get(key).map(|v| v.is_array()).unwrap_or(false) {
            data[key] = serde_json::json!([]);
        }
    }
    // Perfiles mínimos: uno por defecto.
    let profiles_n = data["profiles"].as_array().map(Vec::len).unwrap_or(0);
    if profiles_n == 0 {
        data["profiles"] = serde_json::json!([{
            "id": "profile_default",
            "name": "IA estándar",
            "worker_id": "",
            "model_id": "estarus-central",
            "display_name": "IA Central",
        }]);
    }
    // Asientos mínimos: el admin local.
    let seats_n = data["seats"].as_array().map(Vec::len).unwrap_or(0);
    if seats_n == 0 {
        data["seats"] = serde_json::json!([{
            "id": "seat_local_admin",
            "name": "Administrador local",
            "email": "",
            "role": "admin",
            "profile_id": "profile_default",
            "token_limit": 0,
            "tokens_used": 0,
            "expires_at": "",
            "stopped": false,
            "seat_token": plane_token(16),
            "created_at": now_rfc3339(),
            "notes": "",
            "features": ["chat", "leads", "video", "empleo", "usage", "monitor", "agent_tools", "library", "projects"],
        }]);
    }
    // Los workers siempre mode=private.
    if let Some(workers) = data["workers"].as_array_mut() {
        for w in workers.iter_mut() {
            w["mode"] = serde_json::json!("private");
            if !w.get("models").map(|v| v.is_array()).unwrap_or(false) {
                w["models"] = serde_json::json!([]);
            }
        }
    }
}

/// El snapshot del plane (paridad de `centralitaSnapshot`). El host local vive
/// en el proceso: `hosting` refleja si el último arranque quedó en marcha
/// (el JSON lo guarda como `hosting`; el `lms`/`llama` reales se detectan con
/// su propio probe).
fn plane_snapshot_impl(admin_view: bool) -> serde_json::Value {
    let path = plane_store_path();
    let mut data = read_plane(&path);
    let seeded = !path.exists();
    if seeded || !data.get("seats").map(|v| v.is_array()).unwrap_or(false) {
        plane_ensure_defaults(&mut data);
        let _ = write_plane(&path, &data);
    }
    let listen = data["listen_addr"]
        .as_str()
        .unwrap_or(DEFAULT_CENTRALITA_LISTEN)
        .to_string();
    let public_host = if let Some(rest) = listen.strip_prefix("0.0.0.0:") {
        format!("TU_IP_LAN:{rest}")
    } else if let Some(rest) = listen.strip_prefix("[::]:") {
        format!("TU_IP_LAN:{rest}")
    } else if let Some(rest) = listen.strip_prefix(':') {
        format!("TU_IP_LAN:{rest}")
    } else {
        listen.clone()
    };
    let public = format!("http://{public_host}/v1");
    let hosting = data["hosting"].as_bool().unwrap_or(false);
    let global_stop = data["global_stop"].as_bool().unwrap_or(false);
    let mut message = if global_stop {
        "STOP GLOBAL activo: ninguna inferencia se atiende.".to_string()
    } else if hosting {
        format!("Centralita en marcha en {public}")
    } else {
        "Consola lista. Arranca el servidor local para que los clientes se conecten.".to_string()
    };
    if message.is_empty() {
        message = "Consola lista.".to_string();
    }
    let mut workers: Vec<serde_json::Value> = data
        .get("workers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut worker_online = 0;
    for w in workers.iter_mut() {
        let key_present = w
            .get("api_key")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        w["has_api_key"] = serde_json::json!(key_present);
        w["api_key"] = serde_json::json!(""); // nunca viajan secretos a la UI
        if key_present
            && w.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false)
            && w.get("online").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            worker_online += 1;
        }
        if !admin_view {
            w["base_url"] = serde_json::json!("");
        }
    }
    let mut seats: Vec<serde_json::Value> = data
        .get("seats")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let profiles: Vec<serde_json::Value> = data
        .get("profiles")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let admin_token = if admin_view {
        data["admin_token"].as_str().unwrap_or("").to_string()
    } else {
        String::new()
    };
    if !admin_view {
        for s in seats.iter_mut() {
            s["seat_token"] = serde_json::json!("");
            s["notes"] = serde_json::json!("");
        }
    }
    serde_json::json!({
        "hosting": hosting,
        "listen_addr": listen,
        "public_url": public,
        "global_stop": global_stop,
        "admin_token": admin_token,
        "seats": seats,
        "workers": workers,
        "profiles": profiles,
        "message": message,
        "seat_count": data.get("seats").and_then(|v| v.as_array()).map(Vec::len).unwrap_or(0),
        "worker_online": worker_online,
    })
}

/// Guarda la config de la Centralita en el store local (la ruta corta del
/// plane: sin probe HTTP, como el `SetCentralitaConfig` del host).
fn plane_set_centralita_local(base: &str, key: &str, model: &str, name: &str) {
    let store = local_ai_store();
    let _ = store.set_server_url(base);
    if !key.trim().is_empty() {
        let _ = store.set_api_key(key);
    }
    let _ = store.set_provider(AI_PROVIDER_CENTRALITA);
    if !model.trim().is_empty() {
        let _ = store.set_active_model(model);
        let _ = store.set_centralita_model(model);
    }
    let _ = name;
}

/// `GetCentralitaPlane`: el panel de la consola. Admin = vista completa; el
/// asiento con el feature `centralita` ve la misma sin secretos.
#[tauri::command]
pub fn get_centralita_plane() -> Result<serde_json::Value, String> {
    let acc = account_store();
    let admin_view = acc.is_admin();
    if !admin_view && !acc.has_feature(FEATURE_CENTRALITA) {
        return Err(format!(
            "el módulo «{FEATURE_CENTRALITA}» no está activado para este asiento; pídeselo a tu administrador de Estarus Control"
        ));
    }
    Ok(plane_snapshot_impl(admin_view))
}

fn require_plane_admin() -> Result<(), String> {
    if account_store().is_admin() {
        Ok(())
    } else {
        Err("la consola Centralita solo está disponible para administradores".to_string())
    }
}

/// `StartCentralitaHost`: marca el host en marcha y apunta el cliente a él.
#[tauri::command]
pub fn start_centralita_host() -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    data["hosting"] = serde_json::json!(true);
    write_plane(&path, &data)?;
    let addr = data["listen_addr"]
        .as_str()
        .unwrap_or(DEFAULT_CENTRALITA_LISTEN)
        .to_string();
    let (model, name, token) = {
        let seats = data["seats"].as_array().cloned().unwrap_or_default();
        let profiles = data["profiles"].as_array().cloned().unwrap_or_default();
        let seat = seats
            .iter()
            .find(|s| s["role"].as_str() == Some("admin"))
            .or_else(|| seats.first());
        let profile_id = seat.and_then(|s| s["profile_id"].as_str()).unwrap_or("");
        let profile = profiles
            .iter()
            .find(|p| p["id"].as_str() == Some(profile_id));
        let mut model = "estarus-central".to_string();
        let mut name = "IA Central".to_string();
        if let Some(p) = profile {
            if let Some(m) = p["model_id"].as_str() {
                if !m.trim().is_empty() {
                    model = m.trim().to_string();
                }
            }
            let dn = p["display_name"].as_str().unwrap_or("").trim();
            let nm = p["name"].as_str().unwrap_or("").trim();
            if !dn.is_empty() {
                name = dn.to_string();
            } else if !nm.is_empty() {
                name = nm.to_string();
            }
        }
        let token = seat
            .and_then(|s| s["seat_token"].as_str())
            .unwrap_or("")
            .to_string();
        (model, name, token)
    };
    plane_set_centralita_local(&format!("http://{addr}/v1"), &token, &model, &name);
    Ok(plane_snapshot_impl(true))
}

/// `StopCentralitaHost`: apaga el host del plano.
#[tauri::command]
pub fn stop_centralita_host() -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    data["hosting"] = serde_json::json!(false);
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `SetCentralitaGlobalStop`: el stop global de la consola.
#[tauri::command]
pub fn set_centralita_global_stop(stopped: bool) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    data["global_stop"] = serde_json::json!(stopped);
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `SetCentralitaListenAddr`: cambia el puerto (detenida la consola).
#[tauri::command]
pub fn set_centralita_listen_addr(addr: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    if data["hosting"].as_bool().unwrap_or(false) {
        return Err("para el host antes de cambiar la dirección de escucha".to_string());
    }
    let addr = if addr.trim().is_empty() {
        DEFAULT_CENTRALITA_LISTEN.to_string()
    } else {
        addr.trim().to_string()
    };
    data["listen_addr"] = serde_json::json!(addr);
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `UpsertCentralitaSeat`: crea o actualiza un asiento (paridad del Go).
#[tauri::command]
pub fn upsert_centralita_seat(seat: serde_json::Value) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let mut seat = seat;
    let name = seat["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return Err("el asiento necesita un nombre".to_string());
    }
    seat["name"] = serde_json::json!(name);
    if let Some(e) = seat.get("email") {
        seat["email"] = serde_json::json!(e.as_str().unwrap_or("").trim());
    }
    let role = if seat["role"]
        .as_str()
        .unwrap_or("")
        .eq_ignore_ascii_case("admin")
    {
        "admin"
    } else {
        "user"
    };
    seat["role"] = serde_json::json!(role);
    for key in ["profile_id", "notes", "expires_at"] {
        if let Some(v) = seat.get(key) {
            seat[key] = serde_json::json!(v.as_str().unwrap_or("").trim());
        }
    }
    if let Some(limit) = seat.get("token_limit").and_then(|v| v.as_i64()) {
        seat["token_limit"] = serde_json::json!(limit.max(0));
    }
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    // El ID del primer perfil, resuelto antes del préstamo mutable de `seats`.
    let primer_perfil = data["profiles"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|p| p["id"].as_str())
        .map(|s| s.to_string());
    let seats = data["seats"].as_array_mut().ok_or("seats no es lista")?;
    let id = seat["id"].as_str().unwrap_or("").trim().to_string();
    if id.is_empty() {
        seat["id"] = serde_json::json!(format!("seat_{}", plane_token(6)));
        seat["created_at"] = serde_json::json!(now_rfc3339());
        seat["seat_token"] = serde_json::json!(plane_token(16));
        if seat["profile_id"].as_str().unwrap_or("").is_empty() {
            if let Some(first) = primer_perfil {
                seat["profile_id"] = serde_json::json!(first);
            }
        }
        seats.push(seat);
    } else {
        let idx = seats
            .iter()
            .position(|s| s["id"].as_str() == Some(id.as_str()));
        match idx {
            Some(i) => {
                let prev = &seats[i];
                if seat["seat_token"].as_str().unwrap_or("").is_empty() {
                    seat["seat_token"] = prev["seat_token"].clone();
                }
                if seat["created_at"].as_str().unwrap_or("").is_empty() {
                    seat["created_at"] = prev["created_at"].clone();
                }
                let used = seat
                    .get("tokens_used")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let prev_used = prev
                    .get("tokens_used")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                if used == 0
                    && prev_used > 0
                    && seat.get("token_limit").and_then(|v| v.as_i64())
                        == prev.get("token_limit").and_then(|v| v.as_i64())
                {
                    seat["tokens_used"] = serde_json::json!(prev_used);
                }
                seats[i] = seat;
            }
            None => {
                if seat["seat_token"].as_str().unwrap_or("").is_empty() {
                    seat["seat_token"] = serde_json::json!(plane_token(16));
                }
                if seat["created_at"].as_str().unwrap_or("").is_empty() {
                    seat["created_at"] = serde_json::json!(now_rfc3339());
                }
                seats.push(seat);
            }
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `DeleteCentralitaSeat`: quita un asiento.
#[tauri::command]
pub fn delete_centralita_seat(seat_id: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let id = seat_id.trim().to_string();
    if let Some(seats) = data["seats"].as_array_mut() {
        seats.retain(|s| s["id"].as_str() != Some(id.as_str()));
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `ResetCentralitaSeatTokens`: pone a 0 el consumo del asiento.
#[tauri::command]
pub fn reset_centralita_seat_tokens(seat_id: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let id = seat_id.trim().to_string();
    if let Some(seats) = data["seats"].as_array_mut() {
        if let Some(s) = seats
            .iter_mut()
            .find(|s| s["id"].as_str() == Some(id.as_str()))
        {
            s["tokens_used"] = serde_json::json!(0);
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `RotateCentralitaSeatToken`: nuevo token para el asiento.
#[tauri::command]
pub fn rotate_centralita_seat_token(seat_id: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let id = seat_id.trim().to_string();
    if let Some(seats) = data["seats"].as_array_mut() {
        if let Some(s) = seats
            .iter_mut()
            .find(|s| s["id"].as_str() == Some(id.as_str()))
        {
            s["seat_token"] = serde_json::json!(plane_token(16));
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `UpsertCentralitaWorker`: crea o actualiza un worker (paridad del Go).
#[tauri::command]
pub fn upsert_centralita_worker(worker: serde_json::Value) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let mut worker = worker;
    let name = worker["name"].as_str().unwrap_or("").trim().to_string();
    let base = worker["base_url"]
        .as_str()
        .unwrap_or("")
        .trim()
        .trim_end_matches('/')
        .to_string();
    if name.is_empty() || base.is_empty() {
        return Err("el worker necesita nombre y URL base OpenAI-compatible".to_string());
    }
    worker["name"] = serde_json::json!(name);
    worker["base_url"] = serde_json::json!(base);
    worker["mode"] = serde_json::json!("private");
    for key in ["model_id", "display_name", "note", "desired_model"] {
        if let Some(v) = worker.get(key) {
            worker[key] = serde_json::json!(v.as_str().unwrap_or("").trim());
        }
    }
    if worker["model_id"].as_str().unwrap_or("").is_empty() {
        worker["model_id"] = serde_json::json!("estarus-central");
    }
    if worker["display_name"].as_str().unwrap_or("").is_empty() {
        worker["display_name"] = worker["name"].clone();
    }
    if !worker.get("models").map(|v| v.is_array()).unwrap_or(false) {
        worker["models"] = serde_json::json!([]);
    }
    let incoming_key = worker["api_key"].as_str().unwrap_or("").trim().to_string();
    worker["api_key"] = serde_json::json!("");
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let workers = data["workers"]
        .as_array_mut()
        .ok_or("workers no es lista")?;
    let id = worker["id"].as_str().unwrap_or("").trim().to_string();
    if id.is_empty() {
        worker["id"] = serde_json::json!(format!("worker_{}", plane_token(5)));
        worker["enabled"] = serde_json::json!(true);
        if !incoming_key.is_empty() && incoming_key != "__clear__" {
            worker["api_key"] = serde_json::json!(incoming_key);
        }
        workers.push(worker);
    } else {
        let idx = workers
            .iter()
            .position(|w| w["id"].as_str() == Some(id.as_str()));
        match idx {
            Some(i) => {
                let prev = &workers[i];
                worker["online"] = prev["online"].clone();
                worker["last_seen"] = prev["last_seen"].clone();
                worker["worker_version"] = prev["worker_version"].clone();
                worker["worker_update"] = prev["worker_update"].clone();
                if worker["models"].as_array().map(Vec::len).unwrap_or(0) == 0 {
                    if let Some(m) = prev.get("models") {
                        worker["models"] = m.clone();
                    }
                }
                if worker["desired_model"].as_str().unwrap_or("").is_empty() {
                    worker["desired_model"] = prev["desired_model"].clone();
                }
                worker["api_key"] = if incoming_key == "__clear__" {
                    serde_json::json!("")
                } else if !incoming_key.is_empty() {
                    serde_json::json!(incoming_key)
                } else {
                    prev["api_key"].clone() // la UI manda vacío: se conserva
                };
                workers[i] = worker;
            }
            None => {
                worker["enabled"] = serde_json::json!(true);
                if !incoming_key.is_empty() && incoming_key != "__clear__" {
                    worker["api_key"] = serde_json::json!(incoming_key);
                }
                workers.push(worker);
            }
        }
    }
    // El perfil por defecto sigue al primer worker privado sirviendo.
    let first_worker = data["workers"].as_array().and_then(|a| a.first()).cloned();
    if let (Some(w), Some(profiles)) = (first_worker, data["profiles"].as_array_mut()) {
        if let Some(p0) = profiles.first_mut() {
            let serves = w["enabled"].as_bool().unwrap_or(false)
                && w["mode"].as_str().unwrap_or("") == "private";
            if p0["worker_id"].as_str().unwrap_or("").is_empty() && serves {
                p0["worker_id"] = w["id"].clone();
                p0["model_id"] = w["model_id"].clone();
                p0["display_name"] = w["display_name"].clone();
            }
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `DeleteCentralitaWorker`: quita un worker.
#[tauri::command]
pub fn delete_centralita_worker(worker_id: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let id = worker_id.trim().to_string();
    if let Some(workers) = data["workers"].as_array_mut() {
        workers.retain(|w| w["id"].as_str() != Some(id.as_str()));
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `SetCentralitaWorkerDesiredModel`: el modelo que Centralita pide cargar.
#[tauri::command]
pub fn set_centralita_worker_desired_model(
    worker_id: String,
    model_id: String,
) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let worker_id = worker_id.trim().to_string();
    let model_id = model_id.trim().to_string();
    if worker_id.is_empty() || model_id.is_empty() {
        return Err("indica worker y modelo".to_string());
    }
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let found = {
        let workers = data["workers"]
            .as_array_mut()
            .ok_or("workers no es lista")?;
        match workers
            .iter_mut()
            .find(|w| w["id"].as_str() == Some(worker_id.as_str()))
        {
            Some(w) => {
                w["desired_model"] = serde_json::json!(model_id);
                w["model_id"] = serde_json::json!(model_id);
                true
            }
            None => false,
        }
    };
    if !found {
        return Err("worker no encontrado".to_string());
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `ProbeCentralitaWorkers`: sondeo 2º de los workers (`/v1/models`).
#[tauri::command]
pub fn probe_centralita_workers() -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let now = now_rfc3339();
    let mut results = Vec::new();
    if let Some(workers) = data["workers"].as_array() {
        for (i, w) in workers.iter().enumerate() {
            let base = w["base_url"]
                .as_str()
                .unwrap_or("")
                .trim()
                .trim_end_matches('/');
            let mut ok = false;
            if !base.is_empty() {
                let url = if base.to_lowercase().ends_with("/v1") {
                    format!("{base}/models")
                } else {
                    format!("{base}/v1/models")
                };
                ok = ureq::get(&url)
                    .timeout(std::time::Duration::from_secs(3))
                    .call()
                    .map(|r| (200..500).contains(&r.status()))
                    .unwrap_or(false);
            }
            results.push((i, ok));
        }
    }
    if let Some(workers) = data["workers"].as_array_mut() {
        for (i, ok) in results {
            if let Some(w) = workers.get_mut(i) {
                w["online"] = serde_json::json!(ok);
                if ok {
                    w["last_seen"] = serde_json::json!(now);
                }
            }
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `UpsertCentralitaProfile`: crea o actualiza un perfil del plano.
#[tauri::command]
pub fn upsert_centralita_profile(profile: serde_json::Value) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let mut profile = profile;
    let name = profile["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return Err("el perfil necesita un nombre".to_string());
    }
    profile["name"] = serde_json::json!(name);
    for key in ["worker_id", "model_id", "display_name"] {
        if let Some(v) = profile.get(key) {
            profile[key] = serde_json::json!(v.as_str().unwrap_or("").trim());
        }
    }
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let profiles = data["profiles"]
        .as_array_mut()
        .ok_or("profiles no es lista")?;
    let id = profile["id"].as_str().unwrap_or("").trim().to_string();
    if id.is_empty() {
        profile["id"] = serde_json::json!(format!("profile_{}", plane_token(5)));
        profiles.push(profile);
    } else {
        match profiles
            .iter()
            .position(|p| p["id"].as_str() == Some(id.as_str()))
        {
            Some(i) => profiles[i] = profile,
            None => profiles.push(profile),
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

/// `DeleteCentralitaProfile`: quita un perfil (debe quedar al menos uno).
#[tauri::command]
pub fn delete_centralita_profile(profile_id: String) -> Result<serde_json::Value, String> {
    require_plane_admin()?;
    let id = profile_id.trim().to_string();
    if id.is_empty() {
        return Err("indica el perfil".to_string());
    }
    let path = plane_store_path();
    let mut data = read_plane(&path);
    plane_ensure_defaults(&mut data);
    let profiles = data["profiles"]
        .as_array_mut()
        .ok_or("profiles no es lista")?;
    let before = profiles.len();
    profiles.retain(|p| p["id"].as_str() != Some(id.as_str()));
    if profiles.len() == before {
        return Err("perfil no encontrado".to_string());
    }
    if profiles.is_empty() {
        return Err("debe quedar al menos un perfil de IA".to_string());
    }
    let fallback = profiles[0]["id"].clone();
    if let Some(seats) = data["seats"].as_array_mut() {
        for s in seats.iter_mut() {
            if s["profile_id"].as_str() == Some(id.as_str()) {
                s["profile_id"] = fallback.clone();
            }
        }
    }
    write_plane(&path, &data)?;
    Ok(plane_snapshot_impl(true))
}

// -- proyectos git (projects.go) --

fn projects_store() -> estarus::stores::projects::ProjectStore {
    let store = estarus::stores::projects::ProjectStore::new();
    store.start();
    store
}

#[tauri::command]
pub fn get_projects() -> Vec<estarus::stores::projects::Project> {
    projects_store().get_projects()
}

#[tauri::command]
pub fn git_project_pull(project_id: String) -> Result<String, String> {
    ghu::git_project_pull(&projects_store(), &ghu::github_store(), &project_id)
}

#[tauri::command]
pub fn git_project_push(project_id: String, message: String) -> Result<String, String> {
    ghu::git_project_push(
        &projects_store(),
        &ghu::github_store(),
        &project_id,
        &message,
    )
}

#[tauri::command]
pub fn import_github_project(
    repo_url: String,
    target_dir: String,
) -> Result<estarus::stores::projects::Project, String> {
    ghu::import_github_project(
        &projects_store(),
        &ghu::github_store(),
        &repo_url,
        &target_dir,
    )
}

// ---------------------------------------------------------------------------
// F13: el chat — CRUD de sesiones y el turno (`startCoworkTurn` del Go).
// ---------------------------------------------------------------------------

use estarus::stores::cowork::{CoworkSession, CoworkSessionSummary, CoworkStore};

fn cowork_store() -> CoworkStore {
    let store = CoworkStore::new();
    store.start();
    store
}

#[tauri::command]
pub fn get_cowork_state() -> estarus::stores::cowork::CoworkState {
    cowork_store().get_cowork_state()
}

#[tauri::command]
pub fn list_cowork_sessions() -> Vec<CoworkSessionSummary> {
    cowork_store().list_cowork_sessions()
}

#[tauri::command]
pub fn get_cowork_session(session_id: String) -> Result<CoworkSession, String> {
    cowork_store()
        .get_session(&session_id)
        .ok_or_else(|| "La sesión ya no existe.".to_string())
}

#[tauri::command]
pub fn create_cowork_session(title: String, permission: String) -> Result<CoworkSession, String> {
    let mut title = title.trim().to_string();
    if title.is_empty() {
        title = "Nueva conversación".to_string();
    }
    let now = estarus::stores::cowork::cowork_stamp();
    let session = CoworkSession {
        id: estarus::stores::cowork::cowork_id("session"),
        title,
        permission: permission.trim().to_string(),
        mode: "chat".to_string(),
        goal_mode: true,
        created_at: now.clone(),
        updated_at: now,
        ..Default::default()
    };
    cowork_store().insert_session_front(session.clone())?;
    Ok(session)
}

/// `CreateNuevoSession`: agente con las herramientas del lazo nativo.
#[tauri::command]
pub fn create_nuevo_session(title: String) -> Result<CoworkSession, String> {
    let mut title = title.trim().to_string();
    if title.is_empty() {
        title = "Nuevo".to_string();
    }
    let now = estarus::stores::cowork::cowork_stamp();
    let session = CoworkSession {
        id: estarus::stores::cowork::cowork_id("session"),
        title,
        permission: "project".to_string(),
        mode: "agent".to_string(),
        tools: estarus::agent::tools::native_loop_session_tools()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        goal_mode: true,
        created_at: now.clone(),
        updated_at: now,
        ..Default::default()
    };
    cowork_store().insert_session_front(session.clone())?;
    Ok(session)
}

#[tauri::command]
pub fn rename_cowork_session(session_id: String, title: String) -> Result<CoworkSession, String> {
    if session_id.trim().is_empty() {
        return Err("Falta el identificador de sesión.".to_string());
    }
    let mut title = title.trim().replace('\n', " ");
    if title.is_empty() {
        title = "Sin título".to_string();
    }
    let runes: Vec<char> = title.chars().collect();
    if runes.len() > 80 {
        title = runes[..80].iter().collect();
    }
    let store = cowork_store();
    let mut updated = None;
    let found = store.with_session_mut(&session_id, &mut |s| {
        s.title = title.clone();
        // Renombrado a mano: el auto-título con contexto no lo pisa nunca.
        s.title_manual = true;
        s.updated_at = estarus::stores::cowork::cowork_stamp();
        updated = Some(s.clone());
    });
    if !found {
        return Err("La sesión ya no existe.".to_string());
    }
    Ok(updated.unwrap_or_default())
}

#[tauri::command]
pub fn archive_cowork_session(session_id: String) -> Result<(), String> {
    if session_id.trim().is_empty() {
        return Ok(());
    }
    let store = cowork_store();
    let mut ok = false;
    let found = store.with_session_mut(&session_id, &mut |s| {
        if s.archived_at.is_empty() {
            s.archived_at = estarus::stores::cowork::cowork_stamp();
            s.updated_at = s.archived_at.clone();
        }
        ok = true;
    });
    if !found {
        return Err("La sesión ya no existe.".to_string());
    }
    let _ = ok;
    Ok(())
}

#[tauri::command]
pub fn restore_cowork_session(session_id: String) -> Result<(), String> {
    if session_id.trim().is_empty() {
        return Ok(());
    }
    let store = cowork_store();
    let found = store.with_session_mut(&session_id, &mut |s| {
        if !s.archived_at.is_empty() {
            s.archived_at.clear();
            s.updated_at = estarus::stores::cowork::cowork_stamp();
        }
    });
    if !found {
        return Err("La sesión ya no existe.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn list_archived_cowork_sessions() -> Vec<CoworkSessionSummary> {
    cowork_store()
        .sessions_snapshot()
        .iter()
        .filter(|s| !s.messages.is_empty() && !s.archived_at.is_empty())
        .map(|s| CoworkSessionSummary {
            id: s.id.clone(),
            title: s.title.clone(),
            permission: s.permission.clone(),
            mode: s.mode.clone(),
            message_count: s.messages.len(),
            created_at: s.created_at.clone(),
            updated_at: s.updated_at.clone(),
        })
        .collect()
}

#[tauri::command]
pub fn delete_cowork_session_permanently(session_id: String) -> Result<(), String> {
    if session_id.trim().is_empty() {
        return Ok(());
    }
    let store = cowork_store();
    let removed = store.remove_session(&session_id)?;
    if removed {
        store.write_json_snapshot();
        estarus::stores::projects::ProjectStore::new().clear_project_session_links(&session_id);
    }
    Ok(())
}

#[tauri::command]
pub fn prune_empty_cowork_sessions() -> Result<(), String> {
    let store = cowork_store();
    let removed = store.prune_empty_sessions()?;
    if !removed.is_empty() {
        store.write_json_snapshot();
        for id in removed {
            estarus::stores::projects::ProjectStore::new().clear_project_session_links(&id);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn set_cowork_session_tools(
    session_id: String,
    tools: Vec<String>,
) -> Result<CoworkSession, String> {
    let tools = estarus::agent::tools::normalize_tool_list(&tools);
    let store = cowork_store();
    let mut updated = None;
    let found = store.with_session_mut(&session_id, &mut |s| {
        s.tools = tools.clone();
        s.updated_at = estarus::stores::cowork::cowork_stamp();
        updated = Some(s.clone());
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(updated.unwrap_or_default())
}

#[tauri::command]
pub fn set_cowork_session_mode(session_id: String, mode: String) -> Result<CoworkSession, String> {
    let store = cowork_store();
    let mut updated = None;
    let found = store.with_session_mut(&session_id, &mut |s| {
        s.mode = mode.trim().to_string();
        s.updated_at = estarus::stores::cowork::cowork_stamp();
        updated = Some(s.clone());
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(updated.unwrap_or_default())
}

#[tauri::command]
pub fn set_cowork_session_permission(
    session_id: String,
    permission: String,
) -> Result<CoworkSession, String> {
    let store = cowork_store();
    let mut updated = None;
    let found = store.with_session_mut(&session_id, &mut |s| {
        s.permission = permission.trim().to_string();
        s.updated_at = estarus::stores::cowork::cowork_stamp();
        updated = Some(s.clone());
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(updated.unwrap_or_default())
}

#[tauri::command]
pub fn set_cowork_session_goal_mode(
    session_id: String,
    enabled: bool,
) -> Result<CoworkSession, String> {
    let store = cowork_store();
    let mut updated = None;
    let found = store.with_session_mut(&session_id, &mut |s| {
        s.goal_mode = enabled;
        if !enabled {
            s.goal_text.clear();
        }
        s.updated_at = estarus::stores::cowork::cowork_stamp();
        updated = Some(s.clone());
    });
    if !found {
        return Err("la sesión ya no existe".to_string());
    }
    Ok(updated.unwrap_or_default())
}

/// `SendCoworkMessage` → `startCoworkTurn`: persiste el mensaje, corre el
/// turno (lazo en Taller, chat pelado en Chat) y cierra con
/// `cowork:turn-done`. Síncrono a propósito: la UI suelta la espera cuando la
/// generación se acaba (IsCoworkGenerating) y con el evento.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn send_cowork_message(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    session_id: String,
    prompt: String,
    permission: String,
) -> Result<CoworkSession, String> {
    let snapshot = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let local = local_ai_store();
    let active_model = if snapshot.active_model.trim().is_empty() {
        local.resolve_active_chat_model()
    } else {
        snapshot.active_model.clone()
    };
    let _generation = GenGuard::new();
    estarus::agent::cowork_turn::start_cowork_turn(
        &snapshot.server_url,
        &snapshot.auth,
        &snapshot.provider_key,
        snapshot.reasoning_enabled,
        600_000,
        snapshot.ctx_window,
        &active_model,
        &snapshot.workspace_root,
        snapshot.sandbox_enabled,
        &session_id,
        &prompt,
        &permission,
        true,
    )
}

/// `ResumeCanceledCoworkTurn`: el mensaje «Continúa» del Go.
#[tauri::command]
pub fn resume_canceled_cowork_turn(
    state: tauri::State<'_, std::sync::Mutex<AppState>>,
    session_id: String,
) -> Result<CoworkSession, String> {
    send_cowork_message(
        state,
        session_id,
        estarus::agent::cowork_turn::CONTINUE_CANCELED_PROMPT.to_string(),
        String::new(),
    )
}

/// `ReadSessionBitacora` (ChatLogsView).
#[tauri::command]
pub fn read_session_bitacora(session_id: String) -> String {
    let dir = estarus::stores::data_dir().to_string_lossy().to_string();
    let path = estarus::stores::session_bitacora::bitacora_path(&dir, &session_id);
    std::fs::read_to_string(path).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// F14: las vistas — monitor, uso, plugins, biblioteca (knowledge),
// automatizaciones, empleo y las superficies honestas de los subsistemas con
// backend propio (leads/video/motor local/Centralita plane).
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_usage_stats() -> serde_json::Value {
    let mut store =
        estarus::infra::usage::UsageStore::new(estarus::stores::data_dir().join("usage.json"));
    store.start();
    let stats = store.stats();
    serde_json::to_value(&stats).unwrap_or_else(|_| serde_json::json!({}))
}

/// `GetSystemResources` (MonitorView): RAM + GPU (nvidia-smi) + estado del motor.
#[tauri::command]
pub fn get_system_resources() -> serde_json::Value {
    let tel = estarus::infra::telemetry::snapshot();
    let local = local_ai_store();
    let model = local.active_model_key();
    let model_size = if model.trim().is_empty() {
        0
    } else {
        std::fs::metadata(model.trim())
            .map(|m| m.len() as i64)
            .unwrap_or(0)
    };
    serde_json::json!({
        "ram_total_mib": tel.ram_total_mib,
        "ram_free_mib": tel.ram_free_mib,
        "ram_used_mib": tel.ram_used_mib,
        "gpu_name": tel.gpu_name,
        "vram_total_mib": tel.vram_total_mib,
        "vram_used_mib": tel.vram_used_mib,
        "gpu_utilization": tel.gpu_utilization,
        "temperature_c": tel.temperature_c,
        "estarus_running": false,
        "lmstudio_running": local.active_provider_key() == estarus::stores::local_ai::AI_PROVIDER_LM_STUDIO,
        "active_model": model,
        "active_provider": local.active_provider_key(),
        "chat_healthy": local.local_chat_ready(),
        "server_url": local.active_chat_server_url(),
        "hub_context": local.hub_context(),
        "hub_gpu_layers": local.hub_gpu_layers(),
        "hub_auto_gpu": local.hub_auto_gpu(),
        "hub_manual_gpu_layers": 0,
        "model_size_bytes": model_size,
        "runtime_kind": "cpu",
        "fit_hint": "",
        "message": tel.message,
    })
}

#[tauri::command]
pub fn stop_lab_latency() {}

#[tauri::command]
pub fn stop_lab_spark_dash() {}

// -- plugins --

fn plugins_store() -> estarus::stores::plugins::PluginsStore {
    let store = estarus::stores::plugins::PluginsStore::new();
    store.start();
    store
}

#[tauri::command]
pub fn list_plugins() -> Vec<estarus::stores::plugins::PluginInfo> {
    plugins_store().list()
}

#[tauri::command]
pub fn set_plugin_enabled(name: String, enabled: bool) -> Result<(), String> {
    plugins_store().set_enabled(&name, enabled)
}

#[tauri::command]
pub fn install_plugin(name: String) -> Result<estarus::stores::plugins::PluginInfo, String> {
    plugins_store().install_plugin(&name)
}

#[tauri::command]
pub fn install_plugin_url(
    url: String,
    sha256: String,
) -> Result<estarus::stores::plugins::PluginInfo, String> {
    plugins_store().install_plugin_url(&url, &sha256)
}

#[tauri::command]
pub fn remove_plugin(name: String) -> Result<(), String> {
    plugins_store().remove_plugin(&name)
}

#[tauri::command]
pub fn list_marketplaces() -> Vec<estarus::stores::plugins::MarketplaceInfo> {
    plugins_store().list_marketplaces()
}

#[tauri::command]
pub fn add_marketplace(
    name: String,
    url: String,
) -> Result<Vec<estarus::stores::plugins::MarketplacePlugin>, String> {
    plugins_store().add_marketplace(&name, &url)
}

#[tauri::command]
pub fn remove_marketplace(url: String) -> Result<(), String> {
    plugins_store().remove_marketplace(&url)
}

#[tauri::command]
pub fn refresh_marketplace(
    name: String,
    url: String,
) -> Result<Vec<estarus::stores::plugins::MarketplacePlugin>, String> {
    plugins_store().refresh_marketplace(&name, &url)
}

#[tauri::command]
pub fn list_marketplace_plugins(url: String) -> Vec<estarus::stores::plugins::MarketplacePlugin> {
    plugins_store().list_marketplace_plugins(&url)
}

#[tauri::command]
pub fn list_plugin_tools() -> Vec<estarus::stores::plugins::PluginToolInfo> {
    plugins_store().plugin_tool_view()
}

// -- biblioteca (knowledge) --

fn knowledge_store() -> estarus::stores::knowledge::KnowledgeStore {
    let store = estarus::stores::knowledge::KnowledgeStore::new();
    store.start();
    store
}

#[tauri::command]
pub fn get_knowledge_graph() -> Result<serde_json::Value, String> {
    let graph = estarus::stores::knowledge::get_knowledge_graph(&knowledge_store())?;
    serde_json::to_value(&graph).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn select_knowledge_vault(path: String) -> Result<serde_json::Value, String> {
    let graph = estarus::stores::knowledge::select_knowledge_vault(&knowledge_store(), &path)?;
    serde_json::to_value(&graph).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn read_knowledge_note(path: String) -> Result<serde_json::Value, String> {
    let doc = estarus::stores::knowledge::read_knowledge_note(&knowledge_store(), &path)?;
    serde_json::to_value(&doc).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_knowledge_note(path: String, content: String) -> Result<(), String> {
    estarus::stores::knowledge::save_knowledge_note(&knowledge_store(), &path, &content)
}

#[tauri::command]
pub fn create_knowledge_note(
    title: String,
    folder: String,
    kind: String,
    content: String,
) -> Result<serde_json::Value, String> {
    let doc = estarus::stores::knowledge::create_knowledge_note(
        &knowledge_store(),
        &estarus::stores::knowledge::CreateNoteRequest {
            title,
            folder,
            kind,
            content,
        },
    )?;
    serde_json::to_value(&doc).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn rename_knowledge_note(path: String, new_title: String) -> Result<serde_json::Value, String> {
    let doc =
        estarus::stores::knowledge::rename_knowledge_note(&knowledge_store(), &path, &new_title)?;
    serde_json::to_value(&doc).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_knowledge_note(path: String) -> Result<(), String> {
    estarus::stores::knowledge::delete_knowledge_note(&knowledge_store(), &path)
}

#[tauri::command]
pub fn link_knowledge_mention(path: String, target_title: String) -> Result<(), String> {
    estarus::stores::knowledge::link_knowledge_mention(&knowledge_store(), &path, &target_title)
}

#[tauri::command]
pub fn open_knowledge_in_obsidian(path: String) -> Result<String, String> {
    estarus::stores::knowledge::open_knowledge_in_obsidian(&knowledge_store(), &path)
}

/// `SetClipboardText` (nota de la UI): via `clip.exe` del sistema.
#[tauri::command]
pub fn set_clipboard_text(text: String) -> Result<(), String> {
    use std::io::Write;
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "clip"]).stdin(std::process::Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

// -- automatizaciones --

fn automations_store() -> std::sync::Mutex<estarus::infra::automations::AutomationStore> {
    std::sync::Mutex::new(estarus::infra::automations::AutomationStore::new(
        estarus::infra::automations::default_data_path(),
    ))
}

#[tauri::command]
pub fn get_automations() -> Vec<estarus::infra::automations::Automation> {
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    guard.items.clone()
}

#[tauri::command]
pub fn set_automation_enabled(
    id: String,
    enabled: bool,
) -> Result<Vec<estarus::infra::automations::Automation>, String> {
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    let mut found = false;
    for item in &mut guard.items {
        if item.id == id {
            item.enabled = enabled;
            found = true;
        }
    }
    if found {
        let mut recalc = guard.items.clone();
        for item in &mut recalc {
            guard.compute_next_run_locked(item);
        }
        guard.items = recalc;
    }
    if !found {
        return Err("automatización no encontrada".to_string());
    }
    guard.save_locked().map_err(|e| e.to_string())?;
    Ok(guard.items.clone())
}

#[tauri::command]
pub fn create_automation(
    request: estarus::infra::automations::AutomationRequest,
) -> Result<Vec<estarus::infra::automations::Automation>, String> {
    estarus::infra::automations::validate_automation_request(&request, false)?;
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    let new_item = estarus::infra::automations::Automation::from_request(&request);
    guard.items.push(new_item);
    let items = guard.items.clone();
    guard.save_locked().map_err(|e| e.to_string())?;
    Ok(items)
}

#[tauri::command]
pub fn update_automation(
    id: String,
    request: estarus::infra::automations::AutomationRequest,
) -> Result<Vec<estarus::infra::automations::Automation>, String> {
    estarus::infra::automations::validate_automation_request(&request, true)?;
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    let mut replaced = false;
    for item in &mut guard.items {
        if item.id == id {
            item.apply_request(&request);
            replaced = true;
        }
    }
    if replaced {
        let mut recalc = guard.items.clone();
        for item in &mut recalc {
            guard.compute_next_run_locked(item);
        }
        guard.items = recalc;
    }
    if !replaced {
        return Err("automatización no encontrada".to_string());
    }
    guard.save_locked().map_err(|e| e.to_string())?;
    Ok(guard.items.clone())
}

#[tauri::command]
pub fn delete_automation(
    id: String,
) -> Result<Vec<estarus::infra::automations::Automation>, String> {
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    guard.items.retain(|item| item.id != id);
    guard.save_locked().map_err(|e| e.to_string())?;
    Ok(guard.items.clone())
}

/// `RunAutomation`: el disparo manual. El bot va headless al proveedor activo;
/// las acciones locales ejecutan su acción.
#[tauri::command]
pub fn run_automation(
    app: tauri::AppHandle,
    id: String,
) -> Result<estarus::infra::automations::Automation, String> {
    let store = automations_store();
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.start();
    let Some(item) = guard.items.iter().find(|it| it.id == id) else {
        return Err("automatización no encontrada".to_string());
    };
    let item = item.clone();
    let (message, run_err) = match item.kind.as_str() {
        "bot" => {
            let local = local_ai_store();
            let model = if item.model.trim().is_empty() {
                local.resolve_active_chat_model()
            } else {
                item.model.clone()
            };
            let ctx = estarus::agent::TurnContext::with_identity(
                &format!("automation-{}", item.id),
                "run",
            );
            let mut provider = estarus::agent::provider::CompletionsProvider {
                transport: Box::new(estarus::agent::provider::UreqTransport),
                server_url: local
                    .active_chat_server_url()
                    .trim_end_matches('/')
                    .to_string(),
                auth: local.api_key(),
                provider: local.active_provider_key(),
                reasoning_enabled: false,
                round_timeout_ms: 600_000,
            };
            use estarus::agent::provider_adapter::ProviderAdapter;
            let messages = vec![estarus_rules::types_chat::ChatMessage {
                role: "user".to_string(),
                content: item.prompt.clone(),
                ..Default::default()
            }];
            match provider.complete(&ctx, &model, &messages, 0.7, 0) {
                Ok(result) => {
                    let mut message = result.content.trim().to_string();
                    if message.is_empty() {
                        message = result.reasoning.trim().to_string();
                    }
                    if message.is_empty() {
                        message = "Completada sin texto".to_string();
                    }
                    let runes: Vec<char> = message.chars().collect();
                    if runes.len() > 600 {
                        message = format!("{}…", runes[..600].iter().collect::<String>());
                    }
                    (message, None)
                }
                Err(e) => (e.clone(), Some(e)),
            }
        }
        "action" => match item.action.as_str() {
            "updates.check" => {
                // El updater oficial (plugin de Tauri): hay versión distinta
                // a la instalada → avisar; el usuario instala desde la UI.
                use tauri_plugin_updater::UpdaterExt;
                match app.updater() {
                    Ok(updater) => match tauri::async_runtime::block_on(updater.check()) {
                        // None = no hay update publicado distinto al instalado.
                        Ok(Some(update)) => {
                            (format!("Nueva versión {} disponible", update.version), None)
                        }
                        Ok(None) => ("Estarus está actualizado.".to_string(), None),
                        Err(e) => (e.to_string(), Some(e.to_string())),
                    },
                    Err(e) => (e.to_string(), Some(e.to_string())),
                }
            }
            "knowledge.daily-note" => {
                let date = estarus::stores::now_rfc3339()
                    .split('T')
                    .next()
                    .unwrap_or("")
                    .to_string();
                create_knowledge_note(
                    date.clone(),
                    "Diario".to_string(),
                    "diario".to_string(),
                    "## Prioridades\n\n- [ ] \n\n## Notas\n\nCreada automáticamente por Estarus."
                        .to_string(),
                )?;
                (format!("Nota Diario/{date}.md creada"), None)
            }
            other => (
                format!("acción no compatible: {other}"),
                Some("acción no compatible".to_string()),
            ),
        },
        other => (
            format!("tipo de automatización no reconocido: {other}"),
            Some("tipo de automatización no reconocido".to_string()),
        ),
    };
    let status = if run_err.is_some() {
        "error"
    } else {
        "completed"
    };
    let now = estarus::stores::now_rfc3339();
    for existing in &mut guard.items {
        if existing.id != id {
            continue;
        }
        existing.running = false;
        existing.last_run = now.clone();
        existing.run_count += 1;
        existing.last_status = status.to_string();
        existing.last_message = message.clone();
        existing
            .history
            .push(estarus::infra::automations::AutomationRun {
                at: now.clone(),
                trigger: "manual".to_string(),
                status: status.to_string(),
                message: message.clone(),
            });
        let mut recalc = guard.items.clone();
        for item in &mut recalc {
            if item.id == id {
                guard.compute_next_run_locked(item);
            }
        }
        guard.items = recalc;
        let updated = guard
            .items
            .iter()
            .find(|it| it.id == id)
            .cloned()
            .unwrap_or_default();
        guard.save_locked().map_err(|e| e.to_string())?;
        return Ok(updated);
    }
    Err("automatización no encontrada".to_string())
}

// -- empleo --

fn empleo_store() -> estarus::stores::empleo::EmpleoStore {
    let store = estarus::stores::empleo::EmpleoStore::new();
    store.start();
    store
}

#[tauri::command]
pub fn get_empleo_state() -> estarus::stores::empleo::EmpleoState {
    empleo_store().snapshot()
}

#[tauri::command]
pub fn save_empleo_profile(
    profile: estarus::stores::empleo::EmpleoProfile,
) -> Result<estarus::stores::empleo::EmpleoState, String> {
    let store = empleo_store();
    let mut state = store.snapshot();
    let mut skills: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for skill in &profile.skills {
        let skill = skill.trim().to_string();
        if skill.is_empty() || seen.contains(&skill.to_lowercase()) {
            continue;
        }
        seen.insert(skill.to_lowercase());
        skills.push(estarus::stores::empleo::truncate_runes(&skill, 80));
    }
    let now = estarus::stores::now_rfc3339();
    state.profile = estarus::stores::empleo::EmpleoProfile {
        name: estarus::stores::empleo::truncate_runes(profile.name.trim(), 80),
        target_role: estarus::stores::empleo::truncate_runes(profile.target_role.trim(), 120),
        skills,
        cv_summary: estarus::stores::empleo::truncate_runes(profile.cv_summary.trim(), 12_000),
        updated_at: now,
    };
    store.replace(state.clone())?;
    Ok(state)
}

#[tauri::command]
pub fn evaluate_job_listing(
    request: estarus::stores::empleo::EmpleoEvaluateRequest,
) -> Result<serde_json::Value, String> {
    // El bloque 2 del Go: la IA evalúa el anuncio contra el perfil (una vuelta
    // al proveedor activo, headless).
    let store = empleo_store();
    let state = store.snapshot();
    let local = local_ai_store();
    let model = local.resolve_active_chat_model();
    let prompt = format!(
        "Evalúa esta oferta de empleo para este perfil. Responde SOLO un JSON con las claves \"score\" (0-10), \"summary\" (una frase) y \"report\" (análisis breve en español).\n\nPERFIL: {} ({}); habilidades: {}\nCV: {}\n\nOFERTA:\n{}",
        state.profile.name,
        state.profile.target_role,
        state.profile.skills.join(", "),
        state.profile.cv_summary,
        request.listing
    );
    let ctx = estarus::agent::TurnContext::with_identity("empleo", "evaluate");
    let mut provider = estarus::agent::provider::CompletionsProvider {
        transport: Box::new(estarus::agent::provider::UreqTransport),
        server_url: local
            .active_chat_server_url()
            .trim_end_matches('/')
            .to_string(),
        auth: local.api_key(),
        provider: local.active_provider_key(),
        reasoning_enabled: false,
        round_timeout_ms: 600_000,
    };
    use estarus::agent::provider_adapter::ProviderAdapter;
    let messages = vec![estarus_rules::types_chat::ChatMessage {
        role: "user".to_string(),
        content: prompt,
        ..Default::default()
    }];
    let result = provider.complete(&ctx, &model, &messages, 0.3, 0)?;
    let report = result.content.trim().to_string();
    // El JSON puede venir cercado por ```json; lo pelamos.
    let json_body = report
        .strip_prefix("```json")
        .or_else(|| report.strip_prefix("```"))
        .map(|s| s.strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(report.as_str())
        .to_string();
    let parsed: serde_json::Value = serde_json::from_str(&json_body).unwrap_or_else(|_| {
        serde_json::json!({"score": 0.0, "summary": "la IA no devolvió un JSON válido", "report": report})
    });
    let now = estarus::stores::now_rfc3339();
    let application = serde_json::json!({
        "id": format!("empleo-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)),
        "title": "",
        "company": "",
        "url": request.url,
        "score": parsed.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "summary": parsed.get("summary").and_then(|v| v.as_str()).unwrap_or(""),
        "status": estarus::stores::empleo::normalize_status(&request.status),
        "report": parsed.get("report").and_then(|v| v.as_str()).unwrap_or(""),
        "created_at": now.clone(),
        "updated_at": now,
    });
    let mut state = store.snapshot();
    let app: estarus::stores::empleo::EmpleoApplication =
        serde_json::from_value(application.clone()).map_err(|e| e.to_string())?;
    state.applications.insert(0, app);
    store.replace(state.clone())?;
    serde_json::to_value(&application).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_empleo_application_status(
    id: String,
    status: String,
) -> Result<estarus::stores::empleo::EmpleoState, String> {
    if id.trim().is_empty() {
        return Err("falta el id de la candidatura".to_string());
    }
    let store = empleo_store();
    let mut state = store.snapshot();
    let status = estarus::stores::empleo::normalize_status(&status);
    let mut found = false;
    for app in &mut state.applications {
        if app.id == id {
            app.status = status.clone();
            app.updated_at = estarus::stores::now_rfc3339();
            found = true;
        }
    }
    if !found {
        return Err("candidatura no encontrada".to_string());
    }
    store.replace(state.clone())?;
    Ok(state)
}

#[tauri::command]
pub fn delete_empleo_application(
    id: String,
) -> Result<estarus::stores::empleo::EmpleoState, String> {
    let store = empleo_store();
    let mut state = store.snapshot();
    state.applications.retain(|app| app.id != id);
    store.replace(state.clone())?;
    Ok(state)
}

// -- superficies honestas de los subsistemas con backend propio --

/// `GetLeadEngineStatus`: el worker de leads llega con su fase.
#[tauri::command]
pub fn get_lead_engine_status() -> serde_json::Value {
    serde_json::json!({
        "available": false,
        "running": false,
        "message": "El motor de leads llega con su fase del port (worker propio).",
    })
}

#[tauri::command]
pub fn get_lead_jobs() -> Vec<serde_json::Value> {
    Vec::new()
}
