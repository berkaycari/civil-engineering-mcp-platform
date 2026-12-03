//! M7.7 Scheduling and Primavera P6 MCP Orchestration Layer.
//!
//! Acts strictly as a typed, security-bounded interface and orchestration layer
//! over `cemp-schedule` (`M7.1`–`M7.4`) and `cemp-primavera` (`M7.5`–`M7.6`).
//! Never reimplements CPM, calendar math, budget aggregation, XER parsing, or
//! P6 serialization logic.

pub mod build_and_validate;
pub mod pdf_extract;
pub mod primavera;
pub mod primavera_hardening;
pub mod scenario_and_compare;

pub use build_and_validate::*;
pub use pdf_extract::*;
pub use primavera::*;
pub use primavera_hardening::*;
pub use scenario_and_compare::*;

use cemp_project::manifest::{resolve_safe_workspace_path, ManifestError};
use cemp_schedule::{
    enforce_json_nesting_depth, CalculationDiagnostic, DiagnosticSeverity, ScheduleAuthorityStatus,
    ScheduleEngineError, ScheduleModel, ScheduleValidationError, ValidationIssue, ValidationReport,
    ValidationSeverity,
};
use rmcp::{
    model::{CallToolResult, Content},
    ErrorData as McpError,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Schema version attached to all CEMP scheduling MCP tool envelopes.
pub const SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION: &str = "cemp.mcp.scheduling.response.v1";

/// Configurable security and resource-exhaustion limits for scheduling MCP tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchedulingMcpLimits {
    /// Maximum serialized request payload bytes accepted by the tool handler (default 8 MiB).
    #[serde(default = "default_max_request_bytes")]
    pub max_request_bytes: usize,
    /// Maximum serialized response payload bytes emitted by the tool handler (default 8 MiB).
    #[serde(default = "default_max_output_bytes")]
    pub max_output_bytes: usize,
    /// Maximum JSON nesting depth permitted for request or file-loaded schedule JSON (default 32).
    #[serde(default = "default_max_json_depth")]
    pub max_json_depth: usize,
    /// Maximum input file size in bytes when reading schedule JSON or XER/template files (default 16 MiB).
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: usize,
    #[serde(default = "default_max_activities")]
    pub max_activities: usize,
    #[serde(default = "default_max_wbs")]
    pub max_wbs: usize,
    #[serde(default = "default_max_dependencies")]
    pub max_dependencies: usize,
    #[serde(default = "default_max_calendars")]
    pub max_calendars: usize,
    #[serde(default = "default_max_resources")]
    pub max_resources: usize,
    #[serde(default = "default_max_resource_assignments")]
    pub max_resource_assignments: usize,
    #[serde(default = "default_max_constraints")]
    pub max_constraints: usize,
    #[serde(default = "default_max_scenario_changes")]
    pub max_scenario_changes: usize,
    /// Maximum detailed per-activity or diff entries returned per call (default 200).
    #[serde(default = "default_max_detail_items")]
    pub max_detail_items: usize,
}

const fn default_max_request_bytes() -> usize {
    8 * 1024 * 1024
}
const fn default_max_output_bytes() -> usize {
    8 * 1024 * 1024
}
const fn default_max_json_depth() -> usize {
    32
}
const fn default_max_file_bytes() -> usize {
    16 * 1024 * 1024
}
const fn default_max_activities() -> usize {
    50_000
}
const fn default_max_wbs() -> usize {
    10_000
}
const fn default_max_dependencies() -> usize {
    200_000
}
const fn default_max_calendars() -> usize {
    1_000
}
const fn default_max_resources() -> usize {
    10_000
}
const fn default_max_resource_assignments() -> usize {
    200_000
}
const fn default_max_constraints() -> usize {
    50_000
}
const fn default_max_scenario_changes() -> usize {
    1_000
}
const fn default_max_detail_items() -> usize {
    200
}

impl Default for SchedulingMcpLimits {
    fn default() -> Self {
        Self {
            max_request_bytes: default_max_request_bytes(),
            max_output_bytes: default_max_output_bytes(),
            max_json_depth: default_max_json_depth(),
            max_file_bytes: default_max_file_bytes(),
            max_activities: default_max_activities(),
            max_wbs: default_max_wbs(),
            max_dependencies: default_max_dependencies(),
            max_calendars: default_max_calendars(),
            max_resources: default_max_resources(),
            max_resource_assignments: default_max_resource_assignments(),
            max_constraints: default_max_constraints(),
            max_scenario_changes: default_max_scenario_changes(),
            max_detail_items: default_max_detail_items(),
        }
    }
}

impl SchedulingMcpLimits {
    /// Rejects nonsensical zero bounds or bounds that exceed hard server safety ceilings.
    pub fn validate(&self) -> Result<(), SchedulingToolError> {
        const HARD_MAX_BYTES: usize = 64 * 1024 * 1024;
        const HARD_MAX_DEPTH: usize = 64;
        if self.max_request_bytes == 0 || self.max_request_bytes > HARD_MAX_BYTES {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "LIMIT_INVALID_REQUEST_BYTES",
                format!("limits.max_request_bytes must be between 1 and {HARD_MAX_BYTES} bytes"),
            ));
        }
        if self.max_output_bytes == 0 || self.max_output_bytes > HARD_MAX_BYTES {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "LIMIT_INVALID_OUTPUT_BYTES",
                format!("limits.max_output_bytes must be between 1 and {HARD_MAX_BYTES} bytes"),
            ));
        }
        if self.max_json_depth == 0 || self.max_json_depth > HARD_MAX_DEPTH {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "LIMIT_INVALID_JSON_DEPTH",
                format!("limits.max_json_depth must be between 1 and {HARD_MAX_DEPTH}"),
            ));
        }
        if self.max_file_bytes == 0 || self.max_file_bytes > HARD_MAX_BYTES {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "LIMIT_INVALID_FILE_BYTES",
                format!("limits.max_file_bytes must be between 1 and {HARD_MAX_BYTES} bytes"),
            ));
        }
        if self.max_detail_items == 0 || self.max_detail_items > 10_000 {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "LIMIT_INVALID_DETAIL_ITEMS",
                "limits.max_detail_items must be between 1 and 10000",
            ));
        }
        Ok(())
    }
}

/// High-level outcome classification required across all scheduling MCP responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchedulingOutcomeKind {
    Succeeded,
    SucceededWithWarnings,
    Validated,
    Blocked,
    InvalidInput,
    UnsupportedFeature,
    SecurityViolation,
    InternalFailure,
}

/// Machine-readable error taxonomy covering every failure mode across scheduling & Primavera tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchedulingErrorKind {
    InvalidRequest,
    UnsupportedOperation,
    InvalidSchedule,
    MissingScheduleReference,
    InvalidFilePath,
    WorkspaceBoundaryViolation,
    FileNotFound,
    FileTooLarge,
    XerParseFailure,
    ProjectSelectionRequired,
    ReferentialIntegrityFailure,
    CpmCalculationFailure,
    CostCalculationFailure,
    HumanReviewRequired,
    StaleApproval,
    ExportCompatibilityBlocked,
    XerTemplateValidationFailure,
    PmxmlSchemaUnavailable,
    ExportWriteFailure,
    ResourceLimitExceeded,
    InternalServerError,
}

impl SchedulingErrorKind {
    pub fn default_outcome(self) -> SchedulingOutcomeKind {
        match self {
            Self::InvalidRequest
            | Self::InvalidSchedule
            | Self::MissingScheduleReference
            | Self::InvalidFilePath
            | Self::XerParseFailure
            | Self::ReferentialIntegrityFailure
            | Self::CpmCalculationFailure
            | Self::CostCalculationFailure
            | Self::XerTemplateValidationFailure => SchedulingOutcomeKind::InvalidInput,
            Self::UnsupportedOperation | Self::PmxmlSchemaUnavailable => {
                SchedulingOutcomeKind::UnsupportedFeature
            }
            Self::ProjectSelectionRequired
            | Self::HumanReviewRequired
            | Self::StaleApproval
            | Self::ExportCompatibilityBlocked
            | Self::ExportWriteFailure => SchedulingOutcomeKind::Blocked,
            Self::WorkspaceBoundaryViolation | Self::ResourceLimitExceeded | Self::FileTooLarge => {
                SchedulingOutcomeKind::SecurityViolation
            }
            Self::FileNotFound => SchedulingOutcomeKind::InvalidInput,
            Self::InternalServerError => SchedulingOutcomeKind::InternalFailure,
        }
    }
}

/// Structured machine-readable diagnostic entry surfaced in MCP responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchedulingDiagnostic {
    pub severity: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub message: String,
}

/// Canonical provenance & revision metadata attached to tool outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchedulingProvenanceSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority_status: Option<ScheduleAuthorityStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_result_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_result_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file_sha256: Option<String>,
    pub engineering_checked: bool,
    pub note: String,
}

/// Stable structured response envelope returned by all six scheduling MCP tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchedulingToolResponse<T> {
    pub schema_version: String,
    pub success: bool,
    pub operation: String,
    pub outcome: SchedulingOutcomeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<SchedulingErrorKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<T>,
    #[serde(default)]
    pub diagnostics: Vec<SchedulingDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<SchedulingProvenanceSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Internal typed error carrying optional partial diagnostic context for MCP error serialization.
#[derive(Debug, Clone)]
pub struct SchedulingToolErrorData {
    pub kind: SchedulingErrorKind,
    pub code: String,
    pub message: String,
    pub diagnostics: Vec<SchedulingDiagnostic>,
    pub provenance: Option<SchedulingProvenanceSummary>,
    pub model_sha256: Option<String>,
    pub revision: Option<u64>,
    pub partial_result_json: Option<Value>,
}

/// Boxed error wrapper keeping `Result<T, SchedulingToolError>` stack frames compact (`8` bytes).
#[derive(Debug, Clone)]
pub struct SchedulingToolError(Box<SchedulingToolErrorData>);

impl SchedulingToolError {
    pub fn new(
        kind: SchedulingErrorKind,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        let code_str = code.into();
        let msg_str = message.into();
        Self(Box::new(SchedulingToolErrorData {
            kind,
            diagnostics: vec![SchedulingDiagnostic {
                severity: "error".to_string(),
                code: code_str.clone(),
                entity_type: None,
                entity_id: None,
                field: None,
                message: msg_str.clone(),
            }],
            code: code_str,
            message: msg_str,
            provenance: None,
            model_sha256: None,
            revision: None,
            partial_result_json: None,
        }))
    }

    pub fn with_diagnostics(mut self, diags: Vec<SchedulingDiagnostic>) -> Self {
        if !diags.is_empty() {
            self.0.diagnostics = diags;
        }
        self
    }

    pub fn with_provenance(
        mut self,
        provenance: Option<SchedulingProvenanceSummary>,
        model_sha256: Option<String>,
        revision: Option<u64>,
    ) -> Self {
        self.0.provenance = provenance;
        self.0.model_sha256 = model_sha256;
        self.0.revision = revision;
        self
    }

    pub fn with_partial_result<T: Serialize>(mut self, partial: &T) -> Self {
        self.0.partial_result_json = serde_json::to_value(partial).ok();
        self
    }
}

/// Serializes any [`SchedulingToolResponse`] into an MCP `CallToolResult`, preserving
/// `is_error = Some(false)` for valid/successful executions and `is_error = Some(true)` for errors/blocks.
pub fn encode_tool_outcome<T: Serialize>(
    operation: &str,
    outcome: Result<SchedulingToolResponse<T>, SchedulingToolError>,
    max_output_bytes: usize,
) -> Result<CallToolResult, McpError> {
    match outcome {
        Ok(resp) => serialize_envelope(operation, resp, max_output_bytes),
        Err(err) => {
            let err = *err.0;
            let resp = SchedulingToolResponse::<Value> {
                schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
                success: false,
                operation: operation.to_string(),
                outcome: err.kind.default_outcome(),
                error_kind: Some(err.kind),
                error_code: Some(err.code),
                error_message: Some(err.message),
                result: err.partial_result_json,
                diagnostics: err.diagnostics,
                provenance: err.provenance,
                model_sha256: err.model_sha256,
                revision: err.revision,
                warnings: Vec::new(),
            };
            serialize_envelope(operation, resp, max_output_bytes)
        }
    }
}

fn serialize_envelope<T: Serialize>(
    operation: &str,
    resp: SchedulingToolResponse<T>,
    max_output_bytes: usize,
) -> Result<CallToolResult, McpError> {
    let success = resp.success;
    let json = serde_json::to_string_pretty(&resp).map_err(|e| {
        McpError::internal_error(
            format!("Scheduling MCP response serialization failed: {e}"),
            None,
        )
    })?;
    if json.len() > max_output_bytes {
        let truncated_err = SchedulingToolResponse::<Value> {
            schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
            success: false,
            operation: operation.to_string(),
            outcome: SchedulingOutcomeKind::SecurityViolation,
            error_kind: Some(SchedulingErrorKind::ResourceLimitExceeded),
            error_code: Some("MCP_OUTPUT_SIZE_EXCEEDED".to_string()),
            error_message: Some(format!(
                "Serialized MCP response ({} bytes) exceeds limits.max_output_bytes ({} bytes); disable detailed output or reduce max_detail_items.",
                json.len(),
                max_output_bytes
            )),
            result: None,
            diagnostics: Vec::new(),
            provenance: None,
            model_sha256: None,
            revision: None,
            warnings: Vec::new(),
        };
        let err_json = serde_json::to_string_pretty(&truncated_err).map_err(|e| {
            McpError::internal_error(format!("Failed to serialize size error: {e}"), None)
        })?;
        return Ok(CallToolResult::error(vec![Content::text(err_json)]));
    }
    if success {
        Ok(CallToolResult::success(vec![Content::text(json)]))
    } else {
        Ok(CallToolResult::error(vec![Content::text(json)]))
    }
}

/// Validates and resolves a workspace-relative path safely, preventing drive escapes,
/// UNC paths, root-prefixed escapes, traversal, NTFS alternate data streams, and symlink/junction escapes.
pub fn validate_workspace_relative_input(raw: &str) -> Result<String, SchedulingToolError> {
    if raw.trim().is_empty() {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "PATH_EMPTY",
            "Workspace-relative file path must not be empty",
        ));
    }
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "PATH_CONTROL_CHAR",
            "File path contains disallowed NUL or control characters",
        ));
    }
    if raw.contains(':') {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "PATH_DRIVE_OR_STREAM_FORBIDDEN",
            "Windows drive letters and alternate data streams (':') are forbidden",
        ));
    }
    if raw.starts_with('/') || raw.starts_with('\\') || Path::new(raw).has_root() {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "PATH_ROOT_OR_UNC_FORBIDDEN",
            "Absolute, root-anchored, and UNC paths are forbidden; use a relative path inside the workspace",
        ));
    }
    for comp in Path::new(raw).components() {
        if matches!(
            comp,
            Component::ParentDir | Component::Prefix(_) | Component::RootDir
        ) {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "PATH_TRAVERSAL_FORBIDDEN",
                "Path traversal ('..') or external prefix is strictly forbidden",
            ));
        }
    }
    Ok(raw.replace('\\', "/"))
}

/// Safely resolves an existing file inside `workspace` for read-only inspection.
pub fn resolve_safe_read_file(
    workspace: &Path,
    rel_path: &str,
) -> Result<(String, PathBuf), SchedulingToolError> {
    let norm = validate_workspace_relative_input(rel_path)?;
    let canonical_ws = canonicalize_workspace_root(workspace)?;
    let resolved = resolve_safe_workspace_path(workspace, &norm).map_err(map_manifest_path_err)?;
    if !resolved.starts_with(&canonical_ws) {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "PATH_ESCAPES_WORKSPACE",
            format!("Path '{norm}' resolves outside the configured workspace"),
        ));
    }
    let meta = fs::symlink_metadata(&resolved).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            SchedulingToolError::new(
                SchedulingErrorKind::FileNotFound,
                "FILE_NOT_FOUND",
                format!("Workspace file '{norm}' does not exist"),
            )
        } else {
            SchedulingToolError::new(
                SchedulingErrorKind::InvalidFilePath,
                "FILE_STAT_FAILED",
                format!("Unable to inspect workspace file '{norm}'"),
            )
        }
    })?;
    if meta.file_type().is_symlink() {
        let target_canon = resolved.canonicalize().map_err(|_| {
            SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "SYMLINK_ESCAPE_OR_DANGLING",
                format!("Symlink '{norm}' could not be verified inside workspace"),
            )
        })?;
        if !target_canon.starts_with(&canonical_ws) {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "SYMLINK_ESCAPES_WORKSPACE",
                format!("Symlink '{norm}' points outside the configured workspace"),
            ));
        }
    }
    if resolved.is_dir() {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "PATH_IS_DIRECTORY",
            format!("Path '{norm}' points to a directory; expected a regular file"),
        ));
    }
    Ok((norm, resolved))
}

/// Safely resolves a destination file path inside `workspace` strictly for `export_primavera_file`.
pub fn resolve_safe_write_file(
    workspace: &Path,
    rel_path: &str,
    overwrite_authorized: bool,
    protected_sources: &[&Path],
) -> Result<(String, PathBuf), SchedulingToolError> {
    let norm = validate_workspace_relative_input(rel_path)?;
    let canonical_ws = canonicalize_workspace_root(workspace)?;
    let resolved = resolve_safe_workspace_path(workspace, &norm).map_err(map_manifest_path_err)?;

    // Ensure nearest existing ancestor (even when file is new) stays within canonical workspace.
    let mut ancestor = resolved.as_path();
    while !ancestor.exists() {
        ancestor = ancestor.parent().ok_or_else(|| {
            SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "PATH_ESCAPES_WORKSPACE",
                format!("Destination path '{norm}' has no verifiable ancestor inside workspace"),
            )
        })?;
    }
    let canon_ancestor = ancestor.canonicalize().map_err(|_| {
        SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "ANCESTOR_CANONICALIZE_FAILED",
            format!("Failed to canonicalize destination ancestor for '{norm}'"),
        )
    })?;
    if !canon_ancestor.starts_with(&canonical_ws) {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "DESTINATION_ESCAPES_WORKSPACE",
            format!("Destination '{norm}' escapes configured workspace"),
        ));
    }

    if let Ok(meta) = fs::symlink_metadata(&resolved) {
        if meta.file_type().is_symlink() {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "DESTINATION_SYMLINK_FORBIDDEN",
                format!("Refusing to write through symbolic link '{norm}'"),
            ));
        }
        if meta.is_dir() {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidFilePath,
                "DESTINATION_IS_DIRECTORY",
                format!("Destination '{norm}' is an existing directory"),
            ));
        }
        if !overwrite_authorized {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::ExportWriteFailure,
                "DESTINATION_ALREADY_EXISTS",
                format!(
                    "Destination '{norm}' already exists; explicit overwrite_authorized=true is required"
                ),
            ));
        }
    }

    // Protect source/template files from self-overwrite.
    let comparable_dest = if resolved.exists() {
        resolved.canonicalize().unwrap_or_else(|_| resolved.clone())
    } else if let Some(fname) = resolved.file_name() {
        canon_ancestor.join(fname)
    } else {
        resolved.clone()
    };
    for src in protected_sources {
        let comparable_src = src.canonicalize().unwrap_or_else(|_| src.to_path_buf());
        if comparable_dest == comparable_src {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "PROTECTED_SOURCE_PATH",
                format!("Refusing to overwrite protected source/template file '{norm}'"),
            ));
        }
    }

    Ok((norm, resolved))
}

/// Reads an already-verified workspace file using bounded buffered reads (`max_bytes + 1` cap).
pub fn read_bounded_workspace_bytes(
    norm_label: &str,
    path: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, SchedulingToolError> {
    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            SchedulingToolError::new(
                SchedulingErrorKind::FileNotFound,
                "FILE_NOT_FOUND",
                format!("Workspace file '{norm_label}' not found"),
            )
        } else {
            SchedulingToolError::new(
                SchedulingErrorKind::InvalidFilePath,
                "FILE_OPEN_FAILED",
                format!("Could not open workspace file '{norm_label}'"),
            )
        }
    })?;
    let meta = file.metadata().map_err(|_| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "FILE_METADATA_FAILED",
            format!("Could not inspect file size for '{norm_label}'"),
        )
    })?;
    if meta.len() > max_bytes as u64 {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::FileTooLarge,
            "FILE_SIZE_LIMIT_EXCEEDED",
            format!(
                "Workspace file '{norm_label}' size ({} bytes) exceeds maximum allowed {max_bytes} bytes",
                meta.len()
            ),
        ));
    }

    let cap = meta.len().min(max_bytes as u64) as usize;
    let mut bytes = Vec::with_capacity(cap);
    let mut limited = file.take((max_bytes as u64).saturating_add(1));
    limited.read_to_end(&mut bytes).map_err(|_| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "FILE_READ_FAILED",
            format!("Failed reading workspace file '{norm_label}'"),
        )
    })?;
    if bytes.len() > max_bytes {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::FileTooLarge,
            "FILE_SIZE_LIMIT_EXCEEDED",
            format!("Workspace file '{norm_label}' exceeds maximum allowed {max_bytes} bytes"),
        ));
    }
    Ok(bytes)
}

fn canonicalize_workspace_root(workspace: &Path) -> Result<PathBuf, SchedulingToolError> {
    workspace.canonicalize().map_err(|_| {
        SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "WORKSPACE_UNAVAILABLE",
            "Configured CEMP workspace root could not be canonicalized",
        )
    })
}

fn map_manifest_path_err(err: ManifestError) -> SchedulingToolError {
    match err {
        ManifestError::InvalidPath(_) => SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "INVALID_WORKSPACE_PATH",
            err.to_string(),
        ),
        ManifestError::WorkspaceEscape(_) => SchedulingToolError::new(
            SchedulingErrorKind::WorkspaceBoundaryViolation,
            "WORKSPACE_BOUNDARY_VIOLATION",
            "Requested path escapes the configured workspace boundary",
        ),
        ManifestError::ArtifactNotFound(_) => SchedulingToolError::new(
            SchedulingErrorKind::FileNotFound,
            "FILE_NOT_FOUND",
            err.to_string(),
        ),
        ManifestError::IsADirectory(_) => SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "PATH_IS_DIRECTORY",
            err.to_string(),
        ),
        other => SchedulingToolError::new(
            SchedulingErrorKind::InvalidFilePath,
            "PATH_RESOLUTION_FAILED",
            other.to_string(),
        ),
    }
}

/// Iterative (recursion-free) JSON nesting depth check for already-parsed [`serde_json::Value`].
pub fn enforce_json_value_depth(
    value: &Value,
    max_depth: usize,
) -> Result<(), SchedulingToolError> {
    let mut stack: Vec<(&Value, usize)> = vec![(value, 0)];
    while let Some((node, depth)) = stack.pop() {
        match node {
            Value::Array(items) => {
                let next = depth.saturating_add(1);
                if next > max_depth {
                    return Err(SchedulingToolError::new(
                        SchedulingErrorKind::ResourceLimitExceeded,
                        "JSON_NESTING_DEPTH_EXCEEDED",
                        format!("JSON nesting depth {next} exceeds limit {max_depth}"),
                    ));
                }
                for item in items {
                    stack.push((item, next));
                }
            }
            Value::Object(map) => {
                let next = depth.saturating_add(1);
                if next > max_depth {
                    return Err(SchedulingToolError::new(
                        SchedulingErrorKind::ResourceLimitExceeded,
                        "JSON_NESTING_DEPTH_EXCEEDED",
                        format!("JSON nesting depth {next} exceeds limit {max_depth}"),
                    ));
                }
                for child in map.values() {
                    stack.push((child, next));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Verifies serialized request size & JSON depth bounds on an inline typed request struct.
pub fn enforce_request_bounds<T: Serialize>(
    params: &T,
    limits: &SchedulingMcpLimits,
) -> Result<(), SchedulingToolError> {
    limits.validate()?;
    let bytes = serde_json::to_vec(params).map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "REQUEST_SERIALIZATION_ERROR",
            format!("Invalid request structure: {e}"),
        )
    })?;
    if bytes.len() > limits.max_request_bytes {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::ResourceLimitExceeded,
            "REQUEST_SIZE_LIMIT_EXCEEDED",
            format!(
                "Request payload ({} bytes) exceeds limits.max_request_bytes ({} bytes)",
                bytes.len(),
                limits.max_request_bytes
            ),
        ));
    }
    let val = serde_json::to_value(params).map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "REQUEST_VALUE_ERROR",
            format!("Invalid request value: {e}"),
        )
    })?;
    enforce_json_value_depth(&val, limits.max_json_depth)?;
    Ok(())
}

/// Enforces collection cardinality limits on a [`ScheduleModel`].
pub fn enforce_model_collection_limits(
    model: &ScheduleModel,
    limits: &SchedulingMcpLimits,
) -> Result<(), SchedulingToolError> {
    let checks: [(&str, usize, usize); 7] = [
        ("activities", model.activities.len(), limits.max_activities),
        ("wbs", model.wbs.len(), limits.max_wbs),
        (
            "dependencies",
            model.dependencies.len(),
            limits.max_dependencies,
        ),
        ("calendars", model.calendars.len(), limits.max_calendars),
        ("resources", model.resources.len(), limits.max_resources),
        (
            "resource_assignments",
            model.resource_assignments.len(),
            limits.max_resource_assignments,
        ),
        (
            "constraints",
            model.constraints.len(),
            limits.max_constraints,
        ),
    ];
    for (field, actual, max) in checks {
        if actual > max {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::ResourceLimitExceeded,
                "MODEL_COLLECTION_LIMIT_EXCEEDED",
                format!("Schedule model '{field}' count ({actual}) exceeds limit ({max})"),
            ));
        }
    }
    Ok(())
}

/// Resolves a canonical [`ScheduleModel`] from either inline JSON or a safe workspace file.
/// Returns `(model, optional_source_file_norm_path, optional_canonical_path)`.
pub fn resolve_schedule_model_input(
    workspace: &Path,
    inline_model: Option<&ScheduleModel>,
    model_file: Option<&str>,
    label: &str,
    limits: &SchedulingMcpLimits,
) -> Result<(ScheduleModel, Option<(String, PathBuf)>), SchedulingToolError> {
    match (inline_model, model_file) {
        (Some(_), Some(_)) => Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "AMBIGUOUS_MODEL_INPUT",
            format!("Provide either inline '{label}' OR '{label}_file', not both"),
        )),
        (None, None) => Err(SchedulingToolError::new(
            SchedulingErrorKind::MissingScheduleReference,
            "MISSING_MODEL_INPUT",
            format!("Either inline '{label}' OR workspace-relative '{label}_file' is required"),
        )),
        (Some(m), None) => {
            enforce_model_collection_limits(m, limits)?;
            Ok((m.clone(), None))
        }
        (None, Some(rel)) => {
            let (norm, canon) = resolve_safe_read_file(workspace, rel)?;
            let bytes = read_bounded_workspace_bytes(&norm, &canon, limits.max_file_bytes)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "MODEL_FILE_INVALID_UTF8",
                    format!("Schedule model file '{norm}' is not valid UTF-8 JSON"),
                )
            })?;
            enforce_json_nesting_depth(text, limits.max_json_depth).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::ResourceLimitExceeded,
                    "MODEL_FILE_DEPTH_EXCEEDED",
                    format!("Schedule model file '{norm}': {e}"),
                )
            })?;
            let model = ScheduleModel::from_json_str(text).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidSchedule,
                    "MODEL_FILE_SCHEMA_ERROR",
                    format!("Invalid canonical ScheduleModel in '{norm}': {e}"),
                )
            })?;
            enforce_model_collection_limits(&model, limits)?;
            Ok((model, Some((norm, canon))))
        }
    }
}

pub fn validation_issues_to_diagnostics(report: &ValidationReport) -> Vec<SchedulingDiagnostic> {
    report
        .issues
        .iter()
        .map(validation_issue_to_diagnostic)
        .collect()
}

pub fn validation_issue_to_diagnostic(issue: &ValidationIssue) -> SchedulingDiagnostic {
    SchedulingDiagnostic {
        severity: match issue.severity {
            ValidationSeverity::Error => "error",
            ValidationSeverity::Warning => "warning",
        }
        .to_string(),
        code: issue.code.clone(),
        entity_type: Some(format!("{:?}", issue.entity_type).to_lowercase()),
        entity_id: issue.entity_id.clone(),
        field: issue.field.clone(),
        message: issue.message.clone(),
    }
}

pub fn calc_diags_to_scheduling(diags: &[CalculationDiagnostic]) -> Vec<SchedulingDiagnostic> {
    diags
        .iter()
        .map(|d| SchedulingDiagnostic {
            severity: match d.severity {
                DiagnosticSeverity::Info => "info",
                DiagnosticSeverity::Warning => "warning",
            }
            .to_string(),
            code: d.code.clone(),
            entity_type: None,
            entity_id: d.entity_id.clone(),
            field: None,
            message: d.message.clone(),
        })
        .collect()
}

pub fn map_validation_error(err: ScheduleValidationError) -> SchedulingToolError {
    match err {
        ScheduleValidationError::InvalidModel(report) => SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "SCHEDULE_VALIDATION_FAILED",
            format!(
                "Schedule model failed validation with {} error(s)",
                report.error_count
            ),
        )
        .with_diagnostics(validation_issues_to_diagnostics(&report)),
    }
}

pub fn map_cpm_error(err: ScheduleEngineError) -> SchedulingToolError {
    match err {
        ScheduleEngineError::Validation(val) => map_validation_error(val),
        other => SchedulingToolError::new(
            SchedulingErrorKind::CpmCalculationFailure,
            "CPM_CALCULATION_FAILED",
            other.to_string(),
        ),
    }
}

pub fn build_provenance_summary(
    model: &ScheduleModel,
    model_sha256: Option<String>,
    cpm_result_sha256: Option<String>,
    cost_result_sha256: Option<String>,
    source_file: Option<String>,
    source_file_sha256: Option<String>,
    note: impl Into<String>,
) -> SchedulingProvenanceSummary {
    SchedulingProvenanceSummary {
        authority_status: Some(model.authority_status),
        cemp_project_id: model.revision.cemp_project_id.clone(),
        cemp_project_revision: model.revision.cemp_project_revision,
        schedule_revision: Some(model.revision.schedule_revision),
        model_sha256,
        cpm_result_sha256,
        cost_result_sha256,
        source_file,
        source_file_sha256,
        engineering_checked: false,
        note: note.into(),
    }
}
