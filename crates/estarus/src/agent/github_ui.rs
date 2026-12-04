//! La vista de GitHub y proyectos para la UI, port de `github_accounts.go`,
//! `github_connect.go` y el puente git de `projects.go`. Las llamadas a la
//! API van por `github_api_call_with_body` (bridge.rs) y el git por el
//! `run_git_with_auth` de F7.

use serde::{Deserialize, Serialize};

use crate::infra::github::{
    default_data_path_for_github, source_label, token_hint, GitHubRepo, GithubIdentity,
    GithubStore, GITHUB_SOURCE_GH, GITHUB_SOURCE_GIT, GITHUB_SOURCE_PAT,
};
use crate::stores::projects::{Project, ProjectCreateRequest, ProjectStore};

const GITHUB_API_BASE: &str = "https://api.github.com";
const GITHUB_CREDENTIAL_HOST: &str = "github.com";
const GITHUB_TOKEN_PAGE_URL: &str = "https://github.com/settings/tokens";
const GITHUB_SOURCE_ENV: &str = "env";

/// Una cuenta guardada para la UI (`GitHubAccount`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubAccount {
    pub id: String,
    pub login: String,
    pub name: String,
    #[serde(rename = "avatar_url")]
    pub avatar_url: String,
    #[serde(rename = "token_source")]
    pub token_source: String,
    #[serde(rename = "source_label")]
    pub source_label: String,
    #[serde(rename = "token_hint")]
    pub token_hint: String,
    pub active: bool,
    #[serde(rename = "created_at")]
    pub created_at: String,
}

/// El estante de cuentas más el permiso de la IA (`GitHubAccountsInfo`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubAccountsInfo {
    pub accounts: Vec<GitHubAccount>,
    #[serde(rename = "active_id")]
    pub active_id: String,
    #[serde(rename = "ai_access")]
    pub ai_access: bool,
    #[serde(rename = "active_login")]
    pub active_login: String,
    pub count: i64,
    pub message: String,
}

/// El store de GitHub de la app (el `a.github` del Go).
pub fn github_store() -> GithubStore {
    let mut store = GithubStore::new(default_data_path_for_github());
    store.start();
    store
}

/// `githubWhoAmI`: la identidad del token (GET /user).
pub fn github_who_am_i(token: &str) -> Result<GithubIdentity, String> {
    if token.trim().is_empty() {
        return Err("el token está vacío".to_string());
    }
    let (body, code) = super::bridge::github_api_call_with_body(
        "GET",
        &format!("{GITHUB_API_BASE}/user"),
        token,
        "",
    )?;
    if code != 200 {
        return Err(format!("GitHub rechazó el token (HTTP {code})"));
    }
    let identity: GithubIdentity = serde_json::from_str(body.trim())
        .map_err(|_| "respuesta de GitHub no válida".to_string())?;
    if identity.login.trim().is_empty() {
        return Err("GitHub no ha devuelto un usuario".to_string());
    }
    Ok(identity)
}

/// `storeGithubCredential`: persiste la credencial verificada y la lista.
pub fn store_github_credential(
    store: &mut GithubStore,
    token: &str,
    source: &str,
    identity: &GithubIdentity,
) -> Result<(), String> {
    store.cfg.token = token.to_string();
    store.cfg.token_source = source.to_string();
    store.login = identity.login.clone();
    store.name = identity.name.clone();
    store.avatar = identity.avatar.clone();
    store.cfg.touch_locked(token, source, identity);
    store.save_locked().map_err(|e| e.to_string())
}

/// `githubStatus`: el estado que ve el panel a partir de un token.
pub fn github_status(
    store: &mut GithubStore,
    token: &str,
    source: &str,
) -> crate::infra::github::GitHubStatus {
    use crate::infra::github::GitHubStatus;
    if token.is_empty() {
        return GitHubStatus {
            message: "Desconectado. Pulsa «Conectar» para usar la credencial de git, o pega un Personal Access Token (PAT).".to_string(),
            ..Default::default()
        };
    }
    let identity = match github_who_am_i(token) {
        Ok(identity) => identity,
        Err(e) => {
            return GitHubStatus {
                token_source: source.to_string(),
                source_label: source_label(source).to_string(),
                token_hint: token_hint(token),
                message: format!("La credencial guardada ya no es válida: {e}"),
                ..Default::default()
            };
        }
    };
    store.login = identity.login.clone();
    store.name = identity.name.clone();
    store.avatar = identity.avatar.clone();
    let label = if identity.name.trim().is_empty() {
        identity.login.clone()
    } else {
        format!("{} (@{})", identity.name, identity.login)
    };
    GitHubStatus {
        connected: true,
        login: identity.login,
        name: identity.name,
        avatar_url: identity.avatar,
        token_source: source.to_string(),
        source_label: source_label(source).to_string(),
        token_hint: token_hint(token),
        message: format!("Conectado como {label}."),
    }
}

/// `GetGitHubStatus`.
pub fn get_github_status(store: &mut GithubStore) -> crate::infra::github::GitHubStatus {
    let token = store.cfg.token.trim().to_string();
    let source = store.cfg.token_source.clone();
    github_status(store, &token, &source)
}

/// `gitCredentialFill`: la credencial del Credential Manager de git.
fn git_credential_fill(host: &str) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(["credential", "fill"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    super::native_tools::apply_hide_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("git was not found on this machine: {e}"))?;
    if let Some(stdin) = child.stdin.as_mut() {
        let _ =
            std::io::Write::write_all(stdin, format!("protocol=https\nhost={host}\n\n").as_bytes());
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        let reason = reason.trim();
        let reason = if reason.is_empty() {
            "sin detalle"
        } else {
            reason
        };
        return Err(format!("git has no credential for {host}: {reason}"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(secret) = line.strip_prefix("password=") {
            return Ok(secret.trim().to_string());
        }
    }
    Err(format!("git returned no usable credential for {host}"))
}

/// `ghAuthToken`: el token del GitHub CLI, vacío si no lo hay.
fn gh_auth_token() -> String {
    let Ok(output) = std::process::Command::new("gh")
        .args(["auth", "token"])
        .output()
    else {
        return String::new();
    };
    if !output.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// `ConnectGitHub`: el token guardado, el entorno, la credencial de git o el
/// `gh` CLI — el primero que GitHub reconozca gana.
pub fn connect_github(
    store: &mut GithubStore,
) -> Result<crate::infra::github::GitHubStatus, String> {
    let stored = store.cfg.token.trim().to_string();
    let stored_source = store.cfg.token_source.clone();
    if !stored.is_empty() {
        if let Ok(identity) = github_who_am_i(&stored) {
            store_github_credential(store, &stored, &stored_source, &identity)?;
            return Ok(github_status(store, &stored, &stored_source));
        }
    }
    let mut candidates: Vec<(String, String)> = Vec::new();
    for name in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(value) = std::env::var(name) {
            let value = value.trim().to_string();
            if !value.is_empty() {
                candidates.push((value, GITHUB_SOURCE_ENV.to_string()));
            }
        }
    }
    if let Ok(secret) = git_credential_fill(GITHUB_CREDENTIAL_HOST) {
        if !secret.trim().is_empty() {
            candidates.push((secret, GITHUB_SOURCE_GIT.to_string()));
        }
    }
    let gh_token = gh_auth_token();
    if !gh_token.is_empty() {
        candidates.push((gh_token, GITHUB_SOURCE_GH.to_string()));
    }
    if candidates.is_empty() {
        return Err("no GitHub credential found on this machine: sign in with git (or gh auth login) and press Connect again, or paste a Personal Access Token".to_string());
    }
    let mut last_err = String::new();
    for (secret, source) in candidates {
        match github_who_am_i(&secret) {
            Ok(identity) => {
                store_github_credential(store, &secret, &source, &identity)?;
                return Ok(github_status(store, &secret, &source));
            }
            Err(e) => last_err = e,
        }
    }
    Err(format!(
        "the credentials found on this machine were rejected by the GitHub API: {last_err}"
    ))
}

/// `ClearGitHubToken`: olvida la credencial activa (las cuentas siguen ahí).
pub fn clear_github_token(
    store: &mut GithubStore,
) -> Result<crate::infra::github::GitHubStatus, String> {
    store.cfg.token.clear();
    store.cfg.token_source.clear();
    store.cfg.active_account.clear();
    store.login.clear();
    store.name.clear();
    store.avatar.clear();
    store.save_locked().map_err(|e| e.to_string())?;
    Ok(crate::infra::github::GitHubStatus {
        connected: false,
        message: "Desconectado.".to_string(),
        ..Default::default()
    })
}

/// `DisconnectGitHub`: solo Estarus olvida; la credencial de git queda.
pub fn disconnect_github(
    store: &mut GithubStore,
) -> Result<crate::infra::github::GitHubStatus, String> {
    let mut status = clear_github_token(store)?;
    status.message =
        "Desconectado de Estarus. La credencial de git sigue intacta en el equipo.".to_string();
    Ok(status)
}

/// `SetGitHubToken`: verifica el PAT y lo guarda.
pub fn set_github_token(
    store: &mut GithubStore,
    token: &str,
) -> Result<crate::infra::github::GitHubStatus, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("el token está vacío".to_string());
    }
    let identity = github_who_am_i(token)?;
    store_github_credential(store, token, GITHUB_SOURCE_PAT, &identity)?;
    Ok(github_status(store, token, GITHUB_SOURCE_PAT))
}

/// `accountsInfoLocked`: el estante completo.
pub fn accounts_info(store: &GithubStore) -> GitHubAccountsInfo {
    let accounts: Vec<GitHubAccount> = store
        .cfg
        .accounts
        .iter()
        .map(|entry| GitHubAccount {
            id: entry.id.clone(),
            login: entry.login.clone(),
            name: entry.name.clone(),
            avatar_url: entry.avatar.clone(),
            token_source: entry.source.clone(),
            source_label: source_label(&entry.source).to_string(),
            token_hint: token_hint(&entry.token),
            active: entry.id == store.cfg.active_account,
            created_at: entry.created_at.clone(),
        })
        .collect();
    let active_login = store
        .cfg
        .accounts
        .iter()
        .find(|e| e.id == store.cfg.active_account)
        .map(|e| e.login.clone())
        .unwrap_or_default();
    GitHubAccountsInfo {
        count: accounts.len() as i64,
        accounts,
        active_id: store.cfg.active_account.clone(),
        ai_access: store.cfg.ai_access,
        active_login,
        message: String::new(),
    }
}

/// `ListGitHubAccounts`.
pub fn list_github_accounts(store: &mut GithubStore) -> GitHubAccountsInfo {
    accounts_info(store)
}

/// `AddGitHubAccount`: verifica el token y lo guarda como cuenta extra. Con
/// token vacío reutiliza la credencial de git del equipo.
pub fn add_github_account(
    store: &mut GithubStore,
    token: &str,
) -> Result<GitHubAccountsInfo, String> {
    let mut token = token.trim().to_string();
    let mut source = GITHUB_SOURCE_PAT.to_string();
    if token.is_empty() {
        token = git_credential_fill(GITHUB_CREDENTIAL_HOST)?;
        if token.trim().is_empty() {
            token = gh_auth_token();
            source = GITHUB_SOURCE_GH.to_string();
        }
    }
    let identity = github_who_am_i(&token)?;
    store.cfg.touch_locked(&token, &source, &identity);
    store.login = identity.login.clone();
    store.name = identity.name.clone();
    store.avatar = identity.avatar.clone();
    let save = store.save_locked().map_err(|e| e.to_string());
    let mut info = accounts_info(store);
    save?;
    info.message = format!("Cuenta @{} añadida.", identity.login);
    Ok(info)
}

/// `UseGitHubAccount`: hace activa una cuenta guardada.
pub fn use_github_account(
    store: &mut GithubStore,
    account_id: &str,
) -> Result<crate::infra::github::GitHubStatus, String> {
    let id = account_id.trim();
    let entry = store
        .cfg
        .account_by_id(id)
        .ok_or_else(|| format!("la cuenta \"{id}\" no está guardada"))?;
    let identity =
        github_who_am_i(&entry.token).map_err(|e| format!("esa cuenta ya no responde: {e}"))?;
    store.cfg.token = entry.token.clone();
    store.cfg.token_source = entry.source.clone();
    store.cfg.active_account = entry.id.clone();
    store.login = identity.login.clone();
    store.name = identity.name.clone();
    store.avatar = identity.avatar.clone();
    store.save_locked().map_err(|e| e.to_string())?;
    Ok(github_status(store, &entry.token, &entry.source))
}

/// `RemoveGitHubAccount`: olvida una cuenta; si era la activa, cierra sesión.
pub fn remove_github_account(
    store: &mut GithubStore,
    account_id: &str,
) -> Result<GitHubAccountsInfo, String> {
    let id = account_id.trim();
    let entry = store
        .cfg
        .account_by_id(id)
        .ok_or_else(|| format!("la cuenta \"{id}\" no está guardada"))?;
    store.cfg.accounts.retain(|e| e.id != id);
    let was_active = store.cfg.active_account == id;
    if was_active {
        store.cfg.active_account.clear();
        store.cfg.token.clear();
        store.cfg.token_source.clear();
        store.login.clear();
        store.name.clear();
        store.avatar.clear();
    }
    let save = store.save_locked().map_err(|e| e.to_string());
    let mut info = accounts_info(store);
    save?;
    info.message = if was_active {
        format!("Cuenta @{} olvidada y sesión cerrada.", entry.login)
    } else {
        format!("Cuenta @{} olvidada.", entry.login)
    };
    Ok(info)
}

/// `SetGitHubAIAccess`: el interruptor «IA» de GitHub.
pub fn set_github_ai_access(
    store: &mut GithubStore,
    enabled: bool,
) -> Result<GitHubAccountsInfo, String> {
    store.cfg.ai_access = enabled;
    store.save_locked().map_err(|e| e.to_string())?;
    let mut info = accounts_info(store);
    info.message = if enabled {
        "La IA puede trabajar en GitHub con la cuenta activa.".to_string()
    } else {
        "La IA ya no puede trabajar en GitHub.".to_string()
    };
    Ok(info)
}

/// `ListGitHubRepos`: los repos del usuario activo.
pub fn list_github_repos(store: &GithubStore) -> Result<Vec<GitHubRepo>, String> {
    let token = store.cfg.token.trim().to_string();
    if token.is_empty() {
        return Err("conecta GitHub primero (token PAT en Ajustes)".to_string());
    }
    let (body, code) = super::bridge::github_api_call_with_body(
        "GET",
        &format!("{GITHUB_API_BASE}/user/repos?per_page=100&sort=updated"),
        &token,
        "",
    )?;
    if code != 200 {
        return Err(format!(
            "GitHub rechazó la lista de repositorios (HTTP {code})"
        ));
    }
    #[derive(Deserialize)]
    struct RawRepo {
        name: String,
        full_name: String,
        clone_url: String,
        private: bool,
    }
    let raw: Vec<RawRepo> = serde_json::from_str(body.trim())
        .map_err(|_| "respuesta de GitHub no válida".to_string())?;
    Ok(raw
        .into_iter()
        .map(|r| GitHubRepo {
            name: r.name,
            full_name: r.full_name,
            url: r.clone_url,
            private: r.private,
        })
        .collect())
}

/// `OpenGitHubTokenPage`: el plan B del Go — la página de PATs.
pub fn open_github_token_page() -> Result<(), String> {
    super::exec_tools::open_path_exec_default(false, GITHUB_TOKEN_PAGE_URL)
}

/// `githubToken`: el token de la credencial activa, sin más.
pub fn github_token(store: &GithubStore) -> String {
    store.cfg.token.trim().to_string()
}

/// `probeCentralita`: ¿el chat responde en 4 s?
pub fn probe_centralita(base: &str, key: &str) -> bool {
    let url = format!("{}/models", base.trim_end_matches('/'));
    let mut req = ureq::get(&url).timeout(std::time::Duration::from_secs(4));
    if !key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", key.trim()));
    }
    req.call().is_ok()
}

/// Los hosts de Estarus Control que prueban activación (`activateControlHosts`).
pub const CONTROL_HOSTS: [&str; 3] = [
    "https://estarus-control.catfish-bonito.ts.net",
    "http://estarus-control.catfish-bonito.ts.net:8888",
    "http://nanomachine1.catfish-bonito.ts.net:8888",
];

/// `controlActivation` (lo que Control responde al activar). Los campos de
/// perfil que aún no se consumen llegan con la fase Centralita.
#[allow(dead_code)]
#[derive(Debug, Default, Deserialize)]
struct ControlActivation {
    #[serde(default)]
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default)]
    display_name: String,
    #[serde(rename = "openai_base_url", default)]
    openai_base_url: String,
}

/// `controlError` (el error estructurado de Control).
#[derive(Debug, Default, Deserialize)]
struct ControlError {
    #[serde(default)]
    error: ControlErrorInner,
}

#[derive(Debug, Default, Deserialize)]
struct ControlErrorInner {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

/// `ActivateControl`: valida la clave contra Control y activa el perfil
/// Centralita. La credencial vive en la config de IA local (el store de
/// perfiles del Go llega con la fase Centralita).
pub fn activate_control(key: &str) -> Result<serde_json::Value, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("pega tu clave de acceso para activar Estarus".to_string());
    }
    for base in CONTROL_HOSTS {
        let url = format!("{}/v1/activate", base.trim_end_matches('/'));
        let response = ureq::post(&url)
            .timeout(std::time::Duration::from_secs(12))
            .send_string(&serde_json::json!({ "api_key": key }).to_string());
        match response {
            Ok(resp) => {
                let body = resp.into_string().unwrap_or_default();
                let act: ControlActivation = serde_json::from_str(body.trim())
                    .map_err(|e| format!("respuesta de Control no válida: {e}"))?;
                return activate_control_finish(base, key, act);
            }
            Err(ureq::Error::Status(code, resp)) => {
                // El host respondió (es Control): no sigas probando.
                let body = resp.into_string().unwrap_or_default();
                let cerr: ControlError = serde_json::from_str(body.trim()).unwrap_or_default();
                match cerr.error.code.as_str() {
                    "invalid_api_key" | "missing_api_key" => {
                        return Err("la clave de acceso no es válida; revísala o pide una nueva"
                            .to_string());
                    }
                    "user_disabled" => {
                        return Err(
                            "tu cuenta está desactivada; contacta con el administrador".to_string()
                        );
                    }
                    "quota_exceeded" => {
                        return Err(
                            "tu cuota de tokens está agotada; contacta con el administrador"
                                .to_string(),
                        );
                    }
                    _ => {
                        return Err(format!(
                            "Control respondió {code}: {}",
                            cerr.error.message.trim()
                        ));
                    }
                }
            }
            // Red caída: probar el siguiente host.
            Err(_) => continue,
        }
    }
    Err("no se pudo contactar con Estarus Control; comprueba tu conexión a internet o inténtalo en unos minutos".to_string())
}

/// `activateControlFinish`: fija la credencial y conmuta a Centralita.
fn activate_control_finish(
    base: &str,
    key: &str,
    act: ControlActivation,
) -> Result<serde_json::Value, String> {
    let chat_url = format!("{}/v1", base.trim_end_matches('/'));
    let model = act.model.trim().to_string();
    // El nombre visible del perfil lo guarda el store de perfiles Centralita
    // (fase propia); aquí solo manda el modelo.
    let _display = if act.display_name.trim().is_empty() {
        model.clone()
    } else {
        act.display_name.trim().to_string()
    };
    let store = crate::stores::local_ai::LocalAIStore::new();
    store.start();
    store.set_server_url(&chat_url)?;
    store.set_api_key(key)?;
    store.set_provider(crate::stores::local_ai::AI_PROVIDER_CENTRALITA)?;
    if !model.is_empty() {
        store.set_active_model(&model)?;
    }
    let mut state = get_centralita_state();
    if state["message"].as_str().unwrap_or("").is_empty() {
        state["message"] = serde_json::json!(format!(
            "Conectado a Estarus Control como {}.",
            act.name.trim()
        ));
    }
    Ok(state)
}

/// `GetCentralitaState`: lo que el panel de Centralita muestra. El store de
/// perfiles del Go llega con la fase Centralita; el estado sale de la config
/// de IA local (URL/modelo/clave).
pub fn get_centralita_state() -> serde_json::Value {
    let store = crate::stores::local_ai::LocalAIStore::new();
    store.start();
    let base_url = store.server_url();
    let configured = !base_url.trim().is_empty();
    let has_key = !store.api_key().trim().is_empty();
    let mut state = serde_json::json!({
        "configured": configured,
        "base_url": base_url,
        "model_id": store.centralita_model_id(),
        "display_name": "",
        "wire": "chat",
        "has_api_key": has_key,
        "healthy": false,
        "message": "",
        "assigned_chip": "",
        "active_profile_id": "",
        "spark_profiles": [],
    });
    if !configured {
        state["message"] = serde_json::json!(
            "Centralita sin configurar. Indica la URL del Spark / Centralita en ajustes."
        );
        return state;
    }
    let healthy = probe_centralita(&base_url, &store.api_key());
    state["healthy"] = serde_json::json!(healthy);
    state["message"] = serde_json::json!(if healthy {
        "Centralita alcanzable."
    } else {
        "Centralita configurada, pero no responde todavía."
    });
    state
}

/// `projectByID`.
fn project_by_id(store: &ProjectStore, id: &str) -> Option<Project> {
    store.project_by_id(id)
}

/// `GitProjectPull`: `git pull --ff-only` con la clave del token.
pub fn git_project_pull(
    store: &ProjectStore,
    gh: &GithubStore,
    project_id: &str,
) -> Result<String, String> {
    let project = project_by_id(store, project_id).ok_or("no se encontró el proyecto")?;
    if project.working_dir.trim().is_empty() {
        return Err("el proyecto no tiene carpeta de trabajo".to_string());
    }
    let token = github_token(gh);
    if token.is_empty() {
        return Err("conecta GitHub primero en Ajustes".to_string());
    }
    super::git::run_git_with_auth(&project.working_dir, &token, &["pull", "--ff-only"])
}

/// `GitProjectPush`: commit (con mensaje) + push.
pub fn git_project_push(
    store: &ProjectStore,
    gh: &GithubStore,
    project_id: &str,
    message: &str,
) -> Result<String, String> {
    let project = project_by_id(store, project_id).ok_or("no se encontró el proyecto")?;
    if project.working_dir.trim().is_empty() {
        return Err("el proyecto no tiene carpeta de trabajo".to_string());
    }
    let token = github_token(gh);
    if token.is_empty() {
        return Err("conecta GitHub primero en Ajustes".to_string());
    }
    if !super::git::is_git_repository(&project.working_dir) {
        return Err("la carpeta del proyecto no es un repositorio Git".to_string());
    }
    let message = message.trim();
    if !message.is_empty() {
        super::git::run_git(&project.working_dir, &["add", "-A"])?;
        super::git::run_git(&project.working_dir, &["commit", "-m", message])?;
    }
    super::git::run_git_with_auth(&project.working_dir, &token, &["push"])
}

/// `ImportGitHubProject`: clona el repo y crea el proyecto enlazado.
pub fn import_github_project(
    store: &ProjectStore,
    gh: &GithubStore,
    repo_url: &str,
    target_dir: &str,
) -> Result<Project, String> {
    let repo_url = super::git::clean_git_repo_url(repo_url);
    if repo_url.is_empty() {
        return Err("falta la URL del repositorio".to_string());
    }
    let token = github_token(gh);
    if token.is_empty() {
        return Err("conecta GitHub primero en Ajustes (token PAT)".to_string());
    }
    let folder = super::git::repo_base_name(&repo_url);
    let mut target_dir = target_dir.trim().to_string();
    if target_dir.is_empty() {
        let root = crate::agent::policy::AgentPolicyStore::new().get_workspace_root();
        if root.trim().is_empty() {
            return Err(
                "vincula primero una carpeta de trabajo (setWorkingFolder) y reintenta".to_string(),
            );
        }
        target_dir = format!("{}\\{folder}", root.trim_end_matches(['\\', '/']));
    }
    let parent = std::path::Path::new(&target_dir)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    super::git::run_git_with_auth(&parent, &token, &["clone", &repo_url, &target_dir])?;
    let project = store.create_project(&ProjectCreateRequest {
        name: folder,
        working_dir: target_dir,
        modules: vec!["ai".to_string(), "home".to_string()],
        ..Default::default()
    })?;
    // Enlaza el RepoURL del proyecto creado.
    store.set_project_repo_url(&project.id, &repo_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> GithubStore {
        let dir = std::env::temp_dir().join(format!("estarus_gh_{tag}_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        GithubStore::new(dir.join("github.json"))
    }

    #[test]
    fn test_who_am_i_token_vacio() {
        assert_eq!(github_who_am_i(" ").unwrap_err(), "el token está vacío");
    }

    #[test]
    fn test_status_desconectado() {
        let mut store = temp_store("status");
        let status = github_status(&mut store, "", "");
        assert!(!status.connected);
        assert!(status.message.contains("Desconectado. Pulsa «Conectar»"));
    }

    #[test]
    fn test_accounts_info_vacio() {
        let store = temp_store("info");
        let info = accounts_info(&store);
        assert_eq!(info.count, 0);
        assert!(info.accounts.is_empty());
        assert!(!info.ai_access);
    }

    #[test]
    fn test_use_github_account_no_guardada() {
        let mut store = temp_store("use");
        let err = use_github_account(&mut store, "gh-nope").unwrap_err();
        assert!(err.contains("no está guardada"));
    }

    #[test]
    fn test_repos_sin_token() {
        let store = temp_store("repos");
        assert_eq!(
            list_github_repos(&store).unwrap_err(),
            "conecta GitHub primero (token PAT en Ajustes)"
        );
    }

    #[test]
    fn test_clear_y_disconnect() {
        let mut store = temp_store("clear");
        let status = clear_github_token(&mut store).unwrap();
        assert_eq!(status.message, "Desconectado.");
        let status = disconnect_github(&mut store).unwrap();
        assert!(status.message.contains("credencial de git sigue intacta"));
    }

    #[test]
    fn test_set_ai_access() {
        let mut store = temp_store("ai");
        let info = set_github_ai_access(&mut store, true).unwrap();
        assert!(info.ai_access);
        assert_eq!(
            info.message,
            "La IA puede trabajar en GitHub con la cuenta activa."
        );
        let info = set_github_ai_access(&mut store, false).unwrap();
        assert_eq!(info.message, "La IA ya no puede trabajar en GitHub.");
    }
}
