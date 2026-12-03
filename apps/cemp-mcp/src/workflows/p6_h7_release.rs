//! P6-H7 MCP response paging, hash-verified artifact offloading,
//! safe-boundary cancellation, and release readiness gates.

use cemp_primavera::PrimaveraCapabilityMatrix;
use cemp_project::manifest::{normalize_rel_path_str, resolve_safe_workspace_path};
use cemp_project::security::write_file_atomically;
use cemp_project::sha256_workspace_file_safe;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;

/// Default maximum page size for bounded MCP schedule responses.
pub const DEFAULT_SCHEDULE_PAGE_MAX_LIMIT: usize = 200;

/// Ordered workflow execution boundaries where cancellation checks occur safely.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum P6WorkflowStage {
    Ingest,
    Audit,
    Cpm,
    Export,
    Manifest,
}

/// Thread-safe cooperative cancellation token checked between safe workflow boundaries.
#[derive(Debug, Default)]
pub struct StageCancellationGuard {
    cancelled: AtomicBool,
}

impl StageCancellationGuard {
    pub fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Checks cooperative cancellation at a safe workflow stage boundary without tearing down state.
pub fn check_stage_boundary(
    guard: &StageCancellationGuard,
    stage: P6WorkflowStage,
    completed_stages: &[P6WorkflowStage],
) -> Result<(), P6ReleaseError> {
    if guard.is_cancelled() {
        return Err(P6ReleaseError::CancelledAtBoundary {
            stage,
            completed_stages: completed_stages.to_vec(),
            recoverable: true,
        });
    }
    Ok(())
}

/// Bounded paginated response slice for large schedule collections over stdio/HTTP MCP transports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PagedScheduleSlice<T> {
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    pub returned_count: usize,
    pub has_more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub items: Vec<T>,
}

/// Slices `items` deterministically using bounded `[offset, offset + limit)` pagination.
pub fn paginate_schedule_items<T: Clone>(
    items: &[T],
    offset: usize,
    limit: usize,
    max_limit: usize,
) -> Result<PagedScheduleSlice<T>, P6ReleaseError> {
    if limit == 0 || limit > max_limit {
        return Err(P6ReleaseError::InvalidPaginationLimit {
            requested_limit: limit,
            max_limit,
        });
    }
    let total_count = items.len();
    let bounded_offset = offset.min(total_count);
    let end = bounded_offset.saturating_add(limit).min(total_count);
    let sliced = items[bounded_offset..end].to_vec();
    let returned_count = sliced.len();
    let has_more = end < total_count;
    let next_offset = has_more.then_some(end);

    Ok(PagedScheduleSlice {
        total_count,
        offset: bounded_offset,
        limit,
        returned_count,
        has_more,
        next_offset,
        items: sliced,
    })
}

/// Reference returned over MCP in place of massive inline serialized schedule/export payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HashVerifiedArtifactRef {
    pub rel_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub content_kind: String,
}

/// Atomically stores `bytes` inside `workspace/<rel_path>` and returns its hash-verified reference.
pub fn write_hash_verified_artifact_ref(
    workspace: &Path,
    rel_path: &str,
    bytes: &[u8],
    content_kind: &str,
) -> Result<HashVerifiedArtifactRef, P6ReleaseError> {
    let norm = normalize_rel_path_str(rel_path)
        .map_err(|e| P6ReleaseError::ArtifactStorage(e.to_string()))?;
    let target = resolve_safe_workspace_path(workspace, &norm)
        .map_err(|e| P6ReleaseError::ArtifactStorage(e.to_string()))?;
    write_file_atomically(&target, bytes)
        .map_err(|e| P6ReleaseError::ArtifactStorage(e.to_string()))?;
    let sha256 = hex::encode(Sha256::digest(bytes));
    Ok(HashVerifiedArtifactRef {
        rel_path: norm,
        sha256,
        size_bytes: bytes.len() as u64,
        content_kind: content_kind.to_string(),
    })
}

/// Verifies on-disk bytes inside `workspace` against an offloaded [`HashVerifiedArtifactRef`].
pub fn verify_hash_verified_artifact_ref(
    workspace: &Path,
    artifact_ref: &HashVerifiedArtifactRef,
) -> Result<bool, P6ReleaseError> {
    let (_norm, actual_sha) = sha256_workspace_file_safe(workspace, &artifact_ref.rel_path)
        .map_err(|e| P6ReleaseError::ArtifactStorage(e.to_string()))?;
    Ok(actual_sha.eq_ignore_ascii_case(&artifact_ref.sha256))
}

/// Individual release gate evaluation status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReleaseGateCheckItem {
    pub gate_id: String,
    pub passed: bool,
    pub summary: String,
}

/// Release readiness report separating verified offline/transport gates from live host claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct P6ReleaseReadinessReport {
    pub release_candidate_ready_for_file_exchange: bool,
    pub release_candidate_ready_for_live_host_claims: bool,
    pub gates: Vec<ReleaseGateCheckItem>,
    pub skipped_host_fixtures: Vec<String>,
}

/// Evaluates P6-H7 release readiness gates truthfully without promoting unverified live host claims.
pub fn evaluate_p6_release_readiness_gates(
    matrix: &PrimaveraCapabilityMatrix,
    bounds_gate_passed: bool,
    identity_and_recovery_passed: bool,
    stdio_transport_passed: bool,
    streamable_http_transport_passed: bool,
    scale_benchmark_passed: bool,
    skipped_host_fixtures: &[String],
) -> P6ReleaseReadinessReport {
    let host_evidence_passed = matrix.has_verified_host_import()
        && matrix.has_verified_host_reexport()
        && matrix.has_verified_xsd();
    let gates = vec![
        ReleaseGateCheckItem {
            gate_id: "MALFORMED_OVERSIZED_BOUNDS".to_string(),
            passed: bounds_gate_passed,
            summary: if bounds_gate_passed {
                "Malformed inputs and oversized payload bounds verified".to_string()
            } else {
                "Bounds/malformed input gate failed".to_string()
            },
        },
        ReleaseGateCheckItem {
            gate_id: "STALE_IDENTITY_AND_PUBLICATION_RECOVERY".to_string(),
            passed: identity_and_recovery_passed,
            summary: if identity_and_recovery_passed {
                "Wrong/stale identity rejection and H3 journal recovery verified".to_string()
            } else {
                "Identity or recovery gate failed".to_string()
            },
        },
        ReleaseGateCheckItem {
            gate_id: "MCP_STDIO_AND_HTTP_TRANSPORTS".to_string(),
            passed: stdio_transport_passed && streamable_http_transport_passed,
            summary: format!(
                "stdio_passed={}, streamable_http_passed={}",
                stdio_transport_passed, streamable_http_transport_passed
            ),
        },
        ReleaseGateCheckItem {
            gate_id: "SCALE_BENCHMARK_100_TO_10000".to_string(),
            passed: scale_benchmark_passed,
            summary: if scale_benchmark_passed {
                "100 / 1,000 / 5,000 / 10,000 activity scale checks verified".to_string()
            } else {
                "Scale benchmark gate failed".to_string()
            },
        },
        ReleaseGateCheckItem {
            gate_id: "LIVE_HOST_AND_XSD_EVIDENCE".to_string(),
            passed: host_evidence_passed,
            summary: format!(
                "has_verified_xsd={}, has_verified_host_import={}, has_verified_host_reexport={}",
                matrix.has_verified_xsd(),
                matrix.has_verified_host_import(),
                matrix.has_verified_host_reexport(),
            ),
        },
    ];

    let release_candidate_ready_for_file_exchange = bounds_gate_passed
        && identity_and_recovery_passed
        && stdio_transport_passed
        && streamable_http_transport_passed
        && scale_benchmark_passed;
    let release_candidate_ready_for_live_host_claims =
        release_candidate_ready_for_file_exchange && host_evidence_passed;

    P6ReleaseReadinessReport {
        release_candidate_ready_for_file_exchange,
        release_candidate_ready_for_live_host_claims,
        gates,
        skipped_host_fixtures: skipped_host_fixtures.to_vec(),
    }
}

/// Stable structured errors emitted by P6-H7 paging, artifact ref, and cancellation guards.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum P6ReleaseError {
    #[error(
        "[SCHEDULE_CANCELLED_AT_BOUNDARY] Operation cancelled at stage '{stage:?}' after completing {:?}",
        completed_stages
    )]
    CancelledAtBoundary {
        stage: P6WorkflowStage,
        completed_stages: Vec<P6WorkflowStage>,
        recoverable: bool,
    },
    #[error(
        "[INVALID_PAGINATION_LIMIT] Requested page limit {requested_limit} must be in 1..={max_limit}"
    )]
    InvalidPaginationLimit {
        requested_limit: usize,
        max_limit: usize,
    },
    #[error("[ARTIFACT_REF_STORAGE_ERROR] {0}")]
    ArtifactStorage(String),
}
