use cemp_structural::{
    build_csi_concrete_benchmark_design_summary, build_csi_steel_benchmark_design_summary,
    build_sap2000_design_code_catalog, evaluate_design_freshness_and_eligibility,
    Sap2000DesignDiscipline, Sap2000DesignExecutionRequest, Sap2000DesignMemberAssignment,
    Sap2000DesignMemberStatus, Sap2000LicenseTier,
};
use std::collections::BTreeMap;

#[test]
fn sap_h8_rejects_unsupported_code_or_tier_and_invalidates_section_change() {
    let catalog = build_sap2000_design_code_catalog();
    let sha = "a".repeat(64);

    let req_ok = Sap2000DesignExecutionRequest {
        discipline: Sap2000DesignDiscipline::SteelFrame,
        code_id: "AISC 360-16".to_string(),
        host_build: "26.2.0.3006".to_string(),
        active_tier: Sap2000LicenseTier::Plus,
        model_sha256: sha.clone(),
        analysis_verified_sha256: sha.clone(),
        analysis_eligible: true,
        selected_combos: vec!["DSTL2".to_string()],
        preferences: BTreeMap::new(),
        members: vec![Sap2000DesignMemberAssignment {
            frame_name: "B1".to_string(),
            analysis_section: "W12X26".to_string(),
            design_section: "W12X26".to_string(),
            overrides: BTreeMap::new(),
        }],
    };
    let ok_rep = evaluate_design_freshness_and_eligibility(&catalog, &req_ok);
    assert!(ok_rep.eligible_to_run);
    assert!(!ok_rep.reanalysis_required);

    // Analysis vs design section change invalidates design evidence
    let mut section_changed = req_ok.clone();
    section_changed.members[0].design_section = "W14X30".to_string();
    let stale_rep = evaluate_design_freshness_and_eligibility(&catalog, &section_changed);
    assert!(!stale_rep.eligible_to_run);
    assert!(stale_rep.reanalysis_required);
    assert_eq!(stale_rep.section_mismatches.len(), 1);

    // Unsupported tier
    let mut low_tier = req_ok;
    low_tier.code_id = "AISC 360-22".to_string();
    low_tier.active_tier = Sap2000LicenseTier::Basic;
    let tier_rep = evaluate_design_freshness_and_eligibility(&catalog, &low_tier);
    assert!(!tier_rep.eligible_to_run);
    assert!(tier_rep.blocking_reason.is_some());
}

#[test]
fn sap_h8_steel_and_concrete_benchmarks_capture_failing_members_and_review_gate() {
    let sha = "b".repeat(64);
    let steel = build_csi_steel_benchmark_design_summary(&sha, &sha);
    assert_eq!(steel.passed_count, 1);
    assert_eq!(steel.failed_count, 1);
    assert!(steel.independent_engineering_review_required);
    assert!(steel
        .steel_rows
        .iter()
        .any(|r| r.status == Sap2000DesignMemberStatus::Fail && r.governing_utilization > 1.0));

    let concrete = build_csi_concrete_benchmark_design_summary(&sha, &sha);
    assert_eq!(concrete.passed_count, 1);
    assert_eq!(concrete.failed_count, 1);
    assert!(concrete.independent_engineering_review_required);
    assert!(concrete
        .concrete_rows
        .iter()
        .any(|r| r.status == Sap2000DesignMemberStatus::Fail));
}
