//! Asientu únicu de la app de escritorio, port 1:1 de `infra/account.go`.
//!
//! Rol SIEMPRE admin (app monousuario), con migración silenciosa d'un
//! `account.json` con «role:user» heredáu.

use std::path::PathBuf;

/// Roles del asientu.
pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";

/// Funciones del plan.
pub const FEATURE_LOCAL_ENGINES: &str = "local_engines";
pub const FEATURE_LAB_TOOLS: &str = "lab_tools";
pub const FEATURE_CENTRALITA: &str = "centralita";
pub const FEATURE_SPARK: &str = "spark";
pub const FEATURE_GITHUB: &str = "github";

/// L'estáu que ve la UI (`infra.AccountState`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AccountState {
    pub role: String,
    #[serde(rename = "can_use_local_engines")]
    pub can_use_local_engines: bool,
    #[serde(rename = "can_use_lab_tools")]
    pub can_use_lab_tools: bool,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub message: String,
}

/// El documentu JSON del asientu (`infra.AccountConfig`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AccountConfig {
    #[serde(default)]
    pub role: String,
}

/// Almacén del rol activu (`infra.AccountStore`).
pub struct AccountStore {
    pub data_path: PathBuf,
    role: String,
}

impl AccountStore {
    /// Equivalente a `NewAccountStore`.
    pub fn new(data_path: PathBuf) -> Self {
        Self {
            data_path,
            role: String::new(),
        }
    }

    /// Fija'l rol del asientu llocal: SIEMPRE ADMIN. Si'l ficheru venía con
    /// otru rol reescríbese a admin (migración silenciosa).
    pub fn start(&mut self) {
        if let Some(parent) = self.data_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.role = ROLE_ADMIN.to_string();
        let Ok(payload) = std::fs::read_to_string(&self.data_path) else {
            return;
        };
        if let Ok(config) = serde_json::from_str::<AccountConfig>(&payload) {
            if normalize_account_role(&config.role) != ROLE_ADMIN {
                let _ = self.save_locked();
            }
        }
    }

    /// Escribe'l JSON (indent de 2 espacios), col mu teníu.
    fn save_locked(&self) -> std::io::Result<()> {
        let payload = serde_json::to_string_pretty(&AccountConfig {
            role: self.role.clone(),
        })
        .map_err(std::io::Error::other)?;
        std::fs::write(&self.data_path, payload)
    }

    /// El rol normalizau.
    pub fn role_key(&self) -> String {
        normalize_account_role(&self.role)
    }

    /// ¿El rol ye d'alministrador?
    pub fn is_admin(&self) -> bool {
        self.role_key() == ROLE_ADMIN
    }

    /// ¿El asientu tien la función pedida? Como nel Go: el rol admin val.
    pub fn has_feature(&self, feature: &str) -> bool {
        let _ = feature;
        self.is_admin()
    }
}

/// `DefaultDataPathForAccount`: `%APPDATA%\Estarus\account.json`.
pub fn default_data_path_for_account() -> PathBuf {
    crate::stores::data_dir().join("account.json")
}

/// Mapea los valores posibles al conxuntu cerráu.
pub fn normalize_account_role(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        ROLE_USER | "usuario" | "client" | "cliente" => ROLE_USER.to_string(),
        _ => ROLE_ADMIN.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_normalize_account_role() {
        for v in ["user", "USER", " usuario ", "client", "cliente"] {
            assert_eq!(normalize_account_role(v), ROLE_USER, "{v:?} debe ser user");
        }
        for v in ["admin", "ADMIN", "", "otru"] {
            assert_eq!(
                normalize_account_role(v),
                ROLE_ADMIN,
                "{v:?} debe ser admin"
            );
        }
    }

    #[test]
    fn test_account_store_start_siempres_admin() {
        let _lock = env_lock();
        let dir = temp_dir("account");
        let path = std::path::Path::new(&dir).join("account.json");
        // account.json heredáu con rol de usuariu → migración silenciosa.
        std::fs::write(&path, r#"{"role":"user"}"#).unwrap();
        let mut s = AccountStore::new(path.clone());
        s.start();
        assert!(s.is_admin());
        assert_eq!(s.role_key(), ROLE_ADMIN);
        assert!(s.has_feature(FEATURE_SPARK));
        let payload = std::fs::read_to_string(&path).unwrap();
        assert!(payload.contains("\"admin\""), "migración: {payload}");
        // Sin ficheru previu: Start nun revienta y deja admin.
        let mut nuevo = AccountStore::new(std::path::Path::new(&dir).join("no-esiste.json"));
        nuevo.start();
        assert!(nuevo.is_admin());
    }

    #[test]
    fn test_default_data_path_for_account_acaba_n_account_json() {
        let _lock = env_lock();
        std::env::set_var("APPDATA", temp_dir("account_path"));
        let got = default_data_path_for_account();
        let got = got.to_string_lossy().replace('\\', "/");
        assert!(
            got.ends_with("Estarus/account.json"),
            "ruta por defeutu mal: {got}"
        );
    }
}
