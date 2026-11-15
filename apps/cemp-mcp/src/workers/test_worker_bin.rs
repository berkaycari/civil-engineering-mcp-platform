//! Minimal, deterministic, cross-platform test worker fixture for CEMP M4 runtime tests.
//!
//! Strictly for protocol and runtime testing; never exposes arbitrary command or script execution.

use cemp_adapter_api::{
    ApplicationTarget, ArtifactFileRef, ArtifactTransportDirection, CancellationAckPayload,
    CapabilityContract, HealthResponsePayload, IdempotencyClassification, OperationProgressPayload,
    OperationState, OperationStatusResponsePayload, PermissionScope, PlatformConstraint,
    ProtocolVersion, ProtocolVersionRange, RetryClassification, ShutdownAckPayload,
    StructuredWorkerError, VerificationLevel, VersionedOperationResponse, WorkerDescriptor,
    WorkerHealthStatus, WorkerHelloPayload, WorkerMessage, WorkerMessageEnvelope, WorkerRuntime,
    WorkerStartupRequirements, DEFAULT_MAX_IPC_FRAME_BYTES,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

fn default_test_capabilities() -> Vec<CapabilityContract> {
    vec![
        CapabilityContract {
            id: "test.echo".into(),
            description: "Deterministic read-only echo test capability".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.test.echo.in.v1".into(),
            output_schema_id: "cemp.test.echo.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: "test.mutate".into(),
            description: "Deterministic approval-gated mutation test capability".into(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.test.mutate.in.v1".into(),
            output_schema_id: "cemp.test.mutate.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: "test.analyze".into(),
            description: "Deterministic analysis test capability".into(),
            required_permission: PermissionScope::AnalysisRun,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.test.analyze.in.v1".into(),
            output_schema_id: "cemp.test.analyze.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
    ]
}

fn build_descriptor(worker_id: &str) -> WorkerDescriptor {
    WorkerDescriptor {
        worker_id: worker_id.to_string(),
        display_name: "CEMP Deterministic Test Worker Fixture".into(),
        implementation_version: "0.4.0".into(),
        runtime: WorkerRuntime::Rust,
        target: ApplicationTarget::Generic,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        protocol_range: ProtocolVersionRange::new(1, 0, 1),
        startup_requirements: WorkerStartupRequirements {
            requires_installed_application: false,
            required_runtime_version: None,
            single_flight_only: true,
            max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        },
        capabilities: default_test_capabilities(),
        health: WorkerHealthStatus::Healthy {
            detail: Some("test fixture active".into()),
        },
    }
}

fn send_envelope(stdout: &mut impl Write, env: &WorkerMessageEnvelope) -> io::Result<()> {
    if let Ok(frame) = env.to_jsonl_frame(DEFAULT_MAX_IPC_FRAME_BYTES) {
        stdout.write_all(frame.as_bytes())?;
        stdout.flush()?;
    }
    Ok(())
}

struct RecordedOperation {
    capability_id: String,
    state: OperationState,
    evidence_sha256: Option<String>,
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut mode = "valid".to_string();
    let mut worker_id = "cemp-test-worker".to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" if i + 1 < args.len() => {
                mode = args[i + 1].clone();
                i += 2;
            }
            "--worker-id" if i + 1 < args.len() => {
                worker_id = args[i + 1].clone();
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    eprintln!("[cemp-test-worker] starting in mode={mode} worker_id={worker_id}");

    if mode == "startup_crash" {
        eprintln!("[cemp-test-worker] simulating immediate startup crash");
        std::process::exit(13);
    }

    if mode == "startup_hang" {
        std::thread::sleep(Duration::from_secs(60));
        return Ok(());
    }

    if mode == "noisy_stderr" {
        for idx in 0..500 {
            eprintln!("[cemp-test-worker] stderr diagnostic line {idx}");
        }
    }

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let mut stdout = io::stdout();
    let mut recorded_ops: BTreeMap<String, RecordedOperation> = BTreeMap::new();

    if mode == "unexpected_stdout" {
        writeln!(stdout, "UNEXPECTED_DEBUG_LOG_ON_STDOUT")?;
        stdout.flush()?;
    }

    while let Some(line_res) = lines.next() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }

        let incoming = match WorkerMessageEnvelope::from_jsonl_frame(
            &line,
            DEFAULT_MAX_IPC_FRAME_BYTES,
            &[],
        ) {
            Ok(env) => env,
            Err(err) => {
                let err_env = WorkerMessageEnvelope::new(
                    "corr-proto-err",
                    None,
                    WorkerMessage::ProtocolError(StructuredWorkerError::new(
                        "ERR_PROTOCOL_VALIDATION",
                        err.to_string(),
                    )),
                );
                send_envelope(&mut stdout, &err_env)?;
                continue;
            }
        };

        match incoming.message {
            WorkerMessage::HostHandshake(host_hs) => match mode.as_str() {
                "invalid_handshake_json" => {
                    writeln!(stdout, "{{malformed_handshake_json")?;
                    stdout.flush()?;
                    continue;
                }
                "oversized_handshake" => {
                    let big = "X".repeat(host_hs.max_frame_bytes + 512);
                    writeln!(stdout, "{{\"oversized\":\"{big}\"}}")?;
                    stdout.flush()?;
                    continue;
                }
                "incompatible_major" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.protocol_range = ProtocolVersionRange::new(99, 0, 0);
                    let mut env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    env.protocol_version = ProtocolVersion::new(99, 0);
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "incompatible_minor" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.protocol_range = ProtocolVersionRange::new(1, 5, 6);
                    let mut env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    env.protocol_version = ProtocolVersion::new(1, 5);
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "wrong_worker_id" => {
                    let desc = build_descriptor("spoofed-worker-id");
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "wrong_runtime_target" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.runtime = WorkerRuntime::Python;
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "duplicate_capability" => {
                    let mut desc = build_descriptor(&worker_id);
                    let dup = desc.capabilities[0].clone();
                    desc.capabilities.push(dup);
                    let raw = serde_json::json!({
                        "protocol_version": ProtocolVersion::current(),
                        "correlation_id": incoming.correlation_id,
                        "message": {
                            "kind": "worker_hello",
                            "body": {
                                "descriptor": desc,
                                "required_features": []
                            }
                        }
                    });
                    writeln!(stdout, "{raw}")?;
                    stdout.flush()?;
                    continue;
                }
                "unregistered_capability" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.capabilities.push(CapabilityContract {
                        id: "test.unregistered_admin".into(),
                        description: "Unregistered capability".into(),
                        required_permission: PermissionScope::ReadOnly,
                        requires_approval: false,
                        supports_preview: false,
                        input_schema_id: "cemp.test.unreg.in.v1".into(),
                        output_schema_id: "cemp.test.unreg.out.v1".into(),
                        idempotency: IdempotencyClassification::IdempotentReadOnly,
                        retry_policy: RetryClassification::NeverRetryAutomatically,
                        platform_constraints: Vec::new(),
                    });
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "permission_escalation" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.capabilities[0].required_permission = PermissionScope::Destructive;
                    desc.capabilities[0].requires_approval = true;
                    desc.capabilities[0].idempotency =
                        IdempotencyClassification::NonIdempotentMutation;
                    desc.capabilities[0].retry_policy =
                        RetryClassification::NeverRetryAutomatically;
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "unknown_required_feature" => {
                    let desc = build_descriptor(&worker_id);
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: vec!["quantum.teleport.v1".into()],
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                "v1_0_only" => {
                    let mut desc = build_descriptor(&worker_id);
                    desc.protocol_range = ProtocolVersionRange::new(1, 0, 0);
                    let mut env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    env.protocol_version = ProtocolVersion::new(1, 0);
                    send_envelope(&mut stdout, &env)?;
                    continue;
                }
                _ => {
                    let desc = build_descriptor(&worker_id);
                    let env = WorkerMessageEnvelope::new(
                        incoming.correlation_id,
                        None,
                        WorkerMessage::WorkerHello(WorkerHelloPayload {
                            descriptor: desc,
                            required_features: Vec::new(),
                        }),
                    );
                    send_envelope(&mut stdout, &env)?;
                }
            },
            WorkerMessage::HostHandshakeResponse(_) => {
                // Handshake completed
            }
            WorkerMessage::HandshakeRejection(_) => {
                break;
            }
            WorkerMessage::HealthQuery(_) => {
                let env = WorkerMessageEnvelope::new(
                    incoming.correlation_id,
                    None,
                    WorkerMessage::HealthResponse(HealthResponsePayload {
                        worker_id: worker_id.clone(),
                        health: WorkerHealthStatus::Healthy {
                            detail: Some("healthy".into()),
                        },
                        active_operations: 0,
                    }),
                );
                send_envelope(&mut stdout, &env)?;
            }
            WorkerMessage::OperationRequest(req) => {
                let op_id = incoming
                    .operation_id
                    .clone()
                    .unwrap_or_else(|| "missing-op".into());
                let effective_payload = if let (Some(root), Some(in_ref)) =
                    (req.artifact_root.as_deref(), req.input_artifacts.first())
                {
                    let bytes = std::fs::read(Path::new(root).join(&in_ref.relative_path))?;
                    serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("failed to parse staged input artifact: {e}"),
                        )
                    })?
                } else {
                    req.payload.clone()
                };
                let action = effective_payload
                    .get("behavior")
                    .and_then(|v| v.as_str())
                    .unwrap_or("normal");

                match action {
                    "crash" => {
                        eprintln!("[cemp-test-worker] crashing during operation {op_id}");
                        std::process::exit(42);
                    }
                    "malformed_json" => {
                        writeln!(stdout, "{{malformed_operation_response")?;
                        stdout.flush()?;
                    }
                    "oversized_frame" => {
                        let huge = "A".repeat(DEFAULT_MAX_IPC_FRAME_BYTES + 1024);
                        writeln!(stdout, "{{\"huge\":\"{huge}\"}}")?;
                        stdout.flush()?;
                    }
                    "wrong_correlation_id" => {
                        let env = WorkerMessageEnvelope::new(
                            "mismatched-correlation-999",
                            Some(op_id),
                            WorkerMessage::OperationResponse(VersionedOperationResponse {
                                capability_id: req.capability_id,
                                state: OperationState::Succeeded,
                                data: Some(serde_json::json!({ "ok": true })),
                                error: None,
                                warnings: Vec::new(),
                                verification_level: VerificationLevel::ContractVerified,
                                evidence_sha256: None,
                                output_artifacts: Vec::new(),
                            }),
                        );
                        send_envelope(&mut stdout, &env)?;
                    }
                    "duplicate_response" => {
                        let env = WorkerMessageEnvelope::new(
                            incoming.correlation_id.clone(),
                            Some(op_id),
                            WorkerMessage::OperationResponse(VersionedOperationResponse {
                                capability_id: req.capability_id,
                                state: OperationState::Succeeded,
                                data: Some(serde_json::json!({ "ok": 1 })),
                                error: None,
                                warnings: Vec::new(),
                                verification_level: VerificationLevel::ContractVerified,
                                evidence_sha256: None,
                                output_artifacts: Vec::new(),
                            }),
                        );
                        send_envelope(&mut stdout, &env)?;
                        send_envelope(&mut stdout, &env)?;
                    }
                    "worker_error" => {
                        let env = WorkerMessageEnvelope::new(
                            incoming.correlation_id,
                            Some(op_id.clone()),
                            WorkerMessage::OperationResponse(VersionedOperationResponse {
                                capability_id: req.capability_id.clone(),
                                state: OperationState::Failed,
                                data: None,
                                error: Some(StructuredWorkerError::new(
                                    "ERR_DOMAIN_VALIDATION",
                                    "Simulated worker domain error",
                                )),
                                warnings: vec!["Check input parameters".into()],
                                verification_level: VerificationLevel::ApiSuccess,
                                evidence_sha256: None,
                                output_artifacts: Vec::new(),
                            }),
                        );
                        recorded_ops.insert(
                            op_id,
                            RecordedOperation {
                                capability_id: req.capability_id,
                                state: OperationState::Failed,
                                evidence_sha256: None,
                            },
                        );
                        send_envelope(&mut stdout, &env)?;
                    }
                    "delay_ack_cancel" | "delay_uncertain_cancel" => {
                        let uncertain = action == "delay_uncertain_cancel";
                        // Record initial state in case reconciled later
                        recorded_ops.insert(
                            op_id.clone(),
                            RecordedOperation {
                                capability_id: req.capability_id.clone(),
                                state: if uncertain {
                                    OperationState::ReconciliationRequired
                                } else {
                                    OperationState::Cancelled
                                },
                                evidence_sha256: None,
                            },
                        );
                        // Wait for next line on stdin (expected to be CancellationRequest)
                        if let Some(Ok(cancel_line)) = lines.next() {
                            if let Ok(cancel_env) = WorkerMessageEnvelope::from_jsonl_frame(
                                &cancel_line,
                                DEFAULT_MAX_IPC_FRAME_BYTES,
                                &[],
                            ) {
                                if matches!(
                                    cancel_env.message,
                                    WorkerMessage::CancellationRequest(_)
                                ) {
                                    let ack_env = WorkerMessageEnvelope::new(
                                        cancel_env.correlation_id,
                                        cancel_env.operation_id,
                                        WorkerMessage::CancellationAck(CancellationAckPayload {
                                            state: if uncertain {
                                                OperationState::Uncertain
                                            } else {
                                                OperationState::Cancelled
                                            },
                                            external_side_effects_possible: uncertain,
                                            detail: Some(
                                                "Cancellation processed by fixture".into(),
                                            ),
                                        }),
                                    );
                                    send_envelope(&mut stdout, &ack_env)?;
                                }
                            }
                        }
                    }
                    "delay_ignore_cancel" => {
                        // Sleep longer than operation + cancellation grace so host must terminate worker
                        std::thread::sleep(Duration::from_secs(30));
                    }
                    "reconcile_preset_succeeded" => {
                        // Simulate a mutation that completed internally just before timeout!
                        let digest =
                            "a1b2c3d4e5f60123456789abcdefa1b2c3d4e5f60123456789abcdef01234567"
                                .to_string();
                        recorded_ops.insert(
                            op_id.clone(),
                            RecordedOperation {
                                capability_id: req.capability_id.clone(),
                                state: OperationState::Succeeded,
                                evidence_sha256: Some(digest),
                            },
                        );
                        // Wait for CancellationRequest and reply Uncertain so the operation stays alive in worker for reconciliation!
                        if let Some(Ok(cancel_line)) = lines.next() {
                            if let Ok(cancel_env) = WorkerMessageEnvelope::from_jsonl_frame(
                                &cancel_line,
                                DEFAULT_MAX_IPC_FRAME_BYTES,
                                &[],
                            ) {
                                if matches!(
                                    cancel_env.message,
                                    WorkerMessage::CancellationRequest(_)
                                ) {
                                    let ack_env = WorkerMessageEnvelope::new(
                                        cancel_env.correlation_id,
                                        cancel_env.operation_id,
                                        WorkerMessage::CancellationAck(CancellationAckPayload {
                                            state: OperationState::Uncertain,
                                            external_side_effects_possible: true,
                                            detail: Some(
                                                "Operation outcome uncertain at cancel time; query status to reconcile"
                                                    .into(),
                                            ),
                                        }),
                                    );
                                    send_envelope(&mut stdout, &ack_env)?;
                                }
                            }
                        }
                    }
                    "inspect_env" => {
                        let var_name = req
                            .payload
                            .get("env_var")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let val = std::env::var(var_name).ok();
                        let env = WorkerMessageEnvelope::new(
                            incoming.correlation_id,
                            Some(op_id),
                            WorkerMessage::OperationResponse(VersionedOperationResponse {
                                capability_id: req.capability_id,
                                state: OperationState::Succeeded,
                                data: Some(serde_json::json!({
                                    "env_var": var_name,
                                    "value": val,
                                })),
                                error: None,
                                warnings: Vec::new(),
                                verification_level: VerificationLevel::ContractVerified,
                                evidence_sha256: None,
                                output_artifacts: Vec::new(),
                            }),
                        );
                        send_envelope(&mut stdout, &env)?;
                    }
                    "corrupt_output_artifact" => {
                        if let (Some(root), Some(slot)) =
                            (req.artifact_root.as_deref(), req.output_slots.first())
                        {
                            let out_bytes = br#"{"corrupt":true}"#;
                            std::fs::write(Path::new(root).join(&slot.relative_path), out_bytes)?;
                            let artifact_ref = ArtifactFileRef {
                                artifact_id: slot.artifact_id.clone(),
                                media_type: slot.media_type.clone(),
                                relative_path: slot.relative_path.clone(),
                                byte_length: out_bytes.len() as u64,
                                sha256: "0".repeat(64),
                                direction: ArtifactTransportDirection::WorkerOutputToHost,
                                request_operation_id: op_id.clone(),
                            };
                            let env = WorkerMessageEnvelope::new(
                                incoming.correlation_id,
                                Some(op_id),
                                WorkerMessage::OperationResponse(VersionedOperationResponse {
                                    capability_id: req.capability_id,
                                    state: OperationState::Succeeded,
                                    data: None,
                                    error: None,
                                    warnings: Vec::new(),
                                    verification_level: VerificationLevel::ContractVerified,
                                    evidence_sha256: None,
                                    output_artifacts: vec![artifact_ref],
                                }),
                            );
                            send_envelope(&mut stdout, &env)?;
                        }
                    }
                    _ => {
                        if effective_payload
                            .get("emit_progress")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false)
                        {
                            let prog = WorkerMessageEnvelope::new(
                                incoming.correlation_id.clone(),
                                Some(op_id.clone()),
                                WorkerMessage::OperationProgress(OperationProgressPayload {
                                    capability_id: req.capability_id.clone(),
                                    state: OperationState::Running,
                                    percent_complete: Some(50),
                                    message: "Halfway complete".into(),
                                }),
                            );
                            send_envelope(&mut stdout, &prog)?;
                        }

                        let evidence = if req.capability_id == "test.mutate" {
                            Some(
                                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
                                    .to_string(),
                            )
                        } else {
                            None
                        };

                        recorded_ops.insert(
                            op_id.clone(),
                            RecordedOperation {
                                capability_id: req.capability_id.clone(),
                                state: OperationState::Succeeded,
                                evidence_sha256: evidence.clone(),
                            },
                        );

                        let response_json = serde_json::json!({
                            "echo": effective_payload,
                        });
                        let response_bytes = serde_json::to_vec(&response_json)
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                        let offload_response = (!req.input_artifacts.is_empty()
                            || response_bytes.len() > 64 * 1024)
                            && req.artifact_root.is_some()
                            && !req.output_slots.is_empty();

                        let (data, output_artifacts) = if offload_response {
                            let root = req.artifact_root.as_deref().unwrap();
                            let slot = &req.output_slots[0];
                            std::fs::write(
                                Path::new(root).join(&slot.relative_path),
                                &response_bytes,
                            )?;
                            let digest = hex::encode(Sha256::digest(&response_bytes));
                            let artifact_ref = ArtifactFileRef {
                                artifact_id: slot.artifact_id.clone(),
                                media_type: slot.media_type.clone(),
                                relative_path: slot.relative_path.clone(),
                                byte_length: response_bytes.len() as u64,
                                sha256: digest,
                                direction: ArtifactTransportDirection::WorkerOutputToHost,
                                request_operation_id: op_id.clone(),
                            };
                            (None, vec![artifact_ref])
                        } else {
                            (Some(response_json), Vec::new())
                        };

                        let env = WorkerMessageEnvelope::new(
                            incoming.correlation_id,
                            Some(op_id),
                            WorkerMessage::OperationResponse(VersionedOperationResponse {
                                capability_id: req.capability_id,
                                state: OperationState::Succeeded,
                                data,
                                error: None,
                                warnings: Vec::new(),
                                verification_level: VerificationLevel::ContractVerified,
                                evidence_sha256: evidence,
                                output_artifacts,
                            }),
                        );
                        send_envelope(&mut stdout, &env)?;
                    }
                }
            }
            WorkerMessage::OperationStatusQuery(query) => {
                let op_id = incoming
                    .operation_id
                    .clone()
                    .unwrap_or_else(|| "missing-op".into());
                let resp_payload = if let Some(rec) = recorded_ops.get(&op_id) {
                    OperationStatusResponsePayload {
                        capability_id: rec.capability_id.clone(),
                        state: rec.state,
                        verification_level: if rec.state == OperationState::Succeeded {
                            VerificationLevel::ContractVerified
                        } else {
                            VerificationLevel::Called
                        },
                        evidence_sha256: rec.evidence_sha256.clone(),
                        detail: Some("Reconciled from worker operation log".into()),
                    }
                } else {
                    OperationStatusResponsePayload {
                        capability_id: query.capability_id,
                        state: OperationState::Uncertain,
                        verification_level: VerificationLevel::Called,
                        evidence_sha256: None,
                        detail: Some(
                            "Operation ID not found in worker log; outcome remains uncertain"
                                .into(),
                        ),
                    }
                };
                let env = WorkerMessageEnvelope::new(
                    incoming.correlation_id,
                    Some(op_id),
                    WorkerMessage::OperationStatusResponse(resp_payload),
                );
                send_envelope(&mut stdout, &env)?;
            }
            WorkerMessage::CancellationRequest(_) => {
                let env = WorkerMessageEnvelope::new(
                    incoming.correlation_id,
                    incoming.operation_id,
                    WorkerMessage::CancellationAck(CancellationAckPayload {
                        state: OperationState::Cancelled,
                        external_side_effects_possible: false,
                        detail: Some("Cancelled idle operation".into()),
                    }),
                );
                send_envelope(&mut stdout, &env)?;
            }
            WorkerMessage::ShutdownRequest(_) => {
                if mode == "ignore_shutdown" {
                    eprintln!("[cemp-test-worker] ignoring shutdown request");
                    std::thread::sleep(Duration::from_secs(30));
                    break;
                }
                eprintln!("[cemp-test-worker] acknowledging graceful shutdown");
                let ack = WorkerMessageEnvelope::new(
                    incoming.correlation_id,
                    None,
                    WorkerMessage::ShutdownAck(ShutdownAckPayload {
                        worker_id: worker_id.clone(),
                        clean_exit: true,
                    }),
                );
                send_envelope(&mut stdout, &ack)?;
                break;
            }
            _ => {}
        }
    }

    Ok(())
}
