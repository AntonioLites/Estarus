//! Apariencia de la ventana: el «cristal» del fondo, port de `appearance.go`
//! + `glass_windows.go`/`glass_other.go`.
//!
//! La bandera se persiste en `%APPDATA%\Estarus\appearance.json`; el backdrop
//! translúcido de verdad lo aplica la ventana AL CREARLA (por eso el cambio
//! pide reinicio). Si Windows no soporta el backdrop, opaca a propósito: con
//! el WebView en canal alfa hay equipos que pintan la ventana en negro.

use serde::{Deserialize, Serialize};

use crate::stores::data_dir;

/// El nombre del fichero de preferencias (`appearanceFile`).
pub const APPEARANCE_FILE: &str = "appearance.json";

/// Windows 11 22H2: el build mínimo para el backdrop del DWM (`glassMinBuild`).
pub const GLASS_MIN_BUILD: u32 = 22621;

/// La forma que se intercambia con la UI (`AppearancePrefs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearancePrefs {
    /// El fondo de la ventana pasa a cristal translúcido.
    pub glass: bool,
    /// El desenfoque del escritorio llega en el próximo arranque.
    #[serde(default, rename = "restart_required")]
    pub restart_required: bool,
}

/// La ruta del JSON (`appearancePath`).
pub fn appearance_path() -> std::path::PathBuf {
    data_dir().join(APPEARANCE_FILE)
}

/// `loadAppearance`: del disco solo sobrevive la bandera glass.
pub fn load_appearance() -> AppearancePrefs {
    load_appearance_from(&data_dir())
}

/// La variante con carpeta explícita (tests).
pub fn load_appearance_from(dir: &std::path::Path) -> AppearancePrefs {
    let Ok(raw) = std::fs::read_to_string(dir.join(APPEARANCE_FILE)) else {
        return AppearancePrefs::default();
    };
    let glass = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("glass").and_then(|g| g.as_bool()))
        .unwrap_or(false);
    AppearancePrefs {
        glass,
        restart_required: false,
    }
}

/// `GlassEnabledAtStartup`: lo que la ventana mira antes de crearse.
pub fn glass_enabled() -> bool {
    load_appearance().glass
}

/// `saveAppearance`: escribe `{"glass": bool}` con indent de 2 espacios.
pub fn save_glass(on: bool) -> Result<(), String> {
    save_glass_at(&data_dir(), on)
}

pub fn save_glass_at(dir: &std::path::Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string_pretty(&serde_json::json!({ "glass": on }))
        .map_err(|e| e.to_string())?;
    std::fs::write(dir.join(APPEARANCE_FILE), raw).map_err(|e| e.to_string())
}

#[cfg(target_os = "windows")]
mod windows {
    //! El build de Windows vía `RtlGetVersion` (ntdll), como en el Go: las
    //! API del kernel mienten sin manifiesto; ntdll no.

    use std::ffi::c_void;
    use std::sync::OnceLock;

    static BUILD: OnceLock<u32> = OnceLock::new();

    /// OSVERSIONINFOW completa (276 bytes): RtlGetVersion escribe TODO el
    /// struct, así que el recorte del Go era un overflow latente.
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd_version: [u16; 128],
        service_pack_major: u16,
        service_pack_minor: u16,
        suite_mask: u16,
        product_type: u16,
        reserved: u32,
    }

    extern "system" {
        #[link_name = "LoadLibraryW"]
        fn load_library_w(name: *const u16) -> *mut c_void;
        #[link_name = "GetProcAddress"]
        fn get_proc_address(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// `windowsBuildNumber`: 0 = desconocido (cuenta como no soportado).
    pub fn windows_build_number() -> u32 {
        *BUILD.get_or_init(|| unsafe {
            let ntdll = load_library_w(wide("ntdll.dll").as_ptr());
            if ntdll.is_null() {
                return 0;
            }
            let proc = get_proc_address(ntdll, c"RtlGetVersion".as_ptr().cast());
            if proc.is_null() {
                return 0;
            }
            let rtl_get_version: unsafe extern "system" fn(*mut OsVersionInfoW) -> i32 =
                std::mem::transmute(proc);
            let mut info = OsVersionInfoW {
                size: std::mem::size_of::<OsVersionInfoW>() as u32,
                major: 0,
                minor: 0,
                build: 0,
                platform_id: 0,
                csd_version: [0; 128],
                service_pack_major: 0,
                service_pack_minor: 0,
                suite_mask: 0,
                product_type: 0,
                reserved: 0,
            };
            if rtl_get_version(&mut info) == 0 {
                return info.build;
            }
            0
        })
    }
}

#[cfg(target_os = "windows")]
pub use windows::windows_build_number;

/// `GlassBackdropSupported`: ¿el OS aguanta una ventana translúcida? Un build
/// desconocido (0) cuenta como no soportado: opaca y segura.
#[cfg(target_os = "windows")]
pub fn glass_backdrop_supported() -> bool {
    let build = windows_build_number();
    build != 0 && build >= GLASS_MIN_BUILD
}

#[cfg(not(target_os = "windows"))]
pub fn glass_backdrop_supported() -> bool {
    false
}

/// `GlassHintForLog`: una línea para los diagnósticos.
pub fn glass_hint_for_log() -> String {
    #[cfg(target_os = "windows")]
    {
        let build = windows_build_number();
        if build == 0 {
            "cristal: build de Windows desconocida".to_string()
        } else if build >= GLASS_MIN_BUILD {
            "cristal: ventana translúcida disponible".to_string()
        } else {
            format!("cristal: Windows {build} sin backdrop del sistema")
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "cristal: solo Windows".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_y_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("estarus_appear_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!load_appearance_from(&dir).glass);
        save_glass_at(&dir, true).unwrap();
        let prefs = load_appearance_from(&dir);
        assert!(prefs.glass);
        assert!(!prefs.restart_required);
        save_glass_at(&dir, false).unwrap();
        assert!(!load_appearance_from(&dir).glass);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_json_roto_queda_apagado() {
        let dir = std::env::temp_dir().join(format!("estarus_appear_bad_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join(APPEARANCE_FILE), "{ no soy json").unwrap();
        assert!(!load_appearance_from(&dir).glass);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hint_y_soporte() {
        let hint = glass_hint_for_log();
        assert!(hint.starts_with("cristal:"));
        // El soporte es coherente con el build detectado.
        #[cfg(target_os = "windows")]
        {
            let build = windows_build_number();
            assert_eq!(
                glass_backdrop_supported(),
                build != 0 && build >= GLASS_MIN_BUILD
            );
        }
        #[cfg(not(target_os = "windows"))]
        assert!(!glass_backdrop_supported());
    }
}
