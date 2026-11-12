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
    pub language_name: String,
    /// Active UI/API language identifier.
    pub language_id: i32,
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
    /// Complete structural model normalized to CEMP domain representation.
    pub model: cemp_structural::StructuralModel,
    /// High-level entity counts and bounding box summary.
    pub summary: cemp_structural::StructuralModelSummary,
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
pub const MAX_TOKEN_TTL_SECONDS: u64 = 86_400;

/// Standard RFC 2104 HMAC-SHA256 implementation using SHA-256.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let block_size = 64;
    let mut k_prime = [0u8; 64];
    if key.len() > block_size {
        let hash = sha2::Sha256::digest(key);
        k_prime[..32].copy_from_slice(&hash);
    } else {
        k_prime[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0x5cu8; 64];
    let mut i_key_pad = [0x36u8; 64];
    for i in 0..64 {
        o_key_pad[i] ^= k_prime[i];
        i_key_pad[i] ^= k_prime[i];
    }

    let mut inner_hasher = sha2::Sha256::new();
    inner_hasher.update(i_key_pad);
    inner_hasher.update(message);
    let inner_hash = inner_hasher.finalize();

    let mut outer_hasher = sha2::Sha256::new();
    outer_hasher.update(o_key_pad);
    outer_hasher.update(inner_hash);
    let result = outer_hasher.finalize();

    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

/// Constant-time byte-slice equality check to mitigate timing attacks.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(debug_assertions)]
static TEST_SIGNING_KEY_OVERRIDE: std::sync::RwLock<Option<Vec<u8>>> = std::sync::RwLock::new(None);

/// Overrides the signing key strictly for test fixtures and unit tests in debug builds.
/// In release builds (`#[cfg(not(debug_assertions))]`), this function fails closed.
#[cfg(debug_assertions)]
pub fn set_test_approval_signing_key(key: Option<Vec<u8>>) -> Result<(), String> {
    if let Some(ref k) = key {
        if k.len() < 32 {
            return Err("Test signing key must be at least 32 bytes long.".into());
        }
    }
    if let Ok(mut lock) = TEST_SIGNING_KEY_OVERRIDE.write() {
        *lock = key;
        Ok(())
    } else {
        Err("Failed to acquire test signing key lock.".into())
    }
}

#[cfg(not(debug_assertions))]
pub fn set_test_approval_signing_key(_key: Option<Vec<u8>>) -> Result<(), String> {
    Err("Test signing key injection is strictly disabled in release/production builds.".into())
}

/// Obtains the approval signing key from secure environment or fails closed.
/// Never falls back to predictable secrets in production or ordinary debug execution.
pub fn get_approval_signing_key() -> Result<Vec<u8>, String> {
    if let Ok(val) = std::env::var(ENV_RFEM_APPROVAL_KEY) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            if trimmed.len() < 32 {
                return Err(
                    "Configured CEMP_RFEM_APPROVAL_KEY is too short; minimum length is 32 bytes."
                        .into(),
                );
            }
            return Ok(trimmed.as_bytes().to_vec());
        }
    }

    #[cfg(debug_assertions)]
    {
        if let Ok(lock) = TEST_SIGNING_KEY_OVERRIDE.read() {
            if let Some(ref k) = *lock {
                if k.len() >= 32 {
                    return Ok(k.clone());
                } else {
                    return Err(
                        "Injected test signing key is too short; minimum length is 32 bytes."
                            .into(),
                    );
                }
            }
        }
    }

    Err(
        "Production approval signing key is unavailable. Configure CEMP_RFEM_APPROVAL_KEY in the environment or secret store. Mutation cannot proceed without an authenticated key."
            .into(),
    )
}

// -----------------------------------------------------------------------------
// Approval Ledger (Cross-Process Replay Protection & Persistence)
// -----------------------------------------------------------------------------

/// Consumed nonce entry recorded in persistent ledger.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConsumedNonceEntry {
    pub nonce: String,
    pub consumed_at_epoch_s: u64,
}

pub const APPROVAL_LEDGER_SCHEMA_VERSION: u32 = 1;
pub const APPROVAL_LEDGER_ID: &str = "cemp.rfem.approval_ledger";

/// Persistent ledger schema for one-time nonce consumption.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApprovalLedgerSchema {
    pub version: u32,
    pub ledger_id: String,
    pub updated_at_epoch_s: u64,
    pub consumed_nonces: std::collections::HashMap<String, ConsumedNonceEntry>,
}

// Global thread-safe in-process cache for consumed nonces
static CONSUMED_NONCES: std::sync::LazyLock<std::sync::RwLock<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(std::collections::HashSet::new()));

/// Strictly validates approval token nonce format.
pub fn validate_nonce_format(nonce: &str) -> Result<&str, String> {
    let trimmed = nonce.trim();
    if trimmed.is_empty() {
        return Err("Approval token nonce cannot be empty or whitespace.".into());
    }
    if trimmed.len() < 16 || trimmed.len() > 128 {
        return Err(format!(
            "Approval token nonce length ({}) is invalid; must be between 16 and 128 characters.",
            trimmed.len()
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c == '/' || c == '\\' || c == '\0' || c == ' ')
    {
        return Err(
            "Approval token nonce contains forbidden characters (control, path separators, or whitespace)."
                .into(),
        );
    }
    Ok(trimmed)
}

#[cfg(windows)]
fn acquire_cross_process_file_lock(
    lock_path: &Path,
    timeout: std::time::Duration,
) -> Result<std::fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    let start = std::time::Instant::now();
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0) // Windows dwShareMode = 0: exclusive access across all processes
            .open(lock_path)
        {
            Ok(file) => return Ok(file),
            Err(e) => {
                let is_sharing_violation = match e.raw_os_error() {
                    Some(32) => true, // ERROR_SHARING_VIOLATION
                    Some(33) => true, // ERROR_LOCK_VIOLATION
                    Some(5) => true,  // ERROR_ACCESS_DENIED
                    _ => false,
                };
                if is_sharing_violation {
                    if start.elapsed() >= timeout {
                        return Err(format!(
                            "Timed out after {:?} waiting for cross-process approval ledger lock at '{}'",
                            timeout,
                            lock_path.display()
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                } else {
                    return Err(format!(
                        "Failed to open cross-process ledger lock file '{}': {e}",
                        lock_path.display()
                    ));
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn acquire_cross_process_file_lock(
    lock_path: &Path,
    timeout: std::time::Duration,
) -> Result<std::fs::File, String> {
    let start = std::time::Instant::now();
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(lock_path)
        {
            Ok(file) => return Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if start.elapsed() >= timeout {
                    return Err(format!(
                        "Timed out after {:?} waiting for cross-process approval ledger lock at '{}'",
                        timeout,
                        lock_path.display()
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(e) => {
                return Err(format!(
                    "Failed to open cross-process ledger lock file '{}': {e}",
                    lock_path.display()
                ));
            }
        }
    }
}

/// Replay-protection ledger that records and validates one-time token consumption.
pub struct ApprovalLedger;

impl ApprovalLedger {
    /// Atomically records a consumed nonce, preventing token reuse across processes and restarts.
    pub fn consume_nonce(workspace: Option<&Path>, nonce: &str) -> Result<(), String> {
        let valid_nonce = validate_nonce_format(nonce)?;

        use std::time::{SystemTime, UNIX_EPOCH};
        let now_epoch_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?
            .as_secs();

        // 1. In-process mutex check and update
        let mut memory_ledger = CONSUMED_NONCES
            .write()
            .map_err(|e| format!("Approval ledger lock poisoned: {e}"))?;

        if memory_ledger.contains(valid_nonce) {
            return Err(format!(
                "Approval token nonce '{valid_nonce}' has already been consumed (replay attack rejected)."
            ));
        }

        // 2. Persistent ledger check and update
        if let Some(ws) = workspace {
            let ledger_dir = ws.join(".cemp");
            std::fs::create_dir_all(&ledger_dir).map_err(|e| {
                format!(
                    "Failed to create approval ledger directory '{}': {e}. Replay protection cannot proceed.",
                    ledger_dir.display()
                )
            })?;

            let lock_path = ledger_dir.join("rfem_approval_ledger.lock");
            let _process_lock =
                acquire_cross_process_file_lock(&lock_path, std::time::Duration::from_secs(5))?;

            let ledger_file = ledger_dir.join("rfem_approval_ledger.json");
            let mut ledger = if ledger_file.exists() {
                let contents = std::fs::read_to_string(&ledger_file).map_err(|e| {
                    format!(
                        "Failed to read approval ledger file '{}': {e}. Fail-closed: mutation rejected to prevent replay bypass.",
                        ledger_file.display()
                    )
                })?;

                let parsed: ApprovalLedgerSchema = serde_json::from_str(&contents).map_err(|e| {
                    format!(
                        "Approval ledger file '{}' is corrupted or invalid: {e}. Fail-closed: mutation rejected to prevent replay bypass.",
                        ledger_file.display()
                    )
                })?;

                if parsed.version != APPROVAL_LEDGER_SCHEMA_VERSION {
                    return Err(format!(
                        "Unsupported approval ledger version '{}' in '{}' (expected version {}). Fail-closed: mutation rejected.",
                        parsed.version,
                        ledger_file.display(),
                        APPROVAL_LEDGER_SCHEMA_VERSION
                    ));
                }

                if parsed.ledger_id != APPROVAL_LEDGER_ID {
                    return Err(format!(
                        "Invalid approval ledger identity '{}' in '{}' (expected '{}'). Fail-closed: mutation rejected.",
                        parsed.ledger_id,
                        ledger_file.display(),
                        APPROVAL_LEDGER_ID
                    ));
                }

                parsed
            } else {
                ApprovalLedgerSchema {
                    version: APPROVAL_LEDGER_SCHEMA_VERSION,
                    ledger_id: APPROVAL_LEDGER_ID.to_string(),
                    updated_at_epoch_s: now_epoch_s,
                    consumed_nonces: std::collections::HashMap::new(),
                }
            };

            if let Some(entry) = ledger.consumed_nonces.get(valid_nonce) {
                memory_ledger.insert(valid_nonce.to_string());
                return Err(format!(
                    "Approval token nonce '{valid_nonce}' was already consumed at epoch {}s (replay attack rejected).",
                    entry.consumed_at_epoch_s
                ));
            }

            ledger.consumed_nonces.insert(
                valid_nonce.to_string(),
                ConsumedNonceEntry {
                    nonce: valid_nonce.to_string(),
                    consumed_at_epoch_s: now_epoch_s,
                },
            );
            ledger.updated_at_epoch_s = now_epoch_s;

            // Safe temporary write, flush, sync, and atomic rename
            let tmp_name = format!("rfem_approval_ledger.json.tmp.{}", uuid::Uuid::new_v4());
            let tmp_path = ledger_dir.join(&tmp_name);

            let json_bytes = serde_json::to_vec_pretty(&ledger)
                .map_err(|e| format!("Failed to serialize approval ledger: {e}"))?;

            let write_res = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut tmp_file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&tmp_path)?;
                tmp_file.write_all(&json_bytes)?;
                tmp_file.flush()?;
                tmp_file.sync_all()?;
                drop(tmp_file);
                Ok(())
            })();

            if let Err(e) = write_res {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(format!(
                    "Failed to write temporary approval ledger '{}': {e}. Replay protection update failed.",
                    tmp_path.display()
                ));
            }

            if let Err(e) = std::fs::rename(&tmp_path, &ledger_file) {
                return Err(format!(
                    "Failed to atomically commit approval ledger from '{}' to '{}': {e}. Recovery temporary file preserved. Mutation aborted.",
                    tmp_path.display(),
                    ledger_file.display()
                ));
            }
        }

        memory_ledger.insert(valid_nonce.to_string());
        Ok(())
    }

    #[cfg(test)]
    pub fn reset_for_tests() {
        if let Ok(mut set) = CONSUMED_NONCES.write() {
            set.clear();
        }
    }
}

/// Cryptographically bound approval token for RFEM model creation and mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

/// Parameters for `cemp_model_preview` and `cemp_rfem_model_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemModelPreviewParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Target model name to be created in RFEM.
    pub target_model_name: String,
    /// Complete structural model definition to be created and verified.
    pub model: cemp_structural::StructuralModel,
    /// CEMP project identity (default: "DEFAULT").
    pub project_id: Option<String>,
    /// CEMP revision (default: "1").
    pub revision: Option<String>,
}

/// Preview report returned by `cemp_model_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemModelPreviewReport {
    pub target_model_name: String,
    pub project_id: String,
    pub revision: String,
    pub summary: cemp_structural::StructuralModelSummary,
    pub validation_passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<String>,
    pub estimated_core_requests: u32,
    pub plan_hash: String,
    pub approval_token: RfemModelApprovalToken,
}

/// Parameters for `cemp_model_apply` and `cemp_rfem_model_apply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RfemModelApplyParams {
    /// Target gRPC host (default: "127.0.0.1").
    pub host: Option<String>,
    /// Target gRPC port (default: 9000).
    pub port: Option<u16>,
    /// Target model name to be created in RFEM.
    pub target_model_name: String,
    /// Complete structural model definition to apply (must match preview).
    pub model: cemp_structural::StructuralModel,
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
    ///
    /// Note: This is an audit metadata field recording the provenance or reference of authorization
    /// (e.g., ticket ID, interactive CLI session, or MCP client session); it does not independently
    /// authenticate the human operator. The authorization boundary relies on local interactive
    /// verification (in CLI harness mode) or client-host approval + cryptographic HMAC token +
    /// persistent single-use nonce ledger (in server mode).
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

/// Report returned by `cemp_model_apply`.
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
}

// -----------------------------------------------------------------------------
// Typed DTOs for M6.4 Operations (Analysis Run & Solver Lifecycle)
// -----------------------------------------------------------------------------

fn default_analysis_true() -> bool {
    true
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
    /// Target RFEM model name or identifier. If omitted, targets the currently active model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model_name: Option<String>,
    /// Whether to calculate all load cases and combinations (default: true).
    #[serde(default = "default_analysis_true")]
    pub calculate_all: bool,
    /// Specific loading IDs (load cases/combinations) to calculate if `calculate_all` is false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_ids: Vec<i32>,
    /// Whether to skip warning dialogs in RFEM (default: true).
    #[serde(default = "default_analysis_true")]
    pub skip_warnings: bool,
    /// Explicit human authorization confirmation from trusted MCP host.
    pub approved: bool,
    /// Optional client-side authorization reference or audit identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_authorization_reference: Option<String>,
}

/// Execution report returned by `cemp_rfem_analysis_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RfemAnalysisRunReport {
    /// High-level status ("COMPLETED", "FAILED", "TIMED_OUT", "CANCELLED", etc.).
    pub status: String,
    /// Formal lifecycle state.
    pub lifecycle_state: cemp_structural::SolverLifecycleState,
    /// Target RFEM model name.
    pub model_name: String,
    /// Whether the solver execution succeeded.
    pub succeeded: bool,
    /// Whether results were verified to exist in the model after calculation.
    pub has_results: bool,
    /// Summary message or calculation exit note.
    pub message: String,
    /// Structured diagnostics emitted by solver or preflight checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<cemp_structural::SolverDiagnostic>,
    /// History of lifecycle events traversed during execution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lifecycle_history: Vec<cemp_structural::SolverLifecycleEvent>,
    /// Calculation wall-clock elapsed time in milliseconds.
    pub elapsed_ms: u64,
    /// Core API requests consumed by calculation (1 Core request per calculate operation in live RFEM).
    pub core_requests_consumed: u32,
    /// Service API queries consumed (e.g. has_results check).
    pub service_requests_consumed: u32,
    /// CRITICAL AUDIT FLAG: True if calculation was executed against a simulated/fake/mock solver.
    /// Under no circumstances may a mock or fake solver report `is_fake_solver: false`.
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
            "CEMP_TEST_MOCK_MODEL_CREATE".to_string(),
            "CEMP_TEST_MOCK_SOLVER".to_string(),
            "CEMP_TEST_MOCK_SOLVER_SINGULARITY".to_string(),
            "CEMP_TEST_MOCK_SOLVER_TIMEOUT".to_string(),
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
    ]
}

/// Backward compatibility alias for M6.1.
pub fn rfem_m6_1_capabilities() -> Vec<CapabilityContract> {
    rfem_capabilities()
}

/// Helper to locate the compatible Python interpreter for RFEM 6.
pub fn locate_rfem_python_exe() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_PYTHON_EXE") {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }

    let candidates = [
        PathBuf::from(DEFAULT_RFEM_6_16_PYTHON_EXE),
        PathBuf::from(DEFAULT_PROGRAMFILES_RFEM_PYTHON_EXE),
        PathBuf::from(r"C:\Program Files\Dlubal\RFEM 6\bin\python.exe"),
    ];

    for cand in candidates {
        if cand.is_file() {
            return Some(cand);
        }
    }

    // Fallback: check if python / python3 is on PATH
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in &["python.exe", "python3.exe", "python3", "python"] {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    None
}

/// Helper to locate the `cemp_rfem_worker.py` script.
pub fn locate_rfem_worker_script() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_RFEM_WORKER_SCRIPT") {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo_root) = manifest_dir.parent().and_then(|p| p.parent()) {
        let cand = repo_root.join("workers/rfem-python/cemp_rfem_worker.py");
        if cand.is_file() {
            return Some(cand);
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let cand = cwd.join("workers/rfem-python/cemp_rfem_worker.py");
        if cand.is_file() {
            return Some(cand);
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
        fixed_args: vec!["-u".to_string(), script_path.to_string_lossy().to_string()],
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
