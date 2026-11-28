//! Worker IPC, handshake and capability negotiation, lifecycle state machine,
//! operation execution, timeout/cancellation orchestration, reconciliation,
//! and bounded crash/restart management (M4.3 & M4.4).

use crate::workers::audit::{WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog};
use crate::workers::process::{
    ManagedWorkerProcess, StdoutFrameEvent, WorkerExitStatus, WorkerProcessError,
};
use crate::workers::registry::{
    RegisteredWorkerSpec, WorkerRegistry, WorkerRegistryError, MAX_OPERATION_TIMEOUT_MS,
};
use cemp_adapter_api::supervision::{ConvergedWorkerSlotState, RestartDecision};
use cemp_adapter_api::transport::{
    ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
};
use cemp_adapter_api::{
    negotiate_capabilities, negotiate_protocol_version, permission_scope_satisfies,
    validate_identifier, CancellationRequestPayload, CapabilityContract, HandshakeRejectionPayload,
    HealthQueryPayload, HostHandshakePayload, HostHandshakeResponsePayload, OperationContext,
    OperationDeadline, OperationProgressPayload, OperationState, OperationStatusQueryPayload,
    PermissionContext, PermissionScope, ProtocolValidationError, ProtocolVersion,
    ProtocolVersionRange, StructuredWorkerError, VerificationLevel, VersionedOperationRequest,
    WorkerDescriptor, WorkerHealthStatus, WorkerIdentityMismatchDetails, WorkerMessage,
    WorkerMessageEnvelope, FEATURE_ARTIFACT_TRANSPORT_V1,
};
use cemp_project::Project;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use thiserror::Error;

static CORRELATION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn next_correlation_id(prefix: &str) -> String {
    let seq = CORRELATION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let short = &uuid::Uuid::new_v4().simple().to_string()[..8];
    format!("{prefix}-{seq}-{short}")
}

// -----------------------------------------------------------------------------
// 5.4 Worker Lifecycle State Machine (converged in cemp-adapter-api)
// -----------------------------------------------------------------------------

pub use cemp_adapter_api::supervision::WorkerLifecycleState;

// -----------------------------------------------------------------------------
// Runtime Errors
// -----------------------------------------------------------------------------

#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerRuntimeError {
    #[error("Registry error: {0}")]
    Registry(#[from] WorkerRegistryError),

    #[error("Process error: {0}")]
    Process(#[from] WorkerProcessError),

    #[error("Protocol validation error: {0}")]
    Protocol(#[from] ProtocolValidationError),

    #[error("Invalid worker lifecycle transition for '{worker_id}': {from:?} -> {to:?}")]
    InvalidStateTransition {
        worker_id: String,
        from: WorkerLifecycleState,
        to: WorkerLifecycleState,
    },

    #[error("Worker '{worker_id}' is in state {state:?}; expected Ready")]
    WorkerNotReady {
        worker_id: String,
        state: WorkerLifecycleState,
    },

    #[error(
        "Worker '{worker_id}' requires state reconciliation for operation '{operation_id}' before new operations can execute"
    )]
    WorkerReconciliationRequired {
        worker_id: String,
        operation_id: String,
    },

    #[error("Worker '{worker_id}' startup handshake timed out after {timeout_ms} ms")]
    HandshakeTimeout { worker_id: String, timeout_ms: u64 },

    #[error("Worker '{worker_id}' handshake failed: {reason}")]
    HandshakeFailed { worker_id: String, reason: String },

    #[error("Capability '{capability_id}' is not negotiated/available on worker '{worker_id}'")]
    CapabilityNotNegotiated {
        worker_id: String,
        capability_id: String,
    },

    #[error(
        "Permission denied for capability '{capability_id}': required {required:?}, granted {granted:?}"
    )]
    PermissionDenied {
        capability_id: String,
        required: PermissionScope,
        granted: PermissionScope,
    },

    #[error(
        "Explicit human approval (approved=true) is required for capability '{capability_id}'"
    )]
    ApprovalRequired { capability_id: String },

    #[error(
        "Project revision precondition failed: expected revision {expected}, actual workspace revision {actual}"
    )]
    RevisionMismatch { expected: u64, actual: u64 },

    #[error("Project ID precondition failed: expected '{expected}', actual '{actual}'")]
    ProjectIdMismatch { expected: String, actual: String },

    #[error("Workspace project preload failed: {0}")]
    ProjectPreconditionError(String),

    #[error("Duplicate or already active operation_id '{0}'")]
    DuplicateOperationId(String),

    #[error("Unknown operation_id '{0}'")]
    UnknownOperationId(String),

    #[error(
        "Worker '{worker_id}' concurrency limit reached ({active}/{max_in_flight} operations in flight)"
    )]
    ConcurrencyLimitReached {
        worker_id: String,
        active: usize,
        max_in_flight: usize,
    },

    #[error(
        "Mismatched correlation ID from worker '{worker_id}': expected '{expected}', received '{actual}'"
    )]
    MismatchedCorrelationId {
        worker_id: String,
        expected: String,
        actual: String,
    },

    #[error("Duplicate response received for already-completed correlation ID '{correlation_id}'")]
    DuplicateResponse {
        worker_id: String,
        correlation_id: String,
    },

    #[error("Unexpected message kind '{kind}' received from worker '{worker_id}'")]
    UnexpectedMessageKind { worker_id: String, kind: String },

    #[error("Worker '{worker_id}' restart limit ({max_restarts}) exhausted; worker is Faulted")]
    RestartLimitExhausted {
        worker_id: String,
        max_restarts: u32,
    },

    #[error("Artifact file transport error: {0}")]
    ArtifactTransport(#[from] ArtifactTransportError),
}

// -----------------------------------------------------------------------------
// Operation Execution & Reconciliation Models
// -----------------------------------------------------------------------------

/// Host-side request to execute a validated worker operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerExecutionRequest {
    pub worker_id: String,
    pub operation_id: String,
    pub capability_id: String,
    pub operation_context: OperationContext,
    pub permission_context: PermissionContext,
    pub timeout_ms: u64,
    pub payload: serde_json::Value,
}

/// Host-side outcome of a worker operation execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerExecutionOutcome {
    pub worker_id: String,
    pub operation_id: String,
    pub correlation_id: String,
    pub capability_id: String,
    pub state: OperationState,
    pub data: Option<serde_json::Value>,
    pub error: Option<StructuredWorkerError>,
    pub warnings: Vec<String>,
    pub progress_events: Vec<OperationProgressPayload>,
    pub verification_level: VerificationLevel,
    pub evidence_sha256: Option<String>,
    pub cancellation_acknowledged: bool,
    pub reconciliation_required: bool,
}

/// Recorded ledger entry for every logical operation submitted to the runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationLedgerEntry {
    pub operation_id: String,
    pub worker_id: String,
    pub capability_id: String,
    pub permission_scope: PermissionScope,
    pub last_correlation_id: String,
    pub state: OperationState,
    pub verification_level: VerificationLevel,
    pub evidence_sha256: Option<String>,
    pub may_have_mutated_external_state: bool,
    pub detail: Option<String>,
}

/// Result of querying or reconciling an uncertain operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationReconciliationReport {
    pub worker_id: String,
    pub operation_id: String,
    pub capability_id: String,
    pub resolved: bool,
    pub state: OperationState,
    pub verification_level: VerificationLevel,
    pub evidence_sha256: Option<String>,
    pub detail: String,
}

// -----------------------------------------------------------------------------
// Managed Worker Slot State
// -----------------------------------------------------------------------------

struct ManagedWorkerSlot {
    spec: RegisteredWorkerSpec,
    supervision: ConvergedWorkerSlotState,
    process: Option<ManagedWorkerProcess>,
    negotiated_version: Option<ProtocolVersion>,
    negotiated_descriptor: Option<WorkerDescriptor>,
    negotiated_capabilities: BTreeMap<String, CapabilityContract>,
    negotiated_max_frame_bytes: usize,
    completed_correlation_ids: HashSet<String>,
    last_exit_status: Option<WorkerExitStatus>,
}

impl ManagedWorkerSlot {
    fn new(spec: RegisteredWorkerSpec) -> Self {
        let max_frame_bytes = spec.max_frame_bytes;
        let supervision = ConvergedWorkerSlotState::new(&spec.worker_id, spec.restart_policy);
        Self {
            spec,
            supervision,
            process: None,
            negotiated_version: None,
            negotiated_descriptor: None,
            negotiated_capabilities: BTreeMap::new(),
            negotiated_max_frame_bytes: max_frame_bytes,
            completed_correlation_ids: HashSet::new(),
            last_exit_status: None,
        }
    }

    fn transition_to(&mut self, next: WorkerLifecycleState) -> Result<(), WorkerRuntimeError> {
        let from = self.supervision.lifecycle_state;
        self.supervision.transition_to(next).map_err(|_| {
            WorkerRuntimeError::InvalidStateTransition {
                worker_id: self.spec.worker_id.clone(),
                from,
                to: next,
            }
        })
    }
}

/// Public read-only snapshot of a managed worker's lifecycle and negotiated state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerSlotSnapshot {
    pub worker_id: String,
    pub state: WorkerLifecycleState,
    pub negotiated_version: Option<ProtocolVersion>,
    pub negotiated_capabilities: Vec<String>,
    pub unreconciled_operation_id: Option<String>,
    pub restart_count: u32,
    pub last_backoff_ms: Option<u64>,
    pub last_exit_status: Option<WorkerExitStatus>,
}

// -----------------------------------------------------------------------------
// Host Worker Runtime Supervisor
// -----------------------------------------------------------------------------

/// Host-side worker runtime managing worker lifecycles, handshakes, IPC correlation,
/// permissions, timeouts, cancellations, reconciliations, and crash recovery.
pub struct WorkerRuntime {
    registry: WorkerRegistry,
    workspace_dir: Option<PathBuf>,
    host_supported_features: Vec<String>,
    slots: BTreeMap<String, ManagedWorkerSlot>,
    operation_ledger: BTreeMap<String, OperationLedgerEntry>,
}

impl WorkerRuntime {
    pub fn new(registry: WorkerRegistry, workspace_dir: Option<PathBuf>) -> Self {
        let mut slots = BTreeMap::new();
        for id in registry.list_worker_ids() {
            if let Some(spec) = registry.get(&id) {
                slots.insert(id, ManagedWorkerSlot::new(spec.clone()));
            }
        }
        Self {
            registry,
            workspace_dir,
            host_supported_features: vec![
                "cancel.v1".to_string(),
                "progress.v1".to_string(),
                "reconcile.v1".to_string(),
                FEATURE_ARTIFACT_TRANSPORT_V1.to_string(),
            ],
            slots,
            operation_ledger: BTreeMap::new(),
        }
    }

    pub fn registry(&self) -> &WorkerRegistry {
        &self.registry
    }

    pub fn audit_log(&self) -> &WorkerAuditLog {
        self.registry.audit_log()
    }

    pub fn worker_state(
        &self,
        worker_id: &str,
    ) -> Result<WorkerLifecycleState, WorkerRuntimeError> {
        let slot = self
            .slots
            .get(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;
        Ok(slot.supervision.lifecycle_state)
    }

    pub fn worker_snapshot(
        &self,
        worker_id: &str,
    ) -> Result<WorkerSlotSnapshot, WorkerRuntimeError> {
        let slot = self
            .slots
            .get(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;
        Ok(WorkerSlotSnapshot {
            worker_id: slot.spec.worker_id.clone(),
            state: slot.supervision.lifecycle_state,
            negotiated_version: slot.negotiated_version.clone(),
            negotiated_capabilities: slot.negotiated_capabilities.keys().cloned().collect(),
            unreconciled_operation_id: slot.supervision.unreconciled_operation_id.clone(),
            restart_count: slot.supervision.restart_count,
            last_backoff_ms: slot.supervision.last_backoff_ms,
            last_exit_status: slot.last_exit_status.clone(),
        })
    }

    pub fn operation_ledger_entry(&self, operation_id: &str) -> Option<&OperationLedgerEntry> {
        self.operation_ledger.get(operation_id)
    }

    pub fn operation_ledger(&self) -> &BTreeMap<String, OperationLedgerEntry> {
        &self.operation_ledger
    }

    pub fn operation_ledger_len(&self) -> usize {
        self.operation_ledger.len()
    }

    /// Ensures the named worker is running and `Ready` in this runtime.
    ///
    /// When persisting a `WorkerRuntime` across sequential MCP tool calls (`CORE-002`),
    /// a live `Ready` worker is reused directly; if the child exited unexpectedly while idle,
    /// it transitions to `Crashed`, records the crash audit event, and restarts cleanly while
    /// preserving `operation_ledger` and `WorkerAuditLog`.
    pub async fn ensure_worker_ready(
        &mut self,
        worker_id: &str,
    ) -> Result<WorkerSlotSnapshot, WorkerRuntimeError> {
        if self.worker_state(worker_id)? == WorkerLifecycleState::Ready {
            let mut exited_info: Option<Option<WorkerExitStatus>> = None;
            {
                let slot = self.slots.get_mut(worker_id).unwrap();
                match slot.process.as_mut() {
                    Some(proc) => match proc.try_check_exit() {
                        Ok(None) => {}
                        Ok(Some(exit)) => {
                            slot.last_exit_status = Some(exit.clone());
                            exited_info = Some(Some(exit));
                        }
                        Err(_) => {
                            exited_info = Some(None);
                        }
                    },
                    None => {
                        exited_info = Some(None);
                    }
                }
            }

            if let Some(exit) = exited_info {
                let corr_id = next_correlation_id("corr-idle-exit");
                let exit_code = exit.as_ref().and_then(|e| e.exit_code);
                let detail = format!("Worker exited unexpectedly while idle: {exit:?}");
                {
                    let slot = self.slots.get_mut(worker_id).unwrap();
                    slot.process = None;
                    slot.negotiated_capabilities.clear();
                    slot.negotiated_version = None;
                    slot.negotiated_descriptor = None;
                    slot.supervision.record_crash(
                        None,
                        None,
                        Some(&corr_id),
                        exit_code,
                        detail,
                        Vec::new(),
                        self.registry.audit_log(),
                    );
                }
                return self.start_worker(worker_id).await;
            }

            return self.worker_snapshot(worker_id);
        }

        self.start_worker(worker_id).await
    }

    /// Validates a manual lifecycle state transition on a stopped/faulted worker for state-machine verification.
    pub fn reset_faulted_worker(&mut self, worker_id: &str) -> Result<(), WorkerRuntimeError> {
        let slot = self
            .slots
            .get_mut(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;
        if let Some(op_id) = &slot.supervision.unreconciled_operation_id {
            return Err(WorkerRuntimeError::WorkerReconciliationRequired {
                worker_id: worker_id.to_string(),
                operation_id: op_id.clone(),
            });
        }
        let from = slot.supervision.lifecycle_state;
        slot.supervision
            .reset_faulted(self.registry.audit_log())
            .map_err(|_| WorkerRuntimeError::InvalidStateTransition {
                worker_id: worker_id.to_string(),
                from,
                to: WorkerLifecycleState::Stopped,
            })?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // 5.2 Worker Startup, Handshake & Capability Negotiation
    // -------------------------------------------------------------------------

    /// Spawns a registered worker, performs the versioned protocol handshake,
    /// validates worker identity and capabilities, and transitions the worker to `Ready`.
    pub async fn start_worker(
        &mut self,
        worker_id: &str,
    ) -> Result<WorkerSlotSnapshot, WorkerRuntimeError> {
        let has_slot = self.slots.contains_key(worker_id);
        if !has_slot {
            if let Some(spec) = self.registry.get(worker_id).cloned() {
                self.slots
                    .insert(worker_id.to_string(), ManagedWorkerSlot::new(spec));
            } else {
                return Err(WorkerRegistryError::UnknownWorker(worker_id.to_string()).into());
            }
        }

        {
            let slot = self.slots.get_mut(worker_id).unwrap();
            if let Some(op_id) = &slot.supervision.unreconciled_operation_id {
                return Err(WorkerRuntimeError::WorkerReconciliationRequired {
                    worker_id: worker_id.to_string(),
                    operation_id: op_id.clone(),
                });
            }
            slot.transition_to(WorkerLifecycleState::Starting)?;
        }

        let resolved = match self.registry.resolve_launch_spec(worker_id) {
            Ok(r) => r,
            Err(err) => {
                let slot = self.slots.get_mut(worker_id).unwrap();
                let _ = slot.transition_to(WorkerLifecycleState::Unavailable);
                return Err(err.into());
            }
        };

        let mut proc = match ManagedWorkerProcess::spawn_resolved(
            resolved.clone(),
            self.registry.audit_log().clone(),
        ) {
            Ok(p) => p,
            Err(err) => {
                let slot = self.slots.get_mut(worker_id).unwrap();
                let _ = slot.transition_to(WorkerLifecycleState::Faulted);
                return Err(err.into());
            }
        };

        {
            let slot = self.slots.get_mut(worker_id).unwrap();
            slot.transition_to(WorkerLifecycleState::Handshaking)?;
        }

        let hs_start = Instant::now();
        let hs_corr_id = next_correlation_id("corr-hs");
        let host_range = ProtocolVersionRange::current_host_range();

        let hs_envelope = WorkerMessageEnvelope::new(
            &hs_corr_id,
            None,
            WorkerMessage::HostHandshake(HostHandshakePayload {
                expected_worker_id: worker_id.to_string(),
                host_protocol_range: host_range.clone(),
                supported_features: self.host_supported_features.clone(),
                max_frame_bytes: resolved.max_frame_bytes,
            }),
        );

        if let Err(err) = proc.send_envelope(&hs_envelope).await {
            let exit = proc.force_kill_and_reap().await.ok();
            self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, err.to_string());
            return Err(err.into());
        }

        let startup_timeout = Duration::from_millis(resolved.startup_timeout_ms);
        let recv_res = tokio::time::timeout(startup_timeout, proc.recv_frame()).await;

        let hello_env = match recv_res {
            Err(_elapsed) => {
                let _ = self
                    .send_handshake_rejection(
                        &mut proc,
                        &hs_corr_id,
                        "ERR_HANDSHAKE_TIMEOUT",
                        "Worker startup handshake timed out",
                    )
                    .await;
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(
                    worker_id,
                    &hs_corr_id,
                    hs_start,
                    exit,
                    format!(
                        "Handshake timed out after {} ms",
                        resolved.startup_timeout_ms
                    ),
                );
                return Err(WorkerRuntimeError::HandshakeTimeout {
                    worker_id: worker_id.to_string(),
                    timeout_ms: resolved.startup_timeout_ms,
                });
            }
            Ok(StdoutFrameEvent::Frame(env)) => *env,
            Ok(StdoutFrameEvent::ProtocolError(proto_err)) => {
                let _ = self
                    .send_handshake_rejection(
                        &mut proc,
                        &hs_corr_id,
                        "ERR_HANDSHAKE_PROTOCOL",
                        &proto_err.to_string(),
                    )
                    .await;
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(
                    worker_id,
                    &hs_corr_id,
                    hs_start,
                    exit,
                    proto_err.to_string(),
                );
                return Err(WorkerRuntimeError::Protocol(proto_err));
            }
            Ok(StdoutFrameEvent::Eof) => {
                let exit = proc.force_kill_and_reap().await.ok();
                let slot = self.slots.get_mut(worker_id).unwrap();
                slot.last_exit_status = exit.clone();
                let _ = slot.transition_to(WorkerLifecycleState::Crashed);
                self.record_crash_audit(worker_id, &hs_corr_id, exit);
                return Err(WorkerRuntimeError::HandshakeFailed {
                    worker_id: worker_id.to_string(),
                    reason: "Worker process exited before sending WorkerHello".into(),
                });
            }
            Ok(StdoutFrameEvent::IoError(io_msg)) => {
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, io_msg.clone());
                return Err(WorkerRuntimeError::HandshakeFailed {
                    worker_id: worker_id.to_string(),
                    reason: io_msg,
                });
            }
        };

        if hello_env.correlation_id != hs_corr_id {
            let reason = format!(
                "Handshake correlation_id mismatch: expected '{}', got '{}'",
                hs_corr_id, hello_env.correlation_id
            );
            let _ = self
                .send_handshake_rejection(
                    &mut proc,
                    &hs_corr_id,
                    "ERR_CORRELATION_MISMATCH",
                    &reason,
                )
                .await;
            let exit = proc.force_kill_and_reap().await.ok();
            self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, reason);
            return Err(WorkerRuntimeError::MismatchedCorrelationId {
                worker_id: worker_id.to_string(),
                expected: hs_corr_id,
                actual: hello_env.correlation_id,
            });
        }

        let hello = match hello_env.message {
            WorkerMessage::WorkerHello(h) => h,
            other => {
                let kind = other.kind_name().to_string();
                let _ = self
                    .send_handshake_rejection(
                        &mut proc,
                        &hs_corr_id,
                        "ERR_UNEXPECTED_MESSAGE",
                        &format!("Expected worker_hello, got {kind}"),
                    )
                    .await;
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(
                    worker_id,
                    &hs_corr_id,
                    hs_start,
                    exit,
                    format!("Expected worker_hello, got {kind}"),
                );
                return Err(WorkerRuntimeError::UnexpectedMessageKind {
                    worker_id: worker_id.to_string(),
                    kind,
                });
            }
        };

        // 1. Validate protocol version & required features
        let negotiated_proto = match negotiate_protocol_version(
            &host_range,
            &hello.descriptor.protocol_range,
            &self.host_supported_features,
            &hello.required_features,
        ) {
            Ok(n) => n,
            Err(proto_err) => {
                let _ = self
                    .send_handshake_rejection(
                        &mut proc,
                        &hs_corr_id,
                        "ERR_PROTOCOL_INCOMPATIBLE",
                        &proto_err.to_string(),
                    )
                    .await;
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(
                    worker_id,
                    &hs_corr_id,
                    hs_start,
                    exit,
                    proto_err.to_string(),
                );
                return Err(WorkerRuntimeError::Protocol(proto_err));
            }
        };

        // 2. Validate worker identity, runtime, and target against trusted registry
        if hello.descriptor.worker_id != resolved.spec.worker_id
            || hello.descriptor.runtime != resolved.spec.runtime
            || hello.descriptor.target != resolved.spec.target
        {
            let mismatch_err = ProtocolValidationError::WorkerIdentityMismatch(Box::new(
                WorkerIdentityMismatchDetails {
                    expected_id: resolved.spec.worker_id.clone(),
                    expected_runtime: resolved.spec.runtime,
                    expected_target: resolved.spec.target.clone(),
                    actual_id: hello.descriptor.worker_id.clone(),
                    actual_runtime: hello.descriptor.runtime,
                    actual_target: hello.descriptor.target.clone(),
                },
            ));
            let _ = self
                .send_handshake_rejection(
                    &mut proc,
                    &hs_corr_id,
                    "ERR_IDENTITY_MISMATCH",
                    &mismatch_err.to_string(),
                )
                .await;
            let exit = proc.force_kill_and_reap().await.ok();
            self.fail_handshake(
                worker_id,
                &hs_corr_id,
                hs_start,
                exit,
                mismatch_err.to_string(),
            );
            return Err(WorkerRuntimeError::Protocol(mismatch_err));
        }

        // 3. Validate platform support
        let host_platform = self.registry.host_platform();
        if !hello.descriptor.supports_platform(host_platform) {
            let plat_err = ProtocolValidationError::UnsupportedPlatform {
                worker_id: worker_id.to_string(),
                os: host_platform.os,
                arch: host_platform.arch,
            };
            let _ = self
                .send_handshake_rejection(
                    &mut proc,
                    &hs_corr_id,
                    "ERR_UNSUPPORTED_PLATFORM",
                    &plat_err.to_string(),
                )
                .await;
            let exit = proc.force_kill_and_reap().await.ok();
            self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, plat_err.to_string());
            return Err(WorkerRuntimeError::Protocol(plat_err));
        }

        // 4. Negotiate capabilities against host allowlist
        let effective_caps = match negotiate_capabilities(
            &resolved.spec.allowed_capabilities,
            &hello.descriptor.capabilities,
            host_platform,
        ) {
            Ok(caps) => caps,
            Err(cap_err) => {
                let _ = self
                    .send_handshake_rejection(
                        &mut proc,
                        &hs_corr_id,
                        "ERR_CAPABILITY_NEGOTIATION",
                        &cap_err.to_string(),
                    )
                    .await;
                let exit = proc.force_kill_and_reap().await.ok();
                self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, cap_err.to_string());
                return Err(WorkerRuntimeError::Protocol(cap_err));
            }
        };

        let negotiated_max_frame = resolved
            .max_frame_bytes
            .min(hello.descriptor.startup_requirements.max_frame_bytes);

        let effective_ids: Vec<String> = effective_caps.iter().map(|c| c.id.clone()).collect();

        // 5. Send HostHandshakeResponse
        let ack_corr = next_correlation_id("corr-hs-ack");
        let hs_resp = WorkerMessageEnvelope::new(
            &ack_corr,
            None,
            WorkerMessage::HostHandshakeResponse(HostHandshakeResponsePayload {
                worker_id: worker_id.to_string(),
                negotiated_version: negotiated_proto.selected_version.clone(),
                effective_capabilities: effective_ids.clone(),
                max_frame_bytes: negotiated_max_frame,
            }),
        );

        if let Err(err) = proc.send_envelope(&hs_resp).await {
            let exit = proc.force_kill_and_reap().await.ok();
            self.fail_handshake(worker_id, &hs_corr_id, hs_start, exit, err.to_string());
            return Err(err.into());
        }

        // 6. Transition to Ready
        let slot = self.slots.get_mut(worker_id).unwrap();
        slot.negotiated_version = Some(negotiated_proto.selected_version);
        slot.negotiated_descriptor = Some(hello.descriptor);
        slot.negotiated_capabilities = effective_caps
            .into_iter()
            .map(|c| (c.id.clone(), c))
            .collect();
        slot.negotiated_max_frame_bytes = negotiated_max_frame;
        slot.completed_correlation_ids.insert(hs_corr_id.clone());
        slot.process = Some(proc);
        slot.transition_to(WorkerLifecycleState::Ready)?;

        let mut hs_ok = WorkerAuditEvent::new(WorkerAuditEventKind::HandshakeCompleted, worker_id);
        hs_ok.correlation_id = Some(hs_corr_id);
        hs_ok.duration_ms = Some(hs_start.elapsed().as_millis() as u64);
        hs_ok.verification_level = Some(VerificationLevel::Discovered);
        hs_ok.detail = Some(format!(
            "Negotiated {} capabilities: {:?}",
            effective_ids.len(),
            effective_ids
        ));
        self.registry.audit_log().record(hs_ok);

        let mut cap_ev =
            WorkerAuditEvent::new(WorkerAuditEventKind::CapabilityNegotiated, worker_id);
        cap_ev.detail = Some(format!("effective_capabilities={effective_ids:?}"));
        self.registry.audit_log().record(cap_ev);

        self.worker_snapshot(worker_id)
    }

    async fn send_handshake_rejection(
        &self,
        proc: &mut ManagedWorkerProcess,
        correlation_id: &str,
        reason_code: &str,
        message: &str,
    ) -> Result<(), WorkerProcessError> {
        let rej = WorkerMessageEnvelope::new(
            correlation_id,
            None,
            WorkerMessage::HandshakeRejection(HandshakeRejectionPayload {
                reason_code: reason_code.to_string(),
                message: message.to_string(),
            }),
        );
        proc.send_envelope(&rej).await
    }

    fn fail_handshake(
        &mut self,
        worker_id: &str,
        correlation_id: &str,
        start: Instant,
        exit: Option<WorkerExitStatus>,
        reason: String,
    ) {
        if let Some(slot) = self.slots.get_mut(worker_id) {
            slot.last_exit_status = exit;
            slot.process = None;
            let _ = slot.transition_to(WorkerLifecycleState::Faulted);
        }
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::HandshakeFailed, worker_id);
        ev.correlation_id = Some(correlation_id.to_string());
        ev.duration_ms = Some(start.elapsed().as_millis() as u64);
        ev.error_code = Some("ERR_HANDSHAKE_FAILED".into());
        ev.detail = Some(reason);
        self.registry.audit_log().record(ev);
    }

    fn record_crash_audit(
        &self,
        worker_id: &str,
        correlation_id: &str,
        exit: Option<WorkerExitStatus>,
    ) {
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::WorkerCrash, worker_id);
        ev.correlation_id = Some(correlation_id.to_string());
        ev.exit_code = exit.as_ref().and_then(|e| e.exit_code);
        ev.error_code = Some("ERR_WORKER_CRASHED".into());
        ev.detail = Some(format!("Worker exited unexpectedly: {exit:?}"));
        self.registry.audit_log().record(ev);
    }

    // -------------------------------------------------------------------------
    // Health Inspection & Bounded Restart
    // -------------------------------------------------------------------------

    /// Queries health of a running worker. If the worker has crashed and has no
    /// unreconciled operations, optionally attempts a bounded restart when
    /// `allow_restart_on_crash` is true.
    pub async fn check_worker_health(
        &mut self,
        worker_id: &str,
        allow_restart_on_crash: bool,
    ) -> Result<WorkerHealthStatus, WorkerRuntimeError> {
        let state = self.worker_state(worker_id)?;
        if state == WorkerLifecycleState::Crashed && allow_restart_on_crash {
            self.try_restart_worker(worker_id).await?;
        }

        let current_state = self.worker_state(worker_id)?;
        if current_state != WorkerLifecycleState::Ready {
            return Err(WorkerRuntimeError::WorkerNotReady {
                worker_id: worker_id.to_string(),
                state: current_state,
            });
        }

        let corr_id = next_correlation_id("corr-health");
        let query = WorkerMessageEnvelope::new(
            &corr_id,
            None,
            WorkerMessage::HealthQuery(HealthQueryPayload {
                include_diagnostics: true,
            }),
        );

        let timeout_ms = {
            let slot = self.slots.get_mut(worker_id).unwrap();
            let proc = slot.process.as_mut().unwrap();
            if let Err(err) = proc.send_envelope(&query).await {
                let exit = proc.force_kill_and_reap().await.ok();
                slot.process = None;
                slot.last_exit_status = exit.clone();
                let _ = slot.transition_to(WorkerLifecycleState::Crashed);
                self.record_crash_audit(worker_id, &corr_id, exit);
                if allow_restart_on_crash {
                    self.try_restart_worker(worker_id).await?;
                    return Box::pin(self.check_worker_health(worker_id, false)).await;
                }
                return Err(err.into());
            }
            slot.spec.startup_timeout_ms
        };

        let recv_res = {
            let slot = self.slots.get_mut(worker_id).unwrap();
            let proc = slot.process.as_mut().unwrap();
            tokio::time::timeout(Duration::from_millis(timeout_ms), proc.recv_frame()).await
        };

        match recv_res {
            Ok(StdoutFrameEvent::Frame(env)) => {
                if env.correlation_id != corr_id {
                    return Err(WorkerRuntimeError::MismatchedCorrelationId {
                        worker_id: worker_id.to_string(),
                        expected: corr_id,
                        actual: env.correlation_id,
                    });
                }
                self.slots
                    .get_mut(worker_id)
                    .unwrap()
                    .completed_correlation_ids
                    .insert(corr_id);
                if let WorkerMessage::HealthResponse(resp) = env.message {
                    Ok(resp.health)
                } else {
                    Err(WorkerRuntimeError::UnexpectedMessageKind {
                        worker_id: worker_id.to_string(),
                        kind: env.message.kind_name().to_string(),
                    })
                }
            }
            Ok(StdoutFrameEvent::Eof) => {
                let exit = {
                    let slot = self.slots.get_mut(worker_id).unwrap();
                    let exit = if let Some(mut p) = slot.process.take() {
                        p.force_kill_and_reap().await.ok()
                    } else {
                        None
                    };
                    slot.last_exit_status = exit.clone();
                    let _ = slot.transition_to(WorkerLifecycleState::Crashed);
                    exit
                };
                self.record_crash_audit(worker_id, &corr_id, exit);
                if allow_restart_on_crash {
                    self.try_restart_worker(worker_id).await?;
                    return Box::pin(self.check_worker_health(worker_id, false)).await;
                }
                Err(WorkerRuntimeError::Process(
                    WorkerProcessError::UnexpectedExit {
                        worker_id: worker_id.to_string(),
                        exit_code: None,
                    },
                ))
            }
            Ok(StdoutFrameEvent::ProtocolError(e)) => Err(WorkerRuntimeError::Protocol(e)),
            Ok(StdoutFrameEvent::IoError(msg)) => {
                Err(WorkerRuntimeError::Process(WorkerProcessError::ProcessIo {
                    worker_id: worker_id.to_string(),
                    reason: msg,
                }))
            }
            Err(_) => Err(WorkerRuntimeError::HandshakeTimeout {
                worker_id: worker_id.to_string(),
                timeout_ms,
            }),
        }
    }

    /// Attempts a bounded restart of a `Crashed` worker according to the shared
    /// `ConvergedWorkerSlotState::decide_restart` supervisor and `WorkerRestartPolicy`.
    ///
    /// Never restarts a worker that has an unreconciled operation, and transitions the worker
    /// to `Faulted` if the configured restart limit is exhausted.
    pub async fn try_restart_worker(
        &mut self,
        worker_id: &str,
    ) -> Result<WorkerSlotSnapshot, WorkerRuntimeError> {
        let decision = {
            let slot = self
                .slots
                .get_mut(worker_id)
                .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;

            if let Some(op_id) = &slot.supervision.unreconciled_operation_id {
                return Err(WorkerRuntimeError::WorkerReconciliationRequired {
                    worker_id: worker_id.to_string(),
                    operation_id: op_id.clone(),
                });
            }

            if slot.supervision.lifecycle_state != WorkerLifecycleState::Crashed {
                return Err(WorkerRuntimeError::InvalidStateTransition {
                    worker_id: worker_id.to_string(),
                    from: slot.supervision.lifecycle_state,
                    to: WorkerLifecycleState::Starting,
                });
            }

            slot.supervision.decide_restart(self.registry.audit_log())
        };

        match decision {
            RestartDecision::Schedule { backoff_ms, .. } => {
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                self.start_worker(worker_id).await
            }
            RestartDecision::Exhausted { max_restarts } => {
                Err(WorkerRuntimeError::RestartLimitExhausted {
                    worker_id: worker_id.to_string(),
                    max_restarts,
                })
            }
        }
    }

    // -------------------------------------------------------------------------
    // 5.5 & 5.6 Operation Execution, Timeout, and Cancellation
    // -------------------------------------------------------------------------

    /// Executes a bounded, permission-checked operation on a `Ready` worker.
    pub async fn execute_operation(
        &mut self,
        request: WorkerExecutionRequest,
    ) -> Result<WorkerExecutionOutcome, WorkerRuntimeError> {
        validate_identifier("operation_id", &request.operation_id)?;
        validate_identifier("capability_id", &request.capability_id)?;

        if self.operation_ledger.contains_key(&request.operation_id) {
            return Err(WorkerRuntimeError::DuplicateOperationId(
                request.operation_id,
            ));
        }

        if request.timeout_ms == 0 || request.timeout_ms > MAX_OPERATION_TIMEOUT_MS {
            return Err(WorkerRuntimeError::Protocol(
                ProtocolValidationError::InvalidOperationRequest(format!(
                    "timeout_ms ({}) must be in 1..={MAX_OPERATION_TIMEOUT_MS}",
                    request.timeout_ms
                )),
            ));
        }

        // Verify worker state and capability contract
        let (capability, cancellation_grace_ms, max_frame_bytes, negotiated_minor) = {
            let slot = self
                .slots
                .get_mut(&request.worker_id)
                .ok_or_else(|| WorkerRegistryError::UnknownWorker(request.worker_id.clone()))?;

            if let Some(unrec_id) = &slot.supervision.unreconciled_operation_id {
                return Err(WorkerRuntimeError::WorkerReconciliationRequired {
                    worker_id: request.worker_id.clone(),
                    operation_id: unrec_id.clone(),
                });
            }

            if slot.supervision.lifecycle_state == WorkerLifecycleState::Busy {
                return Err(WorkerRuntimeError::ConcurrencyLimitReached {
                    worker_id: request.worker_id.clone(),
                    active: 1,
                    max_in_flight: slot.spec.concurrency_policy.max_in_flight(),
                });
            }

            if slot.supervision.lifecycle_state != WorkerLifecycleState::Ready {
                return Err(WorkerRuntimeError::WorkerNotReady {
                    worker_id: request.worker_id.clone(),
                    state: slot.supervision.lifecycle_state,
                });
            }

            let Some(cap) = slot
                .negotiated_capabilities
                .get(&request.capability_id)
                .cloned()
            else {
                return Err(WorkerRuntimeError::CapabilityNotNegotiated {
                    worker_id: request.worker_id.clone(),
                    capability_id: request.capability_id.clone(),
                });
            };

            (
                cap,
                slot.spec.cancellation_grace_timeout_ms,
                slot.negotiated_max_frame_bytes,
                slot.negotiated_version
                    .as_ref()
                    .map(|v| v.minor)
                    .unwrap_or(0),
            )
        };

        // Enforce host permission authority
        if !permission_scope_satisfies(
            request.permission_context.granted_scope,
            capability.required_permission,
        ) {
            let mut ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::OperationFailed, &request.worker_id);
            ev.operation_id = Some(request.operation_id);
            ev.capability_id = Some(request.capability_id.clone());
            ev.permission_scope = Some(request.permission_context.granted_scope);
            ev.error_code = Some("ERR_PERMISSION_DENIED".into());
            self.registry.audit_log().record(ev);

            return Err(WorkerRuntimeError::PermissionDenied {
                capability_id: request.capability_id,
                required: capability.required_permission,
                granted: request.permission_context.granted_scope,
            });
        }

        // Enforce mandatory human approval
        if capability.requires_approval && !request.permission_context.approved {
            let mut ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::OperationFailed, &request.worker_id);
            ev.operation_id = Some(request.operation_id);
            ev.capability_id = Some(request.capability_id.clone());
            ev.permission_scope = Some(request.permission_context.granted_scope);
            ev.error_code = Some("ERR_APPROVAL_REQUIRED".into());
            self.registry.audit_log().record(ev);

            return Err(WorkerRuntimeError::ApprovalRequired {
                capability_id: request.capability_id,
            });
        }

        // Enforce project/revision preconditions when specified
        if request.operation_context.expected_revision.is_some()
            || request.operation_context.project_id.is_some()
        {
            self.verify_project_preconditions(&request.operation_context)?;
        }

        let corr_id = next_correlation_id("corr-op");
        let payload_bytes = serde_json::to_vec(&request.payload)
            .map_err(|e| ProtocolValidationError::MalformedJson(e.to_string()))?;
        let staging_cfg = ArtifactStagingConfig::default();
        let offload_threshold = staging_cfg
            .inline_offload_threshold_bytes
            .min(max_frame_bytes / 2);

        let mut transport_session = if negotiated_minor >= 1 {
            let staging_root = self
                .workspace_dir
                .as_deref()
                .map(|d| d.join(".cemp-staging"))
                .unwrap_or_else(|| std::env::temp_dir().join("cemp-worker-staging"));
            Some(ArtifactTransportSession::create(
                &staging_root,
                &request.operation_id,
                staging_cfg,
            )?)
        } else {
            None
        };

        let (inline_payload, artifact_root_str, input_artifacts, output_slots) =
            if let Some(session) = transport_session.as_mut() {
                let slot = session.authorize_output_slot(
                    "response_payload",
                    "response.json",
                    "application/json",
                    None,
                )?;
                let in_refs = if payload_bytes.len() > offload_threshold {
                    vec![session.stage_input_bytes(
                        "request_payload",
                        "request.json",
                        "application/json",
                        &payload_bytes,
                    )?]
                } else {
                    Vec::new()
                };
                let inline = if in_refs.is_empty() {
                    request.payload.clone()
                } else {
                    serde_json::json!({})
                };
                (
                    inline,
                    Some(session.artifact_root().to_string_lossy().into_owned()),
                    in_refs,
                    vec![slot],
                )
            } else {
                (request.payload.clone(), None, Vec::new(), Vec::new())
            };

        let op_envelope = WorkerMessageEnvelope::new(
            &corr_id,
            Some(request.operation_id.clone()),
            WorkerMessage::OperationRequest(VersionedOperationRequest {
                capability_id: request.capability_id.clone(),
                operation_context: request.operation_context.clone(),
                permission_context: request.permission_context.clone(),
                deadline: OperationDeadline {
                    timeout_ms: request.timeout_ms,
                    cancellation_grace_ms,
                },
                payload: inline_payload,
                artifact_root: artifact_root_str,
                input_artifacts,
                output_slots,
            }),
        );

        // Validate frame size and schema before mutating worker state
        let _ = op_envelope.to_jsonl_frame(max_frame_bytes)?;

        // Record Accepted & Started in ledger and audit log
        let may_mutate = capability.timeout_produces_uncertainty();
        self.operation_ledger.insert(
            request.operation_id.clone(),
            OperationLedgerEntry {
                operation_id: request.operation_id.clone(),
                worker_id: request.worker_id.clone(),
                capability_id: request.capability_id.clone(),
                permission_scope: capability.required_permission,
                last_correlation_id: corr_id.clone(),
                state: OperationState::Accepted,
                verification_level: VerificationLevel::Called,
                evidence_sha256: None,
                may_have_mutated_external_state: may_mutate,
                detail: None,
            },
        );

        let mut accepted_ev =
            WorkerAuditEvent::new(WorkerAuditEventKind::OperationAccepted, &request.worker_id);
        accepted_ev.operation_id = Some(request.operation_id.clone());
        accepted_ev.correlation_id = Some(corr_id.clone());
        accepted_ev.capability_id = Some(request.capability_id.clone());
        accepted_ev.permission_scope = Some(capability.required_permission);
        accepted_ev.outcome_state = Some(format!("{:?}", OperationState::Accepted));
        self.registry.audit_log().record(accepted_ev);

        let op_start = Instant::now();
        {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            slot.transition_to(WorkerLifecycleState::Busy)?;
            let proc = slot.process.as_mut().unwrap();
            if let Err(send_err) = proc.send_envelope(&op_envelope).await {
                let exit = proc.force_kill_and_reap().await.ok();
                slot.process = None;
                slot.last_exit_status = exit.clone();
                slot.supervision.record_crash(
                    None,
                    None,
                    Some(&corr_id),
                    exit.as_ref().and_then(|e| e.exit_code),
                    format!("Failed to write request to stdin: {send_err}"),
                    Vec::new(),
                    self.registry.audit_log(),
                );
                // Because send_envelope failed before flushing request, external state is untouched
                if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
                    entry.state = OperationState::Failed;
                    entry.detail = Some(format!("Failed to write request to stdin: {send_err}"));
                }
                return Err(send_err.into());
            }
        }

        if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
            entry.state = OperationState::Running;
        }
        let mut started_ev =
            WorkerAuditEvent::new(WorkerAuditEventKind::OperationStarted, &request.worker_id);
        started_ev.operation_id = Some(request.operation_id.clone());
        started_ev.correlation_id = Some(corr_id.clone());
        started_ev.capability_id = Some(request.capability_id.clone());
        started_ev.permission_scope = Some(capability.required_permission);
        started_ev.outcome_state = Some(format!("{:?}", OperationState::Running));
        self.registry.audit_log().record(started_ev);

        // Wait for OperationResponse (or progress events) within timeout_ms
        let mut progress_events = Vec::new();
        let deadline_instant = op_start + Duration::from_millis(request.timeout_ms);

        loop {
            let remaining = deadline_instant.saturating_duration_since(Instant::now());
            let frame_res = {
                let slot = self.slots.get_mut(&request.worker_id).unwrap();
                let proc = slot.process.as_mut().unwrap();
                tokio::time::timeout(remaining, proc.recv_frame()).await
            };

            match frame_res {
                Ok(StdoutFrameEvent::Frame(env)) => {
                    // Check duplicate correlation_id first
                    {
                        let slot = self.slots.get(&request.worker_id).unwrap();
                        if slot.completed_correlation_ids.contains(&env.correlation_id) {
                            return self
                                .abort_on_protocol_violation(
                                    &request.worker_id,
                                    &request.operation_id,
                                    &corr_id,
                                    &capability,
                                    WorkerRuntimeError::DuplicateResponse {
                                        worker_id: request.worker_id.clone(),
                                        correlation_id: env.correlation_id,
                                    },
                                )
                                .await;
                        }
                    }

                    if env.correlation_id != corr_id
                        || env.operation_id.as_deref() != Some(request.operation_id.as_str())
                    {
                        let actual_corr = env.correlation_id.clone();
                        let err = WorkerRuntimeError::MismatchedCorrelationId {
                            worker_id: request.worker_id.clone(),
                            expected: corr_id.clone(),
                            actual: actual_corr,
                        };
                        return self
                            .abort_on_protocol_violation(
                                &request.worker_id,
                                &request.operation_id,
                                &corr_id,
                                &capability,
                                err,
                            )
                            .await;
                    }

                    match env.message {
                        WorkerMessage::OperationProgress(prog) => {
                            progress_events.push(prog);
                            continue;
                        }
                        WorkerMessage::OperationResponse(resp) => {
                            // Check if the worker immediately queued a duplicate response on stdout
                            let dup_check = {
                                let slot = self.slots.get_mut(&request.worker_id).unwrap();
                                slot.completed_correlation_ids.insert(corr_id.clone());
                                let proc = slot.process.as_mut().unwrap();
                                tokio::time::timeout(Duration::from_millis(5), proc.recv_frame())
                                    .await
                            };
                            if let Ok(StdoutFrameEvent::Frame(extra_env)) = dup_check {
                                if extra_env.correlation_id == corr_id {
                                    let err = WorkerRuntimeError::DuplicateResponse {
                                        worker_id: request.worker_id.clone(),
                                        correlation_id: corr_id.clone(),
                                    };
                                    return self
                                        .abort_on_protocol_violation(
                                            &request.worker_id,
                                            &request.operation_id,
                                            &corr_id,
                                            &capability,
                                            err,
                                        )
                                        .await;
                                }
                            }

                            let mut resolved_data = resp.data;
                            if !resp.output_artifacts.is_empty() {
                                if negotiated_minor < 1 {
                                    return self
                                        .abort_on_protocol_violation(
                                            &request.worker_id,
                                            &request.operation_id,
                                            &corr_id,
                                            &capability,
                                            WorkerRuntimeError::Protocol(
                                                ProtocolValidationError::InvalidOperationResponse(
                                                    "v1.0 worker emitted output_artifacts".into(),
                                                ),
                                            ),
                                        )
                                        .await;
                                }
                                let verified_bytes = match transport_session
                                    .as_ref()
                                    .ok_or_else(|| {
                                        ProtocolValidationError::InvalidOperationResponse(
                                            "output_artifacts received without active staging session"
                                                .into(),
                                        )
                                    })
                                    .map_err(WorkerRuntimeError::Protocol)
                                    .and_then(|sess| {
                                        sess.read_verified_output_bytes(&resp.output_artifacts[0])
                                            .map_err(WorkerRuntimeError::ArtifactTransport)
                                    }) {
                                    Ok(bytes) => bytes,
                                    Err(err) => {
                                        return self
                                            .abort_on_protocol_violation(
                                                &request.worker_id,
                                                &request.operation_id,
                                                &corr_id,
                                                &capability,
                                                err,
                                            )
                                            .await;
                                    }
                                };
                                match serde_json::from_slice::<serde_json::Value>(&verified_bytes) {
                                    Ok(v) => resolved_data = Some(v),
                                    Err(e) => {
                                        return self
                                            .abort_on_protocol_violation(
                                                &request.worker_id,
                                                &request.operation_id,
                                                &corr_id,
                                                &capability,
                                                WorkerRuntimeError::Protocol(
                                                    ProtocolValidationError::MalformedJson(
                                                        e.to_string(),
                                                    ),
                                                ),
                                            )
                                            .await;
                                    }
                                }
                            }
                            if let Some(session) = transport_session.take() {
                                let _ = session.cleanup();
                            }

                            let slot = self.slots.get_mut(&request.worker_id).unwrap();
                            let re_req = resp.state.requires_reconciliation();
                            if re_req {
                                slot.supervision.unreconciled_operation_id =
                                    Some(request.operation_id.clone());
                                slot.transition_to(WorkerLifecycleState::ReconciliationRequired)?;
                            } else {
                                slot.supervision.operations_executed += 1;
                                slot.transition_to(WorkerLifecycleState::Ready)?;
                            }

                            if let Some(entry) =
                                self.operation_ledger.get_mut(&request.operation_id)
                            {
                                entry.state = resp.state;
                                entry.verification_level = resp.verification_level;
                                entry.evidence_sha256 = resp.evidence_sha256.clone();
                            }

                            let audit_kind = match resp.state {
                                OperationState::Succeeded => {
                                    WorkerAuditEventKind::OperationCompleted
                                }
                                OperationState::Failed => WorkerAuditEventKind::OperationFailed,
                                _ if re_req => WorkerAuditEventKind::OperationUncertain,
                                _ => WorkerAuditEventKind::OperationCompleted,
                            };
                            let mut done_ev = WorkerAuditEvent::new(audit_kind, &request.worker_id);
                            done_ev.operation_id = Some(request.operation_id.clone());
                            done_ev.correlation_id = Some(corr_id.clone());
                            done_ev.capability_id = Some(request.capability_id.clone());
                            done_ev.permission_scope = Some(capability.required_permission);
                            done_ev.duration_ms = Some(op_start.elapsed().as_millis() as u64);
                            done_ev.outcome_state = Some(format!("{:?}", resp.state));
                            done_ev.error_code = resp.error.as_ref().map(|e| e.code.clone());
                            done_ev.verification_level = Some(resp.verification_level);
                            done_ev.evidence_sha256 = resp.evidence_sha256.clone();
                            self.registry.audit_log().record(done_ev);

                            return Ok(WorkerExecutionOutcome {
                                worker_id: request.worker_id,
                                operation_id: request.operation_id,
                                correlation_id: corr_id,
                                capability_id: request.capability_id,
                                state: resp.state,
                                data: resolved_data,
                                error: resp.error,
                                warnings: resp.warnings,
                                progress_events,
                                verification_level: resp.verification_level,
                                evidence_sha256: resp.evidence_sha256,
                                cancellation_acknowledged: false,
                                reconciliation_required: re_req,
                            });
                        }
                        other => {
                            let kind = other.kind_name().to_string();
                            return self
                                .abort_on_protocol_violation(
                                    &request.worker_id,
                                    &request.operation_id,
                                    &corr_id,
                                    &capability,
                                    WorkerRuntimeError::UnexpectedMessageKind {
                                        worker_id: request.worker_id.clone(),
                                        kind,
                                    },
                                )
                                .await;
                        }
                    }
                }
                Ok(StdoutFrameEvent::ProtocolError(proto_err)) => {
                    return self
                        .abort_on_protocol_violation(
                            &request.worker_id,
                            &request.operation_id,
                            &corr_id,
                            &capability,
                            WorkerRuntimeError::Protocol(proto_err),
                        )
                        .await;
                }
                Ok(StdoutFrameEvent::Eof) | Ok(StdoutFrameEvent::IoError(_)) => {
                    return Ok(self
                        .handle_mid_operation_crash(
                            &request,
                            &corr_id,
                            &capability,
                            progress_events,
                            op_start,
                        )
                        .await);
                }
                Err(_timeout) => {
                    return Ok(self
                        .handle_operation_timeout(
                            &request,
                            &corr_id,
                            &capability,
                            cancellation_grace_ms,
                            progress_events,
                            op_start,
                        )
                        .await);
                }
            }
        }
    }

    async fn abort_on_protocol_violation(
        &mut self,
        worker_id: &str,
        operation_id: &str,
        correlation_id: &str,
        capability: &CapabilityContract,
        err: WorkerRuntimeError,
    ) -> Result<WorkerExecutionOutcome, WorkerRuntimeError> {
        let exit = {
            let slot = self.slots.get_mut(worker_id).unwrap();
            let exit = if let Some(mut p) = slot.process.take() {
                p.force_kill_and_reap().await.ok()
            } else {
                None
            };
            slot.last_exit_status = exit.clone();
            if capability.timeout_produces_uncertainty() {
                slot.supervision.unreconciled_operation_id = Some(operation_id.to_string());
                let _ = slot.transition_to(WorkerLifecycleState::ReconciliationRequired);
            } else {
                let _ = slot.transition_to(WorkerLifecycleState::Faulted);
            }
            exit
        };

        let outcome_state = OperationState::on_timeout_or_disconnect(capability);
        if let Some(entry) = self.operation_ledger.get_mut(operation_id) {
            entry.state = outcome_state;
            entry.detail = Some(format!(
                "Protocol violation ({err}); worker terminated ({exit:?})"
            ));
        }

        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::OperationFailed, worker_id);
        ev.operation_id = Some(operation_id.to_string());
        ev.correlation_id = Some(correlation_id.to_string());
        ev.capability_id = Some(capability.id.clone());
        ev.outcome_state = Some(format!("{outcome_state:?}"));
        ev.error_code = Some("ERR_PROTOCOL_VIOLATION".into());
        ev.detail = Some(err.to_string());
        self.registry.audit_log().record(ev);

        Err(err)
    }

    async fn handle_mid_operation_crash(
        &mut self,
        request: &WorkerExecutionRequest,
        corr_id: &str,
        capability: &CapabilityContract,
        progress_events: Vec<OperationProgressPayload>,
        op_start: Instant,
    ) -> WorkerExecutionOutcome {
        let exit = {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            let exit = if let Some(mut p) = slot.process.take() {
                p.force_kill_and_reap().await.ok()
            } else {
                None
            };
            slot.last_exit_status = exit.clone();
            exit
        };

        let final_state = {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            slot.supervision.record_crash(
                Some(&request.operation_id),
                Some(capability),
                Some(corr_id),
                exit.as_ref().and_then(|e| e.exit_code),
                format!("Worker crashed during operation execution: {exit:?}"),
                Vec::new(),
                self.registry.audit_log(),
            )
        };
        let uncertain = final_state == OperationState::Uncertain;

        if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
            entry.state = final_state;
            entry.detail = Some(format!(
                "Worker crashed during operation execution: {exit:?}"
            ));
        }

        if !uncertain {
            let mut ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::OperationFailed, &request.worker_id);
            ev.operation_id = Some(request.operation_id.clone());
            ev.correlation_id = Some(corr_id.to_string());
            ev.capability_id = Some(request.capability_id.clone());
            ev.permission_scope = Some(capability.required_permission);
            ev.duration_ms = Some(op_start.elapsed().as_millis() as u64);
            ev.outcome_state = Some(format!("{final_state:?}"));
            ev.error_code = Some("ERR_WORKER_CRASHED_DURING_OP".into());
            ev.verification_level = Some(VerificationLevel::Called);
            self.registry.audit_log().record(ev);
        }

        WorkerExecutionOutcome {
            worker_id: request.worker_id.clone(),
            operation_id: request.operation_id.clone(),
            correlation_id: corr_id.to_string(),
            capability_id: request.capability_id.clone(),
            state: final_state,
            data: None,
            error: Some(StructuredWorkerError::new(
                "ERR_WORKER_CRASHED_DURING_OP",
                format!(
                    "Worker exited unexpectedly during operation (exit={:?}); state is {:?}",
                    exit.and_then(|e| e.exit_code),
                    final_state
                ),
            )),
            warnings: if uncertain {
                vec![
                    "External state is uncertain after worker crash; do not retry without reconciliation."
                        .into(),
                ]
            } else {
                Vec::new()
            },
            progress_events,
            verification_level: VerificationLevel::Called,
            evidence_sha256: None,
            cancellation_acknowledged: false,
            reconciliation_required: uncertain,
        }
    }

    async fn handle_operation_timeout(
        &mut self,
        request: &WorkerExecutionRequest,
        corr_id: &str,
        capability: &CapabilityContract,
        cancellation_grace_ms: u64,
        progress_events: Vec<OperationProgressPayload>,
        _op_start: Instant,
    ) -> WorkerExecutionOutcome {
        {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            let _ = slot.supervision.record_operation_timeout(
                &request.operation_id,
                capability,
                self.registry.audit_log(),
            );
        }

        if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
            entry.state = OperationState::CancellationRequested;
        }

        let cancel_corr = next_correlation_id("corr-cancel");
        let cancel_env = WorkerMessageEnvelope::new(
            &cancel_corr,
            Some(request.operation_id.clone()),
            WorkerMessage::CancellationRequest(CancellationRequestPayload {
                reason: format!("Operation timed out after {} ms", request.timeout_ms),
            }),
        );

        let mut cancel_req_ev = WorkerAuditEvent::new(
            WorkerAuditEventKind::CancellationRequested,
            &request.worker_id,
        );
        cancel_req_ev.operation_id = Some(request.operation_id.clone());
        cancel_req_ev.correlation_id = Some(cancel_corr.clone());
        cancel_req_ev.capability_id = Some(request.capability_id.clone());
        self.registry.audit_log().record(cancel_req_ev);

        let send_ok = {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            if let Some(proc) = slot.process.as_mut() {
                proc.send_envelope(&cancel_env).await.is_ok()
            } else {
                false
            }
        };

        if send_ok {
            let grace = Duration::from_millis(cancellation_grace_ms);
            let ack_res = {
                let slot = self.slots.get_mut(&request.worker_id).unwrap();
                let proc = slot.process.as_mut().unwrap();
                tokio::time::timeout(grace, proc.recv_frame()).await
            };

            if let Ok(StdoutFrameEvent::Frame(env)) = ack_res {
                if env.correlation_id == cancel_corr
                    && env.operation_id.as_deref() == Some(request.operation_id.as_str())
                {
                    if let WorkerMessage::CancellationAck(ack) = env.message {
                        let mut ack_ev = WorkerAuditEvent::new(
                            WorkerAuditEventKind::CancellationAcknowledged,
                            &request.worker_id,
                        );
                        ack_ev.operation_id = Some(request.operation_id.clone());
                        ack_ev.correlation_id = Some(cancel_corr.clone());
                        ack_ev.capability_id = Some(request.capability_id.clone());
                        ack_ev.outcome_state = Some(format!("{:?}", ack.state));
                        ack_ev.detail = ack.detail.clone();
                        self.registry.audit_log().record(ack_ev);

                        let uncertain = ack.external_side_effects_possible
                            || ack.state.requires_reconciliation()
                            || (capability.timeout_produces_uncertainty()
                                && ack.state != OperationState::Cancelled);

                        let final_state = {
                            let slot = self.slots.get_mut(&request.worker_id).unwrap();
                            slot.completed_correlation_ids.insert(cancel_corr.clone());
                            slot.supervision.record_cancellation_outcome(
                                &request.operation_id,
                                &cancel_corr,
                                capability,
                                true,
                                uncertain,
                                ack.detail.clone(),
                                self.registry.audit_log(),
                            )
                        };

                        if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
                            entry.state = final_state;
                            entry.detail = ack.detail.clone();
                        }

                        return WorkerExecutionOutcome {
                            worker_id: request.worker_id.clone(),
                            operation_id: request.operation_id.clone(),
                            correlation_id: corr_id.to_string(),
                            capability_id: request.capability_id.clone(),
                            state: final_state,
                            data: None,
                            error: Some(StructuredWorkerError::new(
                                if uncertain {
                                    "ERR_TIMEOUT_UNCERTAIN"
                                } else {
                                    "ERR_OPERATION_CANCELLED_ON_TIMEOUT"
                                },
                                ack.detail.unwrap_or_else(|| {
                                    "Operation timed out and cancellation was processed".into()
                                }),
                            )),
                            warnings: if uncertain {
                                vec![
                                    "Operation timed out with possible external side effects; reconciliation required."
                                        .into(),
                                ]
                            } else {
                                Vec::new()
                            },
                            progress_events,
                            verification_level: VerificationLevel::Called,
                            evidence_sha256: None,
                            cancellation_acknowledged: true,
                            reconciliation_required: uncertain,
                        };
                    }
                }
            }
        }

        // Cancellation was not acknowledged within grace period: force kill & reap
        let uncertain = capability.timeout_produces_uncertainty();
        let exit = {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            let exit = if let Some(mut p) = slot.process.take() {
                p.force_kill_and_reap().await.ok()
            } else {
                None
            };
            slot.last_exit_status = exit.clone();
            exit
        };

        let final_state = {
            let slot = self.slots.get_mut(&request.worker_id).unwrap();
            slot.supervision.record_cancellation_outcome(
                &request.operation_id,
                corr_id,
                capability,
                false,
                uncertain,
                Some(format!(
                    "Timed out without cancellation ack; worker terminated ({exit:?})"
                )),
                self.registry.audit_log(),
            )
        };

        if let Some(entry) = self.operation_ledger.get_mut(&request.operation_id) {
            entry.state = final_state;
            entry.detail = Some(format!(
                "Timed out without cancellation ack; worker terminated ({exit:?})"
            ));
        }

        WorkerExecutionOutcome {
            worker_id: request.worker_id.clone(),
            operation_id: request.operation_id.clone(),
            correlation_id: corr_id.to_string(),
            capability_id: request.capability_id.clone(),
            state: final_state,
            data: None,
            error: Some(StructuredWorkerError::new(
                if uncertain {
                    "ERR_TIMEOUT_UNCERTAIN"
                } else {
                    "ERR_OPERATION_TIMED_OUT"
                },
                "Worker did not acknowledge cancellation within grace period and was terminated",
            )),
            warnings: if uncertain {
                vec![
                    "Do not retry destructive or mutating operation without state reconciliation."
                        .into(),
                ]
            } else {
                Vec::new()
            },
            progress_events,
            verification_level: VerificationLevel::Called,
            evidence_sha256: None,
            cancellation_acknowledged: false,
            reconciliation_required: uncertain,
        }
    }

    fn verify_project_preconditions(
        &self,
        ctx: &OperationContext,
    ) -> Result<(), WorkerRuntimeError> {
        let Some(workspace) = &self.workspace_dir else {
            return Err(WorkerRuntimeError::ProjectPreconditionError(
                "No workspace directory configured on WorkerRuntime for project precondition check"
                    .into(),
            ));
        };
        let project_path = workspace.join("cemp_project.json");
        let project = Project::load_from_file(&project_path)
            .map_err(|e| WorkerRuntimeError::ProjectPreconditionError(e.to_string()))?;

        if let Some(expected_id) = &ctx.project_id {
            if &project.id != expected_id {
                return Err(WorkerRuntimeError::ProjectIdMismatch {
                    expected: expected_id.clone(),
                    actual: project.id,
                });
            }
        }
        if let Some(expected_rev) = ctx.expected_revision {
            if project.revision != expected_rev {
                return Err(WorkerRuntimeError::RevisionMismatch {
                    expected: expected_rev,
                    actual: project.revision,
                });
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // 5.7 Operation Status Reconciliation
    // -------------------------------------------------------------------------

    /// Queries a running worker to reconcile the outcome of an operation by `operation_id`.
    ///
    /// - Never infers that a mutation did not occur merely because the worker process exited.
    /// - Requires valid evidence digest when a mutation claims `OperationState::Succeeded`.
    /// - Never automatically replays uncertain operations.
    pub async fn reconcile_operation(
        &mut self,
        worker_id: &str,
        operation_id: &str,
    ) -> Result<OperationReconciliationReport, WorkerRuntimeError> {
        let ledger_entry = self
            .operation_ledger
            .get(operation_id)
            .cloned()
            .ok_or_else(|| WorkerRuntimeError::UnknownOperationId(operation_id.to_string()))?;

        if ledger_entry.worker_id != worker_id {
            return Err(WorkerRuntimeError::UnknownOperationId(format!(
                "operation '{operation_id}' does not belong to worker '{worker_id}'"
            )));
        }

        // If the worker process is no longer running, we cannot query it via IPC;
        // preserve uncertainty rather than falsely reporting failure!
        let has_live_process = self
            .slots
            .get(worker_id)
            .is_some_and(|s| s.process.is_some());

        if !has_live_process {
            let report = OperationReconciliationReport {
                worker_id: worker_id.to_string(),
                operation_id: operation_id.to_string(),
                capability_id: ledger_entry.capability_id.clone(),
                resolved: ledger_entry.state.is_terminal_known(),
                state: ledger_entry.state,
                verification_level: ledger_entry.verification_level,
                evidence_sha256: ledger_entry.evidence_sha256.clone(),
                detail: "Worker process is not running; uncertain external state preserved".into(),
            };
            self.record_reconciliation_audit(&report);
            return Ok(report);
        }

        let corr_id = next_correlation_id("corr-reconcile");
        let query_env = WorkerMessageEnvelope::new(
            &corr_id,
            Some(operation_id.to_string()),
            WorkerMessage::OperationStatusQuery(OperationStatusQueryPayload {
                capability_id: ledger_entry.capability_id.clone(),
            }),
        );

        let timeout_ms = {
            let slot = self.slots.get_mut(worker_id).unwrap();
            let proc = slot.process.as_mut().unwrap();
            if proc.send_envelope(&query_env).await.is_err() {
                let _ = proc.force_kill_and_reap().await;
                slot.process = None;
                let report = OperationReconciliationReport {
                    worker_id: worker_id.to_string(),
                    operation_id: operation_id.to_string(),
                    capability_id: ledger_entry.capability_id,
                    resolved: false,
                    state: OperationState::Uncertain,
                    verification_level: VerificationLevel::Called,
                    evidence_sha256: None,
                    detail:
                        "Worker disconnected during reconciliation query; uncertainty preserved"
                            .into(),
                };
                self.record_reconciliation_audit(&report);
                return Ok(report);
            }
            slot.spec.startup_timeout_ms
        };

        let recv_res = {
            let slot = self.slots.get_mut(worker_id).unwrap();
            let proc = slot.process.as_mut().unwrap();
            tokio::time::timeout(Duration::from_millis(timeout_ms), proc.recv_frame()).await
        };

        let Ok(StdoutFrameEvent::Frame(env)) = recv_res else {
            let report = OperationReconciliationReport {
                worker_id: worker_id.to_string(),
                operation_id: operation_id.to_string(),
                capability_id: ledger_entry.capability_id,
                resolved: false,
                state: OperationState::Uncertain,
                verification_level: VerificationLevel::Called,
                evidence_sha256: None,
                detail: "Reconciliation query timed out or failed; uncertainty preserved".into(),
            };
            self.record_reconciliation_audit(&report);
            return Ok(report);
        };

        if env.correlation_id != corr_id || env.operation_id.as_deref() != Some(operation_id) {
            return Err(WorkerRuntimeError::MismatchedCorrelationId {
                worker_id: worker_id.to_string(),
                expected: corr_id,
                actual: env.correlation_id,
            });
        }

        let WorkerMessage::OperationStatusResponse(status_resp) = env.message else {
            return Err(WorkerRuntimeError::UnexpectedMessageKind {
                worker_id: worker_id.to_string(),
                kind: env.message.kind_name().to_string(),
            });
        };

        // Evaluate whether the worker supplied sufficient evidence for a verified terminal state
        let requires_digest = matches!(
            ledger_entry.permission_scope,
            PermissionScope::MutationApply
                | PermissionScope::Destructive
                | PermissionScope::DeliverableExport
        );
        let has_valid_digest = status_resp
            .evidence_sha256
            .as_ref()
            .is_some_and(|d| d.len() == 64 && d.chars().all(|c| c.is_ascii_hexdigit()));

        let (resolved, effective_state) = match status_resp.state {
            OperationState::Succeeded => {
                if requires_digest && !has_valid_digest {
                    (false, OperationState::Uncertain)
                } else {
                    (true, OperationState::Succeeded)
                }
            }
            OperationState::Failed | OperationState::Cancelled => (true, status_resp.state),
            _ => (false, OperationState::Uncertain),
        };

        if let Some(entry) = self.operation_ledger.get_mut(operation_id) {
            entry.state = effective_state;
            entry.verification_level = status_resp.verification_level;
            entry.evidence_sha256 = status_resp.evidence_sha256.clone();
            entry.detail = status_resp.detail.clone();
        }

        let detail_text = status_resp.detail.unwrap_or_else(|| {
            if resolved {
                "Operation state reconciled".into()
            } else {
                "Insufficient evidence to resolve operation state; uncertainty preserved".into()
            }
        });

        let slot = self.slots.get_mut(worker_id).unwrap();
        let process_alive = slot.process.is_some();
        slot.supervision.resolve_reconciliation(
            operation_id,
            effective_state,
            Some(status_resp.verification_level),
            status_resp.evidence_sha256.clone(),
            process_alive,
            WorkerLifecycleState::Crashed,
            resolved,
            Some(format!("resolved={resolved}, detail={detail_text}")),
            self.registry.audit_log(),
        );

        let report = OperationReconciliationReport {
            worker_id: worker_id.to_string(),
            operation_id: operation_id.to_string(),
            capability_id: ledger_entry.capability_id,
            resolved,
            state: effective_state,
            verification_level: status_resp.verification_level,
            evidence_sha256: status_resp.evidence_sha256,
            detail: detail_text,
        };
        Ok(report)
    }

    /// Explicitly records an independent host/operator reconciliation decision for an uncertain
    /// operation (e.g., after inspecting disk artifacts or external model state following a crash).
    pub fn acknowledge_external_reconciliation(
        &mut self,
        worker_id: &str,
        operation_id: &str,
        verified_state: OperationState,
        evidence_sha256: Option<String>,
        detail: impl Into<String>,
    ) -> Result<OperationReconciliationReport, WorkerRuntimeError> {
        if !verified_state.is_terminal_known() {
            return Err(WorkerRuntimeError::Protocol(
                ProtocolValidationError::InvalidOperationResponse(format!(
                    "external reconciliation requires a known terminal state (Succeeded, Failed, or Cancelled), got {verified_state:?}"
                )),
            ));
        }

        let entry = self
            .operation_ledger
            .get_mut(operation_id)
            .ok_or_else(|| WorkerRuntimeError::UnknownOperationId(operation_id.to_string()))?;

        if entry.worker_id != worker_id {
            return Err(WorkerRuntimeError::UnknownOperationId(format!(
                "operation '{operation_id}' does not belong to worker '{worker_id}'"
            )));
        }

        let detail_str = detail.into();
        entry.state = verified_state;
        entry.evidence_sha256 = evidence_sha256.clone();
        entry.detail = Some(detail_str.clone());
        let capability_id = entry.capability_id.clone();
        let verification_level = entry.verification_level;

        if let Some(slot) = self.slots.get_mut(worker_id) {
            let process_alive = slot.process.is_some();
            slot.supervision.resolve_reconciliation(
                operation_id,
                verified_state,
                Some(verification_level),
                evidence_sha256.clone(),
                process_alive,
                WorkerLifecycleState::Crashed,
                true,
                Some(format!("resolved=true, detail={detail_str}")),
                self.registry.audit_log(),
            );
        } else {
            let mut ev =
                WorkerAuditEvent::new(WorkerAuditEventKind::ReconciliationPerformed, worker_id);
            ev.operation_id = Some(operation_id.to_string());
            ev.capability_id = Some(capability_id.clone());
            ev.outcome_state = Some(format!("{verified_state:?}"));
            ev.verification_level = Some(verification_level);
            ev.evidence_sha256 = evidence_sha256.clone();
            ev.detail = Some(format!("resolved=true, detail={detail_str}"));
            self.registry.audit_log().record(ev);
        }

        let report = OperationReconciliationReport {
            worker_id: worker_id.to_string(),
            operation_id: operation_id.to_string(),
            capability_id,
            resolved: true,
            state: verified_state,
            verification_level,
            evidence_sha256,
            detail: detail_str,
        };
        Ok(report)
    }

    fn record_reconciliation_audit(&self, report: &OperationReconciliationReport) {
        let mut ev = WorkerAuditEvent::new(
            WorkerAuditEventKind::ReconciliationPerformed,
            &report.worker_id,
        );
        ev.operation_id = Some(report.operation_id.clone());
        ev.capability_id = Some(report.capability_id.clone());
        ev.outcome_state = Some(format!("{:?}", report.state));
        ev.verification_level = Some(report.verification_level);
        ev.evidence_sha256 = report.evidence_sha256.clone();
        ev.detail = Some(format!(
            "resolved={}, detail={}",
            report.resolved, report.detail
        ));
        self.registry.audit_log().record(ev);
    }

    // -------------------------------------------------------------------------
    // Graceful Worker Shutdown
    // -------------------------------------------------------------------------

    /// Gracefully stops a running worker, falling back to forced termination after the grace period.
    pub async fn stop_worker(
        &mut self,
        worker_id: &str,
        reason: &str,
    ) -> Result<Option<WorkerExitStatus>, WorkerRuntimeError> {
        let slot = self
            .slots
            .get_mut(worker_id)
            .ok_or_else(|| WorkerRegistryError::UnknownWorker(worker_id.to_string()))?;

        if slot.process.is_none() {
            if slot.supervision.lifecycle_state != WorkerLifecycleState::Stopped
                && slot.supervision.unreconciled_operation_id.is_none()
            {
                let _ = slot.transition_to(WorkerLifecycleState::Stopped);
            }
            return Ok(slot.last_exit_status.clone());
        }

        let from = slot.supervision.lifecycle_state;
        slot.supervision.begin_shutdown().map_err(|_| {
            WorkerRuntimeError::InvalidStateTransition {
                worker_id: worker_id.to_string(),
                from,
                to: WorkerLifecycleState::Stopping,
            }
        })?;
        let mut proc = slot.process.take().unwrap();
        let corr_id = next_correlation_id("corr-stop");
        let exit = proc.graceful_shutdown(&corr_id, reason).await?;
        slot.last_exit_status = Some(exit.clone());
        slot.negotiated_capabilities.clear();
        slot.negotiated_version = None;
        slot.negotiated_descriptor = None;
        let from_stopping = slot.supervision.lifecycle_state;
        slot.supervision
            .complete_shutdown(Some(reason.to_string()), self.registry.audit_log())
            .map_err(|_| WorkerRuntimeError::InvalidStateTransition {
                worker_id: worker_id.to_string(),
                from: from_stopping,
                to: WorkerLifecycleState::Stopped,
            })?;
        Ok(Some(exit))
    }

    /// Collects any unresolved or in-flight operation IDs tracked by this runtime or its slots.
    pub fn unresolved_operation_ids(&self) -> Vec<String> {
        let mut ids = std::collections::BTreeSet::new();
        for slot in self.slots.values() {
            if let Some(op_id) = &slot.supervision.unreconciled_operation_id {
                ids.insert(op_id.clone());
            }
        }
        for (op_id, entry) in &self.operation_ledger {
            if matches!(
                entry.state,
                OperationState::Accepted
                    | OperationState::Running
                    | OperationState::CancellationRequested
                    | OperationState::TimedOut
                    | OperationState::Uncertain
                    | OperationState::ReconciliationRequired
            ) {
                ids.insert(op_id.clone());
            }
        }
        ids.into_iter().collect()
    }

    /// Returns `true` when any worker slot or operation ledger entry has unresolved state.
    pub fn has_unresolved_operations(&self) -> bool {
        !self.unresolved_operation_ids().is_empty()
    }

    /// Gracefully stops all active workers managed by this runtime, propagating the first error.
    pub async fn shutdown_all(&mut self, reason: &str) -> Result<Vec<String>, WorkerRuntimeError> {
        let worker_ids: Vec<String> = self.slots.keys().cloned().collect();
        let mut stopped = Vec::new();
        let mut first_err: Option<WorkerRuntimeError> = None;
        for id in worker_ids {
            match self.stop_worker(&id, reason).await {
                Ok(_) => stopped.push(id),
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(stopped)
    }

    /// Enforces `PermissionScope::Destructive` and explicit approval before shutting down all workers.
    pub async fn shutdown_all_authorized(
        &mut self,
        permission: &PermissionContext,
        reason: &str,
    ) -> Result<Vec<String>, WorkerRuntimeError> {
        if !permission_scope_satisfies(permission.granted_scope, PermissionScope::Destructive) {
            let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::PermissionDenied, "runtime");
            ev.permission_scope = Some(permission.granted_scope);
            ev.error_code = Some("ERR_PERMISSION_DENIED".into());
            ev.detail = Some(format!(
                "Worker lifecycle shutdown requires Destructive scope (granted={:?})",
                permission.granted_scope
            ));
            self.registry.audit_log().record(ev);
            return Err(WorkerRuntimeError::PermissionDenied {
                capability_id: "worker.lifecycle.shutdown".to_string(),
                required: PermissionScope::Destructive,
                granted: permission.granted_scope,
            });
        }
        if !permission.approved {
            let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::PermissionDenied, "runtime");
            ev.permission_scope = Some(permission.granted_scope);
            ev.error_code = Some("ERR_APPROVAL_REQUIRED".into());
            ev.detail = Some("Worker lifecycle shutdown requires explicit approval".into());
            self.registry.audit_log().record(ev);
            return Err(WorkerRuntimeError::ApprovalRequired {
                capability_id: "worker.lifecycle.shutdown".to_string(),
            });
        }
        self.shutdown_all(reason).await
    }

    pub fn workspace_dir(&self) -> Option<&Path> {
        self.workspace_dir.as_deref()
    }
}

/// Summary returned when shutting down or resetting a [`PersistentWorkerSlot`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SlotShutdownReport {
    pub had_active_runtime: bool,
    pub stopped_workers: Vec<String>,
    pub unresolved_operation_ids: Vec<String>,
}

struct PersistentWorkerState {
    runtime: WorkerRuntime,
    launch_fingerprint: Vec<PathBuf>,
}

/// Exclusive mutable guard wrapping an initialized `WorkerRuntime` stored in [`PersistentWorkerSlot`].
pub struct PersistentWorkerGuard<'a> {
    guard: tokio::sync::MutexGuard<'a, Option<PersistentWorkerState>>,
}

impl<'a> std::ops::Deref for PersistentWorkerGuard<'a> {
    type Target = WorkerRuntime;

    fn deref(&self) -> &Self::Target {
        &self
            .guard
            .as_ref()
            .expect("persistent runtime must be initialized before deref")
            .runtime
    }
}

impl<'a> std::ops::DerefMut for PersistentWorkerGuard<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self
            .guard
            .as_mut()
            .expect("persistent runtime must be initialized before deref_mut")
            .runtime
    }
}

/// Shared, server-scoped runtime container that keeps worker processes, `operation_ledger`,
/// and `WorkerAuditLog` state alive across sequential MCP tool invocations (`CORE-002`).
#[derive(Clone, Default)]
pub struct PersistentWorkerSlot {
    inner: std::sync::Arc<tokio::sync::Mutex<Option<PersistentWorkerState>>>,
}

impl PersistentWorkerSlot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a lock guard holding the persistent `WorkerRuntime`.
    ///
    /// Lazily constructs the runtime on first use, or shuts down and replaces it cleanly if the
    /// resolved launch configuration (`launch_fingerprint`) changes.
    pub async fn acquire<E>(
        &self,
        launch_fingerprint: Vec<PathBuf>,
        create_runtime: impl FnOnce() -> Result<WorkerRuntime, E>,
    ) -> Result<PersistentWorkerGuard<'_>, E> {
        let mut guard = self.inner.lock().await;
        let needs_reinit = match guard.as_ref() {
            None => true,
            Some(existing) => existing.launch_fingerprint != launch_fingerprint,
        };
        if needs_reinit {
            if let Some(mut old) = guard.take() {
                let _ = old
                    .runtime
                    .shutdown_all("worker launch configuration changed")
                    .await;
            }
            let runtime = create_runtime()?;
            *guard = Some(PersistentWorkerState {
                runtime,
                launch_fingerprint,
            });
        }
        Ok(PersistentWorkerGuard { guard })
    }

    /// Reads the currently persisted runtime state without spawning a worker.
    pub async fn inspect<R>(&self, f: impl FnOnce(Option<&WorkerRuntime>) -> R) -> R {
        let guard = self.inner.lock().await;
        f(guard.as_ref().map(|state| &state.runtime))
    }

    /// Inserts a pre-configured `WorkerRuntime` (intended for lifecycle/fault tests).
    pub async fn seed_runtime_for_test(
        &self,
        runtime: WorkerRuntime,
        launch_fingerprint: Vec<PathBuf>,
    ) {
        let mut guard = self.inner.lock().await;
        *guard = Some(PersistentWorkerState {
            runtime,
            launch_fingerprint,
        });
    }

    /// Authorizes `PermissionScope::Destructive`, stops any active workers while propagating errors,
    /// and clears the slot only after shutdown succeeds, returning preserved unresolved operations.
    pub async fn shutdown_authorized(
        &self,
        permission: &PermissionContext,
        reason: &str,
    ) -> Result<SlotShutdownReport, String> {
        if !permission_scope_satisfies(permission.granted_scope, PermissionScope::Destructive) {
            return Err(format!(
                "ERR_PERMISSION_DENIED: Worker lifecycle reset requires PermissionScope::Destructive (granted={:?})",
                permission.granted_scope
            ));
        }
        if !permission.approved {
            return Err(
                "ERR_APPROVAL_REQUIRED: Worker lifecycle reset requires explicit authorization."
                    .to_string(),
            );
        }

        let mut guard = self.inner.lock().await;
        let Some(state) = guard.as_mut() else {
            return Ok(SlotShutdownReport::default());
        };
        let unresolved_operation_ids = state.runtime.unresolved_operation_ids();
        let stopped_workers = state
            .runtime
            .shutdown_all_authorized(permission, reason)
            .await
            .map_err(|e| format!("SAP2000 worker shutdown failed: {e}"))?;
        guard.take();
        Ok(SlotShutdownReport {
            had_active_runtime: true,
            stopped_workers,
            unresolved_operation_ids,
        })
    }

    /// Gracefully shuts down any active worker in this slot while leaving the slot empty.
    pub async fn shutdown(&self, reason: &str) -> Result<SlotShutdownReport, String> {
        let perm = PermissionContext {
            granted_scope: PermissionScope::Destructive,
            approved: true,
            approval_reference: Some("internal-slot-shutdown".to_string()),
        };
        self.shutdown_authorized(&perm, reason).await
    }
}

/// Scoped mutable worker runtime handle — either ephemeral (standalone calls) or
/// server-persisted (`CempServer` MCP calls).
pub enum ScopedWorkerRuntime<'a> {
    Ephemeral(Box<WorkerRuntime>),
    Persistent(PersistentWorkerGuard<'a>),
}

impl<'a> std::ops::Deref for ScopedWorkerRuntime<'a> {
    type Target = WorkerRuntime;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Ephemeral(rt) => rt,
            Self::Persistent(guard) => guard,
        }
    }
}

impl<'a> std::ops::DerefMut for ScopedWorkerRuntime<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Ephemeral(rt) => rt,
            Self::Persistent(guard) => guard,
        }
    }
}

impl<'a> ScopedWorkerRuntime<'a> {
    /// Stops an ephemeral runtime on workflow completion while keeping persistent runtimes warm
    /// so their process, `operation_ledger`, and `WorkerAuditLog` survive across MCP calls.
    pub async fn finish_ephemeral(self, worker_id: &str, reason: &str) {
        if let Self::Ephemeral(mut rt) = self {
            let _ = rt.stop_worker(worker_id, reason).await;
        }
    }
}

/// Acquires either a server-persisted or ephemeral `WorkerRuntime` and ensures `worker_id` is `Ready`.
pub async fn acquire_scoped_runtime<'a, E>(
    slot: Option<&'a PersistentWorkerSlot>,
    worker_id: &str,
    launch_fingerprint: Vec<PathBuf>,
    create_runtime: impl FnOnce() -> Result<WorkerRuntime, E>,
    map_runtime_err: impl FnOnce(String) -> E,
) -> Result<ScopedWorkerRuntime<'a>, E> {
    let mut scoped = match slot {
        Some(persistent) => {
            let guard = persistent
                .acquire(launch_fingerprint, create_runtime)
                .await?;
            ScopedWorkerRuntime::Persistent(guard)
        }
        None => ScopedWorkerRuntime::Ephemeral(Box::new(create_runtime()?)),
    };
    scoped
        .ensure_worker_ready(worker_id)
        .await
        .map_err(|e| map_runtime_err(format!("Failed to start worker: {e}")))?;
    Ok(scoped)
}
