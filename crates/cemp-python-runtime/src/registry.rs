//! Trusted Python worker manifest and operation capability registry.

use crate::discovery::PythonRuntimeProfile;
use crate::error::{codes, PythonRuntimeError};
use cemp_adapter_api::{
    validate_identifier, ApplicationTarget, CapabilityContract, IdempotencyClassification,
    PermissionScope, PlatformConstraint, RetryClassification, WorkerRuntime,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const WORKER_ID_PYTHON_CORE: &str = "cemp-python-core";
pub const WORKER_ID_PYTHON_SCIENTIFIC: &str = "cemp-python-scientific";

/// Worker process reuse strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkerLifecycleMode {
    ReuseWarmWorker,
    FreshProcessPerOperation,
}

/// Static declaration of an allowed Python worker operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonOperationSpec {
    pub operation_id: String,
    pub worker_id: String,
    pub description: String,
    pub input_schema_id: String,
    pub output_schema_id: String,
    #[serde(default)]
    pub required_dependencies: Vec<String>,
    #[serde(default)]
    pub optional_dependencies: Vec<String>,
    pub deterministic: bool,
    pub permission_scope: PermissionScope,
    pub allow_arbitrary_code: bool,
}

impl PythonOperationSpec {
    pub fn validate(&self) -> Result<(), PythonRuntimeError> {
        validate_identifier("operation_id", &self.operation_id).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                e.to_string(),
                false,
                None,
            )
        })?;
        validate_identifier("worker_id", &self.worker_id).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                e.to_string(),
                false,
                None,
            )
        })?;
        if self.allow_arbitrary_code {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN,
                format!(
                    "Operation '{}' cannot set allow_arbitrary_code=true",
                    self.operation_id
                ),
                false,
                None,
            ));
        }
        Ok(())
    }

    pub fn to_capability_contract(&self) -> CapabilityContract {
        let (idempotency, retry_policy) = match self.permission_scope {
            PermissionScope::ReadOnly | PermissionScope::MutationPreview => (
                IdempotencyClassification::IdempotentReadOnly,
                RetryClassification::SafeReadOnlyRetry,
            ),
            PermissionScope::AnalysisRun => (
                IdempotencyClassification::NonIdempotentAnalysis,
                RetryClassification::ReconciliationRequiredBeforeRetry,
            ),
            PermissionScope::MutationApply
            | PermissionScope::Destructive
            | PermissionScope::DeliverableExport => (
                IdempotencyClassification::NonIdempotentMutation,
                RetryClassification::ReconciliationRequiredBeforeRetry,
            ),
        };
        CapabilityContract {
            id: self.operation_id.clone(),
            description: self.description.clone(),
            required_permission: self.permission_scope,
            requires_approval: self.permission_scope != PermissionScope::ReadOnly,
            supports_preview: false,
            input_schema_id: self.input_schema_id.clone(),
            output_schema_id: self.output_schema_id.clone(),
            idempotency,
            retry_policy,
            platform_constraints: Vec::new(),
        }
    }
}

/// Trusted Python worker specification registered in Rust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonWorkerSpec {
    pub worker_id: String,
    pub display_name: String,
    pub worker_mode_arg: String,
    pub runtime: WorkerRuntime,
    pub target: ApplicationTarget,
    pub supported_platforms: Vec<PlatformConstraint>,
    pub allowed_profiles: Vec<PythonRuntimeProfile>,
    pub lifecycle_mode: WorkerLifecycleMode,
    pub operations: Vec<PythonOperationSpec>,
}

/// Public manifest summary exposed for inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonWorkerManifest {
    pub worker_id: String,
    pub display_name: String,
    pub lifecycle_mode: WorkerLifecycleMode,
    pub allowed_profiles: Vec<PythonRuntimeProfile>,
    pub operations: Vec<PythonWorkerCapability>,
}

/// Capability inventory entry combining static registration with runtime dependency availability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonWorkerCapability {
    pub operation_id: String,
    pub worker_id: String,
    pub description: String,
    pub input_schema_id: String,
    pub output_schema_id: String,
    pub required_dependencies: Vec<String>,
    pub optional_dependencies: Vec<String>,
    pub deterministic: bool,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailability_reason: Option<String>,
}

/// Trusted static registry mapping worker IDs and operation IDs.
#[derive(Debug, Clone, Default)]
pub struct PythonWorkerRegistry {
    workers: BTreeMap<String, PythonWorkerSpec>,
    operation_to_worker: BTreeMap<String, (String, PythonOperationSpec)>,
}

impl PythonWorkerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the standard built-in CEMP Python workers (`cemp-python-core` & `cemp-python-scientific`).
    pub fn with_builtin_workers() -> Result<Self, PythonRuntimeError> {
        let mut reg = Self::new();
        reg.register_worker(builtin_core_worker_spec())?;
        reg.register_worker(builtin_scientific_worker_spec())?;
        Ok(reg)
    }

    pub fn register_worker(&mut self, spec: PythonWorkerSpec) -> Result<(), PythonRuntimeError> {
        validate_identifier("worker_id", &spec.worker_id).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                e.to_string(),
                false,
                None,
            )
        })?;
        if spec.runtime != WorkerRuntime::Python {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Worker '{}' must use WorkerRuntime::Python", spec.worker_id),
                false,
                None,
            ));
        }
        if spec.worker_mode_arg.contains("..")
            || spec.worker_mode_arg.chars().any(|c| c.is_whitespace())
        {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                format!("Invalid worker_mode_arg '{}'", spec.worker_mode_arg),
                false,
                None,
            ));
        }
        if self.workers.contains_key(&spec.worker_id) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Duplicate worker registration '{}'", spec.worker_id),
                false,
                None,
            ));
        }
        if spec.operations.is_empty() {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!(
                    "Worker '{}' must declare at least one operation",
                    spec.worker_id
                ),
                false,
                None,
            ));
        }

        for op in &spec.operations {
            op.validate()?;
            if op.worker_id != spec.worker_id {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "Operation '{}' references worker '{}' instead of '{}'",
                        op.operation_id, op.worker_id, spec.worker_id
                    ),
                    false,
                    None,
                ));
            }
            if self.operation_to_worker.contains_key(&op.operation_id) {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!("Duplicate operation registration '{}'", op.operation_id),
                    false,
                    None,
                ));
            }
        }

        for op in &spec.operations {
            self.operation_to_worker.insert(
                op.operation_id.clone(),
                (spec.worker_id.clone(), op.clone()),
            );
        }
        self.workers.insert(spec.worker_id.clone(), spec);
        Ok(())
    }

    pub fn get_worker(&self, worker_id: &str) -> Option<&PythonWorkerSpec> {
        self.workers.get(worker_id)
    }

    pub fn resolve_operation(
        &self,
        operation_id: &str,
    ) -> Result<(&PythonWorkerSpec, &PythonOperationSpec), PythonRuntimeError> {
        let lower = operation_id.to_ascii_lowercase();
        if lower == "eval"
            || lower == "exec"
            || lower.contains("arbitrary")
            || lower.contains("python_script")
            || lower.contains("run_code")
        {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN,
                format!(
                    "Arbitrary execution operation '{}' is forbidden",
                    operation_id
                ),
                false,
                Some("Only explicitly registered deterministic operations may be invoked."),
            ));
        }

        let (worker_id, op) = self.operation_to_worker.get(operation_id).ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_OPERATION_NOT_REGISTERED,
                format!("Operation '{}' is not registered", operation_id),
                false,
                Some("Call cemp_python_list_capabilities to inspect registered operations."),
            )
        })?;
        let worker = self.workers.get(worker_id).ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Registered worker '{}' missing", worker_id),
                false,
                None,
            )
        })?;
        Ok((worker, op))
    }

    pub fn list_manifests(
        &self,
        installed_packages: Option<&BTreeMap<String, String>>,
        runtime_available: bool,
    ) -> Vec<PythonWorkerManifest> {
        self.workers
            .values()
            .map(|w| PythonWorkerManifest {
                worker_id: w.worker_id.clone(),
                display_name: w.display_name.clone(),
                lifecycle_mode: w.lifecycle_mode,
                allowed_profiles: w.allowed_profiles.clone(),
                operations: w
                    .operations
                    .iter()
                    .map(|op| build_capability_entry(op, installed_packages, runtime_available))
                    .collect(),
            })
            .collect()
    }

    pub fn list_capabilities(
        &self,
        installed_packages: Option<&BTreeMap<String, String>>,
        runtime_available: bool,
    ) -> Vec<PythonWorkerCapability> {
        self.operation_to_worker
            .values()
            .map(|(_, op)| build_capability_entry(op, installed_packages, runtime_available))
            .collect()
    }
}

fn build_capability_entry(
    op: &PythonOperationSpec,
    installed_packages: Option<&BTreeMap<String, String>>,
    runtime_available: bool,
) -> PythonWorkerCapability {
    let mut missing = Vec::new();
    if runtime_available {
        if let Some(pkgs) = installed_packages {
            for req in &op.required_dependencies {
                if !pkgs.contains_key(req) {
                    missing.push(req.clone());
                }
            }
        }
    }

    let (available, reason) = if !runtime_available {
        (
            false,
            Some("Python runtime interpreter or worker root is unavailable.".to_string()),
        )
    } else if !missing.is_empty() {
        (
            false,
            Some(format!(
                "Missing required Python package(s): {}",
                missing.join(", ")
            )),
        )
    } else {
        (true, None)
    };

    PythonWorkerCapability {
        operation_id: op.operation_id.clone(),
        worker_id: op.worker_id.clone(),
        description: op.description.clone(),
        input_schema_id: op.input_schema_id.clone(),
        output_schema_id: op.output_schema_id.clone(),
        required_dependencies: op.required_dependencies.clone(),
        optional_dependencies: op.optional_dependencies.clone(),
        deterministic: op.deterministic,
        available,
        unavailability_reason: reason,
    }
}

pub fn builtin_core_worker_spec() -> PythonWorkerSpec {
    PythonWorkerSpec {
        worker_id: WORKER_ID_PYTHON_CORE.to_string(),
        display_name: "CEMP Core & Parametric Python Worker".to_string(),
        worker_mode_arg: WORKER_ID_PYTHON_CORE.to_string(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Generic,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        allowed_profiles: vec![
            PythonRuntimeProfile::ExplicitProject,
            PythonRuntimeProfile::ManagedVenv,
            PythonRuntimeProfile::ConfiguredSystem,
            PythonRuntimeProfile::VendorProvided,
        ],
        lifecycle_mode: WorkerLifecycleMode::ReuseWarmWorker,
        operations: vec![
            PythonOperationSpec {
                operation_id: "cemp.runtime.health.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Report Python worker runtime health, interpreter version, and dependency environment.".to_string(),
                input_schema_id: "cemp.runtime.health.in.v1".to_string(),
                output_schema_id: "cemp.runtime.health.out.v1".to_string(),
                required_dependencies: vec![],
                optional_dependencies: vec!["numpy".to_string(), "scipy".to_string()],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.runtime.capabilities.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "List trusted registered Python operations and dependency availability.".to_string(),
                input_schema_id: "cemp.runtime.capabilities.in.v1".to_string(),
                output_schema_id: "cemp.runtime.capabilities.out.v1".to_string(),
                required_dependencies: vec![],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.parametric.rectangular_section.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Evaluate parametric rectangular section geometric properties with explicit units and decimal semantics.".to_string(),
                input_schema_id: "cemp.parametric.rectangular_section.in.v1".to_string(),
                output_schema_id: "cemp.parametric.rectangular_section.out.v1".to_string(),
                required_dependencies: vec![],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.pdf.extract_schedule_candidates.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Extract evidence-backed schedule candidates (WBS, activities, dependencies, resources) from a digital PDF into cemp.schedule.extraction_batch.v1.".to_string(),
                input_schema_id: "cemp.pdf.extract_schedule_candidates.in.v1".to_string(),
                output_schema_id: "cemp.schedule.extraction_batch.v1".to_string(),
                required_dependencies: vec!["pypdf".to_string(), "pdfplumber".to_string()],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.excel.inspect_and_patch.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Inspect formulas/cached values/OOXML parts and apply non-destructive cell/table patches to styled multi-sheet Excel workbooks via openpyxl.".to_string(),
                input_schema_id: "cemp.excel.inspect_and_patch.in.v1".to_string(),
                output_schema_id: "cemp.excel.inspect_and_patch.out.v1".to_string(),
                required_dependencies: vec!["openpyxl".to_string()],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::MutationApply,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.excel.workbook_author.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Author workbook sheets, Excel tables, named ranges, formats/print setup, and local charts via openpyxl with readback.".to_string(),
                input_schema_id: "cemp.excel.workbook_author.in.v1".to_string(),
                output_schema_id: "cemp.excel.workbook_author.out.v1".to_string(),
                required_dependencies: vec!["openpyxl".to_string()],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::MutationApply,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.excel.com_recalculate_export.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_CORE.to_string(),
                description: "Run isolated Windows Office Excel COM CalculateFullRebuild and optional PDF export with macros disabled.".to_string(),
                input_schema_id: "cemp.excel.com_recalculate_export.in.v1".to_string(),
                output_schema_id: "cemp.excel.com_recalculate_export.out.v1".to_string(),
                required_dependencies: vec![],
                optional_dependencies: vec!["openpyxl".to_string()],
                deterministic: false,
                permission_scope: PermissionScope::MutationApply,
                allow_arbitrary_code: false,
            },
        ],
    }
}

pub fn builtin_scientific_worker_spec() -> PythonWorkerSpec {
    PythonWorkerSpec {
        worker_id: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
        display_name: "CEMP Scientific Linear Algebra Python Worker".to_string(),
        worker_mode_arg: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Generic,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        allowed_profiles: vec![
            PythonRuntimeProfile::ExplicitProject,
            PythonRuntimeProfile::ManagedVenv,
            PythonRuntimeProfile::ConfiguredSystem,
        ],
        lifecycle_mode: WorkerLifecycleMode::ReuseWarmWorker,
        operations: vec![
            PythonOperationSpec {
                operation_id: "cemp.scientific.linear_system.solve.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
                description: "Solve a bounded square linear system A*x=b using NumPy/SciPy with residual and condition diagnostics.".to_string(),
                input_schema_id: "cemp.scientific.linear_system.solve.in.v1".to_string(),
                output_schema_id: "cemp.scientific.linear_system.solve.out.v1".to_string(),
                required_dependencies: vec!["numpy".to_string()],
                optional_dependencies: vec!["scipy".to_string()],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.scientific.balsa_coupon_stats.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
                description: "Compute descriptive statistics, outlier flags, and density bounds for measured or estimated balsa coupons.".to_string(),
                input_schema_id: "cemp.scientific.balsa_coupon_stats.in.v1".to_string(),
                output_schema_id: "cemp.scientific.balsa_coupon_stats.out.v1".to_string(),
                required_dependencies: vec!["numpy".to_string()],
                optional_dependencies: vec!["scipy".to_string()],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.scientific.kyh_response_envelope.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
                description: "Compute Newmark SDOF response spectra (Sa/Sd/Sv), Arias intensity, PGA/PGV, and drift/acceleration envelopes from KYH accelerograms.".to_string(),
                input_schema_id: "cemp.scientific.kyh_response_envelope.in.v1".to_string(),
                output_schema_id: "cemp.scientific.kyh_response_envelope.out.v1".to_string(),
                required_dependencies: vec!["numpy".to_string()],
                optional_dependencies: vec!["scipy".to_string()],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.scientific.parameter_sensitivity_sweep.v1".to_string(),
                worker_id: WORKER_ID_PYTHON_SCIENTIFIC.to_string(),
                description: "Run a bounded deterministic stiffness/mass parameter sensitivity sweep (explicitly below EngineeringChecked).".to_string(),
                input_schema_id: "cemp.scientific.parameter_sensitivity_sweep.in.v1".to_string(),
                output_schema_id: "cemp.scientific.parameter_sensitivity_sweep.out.v1".to_string(),
                required_dependencies: vec!["numpy".to_string()],
                optional_dependencies: vec!["scipy".to_string()],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
        ],
    }
}
