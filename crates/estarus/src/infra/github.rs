//! Conexón con GitHub, port 1:1 de `Estarus/internal/estarus/infra/github.go`.
//!
//! Almacén del PAT (0600) más los campos derivaos de la identidá. El REST
//! mínimu (nil `APIBase` de los tests) resuélvese nel bridge.

use std::path::PathBuf;

/// `APIBase` de Go: la raíz del REST, sustituyida por el httptest nos tests.
pub const API_BASE: &str = "https://api.github.com";

/// Oríxenes posibles de la credencial.
pub const GITHUB_SOURCE_PAT: &str = "pat";
pub const GITHUB_SOURCE_GIT: &str = "git";
pub const GITHUB_SOURCE_ENV: &str = "env";
pub const GITHUB_SOURCE_GH: &str = "gh";

/// La vista del estáu de conexión pa la UI (`infra.GitHubStatus`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GitHubStatus {
    pub connected: bool,
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, rename = "avatar_url")]
    pub avatar_url: String,
    #[serde(default, rename = "token_source")]
    pub token_source: String,
    #[serde(default, rename = "source_label")]
    pub source_label: String,
    #[serde(default, rename = "token_hint")]
    pub token_hint: String,
}

/// El documentu JSON del almacén (`infra.GithubConfig`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GithubConfig {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(
        default,
        rename = "token_source",
        skip_serializing_if = "String::is_empty"
    )]
    pub token_source: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<GithubAccountEntry>,
    #[serde(
        default,
        rename = "active_account",
        skip_serializing_if = "String::is_empty"
    )]
    pub active_account: String,
    #[serde(default, rename = "ai_access", skip_serializing_if = "is_false")]
    pub ai_access: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Una cuenta guardada en discu (`infra.GithubAccountEntry`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GithubAccountEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub source: String,
    #[serde(default, rename = "created_at")]
    pub created_at: String,
}

/// La respuestá de GitHub a «¿quién yes?» (`infra.GithubIdentity`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GithubIdentity {
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "avatar_url")]
    pub avatar: String,
}

/// La vista d'un repositoriu pa la UI (`infra.GitHubRepo`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GitHubRepo {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "full_name")]
    pub full_name: String,
    /// `clone_url` nel JSON de GitHub.
    #[serde(default, rename = "clone_url")]
    pub url: String,
    #[serde(default)]
    pub private: bool,
}

/// Almacén de la credencial activa (`infra.GithubStore`).
pub struct GithubStore {
    pub data_path: PathBuf,
    pub cfg: GithubConfig,
    pub login: String,
    pub name: String,
    pub avatar: String,
}

impl GithubStore {
    /// Equivalente a `NewGithubStore`.
    pub fn new(data_path: impl Into<PathBuf>) -> Self {
        Self {
            data_path: data_path.into(),
            cfg: GithubConfig::default(),
            login: String::new(),
            name: String::new(),
            avatar: String::new(),
        }
    }

    /// Lée'l JSON de la credencial (`Start`).
    pub fn start(&mut self) {
        if let Some(parent) = self.data_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(payload) = std::fs::read_to_string(&self.data_path) else {
            return;
        };
        if let Ok(cfg) = serde_json::from_str::<GithubConfig>(&payload) {
            self.cfg = cfg;
        }
    }

    /// Escribe'l JSON (indent de 2 espacios), col mu teníu (`SaveLocked`).
    pub fn save_locked(&self) -> std::io::Result<()> {
        let payload = serde_json::to_string_pretty(&self.cfg).map_err(std::io::Error::other)?;
        std::fs::write(&self.data_path, payload)
    }
}

/// `DefaultDataPathForGithub`: `%APPDATA%\Estarus\github.json`.
pub fn default_data_path_for_github() -> PathBuf {
    crate::stores::data_dir().join("github.json")
}

/// Clave de la cuenta pol so login (`GithubAccountID`).
pub fn github_account_id(login: &str) -> String {
    format!("gh-{}", login.trim().to_lowercase())
}

impl GithubConfig {
    /// Atopa una cuenta guardada (`AccountByID`).
    pub fn account_by_id(&self, id: &str) -> Option<GithubAccountEntry> {
        self.accounts.iter().find(|e| e.id == id).cloned()
    }

    /// Añade o refresca la cuenta de la identidá verificada y fai-la activa
    /// (`TouchLocked`). Nun toca la rede.
    pub fn touch_locked(&mut self, token: &str, source: &str, identity: &GithubIdentity) {
        let id = github_account_id(&identity.login);
        self.token = token.to_string();
        self.token_source = source.to_string();
        let now = crate::stores::now_rfc3339();
        if let Some(entry) = self.accounts.iter_mut().find(|e| e.id == id) {
            entry.token = token.to_string();
            entry.source = source.to_string();
            entry.name = identity.name.clone();
            entry.avatar = identity.avatar.clone();
            self.active_account = id;
            return;
        }
        self.accounts.push(GithubAccountEntry {
            id: id.clone(),
            login: identity.login.clone(),
            name: identity.name.clone(),
            avatar: identity.avatar.clone(),
            token: token.to_string(),
            source: source.to_string(),
            created_at: now,
        });
        self.active_account = id;
    }
}

/// Los primeros y los postreros 4 caracteres del secretu (`TokenHint`).
pub fn token_hint(token: &str) -> String {
    let token = token.trim();
    if token.is_empty() {
        return String::new();
    }
    let n = token.chars().count();
    if n <= 8 {
        return "••••".to_string();
    }
    let head: String = token.chars().take(4).collect();
    let tail: String = token.chars().skip(n - 4).collect();
    format!("{head}\u{2026}{tail}")
}

/// Convierte l'oríxén de la credencial en testu pa la UI (`SourceLabel`).
pub fn source_label(source: &str) -> &'static str {
    match source {
        GITHUB_SOURCE_GIT => "credencial de git",
        GITHUB_SOURCE_ENV => "variable de entorno",
        GITHUB_SOURCE_GH => "GitHub CLI",
        GITHUB_SOURCE_PAT => "token personal",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_github_store_y_licencia() {
        let _lock = env_lock();
        let dir = temp_dir("github_store");
        let path = std::path::Path::new(&dir).join("github.json");

        let mut s = GithubStore::new(path.clone());
        s.start(); // ensin ficheru: nun reventa
        assert_eq!(s.cfg.token, "", "ensin ficheru la configuración ye nula");

        s.cfg.touch_locked(
            "ghp_1234567890abcdef",
            GITHUB_SOURCE_PAT,
            &GithubIdentity {
                login: "AntonioLites".into(),
                name: "Antonio".into(),
                avatar: "https://x/a.png".into(),
            },
        );
        assert_eq!(s.login, "", "TouchLocked nun toca los campos derivaos");

        s.save_locked().unwrap();
        let otru = GithubStore::new(path.clone());
        let mut otru = otru;
        otru.start();
        assert_eq!(otru.cfg.token, "ghp_1234567890abcdef");
        assert_eq!(otru.cfg.token_source, GITHUB_SOURCE_PAT);
        assert_eq!(otru.cfg.accounts.len(), 1);
        assert_eq!(otru.cfg.active_account, "gh-antoniolites");

        // La mesma identidá refresca en sitiu; otra nueva amiesta fila.
        s.cfg.touch_locked(
            "ghp_segundu",
            GITHUB_SOURCE_GIT,
            &GithubIdentity {
                login: "antonioLITES".into(),
                name: "Antonio 2".into(),
                avatar: String::new(),
            },
        );
        assert_eq!(
            s.cfg.accounts.len(),
            1,
            "el mesmu login nun duplica la fila"
        );
        s.cfg.touch_locked(
            "ghp_otra",
            GITHUB_SOURCE_ENV,
            &GithubIdentity {
                login: "segundu".into(),
                ..Default::default()
            },
        );
        assert_eq!(s.cfg.accounts.len(), 2, "un login nuevu amiesta fila");
        assert_eq!(s.cfg.accounts[0].token, "ghp_segundu");
        assert_eq!(s.cfg.accounts[0].name, "Antonio 2");
        assert!(s.cfg.account_by_id("gh-segundu").is_some());
        assert!(s.cfg.account_by_id("ensin").is_none());

        // JSON illegal: Start nun aplasta lo que yá había.
        std::fs::write(&path, "{").unwrap();
        let mut rotu = GithubStore::new(path.clone());
        rotu.cfg.token = "manten".into();
        rotu.start();
        assert_eq!(
            rotu.cfg.token, "manten",
            "con JSON illegal caltiénse la memoria"
        );

        std::env::set_var("APPDATA", &dir);
        let got = default_data_path_for_github()
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            got.ends_with("Estarus/github.json"),
            "ruta por defectu: {got}"
        );
        assert_eq!(github_account_id("  AntonioLites "), "gh-antoniolites");
    }

    #[test]
    fn test_token_hint_y_source_label() {
        assert_eq!(token_hint(""), "");
        assert_eq!(token_hint("abc"), "••••", "un token curtiu fai puntitos");
        assert_eq!(token_hint("ghp_1234567890abcdef"), "ghp_\u{2026}cdef");
        let etiquetas = [
            (GITHUB_SOURCE_GIT, "credencial de git"),
            (GITHUB_SOURCE_ENV, "variable de entorno"),
            (GITHUB_SOURCE_GH, "GitHub CLI"),
            (GITHUB_SOURCE_PAT, "token personal"),
            ("otra", ""),
        ];
        for (source, want) in etiquetas {
            assert_eq!(source_label(source), want, "SourceLabel({source:?})");
        }
    }
}
