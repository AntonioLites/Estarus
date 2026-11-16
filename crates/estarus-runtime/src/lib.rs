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

#[cfg(test)]
mod tests {
    use super::*;

    /// Espeju de `TestShimSinAplicacion`: ensin aplicación los no-op nun toquen
    /// nada y les estructures nacen a cero.
    #[test]
    fn ensin_aplicacion_los_no_op_nun_toquen_nada() {
        assert!(!wails_active());
        let abierta = OpenDialogOptions::default();
        let guardada = SaveDialogOptions::default();
        let filtre = FileFilter::default();
        assert!(abierta.filters.is_empty());
        assert!(guardada.filters.is_empty());
        assert_eq!(filtre.pattern, "");
        assert!(!wails_active());
    }

    /// Espeju de `TestApplyOpenDialogOptions`: con too a cero namás los falsos;
    /// con too, cópense los ocho campos y fíltrase'l filtre vacíu.
    #[test]
    fn copia_namas_lo_vien_preenchidu() {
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
        // el filtre ensin nome nin patrón ómitese; los otros dos pasen
        assert_eq!(
            leno.filters,
            vec![
                ("Markdown".to_string(), "*.md".to_string()),
                ("".to_string(), "*.json".to_string()),
            ]
        );
    }

    /// La carpeta amiesta `CanChooseDirectories` ensin tocar lo demás.
    #[test]
    fn carpeta_amiesta_can_choose_directories() {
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

    /// `mark_active` activa'l flag (paridá del estáu con Tauri en marcha).
    #[test]
    fn mark_active_pon_el_flag() {
        mark_active();
        assert!(wails_active());
    }
}
