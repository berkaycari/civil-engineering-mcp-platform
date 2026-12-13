//! Controlled Python worker process lifecycle, stdio IPC, bounds checking, and execution manager.

use crate::discovery::{
    minimal_isolated_python_env, InterpreterDiscovery, PythonInterpreter, PythonRuntimeConfig,
    PythonRuntimeInfo, PythonRuntimeProfile,
};
use crate::error::{codes, sanitize_secrets, PythonRuntimeError, PythonWorkerDiagnostic};
use crate::parametric::{
    validate_rectangular_section_payload, ParametricModelRequest, ParametricModelResult,
    MODEL_ID_RECTANGULAR_SECTION,
};
use crate::protocol::{
    check_json_bounds, PythonVerificationState, PythonWorkerLimits, PythonWorkerRequest,
    PythonWorkerResponse, PythonWorkerResponseStatus, PYTHON_WORKER_PROTOCOL_VERSION,
};
use crate::registry::{
    PythonWorkerManifest, PythonWorkerRegistry, PythonWorkerSpec, WorkerLifecycleMode,
};
use crate::scientific::{
    validate_linear_system_payload, LinearSystemSolveRequest, LinearSystemSolveResult,
    OP_LINEAR_SYSTEM_SOLVE,
};
use cemp_adapter_api::supervision::{
    read_bounded_line as shared_read_bounded_line, BoundedLineRead, BoundedStderrBuffer,
    ConvergedWorkerSlotState, RestartDecision, WorkerAuditEvent, WorkerAuditEventKind,
    WorkerAuditLog, WorkerLifecycleState, WorkerRestartPolicy,
};
use cemp_adapter_api::transport::{
    ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
};
use cemp_adapter_api::{
    negotiate_capabilities, negotiate_protocol_version, prepare_std_command,
    HandshakeRejectionPayload, HealthQueryPayload, HostHandshakePayload,
    HostHandshakeResponsePayload, OperationContext, OperationDeadline, OperationState,
    PermissionContext, PermissionScope, PlatformConstraint, ProcessContainmentGuard,
    ProtocolVersionRange, ShutdownRequestPayload, VerificationLevel, VersionedOperationRequest,
    WorkerMessage, WorkerMessageEnvelope, FEATURE_ARTIFACT_TRANSPORT_V1,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use uuid::Uuid;

const MAX_STDERR_LINES: usize = 200;
const STARTUP_STDERR_DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
const AUDIT_LOG_CAPACITY: usize = 512;

/// Health state of a managed Python worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkerProcessHealthState {
    NotRunning,
    Healthy,
    Degraded,
    Unhealthy,
    Disabled,
}

/// Public health summary for a registered Python worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonWorkerHealth {
    pub worker_id: String,
    pub status: WorkerProcessHealthState,
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub restart_count: u32,
    pub operations_executed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpreter_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<PythonRuntimeProfile>,
}

/// Complete typed result of an authorized Python worker operation execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PythonWorkerExecutionResult {
    pub worker_id: String,
    pub operation_id: String,
    pub request_id: String,
    pub correlation_id: String,
    pub worker_ipc_operation_id: String,
    pub verification_state: PythonVerificationState,
    pub adapter_verification_level: VerificationLevel,
    pub result: Value,
    pub diagnostics: Vec<PythonWorkerDiagnostic>,
    pub provenance: BTreeMap<String, Value>,
    pub stderr_lines: Vec<String>,
    pub stderr_truncated: bool,
    pub duration_ms: u64,
    pub reused_worker: bool,
    pub python_handshake: Value,
}

/// Verified worker tree file containment + optional SHA-256 manifest enforcement (`SEC-001`).
///
/// Ensures `run_worker.py` and every Python source file inside `<worker_root>/cemp_python_worker`
/// canonicalizes strictly under `<worker_root>` (blocking symlink escapes), and when
/// `expected_sha256` is provided, verifies exact file-set and digest parity.
pub fn verify_worker_tree_containment(
    worker_root: &Path,
    expected_sha256: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, PythonRuntimeError> {
    use sha2::{Digest, Sha256};

    let worker_root_canon = std::fs::canonicalize(worker_root).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_WORKER_NOT_FOUND,
            format!("Failed to canonicalize worker root: {}", e),
            false,
            None,
        )
    })?;

    let mut actual_hashes = BTreeMap::new();
    let entrypoint = worker_root.join("run_worker.py");
    if !entrypoint.is_file() {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_WORKER_NOT_FOUND,
            format!(
                "Python worker entrypoint missing at '{}'",
                entrypoint.display()
            ),
            false,
            Some("Ensure workers/python-runtime/run_worker.py exists."),
        ));
    }
    let entrypoint_canon = std::fs::canonicalize(&entrypoint).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_WORKER_NOT_FOUND,
            format!("Failed to canonicalize entrypoint: {}", e),
            false,
            None,
        )
    })?;
    if !entrypoint_canon.starts_with(&worker_root_canon) {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
            "Worker entrypoint escapes trusted worker_root",
            false,
            None,
        ));
    }
    let entry_bytes = std::fs::read(&entrypoint_canon).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_WORKER_NOT_FOUND,
            format!("Failed to read worker entrypoint: {}", e),
            false,
            None,
        )
    })?;
    actual_hashes.insert(
        "run_worker.py".to_string(),
        hex::encode(Sha256::digest(&entry_bytes)),
    );

    let pkg_dir = worker_root.join("cemp_python_worker");
    if pkg_dir.exists() {
        let mut stack = vec![pkg_dir];
        while let Some(dir) = stack.pop() {
            let dir_canon = std::fs::canonicalize(&dir).map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    format!(
                        "Failed to canonicalize worker directory '{}': {}",
                        dir.display(),
                        e
                    ),
                    false,
                    None,
                )
            })?;
            if !dir_canon.starts_with(&worker_root_canon) {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    format!(
                        "Worker package directory '{}' escapes trusted worker_root",
                        dir.display()
                    ),
                    false,
                    None,
                ));
            }
            let entries = std::fs::read_dir(&dir_canon).map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_WORKER_NOT_FOUND,
                    format!(
                        "Failed to enumerate worker directory '{}': {}",
                        dir_canon.display(),
                        e
                    ),
                    false,
                    None,
                )
            })?;
            for entry in entries {
                let entry = entry.map_err(|e| {
                    PythonRuntimeError::new(
                        codes::ERR_PYTHON_WORKER_NOT_FOUND,
                        format!("Failed reading worker directory entry: {}", e),
                        false,
                        None,
                    )
                })?;
                let file_name = entry.file_name();
                let name_lossy = file_name.to_string_lossy();
                if name_lossy == "__pycache__" || name_lossy == ".pytest_cache" {
                    continue;
                }
                let path = entry.path();
                let path_canon = std::fs::canonicalize(&path).map_err(|e| {
                    PythonRuntimeError::new(
                        codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                        format!(
                            "Failed to canonicalize worker path '{}': {}",
                            path.display(),
                            e
                        ),
                        false,
                        None,
                    )
                })?;
                if !path_canon.starts_with(&worker_root_canon) {
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                        format!(
                            "Worker file '{}' symlink escapes trusted worker_root",
                            path.display()
                        ),
                        false,
                        None,
                    ));
                }
                if path_canon.is_dir() {
                    stack.push(path);
                } else if path_canon.extension().and_then(|e| e.to_str()) == Some("py") {
                    let rel = path_canon
                        .strip_prefix(&worker_root_canon)
                        .map_err(|e| {
                            PythonRuntimeError::new(
                                codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                                format!("Failed computing relative worker path: {}", e),
                                false,
                                None,
                            )
                        })?
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    let bytes = std::fs::read(&path_canon).map_err(|e| {
                        PythonRuntimeError::new(
                            codes::ERR_PYTHON_WORKER_NOT_FOUND,
                            format!(
                                "Failed to read worker file '{}': {}",
                                path_canon.display(),
                                e
                            ),
                            false,
                            None,
                        )
                    })?;
                    actual_hashes.insert(rel, hex::encode(Sha256::digest(&bytes)));
                }
            }
        }
    }

    if let Some(expected) = expected_sha256 {
        for (rel, exp_hash) in expected {
            let Some(act_hash) = actual_hashes.get(rel) else {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    format!("Expected pinned worker file '{}' is missing", rel),
                    false,
                    None,
                ));
            };
            if !act_hash.eq_ignore_ascii_case(exp_hash.trim()) {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    format!(
                        "SHA-256 mismatch for pinned worker file '{}' (expected {}, actual {})",
                        rel,
                        exp_hash.trim(),
                        act_hash
                    ),
                    false,
                    None,
                ));
            }
        }
        for rel in actual_hashes.keys() {
            if !expected.contains_key(rel) {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    format!(
                        "Unpinned Python worker file '{}' present in worker_root",
                        rel
                    ),
                    false,
                    None,
                ));
            }
        }
    }

    Ok(actual_hashes)
}

/// Active supervised Python child process communicating over `cemp.worker.ipc` v1.0/v1.1 NDJSON.
pub struct PythonWorkerProcess {
    pub worker_id: String,
    child: Child,
    containment: Option<ProcessContainmentGuard>,
    stdin: Option<ChildStdin>,
    stdout_reader: BufReader<ChildStdout>,
    stderr_task: Option<JoinHandle<()>>,
    stderr_buffer: BoundedStderrBuffer,
    max_frame_bytes: usize,
    negotiated_minor: u16,
    python_handshake: Value,
    effective_capabilities: Vec<String>,
}

impl PythonWorkerProcess {
    /// Spawns a Python worker via direct process execution (`-I -u`, `env_clear()`) and completes IPC handshake.
    pub async fn spawn_and_handshake(
        interpreter: &PythonInterpreter,
        worker_spec: &PythonWorkerSpec,
        worker_root: &Path,
        limits: &PythonWorkerLimits,
    ) -> Result<Self, PythonRuntimeError> {
        verify_worker_tree_containment(worker_root, None)?;

        let entrypoint = worker_root.join("run_worker.py");
        let worker_root_canon = std::fs::canonicalize(worker_root).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Failed to canonicalize worker root: {}", e),
                false,
                None,
            )
        })?;
        let entrypoint_canon = std::fs::canonicalize(&entrypoint).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Failed to canonicalize entrypoint: {}", e),
                false,
                None,
            )
        })?;

        if !worker_spec.allowed_profiles.contains(&interpreter.profile) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                format!(
                    "Worker '{}' does not permit interpreter profile {:?}",
                    worker_spec.worker_id, interpreter.profile
                ),
                false,
                None,
            ));
        }

        let mut cmd = Command::new(&interpreter.canonical_executable);
        cmd.arg("-I")
            .arg("-u")
            .arg(&entrypoint_canon)
            .arg("--worker-id")
            .arg(&worker_spec.worker_mode_arg)
            .current_dir(&worker_root_canon)
            .env_clear()
            .envs(minimal_isolated_python_env())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        prepare_std_command(cmd.as_std_mut());

        let mut child = cmd.spawn().map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                format!(
                    "Failed to spawn Python worker '{}' with '{}': {}",
                    worker_spec.worker_id,
                    interpreter.canonical_executable.display(),
                    e
                ),
                true,
                None,
            )
        })?;

        #[cfg(windows)]
        let raw_handle = child.raw_handle();
        #[cfg(not(windows))]
        let raw_handle: Option<*mut std::ffi::c_void> = None;
        // SAFETY: `raw_handle` is borrowed from `child` immediately after `spawn`.
        let containment =
            unsafe { ProcessContainmentGuard::attach_process(child.id(), raw_handle) }.map_err(
                |e| {
                    let _ = child.start_kill();
                    PythonRuntimeError::new(
                        codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                        format!(
                        "Failed to attach OS process-tree containment for Python worker '{}': {}",
                        worker_spec.worker_id, e
                    ),
                        true,
                        None,
                    )
                },
            )?;

        let stdin = child.stdin.take().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                "Failed to capture worker stdin",
                true,
                None,
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                "Failed to capture worker stdout",
                true,
                None,
            )
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                "Failed to capture worker stderr",
                true,
                None,
            )
        })?;

        let stderr_buffer = BoundedStderrBuffer::new(MAX_STDERR_LINES, limits.max_stderr_bytes);
        let stderr_clone = stderr_buffer.clone();

        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let cleaned = sanitize_secrets(line.trim_end_matches(['\r', '\n']));
                        stderr_clone.push_raw_line(&cleaned);
                    }
                }
            }
        });

        let mut proc = Self {
            worker_id: worker_spec.worker_id.clone(),
            child,
            containment: Some(containment),
            stdin: Some(stdin),
            stdout_reader: BufReader::new(stdout),
            stderr_task: Some(stderr_task),
            stderr_buffer,
            max_frame_bytes: limits.max_frame_bytes,
            negotiated_minor: 0,
            python_handshake: Value::Null,
            effective_capabilities: Vec::new(),
        };

        let startup_timeout = Duration::from_millis(limits.startup_timeout_ms);
        match tokio::time::timeout(startup_timeout, proc.perform_handshake(worker_spec, limits))
            .await
        {
            Ok(Ok(())) => Ok(proc),
            Ok(Err(mut err)) => {
                // Stdout can reach EOF before the separate stderr reader is scheduled.
                let stderr_task = if err.code == codes::ERR_PYTHON_WORKER_STARTUP_FAILED {
                    proc.stderr_task.take()
                } else {
                    None
                };
                proc.force_kill().await;
                if let Some(mut task) = stderr_task {
                    if tokio::time::timeout(STARTUP_STDERR_DRAIN_TIMEOUT, &mut task)
                        .await
                        .is_err()
                    {
                        task.abort();
                    }
                    err.message.push_str(&proc.recent_stderr_summary());
                }
                Err(err)
            }
            Err(_) => {
                proc.force_kill().await;
                Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_WORKER_START_TIMEOUT,
                    format!(
                        "Python worker '{}' failed to complete handshake within {}ms",
                        worker_spec.worker_id, limits.startup_timeout_ms
                    ),
                    true,
                    None,
                ))
            }
        }
    }

    async fn perform_handshake(
        &mut self,
        worker_spec: &PythonWorkerSpec,
        limits: &PythonWorkerLimits,
    ) -> Result<(), PythonRuntimeError> {
        let corr_id = format!("corr-hs-{}", Uuid::new_v4().simple());
        let host_hello = WorkerMessageEnvelope::new(
            &corr_id,
            None,
            WorkerMessage::HostHandshake(HostHandshakePayload {
                expected_worker_id: worker_spec.worker_id.clone(),
                host_protocol_range: ProtocolVersionRange::current_host_range(),
                supported_features: vec![FEATURE_ARTIFACT_TRANSPORT_V1.to_string()],
                max_frame_bytes: limits.max_frame_bytes,
            }),
        );
        self.write_envelope(&host_hello).await.map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                format!("Failed to write host handshake: {}", e.message),
                true,
                None,
            )
        })?;

        let raw_line = self.read_bounded_line().await?.ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                format!(
                    "Python worker '{}' closed stdout before WorkerHello",
                    worker_spec.worker_id
                ),
                true,
                None,
            )
        })?;

        let envelope = self.parse_and_check_envelope(&raw_line, limits, true)?;
        let hello = match &envelope.message {
            WorkerMessage::WorkerHello(payload) => payload,
            WorkerMessage::ProtocolError(err) => {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                    format!(
                        "Worker reported protocol error during handshake: [{}] {}",
                        err.code, err.message
                    ),
                    false,
                    None,
                ));
            }
            other => {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_WORKER_HANDSHAKE_FAILED,
                    format!(
                        "Expected WorkerHello during handshake, got {}",
                        other.kind_name()
                    ),
                    false,
                    None,
                ));
            }
        };

        if hello.descriptor.worker_id != worker_spec.worker_id {
            self.send_rejection(
                &corr_id,
                codes::ERR_PYTHON_WORKER_HANDSHAKE_FAILED,
                "worker_id mismatch",
            )
            .await;
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_HANDSHAKE_FAILED,
                format!(
                    "Expected worker_id '{}', got '{}'",
                    worker_spec.worker_id, hello.descriptor.worker_id
                ),
                false,
                None,
            ));
        }

        let supported_features = vec![FEATURE_ARTIFACT_TRANSPORT_V1.to_string()];
        let negotiation = negotiate_protocol_version(
            &ProtocolVersionRange::current_host_range(),
            &hello.descriptor.protocol_range,
            &supported_features,
            &hello.required_features,
        )
        .map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!("IPC protocol negotiation failed: {}", e),
                false,
                None,
            )
        })?;

        let host_platform = PlatformConstraint::current_host().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_HANDSHAKE_FAILED,
                "Unsupported host OS/architecture",
                false,
                None,
            )
        })?;

        let host_caps: Vec<_> = worker_spec
            .operations
            .iter()
            .map(|op| op.to_capability_contract())
            .collect();
        let effective_contracts =
            negotiate_capabilities(&host_caps, &hello.descriptor.capabilities, host_platform)
                .map_err(|e| {
                    PythonRuntimeError::new(
                        codes::ERR_PYTHON_CAPABILITY_NOT_REGISTERED,
                        format!("Capability negotiation failed: {}", e),
                        false,
                        None,
                    )
                })?;

        let py_handshake = envelope
            .extensions
            .get(PYTHON_WORKER_PROTOCOL_VERSION)
            .cloned()
            .ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                    format!(
                        "WorkerHello missing required '{}' extension metadata",
                        PYTHON_WORKER_PROTOCOL_VERSION
                    ),
                    false,
                    None,
                )
            })?;

        let advertised_py_proto = py_handshake
            .get("worker_protocol_version")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if advertised_py_proto != PYTHON_WORKER_PROTOCOL_VERSION {
            self.send_rejection(
                &corr_id,
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                "Python protocol extension version mismatch",
            )
            .await;
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!(
                    "Unsupported Python worker extension version '{}'",
                    advertised_py_proto
                ),
                false,
                None,
            ));
        }

        let effective_ids: Vec<String> = effective_contracts.into_iter().map(|c| c.id).collect();
        self.negotiated_minor = negotiation.selected_version.minor;
        self.max_frame_bytes = self
            .max_frame_bytes
            .min(hello.descriptor.startup_requirements.max_frame_bytes)
            .max(4096);
        self.python_handshake = py_handshake;
        self.effective_capabilities = effective_ids.clone();

        let accept_env = WorkerMessageEnvelope::new(
            &corr_id,
            None,
            WorkerMessage::HostHandshakeResponse(HostHandshakeResponsePayload {
                worker_id: worker_spec.worker_id.clone(),
                negotiated_version: negotiation.selected_version,
                effective_capabilities: effective_ids,
                max_frame_bytes: self.max_frame_bytes,
            }),
        );
        self.write_envelope(&accept_env).await
    }

    async fn send_rejection(&mut self, corr_id: &str, code: &str, msg: &str) {
        let rej = WorkerMessageEnvelope::new(
            corr_id,
            None,
            WorkerMessage::HandshakeRejection(HandshakeRejectionPayload {
                reason_code: code.to_string(),
                message: msg.to_string(),
            }),
        );
        let _ = self.write_envelope(&rej).await;
    }

    pub async fn query_health(
        &mut self,
        limits: &PythonWorkerLimits,
    ) -> Result<(), PythonRuntimeError> {
        let corr_id = format!("corr-health-{}", Uuid::new_v4().simple());
        let env = WorkerMessageEnvelope::new(
            &corr_id,
            None,
            WorkerMessage::HealthQuery(HealthQueryPayload {
                include_diagnostics: false,
            }),
        );
        self.write_envelope(&env).await?;
        let line = tokio::time::timeout(
            Duration::from_millis(limits.execution_timeout_ms),
            self.read_bounded_line(),
        )
        .await
        .map_err(|_| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_EXECUTION_TIMEOUT,
                "Worker health query timed out",
                true,
                None,
            )
        })??
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                "Worker closed stdout during health query",
                true,
                None,
            )
        })?;
        let resp_env = self.parse_and_check_envelope(&line, limits, false)?;
        if resp_env.correlation_id != corr_id {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                "Health response correlation_id mismatch",
                false,
                None,
            ));
        }
        match resp_env.message {
            WorkerMessage::HealthResponse(_) => Ok(()),
            other => Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!("Expected HealthResponse, got {}", other.kind_name()),
                false,
                None,
            )),
        }
    }

    pub async fn execute_operation(
        &mut self,
        operation_id: &str,
        payload: Value,
        limits: &PythonWorkerLimits,
    ) -> Result<PythonWorkerExecutionResult, PythonRuntimeError> {
        self.execute_operation_with_staging(operation_id, payload, limits, None)
            .await
    }

    pub async fn execute_operation_with_staging(
        &mut self,
        operation_id: &str,
        payload: Value,
        limits: &PythonWorkerLimits,
        staging_root: Option<&Path>,
    ) -> Result<PythonWorkerExecutionResult, PythonRuntimeError> {
        let start = Instant::now();
        let corr_id = format!("corr-{}", Uuid::new_v4().simple());
        let ipc_op_id = format!("op-{}", Uuid::new_v4().simple());
        let req_id = format!("req-{}", Uuid::new_v4().simple());

        let py_req = PythonWorkerRequest::new(&req_id, operation_id, payload)?;
        let py_req_val = serde_json::to_value(&py_req).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Failed to serialize PythonWorkerRequest: {}", e),
                false,
                None,
            )
        })?;

        let serialized_req_bytes = serde_json::to_vec(&py_req_val).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Failed to encode PythonWorkerRequest JSON bytes: {}", e),
                false,
                None,
            )
        })?;
        let staging_cfg = ArtifactStagingConfig::default();
        let offload_threshold = staging_cfg
            .inline_offload_threshold_bytes
            .min(self.max_frame_bytes / 2);

        let mut transport_session = if self.negotiated_minor >= 1 {
            if let Some(root) = staging_root {
                Some(
                    ArtifactTransportSession::create(root, &ipc_op_id, staging_cfg.clone())
                        .map_err(map_transport_error)?,
                )
            } else {
                None
            }
        } else {
            None
        };

        if serialized_req_bytes.len() > offload_threshold && self.negotiated_minor < 1 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!(
                    "Request payload ({} bytes) requires cemp.worker.ipc v1.1 artifact transport, but worker negotiated 1.{}",
                    serialized_req_bytes.len(),
                    self.negotiated_minor
                ),
                false,
                None,
            ));
        }

        let (inline_payload, artifact_root_str, input_artifacts, output_slots) =
            if let Some(session) = transport_session.as_mut() {
                let slot = session
                    .authorize_output_slot(
                        "response_payload",
                        "response.json",
                        "application/json",
                        None,
                    )
                    .map_err(map_transport_error)?;
                let in_refs = if serialized_req_bytes.len() > offload_threshold {
                    let in_ref = session
                        .stage_input_bytes(
                            "request_payload",
                            "request.json",
                            "application/json",
                            &serialized_req_bytes,
                        )
                        .map_err(map_transport_error)?;
                    vec![in_ref]
                } else {
                    Vec::new()
                };
                let payload_for_frame = if in_refs.is_empty() {
                    py_req_val
                } else {
                    Value::Null
                };
                (
                    payload_for_frame,
                    Some(session.artifact_root().to_string_lossy().into_owned()),
                    in_refs,
                    vec![slot],
                )
            } else {
                (py_req_val, None, Vec::new(), Vec::new())
            };

        let envelope = WorkerMessageEnvelope::new(
            &corr_id,
            Some(ipc_op_id.clone()),
            WorkerMessage::OperationRequest(VersionedOperationRequest {
                capability_id: operation_id.to_string(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                deadline: OperationDeadline {
                    timeout_ms: limits.execution_timeout_ms,
                    cancellation_grace_ms: limits.shutdown_timeout_ms,
                },
                payload: inline_payload,
                artifact_root: artifact_root_str,
                input_artifacts,
                output_slots,
            }),
        );

        let stderr_start_len = self.stderr_buffer.line_count();

        self.write_envelope(&envelope).await?;

        let exec_timeout = Duration::from_millis(limits.execution_timeout_ms);
        let raw_line = tokio::time::timeout(exec_timeout, self.read_bounded_line())
            .await
            .map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_EXECUTION_TIMEOUT,
                    format!(
                        "Python operation '{}' exceeded execution timeout ({}ms)",
                        operation_id, limits.execution_timeout_ms
                    ),
                    true,
                    Some("Simplify inputs or adjust configured execution_timeout_ms."),
                )
            })??
            .ok_or_else(|| {
                let summary = self.recent_stderr_summary();
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROCESS_CRASHED,
                    format!(
                        "Python worker '{}' exited unexpectedly during '{}'{}",
                        self.worker_id, operation_id, summary
                    ),
                    true,
                    None,
                )
            })?;

        let resp_env = self.parse_and_check_envelope(&raw_line, limits, false)?;
        if resp_env.correlation_id != corr_id {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!(
                    "IPC correlation_id mismatch: expected '{}', got '{}'",
                    corr_id, resp_env.correlation_id
                ),
                false,
                None,
            ));
        }
        if resp_env.operation_id.as_deref() != Some(&ipc_op_id) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                "IPC operation_id mismatch in OperationResponse",
                false,
                None,
            ));
        }

        let op_resp = match resp_env.message {
            WorkerMessage::OperationResponse(r) => r,
            WorkerMessage::ProtocolError(err) => {
                return Err(PythonRuntimeError::new(
                    map_worker_error_code(&err.code),
                    err.message,
                    err.retryable,
                    None,
                ));
            }
            other => {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    format!("Expected OperationResponse, got {}", other.kind_name()),
                    false,
                    None,
                ));
            }
        };

        if op_resp.verification_level >= VerificationLevel::WorkflowVerified {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN,
                format!(
                    "Worker attempted forbidden verification level {:?}",
                    op_resp.verification_level
                ),
                false,
                None,
            ));
        }

        if op_resp.state == OperationState::Failed {
            let err = op_resp.error.ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    "Worker reported Failed state without error payload",
                    false,
                    None,
                )
            })?;
            return Err(PythonRuntimeError::new(
                map_worker_error_code(&err.code),
                err.message,
                err.retryable,
                None,
            ));
        }

        let data_val = if !op_resp.output_artifacts.is_empty() {
            if self.negotiated_minor < 1 {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                    "v1.0 worker cannot return output_artifacts",
                    false,
                    None,
                ));
            }
            let session = transport_session.as_ref().ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    "Worker emitted output_artifacts without an active host staging session",
                    false,
                    None,
                )
            })?;
            let bytes = session
                .read_verified_output_bytes(&op_resp.output_artifacts[0])
                .map_err(map_transport_error)?;
            serde_json::from_slice::<Value>(&bytes).map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    format!("Failed to decode offloaded output artifact JSON: {}", e),
                    false,
                    None,
                )
            })?
        } else {
            op_resp.data.ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    "Successful OperationResponse missing 'data' payload",
                    false,
                    None,
                )
            })?
        };
        if let Some(session) = transport_session.take() {
            let _ = session.cleanup();
        }

        let py_resp: PythonWorkerResponse = serde_json::from_value(data_val).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!("Failed to decode cemp.python.worker.v1 response: {}", e),
                false,
                None,
            )
        })?;

        let verification_state = py_resp.validate_against_request(&req_id, operation_id)?;
        if py_resp.status != PythonWorkerResponseStatus::Success {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Python operation reported non-success status",
                false,
                None,
            ));
        }

        let result_val = py_resp.result.ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                "PythonWorkerResponse missing 'result' object",
                false,
                None,
            )
        })?;

        let (stderr_lines, stderr_truncated) = self.stderr_buffer.tail_since(stderr_start_len);

        Ok(PythonWorkerExecutionResult {
            worker_id: self.worker_id.clone(),
            operation_id: operation_id.to_string(),
            request_id: req_id,
            correlation_id: corr_id,
            worker_ipc_operation_id: ipc_op_id,
            verification_state,
            adapter_verification_level: verification_state.to_adapter_verification_level(),
            result: result_val,
            diagnostics: py_resp.diagnostics,
            provenance: py_resp.provenance,
            stderr_lines,
            stderr_truncated,
            duration_ms: start.elapsed().as_millis() as u64,
            reused_worker: false,
            python_handshake: self.python_handshake.clone(),
        })
    }

    /// Attempts graceful JSON-RPC ShutdownRequest followed by bounded wait and forced kill fallback.
    pub async fn shutdown(mut self, timeout_ms: u64) -> Result<(), PythonRuntimeError> {
        let corr_id = format!("corr-shut-{}", Uuid::new_v4().simple());
        let shut = WorkerMessageEnvelope::new(
            &corr_id,
            None,
            WorkerMessage::ShutdownRequest(ShutdownRequestPayload {
                reason: "Host requested shutdown".to_string(),
                grace_period_ms: timeout_ms,
            }),
        );
        let _ = self.write_envelope(&shut).await;
        drop(self.stdin.take());

        let grace = Duration::from_millis(timeout_ms);
        let _ = tokio::time::timeout(grace, async {
            let _ = self.read_bounded_line().await;
            let _ = self.child.wait().await;
        })
        .await;

        self.force_kill().await;
        Ok(())
    }

    pub async fn force_kill(&mut self) {
        drop(self.stdin.take());
        if let Some(guard) = self.containment.take() {
            let _ = guard.terminate();
        }
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
        if let Some(handle) = self.stderr_task.take() {
            handle.abort();
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn python_handshake(&self) -> &Value {
        &self.python_handshake
    }

    pub fn effective_capabilities(&self) -> &[String] {
        &self.effective_capabilities
    }

    fn recent_stderr_summary(&self) -> String {
        let lines = self.stderr_buffer.tail();
        if !lines.is_empty() {
            let tail: Vec<&str> = lines.iter().rev().take(3).map(|s| s.as_str()).collect();
            return format!("; stderr tail: {}", tail.join(" | "));
        }
        String::new()
    }

    async fn write_envelope(
        &mut self,
        env: &WorkerMessageEnvelope,
    ) -> Result<(), PythonRuntimeError> {
        let frame = env.to_jsonl_frame(self.max_frame_bytes).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Failed to serialize IPC frame: {}", e),
                false,
                None,
            )
        })?;
        let stdin = self.stdin.as_mut().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                "Worker stdin pipe is closed",
                true,
                None,
            )
        })?;
        stdin.write_all(frame.as_bytes()).await.map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                format!("Failed writing to worker stdin: {}", e),
                true,
                None,
            )
        })?;
        stdin.flush().await.map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                format!("Failed flushing worker stdin: {}", e),
                true,
                None,
            )
        })?;
        Ok(())
    }

    async fn read_bounded_line(&mut self) -> Result<Option<String>, PythonRuntimeError> {
        match shared_read_bounded_line(&mut self.stdout_reader, self.max_frame_bytes)
            .await
            .map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROCESS_CRASHED,
                    format!("Failed reading worker stdout: {}", e),
                    true,
                    None,
                )
            })? {
            BoundedLineRead::Eof => Ok(None),
            BoundedLineRead::Oversized(_) => Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_OUTPUT_TOO_LARGE,
                format!(
                    "Python worker stdout frame exceeded limit ({} bytes)",
                    self.max_frame_bytes
                ),
                false,
                None,
            )),
            BoundedLineRead::Line(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    "Python worker emitted non-UTF8 bytes on stdout",
                    false,
                    None,
                )
            }),
        }
    }

    fn parse_and_check_envelope(
        &self,
        raw_line: &str,
        limits: &PythonWorkerLimits,
        allow_extension_object: bool,
    ) -> Result<WorkerMessageEnvelope, PythonRuntimeError> {
        let val: Value =
            serde_json::from_str(raw_line.trim_end_matches(['\r', '\n'])).map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_MALFORMED_RESPONSE,
                    format!(
                        "Malformed JSON frame from Python worker '{}': {}",
                        self.worker_id, e
                    ),
                    false,
                    None,
                )
            })?;
        check_json_bounds(&val, limits)?;
        let _ = allow_extension_object;
        let supported = vec![PYTHON_WORKER_PROTOCOL_VERSION.to_string()];
        WorkerMessageEnvelope::from_jsonl_frame(raw_line, self.max_frame_bytes, &supported).map_err(
            |e| {
                let code = if e.to_string().contains("verification level") {
                    codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN
                } else if e.to_string().contains("Incompatible")
                    || e.to_string().contains("protocol")
                {
                    codes::ERR_PYTHON_PROTOCOL_MISMATCH
                } else {
                    codes::ERR_PYTHON_MALFORMED_RESPONSE
                };
                PythonRuntimeError::new(code, e.to_string(), false, None)
            },
        )
    }
}

fn map_transport_error(err: ArtifactTransportError) -> PythonRuntimeError {
    let code = match &err {
        ArtifactTransportError::ContainmentViolation { .. } => {
            codes::ERR_PYTHON_PATH_POLICY_VIOLATION
        }
        ArtifactTransportError::SizeLimitExceeded { .. } => codes::ERR_PYTHON_OUTPUT_TOO_LARGE,
        _ => codes::ERR_PYTHON_MALFORMED_RESPONSE,
    };
    PythonRuntimeError::new(code, err.to_string(), false, None)
}

fn map_worker_error_code(raw: &str) -> &'static str {
    match raw {
        "ERR_DEPENDENCY_MISSING" => codes::ERR_PYTHON_DEPENDENCY_MISSING,
        "ERR_OPERATION_NOT_REGISTERED" => codes::ERR_PYTHON_OPERATION_NOT_REGISTERED,
        "ERR_INVALID_REQUEST_PAYLOAD" => codes::ERR_PYTHON_REQUEST_INVALID,
        "ERR_NUMERICAL_INPUT_INVALID" => codes::ERR_PYTHON_REQUEST_INVALID,
        "ERR_PROTOCOL_VALIDATION" | "ERR_UNSUPPORTED_MESSAGE_KIND" | "ERR_INVALID_ENVELOPE" => {
            codes::ERR_PYTHON_MALFORMED_RESPONSE
        }
        "ERR_SINGULAR_SYSTEM"
        | "ERR_SOLVER_NONFINITE"
        | "ERR_RESIDUAL_NONFINITE"
        | "ERR_RESIDUAL_TOLERANCE_EXCEEDED" => codes::ERR_PYTHON_REQUEST_INVALID,
        _ => codes::ERR_PYTHON_PROCESS_CRASHED,
    }
}

struct WorkerSlot {
    process: Option<PythonWorkerProcess>,
    supervision: ConvergedWorkerSlotState,
}

impl WorkerSlot {
    fn new(worker_id: &str, max_restarts: u32) -> Self {
        let policy = if max_restarts == 0 {
            WorkerRestartPolicy::Never
        } else {
            WorkerRestartPolicy::Bounded {
                max_restarts: max_restarts.clamp(1, 10),
                initial_backoff_ms: 5,
                max_backoff_ms: 50,
            }
        };
        Self {
            process: None,
            supervision: ConvergedWorkerSlotState::new(worker_id, policy),
        }
    }
}

/// Thread-safe orchestrator managing Python discovery, trusted registration, warm/fresh worker
/// execution, health tracking, concurrency bounds, and graceful shutdown.
pub struct PythonWorkerManager {
    config: PythonRuntimeConfig,
    registry: PythonWorkerRegistry,
    cached_runtime: Mutex<Option<PythonRuntimeInfo>>,
    workers: std::sync::Mutex<BTreeMap<String, Arc<Mutex<WorkerSlot>>>>,
    op_semaphore: Arc<Semaphore>,
    active_workers_count: Arc<AtomicUsize>,
    shutting_down: AtomicBool,
    audit_log: WorkerAuditLog,
}

impl PythonWorkerManager {
    pub fn new(
        config: PythonRuntimeConfig,
        registry: PythonWorkerRegistry,
    ) -> Result<Self, PythonRuntimeError> {
        config.limits.validate()?;
        let op_permits = config.limits.max_concurrent_operations;
        let max_restarts = config.limits.max_restarts_before_unhealthy;
        let mut workers = BTreeMap::new();
        for manifest in registry.list_manifests(None, false) {
            workers.insert(
                manifest.worker_id.clone(),
                Arc::new(Mutex::new(WorkerSlot::new(
                    &manifest.worker_id,
                    max_restarts,
                ))),
            );
        }
        Ok(Self {
            config,
            registry,
            cached_runtime: Mutex::new(None),
            workers: std::sync::Mutex::new(workers),
            op_semaphore: Arc::new(Semaphore::new(op_permits)),
            active_workers_count: Arc::new(AtomicUsize::new(0)),
            shutting_down: AtomicBool::new(false),
            audit_log: WorkerAuditLog::with_capacity(AUDIT_LOG_CAPACITY),
        })
    }

    pub fn effective_staging_root(&self) -> PathBuf {
        self.config
            .artifact_staging_root
            .clone()
            .unwrap_or_else(|| self.config.worker_root.join(".cemp-staging"))
    }

    pub fn audit_snapshot(&self) -> Vec<WorkerAuditEvent> {
        self.audit_log.snapshot()
    }

    pub async fn worker_lifecycle_state(&self, worker_id: &str) -> Option<WorkerLifecycleState> {
        let slot_arc = {
            let guard = self.workers.lock().expect("workers lock");
            guard.get(worker_id).cloned()
        }?;
        let guard = slot_arc.lock().await;
        Some(guard.supervision.lifecycle_state)
    }

    pub fn with_default_registry(config: PythonRuntimeConfig) -> Result<Self, PythonRuntimeError> {
        let registry = PythonWorkerRegistry::with_builtin_workers()?;
        Self::new(config, registry)
    }

    pub fn config(&self) -> &PythonRuntimeConfig {
        &self.config
    }

    pub fn registry(&self) -> &PythonWorkerRegistry {
        &self.registry
    }

    /// Discovers or returns cached Python runtime environment info without crashing if Python is missing.
    pub async fn inspect_runtime(&self, refresh: bool) -> PythonRuntimeInfo {
        let mut guard = self.cached_runtime.lock().await;
        if refresh || guard.is_none() {
            let discovered = InterpreterDiscovery::discover(&self.config).await;
            *guard = Some(discovered.clone());
            discovered
        } else {
            guard.as_ref().expect("checked is_none").clone()
        }
    }

    /// Lists worker manifests merged with live dependency availability from the discovered runtime.
    pub async fn list_manifests(
        &self,
        refresh: bool,
    ) -> (PythonRuntimeInfo, Vec<PythonWorkerManifest>) {
        let info = self.inspect_runtime(refresh).await;
        let pkgs = info.selected_interpreter.as_ref().map(|i| &i.packages);
        let manifests = self.registry.list_manifests(pkgs, info.available);
        (info, manifests)
    }

    /// Executes a registered Python operation through a warm or fresh worker process.
    pub async fn execute(
        &self,
        operation_id: &str,
        payload: Value,
    ) -> Result<PythonWorkerExecutionResult, PythonRuntimeError> {
        self.execute_with_lifecycle(operation_id, payload, None)
            .await
    }

    /// Executes a registered Python operation with an explicit lifecycle override (`Fresh` or `Reuse`).
    pub async fn execute_with_lifecycle(
        &self,
        operation_id: &str,
        payload: Value,
        lifecycle_override: Option<WorkerLifecycleMode>,
    ) -> Result<PythonWorkerExecutionResult, PythonRuntimeError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_EXECUTION_DISABLED,
                "Python worker manager is shutting down",
                false,
                None,
            ));
        }

        if !self.config.allow_execution {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_EXECUTION_DISABLED,
                "Python worker execution is disabled by host runtime policy",
                false,
                None,
            ));
        }

        // Security defense-in-depth: forbid client-supplied interpreter/script overrides.
        reject_client_override_fields(&payload)?;

        // Resolve operation & enforce static whitelist.
        let (worker_spec, op_spec) = self.registry.resolve_operation(operation_id)?;
        let op_capability = op_spec.to_capability_contract();

        // Enforce JSON depth, and inline collection/string limits when payload fits inline.
        let approx_json_len = serde_json::to_vec(&payload).map(|b| b.len()).unwrap_or(0);
        if approx_json_len <= ArtifactStagingConfig::default().inline_offload_threshold_bytes {
            check_json_bounds(&payload, &self.config.limits)?;
        } else {
            crate::protocol::check_json_depth_only(&payload, self.config.limits.max_json_depth)?;
        }

        // Rust-authoritative domain/unit pre-validation for typed contracts.
        prevalidate_operation_payload(operation_id, &payload)?;

        // Bounded concurrency check (non-blocking fail-fast on saturation).
        let _permit: OwnedSemaphorePermit = Arc::clone(&self.op_semaphore)
            .try_acquire_owned()
            .map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED,
                    format!(
                        "Python operation concurrency limit ({}) exceeded",
                        self.config.limits.max_concurrent_operations
                    ),
                    true,
                    Some("Retry after in-flight Python computations complete."),
                )
            })?;

        let runtime_info = self.inspect_runtime(false).await;
        if !runtime_info.worker_root_exists {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                "Python worker package directory does not exist",
                false,
                None,
            ));
        }
        let interpreter = runtime_info.selected_interpreter.ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_INTERPRETER_NOT_FOUND,
                "No compatible Python interpreter (>=3.12, <3.16) discovered on host",
                false,
                Some(
                    "Run `uv sync` in workers/python-runtime or configure CEMP_PYTHON_EXECUTABLE.",
                ),
            )
        })?;

        verify_worker_tree_containment(
            &self.config.worker_root,
            self.config.expected_worker_sha256.as_ref(),
        )?;

        let staging_root = self.effective_staging_root();
        let effective_mode = lifecycle_override.unwrap_or(worker_spec.lifecycle_mode);
        if effective_mode == WorkerLifecycleMode::FreshProcessPerOperation {
            let current = self.active_workers_count.fetch_add(1, Ordering::SeqCst) + 1;
            if current > self.config.limits.max_concurrent_workers {
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED,
                    format!(
                        "Maximum concurrent Python worker processes ({}) exceeded",
                        self.config.limits.max_concurrent_workers
                    ),
                    true,
                    None,
                ));
            }
            let proc_res = PythonWorkerProcess::spawn_and_handshake(
                &interpreter,
                worker_spec,
                &self.config.worker_root,
                &self.config.limits,
            )
            .await;
            let res = match proc_res {
                Ok(mut proc) => {
                    let mut hs_ev = WorkerAuditEvent::new(
                        WorkerAuditEventKind::HandshakeCompleted,
                        &worker_spec.worker_id,
                    );
                    hs_ev.detail =
                        Some("Fresh Python worker started and completed handshake".into());
                    self.audit_log.record(hs_ev);

                    let exec_res = proc
                        .execute_operation_with_staging(
                            operation_id,
                            payload,
                            &self.config.limits,
                            Some(&staging_root),
                        )
                        .await;
                    let mut cap_ev = WorkerAuditEvent::new(
                        WorkerAuditEventKind::CapabilityExecution,
                        &worker_spec.worker_id,
                    );
                    cap_ev.capability_id = Some(operation_id.to_string());
                    match &exec_res {
                        Ok(ok) => {
                            cap_ev.operation_id = Some(ok.worker_ipc_operation_id.clone());
                            cap_ev.correlation_id = Some(ok.correlation_id.clone());
                            cap_ev.duration_ms = Some(ok.duration_ms);
                            cap_ev.outcome_state = Some("Succeeded".into());
                        }
                        Err(err) => {
                            cap_ev.error_code = Some(err.code.clone());
                            cap_ev.outcome_state = Some("Failed".into());
                            cap_ev.detail = Some(err.message.clone());
                        }
                    }
                    self.audit_log.record(cap_ev);
                    let _ = proc.shutdown(self.config.limits.shutdown_timeout_ms).await;
                    exec_res
                }
                Err(err) => {
                    let mut ev = WorkerAuditEvent::new(
                        WorkerAuditEventKind::HandshakeFailed,
                        &worker_spec.worker_id,
                    );
                    ev.error_code = Some(err.code.clone());
                    ev.detail = Some(err.message.clone());
                    self.audit_log.record(ev);
                    Err(err)
                }
            };
            self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
            return res;
        }

        // ReuseWarmWorker path converged onto ConvergedWorkerSlotState & WorkerRestartPolicy
        let slot_arc = self.get_or_create_slot(&worker_spec.worker_id);
        let mut slot = slot_arc.lock().await;
        if let Some(unrec_op_id) = &slot.supervision.unreconciled_operation_id {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                format!(
                    "Python worker '{}' requires reconciliation for operation '{}' before executing new operations",
                    worker_spec.worker_id, unrec_op_id
                ),
                false,
                Some("Reconcile the uncertain operation before restarting or reusing this worker."),
            ));
        }
        if slot.supervision.lifecycle_state == WorkerLifecycleState::Faulted {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                format!(
                    "Python worker '{}' exceeded max restarts ({}) and is Faulted",
                    worker_spec.worker_id, self.config.limits.max_restarts_before_unhealthy
                ),
                false,
                Some("Inspect diagnostics or reset/restart the runtime manager."),
            ));
        }

        let mut reused = false;
        let need_spawn = if let Some(p) = slot.process.as_mut() {
            if p.is_alive() {
                reused = true;
                false
            } else {
                let tail = p.stderr_buffer.tail();
                if let Some(mut dead) = slot.process.take() {
                    dead.force_kill().await;
                }
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                slot.supervision.record_crash(
                    None,
                    None,
                    None,
                    None,
                    "Warm Python worker exited unexpectedly before reuse",
                    tail,
                    &self.audit_log,
                );

                match slot.supervision.decide_restart(&self.audit_log) {
                    RestartDecision::Schedule { backoff_ms, .. } => {
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        true
                    }
                    RestartDecision::Exhausted { .. } => {
                        return Err(PythonRuntimeError::new(
                            codes::ERR_PYTHON_PROCESS_CRASHED,
                            format!(
                                "Python worker '{}' crashed repeatedly and is marked Faulted",
                                worker_spec.worker_id
                            ),
                            false,
                            None,
                        ));
                    }
                }
            }
        } else {
            true
        };

        if need_spawn {
            let active_now = self.active_workers_count.fetch_add(1, Ordering::SeqCst) + 1;
            if active_now > self.config.limits.max_concurrent_workers {
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED,
                    format!(
                        "Maximum concurrent Python worker processes ({}) exceeded",
                        self.config.limits.max_concurrent_workers
                    ),
                    true,
                    None,
                ));
            }
            let _ = slot
                .supervision
                .transition_to(WorkerLifecycleState::Starting);
            match PythonWorkerProcess::spawn_and_handshake(
                &interpreter,
                worker_spec,
                &self.config.worker_root,
                &self.config.limits,
            )
            .await
            {
                Ok(proc) => {
                    let _ = slot
                        .supervision
                        .transition_to(WorkerLifecycleState::Handshaking);
                    let _ = slot.supervision.transition_to(WorkerLifecycleState::Ready);
                    let mut hs_ev = WorkerAuditEvent::new(
                        WorkerAuditEventKind::HandshakeCompleted,
                        &worker_spec.worker_id,
                    );
                    hs_ev.detail = Some("Warm Python worker ready".into());
                    self.audit_log.record(hs_ev);
                    slot.process = Some(proc);
                }
                Err(err) => {
                    self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                    let _ = slot
                        .supervision
                        .transition_to(WorkerLifecycleState::Faulted);
                    slot.supervision.last_error = Some(err.message.clone());
                    let mut hs_ev = WorkerAuditEvent::new(
                        WorkerAuditEventKind::HandshakeFailed,
                        &worker_spec.worker_id,
                    );
                    hs_ev.error_code = Some(err.code.clone());
                    hs_ev.detail = Some(err.message.clone());
                    self.audit_log.record(hs_ev);
                    return Err(err);
                }
            }
        }

        let _ = slot.supervision.transition_to(WorkerLifecycleState::Busy);
        let proc = slot.process.as_mut().expect("spawned above");
        match proc
            .execute_operation_with_staging(
                operation_id,
                payload,
                &self.config.limits,
                Some(&staging_root),
            )
            .await
        {
            Ok(mut res) => {
                res.reused_worker = reused;
                slot.supervision.operations_executed += 1;
                slot.supervision.last_error = None;
                let _ = slot.supervision.transition_to(WorkerLifecycleState::Ready);
                let mut cap_ev = WorkerAuditEvent::new(
                    WorkerAuditEventKind::CapabilityExecution,
                    &worker_spec.worker_id,
                );
                cap_ev.operation_id = Some(res.worker_ipc_operation_id.clone());
                cap_ev.correlation_id = Some(res.correlation_id.clone());
                cap_ev.capability_id = Some(operation_id.to_string());
                cap_ev.duration_ms = Some(res.duration_ms);
                cap_ev.outcome_state = Some("Succeeded".into());
                self.audit_log.record(cap_ev);
                Ok(res)
            }
            Err(err) => {
                // On timeout/crash/protocol violation, terminate worker process cleanly so state is never reused corrupted.
                let is_fatal_process_err = matches!(
                    err.code.as_str(),
                    codes::ERR_PYTHON_EXECUTION_TIMEOUT
                        | codes::ERR_PYTHON_PROCESS_CRASHED
                        | codes::ERR_PYTHON_MALFORMED_RESPONSE
                        | codes::ERR_PYTHON_OUTPUT_TOO_LARGE
                        | codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN
                        | codes::ERR_PYTHON_PROTOCOL_MISMATCH
                );
                if is_fatal_process_err {
                    let tail = slot
                        .process
                        .as_ref()
                        .map(|p| p.stderr_buffer.tail())
                        .unwrap_or_default();
                    if let Some(mut bad) = slot.process.take() {
                        bad.force_kill().await;
                    }
                    self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                    let synthetic_op_id = format!("pyop-{}", Uuid::new_v4().simple());
                    if err.code == codes::ERR_PYTHON_EXECUTION_TIMEOUT {
                        let _ = slot.supervision.record_operation_timeout(
                            &synthetic_op_id,
                            &op_capability,
                            &self.audit_log,
                        );
                        let _ = slot.supervision.record_cancellation_outcome(
                            &synthetic_op_id,
                            &synthetic_op_id,
                            &op_capability,
                            false,
                            op_capability.timeout_produces_uncertainty(),
                            Some(err.message.clone()),
                            &self.audit_log,
                        );
                    } else {
                        let _ = slot.supervision.record_crash(
                            Some(&synthetic_op_id),
                            Some(&op_capability),
                            None,
                            None,
                            err.message.clone(),
                            tail,
                            &self.audit_log,
                        );
                    }
                    if slot.supervision.unreconciled_operation_id.is_none() {
                        match slot.supervision.decide_restart(&self.audit_log) {
                            RestartDecision::Schedule { .. } => {
                                let _ = slot
                                    .supervision
                                    .transition_to(WorkerLifecycleState::Stopped);
                            }
                            RestartDecision::Exhausted { .. } => {}
                        }
                    }
                } else {
                    let _ = slot.supervision.transition_to(WorkerLifecycleState::Ready);
                }
                slot.supervision.last_error = Some(err.message.clone());
                Err(err)
            }
        }
    }

    /// Typed convenience wrapper for evaluating `cemp.parametric.rectangular_section.v1`.
    pub async fn evaluate_parametric(
        &self,
        request: &ParametricModelRequest,
    ) -> Result<ParametricModelResult, PythonRuntimeError> {
        let payload = request.to_worker_payload()?;
        let exec = self.execute(&request.model_id, payload).await?;
        let mut parsed: ParametricModelResult = serde_json::from_value(json_merge_parametric(
            exec.result,
            exec.diagnostics,
            exec.provenance,
            exec.verification_state,
        ))
        .map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!("Failed to decode ParametricModelResult: {}", e),
                false,
                None,
            )
        })?;
        parsed.verification_state = exec.verification_state;
        Ok(parsed)
    }

    /// Typed convenience wrapper for `cemp.scientific.linear_system.solve.v1`.
    pub async fn solve_linear_system(
        &self,
        request: &LinearSystemSolveRequest,
    ) -> Result<LinearSystemSolveResult, PythonRuntimeError> {
        let payload = serde_json::to_value(request).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Failed to serialize LinearSystemSolveRequest: {}", e),
                false,
                None,
            )
        })?;
        let exec = self.execute(OP_LINEAR_SYSTEM_SOLVE, payload).await?;
        serde_json::from_value(exec.result).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                format!("Failed to decode LinearSystemSolveResult: {}", e),
                false,
                None,
            )
        })
    }

    /// Queries health across all registered Python workers.
    pub async fn all_worker_health(&self) -> Vec<PythonWorkerHealth> {
        let runtime_info = self.cached_runtime.lock().await.clone();
        let interp_ver = runtime_info.as_ref().and_then(|r| {
            r.selected_interpreter
                .as_ref()
                .map(|i| i.version.to_string())
        });
        let interp_profile = runtime_info
            .as_ref()
            .and_then(|r| r.selected_interpreter.as_ref().map(|i| i.profile));

        let slots: Vec<(String, Arc<Mutex<WorkerSlot>>)> = {
            let guard = self.workers.lock().expect("workers lock");
            guard
                .iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };

        let mut out = Vec::new();
        for (worker_id, slot_arc) in slots {
            let mut slot = slot_arc.lock().await;
            let (running, pid) = if let Some(p) = slot.process.as_mut() {
                if p.is_alive() {
                    (true, p.pid())
                } else {
                    (false, None)
                }
            } else {
                (false, None)
            };

            let status = if !self.config.allow_execution {
                WorkerProcessHealthState::Disabled
            } else if slot.supervision.lifecycle_state == WorkerLifecycleState::Faulted
                || slot.supervision.lifecycle_state == WorkerLifecycleState::ReconciliationRequired
            {
                WorkerProcessHealthState::Unhealthy
            } else if running {
                if slot.supervision.restart_count > 0 {
                    WorkerProcessHealthState::Degraded
                } else {
                    WorkerProcessHealthState::Healthy
                }
            } else if slot.supervision.last_error.is_some() {
                WorkerProcessHealthState::Degraded
            } else {
                WorkerProcessHealthState::NotRunning
            };

            out.push(PythonWorkerHealth {
                worker_id,
                status,
                running,
                pid,
                restart_count: slot.supervision.restart_count,
                operations_executed: slot.supervision.operations_executed,
                last_error: slot.supervision.last_error.clone(),
                interpreter_version: interp_ver.clone(),
                profile: interp_profile,
            });
        }
        out
    }

    /// Gracefully shuts down all active warm Python worker processes.
    pub async fn shutdown_all(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let slots: Vec<(String, Arc<Mutex<WorkerSlot>>)> = {
            let guard = self.workers.lock().expect("workers lock");
            guard
                .iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };
        for (_worker_id, slot_arc) in slots {
            let mut slot = slot_arc.lock().await;
            if let Some(proc) = slot.process.take() {
                let _ = slot.supervision.begin_shutdown();
                let _ = proc.shutdown(self.config.limits.shutdown_timeout_ms).await;
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                let _ = slot.supervision.complete_shutdown(
                    Some("PythonWorkerManager shutdown".into()),
                    &self.audit_log,
                );
            }
        }
        self.shutting_down.store(false, Ordering::SeqCst);
    }

    /// Manually resets a `Faulted` or `Stopped` worker slot through the shared supervisor.
    pub async fn reset_faulted_worker(&self, worker_id: &str) -> Result<(), PythonRuntimeError> {
        let slot_arc = {
            let guard = self.workers.lock().expect("workers lock");
            guard.get(worker_id).cloned()
        }
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Unknown Python worker '{}'", worker_id),
                false,
                None,
            )
        })?;
        let mut slot = slot_arc.lock().await;
        slot.supervision
            .reset_faulted(&self.audit_log)
            .map_err(|msg| {
                PythonRuntimeError::new(codes::ERR_PYTHON_PROCESS_CRASHED, msg, false, None)
            })
    }

    /// Resolves an unreconciled operation on a Python worker slot through the shared supervisor.
    pub async fn reconcile_operation(
        &self,
        worker_id: &str,
        operation_id: &str,
        resolved_state: OperationState,
        detail: impl Into<String>,
    ) -> Result<(), PythonRuntimeError> {
        let slot_arc = {
            let guard = self.workers.lock().expect("workers lock");
            guard.get(worker_id).cloned()
        }
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Unknown Python worker '{}'", worker_id),
                false,
                None,
            )
        })?;
        let mut slot = slot_arc.lock().await;
        let alive = slot.process.as_mut().is_some_and(|p| p.is_alive());
        slot.supervision.resolve_reconciliation(
            operation_id,
            resolved_state,
            None,
            None,
            alive,
            WorkerLifecycleState::Stopped,
            resolved_state.is_terminal_known(),
            Some(detail.into()),
            &self.audit_log,
        );
        Ok(())
    }

    pub async fn worker_supervision_snapshot(
        &self,
        worker_id: &str,
    ) -> Option<(WorkerLifecycleState, u32, Option<u64>, Option<String>)> {
        let slot_arc = {
            let guard = self.workers.lock().expect("workers lock");
            guard.get(worker_id).cloned()
        }?;
        let guard = slot_arc.lock().await;
        Some((
            guard.supervision.lifecycle_state,
            guard.supervision.restart_count,
            guard.supervision.last_backoff_ms,
            guard.supervision.unreconciled_operation_id.clone(),
        ))
    }

    fn get_or_create_slot(&self, worker_id: &str) -> Arc<Mutex<WorkerSlot>> {
        let mut guard = self.workers.lock().expect("workers lock");
        let max_restarts = self.config.limits.max_restarts_before_unhealthy;
        guard
            .entry(worker_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(WorkerSlot::new(worker_id, max_restarts))))
            .clone()
    }
}

fn json_merge_parametric(
    mut result: Value,
    diagnostics: Vec<PythonWorkerDiagnostic>,
    provenance: BTreeMap<String, Value>,
    verification_state: PythonVerificationState,
) -> Value {
    if let Some(obj) = result.as_object_mut() {
        obj.insert(
            "diagnostics".into(),
            serde_json::to_value(diagnostics).unwrap_or(Value::Array(vec![])),
        );
        obj.insert(
            "provenance".into(),
            serde_json::to_value(provenance).unwrap_or(Value::Object(Default::default())),
        );
        obj.insert(
            "verification_state".into(),
            serde_json::to_value(verification_state).unwrap_or(Value::String("Computed".into())),
        );
    }
    result
}

/// Rejects any attempt by a caller to inject arbitrary code, scripts, modules, or interpreter paths.
pub fn reject_client_override_fields(payload: &Value) -> Result<(), PythonRuntimeError> {
    if let Some(obj) = payload.as_object() {
        for forbidden in [
            "script",
            "code",
            "python_code",
            "eval",
            "exec",
            "module",
            "interpreter",
            "python_executable",
            "python_path",
            "command",
            "shell",
        ] {
            if obj.contains_key(forbidden) {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN,
                    format!(
                        "Client payload field '{}' is forbidden by Python runtime security policy",
                        forbidden
                    ),
                    false,
                    Some("Only registered deterministic operation parameters are permitted."),
                ));
            }
        }
    }
    Ok(())
}

fn prevalidate_operation_payload(
    operation_id: &str,
    payload: &Value,
) -> Result<(), PythonRuntimeError> {
    match operation_id {
        MODEL_ID_RECTANGULAR_SECTION => validate_rectangular_section_payload(payload),
        OP_LINEAR_SYSTEM_SOLVE => validate_linear_system_payload(payload),
        "cemp.runtime.health.v1" | "cemp.runtime.capabilities.v1" => {
            if !payload.is_object() {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    "Operation payload must be a JSON object",
                    false,
                    None,
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
