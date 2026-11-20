//! Almacén de proyectos (`projects.json` bajo `%APPDATA%\Estarus\projects`),
//! port 1:1 de `projects.go`. Los métodos del `App` se portan como métodos del
//! store (la indirección del bridge llega en F8).

use std::path::PathBuf;
use std::sync::RwLock;

use crate::stores::{data_dir, truncate_runes};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub accent: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub working_dir: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo_url: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ProjectCreateRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub working_dir: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ProjectUpdateRequest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub working_dir: String,
}

pub struct ProjectStore {
    data_dir: PathBuf,
    pub data_path: PathBuf,
    items: RwLock<Vec<Project>>,
}

/// Paridá de `normalizeProjectAccent`.
pub fn normalize_project_accent(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        "coral" => "coral".to_string(),
        "mint" => "mint".to_string(),
        "amber" => "amber".to_string(),
        _ => "violet".to_string(),
    }
}

/// Paridá de `normalizeProjectModules`.
pub fn normalize_project_modules(values: &[String]) -> Vec<String> {
    let allowed = [
        "leads",
        "video",
        "ai",
        "home",
        "automations",
        "lab",
        "sparkdash",
        "bench",
        "library",
        "empleo",
    ];
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let v = value.trim().to_lowercase();
        if !allowed.contains(&v.as_str()) || seen.contains(&v) {
            continue;
        }
        seen.push(v.clone());
        out.push(v);
    }
    out
}

impl ProjectStore {
    /// Paridá de `newProjectStore`.
    pub fn new() -> Self {
        let dir = data_dir().join("projects");
        Self {
            data_path: dir.join("projects.json"),
            data_dir: dir,
            items: RwLock::new(Vec::new()),
        }
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            data_path: dir.join("projects.json"),
            data_dir: dir,
            items: RwLock::new(Vec::new()),
        }
    }

    /// Paridá de `start`.
    pub fn start(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(payload) = std::fs::read(&self.data_path) {
            if let Ok(items) = serde_json::from_slice::<Vec<Project>>(&payload) {
                *self.items.write().unwrap() = items;
            }
        }
    }

    fn save_locked(&self, items: &[Project]) -> Result<(), String> {
        let payload = serde_json::to_vec_pretty(items).map_err(|e| e.to_string())?;
        std::fs::write(&self.data_path, payload).map_err(|e| e.to_string())
    }

    /// Paridá de `GetProjects`.
    pub fn get_projects(&self) -> Vec<Project> {
        self.items.read().unwrap().clone()
    }

    /// Paridá de `CreateProject`.
    pub fn create_project(&self, request: &ProjectCreateRequest) -> Result<Project, String> {
        let name = request.name.trim().to_string();
        if name.is_empty() {
            return Err("el proyecto necesita un nombre".to_string());
        }
        let now = crate::stores::now_rfc3339();
        let project = Project {
            id: format!(
                "project-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
            name: truncate_runes(&name, 80),
            description: truncate_runes(request.description.trim(), 280),
            accent: normalize_project_accent(&request.accent),
            modules: normalize_project_modules(&request.modules),
            notes: request.notes.trim().to_string(),
            session_id: request.session_id.trim().to_string(),
            working_dir: request.working_dir.trim().to_string(),
            repo_url: String::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        let mut items = self.items.write().unwrap();
        items.insert(0, project.clone());
        self.save_locked(&items)?;
        Ok(project)
    }

    /// Paridá de `UpdateProject`.
    pub fn update_project(&self, request: &ProjectUpdateRequest) -> Result<Project, String> {
        let id = request.id.trim().to_string();
        if id.is_empty() {
            return Err("falta el identificador del proyecto".to_string());
        }
        let name = request.name.trim().to_string();
        if name.is_empty() {
            return Err("el proyecto necesita un nombre".to_string());
        }
        let mut items = self.items.write().unwrap();
        for index in 0..items.len() {
            if items[index].id != id {
                continue;
            }
            items[index].name = truncate_runes(&name, 80);
            items[index].description = truncate_runes(request.description.trim(), 280);
            items[index].accent = normalize_project_accent(&request.accent);
            items[index].modules = normalize_project_modules(&request.modules);
            items[index].notes = request.notes.trim().to_string();
            if !request.session_id.trim().is_empty() {
                items[index].session_id = request.session_id.trim().to_string();
            }
            items[index].working_dir = request.working_dir.trim().to_string();
            items[index].updated_at = crate::stores::now_rfc3339();
            let updated = items[index].clone();
            self.save_locked(&items)?;
            return Ok(updated);
        }
        Err("no se encontró el proyecto".to_string())
    }

    /// `ImportGitHubProject` enlaza el repo clonado: fija RepoURL y el sello.
    pub fn set_project_repo_url(&self, id: &str, repo_url: &str) -> Result<Project, String> {
        let mut items = self.items.write().unwrap();
        for index in 0..items.len() {
            if items[index].id == id {
                items[index].repo_url = repo_url.to_string();
                items[index].updated_at = crate::stores::now_rfc3339();
                let updated = items[index].clone();
                self.save_locked(&items)?;
                return Ok(updated);
            }
        }
        Err("no se encontró el proyecto".to_string())
    }

    /// Paridá de `EnsureProjectForSession`.
    pub fn ensure_project_for_session(
        &self,
        session_id: &str,
        title: &str,
        working_dir: &str,
    ) -> Result<Project, String> {
        let session_id = session_id.trim().to_string();
        if session_id.is_empty() {
            return Err("falta la sesión".to_string());
        }
        let mut title = truncate_runes(title.trim(), 80);
        if title.is_empty() {
            title = "Conversación".to_string();
        }
        let working_dir = working_dir.trim().to_string();
        let now = crate::stores::now_rfc3339();
        let mut items = self.items.write().unwrap();
        for index in 0..items.len() {
            if items[index].session_id != session_id {
                continue;
            }
            if !title.is_empty()
                && (items[index].name.is_empty()
                    || items[index].description == "Conversación iniciada desde Nuevo")
            {
                items[index].name = title.clone();
            }
            if !working_dir.is_empty() {
                items[index].working_dir = working_dir.clone();
            }
            items[index].updated_at = now.clone();
            let updated = items[index].clone();
            self.save_locked(&items)?;
            return Ok(updated);
        }
        let project = Project {
            id: format!(
                "project-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
            name: title,
            description: "Conversación iniciada desde Nuevo".to_string(),
            accent: "violet".to_string(),
            modules: vec!["ai".to_string(), "home".to_string()],
            notes: String::new(),
            session_id: session_id.clone(),
            working_dir,
            repo_url: String::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        items.insert(0, project.clone());
        self.save_locked(&items)?;
        Ok(project)
    }

    /// Paridá de `clearProjectSessionLinks`.
    pub fn clear_project_session_links(&self, session_id: &str) {
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return;
        }
        let mut items = self.items.write().unwrap();
        let mut changed = false;
        let now = crate::stores::now_rfc3339();
        for index in 0..items.len() {
            if items[index].session_id != session_id {
                continue;
            }
            items[index].session_id = String::new();
            items[index].updated_at = now.clone();
            changed = true;
        }
        if changed {
            let _ = self.save_locked(&items);
        }
    }

    /// Paridá de `DeleteProject`.
    pub fn delete_project(&self, id: &str) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("falta el identificador del proyecto".to_string());
        }
        let mut items = self.items.write().unwrap();
        let mut next: Vec<Project> = Vec::with_capacity(items.len());
        let mut found = false;
        for item in items.iter() {
            if item.id == id {
                found = true;
                continue;
            }
            next.push(item.clone());
        }
        if !found {
            return Err("no se encontró el proyecto".to_string());
        }
        *items = next;
        self.save_locked(&items)
    }
}

impl Default for ProjectStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectStore {
    /// Paridá de `projectByID` (pure_bridge.go:1196).
    pub fn project_by_id(&self, id: &str) -> Option<Project> {
        self.items
            .read()
            .unwrap()
            .iter()
            .find(|p| p.id == id)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> ProjectStore {
        ProjectStore::with_dir(std::path::PathBuf::from(crate::tests_support::temp_dir(
            "projects",
        )))
    }

    #[test]
    fn test_normalize_project_accent_y_modulos() {
        assert_eq!(normalize_project_accent(" coral "), "coral");
        assert_eq!(normalize_project_accent("Mint"), "mint");
        assert_eq!(normalize_project_accent("AMBER"), "amber");
        assert_eq!(normalize_project_accent("lo que sea"), "violet");
        let mods: Vec<String> = vec![
            " AI ".to_string(),
            "ai".to_string(),
            "lab".to_string(),
            "no-existe".to_string(),
        ];
        let got = normalize_project_modules(&mods);
        assert_eq!(got, vec!["ai".to_string(), "lab".to_string()]);
    }

    #[test]
    fn test_create_project_valida_y_normaliza() {
        let s = store();
        assert_eq!(
            s.create_project(&ProjectCreateRequest {
                ..Default::default()
            })
            .err()
            .unwrap(),
            "el proyecto necesita un nombre"
        );
        let p = s
            .create_project(&ProjectCreateRequest {
                name: "  Mi Proyecto  ".to_string(),
                description: "desc".to_string(),
                accent: "coral".to_string(),
                modules: vec!["ai".to_string()],
                ..Default::default()
            })
            .unwrap();
        assert!(p.id.starts_with("project-"));
        assert_eq!(p.name, "Mi Proyecto");
        assert_eq!(p.accent, "coral");
        assert!(!p.created_at.is_empty() && !p.updated_at.is_empty());
        // El nuevo va al frente.
        let items = s.get_projects();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, p.id);
    }

    #[test]
    fn test_update_project_y_delete() {
        let s = store();
        let p = s
            .create_project(&ProjectCreateRequest {
                name: "uno".to_string(),
                ..Default::default()
            })
            .unwrap();
        // Falta el id.
        assert_eq!(
            s.update_project(&ProjectUpdateRequest {
                name: "dos".to_string(),
                ..Default::default()
            })
            .err()
            .unwrap(),
            "falta el identificador del proyecto"
        );
        let upd = s
            .update_project(&ProjectUpdateRequest {
                id: p.id.clone(),
                name: "dos".to_string(),
                accent: "mint".to_string(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(upd.name, "dos");
        assert_eq!(upd.accent, "mint");
        // No encontrado.
        assert_eq!(
            s.update_project(&ProjectUpdateRequest {
                id: "naide".to_string(),
                name: "x".to_string(),
                ..Default::default()
            })
            .err()
            .unwrap(),
            "no se encontró el proyecto"
        );
        // Borrado: no encontrado primero, luego bien.
        assert_eq!(
            s.delete_project("naide").err().unwrap(),
            "no se encontró el proyecto"
        );
        s.delete_project(&p.id).unwrap();
        assert!(s.get_projects().is_empty());
    }

    #[test]
    fn test_ensure_project_for_session_y_clear_links() {
        let s = store();
        assert_eq!(
            s.ensure_project_for_session("", "t", "").err().unwrap(),
            "falta la sesión"
        );
        let p = s
            .ensure_project_for_session("sess-1", "Mi chat", "C:\\wr")
            .unwrap();
        assert_eq!(p.name, "Mi chat");
        assert_eq!(p.description, "Conversación iniciada desde Nuevo");
        assert_eq!(p.modules, vec!["ai".to_string(), "home".to_string()]);
        assert_eq!(p.working_dir, "C:\\wr");
        // Segunda llamada con el mismo session_id: actualiza, no duplica.
        let p2 = s
            .ensure_project_for_session("sess-1", "Otro título", "")
            .unwrap();
        assert_eq!(p2.id, p.id);
        assert_eq!(p2.name, "Otro título");
        assert_eq!(s.get_projects().len(), 1);
        // Clear links vacía el session_id.
        s.clear_project_session_links("sess-1");
        assert!(s.get_projects()[0].session_id.is_empty());
        s.clear_project_session_links("");
    }

    #[test]
    fn test_project_by_id_y_persistencia() {
        let dir = std::path::PathBuf::from(crate::tests_support::temp_dir("projects_persist"));
        let s = ProjectStore::with_dir(dir.clone());
        let p = s
            .create_project(&ProjectCreateRequest {
                name: "persist".to_string(),
                ..Default::default()
            })
            .unwrap();
        // El JSON queda en disco y un store nuevo lo lee.
        assert!(s.data_path.exists());
        let s2 = ProjectStore::with_dir(dir);
        s2.start();
        assert_eq!(s2.project_by_id(&p.id).unwrap().name, "persist");
        assert!(s2.project_by_id("naide").is_none());
    }
}
