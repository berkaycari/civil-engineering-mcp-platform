//! Trusted worker registry, platform/runtime discovery, environment isolation,
//! and secure executable path resolution (M4.2).

use crate::workers::audit::{WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog};
use cemp_adapter_api::{
    validate_identifier, ApplicationTarget, CapabilityContract, PlatformConstraint,
    ProtocolValidationError, SupportedArch, SupportedOs, WorkerRuntime,
    DEFAULT_MAX_IPC_FRAME_BYTES, MAX_ALLOWED_IPC_FRAME_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Default startup handshake timeout in milliseconds (5 seconds).
pub const DEFAULT_STARTUP_TIMEOUT_MS: u64 = 5_000;

/// Default graceful shutdown timeout in milliseconds (3 seconds).
pub const DEFAULT_SHUTDOWN_TIMEOUT_MS: u64 = 3_000;

/// Default cancellation acknowledgement grace period in milliseconds (2 seconds).
pub const DEFAULT_CANCELLATION_GRACE_MS: u64 = 2_000;

/// Maximum allowed timeout for startup or shutdown (60 seconds).
pub const MAX_LIFECYCLE_TIMEOUT_MS: u64 = 60_000;

/// Maximum allowed per-operation timeout (300 seconds).
pub const MAX_OPERATION_TIMEOUT_MS: u64 = 300_000;

/// Default bounded stderr log ring-buffer capacity in lines.
pub const DEFAULT_MAX_STDERR_LINES: usize = 256;

/// Hard upper bound on stderr log buffer lines.
pub const MAX_ALLOWED_STDERR_LINES: usize = 4096;

/// Hard upper bound on pending multiplexed requests per worker.
pub const MAX_ALLOWED_IN_FLIGHT_REQUESTS: usize = 64;

/// Hard upper bound on automatic worker restart attempts.
pub const MAX_ALLOWED_RESTART_ATTEMPTS: u32 = 5;

/// Forbidden shell executable basenames that must never be registered or launched as workers.
const FORBIDDEN_SHELL_EXECUTABLES: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "fish",
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
    "wscript",
    "wscript.exe",
    "cscript",
    "cscript.exe",
];

/// Forbidden Windows script/batch extensions that could invoke an implicit command interpreter.
#[cfg(windows)]
const FORBIDDEN_WINDOWS_EXTENSIONS: &[&str] = &[
    "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msc",
];

/// Forbidden argument tokens that indicate shell/inline-code execution.
const FORBIDDEN_ARGUMENT_TOKENS: &[&str] = &[
    "/c",
    "/k",
    "-c",
    "-command",
    "-encodedcommand",
    "-e",
    "--eval",
    "--interactive",
];

/// Forbidden environment variables that could hijack dynamic loading or startup hooks.
const FORBIDDEN_ENV_KEYS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "PYTHONSTARTUP",
    "PYTHONINSPECT",
    "PYTHONPATH",
    "DOTNET_STARTUP_HOOKS",
    "COR_ENABLE_PROFILING",
    "CORECLR_ENABLE_PROFILING",
    "NODE_OPTIONS",
];

// -----------------------------------------------------------------------------
// Registry & Discovery Errors
// -----------------------------------------------------------------------------

#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerRegistryError {
    #[error("Protocol or contract validation error: {0}")]
    Contract(#[from] ProtocolValidationError),

    #[error("Worker '{0}' is not registered in the trusted host catalog")]
    UnknownWorker(String),

    #[error("Duplicate worker registration for '{0}'")]
    DuplicateWorker(String),

    #[error("Invalid trusted root directory '{path}': {reason}")]
    InvalidTrustedRoot { path: String, reason: String },

    #[error("Path traversal ('..') or invalid syntax rejected in '{path}'")]
    PathTraversalRejected { path: String },

    #[error(
        "Path '{path}' escapes trusted containment root via symlink or junction (resolved to '{resolved}')"
    )]
    ContainmentEscape { path: String, resolved: String },

    #[error("Worker executable '{path}' is outside all configured trusted executable roots")]
    UntrustedExecutablePath { path: String },

    #[error("Worker executable not found at '{path}'")]
    ExecutableNotFound { path: String },

    #[error("Invalid worker executable '{path}': {reason}")]
    InvalidExecutable { path: String, reason: String },

    #[error("Shell or interpreter binary '{binary}' cannot be registered as a worker executable")]
    ShellExecutionForbidden { binary: String },

    #[error("Invalid worker working directory '{path}': {reason}")]
    InvalidWorkingDirectory { path: String, reason: String },

    #[error("Disallowed worker command-line argument '{arg}': {reason}")]
    DisallowedArgument { arg: String, reason: String },

    #[error("Invalid worker environment policy: {0}")]
    InvalidEnvironmentPolicy(String),

    #[error("Invalid worker resource or lifecycle policy: {0}")]
    InvalidResourcePolicy(String),

    #[error("Worker '{worker_id}' is not supported on current platform {os}/{arch}")]
    UnsupportedPlatform {
        worker_id: String,
        os: SupportedOs,
        arch: SupportedArch,
    },

    #[error("Worker '{worker_id}' runtime/application prerequisite unavailable: {reason}")]
    PrerequisiteUnavailable { worker_id: String, reason: String },
}

// -----------------------------------------------------------------------------
// 4.3 Environment Isolation Policy
// -----------------------------------------------------------------------------

/// Explicit environment isolation policy for a worker process.
///
/// Blind inheritance of the parent process environment is strictly forbidden.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentPolicy {
    /// Must always be `false`. Setting to `true` is rejected by validation.
    pub inherit_parent_env: bool,
    /// When `true`, copies only minimal OS runtime variables (`SystemRoot`/`WINDIR`/`TEMP`/`TMP` on Windows; `TMPDIR`/`LANG` on Unix).
    pub include_platform_runtime_defaults: bool,
    /// Explicit allowlist of parent environment variable names to pass through if set.
    #[serde(default)]
    pub allowlisted_parent_vars: Vec<String>,
    /// Static worker-specific configuration variables (values are redacted in debug/audit output).
    #[serde(default)]
    pub fixed_env: BTreeMap<String, String>,
}

impl Default for EnvironmentPolicy {
    fn default() -> Self {
        Self {
            inherit_parent_env: false,
            include_platform_runtime_defaults: true,
            allowlisted_parent_vars: Vec::new(),
            fixed_env: BTreeMap::new(),
        }
    }
}

impl std::fmt::Debug for EnvironmentPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted_fixed: Vec<&String> = self.fixed_env.keys().collect();
        f.debug_struct("EnvironmentPolicy")
            .field("inherit_parent_env", &self.inherit_parent_env)
            .field(
                "include_platform_runtime_defaults",
                &self.include_platform_runtime_defaults,
            )
            .field("allowlisted_parent_vars", &self.allowlisted_parent_vars)
            .field("fixed_env_keys_redacted", &redacted_fixed)
            .finish()
    }
}

impl EnvironmentPolicy {
    pub fn validate(&self) -> Result<(), WorkerRegistryError> {
        if self.inherit_parent_env {
            return Err(WorkerRegistryError::InvalidEnvironmentPolicy(
                "inherit_parent_env=true is forbidden; use explicit allowlisted_parent_vars".into(),
            ));
        }

        for key in &self.allowlisted_parent_vars {
            validate_env_key(key)?;
        }

        for (key, value) in &self.fixed_env {
            validate_env_key(key)?;
            if value.contains('\0') || value.contains('\n') || value.contains('\r') {
                return Err(WorkerRegistryError::InvalidEnvironmentPolicy(format!(
                    "environment variable '{key}' value contains forbidden control characters"
                )));
            }
        }

        Ok(())
    }

    /// Resolves the exact key-value map to pass to the spawned child after `cmd.env_clear()`.
    pub fn build_isolated_env<F>(&self, mut parent_lookup: F) -> BTreeMap<String, String>
    where
        F: FnMut(&str) -> Option<String>,
    {
        let mut env_map = BTreeMap::new();

        if self.include_platform_runtime_defaults {
            let platform_keys: &[&str] = if cfg!(windows) {
                &["SystemRoot", "WINDIR", "TEMP", "TMP", "SystemDrive"]
            } else {
                &["TMPDIR", "LANG", "LC_ALL"]
            };
            for key in platform_keys {
                if let Some(val) = parent_lookup(key) {
                    if !val.contains('\0') {
                        env_map.insert((*key).to_string(), val);
                    }
                }
            }
        }

        for key in &self.allowlisted_parent_vars {
            if let Some(val) = parent_lookup(key) {
                if !val.contains('\0') {
                    env_map.insert(key.clone(), val);
                }
            }
        }

        for (key, val) in &self.fixed_env {
            env_map.insert(key.clone(), val.clone());
        }

        env_map
    }
}

fn validate_env_key(key: &str) -> Result<(), WorkerRegistryError> {
    if key.is_empty() || key.len() > 128 {
        return Err(WorkerRegistryError::InvalidEnvironmentPolicy(
            "environment variable key must be 1..=128 characters".into(),
        ));
    }
    if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || key.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        return Err(WorkerRegistryError::InvalidEnvironmentPolicy(format!(
            "invalid environment variable name '{key}'"
        )));
    }
    let upper = key.to_ascii_uppercase();
    if FORBIDDEN_ENV_KEYS.contains(&upper.as_str()) {
        return Err(WorkerRegistryError::InvalidEnvironmentPolicy(format!(
            "environment variable '{key}' is forbidden by loader/runtime isolation policy"
        )));
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Concurrency and Restart Policies
// -----------------------------------------------------------------------------

/// Concurrency model enforced by the host supervisor for a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerConcurrencyPolicy {
    /// Strict single-flight execution (at most 1 operation in flight at any time).
    SingleFlight,
    /// Multiplexed execution with a strict upper bound on concurrent in-flight operations.
    BoundedMultiplexed { max_in_flight: usize },
}

impl WorkerConcurrencyPolicy {
    pub fn max_in_flight(self) -> usize {
        match self {
            Self::SingleFlight => 1,
            Self::BoundedMultiplexed { max_in_flight } => max_in_flight,
        }
    }

    pub fn validate(self) -> Result<(), WorkerRegistryError> {
        if let Self::BoundedMultiplexed { max_in_flight } = self {
            if max_in_flight == 0 || max_in_flight > MAX_ALLOWED_IN_FLIGHT_REQUESTS {
                return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                    "max_in_flight ({max_in_flight}) must be between 1 and {MAX_ALLOWED_IN_FLIGHT_REQUESTS}"
                )));
            }
        }
        Ok(())
    }
}

/// Crash restart policy enforced by the host runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerRestartPolicy {
    /// Do not automatically restart after a crash.
    Never,
    /// Allow up to `max_restarts` restarts with deterministic bounded backoff.
    Bounded {
        max_restarts: u32,
        initial_backoff_ms: u64,
        max_backoff_ms: u64,
    },
}

impl WorkerRestartPolicy {
    pub fn validate(self) -> Result<(), WorkerRegistryError> {
        if let Self::Bounded {
            max_restarts,
            initial_backoff_ms,
            max_backoff_ms,
        } = self
        {
            if max_restarts == 0 || max_restarts > MAX_ALLOWED_RESTART_ATTEMPTS {
                return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                    "max_restarts ({max_restarts}) must be between 1 and {MAX_ALLOWED_RESTART_ATTEMPTS}"
                )));
            }
            if initial_backoff_ms == 0
                || initial_backoff_ms > max_backoff_ms
                || max_backoff_ms > 30_000
            {
                return Err(WorkerRegistryError::InvalidResourcePolicy(
                    "invalid restart backoff bounds".into(),
                ));
            }
        }
        Ok(())
    }

    /// Computes deterministic exponential backoff in milliseconds for `attempt` (1-indexed).
    pub fn backoff_ms_for_attempt(self, attempt: u32) -> Option<u64> {
        match self {
            Self::Never => None,
            Self::Bounded {
                max_restarts,
                initial_backoff_ms,
                max_backoff_ms,
            } => {
                if attempt == 0 || attempt > max_restarts {
                    return None;
                }
                let shift = (attempt - 1).min(10);
                let scaled = initial_backoff_ms.saturating_mul(1u64 << shift);
                Some(scaled.min(max_backoff_ms))
            }
        }
    }
}

// -----------------------------------------------------------------------------
// 4.1 Trusted Registered Worker Definition
// -----------------------------------------------------------------------------

/// Trusted registration entry for a worker in `WorkerRegistry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredWorkerSpec {
    pub worker_id: String,
    pub display_name: String,
    /// Path to executable (relative to a trusted executable root, or absolute inside a trusted root).
    pub executable_path: PathBuf,
    /// Fixed command-line arguments. MCP requests can never append or override arguments.
    #[serde(default)]
    pub fixed_args: Vec<String>,
    /// Working directory (relative to workspace/working root, or absolute inside an allowed working root).
    pub working_directory: PathBuf,
    pub runtime: WorkerRuntime,
    pub target: ApplicationTarget,
    pub supported_platforms: Vec<PlatformConstraint>,
    pub allowed_capabilities: Vec<CapabilityContract>,
    pub environment_policy: EnvironmentPolicy,
    pub startup_timeout_ms: u64,
    pub graceful_shutdown_timeout_ms: u64,
    pub cancellation_grace_timeout_ms: u64,
    pub max_frame_bytes: usize,
    pub max_stderr_lines: usize,
    pub concurrency_policy: WorkerConcurrencyPolicy,
    pub restart_policy: WorkerRestartPolicy,
}

impl RegisteredWorkerSpec {
    pub fn validate(&self) -> Result<(), WorkerRegistryError> {
        validate_identifier("worker_id", &self.worker_id)?;
        if self.display_name.trim().is_empty() {
            return Err(WorkerRegistryError::InvalidResourcePolicy(
                "display_name cannot be empty".into(),
            ));
        }
        if self.supported_platforms.is_empty() {
            return Err(WorkerRegistryError::InvalidResourcePolicy(
                "supported_platforms cannot be empty".into(),
            ));
        }

        // Live AutoCAD, SAP2000, and RFEM targets are Windows-only
        if matches!(
            &self.target,
            ApplicationTarget::AutoCad { .. }
                | ApplicationTarget::Sap2000 { .. }
                | ApplicationTarget::Rfem { .. }
        ) && self
            .supported_platforms
            .iter()
            .any(|p| p.os != SupportedOs::Windows)
        {
            return Err(WorkerRegistryError::InvalidResourcePolicy(
                "Live AutoCAD, SAP2000, and RFEM targets are Windows-only".into(),
            ));
        }

        let mut seen_caps = HashSet::new();
        for cap in &self.allowed_capabilities {
            cap.validate()?;
            if !seen_caps.insert(cap.id.clone()) {
                return Err(WorkerRegistryError::Contract(
                    ProtocolValidationError::DuplicateCapability(cap.id.clone()),
                ));
            }
        }

        for arg in &self.fixed_args {
            validate_fixed_argument(arg)?;
        }

        self.environment_policy.validate()?;
        self.concurrency_policy.validate()?;
        self.restart_policy.validate()?;

        if self.startup_timeout_ms == 0 || self.startup_timeout_ms > MAX_LIFECYCLE_TIMEOUT_MS {
            return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                "startup_timeout_ms ({}) must be in 1..={MAX_LIFECYCLE_TIMEOUT_MS}",
                self.startup_timeout_ms
            )));
        }
        if self.graceful_shutdown_timeout_ms == 0
            || self.graceful_shutdown_timeout_ms > MAX_LIFECYCLE_TIMEOUT_MS
        {
            return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                "graceful_shutdown_timeout_ms ({}) must be in 1..={MAX_LIFECYCLE_TIMEOUT_MS}",
                self.graceful_shutdown_timeout_ms
            )));
        }
        if self.cancellation_grace_timeout_ms == 0
            || self.cancellation_grace_timeout_ms > MAX_LIFECYCLE_TIMEOUT_MS
        {
            return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                "cancellation_grace_timeout_ms ({}) must be in 1..={MAX_LIFECYCLE_TIMEOUT_MS}",
                self.cancellation_grace_timeout_ms
            )));
        }
        if self.max_frame_bytes == 0 || self.max_frame_bytes > MAX_ALLOWED_IPC_FRAME_BYTES {
            return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                "max_frame_bytes ({}) must be in 1..={MAX_ALLOWED_IPC_FRAME_BYTES}",
                self.max_frame_bytes
            )));
        }
        if self.max_stderr_lines == 0 || self.max_stderr_lines > MAX_ALLOWED_STDERR_LINES {
            return Err(WorkerRegistryError::InvalidResourcePolicy(format!(
                "max_stderr_lines ({}) must be in 1..={MAX_ALLOWED_STDERR_LINES}",
                self.max_stderr_lines
            )));
        }

        reject_parent_traversal(&self.executable_path)?;
        reject_parent_traversal(&self.working_directory)?;

        Ok(())
    }
}

fn validate_fixed_argument(arg: &str) -> Result<(), WorkerRegistryError> {
    if arg.is_empty() {
        return Err(WorkerRegistryError::DisallowedArgument {
            arg: arg.to_string(),
            reason: "argument cannot be empty".into(),
        });
    }
    if arg.contains('\0') || arg.contains('\n') || arg.contains('\r') {
        return Err(WorkerRegistryError::DisallowedArgument {
            arg: arg.to_string(),
            reason: "argument contains forbidden control characters (NUL/CR/LF)".into(),
        });
    }
    let lower = arg.trim().to_ascii_lowercase();
    if FORBIDDEN_ARGUMENT_TOKENS.contains(&lower.as_str())
        || lower.starts_with("exec(")
        || lower.starts_with("eval(")
    {
        return Err(WorkerRegistryError::DisallowedArgument {
            arg: arg.to_string(),
            reason: "inline shell or script evaluation flags are forbidden".into(),
        });
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// 4.2 Secure Executable Resolution & Discovery
// -----------------------------------------------------------------------------

/// Pluggable prerequisite checker for host runtime/application availability.
pub trait RuntimePrerequisiteChecker: Send + Sync {
    fn check_prerequisites(
        &self,
        spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String>;
}

/// Default prerequisite checker allowing standalone binaries and verifying platform constraints.
#[derive(Debug, Default, Clone)]
pub struct DefaultPrerequisiteChecker;

impl RuntimePrerequisiteChecker for DefaultPrerequisiteChecker {
    fn check_prerequisites(
        &self,
        spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String> {
        if !spec.supported_platforms.contains(&platform) {
            return Err(format!(
                "platform {}/{} not in supported_platforms",
                platform.os, platform.arch
            ));
        }
        Ok(())
    }
}

/// Validated, canonicalized launch specification produced only by `WorkerRegistry::resolve_launch_spec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorkerLaunchSpec {
    pub worker_id: String,
    pub canonical_executable: PathBuf,
    pub fixed_args: Vec<String>,
    pub canonical_working_dir: PathBuf,
    pub isolated_env: BTreeMap<String, String>,
    pub startup_timeout_ms: u64,
    pub graceful_shutdown_timeout_ms: u64,
    pub cancellation_grace_timeout_ms: u64,
    pub max_frame_bytes: usize,
    pub max_stderr_lines: usize,
    pub spec: RegisteredWorkerSpec,
}

/// Structured discovery report for a registered worker without spawning it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerAvailabilityReport {
    pub worker_id: String,
    pub display_name: String,
    pub runtime: WorkerRuntime,
    pub target: ApplicationTarget,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_executable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailability_reason: Option<String>,
}

/// Host-side catalog of trusted workers and canonical installation/working roots.
pub struct WorkerRegistry {
    trusted_executable_roots: Vec<PathBuf>,
    allowed_working_roots: Vec<PathBuf>,
    configured_executable_roots: Vec<PathBuf>,
    configured_working_roots: Vec<PathBuf>,
    workers: BTreeMap<String, RegisteredWorkerSpec>,
    host_platform: PlatformConstraint,
    prerequisite_checker: Box<dyn RuntimePrerequisiteChecker>,
    audit_log: WorkerAuditLog,
}

impl WorkerRegistry {
    /// Creates a new `WorkerRegistry` with canonicalized trusted executable roots and working directory roots.
    pub fn new(
        trusted_executable_roots: Vec<PathBuf>,
        allowed_working_roots: Vec<PathBuf>,
        audit_log: WorkerAuditLog,
    ) -> Result<Self, WorkerRegistryError> {
        let host_platform = PlatformConstraint::current_host().unwrap_or(PlatformConstraint::new(
            SupportedOs::Linux,
            SupportedArch::X86_64,
        ));
        Self::with_platform_and_checker(
            trusted_executable_roots,
            allowed_working_roots,
            host_platform,
            Box::new(DefaultPrerequisiteChecker),
            audit_log,
        )
    }

    pub fn with_platform_and_checker(
        trusted_executable_roots: Vec<PathBuf>,
        allowed_working_roots: Vec<PathBuf>,
        host_platform: PlatformConstraint,
        prerequisite_checker: Box<dyn RuntimePrerequisiteChecker>,
        audit_log: WorkerAuditLog,
    ) -> Result<Self, WorkerRegistryError> {
        if trusted_executable_roots.is_empty() {
            return Err(WorkerRegistryError::InvalidTrustedRoot {
                path: "<empty>".into(),
                reason: "at least one trusted executable root is required".into(),
            });
        }
        if allowed_working_roots.is_empty() {
            return Err(WorkerRegistryError::InvalidTrustedRoot {
                path: "<empty>".into(),
                reason: "at least one allowed working directory root is required".into(),
            });
        }

        let configured_executable_roots = trusted_executable_roots.clone();
        let configured_working_roots = allowed_working_roots.clone();

        let mut canonical_exe_roots = Vec::with_capacity(trusted_executable_roots.len());
        for root in trusted_executable_roots {
            let canon =
                root.canonicalize()
                    .map_err(|e| WorkerRegistryError::InvalidTrustedRoot {
                        path: root.display().to_string(),
                        reason: e.to_string(),
                    })?;
            if !canon.is_dir() {
                return Err(WorkerRegistryError::InvalidTrustedRoot {
                    path: canon.display().to_string(),
                    reason: "trusted executable root is not a directory".into(),
                });
            }
            canonical_exe_roots.push(canon);
        }

        let mut canonical_work_roots = Vec::with_capacity(allowed_working_roots.len());
        for root in allowed_working_roots {
            let canon =
                root.canonicalize()
                    .map_err(|e| WorkerRegistryError::InvalidTrustedRoot {
                        path: root.display().to_string(),
                        reason: e.to_string(),
                    })?;
            if !canon.is_dir() {
                return Err(WorkerRegistryError::InvalidTrustedRoot {
                    path: canon.display().to_string(),
                    reason: "allowed working directory root is not a directory".into(),
                });
            }
            canonical_work_roots.push(canon);
        }

        Ok(Self {
            trusted_executable_roots: canonical_exe_roots,
            allowed_working_roots: canonical_work_roots,
            configured_executable_roots,
            configured_working_roots,
            workers: BTreeMap::new(),
            host_platform,
            prerequisite_checker,
            audit_log,
        })
    }

    pub fn host_platform(&self) -> PlatformConstraint {
        self.host_platform
    }

    pub fn audit_log(&self) -> &WorkerAuditLog {
        &self.audit_log
    }

    /// Registers a validated worker specification in the trusted catalog.
    pub fn register(&mut self, spec: RegisteredWorkerSpec) -> Result<(), WorkerRegistryError> {
        spec.validate()?;
        if self.workers.contains_key(&spec.worker_id) {
            return Err(WorkerRegistryError::DuplicateWorker(spec.worker_id));
        }
        self.workers.insert(spec.worker_id.clone(), spec);
        Ok(())
    }

    pub fn get(&self, worker_id: &str) -> Option<&RegisteredWorkerSpec> {
        self.workers.get(worker_id)
    }

    pub fn list_worker_ids(&self) -> Vec<String> {
        self.workers.keys().cloned().collect()
    }

    /// Inspects availability of a registered worker without spawning it.
    pub fn inspect_availability(
        &self,
        worker_id: &str,
    ) -> Result<WorkerAvailabilityReport, WorkerRegistryError> {
        let spec = self
            .workers
            .get(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;

        match self.resolve_launch_spec(worker_id) {
            Ok(resolved) => Ok(WorkerAvailabilityReport {
                worker_id: spec.worker_id.clone(),
                display_name: spec.display_name.clone(),
                runtime: spec.runtime,
                target: spec.target.clone(),
                available: true,
                canonical_executable: Some(resolved.canonical_executable.display().to_string()),
                unavailability_reason: None,
            }),
            Err(err) => Ok(WorkerAvailabilityReport {
                worker_id: spec.worker_id.clone(),
                display_name: spec.display_name.clone(),
                runtime: spec.runtime,
                target: spec.target.clone(),
                available: false,
                canonical_executable: None,
                unavailability_reason: Some(err.to_string()),
            }),
        }
    }

    /// Resolves and validates the launch specification for a registered worker.
    ///
    /// Enforces:
    /// 1. Worker exists in the trusted registry.
    /// 2. Current host OS/architecture is supported by the worker.
    /// 3. Runtime/application prerequisites pass.
    /// 4. Executable path contains no `..` traversal, exists, is a regular executable file,
    ///    is not a shell or batch script, and its canonical target resides within a configured
    ///    `trusted_executable_root` (preventing symlink/junction escapes).
    /// 5. Working directory contains no `..` traversal, exists, is a directory, and its canonical
    ///    target resides within an `allowed_working_root`.
    /// 6. Environment variables are constructed strictly from the explicit `EnvironmentPolicy`.
    pub fn resolve_launch_spec(
        &self,
        worker_id: &str,
    ) -> Result<ResolvedWorkerLaunchSpec, WorkerRegistryError> {
        let spec = self
            .workers
            .get(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;

        let result = self.resolve_launch_spec_inner(spec);

        let mut audit = WorkerAuditEvent::new(WorkerAuditEventKind::WorkerDiscovery, worker_id);
        match &result {
            Ok(_) => {
                audit.detail = Some("Worker launch specification verified".into());
            }
            Err(err) => {
                audit.error_code = Some("ERR_WORKER_DISCOVERY_FAILED".into());
                audit.detail = Some(err.to_string());
            }
        }
        self.audit_log.record(audit);

        result
    }

    fn resolve_launch_spec_inner(
        &self,
        spec: &RegisteredWorkerSpec,
    ) -> Result<ResolvedWorkerLaunchSpec, WorkerRegistryError> {
        if !spec.supported_platforms.contains(&self.host_platform) {
            return Err(WorkerRegistryError::UnsupportedPlatform {
                worker_id: spec.worker_id.clone(),
                os: self.host_platform.os,
                arch: self.host_platform.arch,
            });
        }

        self.prerequisite_checker
            .check_prerequisites(spec, self.host_platform)
            .map_err(|reason| WorkerRegistryError::PrerequisiteUnavailable {
                worker_id: spec.worker_id.clone(),
                reason,
            })?;

        let canonical_exe = self.resolve_trusted_executable(&spec.executable_path)?;
        let canonical_working_dir = self.resolve_trusted_working_dir(&spec.working_directory)?;

        let isolated_env = spec
            .environment_policy
            .build_isolated_env(|key| std::env::var(key).ok());

        Ok(ResolvedWorkerLaunchSpec {
            worker_id: spec.worker_id.clone(),
            canonical_executable: canonical_exe,
            fixed_args: spec.fixed_args.clone(),
            canonical_working_dir,
            isolated_env,
            startup_timeout_ms: spec.startup_timeout_ms,
            graceful_shutdown_timeout_ms: spec.graceful_shutdown_timeout_ms,
            cancellation_grace_timeout_ms: spec.cancellation_grace_timeout_ms,
            max_frame_bytes: spec.max_frame_bytes,
            max_stderr_lines: spec.max_stderr_lines,
            spec: spec.clone(),
        })
    }

    fn resolve_trusted_executable(&self, raw_path: &Path) -> Result<PathBuf, WorkerRegistryError> {
        reject_parent_traversal(raw_path)?;

        // Check shell basename before touching disk
        if let Some(name) = raw_path.file_name().and_then(|s| s.to_str()) {
            let lower = name.to_ascii_lowercase();
            if FORBIDDEN_SHELL_EXECUTABLES.contains(&lower.as_str()) {
                return Err(WorkerRegistryError::ShellExecutionForbidden {
                    binary: name.to_string(),
                });
            }
        }

        let (candidate, matched_lexical_root) = if raw_path.is_absolute() {
            // Check if the path lexically or via canonical ancestor belongs to a trusted root
            let lexical_match = self
                .find_matching_root_for_absolute(
                    raw_path,
                    &self.trusted_executable_roots,
                    &self.configured_executable_roots,
                )
                .ok_or_else(|| WorkerRegistryError::UntrustedExecutablePath {
                    path: raw_path.display().to_string(),
                })?;
            (raw_path.to_path_buf(), lexical_match)
        } else {
            // Relative path: search across configured trusted_executable_roots
            let mut found = None;
            for root in &self.trusted_executable_roots {
                let joined = root.join(raw_path);
                if joined.exists() || self.trusted_executable_roots.len() == 1 {
                    found = Some((joined, root.clone()));
                    if found.as_ref().is_some_and(|(p, _)| p.exists()) {
                        break;
                    }
                }
            }
            found.ok_or_else(|| WorkerRegistryError::ExecutableNotFound {
                path: raw_path.display().to_string(),
            })?
        };

        // Check nearest existing ancestor containment first (catches dangling symlinks/junctions to outside)
        check_ancestor_containment(&candidate, &matched_lexical_root, raw_path, true)?;

        if !candidate.exists() {
            return Err(WorkerRegistryError::ExecutableNotFound {
                path: raw_path.display().to_string(),
            });
        }

        let canonical =
            candidate
                .canonicalize()
                .map_err(|e| WorkerRegistryError::InvalidExecutable {
                    path: raw_path.display().to_string(),
                    reason: format!("canonicalization failed: {e}"),
                })?;

        // Verify canonical path remains inside at least one trusted executable root
        if !self
            .trusted_executable_roots
            .iter()
            .any(|root| canonical.starts_with(root))
        {
            return Err(WorkerRegistryError::ContainmentEscape {
                path: raw_path.display().to_string(),
                resolved: canonical.display().to_string(),
            });
        }

        if !canonical.is_file() {
            return Err(WorkerRegistryError::InvalidExecutable {
                path: canonical.display().to_string(),
                reason: "target is not a regular file".into(),
            });
        }

        // Re-check canonical filename against forbidden shells
        if let Some(name) = canonical.file_name().and_then(|s| s.to_str()) {
            let lower = name.to_ascii_lowercase();
            if FORBIDDEN_SHELL_EXECUTABLES.contains(&lower.as_str()) {
                return Err(WorkerRegistryError::ShellExecutionForbidden {
                    binary: name.to_string(),
                });
            }
        }

        validate_platform_executable_file(&canonical)?;

        Ok(canonical)
    }

    fn resolve_trusted_working_dir(&self, raw_dir: &Path) -> Result<PathBuf, WorkerRegistryError> {
        reject_parent_traversal(raw_dir)?;

        let (candidate, matched_root) = if raw_dir.is_absolute() {
            let root = self
                .find_matching_root_for_absolute(
                    raw_dir,
                    &self.allowed_working_roots,
                    &self.configured_working_roots,
                )
                .ok_or_else(|| WorkerRegistryError::InvalidWorkingDirectory {
                    path: raw_dir.display().to_string(),
                    reason: "working directory is outside all configured allowed working directory roots".into(),
                })?;
            (raw_dir.to_path_buf(), root)
        } else {
            let root = self.allowed_working_roots[0].clone();
            (root.join(raw_dir), root)
        };

        check_ancestor_containment(&candidate, &matched_root, raw_dir, false)?;

        if !candidate.exists() {
            return Err(WorkerRegistryError::InvalidWorkingDirectory {
                path: raw_dir.display().to_string(),
                reason: "working directory does not exist".into(),
            });
        }

        let canonical =
            candidate
                .canonicalize()
                .map_err(|e| WorkerRegistryError::InvalidWorkingDirectory {
                    path: raw_dir.display().to_string(),
                    reason: format!("canonicalization failed: {e}"),
                })?;

        if !self
            .allowed_working_roots
            .iter()
            .any(|root| canonical.starts_with(root))
        {
            return Err(WorkerRegistryError::ContainmentEscape {
                path: raw_dir.display().to_string(),
                resolved: canonical.display().to_string(),
            });
        }

        if !canonical.is_dir() {
            return Err(WorkerRegistryError::InvalidWorkingDirectory {
                path: canonical.display().to_string(),
                reason: "target is not a directory".into(),
            });
        }

        Ok(canonical)
    }

    fn find_matching_root_for_absolute(
        &self,
        abs_path: &Path,
        canonical_roots: &[PathBuf],
        configured_roots: &[PathBuf],
    ) -> Option<PathBuf> {
        // 1. Direct lexical prefix match against canonical roots, stripped verbatim roots, and configured roots
        for (i, root) in canonical_roots.iter().enumerate() {
            if abs_path.starts_with(root) {
                return Some(root.clone());
            }
            if let Some(stripped_root) = strip_windows_verbatim_prefix(root) {
                if abs_path.starts_with(&stripped_root) {
                    return Some(root.clone());
                }
            }
            if let Some(cfg_root) = configured_roots.get(i) {
                if abs_path.starts_with(cfg_root) {
                    return Some(root.clone());
                }
            }
        }

        // 2. Canonical prefix match: resolve nearest existing ancestor
        let mut ancestor = abs_path;
        while !ancestor.exists() {
            ancestor = ancestor.parent()?;
        }

        if let Ok(canonical_ancestor) = ancestor.canonicalize() {
            for root in canonical_roots {
                if canonical_ancestor.starts_with(root) {
                    return Some(root.clone());
                }
                if let Some(stripped_root) = strip_windows_verbatim_prefix(root) {
                    if canonical_ancestor.starts_with(&stripped_root) {
                        return Some(root.clone());
                    }
                }
            }
        }

        None
    }
}

fn strip_windows_verbatim_prefix(path: &Path) -> Option<PathBuf> {
    let s = path.to_str()?;
    s.strip_prefix(r"\\?\").map(PathBuf::from)
}

fn reject_parent_traversal(path: &Path) -> Result<(), WorkerRegistryError> {
    let raw = path.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(WorkerRegistryError::PathTraversalRejected {
            path: raw.to_string(),
        });
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(WorkerRegistryError::PathTraversalRejected {
                path: raw.to_string(),
            });
        }
    }
    Ok(())
}

fn check_ancestor_containment(
    candidate: &Path,
    canonical_root: &Path,
    display_path: &Path,
    is_executable: bool,
) -> Result<(), WorkerRegistryError> {
    let mut ancestor = candidate;
    while !ancestor.exists() {
        ancestor = ancestor.parent().ok_or_else(|| {
            if is_executable {
                WorkerRegistryError::UntrustedExecutablePath {
                    path: display_path.display().to_string(),
                }
            } else {
                WorkerRegistryError::InvalidWorkingDirectory {
                    path: display_path.display().to_string(),
                    reason: "working directory does not exist and has no existing ancestor".into(),
                }
            }
        })?;
    }
    let canonical_ancestor = ancestor.canonicalize().map_err(|e| {
        if is_executable {
            WorkerRegistryError::UntrustedExecutablePath {
                path: display_path.display().to_string(),
            }
        } else {
            WorkerRegistryError::InvalidWorkingDirectory {
                path: display_path.display().to_string(),
                reason: format!("canonicalization of ancestor failed: {e}"),
            }
        }
    })?;
    if !canonical_ancestor.starts_with(canonical_root) {
        return Err(WorkerRegistryError::ContainmentEscape {
            path: display_path.display().to_string(),
            resolved: canonical_ancestor.display().to_string(),
        });
    }
    Ok(())
}

#[cfg(windows)]
fn validate_platform_executable_file(canonical_path: &Path) -> Result<(), WorkerRegistryError> {
    let ext = canonical_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if FORBIDDEN_WINDOWS_EXTENSIONS.contains(&ext.as_str()) {
        return Err(WorkerRegistryError::InvalidExecutable {
            path: canonical_path.display().to_string(),
            reason: format!("script/batch extension '.{ext}' is forbidden for worker executables"),
        });
    }
    if ext != "exe" && ext != "com" {
        return Err(WorkerRegistryError::InvalidExecutable {
            path: canonical_path.display().to_string(),
            reason: "Windows worker executable must have a .exe or .com extension".into(),
        });
    }
    Ok(())
}

#[cfg(unix)]
fn validate_platform_executable_file(canonical_path: &Path) -> Result<(), WorkerRegistryError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata =
        std::fs::metadata(canonical_path).map_err(|e| WorkerRegistryError::InvalidExecutable {
            path: canonical_path.display().to_string(),
            reason: e.to_string(),
        })?;
    if metadata.permissions().mode() & 0o111 == 0 {
        return Err(WorkerRegistryError::InvalidExecutable {
            path: canonical_path.display().to_string(),
            reason: "file does not have Unix executable permission bits (0o111)".into(),
        });
    }
    Ok(())
}

#[cfg(not(any(windows, unix)))]
fn validate_platform_executable_file(_canonical_path: &Path) -> Result<(), WorkerRegistryError> {
    Ok(())
}

/// Helper constructor for a default `RegisteredWorkerSpec` with safe resource bounds.
pub fn default_registered_worker_spec(
    worker_id: impl Into<String>,
    display_name: impl Into<String>,
    executable_path: PathBuf,
    working_directory: PathBuf,
    runtime: WorkerRuntime,
    target: ApplicationTarget,
    allowed_capabilities: Vec<CapabilityContract>,
) -> RegisteredWorkerSpec {
    RegisteredWorkerSpec {
        worker_id: worker_id.into(),
        display_name: display_name.into(),
        executable_path,
        fixed_args: Vec::new(),
        working_directory,
        runtime,
        target,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        allowed_capabilities,
        environment_policy: EnvironmentPolicy::default(),
        startup_timeout_ms: DEFAULT_STARTUP_TIMEOUT_MS,
        graceful_shutdown_timeout_ms: DEFAULT_SHUTDOWN_TIMEOUT_MS,
        cancellation_grace_timeout_ms: DEFAULT_CANCELLATION_GRACE_MS,
        max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        max_stderr_lines: DEFAULT_MAX_STDERR_LINES,
        concurrency_policy: WorkerConcurrencyPolicy::SingleFlight,
        restart_policy: WorkerRestartPolicy::Never,
    }
}
