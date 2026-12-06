//! Versioned Rust-Python worker protocol (`cemp.python.worker.v1`) layered on `cemp.worker.ipc` v1.0.

use crate::error::{codes, PythonRuntimeError, PythonWorkerDiagnostic};
use cemp_adapter_api::{validate_identifier, VerificationLevel};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Exact protocol version string carried inside `cemp.python.worker.v1` request/response payloads.
pub const PYTHON_WORKER_PROTOCOL_VERSION: &str = "cemp.python.worker.v1";

/// Protocol version range supported by CEMP Python workers (`>=3.12.0, <3.16.0`).
pub const SUPPORTED_PYTHON_MIN_MAJOR: u16 = 3;
pub const SUPPORTED_PYTHON_MIN_MINOR: u16 = 12;
pub const SUPPORTED_PYTHON_MIN_PATCH: u16 = 0;
pub const SUPPORTED_PYTHON_MAX_EXCL_MAJOR: u16 = 3;
pub const SUPPORTED_PYTHON_MAX_EXCL_MINOR: u16 = 16;
pub const SUPPORTED_PYTHON_MAX_EXCL_PATCH: u16 = 0;

/// Explicit verification state returned by Python workers.
///
/// Python workers may NEVER emit `EngineeringChecked` automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum PythonVerificationState {
    Computed,
    ValidatedInput,
    NumericallyChecked,
    RequiresEngineeringReview,
}

impl PythonVerificationState {
    /// Parses a verification state string, strictly rejecting `EngineeringChecked`.
    pub fn parse_untrusted(raw: &str) -> Result<Self, PythonRuntimeError> {
        match raw.trim() {
            "Computed" => Ok(Self::Computed),
            "ValidatedInput" => Ok(Self::ValidatedInput),
            "NumericallyChecked" => Ok(Self::NumericallyChecked),
            "RequiresEngineeringReview" => Ok(Self::RequiresEngineeringReview),
            "EngineeringChecked" | "Approved" => Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN,
                format!(
                    "Python worker cannot assign forbidden verification state '{}'",
                    raw.trim()
                ),
                false,
                Some("Independent CEMP verification or human engineering review is required for EngineeringChecked."),
            )),
            other => Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!("Unknown verification_state '{}'", other),
                false,
                None,
            )),
        }
    }

    /// Maps Python verification state to bounded CEMP adapter verification level,
    /// always strictly below `VerificationLevel::EngineeringChecked`.
    pub fn to_adapter_verification_level(self) -> VerificationLevel {
        match self {
            Self::Computed => VerificationLevel::ContractVerified,
            Self::ValidatedInput => VerificationLevel::ContractVerified,
            Self::NumericallyChecked => VerificationLevel::ContractVerified,
            Self::RequiresEngineeringReview => VerificationLevel::Called,
        }
    }
}

/// Bounded execution and resource limits enforced around Python workers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PythonWorkerLimits {
    pub max_frame_bytes: usize,
    pub max_json_depth: usize,
    pub max_string_len: usize,
    pub max_collection_len: usize,
    pub probe_timeout_ms: u64,
    pub startup_timeout_ms: u64,
    pub execution_timeout_ms: u64,
    pub shutdown_timeout_ms: u64,
    pub max_stderr_bytes: usize,
    pub max_concurrent_workers: usize,
    pub max_concurrent_operations: usize,
    pub max_restarts_before_unhealthy: u32,
}

impl Default for PythonWorkerLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: cemp_adapter_api::DEFAULT_MAX_IPC_FRAME_BYTES,
            max_json_depth: 32,
            max_string_len: 65_536,
            max_collection_len: 4_096,
            probe_timeout_ms: 5_000,
            startup_timeout_ms: 10_000,
            execution_timeout_ms: 15_000,
            shutdown_timeout_ms: 3_000,
            max_stderr_bytes: 256 * 1024,
            max_concurrent_workers: 4,
            max_concurrent_operations: 8,
            max_restarts_before_unhealthy: 3,
        }
    }
}

impl PythonWorkerLimits {
    pub fn validate(&self) -> Result<(), PythonRuntimeError> {
        if self.max_frame_bytes == 0
            || self.max_frame_bytes > cemp_adapter_api::MAX_ALLOWED_IPC_FRAME_BYTES
        {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!(
                    "max_frame_bytes must be within 1..={}",
                    cemp_adapter_api::MAX_ALLOWED_IPC_FRAME_BYTES
                ),
                false,
                None,
            ));
        }
        if self.max_json_depth == 0 || self.max_json_depth > 128 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "max_json_depth must be within 1..=128",
                false,
                None,
            ));
        }
        if self.max_concurrent_workers == 0 || self.max_concurrent_operations == 0 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Concurrency limits must be >= 1",
                false,
                None,
            ));
        }
        if self.probe_timeout_ms == 0
            || self.startup_timeout_ms == 0
            || self.execution_timeout_ms == 0
            || self.shutdown_timeout_ms == 0
        {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Timeout limits must be >= 1ms",
                false,
                None,
            ));
        }
        Ok(())
    }
}

/// Request payload transmitted inside `OperationRequestPayload.parameters` for `cemp.python.worker.v1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonWorkerRequest {
    pub protocol_version: String,
    pub request_id: String,
    pub operation_id: String,
    pub payload: Value,
}

impl PythonWorkerRequest {
    pub fn new(
        request_id: impl Into<String>,
        operation_id: impl Into<String>,
        payload: Value,
    ) -> Result<Self, PythonRuntimeError> {
        let req = Self {
            protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
            request_id: request_id.into(),
            operation_id: operation_id.into(),
            payload,
        };
        req.validate()?;
        Ok(req)
    }

    pub fn validate(&self) -> Result<(), PythonRuntimeError> {
        if self.protocol_version != PYTHON_WORKER_PROTOCOL_VERSION {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!(
                    "Unsupported protocol_version '{}'; expected '{}'",
                    self.protocol_version, PYTHON_WORKER_PROTOCOL_VERSION
                ),
                false,
                None,
            ));
        }
        validate_identifier("request_id", &self.request_id).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                e.to_string(),
                false,
                None,
            )
        })?;
        validate_identifier("operation_id", &self.operation_id).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                e.to_string(),
                false,
                None,
            )
        })?;
        if !self.payload.is_object() {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "PythonWorkerRequest payload must be a JSON object",
                false,
                None,
            ));
        }
        Ok(())
    }
}

/// Response status from a Python operation execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PythonWorkerResponseStatus {
    Success,
    Error,
}

/// Response payload decoded from `OperationResponsePayload.data` (or error details) in `cemp.python.worker.v1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PythonWorkerResponse {
    pub protocol_version: String,
    pub request_id: String,
    pub operation_id: String,
    pub status: PythonWorkerResponseStatus,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub diagnostics: Vec<PythonWorkerDiagnostic>,
    #[serde(default)]
    pub provenance: BTreeMap<String, Value>,
    pub verification_state: String,
}

impl PythonWorkerResponse {
    pub fn validate_against_request(
        &self,
        expected_request_id: &str,
        expected_operation_id: &str,
    ) -> Result<PythonVerificationState, PythonRuntimeError> {
        if self.protocol_version != PYTHON_WORKER_PROTOCOL_VERSION {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!(
                    "Python worker response protocol mismatch: '{}' != '{}'",
                    self.protocol_version, PYTHON_WORKER_PROTOCOL_VERSION
                ),
                false,
                None,
            ));
        }
        if self.request_id != expected_request_id {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!(
                    "Response request_id '{}' does not match expected '{}'",
                    self.request_id, expected_request_id
                ),
                false,
                None,
            ));
        }
        if self.operation_id != expected_operation_id {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!(
                    "Response operation_id '{}' does not match expected '{}'",
                    self.operation_id, expected_operation_id
                ),
                false,
                None,
            ));
        }
        let state = PythonVerificationState::parse_untrusted(&self.verification_state)?;
        if let Some(Value::Bool(true)) = self.provenance.get("engineering_certified") {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN,
                "Python worker attempted to assert engineering_certified=true",
                false,
                None,
            ));
        }
        Ok(state)
    }
}

/// Enforces JSON nesting depth, collection sizes, and string lengths recursively.
pub fn check_json_bounds(
    value: &Value,
    limits: &PythonWorkerLimits,
) -> Result<(), PythonRuntimeError> {
    check_json_bounds_with_limits(
        value,
        limits.max_json_depth,
        limits.max_string_len,
        limits.max_collection_len,
        0,
    )
}

/// Enforces JSON nesting depth without the inline collection/string cap (for v1.1 offloaded artifacts).
pub fn check_json_depth_only(value: &Value, max_depth: usize) -> Result<(), PythonRuntimeError> {
    check_json_bounds_with_limits(value, max_depth, usize::MAX, usize::MAX, 0)
}

fn check_json_bounds_with_limits(
    value: &Value,
    max_json_depth: usize,
    max_string_len: usize,
    max_collection_len: usize,
    depth: usize,
) -> Result<(), PythonRuntimeError> {
    if depth > max_json_depth {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!(
                "JSON nesting depth exceeds maximum allowed ({})",
                max_json_depth
            ),
            false,
            None,
        ));
    }

    match value {
        Value::String(s) => {
            if s.len() > max_string_len {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "JSON string length ({}) exceeds maximum ({})",
                        s.len(),
                        max_string_len
                    ),
                    false,
                    None,
                ));
            }
        }
        Value::Array(items) => {
            if items.len() > max_collection_len {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "JSON array length ({}) exceeds maximum ({})",
                        items.len(),
                        max_collection_len
                    ),
                    false,
                    None,
                ));
            }
            for item in items {
                check_json_bounds_with_limits(
                    item,
                    max_json_depth,
                    max_string_len,
                    max_collection_len,
                    depth + 1,
                )?;
            }
        }
        Value::Object(map) => {
            if map.len() > max_collection_len {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "JSON object field count ({}) exceeds maximum ({})",
                        map.len(),
                        max_collection_len
                    ),
                    false,
                    None,
                ));
            }
            for (k, v) in map {
                if k.len() > max_string_len {
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_REQUEST_INVALID,
                        "JSON object key exceeds maximum string length",
                        false,
                        None,
                    ));
                }
                check_json_bounds_with_limits(
                    v,
                    max_json_depth,
                    max_string_len,
                    max_collection_len,
                    depth + 1,
                )?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }

    Ok(())
}

/// Recursively sorts JSON object keys into `BTreeMap`-ordered `Value` for deterministic hashing.
pub fn canonicalize_json(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_json).collect()),
        Value::Object(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k.clone(), canonicalize_json(v));
            }
            let mut out = Map::new();
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Computes lowercase hex SHA-256 over canonical compact JSON.
pub fn canonical_json_sha256(value: &Value) -> Result<String, PythonRuntimeError> {
    let canonical = canonicalize_json(value);
    let serialized = serde_json::to_string(&canonical).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!("Failed to serialize canonical JSON: {}", e),
            false,
            None,
        )
    })?;
    let mut hasher = Sha256::new();
    hasher.update(serialized.as_bytes());
    Ok(hex::encode(hasher.finalize()))
}
