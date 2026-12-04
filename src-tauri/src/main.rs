// Oculta la consola en release (el debug la conserva para ver los logs de
// arranque) — sin esto, Windows asigna una ventana cmd junto a Estarus.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! `src-tauri` — la ventana, la bandeja y'l cristal (paridá de `main.go`).
//! F0: esquema mínimo que compila. F8: los comandos del service. F9:
//! cerrar-a-bandeja, instancia única que despierta la ventana, cristal
//! (Acrylic solo con backdrop del sistema) y la bandeja con icono y clic.

mod commands;

use commands::AppState;
use std::sync::Mutex;
use tauri::Manager;
use tauri::WebviewUrl;
use tauri::WebviewWindowBuilder;

/// `amuesaVentana`: despierta, restaura y enfoca (la bandeja y la segunda
/// instancia la usan).
fn mostrar_ventana<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

fn main() {
    let state = AppState {
        server_url: String::new(),
        auth: String::new(),
        provider_key: "local".to_string(),
        reasoning_enabled: true,
        ctx_window: 131072,
        active_model: String::new(),
        workspace_root: String::new(),
        sandbox_enabled: false,
    };

    let mut builder = tauri::Builder::default()
        .manage(Mutex::new(state))
        .invoke_handler(tauri::generate_handler![
            commands::run_agent_turn,
            commands::get_taller_rules,
            commands::list_agent_tools,
            commands::get_app_version,
            commands::get_workspace_root,
            commands::set_workspace_root,
            commands::get_chat_reasoning_enabled,
            commands::set_chat_reasoning_enabled,
            commands::get_sandbox_state,
            commands::set_sandbox_state,
            // F8-III (parcial 1): el bridge UI
            commands::get_entitlements,
            commands::get_account_state,
            commands::set_agent_workspace_root,
            commands::is_cowork_generating,
            commands::get_local_ai_state,
            commands::use_centralita_provider,
            commands::sync_spark_account,
            commands::pending_plan_states,
            commands::get_pending_plan,
            commands::resolve_agent_plan_approval,
            commands::list_session_todos,
            commands::read_session_log,
            commands::get_appearance,
            commands::set_appearance_glass,
            commands::get_edits_enabled,
            commands::set_edits_enabled,
            commands::set_ai_provider,
            commands::use_lmstudio_model,
            commands::load_lmstudio_model,
            commands::ensure_estarus_ai_runtime,
            commands::start_estarus_ai_server,
            commands::get_agent_core_profile,
            commands::set_agent_core_profile,
            commands::get_harness_engine,
            commands::set_harness_engine,
            commands::read_media_data_url,
            commands::open_html_preview,
            commands::open_external_url,
            // F8-III (parcial 2): workspace, instrucciones, skills, hooks
            commands::get_agent_workspace_root,
            commands::list_workspace_roots,
            commands::list_workspace_dir,
            commands::get_workspace_changes,
            commands::list_agent_changes,
            commands::open_agent_path,
            commands::get_user_instructions,
            commands::set_user_instructions,
            commands::open_user_instructions,
            commands::list_skills,
            commands::read_skill,
            commands::list_commands,
            commands::get_hooks_status,
            commands::set_hooks_enabled,
            commands::open_hooks_config,
            // F8-III (parcial 3): conexiones — remoto, GitHub, Centralita, proyectos
            commands::get_remote_state,
            commands::connect_remote,
            commands::disconnect_remote,
            commands::probe_remote_host,
            commands::run_remote_command,
            commands::add_remote_host,
            commands::remove_remote_host,
            commands::resolve_remote_host_key,
            commands::pending_remote_host_key,
            commands::set_remote_ai_access,
            commands::set_session_remote_target,
            commands::clear_session_remote_target,
            commands::list_remote_dir,
            commands::get_remote_git_status,
            commands::get_github_status,
            commands::connect_github,
            commands::disconnect_github,
            commands::set_github_token,
            commands::clear_github_token,
            commands::open_github_token_page,
            commands::list_github_accounts,
            commands::add_github_account,
            commands::use_github_account,
            commands::remove_github_account,
            commands::set_github_ai_access,
            commands::list_github_repos,
            commands::get_centralita_state,
            commands::set_centralita_config,
            commands::set_centralita_wire,
            commands::clear_centralita_api_key,
            commands::select_centralita_spark_profile,
            commands::delete_centralita_spark_profile,
            commands::verify_centralita_connection,
            commands::get_spark_account_status,
            commands::get_model_configs,
            commands::save_model_config,
            commands::get_active_model_config,
            commands::get_estarus_models_dir,
            commands::open_estarus_models_folder,
            commands::import_estarus_model,
            commands::set_estarus_hub_settings,
            commands::start_lmstudio_server,
            // El plano de la consola Centralita (admin)
            commands::get_centralita_plane,
            commands::start_centralita_host,
            commands::stop_centralita_host,
            commands::set_centralita_global_stop,
            commands::set_centralita_listen_addr,
            commands::upsert_centralita_seat,
            commands::delete_centralita_seat,
            commands::reset_centralita_seat_tokens,
            commands::rotate_centralita_seat_token,
            commands::upsert_centralita_worker,
            commands::delete_centralita_worker,
            commands::set_centralita_worker_desired_model,
            commands::probe_centralita_workers,
            commands::upsert_centralita_profile,
            commands::delete_centralita_profile,
            commands::activate_control,
            commands::get_projects,
            commands::git_project_pull,
            commands::git_project_push,
            commands::import_github_project,
            // F13: el chat — sesiones y turno
            commands::get_cowork_state,
            commands::list_cowork_sessions,
            commands::get_cowork_session,
            commands::create_cowork_session,
            commands::create_nuevo_session,
            commands::rename_cowork_session,
            commands::archive_cowork_session,
            commands::restore_cowork_session,
            commands::list_archived_cowork_sessions,
            commands::delete_cowork_session_permanently,
            commands::prune_empty_cowork_sessions,
            commands::set_cowork_session_tools,
            commands::set_cowork_session_mode,
            commands::set_cowork_session_permission,
            commands::set_cowork_session_goal_mode,
            commands::send_cowork_message,
            commands::resume_canceled_cowork_turn,
            commands::read_session_bitacora,
            // F14: las vistas
            commands::get_usage_stats,
            commands::get_system_resources,
            commands::stop_lab_latency,
            commands::stop_lab_spark_dash,
            commands::list_plugins,
            commands::set_plugin_enabled,
            commands::install_plugin,
            commands::install_plugin_url,
            commands::remove_plugin,
            commands::list_marketplaces,
            commands::add_marketplace,
            commands::remove_marketplace,
            commands::refresh_marketplace,
            commands::list_marketplace_plugins,
            commands::list_plugin_tools,
            commands::get_knowledge_graph,
            commands::select_knowledge_vault,
            commands::read_knowledge_note,
            commands::save_knowledge_note,
            commands::create_knowledge_note,
            commands::rename_knowledge_note,
            commands::delete_knowledge_note,
            commands::link_knowledge_mention,
            commands::open_knowledge_in_obsidian,
            commands::set_clipboard_text,
            commands::get_automations,
            commands::set_automation_enabled,
            commands::create_automation,
            commands::update_automation,
            commands::delete_automation,
            commands::run_automation,
            commands::get_empleo_state,
            commands::save_empleo_profile,
            commands::evaluate_job_listing,
            commands::update_empleo_application_status,
            commands::delete_empleo_application,
            commands::get_lead_engine_status,
            commands::get_lead_jobs,
        ])
        // Paridad ZCode «cerrar a segundo plano»: la X esconde la ventana en
        // vez de destruir la app (el proceso sigue en la bandeja; Salir está
        // en el menú de la bandeja).
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        // Instancia única (paridad con apps comerciales): un segundo Estarus
        // despierta/reactiva la ventana de esta y termina.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                mostrar_ventana(&window);
            }
        }));

    builder = builder.setup(|app| {
        // Modo «cristal» (Ajustes → Pantalla): se decide ANTES de crear la
        // ventana, que ye cuando el DWM aplica'l backdrop (el cambio pide
        // reinicio). Sin soporte del sistema, opaca a propósito.
        let glass = commands::glass_enabled();
        let backdrop = estarus::stores::appearance::glass_backdrop_supported();
        println!("{}", estarus::stores::appearance::glass_hint_for_log());
        let mut builder =
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Estarus")
                .inner_size(1480.0, 920.0)
                .min_inner_size(1040.0, 720.0)
                .decorations(false)
                // El fondo oscuro del producto (RGB 9,11,18 del Go).
                .background_color(tauri::window::Color(9, 11, 18, 255));
        if glass && backdrop {
            builder =
                builder
                    .transparent(true)
                    .effects(tauri::utils::config::WindowEffectsConfig {
                        effects: vec![tauri::window::Effect::Acrylic],
                        state: None,
                        radius: None,
                        color: None,
                        interactive: false,
                    });
        }
        let _window = builder.build()?;
        // Bandeja con menú (paridá de la bandeja de Wails v3): Abrir, Salir y
        // clic directo para volver.
        use tauri::menu::{Menu, MenuItem};
        use tauri::tray::TrayIconBuilder;
        let abrir = MenuItem::with_id(app, "abrir", "Abrir Estarus", true, None::<&str>)?;
        let salir = MenuItem::with_id(app, "salir", "Salir", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&abrir, &salir])?;
        let mut tray = TrayIconBuilder::with_id("estarus-tray")
            .tooltip("Estarus sigue en segundo plano — usa el menú para volver o salir.")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() {
                "abrir" => {
                    if let Some(window) = app.get_webview_window("main") {
                        mostrar_ventana(&window);
                    }
                }
                "salir" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                // Clic izquierdo en el icono: volver a la ventana.
                if let tauri::tray::TrayIconEvent::Click {
                    button: tauri::tray::MouseButton::Left,
                    ..
                } = event
                {
                    if let Some(window) = tray.app_handle().get_webview_window("main") {
                        mostrar_ventana(&window);
                    }
                }
            });
        // El PNG de la bandeja: sin icono, la bandeja sale vacía.
        if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png")) {
            tray = tray.icon(icon);
        }
        let _tray = tray.build(app)?;
        Ok(())
    });

    builder
        .run(tauri::generate_context!())
        .expect("Estarus nun arrancó");
}
