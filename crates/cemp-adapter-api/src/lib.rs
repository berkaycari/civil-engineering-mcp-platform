//! # CEMP Adapter API
//!
//! Formal contracts, capability definitions, permission scopes, worker IPC protocol,
//! and the 7-level evidence-based verification model for CEMP multi-language workers.
//!
//! ## Protocol Versioning and Migration (M4.1)
//!
//! M4.1 introduces the formally versioned JSON Lines worker protocol in [`protocol`]
//! ([`WorkerMessageEnvelope`], [`WorkerDescriptor`], [`CapabilityContract`],
//! [`VersionedOperationRequest`], [`VersionedOperationResponse`], [`OperationState`]).
//!
//! The M1 baseline types ([`AdapterContract`], [`Capability`], [`WorkerRequest`],
//! [`WorkerResponse`], [`OperationStatus`]) are preserved unchanged for backward
//! serialized payload compatibility with existing M1–M3 contract tests. All live M4+
//! worker processes and the host runtime in `apps/cemp-mcp/src/workers/` use the
//! versioned [`protocol`] envelopes exclusively.

pub mod catalog;
pub mod containment;
pub mod preflight;
pub mod protocol;
pub mod supervision;
pub mod transport;
pub mod workflow_matrix;

pub use catalog::{
    parse_permission_scope, McpProfile, OperationDescriptor, ProfileSummary,
    ProfileTokenBudgetMetrics, ToolCatalogMetadata, ToolRiskClass,
};
pub use containment::{prepare_std_command, ProcessContainmentGuard};
pub use preflight::{
    evaluate_task_preflight, resume_workflow_with_decisions, ActionableNextStep,
    BatchedDecisionRequest, BlockerReasonCode, PartialProgressSummary, ResumableWorkflowToken,
    TaskPreflightReport, TaskPreflightRequest,
};
pub use protocol::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
pub use supervision::*;
use thiserror::Error;
pub use transport::*;
pub use workflow_matrix::{
    deterministic_fixture_sha256, fold_turkish_ascii, WorkflowCapabilityMatrix,
    WorkflowCapabilityMatrixSummary, WorkflowEvidenceLevel, WorkflowExecutionMode,
    WorkflowFixtureRecord, WorkflowOutcomeEntry,
};

#[derive(Error, Debug, PartialEq, Eq)]
pub enum AdapterError {
    #[error("Adapter permission denied: required {required:?}, current {granted:?}")]
    PermissionDenied {
        required: PermissionScope,
        granted: PermissionScope,
    },
    #[error("Operation timed out with unknown state. Application reconciliation required.")]
    TimeoutUncertainState,
    #[error("Target application not available or not installed: {0}")]
    ApplicationUnavailable(String),
    #[error("Precondition failed: expected revision {expected}, actual revision {actual}")]
    RevisionMismatch { expected: u64, actual: u64 },
    #[error("Adapter execution failed: {0}")]
    ExecutionFailed(String),
}

/// Strict 7-level verification model.
/// Verification is NOT a simple boolean. An API returning 0/success does NOT equal engineering correctness.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum VerificationLevel {
    /// Documented in official API or vendor docs; no runtime test performed yet.
    Documented = 1,
    /// Function/symbol discovered in installed runtime assembly or COM typelib.
    Discovered = 2,
    /// Called at least once and raw response was captured.
    Called = 3,
    /// API returned explicit success code matching documented vendor semantics.
    ApiSuccess = 4,
    /// Input/Output schema and ByRef array layouts passed automated contract test.
    ContractVerified = 5,
    /// End-to-end multi-step workflow succeeded with read-back verification on disk.
    WorkflowVerified = 6,
    /// Verified against an independent reference calculation or certified engineering review.
    EngineeringChecked = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PermissionScope {
    /// Safe inspection, reading properties and entities
    ReadOnly,
    /// Generates diff/plan without modifying target model or file
    MutationPreview,
    /// Applies pre-approved modifications to model or drawing
    MutationApply,
    /// Deletes entities, overrides user settings, or closes application
    Destructive,
    /// Launches finite element or computational analysis
    AnalysisRun,
    /// Generates final deliverables (stamped DXF, Excel schedule, reports)
    DeliverableExport,
}

/// Multi-language worker runtime environment
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerRuntime {
    /// Native Rust worker
    Rust,
    /// Python 3.10+ worker (Scientific computing, NumPy, SciPy, comtypes)
    Python,
    /// .NET 8 / C# worker (Windows CSI OAPI, AutoCAD .NET)
    DotNet,
    /// External standalone executable
    ExternalProcess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApplicationTarget {
    AutoCad { version_hint: Option<String> },
    HeadlessDxf,
    Sap2000 { version_hint: Option<String> },
    Rfem { version_hint: Option<String> },
    Excel,
    Generic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub name: String,
    pub description: String,
    pub permission: PermissionScope,
    pub requires_approval: bool,
    pub supports_preview: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterContract {
    pub name: String,
    pub version: String,
    pub runtime: WorkerRuntime,
    pub target: ApplicationTarget,
    pub supported_platforms: Vec<String>,
    pub capabilities: Vec<Capability>,
}

// -----------------------------------------------------------------------------
// Language-Agnostic Worker IPC Protocol
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub correlation_id: String,
    pub capability: String,
    pub permission: PermissionScope,
    pub revision_precondition: Option<u64>,
    pub timeout_ms: u64,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerResponse {
    pub correlation_id: String,
    pub status: OperationStatus,
    pub data: Option<serde_json::Value>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub warnings: Vec<String>,
    pub verification_level: VerificationLevel,
    pub evidence_sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperationStatus {
    Success,
    Failed,
    /// Crucial for COM/network workers: timed out while worker might still be mutating model.
    UncertainTimeout,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationResult<T> {
    pub status: OperationStatus,
    pub data: Option<T>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub warnings: Vec<String>,
    pub verification_level: VerificationLevel,
    pub evidence_sha256: Option<String>,
}

impl<T> OperationResult<T> {
    pub fn success(data: T, level: VerificationLevel) -> Self {
        Self {
            status: OperationStatus::Success,
            data: Some(data),
            error_code: None,
            error_message: None,
            warnings: Vec::new(),
            verification_level: level,
            evidence_sha256: None,
        }
    }

    pub fn failed(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: OperationStatus::Failed,
            data: None,
            error_code: Some(code.into()),
            error_message: Some(message.into()),
            warnings: Vec::new(),
            verification_level: VerificationLevel::Documented,
            evidence_sha256: None,
        }
    }

    pub fn timeout_uncertain() -> Self {
        Self {
            status: OperationStatus::UncertainTimeout,
            data: None,
            error_code: Some("ERR_TIMEOUT_UNCERTAIN".into()),
            error_message: Some("Worker operation timed out. External state uncertain.".into()),
            warnings: vec!["Do not retry destructive mutation without state reconciliation".into()],
            verification_level: VerificationLevel::Called,
            evidence_sha256: None,
        }
    }
}
