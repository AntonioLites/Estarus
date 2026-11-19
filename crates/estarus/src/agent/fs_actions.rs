//! Ejecutores del sistema de archivos, port de
//! `Estarus/internal/estarus/agent_fs_actions.go` (los ejecutores `execute*`
//! viven: el turno nativo pasa rutas ya decididas por el modelo).

use estarus_rules::natives::NATIVE_TOOL_DELETE_PATH;
use estarus_rules::types::AgentToolStep;

use crate::infra::recycle_bin::recycle_bin_success_message;

/// La acción del sistema de archivos (`fsAction`).
#[derive(Debug, Clone, Default)]
pub struct FsAction {
    pub path: String,
    pub new_path: String,
    pub label: String,
}

/// El envío a la Papelera (el `SHFileOperationW` de recycle_bin_windows.go
/// llega con el subsistema nativo de Windows, F7; los tests lo sustituyen).
pub type RecycleBinFn = dyn Fn(&str) -> Result<(), String> + Send;

/// El respaldo de pruebas cuando aún no hay papelera nativa: el Go de test
/// llama a la real (que en CI sin shell falla con el mensaje de error).
pub fn execute_delete_path_with(action: &FsAction, recycle_bin: &RecycleBinFn) -> AgentToolStep {
    let info = std::fs::metadata(&action.path);
    let Err(e) = info else {
        let is_dir = info.unwrap().is_dir();
        return match recycle_bin(&action.path) {
            Err(e) => AgentToolStep {
                name: NATIVE_TOOL_DELETE_PATH.to_string(),
                title: "Papelera".to_string(),
                content: format!(
                    "ERROR al enviar a la Papelera {}: {e}\nNo se ha borrado de forma permanente.",
                    action.path
                ),
                ..Default::default()
            },
            Ok(()) => AgentToolStep {
                name: NATIVE_TOOL_DELETE_PATH.to_string(),
                title: "Papelera".to_string(),
                content: format!(
                    "{}\nConfirma al usuario en español. NO inventes scripts: la acción YA se ejecutó.",
                    recycle_bin_success_message(&action.path, is_dir)
                ),
                ..Default::default()
            },
        };
    };
    AgentToolStep {
        name: NATIVE_TOOL_DELETE_PATH.to_string(),
        title: "Papelera".to_string(),
        content: format!(
            "No se encontró «{}» en {}.\nDetalle: {e}\nNo digas que se borró.",
            action.label, action.path
        ),
        ..Default::default()
    }
}

/// `executeCreateFolder`.
pub fn execute_create_folder(action: &FsAction) -> AgentToolStep {
    if let Err(e) = std::fs::create_dir_all(&action.path) {
        return AgentToolStep {
            name: "fs_mkdir".to_string(),
            title: "Sistema de archivos".to_string(),
            content: format!(
                "ERROR al crear la carpeta.\nRuta: {}\nDetalle: {e}\nNo inventes que se creó. Explica el error al usuario.",
                action.path
            ),
            ..Default::default()
        };
    }
    let detail = match std::fs::metadata(&action.path) {
        Ok(m) if m.is_dir() => "Carpeta creada (o ya existía) y verificada en disco.".to_string(),
        _ => "Carpeta creada correctamente.".to_string(),
    };
    AgentToolStep {
        name: "fs_mkdir".to_string(),
        title: "Sistema de archivos".to_string(),
        content: format!(
            "{detail}\nRuta: {}\nAcción: mkdir\nConfirma al usuario en español que la carpeta «{}» está lista. NO inventes scripts PowerShell: la acción YA se ejecutó.",
            action.path, action.label
        ),
        ..Default::default()
    }
}

/// `executeRenamePath`.
pub fn execute_rename_path(action: &FsAction) -> AgentToolStep {
    if let Err(e) = std::fs::rename(&action.path, &action.new_path) {
        return AgentToolStep {
            name: "fs_rename".to_string(),
            title: "Sistema de archivos".to_string(),
            content: format!(
                "ERROR al renombrar {} → {}: {e}",
                action.path, action.new_path
            ),
            ..Default::default()
        };
    }
    AgentToolStep {
        name: "fs_rename".to_string(),
        title: "Sistema de archivos".to_string(),
        content: format!(
            "Renombrado correctamente.\nDe: {}\nA: {}\nConfirma al usuario en español. NO inventes scripts: la acción YA se ejecutó.",
            action.path, action.new_path
        ),
        ..Default::default()
    }
}

/// `htmlVoxelScaffold`: el esqueleto Three.js con el hueco en el <script>.
pub fn html_voxel_scaffold() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Escena voxel</title>
<style>
html,body{margin:0;height:100%;background:#12081a;overflow:hidden}
canvas{display:block;width:100%;height:100%}
</style>
</head>
<body>
<canvas id="c"></canvas>
<script src="https://unpkg.com/three@0.160.0/build/three.min.js"></script>
<script>
<!-- CONTINUE -->
"#
}

/// `htmlGenericScaffold`.
pub fn html_generic_scaffold() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Documento</title>
</head>
<body>
<!-- CONTINUE -->
</body>
</html>
"#
}

/// `wantsVoxelScaffold`.
pub fn wants_voxel_scaffold(lower: &str) -> bool {
    ["voxel", "pagoda", "three.js", "threejs", "three js"]
        .iter()
        .any(|m| lower.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    #[test]
    fn test_execute_create_folder() {
        let dir = temp_dir("fs_mkdir");
        let path = std::path::Path::new(&dir)
            .join("proyecto/asset")
            .to_string_lossy()
            .to_string();
        let action = FsAction {
            path: path.clone(),
            label: "carpeta del juego".into(),
            ..Default::default()
        };
        let step = execute_create_folder(&action);
        assert_eq!(step.name, "fs_mkdir");
        assert!(
            step.content.contains("verificada en disco"),
            "{}",
            step.content
        );
        assert!(std::fs::metadata(&path).unwrap().is_dir());
        // El mensaje no invita a scripts PowerShell.
        assert!(step.content.contains("NO inventes scripts"));
    }

    #[test]
    fn test_execute_delete_path_con_papelera() {
        let dir = temp_dir("fs_del");
        let path = std::path::Path::new(&dir)
            .join("nota.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&path, "x").unwrap();
        let action = FsAction {
            path: path.clone(),
            label: "nota.txt".into(),
            ..Default::default()
        };
        // La papelera de prueba mueve el fichero fuera (como la SHFileOperation).
        let moved = format!("{path}.papelera");
        let moved_ref = moved.clone();
        let bin = move |p: &str| -> Result<(), String> {
            std::fs::rename(p, &moved_ref).map_err(|e| e.to_string())
        };
        let step = execute_delete_path_with(&action, &bin);
        assert_eq!(step.title, "Papelera");
        assert!(
            step.content.contains("archivo «nota.txt»"),
            "{}",
            step.content
        );
        assert!(step.content.contains("restaurarlo"));
        assert!(
            !std::fs::metadata(&path).is_ok(),
            "el fichero salió de disco"
        );
        // Ruta inexistente → mensaje honesto.
        let step = execute_delete_path_with(&action, &bin);
        assert!(step.content.contains("No se encontró"), "{}", step.content);
        // La papelera que falla deja el mensaje de error, sin borrado permanente.
        std::fs::write(&path, "x").unwrap();
        let step = execute_delete_path_with(&action, &|_| Err("no disponible".into()));
        assert!(
            step.content.contains("ERROR al enviar a la Papelera"),
            "{}",
            step.content
        );
    }

    #[test]
    fn test_execute_rename_path() {
        let dir = temp_dir("fs_ren");
        let a = std::path::Path::new(&dir)
            .join("viejo.txt")
            .to_string_lossy()
            .to_string();
        let b = std::path::Path::new(&dir)
            .join("nuevo.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&a, "x").unwrap();
        let step = execute_rename_path(&FsAction {
            path: a,
            new_path: b.clone(),
            ..Default::default()
        });
        assert!(
            step.content.contains("Renombrado correctamente"),
            "{}",
            step.content
        );
        assert!(std::fs::metadata(&b).is_ok());
    }

    #[test]
    fn test_scaffolds() {
        assert!(html_voxel_scaffold().contains("three.min.js"));
        assert!(html_voxel_scaffold().contains("<!-- CONTINUE -->"));
        assert!(html_generic_scaffold().contains("<body>"));
        assert!(wants_voxel_scaffold("crea una pagoda voxel"));
        assert!(!wants_voxel_scaffold("crea un calendario"));
    }
}
