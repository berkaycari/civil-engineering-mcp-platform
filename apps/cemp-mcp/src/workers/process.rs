//! Worker process launcher, stdio pipe draining, bounded JSONL frame reader,
//! graceful shutdown, forced termination, and exit-status capture (M4.2).

use crate::workers::audit::{WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog};
use crate::workers::registry::{ResolvedWorkerLaunchSpec, WorkerRegistry, WorkerRegistryError};
use cemp_adapter_api::{
    prepare_std_command, ProcessContainmentGuard, ProtocolValidationError, ShutdownRequestPayload,
    WorkerMessage, WorkerMessageEnvelope,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Maximum length in bytes of a single captured stderr diagnostic line.
const MAX_STDERR_LINE_BYTES: usize = 4096;

#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerProcessError {
    #[error("Registry error: {0}")]
    Registry(#[from] WorkerRegistryError),

    #[error("Protocol error: {0}")]
    Protocol(#[from] ProtocolValidationError),

    #[error("Failed to spawn worker '{worker_id}': {reason}")]
    SpawnFailed { worker_id: String, reason: String },

    #[error("Worker '{worker_id}' stdin pipe is closed or unavailable: {reason}")]
    StdinWriteFailed { worker_id: String, reason: String },

    #[error("Worker '{worker_id}' exited unexpectedly (exit_code={exit_code:?})")]
    UnexpectedExit {
        worker_id: String,
        exit_code: Option<i32>,
    },

    #[error("Worker '{worker_id}' process operation failed: {reason}")]
    ProcessIo { worker_id: String, reason: String },
}

/// Captured exit status of a reaped worker process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerExitStatus {
    pub exit_code: Option<i32>,
    pub success: bool,
    pub forced_kill: bool,
}

/// Events emitted by the bounded stdout JSON Lines reader task.
#[derive(Debug, Clone, PartialEq)]
pub enum StdoutFrameEvent {
    Frame(Box<WorkerMessageEnvelope>),
    ProtocolError(ProtocolValidationError),
    Eof,
    IoError(String),
}

/// Active OS child process handle with bounded stdout/stderr drain tasks.
pub struct ManagedWorkerProcess {
    launch_spec: ResolvedWorkerLaunchSpec,
    child: Child,
    containment: Option<ProcessContainmentGuard>,
    stdin: Option<ChildStdin>,
    stdout_rx: mpsc::Receiver<StdoutFrameEvent>,
    stdout_task: Option<JoinHandle<()>>,
    stderr_task: Option<JoinHandle<()>>,
    stderr_buffer: Arc<Mutex<VecDeque<String>>>,
    reaped_status: Option<WorkerExitStatus>,
    audit_log: WorkerAuditLog,
}

impl ManagedWorkerProcess {
    /// Spawns a worker strictly by its registered ID in `WorkerRegistry`.
    pub fn spawn_from_registry(
        registry: &WorkerRegistry,
        worker_id: &str,
    ) -> Result<Self, WorkerProcessError> {
        let resolved = registry.resolve_launch_spec(worker_id)?;
        Self::spawn_resolved(resolved, registry.audit_log().clone())
    }

    /// Spawns a worker from a pre-validated `ResolvedWorkerLaunchSpec`.
    pub fn spawn_resolved(
        launch_spec: ResolvedWorkerLaunchSpec,
        audit_log: WorkerAuditLog,
    ) -> Result<Self, WorkerProcessError> {
        let worker_id = launch_spec.worker_id.clone();

        // Direct process execution without any shell interpolation:
        let mut cmd = tokio::process::Command::new(&launch_spec.canonical_executable);
        cmd.args(&launch_spec.fixed_args)
            .current_dir(&launch_spec.canonical_working_dir)
            .env_clear()
            .envs(&launch_spec.isolated_env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        prepare_std_command(cmd.as_std_mut());

        let mut child = cmd.spawn().map_err(|e| {
            let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::WorkerStartup, &worker_id);
            ev.error_code = Some("ERR_SPAWN_FAILED".into());
            ev.detail = Some(e.to_string());
            audit_log.record(ev);
            WorkerProcessError::SpawnFailed {
                worker_id: worker_id.clone(),
                reason: e.to_string(),
            }
        })?;

        #[cfg(windows)]
        let raw_handle = child.raw_handle();
        #[cfg(not(windows))]
        let raw_handle: Option<*mut std::ffi::c_void> = None;
        // SAFETY: `raw_handle` is borrowed from `child` immediately after `spawn`.
        let containment =
            unsafe { ProcessContainmentGuard::attach_process(child.id(), raw_handle) }.map_err(
                |e| {
                    let mut ev =
                        WorkerAuditEvent::new(WorkerAuditEventKind::WorkerStartup, &worker_id);
                    ev.error_code = Some("ERR_SPAWN_CONTAINMENT_FAILED".into());
                    ev.detail = Some(e.to_string());
                    audit_log.record(ev);
                    let _ = child.start_kill();
                    WorkerProcessError::SpawnFailed {
                        worker_id: worker_id.clone(),
                        reason: format!("failed to attach OS process-tree containment: {e}"),
                    }
                },
            )?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| WorkerProcessError::SpawnFailed {
                worker_id: worker_id.clone(),
                reason: "failed to capture child stdin pipe".into(),
            })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkerProcessError::SpawnFailed {
                worker_id: worker_id.clone(),
                reason: "failed to capture child stdout pipe".into(),
            })?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| WorkerProcessError::SpawnFailed {
                worker_id: worker_id.clone(),
                reason: "failed to capture child stderr pipe".into(),
            })?;

        let (stdout_tx, stdout_rx) = mpsc::channel(64);
        let max_frame_bytes = launch_spec.max_frame_bytes;

        let stdout_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(&mut reader, max_frame_bytes).await {
                    Ok(BoundedLineRead::Eof) => {
                        let _ = stdout_tx.send(StdoutFrameEvent::Eof).await;
                        break;
                    }
                    Ok(BoundedLineRead::Line(bytes)) => {
                        let event = match std::str::from_utf8(&bytes) {
                            Ok(line_str) => match WorkerMessageEnvelope::from_jsonl_frame(
                                line_str,
                                max_frame_bytes,
                                &[],
                            ) {
                                Ok(env) => StdoutFrameEvent::Frame(Box::new(env)),
                                Err(err) => StdoutFrameEvent::ProtocolError(err),
                            },
                            Err(utf8_err) => StdoutFrameEvent::ProtocolError(
                                ProtocolValidationError::MalformedJson(format!(
                                    "invalid UTF-8 on worker stdout: {utf8_err}"
                                )),
                            ),
                        };
                        if stdout_tx.send(event).await.is_err() {
                            break;
                        }
                    }
                    Ok(BoundedLineRead::Oversized(actual_bytes)) => {
                        let _ = stdout_tx
                            .send(StdoutFrameEvent::ProtocolError(
                                ProtocolValidationError::FrameTooLarge {
                                    actual_bytes,
                                    max_bytes: max_frame_bytes,
                                },
                            ))
                            .await;
                    }
                    Err(io_err) => {
                        let _ = stdout_tx
                            .send(StdoutFrameEvent::IoError(io_err.to_string()))
                            .await;
                        break;
                    }
                }
            }
        });

        let max_stderr_lines = launch_spec.max_stderr_lines;
        let stderr_buffer = Arc::new(Mutex::new(VecDeque::with_capacity(max_stderr_lines)));
        let stderr_buf_clone = stderr_buffer.clone();

        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            loop {
                match read_bounded_line(&mut reader, MAX_STDERR_LINE_BYTES).await {
                    Ok(BoundedLineRead::Eof) | Err(_) => break,
                    Ok(BoundedLineRead::Line(bytes)) => {
                        let text = String::from_utf8_lossy(&bytes)
                            .trim_end_matches(['\r', '\n'])
                            .to_string();
                        if !text.is_empty() {
                            if let Ok(mut guard) = stderr_buf_clone.lock() {
                                if guard.len() >= max_stderr_lines {
                                    guard.pop_front();
                                }
                                guard.push_back(text);
                            }
                        }
                    }
                    Ok(BoundedLineRead::Oversized(len)) => {
                        if let Ok(mut guard) = stderr_buf_clone.lock() {
                            if guard.len() >= max_stderr_lines {
                                guard.pop_front();
                            }
                            guard.push_back(format!(
                                "[stderr line truncated: {len} bytes exceeded {MAX_STDERR_LINE_BYTES}]"
                            ));
                        }
                    }
                }
            }
        });

        let mut startup_event =
            WorkerAuditEvent::new(WorkerAuditEventKind::WorkerStartup, &worker_id);
        startup_event.detail = Some("Worker process spawned".into());
        audit_log.record(startup_event);

        Ok(Self {
            launch_spec,
            child,
            containment: Some(containment),
            stdin: Some(stdin),
            stdout_rx,
            stdout_task: Some(stdout_task),
            stderr_task: Some(stderr_task),
            stderr_buffer,
            reaped_status: None,
            audit_log,
        })
    }

    pub fn worker_id(&self) -> &str {
        &self.launch_spec.worker_id
    }

    pub fn launch_spec(&self) -> &ResolvedWorkerLaunchSpec {
        &self.launch_spec
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Returns a snapshot of captured stderr lines (ring-buffered).
    pub fn stderr_tail(&self) -> Vec<String> {
        match self.stderr_buffer.lock() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Serializes and writes a single JSON Lines message envelope to the worker's stdin.
    pub async fn send_envelope(
        &mut self,
        envelope: &WorkerMessageEnvelope,
    ) -> Result<(), WorkerProcessError> {
        let frame = envelope.to_jsonl_frame(self.launch_spec.max_frame_bytes)?;
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| WorkerProcessError::StdinWriteFailed {
                worker_id: self.launch_spec.worker_id.clone(),
                reason: "stdin already closed".into(),
            })?;
        stdin.write_all(frame.as_bytes()).await.map_err(|e| {
            WorkerProcessError::StdinWriteFailed {
                worker_id: self.launch_spec.worker_id.clone(),
                reason: e.to_string(),
            }
        })?;
        stdin
            .flush()
            .await
            .map_err(|e| WorkerProcessError::StdinWriteFailed {
                worker_id: self.launch_spec.worker_id.clone(),
                reason: e.to_string(),
            })?;
        Ok(())
    }

    /// Receives the next frame or EOF/error event from the worker's stdout task.
    pub async fn recv_frame(&mut self) -> StdoutFrameEvent {
        self.stdout_rx.recv().await.unwrap_or(StdoutFrameEvent::Eof)
    }

    /// Non-blocking check for whether the child process has exited.
    pub fn try_check_exit(&mut self) -> Result<Option<WorkerExitStatus>, WorkerProcessError> {
        if let Some(status) = &self.reaped_status {
            return Ok(Some(status.clone()));
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                let exit = WorkerExitStatus {
                    exit_code: status.code(),
                    success: status.success(),
                    forced_kill: false,
                };
                self.reaped_status = Some(exit.clone());
                Ok(Some(exit))
            }
            Ok(None) => Ok(None),
            Err(e) => Err(WorkerProcessError::ProcessIo {
                worker_id: self.launch_spec.worker_id.clone(),
                reason: e.to_string(),
            }),
        }
    }

    /// Initiates a bounded graceful shutdown, falling back to forced kill + reap if the
    /// worker does not exit within `graceful_shutdown_timeout_ms`.
    pub async fn graceful_shutdown(
        &mut self,
        correlation_id: &str,
        reason: &str,
    ) -> Result<WorkerExitStatus, WorkerProcessError> {
        let start = Instant::now();
        let grace_ms = self.launch_spec.graceful_shutdown_timeout_ms;
        let grace_duration = Duration::from_millis(grace_ms);

        if let Some(already_exited) = self.try_check_exit()? {
            self.drain_io_tasks().await;
            return Ok(already_exited);
        }

        let shutdown_env = WorkerMessageEnvelope::new(
            correlation_id,
            None,
            WorkerMessage::ShutdownRequest(ShutdownRequestPayload {
                reason: reason.to_string(),
                grace_period_ms: grace_ms,
            }),
        );

        // Best-effort send of ShutdownRequest; if stdin is already broken, proceed to wait/kill
        let _ = self.send_envelope(&shutdown_env).await;
        // Close stdin after sending shutdown request so EOF-driven workers also exit cleanly
        self.stdin.take();

        let wait_result = tokio::time::timeout(grace_duration, async {
            // Drain stdout while waiting for ShutdownAck or Eof
            while let Some(ev) = self.stdout_rx.recv().await {
                match ev {
                    StdoutFrameEvent::Frame(env)
                        if matches!(env.message, WorkerMessage::ShutdownAck(_)) =>
                    {
                        break;
                    }
                    StdoutFrameEvent::Eof | StdoutFrameEvent::IoError(_) => break,
                    _ => {}
                }
            }
            self.child.wait().await
        })
        .await;

        let exit_status = match wait_result {
            Ok(Ok(status)) => {
                if let Some(guard) = self.containment.take() {
                    let _ = guard.terminate();
                }
                let exit = WorkerExitStatus {
                    exit_code: status.code(),
                    success: status.success(),
                    forced_kill: false,
                };
                self.reaped_status = Some(exit.clone());
                self.drain_io_tasks().await;
                exit
            }
            Ok(Err(e)) => {
                return Err(WorkerProcessError::ProcessIo {
                    worker_id: self.launch_spec.worker_id.clone(),
                    reason: e.to_string(),
                });
            }
            Err(_timeout) => {
                // Grace period elapsed: force kill and reap
                self.force_kill_and_reap().await?
            }
        };

        let mut audit =
            WorkerAuditEvent::new(WorkerAuditEventKind::WorkerShutdown, self.worker_id());
        audit.correlation_id = Some(correlation_id.to_string());
        audit.duration_ms = Some(start.elapsed().as_millis() as u64);
        audit.detail = Some(format!(
            "exit_code={:?}, forced_kill={}",
            exit_status.exit_code, exit_status.forced_kill
        ));
        self.audit_log.record(audit);

        Ok(exit_status)
    }

    /// Immediately terminates the worker process, reaps its exit status, and drains pipe tasks.
    pub async fn force_kill_and_reap(&mut self) -> Result<WorkerExitStatus, WorkerProcessError> {
        self.stdin.take();

        if let Some(already) = self.reaped_status.clone() {
            self.drain_io_tasks().await;
            return Ok(already);
        }

        if let Some(guard) = self.containment.take() {
            let _ = guard.terminate();
        }
        let _ = self.child.kill().await;
        let status = self
            .child
            .wait()
            .await
            .map_err(|e| WorkerProcessError::ProcessIo {
                worker_id: self.launch_spec.worker_id.clone(),
                reason: e.to_string(),
            })?;

        let exit = WorkerExitStatus {
            exit_code: status.code(),
            success: false,
            forced_kill: true,
        };
        self.reaped_status = Some(exit.clone());
        self.drain_io_tasks().await;
        Ok(exit)
    }

    async fn drain_io_tasks(&mut self) {
        if let Some(handle) = self.stdout_task.take() {
            let _ = tokio::time::timeout(Duration::from_millis(250), handle).await;
        }
        if let Some(handle) = self.stderr_task.take() {
            let _ = tokio::time::timeout(Duration::from_millis(250), handle).await;
        }
    }
}

enum BoundedLineRead {
    Line(Vec<u8>),
    Oversized(usize),
    Eof,
}

/// Reads a single `\n`-terminated line from `reader`, capping allocation at `max_bytes + 1`.
/// If a line exceeds `max_bytes`, drains the remainder of the line without buffering it
/// and returns `BoundedLineRead::Oversized(total_bytes_in_line)`.
async fn read_bounded_line<R: tokio::io::AsyncBufRead + Unpin>(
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
