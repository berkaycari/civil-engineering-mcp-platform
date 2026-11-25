//! Client-specific MCP configuration adapters for Claude Desktop, Cursor, and Visual Studio Code.

use super::{
    create_config_backup, find_cli_binary, find_latest_backup, is_server_running_healthy,
    read_existing_json_object, write_file_atomic, AgentClientId, AgentClientInfo,
    AgentConfigValidationReport, AgentConnectionStatus, ConnectAgentResult,
};
use crate::state::{AgentScope, DesktopLogStore, DesktopPaths, LogLevel};
use crate::supervisor::ServerStatusSnapshot;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub fn claude_desktop_config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(
                PathBuf::from(appdata)
                    .join("Claude")
                    .join("claude_desktop_config.json"),
            );
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir().map(|h| {
            h.join("Library")
                .join("Application Support")
                .join("Claude")
                .join("claude_desktop_config.json")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs::config_dir().map(|c| c.join("Claude").join("claude_desktop_config.json"))
    }
}

fn detect_claude_desktop() -> (bool, Option<String>, bool) {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        return (false, None, false);
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        if let Some(cfg) = claude_desktop_config_path() {
            if cfg.parent().is_some_and(|p| p.is_dir()) {
                return (true, Some(cfg.to_string_lossy().to_string()), true);
            }
        }
        #[cfg(windows)]
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let exe = PathBuf::from(local)
                .join("AnthropicClaude")
                .join("claude.exe");
            if exe.is_file() {
                return (true, Some(exe.to_string_lossy().to_string()), true);
            }
        }
        #[cfg(target_os = "macos")]
        {
            let app = PathBuf::from("/Applications/Claude.app");
            if app.exists() {
                return (true, Some(app.to_string_lossy().to_string()), true);
            }
        }
        (false, None, true)
    }
}

pub fn inspect_claude_desktop(
    paths: &DesktopPaths,
    workspace: &Path,
    preferred_server_name: &str,
    _server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path, supported_on_os) = detect_claude_desktop();
    let default_cfg = claude_desktop_config_path();
    let cfg_path = global_override
        .map(PathBuf::from)
        .or_else(|| default_cfg.clone());
    let mut configured = false;
    let mut configured_server_name = None;
    let mut configured_transport = None;
    let mut unrelated_server_count = 0usize;
    let mut config_valid = true;
    let mut validation_error = None;

    if let Some(ref p) = cfg_path {
        if p.is_file() {
            match read_existing_json_object(p) {
                Ok(root) => {
                    if let Some(servers) = root.get("mcpServers").and_then(Value::as_object) {
                        if servers.contains_key(preferred_server_name) {
                            configured = true;
                            configured_server_name = Some(preferred_server_name.to_string());
                            configured_transport = Some("stdio".to_string());
                            unrelated_server_count = servers.len().saturating_sub(1);
                        } else {
                            unrelated_server_count = servers.len();
                        }
                    }
                }
                Err(e) => {
                    config_valid = false;
                    validation_error = Some(e);
                }
            }
        }
    }

    let (status, status_detail) = if !supported_on_os {
        (
            AgentConnectionStatus::Unsupported,
            "Claude Desktop is officially available on Windows and macOS.".to_string(),
        )
    } else if !config_valid {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Claude Desktop config JSON invalid: {}",
                validation_error.as_deref().unwrap_or("parse error")
            ),
        )
    } else if !installed {
        (
            AgentConnectionStatus::NotInstalled,
            "Claude Desktop installation was not detected on this machine.".to_string(),
        )
    } else if !configured {
        (
            AgentConnectionStatus::NotConfigured,
            "Claude Desktop detected. Uses local stdio transport via bundled cemp-mcp binary."
                .to_string(),
        )
    } else {
        (
            AgentConnectionStatus::RestartRequired,
            "CEMP stdio configuration installed in Claude Desktop. Restart Claude Desktop to reload MCP tools."
                .to_string(),
        )
    };

    let latest_backup = cfg_path
        .as_ref()
        .and_then(|p| find_latest_backup(AgentClientId::ClaudeDesktop, p, &paths.backups_dir));

    AgentClientInfo {
        id: AgentClientId::ClaudeDesktop,
        name: AgentClientId::ClaudeDesktop.display_name().to_string(),
        priority: 2,
        installed: installed || configured,
        install_path,
        supported_on_os,
        supported_transports: vec!["stdio".to_string()],
        preferred_transport: "stdio".to_string(),
        supports_global: true,
        supports_workspace: false,
        global_config_path: cfg_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        workspace_config_path: Some(workspace.to_string_lossy().to_string()),
        active_config_path: cfg_path.map(|p| p.to_string_lossy().to_string()),
        example_global_config_path: default_cfg.map(|p| p.to_string_lossy().to_string()),
        example_workspace_config_path: None,
        active_scope: AgentScope::Global,
        configured,
        configured_server_name,
        configured_endpoint: None,
        configured_transport,
        unrelated_server_count,
        status,
        status_detail,
        reload_guidance: "Quit and reopen Claude Desktop completely so it reads claude_desktop_config.json and launches cemp-mcp over stdio.".to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn connect_claude_desktop_stdio(
    paths: &DesktopPaths,
    workspace: &Path,
    server_name: &str,
    cemp_bin: &Path,
    profiles: &[String],
    overwrite_existing: bool,
    server_status: &ServerStatusSnapshot,
    logs: &DesktopLogStore,
    override_path: Option<&Path>,
) -> Result<ConnectAgentResult, String> {
    let target_path = override_path
        .map(PathBuf::from)
        .or_else(claude_desktop_config_path)
        .ok_or_else(|| "Unable to resolve claude_desktop_config.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = match root.get("mcpServers") {
        Some(Value::Object(obj)) => obj.clone(),
        Some(_) => {
            return Err("Existing 'mcpServers' in Claude config is not an object".to_string())
        }
        None => Map::new(),
    };
    if servers.contains_key(server_name) && !overwrite_existing {
        return Err(format!(
            "CONFLICT: Claude Desktop already contains entry '{server_name}'. Confirm Update/Repair to update it."
        ));
    }

    let backup = create_config_backup(
        AgentClientId::ClaudeDesktop,
        &target_path,
        &paths.backups_dir,
    )?;
    let profile_csv = if profiles.is_empty() {
        "core".to_string()
    } else {
        profiles.join(",")
    };
    let entry = json!({
        "command": cemp_bin.to_string_lossy(),
        "args": [
            "--workspace",
            workspace.to_string_lossy(),
            "--profiles",
            profile_csv
        ]
    });
    let action_taken = if servers.contains_key(server_name) {
        "updated"
    } else {
        "installed"
    };
    servers.insert(server_name.to_string(), entry);
    root.insert("mcpServers".to_string(), Value::Object(servers));

    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize Claude config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:claude_desktop",
        &format!(
            "Claude Desktop stdio MCP configuration {} at {}",
            action_taken,
            target_path.display()
        ),
        Some(format!("backup_id={}", backup.backup_id)),
    );

    let client =
        inspect_claude_desktop(paths, workspace, server_name, server_status, override_path);
    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: action_taken.to_string(),
        requires_restart: true,
        message: format!(
            "CEMP stdio entry '{}' {} in Claude Desktop ({}). Restart Claude Desktop to activate.",
            server_name,
            action_taken,
            target_path.display()
        ),
    })
}

pub fn disconnect_claude_desktop(
    paths: &DesktopPaths,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    logs: &DesktopLogStore,
    override_path: Option<&Path>,
) -> Result<ConnectAgentResult, String> {
    let target_path = override_path
        .map(PathBuf::from)
        .or_else(claude_desktop_config_path)
        .ok_or_else(|| "Unable to resolve claude_desktop_config.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = root
        .get("mcpServers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if servers.remove(server_name).is_none() {
        return Err(format!(
            "No CEMP entry '{server_name}' found in Claude Desktop configuration"
        ));
    }
    let backup = create_config_backup(
        AgentClientId::ClaudeDesktop,
        &target_path,
        &paths.backups_dir,
    )?;
    root.insert("mcpServers".to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize Claude config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:claude_desktop",
        &format!("Removed '{server_name}' from {}", target_path.display()),
        None,
    );
    let client =
        inspect_claude_desktop(paths, workspace, server_name, server_status, override_path);
    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: "disconnected".to_string(),
        requires_restart: true,
        message: format!("Removed '{server_name}' from Claude Desktop configuration."),
    })
}

pub fn validate_claude_config(server_name: &str) -> AgentConfigValidationReport {
    let target_path = claude_desktop_config_path().unwrap_or_else(|| PathBuf::from("unknown"));
    validate_mcp_servers_file(
        AgentClientId::ClaudeDesktop,
        &target_path,
        server_name,
        "command",
        None,
    )
}

// -----------------------------------------------------------------------------
// Cursor
// -----------------------------------------------------------------------------

pub fn cursor_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => dirs::home_dir().map(|h| h.join(".cursor").join("mcp.json")),
        AgentScope::Workspace => Some(workspace.join(".cursor").join("mcp.json")),
    }
}

fn detect_cursor() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("cursor") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    if let Some(home) = dirs::home_dir() {
        let dot_cursor = home.join(".cursor");
        if dot_cursor.is_dir() {
            return (true, Some(dot_cursor.to_string_lossy().to_string()));
        }
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join("Cursor");
        if dir.is_dir() {
            return (true, Some(dir.to_string_lossy().to_string()));
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local_p = PathBuf::from(local);
        for candidate in [
            local_p.join("Programs").join("cursor").join("Cursor.exe"),
            local_p.join("cursor").join("Cursor.exe"),
        ] {
            if candidate.is_file() {
                return (true, Some(candidate.to_string_lossy().to_string()));
            }
        }
    }
    #[cfg(windows)]
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let exe = PathBuf::from(pf).join("Cursor").join("Cursor.exe");
        if exe.is_file() {
            return (true, Some(exe.to_string_lossy().to_string()));
        }
    }
    #[cfg(target_os = "macos")]
    if Path::new("/Applications/Cursor.app").exists() {
        return (true, Some("/Applications/Cursor.app".to_string()));
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_cursor(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_cursor();
    let default_global = cursor_config_path(AgentScope::Global, workspace);
    let default_ws = cursor_config_path(AgentScope::Workspace, workspace);
    let global_path = global_override
        .map(PathBuf::from)
        .or_else(|| default_global.clone());
    let ws_path = ws_override
        .map(PathBuf::from)
        .or_else(|| default_ws.clone());
    let target_path = match scope {
        AgentScope::Global => global_path.clone(),
        AgentScope::Workspace => ws_path.clone(),
    };

    inspect_http_mcp_servers_client(
        AgentClientId::Cursor,
        3,
        installed,
        install_path,
        global_path,
        ws_path,
        target_path,
        default_global,
        default_ws,
        scope,
        server_name,
        "url",
        server_status,
        paths,
        "In Cursor: open Settings -> Cursor Settings -> MCP and click refresh, or reload the Cursor window.",
    )
}

#[allow(clippy::too_many_arguments)]
pub fn connect_cursor(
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
        .or_else(|| cursor_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Cursor mcp.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = match root.get("mcpServers") {
        Some(Value::Object(obj)) => obj.clone(),
        Some(_) => {
            return Err("Existing 'mcpServers' in Cursor config is not an object".to_string())
        }
        None => Map::new(),
    };
    if servers.contains_key(server_name) && !overwrite_existing {
        return Err(format!(
            "CONFLICT: Cursor already contains entry '{server_name}' in '{}'. Confirm Update/Repair.",
            target_path.display()
        ));
    }
    let backup = create_config_backup(AgentClientId::Cursor, &target_path, &paths.backups_dir)?;
    let action_taken = if servers.contains_key(server_name) {
        "updated"
    } else {
        "installed"
    };
    servers.insert(
        server_name.to_string(),
        json!({
            "url": endpoint,
            "headers": {
                "Authorization": format!("Bearer {bearer_token}")
            }
        }),
    );
    root.insert("mcpServers".to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize Cursor config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:cursor",
        &format!(
            "Cursor MCP configuration {} at {}",
            action_taken,
            target_path.display()
        ),
        None,
    );
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_cursor(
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
        action_taken: action_taken.to_string(),
        requires_restart: true,
        message: format!(
            "CEMP entry '{}' {} in Cursor ({}). Refresh MCP in Cursor Settings.",
            server_name,
            action_taken,
            target_path.display()
        ),
    })
}

pub fn disconnect_cursor(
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
        .or_else(|| cursor_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Cursor mcp.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = root
        .get("mcpServers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if servers.remove(server_name).is_none() {
        return Err(format!(
            "No CEMP entry '{server_name}' found in Cursor config"
        ));
    }
    let backup = create_config_backup(AgentClientId::Cursor, &target_path, &paths.backups_dir)?;
    root.insert("mcpServers".to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize Cursor config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:cursor",
        &format!("Removed '{server_name}' from {}", target_path.display()),
        None,
    );
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_cursor(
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
        message: format!("Removed '{server_name}' from Cursor configuration."),
    })
}

pub fn validate_cursor_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target_path =
        cursor_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    validate_mcp_servers_file(
        AgentClientId::Cursor,
        &target_path,
        server_name,
        "url",
        server_status.endpoint.as_deref(),
    )
}

// -----------------------------------------------------------------------------
// Visual Studio Code (.vscode/mcp.json + user mcp.json)
// -----------------------------------------------------------------------------

pub fn vscode_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => {
            #[cfg(windows)]
            {
                std::env::var_os("APPDATA")
                    .map(|a| PathBuf::from(a).join("Code").join("User").join("mcp.json"))
            }
            #[cfg(target_os = "macos")]
            {
                dirs::home_dir().map(|h| {
                    h.join("Library")
                        .join("Application Support")
                        .join("Code")
                        .join("User")
                        .join("mcp.json")
                })
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                dirs::config_dir().map(|c| c.join("Code").join("User").join("mcp.json"))
            }
        }
        AgentScope::Workspace => Some(workspace.join(".vscode").join("mcp.json")),
    }
}

fn detect_vscode() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("code") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let exe = PathBuf::from(local)
                .join("Programs")
                .join("Microsoft VS Code")
                .join("Code.exe");
            if exe.is_file() {
                return (true, Some(exe.to_string_lossy().to_string()));
            }
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let exe = PathBuf::from(pf).join("Microsoft VS Code").join("Code.exe");
            if exe.is_file() {
                return (true, Some(exe.to_string_lossy().to_string()));
            }
        }
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            let exe = PathBuf::from(pf86)
                .join("Microsoft VS Code")
                .join("Code.exe");
            if exe.is_file() {
                return (true, Some(exe.to_string_lossy().to_string()));
            }
        }
    }
    #[cfg(target_os = "macos")]
    if Path::new("/Applications/Visual Studio Code.app").exists() {
        return (
            true,
            Some("/Applications/Visual Studio Code.app".to_string()),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if Path::new("/usr/bin/code").exists() {
        return (true, Some("/usr/bin/code".to_string()));
    }
    if let Some(cfg) = vscode_config_path(AgentScope::Global, Path::new(".")) {
        if cfg.parent().is_some_and(|p| p.is_dir()) {
            return (
                true,
                Some(cfg.parent().unwrap().to_string_lossy().to_string()),
            );
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_vscode(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_vscode();
    let default_global = vscode_config_path(AgentScope::Global, workspace);
    let default_ws = vscode_config_path(AgentScope::Workspace, workspace);
    let global_path = global_override
        .map(PathBuf::from)
        .or_else(|| default_global.clone());
    let ws_path = ws_override
        .map(PathBuf::from)
        .or_else(|| default_ws.clone());
    let target_path = match scope {
        AgentScope::Global => global_path.clone(),
        AgentScope::Workspace => ws_path.clone(),
    };

    let mut configured = false;
    let mut configured_server_name = None;
    let mut configured_endpoint = None;
    let mut configured_transport = None;
    let mut unrelated_server_count = 0usize;
    let mut config_valid = true;
    let mut validation_error = None;

    if let Some(ref p) = target_path {
        if p.is_file() {
            match read_existing_json_object(p) {
                Ok(root) => {
                    if let Some(servers) = root.get("servers").and_then(Value::as_object) {
                        if let Some(entry) = servers.get(server_name) {
                            configured = true;
                            configured_server_name = Some(server_name.to_string());
                            configured_endpoint = entry
                                .get("url")
                                .and_then(Value::as_str)
                                .map(ToString::to_string);
                            configured_transport = Some("streamable_http".to_string());
                            unrelated_server_count = servers.len().saturating_sub(1);
                        } else {
                            unrelated_server_count = servers.len();
                        }
                    }
                }
                Err(e) => {
                    config_valid = false;
                    validation_error = Some(e);
                }
            }
        }
    }

    let (status, status_detail) = compute_http_client_status(
        installed,
        configured,
        config_valid,
        validation_error.as_deref(),
        configured_endpoint.as_deref(),
        unrelated_server_count,
        server_status,
        "Visual Studio Code",
        "Run 'MCP: List Servers' -> Start/Restart in VS Code Command Palette.",
    );
    let latest_backup = target_path
        .as_ref()
        .and_then(|p| find_latest_backup(AgentClientId::Vscode, p, &paths.backups_dir));

    AgentClientInfo {
        id: AgentClientId::Vscode,
        name: AgentClientId::Vscode.display_name().to_string(),
        priority: 4,
        installed: installed || configured,
        install_path,
        supported_on_os: true,
        supported_transports: vec!["streamable_http".to_string(), "stdio".to_string()],
        preferred_transport: "streamable_http".to_string(),
        supports_global: true,
        supports_workspace: true,
        global_config_path: global_path.map(|p| p.to_string_lossy().to_string()),
        workspace_config_path: ws_path.map(|p| p.to_string_lossy().to_string()),
        active_config_path: target_path.map(|p| p.to_string_lossy().to_string()),
        example_global_config_path: default_global.map(|p| p.to_string_lossy().to_string()),
        example_workspace_config_path: default_ws.map(|p| p.to_string_lossy().to_string()),
        active_scope: scope,
        configured,
        configured_server_name,
        configured_endpoint,
        configured_transport,
        unrelated_server_count,
        status,
        status_detail,
        reload_guidance: "In VS Code: open Command Palette -> 'MCP: List Servers' and start/restart the CEMP server entry.".to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn connect_vscode(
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
        .or_else(|| vscode_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve VS Code mcp.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = match root.get("servers") {
        Some(Value::Object(obj)) => obj.clone(),
        Some(_) => {
            return Err("Existing 'servers' in VS Code mcp.json is not an object".to_string())
        }
        None => Map::new(),
    };
    if servers.contains_key(server_name) && !overwrite_existing {
        return Err(format!(
            "CONFLICT: VS Code already contains entry '{server_name}' in '{}'. Confirm Update/Repair.",
            target_path.display()
        ));
    }
    let backup = create_config_backup(AgentClientId::Vscode, &target_path, &paths.backups_dir)?;
    let action_taken = if servers.contains_key(server_name) {
        "updated"
    } else {
        "installed"
    };
    servers.insert(
        server_name.to_string(),
        json!({
            "type": "http",
            "url": endpoint,
            "headers": {
                "Authorization": format!("Bearer {bearer_token}")
            }
        }),
    );
    root.insert("servers".to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize VS Code config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:vscode",
        &format!(
            "VS Code MCP configuration {} at {}",
            action_taken,
            target_path.display()
        ),
        None,
    );
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_vscode(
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
        action_taken: action_taken.to_string(),
        requires_restart: true,
        message: format!(
            "CEMP entry '{}' {} in VS Code ({}).",
            server_name,
            action_taken,
            target_path.display()
        ),
    })
}

pub fn disconnect_vscode(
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
        .or_else(|| vscode_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve VS Code mcp.json path".to_string())?;
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = root
        .get("servers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if servers.remove(server_name).is_none() {
        return Err(format!(
            "No CEMP entry '{server_name}' found in VS Code config"
        ));
    }
    let backup = create_config_backup(AgentClientId::Vscode, &target_path, &paths.backups_dir)?;
    root.insert("servers".to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| format!("Serialize VS Code config failed: {e}"))?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        "agent:vscode",
        &format!("Removed '{server_name}' from {}", target_path.display()),
        None,
    );
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_vscode(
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
        message: format!("Removed '{server_name}' from VS Code configuration."),
    })
}

pub fn validate_vscode_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target_path =
        vscode_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    let exists = target_path.is_file();
    if !exists {
        return AgentConfigValidationReport {
            client_id: AgentClientId::Vscode,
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
            let mut has_cemp = false;
            let mut matches_ep = false;
            let mut unrelated = Vec::new();
            let mut errors = Vec::new();
            if let Some(map) = root.get("servers").and_then(Value::as_object) {
                for (k, v) in map {
                    if k == server_name {
                        has_cemp = true;
                        if let (Some(u), Some(ep)) = (
                            v.get("url").and_then(Value::as_str),
                            server_status.endpoint.as_deref(),
                        ) {
                            matches_ep = u == ep;
                        }
                    } else {
                        unrelated.push(k.clone());
                    }
                }
            } else {
                errors.push("Missing 'servers' object".to_string());
            }
            AgentConfigValidationReport {
                client_id: AgentClientId::Vscode,
                config_path: target_path.to_string_lossy().to_string(),
                exists: true,
                valid_json: true,
                has_cemp_entry: has_cemp,
                entry_matches_server: matches_ep,
                unrelated_entries: unrelated,
                errors,
            }
        }
        Err(e) => AgentConfigValidationReport {
            client_id: AgentClientId::Vscode,
            config_path: target_path.to_string_lossy().to_string(),
            exists: true,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec![e],
        },
    }
}

// -----------------------------------------------------------------------------
// Shared Helpers
// -----------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn inspect_http_mcp_servers_client(
    id: AgentClientId,
    priority: u8,
    installed: bool,
    install_path: Option<String>,
    global_path: Option<PathBuf>,
    ws_path: Option<PathBuf>,
    target_path: Option<PathBuf>,
    example_global_path: Option<PathBuf>,
    example_ws_path: Option<PathBuf>,
    scope: AgentScope,
    server_name: &str,
    url_key: &str,
    server_status: &ServerStatusSnapshot,
    paths: &DesktopPaths,
    reload_guidance: &str,
) -> AgentClientInfo {
    let mut configured = false;
    let mut configured_server_name = None;
    let mut configured_endpoint = None;
    let mut configured_transport = None;
    let mut unrelated_server_count = 0usize;
    let mut config_valid = true;
    let mut validation_error = None;

    if let Some(ref p) = target_path {
        if p.is_file() {
            match read_existing_json_object(p) {
                Ok(root) => {
                    if let Some(servers) = root.get("mcpServers").and_then(Value::as_object) {
                        if let Some(entry) = servers.get(server_name) {
                            configured = true;
                            configured_server_name = Some(server_name.to_string());
                            configured_endpoint = entry
                                .get(url_key)
                                .and_then(Value::as_str)
                                .map(ToString::to_string);
                            configured_transport = Some("streamable_http".to_string());
                            unrelated_server_count = servers.len().saturating_sub(1);
                        } else {
                            unrelated_server_count = servers.len();
                        }
                    }
                }
                Err(e) => {
                    config_valid = false;
                    validation_error = Some(e);
                }
            }
        }
    }

    let (status, status_detail) = compute_http_client_status(
        installed,
        configured,
        config_valid,
        validation_error.as_deref(),
        configured_endpoint.as_deref(),
        unrelated_server_count,
        server_status,
        id.display_name(),
        reload_guidance,
    );
    let latest_backup = target_path
        .as_ref()
        .and_then(|p| find_latest_backup(id, p, &paths.backups_dir));

    AgentClientInfo {
        id,
        name: id.display_name().to_string(),
        priority,
        installed: installed || configured,
        install_path,
        supported_on_os: true,
        supported_transports: vec!["streamable_http".to_string(), "stdio".to_string()],
        preferred_transport: "streamable_http".to_string(),
        supports_global: true,
        supports_workspace: true,
        global_config_path: global_path.map(|p| p.to_string_lossy().to_string()),
        workspace_config_path: ws_path.map(|p| p.to_string_lossy().to_string()),
        active_config_path: target_path.map(|p| p.to_string_lossy().to_string()),
        example_global_config_path: example_global_path.map(|p| p.to_string_lossy().to_string()),
        example_workspace_config_path: example_ws_path.map(|p| p.to_string_lossy().to_string()),
        active_scope: scope,
        configured,
        configured_server_name,
        configured_endpoint,
        configured_transport,
        unrelated_server_count,
        status,
        status_detail,
        reload_guidance: reload_guidance.to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_http_client_status(
    installed: bool,
    configured: bool,
    config_valid: bool,
    validation_error: Option<&str>,
    configured_endpoint: Option<&str>,
    unrelated_server_count: usize,
    server_status: &ServerStatusSnapshot,
    client_name: &str,
    reload_hint: &str,
) -> (AgentConnectionStatus, String) {
    if !config_valid {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "{client_name} config JSON error: {}",
                validation_error.unwrap_or("invalid JSON")
            ),
        )
    } else if !installed {
        (
            AgentConnectionStatus::NotInstalled,
            format!("{client_name} installation was not detected on this machine."),
        )
    } else if !configured {
        (
            AgentConnectionStatus::NotConfigured,
            format!(
                "{client_name} detected ({unrelated_server_count} existing MCP server(s) preserved)."
            ),
        )
    } else if !is_server_running_healthy(server_status) {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            format!(
                "CEMP configuration installed for {client_name}; start the managed CEMP server to accept connections."
            ),
        )
    } else if configured_endpoint != server_status.endpoint.as_deref() {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Configured endpoint ({}) does not match active CEMP server ({}). Update/Repair configuration.",
                configured_endpoint.unwrap_or("none"),
                server_status.endpoint.as_deref().unwrap_or("none")
            ),
        )
    } else if server_status.connected_sessions > 0 {
        (
            AgentConnectionStatus::Connected,
            format!(
                "CEMP server verified and active ({} live MCP HTTP session(s)).",
                server_status.connected_sessions
            ),
        )
    } else {
        (
            AgentConnectionStatus::RestartRequired,
            format!("Configuration installed and CEMP server verified. {reload_hint}"),
        )
    }
}

fn validate_mcp_servers_file(
    client_id: AgentClientId,
    target_path: &Path,
    server_name: &str,
    expected_key: &str,
    active_endpoint: Option<&str>,
) -> AgentConfigValidationReport {
    if !target_path.is_file() {
        return AgentConfigValidationReport {
            client_id,
            config_path: target_path.to_string_lossy().to_string(),
            exists: false,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec!["Configuration file does not exist".to_string()],
        };
    }
    match read_existing_json_object(target_path) {
        Ok(root) => {
            let mut has_cemp = false;
            let mut matches_ep = false;
            let mut unrelated = Vec::new();
            let mut errors = Vec::new();
            if let Some(map) = root.get("mcpServers").and_then(Value::as_object) {
                for (k, v) in map {
                    if k == server_name {
                        has_cemp = true;
                        if expected_key == "command" {
                            matches_ep = v.get("command").is_some();
                        } else if let (Some(u), Some(ep)) =
                            (v.get(expected_key).and_then(Value::as_str), active_endpoint)
                        {
                            matches_ep = u == ep;
                        }
                    } else {
                        unrelated.push(k.clone());
                    }
                }
            } else {
                errors.push("Missing 'mcpServers' object".to_string());
            }
            AgentConfigValidationReport {
                client_id,
                config_path: target_path.to_string_lossy().to_string(),
                exists: true,
                valid_json: true,
                has_cemp_entry: has_cemp,
                entry_matches_server: matches_ep,
                unrelated_entries: unrelated,
                errors,
            }
        }
        Err(e) => AgentConfigValidationReport {
            client_id,
            config_path: target_path.to_string_lossy().to_string(),
            exists: true,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec![e],
        },
    }
}
