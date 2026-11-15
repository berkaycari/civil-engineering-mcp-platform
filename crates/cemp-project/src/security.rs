//! Shared project security, OS advisory locking, atomic persistence,
//! HMAC-SHA256 approval tokens, and persistent single-use nonce replay ledgers.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Environment variable for the primary platform-wide approval signing key.
pub const ENV_PLATFORM_APPROVAL_KEY: &str = "CEMP_APPROVAL_KEY";

/// Backward-compatible environment variable originally used for RFEM approvals.
pub const ENV_RFEM_APPROVAL_KEY: &str = "CEMP_RFEM_APPROVAL_KEY";

/// Compact signed token prefix (`cemp.ptok.v1.<payload_hex>.<hmac_sha256_hex>`).
pub const SIGNED_TOKEN_VERSION: &str = "cemp.ptok.v1";

/// Default approval token lifetime (30 minutes).
pub const DEFAULT_APPROVAL_TTL_SECONDS: u64 = 1_800;

/// Maximum permitted approval token lifetime (24 hours).
pub const MAX_APPROVAL_TTL_SECONDS: u64 = 86_400;

/// Default persistent ledger filename under `<workspace>/.cemp/`.
pub const PLATFORM_APPROVAL_LEDGER_FILE: &str = "approval_ledger.json";
pub const PLATFORM_APPROVAL_LEDGER_ID: &str = "cemp.platform.approval_ledger";
pub const APPROVAL_LEDGER_SCHEMA_VERSION: u32 = 1;

static IN_PROCESS_LOCKS: LazyLock<(Mutex<HashSet<PathBuf>>, Condvar)> =
    LazyLock::new(|| (Mutex::new(HashSet::new()), Condvar::new()));

static IN_PROCESS_CONSUMED_NONCES: LazyLock<RwLock<HashMap<String, HashSet<String>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

#[cfg(debug_assertions)]
static TEST_SIGNING_KEY_OVERRIDE: RwLock<Option<Vec<u8>>> = RwLock::new(None);

/// Cross-process + intra-process advisory lock guard.
///
/// The kernel `File` lock (`LockFileEx` on Windows, `flock` on Unix) is automatically
/// released by the OS on process termination, preventing orphaned lockfiles after crashes.
pub struct AdvisoryFileLockGuard {
    file: Option<File>,
    canonical_lock_path: PathBuf,
}

impl Drop for AdvisoryFileLockGuard {
    fn drop(&mut self) {
        // Release kernel lock before waking intra-process waiters.
        let _ = self.file.take();
        let (mutex, cvar) = &*IN_PROCESS_LOCKS;
        if let Ok(mut active) = mutex.lock() {
            active.remove(&self.canonical_lock_path);
            cvar.notify_all();
        }
    }
}

/// Acquires an exclusive intra-process and OS advisory file lock on `lock_path` up to `timeout`.
pub fn acquire_advisory_lock(
    lock_path: &Path,
    timeout: Duration,
) -> Result<AdvisoryFileLockGuard, String> {
    if let Some(parent) = lock_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create lock directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
    }

    let canonical_lock_path = canonicalize_lock_key(lock_path)?;
    let start = Instant::now();

    // 1. Acquire intra-process slot first so threads in the same PID serialize cleanly
    // regardless of per-platform flock/LockFileEx re-entrancy nuances.
    {
        let (mutex, cvar) = &*IN_PROCESS_LOCKS;
        let mut active = mutex
            .lock()
            .map_err(|_| "In-process lock table poisoned".to_string())?;
        while active.contains(&canonical_lock_path) {
            let elapsed = start.elapsed();
            if elapsed >= timeout {
                return Err(format!(
                    "Timed out after {:?} waiting for advisory lock '{}'",
                    timeout,
                    lock_path.display()
                ));
            }
            let remaining = timeout.saturating_sub(elapsed);
            let (guard, _) = cvar
                .wait_timeout(active, remaining.min(Duration::from_millis(50)))
                .map_err(|_| "In-process lock condition wait poisoned".to_string())?;
            active = guard;
        }
        active.insert(canonical_lock_path.clone());
    }

    // 2. Acquire OS advisory lock via File::try_lock(); clean up slot if anything fails.
    let open_and_lock = (|| -> Result<File, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&canonical_lock_path)
            .map_err(|e| {
                format!(
                    "Failed to open advisory lock file '{}': {e}",
                    canonical_lock_path.display()
                )
            })?;

        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => {
                    if start.elapsed() >= timeout {
                        return Err(format!(
                            "Timed out after {:?} waiting for OS advisory lock '{}'",
                            timeout,
                            lock_path.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(12));
                }
                Err(TryLockError::Error(e)) => {
                    return Err(format!(
                        "OS advisory lock error on '{}': {e}",
                        lock_path.display()
                    ));
                }
            }
        }
    })();

    match open_and_lock {
        Ok(file) => Ok(AdvisoryFileLockGuard {
            file: Some(file),
            canonical_lock_path,
        }),
        Err(err) => {
            let (mutex, cvar) = &*IN_PROCESS_LOCKS;
            if let Ok(mut active) = mutex.lock() {
                active.remove(&canonical_lock_path);
                cvar.notify_all();
            }
            Err(err)
        }
    }
}

fn canonicalize_lock_key(lock_path: &Path) -> Result<PathBuf, String> {
    let parent = lock_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_parent = fs::canonicalize(parent).map_err(|e| {
        format!(
            "Failed to canonicalize lock parent '{}': {e}",
            parent.display()
        )
    })?;
    let file_name = lock_path.file_name().ok_or_else(|| {
        format!(
            "Lock path '{}' must terminate in a file name",
            lock_path.display()
        )
    })?;
    Ok(canon_parent.join(file_name))
}

/// Writes `bytes` to a same-directory temporary file, flushes, fsyncs, and atomically replaces `path`.
pub fn write_file_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "artifact".to_string());
    let tmp_name = format!(
        ".{file_name}.cemp-tmp-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> io::Result<()> {
        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        tmp_file.write_all(bytes)?;
        tmp_file.flush()?;
        tmp_file.sync_all()?;
        drop(tmp_file);
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    Ok(())
}

/// Standard RFC 2104 HMAC-SHA256 using SHA-256.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut k_prime = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hash = Sha256::digest(key);
        k_prime[..32].copy_from_slice(&hash);
    } else {
        k_prime[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0x5cu8; BLOCK_SIZE];
    let mut i_key_pad = [0x36u8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        o_key_pad[i] ^= k_prime[i];
        i_key_pad[i] ^= k_prime[i];
    }

    let mut inner_hasher = Sha256::new();
    inner_hasher.update(i_key_pad);
    inner_hasher.update(message);
    let inner_hash = inner_hasher.finalize();

    let mut outer_hasher = Sha256::new();
    outer_hasher.update(o_key_pad);
    outer_hasher.update(inner_hash);
    let result = outer_hasher.finalize();

    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

/// Constant-time byte-slice equality check to mitigate timing side-channels.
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

/// Overrides the signing key strictly for unit/integration tests in debug builds.
#[cfg(debug_assertions)]
pub fn set_test_approval_signing_key(key: Option<Vec<u8>>) -> Result<(), String> {
    if let Some(ref k) = key {
        if k.len() < 32 {
            return Err("Test signing key must be at least 32 bytes long.".into());
        }
    }
    let mut lock = TEST_SIGNING_KEY_OVERRIDE
        .write()
        .map_err(|_| "Failed to acquire test signing key lock.".to_string())?;
    *lock = key;
    Ok(())
}

/// Always fails closed in release builds.
#[cfg(not(debug_assertions))]
pub fn set_test_approval_signing_key(_key: Option<Vec<u8>>) -> Result<(), String> {
    Err("Test signing key injection is strictly disabled in release/production builds.".into())
}

/// Resolves the HMAC approval signing key (`CEMP_APPROVAL_KEY` -> `CEMP_RFEM_APPROVAL_KEY` -> debug test key).
/// Fails closed if unset or shorter than 32 bytes.
pub fn get_approval_signing_key() -> Result<Vec<u8>, String> {
    for var_name in [ENV_PLATFORM_APPROVAL_KEY, ENV_RFEM_APPROVAL_KEY] {
        if let Ok(val) = std::env::var(var_name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                if trimmed.len() < 32 {
                    return Err(format!(
                        "Configured {var_name} is too short; minimum length is 32 bytes."
                    ));
                }
                return Ok(trimmed.as_bytes().to_vec());
            }
        }
    }

    #[cfg(debug_assertions)]
    {
        if let Ok(lock) = TEST_SIGNING_KEY_OVERRIDE.read() {
            if let Some(ref k) = *lock {
                if k.len() >= 32 {
                    return Ok(k.clone());
                }
                return Err(
                    "Injected test signing key is too short; minimum length is 32 bytes.".into(),
                );
            }
        }
    }

    Err(
        "Approval signing key is unavailable. Configure CEMP_APPROVAL_KEY (or CEMP_RFEM_APPROVAL_KEY, >= 32 bytes) in the environment. Mutation cannot proceed without an authenticated key."
            .into(),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConsumedNonceEntry {
    pub nonce: String,
    pub consumed_at_epoch_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApprovalLedgerSchema {
    pub version: u32,
    pub ledger_id: String,
    pub updated_at_epoch_s: u64,
    pub consumed_nonces: HashMap<String, ConsumedNonceEntry>,
}

/// Validates nonce syntax before checking or persisting in replay ledgers.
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

/// Cross-process single-use nonce replay protection ledger under `<workspace>/.cemp/`.
pub struct ApprovalLedger;

impl ApprovalLedger {
    /// Consumes a nonce in the platform-wide `.cemp/approval_ledger.json`.
    pub fn consume_platform_nonce(workspace: Option<&Path>, nonce: &str) -> Result<(), String> {
        Self::consume_nonce_in_ledger(
            workspace,
            PLATFORM_APPROVAL_LEDGER_FILE,
            PLATFORM_APPROVAL_LEDGER_ID,
            nonce,
        )
    }

    /// Atomically checks and records a single-use nonce in the named ledger under `<workspace>/.cemp/`.
    pub fn consume_nonce_in_ledger(
        workspace: Option<&Path>,
        ledger_filename: &str,
        expected_ledger_id: &str,
        nonce: &str,
    ) -> Result<(), String> {
        let valid_nonce = validate_nonce_format(nonce)?;
        let now_epoch_s = current_epoch_s()?;

        // Key in-process memory cache by workspace+ledger so isolated workspaces in parallel tests do not collide.
        let cache_scope = match workspace {
            Some(ws) => {
                let canon = fs::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
                format!("{}::{}", canon.display(), ledger_filename)
            }
            None => format!("global::{ledger_filename}"),
        };

        let mut mem = IN_PROCESS_CONSUMED_NONCES
            .write()
            .map_err(|_| "Approval ledger memory cache poisoned".to_string())?;
        let scoped_set = mem.entry(cache_scope.clone()).or_default();
        if scoped_set.contains(valid_nonce) {
            return Err(format!(
                "Approval token nonce '{valid_nonce}' has already been consumed (replay attack rejected)."
            ));
        }

        if let Some(ws) = workspace {
            let ledger_dir = ws.join(".cemp");
            fs::create_dir_all(&ledger_dir).map_err(|e| {
                format!(
                    "Failed to create approval ledger directory '{}': {e}. Replay protection cannot proceed.",
                    ledger_dir.display()
                )
            })?;

            let lock_path = ledger_dir.join(format!("{ledger_filename}.lock"));
            let _process_lock = acquire_advisory_lock(&lock_path, Duration::from_secs(5))?;

            let ledger_file = ledger_dir.join(ledger_filename);
            let mut ledger = if ledger_file.exists() {
                let contents = fs::read_to_string(&ledger_file).map_err(|e| {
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

                if parsed.ledger_id != expected_ledger_id {
                    return Err(format!(
                        "Invalid approval ledger identity '{}' in '{}' (expected '{}'). Fail-closed: mutation rejected.",
                        parsed.ledger_id,
                        ledger_file.display(),
                        expected_ledger_id
                    ));
                }

                parsed
            } else {
                ApprovalLedgerSchema {
                    version: APPROVAL_LEDGER_SCHEMA_VERSION,
                    ledger_id: expected_ledger_id.to_string(),
                    updated_at_epoch_s: now_epoch_s,
                    consumed_nonces: HashMap::new(),
                }
            };

            if let Some(entry) = ledger.consumed_nonces.get(valid_nonce) {
                scoped_set.insert(valid_nonce.to_string());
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

            let json_bytes = serde_json::to_vec_pretty(&ledger)
                .map_err(|e| format!("Failed to serialize approval ledger: {e}"))?;
            write_file_atomically(&ledger_file, &json_bytes).map_err(|e| {
                format!(
                    "Failed to commit approval ledger '{}': {e}. Replay protection update failed.",
                    ledger_file.display()
                )
            })?;
        }

        scoped_set.insert(valid_nonce.to_string());
        Ok(())
    }

    /// Clears the in-process replay cache strictly within unit tests.
    #[cfg(test)]
    pub(crate) fn reset_in_memory_for_tests() {
        if let Ok(mut map) = IN_PROCESS_CONSUMED_NONCES.write() {
            map.clear();
        }
    }
}

/// Canonical payload embedded inside `cemp.ptok.v1` signed approval tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedApprovalTokenPayload {
    pub version: String,
    pub domain: String,
    pub payload_sha256: String,
    pub project_id: Option<String>,
    pub project_revision: Option<u64>,
    pub issued_at_epoch_s: u64,
    pub expires_at_epoch_s: u64,
    pub nonce: String,
}

/// Unified HMAC-SHA256 + TTL + nonce token service for mutating platform workflows.
pub struct SignedApprovalToken;

impl SignedApprovalToken {
    /// Issues a signed `cemp.ptok.v1` token binding `domain`, `payload_sha256`, optional project state, and a fresh nonce.
    pub fn issue(
        domain: &str,
        payload_sha256: &str,
        project_id: Option<&str>,
        project_revision: Option<u64>,
        ttl_seconds: u64,
    ) -> Result<String, String> {
        let key = get_approval_signing_key()?;
        Self::issue_with_key(
            &key,
            domain,
            payload_sha256,
            project_id,
            project_revision,
            ttl_seconds,
        )
    }

    pub fn issue_with_key(
        key: &[u8],
        domain: &str,
        payload_sha256: &str,
        project_id: Option<&str>,
        project_revision: Option<u64>,
        ttl_seconds: u64,
    ) -> Result<String, String> {
        if key.len() < 32 {
            return Err("Signing key must be at least 32 bytes.".into());
        }
        if domain.trim().is_empty() {
            return Err("Approval token domain cannot be empty.".into());
        }
        if payload_sha256.trim().is_empty() {
            return Err("Approval token payload digest cannot be empty.".into());
        }
        if ttl_seconds == 0 || ttl_seconds > MAX_APPROVAL_TTL_SECONDS {
            return Err(format!(
                "Approval token TTL must be between 1 and {MAX_APPROVAL_TTL_SECONDS} seconds."
            ));
        }

        let now = current_epoch_s()?;
        let payload = SignedApprovalTokenPayload {
            version: SIGNED_TOKEN_VERSION.to_string(),
            domain: domain.to_string(),
            payload_sha256: payload_sha256.to_string(),
            project_id: project_id.map(str::to_string),
            project_revision,
            issued_at_epoch_s: now,
            expires_at_epoch_s: now + ttl_seconds,
            nonce: uuid::Uuid::new_v4().to_string(),
        };

        let canonical_json = serde_json::to_vec(&payload)
            .map_err(|e| format!("Failed to serialize approval token payload: {e}"))?;
        let payload_hex = hex::encode(canonical_json);
        let signing_input = format!("{SIGNED_TOKEN_VERSION}.{payload_hex}");
        let sig = hmac_sha256(key, signing_input.as_bytes());
        Ok(format!("{signing_input}.{}", hex::encode(sig)))
    }

    /// Verifies token format, HMAC signature, clock bounds, domain, bound digest, and project context (without consuming the nonce).
    pub fn verify(
        token: &str,
        expected_domain: &str,
        expected_payload_sha256: &str,
        expected_project_id: Option<&str>,
        expected_project_revision: Option<u64>,
    ) -> Result<SignedApprovalTokenPayload, String> {
        let key = get_approval_signing_key()?;
        Self::verify_with_key(
            &key,
            token,
            expected_domain,
            expected_payload_sha256,
            expected_project_id,
            expected_project_revision,
        )
    }

    pub fn verify_with_key(
        key: &[u8],
        token: &str,
        expected_domain: &str,
        expected_payload_sha256: &str,
        expected_project_id: Option<&str>,
        expected_project_revision: Option<u64>,
    ) -> Result<SignedApprovalTokenPayload, String> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err("preview token cannot be empty".into());
        }
        // Format: cemp.ptok.v1.<payload_hex>.<sig_hex> -> 5 dot-separated parts
        let parts: Vec<&str> = trimmed.split('.').collect();
        if parts.len() != 5 || parts[0] != "cemp" || parts[1] != "ptok" || parts[2] != "v1" {
            return Err(
                "preview token is invalid or stale (malformed or unsigned legacy token rejected)"
                    .into(),
            );
        }

        let payload_hex = parts[3];
        let sig_hex = parts[4];
        let provided_sig = hex::decode(sig_hex)
            .map_err(|_| "preview token signature is malformed (invalid hex)".to_string())?;
        let signing_input = format!("{SIGNED_TOKEN_VERSION}.{payload_hex}");
        let expected_sig = hmac_sha256(key, signing_input.as_bytes());
        if !constant_time_eq(&expected_sig, &provided_sig) {
            return Err(
                "preview token is invalid or stale (HMAC signature verification failed)".into(),
            );
        }

        let payload_bytes = hex::decode(payload_hex)
            .map_err(|_| "preview token payload is malformed (invalid hex)".to_string())?;
        let payload: SignedApprovalTokenPayload = serde_json::from_slice(&payload_bytes)
            .map_err(|e| format!("preview token payload deserialization failed: {e}"))?;

        if payload.version != SIGNED_TOKEN_VERSION {
            return Err(format!(
                "Unsupported approval token version '{}'.",
                payload.version
            ));
        }

        let now = current_epoch_s()?;
        if payload.issued_at_epoch_s > now + 5 {
            return Err("preview token has invalid future issue timestamp".into());
        }
        if payload.expires_at_epoch_s <= payload.issued_at_epoch_s
            || payload
                .expires_at_epoch_s
                .saturating_sub(payload.issued_at_epoch_s)
                > MAX_APPROVAL_TTL_SECONDS
        {
            return Err("preview token TTL violates permitted boundaries".into());
        }
        if now > payload.expires_at_epoch_s {
            return Err("preview token has expired; re-run preview to obtain a fresh token".into());
        }
        if payload.domain != expected_domain {
            return Err(format!(
                "preview token domain mismatch: expected '{expected_domain}', got '{}'",
                payload.domain
            ));
        }
        validate_nonce_format(&payload.nonce)?;

        if !constant_time_eq(
            payload.payload_sha256.as_bytes(),
            expected_payload_sha256.as_bytes(),
        ) {
            return Err(
                "preview token is invalid or stale: the target or inputs changed since preview"
                    .into(),
            );
        }
        if payload.project_id.as_deref() != expected_project_id
            || payload.project_revision != expected_project_revision
        {
            return Err(
                "preview token is invalid or stale: the project changed since preview".into(),
            );
        }

        Ok(payload)
    }

    /// Verifies the signed token AND atomically consumes its single-use nonce in `.cemp/approval_ledger.json`.
    pub fn verify_and_consume(
        workspace: Option<&Path>,
        token: &str,
        expected_domain: &str,
        expected_payload_sha256: &str,
        expected_project_id: Option<&str>,
        expected_project_revision: Option<u64>,
    ) -> Result<SignedApprovalTokenPayload, String> {
        let payload = Self::verify(
            token,
            expected_domain,
            expected_payload_sha256,
            expected_project_id,
            expected_project_revision,
        )?;
        ApprovalLedger::consume_platform_nonce(workspace, &payload.nonce)?;
        Ok(payload)
    }
}

fn current_epoch_s() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| format!("System clock error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_ledger_rejects_replay_after_in_memory_cache_reset() {
        let dir = std::env::temp_dir().join(format!("cemp_sec_unit_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = [0x37u8; 32];
        let token = SignedApprovalToken::issue_with_key(
            &key,
            "excel.table.apply.v1",
            "digest_restart_check",
            Some("PROJ-UNIT"),
            Some(1),
            600,
        )
        .unwrap();

        let payload = SignedApprovalToken::verify_with_key(
            &key,
            &token,
            "excel.table.apply.v1",
            "digest_restart_check",
            Some("PROJ-UNIT"),
            Some(1),
        )
        .unwrap();
        ApprovalLedger::consume_platform_nonce(Some(&dir), &payload.nonce).unwrap();

        // Simulate a process restart by clearing the in-process memory cache.
        ApprovalLedger::reset_in_memory_for_tests();
        let restart_err =
            ApprovalLedger::consume_platform_nonce(Some(&dir), &payload.nonce).unwrap_err();
        assert!(
            restart_err.contains("was already consumed")
                || restart_err.contains("already been consumed"),
            "unexpected restart replay error: {restart_err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
