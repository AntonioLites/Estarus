//! computer_use_store — botón maestro de «Control del ordenador» (refino
//! 0.0.81). El consentimiento del usuario es ESTE interruptor: con OFF las 11
//! tools de escritorio no se inyectan en el wire; con ON actúan directamente.
//! Persistido en `%APPDATA%\Estarus\computer_use.json`; default OFF.

use std::path::PathBuf;
use std::sync::RwLock;

use crate::stores::data_dir;

pub struct ComputerUseStore {
    path: PathBuf,
    enabled: RwLock<bool>,
}

impl ComputerUseStore {
    /// Paridá de `newComputerUseStore`: `%APPDATA%\Estarus\computer_use.json`.
    pub fn new() -> Self {
        Self {
            path: data_dir().join("computer_use.json"),
            enabled: RwLock::new(false),
        }
    }

    /// Ruta del almacén (los tests de Go la comparan contra `t.TempDir()`).
    pub fn data_path(&self) -> &std::path::Path {
        &self.path
    }

    /// Constructor con ruta explícita (para tests, equivalente al APPDATA
    /// apuntado a Temp).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            enabled: RwLock::new(false),
        }
    }

    /// Paridá de `start`: lee el JSON si existe (sin fichero: default OFF).
    pub fn start(&self) {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        #[derive(serde::Deserialize)]
        struct Doc {
            #[serde(default)]
            enabled: bool,
        }
        if let Ok(doc) = serde_json::from_slice::<Doc>(&raw) {
            *self.enabled.write().unwrap() = doc.enabled;
        }
    }

    /// Paridá de `isEnabled`.
    pub fn is_enabled(&self) -> bool {
        *self.enabled.read().unwrap()
    }

    /// Paridá de `setEnabled`: persiste `{ "enabled": bool }` con indentación.
    pub fn set_enabled(&self, on: bool) -> Result<(), String> {
        *self.enabled.write().unwrap() = on;
        let mut doc = serde_json::Map::new();
        doc.insert("enabled".to_string(), serde_json::Value::Bool(on));
        let raw = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&self.path, raw).map_err(|e| e.to_string())
    }
}

impl Default for ComputerUseStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_computer_use_persistencia() {
        let dir = temp_dir("cu_store");
        let s =
            ComputerUseStore::with_path(std::path::PathBuf::from(&dir).join("computer_use.json"));
        assert!(!s.is_enabled(), "default OFF");
        // start sin fichero: sigue OFF.
        s.start();
        assert!(!s.is_enabled());
        // set ON persiste.
        s.set_enabled(true).unwrap();
        assert!(s.is_enabled());
        // Un store nuevo sobre el mismo JSON lee el ON.
        let s2 =
            ComputerUseStore::with_path(std::path::PathBuf::from(&dir).join("computer_use.json"));
        s2.start();
        assert!(s2.is_enabled());
        // Y OFF de nuevo.
        s2.set_enabled(false).unwrap();
        s2.start();
        assert!(!s2.is_enabled());
    }
}
