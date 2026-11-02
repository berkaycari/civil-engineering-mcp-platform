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
fn test_adapter_contract_serialization() {
    let contract = AdapterContract {
        name: "cemp-autocad-headless".into(),
        version: "0.1.0".into(),
        target: ApplicationTarget::HeadlessDxf,
        supported_platforms: vec!["windows".into(), "linux".into(), "macos".into()],
        capabilities: vec![
            Capability {
                name: "dxf.inspect".into(),
                description: "Inspect entities, layers, and bounding box".into(),
                permission: PermissionScope::ReadOnly,
                requires_approval: false,
                supports_preview: false,
            },
            Capability {
                name: "dxf.create_beam".into(),
                description: "Generate parametric structural beam drawing".into(),
                permission: PermissionScope::MutationApply,
                requires_approval: true,
                supports_preview: true,
            },
        ],
    };

    let json = serde_json::to_string(&contract).unwrap();
    let deserialized: AdapterContract = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.name, "cemp-autocad-headless");
    assert_eq!(deserialized.capabilities.len(), 2);
}
