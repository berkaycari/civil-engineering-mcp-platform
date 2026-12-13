//! Client-specific MCP configuration adapters for CLI and terminal-first AI agents:
//! Claude Code, OpenAI Codex, Gemini CLI, and OpenCode.

use super::{
    classify_http_client_session_status, create_config_backup, find_cli_binary, find_latest_backup,
    is_server_running_healthy, read_existing_json_object, write_file_atomic, AgentClientId,
    AgentClientInfo, AgentConfigValidationReport, AgentConnectionStatus, ConnectAgentResult,
};
use crate::state::{AgentScope, DesktopLogStore, DesktopPaths, LogLevel};
use crate::supervisor::ServerStatusSnapshot;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{value as toml_value, DocumentMut, InlineTable, Item, Table, TableLike};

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
    } else {
        classify_http_client_session_status(
            spec.client_id,
            spec.client_id.display_name(),
            spec.reload_guidance,
            server_status,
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

fn parse_codex_config(raw: &str) -> Result<DocumentMut, String> {
    // TOML diagnostics can contain source lines with authorization headers.
    let doc = raw
        .parse::<DocumentMut>()
        .map_err(|_| "Invalid Codex config.toml syntax.".to_string())?;
    if doc
        .get("mcp_servers")
        .is_some_and(|item| !item.is_table_like())
    {
        return Err("Codex config.toml mcp_servers must be a TOML table.".to_string());
    }
    Ok(doc)
}

fn codex_server<'a>(doc: &'a DocumentMut, server_name: &str) -> Option<&'a dyn TableLike> {
    doc.get("mcp_servers")?
        .as_table_like()?
        .get(server_name)?
        .as_table_like()
}

fn codex_server_enabled(server: &dyn TableLike) -> bool {
    server.get("enabled").and_then(Item::as_bool) != Some(false)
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
    let mut enabled = true;
    let mut separate_stdio = false;

    if let Some(ref p) = target_path {
        if p.is_file() {
            let parsed = fs::read_to_string(p)
                .map_err(|e| format!("Failed to read '{}': {e}", p.display()))
                .and_then(|raw| parse_codex_config(&raw));
            match parsed {
                Ok(doc) => {
                    if let Some(server) = codex_server(&doc, server_name) {
                        configured = true;
                        configured_server_name = Some(server_name.to_string());
                        configured_endpoint =
                            server.get("url").and_then(Item::as_str).map(str::to_owned);
                        configured_transport = if configured_endpoint.is_some() {
                            Some("streamable_http".to_string())
                        } else if server.get("command").and_then(Item::as_str).is_some() {
                            Some("stdio".to_string())
                        } else {
                            None
                        };
                        enabled = codex_server_enabled(server);
                    }
                    unrelated_server_count = doc
                        .get("mcp_servers")
                        .and_then(Item::as_table_like)
                        .map_or(0, |servers| {
                            servers.len().saturating_sub(usize::from(configured))
                        });
                    separate_stdio = server_name != "cemp_local"
                        && codex_server(&doc, "cemp_local").is_some_and(|server| {
                            codex_server_enabled(server)
                                && server.get("command").and_then(Item::as_str).is_some()
                        });
                }
                Err(e) => {
                    config_valid = false;
                    validation_error = Some(e);
                }
            }
        }
    }

    let (status, mut status_detail) = if !config_valid {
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
    } else if !enabled {
        (
            AgentConnectionStatus::ConnectionFailed,
            format!("Codex has disabled the '{server_name}' entry. Enable it in Codex or use Update/Repair."),
        )
    } else if configured_transport.as_deref() == Some("stdio") {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            format!("Codex launches '{server_name}' separately over stdio. Use the managed HTTP connection for the Desktop Tool Calls counter."),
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
    } else {
        classify_http_client_session_status(
            AgentClientId::OpenaiCodex,
            AgentClientId::OpenaiCodex.display_name(),
            reload_guidance,
            server_status,
        )
    };
    if separate_stdio {
        status_detail = format!(
            "Codex also has a separate 'cemp_local' stdio server. Use '{server_name}' for direct HTTP. {status_detail}"
        );
    }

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
    prefer_http: bool,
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
    let mut doc = parse_codex_config(&existing)?;
    if prefer_http {
        prefer_verified_http(&mut doc, server_name, endpoint, server_status)?;
    }
    let has_entry = doc
        .get("mcp_servers")
        .and_then(Item::as_table_like)
        .is_some_and(|servers| servers.contains_key(server_name));
    if has_entry && !overwrite_existing {
        return Err(format!(
            "CONFLICT: OpenAI Codex already contains entry '{server_name}' in '{}'. Confirm Update/Repair.",
            target_path.display()
        ));
    }

    if doc.get("mcp_servers").is_none() {
        doc["mcp_servers"] = Item::Table(Table::new());
    }
    let servers = doc
        .get_mut("mcp_servers")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| "Codex config.toml mcp_servers must be a TOML table.".to_string())?;
    if !has_entry {
        servers.insert(server_name, Item::Table(Table::new()));
    }
    let server = servers
        .get_mut(server_name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| format!("Codex MCP entry '{server_name}' must be a TOML table."))?;
    for key in [
        "command",
        "args",
        "cwd",
        "env",
        "env_vars",
        "bearer_token_env_var",
        "enabled",
    ] {
        server.remove(key);
    }
    server.insert("url", toml_value(endpoint));
    set_codex_managed_authorization(server, bearer_token);
    let updated = doc.to_string();
    let backup =
        create_config_backup(AgentClientId::OpenaiCodex, &target_path, &paths.backups_dir)?;
    let action_taken = if has_entry { "updated" } else { "installed" };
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

fn prefer_verified_http(
    doc: &mut DocumentMut,
    server_name: &str,
    endpoint: &str,
    status: &ServerStatusSnapshot,
) -> Result<(), String> {
    if server_name == "cemp_local" {
        return Err("Use a separate managed HTTP name before switching from cemp_local.".into());
    }
    let Some(local) = codex_server(doc, "cemp_local").filter(|s| codex_server_enabled(*s)) else {
        return Ok(());
    };
    let command = local
        .get("command")
        .and_then(Item::as_str)
        .unwrap_or_default();
    let exe = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let args = local.get("args").and_then(Item::as_array);
    if !matches!(exe.as_str(), "cemp-mcp" | "cemp-mcp.exe")
        || local.contains_key("url")
        || !args.is_some_and(|a| {
            a.iter()
                .zip(a.iter().skip(1))
                .any(|(k, v)| k.as_str() == Some("--transport") && v.as_str() == Some("stdio"))
        })
    {
        return Err("Unknown cemp_local launch configuration. No settings changed.".into());
    }
    let matches = codex_server(doc, server_name).is_some_and(|server| {
        codex_server_enabled(server) && server.get("url").and_then(Item::as_str) == Some(endpoint)
    });
    if !matches {
        return Err(format!(
            "The selected Codex configuration needs an enabled '{server_name}' HTTP entry for the current CEMP endpoint. STDIO remains enabled."
        ));
    }
    if !is_server_running_healthy(status) || status.endpoint.as_deref() != Some(endpoint) {
        return Err("Start the CEMP HTTP server for this endpoint, then try Use HTTP again. STDIO remains enabled.".into());
    }
    if super::matching_client_sessions(AgentClientId::OpenaiCodex, status).is_empty() {
        return Err(format!(
            "No verified Codex HTTP session for this endpoint. Call a tool through '{server_name}' in Codex, then try Use HTTP again. Start a new Codex session if needed. STDIO remains enabled."
        ));
    }
    let entry = doc
        .get_mut("mcp_servers")
        .and_then(Item::as_table_like_mut)
        .and_then(|servers| servers.get_mut("cemp_local"))
        .and_then(Item::as_table_like_mut)
        .ok_or("Cannot edit cemp_local safely.")?;
    entry.insert("enabled", toml_value(false));
    Ok(())
}

fn set_codex_managed_authorization(server: &mut dyn TableLike, bearer_token: &str) {
    for key in ["http_headers", "env_http_headers"] {
        if let Some(headers) = server.get_mut(key).and_then(Item::as_table_like_mut) {
            let previous = headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
                .map(|(name, _)| name.to_owned())
                .collect::<Vec<_>>();
            for name in previous {
                headers.remove(&name);
            }
        }
    }
    if !server.get("http_headers").is_some_and(Item::is_table_like) {
        server.insert("http_headers", toml_value(InlineTable::new()));
    }
    if let Some(headers) = server
        .get_mut("http_headers")
        .and_then(Item::as_table_like_mut)
    {
        headers.insert(
            "Authorization",
            toml_value(format!("Bearer {bearer_token}")),
        );
    }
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
    let mut doc = parse_codex_config(&existing)?;
    let removed = doc
        .get_mut("mcp_servers")
        .and_then(Item::as_table_like_mut)
        .and_then(|servers| servers.remove(server_name));
    if removed.is_none() {
        return Err(format!(
            "No CEMP entry '{server_name}' found in OpenAI Codex config.toml"
        ));
    }
    let backup =
        create_config_backup(AgentClientId::OpenaiCodex, &target_path, &paths.backups_dir)?;
    write_file_atomic(&target_path, &doc.to_string())?;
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
    match fs::read_to_string(&target_path)
        .map_err(|e| e.to_string())
        .and_then(|raw| parse_codex_config(&raw))
    {
        Ok(doc) => {
            let entry = codex_server(&doc, server_name);
            let matches = entry.is_some_and(|server| {
                let url = server.get("url").and_then(Item::as_str);
                codex_server_enabled(server)
                    && url.is_some()
                    && url == server_status.endpoint.as_deref()
            });
            AgentConfigValidationReport {
                client_id: AgentClientId::OpenaiCodex,
                config_path: target_path.to_string_lossy().to_string(),
                exists: true,
                valid_json: true,
                has_cemp_entry: entry.is_some(),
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
            errors: vec![e],
        },
    }
}
