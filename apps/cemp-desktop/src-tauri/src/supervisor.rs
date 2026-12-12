//! Dedicated Rust process supervisor for the managed `cemp-mcp` Streamable HTTP server.
//!
//! Enforces a strict lifecycle state machine (`STOPPED` -> `STARTING` -> `RUNNING` ->
//! `STOPPING` -> `STOPPED` / `FAILED`), prevents duplicate spawns, attaches OS process-tree
//! containment (`ProcessContainmentGuard`), captures stderr/stdout with secret redaction,
//! verifies `/health` + real MCP `initialize` + `tools/list` before transitioning to
//! `RUNNING`, and detects unexpected child exits asynchronously.

use crate::mcp_client::{McpHandshakeSummary, McpHttpClient, McpHttpToolDefinition};
use crate::state::{
    load_or_create_installation_token, DesktopLogStore, DesktopPaths, DesktopSettings, LogLevel,
    TransportPreference,
};
use cemp_adapter_api::{prepare_std_command, McpProfile, ProcessContainmentGuard};
use cemp_mcp::stdio_tool_stats::{StdioToolStats, StdioToolStatsSession};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinHandle;

pub const DEFAULT_STARTUP_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_SHUTDOWN_TIMEOUT_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ServerLifecycleState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatusSnapshot {
    pub state: ServerLifecycleState,
    pub transport: String,
    pub endpoint: Option<String>,
    pub health_url: Option<String>,
    pub pid: Option<u32>,
    pub cemp_version: String,
    pub binary_path: Option<String>,
    pub binary_source: String,
    pub workspace_path: String,
    pub active_profiles: Vec<String>,
    pub uptime_seconds: Option<u64>,
    pub started_at: Option<String>,
    pub last_message: Option<String>,
    pub last_error: Option<String>,
    pub connected_sessions: usize,
    #[serde(default)]
    pub active_sessions: Vec<cemp_mcp::http_transport::AttributedSessionInfo>,
    #[serde(default)]
    pub total_tool_calls: u64,
    #[serde(default)]
    pub tool_call_counts: Vec<cemp_mcp::ToolCallCount>,
    #[serde(default)]
    pub stdio_tool_call_counts: Vec<cemp_mcp::ToolCallCount>,
    pub verified_tool_count: Option<usize>,
    pub protocol_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryResolution {
    pub path: PathBuf,
    pub source: String,
}

/// Resolves the `cemp-mcp` executable path for either packaged or development mode.
///
/// Never invokes Cargo or requires a development toolchain in packaged mode.
pub fn resolve_cemp_mcp_binary(paths: &DesktopPaths) -> Result<BinaryResolution, String> {
    let exe_name = if cfg!(windows) {
        "cemp-mcp.exe"
    } else {
        "cemp-mcp"
    };

    if let Some(override_bin) = std::env::var_os("CEMP_DESKTOP_MCP_BIN") {
        let p = PathBuf::from(override_bin);
        if p.is_file() {
            return Ok(BinaryResolution {
                path: p,
                source: "env:CEMP_DESKTOP_MCP_BIN".to_string(),
            });
        }
        return Err(format!(
            "Configured CEMP_DESKTOP_MCP_BIN does not exist: '{}'",
            p.display()
        ));
    }

    // 1. Packaged resource paths
    let mut packaged_candidates = Vec::new();
    if let Some(ref res_dir) = paths.resource_dir {
        packaged_candidates.push((
            res_dir.join("staged").join("bin").join(exe_name),
            "packaged:staged/bin",
        ));
        packaged_candidates.push((res_dir.join("bin").join(exe_name), "packaged:bin"));
        packaged_candidates.push((res_dir.join(exe_name), "packaged:root"));
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            packaged_candidates.push((exe_dir.join(exe_name), "packaged:sidecar"));
            packaged_candidates.push((exe_dir.join("bin").join(exe_name), "packaged:exe_dir/bin"));
            packaged_candidates.push((
                exe_dir.join("staged").join("bin").join(exe_name),
                "packaged:exe_dir/staged/bin",
            ));
            packaged_candidates.push((
                exe_dir
                    .join("resources")
                    .join("staged")
                    .join("bin")
                    .join(exe_name),
                "packaged:resources/staged/bin",
            ));
        }
    }

    for (cand, label) in packaged_candidates {
        if cand.is_file() {
            return Ok(BinaryResolution {
                path: cand,
                source: label.to_string(),
            });
        }
    }

    // 2. Development workspace outputs (Cargo target/release, target/debug, repo bin/)
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo_root) = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
    {
        let dev_candidates = [
            (
                repo_root.join("target").join("release").join(exe_name),
                "dev:target/release",
            ),
            (
                repo_root.join("target").join("debug").join(exe_name),
                "dev:target/debug",
            ),
            (repo_root.join("bin").join(exe_name), "dev:repo/bin"),
            (
                repo_root
                    .join("target")
                    .join("dist-desktop-stage")
                    .join("release")
                    .join(exe_name),
                "dev:dist-desktop-stage",
            ),
        ];
        let existing: Vec<(PathBuf, &str)> = dev_candidates
            .into_iter()
            .filter(|(p, _)| p.is_file())
            .collect();
        if let Some((newest, label)) = existing
            .into_iter()
            .max_by_key(|(p, _)| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        {
            return Ok(BinaryResolution {
                path: newest,
                source: label.to_string(),
            });
        }
    }

    Err(format!(
        "CEMP MCP server binary ('{exe_name}') not found in packaged resources or Cargo build outputs."
    ))
}

/// Discovers packaged worker asset directories alongside the bundled binary so end users
/// never need a source checkout.
fn resolve_packaged_worker_env(paths: &DesktopPaths) -> Vec<(String, String)> {
    let mut envs = Vec::new();
    let mut search_roots = Vec::new();
    if let Some(ref res_dir) = paths.resource_dir {
        search_roots.push(res_dir.join("staged").join("workers"));
        search_roots.push(res_dir.join("workers"));
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            search_roots.push(exe_dir.join("staged").join("workers"));
            search_roots.push(exe_dir.join("workers"));
        }
    }

    for root in search_roots {
        let py_root = root.join("python-runtime");
        if py_root.join("run_worker.py").is_file() {
            envs.push((
                "CEMP_PYTHON_WORKER_ROOT".to_string(),
                py_root.to_string_lossy().to_string(),
            ));
        }
        let rfem_script = root.join("rfem-python").join("cemp_rfem_worker.py");
        if rfem_script.is_file() {
            envs.push((
                "CEMP_RFEM_WORKER_SCRIPT".to_string(),
                rfem_script.to_string_lossy().to_string(),
            ));
        }
        let acad_exe = root.join("autocad-worker").join("Cemp.AutoCad.Worker.exe");
        if acad_exe.is_file() {
            envs.push((
                "CEMP_AUTOCAD_WORKER_EXE".to_string(),
                acad_exe.to_string_lossy().to_string(),
            ));
        }
        let sap_exe = root.join("sap2000-worker").join("Cemp.Sap2000.Worker.exe");
        if sap_exe.is_file() {
            envs.push((
                "CEMP_SAP2000_WORKER_EXE".to_string(),
                sap_exe.to_string_lossy().to_string(),
            ));
        }
        if !envs.is_empty() {
            break;
        }
    }
    envs
}

/// Resolves the HMAC approval signing key from the environment (`CEMP_APPROVAL_KEY` /
/// `CEMP_RFEM_APPROVAL_KEY`, >= 32 bytes) or loads/creates a persistent installation secret.
fn resolve_or_create_approval_signing_key(approval_key_file: &Path) -> Result<String, String> {
    for var_name in ["CEMP_APPROVAL_KEY", "CEMP_RFEM_APPROVAL_KEY"] {
        if let Ok(val) = std::env::var(var_name) {
            let trimmed = val.trim();
            if trimmed.len() >= 32 {
                return Ok(trimmed.to_string());
            }
        }
    }
    load_or_create_installation_token(approval_key_file)
}

struct ManagedChildHandle {
    child: Child,
    stdin: Option<ChildStdin>,
    containment: Option<ProcessContainmentGuard>,
    stderr_task: Option<JoinHandle<()>>,
    stdout_task: Option<JoinHandle<()>>,
    started_instant: Instant,
    auth_token: String,
    health_url: String,
}

pub type StatusCallback = Arc<dyn Fn(ServerStatusSnapshot) + Send + Sync>;
pub type LogCallback = Arc<dyn Fn(crate::state::DesktopLogEntry) + Send + Sync>;

#[derive(Clone)]
pub struct ServerSupervisor {
    paths: DesktopPaths,
    logs: DesktopLogStore,
    stdio_stats: Arc<StdioToolStatsSession>,
    status: Arc<RwLock<ServerStatusSnapshot>>,
    live_tools: Arc<RwLock<Option<Vec<McpHttpToolDefinition>>>>,
    op_lock: Arc<Mutex<()>>,
    child: Arc<Mutex<Option<ManagedChildHandle>>>,
    watcher_task: Arc<Mutex<Option<JoinHandle<()>>>>,
    on_status: StatusCallback,
    on_log: LogCallback,
}

impl ServerSupervisor {
    pub fn new(
        paths: DesktopPaths,
        logs: DesktopLogStore,
        initial_settings: &DesktopSettings,
        on_status: StatusCallback,
        on_log: LogCallback,
    ) -> Self {
        let initial_binary = resolve_cemp_mcp_binary(&paths).ok();
        let stdio_stats = StdioToolStats::for_desktop(paths.config_dir.clone()).begin_session();
        let initial_snapshot = ServerStatusSnapshot {
            state: ServerLifecycleState::Stopped,
            transport: transport_label(initial_settings.transport_mode),
            endpoint: None,
            health_url: None,
            pid: None,
            cemp_version: env!("CARGO_PKG_VERSION").to_string(),
            binary_path: initial_binary
                .as_ref()
                .map(|b| b.path.to_string_lossy().to_string()),
            binary_source: initial_binary
                .as_ref()
                .map(|b| b.source.clone())
                .unwrap_or_else(|| "unresolved".to_string()),
            workspace_path: initial_settings.workspace_path.clone(),
            active_profiles: initial_settings.profiles.clone(),
            uptime_seconds: None,
            started_at: None,
            last_message: Some("Server is stopped".to_string()),
            last_error: None,
            connected_sessions: 0,
            active_sessions: Vec::new(),
            total_tool_calls: 0,
            tool_call_counts: Vec::new(),
            stdio_tool_call_counts: Vec::new(),
            verified_tool_count: None,
            protocol_version: None,
        };

        Self {
            paths,
            logs,
            stdio_stats: Arc::new(stdio_stats),
            status: Arc::new(RwLock::new(initial_snapshot)),
            live_tools: Arc::new(RwLock::new(None)),
            op_lock: Arc::new(Mutex::new(())),
            child: Arc::new(Mutex::new(None)),
            watcher_task: Arc::new(Mutex::new(None)),
            on_status,
            on_log,
        }
    }

    pub async fn status(&self) -> ServerStatusSnapshot {
        let mut snap = self.status.read().await.clone();
        let stats = self.stdio_stats.clone();
        snap.stdio_tool_call_counts = tokio::task::spawn_blocking(move || stats.snapshot())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        if snap.state == ServerLifecycleState::Running {
            let guard = self.child.lock().await;
            if let Some(ref handle) = *guard {
                snap.uptime_seconds = Some(handle.started_instant.elapsed().as_secs());
                // Refresh live connected_sessions count from /health if possible
                let endpoint = handle.health_url.clone();
                let token = handle.auth_token.clone();
                drop(guard);
                if let Ok(client) = McpHttpClient::new(Duration::from_millis(1_200)) {
                    if let Ok(h) = client.fetch_health(&endpoint, &token).await {
                        snap.connected_sessions = h.active_sessions;
                        snap.active_sessions = h.session_attributions.clone();
                        snap.total_tool_calls = h.total_tool_calls;
                        snap.tool_call_counts = h.tool_call_counts.clone();
                        let mut w = self.status.write().await;
                        w.connected_sessions = h.active_sessions;
                        w.active_sessions = h.session_attributions;
                        w.total_tool_calls = h.total_tool_calls;
                        w.tool_call_counts = h.tool_call_counts;
                        w.uptime_seconds = snap.uptime_seconds;
                    }
                }
            }
        }
        snap
    }

    pub async fn live_tools_snapshot(&self) -> Option<Vec<McpHttpToolDefinition>> {
        self.live_tools.read().await.clone()
    }

    pub async fn auth_token(&self) -> Result<String, String> {
        load_or_create_installation_token(&self.paths.token_file)
    }

    fn log(&self, level: LogLevel, subsystem: &str, message: &str, details: Option<String>) {
        let entry = self.logs.push(level, subsystem, message, details);
        (self.on_log)(entry);
    }

    async fn set_status(
        &self,
        mut updater: impl FnMut(&mut ServerStatusSnapshot),
    ) -> ServerStatusSnapshot {
        let snap = {
            let mut guard = self.status.write().await;
            updater(&mut guard);
            guard.clone()
        };
        (self.on_status)(snap.clone());
        snap
    }

    /// Starts the managed `cemp-mcp` Streamable HTTP server using explicit argument vectors,
    /// waits for readiness + `/health` + real MCP `initialize` & `tools/list`, and only
    /// transitions to `RUNNING` once protocol verification succeeds.
    pub async fn start(&self, settings: &DesktopSettings) -> Result<ServerStatusSnapshot, String> {
        let _op_guard = self.op_lock.lock().await;

        {
            let current = self.status.read().await;
            match current.state {
                ServerLifecycleState::Running => {
                    return Err(
                        "CEMP MCP server is already running (duplicate start rejected)."
                            .to_string(),
                    );
                }
                ServerLifecycleState::Starting => {
                    return Err("CEMP MCP server is currently starting.".to_string());
                }
                ServerLifecycleState::Stopping => {
                    return Err(
                        "CEMP MCP server is currently stopping; wait until stopped.".to_string()
                    );
                }
                ServerLifecycleState::Stopped | ServerLifecycleState::Failed => {}
            }
        }

        let workspace = PathBuf::from(&settings.workspace_path);
        if !workspace.is_absolute() || !workspace.is_dir() {
            let msg = format!(
                "Invalid workspace directory '{}'; select an existing workspace folder.",
                settings.workspace_path
            );
            self.log(LogLevel::Error, "supervisor", &msg, None);
            let snap = self
                .set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.last_error = Some(msg.clone());
                    s.last_message = Some("Startup aborted: invalid workspace".to_string());
                })
                .await;
            let _ = snap;
            return Err(msg);
        }

        let mut parsed_profiles = BTreeSet::new();
        for p in &settings.profiles {
            parsed_profiles.insert(McpProfile::parse(p)?);
        }
        if parsed_profiles.is_empty() {
            parsed_profiles.insert(McpProfile::Core);
        }
        let profile_csv: String = parsed_profiles
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(",");

        let bin = match resolve_cemp_mcp_binary(&self.paths) {
            Ok(b) => b,
            Err(err) => {
                self.log(LogLevel::Error, "supervisor", &err, None);
                self.set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.last_error = Some(err.clone());
                    s.last_message = Some("CEMP binary not found".to_string());
                })
                .await;
                return Err(err);
            }
        };

        let token = load_or_create_installation_token(&self.paths.token_file)?;
        self.logs.register_secret(&token);

        let approval_key = resolve_or_create_approval_signing_key(&self.paths.approval_key_file)?;
        self.logs.register_secret(&approval_key);

        let port = if settings.auto_port {
            0
        } else {
            settings.http_port
        };
        let ready_file = self
            .paths
            .data_dir
            .join(format!("server-ready-{}.json", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&ready_file);

        self.set_status(|s| {
            s.state = ServerLifecycleState::Starting;
            s.transport = "streamable_http".to_string();
            s.endpoint = None;
            s.health_url = None;
            s.pid = None;
            s.binary_path = Some(bin.path.to_string_lossy().to_string());
            s.binary_source = bin.source.clone();
            s.workspace_path = settings.workspace_path.clone();
            s.active_profiles = parsed_profiles
                .iter()
                .map(|p| p.as_str().to_string())
                .collect();
            s.uptime_seconds = None;
            s.last_error = None;
            s.last_message = Some(format!("Launching {}...", bin.path.display()));
            s.connected_sessions = 0;
            s.active_sessions.clear();
            s.total_tool_calls = 0;
            s.tool_call_counts.clear();
            s.verified_tool_count = None;
        })
        .await;

        self.log(
            LogLevel::Info,
            "supervisor",
            &format!(
                "Starting CEMP MCP server ({}) in Streamable HTTP mode on 127.0.0.1:{}",
                bin.source, port
            ),
            Some(format!(
                "binary={}, workspace={}, profiles={}",
                bin.path.display(),
                workspace.display(),
                profile_csv
            )),
        );

        let args = vec![
            "--workspace".to_string(),
            workspace.to_string_lossy().to_string(),
            "--profiles".to_string(),
            profile_csv,
            "--transport".to_string(),
            "http".to_string(),
            "--host".to_string(),
            "127.0.0.1".to_string(),
            "--port".to_string(),
            port.to_string(),
            "--exit-on-stdin-eof".to_string(),
            "--ready-file".to_string(),
            ready_file.to_string_lossy().to_string(),
        ];

        let mut cmd = tokio::process::Command::new(&bin.path);
        cmd.args(&args)
            .current_dir(&workspace)
            .env(cemp_mcp::http_transport::ENV_HTTP_TOKEN, &token)
            .env("CEMP_APPROVAL_KEY", &approval_key)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (k, v) in resolve_packaged_worker_env(&self.paths) {
            cmd.env(k, v);
        }
        prepare_std_command(cmd.as_std_mut());

        // Windows may spend significant time creating the process before HTTP startup begins.
        let launch_started = Instant::now();
        let spawn_result = tokio::task::spawn_blocking(move || cmd.spawn())
            .await
            .unwrap_or_else(|err| Err(std::io::Error::other(err)));
        let mut child = match spawn_result {
            Ok(c) => c,
            Err(e) => {
                let err_msg = format!("Failed to spawn CEMP server '{}': {e}", bin.path.display());
                self.log(LogLevel::Error, "supervisor", &err_msg, None);
                self.set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.last_error = Some(err_msg.clone());
                    s.last_message = Some("Process spawn failed".to_string());
                })
                .await;
                return Err(err_msg);
            }
        };
        let launch_elapsed = launch_started.elapsed();

        let pid = child.id();
        #[cfg(windows)]
        let raw_handle = child.raw_handle();
        #[cfg(not(windows))]
        let raw_handle: Option<*mut std::ffi::c_void> = None;
        let containment = unsafe { ProcessContainmentGuard::attach_process(pid, raw_handle) }.ok();

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let logs_err = self.logs.clone();
        let cb_err = self.on_log.clone();
        let stderr_task = stderr.map(|stream| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let level = if line.contains("ERROR")
                        || line.contains("error:")
                        || line.contains("Failed")
                    {
                        LogLevel::Error
                    } else if line.contains("warning") || line.contains("WARN") {
                        LogLevel::Warn
                    } else {
                        LogLevel::Info
                    };
                    let entry = logs_err.push(level, "cemp-mcp", &line, None);
                    (cb_err)(entry);
                }
            })
        });

        let logs_out = self.logs.clone();
        let cb_out = self.on_log.clone();
        let stdout_task = stdout.map(|stream| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let entry = logs_out.push(LogLevel::Debug, "cemp-mcp:stdout", &line, None);
                    (cb_out)(entry);
                }
            })
        });

        // Wait for ready_file (or early process exit) within startup timeout
        let deadline = Instant::now() + Duration::from_millis(DEFAULT_STARTUP_TIMEOUT_MS);
        let readiness = loop {
            if let Ok(Some(exit)) = child.try_wait() {
                let _ = std::fs::remove_file(&ready_file);
                let msg = format!("CEMP server exited prematurely during startup (status: {exit})");
                self.log(LogLevel::Error, "supervisor", &msg, None);
                self.set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.pid = None;
                    s.last_error = Some(msg.clone());
                    s.last_message = Some("Server exited during startup".to_string());
                })
                .await;
                return Err(msg);
            }

            if ready_file.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&ready_file) {
                    if let Ok(info) =
                        serde_json::from_str::<cemp_mcp::http_transport::HttpReadinessInfo>(&raw)
                    {
                        let _ = std::fs::remove_file(&ready_file);
                        break info;
                    }
                }
            }

            if Instant::now() >= deadline {
                let _ = std::fs::remove_file(&ready_file);
                if let Some(ref c) = containment {
                    let _ = c.terminate();
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                let msg = format!(
                    "CEMP server startup timed out after {} ms waiting for HTTP readiness",
                    DEFAULT_STARTUP_TIMEOUT_MS
                );
                self.log(LogLevel::Error, "supervisor", &msg, None);
                self.set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.pid = None;
                    s.last_error = Some(msg.clone());
                    s.last_message = Some("Startup timeout".to_string());
                })
                .await;
                return Err(msg);
            }
            tokio::time::sleep(Duration::from_millis(75)).await;
        };

        // Verify /health AND real MCP initialize + tools/list before reporting RUNNING
        let verification_res = self
            .verify_live_server(&readiness.health_url, &readiness.endpoint, &token)
            .await;

        let (handshake, live_tools) = match verification_res {
            Ok(v) => v,
            Err(err) => {
                if let Some(ref c) = containment {
                    let _ = c.terminate();
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                let msg = format!("Server spawned but failed MCP verification: {err}");
                self.log(LogLevel::Error, "supervisor", &msg, None);
                self.set_status(|s| {
                    s.state = ServerLifecycleState::Failed;
                    s.pid = None;
                    s.last_error = Some(msg.clone());
                    s.last_message = Some("MCP handshake verification failed".to_string());
                })
                .await;
                return Err(msg);
            }
        };

        *self.live_tools.write().await = Some(live_tools);

        {
            let mut guard = self.child.lock().await;
            *guard = Some(ManagedChildHandle {
                child,
                stdin,
                containment,
                stderr_task,
                stdout_task,
                started_instant: Instant::now(),
                auth_token: token,
                health_url: readiness.health_url.clone(),
            });
        }

        let snap = self
            .set_status(|s| {
                s.state = ServerLifecycleState::Running;
                s.endpoint = Some(readiness.endpoint.clone());
                s.health_url = Some(readiness.health_url.clone());
                s.pid = pid;
                s.cemp_version = handshake.server_version.clone();
                s.uptime_seconds = Some(0);
                s.started_at = Some(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
                s.last_error = None;
                s.last_message = Some(format!(
                    "Verified MCP handshake ({} tools active)",
                    handshake.tool_count
                ));
                s.verified_tool_count = Some(handshake.tool_count);
                s.protocol_version = Some(handshake.protocol_version.clone());
            })
            .await;

        self.log(
            LogLevel::Info,
            "supervisor",
            &format!(
                "CEMP MCP server RUNNING at {} (PID {}, {} tools verified)",
                readiness.endpoint,
                pid.unwrap_or(0),
                handshake.tool_count
            ),
            Some(format!(
                "Process creation took {} ms; startup and MCP verification took {} ms after creation",
                launch_elapsed.as_millis(),
                launch_started.elapsed().saturating_sub(launch_elapsed).as_millis()
            )),
        );

        self.spawn_exit_monitor().await;
        Ok(snap)
    }

    async fn verify_live_server(
        &self,
        health_url: &str,
        endpoint: &str,
        token: &str,
    ) -> Result<(McpHandshakeSummary, Vec<McpHttpToolDefinition>), String> {
        let client = McpHttpClient::new(Duration::from_secs(5))?;
        let health = client.fetch_health(health_url, token).await?;
        if health.status != "ok" {
            return Err(format!("Unexpected health status '{}'", health.status));
        }
        client
            .verify_handshake_and_list_tools(endpoint, token)
            .await
    }

    async fn spawn_exit_monitor(&self) {
        let mut wt = self.watcher_task.lock().await;
        if let Some(old) = wt.take() {
            old.abort();
        }
        let child_arc = self.child.clone();
        let status_arc = self.status.clone();
        let live_tools_arc = self.live_tools.clone();
        let logs = self.logs.clone();
        let on_status = self.on_status.clone();
        let on_log = self.on_log.clone();

        *wt = Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let current_state = status_arc.read().await.state;
                if current_state != ServerLifecycleState::Running {
                    break;
                }
                let exit_status = {
                    let mut guard = child_arc.lock().await;
                    let Some(handle) = guard.as_mut() else {
                        break;
                    };
                    match handle.child.try_wait() {
                        Ok(Some(status)) => {
                            let _ = guard.take();
                            Some(Ok(status))
                        }
                        Ok(None) => None,
                        Err(err) => {
                            let _ = guard.take();
                            Some(Err(err))
                        }
                    }
                };

                if let Some(outcome) = exit_status {
                    // Confirm we weren't transitioning to Stopping concurrently
                    let mut st = status_arc.write().await;
                    if st.state == ServerLifecycleState::Running {
                        let msg = match outcome {
                            Ok(es) => format!("Managed CEMP server exited unexpectedly ({es})"),
                            Err(e) => format!("Failed checking managed CEMP server exit: {e}"),
                        };
                        st.state = ServerLifecycleState::Failed;
                        st.pid = None;
                        st.endpoint = None;
                        st.health_url = None;
                        st.uptime_seconds = None;
                        st.connected_sessions = 0;
                        st.active_sessions.clear();
                        st.total_tool_calls = 0;
                        st.tool_call_counts.clear();
                        st.last_error = Some(msg.clone());
                        st.last_message = Some("Unexpected process exit detected".to_string());
                        let snap = st.clone();
                        drop(st);
                        *live_tools_arc.write().await = None;

                        let entry = logs.push(LogLevel::Error, "supervisor", &msg, None);
                        (on_log)(entry);
                        (on_status)(snap);
                    }
                    break;
                }
            }
        }));
    }

    /// Gracefully stops the managed `cemp-mcp` process (closing stdin first so
    /// `--exit-on-stdin-eof` triggers clean worker & HTTP shutdown), falling back to
    /// OS process-tree termination after `DEFAULT_SHUTDOWN_TIMEOUT_MS`.
    pub async fn stop(&self) -> Result<ServerStatusSnapshot, String> {
        let _op_guard = self.op_lock.lock().await;
        self.stop_inner().await
    }

    async fn stop_inner(&self) -> Result<ServerStatusSnapshot, String> {
        if let Some(old_watch) = self.watcher_task.lock().await.take() {
            old_watch.abort();
        }

        let handle_opt = { self.child.lock().await.take() };
        let Some(mut handle) = handle_opt else {
            let snap = self
                .set_status(|s| {
                    s.state = ServerLifecycleState::Stopped;
                    s.pid = None;
                    s.endpoint = None;
                    s.health_url = None;
                    s.uptime_seconds = None;
                    s.connected_sessions = 0;
                    s.active_sessions.clear();
                    s.total_tool_calls = 0;
                    s.tool_call_counts.clear();
                    s.last_message = Some("Server is stopped".to_string());
                })
                .await;
            return Ok(snap);
        };

        self.set_status(|s| {
            s.state = ServerLifecycleState::Stopping;
            s.last_message = Some("Stopping CEMP MCP server...".to_string());
        })
        .await;
        self.log(
            LogLevel::Info,
            "supervisor",
            "Stopping managed CEMP MCP server...",
            None,
        );

        // Close child stdin to trigger clean graceful shutdown via `--exit-on-stdin-eof`
        drop(handle.stdin.take());

        let deadline = Instant::now() + Duration::from_millis(DEFAULT_SHUTDOWN_TIMEOUT_MS);
        let mut forced = false;
        loop {
            match handle.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        forced = true;
                        self.log(
                            LogLevel::Warn,
                            "supervisor",
                            "Graceful shutdown timed out; terminating managed process tree.",
                            None,
                        );
                        if let Some(ref c) = handle.containment {
                            let _ = c.terminate();
                        }
                        let _ = handle.child.kill().await;
                        let _ = handle.child.wait().await;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(_) => break,
            }
        }

        if let Some(t) = handle.stderr_task.take() {
            t.abort();
        }
        if let Some(t) = handle.stdout_task.take() {
            t.abort();
        }
        *self.live_tools.write().await = None;

        let msg = if forced {
            "Server stopped (forced termination fallback)"
        } else {
            "Server stopped cleanly"
        };
        self.log(LogLevel::Info, "supervisor", msg, None);

        let snap = self
            .set_status(|s| {
                s.state = ServerLifecycleState::Stopped;
                s.pid = None;
                s.endpoint = None;
                s.health_url = None;
                s.uptime_seconds = None;
                s.connected_sessions = 0;
                s.active_sessions.clear();
                s.total_tool_calls = 0;
                s.tool_call_counts.clear();
                s.last_message = Some(msg.to_string());
                s.last_error = None;
            })
            .await;

        Ok(snap)
    }

    pub async fn restart(
        &self,
        settings: &DesktopSettings,
    ) -> Result<ServerStatusSnapshot, String> {
        self.log(
            LogLevel::Info,
            "supervisor",
            "Restarting managed CEMP MCP server...",
            None,
        );
        {
            let _op_guard = self.op_lock.lock().await;
            self.stop_inner().await?;
        }
        self.start(settings).await
    }

    /// Ensures the managed server is running and verified; starts it if stopped/failed.
    pub async fn ensure_running(
        &self,
        settings: &DesktopSettings,
    ) -> Result<ServerStatusSnapshot, String> {
        let current = self.status().await;
        if current.state == ServerLifecycleState::Running && current.endpoint.is_some() {
            return Ok(current);
        }
        self.start(settings).await
    }

    /// Performs best-effort synchronous cleanup during desktop app shutdown so no orphan remains.
    pub fn cleanup_blocking(&self) {
        if let Ok(mut guard) = self.child.try_lock() {
            if let Some(mut handle) = guard.take() {
                drop(handle.stdin.take());
                if let Some(ref c) = handle.containment {
                    let _ = c.terminate();
                }
                let _ = handle.child.start_kill();
            }
        }
    }
}

fn transport_label(pref: TransportPreference) -> String {
    match pref {
        TransportPreference::StreamableHttp => "streamable_http".to_string(),
        TransportPreference::Stdio => "stdio".to_string(),
    }
}

pub fn workspace_exists_dir(path: &Path) -> bool {
    path.is_dir()
}
