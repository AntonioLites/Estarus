//! Skills (SKILL.md), port 1:1 de `skills_store.go`. Cada skill es una
//! carpeta con un `SKILL.md` (frontmatter flat `name`/`description`/
//! `when_to_use`). El body se para solo a demanda (progressive disclosure,
//! nota 12): el prompt ofrece solo nombre/descripción/cuándo-usarla y el
//! agente llama read_skill para el resto. Se descubre en dos raíces:
//! `%APPDATA%\Estarus\skills` (del usuario) y
//! `modules/leads/engine/skills` empaquetadas con la app; la raíz del
//! usuario tiene prioridad sobre la empaquetada con el mismo nombre.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::stores::commands::parse_flat_frontmatter;

/// `skillsSuggestHint` dice «¿quisiste decir X?» si alguna skill instalada está
/// cerca del nombre pedido (d152d68a: «Skill no encontrada» dejó al modelo tres
/// turnos dando vueltas). Es opcional; vacío = no sugerir.
pub fn skills_suggest_hint(catalog: &[SkillInfo], wanted: &str) -> String {
    let w = wanted.trim().to_lowercase();
    if w.is_empty() || catalog.is_empty() {
        return String::new();
    }
    let mut best = String::new();
    let mut best_d = 1 << 20;
    for s in catalog {
        let d = levenshtein_fold(&w, &s.name.to_lowercase());
        if d < best_d {
            best = s.name.clone();
            best_d = d;
        }
    }
    // Solo se sugiere si está cerca: ≤55 % del nombre más largo entre los dos.
    if best.is_empty() {
        return String::new();
    }
    let mut max_len = w.chars().count();
    let n = best.chars().count();
    if n > max_len {
        max_len = n;
    }
    if best_d * 100 > max_len * 55 {
        return String::new();
    }
    format!(" ¿Quisiste decir «{best}\"?")
}

/// Paridá de `levenshteinFold`.
pub fn levenshtein_fold(a: &str, b: &str) -> usize {
    let ar: Vec<char> = a.chars().collect();
    let br: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=br.len()).collect();
    let mut cur: Vec<usize> = vec![0; br.len() + 1];
    for i in 1..=ar.len() {
        cur[0] = i;
        for j in 1..=br.len() {
            let cost = if ar[i - 1] == br[j - 1] { 0 } else { 1 };
            cur[j] = (cur[j - 1] + 1).min((prev[j] + 1).min(prev[j - 1] + cost));
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[br.len()]
}

/// Paridá de `ErrSkillNotFound` (mensaje del error de Go).
pub const ERR_SKILL_NOT_FOUND: &str = "skill no encontrada";

/// `SkillInfo` describe una skill descubierta (SKILL.md). El body se para solo
/// a demanda (progressive disclosure, nota 12).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when_to_use: String,
    pub path: String,
    pub source: String,
}

pub const SKILL_SOURCE_USER: &str = "user";
pub const SKILL_SOURCE_BUNDLED: &str = "bundled";
pub const SKILL_SOURCE_PLUGIN: &str = "plugin";

/// `skillsStore` descubre skills en dos raíces: `%APPDATA%\Estarus\skills`
/// (del usuario) y `modules/leads/engine/skills` (empaquetadas con la app).
pub struct SkillsStore {
    user_dir: PathBuf,
    skills: RwLock<HashMap<String, SkillInfo>>,
}

impl SkillsStore {
    /// Paridá de `newSkillsStore`: `%APPDATA%\Estarus\skills`.
    pub fn new() -> Self {
        Self {
            user_dir: crate::stores::data_dir().join("skills"),
            skills: RwLock::new(HashMap::new()),
        }
    }

    /// Constructor con la raíz de skills del usuario explícita (paridá del
    /// acceso directo a `s.userDir` en los tests de Go).
    pub fn with_dir(user_dir: PathBuf) -> Self {
        Self {
            user_dir,
            skills: RwLock::new(HashMap::new()),
        }
    }

    /// Raíz de skills del usuario (los tests de Go la comparan contra Temp).
    pub fn user_dir(&self) -> &Path {
        &self.user_dir
    }

    /// Inyecta una skill directa al mapa (paridá del acceso directo de campo
    /// `s.skills` en los tests de Go; la clave es el nombre en minúsculas,
    /// como en `scanRoot`).
    pub fn insert(&self, info: SkillInfo) {
        self.skills
            .write()
            .unwrap()
            .insert(info.name.to_lowercase(), info);
    }

    /// Paridá de `start`: bundled, raíces de plugins, y por último la raíz del
    /// usuario (que gana).
    pub fn start(&self, plugin_roots: &[PathBuf]) {
        if let Some(root) = find_bundled_skills_root() {
            self.scan_root(&root, SKILL_SOURCE_BUNDLED);
        }
        for root in plugin_roots {
            self.scan_root(root, SKILL_SOURCE_PLUGIN);
        }
        let _ = std::fs::create_dir_all(&self.user_dir);
        self.scan_root(&self.user_dir, SKILL_SOURCE_USER);
    }

    /// Paridá de `scanPluginRoots`: resincroniza dirs de skills aportados por
    /// plugins (runtime).
    pub fn scan_plugin_roots(&self, roots: &[PathBuf]) {
        for root in roots {
            self.scan_root(root, SKILL_SOURCE_PLUGIN);
        }
    }

    /// Paridá de `scanRoot`: explora root/<skill>/SKILL.md y registra cada
    /// skill válida. La raíz del usuario se escanea la última para que tenga
    /// prioridad por nombre.
    pub fn scan_root(&self, root: &Path, source: &str) {
        let entries = match std::fs::read_dir(root) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let skill_path = root.join(entry.file_name()).join("SKILL.md");
            let raw = match std::fs::read(&skill_path) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let raw = String::from_utf8_lossy(&raw).to_string();
            let (name, description, when_to_use) = parse_skill_frontmatter(&raw);
            if name.is_empty() || description.is_empty() {
                continue;
            }
            if description.chars().count() > 1024 {
                continue;
            }
            let info = SkillInfo {
                name,
                description,
                when_to_use,
                path: skill_path.to_string_lossy().to_string(),
                source: source.to_string(),
            };
            let key = info.name.to_lowercase();
            let mut skills = self.skills.write().unwrap();
            if let Some(existing) = skills.get(&key) {
                if existing.source == SKILL_SOURCE_USER {
                    continue;
                }
            }
            skills.insert(key, info);
        }
    }

    /// Paridá de `list`: catálogo ordenado por nombre (sin distinguir
    /// mayúsculas).
    pub fn list(&self) -> Vec<SkillInfo> {
        let skills = self.skills.read().unwrap();
        let mut infos: Vec<SkillInfo> = skills.values().cloned().collect();
        infos.sort_by_key(|a| a.name.to_lowercase());
        infos
    }

    /// Paridá de `read`: el body de SKILL.md a demanda (progressive
    /// disclosure). Err = `ErrSkillNotFound` o el error de lectura.
    pub fn read(&self, name: &str) -> Result<(SkillInfo, String), String> {
        let key = name.trim().to_lowercase();
        let info = {
            let skills = self.skills.read().unwrap();
            match skills.get(&key) {
                Some(info) => info.clone(),
                None => return Err(ERR_SKILL_NOT_FOUND.to_string()),
            }
        };
        let body = std::fs::read_to_string(&info.path).map_err(|e| e.to_string())?;
        Ok((info, body))
    }
}

impl Default for SkillsStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Paridá de `parseSkillFrontmatter`: frontmatter flat estilo nota 12 (líneas
/// `key: value`, definido en commands.rs). Solo interesan
/// name/description/when_to_use; el resto se ignora.
pub fn parse_skill_frontmatter(raw: &str) -> (String, String, String) {
    let values = parse_flat_frontmatter(raw);
    (
        values.get("name").cloned().unwrap_or_default(),
        values.get("description").cloned().unwrap_or_default(),
        values.get("when_to_use").cloned().unwrap_or_default(),
    )
}

/// Paridá de `findBundledSkillsRoot`: localiza la raíz de skills empaquetadas
/// con la app (desde el ejecutable o el directorio de trabajo), igual que
/// `findLabModule`.
pub fn find_bundled_skills_root() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(
                dir.join("modules")
                    .join("leads")
                    .join("engine")
                    .join("skills"),
            );
            candidates.push(
                dir.join("..")
                    .join("modules")
                    .join("leads")
                    .join("engine")
                    .join("skills"),
            );
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("modules")
                    .join("leads")
                    .join("engine")
                    .join("skills"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("modules")
                .join("leads")
                .join("engine")
                .join("skills"),
        );
        candidates.push(
            cwd.join("..")
                .join("modules")
                .join("leads")
                .join("engine")
                .join("skills"),
        );
        candidates.push(
            cwd.join("..")
                .join("..")
                .join("modules")
                .join("leads")
                .join("engine")
                .join("skills"),
        );
        candidates.push(
            cwd.join("..")
                .join("..")
                .join("..")
                .join("modules")
                .join("leads")
                .join("engine")
                .join("skills"),
        );
    }
    candidates.into_iter().find(|path| path.is_dir())
}

/// Paridá de `App.ListSkills`: el catálogo completo (vacío sin store).
pub fn list_skills(skills: Option<&SkillsStore>) -> Vec<SkillInfo> {
    match skills {
        Some(store) => store.list(),
        None => Vec::new(),
    }
}

/// Paridá de `App.ReadSkill`: el body del SKILL.md (o "") sin error: la UI
/// solo muestra contenido; la herramienta read_skill usa el método interno
/// para errores.
pub fn read_skill(skills: Option<&SkillsStore>, name: &str) -> String {
    match skills {
        Some(store) => store.read(name).map(|(_, body)| body).unwrap_or_default(),
        None => String::new(),
    }
}

/// Paridá de `App.skillsPromptBlock` (agent_tools.go): lista las skills
/// disponibles para el system prompt; la descripción de read_skill remite a
/// esta sección «### Skills», así que debe viajar siempre que la sesión tenga
/// skills.
pub fn skills_prompt_block(skills: Option<&SkillsStore>) -> String {
    let catalog = list_skills(skills);
    if catalog.is_empty() {
        return String::new();
    }
    let mut b = String::from("### Skills\n");
    b.push_str("Skills disponibles (lee el body con read_skill si una te sirve para la tarea):\n");
    for skill in &catalog {
        b.push_str("- ");
        b.push_str(&skill.name);
        b.push_str(" — ");
        let mut detail = crate::stores::truncate_runes(&skill.when_to_use, 250);
        if detail.is_empty() {
            detail = crate::stores::truncate_runes(&skill.description, 180);
        }
        b.push_str(&detail);
        b.push('\n');
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// newTestSkillsStore: store con la raíz del usuario en Temp.
    fn new_test_skills_store(tag: &str) -> SkillsStore {
        let dir = crate::tests_support::temp_dir(tag);
        SkillsStore::with_dir(PathBuf::from(&dir).join("user-skills"))
    }

    /// scaffoldSkill: crea base/<name>/SKILL.md con el frontmatter pedido.
    fn scaffold_skill(base: &Path, name: &str, description: &str, when_to_use: &str) {
        let skill_dir = base.join(name);
        std::fs::create_dir_all(&skill_dir).unwrap();
        let mut front = format!("---\nname: {name}\n");
        if !description.is_empty() {
            front.push_str(&format!("description: {description}\n"));
        }
        if !when_to_use.is_empty() {
            front.push_str(&format!("when_to_use: {when_to_use}\n"));
        }
        front.push_str(&format!("---\n\n# {name}\n\nBody of {name}.\n"));
        std::fs::write(skill_dir.join("SKILL.md"), front).unwrap();
    }

    // — skills_store_test.go —

    #[test]
    fn test_parse_skill_frontmatter_flat() {
        let raw = "---\nname: demo-skill\ndescription: A short description of the skill.\nwhen_to_use: Use for demo requests.\n---\n# Demo";
        let (name, description, when_to_use) = parse_skill_frontmatter(raw);
        assert_eq!(name, "demo-skill", "name={name:?}");
        assert_eq!(
            description, "A short description of the skill.",
            "description={description:?}"
        );
        assert_eq!(
            when_to_use, "Use for demo requests.",
            "when_to_use={when_to_use:?}"
        );
    }

    #[test]
    fn test_parse_skill_frontmatter_folded_description() {
        let raw = "---\nname: folded-skill\ndescription: >\n  Two sentences about the skill.\n  It keeps going on the next line.\n---\n# Folded";
        let (name, description, _) = parse_skill_frontmatter(raw);
        assert_eq!(name, "folded-skill", "name={name:?}");
        let want = "Two sentences about the skill. It keeps going on the next line.";
        assert_eq!(description, want, "desc folded incorrecta: {description:?}");
    }

    #[test]
    fn test_scan_root_discards_invalid_skills() {
        let base = PathBuf::from(crate::tests_support::temp_dir("skills_invalidas"));
        scaffold_skill(&base, "valid", "Una skill válida.", "Use when needed.");
        scaffold_skill(&base, "unnamed", "", ""); // falta description -> descartada
        let nameless = base.join("nameless");
        std::fs::create_dir_all(&nameless).unwrap();
        std::fs::write(
            nameless.join("SKILL.md"),
            "---\ndescription: sin nombre\n---\n",
        )
        .unwrap(); // falta name
        scaffold_skill(&base, "long", &"x".repeat(1100), ""); // description > 1024

        let s = new_test_skills_store("skills_invalidas_store");
        s.scan_root(&base, SKILL_SOURCE_USER);
        let infos = s.list();
        assert!(
            infos.len() == 1,
            "espera 1 skill válida, se obtuvo {}: {:?}",
            infos.len(),
            infos
        );
        assert_eq!(
            infos[0].name, "valid",
            "la skill sobreviviente debería ser valid"
        );
        assert_eq!(infos[0].source, SKILL_SOURCE_USER, "source");
    }

    #[test]
    fn test_skills_store_read_on_demand() {
        let base = PathBuf::from(crate::tests_support::temp_dir("skills_lectura"));
        scaffold_skill(&base, "demo", "Una skill de demostración.", "Para pruebas.");
        let s = new_test_skills_store("skills_lectura_store");
        s.scan_root(&base, SKILL_SOURCE_USER);

        let infos = s.list();
        assert!(
            infos.len() == 1 && infos[0].name == "demo",
            "lista inesperada: {infos:?}"
        );
        let (info, body) = s.read("demo").expect("read");
        assert!(body.contains("Body of demo"), "body incompleto: {body:?}");
        assert!(
            s.read("no-existe").is_err(),
            "debería fallar para skill desconocida"
        );
        assert_eq!(info.name, "demo", "info.name");
    }

    #[test]
    fn test_user_skill_overrides_bundled() {
        let bundled = PathBuf::from(crate::tests_support::temp_dir("skills_bundled"));
        scaffold_skill(
            &bundled,
            "shared",
            "Descripción empaquetada.",
            "Bundled use.",
        );
        let user = PathBuf::from(crate::tests_support::temp_dir("skills_user"));
        scaffold_skill(&user, "shared", "Descripción del usuario.", "");

        let s = new_test_skills_store("skills_override");
        s.scan_root(&bundled, SKILL_SOURCE_BUNDLED);
        s.scan_root(&user, SKILL_SOURCE_USER);

        let infos = s.list();
        assert!(
            infos.len() == 1,
            "espera 1 (el mismo nombre), se obtuvo {}",
            infos.len()
        );
        assert!(
            infos[0].description.contains("del usuario"),
            "la versión del usuario debería prevalecer: {:?}",
            infos[0]
        );
        assert_eq!(infos[0].source, SKILL_SOURCE_USER, "source");
    }

    // TestReadSkillToolDispatch (Go): la herramienta read_skill del agente
    // (`executeNativeToolContext`) llega con el subsistema de tools en F8.

    #[test]
    fn test_skills_prompt_block_lists_skills() {
        let base = PathBuf::from(crate::tests_support::temp_dir("skills_prompt"));
        scaffold_skill(
            &base,
            "demo",
            "Una skill de demostración.",
            "Usa-la para pruebas.",
        );
        let s = new_test_skills_store("skills_prompt_store");
        s.scan_root(&base, SKILL_SOURCE_USER);

        let bundle = skills_prompt_block(Some(&s));
        assert!(
            bundle.contains("### Skills"),
            "bloque sin la sección Skills:\n{bundle}"
        );
        assert!(
            bundle.contains("- demo —"),
            "bloque sin la skill listada:\n{bundle}"
        );
        assert!(
            bundle.contains("read_skill"),
            "bloque sin mención de read_skill:\n{bundle}"
        );
        // Sin skills no viaja texto sobrante (el prompt queda limpio).
        let empty = skills_prompt_block(None);
        assert!(
            empty.is_empty(),
            "sin skills el bloque debería ser vacío, got {empty:?}"
        );
    }

    #[test]
    fn test_bundled_seed_skill_discovered() {
        // Go: t.Skip cuando la raíz empaquetada no está a mano.
        let Some(root) = find_bundled_skills_root() else {
            return; // raíz de skills empaquetadas no encontrada; skip
        };
        let s = SkillsStore::new();
        s.scan_root(&root, SKILL_SOURCE_BUNDLED);
        let infos = s.list();
        let seed = infos.iter().find(|i| i.name == "google-maps-scraper");
        let seed = seed.expect("semilla google-maps-scraper no descubierta");
        assert!(
            !seed.description.trim().is_empty(),
            "descripción de la semilla vacía"
        );
        assert!(
            seed.description.len() <= 1024,
            "descripción de la semilla supera 1024: {}",
            seed.description.len()
        );
        let (_, body) = s.read(&seed.name).expect("read semilla");
        assert!(
            body.contains("# Google Maps Scraper"),
            "el body de la semilla no lleva el encabezado:\n{body}"
        );
    }

    // — sugerencias (skillsSuggestHint) —

    #[test]
    fn test_skills_suggest_hint_cercana() {
        let catalog = vec![SkillInfo {
            name: "google-maps-scraper".to_string(),
            ..Default::default()
        }];
        assert_eq!(
            skills_suggest_hint(&catalog, "google-maps-scrapr"),
            " ¿Quisiste decir «google-maps-scraper\"?",
            "una skill cerca se sugiere"
        );
        assert!(
            skills_suggest_hint(&catalog, "zzzzzzzz").is_empty(),
            "una skill lejos no se sugiere"
        );
        assert!(
            skills_suggest_hint(&catalog, "  ").is_empty(),
            "sin nombre no se sugiere"
        );
        assert!(
            skills_suggest_hint(&[], "algo").is_empty(),
            "sin catálogo no se sugiere"
        );
    }
}
