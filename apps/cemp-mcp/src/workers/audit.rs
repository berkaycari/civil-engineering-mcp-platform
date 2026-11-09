//! Structured, bounded audit logging for the CEMP worker runtime.
//!
//! Never logs raw engineering payloads, secrets, environment variable values,
//! or file contents. All diagnostic output is kept separate from MCP stdout.

use cemp_adapter_api::{OperationState, PermissionScope, VerificationLevel};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Default maximum number of audit events retained in memory per runtime instance.
pub const DEFAULT_MAX_AUDIT_EVENTS: usize = 1024;

/// Categories of auditable lifecycle and operation events in the worker runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerAuditEventKind {
    WorkerDiscovery,
    WorkerStartup,
    HandshakeSucceeded,
    HandshakeFailed,
    CapabilityNegotiated,
    OperationAccepted,
    OperationStarted,
    OperationCompleted,
    OperationFailed,
    CancellationRequested,
    CancellationAcknowledged,
    OperationTimedOut,
    OperationUncertain,
    ReconciliationResult,
    WorkerCrashed,
    WorkerShutdown,
    WorkerRestartScheduled,
    WorkerRestartExhausted,
}

/// Structured audit record for worker lifecycle and operation execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerAuditEvent {
    pub timestamp_utc: String,
    pub kind: WorkerAuditEventKind,
    pub worker_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_scope: Option<PermissionScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_state: Option<OperationState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_level: Option<VerificationLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl WorkerAuditEvent {
    pub fn new(kind: WorkerAuditEventKind, worker_id: impl Into<String>) -> Self {
        Self {
            timestamp_utc: chrono::Utc::now().to_rfc3339(),
            kind,
            worker_id: worker_id.into(),
            operation_id: None,
            correlation_id: None,
            capability_id: None,
            permission_scope: None,
            duration_ms: None,
            operation_state: None,
            error_code: None,
            verification_level: None,
            evidence_sha256: None,
            detail: None,
        }
    }
}

/// Bounded thread-safe ring buffer of structured worker audit events.
#[derive(Debug, Clone)]
pub struct WorkerAuditLog {
    capacity: usize,
    events: Arc<Mutex<VecDeque<WorkerAuditEvent>>>,
}

impl Default for WorkerAuditLog {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_AUDIT_EVENTS)
    }
}

impl WorkerAuditLog {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            events: Arc::new(Mutex::new(VecDeque::with_capacity(cap))),
        }
    }

    pub fn record(&self, event: WorkerAuditEvent) {
        if let Ok(mut guard) = self.events.lock() {
            if guard.len() >= self.capacity {
                guard.pop_front();
            }
            guard.push_back(event);
        }
    }

    pub fn snapshot(&self) -> Vec<WorkerAuditEvent> {
        match self.events.lock() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.events.lock() {
            guard.clear();
        }
    }
}
