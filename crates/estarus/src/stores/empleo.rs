//! El store de Empleo, port de `product/empleo.go`: un JSON simple bajo
//! `%APPDATA%\Estarus\empleo\empleo.json` con el perfil y las candidaturas.

use std::path::PathBuf;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::stores::data_dir;

pub const STATUS_INTERESADA: &str = "interesada";
pub const STATUS_APLICAR: &str = "aplicar";
pub const STATUS_APLICADA: &str = "aplicada";
pub const STATUS_DESCARTADA: &str = "descartada";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmpleoProfile {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "target_role")]
    pub target_role: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default, rename = "cv_summary")]
    pub cv_summary: String,
    #[serde(default, rename = "updated_at")]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmpleoApplication {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub report: String,
    #[serde(default, rename = "created_at")]
    pub created_at: String,
    #[serde(default, rename = "updated_at")]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmpleoState {
    #[serde(default)]
    pub profile: EmpleoProfile,
    #[serde(default)]
    pub applications: Vec<EmpleoApplication>,
}

/// `EmpleoEvaluateRequest`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmpleoEvaluateRequest {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub listing: String,
    #[serde(default)]
    pub status: String,
}

/// `Store` de empleo.
pub struct EmpleoStore {
    data_path: PathBuf,
    data: RwLock<EmpleoState>,
}

impl EmpleoStore {
    /// `NewStore`: `%APPDATA%\Estarus\empleo\empleo.json`.
    pub fn new() -> Self {
        let dir = data_dir().join("empleo");
        Self {
            data_path: dir.join("empleo.json"),
            data: RwLock::new(EmpleoState::default()),
        }
    }

    /// Con ruta explícita (tests).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            data_path: path,
            data: RwLock::new(EmpleoState::default()),
        }
    }

    /// `Start`: lee el JSON o crea la estructura mínima.
    pub fn start(&self) {
        if let Some(parent) = self.data_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(payload) = std::fs::read(&self.data_path) else {
            let _ = self.save();
            return;
        };
        match serde_json::from_slice::<EmpleoState>(&payload) {
            Ok(mut state) => {
                if state.profile.skills.is_empty() {
                    state.profile.skills = Vec::new();
                }
                *self.data.write().unwrap_or_else(|e| e.into_inner()) = state;
            }
            Err(_) => {
                let _ = self.save();
            }
        }
    }

    /// `SaveLocked`.
    pub fn save(&self) -> Result<(), String> {
        let data = self.data.read().unwrap_or_else(|e| e.into_inner());
        let payload = serde_json::to_string_pretty(&*data).map_err(|e| e.to_string())?;
        std::fs::write(&self.data_path, payload).map_err(|e| e.to_string())
    }

    /// `Snapshot`.
    pub fn snapshot(&self) -> EmpleoState {
        self.data.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reemplaza el estado (las mutaciones de los comandos).
    pub fn replace(&self, state: EmpleoState) -> Result<(), String> {
        *self.data.write().unwrap_or_else(|e| e.into_inner()) = state;
        self.save()
    }
}

impl Default for EmpleoStore {
    fn default() -> Self {
        Self::new()
    }
}

/// `NormalizeStatus`: los valores de la rúbrica al conjunto cerrado.
pub fn normalize_status(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        STATUS_INTERESADA | "interested" => STATUS_INTERESADA.to_string(),
        STATUS_APLICAR | "apply" | "aplicar ahora" => STATUS_APLICAR.to_string(),
        STATUS_DESCARTADA | "discarded" | "rechazada" => STATUS_DESCARTADA.to_string(),
        STATUS_APLICADA | "applied" | "enviada" => STATUS_APLICADA.to_string(),
        _ => STATUS_INTERESADA.to_string(),
    }
}

/// `TruncateRunes`.
pub fn truncate_runes(value: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    let runes: Vec<char> = value.chars().collect();
    if runes.len() <= limit {
        return value.to_string();
    }
    runes[..limit].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_start_y_snapshot() {
        let dir = crate::tests_support::temp_dir("empleo");
        let base = std::path::PathBuf::from(dir.clone());
        let store = EmpleoStore::with_path(base.join("empleo").join("empleo.json"));
        store.start();
        let state = store.snapshot();
        assert!(state.applications.is_empty());
        let mut with_profile = state.clone();
        with_profile.profile.name = "Ana".to_string();
        with_profile.profile.skills = vec!["rust".to_string()];
        with_profile.applications.push(EmpleoApplication {
            id: "e1".to_string(),
            title: "Dev".to_string(),
            status: STATUS_INTERESADA.to_string(),
            ..Default::default()
        });
        store.replace(with_profile).unwrap();
        drop(store);
        let store2 = EmpleoStore::with_path(base.join("empleo").join("empleo.json"));
        store2.start();
        let again = store2.snapshot();
        assert_eq!(again.profile.name, "Ana");
        assert_eq!(again.applications.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_normalize_status() {
        assert_eq!(normalize_status("APLICAR"), "aplicar");
        assert_eq!(normalize_status("discarded"), "descartada");
        assert_eq!(normalize_status("lo que sea"), "interesada");
    }

    #[test]
    fn test_truncate_runes() {
        assert_eq!(truncate_runes("hola", 80), "hola");
        assert_eq!(truncate_runes("hola", 2), "ho");
        assert_eq!(truncate_runes("hola", 0), "");
    }
}
