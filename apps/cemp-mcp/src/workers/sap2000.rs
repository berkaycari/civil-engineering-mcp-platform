//! CSI SAP2000 .NET worker registration and capability contracts (H6.4).

use crate::workers::registry::{
    EnvironmentPolicy, RegisteredWorkerSpec, WorkerConcurrencyPolicy, WorkerRestartPolicy,
    DEFAULT_CANCELLATION_GRACE_MS, DEFAULT_MAX_STDERR_LINES, DEFAULT_SHUTDOWN_TIMEOUT_MS,
    DEFAULT_STARTUP_TIMEOUT_MS,
};
use cemp_adapter_api::{
    ApplicationTarget, CapabilityContract, IdempotencyClassification, PermissionScope,
    PlatformConstraint, RetryClassification, SupportedArch, SupportedOs, WorkerRuntime,
    DEFAULT_MAX_IPC_FRAME_BYTES,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Registered worker identifier for the CEMP CSI SAP2000 .NET worker.
pub const SAP2000_WORKER_ID: &str = "cemp-sap2000-worker";

pub const CAP_SAP2000_HEALTH: &str = "cemp.sap2000.health.v1";
pub const CAP_SAP2000_MODEL_INSPECT: &str = "cemp.sap2000.model.inspect.v1";
pub const CAP_SAP2000_ANALYSIS_RUN: &str = "cemp.sap2000.analysis.run.v1";
pub const CAP_SAP2000_RESULTS_EXTRACT: &str = "cemp.sap2000.results.extract.v1";

pub fn sap2000_capabilities() -> Vec<CapabilityContract> {
    vec![
        CapabilityContract {
            id: CAP_SAP2000_HEALTH.to_string(),
            description: "Probe local CSI SAP2000 COM registration and worker health.".to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.health.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.health.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_MODEL_INSPECT.to_string(),
            description: "Inspect SAP2000 model metadata, units, and load cases.".to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.model.inspect.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.model.inspect.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_ANALYSIS_RUN.to_string(),
            description: "Preview or execute bounded SAP2000 analysis cases.".to_string(),
            required_permission: PermissionScope::MutationPreview,
            requires_approval: false,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.analysis.run.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.analysis.run.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_RESULTS_EXTRACT.to_string(),
            description: "Extract typed joint displacements and frame forces in SI units."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.results.extract.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.results.extract.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
    ]
}

pub fn build_sap2000_worker_spec(
    executable_path: impl Into<PathBuf>,
    working_directory: impl Into<PathBuf>,
    allow_mock_host: bool,
) -> RegisteredWorkerSpec {
    let mut fixed_args = Vec::new();
    let exe = executable_path.into();
    if exe.extension().and_then(|e| e.to_str()) == Some("dll") {
        // When invoked via `dotnet <dll>` on non-Windows hosts if needed
        fixed_args.push(exe.to_string_lossy().to_string());
    }
    if allow_mock_host {
        fixed_args.push("--allow-mock-host".to_string());
    }

    RegisteredWorkerSpec {
        worker_id: SAP2000_WORKER_ID.to_string(),
        display_name: "CEMP CSI SAP2000 .NET Worker".to_string(),
        executable_path: exe,
        fixed_args,
        working_directory: working_directory.into(),
        runtime: WorkerRuntime::DotNet,
        target: ApplicationTarget::Sap2000 { version_hint: None },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        allowed_capabilities: sap2000_capabilities(),
        environment_policy: EnvironmentPolicy {
            inherit_parent_env: false,
            include_platform_runtime_defaults: true,
            allowlisted_parent_vars: vec![
                "DOTNET_ROOT".to_string(),
                "DOTNET_CLI_HOME".to_string(),
                "ProgramFiles".to_string(),
                "SystemRoot".to_string(),
                "TEMP".to_string(),
                "TMP".to_string(),
            ],
            fixed_env: BTreeMap::new(),
        },
        startup_timeout_ms: DEFAULT_STARTUP_TIMEOUT_MS,
        graceful_shutdown_timeout_ms: DEFAULT_SHUTDOWN_TIMEOUT_MS,
        cancellation_grace_timeout_ms: DEFAULT_CANCELLATION_GRACE_MS,
        max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        max_stderr_lines: DEFAULT_MAX_STDERR_LINES,
        concurrency_policy: WorkerConcurrencyPolicy::SingleFlight,
        restart_policy: WorkerRestartPolicy::Bounded {
            max_restarts: 2,
            initial_backoff_ms: 100,
            max_backoff_ms: 1_000,
        },
    }
}

/// Locates the built `Cemp.Sap2000.Worker.exe` binary on the host.
pub fn locate_sap2000_worker_exe() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("CEMP_SAP2000_WORKER_EXE") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    let exe_name = if cfg!(windows) {
        "Cemp.Sap2000.Worker.exe"
    } else {
        "Cemp.Sap2000.Worker"
    };

    if let Ok(cur) = std::env::current_exe() {
        let mut dir = cur.parent();
        while let Some(d) = dir {
            let candidate = d.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
            dir = d.parent();
        }
    }

    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("workers")
        .join("sap2000-dotnet")
        .join("src")
        .join("Cemp.Sap2000.Worker")
        .join("bin");

    for cfg in ["Release", "Debug"] {
        let candidate = base.join(cfg).join("net10.0").join(exe_name);
        if candidate.is_file() {
            return std::fs::canonicalize(&candidate).ok().or(Some(candidate));
        }
    }

    None
}
