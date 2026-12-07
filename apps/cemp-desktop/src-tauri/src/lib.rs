pub mod agents;
pub mod commands;
pub mod integrations;
pub mod mcp_client;
pub mod state;
pub mod supervisor;
pub mod updater;

use commands::AppRuntime;
use state::{load_or_init_settings, DesktopLogStore, DesktopPaths, LogLevel};
use std::sync::Arc;
use supervisor::ServerSupervisor;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;

            let resource_dir = app.path().resource_dir().ok();
            let paths = DesktopPaths::resolve(resource_dir);
            let settings = load_or_init_settings(&paths.settings_file);
            let logs = DesktopLogStore::new(&paths.log_dir);
            integrations::ensure_autocad_bundle_installed(&paths, &logs);
            logs.push(
                LogLevel::Info,
                "desktop",
                &format!(
                    "{} v{} initialized (workspace: {})",
                    app.package_info().name,
                    env!("CARGO_PKG_VERSION"),
                    settings.workspace_path
                ),
                None,
            );

            let handle_status = app.handle().clone();
            let handle_log = app.handle().clone();

            let supervisor = ServerSupervisor::new(
                paths.clone(),
                logs.clone(),
                &settings,
                Arc::new(move |snap| {
                    let _ = handle_status.emit("cemp://server-status", snap);
                }),
                Arc::new(move |entry| {
                    let _ = handle_log.emit("cemp://log-entry", entry);
                }),
            );

            app.manage(AppRuntime {
                paths,
                settings: Arc::new(RwLock::new(settings)),
                logs,
                supervisor,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_server_status,
            commands::start_server,
            commands::stop_server,
            commands::restart_server,
            commands::get_server_logs,
            commands::clear_server_logs,
            commands::get_tool_catalog,
            commands::get_tool_details,
            commands::get_integrations,
            commands::get_system_info,
            commands::get_profiles,
            commands::get_settings,
            commands::get_support_summary,
            commands::update_settings,
            commands::select_workspace,
            commands::open_config_dir,
            commands::reveal_blender_addon,
            commands::open_log_dir,
            commands::check_for_update,
            commands::install_update,
            commands::detect_agent_clients,
            commands::detect_agent_clients_for_scope,
            commands::get_agent_status,
            commands::reload_agent_status,
            commands::connect_agent,
            commands::disconnect_agent,
            commands::validate_agent_configuration,
            commands::restore_agent_configuration,
        ])
        .build(tauri::generate_context!())
        .expect("error while building CEMP Desktop")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(runtime) = app_handle.try_state::<AppRuntime>() {
                    runtime.supervisor.cleanup_blocking();
                }
            }
        });
}
