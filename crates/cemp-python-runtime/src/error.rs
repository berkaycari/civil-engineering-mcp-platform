//! Structured errors, diagnostic error codes, and secret sanitization for CEMP Python runtime.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canonical M8 diagnostic and failure codes.
pub mod codes {
    pub const ERR_PYTHON_INTERPRETER_NOT_FOUND: &str = "ERR_PYTHON_INTERPRETER_NOT_FOUND";
    pub const ERR_PYTHON_INTERPRETER_UNSUPPORTED_VERSION: &str =
        "ERR_PYTHON_INTERPRETER_UNSUPPORTED_VERSION";
    pub const ERR_PYTHON_PROBE_FAILED: &str = "ERR_PYTHON_PROBE_FAILED";
    pub const ERR_PYTHON_WORKER_NOT_FOUND: &str = "ERR_PYTHON_WORKER_NOT_FOUND";
    pub const ERR_PYTHON_WORKER_START_TIMEOUT: &str = "ERR_PYTHON_WORKER_START_TIMEOUT";
    pub const ERR_PYTHON_WORKER_STARTUP_FAILED: &str = "ERR_PYTHON_WORKER_STARTUP_FAILED";
    pub const ERR_PYTHON_WORKER_HANDSHAKE_FAILED: &str = "ERR_PYTHON_WORKER_HANDSHAKE_FAILED";
    pub const ERR_PYTHON_PROTOCOL_MISMATCH: &str = "ERR_PYTHON_PROTOCOL_MISMATCH";
    pub const ERR_PYTHON_CAPABILITY_NOT_REGISTERED: &str = "ERR_PYTHON_CAPABILITY_NOT_REGISTERED";
    pub const ERR_PYTHON_OPERATION_NOT_REGISTERED: &str = "ERR_PYTHON_OPERATION_NOT_REGISTERED";
    pub const ERR_PYTHON_DEPENDENCY_MISSING: &str = "ERR_PYTHON_DEPENDENCY_MISSING";
    pub const ERR_PYTHON_REQUEST_INVALID: &str = "ERR_PYTHON_REQUEST_INVALID";
    pub const ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE: &str =
        "ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE";
    pub const ERR_PYTHON_EXECUTION_TIMEOUT: &str = "ERR_PYTHON_EXECUTION_TIMEOUT";
    pub const ERR_PYTHON_PROCESS_CRASHED: &str = "ERR_PYTHON_PROCESS_CRASHED";
    pub const ERR_PYTHON_OUTPUT_TOO_LARGE: &str = "ERR_PYTHON_OUTPUT_TOO_LARGE";
    pub const ERR_PYTHON_STDERR_TOO_LARGE: &str = "ERR_PYTHON_STDERR_TOO_LARGE";
    pub const ERR_PYTHON_MALFORMED_RESPONSE: &str = "ERR_PYTHON_MALFORMED_RESPONSE";
    pub const ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED: &str = "ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED";
    pub const ERR_PYTHON_EXECUTION_DISABLED: &str = "ERR_PYTHON_EXECUTION_DISABLED";
    pub const ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN: &str =
        "ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN";
    pub const ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN: &str =
        "ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN";
    pub const ERR_PYTHON_PATH_POLICY_VIOLATION: &str = "ERR_PYTHON_PATH_POLICY_VIOLATION";
}

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PythonDiagnosticSeverity {
    Info,
    Warning,
    Error,
}

/// Structured, sanitized diagnostic emitted during discovery, validation, or execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonWorkerDiagnostic {
    pub code: String,
    pub severity: PythonDiagnosticSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_hint: Option<String>,
}

impl PythonWorkerDiagnostic {
    pub fn new(
        code: impl Into<String>,
        severity: PythonDiagnosticSeverity,
        message: impl AsRef<str>,
    ) -> Self {
        Self {
            code: code.into(),
            severity,
            message: sanitize_secrets(message.as_ref()),
            field: None,
            recovery_hint: None,
        }
    }

    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_recovery_hint(mut self, hint: impl AsRef<str>) -> Self {
        self.recovery_hint = Some(sanitize_secrets(hint.as_ref()));
        self
    }
}

/// Error returned by CEMP Python runtime components.
#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[error("[{code}] {message}")]
pub struct PythonRuntimeError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_hint: Option<String>,
}

impl PythonRuntimeError {
    pub fn new(
        code: impl Into<String>,
        message: impl AsRef<str>,
        retryable: bool,
        recovery_hint: Option<&str>,
    ) -> Self {
        Self {
            code: code.into(),
            message: sanitize_secrets(message.as_ref()),
            retryable,
            recovery_hint: recovery_hint.map(sanitize_secrets),
        }
    }

    pub fn to_diagnostic(&self) -> PythonWorkerDiagnostic {
        let mut diag = PythonWorkerDiagnostic::new(
            self.code.clone(),
            PythonDiagnosticSeverity::Error,
            &self.message,
        );
        if let Some(hint) = &self.recovery_hint {
            diag = diag.with_recovery_hint(hint);
        }
        diag
    }
}

/// Sanitizes potential secrets (`token=...`, `api_key=...`, `password=...`, `Bearer ...`)
/// from logs and diagnostic strings.
pub fn sanitize_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut idx = 0;
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();

    while idx < bytes.len() {
        let rest = &lower[idx..];
        let matched_key = ["api_key", "api-key", "token", "secret", "password"]
            .iter()
            .find(|k| rest.starts_with(*k));

        if let Some(key) = matched_key {
            let mut pos = idx + key.len();
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && (bytes[pos] == b'=' || bytes[pos] == b':') {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                out.push_str(&input[idx..idx + key.len()]);
                out.push_str("=[REDACTED]");
                while pos < bytes.len()
                    && !matches!(bytes[pos], b' ' | b'\t' | b',' | b';' | b'\r' | b'\n')
                {
                    pos += 1;
                }
                idx = pos;
                continue;
            }
        }

        if rest.starts_with("bearer ") {
            let mut pos = idx + "bearer ".len();
            while pos < lower_bytes.len() && lower_bytes[pos] == b' ' {
                pos += 1;
            }
            out.push_str(&input[idx..idx + "bearer ".len()]);
            out.push_str("[REDACTED]");
            while pos < bytes.len()
                && !matches!(bytes[pos], b' ' | b'\t' | b',' | b';' | b'\r' | b'\n')
            {
                pos += 1;
            }
            idx = pos;
            continue;
        }

        let ch = input[idx..].chars().next().unwrap_or('\0');
        out.push(ch);
        idx += ch.len_utf8();
    }

    out.replace(['\r', '\n'], " ")
}
