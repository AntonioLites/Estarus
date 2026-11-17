//! Instrucciones del usuario (AGENTS.md): un archivo opcional en
//! `%APPDATA%\Estarus\AGENTS.md` que se inyecta al system prompt, al estilo
//! ZCode (nota 12). Sin archivo = sin sección extra.

use std::path::PathBuf;
use std::sync::RwLock;

use crate::stores::data_dir;

pub struct InstructionsStore {
    data_dir: PathBuf,
    path: PathBuf,
    text: RwLock<String>,
}

impl InstructionsStore {
    /// Paridá de `newInstructionsStore`.
    pub fn new() -> Self {
        let dir = data_dir();
        Self {
            data_dir: dir.clone(),
            path: dir.join("AGENTS.md"),
            text: RwLock::new(String::new()),
        }
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        let path = dir.join("AGENTS.md");
        Self {
            data_dir: dir,
            path,
            text: RwLock::new(String::new()),
        }
    }

    /// Paridá de `start`: crea la carpeta y lee el archivo.
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(raw) = std::fs::read_to_string(&self.path) {
            *self.text.write().unwrap() = raw.trim().to_string();
        }
    }

    /// Paridá de `content`.
    pub fn content(&self) -> String {
        self.text.read().unwrap().clone()
    }

    /// Paridá de `save`.
    pub fn save(&self, text: &str) -> Result<(), String> {
        let trimmed = text.trim().to_string();
        std::fs::write(&self.path, &trimmed).map_err(|e| e.to_string())?;
        *self.text.write().unwrap() = trimmed;
        Ok(())
    }

    /// Paridá de `OpenUserInstructions` sin la parte del sistema operativo
    /// (abrir el editor es tarea del puente de `src-tauri`): crea el archivo
    /// si no existe y devuelve la ruta.
    pub fn ensure_file(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        if std::fs::metadata(&self.path).is_err() {
            std::fs::write(&self.path, self.content()).map_err(|e| e.to_string())?;
        }
        Ok(self.path.clone())
    }
}

impl Default for InstructionsStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Paridá de `userInstructionsBlock` (método del App en Go): la sección para
/// el prompt, vacía si no hay contenido.
pub fn user_instructions_block(content: &str) -> String {
    if content.trim().is_empty() {
        return String::new();
    }
    format!("# Instrucciones del usuario\n{}", content.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_instructions_save_y_block() {
        let dir = temp_dir("instr");
        let s = InstructionsStore::with_dir(std::path::PathBuf::from(&dir));
        s.start();
        assert_eq!(s.content(), "");
        assert_eq!(user_instructions_block(""), "");
        s.save("  mis reglas  ").unwrap();
        assert_eq!(s.content(), "mis reglas");
        assert_eq!(
            user_instructions_block(&s.content()),
            "# Instrucciones del usuario\nmis reglas"
        );
        // Un store nuevo sobre el mismo fichero lee lo guardado.
        let s2 = InstructionsStore::with_dir(std::path::PathBuf::from(&dir));
        s2.start();
        assert_eq!(s2.content(), "mis reglas");
        // ensure_file crea el AGENTS.md si no existe.
        let p = s2.ensure_file().unwrap();
        assert!(p.exists());
    }
}
