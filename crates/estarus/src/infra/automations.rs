//! Automatizaciones, port 1:1 de
//! `Estarus/internal/estarus/infra/automations.go`.

use serde::{Deserialize, Serialize};

use crate::stores::{data_dir, format_rfc3339, now_rfc3339};

use super::scheduler_cron::{next_cron_run, valid_cron_expr};

/// Tipu d'automatización.
pub const AUTOMATION_KIND_ACTION: &str = "action";
pub const AUTOMATION_KIND_BOT: &str = "bot";

/// Entrada del historial d'execución (últimes 25).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRun {
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub message: String,
}

/// La definición completa d'una automatización.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Automation {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cron: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_runs: i64,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_run: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub next_run: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub run_count: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<AutomationRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub trigger: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action_label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated_at: String,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// El payload d'alta/edición.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub cron: String,
    #[serde(default)]
    pub max_runs: i64,
}

/// Almacén del conxuntu d'automatizaciones del usuariu.
pub struct AutomationStore {
    pub data_dir: std::path::PathBuf,
    pub data_path: std::path::PathBuf,
    pub items: Vec<Automation>,
}

impl AutomationStore {
    /// Equivalente a `NewAutomationStore`; la carpeta deriva de la ruta del JSON.
    pub fn new(data_path: std::path::PathBuf) -> Self {
        let dir = data_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        Self {
            data_dir: dir,
            data_path,
            items: Vec::new(),
        }
    }

    /// Lleer el JSON o sinón les plantíes.
    pub fn start(&mut self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(payload) = std::fs::read_to_string(&self.data_path) {
            if let Ok(items) = serde_json::from_str::<Vec<Automation>>(&payload) {
                if !items.is_empty() {
                    self.items = items;
                    self.normalize_locked();
                    return;
                }
            }
        }
        self.items = default_automations();
        self.normalize_locked();
        let _ = self.save_locked();
    }

    /// Migra datos vieyos (ensin Kind) y recalcula NextRun de los programaos.
    fn normalize_locked(&mut self) {
        for i in 0..self.items.len() {
            let item = &mut self.items[i];
            if item.kind.is_empty() {
                item.kind = AUTOMATION_KIND_ACTION.to_string();
            }
            if item.created_at.is_empty() {
                item.created_at = now_rfc3339();
            }
            // R42: la bandera Running ye del procesu que la reclamó. Si'l JSON
            // trai Running=true ye d'una execución colgada; esti Start namás
            // corre col procesu recién llevantáu.
            item.running = false;
            item.updated_at = now_rfc3339();
            if item.kind == AUTOMATION_KIND_BOT && item.prompt.trim().is_empty() {
                item.kind = AUTOMATION_KIND_ACTION.to_string();
            }
            Self::compute_next_run_into(item);
        }
    }

    /// Escribe'l JSON en discu.
    pub fn save_locked(&self) -> std::io::Result<()> {
        let payload = serde_json::to_string_pretty(&self.items).map_err(std::io::Error::other)?;
        std::fs::write(&self.data_path, payload)
    }

    /// Recalcula NextRun dende la espresión cron. Un MaxRuns algamáu
    /// (RunCount >= MaxRuns) llimpia l'horariu: queda activa pero yá non
    /// programada.
    pub fn compute_next_run_locked(&self, item: &mut Automation) {
        Self::compute_next_run_into(item);
    }

    /// El cuerpo de `compute_next_run_locked` como función asociada (ensin
    /// `&self`) pa poder llamase dende'l bucle de `normalize_locked`.
    fn compute_next_run_into(item: &mut Automation) {
        item.next_run = String::new();
        if item.cron.trim().is_empty() {
            return;
        }
        if item.max_runs > 0 && item.run_count >= item.max_runs {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(next) = next_cron_run(&item.cron, now) {
            item.next_run = format_rfc3339(next);
        }
    }
}

/// Resuelve `%APPDATA%\Estarus\automations\automations.json`.
pub fn default_data_path() -> std::path::PathBuf {
    data_dir().join("automations").join("automations.json")
}

/// Sella RFC3339 UTC (mesmu formatu que `time.Now().UTC()` en Go).
pub fn now_string() -> String {
    now_rfc3339()
}

/// Les dos plantíes de la casa.
pub fn default_automations() -> Vec<Automation> {
    let now = now_string();
    vec![
        Automation {
            id: "updates-watch".into(),
            name: "Vigilar nuevas versiones".into(),
            description:
                "Consulta el canal privado y avisa cuando hay una versión de Estarus disponible."
                    .into(),
            kind: AUTOMATION_KIND_ACTION.into(),
            action: "updates.check".into(),
            action_label: action_label_for("updates.check"),
            trigger: "Al iniciar Estarus".into(),
            enabled: true,
            created_at: now.clone(),
            updated_at: now.clone(),
            steps: vec![
                "Iniciar Estarus".into(),
                "Consultar canal HTTPS".into(),
                "Mostrar aviso".into(),
            ],
            ..Default::default()
        },
        Automation {
            id: "daily-note".into(),
            name: "Preparar nota diaria".into(),
            description:
                "Crea una nota Markdown fechada en tu Biblioteca para organizar el trabajo del día."
                    .into(),
            kind: AUTOMATION_KIND_ACTION.into(),
            action: "knowledge.daily-note".into(),
            action_label: action_label_for("knowledge.daily-note"),
            trigger: "Ejecución manual".into(),
            enabled: false,
            created_at: now.clone(),
            updated_at: now,
            steps: vec![
                "Ejecutar manualmente".into(),
                "Crear nota en Diario".into(),
                "Abrir en Biblioteca".into(),
            ],
            ..Default::default()
        },
    ]
}

/// Comprueba'l payload d'alta/edición.
pub fn validate_automation_request(req: &AutomationRequest, editing: bool) -> Result<(), String> {
    if req.name.trim().is_empty() {
        return Err("ponle un nombre a la automatización".into());
    }
    let mut kind = req.kind.trim().to_string();
    if kind.is_empty() {
        kind = AUTOMATION_KIND_ACTION.to_string();
    }
    if kind != AUTOMATION_KIND_ACTION && kind != AUTOMATION_KIND_BOT {
        return Err("tipo de automatización no reconocido (action o bot)".into());
    }
    if kind == AUTOMATION_KIND_ACTION {
        let action = req.action.trim();
        if editing && action.is_empty() {
            return Ok(()); // conserva'l valor esistente
        }
        if action != "updates.check" && action != "knowledge.daily-note" {
            return Err("acción local no compatible (updates.check o knowledge.daily-note)".into());
        }
    }
    if kind == AUTOMATION_KIND_BOT && req.prompt.trim().is_empty() {
        return Err("una automatización bot necesita un prompt".into());
    }
    if !req.cron.trim().is_empty() && !valid_cron_expr(&req.cron) {
        return Err(
            "horario cron no válido: usa 5 campos (minuto hora dia mes semana), ej. '*/20 * * * *'"
                .into(),
        );
    }
    if req.max_runs < 0 {
        return Err("el número máximo de ejecuciones no puede ser negativo".into());
    }
    Ok(())
}

/// Xenera un id únicu pa entries nuevos.
pub fn new_automation_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as i64;
    format!("auto-{}", to_base36(nanos))
}

fn to_base36(mut v: i64) -> String {
    if v == 0 {
        return "0".into();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while v > 0 {
        out.push(DIGITS[(v % 36) as usize]);
        v /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

impl Automation {
    /// La sesión nueva desde un request (el `CreateAutomation` del Go).
    pub fn from_request(request: &AutomationRequest) -> Self {
        let now = now_string();
        let mut item = Self {
            id: new_automation_id(),
            name: request.name.trim().to_string(),
            description: request.description.trim().to_string(),
            kind: request.kind.trim().to_string(),
            action: request.action.trim().to_string(),
            prompt: request.prompt.trim().to_string(),
            model: request.model.trim().to_string(),
            cron: request.cron.trim().to_string(),
            max_runs: request.max_runs,
            enabled: true,
            created_at: now.clone(),
            updated_at: now.clone(),
            ..Default::default()
        };
        item.compute_next_run_pub();
        item
    }

    /// `UpdateAutomation`: reescribe los campos del request.
    pub fn apply_request(&mut self, request: &AutomationRequest) {
        self.name = request.name.trim().to_string();
        self.description = request.description.trim().to_string();
        self.kind = request.kind.trim().to_string();
        self.action = request.action.trim().to_string();
        self.prompt = request.prompt.trim().to_string();
        self.model = request.model.trim().to_string();
        self.cron = request.cron.trim().to_string();
        self.max_runs = request.max_runs;
        self.updated_at = now_string();
    }

    /// El próximo disparo sin el mu del store.
    fn compute_next_run_pub(&mut self) {
        // compute_next_run_locked vive en el store; esta variante solo llena
        // el campo si el cron está vacío (manual).
        if self.cron.trim().is_empty() {
            self.next_run = String::new();
        }
    }
}

/// Etiqueta n'español pa'l frontend.
pub fn action_label_for(action: &str) -> String {
    match action {
        "updates.check" => "Verificar actualizaciones".to_string(),
        "knowledge.daily-note" => "Nota diaria".to_string(),
        _ => action.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{env_lock, temp_dir};

    #[test]
    fn test_new_automation_store_y_ruta_por_defectu() {
        let _lock = env_lock();
        let dir = temp_dir("automations");
        let path = std::path::Path::new(&dir).join("automations.json");
        let s = AutomationStore::new(path.clone());
        assert_eq!(s.data_path, path);
        assert_eq!(s.data_dir, std::path::Path::new(&dir));

        std::env::set_var("APPDATA", &dir);
        let got = default_data_path().to_string_lossy().replace('\\', "/");
        assert!(
            got.ends_with("Estarus/automations/automations.json"),
            "ruta por defeutu mal: {got}"
        );
        let stamped = now_string();
        assert!(
            stamped.len() == 20 && stamped.ends_with('Z'),
            "NowString nun ye RFC3339: {stamped}"
        );
    }

    #[test]
    fn test_default_automations_y_llabels() {
        let items = default_automations();
        assert_eq!(items.len(), 2, "son dos les plantíes de la casa");
        assert!(items[0].enabled, "«Vigilar nuevas versiones» vien activada");
        assert!(!items[1].enabled, "la nota diaria vien desactivada");
        for item in &items {
            assert_eq!(item.kind, AUTOMATION_KIND_ACTION);
            assert!(!item.action_label.is_empty());
            assert_eq!(item.steps.len(), 3, "plantía mal formá: {item:?}");
            assert!(!item.created_at.is_empty());
            assert!(!item.updated_at.is_empty());
        }

        assert_eq!(
            action_label_for("updates.check"),
            "Verificar actualizaciones"
        );
        assert_eq!(action_label_for("knowledge.daily-note"), "Nota diaria");
        assert_eq!(action_label_for("otra.cosa"), "otra.cosa");

        let first = new_automation_id();
        assert!(
            first.starts_with("auto-") && first.len() > 5,
            "el id tien prefuxu: {first}"
        );
        let second = new_automation_id();
        assert!(second.starts_with("auto-"), "el segundu id: {second}");
    }

    #[test]
    fn test_automation_store_start_y_migración() {
        let _lock = env_lock();
        let dir = temp_dir("autom_start");

        // Sin JSON: nacen les dos plantíes y el ficheru queda escritu.
        let nuevu_path = std::path::Path::new(&dir).join("automations.json");
        let mut nuevu = AutomationStore::new(nuevu_path.clone());
        nuevu.start();
        assert_eq!(nuevu.items.len(), 2, "ensin JSON queden les plantíes");
        assert!(nuevu_path.exists());

        // Con JSON: lléese, migra'l `kind` bueu, llimpia la bandera Running
        // colgada y recalcula NextRun del programáu.
        let vieyu = std::path::Path::new(&dir).join("viejo.json");
        let payload = r#"[{"id":"a","name":"Vixía","cron":"*/20 * * * *","running":true},{"id":"b","name":"Bot sin prompt","kind":"bot","prompt":"  "}]"#;
        std::fs::write(&vieyu, payload).unwrap();
        let mut s = AutomationStore::new(vieyu.clone());
        s.start();
        assert_eq!(s.items.len(), 2, "teníen de lleese dos entries");
        assert_eq!(s.items[0].kind, AUTOMATION_KIND_ACTION);
        assert!(!s.items[0].running, "la bandera Running llimpiase");
        assert!(
            !s.items[0].next_run.is_empty(),
            "el cron tien que calcular NextRun"
        );
        assert_eq!(
            s.items[1].kind, AUTOMATION_KIND_ACTION,
            "un bot ensin prompt degrada a action"
        );

        // SaveLocked reescribe lo que hai en memoria.
        s.items[0].name = "Vixía reescrita".into();
        s.save_locked().unwrap();
        let otru = AutomationStore::new(vieyu.clone());
        let mut otru = otru;
        otru.start();
        assert_eq!(
            otru.items[0].name, "Vixía reescrita",
            "el JSON nun quedó persistíu"
        );

        // JSON illegal: Start nun revienta y cai a les dos plantíes de la casa.
        let rotu = std::path::Path::new(&dir).join("rotu.json");
        std::fs::write(&rotu, "{").unwrap();
        let mut s2 = AutomationStore::new(rotu);
        s2.start();
        assert_eq!(
            s2.items.len(),
            2,
            "con JSON illegal Start siembra les plantíes"
        );
    }

    #[test]
    fn test_compute_next_run_locked() {
        let _lock = env_lock();
        let dir = temp_dir("autom_next");
        let s = AutomationStore::new(std::path::Path::new(&dir).join("a.json"));

        // Ensin cron: NextRun baleiru.
        let mut nul = Automation {
            id: "1".into(),
            ..Default::default()
        };
        s.compute_next_run_locked(&mut nul);
        assert!(
            nul.next_run.is_empty(),
            "ensin cron nun hai NextRun: {:?}",
            nul.next_run
        );

        // Con cron: fecha RFC3339 futura.
        let mut fechau = Automation {
            id: "2".into(),
            cron: "*/20 * * * *".into(),
            ..Default::default()
        };
        s.compute_next_run_locked(&mut fechau);
        assert!(
            !fechau.next_run.is_empty(),
            "el cron tenía de poner NextRun"
        );
        assert!(
            fechau.next_run.len() == 20 && fechau.next_run.ends_with('Z'),
            "NextRun nun ye RFC3339: {:?}",
            fechau.next_run
        );

        // MaxRuns algamáu: sigue activa pero yá non programada.
        let mut cubierta = Automation {
            id: "3".into(),
            cron: "*/20 * * * *".into(),
            max_runs: 2,
            run_count: 2,
            ..Default::default()
        };
        s.compute_next_run_locked(&mut cubierta);
        assert!(
            cubierta.next_run.is_empty(),
            "con MaxRuns algamáu la programación limpíase"
        );

        // Cron illegal: NextRun baleiru, ensin panic.
        let mut malu = Automation {
            id: "4".into(),
            cron: "no soy cron".into(),
            ..Default::default()
        };
        s.compute_next_run_locked(&mut malu);
        assert!(malu.next_run.is_empty(), "un cron illegal nun pon NextRun");
    }

    #[test]
    fn test_validate_automation_request() {
        let casos: Vec<(&str, AutomationRequest, bool, bool)> = vec![
            ("sin nome", AutomationRequest::default(), false, false),
            (
                "action válida",
                AutomationRequest {
                    name: "n".into(),
                    kind: "action".into(),
                    action: "updates.check".into(),
                    ..Default::default()
                },
                false,
                true,
            ),
            (
                "kind bueu cai a action",
                AutomationRequest {
                    name: "n".into(),
                    action: "knowledge.daily-note".into(),
                    ..Default::default()
                },
                false,
                true,
            ),
            (
                "kind desconoecíu",
                AutomationRequest {
                    name: "n".into(),
                    kind: "otra".into(),
                    ..Default::default()
                },
                false,
                false,
            ),
            (
                "action incompatible",
                AutomationRequest {
                    name: "n".into(),
                    kind: "action".into(),
                    action: "x".into(),
                    ..Default::default()
                },
                false,
                false,
            ),
            (
                "editando conserva l'action",
                AutomationRequest {
                    name: "n".into(),
                    kind: "action".into(),
                    ..Default::default()
                },
                true,
                true,
            ),
            (
                "bot ensin prompt",
                AutomationRequest {
                    name: "n".into(),
                    kind: "bot".into(),
                    ..Default::default()
                },
                false,
                false,
            ),
            (
                "bot con prompt",
                AutomationRequest {
                    name: "n".into(),
                    kind: "bot".into(),
                    prompt: "hola".into(),
                    ..Default::default()
                },
                false,
                true,
            ),
            (
                "cron válidu",
                AutomationRequest {
                    name: "n".into(),
                    action: "updates.check".into(),
                    cron: "*/20 * * * *".into(),
                    ..Default::default()
                },
                false,
                true,
            ),
            (
                "cron illegal",
                AutomationRequest {
                    name: "n".into(),
                    action: "updates.check".into(),
                    cron: "1 2 3".into(),
                    ..Default::default()
                },
                false,
                false,
            ),
            (
                "MaxRuns negativu",
                AutomationRequest {
                    name: "n".into(),
                    action: "updates.check".into(),
                    max_runs: -1,
                    ..Default::default()
                },
                false,
                false,
            ),
        ];
        for (nome, req, editing, ok) in casos {
            let err = validate_automation_request(&req, editing);
            if ok {
                assert!(err.is_ok(), "{nome}: esperaba OK, hubo {err:?}");
            } else {
                assert!(err.is_err(), "{nome}: esperaba fallu");
            }
        }
    }
}
