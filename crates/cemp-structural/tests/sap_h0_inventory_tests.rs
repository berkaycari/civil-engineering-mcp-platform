use cemp_structural::{
    build_baseline_sap2000_capability_matrix, build_sap2000_h0_fixture_catalog,
    Sap2000CapabilityMatrix, Sap2000CapabilityOperation, Sap2000EvidenceLevel,
    Sap2000FixtureOrigin, Sap2000ReferenceDisposition, COMBINED_DISTINCT_PATH_COUNT,
    DLL_RESOLVED_COUNT, DLL_UNRESOLVED_CANDIDATE_COUNT, SAP2000_MCP_PATH_COUNT,
    SAP2000_MCP_REGISTRY_BLOB, SKILLS_SAP_PATH_COUNT, SKILLS_SAP_REGISTRY_BLOB,
    SUPPLEMENTAL_PATH_COUNT,
};

#[test]
fn sap_h0_capability_matrix_pins_blobs_and_validates() {
    let matrix = build_baseline_sap2000_capability_matrix();
    matrix.validate().expect("baseline matrix must validate");

    assert_eq!(
        matrix.registry_pin.skills_sap_blob,
        SKILLS_SAP_REGISTRY_BLOB
    );
    assert_eq!(
        matrix.registry_pin.sap2000_mcp_blob,
        SAP2000_MCP_REGISTRY_BLOB
    );
    assert_eq!(
        matrix.registry_pin.skills_sap_path_count,
        SKILLS_SAP_PATH_COUNT
    );
    assert_eq!(
        matrix.registry_pin.sap2000_mcp_path_count,
        SAP2000_MCP_PATH_COUNT
    );
    assert_eq!(
        matrix.registry_pin.combined_distinct_path_count,
        COMBINED_DISTINCT_PATH_COUNT
    );
    assert_eq!(
        DLL_RESOLVED_COUNT + DLL_UNRESOLVED_CANDIDATE_COUNT + SUPPLEMENTAL_PATH_COUNT,
        COMBINED_DISTINCT_PATH_COUNT
    );

    let summary = matrix.summary();
    assert!(summary.total_cells >= 10);
    assert!(summary.unresolved_candidate_paths >= 2);
    for op in [
        Sap2000CapabilityOperation::Discover,
        Sap2000CapabilityOperation::Read,
        Sap2000CapabilityOperation::Preview,
        Sap2000CapabilityOperation::Apply,
        Sap2000CapabilityOperation::Run,
        Sap2000CapabilityOperation::Extract,
        Sap2000CapabilityOperation::Verify,
    ] {
        assert!(
            matrix.cells.iter().any(|c| c.operation == op),
            "Missing operation {:?}",
            op
        );
    }
}

#[test]
fn sap_h0_registry_flag_or_missing_evidence_cannot_claim_live() {
    let mut matrix: Sap2000CapabilityMatrix = build_baseline_sap2000_capability_matrix();
    // Attempt to promote a registry_claimed_only cell to LiveHostValidated
    matrix.cells[9].evidence_level = Sap2000EvidenceLevel::LiveHostValidated;
    matrix.cells[9].evidence_ids = vec!["fake-reg-flag".to_string()];
    let err = matrix
        .validate()
        .expect_err("registry_claimed_only must block live claim");
    assert!(err.contains("registry flag"));

    // Attempt to claim LiveHostValidated with empty evidence_ids
    let mut matrix2 = build_baseline_sap2000_capability_matrix();
    matrix2.cells[0].evidence_ids.clear();
    let err2 = matrix2
        .validate()
        .expect_err("empty evidence_ids must block live claim");
    assert!(err2.contains("evidence_id"));
}

#[test]
fn sap_h0_unresolved_signature_cannot_be_marked_covered() {
    let mut matrix = build_baseline_sap2000_capability_matrix();
    let unresolved = matrix
        .reference_paths
        .iter_mut()
        .find(|p| !p.dll_signature_resolved)
        .expect("unresolved candidate must exist");
    unresolved.disposition = Sap2000ReferenceDisposition::CoveredByCempTool;
    let err = matrix
        .validate()
        .expect_err("unresolved DLL signature cannot be CoveredByCempTool");
    assert!(err.contains("Unresolved DLL signature"));
}

#[test]
fn sap_h0_fixture_catalog_covers_csi_examples_analytical_and_sanitized() {
    let catalog = build_sap2000_h0_fixture_catalog();
    catalog.validate().expect("fixture catalog must validate");

    let csi_count = catalog
        .fixtures
        .iter()
        .filter(|f| f.origin == Sap2000FixtureOrigin::CsiRepresentativeExample)
        .count();
    assert_eq!(csi_count, 4, "All 4 CSI examples must be cataloged");

    assert!(catalog
        .fixtures
        .iter()
        .any(|f| f.carries_unmanaged_objects && f.has_prior_results));
    assert!(catalog
        .fixtures
        .iter()
        .any(|f| f.has_mixed_meshes && f.has_prior_results));

    // Non-finite tolerance must be rejected
    let mut bad = catalog.clone();
    bad.fixtures[0].expected_tolerances[0].abs_tol = f64::NAN;
    assert!(bad.validate().is_err());
}
