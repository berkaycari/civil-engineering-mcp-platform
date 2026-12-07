use cemp_adapter_api::McpProfile;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub const MAX_LOG_ENTRIES: usize = 1_500;
pub const MAX_LOG_FILE_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_LOG_ARCHIVES: usize = 3;
const SETTINGS_VERSION: u32 = 2;
const LEGACY_ALL_PROFILES: [McpProfile; 8] = [
    McpProfile::Core,
    McpProfile::Cad,
    McpProfile::Excel,
    McpProfile::Rfem,
    McpProfile::Sap2000,
    McpProfile::Schedule,
    McpProfile::Python,
    McpProfile::Dask,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopLogEntry {
    pub id: u64,
    pub timestamp: String,
    pub level: LogLevel,
    pub subsystem: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopTheme {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportPreference {
    StreamableHttp,
    Stdio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentScope {
    Global,
    Workspace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopSettings {
    #[serde(default)]
    pub settings_version: u32,
    pub workspace_path: String,
    pub profiles: Vec<String>,
    pub transport_mode: TransportPreference,
    pub auto_port: bool,
    pub http_port: u16,
    pub theme: DesktopTheme,
    pub language: String,
    pub autostart: bool,
    pub default_agent_scope: AgentScope,
    pub agent_server_name: String,
    #[serde(default)]
    pub agent_config_paths: BTreeMap<String, String>,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            settings_version: SETTINGS_VERSION,
            workspace_path: default_workspace_dir().to_string_lossy().to_string(),
            profiles: McpProfile::ALL
                .iter()
                .map(|profile| profile.as_str().to_string())
                .collect(),
            transport_mode: TransportPreference::StreamableHttp,
            auto_port: false,
            http_port: 43120,
            theme: DesktopTheme::Dark,
            language: "en".to_string(),
            autostart: false,
            default_agent_scope: AgentScope::Global,
            agent_server_name: "cemp".to_string(),
            agent_config_paths: BTreeMap::new(),
        }
    }
}

pub fn agent_config_override_key(client_id: &str, scope: AgentScope) -> String {
    let scope_str = match scope {
        AgentScope::Global => "global",
        AgentScope::Workspace => "workspace",
    };
    format!("{client_id}:{scope_str}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub settings_file: PathBuf,
    pub token_file: PathBuf,
    pub approval_key_file: PathBuf,
    pub backups_dir: PathBuf,
    pub resource_dir: Option<PathBuf>,
}

impl DesktopPaths {
    pub fn resolve(resource_dir: Option<PathBuf>) -> Self {
        let base_cfg = dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("CEMP Desktop");
        let base_data = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("CEMP Desktop");
        let log_dir = base_data.join("logs");
        let backups_dir = base_data.join("agent-backups");
        let settings_file = base_cfg.join("settings.json");
        let token_file = base_cfg.join("mcp-http-token.secret");
        let approval_key_file = base_cfg.join("approval-signing-key.secret");

        let _ = fs::create_dir_all(&base_cfg);
        let _ = fs::create_dir_all(&base_data);
        let _ = fs::create_dir_all(&log_dir);
        let _ = fs::create_dir_all(&backups_dir);

        Self {
            config_dir: base_cfg,
            data_dir: base_data,
            log_dir,
            settings_file,
            token_file,
            approval_key_file,
            backups_dir,
            resource_dir,
        }
    }
}

pub fn default_workspace_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("CEMP").join("workspace");
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("cemp")
        .join("workspace")
}

/// Validates and canonicalizes a workspace path selected by the user.
pub fn validate_workspace_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Workspace path cannot be empty".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(format!(
            "Workspace path must be an absolute directory path: '{}'",
            path.display()
        ));
    }
    if !path.exists() {
        fs::create_dir_all(&path).map_err(|e| {
            format!(
                "Unable to create workspace directory '{}': {e}",
                path.display()
            )
        })?;
    }
    let canonical = fs::canonicalize(&path).map_err(|e| {
        format!(
            "Unable to resolve workspace directory '{}': {e}",
            path.display()
        )
    })?;
    if !canonical.is_dir() {
        return Err(format!(
            "Selected workspace path is not a directory: '{}'",
            canonical.display()
        ));
    }
    Ok(canonical)
}

/// Validates profile strings against CEMP's canonical `McpProfile` list.
pub fn validate_profiles(raw: &[String]) -> Result<BTreeSet<McpProfile>, String> {
    if raw.is_empty() {
        return Ok(BTreeSet::from([McpProfile::Core]));
    }
    let mut set = BTreeSet::new();
    for item in raw {
        if item.trim().eq_ignore_ascii_case("all") {
            set.extend(McpProfile::ALL);
        } else {
            let parsed = McpProfile::parse(item)?;
            set.insert(parsed);
        }
    }
    Ok(set)
}

pub fn validate_settings(input: &DesktopSettings) -> Result<DesktopSettings, String> {
    let ws = validate_workspace_path(&input.workspace_path)?;
    let profiles = validate_profiles(&input.profiles)?;
    if !input.auto_port && input.http_port < 1024 {
        return Err(format!(
            "HTTP port {} is privileged or invalid; choose 1024..=65535 or enable automatic port allocation",
            input.http_port
        ));
    }
    let server_name = input.agent_server_name.trim();
    if server_name.is_empty()
        || !server_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Agent MCP server name must be non-empty alphanumeric, '-' or '_'".to_string());
    }
    Ok(DesktopSettings {
        settings_version: input.settings_version,
        workspace_path: ws.to_string_lossy().to_string(),
        profiles: profiles
            .into_iter()
            .map(|p| p.as_str().to_string())
            .collect(),
        transport_mode: input.transport_mode,
        auto_port: input.auto_port,
        http_port: input.http_port,
        theme: input.theme,
        language: if input.language.trim().is_empty() {
            "en".to_string()
        } else {
            input.language.trim().to_string()
        },
        autostart: input.autostart,
        default_agent_scope: input.default_agent_scope,
        agent_server_name: server_name.to_string(),
        agent_config_paths: input
            .agent_config_paths
            .iter()
            .filter_map(|(k, v)| {
                let tk = k.trim();
                let tv = v.trim();
                if tk.is_empty() || tv.is_empty() {
                    None
                } else {
                    Some((tk.to_string(), tv.to_string()))
                }
            })
            .collect(),
    })
}

pub fn load_or_init_settings(path: &Path) -> DesktopSettings {
    let default_ws = default_workspace_dir();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(mut parsed) = serde_json::from_str::<DesktopSettings>(&raw) {
            if parsed.workspace_path.trim() == default_ws.to_string_lossy() && !default_ws.exists()
            {
                let _ = fs::create_dir_all(&default_ws);
            }
            let needs_migration = parsed.settings_version < SETTINGS_VERSION;
            if parsed.settings_version < 1 {
                parsed.auto_port = false;
                parsed.http_port = 43120;
            }
            if needs_migration {
                if validate_profiles(&parsed.profiles)
                    .is_ok_and(|profiles| profiles == BTreeSet::from(LEGACY_ALL_PROFILES))
                {
                    parsed.profiles = vec!["all".to_string()];
                }
                parsed.settings_version = SETTINGS_VERSION;
            }
            if let Ok(valid) = validate_settings(&parsed) {
                if needs_migration {
                    let _ = save_settings_atomic(path, &valid);
                }
                return valid;
            }
        }
    }
    let _ = fs::create_dir_all(&default_ws);
    let defaults = DesktopSettings::default();
    let _ = save_settings_atomic(path, &defaults);
    defaults
}

pub fn save_settings_atomic(path: &Path, settings: &DesktopSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create settings dir failed: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Serialize settings failed: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, format!("{json}\n"))
        .map_err(|e| format!("Write temporary settings file failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Commit settings file failed: {e}"))?;
    Ok(())
}

/// Redacts sensitive bearer tokens, API keys, and passwords before logging or surfacing errors.
pub fn redact_secrets(input: &str, active_secrets: &[&str]) -> String {
    let mut out = input.to_string();
    for secret in active_secrets {
        if !secret.is_empty() && secret.len() >= 8 {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    // Redact common header/env secret patterns
    for marker in [
        "Authorization: Bearer ",
        "authorization: Bearer ",
        "CEMP_MCP_HTTP_TOKEN=",
        "CEMP_APPROVAL_KEY=",
        "CEMP_RFEM_APPROVAL_KEY=",
        "CEMP_RFEM_API_KEY=",
        "DLUBAL_API_KEY=",
    ] {
        if let Some(idx) = out.find(marker) {
            let start = idx + marker.len();
            let end = out[start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
                .map(|rel| start + rel)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "[REDACTED]");
            }
        }
    }
    out
}

/// Loads or generates a persistent per-installation HTTP bearer token stored with restrictive permissions.
pub fn load_or_create_installation_token(token_file: &Path) -> Result<String, String> {
    if let Ok(existing) = fs::read_to_string(token_file) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(parent) = token_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create token dir failed: {e}"))?;
    }
    let token = cemp_mcp::http_transport::generate_http_token();
    let tmp = token_file.with_extension("secret.tmp");
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .map_err(|e| format!("Open secret file failed: {e}"))?;
        f.write_all(token.as_bytes())
            .map_err(|e| format!("Write secret file failed: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Sync secret file failed: {e}"))?;
    }
    fs::rename(&tmp, token_file).map_err(|e| format!("Commit secret file failed: {e}"))?;
    Ok(token)
}

#[derive(Clone)]
pub struct DesktopLogStore {
    inner: Arc<RwLock<LogBufferInner>>,
    log_file: PathBuf,
    secrets: Arc<RwLock<Vec<String>>>,
}

struct LogBufferInner {
    next_id: u64,
    entries: VecDeque<DesktopLogEntry>,
}

impl DesktopLogStore {
    pub fn new(log_dir: &Path) -> Self {
        Self {
            inner: Arc::new(RwLock::new(LogBufferInner {
                next_id: 1,
                entries: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            })),
            log_file: log_dir.join("cemp-desktop.log"),
            secrets: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub fn register_secret(&self, secret: &str) {
        if secret.len() >= 8 {
            if let Ok(mut guard) = self.secrets.write() {
                if !guard.iter().any(|s| s == secret) {
                    guard.push(secret.to_string());
                }
            }
        }
    }

    pub fn push(
        &self,
        level: LogLevel,
        subsystem: &str,
        message: &str,
        details: Option<String>,
    ) -> DesktopLogEntry {
        let secrets_snapshot: Vec<String> =
            self.secrets.read().map(|g| g.clone()).unwrap_or_default();
        let secret_refs: Vec<&str> = secrets_snapshot.iter().map(String::as_str).collect();
        let clean_msg = redact_secrets(message, &secret_refs);
        let clean_details = details.map(|d| redact_secrets(&d, &secret_refs));

        let entry = {
            let mut guard = self.inner.write().expect("log store lock poisoned");
            let id = guard.next_id;
            guard.next_id += 1;
            let entry = DesktopLogEntry {
                id,
                timestamp: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                level,
                subsystem: subsystem.to_string(),
                message: clean_msg,
                details: clean_details,
            };
            if guard.entries.len() >= MAX_LOG_ENTRIES {
                guard.entries.pop_front();
            }
            guard.entries.push_back(entry.clone());
            entry
        };

        self.append_to_file(&entry);
        entry
    }

    pub fn list(&self) -> Vec<DesktopLogEntry> {
        self.inner
            .read()
            .expect("log store lock poisoned")
            .entries
            .iter()
            .cloned()
            .collect()
    }

    pub fn clear_display(&self) {
        if let Ok(mut guard) = self.inner.write() {
            guard.entries.clear();
        }
    }

    fn append_to_file(&self, entry: &DesktopLogEntry) {
        if let Ok(meta) = fs::metadata(&self.log_file) {
            if meta.len() >= MAX_LOG_FILE_BYTES {
                self.rotate_logs();
            }
        }
        if let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_file)
        {
            let level_str = match entry.level {
                LogLevel::Debug => "DEBUG",
                LogLevel::Info => "INFO",
                LogLevel::Warn => "WARN",
                LogLevel::Error => "ERROR",
            };
            let _ = writeln!(
                file,
                "{} [{}] [{}] {}",
                entry.timestamp, level_str, entry.subsystem, entry.message
            );
            if let Some(ref d) = entry.details {
                let _ = writeln!(file, "  detail: {d}");
            }
        }
    }

    fn rotate_logs(&self) {
        for idx in (1..=MAX_LOG_ARCHIVES).rev() {
            let src = if idx == 1 {
                self.log_file.clone()
            } else {
                self.log_file.with_extension(format!("log.{}", idx - 1))
            };
            let dst = self.log_file.with_extension(format!("log.{idx}"));
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
    }
}
