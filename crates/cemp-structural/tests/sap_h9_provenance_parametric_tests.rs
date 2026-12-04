use cemp_structural::{
    evaluate_parametric_comparison, reconcile_m11_two_revisions, Sap2000CrossSolverAlignmentCheck,
    Sap2000M11EntityLink, Sap2000M11RevisionLineage, Sap2000ParametricMetrics,
    Sap2000ParametricVariantInput, Sap2000RecipeKind, Sap2000WorkflowRecipe,
    SAP2000_SENSITIVITY_CONTRACT_ID,
};
use std::collections::BTreeMap;

#[test]
fn sap_h9_m11_two_revision_reconciliation_detects_stale_results() {
    let link = Sap2000M11EntityLink {
        canonical_m11_id: "M11-COL-01".to_string(),
        dxf_handle: "1A3F".to_string(),
        wbs_code: "1.2.1".to_string(),
        excel_row_ref: "Columns!R4".to_string(),
        sap2000_object_id: "C1".to_string(),
        sap2000_element_ids: vec!["C1-1".to_string()],
    };
    let mut m1 = BTreeMap::new();
    m1.insert("roof_drift_m".to_string(), 0.012);
    let mut m2 = BTreeMap::new();
    m2.insert("roof_drift_m".to_string(), 0.009);

    let rev1 = Sap2000M11RevisionLineage {
        project_id: "PRJ-M11".to_string(),
        revision_id: "R01".to_string(),
        model_sha256: "a".repeat(64),
        excel_workbook_sha256: "1".repeat(64),
        links: vec![link.clone()],
        critical_metrics: m1,
        result_provenance_sha256: Some("r".repeat(64)),
    };
    let rev2 = Sap2000M11RevisionLineage {
        project_id: "PRJ-M11".to_string(),
        revision_id: "R02".to_string(),
        model_sha256: "b".repeat(64),
        excel_workbook_sha256: "2".repeat(64),
        links: vec![link],
        critical_metrics: m2,
        result_provenance_sha256: Some("r".repeat(64)),
    };

    let report = reconcile_m11_two_revisions(&rev1, &rev2, &["M11-COL-01".to_string()])
        .expect("reconcile succeeds");
    assert_eq!(report.reconciled_entity_count, 1);
    assert!(report.dependent_results_stale);
    assert!(report.blocked_reason.is_some());
}

#[test]
fn sap_h9_parametric_comparison_keeps_baseline_intact_and_unranks_failed_variant() {
    let base_sha = "a".repeat(64);
    let baseline = Sap2000ParametricMetrics {
        total_mass_kg: 12_000.0,
        period_t1_s: 0.42,
        max_displacement_m: 0.015,
        base_shear_n: 45_000.0,
    };

    let mut diff1 = BTreeMap::new();
    diff1.insert("COL_SECTION".to_string(), "W14X120".to_string());
    let mut diff2 = BTreeMap::new();
    diff2.insert("COL_SECTION".to_string(), "W14X145".to_string());
    let mut diff_fail = BTreeMap::new();
    diff_fail.insert("LINK_K".to_string(), "0.0 (unstable)".to_string());

    let variants = vec![
        Sap2000ParametricVariantInput {
            variant_id: "var-1".to_string(),
            label: "Stiff Columns A".to_string(),
            parameter_diffs: diff1,
            isolated_model_sha256: "1".repeat(64),
            observed_baseline_sha256_after: base_sha.clone(),
            solve_completed: true,
            metrics: Some(Sap2000ParametricMetrics {
                total_mass_kg: 13_000.0,
                period_t1_s: 0.36,
                max_displacement_m: 0.011,
                base_shear_n: 50_000.0,
            }),
            failure_reason: None,
        },
        Sap2000ParametricVariantInput {
            variant_id: "var-2".to_string(),
            label: "Stiff Columns B".to_string(),
            parameter_diffs: diff2,
            isolated_model_sha256: "2".repeat(64),
            observed_baseline_sha256_after: base_sha.clone(),
            solve_completed: true,
            metrics: Some(Sap2000ParametricMetrics {
                total_mass_kg: 14_200.0,
                period_t1_s: 0.31,
                max_displacement_m: 0.008,
                base_shear_n: 55_000.0,
            }),
            failure_reason: None,
        },
        Sap2000ParametricVariantInput {
            variant_id: "var-fail".to_string(),
            label: "Zero Link Stiffness".to_string(),
            parameter_diffs: diff_fail,
            isolated_model_sha256: "3".repeat(64),
            observed_baseline_sha256_after: base_sha.clone(),
            solve_completed: false,
            metrics: None,
            failure_reason: Some("NumericalInstability: mechanism".to_string()),
        },
    ];

    let rep = evaluate_parametric_comparison("cmp-1", "R01", base_sha, baseline, &variants)
        .expect("comparison succeeds");
    assert_eq!(rep.sensitivity_contract_id, SAP2000_SENSITIVITY_CONTRACT_ID);
    assert!(rep.baseline_unchanged);
    assert_eq!(rep.ranked_variants.len(), 2);
    assert_eq!(rep.ranked_variants[0].variant_id, "var-2");
    assert_eq!(rep.ranked_variants[0].rank, 1);
    assert_eq!(rep.failed_variants.len(), 1);
    assert_eq!(rep.failed_variants[0].variant_id, "var-fail");

    // Recipe & cross-solver alignment check
    let recipe = Sap2000WorkflowRecipe {
        recipe_id: "dask-balsa-01".to_string(),
        kind: Sap2000RecipeKind::DaskCalibration,
        stages: vec!["preflight".into(), "build".into(), "solve".into()],
        material_elastic_modulus_pa: 3.2e9,
        material_density_kg_m3: 160.0,
        accelerogram_dt_s: Some(0.01),
        accelerogram_sample_count: Some(2000),
        human_review_signed_by: Some("PE-Review".into()),
    };
    recipe.check_quality_gates().expect("quality gates pass");

    let align = Sap2000CrossSolverAlignmentCheck {
        units_aligned: true,
        member_axes_aligned: true,
        loads_aligned: true,
        mesh_aligned: true,
        material_aligned: true,
        releases_aligned: true,
        formulation_aligned: true,
        reference_value: 0.010,
        sap2000_value: 0.01005,
        rel_tol: 0.01,
        min_repro_artifact_ref: "repro.json".to_string(),
    };
    let (ok, _, _) = align.evaluate().expect("alignment check runs");
    assert!(ok);
}
