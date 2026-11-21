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

/// El gestor de updates (canal + última comprobación), compartido.
static UPDATE_MANAGER: OnceLock<estarus::infra::updates::UpdateManager> = OnceLock::new();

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

fn updates_manager() -> &'static estarus::infra::updates::UpdateManager {
    UPDATE_MANAGER
        .get_or_init(|| estarus::infra::updates::UpdateManager::new(estarus::stores::data_dir()))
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
use estarus::infra::updates::{
    base_status, compare_versions, detect_distribution, download_installer, fetch_manifest,
    verify_sha256, UpdateStatus,
};
use estarus::stores::local_ai::{LocalAIStore, AI_PROVIDER_CENTRALITA, AI_PROVIDER_LM_STUDIO};
use estarus::stores::model_config::{
    active_model_config_entry, get_active_model_config, resolve_core_profile, ModelConfigStore,
};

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

/// `SyncSparkAccount` (alias de GetSparkAccountStatus): el estado del asiento
/// Centralita/Spark. El sondeo HTTP /v1/account llega con el cliente Spark;
/// de momento el snapshot local con el endpoint activo.
#[tauri::command]
pub fn sync_spark_account() -> serde_json::Value {
    let store = local_ai_store();
    let configured = !store.server_url().trim().is_empty();
    let base_url = store.active_chat_server_url();
    let has_key = !store.api_key().trim().is_empty();
    serde_json::json!({
        "id": "",
        "name": "",
        "email": "",
        "models": [],
        "model": store.resolve_active_chat_model(),
        "display_name": "",
        "message": if configured { "" } else { "Sin endpoint Centralita/Spark configurado." },
        "quota_exceeded": false,
        "healthy": false,
        "has_api_key": has_key,
        "base_url": base_url,
    })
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

// -- updates (pure_bridge.go): comprobar, descargar, cancelar, reiniciar --

#[tauri::command]
pub fn get_update_status() -> UpdateStatus {
    let mgr = updates_manager();
    let url = mgr.channel_url();
    let configured = !url.is_empty();
    let mut status = base_status(configured, estarus::APP_VERSION, &url);
    let (installed, distribution) = detect_distribution();
    status.installed = installed;
    status.distribution = distribution;
    if let Some(manifest) = mgr.latest() {
        status.latest_version = manifest.version.clone();
        // v0.1.88: «disponible» es «no es esta», no «es mayor».
        status.available = compare_versions(&manifest.version, estarus::APP_VERSION) != 0;
        status.notes = manifest.notes.clone();
        status.message = match compare_versions(&manifest.version, estarus::APP_VERSION) {
            cmp if cmp > 0 => "Hay una versión nueva preparada para instalar.",
            cmp if cmp < 0 => "Hay otra versión en este canal distinta a la instalada.",
            _ => "Estarus está actualizado.",
        }
        .to_string();
    }
    status
}

#[tauri::command]
pub fn check_for_updates() -> Result<UpdateStatus, String> {
    let mgr = updates_manager();
    let cfg = mgr.load_channel();
    if cfg.manifest_url.trim().is_empty() {
        let mut status = base_status(false, estarus::APP_VERSION, &cfg.manifest_url);
        let (installed, distribution) = detect_distribution();
        status.installed = installed;
        status.distribution = distribution;
        return Ok(status);
    }
    let manifest = fetch_manifest(&cfg)?;
    mgr.set_latest(&manifest);
    Ok(get_update_status())
}

#[tauri::command]
pub fn download_and_install_update(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Emitter;
    let mgr = updates_manager();
    let Some(manifest) = mgr.latest() else {
        return Err("no hay ninguna actualización disponible".to_string());
    };
    // v0.1.88: la puerta es «distinta», no «mayor» (poder bajar de canal).
    if compare_versions(&manifest.version, estarus::APP_VERSION) == 0 {
        return Err("no hay ninguna actualización disponible".to_string());
    }
    let dir = estarus::stores::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join("Estarus-Setup.exe");
    // R71: la descarga va atada a una ranura cancelable.
    let (handle, _finish) = mgr.start_download_ctx();
    let _ = app.emit(
        "app:update",
        serde_json::json!({"stage": "download", "percent": 0}),
    );
    let token = mgr.load_channel().token;
    let cancelled = handle.clone();
    let app_progress = app.clone();
    let mut progress = |percent: i64| {
        if cancelled.is_cancelled() {
            return;
        }
        let _ = app_progress.emit(
            "app:update",
            serde_json::json!({"stage": "download", "percent": percent}),
        );
    };
    if let Err(e) = download_installer(
        &manifest.installer_url,
        &target,
        &token,
        Some(handle.cancelled_flag()),
        Some(&mut progress),
    ) {
        if handle.is_cancelled() {
            return Err("descarga cancelada".to_string());
        }
        return Err(e);
    }
    if let Err(e) = verify_sha256(&target, &manifest.sha256) {
        let _ = std::fs::remove_file(&target);
        return Err(e);
    }
    let _ = app.emit(
        "app:update",
        serde_json::json!({"stage": "verified", "percent": 100}),
    );
    std::process::Command::new(&target)
        .args(["/UPDATE=1", "/S"])
        .spawn()
        .map_err(|e| format!("no se pudo abrir el instalador: {e}"))?;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(900));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_update_download(app: tauri::AppHandle) -> bool {
    use tauri::Emitter;
    let ok = updates_manager().cancel_download();
    let _ = app.emit(
        "app:update",
        serde_json::json!({"stage": "cancelled", "percent": 0}),
    );
    ok
}

/// `RestartEstarus`: cierra la app para que el instalador (o el cristal)
/// surta efecto.
#[tauri::command]
pub fn restart_estarus(app: tauri::AppHandle) {
    app.exit(0);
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
    Ok(get_active_model_config(&store, &provider_key, &model))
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
    ghu::get_centralita_state()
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
    let mut child = std::process::Command::new("cmd")
        .args(["/C", "clip"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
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
pub fn run_automation(id: String) -> Result<estarus::infra::automations::Automation, String> {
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
                let status = get_update_status();
                if status.available {
                    (
                        format!("Nueva versión {} disponible", status.latest_version),
                        None,
                    )
                } else {
                    (status.message, None)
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
