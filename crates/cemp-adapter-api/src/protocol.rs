//! Versioned, language-agnostic worker protocol, capability contracts,
//! handshake negotiation, and operation state model (M4.1).
//!
//! This module contains pure data contracts and validation rules with zero
//! dependencies on OS processes, Tokio, COM, .NET, Python, or CAD/CAE SDKs.

use crate::{ApplicationTarget, PermissionScope, VerificationLevel, WorkerRuntime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

/// Canonical identifier for the CEMP stdio JSON Lines worker IPC protocol.
pub const CEMP_WORKER_PROTOCOL_ID: &str = "cemp.worker.ipc";

/// Current host protocol major version.
pub const CURRENT_PROTOCOL_MAJOR: u16 = 1;

/// Current host protocol minor version.
pub const CURRENT_PROTOCOL_MINOR: u16 = 1;

/// Negotiable feature identifying v1.1 artifact-file reference transport for large payloads.
pub const FEATURE_ARTIFACT_TRANSPORT_V1: &str = "cemp.artifact_transport.v1";

/// Maximum default byte limit for a single transported artifact file (64 MiB).
pub const DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES: u64 = 64 * 1024 * 1024;

/// Default maximum frame size in bytes for a single JSON Lines message (1 MiB).
pub const DEFAULT_MAX_IPC_FRAME_BYTES: usize = 1024 * 1024;

/// Hard upper ceiling on configurable IPC frame size (16 MiB).
pub const MAX_ALLOWED_IPC_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Maximum length of a worker, capability, operation, or correlation identifier.
pub const MAX_IDENTIFIER_LEN: usize = 128;

// -----------------------------------------------------------------------------
// Validation & Protocol Errors
// -----------------------------------------------------------------------------

#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProtocolValidationError {
    #[error("Invalid protocol identifier '{0}'; expected '{CEMP_WORKER_PROTOCOL_ID}'")]
    InvalidProtocolId(String),

    #[error("Invalid protocol version range: min_minor ({min_minor}) > max_minor ({max_minor})")]
    InvalidVersionRange { min_minor: u16, max_minor: u16 },

    #[error(
        "Incompatible protocol major version: host supports {host_major}.x, worker declared {worker_major}.x"
    )]
    IncompatibleMajorVersion { host_major: u16, worker_major: u16 },

    #[error(
        "Incompatible protocol minor version range for major {major}: host [{host_min}..={host_max}], worker [{worker_min}..={worker_max}]"
    )]
    IncompatibleMinorVersionRange {
        major: u16,
        host_min: u16,
        host_max: u16,
        worker_min: u16,
        worker_max: u16,
    },

    #[error("Unsupported required protocol feature: '{0}'")]
    UnsupportedRequiredFeature(String),

    #[error("Unsupported required message extension: '{0}'")]
    UnsupportedRequiredExtension(String),

    #[error("Invalid identifier for {field}: '{value}' ({reason})")]
    InvalidIdentifier {
        field: String,
        value: String,
        reason: String,
    },

    #[error("Operation ID and correlation ID must be distinct (both were '{0}')")]
    IdenticalOperationAndCorrelationId(String),

    #[error("Missing required operation_id for operation-scoped message kind '{0}'")]
    MissingOperationId(String),

    #[error("Invalid worker descriptor: {0}")]
    InvalidWorkerDescriptor(String),

    #[error("Invalid capability contract '{capability_id}': {reason}")]
    InvalidCapabilityContract {
        capability_id: String,
        reason: String,
    },

    #[error("Duplicate capability '{0}' in capability set")]
    DuplicateCapability(String),

    #[error(
        "Worker advertised capability '{0}' which is not allowed by the trusted host registry"
    )]
    UnregisteredCapability(String),

    #[error(
        "Capability '{capability_id}' attempted privilege escalation or contract mismatch: {reason}"
    )]
    CapabilityContractMismatch {
        capability_id: String,
        reason: String,
    },

    #[error(
        "Worker identity mismatch: expected '{}' ({:?} -> {:?}), got '{}' ({:?} -> {:?})",
        .0.expected_id,
        .0.expected_runtime,
        .0.expected_target,
        .0.actual_id,
        .0.actual_runtime,
        .0.actual_target
    )]
    WorkerIdentityMismatch(Box<WorkerIdentityMismatchDetails>),

    #[error("Platform '{os}/{arch}' is not supported by worker '{worker_id}'")]
    UnsupportedPlatform {
        worker_id: String,
        os: SupportedOs,
        arch: SupportedArch,
    },

    #[error("IPC frame size {actual_bytes} bytes exceeds maximum allowed {max_bytes} bytes")]
    FrameTooLarge {
        actual_bytes: usize,
        max_bytes: usize,
    },

    #[error("IPC frame must be a single non-empty UTF-8 line without embedded newlines")]
    InvalidFrameLineFormat,

    #[error("Malformed JSON protocol message: {0}")]
    MalformedJson(String),

    #[error("Invalid operation request: {0}")]
    InvalidOperationRequest(String),

    #[error("Invalid operation response: {0}")]
    InvalidOperationResponse(String),

    #[error("Invalid artifact transport reference: {0}")]
    InvalidArtifactReference(String),
}

/// Boxed payload for `ProtocolValidationError::WorkerIdentityMismatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerIdentityMismatchDetails {
    pub expected_id: String,
    pub expected_runtime: WorkerRuntime,
    pub expected_target: ApplicationTarget,
    pub actual_id: String,
    pub actual_runtime: WorkerRuntime,
    pub actual_target: ApplicationTarget,
}

// -----------------------------------------------------------------------------
// 3.1 Protocol Versioning & Negotiation
// -----------------------------------------------------------------------------

/// Exact semantic version of the CEMP worker protocol carried on every envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolVersion {
    pub protocol_id: String,
    pub major: u16,
    pub minor: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_meta: Option<String>,
}

impl ProtocolVersion {
    pub fn current() -> Self {
        Self {
            protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
            major: CURRENT_PROTOCOL_MAJOR,
            minor: CURRENT_PROTOCOL_MINOR,
            patch: Some(0),
            revision_meta: None,
        }
    }

    pub fn new(major: u16, minor: u16) -> Self {
        Self {
            protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
            major,
            minor,
            patch: None,
            revision_meta: None,
        }
    }

    pub fn validate(&self) -> Result<(), ProtocolValidationError> {
        if self.protocol_id != CEMP_WORKER_PROTOCOL_ID {
            return Err(ProtocolValidationError::InvalidProtocolId(
                self.protocol_id.clone(),
            ));
        }
        if self.major == 0 {
            return Err(ProtocolValidationError::IncompatibleMajorVersion {
                host_major: CURRENT_PROTOCOL_MAJOR,
                worker_major: 0,
            });
        }
        if let Some(meta) = &self.revision_meta {
            if meta.trim().is_empty() || meta.len() > MAX_IDENTIFIER_LEN {
                return Err(ProtocolValidationError::InvalidIdentifier {
                    field: "revision_meta".into(),
                    value: meta.clone(),
                    reason: "must be non-empty and within length bounds".into(),
                });
            }
        }
        Ok(())
    }
}

/// Supported protocol minor version range within a single major version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolVersionRange {
    pub protocol_id: String,
    pub major: u16,
    pub min_minor: u16,
    pub max_minor: u16,
}

impl ProtocolVersionRange {
    pub fn current_host_range() -> Self {
        Self {
            protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
            major: CURRENT_PROTOCOL_MAJOR,
            min_minor: 0,
            max_minor: CURRENT_PROTOCOL_MINOR,
        }
    }

    pub fn new(major: u16, min_minor: u16, max_minor: u16) -> Self {
        Self {
            protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
            major,
            min_minor,
            max_minor,
        }
    }

    pub fn validate(&self) -> Result<(), ProtocolValidationError> {
        if self.protocol_id != CEMP_WORKER_PROTOCOL_ID {
            return Err(ProtocolValidationError::InvalidProtocolId(
                self.protocol_id.clone(),
            ));
        }
        if self.major == 0 {
            return Err(ProtocolValidationError::IncompatibleMajorVersion {
                host_major: CURRENT_PROTOCOL_MAJOR,
                worker_major: 0,
            });
        }
        if self.min_minor > self.max_minor {
            return Err(ProtocolValidationError::InvalidVersionRange {
                min_minor: self.min_minor,
                max_minor: self.max_minor,
            });
        }
        Ok(())
    }

    pub fn contains(&self, version: &ProtocolVersion) -> bool {
        self.protocol_id == version.protocol_id
            && self.major == version.major
            && version.minor >= self.min_minor
            && version.minor <= self.max_minor
    }
}

/// Result of negotiating protocol version and required features between host and worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NegotiatedProtocol {
    pub selected_version: ProtocolVersion,
    pub enabled_features: Vec<String>,
}

/// Negotiates a mutually compatible protocol version and validates required features.
///
/// Rules:
/// 1. Both ranges must be valid and identify `cemp.worker.ipc`.
/// 2. Major versions must match exactly.
/// 3. Minor version ranges must overlap; the highest mutually supported minor version is selected.
/// 4. Every feature in `worker_required_features` must be present in `host_supported_features`.
pub fn negotiate_protocol_version(
    host_range: &ProtocolVersionRange,
    worker_range: &ProtocolVersionRange,
    host_supported_features: &[String],
    worker_required_features: &[String],
) -> Result<NegotiatedProtocol, ProtocolValidationError> {
    host_range.validate()?;
    worker_range.validate()?;

    if host_range.major != worker_range.major {
        return Err(ProtocolValidationError::IncompatibleMajorVersion {
            host_major: host_range.major,
            worker_major: worker_range.major,
        });
    }

    let overlap_min = host_range.min_minor.max(worker_range.min_minor);
    let overlap_max = host_range.max_minor.min(worker_range.max_minor);

    if overlap_min > overlap_max {
        return Err(ProtocolValidationError::IncompatibleMinorVersionRange {
            major: host_range.major,
            host_min: host_range.min_minor,
            host_max: host_range.max_minor,
            worker_min: worker_range.min_minor,
            worker_max: worker_range.max_minor,
        });
    }

    let host_features: HashSet<&str> = host_supported_features.iter().map(String::as_str).collect();
    let mut enabled_features = Vec::new();
    for req in worker_required_features {
        validate_identifier("required_feature", req)?;
        if !host_features.contains(req.as_str()) {
            return Err(ProtocolValidationError::UnsupportedRequiredFeature(
                req.clone(),
            ));
        }
        if !enabled_features.contains(req) {
            enabled_features.push(req.clone());
        }
    }

    Ok(NegotiatedProtocol {
        selected_version: ProtocolVersion::new(host_range.major, overlap_max),
        enabled_features,
    })
}

// -----------------------------------------------------------------------------
// 3.2 Worker Identity, Platform Constraints & Descriptor
// -----------------------------------------------------------------------------

/// Supported operating systems for worker execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SupportedOs {
    Windows,
    Linux,
    MacOs,
}

impl SupportedOs {
    pub fn current() -> Option<Self> {
        match std::env::consts::OS {
            "windows" => Some(Self::Windows),
            "linux" => Some(Self::Linux),
            "macos" => Some(Self::MacOs),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::MacOs => "macos",
        }
    }
}

impl std::fmt::Display for SupportedOs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Supported CPU architectures for worker execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SupportedArch {
    X86_64,
    Aarch64,
}

impl SupportedArch {
    pub fn current() -> Option<Self> {
        match std::env::consts::ARCH {
            "x86_64" => Some(Self::X86_64),
            "aarch64" => Some(Self::Aarch64),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }
}

impl std::fmt::Display for SupportedArch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Explicit operating system and architecture tuple.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformConstraint {
    pub os: SupportedOs,
    pub arch: SupportedArch,
}

impl PlatformConstraint {
    pub fn new(os: SupportedOs, arch: SupportedArch) -> Self {
        Self { os, arch }
    }

    pub fn current_host() -> Option<Self> {
        Some(Self {
            os: SupportedOs::current()?,
            arch: SupportedArch::current()?,
        })
    }

    pub fn all_desktop_platforms() -> Vec<Self> {
        vec![
            Self::new(SupportedOs::Windows, SupportedArch::X86_64),
            Self::new(SupportedOs::Windows, SupportedArch::Aarch64),
            Self::new(SupportedOs::Linux, SupportedArch::X86_64),
            Self::new(SupportedOs::Linux, SupportedArch::Aarch64),
            Self::new(SupportedOs::MacOs, SupportedArch::X86_64),
            Self::new(SupportedOs::MacOs, SupportedArch::Aarch64),
        ]
    }
}

/// Startup and concurrency requirements declared by a worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerStartupRequirements {
    /// Whether an external engineering application (e.g. AutoCAD, SAP2000) must be installed.
    pub requires_installed_application: bool,
    /// Optional minimum runtime/SDK version string (e.g. ".NET 8.0", "Python 3.11").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_runtime_version: Option<String>,
    /// True if the worker serializes operations (single-flight STA/COM model).
    pub single_flight_only: bool,
    /// Maximum IPC frame size in bytes supported by the worker.
    pub max_frame_bytes: usize,
}

impl Default for WorkerStartupRequirements {
    fn default() -> Self {
        Self {
            requires_installed_application: false,
            required_runtime_version: None,
            single_flight_only: true,
            max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        }
    }
}

/// Health and availability status of a worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerHealthStatus {
    Healthy {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Degraded {
        reason: String,
    },
    Unavailable {
        reason: String,
    },
}

/// Formal, versioned worker identity and capability descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerDescriptor {
    pub worker_id: String,
    pub display_name: String,
    pub implementation_version: String,
    pub runtime: WorkerRuntime,
    pub target: ApplicationTarget,
    pub supported_platforms: Vec<PlatformConstraint>,
    pub protocol_range: ProtocolVersionRange,
    pub startup_requirements: WorkerStartupRequirements,
    pub capabilities: Vec<CapabilityContract>,
    pub health: WorkerHealthStatus,
}

impl WorkerDescriptor {
    pub fn validate(&self) -> Result<(), ProtocolValidationError> {
        validate_identifier("worker_id", &self.worker_id)?;
        if self.display_name.trim().is_empty() {
            return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                "display_name cannot be empty".into(),
            ));
        }
        if self.implementation_version.trim().is_empty() {
            return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                "implementation_version cannot be empty".into(),
            ));
        }
        if self.supported_platforms.is_empty() {
            return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                "supported_platforms cannot be empty".into(),
            ));
        }
        self.protocol_range.validate()?;

        if self.startup_requirements.max_frame_bytes == 0
            || self.startup_requirements.max_frame_bytes > MAX_ALLOWED_IPC_FRAME_BYTES
        {
            return Err(ProtocolValidationError::InvalidWorkerDescriptor(format!(
                "startup_requirements.max_frame_bytes ({}) must be between 1 and {}",
                self.startup_requirements.max_frame_bytes, MAX_ALLOWED_IPC_FRAME_BYTES
            )));
        }

        // Application target vs runtime & platform sanity rules:
        // Live AutoCAD, SAP2000, and RFEM workers require Windows.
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
            return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                "Live AutoCAD, SAP2000, and RFEM application targets are Windows-only".into(),
            ));
        }

        let mut seen_caps = HashSet::new();
        for cap in &self.capabilities {
            cap.validate()?;
            if !seen_caps.insert(cap.id.clone()) {
                return Err(ProtocolValidationError::DuplicateCapability(cap.id.clone()));
            }
        }

        Ok(())
    }

    pub fn supports_platform(&self, platform: PlatformConstraint) -> bool {
        self.supported_platforms.contains(&platform)
    }
}

// -----------------------------------------------------------------------------
// 3.3 Capability Contract & Effective Capability Negotiation
// -----------------------------------------------------------------------------

/// Classification of operation side-effects and idempotency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdempotencyClassification {
    /// Pure inspection/query with no external mutation.
    IdempotentReadOnly,
    /// Mutation that converges to the same target state if repeated with identical revision preconditions.
    IdempotentMutation,
    /// Mutation that creates, deletes, or modifies external state non-idempotently.
    NonIdempotentMutation,
    /// Computational or finite-element solver run with external model/file side-effects.
    NonIdempotentAnalysis,
}

impl IdempotencyClassification {
    /// Returns true if an interrupted/timed-out execution may have caused external side-effects.
    pub fn may_have_external_side_effects(&self) -> bool {
        !matches!(self, Self::IdempotentReadOnly)
    }
}

/// Classification of retry safety for a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryClassification {
    /// Never automatically retry on timeout, crash, or transport failure.
    NeverRetryAutomatically,
    /// Read-only health/inspection check that may be retried only under an explicit safe policy.
    SafeReadOnlyRetry,
    /// Requires explicit operation reconciliation before any retry decision.
    ReconciliationRequiredBeforeRetry,
}

/// Formal capability contract with permission, approval, schema, and retry rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityContract {
    pub id: String,
    pub description: String,
    pub required_permission: PermissionScope,
    pub requires_approval: bool,
    pub supports_preview: bool,
    pub input_schema_id: String,
    pub output_schema_id: String,
    pub idempotency: IdempotencyClassification,
    pub retry_policy: RetryClassification,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platform_constraints: Vec<PlatformConstraint>,
}

impl CapabilityContract {
    pub fn validate(&self) -> Result<(), ProtocolValidationError> {
        validate_identifier("capability.id", &self.id)?;
        if self.description.trim().is_empty() {
            return Err(ProtocolValidationError::InvalidCapabilityContract {
                capability_id: self.id.clone(),
                reason: "description cannot be empty".into(),
            });
        }
        validate_identifier("capability.input_schema_id", &self.input_schema_id)?;
        validate_identifier("capability.output_schema_id", &self.output_schema_id)?;

        // Consequential mutations MUST require explicit human approval.
        if matches!(
            self.required_permission,
            PermissionScope::MutationApply
                | PermissionScope::Destructive
                | PermissionScope::DeliverableExport
        ) && !self.requires_approval
        {
            return Err(ProtocolValidationError::InvalidCapabilityContract {
                capability_id: self.id.clone(),
                reason: format!(
                    "permission scope {:?} requires requires_approval = true",
                    self.required_permission
                ),
            });
        }

        // Non-ReadOnly permissions cannot claim IdempotentReadOnly or SafeReadOnlyRetry.
        if self.required_permission != PermissionScope::ReadOnly {
            if self.idempotency == IdempotencyClassification::IdempotentReadOnly {
                return Err(ProtocolValidationError::InvalidCapabilityContract {
                    capability_id: self.id.clone(),
                    reason: format!(
                        "non-ReadOnly permission {:?} cannot be classified as IdempotentReadOnly",
                        self.required_permission
                    ),
                });
            }
            if self.retry_policy == RetryClassification::SafeReadOnlyRetry {
                return Err(ProtocolValidationError::InvalidCapabilityContract {
                    capability_id: self.id.clone(),
                    reason: format!(
                        "non-ReadOnly permission {:?} cannot use SafeReadOnlyRetry",
                        self.required_permission
                    ),
                });
            }
        }

        Ok(())
    }

    pub fn supports_platform(&self, platform: PlatformConstraint) -> bool {
        self.platform_constraints.is_empty() || self.platform_constraints.contains(&platform)
    }

    /// Returns true if a timeout or crash during this capability's execution leaves external state uncertain.
    pub fn timeout_produces_uncertainty(&self) -> bool {
        self.required_permission != PermissionScope::ReadOnly
            || self.idempotency.may_have_external_side_effects()
    }
}

/// Checks whether `granted` permission scope satisfies `required` permission scope.
///
/// Permission scopes in CEMP are purpose-specific, not a blind linear hierarchy where
/// `AnalysisRun` implies `Destructive`. Each non-ReadOnly scope grants its exact scope
/// (plus `ReadOnly` and `MutationPreview` where appropriate for `MutationApply`).
pub fn permission_scope_satisfies(granted: PermissionScope, required: PermissionScope) -> bool {
    if granted == required {
        return true;
    }
    matches!(
        (granted, required),
        (PermissionScope::MutationPreview, PermissionScope::ReadOnly)
            | (PermissionScope::MutationApply, PermissionScope::ReadOnly)
            | (
                PermissionScope::MutationApply,
                PermissionScope::MutationPreview
            )
            | (PermissionScope::Destructive, PermissionScope::ReadOnly)
            | (
                PermissionScope::Destructive,
                PermissionScope::MutationPreview
            )
            | (PermissionScope::Destructive, PermissionScope::MutationApply)
            | (PermissionScope::AnalysisRun, PermissionScope::ReadOnly)
            | (
                PermissionScope::DeliverableExport,
                PermissionScope::ReadOnly
            )
    )
}

/// Computes the effective negotiated capability set as the strict intersection of:
/// 1. The trusted host registry's allowed capabilities.
/// 2. The worker's advertised capabilities.
/// 3. The current host platform.
///
/// Rejects:
/// - Duplicate capabilities in either set.
/// - Any capability advertised by the worker that is not in the host allowlist.
/// - Any attempt by the worker to escalate permission scope, weaken approval requirements,
///   weaken idempotency/retry classifications, or alter input/output schemas.
pub fn negotiate_capabilities(
    host_allowed: &[CapabilityContract],
    worker_advertised: &[CapabilityContract],
    host_platform: PlatformConstraint,
) -> Result<Vec<CapabilityContract>, ProtocolValidationError> {
    let mut host_map = BTreeMap::new();
    for cap in host_allowed {
        cap.validate()?;
        if host_map.insert(cap.id.clone(), cap).is_some() {
            return Err(ProtocolValidationError::DuplicateCapability(cap.id.clone()));
        }
    }

    let mut seen_worker = HashSet::new();
    let mut negotiated = Vec::new();

    for worker_cap in worker_advertised {
        worker_cap.validate()?;
        if !seen_worker.insert(worker_cap.id.clone()) {
            return Err(ProtocolValidationError::DuplicateCapability(
                worker_cap.id.clone(),
            ));
        }

        let Some(host_cap) = host_map.get(&worker_cap.id) else {
            return Err(ProtocolValidationError::UnregisteredCapability(
                worker_cap.id.clone(),
            ));
        };

        // Prevent permission escalation or contract tampering
        if worker_cap.required_permission != host_cap.required_permission {
            return Err(ProtocolValidationError::CapabilityContractMismatch {
                capability_id: worker_cap.id.clone(),
                reason: format!(
                    "worker declared permission {:?}, but host contract requires {:?}",
                    worker_cap.required_permission, host_cap.required_permission
                ),
            });
        }

        if host_cap.requires_approval && !worker_cap.requires_approval {
            return Err(ProtocolValidationError::CapabilityContractMismatch {
                capability_id: worker_cap.id.clone(),
                reason: "worker attempted to disable mandatory approval requirement".into(),
            });
        }

        if worker_cap.input_schema_id != host_cap.input_schema_id
            || worker_cap.output_schema_id != host_cap.output_schema_id
        {
            return Err(ProtocolValidationError::CapabilityContractMismatch {
                capability_id: worker_cap.id.clone(),
                reason: format!(
                    "schema mismatch: worker ({} -> {}), host ({} -> {})",
                    worker_cap.input_schema_id,
                    worker_cap.output_schema_id,
                    host_cap.input_schema_id,
                    host_cap.output_schema_id
                ),
            });
        }

        if worker_cap.idempotency != host_cap.idempotency
            || worker_cap.retry_policy != host_cap.retry_policy
        {
            return Err(ProtocolValidationError::CapabilityContractMismatch {
                capability_id: worker_cap.id.clone(),
                reason: "worker idempotency or retry classification does not match host contract"
                    .into(),
            });
        }

        // Effective capability set includes only capabilities supported on current host platform
        if host_cap.supports_platform(host_platform) && worker_cap.supports_platform(host_platform)
        {
            negotiated.push((*host_cap).clone());
        }
    }

    Ok(negotiated)
}

// -----------------------------------------------------------------------------
// 3.5 Explicit Operation State Model
// -----------------------------------------------------------------------------

/// Explicit lifecycle state of an individual worker engineering operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    Accepted,
    Running,
    Succeeded,
    Failed,
    CancellationRequested,
    Cancelled,
    TimedOut,
    Uncertain,
    ReconciliationRequired,
}

impl OperationState {
    /// Returns true if the operation has reached a definite, known terminal outcome.
    pub fn is_terminal_known(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }

    /// Returns true if the operation is still actively executing or awaiting cancellation.
    pub fn is_in_flight(self) -> bool {
        matches!(
            self,
            Self::Accepted | Self::Running | Self::CancellationRequested
        )
    }

    /// Returns true if external state may have been mutated and must be reconciled.
    pub fn requires_reconciliation(self) -> bool {
        matches!(self, Self::Uncertain | Self::ReconciliationRequired)
    }

    /// Returns the appropriate state when a timeout or unexpected disconnect occurs.
    ///
    /// A timeout is NOT automatically a failure: if the capability may have performed
    /// an external mutation or analysis, the outcome is `Uncertain`.
    pub fn on_timeout_or_disconnect(capability: &CapabilityContract) -> Self {
        if capability.timeout_produces_uncertainty() {
            Self::Uncertain
        } else {
            Self::TimedOut
        }
    }
}

// -----------------------------------------------------------------------------
// 3.4 Versioned Message Envelopes (JSON Lines over stdio)
// -----------------------------------------------------------------------------

/// Structured error reported by a worker or the IPC protocol layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredWorkerError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl StructuredWorkerError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
            details: None,
        }
    }
}

/// Project, revision, and workspace preconditions attached to an operation request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_artifact_path: Option<String>,
}

/// Host-authorized permission and human approval context for an operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionContext {
    pub granted_scope: PermissionScope,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_reference: Option<String>,
}

/// Deadline and cancellation grace parameters for an operation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationDeadline {
    pub timeout_ms: u64,
    pub cancellation_grace_ms: u64,
}

/// Host handshake initiation sent to the worker upon startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostHandshakePayload {
    pub expected_worker_id: String,
    pub host_protocol_range: ProtocolVersionRange,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_features: Vec<String>,
    pub max_frame_bytes: usize,
}

/// Worker hello/handshake request declaring identity, protocol range, and capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerHelloPayload {
    pub descriptor: WorkerDescriptor,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_features: Vec<String>,
}

/// Host handshake acceptance confirming negotiated version and effective capability IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostHandshakeResponsePayload {
    pub worker_id: String,
    pub negotiated_version: ProtocolVersion,
    pub effective_capabilities: Vec<String>,
    pub max_frame_bytes: usize,
}

/// Explicit handshake rejection payload sent before closing an incompatible worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandshakeRejectionPayload {
    pub reason_code: String,
    pub message: String,
}

/// Health/status query sent by the host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthQueryPayload {
    #[serde(default)]
    pub include_diagnostics: bool,
}

/// Health/status response returned by the worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthResponsePayload {
    pub worker_id: String,
    pub health: WorkerHealthStatus,
    pub active_operations: usize,
}

/// Direction of a large-payload artifact reference in `cemp.worker.ipc` v1.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactTransportDirection {
    HostInputToWorker,
    WorkerOutputToHost,
}

/// Integrity-verified file reference carried inline inside `cemp.worker.ipc` v1.1 frames
/// when engineering payloads exceed bounded NDJSON inline transport limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactFileRef {
    pub artifact_id: String,
    pub media_type: String,
    pub relative_path: String,
    pub byte_length: u64,
    pub sha256: String,
    pub direction: ArtifactTransportDirection,
    pub request_operation_id: String,
}

impl ArtifactFileRef {
    pub fn validate(
        &self,
        expected_direction: ArtifactTransportDirection,
        expected_operation_id: &str,
    ) -> Result<(), ProtocolValidationError> {
        validate_identifier("artifact_id", &self.artifact_id)?;
        validate_identifier("request_operation_id", &self.request_operation_id)?;
        if self.direction != expected_direction {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "artifact '{}' has direction {:?}, expected {:?}",
                self.artifact_id, self.direction, expected_direction
            )));
        }
        if self.request_operation_id != expected_operation_id {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "artifact '{}' is bound to operation '{}', expected '{}'",
                self.artifact_id, self.request_operation_id, expected_operation_id
            )));
        }
        if self.media_type.trim().is_empty() || self.media_type.len() > MAX_IDENTIFIER_LEN {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "artifact '{}' has invalid media_type '{}'",
                self.artifact_id, self.media_type
            )));
        }
        validate_safe_relative_artifact_path(&self.relative_path)?;
        validate_sha256_hex(&self.sha256)?;
        Ok(())
    }
}

/// Host-authorized destination slot where a worker may write a large response artifact (`v1.1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedOutputSlot {
    pub artifact_id: String,
    pub media_type: String,
    pub relative_path: String,
    pub max_byte_length: u64,
}

impl AuthorizedOutputSlot {
    pub fn validate(&self) -> Result<(), ProtocolValidationError> {
        validate_identifier("artifact_id", &self.artifact_id)?;
        if self.media_type.trim().is_empty() || self.media_type.len() > MAX_IDENTIFIER_LEN {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "output slot '{}' has invalid media_type '{}'",
                self.artifact_id, self.media_type
            )));
        }
        if self.max_byte_length == 0 {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "output slot '{}' must have max_byte_length > 0",
                self.artifact_id
            )));
        }
        validate_safe_relative_artifact_path(&self.relative_path)?;
        Ok(())
    }
}

/// Validates that a relative artifact path is non-empty, contains no parent traversal (`..`),
/// no root/drive prefix, and no NUL bytes.
pub fn validate_safe_relative_artifact_path(rel: &str) -> Result<(), ProtocolValidationError> {
    if rel.trim().is_empty() || rel.contains('\0') {
        return Err(ProtocolValidationError::InvalidArtifactReference(
            "artifact relative_path cannot be empty or contain NUL".into(),
        ));
    }
    if rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') {
        return Err(ProtocolValidationError::InvalidArtifactReference(format!(
            "artifact relative_path '{}' must be strictly relative without drive prefix",
            rel
        )));
    }
    for segment in rel.split(['/', '\\']) {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(ProtocolValidationError::InvalidArtifactReference(format!(
                "artifact relative_path '{}' contains disallowed segment '{}'",
                rel, segment
            )));
        }
    }
    Ok(())
}

/// Validates a 64-character lowercase hexadecimal SHA-256 digest.
pub fn validate_sha256_hex(digest: &str) -> Result<(), ProtocolValidationError> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(ProtocolValidationError::InvalidArtifactReference(format!(
            "invalid sha256 digest '{}'; expected 64 lowercase hex characters",
            digest
        )));
    }
    Ok(())
}

/// Versioned worker operation request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionedOperationRequest {
    pub capability_id: String,
    pub operation_context: OperationContext,
    pub permission_context: PermissionContext,
    pub deadline: OperationDeadline,
    pub payload: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_root: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_artifacts: Vec<ArtifactFileRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_slots: Vec<AuthorizedOutputSlot>,
}

/// Versioned worker operation response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionedOperationResponse {
    pub capability_id: String,
    pub state: OperationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<StructuredWorkerError>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub verification_level: VerificationLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_artifacts: Vec<ArtifactFileRef>,
}

/// Non-terminal operation progress notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationProgressPayload {
    pub capability_id: String,
    pub state: OperationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_complete: Option<u8>,
    pub message: String,
}

/// Request to cancel an in-flight operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancellationRequestPayload {
    pub reason: String,
}

/// Worker acknowledgement of a cancellation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancellationAckPayload {
    pub state: OperationState,
    pub external_side_effects_possible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Query to reconcile the status of a previous logical operation by `operation_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationStatusQueryPayload {
    pub capability_id: String,
}

/// Worker response reporting the known or uncertain state of a queried operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationStatusResponsePayload {
    pub capability_id: String,
    pub state: OperationState,
    pub verification_level: VerificationLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Graceful shutdown request sent by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShutdownRequestPayload {
    pub reason: String,
    pub grace_period_ms: u64,
}

/// Graceful shutdown acknowledgement sent by the worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShutdownAckPayload {
    pub worker_id: String,
    pub clean_exit: bool,
}

/// Tagged message variants for the versioned JSON Lines protocol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "snake_case")]
pub enum WorkerMessage {
    HostHandshake(HostHandshakePayload),
    WorkerHello(WorkerHelloPayload),
    HostHandshakeResponse(HostHandshakeResponsePayload),
    HandshakeRejection(HandshakeRejectionPayload),
    HealthQuery(HealthQueryPayload),
    HealthResponse(HealthResponsePayload),
    OperationRequest(VersionedOperationRequest),
    OperationResponse(VersionedOperationResponse),
    OperationProgress(OperationProgressPayload),
    CancellationRequest(CancellationRequestPayload),
    CancellationAck(CancellationAckPayload),
    OperationStatusQuery(OperationStatusQueryPayload),
    OperationStatusResponse(OperationStatusResponsePayload),
    ShutdownRequest(ShutdownRequestPayload),
    ShutdownAck(ShutdownAckPayload),
    ProtocolError(StructuredWorkerError),
}

impl WorkerMessage {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::HostHandshake(_) => "host_handshake",
            Self::WorkerHello(_) => "worker_hello",
            Self::HostHandshakeResponse(_) => "host_handshake_response",
            Self::HandshakeRejection(_) => "handshake_rejection",
            Self::HealthQuery(_) => "health_query",
            Self::HealthResponse(_) => "health_response",
            Self::OperationRequest(_) => "operation_request",
            Self::OperationResponse(_) => "operation_response",
            Self::OperationProgress(_) => "operation_progress",
            Self::CancellationRequest(_) => "cancellation_request",
            Self::CancellationAck(_) => "cancellation_ack",
            Self::OperationStatusQuery(_) => "operation_status_query",
            Self::OperationStatusResponse(_) => "operation_status_response",
            Self::ShutdownRequest(_) => "shutdown_request",
            Self::ShutdownAck(_) => "shutdown_ack",
            Self::ProtocolError(_) => "protocol_error",
        }
    }

    pub fn requires_operation_id(&self) -> bool {
        matches!(
            self,
            Self::OperationRequest(_)
                | Self::OperationResponse(_)
                | Self::OperationProgress(_)
                | Self::CancellationRequest(_)
                | Self::CancellationAck(_)
                | Self::OperationStatusQuery(_)
                | Self::OperationStatusResponse(_)
        )
    }
}

/// Top-level versioned envelope for every JSON Lines frame over worker stdio.
///
/// Distinguishes:
/// - `correlation_id`: unique identity of an individual IPC request/response exchange.
/// - `operation_id`: stable identity of a logical engineering operation across progress,
///   cancellation, and reconciliation exchanges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerMessageEnvelope {
    pub protocol_version: ProtocolVersion,
    pub correlation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp_utc: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_extensions: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, serde_json::Value>,
    pub message: WorkerMessage,
}

impl WorkerMessageEnvelope {
    pub fn new(
        correlation_id: impl Into<String>,
        operation_id: Option<String>,
        message: WorkerMessage,
    ) -> Self {
        Self {
            protocol_version: ProtocolVersion::current(),
            correlation_id: correlation_id.into(),
            operation_id,
            timestamp_utc: None,
            required_extensions: Vec::new(),
            extensions: BTreeMap::new(),
            message,
        }
    }

    /// Validates protocol version, identifiers, required extensions, and inner payload semantics.
    pub fn validate(&self, supported_extensions: &[String]) -> Result<(), ProtocolValidationError> {
        self.protocol_version.validate()?;
        validate_identifier("correlation_id", &self.correlation_id)?;

        if let Some(op_id) = &self.operation_id {
            validate_identifier("operation_id", op_id)?;
            if op_id == &self.correlation_id {
                return Err(ProtocolValidationError::IdenticalOperationAndCorrelationId(
                    op_id.clone(),
                ));
            }
        } else if self.message.requires_operation_id() {
            return Err(ProtocolValidationError::MissingOperationId(
                self.message.kind_name().to_string(),
            ));
        }

        for req_ext in &self.required_extensions {
            validate_identifier("required_extension", req_ext)?;
            if !supported_extensions.contains(req_ext) {
                return Err(ProtocolValidationError::UnsupportedRequiredExtension(
                    req_ext.clone(),
                ));
            }
        }

        match &self.message {
            WorkerMessage::HostHandshake(payload) => {
                validate_identifier("expected_worker_id", &payload.expected_worker_id)?;
                payload.host_protocol_range.validate()?;
                if payload.max_frame_bytes == 0
                    || payload.max_frame_bytes > MAX_ALLOWED_IPC_FRAME_BYTES
                {
                    return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                        "invalid max_frame_bytes in HostHandshake".into(),
                    ));
                }
            }
            WorkerMessage::WorkerHello(payload) => {
                payload.descriptor.validate()?;
                if !payload
                    .descriptor
                    .protocol_range
                    .contains(&self.protocol_version)
                {
                    return Err(ProtocolValidationError::IncompatibleMinorVersionRange {
                        major: self.protocol_version.major,
                        host_min: self.protocol_version.minor,
                        host_max: self.protocol_version.minor,
                        worker_min: payload.descriptor.protocol_range.min_minor,
                        worker_max: payload.descriptor.protocol_range.max_minor,
                    });
                }
            }
            WorkerMessage::HostHandshakeResponse(payload) => {
                validate_identifier("worker_id", &payload.worker_id)?;
                payload.negotiated_version.validate()?;
            }
            WorkerMessage::HandshakeRejection(payload) => {
                if payload.reason_code.trim().is_empty() || payload.message.trim().is_empty() {
                    return Err(ProtocolValidationError::InvalidWorkerDescriptor(
                        "handshake rejection requires non-empty reason_code and message".into(),
                    ));
                }
            }
            WorkerMessage::HealthQuery(_) => {}
            WorkerMessage::HealthResponse(payload) => {
                validate_identifier("worker_id", &payload.worker_id)?;
            }
            WorkerMessage::OperationRequest(req) => {
                validate_identifier("capability_id", &req.capability_id)?;
                if req.deadline.timeout_ms == 0 {
                    return Err(ProtocolValidationError::InvalidOperationRequest(
                        "deadline.timeout_ms must be > 0".into(),
                    ));
                }
                if !req.payload.is_object() && !req.payload.is_null() {
                    return Err(ProtocolValidationError::InvalidOperationRequest(
                        "operation request payload must be a JSON object or null".into(),
                    ));
                }
                let op_id = self.operation_id.as_deref().unwrap_or("");
                if (!req.input_artifacts.is_empty() || !req.output_slots.is_empty())
                    && req
                        .artifact_root
                        .as_deref()
                        .is_none_or(|s| s.trim().is_empty())
                {
                    return Err(ProtocolValidationError::InvalidArtifactReference(
                        "artifact_root must be provided when input_artifacts or output_slots are specified".into(),
                    ));
                }
                for input_ref in &req.input_artifacts {
                    input_ref.validate(ArtifactTransportDirection::HostInputToWorker, op_id)?;
                }
                for slot in &req.output_slots {
                    slot.validate()?;
                }
            }
            WorkerMessage::OperationResponse(resp) => {
                validate_identifier("capability_id", &resp.capability_id)?;
                // Workers cannot self-certify WorkflowVerified or EngineeringChecked
                if resp.verification_level >= VerificationLevel::WorkflowVerified {
                    return Err(ProtocolValidationError::InvalidOperationResponse(format!(
                        "worker cannot self-report verification level {:?}; levels >= WorkflowVerified require host readback or independent review",
                        resp.verification_level
                    )));
                }
                if resp.state == OperationState::Failed && resp.error.is_none() {
                    return Err(ProtocolValidationError::InvalidOperationResponse(
                        "OperationState::Failed requires a structured error payload".into(),
                    ));
                }
                let op_id = self.operation_id.as_deref().unwrap_or("");
                for out_ref in &resp.output_artifacts {
                    out_ref.validate(ArtifactTransportDirection::WorkerOutputToHost, op_id)?;
                }
            }
            WorkerMessage::OperationProgress(prog) => {
                validate_identifier("capability_id", &prog.capability_id)?;
                if let Some(pct) = prog.percent_complete {
                    if pct > 100 {
                        return Err(ProtocolValidationError::InvalidOperationResponse(
                            "percent_complete cannot exceed 100".into(),
                        ));
                    }
                }
            }
            WorkerMessage::CancellationRequest(req) => {
                if req.reason.trim().is_empty() {
                    return Err(ProtocolValidationError::InvalidOperationRequest(
                        "cancellation reason cannot be empty".into(),
                    ));
                }
            }
            WorkerMessage::CancellationAck(_) => {}
            WorkerMessage::OperationStatusQuery(q) => {
                validate_identifier("capability_id", &q.capability_id)?;
            }
            WorkerMessage::OperationStatusResponse(r) => {
                validate_identifier("capability_id", &r.capability_id)?;
                if r.verification_level >= VerificationLevel::WorkflowVerified {
                    return Err(ProtocolValidationError::InvalidOperationResponse(format!(
                        "worker status response cannot self-report verification level {:?}",
                        r.verification_level
                    )));
                }
            }
            WorkerMessage::ShutdownRequest(req) => {
                if req.reason.trim().is_empty() {
                    return Err(ProtocolValidationError::InvalidOperationRequest(
                        "shutdown reason cannot be empty".into(),
                    ));
                }
            }
            WorkerMessage::ShutdownAck(ack) => {
                validate_identifier("worker_id", &ack.worker_id)?;
            }
            WorkerMessage::ProtocolError(err) => {
                if err.code.trim().is_empty() || err.message.trim().is_empty() {
                    return Err(ProtocolValidationError::InvalidOperationResponse(
                        "protocol_error requires non-empty code and message".into(),
                    ));
                }
            }
        }

        Ok(())
    }

    /// Serializes the envelope as a bounded single-line JSON Lines frame (with trailing `\n`).
    pub fn to_jsonl_frame(
        &self,
        max_frame_bytes: usize,
    ) -> Result<String, ProtocolValidationError> {
        self.validate(&[])?;
        let mut line = serde_json::to_string(self)
            .map_err(|e| ProtocolValidationError::MalformedJson(e.to_string()))?;
        if line.contains('\n') || line.contains('\r') {
            return Err(ProtocolValidationError::InvalidFrameLineFormat);
        }
        line.push('\n');
        if line.len() > max_frame_bytes {
            return Err(ProtocolValidationError::FrameTooLarge {
                actual_bytes: line.len(),
                max_bytes: max_frame_bytes,
            });
        }
        Ok(line)
    }

    /// Parses and validates a single JSON Lines frame within `max_frame_bytes`.
    pub fn from_jsonl_frame(
        raw_line: &str,
        max_frame_bytes: usize,
        supported_extensions: &[String],
    ) -> Result<Self, ProtocolValidationError> {
        if raw_line.len() > max_frame_bytes {
            return Err(ProtocolValidationError::FrameTooLarge {
                actual_bytes: raw_line.len(),
                max_bytes: max_frame_bytes,
            });
        }
        let trimmed = raw_line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
            return Err(ProtocolValidationError::InvalidFrameLineFormat);
        }
        let envelope: Self = serde_json::from_str(trimmed)
            .map_err(|e| ProtocolValidationError::MalformedJson(e.to_string()))?;
        envelope.validate(supported_extensions)?;
        Ok(envelope)
    }
}

/// Validates that an identifier is non-empty, within `MAX_IDENTIFIER_LEN`, and contains
/// only safe ASCII alphanumeric or `._:-` characters.
pub fn validate_identifier(field: &str, value: &str) -> Result<(), ProtocolValidationError> {
    if value.is_empty() {
        return Err(ProtocolValidationError::InvalidIdentifier {
            field: field.to_string(),
            value: value.to_string(),
            reason: "cannot be empty".into(),
        });
    }
    if value.len() > MAX_IDENTIFIER_LEN {
        return Err(ProtocolValidationError::InvalidIdentifier {
            field: field.to_string(),
            value: value.to_string(),
            reason: format!("exceeds maximum length of {MAX_IDENTIFIER_LEN}"),
        });
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
    {
        return Err(ProtocolValidationError::InvalidIdentifier {
            field: field.to_string(),
            value: value.to_string(),
            reason: "must contain only ASCII alphanumeric, '.', '_', '-', or ':' characters".into(),
        });
    }
    Ok(())
}
