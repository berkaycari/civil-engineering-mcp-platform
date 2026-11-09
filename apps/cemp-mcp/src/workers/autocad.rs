//! AutoCAD worker registration, prerequisite checks, and typed M5.2 bridge contracts.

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
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Registered worker identifier for the CEMP AutoCAD .NET worker shim.
pub const AUTOCAD_WORKER_ID: &str = "cemp-autocad";

/// M5.2 capability: list running AutoCAD instances with the CEMP plugin loaded.
pub const CAP_AUTOCAD_INSTANCE_LIST: &str = "autocad.instance.list";

/// M5.2 capability: list open documents and drawing state in a running AutoCAD instance.
pub const CAP_AUTOCAD_DOCUMENT_LIST: &str = "autocad.document.list";

/// Environment variable overriding the per-user AutoCAD instance discovery directory.
pub const AUTOCAD_INSTANCE_DIR_ENV: &str = "CEMP_AUTOCAD_INSTANCE_DIR";

/// Default install location detected on the reference workstation for AutoCAD 2027.
pub const DEFAULT_AUTOCAD_2027_INSTALL_DIR: &str = r"D:\Autocad\AutoCAD 2027";

// -----------------------------------------------------------------------------
// Typed M5.2 Instance & Document Discovery DTOs
// -----------------------------------------------------------------------------

/// Per-instance discovery record written by the in-process AutoCAD plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCadInstanceRecord {
    pub schema_version: String,
    pub instance_id: String,
    pub pid: u32,
    pub process_start_time_utc_filetime: i64,
    pub process_start_time_utc: String,
    pub executable_path: String,
    pub product_name: String,
    pub product_series: String,
    pub product_version: String,
    pub hosted_runtime: String,
    pub plugin_version: String,
    pub bridge_protocol_version: String,
    pub pipe_name: String,
    pub handshake_nonce_hex: String,
}

/// Summary of a discovered AutoCAD instance returned by `autocad.instance.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveredInstanceSummary {
    pub instance_id: String,
    pub pid: u32,
    pub process_start_time_utc: String,
    pub executable_path: String,
    pub product_name: String,
    pub product_series: String,
    pub product_version: String,
    pub hosted_runtime: String,
    pub plugin_version: String,
    pub bridge_reachable: bool,
}

/// Diagnostic entry for a stale, malformed, or unsupported instance record file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedInstanceDiagnostic {
    pub record_file: String,
    pub reason_code: String,
    pub message: String,
}

/// Request payload for `autocad.instance.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceListRequest {
    #[serde(default)]
    pub include_unreachable: bool,
}

/// Response payload for `autocad.instance.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceListResponse {
    pub instances: Vec<DiscoveredInstanceSummary>,
    pub skipped_records: Vec<SkippedInstanceDiagnostic>,
}

/// Request payload for `autocad.document.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentListRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

/// Summary of an open document in a running AutoCAD instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCadDocumentSummary {
    pub document_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_path: Option<String>,
    pub is_active: bool,
    pub is_read_only: bool,
    pub insunits_code: i32,
    pub insunits_name: String,
    pub dbmod: i32,
    pub edit_counter: i64,
    pub is_quiescent: bool,
    pub command_in_progress: String,
}

/// Response payload for `autocad.document.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentListResponse {
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_document_id: Option<String>,
    pub documents: Vec<AutoCadDocumentSummary>,
}

// -----------------------------------------------------------------------------
// Prerequisite Checker & Worker Specification Builder
// -----------------------------------------------------------------------------

/// Prerequisite checker verifying Windows x86_64 host platform and optional AutoCAD installation paths.
#[derive(Debug, Clone, Default)]
pub struct AutoCadPrerequisiteChecker {
    pub required_autocad_executable: Option<PathBuf>,
}

impl AutoCadPrerequisiteChecker {
    pub fn new() -> Self {
        Self {
            required_autocad_executable: None,
        }
    }

    pub fn with_required_autocad_executable(path: impl Into<PathBuf>) -> Self {
        Self {
            required_autocad_executable: Some(path.into()),
        }
    }
}

impl RuntimePrerequisiteChecker for AutoCadPrerequisiteChecker {
    fn check_prerequisites(
        &self,
        spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String> {
        let windows_x64 = PlatformConstraint::new(SupportedOs::Windows, SupportedArch::X86_64);
        if platform != windows_x64 {
            return Err(format!(
                "AutoCAD worker requires Windows/x86_64 (current platform: {}/{})",
                platform.os, platform.arch
            ));
        }

        if !spec.supported_platforms.contains(&platform) {
            return Err(format!(
                "platform {}/{} not in worker supported_platforms",
                platform.os, platform.arch
            ));
        }

        if let Some(acad_exe) = &self.required_autocad_executable {
            if !acad_exe.is_file() {
                return Err(format!(
                    "Required AutoCAD executable not found at '{}'",
                    acad_exe.display()
                ));
            }
        }

        Ok(())
    }
}

/// Returns the M5.2 capability contracts advertised and allowed for `cemp-autocad`.
pub fn autocad_m5_2_capabilities() -> Vec<CapabilityContract> {
    let win_x64 = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];

    vec![
        CapabilityContract {
            id: CAP_AUTOCAD_INSTANCE_LIST.to_string(),
            description: "List running AutoCAD instances with the CEMP in-process plugin loaded."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.autocad.instance.list.in.v1".to_string(),
            output_schema_id: "cemp.autocad.instance.list.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: win_x64.clone(),
        },
        CapabilityContract {
            id: CAP_AUTOCAD_DOCUMENT_LIST.to_string(),
            description: "List open documents and drawing state in a running AutoCAD instance."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.autocad.document.list.in.v1".to_string(),
            output_schema_id: "cemp.autocad.document.list.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: win_x64,
        },
    ]
}

/// Builds the default `EnvironmentPolicy` for the `cemp-autocad` worker shim.
pub fn default_autocad_environment_policy() -> EnvironmentPolicy {
    EnvironmentPolicy {
        inherit_parent_env: false,
        include_platform_runtime_defaults: true,
        allowlisted_parent_vars: vec![
            "LOCALAPPDATA".to_string(),
            "APPDATA".to_string(),
            "USERPROFILE".to_string(),
            "ProgramFiles".to_string(),
            "CommonProgramFiles".to_string(),
            "DOTNET_ROOT".to_string(),
            AUTOCAD_INSTANCE_DIR_ENV.to_string(),
            "CEMP_AUTOCAD_ALLOW_TEST_HOST".to_string(),
        ],
        fixed_env: BTreeMap::new(),
    }
}

/// Builds a validated `RegisteredWorkerSpec` for the `cemp-autocad` worker shim.
pub fn build_autocad_worker_spec(
    executable_path: impl Into<PathBuf>,
    working_directory: impl Into<PathBuf>,
) -> RegisteredWorkerSpec {
    RegisteredWorkerSpec {
        worker_id: AUTOCAD_WORKER_ID.to_string(),
        display_name: "CEMP AutoCAD .NET Worker Shim".to_string(),
        executable_path: executable_path.into(),
        fixed_args: Vec::new(),
        working_directory: working_directory.into(),
        runtime: WorkerRuntime::DotNet,
        target: ApplicationTarget::AutoCad { version_hint: None },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        allowed_capabilities: autocad_m5_2_capabilities(),
        environment_policy: default_autocad_environment_policy(),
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

/// Registers the `cemp-autocad` worker specification into the given `WorkerRegistry`.
pub fn register_autocad_worker(
    registry: &mut WorkerRegistry,
    executable_path: impl AsRef<Path>,
    working_directory: impl AsRef<Path>,
) -> Result<(), WorkerRegistryError> {
    let spec = build_autocad_worker_spec(
        executable_path.as_ref().to_path_buf(),
        working_directory.as_ref().to_path_buf(),
    );
    registry.register(spec)
}
