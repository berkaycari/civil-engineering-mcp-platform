use cemp_adapter_api::*;

#[test]
fn test_verification_level_hierarchy() {
    assert!(VerificationLevel::Discovered > VerificationLevel::Documented);
    assert!(VerificationLevel::ApiSuccess > VerificationLevel::Called);
    assert!(VerificationLevel::ContractVerified > VerificationLevel::ApiSuccess);
    assert!(VerificationLevel::WorkflowVerified > VerificationLevel::ContractVerified);
    assert!(VerificationLevel::EngineeringChecked > VerificationLevel::WorkflowVerified);
}

#[test]
fn test_operation_result_timeout_handling() {
    let result: OperationResult<()> = OperationResult::timeout_uncertain();
    assert_eq!(result.status, OperationStatus::UncertainTimeout);
    assert_eq!(result.verification_level, VerificationLevel::Called);
    assert!(result.warnings.iter().any(|w| w.contains("reconciliation")));
}

#[test]
fn test_multi_language_adapter_contract_serialization() {
    let contract = AdapterContract {
        name: "cemp-sap2000-dotnet".into(),
        version: "0.1.0".into(),
        runtime: WorkerRuntime::DotNet,
        target: ApplicationTarget::Sap2000 {
            version_hint: Some("26.0".into()),
        },
        supported_platforms: vec!["windows".into()],
        capabilities: vec![
            Capability {
                name: "sap.model.inspect".into(),
                description: "Inspect joints, frames, materials and loads".into(),
                permission: PermissionScope::ReadOnly,
                requires_approval: false,
                supports_preview: false,
            },
            Capability {
                name: "sap.model.create_beam".into(),
                description: "Define beam geometry and boundary conditions".into(),
                permission: PermissionScope::MutationApply,
                requires_approval: true,
                supports_preview: true,
            },
        ],
    };

    let json = serde_json::to_string(&contract).unwrap();
    let deserialized: AdapterContract = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.name, "cemp-sap2000-dotnet");
    assert_eq!(deserialized.runtime, WorkerRuntime::DotNet);
    assert_eq!(deserialized.capabilities.len(), 2);
}

#[test]
fn test_worker_ipc_protocol_roundtrip() {
    let req = WorkerRequest {
        correlation_id: "REQ-001".into(),
        capability: "calc.frame_analysis".into(),
        permission: PermissionScope::AnalysisRun,
        revision_precondition: Some(1),
        timeout_ms: 5000,
        payload: serde_json::json!({
            "beam_length_mm": 6000.0,
            "load_kn": 25.0
        }),
    };

    let req_json = serde_json::to_string(&req).unwrap();
    let deserialized_req: WorkerRequest = serde_json::from_str(&req_json).unwrap();
    assert_eq!(deserialized_req.correlation_id, "REQ-001");

    let resp = WorkerResponse {
        correlation_id: "REQ-001".into(),
        status: OperationStatus::Success,
        data: Some(serde_json::json!({
            "max_moment_knm": 37.5,
            "reaction_kn": 12.5
        })),
        error_code: None,
        error_message: None,
        warnings: vec![],
        verification_level: VerificationLevel::ContractVerified,
        evidence_sha256: Some(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
        ),
    };

    let resp_json = serde_json::to_string(&resp).unwrap();
    let deserialized_resp: WorkerResponse = serde_json::from_str(&resp_json).unwrap();
    assert_eq!(deserialized_resp.status, OperationStatus::Success);
    assert_eq!(
        deserialized_resp.verification_level,
        VerificationLevel::ContractVerified
    );
}

// =============================================================================
// M4.1 — Versioned Adapter Contract and Worker Protocol Tests
// =============================================================================

fn sample_read_capability() -> CapabilityContract {
    CapabilityContract {
        id: "sap.model.inspect".into(),
        description: "Inspect structural model joints and frames".into(),
        required_permission: PermissionScope::ReadOnly,
        requires_approval: false,
        supports_preview: false,
        input_schema_id: "cemp.schema.sap.inspect.in.v1".into(),
        output_schema_id: "cemp.schema.sap.inspect.out.v1".into(),
        idempotency: IdempotencyClassification::IdempotentReadOnly,
        retry_policy: RetryClassification::SafeReadOnlyRetry,
        platform_constraints: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
    }
}

fn sample_mutation_capability() -> CapabilityContract {
    CapabilityContract {
        id: "sap.model.create_beam".into(),
        description: "Create structural beam element in model".into(),
        required_permission: PermissionScope::MutationApply,
        requires_approval: true,
        supports_preview: true,
        input_schema_id: "cemp.schema.sap.create_beam.in.v1".into(),
        output_schema_id: "cemp.schema.sap.create_beam.out.v1".into(),
        idempotency: IdempotencyClassification::NonIdempotentMutation,
        retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
        platform_constraints: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
    }
}

fn sample_worker_descriptor() -> WorkerDescriptor {
    WorkerDescriptor {
        worker_id: "cemp-sap2000-dotnet".into(),
        display_name: "CEMP SAP2000 .NET 8 Worker".into(),
        implementation_version: "0.4.0".into(),
        runtime: WorkerRuntime::DotNet,
        target: ApplicationTarget::Sap2000 {
            version_hint: Some("26.0".into()),
        },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        protocol_range: ProtocolVersionRange::new(1, 0, 2),
        startup_requirements: WorkerStartupRequirements {
            requires_installed_application: true,
            required_runtime_version: Some(".NET 8.0".into()),
            single_flight_only: true,
            max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        },
        capabilities: vec![sample_read_capability(), sample_mutation_capability()],
        health: WorkerHealthStatus::Healthy {
            detail: Some("CSI OAPI ready".into()),
        },
    }
}

#[test]
fn test_protocol_version_negotiation_and_rejection() {
    let host_range = ProtocolVersionRange::new(1, 0, 2);
    let worker_range = ProtocolVersionRange::new(1, 1, 3);

    // Compatible major=1, overlapping minor [1..=2] selects highest minor = 2
    let negotiated = negotiate_protocol_version(
        &host_range,
        &worker_range,
        &["cancel.v1".to_string(), "progress.v1".to_string()],
        &["cancel.v1".to_string()],
    )
    .unwrap();
    assert_eq!(negotiated.selected_version, ProtocolVersion::new(1, 2));
    assert_eq!(negotiated.enabled_features, vec!["cancel.v1".to_string()]);

    // Incompatible major version
    let bad_major = ProtocolVersionRange::new(2, 0, 0);
    assert_eq!(
        negotiate_protocol_version(&host_range, &bad_major, &[], &[]),
        Err(ProtocolValidationError::IncompatibleMajorVersion {
            host_major: 1,
            worker_major: 2
        })
    );

    // Non-overlapping minor version range
    let high_minor = ProtocolVersionRange::new(1, 3, 4);
    assert!(matches!(
        negotiate_protocol_version(&host_range, &high_minor, &[], &[]),
        Err(ProtocolValidationError::IncompatibleMinorVersionRange { .. })
    ));

    // Invalid protocol ID
    let mut bad_id = host_range.clone();
    bad_id.protocol_id = "other.protocol".into();
    assert_eq!(
        negotiate_protocol_version(&bad_id, &worker_range, &[], &[]),
        Err(ProtocolValidationError::InvalidProtocolId(
            "other.protocol".into()
        ))
    );

    // Unsupported required feature
    assert_eq!(
        negotiate_protocol_version(
            &host_range,
            &worker_range,
            &["cancel.v1".to_string()],
            &["streaming_binary.v1".to_string()]
        ),
        Err(ProtocolValidationError::UnsupportedRequiredFeature(
            "streaming_binary.v1".into()
        ))
    );
}

#[test]
fn test_capability_contract_validation_and_negotiation_intersection() {
    let read_cap = sample_read_capability();
    let mut mut_cap = sample_mutation_capability();
    assert!(read_cap.validate().is_ok());
    assert!(mut_cap.validate().is_ok());

    // MutationApply without requires_approval must be rejected
    mut_cap.requires_approval = false;
    assert!(matches!(
        mut_cap.validate(),
        Err(ProtocolValidationError::InvalidCapabilityContract { .. })
    ));

    // Non-ReadOnly claiming IdempotentReadOnly must be rejected
    let mut bad_idempotency = sample_mutation_capability();
    bad_idempotency.idempotency = IdempotencyClassification::IdempotentReadOnly;
    assert!(matches!(
        bad_idempotency.validate(),
        Err(ProtocolValidationError::InvalidCapabilityContract { .. })
    ));

    let win_x64 = PlatformConstraint::new(SupportedOs::Windows, SupportedArch::X86_64);
    let linux_x64 = PlatformConstraint::new(SupportedOs::Linux, SupportedArch::X86_64);

    let host_allowed = vec![sample_read_capability(), sample_mutation_capability()];
    let worker_advertised = vec![sample_read_capability()];

    // Intersection on Windows x64 -> only the advertised subset [sap.model.inspect]
    let effective = negotiate_capabilities(&host_allowed, &worker_advertised, win_x64).unwrap();
    assert_eq!(effective.len(), 1);
    assert_eq!(effective[0].id, "sap.model.inspect");

    // Intersection on Linux x64 -> empty because sap.model.inspect is Windows-constrained
    let effective_linux =
        negotiate_capabilities(&host_allowed, &worker_advertised, linux_x64).unwrap();
    assert!(effective_linux.is_empty());

    // Worker advertising unregistered capability -> rejected
    let mut extra_cap = sample_read_capability();
    extra_cap.id = "sap.model.delete_all".into();
    assert_eq!(
        negotiate_capabilities(&host_allowed, &[extra_cap], win_x64),
        Err(ProtocolValidationError::UnregisteredCapability(
            "sap.model.delete_all".into()
        ))
    );

    // Worker attempting permission escalation -> rejected
    let mut escalated = sample_read_capability();
    escalated.required_permission = PermissionScope::Destructive;
    escalated.requires_approval = true;
    escalated.idempotency = IdempotencyClassification::NonIdempotentMutation;
    escalated.retry_policy = RetryClassification::NeverRetryAutomatically;
    assert!(matches!(
        negotiate_capabilities(&host_allowed, &[escalated], win_x64),
        Err(ProtocolValidationError::CapabilityContractMismatch { .. })
    ));

    // Duplicate capabilities -> rejected
    assert_eq!(
        negotiate_capabilities(
            &host_allowed,
            &[sample_read_capability(), sample_read_capability()],
            win_x64
        ),
        Err(ProtocolValidationError::DuplicateCapability(
            "sap.model.inspect".into()
        ))
    );
}

#[test]
fn test_worker_descriptor_validation_blocks_invalid_target_platform() {
    let mut desc = sample_worker_descriptor();
    assert!(desc.validate().is_ok());

    // Live SAP2000 target claiming Linux support must fail validation
    desc.supported_platforms.push(PlatformConstraint::new(
        SupportedOs::Linux,
        SupportedArch::X86_64,
    ));
    assert!(matches!(
        desc.validate(),
        Err(ProtocolValidationError::InvalidWorkerDescriptor(_))
    ));
}

#[test]
fn test_all_message_envelopes_jsonl_roundtrip_and_validation() {
    let envelopes = vec![
        WorkerMessageEnvelope::new(
            "corr-handshake-1",
            None,
            WorkerMessage::HostHandshake(HostHandshakePayload {
                expected_worker_id: "cemp-sap2000-dotnet".into(),
                host_protocol_range: ProtocolVersionRange::current_host_range(),
                supported_features: vec!["cancel.v1".into()],
                max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-handshake-1",
            None,
            WorkerMessage::WorkerHello(WorkerHelloPayload {
                descriptor: sample_worker_descriptor(),
                required_features: vec!["cancel.v1".into()],
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-handshake-2",
            None,
            WorkerMessage::HostHandshakeResponse(HostHandshakeResponsePayload {
                worker_id: "cemp-sap2000-dotnet".into(),
                negotiated_version: ProtocolVersion::current(),
                effective_capabilities: vec!["sap.model.inspect".into()],
                max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-handshake-err",
            None,
            WorkerMessage::HandshakeRejection(HandshakeRejectionPayload {
                reason_code: "ERR_PROTOCOL_MISMATCH".into(),
                message: "Major version mismatch".into(),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-health-1",
            None,
            WorkerMessage::HealthQuery(HealthQueryPayload {
                include_diagnostics: true,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-health-1",
            None,
            WorkerMessage::HealthResponse(HealthResponsePayload {
                worker_id: "cemp-sap2000-dotnet".into(),
                health: WorkerHealthStatus::Healthy { detail: None },
                active_operations: 0,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-op-1",
            Some("op-beam-001".into()),
            WorkerMessage::OperationRequest(VersionedOperationRequest {
                capability_id: "sap.model.create_beam".into(),
                operation_context: OperationContext {
                    project_id: Some("CEMP-12345678".into()),
                    expected_revision: Some(3),
                    preview_token: Some("sha256:abcdef".into()),
                    target_artifact_path: Some("models/frame.sdb".into()),
                },
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("user-approval-1".into()),
                },
                deadline: OperationDeadline {
                    timeout_ms: 10_000,
                    cancellation_grace_ms: 2_000,
                },
                payload: serde_json::json!({ "beam_id": "B1", "length_m": 6.0 }),
                artifact_root: None,
                input_artifacts: vec![],
                output_slots: vec![],
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-op-1",
            Some("op-beam-001".into()),
            WorkerMessage::OperationProgress(OperationProgressPayload {
                capability_id: "sap.model.create_beam".into(),
                state: OperationState::Running,
                percent_complete: Some(50),
                message: "Assigning frame section".into(),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-op-1",
            Some("op-beam-001".into()),
            WorkerMessage::OperationResponse(VersionedOperationResponse {
                capability_id: "sap.model.create_beam".into(),
                state: OperationState::Succeeded,
                data: Some(serde_json::json!({ "created_frame": "B1" })),
                error: None,
                warnings: vec![],
                verification_level: VerificationLevel::ContractVerified,
                evidence_sha256: Some(
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
                ),
                output_artifacts: vec![],
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-cancel-1",
            Some("op-beam-001".into()),
            WorkerMessage::CancellationRequest(CancellationRequestPayload {
                reason: "Operation deadline exceeded".into(),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-cancel-1",
            Some("op-beam-001".into()),
            WorkerMessage::CancellationAck(CancellationAckPayload {
                state: OperationState::Cancelled,
                external_side_effects_possible: false,
                detail: Some("Rolled back cleanly".into()),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-status-1",
            Some("op-beam-001".into()),
            WorkerMessage::OperationStatusQuery(OperationStatusQueryPayload {
                capability_id: "sap.model.create_beam".into(),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-status-1",
            Some("op-beam-001".into()),
            WorkerMessage::OperationStatusResponse(OperationStatusResponsePayload {
                capability_id: "sap.model.create_beam".into(),
                state: OperationState::ReconciliationRequired,
                verification_level: VerificationLevel::Called,
                evidence_sha256: None,
                detail: Some("COM call interrupted; model inspection required".into()),
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-shutdown-1",
            None,
            WorkerMessage::ShutdownRequest(ShutdownRequestPayload {
                reason: "Host stopping".into(),
                grace_period_ms: 2_000,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-shutdown-1",
            None,
            WorkerMessage::ShutdownAck(ShutdownAckPayload {
                worker_id: "cemp-sap2000-dotnet".into(),
                clean_exit: true,
            }),
        ),
        WorkerMessageEnvelope::new(
            "corr-err-1",
            None,
            WorkerMessage::ProtocolError(StructuredWorkerError::new(
                "ERR_INVALID_FRAME",
                "Unexpected token",
            )),
        ),
    ];

    for env in envelopes {
        let frame = env.to_jsonl_frame(DEFAULT_MAX_IPC_FRAME_BYTES).unwrap();
        assert!(frame.ends_with('\n'));
        assert_eq!(frame.matches('\n').count(), 1);
        let decoded =
            WorkerMessageEnvelope::from_jsonl_frame(&frame, DEFAULT_MAX_IPC_FRAME_BYTES, &[])
                .unwrap();
        assert_eq!(decoded, env);
    }
}

#[test]
fn test_envelope_rejects_missing_or_identical_operation_id_and_oversized_frames() {
    // OperationRequest without operation_id must fail
    let missing_op_id = WorkerMessageEnvelope::new(
        "corr-1",
        None,
        WorkerMessage::CancellationRequest(CancellationRequestPayload {
            reason: "Timeout".into(),
        }),
    );
    assert_eq!(
        missing_op_id.validate(&[]),
        Err(ProtocolValidationError::MissingOperationId(
            "cancellation_request".into()
        ))
    );

    // Identical operation_id and correlation_id must fail
    let same_id = WorkerMessageEnvelope::new(
        "same-id-001",
        Some("same-id-001".into()),
        WorkerMessage::CancellationRequest(CancellationRequestPayload {
            reason: "Timeout".into(),
        }),
    );
    assert_eq!(
        same_id.validate(&[]),
        Err(ProtocolValidationError::IdenticalOperationAndCorrelationId(
            "same-id-001".into()
        ))
    );

    // Worker self-reporting WorkflowVerified or EngineeringChecked must be rejected
    let overclaimed = WorkerMessageEnvelope::new(
        "corr-2",
        Some("op-2".into()),
        WorkerMessage::OperationResponse(VersionedOperationResponse {
            capability_id: "sap.model.inspect".into(),
            state: OperationState::Succeeded,
            data: None,
            error: None,
            warnings: vec![],
            verification_level: VerificationLevel::WorkflowVerified,
            evidence_sha256: None,
            output_artifacts: vec![],
        }),
    );
    assert!(matches!(
        overclaimed.validate(&[]),
        Err(ProtocolValidationError::InvalidOperationResponse(_))
    ));

    // Oversized frame rejection
    let valid_env = WorkerMessageEnvelope::new(
        "corr-health",
        None,
        WorkerMessage::HealthQuery(HealthQueryPayload {
            include_diagnostics: false,
        }),
    );
    assert!(matches!(
        valid_env.to_jsonl_frame(16),
        Err(ProtocolValidationError::FrameTooLarge { .. })
    ));

    // Unknown fields rejected by deny_unknown_fields
    let unknown_field_json = r#"{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":0},"correlation_id":"c-1","unexpected_field":true,"message":{"kind":"health_query","body":{"include_diagnostics":false}}}"#;
    assert!(matches!(
        WorkerMessageEnvelope::from_jsonl_frame(unknown_field_json, 4096, &[]),
        Err(ProtocolValidationError::MalformedJson(_))
    ));
}

#[test]
fn test_operation_state_timeout_and_uncertainty_classification() {
    let read_cap = sample_read_capability();
    let mut_cap = sample_mutation_capability();

    assert_eq!(
        OperationState::on_timeout_or_disconnect(&read_cap),
        OperationState::TimedOut
    );
    assert_eq!(
        OperationState::on_timeout_or_disconnect(&mut_cap),
        OperationState::Uncertain
    );
    assert!(OperationState::Uncertain.requires_reconciliation());
    assert!(OperationState::ReconciliationRequired.requires_reconciliation());
    assert!(!OperationState::TimedOut.requires_reconciliation());
    assert!(OperationState::Succeeded.is_terminal_known());
    assert!(OperationState::Failed.is_terminal_known());
    assert!(OperationState::Cancelled.is_terminal_known());
    assert!(!OperationState::Uncertain.is_terminal_known());
}

// =============================================================================
// H2 IPC v1.1 Artifact-File Reference Transport & Supervision Convergence Tests
// =============================================================================

#[test]
fn test_ipc_v1_1_protocol_negotiation_with_v1_0_and_v1_1_workers() {
    let host_range = ProtocolVersionRange::current_host_range();
    assert_eq!(host_range.max_minor, 1);

    // v1.0 worker -> negotiates minor 0, no artifact transport feature required
    let worker_v1_0 = ProtocolVersionRange {
        protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
        major: 1,
        min_minor: 0,
        max_minor: 0,
    };
    let negotiated_0 = negotiate_protocol_version(
        &host_range,
        &worker_v1_0,
        &[FEATURE_ARTIFACT_TRANSPORT_V1.to_string()],
        &[],
    )
    .unwrap();
    assert_eq!(negotiated_0.selected_version, ProtocolVersion::new(1, 0));
    assert!(negotiated_0.enabled_features.is_empty());

    // v1.1 worker -> negotiates minor 1 + enables required FEATURE_ARTIFACT_TRANSPORT_V1
    let negotiated_1 = negotiate_protocol_version(
        &host_range,
        &host_range,
        &[FEATURE_ARTIFACT_TRANSPORT_V1.to_string()],
        &[FEATURE_ARTIFACT_TRANSPORT_V1.to_string()],
    )
    .unwrap();
    assert_eq!(negotiated_1.selected_version, ProtocolVersion::new(1, 1));
    assert_eq!(
        negotiated_1.enabled_features,
        vec![FEATURE_ARTIFACT_TRANSPORT_V1.to_string()]
    );

    // Incompatible major version fails closed
    let v2_range = ProtocolVersionRange {
        protocol_id: CEMP_WORKER_PROTOCOL_ID.to_string(),
        major: 2,
        min_minor: 0,
        max_minor: 0,
    };
    assert!(negotiate_protocol_version(&host_range, &v2_range, &[], &[]).is_err());
}

#[test]
fn test_ipc_v1_1_artifact_session_stages_and_verifies_6mb_payload() {
    use cemp_adapter_api::transport::{ArtifactStagingConfig, ArtifactTransportSession};
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-6mb-roundtrip",
        ArtifactStagingConfig::default(),
    )
    .unwrap();

    // 6 MiB payload (> 5 MiB requirement, 6x larger than DEFAULT_MAX_IPC_FRAME_BYTES)
    let large_payload: Vec<u8> = (0..(6 * 1024 * 1024)).map(|i| (i % 251) as u8).collect();
    let input_ref = session
        .stage_input_bytes(
            "large-matrix",
            "matrix.json",
            "application/json",
            &large_payload,
        )
        .unwrap();
    assert_eq!(input_ref.byte_length, large_payload.len() as u64);
    assert_eq!(
        input_ref.direction,
        ArtifactTransportDirection::HostInputToWorker
    );
    assert_eq!(input_ref.relative_path, "in/matrix.json");

    let slot = session
        .authorize_output_slot("large-result", "result.json", "application/json", None)
        .unwrap();

    // Even with file references populated, the stdio NDJSON frame stays tiny
    let req_env = WorkerMessageEnvelope::new(
        "corr-6mb-1",
        Some("op-6mb-roundtrip".into()),
        WorkerMessage::OperationRequest(VersionedOperationRequest {
            capability_id: "test.large".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            deadline: OperationDeadline {
                timeout_ms: 5000,
                cancellation_grace_ms: 500,
            },
            payload: serde_json::json!({ "ref": true }),
            artifact_root: Some(session.artifact_root().to_string_lossy().into_owned()),
            input_artifacts: vec![input_ref],
            output_slots: vec![slot.clone()],
        }),
    );
    let frame = req_env.to_jsonl_frame(DEFAULT_MAX_IPC_FRAME_BYTES).unwrap();
    assert!(
        frame.len() < 8 * 1024,
        "Control frame should stay < 8 KiB, got {} bytes",
        frame.len()
    );

    // Simulate worker reading input & writing 6 MiB output atomically into out/result.json
    let out_bytes: Vec<u8> = (0..(6 * 1024 * 1024))
        .map(|i| ((i * 7) % 253) as u8)
        .collect();
    let out_abs = session.artifact_root().join(&slot.relative_path);
    std::fs::write(&out_abs, &out_bytes).unwrap();
    let out_sha = hex::encode(Sha256::digest(&out_bytes));
    let out_ref = ArtifactFileRef {
        artifact_id: "large-result".into(),
        media_type: "application/json".into(),
        relative_path: slot.relative_path,
        byte_length: out_bytes.len() as u64,
        sha256: out_sha,
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-6mb-roundtrip".into(),
    };

    let verified = session.read_verified_output_bytes(&out_ref).unwrap();
    assert_eq!(verified.len(), out_bytes.len());
    assert_eq!(verified, out_bytes);
}

#[test]
fn test_ipc_v1_1_rejects_sha256_tampering_on_output_artifact() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-sha-tamper",
        ArtifactStagingConfig::default(),
    )
    .unwrap();
    let slot = session
        .authorize_output_slot("res", "res.bin", "application/octet-stream", None)
        .unwrap();
    let mut bytes = vec![0x41u8; 4096];
    let declared_sha = hex::encode(Sha256::digest(&bytes));
    bytes[2048] ^= 0xFF; // same length, altered byte
    std::fs::write(session.artifact_root().join(&slot.relative_path), &bytes).unwrap();

    let out_ref = ArtifactFileRef {
        artifact_id: "res".into(),
        media_type: "application/octet-stream".into(),
        relative_path: slot.relative_path,
        byte_length: bytes.len() as u64,
        sha256: declared_sha,
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-sha-tamper".into(),
    };
    let err = session.read_verified_output_bytes(&out_ref).unwrap_err();
    assert!(matches!(
        err,
        ArtifactTransportError::IntegrityMismatch { ref field, .. } if field == "sha256"
    ));
}

#[test]
fn test_ipc_v1_1_rejects_byte_length_mismatch_on_output_artifact() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-len-mismatch",
        ArtifactStagingConfig::default(),
    )
    .unwrap();
    let slot = session
        .authorize_output_slot("res", "res.bin", "application/octet-stream", None)
        .unwrap();
    let orig = vec![0x55u8; 1024];
    let truncated = vec![0x55u8; 1020];
    std::fs::write(
        session.artifact_root().join(&slot.relative_path),
        &truncated,
    )
    .unwrap();

    let out_ref = ArtifactFileRef {
        artifact_id: "res".into(),
        media_type: "application/octet-stream".into(),
        relative_path: slot.relative_path,
        byte_length: orig.len() as u64,
        sha256: hex::encode(Sha256::digest(&orig)),
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-len-mismatch".into(),
    };
    let err = session.read_verified_output_bytes(&out_ref).unwrap_err();
    assert!(matches!(
        err,
        ArtifactTransportError::IntegrityMismatch { ref field, .. } if field == "byte_length"
    ));
}

#[test]
fn test_ipc_v1_1_rejects_oversized_input_and_output_artifact() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let cfg = ArtifactStagingConfig {
        max_artifact_bytes: 2048,
        ..Default::default()
    };
    let mut session = ArtifactTransportSession::create(td.path(), "op-oversize", cfg).unwrap();

    let too_big_in = vec![1u8; 2049];
    assert!(matches!(
        session.stage_input_bytes("in-1", "in.bin", "application/octet-stream", &too_big_in),
        Err(ArtifactTransportError::SizeLimitExceeded { .. })
    ));

    let slot = session
        .authorize_output_slot("out-1", "out.bin", "application/octet-stream", Some(1024))
        .unwrap();
    let too_big_out = vec![2u8; 1500];
    std::fs::write(
        session.artifact_root().join(&slot.relative_path),
        &too_big_out,
    )
    .unwrap();
    let out_ref = ArtifactFileRef {
        artifact_id: "out-1".into(),
        media_type: "application/octet-stream".into(),
        relative_path: slot.relative_path,
        byte_length: too_big_out.len() as u64,
        sha256: hex::encode(Sha256::digest(&too_big_out)),
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-oversize".into(),
    };
    assert!(matches!(
        session.read_verified_output_bytes(&out_ref),
        Err(ArtifactTransportError::SizeLimitExceeded { .. })
    ));
}

#[test]
fn test_ipc_v1_1_rejects_path_traversal_absolute_drive_and_nul() {
    use cemp_adapter_api::transport::{ArtifactStagingConfig, ArtifactTransportSession};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-path-safety",
        ArtifactStagingConfig::default(),
    )
    .unwrap();

    for bad_name in [
        "../secret.txt",
        "..\\secret.txt",
        "/etc/passwd",
        r"C:\Windows\win.ini",
        "bad\0name.json",
        "",
    ] {
        assert!(
            session
                .stage_input_bytes("x", bad_name, "application/json", b"{}")
                .is_err(),
            "Expected stage_input_bytes to reject '{bad_name:?}'"
        );
        assert!(
            session
                .authorize_output_slot("y", bad_name, "application/json", None)
                .is_err(),
            "Expected authorize_output_slot to reject '{bad_name:?}'"
        );
    }

    for bad_rel in [
        "../x.json",
        "in/../escape.json",
        "/abs/x.json",
        r"D:\x.json",
        "./x.json",
        "in//x.json",
        "",
    ] {
        assert!(validate_safe_relative_artifact_path(bad_rel).is_err());
    }
}

#[test]
fn test_ipc_v1_1_rejects_wrong_operation_id_direction_and_unlisted_slot() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-binding-1",
        ArtifactStagingConfig::default(),
    )
    .unwrap();
    let slot = session
        .authorize_output_slot("expected-slot", "expected.json", "application/json", None)
        .unwrap();
    let data = b"{\"ok\":true}";
    std::fs::write(session.artifact_root().join(&slot.relative_path), data).unwrap();
    let sha = hex::encode(Sha256::digest(data));

    // Wrong operation_id
    let wrong_op = ArtifactFileRef {
        artifact_id: "expected-slot".into(),
        media_type: "application/json".into(),
        relative_path: slot.relative_path.clone(),
        byte_length: data.len() as u64,
        sha256: sha.clone(),
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-different".into(),
    };
    assert!(matches!(
        session.read_verified_output_bytes(&wrong_op),
        Err(ArtifactTransportError::BindingViolation { .. })
    ));

    // Wrong direction
    let wrong_dir = ArtifactFileRef {
        direction: ArtifactTransportDirection::HostInputToWorker,
        request_operation_id: "op-binding-1".into(),
        ..wrong_op.clone()
    };
    assert!(matches!(
        session.read_verified_output_bytes(&wrong_dir),
        Err(ArtifactTransportError::BindingViolation { .. })
    ));

    // Unlisted slot
    let unlisted = ArtifactFileRef {
        artifact_id: "unlisted-slot".into(),
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-binding-1".into(),
        ..wrong_op
    };
    assert!(matches!(
        session.read_verified_output_bytes(&unlisted),
        Err(ArtifactTransportError::BindingViolation { .. })
    ));
}

#[test]
fn test_ipc_v1_1_rejects_directory_instead_of_regular_file() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };
    use sha2::{Digest, Sha256};

    let td = tempfile::tempdir().unwrap();
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-dir-target",
        ArtifactStagingConfig::default(),
    )
    .unwrap();
    let slot = session
        .authorize_output_slot("res", "dir_not_file", "application/json", None)
        .unwrap();
    std::fs::create_dir_all(session.artifact_root().join(&slot.relative_path)).unwrap();

    let out_ref = ArtifactFileRef {
        artifact_id: "res".into(),
        media_type: "application/json".into(),
        relative_path: slot.relative_path,
        byte_length: 0,
        sha256: hex::encode(Sha256::digest(b"")),
        direction: ArtifactTransportDirection::WorkerOutputToHost,
        request_operation_id: "op-dir-target".into(),
    };
    assert!(matches!(
        session.read_verified_output_bytes(&out_ref),
        Err(ArtifactTransportError::InvalidArtifactFile { .. })
    ));
}

#[test]
fn test_ipc_v1_1_rejects_symlink_staging_root_and_symlink_output_escape() {
    use cemp_adapter_api::transport::{
        ArtifactStagingConfig, ArtifactTransportError, ArtifactTransportSession,
    };

    let td = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();

    #[cfg(unix)]
    {
        let link_root = td.path().join("symlink_root");
        std::os::unix::fs::symlink(outside.path(), &link_root).unwrap();
        let res = ArtifactTransportSession::create(
            &link_root,
            "op-sym-root",
            ArtifactStagingConfig::default(),
        );
        assert!(matches!(
            res,
            Err(ArtifactTransportError::ContainmentViolation { .. })
        ));
    }

    // Also test symlinked output file if OS permits unprivileged symlink creation
    let mut session = ArtifactTransportSession::create(
        td.path(),
        "op-sym-file",
        ArtifactStagingConfig::default(),
    )
    .unwrap();
    let slot = session
        .authorize_output_slot("res", "link.bin", "application/octet-stream", None)
        .unwrap();
    let outside_file = outside.path().join("outside.bin");
    std::fs::write(&outside_file, b"secret").unwrap();
    let link_path = session.artifact_root().join(&slot.relative_path);

    let created_link = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_file, &link_path).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(&outside_file, &link_path).is_ok()
        }
    };
    if created_link {
        use sha2::{Digest, Sha256};
        let out_ref = ArtifactFileRef {
            artifact_id: "res".into(),
            media_type: "application/octet-stream".into(),
            relative_path: slot.relative_path,
            byte_length: 6,
            sha256: hex::encode(Sha256::digest(b"secret")),
            direction: ArtifactTransportDirection::WorkerOutputToHost,
            request_operation_id: "op-sym-file".into(),
        };
        assert!(matches!(
            session.read_verified_output_bytes(&out_ref),
            Err(ArtifactTransportError::ContainmentViolation { .. }
                | ArtifactTransportError::InvalidArtifactFile { .. })
        ));
    }
}

#[test]
fn test_ipc_v1_1_concurrent_operation_isolation_and_stale_cleanup() {
    use cemp_adapter_api::transport::{
        cleanup_stale_staging_dirs, ArtifactStagingConfig, ArtifactTransportSession,
    };

    let td = tempfile::tempdir().unwrap();
    let s1 =
        ArtifactTransportSession::create(td.path(), "op-conc-a", ArtifactStagingConfig::default())
            .unwrap();
    let s2 =
        ArtifactTransportSession::create(td.path(), "op-conc-b", ArtifactStagingConfig::default())
            .unwrap();
    assert_ne!(s1.artifact_root(), s2.artifact_root());
    let external = td.path().join("unrelated");
    std::fs::create_dir(&external).unwrap();
    std::fs::write(external.join("preserve.sdb"), b"original").unwrap();
    for id in ["op-conc-a", "unrelated", ".", "..", "disk:stream"] {
        assert!(
            ArtifactTransportSession::create(td.path(), id, ArtifactStagingConfig::default())
                .is_err()
        );
    }
    assert_eq!(
        cleanup_stale_staging_dirs(td.path(), std::time::Duration::ZERO),
        0
    );
    assert_eq!(
        std::fs::read(external.join("preserve.sdb")).unwrap(),
        b"original"
    );
    s1.stage_input_bytes("a", "data.bin", "application/octet-stream", b"AAA")
        .unwrap();
    s2.stage_input_bytes("b", "data.bin", "application/octet-stream", b"BBB")
        .unwrap();
    assert!(s1.artifact_root().join("in/data.bin").is_file());
    assert!(s2.artifact_root().join("in/data.bin").is_file());

    let p1 = s1.artifact_root().to_path_buf();
    s1.cleanup().unwrap();
    assert!(!p1.exists(), "explicit cleanup should delete op-conc-a");
    assert!(
        s2.artifact_root().exists(),
        "op-conc-b must remain isolated"
    );

    // cleanup_stale_staging_dirs with zero max_age removes remaining op-conc-b after disarming
    let mut s2 = s2;
    s2.disarm_cleanup();
    let p2 = s2.artifact_root().to_path_buf();
    drop(s2);
    assert!(p2.exists());
    let removed = cleanup_stale_staging_dirs(td.path(), std::time::Duration::ZERO);
    assert_eq!(removed, 1);
    assert!(!p2.exists());
}

#[test]
fn test_supervision_lifecycle_state_transitions_and_terminal_lockouts() {
    use cemp_adapter_api::supervision::WorkerLifecycleState;

    assert!(WorkerLifecycleState::Stopped.can_transition_to(WorkerLifecycleState::Starting));
    assert!(!WorkerLifecycleState::Stopped.can_transition_to(WorkerLifecycleState::Busy));
    assert!(WorkerLifecycleState::Starting.can_transition_to(WorkerLifecycleState::Handshaking));
    assert!(WorkerLifecycleState::Handshaking.can_transition_to(WorkerLifecycleState::Ready));
    assert!(WorkerLifecycleState::Ready.can_transition_to(WorkerLifecycleState::Busy));
    assert!(WorkerLifecycleState::Busy.can_transition_to(WorkerLifecycleState::Ready));
    assert!(
        WorkerLifecycleState::Busy.can_transition_to(WorkerLifecycleState::ReconciliationRequired)
    );
    assert!(WorkerLifecycleState::ReconciliationRequired
        .can_transition_to(WorkerLifecycleState::Stopped));
    // Stopped->Busy and Faulted->Ready must remain forbidden
    assert!(!WorkerLifecycleState::Faulted.can_transition_to(WorkerLifecycleState::Ready));
    assert!(!WorkerLifecycleState::Faulted.can_transition_to(WorkerLifecycleState::Busy));
}

#[test]
fn test_supervision_restart_policy_backoff_and_faulted_exhaustion() {
    use cemp_adapter_api::supervision::{
        ConvergedWorkerSlotState, RestartDecision, WorkerAuditLog, WorkerLifecycleState,
        WorkerRestartPolicy,
    };

    let policy = WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 50,
        max_backoff_ms: 150,
    };
    policy.validate().unwrap();
    assert_eq!(policy.backoff_ms_for_attempt(1), Some(50));
    assert_eq!(policy.backoff_ms_for_attempt(2), Some(100));
    assert_eq!(policy.backoff_ms_for_attempt(3), None);

    let audit = WorkerAuditLog::with_capacity(16);
    let mut slot = ConvergedWorkerSlotState::new("w-restart", policy);
    assert!(matches!(
        slot.decide_restart(&audit),
        RestartDecision::Schedule {
            attempt: 1,
            backoff_ms: 50
        }
    ));
    assert!(matches!(
        slot.decide_restart(&audit),
        RestartDecision::Schedule {
            attempt: 2,
            backoff_ms: 100
        }
    ));
    assert!(matches!(
        slot.decide_restart(&audit),
        RestartDecision::Exhausted { max_restarts: 2 }
    ));
    assert_eq!(slot.lifecycle_state, WorkerLifecycleState::Faulted);
}

#[test]
fn test_supervision_timeout_uncertainty_reconciliation_lockout_and_resolution() {
    use cemp_adapter_api::supervision::{
        ConvergedWorkerSlotState, RestartDecision, WorkerAuditLog, WorkerLifecycleState,
        WorkerRestartPolicy,
    };

    let audit = WorkerAuditLog::with_capacity(16);
    let mut slot = ConvergedWorkerSlotState::new(
        "w-mut",
        WorkerRestartPolicy::Bounded {
            max_restarts: 3,
            initial_backoff_ms: 10,
            max_backoff_ms: 100,
        },
    );
    slot.transition_to(WorkerLifecycleState::Starting).unwrap();
    slot.transition_to(WorkerLifecycleState::Handshaking)
        .unwrap();
    slot.transition_to(WorkerLifecycleState::Ready).unwrap();
    slot.transition_to(WorkerLifecycleState::Busy).unwrap();

    let state = slot.record_operation_timeout("op-mut-1", &sample_mutation_capability(), &audit);
    assert_eq!(state, OperationState::Uncertain);
    assert_eq!(
        slot.lifecycle_state,
        WorkerLifecycleState::ReconciliationRequired
    );
    // Restarting must stay blocked while unreconciled
    assert!(matches!(
        slot.decide_restart(&audit),
        RestartDecision::Exhausted { .. }
    ));

    // Resolving reconciliation clears lockout and transitions to Stopped
    slot.resolve_reconciliation(
        "op-mut-1",
        OperationState::Failed,
        None,
        None,
        false,
        WorkerLifecycleState::Stopped,
        true,
        Some("reconciled as failed".into()),
        &audit,
    );
    assert_eq!(slot.unreconciled_operation_id, None);
    assert_eq!(slot.lifecycle_state, WorkerLifecycleState::Stopped);
}

#[test]
fn test_supervision_audit_log_secret_redaction_and_capacity_eviction() {
    use cemp_adapter_api::supervision::{
        sanitize_audit_text, WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog,
    };

    let sanitized = sanitize_audit_text(
        "connecting with api_key=super_secret_123 Bearer eyJhbGciOiJIUzI1NiJ9 password=letmein",
    );
    assert!(!sanitized.contains("super_secret_123"));
    assert!(!sanitized.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(!sanitized.contains("letmein"));
    assert!(sanitized.contains("[REDACTED]"));

    let log = WorkerAuditLog::with_capacity(2);
    for i in 0..4 {
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::CapabilityExecution, "w-1");
        ev.detail = Some(format!("op-{i} token=secret_{i}"));
        log.record(ev);
    }
    let snap = log.snapshot();
    assert_eq!(snap.len(), 2);
    assert!(snap[0].detail.as_ref().unwrap().contains("op-2"));
    assert!(snap[1].detail.as_ref().unwrap().contains("op-3"));
    assert!(!snap[1].detail.as_ref().unwrap().contains("secret_3"));
}

#[test]
fn test_supervision_bounded_stderr_buffer_and_bounded_line_reader_draining() {
    use cemp_adapter_api::supervision::{read_bounded_line, BoundedLineRead, BoundedStderrBuffer};

    let buf = BoundedStderrBuffer::new(2, 128);
    buf.push_raw_line("line1 api_key=secretA");
    buf.push_raw_line("line2 token=secretB");
    buf.push_raw_line("line3 normal");
    let tail = buf.tail();
    assert_eq!(tail.len(), 2);
    assert!(tail[0].contains("line2"));
    assert!(!tail[0].contains("secretB"));
    assert!(tail[1].contains("line3"));

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let data = format!("{}\nnext-line\n", "X".repeat(200));
        let mut cursor = tokio::io::BufReader::new(data.as_bytes());
        match read_bounded_line(&mut cursor, 64).await.unwrap() {
            BoundedLineRead::Oversized(n) => assert!(n > 200),
            _ => panic!("expected oversized line"),
        }
        match read_bounded_line(&mut cursor, 64).await.unwrap() {
            BoundedLineRead::Line(bytes) => {
                assert_eq!(String::from_utf8(bytes).unwrap(), "next-line\n");
            }
            _ => panic!("expected second bounded line after draining first"),
        }
        assert!(matches!(
            read_bounded_line(&mut cursor, 64).await.unwrap(),
            BoundedLineRead::Eof
        ));
    });
}
