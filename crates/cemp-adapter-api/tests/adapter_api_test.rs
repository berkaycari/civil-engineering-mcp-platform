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
