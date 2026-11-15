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
use cemp_adapter_api::{
    negotiate_capabilities, negotiate_protocol_version, prepare_std_command,
    HandshakeRejectionPayload, HealthQueryPayload, HostHandshakePayload,
    HostHandshakeResponsePayload, OperationContext, OperationDeadline, OperationState,
    PermissionContext, PermissionScope, PlatformConstraint, ProcessContainmentGuard,
    ProtocolVersionRange, ShutdownRequestPayload, VerificationLevel, VersionedOperationRequest,
    WorkerMessage, WorkerMessageEnvelope,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use uuid::Uuid;

const MAX_STDERR_LINES: usize = 200;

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

#[derive(Debug, Default)]
struct StderrBuffer {
    lines: VecDeque<String>,
    total_bytes: usize,
    truncated: bool,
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

/// Active supervised Python child process communicating over `cemp.worker.ipc` v1.0 NDJSON.
pub struct PythonWorkerProcess {
    pub worker_id: String,
    child: Child,
    containment: Option<ProcessContainmentGuard>,
    stdin: Option<ChildStdin>,
    stdout_reader: BufReader<ChildStdout>,
    stderr_task: Option<JoinHandle<()>>,
    stderr_state: Arc<StdMutex<StderrBuffer>>,
    max_frame_bytes: usize,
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

        let stderr_state = Arc::new(StdMutex::new(StderrBuffer::default()));
        let stderr_state_clone = Arc::clone(&stderr_state);
        let max_stderr_bytes = limits.max_stderr_bytes;

        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let cleaned = sanitize_secrets(line.trim_end_matches(['\r', '\n']));
                        if cleaned.is_empty() {
                            continue;
                        }
                        if let Ok(mut guard) = stderr_state_clone.lock() {
                            if guard.total_bytes + cleaned.len() > max_stderr_bytes {
                                guard.truncated = true;
                            } else {
                                guard.total_bytes += cleaned.len();
                                if guard.lines.len() >= MAX_STDERR_LINES {
                                    guard.lines.pop_front();
                                }
                                guard.lines.push_back(cleaned);
                            }
                        }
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
            stderr_state,
            max_frame_bytes: limits.max_frame_bytes,
            python_handshake: Value::Null,
            effective_capabilities: Vec::new(),
        };

        let startup_timeout = Duration::from_millis(limits.startup_timeout_ms);
        match tokio::time::timeout(startup_timeout, proc.perform_handshake(worker_spec, limits))
            .await
        {
            Ok(Ok(())) => Ok(proc),
            Ok(Err(err)) => {
                proc.force_kill().await;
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
                supported_features: Vec::new(),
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
            let stderr_summary = self.recent_stderr_summary();
            PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_STARTUP_FAILED,
                format!(
                    "Python worker '{}' closed stdout before WorkerHello{}",
                    worker_spec.worker_id, stderr_summary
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

        let negotiation = negotiate_protocol_version(
            &ProtocolVersionRange::current_host_range(),
            &hello.descriptor.protocol_range,
            &[],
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
                payload: py_req_val,
            }),
        );

        let stderr_start_len = self.stderr_state.lock().map(|g| g.lines.len()).unwrap_or(0);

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

        let data_val = op_resp.data.ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                "Successful OperationResponse missing 'data' payload",
                false,
                None,
            )
        })?;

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

        let (stderr_lines, stderr_truncated) = self
            .stderr_state
            .lock()
            .map(|g| {
                let slice: Vec<String> = g.lines.iter().skip(stderr_start_len).cloned().collect();
                (slice, g.truncated)
            })
            .unwrap_or_default();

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
        if let Ok(guard) = self.stderr_state.lock() {
            if !guard.lines.is_empty() {
                let tail: Vec<&str> = guard
                    .lines
                    .iter()
                    .rev()
                    .take(3)
                    .map(|s| s.as_str())
                    .collect();
                return format!("; stderr tail: {}", tail.join(" | "));
            }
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
        let mut buf = Vec::new();
        loop {
            let chunk = self.stdout_reader.fill_buf().await.map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROCESS_CRASHED,
                    format!("Failed reading worker stdout: {}", e),
                    true,
                    None,
                )
            })?;
            if chunk.is_empty() {
                if buf.is_empty() {
                    return Ok(None);
                }
                break;
            }
            if let Some(pos) = chunk.iter().position(|b| *b == b'\n') {
                let take = pos + 1;
                if buf.len() + take > self.max_frame_bytes {
                    self.stdout_reader.consume(take);
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_OUTPUT_TOO_LARGE,
                        format!(
                            "Python worker stdout frame exceeded limit ({} bytes)",
                            self.max_frame_bytes
                        ),
                        false,
                        None,
                    ));
                }
                buf.extend_from_slice(&chunk[..take]);
                self.stdout_reader.consume(take);
                break;
            } else {
                let len = chunk.len();
                if buf.len() + len > self.max_frame_bytes {
                    self.stdout_reader.consume(len);
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_OUTPUT_TOO_LARGE,
                        format!(
                            "Python worker stdout frame exceeded limit ({} bytes)",
                            self.max_frame_bytes
                        ),
                        false,
                        None,
                    ));
                }
                buf.extend_from_slice(chunk);
                self.stdout_reader.consume(len);
            }
        }

        String::from_utf8(buf).map(Some).map_err(|_| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_MALFORMED_RESPONSE,
                "Python worker emitted non-UTF8 bytes on stdout",
                false,
                None,
            )
        })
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

#[derive(Default)]
struct WorkerSlot {
    process: Option<PythonWorkerProcess>,
    restart_count: u32,
    operations_executed: u64,
    last_error: Option<String>,
    disabled_unhealthy: bool,
}

/// Thread-safe orchestrator managing Python discovery, trusted registration, warm/fresh worker
/// execution, health tracking, concurrency bounds, and graceful shutdown.
pub struct PythonWorkerManager {
    config: PythonRuntimeConfig,
    registry: PythonWorkerRegistry,
    cached_runtime: Mutex<Option<PythonRuntimeInfo>>,
    workers: StdMutex<BTreeMap<String, Arc<Mutex<WorkerSlot>>>>,
    op_semaphore: Arc<Semaphore>,
    active_workers_count: Arc<AtomicUsize>,
    shutting_down: AtomicBool,
}

impl PythonWorkerManager {
    pub fn new(
        config: PythonRuntimeConfig,
        registry: PythonWorkerRegistry,
    ) -> Result<Self, PythonRuntimeError> {
        config.limits.validate()?;
        let op_permits = config.limits.max_concurrent_operations;
        let mut workers = BTreeMap::new();
        for manifest in registry.list_manifests(None, false) {
            workers.insert(
                manifest.worker_id,
                Arc::new(Mutex::new(WorkerSlot::default())),
            );
        }
        Ok(Self {
            config,
            registry,
            cached_runtime: Mutex::new(None),
            workers: StdMutex::new(workers),
            op_semaphore: Arc::new(Semaphore::new(op_permits)),
            active_workers_count: Arc::new(AtomicUsize::new(0)),
            shutting_down: AtomicBool::new(false),
        })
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
        let (worker_spec, _op_spec) = self.registry.resolve_operation(operation_id)?;

        // Enforce JSON depth, collection length, and string length limits.
        check_json_bounds(&payload, &self.config.limits)?;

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
                "No compatible Python interpreter (>=3.12, <3.14) discovered on host",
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
                    let exec_res = proc
                        .execute_operation(operation_id, payload, &self.config.limits)
                        .await;
                    let _ = proc.shutdown(self.config.limits.shutdown_timeout_ms).await;
                    exec_res
                }
                Err(e) => Err(e),
            };
            self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
            return res;
        }

        // ReuseWarmWorker path
        let slot_arc = self.get_or_create_slot(&worker_spec.worker_id);
        let mut slot = slot_arc.lock().await;
        if slot.disabled_unhealthy {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROCESS_CRASHED,
                format!(
                    "Python worker '{}' exceeded max restarts ({}) and is unhealthy",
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
                if let Some(mut dead) = slot.process.take() {
                    dead.force_kill().await;
                }
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                slot.restart_count += 1;
                if slot.restart_count > self.config.limits.max_restarts_before_unhealthy {
                    slot.disabled_unhealthy = true;
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_PROCESS_CRASHED,
                        format!(
                            "Python worker '{}' crashed repeatedly and is marked unhealthy",
                            worker_spec.worker_id
                        ),
                        false,
                        None,
                    ));
                }
                true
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
            match PythonWorkerProcess::spawn_and_handshake(
                &interpreter,
                worker_spec,
                &self.config.worker_root,
                &self.config.limits,
            )
            .await
            {
                Ok(proc) => {
                    slot.process = Some(proc);
                }
                Err(err) => {
                    self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                    slot.last_error = Some(err.message.clone());
                    return Err(err);
                }
            }
        }

        let proc = slot.process.as_mut().expect("spawned above");
        match proc
            .execute_operation(operation_id, payload, &self.config.limits)
            .await
        {
            Ok(mut res) => {
                res.reused_worker = reused;
                slot.operations_executed += 1;
                slot.last_error = None;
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
                    if let Some(mut bad) = slot.process.take() {
                        bad.force_kill().await;
                    }
                    self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
                }
                slot.last_error = Some(err.message.clone());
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
            } else if slot.disabled_unhealthy {
                WorkerProcessHealthState::Unhealthy
            } else if running {
                if slot.restart_count > 0 {
                    WorkerProcessHealthState::Degraded
                } else {
                    WorkerProcessHealthState::Healthy
                }
            } else if slot.last_error.is_some() {
                WorkerProcessHealthState::Degraded
            } else {
                WorkerProcessHealthState::NotRunning
            };

            out.push(PythonWorkerHealth {
                worker_id,
                status,
                running,
                pid,
                restart_count: slot.restart_count,
                operations_executed: slot.operations_executed,
                last_error: slot.last_error.clone(),
                interpreter_version: interp_ver.clone(),
                profile: interp_profile,
            });
        }
        out
    }

    /// Gracefully shuts down all active warm Python worker processes.
    pub async fn shutdown_all(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let slots: Vec<Arc<Mutex<WorkerSlot>>> = {
            let guard = self.workers.lock().expect("workers lock");
            guard.values().cloned().collect()
        };
        for slot_arc in slots {
            let mut slot = slot_arc.lock().await;
            if let Some(proc) = slot.process.take() {
                let _ = proc.shutdown(self.config.limits.shutdown_timeout_ms).await;
                self.active_workers_count.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.shutting_down.store(false, Ordering::SeqCst);
    }

    fn get_or_create_slot(&self, worker_id: &str) -> Arc<Mutex<WorkerSlot>> {
        let mut guard = self.workers.lock().expect("workers lock");
        guard
            .entry(worker_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(WorkerSlot::default())))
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
