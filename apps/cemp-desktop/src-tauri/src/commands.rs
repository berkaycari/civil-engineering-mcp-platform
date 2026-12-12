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
    pub blender_addon_bundled: bool,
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
        blender_addon_bundled: cemp_mcp::workflows::blender::bundled_addon(
            state.paths.resource_dir.as_deref(),
        )
        .is_some(),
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
    Ok(get_integrations_inventory(&ws, &state.paths).await)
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
            "blender",
            "Blender",
            "Read-only scene and object inspection through Blender Lab MCP",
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
pub async fn reveal_blender_addon(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let addon = cemp_mcp::workflows::blender::bundled_addon(state.paths.resource_dir.as_deref())
        .ok_or("Bundled Blender Lab add-on not found.")?;
    app.opener()
        .reveal_item_in_dir(addon)
        .map_err(|e| e.to_string())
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportSummaryResponse {
    pub generated_at: String,
    pub app_version: String,
    pub cemp_version: String,
    pub os: String,
    pub arch: String,
    pub active_profiles: Vec<String>,
    pub host_summary: Vec<String>,
    pub redacted_text: String,
}

/// Scrubs user-identifying home paths, environment home variables, Bearer tokens, and secret
/// assignments before exposing diagnostics text to copy-paste support channels.
pub fn redact_support_text(input: &str) -> String {
    let mut out = input.to_string();
    for env_key in ["USERPROFILE", "HOME", "LOCALAPPDATA", "APPDATA"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if trimmed.len() >= 3 {
                out = out.replace(trimmed, &format!("<{env_key}>"));
                let fwd = trimmed.replace('\\', "/");
                out = out.replace(&fwd, &format!("<{env_key}>"));
            }
        }
    }

    // Also scrub generic C:\Users\<user> or /home/<user> or /Users/<user> segments.
    for prefix in ["\\Users\\", "/Users/", "/home/"] {
        let mut cursor = 0usize;
        while let Some(rel) = out[cursor..].find(prefix) {
            let start = cursor + rel + prefix.len();
            let end_rel = out[start..]
                .find(['\\', '/', ' ', '"', '\'', '\r', '\n', ';', ','])
                .unwrap_or(out.len() - start);
            if end_rel > 0 {
                out.replace_range(start..start + end_rel, "<USER>");
                cursor = start + "<USER>".len();
            } else {
                cursor = start;
            }
        }
    }

    // Scrub Bearer <token> sequences case-insensitively.
    let lower = out.to_ascii_lowercase();
    if lower.contains("bearer ") {
        let mut rebuilt = String::with_capacity(out.len());
        let mut idx = 0usize;
        let bytes = out.as_bytes();
        let low_bytes = lower.as_bytes();
        while idx < bytes.len() {
            if idx + 7 <= low_bytes.len() && &low_bytes[idx..idx + 7] == b"bearer " {
                rebuilt.push_str("Bearer <REDACTED>");
                idx += 7;
                while idx < bytes.len()
                    && !matches!(
                        bytes[idx],
                        b' ' | b'\t' | b'\r' | b'\n' | b'"' | b'\'' | b';'
                    )
                {
                    idx += 1;
                }
            } else if let Some(ch) = out[idx..].chars().next() {
                rebuilt.push(ch);
                idx += ch.len_utf8();
            } else {
                break;
            }
        }
        out = rebuilt;
    }

    // Scrub common key=val or key: val secrets (token=, api_key=, password=, secret=).
    for kw in ["token", "api_key", "apikey", "password", "secret"] {
        for sep in ['=', ':'] {
            let needle = format!("{kw}{sep}");
            let mut scan = 0usize;
            while let Some(pos) = out[scan..].to_ascii_lowercase().find(&needle) {
                let val_start = scan + pos + needle.len();
                let mut trimmed_start = val_start;
                while trimmed_start < out.len()
                    && out.as_bytes()[trimmed_start].is_ascii_whitespace()
                {
                    trimmed_start += 1;
                }
                let val_end_rel = out[trimmed_start..]
                    .find([' ', '\t', '\r', '\n', ';', ',', '"', '\''])
                    .unwrap_or(out.len() - trimmed_start);
                if val_end_rel > 0 {
                    out.replace_range(trimmed_start..trimmed_start + val_end_rel, "<REDACTED>");
                    scan = trimmed_start + "<REDACTED>".len();
                } else {
                    scan = trimmed_start;
                }
            }
        }
    }

    out
}

#[tauri::command]
pub async fn get_support_summary(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppRuntime>,
) -> Result<SupportSummaryResponse, String> {
    let settings = state.settings.read().await.clone();
    let status = state.supervisor.status().await;
    let ws = PathBuf::from(&settings.workspace_path);
    let sys = handle_system_info(&ws);
    let logs = state.logs.list();

    let app_version = env!("CARGO_PKG_VERSION").to_string();
    let os = std::env::consts::OS.to_string();
    let arch = std::env::consts::ARCH.to_string();
    let generated_at = chrono::Utc::now().to_rfc3339();

    let host_summary = vec![
        format!(
            "Approval signing (desktop process): {}",
            if sys.approval_signing_available {
                "configured"
            } else {
                "unavailable"
            }
        ),
        format!(
            "AutoCAD: {}",
            if sys.autocad_installed {
                "detected"
            } else {
                "not_detected"
            }
        ),
        format!(
            "SAP2000: {}",
            if sys.sap2000_installed {
                "detected"
            } else {
                "not_detected"
            }
        ),
        format!(
            "Excel: {}",
            if sys.excel_installed {
                "detected"
            } else {
                "not_detected"
            }
        ),
        format!(
            "Primavera P6: {}",
            if sys.primavera_installed {
                "detected"
            } else {
                "not_detected"
            }
        ),
        format!(
            "RFEM 6: {}",
            if sys.rfem_installed {
                "detected"
            } else {
                "not_detected"
            }
        ),
    ];

    let mut lines = vec![
        format!("CEMP Support Summary ({generated_at})"),
        format!(
            "App: {} v{} (cemp-mcp v{})",
            app.package_info().name,
            app_version,
            status.cemp_version
        ),
        format!("Platform: {os}/{arch}"),
        format!(
            "Server: {:?} | Transport: {} | Sessions: {} | VerifiedTools: {:?}",
            status.state, status.transport, status.connected_sessions, status.verified_tool_count
        ),
        format!("Active Profiles: {}", settings.profiles.join(", ")),
        format!(
            "Workspace: {}",
            redact_support_text(&settings.workspace_path)
        ),
        format!(
            "Config Dir: {}",
            redact_support_text(&state.paths.config_dir.to_string_lossy())
        ),
        format!("Host Detection: {}", host_summary.join(" | ")),
    ];

    if let Some(ref err) = status.last_error {
        lines.push(format!("Last Server Error: {}", redact_support_text(err)));
    }
    lines.push("Recent Logs (redacted, last 15):".to_string());
    let start_idx = logs.len().saturating_sub(15);
    for entry in &logs[start_idx..] {
        lines.push(format!(
            "  [{}] {:?} [{}] {}",
            entry.timestamp,
            entry.level,
            entry.subsystem,
            redact_support_text(&entry.message)
        ));
    }

    Ok(SupportSummaryResponse {
        generated_at,
        app_version,
        cemp_version: status.cemp_version,
        os,
        arch,
        active_profiles: settings.profiles,
        host_summary,
        redacted_text: lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::redact_support_text;

    #[test]
    fn support_summary_redacts_user_paths_and_tokens() {
        let raw = "Connected C:\\Users\\Alice\\Documents\\cemp-ws with Bearer eyJhbGciOi.abc.123 and token=supersecret123!";
        let redacted = redact_support_text(raw);
        assert!(!redacted.contains("Alice"));
        assert!(!redacted.contains("eyJhbGciOi"));
        assert!(!redacted.contains("supersecret123!"));
        assert!(redacted.contains("<USER>") || redacted.contains("<USERPROFILE>"));
        assert!(redacted.contains("Bearer <REDACTED>"));
        assert!(redacted.contains("token=<REDACTED>"));
    }
}
