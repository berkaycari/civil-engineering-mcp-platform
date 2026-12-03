//! P6-H12 Machine-Readable Complete MCP Workflow Capability Matrix & Runtime Discovery.
//!
//! Covers all six tool families (`ProjectAndActivityQueries`, `ChangePlans`, `WriteAndVerify`,
//! `ScheduleAndResourceResults`, `ProgressAndBaselines`, `CostAndReporting`), separating verified
//! offline capabilities, operator-led host handoffs, unavailable deployments, and unsupported
//! operations with deterministic SHA-256 evidence hashes.

use crate::capability_matrix::PrimaveraDatabaseMode;
use crate::eppm_adapter::PrimaveraTargetDeployment;
use crate::export_profile::PrimaveraExportFormat;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Schema identifier for [`CompleteWorkflowCapabilityMatrix`].
pub const WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION: &str =
    "cemp.primavera.workflow_capability_matrix.v1";

/// Functional capability groupings exposed to Desktop and MCP clients.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowCapabilityFamily {
    ProjectAndActivityQueries,
    ChangePlans,
    WriteAndVerify,
    ScheduleAndResourceResults,
    ProgressAndBaselines,
    CostAndReporting,
}

/// Lifecycle action tier for each capability entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityActionKind {
    Read,
    Plan,
    ArtifactWrite,
    HostApply,
    IndependentVerify,
}

/// Runtime availability & certification boundary of a capability entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityAvailability {
    AvailableVerifiedOffline,
    AvailableOperatorHandoff,
    UnavailableNoDeployment,
    Unsupported,
}

/// Machine-readable capability entry discovered identically by Desktop and MCP tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowCapabilityEntry {
    pub operation_id: String,
    pub family: WorkflowCapabilityFamily,
    pub deployment: PrimaveraTargetDeployment,
    pub p6_build: String,
    pub database_mode: PrimaveraDatabaseMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_format: Option<PrimaveraExportFormat>,
    pub action: CapabilityActionKind,
    pub supported_objects: Vec<String>,
    pub supported_fields: Vec<String>,
    pub entitlement: String,
    pub risk_class: String,
    pub limitations: Vec<String>,
    pub evidence_hash: String,
    pub availability: CapabilityAvailability,
    pub reason_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_handoff_workflow: Option<Vec<String>>,
}

/// Complete SHA-256-sealed workflow capability matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompleteWorkflowCapabilityMatrix {
    pub schema_version: String,
    pub entries: Vec<WorkflowCapabilityEntry>,
    pub matrix_sha256: String,
}

#[allow(clippy::too_many_arguments)]
fn make_entry(
    operation_id: &str,
    family: WorkflowCapabilityFamily,
    deployment: PrimaveraTargetDeployment,
    file_format: Option<PrimaveraExportFormat>,
    action: CapabilityActionKind,
    supported_objects: &[&str],
    supported_fields: &[&str],
    risk_class: &str,
    limitations: &[&str],
    availability: CapabilityAvailability,
    reason_code: &str,
    operator_handoff_workflow: Option<Vec<String>>,
) -> WorkflowCapabilityEntry {
    let mut entry = WorkflowCapabilityEntry {
        operation_id: operation_id.to_string(),
        family,
        deployment,
        p6_build: "25.12.0.54843 / R23.12 profile".to_string(),
        database_mode: match deployment {
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange => {
                PrimaveraDatabaseMode::OfflineFileExchange
            }
            _ => PrimaveraDatabaseMode::Unknown,
        },
        file_format,
        action,
        supported_objects: supported_objects.iter().map(|s| (*s).to_string()).collect(),
        supported_fields: supported_fields.iter().map(|s| (*s).to_string()).collect(),
        entitlement: match deployment {
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange => {
                "Local CEMP workspace".to_string()
            }
            _ => "Authorized EPPM / OPC tenant + service credentials".to_string(),
        },
        risk_class: risk_class.to_string(),
        limitations: limitations.iter().map(|s| (*s).to_string()).collect(),
        evidence_hash: String::new(),
        availability,
        reason_code: reason_code.to_string(),
        operator_handoff_workflow,
    };
    let bytes = serde_json::to_vec(&entry).unwrap_or_default();
    entry.evidence_hash = hex::encode(Sha256::digest(&bytes));
    entry
}

/// Builds the canonical P6-H12 machine-readable workflow capability matrix shared by Desktop & MCP.
pub fn build_complete_workflow_capability_matrix() -> CompleteWorkflowCapabilityMatrix {
    let entries = vec![
        make_entry(
            "p6.file.xer_pmxml.query",
            WorkflowCapabilityFamily::ProjectAndActivityQueries,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::Read,
            &["PROJECT", "PROJWBS", "TASK", "TASKPRED", "CALENDAR", "RSRC", "RSRCRATE"],
            &["task_code", "task_name", "status_code", "target_drtn_hr_cnt", "remain_drtn_hr_cnt"],
            "read_only",
            &["Multi-project XER requires explicit selected_project_id; offline file scope only."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_READ_AUDIT",
            None,
        ),
        make_entry(
            "p6.file.what_if_and_patch.plan",
            WorkflowCapabilityFamily::ChangePlans,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::Plan,
            &["TASK", "TASKPRED"],
            &["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "status_code", "lag_hr_cnt"],
            "preview_compute",
            &["Preservation patch modifies allowlisted TASK/TASKPRED fields bound to source SHA-256."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_PATCH_PREVIEW",
            None,
        ),
        make_entry(
            "p6.file.artifact_publish_and_verify",
            WorkflowCapabilityFamily::WriteAndVerify,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::ArtifactWrite,
            &["ScheduleXer", "SchedulePmxml", "ScheduleXlsx", "manifest.json"],
            &["sha256", "size_bytes", "source_revision"],
            "manifest_export",
            &["Writes atomically to local workspace with SignedApprovalToken & advisory lock."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_ATOMIC_PUBLISH",
            None,
        ),
        make_entry(
            "p6.file.host_gui.import_reexport",
            WorkflowCapabilityFamily::WriteAndVerify,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::HostApply,
            &["P6_HOST_PROJECT"],
            &["all_exported_tables"],
            "approved_mutation",
            &["No live Windows P6 Professional GUI/DB automation runs inside offline CI."],
            CapabilityAvailability::AvailableOperatorHandoff,
            "P6_HOST_APPLY_REQUIRES_OPERATOR_GUI",
            Some(vec![
                "1. Deliver approved .xer or .xml bundle from workspace manifest".to_string(),
                "2. Operator imports artifact in Primavera P6 Professional 25.12 isolated test DB".to_string(),
                "3. Operator runs P6 F9 Schedule / Level and exports post-schedule .xer".to_string(),
                "4. Feed returned .xer into cemp-primavera::compare_schedule_roundtrip".to_string(),
            ]),
        ),
        make_entry(
            "p6.file.cpm_leveling_resource.results",
            WorkflowCapabilityFamily::ScheduleAndResourceResults,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::Read,
            &["CpmComputation", "LocalLevelingResult", "ResourceUsagePeriodReport"],
            &["early_start", "early_finish", "total_float", "leveled_start_day", "overload_units"],
            "read_only",
            &["Local heuristic leveling is labeled cemp-heuristic-serial-priority.v1 and is distinct from P6 F9/Shift+F9."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_CPM_AND_LEVELING",
            None,
        ),
        make_entry(
            "p6.file.progress_baselines_periods",
            WorkflowCapabilityFamily::ProgressAndBaselines,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Pmxml),
            CapabilityActionKind::IndependentVerify,
            &["FinancialPeriodLedger", "OutOfSequenceMode", "BaselineDiff"],
            &["data_date", "actual_start", "actual_finish", "period_actual_cost", "earned_value"],
            "read_only",
            &["Authoritative Oracle p6apibo.xsd validation requires external XSD bundle when validating PMXML."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_PROGRESS_AND_PERIODS",
            None,
        ),
        make_entry(
            "p6.file.cost_scurve_evm_excel.report",
            WorkflowCapabilityFamily::CostAndReporting,
            PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange,
            Some(PrimaveraExportFormat::Xer),
            CapabilityActionKind::ArtifactWrite,
            &["WorkPackages", "ResourcesAndRates", "CostAccounts", "CashFlowWeekly", "CashFlowMonthly", "LineageProvenance", "HeadlessReportArtifact"],
            &["planned_cost", "actual_cost", "remaining_cost", "cpi", "spi", "eac"],
            "manifest_export",
            &["Distributes cost linearly unless explicit resource curve or manual future bucket is supplied."],
            CapabilityAvailability::AvailableVerifiedOffline,
            "OFFLINE_VERIFIED_COST_EXCEL_AND_EVM",
            None,
        ),
        make_entry(
            "p6.eppm.rest.live_operations",
            WorkflowCapabilityFamily::ProjectAndActivityQueries,
            PrimaveraTargetDeployment::P6EppmRest,
            None,
            CapabilityActionKind::Read,
            &["Project", "Wbs", "Activity", "Relationship", "Calendar", "AsyncJob"],
            &["object_id", "fingerprint", "job_id"],
            "approved_analysis",
            &["EPPM REST adapter ships disabled by default and requires live deployment + credentials."],
            CapabilityAvailability::UnavailableNoDeployment,
            "EPPM_ADAPTER_DISABLED_NO_LIVE_DEPLOYMENT",
            None,
        ),
        make_entry(
            "p6.opc.file_services.operations",
            WorkflowCapabilityFamily::ProjectAndActivityQueries,
            PrimaveraTargetDeployment::OraclePrimaveraCloud,
            None,
            CapabilityActionKind::Read,
            &["OpcWorkspace", "OpcSchedule"],
            &[],
            "read_only",
            &["Oracle Primavera Cloud connector is not implemented in this release."],
            CapabilityAvailability::Unsupported,
            "OPC_TARGET_UNSUPPORTED_IN_RELEASE",
            None,
        ),
    ];

    let payload = serde_json::to_vec(&entries).unwrap_or_default();
    let matrix_sha256 = hex::encode(Sha256::digest(&payload));

    CompleteWorkflowCapabilityMatrix {
        schema_version: WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION.to_string(),
        entries,
        matrix_sha256,
    }
}

/// Queries the runtime workflow capability matrix deterministically for a target deployment,
/// functional family, and optional action filter.
pub fn query_workflow_capability(
    matrix: &CompleteWorkflowCapabilityMatrix,
    family: Option<WorkflowCapabilityFamily>,
    deployment: Option<PrimaveraTargetDeployment>,
    action: Option<CapabilityActionKind>,
) -> Vec<&WorkflowCapabilityEntry> {
    matrix
        .entries
        .iter()
        .filter(|e| {
            family.is_none_or(|f| e.family == f)
                && deployment.is_none_or(|d| e.deployment == d)
                && action.is_none_or(|a| e.action == a)
        })
        .collect()
}
