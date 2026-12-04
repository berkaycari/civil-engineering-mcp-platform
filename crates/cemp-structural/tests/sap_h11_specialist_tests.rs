use cemp_structural::{
    audit_remaining_reference_gaps, build_baseline_sap2000_capability_matrix,
    build_sap2000_specialist_catalog, evaluate_specialist_entitlement,
    validate_destructive_result_deletion, Sap2000LicenseTier, Sap2000ResultDeletionRequest,
    Sap2000SpecialistExecutionRoute, Sap2000SpecialistWorkflowKind,
};

#[test]
fn sap_h11_specialist_catalog_routes_executable_vs_operator_handoff_vs_tier_block() {
    let cat = build_sap2000_specialist_catalog();
    assert_eq!(cat.len(), 9);

    let cable = cat
        .iter()
        .find(|c| c.kind == Sap2000SpecialistWorkflowKind::CableTensionOnly)
        .unwrap();
    let ok = evaluate_specialist_entitlement(cable, "26.2.0.3006", Sap2000LicenseTier::Ultimate);
    assert_eq!(
        ok.route,
        Sap2000SpecialistExecutionRoute::OapiExecutableWithFixture
    );

    let blocked = evaluate_specialist_entitlement(cable, "26.2.0.3006", Sap2000LicenseTier::Plus);
    assert_eq!(
        blocked.route,
        Sap2000SpecialistExecutionRoute::LicenseTierBlocked
    );

    let sd = cat
        .iter()
        .find(|c| c.kind == Sap2000SpecialistWorkflowKind::SectionDesigner)
        .unwrap();
    let handoff = evaluate_specialist_entitlement(sd, "26.2.0.3006", Sap2000LicenseTier::Ultimate);
    assert_eq!(
        handoff.route,
        Sap2000SpecialistExecutionRoute::OperatorHandoffRequired
    );

    let matrix = build_baseline_sap2000_capability_matrix();
    let gap_audit = audit_remaining_reference_gaps(&matrix, &cat);
    assert!(gap_audit.complete);
}

#[test]
fn sap_h11_destructive_result_deletion_requires_clone_impact_and_approval() {
    let mut req = Sap2000ResultDeletionRequest {
        model_file: r"C:\src\model.sdb".to_string(),
        source_sha256: "a".repeat(64),
        clone_path: r"C:\src\model.sdb".to_string(),
        cases_to_delete: vec!["DEAD".to_string()],
        impact_acknowledged: false,
        approval_token: "tok".to_string(),
    };
    assert!(validate_destructive_result_deletion(&req).is_err());

    req.clone_path = r"C:\work\clone.sdb".to_string();
    assert!(validate_destructive_result_deletion(&req).is_err());

    req.impact_acknowledged = true;
    let verdict = validate_destructive_result_deletion(&req).expect("clone deletion allowed");
    assert!(verdict.allowed_on_clone);
    assert!(verdict.requires_post_delete_status_verification);
}
