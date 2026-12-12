pub mod antigravity;
pub mod cli_clients;
pub mod other_clients;

use crate::state::{
    agent_config_override_key, AgentScope, DesktopLogStore, DesktopPaths, DesktopSettings, LogLevel,
};
use crate::supervisor::{resolve_cemp_mcp_binary, ServerLifecycleState, ServerStatusSnapshot};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentClientId {
    Antigravity,
    ClaudeCode,
    ClaudeDesktop,
    Cursor,
    Vscode,
    OpenaiCodex,
    GeminiCli,
    Opencode,
}

impl AgentClientId {
    pub const ALL: [Self; 7] = [
        Self::ClaudeCode,
        Self::Vscode,
        Self::OpenaiCodex,
        Self::Cursor,
        Self::Antigravity,
        Self::GeminiCli,
        Self::Opencode,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude_code",
            Self::ClaudeDesktop => "claude_desktop",
            Self::Cursor => "cursor",
            Self::Vscode => "vscode",
            Self::OpenaiCodex => "openai_codex",
            Self::GeminiCli => "gemini_cli",
            Self::Opencode => "opencode",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Google Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Cursor => "Cursor",
            Self::Vscode => "GitHub Copilot",
            Self::OpenaiCodex => "OpenAI Codex",
            Self::GeminiCli => "Gemini CLI",
            Self::Opencode => "OpenCode",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AgentConnectionStatus {
    NotInstalled,
    Detected,
    NotConfigured,
    ConfigurationInstalled,
    RestartRequired,
    Connected,
    ConnectionFailed,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentBackupRecord {
    pub backup_id: String,
    pub client_id: AgentClientId,
    pub target_path: String,
    pub backup_path: String,
    pub created_at: String,
    pub existed_before: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentClientInfo {
    pub id: AgentClientId,
    pub name: String,
    pub priority: u8,
    pub installed: bool,
    pub install_path: Option<String>,
    pub supported_on_os: bool,
    pub supported_transports: Vec<String>,
    pub preferred_transport: String,
    pub supports_global: bool,
    pub supports_workspace: bool,
    pub global_config_path: Option<String>,
    pub workspace_config_path: Option<String>,
    pub active_config_path: Option<String>,
    #[serde(default)]
    pub example_global_config_path: Option<String>,
    #[serde(default)]
    pub example_workspace_config_path: Option<String>,
    pub active_scope: AgentScope,
    pub configured: bool,
    pub configured_server_name: Option<String>,
    pub configured_endpoint: Option<String>,
    pub configured_transport: Option<String>,
    pub unrelated_server_count: usize,
    pub status: AgentConnectionStatus,
    pub status_detail: String,
    pub reload_guidance: String,
    pub latest_backup: Option<AgentBackupRecord>,
    pub config_valid: bool,
    pub validation_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectAgentRequest {
    pub client_id: AgentClientId,
    pub scope: AgentScope,
    pub workspace_path: String,
    pub server_name: Option<String>,
    pub authorized: bool,
    pub overwrite_existing: bool,
    #[serde(default)]
    pub prefer_codex_http: bool,
    #[serde(default)]
    pub config_path_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectAgentResult {
    pub client: AgentClientInfo,
    pub backup: AgentBackupRecord,
    pub action_taken: String,
    pub requires_restart: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisconnectAgentRequest {
    pub client_id: AgentClientId,
    pub scope: AgentScope,
    pub workspace_path: String,
    pub server_name: Option<String>,
    pub authorized: bool,
    #[serde(default)]
    pub config_path_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfigValidationReport {
    pub client_id: AgentClientId,
    pub config_path: String,
    pub exists: bool,
    pub valid_json: bool,
    pub has_cemp_entry: bool,
    pub entry_matches_server: bool,
    pub unrelated_entries: Vec<String>,
    pub errors: Vec<String>,
}

/// Safely creates a backup of `target_path` inside `backups_dir` before any mutation.
pub fn create_config_backup(
    client_id: AgentClientId,
    target_path: &Path,
    backups_dir: &Path,
) -> Result<AgentBackupRecord, String> {
    fs::create_dir_all(backups_dir).map_err(|e| {
        format!(
            "Failed to create backup directory '{}': {e}",
            backups_dir.display()
        )
    })?;
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let backup_id = format!(
        "{}-{}-{}",
        client_id.as_str(),
        stamp,
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let backup_path = backups_dir.join(format!("{backup_id}.json.bak"));

    let existed_before = target_path.is_file();
    if existed_before {
        fs::copy(target_path, &backup_path).map_err(|e| {
            format!(
                "Failed to back up existing config '{}': {e}",
                target_path.display()
            )
        })?;
    } else {
        fs::write(&backup_path, "{}\n").map_err(|e| {
            format!(
                "Failed to write empty sentinel backup '{}': {e}",
                backup_path.display()
            )
        })?;
    }

    let meta_path = backups_dir.join(format!("{backup_id}.meta.json"));
    let record = AgentBackupRecord {
        backup_id,
        client_id,
        target_path: target_path.to_string_lossy().to_string(),
        backup_path: backup_path.to_string_lossy().to_string(),
        created_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        existed_before,
    };
    let meta_json = serde_json::to_string_pretty(&record)
        .map_err(|e| format!("Failed to serialize backup metadata: {e}"))?;
    fs::write(&meta_path, meta_json)
        .map_err(|e| format!("Failed to write backup metadata: {e}"))?;

    Ok(record)
}

pub fn find_latest_backup(
    client_id: AgentClientId,
    target_path: &Path,
    backups_dir: &Path,
) -> Option<AgentBackupRecord> {
    let entries = fs::read_dir(backups_dir).ok()?;
    let target_str = target_path.to_string_lossy();
    let mut matches: Vec<AgentBackupRecord> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".meta.json"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|raw| serde_json::from_str::<AgentBackupRecord>(&raw).ok())
        .filter(|r| r.client_id == client_id && r.target_path == target_str)
        .collect();
    matches.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    matches.into_iter().next()
}

pub fn restore_backup(
    backup_id: &str,
    backups_dir: &Path,
    logs: &DesktopLogStore,
) -> Result<AgentBackupRecord, String> {
    if !backup_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Invalid backup_id".to_string());
    }
    let meta_path = backups_dir.join(format!("{backup_id}.meta.json"));
    let meta_raw = fs::read_to_string(&meta_path)
        .map_err(|e| format!("Backup metadata not found for '{backup_id}': {e}"))?;
    let record: AgentBackupRecord = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("Corrupt backup metadata '{backup_id}': {e}"))?;

    let target = PathBuf::from(&record.target_path);
    let backup_file = PathBuf::from(&record.backup_path);

    if record.existed_before {
        let content = fs::read_to_string(&backup_file)
            .map_err(|e| format!("Failed to read backup content: {e}"))?;
        if record.target_path.ends_with(".toml") {
            write_file_atomic(&target, &content)?;
        } else {
            let parsed: Value = serde_json::from_str(&content)
                .map_err(|e| format!("Backup file is not valid JSON: {e}"))?;
            let pretty = serde_json::to_string_pretty(&parsed)
                .map_err(|e| format!("Failed to serialize restored JSON: {e}"))?;
            write_file_atomic(&target, &format!("{pretty}\n"))?;
        }
    } else if target.exists() {
        fs::remove_file(&target)
            .map_err(|e| format!("Failed to remove config during restore: {e}"))?;
    }

    logs.push(
        LogLevel::Info,
        "agent",
        &format!(
            "Restored configuration backup {} for {}",
            record.backup_id,
            record.client_id.display_name()
        ),
        Some(record.target_path.clone()),
    );
    Ok(record)
}

/// Atomically writes UTF-8 text to `target_path` using a sibling temp file + sync + rename.
pub fn write_file_atomic(target_path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed to create parent directory '{}': {e}",
                parent.display()
            )
        })?;
    }
    let file_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config.json");
    let tmp_path = target_path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));

    {
        use std::io::Write;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path).map_err(|e| {
            format!(
                "Failed to create temp config file '{}': {e}",
                tmp_path.display()
            )
        })?;
        file.write_all(content.as_bytes()).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed to write temp config file: {e}")
        })?;
        file.sync_all().map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed to sync temp config file: {e}")
        })?;
    }

    fs::rename(&tmp_path, target_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!(
            "Failed to commit config file '{}': {e}",
            target_path.display()
        )
    })?;
    Ok(())
}

/// Reads and parses an existing JSON config file, or returns an empty `{}` object if absent.
/// Fails closed if the file exists and contains invalid JSON or non-object root.
pub fn read_existing_json_object(path: &Path) -> Result<serde_json::Map<String, Value>, String> {
    if !path.exists() {
        return Ok(serde_json::Map::new());
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
    let trimmed = raw.trim().trim_start_matches('\u{FEFF}');
    if trimmed.is_empty() {
        return Ok(serde_json::Map::new());
    }
    let val: Value = serde_json::from_str(trimmed).map_err(|e| {
        format!(
            "Existing config '{}' contains invalid JSON: {e}",
            path.display()
        )
    })?;
    val.as_object()
        .cloned()
        .ok_or_else(|| format!("Existing config '{}' must be a JSON object", path.display()))
}

pub fn find_cli_binary(name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let exts = ["exe", "cmd", "bat", "ps1"];
    #[cfg(not(windows))]
    let exts = [""];

    let check_dir = |dir: &Path| -> Option<PathBuf> {
        if exts[0].is_empty() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        } else {
            for ext in exts {
                let candidate = dir.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            let exact = dir.join(name);
            if exact.is_file() {
                return Some(exact);
            }
        }
        None
    };

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = check_dir(&dir) {
                return Some(found);
            }
        }
    }

    let mut extra_dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        extra_dirs.push(home.join(".local").join("bin"));
        extra_dirs.push(home.join(".cargo").join("bin"));
        extra_dirs.push(home.join(".bun").join("bin"));
        extra_dirs.push(home.join(".npm-global").join("bin"));
        #[cfg(windows)]
        {
            extra_dirs.push(home.join("scoop").join("shims"));
            extra_dirs.push(home.join(".opencode").join("bin"));
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            extra_dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local_p = PathBuf::from(local);
            extra_dirs.push(local_p.join("pnpm"));
            extra_dirs.push(local_p.join("Volta").join("bin"));
        }
        extra_dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
    }
    #[cfg(target_os = "macos")]
    {
        extra_dirs.push(PathBuf::from("/opt/homebrew/bin"));
        extra_dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        extra_dirs.push(PathBuf::from("/usr/local/bin"));
        extra_dirs.push(PathBuf::from("/usr/bin"));
    }

    for dir in extra_dirs {
        if let Some(found) = check_dir(&dir) {
            return Some(found);
        }
    }
    None
}

pub fn validate_config_path_override(raw: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(format!(
            "Custom agent config path must be an absolute file path: '{trimmed}'"
        ));
    }
    if path.file_name().is_none() || path.is_dir() {
        return Err(format!(
            "Custom agent config path must point to a file, not a directory: '{trimmed}'"
        ));
    }
    Ok(Some(path))
}

pub fn saved_config_override(
    settings: &DesktopSettings,
    client_id: AgentClientId,
    scope: AgentScope,
) -> Option<PathBuf> {
    let key = agent_config_override_key(client_id.as_str(), scope);
    settings
        .agent_config_paths
        .get(&key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn default_config_path_for(
    client_id: AgentClientId,
    scope: AgentScope,
    workspace: &Path,
) -> Option<PathBuf> {
    match client_id {
        AgentClientId::Antigravity => antigravity::antigravity_target_config_path(scope, workspace),
        AgentClientId::ClaudeCode => cli_clients::claude_code_config_path(scope, workspace),
        AgentClientId::ClaudeDesktop => other_clients::claude_desktop_config_path(),
        AgentClientId::Cursor => other_clients::cursor_config_path(scope, workspace),
        AgentClientId::Vscode => other_clients::vscode_config_path(scope, workspace),
        AgentClientId::OpenaiCodex => cli_clients::codex_config_path(scope, workspace),
        AgentClientId::GeminiCli => cli_clients::gemini_cli_config_path(scope, workspace),
        AgentClientId::Opencode => cli_clients::opencode_config_path(scope, workspace),
    }
}

pub fn detect_all_clients(
    paths: &DesktopPaths,
    settings: &DesktopSettings,
    server_status: &ServerStatusSnapshot,
) -> Vec<AgentClientInfo> {
    detect_all_clients_for_scope(paths, settings, server_status, settings.default_agent_scope)
}

pub fn detect_all_clients_for_scope(
    paths: &DesktopPaths,
    settings: &DesktopSettings,
    server_status: &ServerStatusSnapshot,
    scope: AgentScope,
) -> Vec<AgentClientInfo> {
    let ws = Path::new(&settings.workspace_path);
    vec![
        cli_clients::inspect_claude_code(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::ClaudeCode, AgentScope::Global)
                .as_deref(),
            saved_config_override(settings, AgentClientId::ClaudeCode, AgentScope::Workspace)
                .as_deref(),
        ),
        other_clients::inspect_vscode(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::Vscode, AgentScope::Global).as_deref(),
            saved_config_override(settings, AgentClientId::Vscode, AgentScope::Workspace)
                .as_deref(),
        ),
        cli_clients::inspect_openai_codex(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::OpenaiCodex, AgentScope::Global)
                .as_deref(),
            saved_config_override(settings, AgentClientId::OpenaiCodex, AgentScope::Workspace)
                .as_deref(),
        ),
        other_clients::inspect_cursor(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::Cursor, AgentScope::Global).as_deref(),
            saved_config_override(settings, AgentClientId::Cursor, AgentScope::Workspace)
                .as_deref(),
        ),
        antigravity::inspect_antigravity(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::Antigravity, AgentScope::Global)
                .as_deref(),
            saved_config_override(settings, AgentClientId::Antigravity, AgentScope::Workspace)
                .as_deref(),
        ),
        cli_clients::inspect_gemini_cli(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::GeminiCli, AgentScope::Global)
                .as_deref(),
            saved_config_override(settings, AgentClientId::GeminiCli, AgentScope::Workspace)
                .as_deref(),
        ),
        cli_clients::inspect_opencode(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            saved_config_override(settings, AgentClientId::Opencode, AgentScope::Global).as_deref(),
            saved_config_override(settings, AgentClientId::Opencode, AgentScope::Workspace)
                .as_deref(),
        ),
    ]
}

pub fn inspect_single_client(
    client_id: AgentClientId,
    scope: AgentScope,
    paths: &DesktopPaths,
    settings: &DesktopSettings,
    server_status: &ServerStatusSnapshot,
) -> AgentClientInfo {
    let ws = Path::new(&settings.workspace_path);
    let global_ov = saved_config_override(settings, client_id, AgentScope::Global);
    let ws_ov = saved_config_override(settings, client_id, AgentScope::Workspace);
    match client_id {
        AgentClientId::Antigravity => antigravity::inspect_antigravity(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::ClaudeCode => cli_clients::inspect_claude_code(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::ClaudeDesktop => other_clients::inspect_claude_desktop(
            paths,
            ws,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
        ),
        AgentClientId::Cursor => other_clients::inspect_cursor(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::Vscode => other_clients::inspect_vscode(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::OpenaiCodex => cli_clients::inspect_openai_codex(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::GeminiCli => cli_clients::inspect_gemini_cli(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
        AgentClientId::Opencode => cli_clients::inspect_opencode(
            paths,
            ws,
            scope,
            &settings.agent_server_name,
            server_status,
            global_ov.as_deref(),
            ws_ov.as_deref(),
        ),
    }
}

pub fn connect_client(
    req: &ConnectAgentRequest,
    paths: &DesktopPaths,
    settings: &DesktopSettings,
    server_status: &ServerStatusSnapshot,
    bearer_token: &str,
    logs: &DesktopLogStore,
) -> Result<ConnectAgentResult, String> {
    if !req.authorized {
        return Err(
            "Explicit user authorization is required before modifying any AI agent configuration."
                .to_string(),
        );
    }
    let ws = Path::new(&req.workspace_path);
    if !ws.is_absolute() || !ws.is_dir() {
        return Err(format!(
            "Invalid workspace directory '{}'",
            req.workspace_path
        ));
    }
    let server_name = req
        .server_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&settings.agent_server_name);
    let override_path = validate_config_path_override(req.config_path_override.as_deref())?
        .or_else(|| saved_config_override(settings, req.client_id, req.scope));

    match req.client_id {
        AgentClientId::Antigravity => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting Antigravity.".to_string())?;
            antigravity::connect_antigravity(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::Cursor => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting Cursor.".to_string())?;
            other_clients::connect_cursor(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::Vscode => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting VS Code.".to_string())?;
            other_clients::connect_vscode(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::ClaudeDesktop => {
            let bin = resolve_cemp_mcp_binary(paths)?;
            other_clients::connect_claude_desktop_stdio(
                paths,
                ws,
                server_name,
                &bin.path,
                &settings.profiles,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::ClaudeCode => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting Claude Code.".to_string())?;
            cli_clients::connect_claude_code(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::OpenaiCodex => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting OpenAI Codex.".to_string())?;
            cli_clients::connect_openai_codex(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                req.prefer_codex_http,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::GeminiCli => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting Gemini CLI.".to_string())?;
            cli_clients::connect_gemini_cli(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
        AgentClientId::Opencode => {
            let endpoint = server_status
                .endpoint
                .as_deref()
                .ok_or_else(|| "Managed CEMP Streamable HTTP server must be running and verified before connecting OpenCode.".to_string())?;
            cli_clients::connect_opencode(
                paths,
                ws,
                req.scope,
                server_name,
                endpoint,
                bearer_token,
                req.overwrite_existing,
                server_status,
                logs,
                override_path.as_deref(),
            )
        }
    }
}

pub fn disconnect_client(
    req: &DisconnectAgentRequest,
    paths: &DesktopPaths,
    settings: &DesktopSettings,
    server_status: &ServerStatusSnapshot,
    logs: &DesktopLogStore,
) -> Result<ConnectAgentResult, String> {
    if !req.authorized {
        return Err("Explicit user authorization is required before removing CEMP from agent configuration.".to_string());
    }
    let ws = Path::new(&req.workspace_path);
    let server_name = req
        .server_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&settings.agent_server_name);
    let override_path = validate_config_path_override(req.config_path_override.as_deref())?
        .or_else(|| saved_config_override(settings, req.client_id, req.scope));

    match req.client_id {
        AgentClientId::Antigravity => antigravity::disconnect_antigravity(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::Cursor => other_clients::disconnect_cursor(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::Vscode => other_clients::disconnect_vscode(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::ClaudeDesktop => other_clients::disconnect_claude_desktop(
            paths,
            ws,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::ClaudeCode => cli_clients::disconnect_claude_code(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::OpenaiCodex => cli_clients::disconnect_openai_codex(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::GeminiCli => cli_clients::disconnect_gemini_cli(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
        AgentClientId::Opencode => cli_clients::disconnect_opencode(
            paths,
            ws,
            req.scope,
            server_name,
            server_status,
            logs,
            override_path.as_deref(),
        ),
    }
}

pub fn validate_client_config(
    client_id: AgentClientId,
    scope: AgentScope,
    workspace: &Path,
    server_name: &str,
    server_status: &ServerStatusSnapshot,
) -> AgentConfigValidationReport {
    match client_id {
        AgentClientId::Antigravity => antigravity::validate_antigravity_config(
            scope,
            workspace,
            server_name,
            server_status,
            None,
        ),
        AgentClientId::Cursor => {
            other_clients::validate_cursor_config(scope, workspace, server_name, server_status)
        }
        AgentClientId::Vscode => {
            other_clients::validate_vscode_config(scope, workspace, server_name, server_status)
        }
        AgentClientId::ClaudeDesktop => other_clients::validate_claude_config(server_name),
        AgentClientId::ClaudeCode => {
            cli_clients::validate_claude_code_config(scope, workspace, server_name, server_status)
        }
        AgentClientId::OpenaiCodex => {
            cli_clients::validate_openai_codex_config(scope, workspace, server_name, server_status)
        }
        AgentClientId::GeminiCli => {
            cli_clients::validate_gemini_cli_config(scope, workspace, server_name, server_status)
        }
        AgentClientId::Opencode => {
            cli_clients::validate_opencode_config(scope, workspace, server_name, server_status)
        }
    }
}

pub fn is_server_running_healthy(status: &ServerStatusSnapshot) -> bool {
    status.state == ServerLifecycleState::Running && status.endpoint.is_some()
}

pub fn session_matches_client(client_id: AgentClientId, client_name: &str) -> bool {
    let norm = client_name.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    match client_id {
        AgentClientId::Antigravity => norm.contains("antigravity"),
        AgentClientId::ClaudeCode => {
            norm.contains("claude-code")
                || norm.contains("claude code")
                || norm.contains("claude_code")
                || norm.contains("claude-cli")
        }
        AgentClientId::ClaudeDesktop => {
            norm.contains("claude-desktop")
                || norm.contains("claude desktop")
                || norm.contains("claude_desktop")
                || norm == "claude-ai"
        }
        AgentClientId::Cursor => norm.contains("cursor"),
        AgentClientId::Vscode => {
            norm.contains("vscode")
                || norm.contains("visual studio code")
                || norm.contains("copilot")
        }
        AgentClientId::OpenaiCodex => norm.contains("codex"),
        AgentClientId::GeminiCli => {
            !norm.contains("antigravity")
                && (norm == "gemini"
                    || norm.contains("gemini-cli")
                    || norm.contains("gemini cli")
                    || norm.contains("gemini_cli"))
        }
        AgentClientId::Opencode => {
            norm.contains("opencode") || norm.contains("open-code") || norm.contains("open_code")
        }
    }
}

pub fn matching_client_sessions(
    client_id: AgentClientId,
    server_status: &ServerStatusSnapshot,
) -> Vec<cemp_mcp::http_transport::AttributedSessionInfo> {
    server_status
        .active_sessions
        .iter()
        .filter(|s| {
            s.client_name
                .as_deref()
                .is_some_and(|name| session_matches_client(client_id, name))
        })
        .cloned()
        .collect()
}

pub fn classify_http_client_session_status(
    client_id: AgentClientId,
    client_name: &str,
    reload_guidance: &str,
    server_status: &ServerStatusSnapshot,
) -> (AgentConnectionStatus, String) {
    if !is_server_running_healthy(server_status) {
        return (
            AgentConnectionStatus::ConfigurationInstalled,
            format!(
                "CEMP configuration installed for {client_name}. Start the CEMP server to allow {client_name} to connect."
            ),
        );
    }
    let matched = matching_client_sessions(client_id, server_status);
    if !matched.is_empty() {
        (
            AgentConnectionStatus::Connected,
            format!(
                "Verified live MCP HTTP session for {client_name} ({} attributed session(s)).",
                matched.len()
            ),
        )
    } else if server_status.connected_sessions > 0 {
        (
            AgentConnectionStatus::ConfigurationInstalled,
            format!(
                "CEMP configuration installed for {client_name}; {} HTTP session(s) active from other clients, none attributed to {client_name} yet. {reload_guidance}",
                server_status.connected_sessions
            ),
        )
    } else {
        (
            AgentConnectionStatus::RestartRequired,
            format!(
                "Configuration installed and CEMP server verified. No active {client_name} session yet. {reload_guidance}"
            ),
        )
    }
}
