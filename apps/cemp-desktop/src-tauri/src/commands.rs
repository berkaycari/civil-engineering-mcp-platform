use crate::agents::{
    self, AgentBackupRecord, AgentClientId, AgentClientInfo, AgentConfigValidationReport,
    ConnectAgentRequest, ConnectAgentResult, DisconnectAgentRequest,
};
use crate::integrations::{
    get_integrations_inventory, get_single_tool_detail, get_tool_catalog_snapshot,
    ToolCatalogResponse,
};
use crate::state::{
    save_settings_atomic, validate_settings, AgentScope, DesktopLogEntry, DesktopLogStore,
    DesktopPaths, DesktopSettings, LogLevel,
};
use crate::supervisor::{ServerStatusSnapshot, ServerSupervisor};
use cemp_adapter_api::McpProfile;
use cemp_mcp::desktop_introspection::{CatalogToolDetail, PlatformIntegrationsReport};
use cemp_mcp::tools::{handle_system_info, SystemInfoReport};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

pub struct AppRuntime {
    pub paths: DesktopPaths,
    pub settings: Arc<RwLock<DesktopSettings>>,
    pub logs: DesktopLogStore,
    pub supervisor: ServerSupervisor,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfoResponse {
    pub app_name: String,
    pub app_version: String,
    pub cemp_version: String,
    pub os: String,
    pub arch: String,
    pub config_dir: String,
    pub data_dir: String,
    pub log_dir: String,
    pub backups_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileOptionInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub tool_count: usize,
    pub operation_count: usize,
    pub focused_default: bool,
}

#[tauri::command]
pub async fn get_app_info(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<AppInfoResponse, String> {
    Ok(AppInfoResponse {
        app_name: app.package_info().name.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        cemp_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        config_dir: state.paths.config_dir.to_string_lossy().to_string(),
        data_dir: state.paths.data_dir.to_string_lossy().to_string(),
        log_dir: state.paths.log_dir.to_string_lossy().to_string(),
        backups_dir: state.paths.backups_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub async fn get_server_status(
    state: tauri::State<'_, AppRuntime>,
) -> Result<ServerStatusSnapshot, String> {
    Ok(state.supervisor.status().await)
}

#[tauri::command]
pub async fn start_server(
    state: tauri::State<'_, AppRuntime>,
) -> Result<ServerStatusSnapshot, String> {
    let settings = state.settings.read().await.clone();
    state.supervisor.start(&settings).await
}

#[tauri::command]
pub async fn stop_server(
    state: tauri::State<'_, AppRuntime>,
) -> Result<ServerStatusSnapshot, String> {
    state.supervisor.stop().await
}

#[tauri::command]
pub async fn restart_server(
    state: tauri::State<'_, AppRuntime>,
) -> Result<ServerStatusSnapshot, String> {
    let settings = state.settings.read().await.clone();
    state.supervisor.restart(&settings).await
}

#[tauri::command]
pub async fn get_server_logs(
    state: tauri::State<'_, AppRuntime>,
) -> Result<Vec<DesktopLogEntry>, String> {
    Ok(state.logs.list())
}

#[tauri::command]
pub async fn clear_server_logs(state: tauri::State<'_, AppRuntime>) -> Result<(), String> {
    state.logs.clear_display();
    Ok(())
}

#[tauri::command]
pub async fn get_tool_catalog(
    state: tauri::State<'_, AppRuntime>,
) -> Result<ToolCatalogResponse, String> {
    let settings = state.settings.read().await.clone();
    let ws = PathBuf::from(&settings.workspace_path);
    get_tool_catalog_snapshot(&state.supervisor, &ws, &settings.profiles).await
}

#[tauri::command]
pub async fn get_tool_details(
    state: tauri::State<'_, AppRuntime>,
    tool_name: String,
) -> Result<CatalogToolDetail, String> {
    let settings = state.settings.read().await.clone();
    let ws = PathBuf::from(&settings.workspace_path);
    get_single_tool_detail(&state.supervisor, &ws, &settings.profiles, &tool_name).await
}

#[tauri::command]
pub async fn get_integrations(
    state: tauri::State<'_, AppRuntime>,
) -> Result<PlatformIntegrationsReport, String> {
    let settings = state.settings.read().await.clone();
    let ws = PathBuf::from(&settings.workspace_path);
    Ok(get_integrations_inventory(&ws).await)
}

#[tauri::command]
pub async fn get_system_info(
    state: tauri::State<'_, AppRuntime>,
) -> Result<SystemInfoReport, String> {
    let settings = state.settings.read().await.clone();
    let ws = PathBuf::from(&settings.workspace_path);
    Ok(handle_system_info(&ws))
}

#[tauri::command]
pub async fn get_profiles() -> Result<Vec<ProfileOptionInfo>, String> {
    let descs = [
        (
            "core",
            "Core",
            "System diagnostics, project init, manifests, capability discovery",
        ),
        (
            "cad",
            "CAD / DXF",
            "Headless DXF geometry & live AutoCAD 2D drafting bridge",
        ),
        (
            "excel",
            "Excel / OOXML",
            "Spreadsheet inspection, preservation patching & BOQ",
        ),
        (
            "rfem",
            "RFEM 6",
            "Dlubal RFEM 6 modeling, analysis, results & structural verify",
        ),
        (
            "sap2000",
            "SAP2000",
            "CSI SAP2000 OAPI inspection, modeling, analysis & extraction",
        ),
        (
            "schedule",
            "Schedule / P6",
            "Deterministic CPM scheduling, Primavera XER/PMXML & PDF",
        ),
        (
            "python",
            "Python Runtime",
            "Isolated scientific & parametric engineering workers",
        ),
        (
            "dask",
            "DASK",
            "DASK structural competition validation, mass/stock & assembly",
        ),
    ];
    let catalog = cemp_mcp::catalog::build_platform_tool_catalog();
    let summaries = cemp_mcp::catalog::build_profile_summaries(
        &catalog,
        &std::collections::BTreeSet::from([McpProfile::Core]),
    );
    Ok(McpProfile::ALL
        .iter()
        .map(|p| {
            let id = p.as_str();
            let (_, label, desc) = descs
                .iter()
                .find(|(k, _, _)| *k == id)
                .copied()
                .unwrap_or((id, id, ""));
            let summary = summaries.iter().find(|s| s.profile == *p);
            ProfileOptionInfo {
                id: id.to_string(),
                label: label.to_string(),
                description: desc.to_string(),
                tool_count: summary.map(|s| s.tool_count).unwrap_or(0),
                operation_count: summary.map(|s| s.operation_count).unwrap_or(0),
                focused_default: *p == McpProfile::Core,
            }
        })
        .collect())
}

#[tauri::command]
pub async fn get_settings(state: tauri::State<'_, AppRuntime>) -> Result<DesktopSettings, String> {
    Ok(state.settings.read().await.clone())
}

#[tauri::command]
pub async fn update_settings(
    state: tauri::State<'_, AppRuntime>,
    settings: DesktopSettings,
) -> Result<DesktopSettings, String> {
    let validated = validate_settings(&settings)?;
    save_settings_atomic(&state.paths.settings_file, &validated)?;
    *state.settings.write().await = validated.clone();
    state.logs.push(
        LogLevel::Info,
        "settings",
        &format!(
            "Updated settings (workspace={}, profiles=[{}])",
            validated.workspace_path,
            validated.profiles.join(",")
        ),
        None,
    );
    Ok(validated)
}

#[tauri::command]
pub async fn select_workspace(
    state: tauri::State<'_, AppRuntime>,
    workspace_path: String,
) -> Result<DesktopSettings, String> {
    let mut current = state.settings.read().await.clone();
    current.workspace_path = workspace_path;
    let validated = validate_settings(&current)?;
    save_settings_atomic(&state.paths.settings_file, &validated)?;
    *state.settings.write().await = validated.clone();
    state.logs.push(
        LogLevel::Info,
        "settings",
        &format!("Selected workspace: {}", validated.workspace_path),
        None,
    );
    Ok(validated)
}

#[tauri::command]
pub async fn open_config_dir(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir_str = state.paths.config_dir.to_string_lossy().to_string();
    app.opener()
        .open_path(dir_str, None::<&str>)
        .map_err(|e| format!("Failed to open configuration directory: {e}"))
}

#[tauri::command]
pub async fn open_log_dir(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir_str = state.paths.log_dir.to_string_lossy().to_string();
    app.opener()
        .open_path(dir_str, None::<&str>)
        .map_err(|e| format!("Failed to open log directory: {e}"))
}

#[tauri::command]
pub async fn check_for_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<crate::updater::UpdateCheckResult, String> {
    let (res, err_reason) = crate::updater::check(&app).await;
    if res.offline {
        state.logs.push(
            LogLevel::Info,
            "updater",
            &format!(
                "Update check unavailable: {}",
                err_reason.as_deref().unwrap_or("unreachable")
            ),
            None,
        );
    } else if res.available {
        state.logs.push(
            LogLevel::Info,
            "updater",
            &format!(
                "Update available: {}",
                res.latest_version.as_deref().unwrap_or("unknown")
            ),
            None,
        );
    }
    Ok(res)
}

#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<(), String> {
    crate::updater::install(&app, &state.supervisor).await
}

#[tauri::command]
pub async fn detect_agent_clients(
    state: tauri::State<'_, AppRuntime>,
) -> Result<Vec<AgentClientInfo>, String> {
    let settings = state.settings.read().await.clone();
    let status = state.supervisor.status().await;
    Ok(agents::detect_all_clients(&state.paths, &settings, &status))
}

#[tauri::command]
pub async fn detect_agent_clients_for_scope(
    state: tauri::State<'_, AppRuntime>,
    scope: AgentScope,
) -> Result<Vec<AgentClientInfo>, String> {
    let settings = state.settings.read().await.clone();
    let status = state.supervisor.status().await;
    Ok(agents::detect_all_clients_for_scope(
        &state.paths,
        &settings,
        &status,
        scope,
    ))
}

#[tauri::command]
pub async fn reload_agent_status(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
    client_id: AgentClientId,
    scope: AgentScope,
) -> Result<AgentClientInfo, String> {
    let settings = state.settings.read().await.clone();
    let status = state.supervisor.status().await;
    let info = agents::inspect_single_client(client_id, scope, &state.paths, &settings, &status);
    use tauri::Emitter;
    let _ = app.emit("cemp://agent-changed", &info);
    Ok(info)
}

#[tauri::command]
pub async fn get_agent_status(
    state: tauri::State<'_, AppRuntime>,
    client_id: AgentClientId,
    scope: AgentScope,
) -> Result<AgentClientInfo, String> {
    let settings = state.settings.read().await.clone();
    let status = state.supervisor.status().await;
    Ok(agents::inspect_single_client(
        client_id,
        scope,
        &state.paths,
        &settings,
        &status,
    ))
}

#[tauri::command]
pub async fn connect_agent(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
    request: ConnectAgentRequest,
) -> Result<ConnectAgentResult, String> {
    if !request.authorized {
        return Err(
            "Explicit user authorization is required before modifying agent configuration."
                .to_string(),
        );
    }
    let settings = state.settings.read().await.clone();
    // Ensure managed CEMP server is running & verified for HTTP-capable clients
    let server_status = match request.client_id {
        AgentClientId::ClaudeDesktop => state.supervisor.status().await,
        _ => state.supervisor.ensure_running(&settings).await?,
    };
    let token = state.supervisor.auth_token().await?;
    let result = agents::connect_client(
        &request,
        &state.paths,
        &settings,
        &server_status,
        &token,
        &state.logs,
    )?;

    if let Some(custom_path) =
        agents::validate_config_path_override(request.config_path_override.as_deref())?
    {
        let ws = PathBuf::from(&request.workspace_path);
        let default_path = agents::default_config_path_for(request.client_id, request.scope, &ws);
        let key =
            crate::state::agent_config_override_key(request.client_id.as_str(), request.scope);
        let mut settings_guard = state.settings.write().await;
        let is_default = default_path.as_ref().is_some_and(|d| d == &custom_path);
        if is_default {
            settings_guard.agent_config_paths.remove(&key);
        } else {
            settings_guard
                .agent_config_paths
                .insert(key, custom_path.to_string_lossy().to_string());
        }
        let _ = crate::state::save_settings_atomic(&state.paths.settings_file, &settings_guard);
    }

    use tauri::Emitter;
    let _ = app.emit("cemp://agent-changed", &result.client);
    Ok(result)
}

#[tauri::command]
pub async fn disconnect_agent(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
    request: DisconnectAgentRequest,
) -> Result<ConnectAgentResult, String> {
    let settings = state.settings.read().await.clone();
    let server_status = state.supervisor.status().await;
    let result = agents::disconnect_client(
        &request,
        &state.paths,
        &settings,
        &server_status,
        &state.logs,
    )?;
    use tauri::Emitter;
    let _ = app.emit("cemp://agent-changed", &result.client);
    Ok(result)
}

#[tauri::command]
pub async fn validate_agent_configuration(
    state: tauri::State<'_, AppRuntime>,
    client_id: AgentClientId,
    scope: AgentScope,
) -> Result<AgentConfigValidationReport, String> {
    let settings = state.settings.read().await.clone();
    let server_status = state.supervisor.status().await;
    let ws = PathBuf::from(&settings.workspace_path);
    Ok(agents::validate_client_config(
        client_id,
        scope,
        &ws,
        &settings.agent_server_name,
        &server_status,
    ))
}

#[tauri::command]
pub async fn restore_agent_configuration(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
    backup_id: String,
    scope: AgentScope,
) -> Result<AgentClientInfo, String> {
    let record: AgentBackupRecord =
        agents::restore_backup(&backup_id, &state.paths.backups_dir, &state.logs)?;
    let settings = state.settings.read().await.clone();
    let server_status = state.supervisor.status().await;
    let info = agents::inspect_single_client(
        record.client_id,
        scope,
        &state.paths,
        &settings,
        &server_status,
    );
    use tauri::Emitter;
    let _ = app.emit("cemp://agent-changed", &info);
    Ok(info)
}
