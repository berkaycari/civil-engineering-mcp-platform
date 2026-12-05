//! Google Antigravity one-click MCP integration adapter.
//!
//! Verified schema (`https://antigravity.google/docs/ide-mcp`):
//! - Global config: `~/.gemini/config/mcp_config.json`
//! - Workspace config: `<workspace>/.agents/mcp_config.json`
//! - Streamable HTTP entry under `mcpServers.<name>`:
//!   `{ "serverUrl": "http://127.0.0.1:<port>/mcp", "headers": { "Authorization": "Bearer <token>" } }`

use super::{
    classify_http_client_session_status, create_config_backup, find_cli_binary, find_latest_backup,
    is_server_running_healthy, read_existing_json_object, write_file_atomic, AgentClientId,
    AgentClientInfo, AgentConfigValidationReport, AgentConnectionStatus, ConnectAgentResult,
};
use crate::state::{AgentScope, DesktopLogStore, DesktopPaths, LogLevel};
use crate::supervisor::ServerStatusSnapshot;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub fn antigravity_global_config_path() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let config_path = home.join(".gemini").join("config").join("mcp_config.json");
    let antigravity_path = home
        .join(".gemini")
        .join("antigravity")
        .join("mcp_config.json");
    if config_path.is_file() {
        return Some(config_path);
    }
    if antigravity_path.is_file() {
        return Some(antigravity_path);
    }
    if home.join(".gemini").join("antigravity").is_dir()
        && !home.join(".gemini").join("config").is_dir()
    {
        return Some(antigravity_path);
    }
    Some(config_path)
}

pub fn antigravity_workspace_config_path(workspace: &Path) -> PathBuf {
    workspace.join(".agents").join("mcp_config.json")
}

pub fn antigravity_target_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => antigravity_global_config_path(),
        AgentScope::Workspace => Some(antigravity_workspace_config_path(workspace)),
    }
}

/// Detects whether Google Antigravity is installed on the current host.
pub fn detect_antigravity_installation() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("antigravity") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    let mut exe_candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local_p = PathBuf::from(local);
            exe_candidates.push(
                local_p
                    .join("Programs")
                    .join("Antigravity")
                    .join("Antigravity.exe"),
            );
            exe_candidates.push(local_p.join("Antigravity").join("Antigravity.exe"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let pf_p = PathBuf::from(pf);
            exe_candidates.push(pf_p.join("Antigravity").join("Antigravity.exe"));
            exe_candidates.push(
                pf_p.join("Google")
                    .join("Antigravity")
                    .join("Antigravity.exe"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        exe_candidates.push(PathBuf::from("/Applications/Antigravity.app"));
        if let Some(home) = dirs::home_dir() {
            exe_candidates.push(home.join("Applications").join("Antigravity.app"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        exe_candidates.push(PathBuf::from("/usr/bin/antigravity"));
        exe_candidates.push(PathBuf::from("/usr/local/bin/antigravity"));
        if let Some(home) = dirs::home_dir() {
            exe_candidates.push(home.join(".local").join("bin").join("antigravity"));
        }
    }

    for cand in exe_candidates {
        if cand.exists() {
            return (true, Some(cand.to_string_lossy().to_string()));
        }
    }

    // Also check Antigravity state directory (`~/.gemini/antigravity` or `~/.gemini/config/mcp_config.json`)
    if let Some(home) = dirs::home_dir() {
        let gemini_agy = home.join(".gemini").join("antigravity");
        if gemini_agy.is_dir() {
            return (true, Some(gemini_agy.to_string_lossy().to_string()));
        }
        let gemini_cfg = home.join(".gemini").join("config");
        if gemini_cfg.is_dir() {
            return (true, Some(gemini_cfg.to_string_lossy().to_string()));
        }
    }

    (false, None)
}

fn find_cemp_entry_key<'a>(
    servers: &'a Map<String, Value>,
    preferred_name: &str,
) -> Option<&'a str> {
    if let Some((k, _)) = servers.get_key_value(preferred_name) {
        return Some(k.as_str());
    }
    for (k, v) in servers {
        if k.eq_ignore_ascii_case("cemp") || k.eq_ignore_ascii_case("cemp-desktop") {
            return Some(k.as_str());
        }
        if let Some(url) = v
            .get("serverUrl")
            .or_else(|| v.get("url"))
            .and_then(Value::as_str)
        {
            if url.starts_with("http://127.0.0.1:") && url.ends_with("/mcp") {
                return Some(k.as_str());
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_antigravity(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    preferred_server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_antigravity_installation();
    let default_global = antigravity_global_config_path();
    let default_ws = antigravity_workspace_config_path(workspace);
    let global_path = global_override
        .map(PathBuf::from)
        .or_else(|| default_global.clone());
    let ws_path = ws_override
        .map(PathBuf::from)
        .unwrap_or_else(|| default_ws.clone());
    let target_path = match scope {
        AgentScope::Global => global_path.clone(),
        AgentScope::Workspace => Some(ws_path.clone()),
    };

    let mut configured = false;
    let mut configured_server_name = None;
    let mut configured_endpoint = None;
    let mut configured_transport = None;
    let mut unrelated_server_count = 0usize;
    let mut config_valid = true;
    let mut validation_error = None;

    if let Some(ref cfg_path) = target_path {
        if cfg_path.is_file() {
            match read_existing_json_object(cfg_path) {
                Ok(root) => {
                    if let Some(servers) = root.get("mcpServers").and_then(Value::as_object) {
                        if let Some(found_key) = find_cemp_entry_key(servers, preferred_server_name)
                        {
                            configured = true;
                            configured_server_name = Some(found_key.to_string());
                            let entry = &servers[found_key];
                            if let Some(url) = entry.get("serverUrl").and_then(Value::as_str) {
                                configured_endpoint = Some(url.to_string());
                                configured_transport = Some("streamable_http".to_string());
                            } else if entry.get("command").is_some() {
                                configured_transport = Some("stdio".to_string());
                            }
                            unrelated_server_count = servers.len().saturating_sub(1);
                        } else {
                            unrelated_server_count = servers.len();
                        }
                    }
                }
                Err(err) => {
                    config_valid = false;
                    validation_error = Some(err);
                }
            }
        }
    }

    let (status, status_detail) = if !config_valid {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Antigravity config JSON error: {}",
                validation_error.as_deref().unwrap_or("invalid JSON")
            ),
        )
    } else if !installed {
        (
            AgentConnectionStatus::NotInstalled,
            "Google Antigravity installation was not detected on this machine.".to_string(),
        )
    } else if !configured {
        (
            AgentConnectionStatus::NotConfigured,
            format!(
                "Antigravity detected; click Connect to Agent to register CEMP ({} unrelated MCP server(s) preserved).",
                unrelated_server_count
            ),
        )
    } else if configured_transport.as_deref() == Some("stdio") {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            "Stdio MCP configuration installed for Antigravity. Refresh MCP Servers in Antigravity to launch a stdio session.".to_string(),
        )
    } else if !is_server_running_healthy(server_status) {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            "CEMP configuration is installed in Antigravity, but the managed CEMP server is currently stopped.".to_string(),
        )
    } else if configured_transport.as_deref() == Some("streamable_http")
        && configured_endpoint.as_deref() != server_status.endpoint.as_deref()
    {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Configured endpoint ({}) differs from active CEMP server ({}). Click Connect / Update to repair.",
                configured_endpoint.as_deref().unwrap_or("none"),
                server_status.endpoint.as_deref().unwrap_or("none")
            ),
        )
    } else {
        classify_http_client_session_status(
            AgentClientId::Antigravity,
            AgentClientId::Antigravity.display_name(),
            "Reload MCP Servers in Antigravity (or restart Antigravity) to establish an active session.",
            server_status,
        )
    };

    let latest_backup = target_path
        .as_ref()
        .and_then(|p| find_latest_backup(AgentClientId::Antigravity, p, &paths.backups_dir));

    AgentClientInfo {
        id: AgentClientId::Antigravity,
        name: AgentClientId::Antigravity.display_name().to_string(),
        priority: 1,
        installed: installed || configured,
        install_path,
        supported_on_os: true,
        supported_transports: vec!["streamable_http".to_string(), "stdio".to_string()],
        preferred_transport: "streamable_http".to_string(),
        supports_global: true,
        supports_workspace: true,
        global_config_path: global_path.map(|p| p.to_string_lossy().to_string()),
        workspace_config_path: Some(ws_path.to_string_lossy().to_string()),
        active_config_path: target_path.map(|p| p.to_string_lossy().to_string()),
        example_global_config_path: default_global.map(|p| p.to_string_lossy().to_string()),
        example_workspace_config_path: Some(default_ws.to_string_lossy().to_string()),
        active_scope: scope,
        configured,
        configured_server_name,
        configured_endpoint,
        configured_transport,
        unrelated_server_count,
        status,
        status_detail,
        reload_guidance: "In Antigravity IDE: open the Agent side panel -> '...' menu -> MCP Servers -> Manage MCP Servers -> Refresh (or restart Antigravity if tools do not appear immediately).".to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn connect_antigravity(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    endpoint: &str,
    bearer_token: &str,
    overwrite_existing: bool,
    server_status: &ServerStatusSnapshot,
    logs: &DesktopLogStore,
    override_path: Option<&Path>,
) -> Result<ConnectAgentResult, String> {
    let target_path = override_path
        .map(PathBuf::from)
        .or_else(|| antigravity_target_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Antigravity config path on this OS".to_string())?;

    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = match root.get("mcpServers") {
        Some(Value::Object(obj)) => obj.clone(),
        Some(_) => {
            return Err(format!(
                "Existing '{}' has non-object 'mcpServers' field; refusing to overwrite.",
                target_path.display()
            ))
        }
        None => Map::new(),
    };

    if let Some(existing_key) = find_cemp_entry_key(&servers, server_name) {
        let existing_key_owned = existing_key.to_string();
        if !overwrite_existing {
            return Err(format!(
                "CONFLICT: Antigravity configuration already contains entry '{}' in '{}'. Confirm Update/Repair to replace it without duplicating entries.",
                existing_key_owned,
                target_path.display()
            ));
        }
        if existing_key_owned != server_name {
            servers.remove(&existing_key_owned);
        }
    }

    let backup =
        create_config_backup(AgentClientId::Antigravity, &target_path, &paths.backups_dir)?;

    let cemp_entry = json!({
        "serverUrl": endpoint,
        "headers": {
            "Authorization": format!("Bearer {bearer_token}")
        }
    });
    let action_taken = if servers.contains_key(server_name) {
        "updated"
    } else {
        "installed"
    };
    servers.insert(server_name.to_string(), cemp_entry);
    root.insert("mcpServers".to_string(), Value::Object(servers));

    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Failed to serialize Antigravity config: {e}"))?;
    // Validate JSON roundtrip before writing
    let _: Value = serde_json::from_str(&serialized)
        .map_err(|e| format!("Generated config validation failed: {e}"))?;

    write_file_atomic(&target_path, &format!("{serialized}\n"))?;

    // Verify written file parses cleanly and contains the exact endpoint
    let verification = validate_antigravity_config(
        scope,
        workspace,
        server_name,
        server_status,
        Some(&target_path),
    );
    if !verification.valid_json || !verification.has_cemp_entry {
        return Err(format!(
            "Post-write verification failed on '{}': {:?}",
            target_path.display(),
            verification.errors
        ));
    }

    logs.push(
        LogLevel::Info,
        "agent:antigravity",
        &format!(
            "Antigravity MCP configuration {} at {} (server '{}', endpoint {})",
            action_taken,
            target_path.display(),
            server_name,
            endpoint
        ),
        Some(format!("backup_id={}", backup.backup_id)),
    );

    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_antigravity(
        paths,
        workspace,
        scope,
        server_name,
        server_status,
        global_ov,
        ws_ov,
    );
    let requires_restart = client.status != AgentConnectionStatus::Connected;
    let message = format!(
        "CEMP entry '{}' {} in Antigravity ({}). Backup saved as {}. {}",
        server_name,
        action_taken,
        target_path.display(),
        backup.backup_id,
        if requires_restart {
            "Reload MCP Servers or restart Antigravity to activate tools."
        } else {
            "Active connection verified."
        }
    );

    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: action_taken.to_string(),
        requires_restart,
        message,
    })
}

pub fn disconnect_antigravity(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    logs: &DesktopLogStore,
    override_path: Option<&Path>,
) -> Result<ConnectAgentResult, String> {
    let target_path = override_path
        .map(PathBuf::from)
        .or_else(|| antigravity_target_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Antigravity config path".to_string())?;
    if !target_path.is_file() {
        return Err(format!(
            "Antigravity configuration file does not exist at '{}'",
            target_path.display()
        ));
    }

    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = root
        .get("mcpServers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let key_to_remove = find_cemp_entry_key(&servers, server_name)
        .map(ToString::to_string)
        .ok_or_else(|| {
            format!(
                "No CEMP entry found in Antigravity configuration '{}'",
                target_path.display()
            )
        })?;

    let backup =
        create_config_backup(AgentClientId::Antigravity, &target_path, &paths.backups_dir)?;
    servers.remove(&key_to_remove);
    root.insert("mcpServers".to_string(), Value::Object(servers));

    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize Antigravity config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;

    logs.push(
        LogLevel::Info,
        "agent:antigravity",
        &format!(
            "Removed CEMP entry '{}' from Antigravity configuration {} (unrelated entries preserved)",
            key_to_remove,
            target_path.display()
        ),
        Some(format!("backup_id={}", backup.backup_id)),
    );

    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_antigravity(
        paths,
        workspace,
        scope,
        server_name,
        server_status,
        global_ov,
        ws_ov,
    );
    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: "disconnected".to_string(),
        requires_restart: true,
        message: format!(
            "Removed '{}' from {}. Unrelated MCP servers remain intact. Note: stopping the CEMP server itself will also disconnect any other connected clients.",
            key_to_remove,
            target_path.display()
        ),
    })
}

pub fn validate_antigravity_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    override_path: Option<&Path>,
) -> AgentConfigValidationReport {
    let target_path = override_path
        .map(PathBuf::from)
        .or_else(|| antigravity_target_config_path(scope, workspace))
        .unwrap_or_else(|| PathBuf::from("unknown"));
    let exists = target_path.is_file();
    if !exists {
        return AgentConfigValidationReport {
            client_id: AgentClientId::Antigravity,
            config_path: target_path.to_string_lossy().to_string(),
            exists: false,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec!["Configuration file does not exist".to_string()],
        };
    }

    match read_existing_json_object(&target_path) {
        Ok(root) => {
            let mut errors = Vec::new();
            let servers = root.get("mcpServers").and_then(Value::as_object);
            let mut has_cemp_entry = false;
            let mut entry_matches_server = false;
            let mut unrelated_entries = Vec::new();

            if let Some(map) = servers {
                let found_key = find_cemp_entry_key(map, server_name).map(ToString::to_string);
                for (k, v) in map {
                    if found_key.as_deref() == Some(k.as_str()) {
                        has_cemp_entry = true;
                        let url = v.get("serverUrl").and_then(Value::as_str);
                        if url.is_none() && v.get("command").is_none() {
                            errors.push(format!("Entry '{k}' lacks 'serverUrl' or 'command'"));
                        }
                        if let (Some(u), Some(ep)) = (url, server_status.endpoint.as_deref()) {
                            entry_matches_server = u == ep;
                        }
                    } else {
                        unrelated_entries.push(k.clone());
                    }
                }
            } else {
                errors.push("Missing 'mcpServers' object".to_string());
            }

            AgentConfigValidationReport {
                client_id: AgentClientId::Antigravity,
                config_path: target_path.to_string_lossy().to_string(),
                exists: true,
                valid_json: true,
                has_cemp_entry,
                entry_matches_server,
                unrelated_entries,
                errors,
            }
        }
        Err(err) => AgentConfigValidationReport {
            client_id: AgentClientId::Antigravity,
            config_path: target_path.to_string_lossy().to_string(),
            exists: true,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec![err],
        },
    }
}
