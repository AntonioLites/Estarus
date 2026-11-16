//! `src-tauri` — la ventana, la bandeja y'l cristal (paridá de `main.go`).
//! F0: esquema mínimo que compila; los comandos del service anúdense en F8.

use tauri::WebviewUrl;
use tauri::WebviewWindowBuilder;

fn main() {
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_single_instance::init(
        |_app, _args, _plugins| {},
    ));

    builder = builder.setup(|app| {
        let _window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("Estarus")
            .inner_size(1480.0, 920.0)
            .min_inner_size(1040.0, 720.0)
            .decorations(false)
            .transparent(true)
            .build()?;

        // Bandeja con menú (paridá de la bandeja de Wails v3).
        use tauri::menu::{Menu, MenuItem};
        use tauri::tray::TrayIconBuilder;
        let abrir = MenuItem::with_id(app, "abrir", "Abrir Estarus", true, None::<&str>)?;
        let salir = MenuItem::with_id(app, "salir", "Salir", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&abrir, &salir])?;
        let _tray = TrayIconBuilder::with_id("estarus-tray")
            .tooltip("Estarus sigue en segundu planu — usa'l menú pa volver o salir.")
            .menu(&menu)
            .build(app)?;
        Ok(())
    });

    builder
        .run(tauri::generate_context!())
        .expect("Estarus nun arrancó");
}
