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
