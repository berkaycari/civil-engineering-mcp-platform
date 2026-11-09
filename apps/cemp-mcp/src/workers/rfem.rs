//! RFEM 6 Python worker registration, capability contracts, and lifecycle specifications (M6.1).

use crate::workers::registry::{
    EnvironmentPolicy, RegisteredWorkerSpec, RuntimePrerequisiteChecker, WorkerConcurrencyPolicy,
    WorkerRegistry, WorkerRegistryError, WorkerRestartPolicy, DEFAULT_CANCELLATION_GRACE_MS,
    DEFAULT_MAX_STDERR_LINES, DEFAULT_SHUTDOWN_TIMEOUT_MS, DEFAULT_STARTUP_TIMEOUT_MS,
};
use cemp_adapter_api::{
    ApplicationTarget, CapabilityContract, IdempotencyClassification, PermissionScope,
    PlatformConstraint, RetryClassification, SupportedArch, SupportedOs, WorkerRuntime,
    DEFAULT_MAX_IPC_FRAME_BYTES,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Worker identifier for CEMP RFEM 6 Python worker.
pub const RFEM_WORKER_ID: &str = "cemp-rfem";

/// M6.1 capability: check RFEM 6 local installation, process running state, gRPC port, and API key.
pub const CAP_RFEM_HEALTH: &str = "rfem.health";

/// M6.1 capability: call official Dlubal Service method `get_application_info()` (0 Core quota cost).
pub const CAP_RFEM_APPLICATION_INFO: &str = "rfem.application_info";

/// M6.2 capability: inspect active RFEM 6 structural model and map into CEMP structural domain.
pub const CAP_RFEM_MODEL_INSPECT: &str = "rfem.model.inspect";

/// Standard installation paths for RFEM 6 on Windows.
pub const DEFAULT_RFEM_6_16_PYTHON_EXE: &str = r"D:\Dlubal\RFEM 6.16\bin\python.exe";
pub const DEFAULT_PROGRAMFILES_RFEM_PYTHON_EXE: &str =
    r"C:\Program Files\Dlubal\RFEM 6.16\bin\python.exe";

// -----------------------------------------------------------------------------
// Typed DTOs for M6.1 Operations
// -----------------------------------------------------------------------------

/// Parameters for `cemp_rfem_health`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemHealthParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Structured health and diagnostic report returned by `cemp_rfem_health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemHealthReport {
    /// Overall readiness status ("READY", "PROCESS_NOT_RUNNING", "GRPC_PORT_UNREACHABLE", "API_KEY_MISSING", "NOT_INSTALLED").
    pub status: String,
    /// Whether RFEM 6 executable was found on system.
    pub installed: bool,
    /// Resolved path to RFEM 6 executable, if found.
    pub rfem_executable: Option<String>,
    /// Whether the RFEM6.exe process is currently active.
    pub process_running: bool,
    /// Whether TCP socket connection to gRPC port succeeded.
    pub grpc_port_reachable: bool,
    /// Target gRPC endpoint host:port.
    pub grpc_endpoint: String,
    /// Whether an API key is configured (never reveals the key value).
    pub api_key_configured: bool,
    /// Source of configured API key ("ENVIRONMENT", "CONFIG_FILE", "NONE").
    pub key_source: String,
    /// Human-readable diagnostic details and remediation guidance.
    pub details: String,
}

/// Parameters for `cemp_rfem_application_info`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemApplicationInfoParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Application metadata returned by `cemp_rfem_application_info` via Dlubal Service method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemApplicationInfoReport {
    /// Name of the Dlubal application (e.g. "RFEM 6").
    pub name: String,
    /// Application type code.
    #[serde(rename = "type")]
    pub app_type: String,
    /// Marketing or major version string (e.g. "6.16").
    pub version: String,
    /// Complete build version string (e.g. "6.16.0006.370").
    pub full_version: String,
    /// Whether this RFEM process is running as a headless/server instance.
    pub is_server_instance: bool,
    /// Active UI/API language name (e.g. "English").
    pub language_name: String,
    /// Active UI/API language identifier.
    pub language_id: i32,
    /// Available licensed product options and add-ons.
    #[serde(default)]
    pub options: Vec<String>,
}

/// Parameters for `cemp_rfem_inspect_model`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemInspectModelParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Report returned by `cemp_rfem_inspect_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemInspectModelReport {
    /// Complete structural model normalized to CEMP domain representation.
    pub model: cemp_structural::StructuralModel,
    /// High-level entity counts and bounding box summary.
    pub summary: cemp_structural::StructuralModelSummary,
    /// Whether internal reference and geometric consistency checks passed.
    pub validation_passed: bool,
    /// Diagnostics if validation failed or produced warnings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
}

// -----------------------------------------------------------------------------
// Prerequisite Checker & Environment Policy
// -----------------------------------------------------------------------------

/// Prerequisite checker for RFEM Python worker.
#[derive(Debug, Clone, Default)]
pub struct RfemPrerequisiteChecker {
    pub required_python_path: Option<PathBuf>,
}

impl RuntimePrerequisiteChecker for RfemPrerequisiteChecker {
    fn check_prerequisites(
        &self,
        _spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String> {
        if platform.os != SupportedOs::Windows {
            return Err("RFEM 6 worker is only supported on Windows host platforms.".into());
        }
        if let Some(path) = &self.required_python_path {
            if !path.is_file() {
                return Err(format!(
                    "Configured Python interpreter not found: {}",
                    path.display()
                ));
            }
        }
        Ok(())
    }
}

/// Validates that host and port specify a safe local loopback endpoint.
///
/// Restricts connections strictly to local loopback (127.0.0.1, ::1, localhost).
/// Rejects remote, external, unresolvable, or malformed addresses and invalid ports.
pub fn validate_rfem_endpoint(
    host: Option<&str>,
    port: Option<u16>,
) -> Result<(String, u16), String> {
    let port_num = port.unwrap_or(9000);
    if port_num == 0 {
        return Err("Invalid gRPC port 0. Port must be between 1 and 65535.".to_string());
    }

    let host_str = host.unwrap_or("127.0.0.1").trim();
    if host_str.is_empty() {
        return Err("Target host cannot be empty.".to_string());
    }
    if host_str.contains('@')
        || host_str.contains('/')
        || host_str.contains('\\')
        || host_str.contains(' ')
    {
        return Err("Malformed host: contains invalid characters.".to_string());
    }

    let unbracketed = if host_str.starts_with('[') && host_str.ends_with(']') {
        &host_str[1..host_str.len() - 1]
    } else {
        host_str
    };

    if let Ok(ip) = unbracketed.parse::<std::net::IpAddr>() {
        if ip.is_loopback() {
            return Ok((host_str.to_string(), port_num));
        } else {
            return Err(format!(
                "Access to non-loopback host '{ip}' is blocked. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
            ));
        }
    }

    if unbracketed.eq_ignore_ascii_case("localhost") {
        return Ok((host_str.to_string(), port_num));
    }

    Err(format!(
        "Host '{unbracketed}' is not a permitted loopback address. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
    ))
}

/// Builds the default isolated `EnvironmentPolicy` for the RFEM Python worker.
pub fn default_rfem_environment_policy() -> EnvironmentPolicy {
    EnvironmentPolicy {
        inherit_parent_env: false,
        include_platform_runtime_defaults: true,
        allowlisted_parent_vars: vec![
            "LOCALAPPDATA".to_string(),
            "APPDATA".to_string(),
            "USERPROFILE".to_string(),
            "ProgramFiles".to_string(),
            "CommonProgramFiles".to_string(),
            "PATH".to_string(),
            "DLUBAL_API_KEY".to_string(),
            "CEMP_RFEM_CONFIG_PATH".to_string(),
            "CEMP_RFEM_EXE".to_string(),
            "CEMP_RFEM_DIR".to_string(),
            "CEMP_TEST_MOCK_APPLICATION_INFO".to_string(),
            "CEMP_TEST_MOCK_MODEL_INSPECT".to_string(),
            "CEMP_TEST_MOCK_PROCESS_RUNNING".to_string(),
            "CEMP_TEST_MOCK_PORT_REACHABLE".to_string(),
        ],
        fixed_env: BTreeMap::new(),
    }
}

/// Returns the capability contracts advertised and allowed for the RFEM worker.
pub fn rfem_capabilities() -> Vec<CapabilityContract> {
    vec![
        CapabilityContract {
            id: CAP_RFEM_HEALTH.to_string(),
            description: "Inspect local RFEM 6 installation, process state, gRPC port reachability, and API key presence.".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.health.in.v1".into(),
            output_schema_id: "cemp.rfem.health.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_APPLICATION_INFO.to_string(),
            description: "Query RFEM 6 application information via Dlubal gRPC Service method get_application_info() (0 Core quota cost).".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.application_info.in.v1".into(),
            output_schema_id: "cemp.rfem.application_info.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_MODEL_INSPECT.to_string(),
            description: "Inspect active RFEM 6 structural model: metadata, nodes, lines, members, materials, cross-sections, supports, hinges, and load cases.".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.model.inspect.in.v1".into(),
            output_schema_id: "cemp.rfem.model.inspect.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
    ]
}

/// Backward compatibility alias for M6.1.
pub fn rfem_m6_1_capabilities() -> Vec<CapabilityContract> {
    rfem_capabilities()
}

/// Helper to locate the compatible Python interpreter for RFEM 6.
pub fn locate_rfem_python_exe() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_PYTHON_EXE") {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }

    let candidates = [
        PathBuf::from(DEFAULT_RFEM_6_16_PYTHON_EXE),
        PathBuf::from(DEFAULT_PROGRAMFILES_RFEM_PYTHON_EXE),
        PathBuf::from(r"C:\Program Files\Dlubal\RFEM 6\bin\python.exe"),
    ];

    for cand in candidates {
        if cand.is_file() {
            return Some(cand);
        }
    }

    // Fallback: check if python / python3 is on PATH
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in &["python.exe", "python3.exe", "python3", "python"] {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    None
}

/// Helper to locate the `cemp_rfem_worker.py` script.
pub fn locate_rfem_worker_script() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_WORKER_SCRIPT") {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo_root) = manifest_dir.parent().and_then(|p| p.parent()) {
        let cand = repo_root.join("workers/rfem-python/cemp_rfem_worker.py");
        if cand.is_file() {
            return Some(cand);
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let cand = cwd.join("workers/rfem-python/cemp_rfem_worker.py");
        if cand.is_file() {
            return Some(cand);
        }
    }

    None
}

/// Builds a validated `RegisteredWorkerSpec` for the RFEM Python worker.
pub fn build_rfem_worker_spec(
    python_exe: impl Into<PathBuf>,
    worker_script: impl Into<PathBuf>,
    working_directory: impl Into<PathBuf>,
) -> RegisteredWorkerSpec {
    let script_path = worker_script.into();
    RegisteredWorkerSpec {
        worker_id: RFEM_WORKER_ID.to_string(),
        display_name: "CEMP RFEM 6 Python Worker".to_string(),
        executable_path: python_exe.into(),
        fixed_args: vec!["-u".to_string(), script_path.to_string_lossy().to_string()],
        working_directory: working_directory.into(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Rfem {
            version_hint: Some("6.16".into()),
        },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        allowed_capabilities: rfem_capabilities(),
        environment_policy: default_rfem_environment_policy(),
        startup_timeout_ms: DEFAULT_STARTUP_TIMEOUT_MS,
        graceful_shutdown_timeout_ms: DEFAULT_SHUTDOWN_TIMEOUT_MS,
        cancellation_grace_timeout_ms: DEFAULT_CANCELLATION_GRACE_MS,
        max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        max_stderr_lines: DEFAULT_MAX_STDERR_LINES,
        concurrency_policy: WorkerConcurrencyPolicy::SingleFlight,
        restart_policy: WorkerRestartPolicy::Bounded {
            max_restarts: 3,
            initial_backoff_ms: 100,
            max_backoff_ms: 2_000,
        },
    }
}

/// Registers the `cemp-rfem` worker specification into the given `WorkerRegistry`.
pub fn register_rfem_worker(
    registry: &mut WorkerRegistry,
    python_exe: impl AsRef<Path>,
    worker_script: impl AsRef<Path>,
    working_directory: impl AsRef<Path>,
) -> Result<(), WorkerRegistryError> {
    let spec = build_rfem_worker_spec(
        python_exe.as_ref().to_path_buf(),
        worker_script.as_ref().to_path_buf(),
        working_directory.as_ref().to_path_buf(),
    );
    registry.register(spec)
}
