//! P6-H8 Optional Connected Primavera P6 EPPM REST Adapter Contract.
//!
//! Explicitly disabled by default (`EppmAdapterConfig::default().enabled == false`).
//! Strictly separates standalone file exchange (`P6ProfessionalStandaloneFileExchange`),
//! P6 EPPM REST (`P6EppmRest`), and Oracle Primavera Cloud (`OraclePrimaveraCloud`).
//!
//! Offline environments retain full XER/PMXML/CPM file workflows with this adapter disabled;
//! live P6 EPPM API deployment verification remains external until an authorized server
//! environment and deployment version are available.

use cemp_project::manifest::resolve_safe_workspace_path;
use cemp_project::security::{
    write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use thiserror::Error;

/// Approval token domain binding EPPM write plans cryptographically to exact targets and fingerprints.
pub const EPPM_WRITE_APPROVAL_DOMAIN: &str = "cemp.primavera.eppm_scoped_write.v1";

/// Schema identifier for persisted EPPM asynchronous job journals.
pub const EPPM_JOB_JOURNAL_SCHEMA_VERSION: &str = "cemp.primavera.eppm_job_journal.v1";

/// Explicit separation of Oracle Primavera scheduling targets (never conflated behind one generic claim).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraTargetDeployment {
    /// Local P6 Professional Windows file exchange via `.xer` / `.xml` (PMXML).
    P6ProfessionalStandaloneFileExchange,
    /// Enterprise Project Portfolio Management REST API (v1/v2+ per deployment).
    #[default]
    P6EppmRest,
    /// Oracle Primavera Cloud (OPC) REST / file services (distinct product & API).
    OraclePrimaveraCloud,
}

/// Configuration for the optional P6 EPPM adapter (`enabled = false` by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EppmAdapterConfig {
    pub enabled: bool,
    pub target: PrimaveraTargetDeployment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    /// Tenant / project allowlist restricting reads and writes solely to isolated permitted projects.
    #[serde(default)]
    pub allowed_project_object_ids: BTreeSet<String>,
    pub timeout_ms: u64,
    pub max_retries: u8,
    pub max_page_size: usize,
    pub allow_scoped_writes: bool,
    pub allow_job_execution: bool,
    pub deployment_status_note: String,
}

impl Default for EppmAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target: PrimaveraTargetDeployment::P6EppmRest,
            base_url: None,
            api_version: None,
            allowed_project_object_ids: BTreeSet::new(),
            timeout_ms: 15_000,
            max_retries: 2,
            max_page_size: 100,
            allow_scoped_writes: false,
            allow_job_execution: false,
            deployment_status_note:
                "Deferred: optional P6 EPPM REST adapter is disabled by default and unverified against a live deployment"
                    .to_string(),
        }
    }
}

/// Least-privilege EPPM runtime credentials. Intentionally omitted from `Serialize` and redacted
/// in `Debug` so secrets can never enter immutable snapshots, job journals, or MCP responses.
#[derive(Clone, PartialEq, Eq)]
pub struct EppmCredentials {
    pub principal: String,
    bearer_token: Option<String>,
    secret: Option<String>,
}

impl EppmCredentials {
    pub fn bearer(principal: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            principal: principal.into(),
            bearer_token: Some(token.into()),
            secret: None,
        }
    }

    pub fn basic(principal: impl Into<String>, secret: impl Into<String>) -> Self {
        Self {
            principal: principal.into(),
            bearer_token: None,
            secret: Some(secret.into()),
        }
    }

    pub fn has_secret(&self) -> bool {
        self.bearer_token
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || self.secret.as_deref().is_some_and(|s| !s.trim().is_empty())
    }
}

impl fmt::Debug for EppmCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EppmCredentials")
            .field("principal", &self.principal)
            .field("bearer_token", &"<redacted>")
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Captured capability metadata for a connected EPPM deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmServerCapabilities {
    pub server_version: String,
    pub deployment_target: PrimaveraTargetDeployment,
    pub read_only_verified: bool,
    pub supported_operations: BTreeSet<String>,
}

/// Read-only typed EPPM Project summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmProjectSummary {
    pub object_id: String,
    pub id: String,
    pub name: String,
    pub last_update_fingerprint: String,
}

/// Read-only typed EPPM WBS node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmWbsRecord {
    pub object_id: String,
    pub project_object_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_object_id: Option<String>,
    pub code: String,
    pub name: String,
}

/// Read-only typed EPPM Activity record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmActivityRecord {
    pub object_id: String,
    pub project_object_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_object_id: Option<String>,
    pub activity_id: String,
    pub name: String,
    pub status: String,
    pub original_duration_hours: i64,
    pub remaining_duration_hours: i64,
    pub fingerprint: String,
}

/// Read-only typed EPPM Relationship record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmRelationshipRecord {
    pub object_id: String,
    pub project_object_id: String,
    pub predecessor_object_id: String,
    pub successor_object_id: String,
    pub rel_type: String,
    pub lag_hours: i64,
}

/// Read-only typed EPPM Calendar record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmCalendarRecord {
    pub object_id: String,
    pub name: String,
    pub calendar_type: String,
    pub hours_per_day: u32,
}

/// Deterministic paginated API response wrapper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmPage<T> {
    pub items: Vec<T>,
    pub has_more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Immutable, SHA-256-sealed read-only project snapshot (never contains credentials).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmImmutableSnapshot {
    pub project_object_id: String,
    pub source_fingerprint: String,
    pub capabilities: EppmServerCapabilities,
    pub wbs: Vec<EppmWbsRecord>,
    pub activities: Vec<EppmActivityRecord>,
    pub relationships: Vec<EppmRelationshipRecord>,
    pub calendars: Vec<EppmCalendarRecord>,
    pub snapshot_sha256: String,
}

/// Operation-shaped request allowlist for EPPM writes.
/// Variants prefixed `Forbidden*` exist solely to assert explicit fail-closed rejection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EppmAllowedWriteOperation {
    UpdateActivityDuration {
        activity_object_id: String,
        original_duration_hours: i64,
        remaining_duration_hours: i64,
    },
    UpdateActivityProgress {
        activity_object_id: String,
        status: String,
        remaining_duration_hours: i64,
    },
    UpdateRelationshipLag {
        relationship_object_id: String,
        lag_hours: i64,
    },
    ForbiddenDirectDatabaseWrite {
        sql_or_table: String,
    },
    ForbiddenArbitraryPassthrough {
        method: String,
        endpoint: String,
    },
}

/// Receipt returned by a remote transport after one allowlisted write operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmWriteReceipt {
    pub target_object_id: String,
    pub updated_fingerprint: String,
}

/// Cryptographically hashed preview plan authorizing a scoped EPPM write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmWritePreviewPlan {
    pub project_object_id: String,
    pub expected_source_fingerprint: String,
    pub operations: Vec<EppmAllowedWriteOperation>,
    pub plan_sha256: String,
    pub approval_token: String,
}

/// Outcome of an approval-bound scoped write + independent readback cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmWriteApplyResult {
    pub project_object_id: String,
    pub applied_count: usize,
    pub receipts: Vec<EppmWriteReceipt>,
    pub independent_readback_verified: bool,
    pub post_write_fingerprint: String,
}

/// Documented EPPM server-side background job kinds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EppmJobKind {
    ScheduleProject,
    LevelProject,
    SummarizeProject,
}

/// Remote poll state returned by the EPPM job status endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EppmRemoteJobPollStatus {
    Running,
    Completed { summary: String },
    Failed { reason: String },
}

/// Persistent local journal state preventing blind retries of uncertain asynchronous jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EppmJobJournalState {
    Submitted,
    Completed,
    Failed,
    UncertainRequiresReconciliation,
}

/// Persistent asynchronous job lifecycle entry stored atomically on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EppmJobJournal {
    pub schema_version: String,
    pub project_object_id: String,
    pub job_kind: EppmJobKind,
    pub job_id: String,
    pub state: EppmJobJournalState,
    pub poll_attempts: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_summary: Option<String>,
}

/// Pluggable transport interface isolating EPPM network/REST execution behind typed contracts.
pub trait EppmRestTransport {
    fn fetch_server_capabilities(
        &self,
        creds: &EppmCredentials,
        timeout_ms: u64,
    ) -> Result<EppmServerCapabilities, EppmAdapterError>;

    fn fetch_projects_page(
        &self,
        creds: &EppmCredentials,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmProjectSummary>, EppmAdapterError>;

    fn fetch_wbs_page(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmWbsRecord>, EppmAdapterError>;

    fn fetch_activities_page(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmActivityRecord>, EppmAdapterError>;

    fn fetch_relationships_page(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmRelationshipRecord>, EppmAdapterError>;

    fn fetch_calendars_page(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmCalendarRecord>, EppmAdapterError>;

    fn apply_scoped_write(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        op: &EppmAllowedWriteOperation,
    ) -> Result<EppmWriteReceipt, EppmAdapterError>;

    fn submit_job(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        job_kind: EppmJobKind,
    ) -> Result<String, EppmAdapterError>;

    fn poll_job(
        &self,
        creds: &EppmCredentials,
        job_id: &str,
    ) -> Result<EppmRemoteJobPollStatus, EppmAdapterError>;
}

/// Errors returned by the EPPM adapter contract. Never contains secret credential text.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum EppmAdapterError {
    #[error("P6 EPPM adapter is disabled in configuration; use local XER/PMXML file exchange")]
    AdapterDisabled,
    #[error("Scoped writes are disabled on this EPPM client")]
    ScopedWritesDisabled,
    #[error("Documented EPPM job execution is disabled on this EPPM client")]
    JobExecutionDisabled,
    #[error(
        "Credentials are missing or rejected during authentication for principal '{principal}'"
    )]
    AuthenticationFailed { principal: String },
    #[error("Permission denied for principal '{principal}' on scope '{scope}'")]
    PermissionDenied { principal: String, scope: String },
    #[error(
        "Tenant/project isolation check failed: project '{project_object_id}' is not allowlisted"
    )]
    TenantScopeViolation { project_object_id: String },
    #[error("Pagination page_size {requested} is outside 1..={max}")]
    PaginationLimitExceeded { requested: usize, max: usize },
    #[error("Transient EPPM transport timeout or failure after retries: {0}")]
    TransientFailure(String),
    #[error("Direct database writes are outside EPPM adapter scope and strictly forbidden")]
    DirectDatabaseWriteForbidden,
    #[error(
        "Arbitrary REST API passthrough is strictly forbidden; use typed allowlisted operations"
    )]
    ArbitraryPassthroughForbidden,
    #[error("Stale EPPM source fingerprint: expected '{expected}', live '{live}'")]
    StaleSourceFingerprint { expected: String, live: String },
    #[error("Partial write failure at operation index {failed_index} after {succeeded_count} succeeded: {reason}")]
    PartialWriteFailure {
        succeeded_count: usize,
        failed_index: usize,
        reason: String,
    },
    #[error("Independent readback verification failed for '{object_id}': {reason}")]
    ReadbackMismatch { object_id: String, reason: String },
    #[error("Approval verification failed: {0}")]
    ApprovalFailed(String),
    #[error(
        "EPPM job '{job_id}' poll limit reached with uncertain outcome; reconcile before retrying"
    )]
    JobOutcomeUncertain { job_id: String },
    #[error("EPPM job '{job_id}' failed remotely: {reason}")]
    JobFailed { job_id: String, reason: String },
    #[error("EPPM storage/journal error: {0}")]
    Storage(String),
}

/// Guarded EPPM client enforcing enablement, tenant isolation, pagination, credential hygiene,
/// preview/approval + independent readback, and persisted job reconciliation.
pub struct EppmClient<T: EppmRestTransport> {
    config: EppmAdapterConfig,
    transport: T,
}

impl<T: EppmRestTransport> EppmClient<T> {
    pub fn new(config: EppmAdapterConfig, transport: T) -> Self {
        Self { config, transport }
    }

    pub fn config(&self) -> &EppmAdapterConfig {
        &self.config
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    fn ensure_enabled(&self, creds: &EppmCredentials) -> Result<(), EppmAdapterError> {
        if !self.config.enabled {
            return Err(EppmAdapterError::AdapterDisabled);
        }
        if self
            .config
            .base_url
            .as_deref()
            .is_none_or(|url| url.trim().is_empty())
        {
            return Err(EppmAdapterError::AdapterDisabled);
        }
        if !creds.has_secret() {
            return Err(EppmAdapterError::AuthenticationFailed {
                principal: creds.principal.clone(),
            });
        }
        Ok(())
    }

    fn enforce_project_scope(&self, project_object_id: &str) -> Result<(), EppmAdapterError> {
        if !self
            .config
            .allowed_project_object_ids
            .contains(project_object_id)
        {
            return Err(EppmAdapterError::TenantScopeViolation {
                project_object_id: project_object_id.to_string(),
            });
        }
        Ok(())
    }

    fn check_page_size(&self, page_size: usize) -> Result<(), EppmAdapterError> {
        if page_size == 0 || page_size > self.config.max_page_size {
            return Err(EppmAdapterError::PaginationLimitExceeded {
                requested: page_size,
                max: self.config.max_page_size,
            });
        }
        Ok(())
    }

    fn with_retry<R>(
        &self,
        mut f: impl FnMut() -> Result<R, EppmAdapterError>,
    ) -> Result<R, EppmAdapterError> {
        let attempts = usize::from(self.config.max_retries) + 1;
        let mut last_err = None;
        for _ in 0..attempts {
            match f() {
                Ok(val) => return Ok(val),
                Err(e @ EppmAdapterError::TransientFailure(_)) => {
                    last_err = Some(e);
                }
                Err(other) => return Err(other),
            }
        }
        Err(last_err.expect("at least one retry attempt failed"))
    }

    fn collect_all_pages<R>(
        &self,
        page_size: usize,
        mut fetch: impl FnMut(Option<&str>, usize) -> Result<EppmPage<R>, EppmAdapterError>,
    ) -> Result<Vec<R>, EppmAdapterError> {
        self.check_page_size(page_size)?;
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..1_000 {
            let page = self.with_retry(|| fetch(cursor.as_deref(), page_size))?;
            out.extend(page.items);
            if !page.has_more {
                return Ok(out);
            }
            if page.next_cursor.is_none() || page.next_cursor == cursor {
                return Err(EppmAdapterError::TransientFailure(
                    "Paginated response signaled has_more=true without advancing next_cursor"
                        .to_string(),
                ));
            }
            cursor = page.next_cursor;
        }
        Err(EppmAdapterError::PaginationLimitExceeded {
            requested: out.len(),
            max: self.config.max_page_size * 1_000,
        })
    }

    /// Reads an isolated allowlisted project via paginated REST endpoints into an immutable
    /// SHA-256 snapshot with zero embedded credentials.
    pub fn capture_immutable_snapshot(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        page_size: usize,
    ) -> Result<EppmImmutableSnapshot, EppmAdapterError> {
        self.ensure_enabled(creds)?;
        self.enforce_project_scope(project_object_id)?;

        let capabilities = self.with_retry(|| {
            self.transport
                .fetch_server_capabilities(creds, self.config.timeout_ms)
        })?;
        let projects = self.collect_all_pages(page_size, |cur, sz| {
            self.transport.fetch_projects_page(creds, cur, sz)
        })?;
        let project = projects
            .into_iter()
            .find(|p| p.object_id == project_object_id)
            .ok_or_else(|| EppmAdapterError::TenantScopeViolation {
                project_object_id: project_object_id.to_string(),
            })?;

        let wbs = self.collect_all_pages(page_size, |cur, sz| {
            self.transport
                .fetch_wbs_page(creds, project_object_id, cur, sz)
        })?;
        let activities = self.collect_all_pages(page_size, |cur, sz| {
            self.transport
                .fetch_activities_page(creds, project_object_id, cur, sz)
        })?;
        let relationships = self.collect_all_pages(page_size, |cur, sz| {
            self.transport
                .fetch_relationships_page(creds, project_object_id, cur, sz)
        })?;
        let calendars = self.collect_all_pages(page_size, |cur, sz| {
            self.transport
                .fetch_calendars_page(creds, project_object_id, cur, sz)
        })?;

        let mut snapshot = EppmImmutableSnapshot {
            project_object_id: project_object_id.to_string(),
            source_fingerprint: project.last_update_fingerprint,
            capabilities,
            wbs,
            activities,
            relationships,
            calendars,
            snapshot_sha256: String::new(),
        };
        let bytes =
            serde_json::to_vec(&snapshot).map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
        snapshot.snapshot_sha256 = hex::encode(Sha256::digest(&bytes));
        Ok(snapshot)
    }

    fn validate_allowed_operations(
        ops: &[EppmAllowedWriteOperation],
    ) -> Result<(), EppmAdapterError> {
        for op in ops {
            match op {
                EppmAllowedWriteOperation::ForbiddenDirectDatabaseWrite { .. } => {
                    return Err(EppmAdapterError::DirectDatabaseWriteForbidden);
                }
                EppmAllowedWriteOperation::ForbiddenArbitraryPassthrough { .. } => {
                    return Err(EppmAdapterError::ArbitraryPassthroughForbidden);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Previews allowlisted EPPM mutations against the current source fingerprint and binds a
    /// signed approval token to the canonical preview hash.
    pub fn preview_scoped_write(
        &self,
        creds: &EppmCredentials,
        project_object_id: &str,
        operations: Vec<EppmAllowedWriteOperation>,
    ) -> Result<EppmWritePreviewPlan, EppmAdapterError> {
        self.ensure_enabled(creds)?;
        if !self.config.allow_scoped_writes {
            return Err(EppmAdapterError::ScopedWritesDisabled);
        }
        self.enforce_project_scope(project_object_id)?;
        Self::validate_allowed_operations(&operations)?;

        let projects = self.collect_all_pages(self.config.max_page_size, |cur, sz| {
            self.transport.fetch_projects_page(creds, cur, sz)
        })?;
        let live_proj = projects
            .into_iter()
            .find(|p| p.object_id == project_object_id)
            .ok_or_else(|| EppmAdapterError::TenantScopeViolation {
                project_object_id: project_object_id.to_string(),
            })?;

        let canonical_payload = serde_json::to_vec(&(
            project_object_id,
            &live_proj.last_update_fingerprint,
            &operations,
        ))
        .map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
        let plan_sha256 = hex::encode(Sha256::digest(&canonical_payload));

        let approval_token = SignedApprovalToken::issue(
            EPPM_WRITE_APPROVAL_DOMAIN,
            &plan_sha256,
            Some(project_object_id),
            None,
            DEFAULT_APPROVAL_TTL_SECONDS,
        )
        .map_err(|e| EppmAdapterError::ApprovalFailed(e.to_string()))?;

        Ok(EppmWritePreviewPlan {
            project_object_id: project_object_id.to_string(),
            expected_source_fingerprint: live_proj.last_update_fingerprint,
            operations,
            plan_sha256,
            approval_token,
        })
    }

    /// Consumes a signed preview approval token, verifies the source fingerprint has not drifted,
    /// executes allowlisted writes, and performs independent readback verification.
    pub fn apply_scoped_write_with_readback(
        &self,
        workspace: &Path,
        creds: &EppmCredentials,
        preview: &EppmWritePreviewPlan,
        approval_token: &str,
    ) -> Result<EppmWriteApplyResult, EppmAdapterError> {
        self.ensure_enabled(creds)?;
        if !self.config.allow_scoped_writes {
            return Err(EppmAdapterError::ScopedWritesDisabled);
        }
        self.enforce_project_scope(&preview.project_object_id)?;
        Self::validate_allowed_operations(&preview.operations)?;

        SignedApprovalToken::verify_and_consume(
            Some(workspace),
            approval_token,
            EPPM_WRITE_APPROVAL_DOMAIN,
            &preview.plan_sha256,
            Some(&preview.project_object_id),
            None,
        )
        .map_err(|e| EppmAdapterError::ApprovalFailed(e.to_string()))?;

        let projects = self.collect_all_pages(self.config.max_page_size, |cur, sz| {
            self.transport.fetch_projects_page(creds, cur, sz)
        })?;
        let live_proj = projects
            .into_iter()
            .find(|p| p.object_id == preview.project_object_id)
            .ok_or_else(|| EppmAdapterError::TenantScopeViolation {
                project_object_id: preview.project_object_id.clone(),
            })?;
        if live_proj.last_update_fingerprint != preview.expected_source_fingerprint {
            return Err(EppmAdapterError::StaleSourceFingerprint {
                expected: preview.expected_source_fingerprint.clone(),
                live: live_proj.last_update_fingerprint,
            });
        }

        let mut receipts = Vec::with_capacity(preview.operations.len());
        for (idx, op) in preview.operations.iter().enumerate() {
            match self
                .transport
                .apply_scoped_write(creds, &preview.project_object_id, op)
            {
                Ok(receipt) => receipts.push(receipt),
                Err(err) => {
                    return Err(EppmAdapterError::PartialWriteFailure {
                        succeeded_count: idx,
                        failed_index: idx,
                        reason: err.to_string(),
                    });
                }
            }
        }

        // Independent readback check across updated activities and relationships
        let readback_acts = self.collect_all_pages(self.config.max_page_size, |cur, sz| {
            self.transport
                .fetch_activities_page(creds, &preview.project_object_id, cur, sz)
        })?;
        let readback_rels = self.collect_all_pages(self.config.max_page_size, |cur, sz| {
            self.transport
                .fetch_relationships_page(creds, &preview.project_object_id, cur, sz)
        })?;

        for op in &preview.operations {
            match op {
                EppmAllowedWriteOperation::UpdateActivityDuration {
                    activity_object_id,
                    original_duration_hours,
                    remaining_duration_hours,
                } => {
                    let found = readback_acts
                        .iter()
                        .find(|a| &a.object_id == activity_object_id)
                        .ok_or_else(|| EppmAdapterError::ReadbackMismatch {
                            object_id: activity_object_id.clone(),
                            reason: "Activity absent in independent readback".to_string(),
                        })?;
                    if found.original_duration_hours != *original_duration_hours
                        || found.remaining_duration_hours != *remaining_duration_hours
                    {
                        return Err(EppmAdapterError::ReadbackMismatch {
                            object_id: activity_object_id.clone(),
                            reason: format!(
                                "Expected ({}, {}), readback returned ({}, {})",
                                original_duration_hours,
                                remaining_duration_hours,
                                found.original_duration_hours,
                                found.remaining_duration_hours
                            ),
                        });
                    }
                }
                EppmAllowedWriteOperation::UpdateActivityProgress {
                    activity_object_id,
                    status,
                    remaining_duration_hours,
                } => {
                    let found = readback_acts
                        .iter()
                        .find(|a| &a.object_id == activity_object_id)
                        .ok_or_else(|| EppmAdapterError::ReadbackMismatch {
                            object_id: activity_object_id.clone(),
                            reason: "Activity absent in independent readback".to_string(),
                        })?;
                    if found.status != *status
                        || found.remaining_duration_hours != *remaining_duration_hours
                    {
                        return Err(EppmAdapterError::ReadbackMismatch {
                            object_id: activity_object_id.clone(),
                            reason: format!(
                                "Expected ({status}, {remaining_duration_hours}), readback returned ({}, {})",
                                found.status, found.remaining_duration_hours
                            ),
                        });
                    }
                }
                EppmAllowedWriteOperation::UpdateRelationshipLag {
                    relationship_object_id,
                    lag_hours,
                } => {
                    let found = readback_rels
                        .iter()
                        .find(|r| &r.object_id == relationship_object_id)
                        .ok_or_else(|| EppmAdapterError::ReadbackMismatch {
                            object_id: relationship_object_id.clone(),
                            reason: "Relationship absent in independent readback".to_string(),
                        })?;
                    if found.lag_hours != *lag_hours {
                        return Err(EppmAdapterError::ReadbackMismatch {
                            object_id: relationship_object_id.clone(),
                            reason: format!(
                                "Expected lag_hours={lag_hours}, readback returned {}",
                                found.lag_hours
                            ),
                        });
                    }
                }
                _ => {}
            }
        }

        let post_write_fingerprint = receipts.last().map_or_else(
            || live_proj.last_update_fingerprint,
            |r| r.updated_fingerprint.clone(),
        );

        Ok(EppmWriteApplyResult {
            project_object_id: preview.project_object_id.clone(),
            applied_count: receipts.len(),
            receipts,
            independent_readback_verified: true,
            post_write_fingerprint,
        })
    }

    /// Executes a documented asynchronous EPPM server job (`ScheduleProject`, `LevelProject`,
    /// `SummarizeProject`), persisting a local atomic journal and stopping on uncertain timeout.
    pub fn execute_eppm_job(
        &self,
        workspace: &Path,
        creds: &EppmCredentials,
        project_object_id: &str,
        job_kind: EppmJobKind,
        max_poll_attempts: usize,
        journal_rel_path: &str,
    ) -> Result<EppmJobJournal, EppmAdapterError> {
        self.ensure_enabled(creds)?;
        if !self.config.allow_job_execution {
            return Err(EppmAdapterError::JobExecutionDisabled);
        }
        self.enforce_project_scope(project_object_id)?;
        if max_poll_attempts == 0 {
            return Err(EppmAdapterError::PaginationLimitExceeded {
                requested: 0,
                max: 1_000,
            });
        }

        let journal_path = resolve_safe_workspace_path(workspace, journal_rel_path)
            .map_err(|e| EppmAdapterError::Storage(e.to_string()))?;

        // Prevent blind resubmission if an uncertain journal already exists on disk
        if journal_path.is_file() {
            let existing: EppmJobJournal = serde_json::from_slice(
                &std::fs::read(&journal_path)
                    .map_err(|e| EppmAdapterError::Storage(e.to_string()))?,
            )
            .map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
            if existing.state == EppmJobJournalState::UncertainRequiresReconciliation {
                return Err(EppmAdapterError::JobOutcomeUncertain {
                    job_id: existing.job_id,
                });
            }
        }

        let job_id = self
            .transport
            .submit_job(creds, project_object_id, job_kind)?;
        let mut journal = EppmJobJournal {
            schema_version: EPPM_JOB_JOURNAL_SCHEMA_VERSION.to_string(),
            project_object_id: project_object_id.to_string(),
            job_kind,
            job_id: job_id.clone(),
            state: EppmJobJournalState::Submitted,
            poll_attempts: 0,
            outcome_summary: None,
        };
        persist_job_journal(&journal_path, &journal)?;

        for attempt in 1..=max_poll_attempts {
            journal.poll_attempts = attempt;
            match self.transport.poll_job(creds, &job_id)? {
                EppmRemoteJobPollStatus::Running => {
                    persist_job_journal(&journal_path, &journal)?;
                }
                EppmRemoteJobPollStatus::Completed { summary } => {
                    journal.state = EppmJobJournalState::Completed;
                    journal.outcome_summary = Some(summary);
                    persist_job_journal(&journal_path, &journal)?;
                    return Ok(journal);
                }
                EppmRemoteJobPollStatus::Failed { reason } => {
                    journal.state = EppmJobJournalState::Failed;
                    journal.outcome_summary = Some(reason.clone());
                    persist_job_journal(&journal_path, &journal)?;
                    return Err(EppmAdapterError::JobFailed { job_id, reason });
                }
            }
        }

        journal.state = EppmJobJournalState::UncertainRequiresReconciliation;
        journal.outcome_summary =
            Some("Bounded poll attempts exhausted before terminal completion".to_string());
        persist_job_journal(&journal_path, &journal)?;
        Err(EppmAdapterError::JobOutcomeUncertain { job_id })
    }

    /// Reconciles a previously timed-out / uncertain EPPM job journal against the remote server
    /// before permitting any subsequent job run.
    pub fn reconcile_eppm_job(
        &self,
        workspace: &Path,
        creds: &EppmCredentials,
        journal_rel_path: &str,
    ) -> Result<EppmJobJournal, EppmAdapterError> {
        self.ensure_enabled(creds)?;
        let journal_path = resolve_safe_workspace_path(workspace, journal_rel_path)
            .map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
        let mut journal: EppmJobJournal = serde_json::from_slice(
            &std::fs::read(&journal_path).map_err(|e| EppmAdapterError::Storage(e.to_string()))?,
        )
        .map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
        self.enforce_project_scope(&journal.project_object_id)?;

        match self.transport.poll_job(creds, &journal.job_id)? {
            EppmRemoteJobPollStatus::Running => Err(EppmAdapterError::JobOutcomeUncertain {
                job_id: journal.job_id,
            }),
            EppmRemoteJobPollStatus::Completed { summary } => {
                journal.state = EppmJobJournalState::Completed;
                journal.outcome_summary = Some(summary);
                persist_job_journal(&journal_path, &journal)?;
                Ok(journal)
            }
            EppmRemoteJobPollStatus::Failed { reason } => {
                journal.state = EppmJobJournalState::Failed;
                journal.outcome_summary = Some(reason);
                persist_job_journal(&journal_path, &journal)?;
                Ok(journal)
            }
        }
    }
}

fn persist_job_journal(path: &Path, journal: &EppmJobJournal) -> Result<(), EppmAdapterError> {
    let bytes =
        serde_json::to_vec_pretty(journal).map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
    write_file_atomically(path, &bytes).map_err(|e| EppmAdapterError::Storage(e.to_string()))?;
    Ok(())
}
