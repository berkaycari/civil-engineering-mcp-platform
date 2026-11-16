//! Converged Host-Side Worker Supervision Primitives (`CORE-002`).
//!
//! Provides the single shared implementation for M4 (`apps/cemp-mcp/src/workers`) and M8
//! (`crates/cemp-python-runtime`) covering:
//! - Deterministic worker lifecycle state machine (`WorkerLifecycleState`)
//! - Bounded restart backoff policy (`WorkerRestartPolicy`)
//! - Structured, secret-redacting audit trail (`WorkerAuditEvent`, `WorkerAuditLog`)
//! - Bounded async JSONL framing reader (`read_bounded_line`, `BoundedLineRead`)
//! - Bounded stderr ring buffer (`BoundedStderrBuffer`)
//! - Shared slot lifecycle, restart, timeout, cancellation, shutdown, and reconciliation supervisor (`ConvergedWorkerSlotState`)

use crate::protocol::{CapabilityContract, OperationState};
use crate::{PermissionScope, VerificationLevel};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncBufReadExt;

/// Maximum length in bytes of a single captured stderr diagnostic line.
pub const MAX_STDERR_LINE_BYTES: usize = 4096;

/// Default maximum number of audit events retained in memory per runtime instance.
pub const DEFAULT_MAX_AUDIT_EVENTS: usize = 1024;

/// Deterministic lifecycle state of a managed worker in the host runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerLifecycleState {
    Unavailable,
    Stopped,
    Starting,
    Handshaking,
    Ready,
    Busy,
    Stopping,
    Crashed,
    Faulted,
    ReconciliationRequired,
}

impl WorkerLifecycleState {
    /// Returns true if transitioning from `self` to `next` is valid in the state machine.
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        matches!(
            (self, next),
            (
                Self::Stopped,
                Self::Starting | Self::Unavailable | Self::Faulted
            ) | (Self::Unavailable, Self::Starting | Self::Stopped)
                | (
                    Self::Starting,
                    Self::Handshaking | Self::Faulted | Self::Crashed | Self::Unavailable
                )
                | (
                    Self::Handshaking,
                    Self::Ready | Self::Faulted | Self::Crashed | Self::Stopping
                )
                | (
                    Self::Ready,
                    Self::Busy
                        | Self::Stopping
                        | Self::Crashed
                        | Self::Faulted
                        | Self::ReconciliationRequired
                )
                | (
                    Self::Busy,
                    Self::Ready
                        | Self::ReconciliationRequired
                        | Self::Crashed
                        | Self::Faulted
                        | Self::Stopping
                )
                | (
                    Self::ReconciliationRequired,
                    Self::Ready | Self::Stopping | Self::Crashed | Self::Faulted | Self::Stopped
                )
                | (
                    Self::Crashed,
                    Self::Starting | Self::Faulted | Self::Stopped | Self::ReconciliationRequired
                )
                | (Self::Faulted, Self::Stopped)
                | (
                    Self::Stopping,
                    Self::Stopped | Self::Faulted | Self::Crashed
                )
        )
    }

    pub fn is_healthy_ready(self) -> bool {
        matches!(self, Self::Ready)
    }
}

/// Policy controlling automatic restart behavior after an unexpected worker crash or fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WorkerRestartPolicy {
    /// Do not automatically restart a crashed worker.
    Never,
    /// Allow up to `max_restarts` restarts with deterministic bounded backoff.
    Bounded {
        max_restarts: u32,
        initial_backoff_ms: u64,
        max_backoff_ms: u64,
    },
}

impl WorkerRestartPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if let Self::Bounded {
            max_restarts,
            initial_backoff_ms,
            max_backoff_ms,
        } = *self
        {
            if max_restarts == 0 || max_restarts > 10 {
                return Err(format!(
                    "max_restarts ({max_restarts}) must be within 1..=10"
                ));
            }
            if initial_backoff_ms == 0
                || initial_backoff_ms > max_backoff_ms
                || max_backoff_ms > 30_000
            {
                return Err("invalid restart backoff bounds".into());
            }
        }
        Ok(())
    }

    /// Computes deterministic exponential backoff in milliseconds for `attempt` (1-indexed).
    /// Returns `None` if restarts are exhausted or policy is `Never`.
    pub fn backoff_ms_for_attempt(self, attempt: u32) -> Option<u64> {
        match self {
            Self::Never => None,
            Self::Bounded {
                max_restarts,
                initial_backoff_ms,
                max_backoff_ms,
            } => {
                if attempt == 0 || attempt > max_restarts {
                    return None;
                }
                let shift = (attempt - 1).min(16);
                let scaled = initial_backoff_ms.saturating_mul(1u64 << shift);
                Some(scaled.min(max_backoff_ms))
            }
        }
    }

    pub fn max_restarts(self) -> u32 {
        match self {
            Self::Never => 0,
            Self::Bounded { max_restarts, .. } => max_restarts,
        }
    }
}

/// Redacts common credential/secret key-value pairs and Bearer tokens from diagnostic text and stderr lines.
pub fn sanitize_audit_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut redact_next = false;
    for token in raw.split_inclusive(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let trimmed = token.trim_end_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
        let trailing = &token[trimmed.len()..];
        let lower = trimmed.to_ascii_lowercase();

        if redact_next && !trimmed.is_empty() {
            out.push_str("[REDACTED]");
            out.push_str(trailing);
            redact_next = false;
            continue;
        }
        redact_next = false;

        let has_secret_key = ["api_key", "apikey", "token", "secret", "password", "bearer"]
            .iter()
            .any(|k| lower.contains(k));
        if has_secret_key {
            if let Some(pos) = trimmed.find(['=', ':']) {
                out.push_str(&trimmed[..=pos]);
                out.push_str("[REDACTED]");
                out.push_str(trailing);
                if lower.starts_with("authorization") {
                    redact_next = true;
                }
                continue;
            }
            if lower == "bearer" {
                out.push_str(token);
                redact_next = true;
                continue;
            }
        }
        out.push_str(token);
    }
    out
}

/// Classification of auditable worker supervision events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerAuditEventKind {
    WorkerDiscovery,
    WorkerStartup,
    HandshakeCompleted,
    HandshakeFailed,
    CapabilityNegotiated,
    OperationAccepted,
    OperationStarted,
    OperationCompleted,
    OperationFailed,
    CapabilityExecution,
    PermissionDenied,
    OperationTimeout,
    OperationCancelled,
    CancellationRequested,
    CancellationAcknowledged,
    OperationUncertain,
    WorkerCrash,
    RestartScheduled,
    WorkerFaulted,
    ReconciliationPerformed,
    WorkerShutdown,
}

/// Structured, secret-free audit record emitted by host-managed worker supervision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerAuditEvent {
    pub timestamp_utc: String,
    pub event_kind: WorkerAuditEventKind,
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
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_level: Option<VerificationLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle_transition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stderr_tail: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

impl WorkerAuditEvent {
    pub fn new(event_kind: WorkerAuditEventKind, worker_id: impl Into<String>) -> Self {
        Self {
            timestamp_utc: chrono::Utc::now().to_rfc3339(),
            event_kind,
            worker_id: worker_id.into(),
            operation_id: None,
            correlation_id: None,
            capability_id: None,
            permission_scope: None,
            duration_ms: None,
            error_code: None,
            exit_code: None,
            outcome_state: None,
            verification_level: None,
            evidence_sha256: None,
            lifecycle_transition: None,
            detail: None,
            stderr_tail: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }
}

/// Bounded in-memory thread-safe ring buffer collecting worker audit events.
#[derive(Debug, Clone)]
pub struct WorkerAuditLog {
    capacity: usize,
    events: Arc<Mutex<VecDeque<WorkerAuditEvent>>>,
}

impl Default for WorkerAuditLog {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_MAX_AUDIT_EVENTS)
    }
}

impl WorkerAuditLog {
    pub fn new(capacity: usize) -> Self {
        Self::with_capacity(capacity)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            events: Arc::new(Mutex::new(VecDeque::with_capacity(cap))),
        }
    }

    pub fn record(&self, mut event: WorkerAuditEvent) {
        if let Some(detail) = event.detail.as_mut() {
            *detail = sanitize_audit_text(detail);
        }
        for line in &mut event.stderr_tail {
            *line = sanitize_audit_text(line);
        }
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

/// Outcome of reading a bounded `\n`-terminated frame from a worker stdout/stderr pipe.
pub enum BoundedLineRead {
    Line(Vec<u8>),
    Oversized(usize),
    Eof,
}

/// Reads a single `\n`-terminated line from `reader`, capping allocation at `max_bytes`.
/// If a line exceeds `max_bytes`, drains the remainder of the line without buffering it
/// and returns `BoundedLineRead::Oversized(total_bytes_in_line)`.
pub async fn read_bounded_line<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> std::io::Result<BoundedLineRead> {
    let mut accumulated = Vec::new();
    let mut total_bytes = 0usize;
    let mut oversized = false;

    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if total_bytes == 0 {
                return Ok(BoundedLineRead::Eof);
            }
            if oversized {
                return Ok(BoundedLineRead::Oversized(total_bytes));
            }
            return Ok(BoundedLineRead::Line(accumulated));
        }

        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            let chunk_len = newline_pos + 1;
            total_bytes = total_bytes.saturating_add(chunk_len);
            if !oversized {
                if total_bytes <= max_bytes {
                    accumulated.extend_from_slice(&available[..chunk_len]);
                } else {
                    oversized = true;
                    accumulated.clear();
                }
            }
            reader.consume(chunk_len);
            if oversized {
                return Ok(BoundedLineRead::Oversized(total_bytes));
            }
            return Ok(BoundedLineRead::Line(accumulated));
        } else {
            let chunk_len = available.len();
            total_bytes = total_bytes.saturating_add(chunk_len);
            if !oversized {
                if total_bytes <= max_bytes {
                    accumulated.extend_from_slice(available);
                } else {
                    oversized = true;
                    accumulated.clear();
                }
            }
            reader.consume(chunk_len);
        }
    }
}

/// Thread-safe bounded ring buffer for sanitized worker stderr capture across M4 & M8 workers.
#[derive(Debug, Clone)]
pub struct BoundedStderrBuffer {
    max_lines: usize,
    max_bytes: usize,
    inner: Arc<Mutex<StderrBufferInner>>,
}

#[derive(Debug, Default)]
struct StderrBufferInner {
    lines: VecDeque<String>,
    total_bytes: usize,
    truncated: bool,
}

impl BoundedStderrBuffer {
    pub fn new(max_lines: usize, max_bytes: usize) -> Self {
        Self {
            max_lines: max_lines.max(1),
            max_bytes: max_bytes.max(1),
            inner: Arc::new(Mutex::new(StderrBufferInner::default())),
        }
    }

    pub fn push_raw_line(&self, raw_line: &str) {
        let cleaned = sanitize_audit_text(raw_line.trim_end_matches(['\r', '\n']));
        if cleaned.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.total_bytes.saturating_add(cleaned.len()) > self.max_bytes {
                guard.truncated = true;
                return;
            }
            while guard.lines.len() >= self.max_lines {
                if let Some(evicted) = guard.lines.pop_front() {
                    guard.total_bytes = guard.total_bytes.saturating_sub(evicted.len());
                }
                guard.truncated = true;
            }
            guard.total_bytes += cleaned.len();
            guard.lines.push_back(cleaned);
        }
    }

    pub fn mark_oversized_line(&self, actual_bytes: usize) {
        self.push_raw_line(&format!(
            "[stderr line truncated: {actual_bytes} bytes exceeded {MAX_STDERR_LINE_BYTES}]"
        ));
    }

    pub fn line_count(&self) -> usize {
        self.inner.lock().map(|g| g.lines.len()).unwrap_or(0)
    }

    pub fn tail(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|g| g.lines.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn tail_since(&self, start_index: usize) -> (Vec<String>, bool) {
        self.inner
            .lock()
            .map(|g| {
                let slice = g.lines.iter().skip(start_index).cloned().collect();
                (slice, g.truncated)
            })
            .unwrap_or_default()
    }
}

/// Shared worker supervision slot state converged between M4 & M8 managers.
#[derive(Debug, Clone)]
pub struct ConvergedWorkerSlotState {
    pub worker_id: String,
    pub lifecycle_state: WorkerLifecycleState,
    pub restart_policy: WorkerRestartPolicy,
    pub restart_count: u32,
    pub operations_executed: u64,
    pub last_backoff_ms: Option<u64>,
    pub unreconciled_operation_id: Option<String>,
    pub last_error: Option<String>,
    pub operation_states: BTreeMap<String, (OperationState, PermissionScope)>,
}

/// Outcome of deciding whether to restart a crashed worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestartDecision {
    Schedule { attempt: u32, backoff_ms: u64 },
    Exhausted { max_restarts: u32 },
}

impl ConvergedWorkerSlotState {
    pub fn new(worker_id: impl Into<String>, restart_policy: WorkerRestartPolicy) -> Self {
        Self {
            worker_id: worker_id.into(),
            lifecycle_state: WorkerLifecycleState::Stopped,
            restart_policy,
            restart_count: 0,
            operations_executed: 0,
            last_backoff_ms: None,
            unreconciled_operation_id: None,
            last_error: None,
            operation_states: BTreeMap::new(),
        }
    }

    pub fn transition_to(&mut self, next: WorkerLifecycleState) -> Result<(), String> {
        if !self.lifecycle_state.can_transition_to(next) {
            return Err(format!(
                "Invalid worker lifecycle transition for '{}': {:?} -> {:?}",
                self.worker_id, self.lifecycle_state, next
            ));
        }
        self.lifecycle_state = next;
        Ok(())
    }

    /// Resets a `Faulted` or stopped worker back to `Stopped` with clean restart counters,
    /// refusing to clear if an unreconciled operation is still pending.
    pub fn reset_faulted(&mut self, audit_log: &WorkerAuditLog) -> Result<(), String> {
        if let Some(op_id) = &self.unreconciled_operation_id {
            return Err(format!(
                "Worker '{}' requires reconciliation for operation '{}' before reset",
                self.worker_id, op_id
            ));
        }
        let from = self.lifecycle_state;
        self.transition_to(WorkerLifecycleState::Stopped)?;
        self.restart_count = 0;
        self.last_backoff_ms = None;
        self.last_error = None;
        if from != WorkerLifecycleState::Stopped {
            let mut ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::WorkerShutdown, &self.worker_id);
            ev.lifecycle_transition = Some(format!("{from:?} -> Stopped"));
            ev.detail = Some("Worker faulted state manually reset to Stopped".into());
            audit_log.record(ev);
        }
        Ok(())
    }

    /// Records an unexpected worker crash (idle or mid-operation) through the shared supervisor.
    ///
    /// When `operation_id` and `capability` indicate external side-effect uncertainty, locks the
    /// slot in `WorkerLifecycleState::ReconciliationRequired` with `OperationState::Uncertain`;
    /// otherwise transitions to `WorkerLifecycleState::Crashed`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_crash(
        &mut self,
        operation_id: Option<&str>,
        capability: Option<&CapabilityContract>,
        correlation_id: Option<&str>,
        exit_code: Option<i32>,
        detail: impl Into<String>,
        stderr_tail: Vec<String>,
        audit_log: &WorkerAuditLog,
    ) -> OperationState {
        let detail_str = detail.into();
        self.last_error = Some(detail_str.clone());
        let uncertain = capability.is_some_and(CapabilityContract::timeout_produces_uncertainty)
            && operation_id.is_some();

        let prev = self.lifecycle_state;
        let outcome_state = if uncertain {
            let op_id = operation_id.expect("checked is_some");
            let cap = capability.expect("checked is_some");
            self.unreconciled_operation_id = Some(op_id.to_string());
            self.operation_states.insert(
                op_id.to_string(),
                (OperationState::Uncertain, cap.required_permission),
            );
            let _ = self.transition_to(WorkerLifecycleState::ReconciliationRequired);
            OperationState::Uncertain
        } else {
            let _ = self.transition_to(WorkerLifecycleState::Crashed);
            OperationState::Failed
        };

        let mut crash_ev =
            WorkerAuditEvent::new(WorkerAuditEventKind::WorkerCrash, &self.worker_id);
        crash_ev.operation_id = operation_id.map(str::to_string);
        crash_ev.correlation_id = correlation_id.map(str::to_string);
        crash_ev.capability_id = capability.map(|c| c.id.clone());
        crash_ev.permission_scope = capability.map(|c| c.required_permission);
        crash_ev.exit_code = exit_code;
        crash_ev.outcome_state = Some(format!("{outcome_state:?}"));
        crash_ev.error_code = Some(if operation_id.is_some() {
            "ERR_WORKER_CRASHED_DURING_OP".into()
        } else {
            "ERR_WORKER_CRASHED".into()
        });
        crash_ev.lifecycle_transition = Some(format!("{prev:?} -> {:?}", self.lifecycle_state));
        crash_ev.detail = Some(detail_str);
        crash_ev.stderr_tail = stderr_tail;
        audit_log.record(crash_ev);

        if uncertain {
            let mut unc_ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::OperationUncertain, &self.worker_id);
            unc_ev.operation_id = operation_id.map(str::to_string);
            unc_ev.correlation_id = correlation_id.map(str::to_string);
            unc_ev.capability_id = capability.map(|c| c.id.clone());
            unc_ev.permission_scope = capability.map(|c| c.required_permission);
            unc_ev.outcome_state = Some("Uncertain".into());
            unc_ev.verification_level = Some(VerificationLevel::Called);
            unc_ev.error_code = Some("ERR_WORKER_CRASHED_DURING_OP".into());
            audit_log.record(unc_ev);
        }

        outcome_state
    }

    /// Evaluates restart policy and records either scheduled restart backoff or Faulted exhaustion.
    pub fn decide_restart(&mut self, audit_log: &WorkerAuditLog) -> RestartDecision {
        if self.unreconciled_operation_id.is_some() {
            let _ = self.transition_to(WorkerLifecycleState::ReconciliationRequired);
            return RestartDecision::Exhausted {
                max_restarts: self.restart_policy.max_restarts(),
            };
        }
        let next_attempt = self.restart_count.saturating_add(1);
        match self.restart_policy.backoff_ms_for_attempt(next_attempt) {
            Some(backoff_ms) => {
                self.restart_count = next_attempt;
                self.last_backoff_ms = Some(backoff_ms);
                let mut ev =
                    WorkerAuditEvent::new(WorkerAuditEventKind::RestartScheduled, &self.worker_id);
                ev.duration_ms = Some(backoff_ms);
                ev.detail = Some(format!(
                    "Restart attempt {next_attempt}/{} with backoff {backoff_ms} ms",
                    self.restart_policy.max_restarts()
                ));
                audit_log.record(ev);
                RestartDecision::Schedule {
                    attempt: next_attempt,
                    backoff_ms,
                }
            }
            None => {
                let prev = self.lifecycle_state;
                let _ = self.transition_to(WorkerLifecycleState::Faulted);
                let max_restarts = self.restart_policy.max_restarts();
                let mut ev =
                    WorkerAuditEvent::new(WorkerAuditEventKind::WorkerFaulted, &self.worker_id);
                ev.error_code = Some("ERR_RESTART_LIMIT_EXHAUSTED".into());
                ev.lifecycle_transition = Some(format!("{prev:?} -> Faulted"));
                ev.detail = Some(format!(
                    "Worker exhausted restart policy (max_restarts={max_restarts})"
                ));
                audit_log.record(ev);
                RestartDecision::Exhausted { max_restarts }
            }
        }
    }

    /// Applies timeout semantics from `CapabilityContract`, locking out retries with
    /// `ReconciliationRequired` / `OperationState::Uncertain` when external side effects may have occurred.
    pub fn record_operation_timeout(
        &mut self,
        operation_id: &str,
        capability: &CapabilityContract,
        audit_log: &WorkerAuditLog,
    ) -> OperationState {
        let state = OperationState::on_timeout_or_disconnect(capability);
        self.operation_states.insert(
            operation_id.to_string(),
            (state, capability.required_permission),
        );
        if state == OperationState::Uncertain {
            self.unreconciled_operation_id = Some(operation_id.to_string());
            let _ = self.transition_to(WorkerLifecycleState::ReconciliationRequired);
        }
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::OperationTimeout, &self.worker_id);
        ev.operation_id = Some(operation_id.to_string());
        ev.capability_id = Some(capability.id.clone());
        ev.permission_scope = Some(capability.required_permission);
        ev.outcome_state = Some(format!("{state:?}"));
        ev.detail = Some(if state == OperationState::Uncertain {
            "Timeout occurred during non-idempotent/external capability; reconciliation required before retry"
                .into()
        } else {
            "Read-only operation timed out".into()
        });
        audit_log.record(ev);
        state
    }

    /// Applies timeout/cancellation outcome uniformly for both acknowledged and unacknowledged
    /// cancellations across M4 and M8 runtimes.
    #[allow(clippy::too_many_arguments)]
    pub fn record_cancellation_outcome(
        &mut self,
        operation_id: &str,
        correlation_id: &str,
        capability: &CapabilityContract,
        acknowledged: bool,
        uncertain: bool,
        detail: Option<String>,
        audit_log: &WorkerAuditLog,
    ) -> OperationState {
        let final_state = if uncertain {
            OperationState::Uncertain
        } else if acknowledged {
            OperationState::Cancelled
        } else {
            OperationState::TimedOut
        };
        self.operation_states.insert(
            operation_id.to_string(),
            (final_state, capability.required_permission),
        );
        let prev = self.lifecycle_state;
        if uncertain {
            self.unreconciled_operation_id = Some(operation_id.to_string());
            let _ = self.transition_to(WorkerLifecycleState::ReconciliationRequired);
            let mut unc_ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::OperationUncertain, &self.worker_id);
            unc_ev.operation_id = Some(operation_id.to_string());
            unc_ev.correlation_id = Some(correlation_id.to_string());
            unc_ev.capability_id = Some(capability.id.clone());
            unc_ev.permission_scope = Some(capability.required_permission);
            unc_ev.outcome_state = Some("Uncertain".into());
            unc_ev.lifecycle_transition = Some(format!("{prev:?} -> {:?}", self.lifecycle_state));
            if !acknowledged {
                unc_ev.error_code = Some("ERR_TIMEOUT_UNACKNOWLEDGED_CANCEL".into());
            }
            unc_ev.detail = detail;
            audit_log.record(unc_ev);
        } else if acknowledged {
            let _ = self.transition_to(WorkerLifecycleState::Ready);
        } else {
            let _ = self.transition_to(WorkerLifecycleState::Crashed);
        }
        final_state
    }

    #[allow(clippy::too_many_arguments)]
    pub fn resolve_reconciliation(
        &mut self,
        operation_id: &str,
        resolved_state: OperationState,
        verification_level: Option<VerificationLevel>,
        evidence_sha256: Option<String>,
        process_alive: bool,
        offline_next: WorkerLifecycleState,
        resolved: bool,
        detail: Option<String>,
        audit_log: &WorkerAuditLog,
    ) {
        if let Some(entry) = self.operation_states.get_mut(operation_id) {
            entry.0 = resolved_state;
        }
        let prev = self.lifecycle_state;
        if resolved && self.unreconciled_operation_id.as_deref() == Some(operation_id) {
            self.unreconciled_operation_id = None;
            if self.lifecycle_state == WorkerLifecycleState::ReconciliationRequired {
                let next = if process_alive {
                    WorkerLifecycleState::Ready
                } else {
                    offline_next
                };
                let _ = self.transition_to(next);
            }
        }
        let mut ev = WorkerAuditEvent::new(
            WorkerAuditEventKind::ReconciliationPerformed,
            &self.worker_id,
        );
        ev.operation_id = Some(operation_id.to_string());
        ev.outcome_state = Some(format!("{resolved_state:?}"));
        ev.verification_level = verification_level;
        ev.evidence_sha256 = evidence_sha256;
        ev.lifecycle_transition = Some(format!("{prev:?} -> {:?}", self.lifecycle_state));
        ev.detail = detail;
        audit_log.record(ev);
    }

    pub fn begin_shutdown(&mut self) -> Result<(), String> {
        self.transition_to(WorkerLifecycleState::Stopping)
    }

    pub fn complete_shutdown(
        &mut self,
        detail: Option<String>,
        audit_log: &WorkerAuditLog,
    ) -> Result<(), String> {
        let prev = self.lifecycle_state;
        self.transition_to(WorkerLifecycleState::Stopped)?;
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::WorkerShutdown, &self.worker_id);
        ev.lifecycle_transition = Some(format!("{prev:?} -> Stopped"));
        ev.detail = detail;
        audit_log.record(ev);
        Ok(())
    }
}
