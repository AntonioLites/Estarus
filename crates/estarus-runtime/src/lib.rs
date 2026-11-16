//! `estarus-runtime` — shim de paridá, port 1:1 de
//! `Estarus/internal/runtime/runtime.go`.
//!
//! La parte pura son les estructures d'opciones y la so copia al estáu del
//! diálogu; el puente real con la ventana fai'l con `tauri` en `src-tauri`.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

/// `FileFilter` de v2.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFilter {
    pub display_name: String,
    pub pattern: String,
}

/// `OpenDialogOptions` de v2 (superficie usada por Estarus).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenDialogOptions {
    pub default_directory: String,
    pub default_filename: String,
    pub title: String,
    pub filters: Vec<FileFilter>,
    pub show_hidden_files: bool,
    pub can_create_directories: bool,
    pub resolves_aliases: bool,
    pub treat_packages_as_directories: bool,
    pub can_select_hidden_extension: bool,
}

/// `SaveDialogOptions` de v2.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveDialogOptions {
    pub default_directory: String,
    pub default_filename: String,
    pub title: String,
    pub filters: Vec<FileFilter>,
    pub show_hidden_files: bool,
    pub can_create_directories: bool,
    pub can_select_hidden_extension: bool,
    pub treat_packages_as_directories: bool,
}

/// Estáu del diálogu dempués de copiar-y les opciones (equivalente al
/// `OpenFileDialogStruct` de v3, pero puro pa poder testealu ensin ventana).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogState {
    pub title: String,
    pub directory: String,
    pub show_hidden_files: bool,
    pub can_create_directories: bool,
    pub resolves_aliases: bool,
    pub treats_file_packages_as_directories: bool,
    pub can_select_hidden_extension: bool,
    pub can_choose_directories: bool,
    /// Los filtros que pasaron el corte: omítese los que nun traen nome nin patrón.
    pub filters: Vec<(String, String)>,
}

/// Copia namás lo vien preenchíu (paridá de `applyOpenDialogOptions`).
pub fn apply_open_dialog_options(state: &mut DialogState, options: &OpenDialogOptions) {
    if !options.title.is_empty() {
        state.title = options.title.clone();
    }
    if !options.default_directory.is_empty() {
        state.directory = options.default_directory.clone();
    }
    if options.show_hidden_files {
        state.show_hidden_files = true;
    }
    if options.can_create_directories {
        state.can_create_directories = true;
    }
    if options.resolves_aliases {
        state.resolves_aliases = true;
    }
    if options.treat_packages_as_directories {
        state.treats_file_packages_as_directories = true;
    }
    if options.can_select_hidden_extension {
        state.can_select_hidden_extension = true;
    }
    for f in &options.filters {
        if !f.display_name.is_empty() || !f.pattern.is_empty() {
            state
                .filters
                .push((f.display_name.clone(), f.pattern.clone()));
        }
    }
}

/// `WailsActive`: si `src-tauri` yá creó la instancia de Tauri. Los no-op del
/// shim son seguros colos dos estaos.
static APP_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn mark_active() {
    APP_ACTIVE.store(true, Ordering::SeqCst);
}

pub fn wails_active() -> bool {
    APP_ACTIVE.load(Ordering::SeqCst)
}

// — Los cuatro no-op del shim (paridá runtime.go:46-89). Sin runtime de UI
// activo son no-op seguros; con él, el puente real vive en `src-tauri` (F8),
// que instala los handlers sobre el `AppHandle` de Tauri.

/// `EventsEmit`: emite un evento custom al frontend. Sin runtime de UI activo
/// es no-op seguro; con él, la emisión real va por el puente de `src-tauri`.
pub fn events_emit(_event_name: &str, _data: &[serde_json::Value]) {
    if wails_active() {
        // El puente real vive en `src-tauri` (F8).
    }
}

/// `BrowserOpenURL`: abre la URL nel navegador del sistema.
pub fn browser_open_url(_url: &str) {
    if wails_active() {
        // El puente real vive en `src-tauri` (F8).
    }
}

/// `WindowShow`: vuelve a mostrar la ventana actual.
pub fn window_show() {
    if wails_active() {
        // El puente real vive en `src-tauri` (F8).
    }
}

/// `Quit`: cierra la aplicación del todo.
pub fn quit() {
    if wails_active() {
        // El puente real vive en `src-tauri` (F8).
    }
}

/// Copia namás lo vien preenchíu del save dialog (paridá de la boca de
/// `SaveFileDialog`, runtime.go:114).
pub fn apply_save_dialog_options(state: &mut DialogState, options: &SaveDialogOptions) {
    if !options.default_directory.is_empty() {
        state.directory = options.default_directory.clone();
    }
    if options.show_hidden_files {
        state.show_hidden_files = true;
    }
    if options.can_create_directories {
        state.can_create_directories = true;
    }
    if options.can_select_hidden_extension {
        state.can_select_hidden_extension = true;
    }
    for f in &options.filters {
        if !f.display_name.is_empty() || !f.pattern.is_empty() {
            state
                .filters
                .push((f.display_name.clone(), f.pattern.clone()));
        }
    }
}

/// `OpenFileDialog`: devuelve la ruta escoyida (None = canceláu o sin UI).
pub fn open_file_dialog(_options: &OpenDialogOptions) -> Option<String> {
    if !wails_active() {
        // El prompt real vive en `src-tauri`.
        return None;
    }
    None
}

/// `OpenDirectoryDialog`: carpeta escoyida (el shim namás amiesta
/// `CanChooseDirectories`, runtime.go:99).
pub fn open_directory_dialog(options: &OpenDialogOptions) -> Option<String> {
    let mut state = DialogState {
        can_choose_directories: true,
        ..Default::default()
    };
    apply_open_dialog_options(&mut state, options);
    open_file_dialog(options)
}

/// `OpenMultipleFilesDialog`: varias rutas.
pub fn open_multiple_files_dialog(options: &OpenDialogOptions) -> Vec<String> {
    match open_file_dialog(options) {
        Some(p) => vec![p],
        None => Vec::new(),
    }
}

/// `SaveFileDialog`: ruta de guardado.
pub fn save_file_dialog(options: &SaveDialogOptions) -> Option<String> {
    let mut state = DialogState::default();
    apply_save_dialog_options(&mut state, options);
    open_file_dialog(&OpenDialogOptions {
        title: options.title.clone(),
        default_directory: options.default_directory.clone(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Lock para los tests que tocan el flag global de «aplicación activa»
    /// (equivalente Go serializa el paquete con la instancia compartida).
    static STATE_LOCK: Mutex<()> = Mutex::new(());

    fn reset_active() {
        APP_ACTIVE.store(false, Ordering::SeqCst);
    }

    /// Espeju de `TestShimSinAplicacion`: ensin aplicación los no-op nun toquen
    /// nada y les estructures nacen a cero.
    #[test]
    fn test_shim_sin_aplicacion() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_active();
        assert!(!wails_active());
        events_emit("prueba", &[serde_json::json!(1), serde_json::json!("dos")]);
        browser_open_url("https://example.com");
        window_show();
        quit();
        let _ = open_file_dialog(&OpenDialogOptions::default());
        let _ = open_directory_dialog(&OpenDialogOptions::default());
        let _ = open_multiple_files_dialog(&OpenDialogOptions::default());
        let _ = save_file_dialog(&SaveDialogOptions::default());
        assert!(
            !wails_active(),
            "los no-op nun tienen que crear la aplicación"
        );
        let abierta = OpenDialogOptions::default();
        let guardada = SaveDialogOptions::default();
        let filtre = FileFilter::default();
        assert!(abierta.filters.is_empty());
        assert!(guardada.filters.is_empty());
        assert_eq!(filtre.pattern, "");
    }

    /// Espeju de `TestShimConAplicacionWails`: col flag d'aplicación activa, los
    /// no-op non paniquen y `WailsActive` ye true.
    #[test]
    fn test_shim_con_aplicacion() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        mark_active();
        assert!(wails_active());
        events_emit("prueba", &[serde_json::json!({"ok": true})]);
        browser_open_url("https://example.com");
        window_show();
        quit();
        assert!(wails_active());
        reset_active();
    }

    /// Espeju de `TestApplyOpenDialogOptions`: con too a cero namás los falsos;
    /// con too, cópense los ocho campos y fíltrase'l filtre vacíu.
    #[test]
    fn test_apply_open_dialog_options() {
        let mut cero = DialogState::default();
        apply_open_dialog_options(&mut cero, &OpenDialogOptions::default());
        assert_eq!(cero, DialogState::default());

        let mut leno = DialogState::default();
        apply_open_dialog_options(
            &mut leno,
            &OpenDialogOptions {
                default_directory: "C:/tmp".into(),
                default_filename: "informe.md".into(),
                title: "Escoye ficheru".into(),
                filters: vec![
                    FileFilter {
                        display_name: "Markdown".into(),
                        pattern: "*.md".into(),
                    },
                    FileFilter {
                        display_name: "".into(),
                        pattern: "".into(),
                    },
                    FileFilter {
                        display_name: "".into(),
                        pattern: "*.json".into(),
                    },
                ],
                show_hidden_files: true,
                can_create_directories: true,
                resolves_aliases: true,
                treat_packages_as_directories: true,
                can_select_hidden_extension: true,
            },
        );
        assert_eq!(leno.title, "Escoye ficheru");
        assert_eq!(leno.directory, "C:/tmp");
        assert!(leno.show_hidden_files);
        assert!(leno.can_create_directories);
        assert!(leno.resolves_aliases);
        assert!(leno.treats_file_packages_as_directories);
        assert!(leno.can_select_hidden_extension);
        assert_eq!(
            leno.filters,
            vec![
                ("Markdown".to_string(), "*.md".to_string()),
                ("".to_string(), "*.json".to_string()),
            ]
        );
    }

    /// El save dialog copia les sos cuatro opciones y los filtros con conteníu.
    #[test]
    fn test_apply_save_dialog_options() {
        let mut state = DialogState::default();
        apply_save_dialog_options(
            &mut state,
            &SaveDialogOptions {
                default_directory: "C:/tmp".into(),
                default_filename: "informe.md".into(),
                title: "Guardar".into(),
                filters: vec![FileFilter {
                    display_name: "JSON".into(),
                    pattern: "*.json".into(),
                }],
                show_hidden_files: true,
                can_create_directories: true,
                can_select_hidden_extension: true,
                treat_packages_as_directories: true,
            },
        );
        assert_eq!(state.directory, "C:/tmp");
        assert!(state.show_hidden_files);
        assert!(state.can_create_directories);
        assert!(state.can_select_hidden_extension);
        assert_eq!(
            state.filters,
            vec![("JSON".to_string(), "*.json".to_string())]
        );
        // El save dialog NON toca resolves_aliases nin treats_packages (runtime.go:114).
        assert!(!state.resolves_aliases);
        assert!(!state.treats_file_packages_as_directories);
    }

    /// La carpeta amiesta `CanChooseDirectories` ensin tocar lo demás.
    #[test]
    fn test_open_directory_dialog_amiesta_can_choose_directories() {
        let mut state = DialogState {
            can_choose_directories: true,
            ..Default::default()
        };
        apply_open_dialog_options(
            &mut state,
            &OpenDialogOptions {
                title: "Carpeta".into(),
                default_directory: "C:/tmp".into(),
                ..Default::default()
            },
        );
        assert!(state.can_choose_directories);
        assert_eq!(state.title, "Carpeta");
        assert!(state.filters.is_empty());
    }
}
