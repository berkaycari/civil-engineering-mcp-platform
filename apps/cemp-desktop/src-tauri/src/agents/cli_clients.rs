//! Client-specific MCP configuration adapters for CLI and terminal-first AI agents:
//! Claude Code, OpenAI Codex, Gemini CLI, and OpenCode.

use super::{
    create_config_backup, find_cli_binary, find_latest_backup, is_server_running_healthy,
    read_existing_json_object, write_file_atomic, AgentClientId, AgentClientInfo,
    AgentConfigValidationReport, AgentConnectionStatus, ConnectAgentResult,
};
use crate::state::{AgentScope, DesktopLogStore, DesktopPaths, LogLevel};
use crate::supervisor::ServerStatusSnapshot;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

// -----------------------------------------------------------------------------
// Shared JSON MCP adapter for Claude Code, Gemini CLI, and OpenCode
// -----------------------------------------------------------------------------

struct JsonMcpSpec<'a> {
    client_id: AgentClientId,
    priority: u8,
    root_key: &'a str,
    url_key: &'a str,
    reload_guidance: &'a str,
}

#[allow(clippy::too_many_arguments)]
fn inspect_json_mcp_client(
    spec: &JsonMcpSpec<'_>,
    installed: bool,
    install_path: Option<String>,
    global_path: Option<PathBuf>,
    ws_path: Option<PathBuf>,
    target_path: Option<PathBuf>,
    example_global_path: Option<PathBuf>,
    example_ws_path: Option<PathBuf>,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    paths: &DesktopPaths,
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
                    if let Some(servers) = root.get(spec.root_key).and_then(Value::as_object) {
                        if let Some(entry) = servers.get(server_name) {
                            configured = true;
                            configured_server_name = Some(server_name.to_string());
                            configured_endpoint = entry
                                .get(spec.url_key)
                                .and_then(Value::as_str)
                                .map(str::to_string);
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

    let (status, status_detail) = if !config_valid {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "{} config JSON invalid: {}",
                spec.client_id.display_name(),
                validation_error.as_deref().unwrap_or("parse error")
            ),
        )
    } else if !installed && !configured {
        (
            AgentConnectionStatus::NotInstalled,
            format!(
                "{} was not detected on this machine.",
                spec.client_id.display_name()
            ),
        )
    } else if !configured {
        (
            AgentConnectionStatus::NotConfigured,
            format!(
                "{} detected ({unrelated_server_count} existing MCP server(s) preserved).",
                spec.client_id.display_name()
            ),
        )
    } else if !is_server_running_healthy(server_status) {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            format!(
                "CEMP configuration installed for {}; start the managed CEMP server to accept connections.",
                spec.client_id.display_name()
            ),
        )
    } else if configured_endpoint.as_deref() != server_status.endpoint.as_deref() {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Configured endpoint ({}) does not match active CEMP server ({}). Update/Repair configuration.",
                configured_endpoint.as_deref().unwrap_or("none"),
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
            format!(
                "Configuration installed and CEMP server verified. {}",
                spec.reload_guidance
            ),
        )
    };

    let latest_backup = target_path
        .as_ref()
        .and_then(|p| find_latest_backup(spec.client_id, p, &paths.backups_dir));

    AgentClientInfo {
        id: spec.client_id,
        name: spec.client_id.display_name().to_string(),
        priority: spec.priority,
        installed: installed || configured,
        install_path,
        supported_on_os: true,
        supported_transports: vec!["streamable_http".to_string()],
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
        reload_guidance: spec.reload_guidance.to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
fn connect_json_mcp_client(
    spec: &JsonMcpSpec<'_>,
    target_path: PathBuf,
    entry_value: Value,
    server_name: &str,
    overwrite_existing: bool,
    paths: &DesktopPaths,
    logs: &DesktopLogStore,
    refreshed_client: impl FnOnce() -> AgentClientInfo,
) -> Result<ConnectAgentResult, String> {
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = match root.get(spec.root_key) {
        Some(Value::Object(obj)) => obj.clone(),
        Some(_) => {
            return Err(format!(
                "Existing '{}' in {} config is not an object",
                spec.root_key,
                spec.client_id.display_name()
            ))
        }
        None => Map::new(),
    };
    if servers.contains_key(server_name) && !overwrite_existing {
        return Err(format!(
            "CONFLICT: {} already contains entry '{server_name}' in '{}'. Confirm Update/Repair.",
            spec.client_id.display_name(),
            target_path.display()
        ));
    }

    let backup = create_config_backup(spec.client_id, &target_path, &paths.backups_dir)?;
    let action_taken = if servers.contains_key(server_name) {
        "updated"
    } else {
        "installed"
    };
    servers.insert(server_name.to_string(), entry_value);
    root.insert(spec.root_key.to_string(), Value::Object(servers));

    let serialized = serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| {
        format!(
            "Serialize {} config failed: {e}",
            spec.client_id.display_name()
        )
    })?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        &format!("agent:{}", spec.client_id.as_str()),
        &format!(
            "{} MCP configuration {} at {}",
            spec.client_id.display_name(),
            action_taken,
            target_path.display()
        ),
        Some(format!("backup_id={}", backup.backup_id)),
    );

    let client = refreshed_client();
    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: action_taken.to_string(),
        requires_restart: true,
        message: format!(
            "CEMP entry '{}' {} in {} ({}). {}",
            server_name,
            action_taken,
            spec.client_id.display_name(),
            target_path.display(),
            spec.reload_guidance
        ),
    })
}

fn disconnect_json_mcp_client(
    spec: &JsonMcpSpec<'_>,
    target_path: PathBuf,
    server_name: &str,
    paths: &DesktopPaths,
    logs: &DesktopLogStore,
    refreshed_client: impl FnOnce() -> AgentClientInfo,
) -> Result<ConnectAgentResult, String> {
    let mut root = read_existing_json_object(&target_path)?;
    let mut servers = root
        .get(spec.root_key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if servers.remove(server_name).is_none() {
        return Err(format!(
            "No CEMP entry '{server_name}' found in {} config",
            spec.client_id.display_name()
        ));
    }
    let backup = create_config_backup(spec.client_id, &target_path, &paths.backups_dir)?;
    root.insert(spec.root_key.to_string(), Value::Object(servers));
    let serialized = serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| {
        format!(
            "Serialize {} config failed: {e}",
            spec.client_id.display_name()
        )
    })?;
    write_file_atomic(&target_path, &format!("{serialized}\n"))?;
    logs.push(
        LogLevel::Info,
        &format!("agent:{}", spec.client_id.as_str()),
        &format!("Removed '{server_name}' from {}", target_path.display()),
        None,
    );
    let client = refreshed_client();
    Ok(ConnectAgentResult {
        client,
        backup,
        action_taken: "disconnected".to_string(),
        requires_restart: true,
        message: format!(
            "Removed '{server_name}' from {} configuration.",
            spec.client_id.display_name()
        ),
    })
}

fn validate_json_mcp_file(
    spec: &JsonMcpSpec<'_>,
    target_path: &Path,
    server_name: &str,
    active_endpoint: Option<&str>,
) -> AgentConfigValidationReport {
    if !target_path.is_file() {
        return AgentConfigValidationReport {
            client_id: spec.client_id,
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
            if let Some(map) = root.get(spec.root_key).and_then(Value::as_object) {
                for (k, v) in map {
                    if k == server_name {
                        has_cemp = true;
                        if let (Some(u), Some(ep)) =
                            (v.get(spec.url_key).and_then(Value::as_str), active_endpoint)
                        {
                            matches_ep = u == ep;
                        }
                    } else {
                        unrelated.push(k.clone());
                    }
                }
            } else {
                errors.push(format!("Missing '{}' object", spec.root_key));
            }
            AgentConfigValidationReport {
                client_id: spec.client_id,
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
            client_id: spec.client_id,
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
// Claude Code (~/.claude.json or <workspace>/.mcp.json)
// -----------------------------------------------------------------------------

const CLAUDE_CODE_SPEC: JsonMcpSpec<'static> = JsonMcpSpec {
    client_id: AgentClientId::ClaudeCode,
    priority: 2,
    root_key: "mcpServers",
    url_key: "url",
    reload_guidance: "Start a new Claude Code session (or run /mcp) to load CEMP tools.",
};

pub fn claude_code_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => dirs::home_dir().map(|h| h.join(".claude.json")),
        AgentScope::Workspace => Some(workspace.join(".mcp.json")),
    }
}

fn detect_claude_code() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("claude") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    if let Some(home) = dirs::home_dir() {
        let local_cli = home.join(".claude").join("local").join("claude.exe");
        if local_cli.is_file() {
            return (true, Some(local_cli.to_string_lossy().to_string()));
        }
        let cfg = home.join(".claude.json");
        if cfg.is_file() {
            return (true, Some(cfg.to_string_lossy().to_string()));
        }
        let dir = home.join(".claude");
        if dir.is_dir() {
            return (true, Some(dir.to_string_lossy().to_string()));
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let exe = PathBuf::from(local)
            .join("Programs")
            .join("claude-code")
            .join("claude.exe");
        if exe.is_file() {
            return (true, Some(exe.to_string_lossy().to_string()));
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_claude_code(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_claude_code();
    let default_global = claude_code_config_path(AgentScope::Global, workspace);
    let default_ws = claude_code_config_path(AgentScope::Workspace, workspace);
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
    inspect_json_mcp_client(
        &CLAUDE_CODE_SPEC,
        installed,
        install_path,
        global_path,
        ws_path,
        target_path,
        default_global,
        default_ws,
        scope,
        server_name,
        server_status,
        paths,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn connect_claude_code(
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
        .or_else(|| claude_code_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Claude Code config path".to_string())?;
    let entry = json!({
        "type": "http",
        "url": endpoint,
        "headers": {
            "Authorization": format!("Bearer {bearer_token}")
        }
    });
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    connect_json_mcp_client(
        &CLAUDE_CODE_SPEC,
        target_path,
        entry,
        server_name,
        overwrite_existing,
        paths,
        logs,
        || {
            inspect_claude_code(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn disconnect_claude_code(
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
        .or_else(|| claude_code_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Claude Code config path".to_string())?;
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    disconnect_json_mcp_client(
        &CLAUDE_CODE_SPEC,
        target_path,
        server_name,
        paths,
        logs,
        || {
            inspect_claude_code(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn validate_claude_code_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target =
        claude_code_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    validate_json_mcp_file(
        &CLAUDE_CODE_SPEC,
        &target,
        server_name,
        server_status.endpoint.as_deref(),
    )
}

// -----------------------------------------------------------------------------
// Gemini CLI (~/.gemini/settings.json or <workspace>/.gemini/settings.json)
// -----------------------------------------------------------------------------

const GEMINI_CLI_SPEC: JsonMcpSpec<'static> = JsonMcpSpec {
    client_id: AgentClientId::GeminiCli,
    priority: 6,
    root_key: "mcpServers",
    url_key: "httpUrl",
    reload_guidance: "Restart Gemini CLI (or run /mcp refresh) to load CEMP tools.",
};

pub fn gemini_cli_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => dirs::home_dir().map(|h| h.join(".gemini").join("settings.json")),
        AgentScope::Workspace => Some(workspace.join(".gemini").join("settings.json")),
    }
}

fn detect_gemini_cli() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("gemini") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    if let Some(home) = dirs::home_dir() {
        let gemini_dir = home.join(".gemini");
        for file in ["settings.json", "oauth_creds.json", "google_accounts.json"] {
            let p = gemini_dir.join(file);
            if p.is_file() {
                return (true, Some(p.to_string_lossy().to_string()));
            }
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_gemini_cli(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_gemini_cli();
    let default_global = gemini_cli_config_path(AgentScope::Global, workspace);
    let default_ws = gemini_cli_config_path(AgentScope::Workspace, workspace);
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
    inspect_json_mcp_client(
        &GEMINI_CLI_SPEC,
        installed,
        install_path,
        global_path,
        ws_path,
        target_path,
        default_global,
        default_ws,
        scope,
        server_name,
        server_status,
        paths,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn connect_gemini_cli(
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
        .or_else(|| gemini_cli_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Gemini CLI settings.json path".to_string())?;
    let entry = json!({
        "httpUrl": endpoint,
        "headers": {
            "Authorization": format!("Bearer {bearer_token}")
        }
    });
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    connect_json_mcp_client(
        &GEMINI_CLI_SPEC,
        target_path,
        entry,
        server_name,
        overwrite_existing,
        paths,
        logs,
        || {
            inspect_gemini_cli(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn disconnect_gemini_cli(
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
        .or_else(|| gemini_cli_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve Gemini CLI settings.json path".to_string())?;
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    disconnect_json_mcp_client(
        &GEMINI_CLI_SPEC,
        target_path,
        server_name,
        paths,
        logs,
        || {
            inspect_gemini_cli(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn validate_gemini_cli_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target =
        gemini_cli_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    validate_json_mcp_file(
        &GEMINI_CLI_SPEC,
        &target,
        server_name,
        server_status.endpoint.as_deref(),
    )
}

// -----------------------------------------------------------------------------
// OpenCode (~/.config/opencode/opencode.json or <workspace>/opencode.json)
// -----------------------------------------------------------------------------

const OPENCODE_SPEC: JsonMcpSpec<'static> = JsonMcpSpec {
    client_id: AgentClientId::Opencode,
    priority: 7,
    root_key: "mcp",
    url_key: "url",
    reload_guidance: "Restart OpenCode to reload opencode.json MCP servers.",
};

pub fn opencode_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => {
            if let Some(custom) = std::env::var_os("OPENCODE_CONFIG") {
                let p = PathBuf::from(custom);
                if !p.as_os_str().is_empty() {
                    return Some(p);
                }
            }
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                let p = PathBuf::from(xdg);
                if !p.as_os_str().is_empty() {
                    return Some(p.join("opencode").join("opencode.json"));
                }
            }
            dirs::home_dir().map(|h| h.join(".config").join("opencode").join("opencode.json"))
        }
        AgentScope::Workspace => Some(workspace.join("opencode.json")),
    }
}

fn detect_opencode() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("opencode") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    if let Some(custom) = std::env::var_os("OPENCODE_CONFIG") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return (true, Some(p.to_string_lossy().to_string()));
        }
    }
    if let Some(home) = dirs::home_dir() {
        let dir = home.join(".config").join("opencode");
        if dir.is_dir() {
            return (true, Some(dir.to_string_lossy().to_string()));
        }
        let opencode_home = home.join(".opencode");
        if opencode_home.is_dir() {
            return (true, Some(opencode_home.to_string_lossy().to_string()));
        }
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join("opencode");
        if dir.is_dir() {
            return (true, Some(dir.to_string_lossy().to_string()));
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_opencode(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_opencode();
    let default_global = opencode_config_path(AgentScope::Global, workspace);
    let default_ws = opencode_config_path(AgentScope::Workspace, workspace);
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
    inspect_json_mcp_client(
        &OPENCODE_SPEC,
        installed,
        install_path,
        global_path,
        ws_path,
        target_path,
        default_global,
        default_ws,
        scope,
        server_name,
        server_status,
        paths,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn connect_opencode(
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
        .or_else(|| opencode_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve OpenCode opencode.json path".to_string())?;
    let entry = json!({
        "type": "remote",
        "url": endpoint,
        "enabled": true,
        "headers": {
            "Authorization": format!("Bearer {bearer_token}")
        }
    });
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    connect_json_mcp_client(
        &OPENCODE_SPEC,
        target_path,
        entry,
        server_name,
        overwrite_existing,
        paths,
        logs,
        || {
            inspect_opencode(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn disconnect_opencode(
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
        .or_else(|| opencode_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve OpenCode opencode.json path".to_string())?;
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    disconnect_json_mcp_client(
        &OPENCODE_SPEC,
        target_path,
        server_name,
        paths,
        logs,
        || {
            inspect_opencode(
                paths,
                workspace,
                scope,
                server_name,
                server_status,
                global_ov,
                ws_ov,
            )
        },
    )
}

pub fn validate_opencode_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target = opencode_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    validate_json_mcp_file(
        &OPENCODE_SPEC,
        &target,
        server_name,
        server_status.endpoint.as_deref(),
    )
}

// -----------------------------------------------------------------------------
// OpenAI Codex (~/.codex/config.toml or <workspace>/.codex/config.toml)
// -----------------------------------------------------------------------------

pub fn codex_config_path(scope: AgentScope, workspace: &Path) -> Option<PathBuf> {
    match scope {
        AgentScope::Global => {
            if let Some(codex_home) = std::env::var_os("CODEX_HOME") {
                let p = PathBuf::from(codex_home);
                if !p.as_os_str().is_empty() {
                    return Some(p.join("config.toml"));
                }
            }
            dirs::home_dir().map(|h| h.join(".codex").join("config.toml"))
        }
        AgentScope::Workspace => Some(workspace.join(".codex").join("config.toml")),
    }
}

fn detect_codex() -> (bool, Option<String>) {
    if let Some(bin) = find_cli_binary("codex") {
        return (true, Some(bin.to_string_lossy().to_string()));
    }
    if let Some(codex_home) = std::env::var_os("CODEX_HOME") {
        let p = PathBuf::from(codex_home);
        if p.is_dir() {
            return (true, Some(p.to_string_lossy().to_string()));
        }
    }
    if let Some(home) = dirs::home_dir() {
        let dir = home.join(".codex");
        if dir.is_dir() {
            return (true, Some(dir.to_string_lossy().to_string()));
        }
    }
    (false, None)
}

fn parse_toml_string_value(line: &str) -> Option<String> {
    let (_, rhs) = line.split_once('=')?;
    let val = rhs.trim();
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        Some(val[1..val.len() - 1].to_string())
    } else {
        None
    }
}

fn extract_codex_section(raw: &str, server_name: &str) -> (bool, Option<String>, usize) {
    let target_header = format!("[mcp_servers.{server_name}]");
    let mut current_section: Option<String> = None;
    let mut has_entry = false;
    let mut endpoint = None;
    let mut unrelated = 0usize;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current_section = Some(trimmed.to_string());
            if trimmed == target_header {
                has_entry = true;
            } else if trimmed.starts_with("[mcp_servers.") {
                unrelated += 1;
            }
            continue;
        }
        if current_section.as_deref() == Some(target_header.as_str())
            && trimmed.starts_with("url")
            && endpoint.is_none()
        {
            endpoint = parse_toml_string_value(trimmed);
        }
    }

    (has_entry, endpoint, unrelated)
}

fn remove_toml_section(raw: &str, target_header: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            skipping = trimmed == target_header;
            if skipping {
                continue;
            }
        }
        if !skipping {
            out.push(line);
        }
    }
    let mut joined = out.join("\n").trim_end().to_string();
    if !joined.is_empty() {
        joined.push('\n');
    }
    joined
}

fn upsert_codex_toml_section(
    raw: &str,
    server_name: &str,
    endpoint: &str,
    bearer_token: &str,
) -> String {
    let target_header = format!("[mcp_servers.{server_name}]");
    let cleaned = remove_toml_section(raw, &target_header);
    let escaped_ep = endpoint.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_tok = bearer_token.replace('\\', "\\\\").replace('"', "\\\"");
    let section = format!(
        "{target_header}\nurl = \"{escaped_ep}\"\nhttp_headers = {{ Authorization = \"Bearer {escaped_tok}\" }}\n"
    );
    if cleaned.is_empty() {
        section
    } else {
        format!("{cleaned}\n{section}")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_openai_codex(
    paths: &DesktopPaths,
    workspace: &Path,
    scope: AgentScope,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
    global_override: Option<&Path>,
    ws_override: Option<&Path>,
) -> AgentClientInfo {
    let (installed, install_path) = detect_codex();
    let default_global = codex_config_path(AgentScope::Global, workspace);
    let default_ws = codex_config_path(AgentScope::Workspace, workspace);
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
    let reload_guidance =
        "Start a new OpenAI Codex session so it reads .codex/config.toml and connects to CEMP.";

    let mut configured = false;
    let mut configured_server_name = None;
    let mut configured_endpoint = None;
    let mut configured_transport = None;
    let mut unrelated_server_count = 0usize;
    let mut config_valid = true;
    let mut validation_error = None;

    if let Some(ref p) = target_path {
        if p.is_file() {
            match fs::read_to_string(p) {
                Ok(raw) => {
                    let (has_entry, ep, unrelated) = extract_codex_section(&raw, server_name);
                    unrelated_server_count = unrelated;
                    if has_entry {
                        configured = true;
                        configured_server_name = Some(server_name.to_string());
                        configured_endpoint = ep;
                        configured_transport = Some("streamable_http".to_string());
                    }
                }
                Err(e) => {
                    config_valid = false;
                    validation_error = Some(format!("Failed to read '{}': {e}", p.display()));
                }
            }
        }
    }

    let (status, status_detail) = if !config_valid {
        (
            AgentConnectionStatus::ConnectionFailed,
            validation_error
                .clone()
                .unwrap_or_else(|| "Codex config read error".to_string()),
        )
    } else if !installed && !configured {
        (
            AgentConnectionStatus::NotInstalled,
            "OpenAI Codex CLI was not detected on this machine.".to_string(),
        )
    } else if !configured {
        (
            AgentConnectionStatus::NotConfigured,
            format!(
                "OpenAI Codex detected ({unrelated_server_count} existing MCP server(s) preserved)."
            ),
        )
    } else if !is_server_running_healthy(server_status) {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            "CEMP configuration installed for OpenAI Codex; start the managed CEMP server to accept connections.".to_string(),
        )
    } else if configured_endpoint.as_deref() != server_status.endpoint.as_deref() {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!(
                "Configured endpoint ({}) does not match active CEMP server ({}). Update/Repair configuration.",
                configured_endpoint.as_deref().unwrap_or("none"),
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
            format!("Configuration installed and CEMP server verified. {reload_guidance}"),
        )
    };

    let latest_backup = target_path
        .as_ref()
        .and_then(|p| find_latest_backup(AgentClientId::OpenaiCodex, p, &paths.backups_dir));

    AgentClientInfo {
        id: AgentClientId::OpenaiCodex,
        name: AgentClientId::OpenaiCodex.display_name().to_string(),
        priority: 5,
        installed: installed || configured,
        install_path,
        supported_on_os: true,
        supported_transports: vec!["streamable_http".to_string()],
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
        reload_guidance: reload_guidance.to_string(),
        latest_backup,
        config_valid,
        validation_error,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn connect_openai_codex(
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
        .or_else(|| codex_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve OpenAI Codex config.toml path".to_string())?;
    let existing = if target_path.is_file() {
        fs::read_to_string(&target_path)
            .map_err(|e| format!("Failed to read '{}': {e}", target_path.display()))?
    } else {
        String::new()
    };
    let (has_entry, _, _) = extract_codex_section(&existing, server_name);
    if has_entry && !overwrite_existing {
        return Err(format!(
            "CONFLICT: OpenAI Codex already contains entry '{server_name}' in '{}'. Confirm Update/Repair.",
            target_path.display()
        ));
    }

    let backup =
        create_config_backup(AgentClientId::OpenaiCodex, &target_path, &paths.backups_dir)?;
    let action_taken = if has_entry { "updated" } else { "installed" };
    let updated = upsert_codex_toml_section(&existing, server_name, endpoint, bearer_token);
    write_file_atomic(&target_path, &updated)?;
    logs.push(
        LogLevel::Info,
        "agent:openai_codex",
        &format!(
            "OpenAI Codex MCP configuration {} at {}",
            action_taken,
            target_path.display()
        ),
        Some(format!("backup_id={}", backup.backup_id)),
    );

    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_openai_codex(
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
            "CEMP entry '{}' {} in OpenAI Codex ({}). Start a new Codex session to activate.",
            server_name,
            action_taken,
            target_path.display()
        ),
    })
}

pub fn disconnect_openai_codex(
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
        .or_else(|| codex_config_path(scope, workspace))
        .ok_or_else(|| "Unable to resolve OpenAI Codex config.toml path".to_string())?;
    let existing = if target_path.is_file() {
        fs::read_to_string(&target_path)
            .map_err(|e| format!("Failed to read '{}': {e}", target_path.display()))?
    } else {
        return Err("OpenAI Codex config.toml does not exist".to_string());
    };
    let (has_entry, _, _) = extract_codex_section(&existing, server_name);
    if !has_entry {
        return Err(format!(
            "No CEMP entry '{server_name}' found in OpenAI Codex config.toml"
        ));
    }
    let backup =
        create_config_backup(AgentClientId::OpenaiCodex, &target_path, &paths.backups_dir)?;
    let target_header = format!("[mcp_servers.{server_name}]");
    let updated = remove_toml_section(&existing, &target_header);
    write_file_atomic(&target_path, &updated)?;
    logs.push(
        LogLevel::Info,
        "agent:openai_codex",
        &format!("Removed '{server_name}' from {}", target_path.display()),
        None,
    );
    let (global_ov, ws_ov) = match scope {
        AgentScope::Global => (override_path, None),
        AgentScope::Workspace => (None, override_path),
    };
    let client = inspect_openai_codex(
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
        message: format!("Removed '{server_name}' from OpenAI Codex configuration."),
    })
}

pub fn validate_openai_codex_config(
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    let target_path =
        codex_config_path(scope, workspace).unwrap_or_else(|| PathBuf::from("unknown"));
    if !target_path.is_file() {
        return AgentConfigValidationReport {
            client_id: AgentClientId::OpenaiCodex,
            config_path: target_path.to_string_lossy().to_string(),
            exists: false,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec!["Configuration file does not exist".to_string()],
        };
    }
    match fs::read_to_string(&target_path) {
        Ok(raw) => {
            let (has_entry, ep, _) = extract_codex_section(&raw, server_name);
            let matches = has_entry && ep.as_deref() == server_status.endpoint.as_deref();
            AgentConfigValidationReport {
                client_id: AgentClientId::OpenaiCodex,
                config_path: target_path.to_string_lossy().to_string(),
                exists: true,
                valid_json: true,
                has_cemp_entry: has_entry,
                entry_matches_server: matches,
                unrelated_entries: Vec::new(),
                errors: Vec::new(),
            }
        }
        Err(e) => AgentConfigValidationReport {
            client_id: AgentClientId::OpenaiCodex,
            config_path: target_path.to_string_lossy().to_string(),
            exists: true,
            valid_json: false,
            has_cemp_entry: false,
            entry_matches_server: false,
            unrelated_entries: Vec::new(),
            errors: vec![e.to_string()],
        },
    }
}
