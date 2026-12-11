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
pub const CAP_SAP2000_ANALYSIS_PREVIEW: &str = "cemp.sap2000.analysis.preview.v1";
pub const CAP_SAP2000_ANALYSIS_RUN: &str = "cemp.sap2000.analysis.run.v1";
pub const CAP_SAP2000_ANALYSIS_RECONCILE: &str = "cemp.sap2000.analysis.reconcile.v1";
pub const CAP_SAP2000_RESULTS_PREVIEW: &str = "cemp.sap2000.results.preview.v1";
pub const CAP_SAP2000_RESULTS_EXTRACT: &str = "cemp.sap2000.results.extract.v1";
pub const CAP_SAP2000_MODEL_APPLY: &str = "cemp.sap2000.model.apply.v1";
pub const CAP_SAP2000_TABLE_QUERY: &str = "cemp.sap2000.table.query.v1";
pub const CAP_SAP2000_PRESERVING_EDIT_APPLY: &str = "cemp.sap2000.preserving_edit.apply.v1";
pub const CAP_SAP2000_DESIGN_RUN: &str = "cemp.sap2000.design.run.v1";
pub const CAP_SAP2000_VARIANT_RUN: &str = "cemp.sap2000.variant.run.v1";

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
            id: CAP_SAP2000_ANALYSIS_PREVIEW.to_string(),
            description: "Read-only preview of SAP2000 analysis cases and solver options."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.analysis.preview.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.analysis.preview.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_ANALYSIS_RUN.to_string(),
            description: "Execute bounded SAP2000 analysis cases on authorized scratch .sdb."
                .to_string(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.analysis.run.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.analysis.run.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_ANALYSIS_RECONCILE.to_string(),
            description:
                "Read-only reconcile SAP2000 model lock and case status after interrupted run."
                    .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.analysis.reconcile.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.analysis.reconcile.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_RESULTS_PREVIEW.to_string(),
            description:
                "Read-only preview of available finished SAP2000 result cases and model lock state."
                    .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.results.preview.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.results.preview.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_RESULTS_EXTRACT.to_string(),
            description: "Extract typed static and modal SAP2000 results in locked unit preset."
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
        CapabilityContract {
            id: CAP_SAP2000_MODEL_APPLY.to_string(),
            description: "Create or populate an isolated SAP2000 .sdb model from typed SI spec."
                .to_string(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.model.apply.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.model.apply.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::NeverRetryAutomatically,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_TABLE_QUERY.to_string(),
            description: "Query SAP2000 model DatabaseTables through supervised worker IPC."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.table.query.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.table.query.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_PRESERVING_EDIT_APPLY.to_string(),
            description:
                "Apply preserving edits to an isolated SAP2000 .sdb clone with reopen readback."
                    .to_string(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.preserving_edit.apply.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.preserving_edit.apply.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::NeverRetryAutomatically,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_DESIGN_RUN.to_string(),
            description: "Execute SAP2000 steel/concrete frame design checks via worker IPC."
                .to_string(),
            required_permission: PermissionScope::AnalysisRun,
            requires_approval: true,
            supports_preview: false,
            input_schema_id: "cemp.sap2000.design.run.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.design.run.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: CAP_SAP2000_VARIANT_RUN.to_string(),
            description: "Run isolated SAP2000 baseline + parametric variants via worker IPC."
                .to_string(),
            required_permission: PermissionScope::AnalysisRun,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.sap2000.variant.run.in.v1".to_string(),
            output_schema_id: "cemp.sap2000.variant.run.out.v1".to_string(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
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
                "CEMP_SAP2000_EXE".to_string(),
                "CEMP_SAP2000_INSTALL_DIR".to_string(),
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
            for worker_root in [d.to_path_buf(), d.join("workers")] {
                let staged_candidate = worker_root.join("sap2000-worker").join(exe_name);
                if staged_candidate.is_file() {
                    return Some(staged_candidate);
                }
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

const SAP2000_ANALYSIS_LEDGER_SCHEMA_VERSION: u32 = 1;
const SAP2000_ANALYSIS_LEDGER_ID: &str = "cemp.sap2000.analysis_ledger.v1";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Sap2000AnalysisLedgerRecord {
    pub target_key: String,
    pub model_file: String,
    pub operation_id: String,
    pub analysis_plan_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdb_sha256_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdb_sha256_after: Option<String>,
    pub lifecycle_state: cemp_structural::SolverLifecycleState,
    pub unresolved: bool,
    pub detail: String,
    pub updated_at_epoch_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Sap2000AnalysisLedgerSchema {
    version: u32,
    ledger_id: String,
    updated_at_epoch_ms: u64,
    operations: std::collections::HashMap<String, Sap2000AnalysisLedgerRecord>,
}

/// Persistent atomic ledger preventing duplicate retries of non-idempotent SAP2000
/// solver runs until explicit read-only reconciliation runs.
pub struct Sap2000AnalysisLedger;

impl Sap2000AnalysisLedger {
    fn canonical_key_in_workspace(workspace: Option<&std::path::Path>, model_file: &str) -> String {
        let candidate = if let Some(ws) = workspace {
            let trimmed = model_file.trim();
            let p = std::path::Path::new(trimmed);
            if p.is_relative() {
                cemp_project::manifest::resolve_safe_workspace_path(ws, trimmed)
                    .unwrap_or_else(|_| ws.join(trimmed))
                    .to_string_lossy()
                    .to_string()
            } else {
                trimmed.to_string()
            }
        } else {
            model_file.to_string()
        };
        cemp_structural::normalize_sap2000_model_path(&candidate)
            .trim()
            .to_ascii_lowercase()
    }

    fn canonical_key(workspace: &std::path::Path, model_file: &str) -> String {
        Self::canonical_key_in_workspace(Some(workspace), model_file)
    }

    fn read_and_update<F, R>(workspace: &std::path::Path, mut op: F) -> Result<R, String>
    where
        F: FnMut(&mut Sap2000AnalysisLedgerSchema, u64) -> Result<R, String>,
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_millis() as u64;

        let ledger_dir = workspace.join(".cemp");
        std::fs::create_dir_all(&ledger_dir).map_err(|e| {
            format!(
                "Failed to create SAP2000 analysis ledger directory '{}': {e}",
                ledger_dir.display()
            )
        })?;

        let lock_path = ledger_dir.join("sap2000_analysis_ledger.lock");
        let _lock =
            cemp_project::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))?;

        let ledger_file = ledger_dir.join("sap2000_analysis_ledger.json");
        let mut ledger = if ledger_file.exists() {
            let contents = std::fs::read_to_string(&ledger_file).map_err(|e| {
                format!(
                    "Failed to read SAP2000 analysis ledger '{}': {e}. Fail-closed.",
                    ledger_file.display()
                )
            })?;
            let parsed: Sap2000AnalysisLedgerSchema =
                serde_json::from_str(&contents).map_err(|e| {
                    format!(
                        "SAP2000 analysis ledger '{}' is corrupted: {e}. Fail-closed.",
                        ledger_file.display()
                    )
                })?;
            if parsed.version != SAP2000_ANALYSIS_LEDGER_SCHEMA_VERSION
                || parsed.ledger_id != SAP2000_ANALYSIS_LEDGER_ID
            {
                return Err(format!(
                    "Unsupported SAP2000 analysis ledger version/identity in '{}'. Fail-closed.",
                    ledger_file.display()
                ));
            }
            parsed
        } else {
            Sap2000AnalysisLedgerSchema {
                version: SAP2000_ANALYSIS_LEDGER_SCHEMA_VERSION,
                ledger_id: SAP2000_ANALYSIS_LEDGER_ID.to_string(),
                updated_at_epoch_ms: now_ms,
                operations: std::collections::HashMap::new(),
            }
        };

        let result = op(&mut ledger, now_ms)?;
        ledger.updated_at_epoch_ms = now_ms;

        let bytes = serde_json::to_vec_pretty(&ledger)
            .map_err(|e| format!("Failed to serialize SAP2000 analysis ledger: {e}"))?;
        cemp_project::write_file_atomically(&ledger_file, &bytes).map_err(|e| {
            format!(
                "Failed to atomically commit SAP2000 analysis ledger '{}': {e}",
                ledger_file.display()
            )
        })?;

        Ok(result)
    }

    pub fn begin_operation(
        workspace: &std::path::Path,
        model_file: &str,
        operation_id: &str,
        analysis_plan_hash: &str,
        sdb_sha256_before: Option<&str>,
    ) -> Result<(), String> {
        let key = Self::canonical_key(workspace, model_file);
        Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(existing) = ledger.operations.get(&key) {
                if existing.unresolved {
                    return Err(format!(
                        "RECONCILIATION_REQUIRED: Unresolved SAP2000 analysis operation '{}' (state={:?}) exists for '{}'. Automatic solver retry is forbidden; run cemp_sap2000_analysis_reconcile first.",
                        existing.operation_id,
                        existing.lifecycle_state,
                        existing.model_file,
                    ));
                }
            }
            ledger.operations.insert(
                key.clone(),
                Sap2000AnalysisLedgerRecord {
                    target_key: key.clone(),
                    model_file: model_file.to_string(),
                    operation_id: operation_id.to_string(),
                    analysis_plan_hash: analysis_plan_hash.to_string(),
                    sdb_sha256_before: sdb_sha256_before.map(ToString::to_string),
                    sdb_sha256_after: None,
                    lifecycle_state: cemp_structural::SolverLifecycleState::Submitted,
                    unresolved: true,
                    detail: "Analysis submitted to SAP2000 worker.".to_string(),
                    updated_at_epoch_ms: now_ms,
                },
            );
            Ok(())
        })
    }

    pub fn mark_terminal(
        workspace: &std::path::Path,
        model_file: &str,
        operation_id: &str,
        state: cemp_structural::SolverLifecycleState,
        unresolved: bool,
        sdb_sha256_after: Option<&str>,
        detail: &str,
    ) -> Result<(), String> {
        let key = Self::canonical_key(workspace, model_file);
        Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(rec) = ledger.operations.get_mut(&key) {
                if rec.operation_id == operation_id {
                    rec.lifecycle_state = state;
                    rec.unresolved = unresolved;
                    if let Some(sha) = sdb_sha256_after {
                        rec.sdb_sha256_after = Some(sha.to_string());
                    }
                    rec.detail = detail.to_string();
                    rec.updated_at_epoch_ms = now_ms;
                }
            }
            Ok(())
        })
    }

    pub fn resolve_by_reconciliation(
        workspace: &std::path::Path,
        model_file: &str,
        reconciled_outcome: &str,
        sdb_sha256_current: Option<&str>,
        detail: &str,
    ) -> Result<Option<Sap2000AnalysisLedgerRecord>, String> {
        let key = Self::canonical_key(workspace, model_file);
        let rec = Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(rec) = ledger.operations.get_mut(&key) {
                rec.unresolved = false;
                rec.lifecycle_state = if reconciled_outcome.contains("COMPLETED") {
                    cemp_structural::SolverLifecycleState::Completed
                } else {
                    cemp_structural::SolverLifecycleState::Failed
                };
                if let Some(sha) = sdb_sha256_current {
                    rec.sdb_sha256_after = Some(sha.to_string());
                }
                rec.detail = format!("Reconciled ({reconciled_outcome}): {detail}");
                rec.updated_at_epoch_ms = now_ms;
                return Ok(Some(rec.clone()));
            }
            Ok(None)
        })?;
        Self::clear_worker_reset_unresolved(workspace, Some(&key))?;
        Ok(rec)
    }

    /// Fails closed if `model_file` has an unresolved operation in `sap2000_analysis_ledger.json`
    /// or an unresolved worker-reset state targeting `model_file` or the worker slot.
    pub fn ensure_no_unresolved(
        workspace: &std::path::Path,
        model_file: &str,
    ) -> Result<(), String> {
        let key = Self::canonical_key(workspace, model_file);
        if let Some(existing) = Self::get_record(workspace, model_file)? {
            if existing.unresolved {
                return Err(format!(
                    "RECONCILIATION_REQUIRED: Unresolved SAP2000 operation '{}' (state={:?}) exists for '{}'. Run cemp_sap2000_analysis_reconcile before any consequential work.",
                    existing.operation_id, existing.lifecycle_state, existing.model_file
                ));
            }
        }
        let reset_state = Self::load_worker_reset_state(workspace)?;
        if !reset_state.unresolved_operations.is_empty() {
            return Err(format!(
                "RECONCILIATION_REQUIRED: Unresolved SAP2000 worker operation(s) {:?} survived worker reset/restart. Run cemp_sap2000_analysis_reconcile for '{}' before continuing.",
                reset_state.unresolved_operations, model_file
            ));
        }
        let _ = key;
        Ok(())
    }

    /// Lists all unresolved model records currently stored in `.cemp/sap2000_analysis_ledger.json`.
    pub fn list_unresolved(
        workspace: &std::path::Path,
    ) -> Result<Vec<Sap2000AnalysisLedgerRecord>, String> {
        let ledger_file = workspace.join(".cemp").join("sap2000_analysis_ledger.json");
        if !ledger_file.exists() {
            return Ok(Vec::new());
        }
        let contents = std::fs::read_to_string(&ledger_file).map_err(|e| {
            format!(
                "Failed to read SAP2000 analysis ledger '{}': {e}. Fail-closed.",
                ledger_file.display()
            )
        })?;
        let parsed: Sap2000AnalysisLedgerSchema = serde_json::from_str(&contents).map_err(|e| {
            format!(
                "SAP2000 analysis ledger '{}' is corrupted: {e}. Fail-closed.",
                ledger_file.display()
            )
        })?;
        let mut records: Vec<Sap2000AnalysisLedgerRecord> = parsed
            .operations
            .into_values()
            .filter(|r| r.unresolved)
            .collect();
        records.sort_by(|a, b| a.model_file.cmp(&b.model_file));
        Ok(records)
    }

    /// Records any in-flight/uncertain worker operation IDs preserved across reset/restart.
    pub fn record_worker_reset_unresolved(
        workspace: &std::path::Path,
        operation_ids: &[String],
    ) -> Result<(), String> {
        if operation_ids.is_empty() {
            return Ok(());
        }
        let ledger_dir = workspace.join(".cemp");
        std::fs::create_dir_all(&ledger_dir).map_err(|e| e.to_string())?;
        let lock_path = ledger_dir.join("sap2000_analysis_ledger.lock");
        let _lock =
            cemp_project::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))?;
        let mut state = Self::load_worker_reset_state_unlocked(workspace)?;
        for id in operation_ids {
            if !id.trim().is_empty() && !state.unresolved_operations.contains(id) {
                state.unresolved_operations.push(id.clone());
            }
        }
        state.unresolved_operations.sort();
        state.unresolved_operations.dedup();
        let bytes = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
        cemp_project::write_file_atomically(
            &ledger_dir.join("sap2000_worker_recovery.json"),
            &bytes,
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn worker_reset_unresolved_operations(
        workspace: &std::path::Path,
    ) -> Result<Vec<String>, String> {
        Ok(Self::load_worker_reset_state(workspace)?.unresolved_operations)
    }

    fn clear_worker_reset_unresolved(
        workspace: &std::path::Path,
        _resolved_key: Option<&str>,
    ) -> Result<(), String> {
        let ledger_dir = workspace.join(".cemp");
        let file = ledger_dir.join("sap2000_worker_recovery.json");
        if !file.exists() {
            return Ok(());
        }
        let lock_path = ledger_dir.join("sap2000_analysis_ledger.lock");
        let _lock =
            cemp_project::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))?;
        let state = Sap2000WorkerRecoveryState {
            unresolved_operations: Vec::new(),
        };
        let bytes = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
        cemp_project::write_file_atomically(&file, &bytes).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_worker_reset_state(
        workspace: &std::path::Path,
    ) -> Result<Sap2000WorkerRecoveryState, String> {
        let file = workspace.join(".cemp").join("sap2000_worker_recovery.json");
        if !file.exists() {
            return Ok(Sap2000WorkerRecoveryState::default());
        }
        let ledger_dir = workspace.join(".cemp");
        let lock_path = ledger_dir.join("sap2000_analysis_ledger.lock");
        let _lock =
            cemp_project::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))?;
        Self::load_worker_reset_state_unlocked(workspace)
    }

    fn load_worker_reset_state_unlocked(
        workspace: &std::path::Path,
    ) -> Result<Sap2000WorkerRecoveryState, String> {
        let file = workspace.join(".cemp").join("sap2000_worker_recovery.json");
        if !file.exists() {
            return Ok(Sap2000WorkerRecoveryState::default());
        }
        let contents = std::fs::read_to_string(&file).map_err(|e| {
            format!(
                "Failed to read SAP2000 worker recovery state '{}': {e}. Fail-closed.",
                file.display()
            )
        })?;
        serde_json::from_str(&contents).map_err(|e| {
            format!(
                "SAP2000 worker recovery state '{}' is corrupted: {e}. Fail-closed.",
                file.display()
            )
        })
    }

    /// Marks an interrupted/uncertain non-analysis operation (e.g., failed apply) on `model_file` as unresolved.
    pub fn record_unresolved_external(
        workspace: &std::path::Path,
        model_file: &str,
        operation_id: &str,
        plan_hash: &str,
        sdb_sha256_before: Option<&str>,
        detail: &str,
    ) -> Result<(), String> {
        let key = Self::canonical_key(workspace, model_file);
        Self::read_and_update(workspace, |ledger, now_ms| {
            ledger.operations.insert(
                key.clone(),
                Sap2000AnalysisLedgerRecord {
                    target_key: key.clone(),
                    model_file: model_file.to_string(),
                    operation_id: operation_id.to_string(),
                    analysis_plan_hash: plan_hash.to_string(),
                    sdb_sha256_before: sdb_sha256_before.map(ToString::to_string),
                    sdb_sha256_after: None,
                    lifecycle_state: cemp_structural::SolverLifecycleState::ReconciliationRequired,
                    unresolved: true,
                    detail: detail.to_string(),
                    updated_at_epoch_ms: now_ms,
                },
            );
            Ok(())
        })
    }

    pub fn get_record(
        workspace: &std::path::Path,
        model_file: &str,
    ) -> Result<Option<Sap2000AnalysisLedgerRecord>, String> {
        let ledger_file = workspace.join(".cemp").join("sap2000_analysis_ledger.json");
        if !ledger_file.exists() {
            return Ok(None);
        }
        let contents = std::fs::read_to_string(&ledger_file).map_err(|e| e.to_string())?;
        let parsed: Sap2000AnalysisLedgerSchema =
            serde_json::from_str(&contents).map_err(|e| e.to_string())?;
        let key = Self::canonical_key(workspace, model_file);
        Ok(parsed.operations.get(&key).cloned())
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Sap2000WorkerRecoveryState {
    #[serde(default)]
    unresolved_operations: Vec<String>,
}
