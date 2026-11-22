//! RFEM 6 Python worker registration, capability contracts, and lifecycle specifications (M6.1).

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
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Worker identifier for CEMP RFEM 6 Python worker.
pub const RFEM_WORKER_ID: &str = "cemp-rfem";

/// M6.1 capability: check RFEM 6 local installation, process running state, gRPC port, and API key.
pub const CAP_RFEM_HEALTH: &str = "rfem.health";

/// M6.1 capability: call official Dlubal Service method `get_application_info()` (0 Core quota cost).
pub const CAP_RFEM_APPLICATION_INFO: &str = "rfem.application_info";

/// M6.2 capability: inspect active RFEM 6 structural model and map into CEMP structural domain.
pub const CAP_RFEM_MODEL_INSPECT: &str = "rfem.model.inspect";

/// M6.3 capability: create isolated RFEM 6 model and populate structural entities and static loads in batched operations.
pub const CAP_RFEM_MODEL_MUTATE: &str = "rfem.model.mutate";

/// M6.4 capability: run finite-element linear static analysis on RFEM 6 model with solver lifecycle tracking.
pub const CAP_RFEM_ANALYSIS_RUN: &str = "rfem.analysis.run";

/// M6.4 capability: read-only solver state reconciliation checking target model reachability and `has_results` without retrying solver.
pub const CAP_RFEM_ANALYSIS_RECONCILE: &str = "rfem.analysis.reconcile";

/// M6.5 capability: read-only results extraction preview verifying target model identity, `has_results()`, and loading inventory (0 Core quota).
pub const CAP_RFEM_RESULTS_PREVIEW: &str = "rfem.results.preview";

/// M6.5 capability: extract and normalize solved RFEM 6 static analysis results into CEMP SI DTOs and EngineeringTables.
pub const CAP_RFEM_RESULTS_EXTRACT: &str = "rfem.results.extract";

/// H5 capability: extract and normalize RFEM 6 dynamic modal + time-history results (`cemp.structural.dynamic_results.v1`).
pub const CAP_RFEM_DYNAMIC_RESULTS_EXTRACT: &str = "rfem.dynamic_results.extract";

/// H5 capability: export RFEM 6 model or printout report (`ifc`, `gltf`, `glb`, `csv`, `xlsx`, `printout_pdf/html/rtf`).
pub const CAP_RFEM_MODEL_EXPORT: &str = "rfem.model.export";

/// Token format identifier for M6.5 results extraction approval tokens.
pub const RESULTS_APPROVAL_TOKEN_VERSION: &str = "v1_results_hmac_sha256";

/// Token format identifier for H5 model/report export approval tokens.
pub const EXPORT_APPROVAL_TOKEN_VERSION: &str = "v1_export_hmac_sha256";

/// Standard installation paths for RFEM 6 on Windows.
pub const DEFAULT_RFEM_6_16_PYTHON_EXE: &str = r"D:\Dlubal\RFEM 6.16\bin\python.exe";
pub const DEFAULT_PROGRAMFILES_RFEM_PYTHON_EXE: &str =
    r"C:\Program Files\Dlubal\RFEM 6.16\bin\python.exe";

// -----------------------------------------------------------------------------
// Typed DTOs for M6.1 Operations
// -----------------------------------------------------------------------------

/// Parameters for `cemp_rfem_health`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemHealthParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Structured health and diagnostic report returned by `cemp_rfem_health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemHealthReport {
    /// Overall readiness status ("READY", "PROCESS_NOT_RUNNING", "GRPC_PORT_UNREACHABLE", "API_KEY_MISSING", "NOT_INSTALLED").
    pub status: String,
    /// Whether RFEM 6 executable was found on system.
    pub installed: bool,
    /// Resolved path to RFEM 6 executable, if found.
    pub rfem_executable: Option<String>,
    /// Whether the RFEM6.exe process is currently active.
    pub process_running: bool,
    /// Whether TCP socket connection to gRPC port succeeded.
    pub grpc_port_reachable: bool,
    /// Target gRPC endpoint host:port.
    pub grpc_endpoint: String,
    /// Whether an API key is configured (never reveals the key value).
    pub api_key_configured: bool,
    /// Source of configured API key ("ENVIRONMENT", "CONFIG_FILE", "NONE").
    pub key_source: String,
    /// Human-readable diagnostic details and remediation guidance.
    pub details: String,
    /// Compatibility policy evaluation summary (M6.8/M6.8.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<serde_json::Value>,
    /// Independent feature-level capability verification (M6.8.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<serde_json::Value>,
}

/// Parameters for `cemp_rfem_application_info`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemApplicationInfoParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Application metadata returned by `cemp_rfem_application_info` via Dlubal Service method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemApplicationInfoReport {
    /// Name of the Dlubal application (e.g. "RFEM 6").
    pub name: String,
    /// Application type code.
    #[serde(rename = "type")]
    pub app_type: String,
    /// Marketing or major version string (e.g. "6.16").
    pub version: String,
    /// Complete build version string (e.g. "6.16.0006.370").
    pub full_version: String,
    /// Whether this RFEM process is running as a headless/server instance.
    pub is_server_instance: bool,
    /// Active UI/API language name (e.g. "English").
    #[serde(default)]
    pub language_name: String,
    /// Numeric active UI/API language identifier when provided by RFEM.
    #[serde(default)]
    pub language_id: Option<i32>,
    /// ISO/BCP-47 language code when RFEM returns a string language code (e.g. "en", "tr").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language_code: Option<String>,
    /// Available licensed product options and add-ons.
    #[serde(default)]
    pub options: Vec<String>,
}

/// Parameters for `cemp_rfem_inspect_model`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemInspectModelParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
}

/// Report returned by `cemp_rfem_inspect_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemInspectModelReport {
    /// Complete structural model normalized to CEMP domain representation (1D + 2D + dynamic).
    pub model: cemp_structural::ExtendedStructuralModel,
    /// High-level 1D entity counts and bounding box summary.
    pub summary: cemp_structural::StructuralModelSummary,
    /// Full extended/dynamic entity counts summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_summary: Option<cemp_structural::ExtendedStructuralModelSummary>,
    /// Whether internal reference and geometric consistency checks passed.
    pub validation_passed: bool,
    /// Diagnostics if validation failed or produced warnings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
}

// -----------------------------------------------------------------------------
// Typed DTOs for M6.3 Operations (Preview & Apply)
// -----------------------------------------------------------------------------

/// Environment variable name for the RFEM mutation approval signing key.
pub const ENV_RFEM_APPROVAL_KEY: &str = "CEMP_RFEM_APPROVAL_KEY";

/// Token format and version identifier for HMAC-SHA256 tokens.
pub const APPROVAL_TOKEN_VERSION: &str = "v2_hmac_sha256";

/// Maximum permitted approval token TTL (24 hours).
pub const MAX_TOKEN_TTL_SECONDS: u64 = cemp_project::security::MAX_APPROVAL_TTL_SECONDS;

pub use cemp_project::security::{
    constant_time_eq, get_approval_signing_key, hmac_sha256, set_test_approval_signing_key,
    validate_nonce_format, ApprovalLedgerSchema, ConsumedNonceEntry,
};

pub const APPROVAL_LEDGER_SCHEMA_VERSION: u32 =
    cemp_project::security::APPROVAL_LEDGER_SCHEMA_VERSION;
pub const APPROVAL_LEDGER_ID: &str = "cemp.rfem.approval_ledger";

/// Replay-protection ledger that records and validates one-time token consumption.
pub struct ApprovalLedger;

impl ApprovalLedger {
    /// Atomically records a consumed nonce, preventing token reuse across processes and restarts.
    pub fn consume_nonce(workspace: Option<&Path>, nonce: &str) -> Result<(), String> {
        cemp_project::security::ApprovalLedger::consume_nonce_in_ledger(
            workspace,
            "rfem_approval_ledger.json",
            APPROVAL_LEDGER_ID,
            nonce,
        )
    }
}

/// Cryptographically bound approval token for RFEM model creation and mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemModelApprovalToken {
    pub token_version: String,
    pub plan_hash: String,
    pub target_model_name: String,
    pub project_id: String,
    pub revision: String,
    pub endpoint: String,
    pub nonce: String,
    pub issued_at_epoch_s: u64,
    pub expires_at_epoch_s: u64,
    pub estimated_core_requests: u32,
    pub token_signature: String,
}

impl RfemModelApprovalToken {
    pub fn generate(
        plan_hash: &str,
        target_model_name: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        let key = get_approval_signing_key()?;
        Self::generate_with_key(
            &key,
            plan_hash,
            target_model_name,
            project_id,
            revision,
            endpoint,
            estimated_core_requests,
            ttl_seconds,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_key(
        key: &[u8],
        plan_hash: &str,
        target_model_name: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        if key.len() < 32 {
            return Err("Signing key must be at least 32 bytes.".into());
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_TOKEN_TTL_SECONDS {
            return Err(format!(
                "TTL must be between 1 and {} seconds (requested: {}).",
                MAX_TOKEN_TTL_SECONDS, ttl_seconds
            ));
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();
        let expires = now + ttl_seconds;
        let nonce = uuid::Uuid::new_v4().to_string();

        let mut token = Self {
            token_version: APPROVAL_TOKEN_VERSION.to_string(),
            plan_hash: plan_hash.to_string(),
            target_model_name: target_model_name.to_string(),
            project_id: project_id.to_string(),
            revision: revision.to_string(),
            endpoint: endpoint.to_string(),
            nonce,
            issued_at_epoch_s: now,
            expires_at_epoch_s: expires,
            estimated_core_requests,
            token_signature: String::new(),
        };

        let payload = token.canonical_payload_to_sign();
        let sig = hmac_sha256(key, payload.as_bytes());
        token.token_signature = hex::encode(sig);
        Ok(token)
    }

    pub fn canonical_payload_to_sign(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.token_version,
            self.plan_hash,
            self.target_model_name,
            self.project_id,
            self.revision,
            self.endpoint,
            self.estimated_core_requests,
            self.issued_at_epoch_s,
            self.expires_at_epoch_s,
            self.nonce,
        )
    }

    pub fn verify(
        &self,
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
        expected_estimated_core_requests: u32,
    ) -> Result<(), String> {
        let key = get_approval_signing_key()?;
        self.verify_with_key(
            &key,
            expected_plan_hash,
            expected_target_model_name,
            expected_project_id,
            expected_revision,
            expected_endpoint,
            expected_estimated_core_requests,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify_with_key(
        &self,
        key: &[u8],
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
        expected_estimated_core_requests: u32,
    ) -> Result<(), String> {
        if self.token_version != APPROVAL_TOKEN_VERSION {
            return Err(format!(
                "Unsupported approval token version: '{}'. Expected: '{}'.",
                self.token_version, APPROVAL_TOKEN_VERSION
            ));
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();

        // 5 seconds clock-skew tolerance for future issue timestamps
        if self.issued_at_epoch_s > now + 5 {
            return Err("Approval token has invalid future issue timestamp.".into());
        }

        if self.expires_at_epoch_s <= self.issued_at_epoch_s
            || self
                .expires_at_epoch_s
                .saturating_sub(self.issued_at_epoch_s)
                > MAX_TOKEN_TTL_SECONDS
        {
            return Err("Approval token TTL violates permitted boundaries.".into());
        }

        if now > self.expires_at_epoch_s {
            return Err(
                "Approval token has expired. Re-run preview to obtain a fresh token.".into(),
            );
        }

        if self.plan_hash != expected_plan_hash {
            return Err(format!(
                "Approval token plan_hash mismatch: token has '{}', but model plan has '{}'. Model was modified after preview.",
                self.plan_hash, expected_plan_hash
            ));
        }

        if self.target_model_name != expected_target_model_name {
            return Err(format!(
                "Approval token target_model_name mismatch: token has '{}', but apply requested '{}'.",
                self.target_model_name, expected_target_model_name
            ));
        }

        if self.project_id != expected_project_id {
            return Err(format!(
                "Approval token project_id mismatch: token has '{}', but apply requested '{}'.",
                self.project_id, expected_project_id
            ));
        }

        if self.revision != expected_revision {
            return Err(format!(
                "Approval token revision mismatch: token has '{}', but apply requested '{}'.",
                self.revision, expected_revision
            ));
        }

        if self.endpoint != expected_endpoint {
            return Err(format!(
                "Approval token endpoint mismatch: token has '{}', but apply requested '{}'.",
                self.endpoint, expected_endpoint
            ));
        }

        if self.estimated_core_requests != expected_estimated_core_requests {
            return Err(format!(
                "Approval token estimated_core_requests mismatch: token has {}, but expected {}.",
                self.estimated_core_requests, expected_estimated_core_requests
            ));
        }

        let payload = self.canonical_payload_to_sign();
        let expected_sig = hmac_sha256(key, payload.as_bytes());
        let provided_sig = hex::decode(&self.token_signature)
            .map_err(|_| "Approval token signature is not valid hex.".to_string())?;

        if !constant_time_eq(&expected_sig, &provided_sig) {
            return Err("Approval token HMAC signature verification failed (tampered token or invalid key).".into());
        }

        Ok(())
    }
}

/// Parameters for `cemp_rfem_model_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemModelPreviewParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Target model name to be created in RFEM.
    pub target_model_name: String,
    /// Complete structural model definition (`ExtendedStructuralModel` or 1D `StructuralModel`) to be created and verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<cemp_structural::ExtendedStructuralModel>,
    /// Optional workspace-contained JSON file path for multi-MB structural models (mutually exclusive with inline `model`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    /// CEMP project identity (default: "DEFAULT").
    pub project_id: Option<String>,
    /// CEMP revision (default: "1").
    pub revision: Option<String>,
}

/// Preview report returned by `cemp_rfem_model_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemModelPreviewReport {
    pub target_model_name: String,
    pub project_id: String,
    pub revision: String,
    pub summary: cemp_structural::StructuralModelSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_summary: Option<cemp_structural::ExtendedStructuralModelSummary>,
    pub validation_passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
    pub estimated_core_requests: u32,
    pub plan_hash: String,
    pub approval_token: RfemModelApprovalToken,
}

/// Parameters for `cemp_rfem_model_apply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemModelApplyParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Target model name to be created in RFEM.
    pub target_model_name: String,
    /// Complete structural model definition (`ExtendedStructuralModel` or 1D `StructuralModel`) to apply (must match preview).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<cemp_structural::ExtendedStructuralModel>,
    /// Optional workspace-contained JSON file path for multi-MB structural models (mutually exclusive with inline `model`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    /// CEMP project identity (default: "DEFAULT").
    pub project_id: Option<String>,
    /// CEMP revision (default: "1").
    pub revision: Option<String>,
    /// Cryptographic approval token issued by preview.
    pub approval_token: RfemModelApprovalToken,
    /// Explicit human authorization confirmation from the trusted MCP client host.
    /// Note: The boolean flag alone does not prove human identity; the trusted MCP client
    /// is the designated authorization authority. The server enforces that this flag is true,
    /// the cryptographic HMAC approval token matches the canonical model and endpoint,
    /// and the token nonce has not been previously consumed in the ApprovalLedger.
    pub approved: bool,
    /// Optional client-side authorization reference or audit identifier from the trusted host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_authorization_reference: Option<String>,
}

/// Closed-loop readback verification report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemVerificationReport {
    pub status: String,
    pub plan_hash: String,
    pub readback_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discrepancies: Vec<String>,
    pub tolerance_used: f64,
}

/// Report returned by `cemp_rfem_model_apply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemModelApplyReport {
    pub status: String,
    pub execution_mode: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    pub project_id: String,
    pub revision: String,
    pub created_counts: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub core_requests_consumed: u32,
    pub service_requests_consumed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_attempted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_failed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_attempted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_failed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_counter_delta: Option<i64>,
    pub verification: RfemVerificationReport,
    pub summary: cemp_structural::StructuralModelSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_summary: Option<cemp_structural::ExtendedStructuralModelSummary>,
}

// -----------------------------------------------------------------------------
// Typed DTOs for M6.4 Operations (Analysis Preview, Run, Reconciliation & Ledger)
// -----------------------------------------------------------------------------

pub const ANALYSIS_APPROVAL_TOKEN_VERSION: &str = "cemp-rfem-analysis-approval-v1";
pub const ANALYSIS_LEDGER_SCHEMA_VERSION: u32 = 1;
pub const ANALYSIS_LEDGER_ID: &str = "cemp.rfem.analysis_ledger";

fn default_analysis_true() -> bool {
    true
}

/// Computes the deterministic SHA-256 canonical hash of an RFEM analysis execution plan.
#[allow(clippy::too_many_arguments)]
pub fn compute_canonical_analysis_plan_hash(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    calculate_all: bool,
    loading_ids: &[i32],
    skip_warnings: bool,
    project_id: &str,
    revision: &str,
    endpoint: &str,
) -> Result<String, String> {
    let mut sorted_loadings = loading_ids.to_vec();
    sorted_loadings.sort_unstable();
    let canonical = serde_json::json!({
        "schema": "cemp.rfem.analysis.plan.v1",
        "target_model_name": target_model_name.trim(),
        "expected_model_id": expected_model_id.map(|s| s.trim().to_ascii_lowercase()),
        "calculate_all": calculate_all,
        "loading_ids": sorted_loadings,
        "skip_warnings": skip_warnings,
        "project_id": project_id.trim(),
        "revision": revision.trim(),
        "endpoint": endpoint.trim(),
    });
    let json = serde_json::to_string(&canonical)
        .map_err(|e| format!("Failed to canonicalize analysis plan: {e}"))?;
    Ok(format!("{:x}", sha2::Sha256::digest(json.as_bytes())))
}

/// Cryptographically bound approval token for RFEM solver analysis execution.
///
/// Bound to canonical analysis plan hash, target model name, optional expected RFEM GUID,
/// loading scope, project metadata, endpoint, and single-use `analysis-<uuid>` nonce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemAnalysisApprovalToken {
    pub token_version: String,
    pub analysis_plan_hash: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub calculate_all: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_ids: Vec<i32>,
    pub skip_warnings: bool,
    pub project_id: String,
    pub revision: String,
    pub endpoint: String,
    pub nonce: String,
    pub issued_at_epoch_s: u64,
    pub expires_at_epoch_s: u64,
    pub estimated_core_requests: u32,
    pub token_signature: String,
}

impl RfemAnalysisApprovalToken {
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        analysis_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        calculate_all: bool,
        loading_ids: &[i32],
        skip_warnings: bool,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        let key = get_approval_signing_key()?;
        Self::generate_with_key(
            &key,
            analysis_plan_hash,
            target_model_name,
            expected_model_id,
            calculate_all,
            loading_ids,
            skip_warnings,
            project_id,
            revision,
            endpoint,
            estimated_core_requests,
            ttl_seconds,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_key(
        key: &[u8],
        analysis_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        calculate_all: bool,
        loading_ids: &[i32],
        skip_warnings: bool,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        if key.len() < 32 {
            return Err("Signing key must be at least 32 bytes.".into());
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_TOKEN_TTL_SECONDS {
            return Err(format!(
                "TTL must be between 1 and {} seconds (requested: {}).",
                MAX_TOKEN_TTL_SECONDS, ttl_seconds
            ));
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();
        let expires = now + ttl_seconds;
        let nonce = format!("analysis-{}", uuid::Uuid::new_v4());
        let mut sorted_loadings = loading_ids.to_vec();
        sorted_loadings.sort_unstable();

        let mut token = Self {
            token_version: ANALYSIS_APPROVAL_TOKEN_VERSION.to_string(),
            analysis_plan_hash: analysis_plan_hash.to_string(),
            target_model_name: target_model_name.trim().to_string(),
            expected_model_id: expected_model_id
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty()),
            calculate_all,
            loading_ids: sorted_loadings,
            skip_warnings,
            project_id: project_id.trim().to_string(),
            revision: revision.trim().to_string(),
            endpoint: endpoint.trim().to_string(),
            nonce,
            issued_at_epoch_s: now,
            expires_at_epoch_s: expires,
            estimated_core_requests,
            token_signature: String::new(),
        };

        let payload = token.canonical_payload_to_sign();
        let sig = hmac_sha256(key, payload.as_bytes());
        token.token_signature = hex::encode(sig);
        Ok(token)
    }

    pub fn canonical_payload_to_sign(&self) -> String {
        let loadings_str = self
            .loading_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.token_version,
            self.analysis_plan_hash,
            self.target_model_name,
            self.expected_model_id.as_deref().unwrap_or(""),
            self.calculate_all,
            loadings_str,
            self.skip_warnings,
            self.project_id,
            self.revision,
            self.endpoint,
            self.estimated_core_requests,
            self.issued_at_epoch_s,
            self.expires_at_epoch_s,
            self.nonce,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify(
        &self,
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_model_id: Option<&str>,
        expected_calculate_all: bool,
        expected_loading_ids: &[i32],
        expected_skip_warnings: bool,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
    ) -> Result<(), String> {
        let key = get_approval_signing_key()?;
        self.verify_with_key(
            &key,
            expected_plan_hash,
            expected_target_model_name,
            expected_model_id,
            expected_calculate_all,
            expected_loading_ids,
            expected_skip_warnings,
            expected_project_id,
            expected_revision,
            expected_endpoint,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify_with_key(
        &self,
        key: &[u8],
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_model_id: Option<&str>,
        expected_calculate_all: bool,
        expected_loading_ids: &[i32],
        expected_skip_warnings: bool,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
    ) -> Result<(), String> {
        if self.token_version != ANALYSIS_APPROVAL_TOKEN_VERSION {
            return Err(format!(
                "Unsupported analysis approval token version: '{}'. Expected: '{}'.",
                self.token_version, ANALYSIS_APPROVAL_TOKEN_VERSION
            ));
        }

        if !self.nonce.starts_with("analysis-") {
            return Err(
                "Analysis approval token nonce must belong to the 'analysis-' domain.".to_string(),
            );
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();

        if self.issued_at_epoch_s > now + 5 {
            return Err("Analysis approval token has invalid future issue timestamp.".into());
        }

        if self.expires_at_epoch_s <= self.issued_at_epoch_s
            || self
                .expires_at_epoch_s
                .saturating_sub(self.issued_at_epoch_s)
                > MAX_TOKEN_TTL_SECONDS
        {
            return Err("Analysis approval token TTL violates permitted boundaries.".into());
        }

        if now > self.expires_at_epoch_s {
            return Err(
                "Analysis approval token has expired. Re-run preview to obtain a fresh token."
                    .into(),
            );
        }

        if self.analysis_plan_hash != expected_plan_hash {
            return Err(format!(
                "Analysis approval token plan_hash mismatch: token has '{}', but request computes '{}'.",
                self.analysis_plan_hash, expected_plan_hash
            ));
        }

        if self.target_model_name != expected_target_model_name.trim() {
            return Err(format!(
                "Analysis approval token target_model_name mismatch: token has '{}', but execution requested '{}'.",
                self.target_model_name, expected_target_model_name
            ));
        }

        let norm_expected_id = expected_model_id
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        if self.expected_model_id != norm_expected_id {
            return Err(format!(
                "Analysis approval token expected_model_id mismatch: token has '{:?}', but execution requested '{:?}'.",
                self.expected_model_id, norm_expected_id
            ));
        }

        let mut sorted_req_loadings = expected_loading_ids.to_vec();
        sorted_req_loadings.sort_unstable();
        if self.calculate_all != expected_calculate_all
            || self.loading_ids != sorted_req_loadings
            || self.skip_warnings != expected_skip_warnings
        {
            return Err(
                "Analysis approval token calculation scope (calculate_all/loading_ids/skip_warnings) does not match request."
                    .into(),
            );
        }

        if self.project_id != expected_project_id.trim()
            || self.revision != expected_revision.trim()
            || self.endpoint != expected_endpoint.trim()
        {
            return Err(
                "Analysis approval token project/revision/endpoint binding mismatch.".into(),
            );
        }

        let payload = self.canonical_payload_to_sign();
        let expected_sig = hmac_sha256(key, payload.as_bytes());
        let provided_sig = hex::decode(&self.token_signature)
            .map_err(|_| "Analysis approval token signature is not valid hex.".to_string())?;

        if !constant_time_eq(&expected_sig, &provided_sig) {
            return Err(
                "Analysis approval token HMAC signature verification failed (tampered token or invalid key)."
                    .into(),
            );
        }

        Ok(())
    }
}

/// Persistent operation record stored in `.cemp/rfem_analysis_ledger.json` to prevent duplicate
/// solver submissions while an operation is in-flight or requires reconciliation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AnalysisLedgerRecord {
    pub target_key: String,
    pub operation_id: String,
    pub correlation_id: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub analysis_plan_hash: String,
    pub status: String,
    pub lifecycle_state: cemp_structural::SolverLifecycleState,
    pub unresolved: bool,
    pub updated_at_epoch_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AnalysisLedgerSchema {
    pub version: u32,
    pub ledger_id: String,
    pub updated_at_epoch_ms: u64,
    pub operations: std::collections::HashMap<String, AnalysisLedgerRecord>,
}

/// Persistent single-target guard preventing duplicate `calculate_all`/`calculate_specific` retries
/// when an analysis operation is in-flight or unresolved (`TIMED_OUT` / `CONNECTION_LOST` / `RECONCILIATION_REQUIRED`).
pub struct AnalysisOperationLedger;

impl AnalysisOperationLedger {
    pub fn canonical_target_key(
        target_model_name: Option<&str>,
        expected_model_id: Option<&str>,
    ) -> String {
        let name = target_model_name.unwrap_or("").trim();
        let guid = expected_model_id
            .map(|g| g.trim().to_ascii_lowercase())
            .unwrap_or_default();
        format!("model:{name}|guid:{guid}")
    }

    fn read_and_update<F, R>(workspace: &Path, mut op: F) -> Result<R, String>
    where
        F: FnMut(&mut AnalysisLedgerSchema, u64) -> Result<R, String>,
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_millis() as u64;

        let ledger_dir = workspace.join(".cemp");
        std::fs::create_dir_all(&ledger_dir).map_err(|e| {
            format!(
                "Failed to create analysis ledger directory '{}': {e}",
                ledger_dir.display()
            )
        })?;

        let lock_path = ledger_dir.join("rfem_analysis_ledger.lock");
        let _lock =
            cemp_project::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))?;

        let ledger_file = ledger_dir.join("rfem_analysis_ledger.json");
        let mut ledger = if ledger_file.exists() {
            let contents = std::fs::read_to_string(&ledger_file).map_err(|e| {
                format!(
                    "Failed to read analysis ledger '{}': {e}. Fail-closed.",
                    ledger_file.display()
                )
            })?;
            let parsed: AnalysisLedgerSchema = serde_json::from_str(&contents).map_err(|e| {
                format!(
                    "Analysis ledger '{}' is corrupted: {e}. Fail-closed.",
                    ledger_file.display()
                )
            })?;
            if parsed.version != ANALYSIS_LEDGER_SCHEMA_VERSION
                || parsed.ledger_id != ANALYSIS_LEDGER_ID
            {
                return Err(format!(
                    "Unsupported analysis ledger version/identity in '{}'. Fail-closed.",
                    ledger_file.display()
                ));
            }
            parsed
        } else {
            AnalysisLedgerSchema {
                version: ANALYSIS_LEDGER_SCHEMA_VERSION,
                ledger_id: ANALYSIS_LEDGER_ID.to_string(),
                updated_at_epoch_ms: now_ms,
                operations: std::collections::HashMap::new(),
            }
        };

        let result = op(&mut ledger, now_ms)?;
        ledger.updated_at_epoch_ms = now_ms;

        let bytes = serde_json::to_vec_pretty(&ledger)
            .map_err(|e| format!("Failed to serialize analysis ledger: {e}"))?;

        cemp_project::write_file_atomically(&ledger_file, &bytes).map_err(|e| {
            format!(
                "Failed to atomically commit analysis ledger '{}': {e}",
                ledger_file.display()
            )
        })?;

        Ok(result)
    }

    /// Checks whether an unresolved operation already exists for `(target_model_name, expected_model_id)`,
    /// and if none exists, registers the new operation as active (`Submitted`).
    pub fn begin_operation(
        workspace: &Path,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        operation_id: &str,
        correlation_id: &str,
        analysis_plan_hash: &str,
    ) -> Result<(), String> {
        let key = Self::canonical_target_key(Some(target_model_name), expected_model_id);
        Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(existing) = ledger.operations.get(&key) {
                if existing.unresolved {
                    return Err(format!(
                        "Unresolved solver operation '{}' (correlation_id='{}', state={:?}, status='{}') exists for target '{}' (GUID={:?}). Automatic solver retry is strictly forbidden; run read-only reconciliation first.",
                        existing.operation_id,
                        existing.correlation_id,
                        existing.lifecycle_state,
                        existing.status,
                        existing.target_model_name,
                        existing.expected_model_id,
                    ));
                }
            }
            ledger.operations.insert(
                key.clone(),
                AnalysisLedgerRecord {
                    target_key: key.clone(),
                    operation_id: operation_id.to_string(),
                    correlation_id: correlation_id.to_string(),
                    target_model_name: target_model_name.to_string(),
                    expected_model_id: expected_model_id.map(|s| s.to_string()),
                    analysis_plan_hash: analysis_plan_hash.to_string(),
                    status: "SUBMITTED".to_string(),
                    lifecycle_state: cemp_structural::SolverLifecycleState::Submitted,
                    unresolved: true,
                    updated_at_epoch_ms: now_ms,
                    message: Some("Operation registered before solver submission".to_string()),
                },
            );
            Ok(())
        })
    }

    /// Updates operation state in the ledger. Only terminal non-reconciliation outcomes clear `unresolved`.
    pub fn finish_operation(
        workspace: &Path,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        operation_id: &str,
        status: &str,
        lifecycle_state: cemp_structural::SolverLifecycleState,
        message: Option<String>,
    ) -> Result<(), String> {
        let key = Self::canonical_target_key(Some(target_model_name), expected_model_id);
        let remains_unresolved = lifecycle_state.requires_reconciliation();
        Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(existing) = ledger.operations.get_mut(&key) {
                if existing.operation_id == operation_id {
                    existing.status = status.to_string();
                    existing.lifecycle_state = lifecycle_state;
                    existing.unresolved = remains_unresolved;
                    existing.updated_at_epoch_ms = now_ms;
                    existing.message = message.clone();
                }
            }
            Ok(())
        })
    }

    /// Marks an unresolved operation as acknowledged/cleared after operator/reconciliation inspection.
    pub fn resolve_unresolved_operation(
        workspace: &Path,
        target_model_name: Option<&str>,
        expected_model_id: Option<&str>,
        resolution_note: &str,
    ) -> Result<bool, String> {
        let key = Self::canonical_target_key(target_model_name, expected_model_id);
        Self::read_and_update(workspace, |ledger, now_ms| {
            if let Some(existing) = ledger.operations.get_mut(&key) {
                if existing.unresolved {
                    existing.unresolved = false;
                    existing.status = "RECONCILED_CLEARED".to_string();
                    existing.updated_at_epoch_ms = now_ms;
                    existing.message = Some(resolution_note.to_string());
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    /// Reads an existing record if present without mutating state.
    pub fn get_record(
        workspace: &Path,
        target_model_name: Option<&str>,
        expected_model_id: Option<&str>,
    ) -> Result<Option<AnalysisLedgerRecord>, String> {
        let ledger_file = workspace.join(".cemp").join("rfem_analysis_ledger.json");
        if !ledger_file.exists() {
            return Ok(None);
        }
        let contents = std::fs::read_to_string(&ledger_file).map_err(|e| e.to_string())?;
        let parsed: AnalysisLedgerSchema =
            serde_json::from_str(&contents).map_err(|e| e.to_string())?;
        let key = Self::canonical_target_key(target_model_name, expected_model_id);
        Ok(parsed.operations.get(&key).cloned())
    }
}

/// Parameters for non-mutating `preview_rfem_analysis_workflow` and harness `--preview-analysis`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemAnalysisPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    #[serde(default = "default_analysis_true")]
    pub calculate_all: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_ids: Vec<i32>,
    #[serde(default = "default_analysis_true")]
    pub skip_warnings: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

/// Non-mutating preview report returned before authorizing live solver execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemAnalysisPreviewReport {
    pub status: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub calculate_all: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_ids: Vec<i32>,
    pub skip_warnings: bool,
    pub project_id: String,
    pub revision: String,
    pub estimated_core_requests: u32,
    pub estimated_service_requests: u32,
    pub validation_passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
    pub analysis_plan_hash: String,
    pub approval_token: RfemAnalysisApprovalToken,
}

/// Parameters for read-only `rfem.analysis.reconcile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemAnalysisReconcileParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_results_before: Option<bool>,
    #[serde(default)]
    pub clear_unresolved_if_verified: bool,
}

/// Read-only reconciliation report emitted when solver state is uncertain after timeout or connection loss.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemAnalysisReconciliationReport {
    pub status: String,
    pub reachable: bool,
    pub model_found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_results_before: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_results: Option<bool>,
    pub reconciled_outcome: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reconciliation_notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub execution_mode: String,
    pub is_fake_solver: bool,
    pub core_requests_consumed: u32,
    pub core_requests_attempted: u32,
    pub core_requests_failed: u32,
    pub service_requests_consumed: u32,
    pub service_requests_attempted: u32,
    pub service_requests_failed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_counter_delta: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(default)]
    pub unresolved_ledger_cleared: bool,
}

/// Parameters for `cemp_rfem_analysis_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemAnalysisRunParams {
    /// Target gRPC host (default: "127.0.0.1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Target RFEM model name. Strongly bound during target resolution (no silent active-model fallback).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model_name: Option<String>,
    /// Optional exact RFEM ModelId GUID to enforce model identity (`ERR_MODEL_ID_MISMATCH` on mismatch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    /// CEMP project identity (default: "DEFAULT").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// CEMP revision (default: "1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Whether to calculate all load cases and combinations (default: true).
    #[serde(default = "default_analysis_true")]
    pub calculate_all: bool,
    /// Specific loading IDs (load cases/combinations) to calculate if `calculate_all` is false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_ids: Vec<i32>,
    /// Whether to skip warning dialogs in RFEM (default: true).
    #[serde(default = "default_analysis_true")]
    pub skip_warnings: bool,
    /// Explicit opt-in required only if neither `target_model_name` nor `expected_model_id` is supplied (default: false).
    #[serde(default)]
    pub allow_active_model_fallback: bool,
    /// Plan-bound HMAC approval token issued by `preview_rfem_analysis_workflow`.
    /// Required for analysis execution (`approved: true` without valid token fails closed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_token: Option<RfemAnalysisApprovalToken>,
    /// Explicit human authorization confirmation from trusted MCP host.
    pub approved: bool,
    /// Optional client-side authorization reference or audit identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_authorization_reference: Option<String>,
}

impl Default for RfemAnalysisRunParams {
    fn default() -> Self {
        Self {
            host: None,
            port: None,
            target_model_name: None,
            expected_model_id: None,
            project_id: None,
            revision: None,
            calculate_all: true,
            loading_ids: Vec::new(),
            skip_warnings: true,
            allow_active_model_fallback: false,
            approval_token: None,
            approved: false,
            client_authorization_reference: None,
        }
    }
}

/// Execution report returned by `cemp_rfem_analysis_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemAnalysisRunReport {
    /// High-level status ("COMPLETED", "FAILED", "RESULTS_UNAVAILABLE", "RECONCILIATION_REQUIRED", "TIMED_OUT", "CANCELLED").
    pub status: String,
    /// Formal lifecycle state.
    pub lifecycle_state: cemp_structural::SolverLifecycleState,
    /// Execution mode ("live" or "mock").
    #[serde(default)]
    pub execution_mode: String,
    /// Unique operation identifier for audit correlation.
    #[serde(default)]
    pub operation_id: String,
    /// Unique correlation identifier across worker and reconciliation calls.
    #[serde(default)]
    pub correlation_id: String,
    /// Canonical SHA-256 hash of the authorized analysis plan.
    #[serde(default)]
    pub analysis_plan_hash: String,
    /// Target RFEM model name.
    pub model_name: String,
    /// Exact RFEM ModelId GUID resolved by worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    /// Whether the solver execution succeeded.
    pub succeeded: bool,
    /// Baseline `has_results()` state recorded BEFORE submitting solver execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_results_before: Option<bool>,
    /// Whether results were verified to exist in the model after calculation.
    pub has_results: bool,
    /// Summary message or calculation exit note.
    pub message: String,
    /// Raw warnings collected from Dlubal API warning collector.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Structured diagnostics emitted by solver or preflight checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<cemp_structural::SolverDiagnostic>,
    /// History of lifecycle events traversed during execution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lifecycle_history: Vec<cemp_structural::SolverLifecycleEvent>,
    /// Calculation wall-clock elapsed time in milliseconds.
    pub elapsed_ms: u64,
    /// Core API requests succeeded/consumed by calculation (1 Core request per calculate operation in live RFEM).
    pub core_requests_consumed: u32,
    /// Service API queries succeeded/consumed (e.g. `get_model_list`, `get_model_main_parameters`, `has_results`).
    pub service_requests_consumed: u32,
    /// Total Core API attempts (including failures).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_attempted: Option<u32>,
    /// Failed Core API calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_failed: Option<u32>,
    /// Total Service API attempts (including failures).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_attempted: Option<u32>,
    /// Failed Service API calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_failed: Option<u32>,
    /// Dlubal `SubscriptionInfo.api_requests_count` before calculation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_before: Option<i64>,
    /// Dlubal `SubscriptionInfo.api_requests_count` after calculation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_after: Option<i64>,
    /// Observed server subscription delta (`after - before`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_counter_delta: Option<i64>,
    /// Read-only reconciliation report when timeout/connection-loss/interrupted verification occurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconciliation: Option<RfemAnalysisReconciliationReport>,
    /// Explicit note documenting synchronous Dlubal gRPC RPC observation boundaries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synchronous_rpc_observation_note: Option<String>,
    /// CRITICAL AUDIT FLAG: True if calculation was executed against a simulated/fake/mock solver.
    /// Under no circumstances may a mock or fake solver report `is_fake_solver: false`.
    pub is_fake_solver: bool,
}

// -----------------------------------------------------------------------------
// Typed DTOs for M6.5 Operations (Results Preview, Approval, Extract & Persistence)
// -----------------------------------------------------------------------------

/// Default relative workspace path template for persisted M6.5 structural result bundles.
pub fn default_results_output_path(target_model_name: &str) -> String {
    let sanitized: String = target_model_name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if sanitized.is_empty() {
        "rfem_model".to_string()
    } else {
        sanitized
    };
    format!("cemp_rfem_results_{stem}.json")
}

/// Normalizes loading filter values for deterministic canonical hashing and binding.
pub fn canonicalize_loading_filter(filter: Option<&[String]>) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    if let Some(items) = filter {
        for item in items {
            let trimmed = item.trim();
            if !trimmed.is_empty() {
                set.insert(trimmed.to_string());
            }
        }
    }
    set.into_iter().collect()
}

/// Computes canonical SHA-256 hash binding all parameters of an authorized RFEM result extraction plan.
#[allow(clippy::too_many_arguments)]
pub fn compute_canonical_results_plan_hash(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    loading_filter: &[String],
    output_path: &str,
    display_length_unit: cemp_units::EngineeringUnit,
    display_angle_unit: cemp_units::EngineeringUnit,
    display_force_unit: cemp_units::EngineeringUnit,
    display_moment_unit: cemp_units::EngineeringUnit,
    project_id: &str,
    revision: &str,
    endpoint: &str,
) -> Result<String, String> {
    #[derive(Serialize)]
    struct CanonicalResultsPlan<'a> {
        target_model_name: &'a str,
        expected_model_id: Option<String>,
        loading_filter: Vec<String>,
        output_path: &'a str,
        display_length_unit: &'a str,
        display_angle_unit: &'a str,
        display_force_unit: &'a str,
        display_moment_unit: &'a str,
        project_id: &'a str,
        revision: &'a str,
        endpoint: &'a str,
        schema: &'static str,
    }

    let norm_guid = expected_model_id
        .map(|g| g.trim().to_ascii_lowercase())
        .filter(|g| !g.is_empty());

    let canonical = CanonicalResultsPlan {
        target_model_name: target_model_name.trim(),
        expected_model_id: norm_guid,
        loading_filter: canonicalize_loading_filter(Some(loading_filter)),
        output_path: output_path.trim(),
        display_length_unit: display_length_unit.symbol(),
        display_angle_unit: display_angle_unit.symbol(),
        display_force_unit: display_force_unit.symbol(),
        display_moment_unit: display_moment_unit.symbol(),
        project_id: project_id.trim(),
        revision: revision.trim(),
        endpoint: endpoint.trim(),
        schema: "cemp.rfem.results.plan.v1",
    };

    let bytes = serde_json::to_vec(&canonical).map_err(|e| e.to_string())?;
    Ok(hex::encode(sha2::Sha256::digest(&bytes)))
}

/// Cryptographic HMAC-SHA256 approval token bound to a specific RFEM results extraction plan (`results-` nonce domain).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemResultsApprovalToken {
    pub token_version: String,
    pub results_plan_hash: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_filter: Vec<String>,
    pub output_path: String,
    pub project_id: String,
    pub revision: String,
    pub endpoint: String,
    pub nonce: String,
    pub issued_at_epoch_s: u64,
    pub expires_at_epoch_s: u64,
    pub estimated_core_requests: u32,
    pub token_signature: String,
}

impl RfemResultsApprovalToken {
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        results_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        loading_filter: &[String],
        output_path: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        let key = get_approval_signing_key()?;
        Self::generate_with_key(
            &key,
            results_plan_hash,
            target_model_name,
            expected_model_id,
            loading_filter,
            output_path,
            project_id,
            revision,
            endpoint,
            estimated_core_requests,
            ttl_seconds,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_key(
        key: &[u8],
        results_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        loading_filter: &[String],
        output_path: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        estimated_core_requests: u32,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        if key.len() < 32 {
            return Err("Signing key must be at least 32 bytes.".into());
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_TOKEN_TTL_SECONDS {
            return Err(format!(
                "TTL must be between 1 and {} seconds (requested: {}).",
                MAX_TOKEN_TTL_SECONDS, ttl_seconds
            ));
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();
        let expires = now + ttl_seconds;
        let nonce = format!("results-{}", uuid::Uuid::new_v4());
        let sorted_filters = canonicalize_loading_filter(Some(loading_filter));

        let mut token = Self {
            token_version: RESULTS_APPROVAL_TOKEN_VERSION.to_string(),
            results_plan_hash: results_plan_hash.to_string(),
            target_model_name: target_model_name.trim().to_string(),
            expected_model_id: expected_model_id
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty()),
            loading_filter: sorted_filters,
            output_path: output_path.trim().to_string(),
            project_id: project_id.trim().to_string(),
            revision: revision.trim().to_string(),
            endpoint: endpoint.trim().to_string(),
            nonce,
            issued_at_epoch_s: now,
            expires_at_epoch_s: expires,
            estimated_core_requests,
            token_signature: String::new(),
        };

        let payload = token.canonical_payload_to_sign();
        let sig = hmac_sha256(key, payload.as_bytes());
        token.token_signature = hex::encode(sig);
        Ok(token)
    }

    pub fn canonical_payload_to_sign(&self) -> String {
        let filters_str = self.loading_filter.join(",");
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.token_version,
            self.results_plan_hash,
            self.target_model_name,
            self.expected_model_id.as_deref().unwrap_or(""),
            filters_str,
            self.output_path,
            self.project_id,
            self.revision,
            self.endpoint,
            self.estimated_core_requests,
            self.issued_at_epoch_s,
            self.expires_at_epoch_s,
            self.nonce,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify(
        &self,
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_model_id: Option<&str>,
        expected_loading_filter: &[String],
        expected_output_path: &str,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
    ) -> Result<(), String> {
        let key = get_approval_signing_key()?;
        self.verify_with_key(
            &key,
            expected_plan_hash,
            expected_target_model_name,
            expected_model_id,
            expected_loading_filter,
            expected_output_path,
            expected_project_id,
            expected_revision,
            expected_endpoint,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify_with_key(
        &self,
        key: &[u8],
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_model_id: Option<&str>,
        expected_loading_filter: &[String],
        expected_output_path: &str,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
    ) -> Result<(), String> {
        if self.token_version != RESULTS_APPROVAL_TOKEN_VERSION {
            return Err(format!(
                "Unsupported results approval token version: '{}'. Expected: '{}'.",
                self.token_version, RESULTS_APPROVAL_TOKEN_VERSION
            ));
        }

        if !self.nonce.starts_with("results-") {
            return Err(
                "Results approval token nonce must belong to the 'results-' domain.".to_string(),
            );
        }

        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();

        if self.issued_at_epoch_s > now + 5 {
            return Err("Results approval token has invalid future issue timestamp.".into());
        }

        if self.expires_at_epoch_s <= self.issued_at_epoch_s
            || self
                .expires_at_epoch_s
                .saturating_sub(self.issued_at_epoch_s)
                > MAX_TOKEN_TTL_SECONDS
        {
            return Err("Results approval token TTL violates permitted boundaries.".into());
        }

        if now > self.expires_at_epoch_s {
            return Err(
                "Results approval token has expired. Re-run preview to obtain a fresh token."
                    .into(),
            );
        }

        if self.results_plan_hash != expected_plan_hash {
            return Err(format!(
                "Results approval token plan_hash mismatch: token has '{}', but request computes '{}'.",
                self.results_plan_hash, expected_plan_hash
            ));
        }

        if self.target_model_name != expected_target_model_name.trim() {
            return Err(format!(
                "Results approval token target_model_name mismatch: token has '{}', but execution requested '{}'.",
                self.target_model_name, expected_target_model_name
            ));
        }

        let norm_expected_id = expected_model_id
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        if self.expected_model_id != norm_expected_id {
            return Err(format!(
                "Results approval token expected_model_id mismatch: token has '{:?}', but execution requested '{:?}'.",
                self.expected_model_id, norm_expected_id
            ));
        }

        let sorted_req_filters = canonicalize_loading_filter(Some(expected_loading_filter));
        if self.loading_filter != sorted_req_filters
            || self.output_path != expected_output_path.trim()
        {
            return Err(
                "Results approval token extraction scope (loading_filter/output_path) does not match request."
                    .into(),
            );
        }

        if self.project_id != expected_project_id.trim()
            || self.revision != expected_revision.trim()
            || self.endpoint != expected_endpoint.trim()
        {
            return Err(
                "Results approval token project/revision/endpoint binding mismatch.".into(),
            );
        }

        let payload = self.canonical_payload_to_sign();
        let expected_sig = hmac_sha256(key, payload.as_bytes());
        let provided_sig = hex::decode(&self.token_signature)
            .map_err(|_| "Results approval token signature is not valid hex.".to_string())?;

        if !constant_time_eq(&expected_sig, &provided_sig) {
            return Err(
                "Results approval token HMAC signature verification failed (tampered token or invalid key)."
                    .into(),
            );
        }

        Ok(())
    }
}

/// Parameters for `cemp_rfem_results_preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemResultsPreviewParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Exact RFEM model name containing solved results.
    pub target_model_name: String,
    /// Optional RFEM ModelId GUID pinning the exact target model instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    /// Optional loading name filter(s) (e.g., ["CO1", "LC1"]). Empty extracts all solved loadings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_filter: Option<Vec<String>>,
    /// Relative workspace path for persisted result bundle JSON artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// Also preview/plan extraction of 2D surface plate internal forces (`m_x`, `m_y`, `n_x`).
    #[serde(default)]
    pub include_surface_results: bool,
    /// Also preview/plan dynamic modal + time-history extraction (`cemp_rfem_dynamic_results_extract`).
    #[serde(default)]
    pub include_dynamic: bool,
    /// Display unit for displacement/station columns in generated EngineeringTables (default: m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_length_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for rotation columns in generated EngineeringTables (default: rad).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_angle_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for force/reaction columns in generated EngineeringTables (default: N).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_force_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for moment columns in generated EngineeringTables (default: N·m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_moment_unit: Option<cemp_units::EngineeringUnit>,
    /// Project identifier for provenance.
    pub project_id: Option<String>,
    /// Project revision string for provenance.
    pub revision: Option<String>,
}

/// Read-only preview report and plan-bound approval token for `cemp_rfem_results_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemResultsPreviewReport {
    pub status: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_filter: Vec<String>,
    pub output_path: String,
    pub display_length_unit: cemp_units::EngineeringUnit,
    pub display_angle_unit: cemp_units::EngineeringUnit,
    pub display_force_unit: cemp_units::EngineeringUnit,
    pub display_moment_unit: cemp_units::EngineeringUnit,
    pub project_id: String,
    pub revision: String,
    pub estimated_core_requests: u32,
    pub estimated_service_requests: u32,
    pub planned_result_types: Vec<String>,
    pub validation_passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
    pub results_plan_hash: String,
    pub approval_token: RfemResultsApprovalToken,
}

/// Parameters for `cemp_rfem_results_extract`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemResultsExtractParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Exact RFEM model name containing solved results.
    pub target_model_name: String,
    /// Optional RFEM ModelId GUID pinning the exact target model instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    /// Optional loading name filter(s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_filter: Option<Vec<String>>,
    /// Also extract 2D surface internal forces (`m_x`, `m_y`, `n_x`) into the result bundle.
    #[serde(default)]
    pub include_surface_results: bool,
    /// Relative workspace path where validated StructuralResultBundle JSON will be persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// Display unit for displacement/station columns in EngineeringTables (default: m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_length_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for rotation columns in EngineeringTables (default: rad).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_angle_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for force/reaction columns in EngineeringTables (default: N).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_force_unit: Option<cemp_units::EngineeringUnit>,
    /// Display unit for moment columns in EngineeringTables (default: N·m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_moment_unit: Option<cemp_units::EngineeringUnit>,
    /// Project identifier for provenance.
    pub project_id: Option<String>,
    /// Project revision string for provenance.
    pub revision: Option<String>,
    /// Explicit approval flag (MUST be true).
    pub approved: bool,
    /// Cryptographic HMAC-SHA256 approval token returned by `cemp_rfem_results_preview`.
    pub approval_token: RfemResultsApprovalToken,
}

/// Complete audit report returned by `cemp_rfem_results_extract`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemResultsExtractReport {
    pub status: String,
    pub verification_level: String,
    pub execution_mode: String,
    pub operation_id: String,
    pub correlation_id: String,
    pub results_plan_hash: String,
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    pub has_results: bool,
    pub output_path: String,
    pub persisted_bytes: u64,
    pub file_sha256: String,
    pub readback_sha256: String,
    pub readback_verified: bool,
    pub manifest_registered: bool,
    pub bundle: cemp_structural::StructuralResultBundle,
    pub core_requests_consumed: u32,
    pub service_requests_consumed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_attempted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_requests_failed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_attempted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_requests_failed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_counter_delta: Option<i64>,
    pub elapsed_ms: u64,
    pub is_fake_solver: bool,
}

// -----------------------------------------------------------------------------
// Typed DTOs for H5 Operations (Dynamic Results Extraction & Model/Report Export)
// -----------------------------------------------------------------------------

/// Parameters for `cemp_rfem_dynamic_results_extract`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemDynamicResultsExtractParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Exact RFEM model name containing solved dynamic results.
    pub target_model_name: String,
    /// Optional RFEM ModelId GUID pinning the exact target model instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    /// Modal analysis setting ID to extract (default: 1).
    #[serde(default)]
    pub modal_setting_id: Option<u32>,
    /// Time-history analysis case IDs to extract (default: `[1]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_history_case_ids: Option<Vec<u32>>,
    /// Relative workspace path where validated StructuralDynamicResultBundle JSON will be persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// Project identifier for provenance.
    pub project_id: Option<String>,
    /// Project revision string for provenance.
    pub revision: Option<String>,
    /// Explicit approval flag (MUST be true).
    pub approved: bool,
    /// Cryptographic HMAC-SHA256 approval token returned by `cemp_rfem_results_preview`.
    pub approval_token: RfemResultsApprovalToken,
}

/// Complete audit report returned by `cemp_rfem_dynamic_results_extract`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemDynamicResultsExtractReport {
    pub status: String,
    pub verification_level: String,
    pub execution_mode: String,
    pub operation_id: String,
    pub correlation_id: String,
    pub results_plan_hash: String,
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    pub has_results: bool,
    pub output_path: String,
    pub persisted_bytes: u64,
    pub file_sha256: String,
    pub readback_sha256: String,
    pub readback_verified: bool,
    pub manifest_registered: bool,
    pub bundle: cemp_structural::StructuralDynamicResultBundle,
    pub core_requests_consumed: u32,
    pub service_requests_consumed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_requests_after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlubal_subscription_counter_delta: Option<i64>,
    pub elapsed_ms: u64,
    pub is_fake_solver: bool,
}

/// Computes canonical SHA-256 plan hash for an RFEM export operation.
#[allow(clippy::too_many_arguments)]
pub fn compute_canonical_export_plan_hash(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    export_format: &str,
    output_path: &str,
    printout_report_no: u32,
    table_type: Option<&str>,
    project_id: &str,
    revision: &str,
    endpoint: &str,
) -> Result<String, String> {
    let canonical = serde_json::json!({
        "schema": "cemp.rfem.export.plan.v1",
        "target_model_name": target_model_name.trim(),
        "expected_model_id": expected_model_id.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()),
        "export_format": export_format.trim().to_ascii_lowercase(),
        "output_path": output_path.trim(),
        "printout_report_no": printout_report_no,
        "table_type": table_type.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        "project_id": project_id.trim(),
        "revision": revision.trim(),
        "endpoint": endpoint.trim(),
    });
    let bytes = serde_json::to_vec(&canonical).map_err(|e| e.to_string())?;
    Ok(hex::encode(sha2::Sha256::digest(&bytes)))
}

/// Cryptographically bound approval token for RFEM native model/report exports (`export-` nonce domain).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemExportApprovalToken {
    pub token_version: String,
    pub export_plan_hash: String,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub export_format: String,
    pub output_path: String,
    pub project_id: String,
    pub revision: String,
    pub endpoint: String,
    pub nonce: String,
    pub issued_at_epoch_s: u64,
    pub expires_at_epoch_s: u64,
    pub token_signature: String,
}

impl RfemExportApprovalToken {
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        export_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        export_format: &str,
        output_path: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        let key = get_approval_signing_key()?;
        Self::generate_with_key(
            &key,
            export_plan_hash,
            target_model_name,
            expected_model_id,
            export_format,
            output_path,
            project_id,
            revision,
            endpoint,
            ttl_seconds,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_key(
        key: &[u8],
        export_plan_hash: &str,
        target_model_name: &str,
        expected_model_id: Option<&str>,
        export_format: &str,
        output_path: &str,
        project_id: &str,
        revision: &str,
        endpoint: &str,
        ttl_seconds: u64,
    ) -> Result<Self, String> {
        if key.len() < 32 {
            return Err("Signing key must be at least 32 bytes.".into());
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_TOKEN_TTL_SECONDS {
            return Err(format!(
                "TTL must be between 1 and {MAX_TOKEN_TTL_SECONDS} seconds."
            ));
        }
        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();
        let nonce = format!("export-{}", uuid::Uuid::new_v4());
        let mut token = Self {
            token_version: EXPORT_APPROVAL_TOKEN_VERSION.to_string(),
            export_plan_hash: export_plan_hash.to_string(),
            target_model_name: target_model_name.trim().to_string(),
            expected_model_id: expected_model_id
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty()),
            export_format: export_format.trim().to_ascii_lowercase(),
            output_path: output_path.trim().to_string(),
            project_id: project_id.trim().to_string(),
            revision: revision.trim().to_string(),
            endpoint: endpoint.trim().to_string(),
            nonce,
            issued_at_epoch_s: now,
            expires_at_epoch_s: now + ttl_seconds,
            token_signature: String::new(),
        };
        let sig = hmac_sha256(key, token.canonical_payload_to_sign().as_bytes());
        token.token_signature = hex::encode(sig);
        Ok(token)
    }

    pub fn canonical_payload_to_sign(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.token_version,
            self.export_plan_hash,
            self.target_model_name,
            self.expected_model_id.as_deref().unwrap_or(""),
            self.export_format,
            self.output_path,
            self.project_id,
            self.revision,
            self.endpoint,
            self.issued_at_epoch_s,
            self.expires_at_epoch_s,
            self.nonce,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify(
        &self,
        expected_plan_hash: &str,
        expected_target_model_name: &str,
        expected_model_id: Option<&str>,
        expected_export_format: &str,
        expected_output_path: &str,
        expected_project_id: &str,
        expected_revision: &str,
        expected_endpoint: &str,
    ) -> Result<(), String> {
        let key = get_approval_signing_key()?;
        if self.token_version != EXPORT_APPROVAL_TOKEN_VERSION {
            return Err("Unsupported export approval token version.".into());
        }
        if !self.nonce.starts_with("export-") {
            return Err("Export approval token nonce must belong to 'export-' domain.".into());
        }
        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();
        if self.issued_at_epoch_s > now + 5
            || self.expires_at_epoch_s <= self.issued_at_epoch_s
            || self.expires_at_epoch_s - self.issued_at_epoch_s > MAX_TOKEN_TTL_SECONDS
            || now > self.expires_at_epoch_s
        {
            return Err("Export approval token timestamp/TTL is invalid or expired.".into());
        }
        let norm_exp_id = expected_model_id
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        if self.export_plan_hash != expected_plan_hash
            || self.target_model_name != expected_target_model_name.trim()
            || self.expected_model_id != norm_exp_id
            || self.export_format != expected_export_format.trim().to_ascii_lowercase()
            || self.output_path != expected_output_path.trim()
            || self.project_id != expected_project_id.trim()
            || self.revision != expected_revision.trim()
            || self.endpoint != expected_endpoint.trim()
        {
            return Err("Export approval token binding mismatch.".into());
        }
        let expected_sig = hex::encode(hmac_sha256(
            &key,
            self.canonical_payload_to_sign().as_bytes(),
        ));
        if !constant_time_eq(self.token_signature.as_bytes(), expected_sig.as_bytes()) {
            return Err("Export approval token cryptographic signature invalid.".into());
        }
        validate_nonce_format(&self.nonce)?;
        Ok(())
    }
}

/// Parameters for `cemp_rfem_export_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemExportPreviewParams {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    /// Export format: `ifc`, `gltf`, `glb`, `csv`, `xlsx`, `printout_pdf`, `printout_html`, `printout_rtf` (fail-closed on `dxf`).
    pub export_format: String,
    /// Relative workspace path for the exported deliverable file.
    pub output_path: String,
    #[serde(default)]
    pub printout_report_no: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_type: Option<String>,
    pub project_id: Option<String>,
    pub revision: Option<String>,
}

/// Preview report and approval token returned by `cemp_rfem_export_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemExportPreviewReport {
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub export_format: String,
    pub output_path: String,
    pub printout_report_no: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_type: Option<String>,
    pub project_id: String,
    pub revision: String,
    pub validation_passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
    pub export_plan_hash: String,
    pub approval_token: RfemExportApprovalToken,
}

/// Parameters for `cemp_rfem_export_apply`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemExportApplyParams {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub target_model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_id: Option<String>,
    pub export_format: String,
    pub output_path: String,
    #[serde(default)]
    pub printout_report_no: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_type: Option<String>,
    pub project_id: Option<String>,
    pub revision: Option<String>,
    pub approved: bool,
    pub approval_token: RfemExportApprovalToken,
}

/// Audit report returned by `cemp_rfem_export_apply`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemExportApplyReport {
    pub status: String,
    pub execution_mode: String,
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_model_id: Option<String>,
    pub export_format: String,
    pub output_path: String,
    pub persisted_bytes: u64,
    pub file_sha256: String,
    pub manifest_registered: bool,
    pub core_requests_consumed: u32,
    pub service_requests_consumed: u32,
    pub is_fake_solver: bool,
}

// -----------------------------------------------------------------------------
// Prerequisite Checker & Environment Policy
// -----------------------------------------------------------------------------

/// Prerequisite checker for RFEM Python worker.
#[derive(Debug, Clone, Default)]
pub struct RfemPrerequisiteChecker {
    pub required_python_path: Option<PathBuf>,
}

impl RuntimePrerequisiteChecker for RfemPrerequisiteChecker {
    fn check_prerequisites(
        &self,
        _spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String> {
        if platform.os != SupportedOs::Windows {
            return Err("RFEM 6 worker is only supported on Windows host platforms.".into());
        }
        if let Some(path) = &self.required_python_path {
            if !path.is_file() {
                return Err(format!(
                    "Configured Python interpreter not found: {}",
                    path.display()
                ));
            }
        }
        Ok(())
    }
}

/// Validates that host and port specify a safe local loopback endpoint.
///
/// Restricts connections strictly to local loopback (127.0.0.1, ::1, localhost).
/// Rejects remote, external, unresolvable, or malformed addresses and invalid ports.
pub fn validate_rfem_endpoint(
    host: Option<&str>,
    port: Option<u16>,
) -> Result<(String, u16), String> {
    let port_num = port.unwrap_or(9000);
    if port_num == 0 {
        return Err("Invalid gRPC port 0. Port must be between 1 and 65535.".to_string());
    }

    let host_str = host.unwrap_or("127.0.0.1").trim();
    if host_str.is_empty() {
        return Err("Target host cannot be empty.".to_string());
    }
    if host_str.contains('@')
        || host_str.contains('/')
        || host_str.contains('\\')
        || host_str.contains(' ')
    {
        return Err("Malformed host: contains invalid characters.".to_string());
    }

    let unbracketed = if host_str.starts_with('[') && host_str.ends_with(']') {
        &host_str[1..host_str.len() - 1]
    } else {
        host_str
    };

    if let Ok(ip) = unbracketed.parse::<std::net::IpAddr>() {
        if ip.is_loopback() {
            return Ok((host_str.to_string(), port_num));
        } else {
            return Err(format!(
                "Access to non-loopback host '{ip}' is blocked. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
            ));
        }
    }

    if unbracketed.eq_ignore_ascii_case("localhost") {
        return Ok((host_str.to_string(), port_num));
    }

    Err(format!(
        "Host '{unbracketed}' is not a permitted loopback address. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
    ))
}

/// Builds the default isolated `EnvironmentPolicy` for the RFEM Python worker.
pub fn default_rfem_environment_policy() -> EnvironmentPolicy {
    EnvironmentPolicy {
        inherit_parent_env: false,
        include_platform_runtime_defaults: true,
        allowlisted_parent_vars: vec![
            "LOCALAPPDATA".to_string(),
            "APPDATA".to_string(),
            "USERPROFILE".to_string(),
            "ProgramFiles".to_string(),
            "CommonProgramFiles".to_string(),
            "PATH".to_string(),
            "DLUBAL_API_KEY".to_string(),
            "CEMP_RFEM_CONFIG_PATH".to_string(),
            "CEMP_RFEM_EXE".to_string(),
            "CEMP_RFEM_DIR".to_string(),
            "CEMP_TEST_MOCK_APPLICATION_INFO".to_string(),
            "CEMP_TEST_MOCK_MODEL_INSPECT".to_string(),
            "CEMP_TEST_MOCK_MODEL_INSPECT_EXTENDED".to_string(),
            "CEMP_TEST_MOCK_MODEL_CREATE".to_string(),
            "CEMP_TEST_MOCK_MODEL_EXPORT".to_string(),
            "CEMP_TEST_MOCK_SOLVER".to_string(),
            "CEMP_TEST_MOCK_SOLVER_SINGULARITY".to_string(),
            "CEMP_TEST_MOCK_SOLVER_TIMEOUT".to_string(),
            "CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST".to_string(),
            "CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE".to_string(),
            "CEMP_TEST_MOCK_RECONCILE_OUTCOME".to_string(),
            "CEMP_TEST_MOCK_PROCESS_RUNNING".to_string(),
            "CEMP_TEST_MOCK_PORT_REACHABLE".to_string(),
        ],
        fixed_env: BTreeMap::from([
            ("PYTHONIOENCODING".to_string(), "utf-8".to_string()),
            ("PYTHONUTF8".to_string(), "1".to_string()),
        ]),
    }
}

/// Returns the capability contracts advertised and allowed for the RFEM worker.
pub fn rfem_capabilities() -> Vec<CapabilityContract> {
    vec![
        CapabilityContract {
            id: CAP_RFEM_HEALTH.to_string(),
            description: "Inspect local RFEM 6 installation, process state, gRPC port reachability, and API key presence.".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.health.in.v1".into(),
            output_schema_id: "cemp.rfem.health.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_APPLICATION_INFO.to_string(),
            description: "Query RFEM 6 application information via Dlubal gRPC Service method get_application_info() (0 Core quota cost).".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.application_info.in.v1".into(),
            output_schema_id: "cemp.rfem.application_info.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_MODEL_INSPECT.to_string(),
            description: "Inspect active RFEM 6 structural model: metadata, nodes, lines, members, materials, cross-sections, supports, hinges, and load cases.".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.model.inspect.in.v1".into(),
            output_schema_id: "cemp.rfem.model.inspect.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_MODEL_MUTATE.to_string(),
            description: "Create an isolated RFEM 6 model and populate structural entities, boundary conditions, and static loads in batched operations.".into(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.rfem.model.mutate.in.v1".into(),
            output_schema_id: "cemp.rfem.model.mutate.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::NeverRetryAutomatically,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_ANALYSIS_RUN.to_string(),
            description: "Execute finite-element linear static analysis on RFEM 6 model with solver lifecycle tracking.".into(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: false,
            input_schema_id: "cemp.rfem.analysis.run.in.v1".into(),
            output_schema_id: "cemp.rfem.analysis.run.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::NeverRetryAutomatically,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_ANALYSIS_RECONCILE.to_string(),
            description: "Read-only solver state reconciliation checking target model reachability and has_results without retrying calculation.".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.analysis.reconcile.in.v1".into(),
            output_schema_id: "cemp.rfem.analysis.reconcile.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_RESULTS_PREVIEW.to_string(),
            description: "Read-only results extraction preview verifying target model identity, has_results(), loading inventory, and Core quota plan (0 Core quota cost).".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.rfem.results.preview.in.v1".into(),
            output_schema_id: "cemp.rfem.results.preview.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_RESULTS_EXTRACT.to_string(),
            description: "Extract and normalize RFEM 6 static analysis results (nodal displacements/rotations, global support reactions, member-local internal forces) into SI CEMP DTOs.".into(),
            required_permission: PermissionScope::DeliverableExport,
            requires_approval: true,
            supports_preview: false,
            input_schema_id: "cemp.rfem.results.extract.in.v1".into(),
            output_schema_id: "cemp.rfem.results.extract.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_DYNAMIC_RESULTS_EXTRACT.to_string(),
            description: "Extract and normalize RFEM 6 Modal (frequencies, mode shapes, effective mass ratios) and Time-History dynamic results into SI CEMP DTOs.".into(),
            required_permission: PermissionScope::DeliverableExport,
            requires_approval: true,
            supports_preview: false,
            input_schema_id: "cemp.rfem.dynamic_results.extract.in.v1".into(),
            output_schema_id: "cemp.rfem.dynamic_results.extract.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
        CapabilityContract {
            id: CAP_RFEM_MODEL_EXPORT.to_string(),
            description: "Export RFEM 6 structural model, result tables, or printout report (ifc, gltf, glb, csv, xlsx, printout_pdf/html/rtf) with SHA-256 manifest verification.".into(),
            required_permission: PermissionScope::DeliverableExport,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.rfem.model.export.in.v1".into(),
            output_schema_id: "cemp.rfem.model.export.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::NeverRetryAutomatically,
            platform_constraints: vec![PlatformConstraint::new(
                SupportedOs::Windows,
                SupportedArch::X86_64,
            )],
        },
    ]
}

/// Backward compatibility alias for M6.1.
pub fn rfem_m6_1_capabilities() -> Vec<CapabilityContract> {
    rfem_capabilities()
}

/// Collects known Dlubal RFEM 6 vendor Python candidate paths on Windows (zero unscoped `PATH` fallback).
pub fn rfem_vendor_python_candidates() -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(DEFAULT_RFEM_6_16_PYTHON_EXE),
        PathBuf::from(DEFAULT_PROGRAMFILES_RFEM_PYTHON_EXE),
        PathBuf::from(r"C:\Program Files\Dlubal\RFEM 6\bin\python.exe"),
    ];

    if cfg!(windows) {
        for letter in 'C'..='Z' {
            let drive = PathBuf::from(format!("{letter}:\\"));
            if !drive.is_dir() {
                continue;
            }
            for vendor_dir in [
                drive.join("Dlubal"),
                drive.join("Program Files").join("Dlubal"),
                drive.join("Program Files (x86)").join("Dlubal"),
            ] {
                if let Ok(entries) = std::fs::read_dir(&vendor_dir) {
                    let mut names: Vec<String> = entries
                        .filter_map(|e| e.ok())
                        .filter_map(|e| e.file_name().into_string().ok())
                        .filter(|n| n.starts_with("RFEM"))
                        .collect();
                    names.sort();
                    names.reverse();
                    for name in names {
                        candidates.push(vendor_dir.join(&name).join("bin").join("python.exe"));
                    }
                }
            }
        }
    }

    candidates
}

/// Resolves and validates the RFEM 6 Python runtime under M8 `InterpreterDiscovery::discover_vendor_only`
/// security controls (no unscoped `PATH` lookup, gated by `allow_vendor_runtime`, rejects shells/WindowsApps/`..`).
pub async fn discover_rfem_python_runtime(
    allow_vendor_runtime: bool,
    explicit_override: Option<PathBuf>,
    worker_root_override: Option<PathBuf>,
) -> cemp_python_runtime::PythonRuntimeInfo {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let worker_root = worker_root_override.unwrap_or_else(|| {
        manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .map(|root| root.join("workers").join("python-runtime"))
            .unwrap_or_else(|| PathBuf::from("workers/python-runtime"))
    });
    let mut cfg = cemp_python_runtime::PythonRuntimeConfig::for_worker_root(worker_root);
    cfg.allow_vendor_runtime = allow_vendor_runtime;
    cfg.vendor_interpreters = rfem_vendor_python_candidates();
    cfg.explicit_interpreter = explicit_override.or_else(|| {
        std::env::var_os("CEMP_RFEM_PYTHON_EXE")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    });
    cemp_python_runtime::InterpreterDiscovery::discover_vendor_only(&cfg).await
}

/// Helper to locate the compatible Python interpreter for RFEM 6 (RFEM-003).
///
/// Only accepts an explicit `CEMP_RFEM_PYTHON_EXE` override or an approved Dlubal RFEM
/// vendor path, each validated through M8's `validate_candidate_executable_path`.
/// Never falls back to unscoped `PATH` scanning.
pub fn locate_rfem_python_exe() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_PYTHON_EXE") {
        let p = PathBuf::from(path_str);
        if let Ok(validated) =
            cemp_python_runtime::discovery::validate_candidate_executable_path(&p)
        {
            return Some(validated);
        }
        return None;
    }

    for cand in rfem_vendor_python_candidates() {
        if let Ok(validated) =
            cemp_python_runtime::discovery::validate_candidate_executable_path(&cand)
        {
            return Some(validated);
        }
    }

    None
}

fn validate_contained_python_script(
    script_path: &Path,
    expected_root: Option<&Path>,
) -> Option<PathBuf> {
    if script_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(script_path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let canonical = std::fs::canonicalize(script_path).ok()?;
    if let Some(root) = expected_root {
        let root_canon = std::fs::canonicalize(root).ok()?;
        if !canonical.starts_with(&root_canon) {
            return None;
        }
    }
    Some(canonical)
}

/// Helper to locate the `cemp_rfem_worker.py` script with symlink/containment validation.
pub fn locate_rfem_worker_script() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_WORKER_SCRIPT") {
        let p = PathBuf::from(path_str);
        return validate_contained_python_script(&p, p.parent());
    }

    if let Ok(cur) = std::env::current_exe() {
        let mut dir = cur.parent();
        while let Some(d) = dir {
            let script_root = d.join("workers").join("rfem-python");
            let cand = script_root.join("cemp_rfem_worker.py");
            if let Some(validated) = validate_contained_python_script(&cand, Some(&script_root)) {
                return Some(validated);
            }
            let alt_root = d.join("rfem-worker");
            let alt_cand = alt_root.join("cemp_rfem_worker.py");
            if let Some(validated) = validate_contained_python_script(&alt_cand, Some(&alt_root)) {
                return Some(validated);
            }
            dir = d.parent();
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo_root) = manifest_dir.parent().and_then(|p| p.parent()) {
        let script_root = repo_root.join("workers/rfem-python");
        let cand = script_root.join("cemp_rfem_worker.py");
        if let Some(validated) = validate_contained_python_script(&cand, Some(&script_root)) {
            return Some(validated);
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let script_root = cwd.join("workers/rfem-python");
        let cand = script_root.join("cemp_rfem_worker.py");
        if let Some(validated) = validate_contained_python_script(&cand, Some(&script_root)) {
            return Some(validated);
        }
    }

    None
}

/// Builds a validated `RegisteredWorkerSpec` for the RFEM Python worker.
pub fn build_rfem_worker_spec(
    python_exe: impl Into<PathBuf>,
    worker_script: impl Into<PathBuf>,
    working_directory: impl Into<PathBuf>,
) -> RegisteredWorkerSpec {
    let script_path = worker_script.into();
    RegisteredWorkerSpec {
        worker_id: RFEM_WORKER_ID.to_string(),
        display_name: "CEMP RFEM 6 Python Worker".to_string(),
        executable_path: python_exe.into(),
        fixed_args: vec![
            "-I".to_string(),
            "-u".to_string(),
            script_path.to_string_lossy().to_string(),
        ],
        working_directory: working_directory.into(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Rfem {
            version_hint: Some("6.16".into()),
        },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        allowed_capabilities: rfem_capabilities(),
        environment_policy: default_rfem_environment_policy(),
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

/// Registers the `cemp-rfem` worker specification into the given `WorkerRegistry`.
pub fn register_rfem_worker(
    registry: &mut WorkerRegistry,
    python_exe: impl AsRef<Path>,
    worker_script: impl AsRef<Path>,
    working_directory: impl AsRef<Path>,
) -> Result<(), WorkerRegistryError> {
    let spec = build_rfem_worker_spec(
        python_exe.as_ref().to_path_buf(),
        worker_script.as_ref().to_path_buf(),
        working_directory.as_ref().to_path_buf(),
    );
    registry.register(spec)
}
