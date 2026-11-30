use cemp_adapter_api::VerificationLevel;
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralNodalDisplacement, StructuralResultSource,
    StructuralSupportReaction,
};
use cemp_structural::{
    verify_structural_engineering, AnalysisLoadingFactor, AnalysisProvenanceEvidence, CheckStatus,
    CombinationType, GateStatus, HumanEngineeringReview, LineType, LoadActionCategory,
    LoadCombinationItem, LoadingVerificationSpec, MaterialCategory, MemberType,
    RotationalDofBehavior, SolverExecutionEvidence, SolverLifecycleState, StaticAnalysisType,
    StructuralCrossSection, StructuralLoadCase, StructuralLoadCombination, StructuralMaterial,
    StructuralMember, StructuralModel, StructuralModelMetadata, StructuralNodalForce,
    StructuralNodalSupport, StructuralNode, StructuralResultBundle, StructuralResultSet,
    StructuralStaticAnalysisSettings, SupportReactionConvention, TranslationalDofBehavior,
    UnitVerificationSpec, VerificationEvidenceContext,
};
use cemp_units::{
    Angle, Area, Density, FiniteFactor, Force, Length, Moment, PoissonRatio, SecondMomentOfArea,
    SpecificWeight, Stress, ThermalExpansion,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn cantilever_model(with_combination: bool) -> StructuralModel {
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "CEMP_M687_CANTILEVER".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            software_source: Some("RFEM 6.16.6.370".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            comment: None,
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: Some("Fixed base".into()),
            },
            StructuralNode {
                id: 2,
                x: Length::meters(3.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: None,
                comment: Some("Free tip".into()),
            },
        ],
        lines: vec![cemp_structural::StructuralLine {
            id: 1,
            node_ids: vec![1, 2],
            line_type: LineType::Polyline,
            comment: None,
        }],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".into(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(2.1e11),
            shear_modulus: Some(Stress::pascals(2.1e11 / (2.0 * 1.3))),
            poisson_ratio: PoissonRatio::from_valid_unchecked(0.3),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(78_500.0 / 9.80665)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
            yield_strength: Some(Stress::pascals(235.0e6)),
            ultimate_strength: Some(Stress::pascals(360.0e6)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "IPE 200".into(),
            material_id: 1,
            shape_type: "I_section".into(),
            area: Area::square_meters(2.85e-3),
            depth_m: None,
            breadth_m: None,
            moment_of_inertia_y: SecondMomentOfArea::meters4(1.94e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(1.42e-6),
            torsion_constant: SecondMomentOfArea::meters4(6.98e-8),
            shear_area_y: Some(Area::square_meters(1.4e-3)),
            shear_area_z: Some(Area::square_meters(1.4e-3)),
            comment: None,
        }],
        members: vec![StructuralMember {
            id: 1,
            line_id: 1,
            member_type: MemberType::Beam,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        }],
        nodal_supports: vec![StructuralNodalSupport {
            id: 1,
            node_ids: vec![1],
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            comment: None,
        }],
        member_hinges: Vec::new(),
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Linear Static".into(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "LC1 Vertical".into(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: false,
                self_weight_factor: [
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(0.0),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "LC2 Axial".into(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(0.0),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: if with_combination {
            vec![StructuralLoadCombination {
                id: 1,
                name: "CO1".into(),
                combination_type: CombinationType::Uls,
                items: vec![
                    LoadCombinationItem {
                        load_case_id: 1,
                        factor: FiniteFactor::from_finite_unchecked(1.35),
                    },
                    LoadCombinationItem {
                        load_case_id: 2,
                        factor: FiniteFactor::from_finite_unchecked(1.50),
                    },
                ],
                comment: None,
            }]
        } else {
            Vec::new()
        },
        nodal_forces: vec![
            StructuralNodalForce {
                id: 1,
                load_case_id: 1,
                node_id: 2,
                fx: Force::newtons(0.0),
                fy: Force::newtons(0.0),
                fz: Force::newtons(-10_000.0),
                comment: None,
            },
            StructuralNodalForce {
                id: 2,
                load_case_id: 2,
                node_id: 2,
                fx: Force::newtons(5_000.0),
                fy: Force::newtons(0.0),
                fz: Force::newtons(0.0),
                comment: None,
            },
        ],
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    }
}

fn cantilever_bundle(with_combination: bool) -> StructuralResultBundle {
    let mut loading_catalog = vec![
        StructuralLoadingMetadata {
            loading: "LC1".into(),
            loading_type: Some("load_case".into()),
            loading_id: Some(1),
            loading_name: Some("LC1 Vertical".into()),
        },
        StructuralLoadingMetadata {
            loading: "LC2".into(),
            loading_type: Some("load_case".into()),
            loading_id: Some(2),
            loading_name: Some("LC2 Axial".into()),
        },
    ];
    let mut nodal_displacements = vec![
        StructuralNodalDisplacement {
            loading: "LC1".into(),
            node_id: 2,
            coordinate_system: "global_xyz".into(),
            tag: None,
            u_x: Length::meters(0.0),
            u_y: Length::meters(0.0),
            u_z: Length::meters(-0.02209),
            phi_x: Angle::radians(0.0),
            phi_y: Angle::radians(0.01105),
            phi_z: Angle::radians(0.0),
        },
        StructuralNodalDisplacement {
            loading: "LC2".into(),
            node_id: 2,
            coordinate_system: "global_xyz".into(),
            tag: None,
            u_x: Length::meters(2.5e-5),
            u_y: Length::meters(0.0),
            u_z: Length::meters(0.0),
            phi_x: Angle::radians(0.0),
            phi_y: Angle::radians(0.0),
            phi_z: Angle::radians(0.0),
        },
    ];
    let mut support_reactions = vec![
        StructuralSupportReaction {
            loading: "LC1".into(),
            node_id: 1,
            coordinate_system: "global_xyz".into(),
            tag: None,
            r_x: Force::newtons(0.0),
            r_y: Force::newtons(0.0),
            r_z: Force::newtons(-10_000.0),
            m_x: Moment::newton_meters(0.0),
            m_y: Moment::newton_meters(30_000.0),
            m_z: Moment::newton_meters(0.0),
        },
        StructuralSupportReaction {
            loading: "LC2".into(),
            node_id: 1,
            coordinate_system: "global_xyz".into(),
            tag: None,
            r_x: Force::newtons(5_000.0),
            r_y: Force::newtons(0.0),
            r_z: Force::newtons(0.0),
            m_x: Moment::newton_meters(0.0),
            m_y: Moment::newton_meters(0.0),
            m_z: Moment::newton_meters(0.0),
        },
    ];

    if with_combination {
        loading_catalog.push(StructuralLoadingMetadata {
            loading: "CO1".into(),
            loading_type: Some("load_combination".into()),
            loading_id: Some(1),
            loading_name: Some("CO1".into()),
        });
        nodal_displacements.push(StructuralNodalDisplacement {
            loading: "CO1".into(),
            node_id: 2,
            coordinate_system: "global_xyz".into(),
            tag: None,
            u_x: Length::meters(1.50 * 2.5e-5),
            u_y: Length::meters(0.0),
            u_z: Length::meters(1.35 * -0.02209),
            phi_x: Angle::radians(0.0),
            phi_y: Angle::radians(1.35 * 0.01105),
            phi_z: Angle::radians(0.0),
        });
        support_reactions.push(StructuralSupportReaction {
            loading: "CO1".into(),
            node_id: 1,
            coordinate_system: "global_xyz".into(),
            tag: None,
            r_x: Force::newtons(1.50 * 5_000.0),
            r_y: Force::newtons(0.0),
            r_z: Force::newtons(1.35 * -10_000.0),
            m_x: Moment::newton_meters(0.0),
            m_y: Moment::newton_meters(1.35 * 30_000.0),
            m_z: Moment::newton_meters(0.0),
        });
    }

    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.6.370".to_string()),
            api_version: Some("2.16.6.370".to_string()),
            model_name: "CEMP_M687_CANTILEVER".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            extraction_timestamp_utc: Some("2026-11-14T17:00:00Z".to_string()),
        },
        unit_metadata: BTreeMap::new(),
        loading_catalog,
        nodal_displacements,
        support_reactions,
        member_internal_forces: Vec::new(),
        surface_internal_forces: Vec::new(),
        warnings: Vec::new(),
    };
    StructuralResultBundle::build_si(set, Some("proj-m687".to_string()), Some(1))
        .expect("valid bundle")
}

fn build_context(
    model: &StructuralModel,
    bundle: &StructuralResultBundle,
    with_combination: bool,
) -> VerificationEvidenceContext {
    let model_sha = model.canonical_sha256().expect("model sha");
    let bundle_sha = bundle.canonical_sha256().expect("bundle sha");
    let manifest_sha =
        "1111111111111111111111111111111111111111111111111111111111111111".to_string();

    let mut loading_factors = BTreeMap::new();
    let mut load_combination_ids = Vec::new();
    if with_combination {
        load_combination_ids.push(1);
        loading_factors.insert(
            "CO1".to_string(),
            vec![
                AnalysisLoadingFactor {
                    load_case_id: 1,
                    factor: 1.35,
                },
                AnalysisLoadingFactor {
                    load_case_id: 2,
                    factor: 1.50,
                },
            ],
        );
    }
    let mut result_units = BTreeMap::new();
    result_units.insert("displacement".to_string(), "m".to_string());
    result_units.insert("force".to_string(), "N".to_string());
    result_units.insert("moment".to_string(), "N·m".to_string());

    let mut ap = AnalysisProvenanceEvidence {
        schema_version: "cemp.analysis.provenance.v2".to_string(),
        project_id: "proj-m687".to_string(),
        manifest_sha256: manifest_sha.clone(),
        expected_manifest_sha256: Some(manifest_sha),
        solver_name: "Dlubal RFEM".to_string(),
        solver_version: "6.16.6.370".to_string(),
        api_version: "2.16.6.370".to_string(),
        model_name: "CEMP_M687_CANTILEVER".to_string(),
        model_guid: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string(),
        model_revision: 1,
        model_sha256: model_sha.clone(),
        analysis_id: "ana-m687-001".to_string(),
        executed_at: "2026-11-14T17:00:00Z".to_string(),
        load_case_ids: vec![1, 2],
        load_combination_ids,
        loading_factors,
        analysis_type: "LINEAR_STATIC".to_string(),
        solver_status: "COMPLETED".to_string(),
        result_units,
        result_bundle_sha256: bundle_sha.clone(),
        source: "rfem-6-live".to_string(),
        created_at: "2026-11-14T17:00:01Z".to_string(),
        solver_extensions: BTreeMap::new(),
        record_sha256: String::new(),
    };
    ap.record_sha256 = ap.compute_record_sha256().expect("record sha");

    VerificationEvidenceContext {
        baseline_level: VerificationLevel::WorkflowVerified,
        project_id: Some("proj-m687".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_sha.clone()),
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        unit_spec: Some(UnitVerificationSpec {
            expected_project_unit_system: Some("MetricSI".to_string()),
            ..Default::default()
        }),
        loading_spec: Some(LoadingVerificationSpec {
            verified_load_case_ids: vec![1, 2],
            require_load_combinations: with_combination,
            ..Default::default()
        }),
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "run-m687-001".to_string(),
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.6.370".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: model_sha.clone(),
            result_bundle_sha256: Some(bundle_sha.clone()),
            result_archive_path: Some("results/m687_bundle.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T17:00:00Z".to_string()),
        }),
        human_review: Some(HumanEngineeringReview {
            reviewer_name: "Dr. Structural Engineer".to_string(),
            reviewer_credential: Some("PE-12345".to_string()),
            reviewed_at_utc: Some("2026-11-14T17:05:00Z".to_string()),
            reviewed_model_sha256: model_sha,
            reviewed_result_sha256: Some(bundle_sha),
            approved: true,
            notes: None,
        }),
        analysis_provenance: Some(ap),
        ..Default::default()
    }
}

fn chk16(
    report: &cemp_structural::StructuralVerificationReport,
) -> &cemp_structural::EngineeringCheckResult {
    report
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-16-ANALYSIS-PROVENANCE-INTEGRITY")
        .expect("CHK-16 present")
}

#[test]
fn test_m687_audit1_mock_completed_rejected_and_completed_accepted() {
    let model = cantilever_model(true);
    let bundle = cantilever_bundle(true);

    // 1. Real COMPLETED + valid solver_evidence -> CHK-16 Pass & Level 7 Promoted
    let ctx_ok = build_context(&model, &bundle, true);
    let rep_ok = verify_structural_engineering(&model, Some(&bundle), &ctx_ok);
    assert_eq!(chk16(&rep_ok).status, CheckStatus::Pass);
    assert!(rep_ok.promotion.promoted_to_engineering_checked);
    assert_eq!(rep_ok.promotion.gate_status, GateStatus::Promoted);

    // 2. MOCK_COMPLETED must NEVER grant production EngineeringChecked
    let mut ctx_mock = build_context(&model, &bundle, true);
    let ap_mock = ctx_mock.analysis_provenance.as_mut().unwrap();
    ap_mock.solver_status = "MOCK_COMPLETED".to_string();
    ap_mock.record_sha256 = ap_mock.compute_record_sha256().unwrap();
    let rep_mock = verify_structural_engineering(&model, Some(&bundle), &ctx_mock);
    assert_eq!(chk16(&rep_mock).status, CheckStatus::Fail);
    assert!(chk16(&rep_mock).message.contains("MOCK_COMPLETED"));
    assert!(!rep_mock.promotion.promoted_to_engineering_checked);

    // 3. UNKNOWN solver status rejected
    let mut ctx_unk = build_context(&model, &bundle, true);
    let ap_unk = ctx_unk.analysis_provenance.as_mut().unwrap();
    ap_unk.solver_status = "UNKNOWN".to_string();
    ap_unk.record_sha256 = ap_unk.compute_record_sha256().unwrap();
    let rep_unk = verify_structural_engineering(&model, Some(&bundle), &ctx_unk);
    assert_eq!(chk16(&rep_unk).status, CheckStatus::Fail);
    assert!(!rep_unk.promotion.promoted_to_engineering_checked);

    // 4. Missing solver_evidence rejected
    let mut ctx_no_se = build_context(&model, &bundle, true);
    ctx_no_se.solver_evidence = None;
    let rep_no_se = verify_structural_engineering(&model, Some(&bundle), &ctx_no_se);
    assert_eq!(chk16(&rep_no_se).status, CheckStatus::Fail);
    assert!(!rep_no_se.promotion.promoted_to_engineering_checked);

    // 5. Fake solver rejected
    let mut ctx_fake = build_context(&model, &bundle, true);
    ctx_fake.solver_evidence.as_mut().unwrap().is_fake_solver = true;
    let rep_fake = verify_structural_engineering(&model, Some(&bundle), &ctx_fake);
    assert_eq!(chk16(&rep_fake).status, CheckStatus::Fail);
    assert!(!rep_fake.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_m687_audit3_load_case_only_and_invalid_combination_gates() {
    // Scenario A: Load Case Only (no load combinations) -> must NOT be rejected when require_load_combinations=false
    let model_lc = cantilever_model(false);
    let bundle_lc = cantilever_bundle(false);
    let ctx_lc = build_context(&model_lc, &bundle_lc, false);
    let rep_lc = verify_structural_engineering(&model_lc, Some(&bundle_lc), &ctx_lc);
    assert_eq!(chk16(&rep_lc).status, CheckStatus::Pass);
    assert!(
        rep_lc.promotion.promoted_to_engineering_checked,
        "Load Case Only should promote when valid: {:?}",
        rep_lc.promotion.blocking_reasons
    );

    // Scenario C.1: load_combination_ids = [1, 2], but loading_factors only has CO1 (missing CO2)
    let model_co = cantilever_model(true);
    let bundle_co = cantilever_bundle(true);
    let mut ctx_missing_co = build_context(&model_co, &bundle_co, true);
    let ap = ctx_missing_co.analysis_provenance.as_mut().unwrap();
    ap.load_combination_ids = vec![1, 2];
    ap.record_sha256 = ap.compute_record_sha256().unwrap();
    let rep_missing_co =
        verify_structural_engineering(&model_co, Some(&bundle_co), &ctx_missing_co);
    assert_eq!(chk16(&rep_missing_co).status, CheckStatus::Fail);
    assert!(chk16(&rep_missing_co).message.contains("CO2"));
    assert!(!rep_missing_co.promotion.promoted_to_engineering_checked);

    // Scenario C.2: loading_factors references non-existent LC 99
    let mut ctx_bad_ref = build_context(&model_co, &bundle_co, true);
    let ap2 = ctx_bad_ref.analysis_provenance.as_mut().unwrap();
    ap2.loading_factors.insert(
        "CO1".to_string(),
        vec![AnalysisLoadingFactor {
            load_case_id: 99,
            factor: 1.35,
        }],
    );
    ap2.record_sha256 = ap2.compute_record_sha256().unwrap();
    let rep_bad_ref = verify_structural_engineering(&model_co, Some(&bundle_co), &ctx_bad_ref);
    assert_eq!(chk16(&rep_bad_ref).status, CheckStatus::Fail);
    assert!(chk16(&rep_bad_ref).message.contains("LC99"));
    assert!(!rep_bad_ref.promotion.promoted_to_engineering_checked);

    // Scenario C.3: loading_factors populated while load_combination_ids is empty
    let mut ctx_inconsistent = build_context(&model_lc, &bundle_lc, false);
    let ap3 = ctx_inconsistent.analysis_provenance.as_mut().unwrap();
    ap3.loading_factors.insert(
        "CO1".to_string(),
        vec![AnalysisLoadingFactor {
            load_case_id: 1,
            factor: 1.0,
        }],
    );
    ap3.record_sha256 = ap3.compute_record_sha256().unwrap();
    let rep_inconsistent =
        verify_structural_engineering(&model_lc, Some(&bundle_lc), &ctx_inconsistent);
    assert_eq!(chk16(&rep_inconsistent).status, CheckStatus::Fail);
    assert!(!rep_inconsistent.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_m687_cross_language_golden_fixture_sha256_matches_python() {
    let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../workers/rfem-python/tests/fixtures/analysis_provenance_golden.json");
    let raw = std::fs::read_to_string(&fixture_path).expect("read golden fixture");
    let ap: AnalysisProvenanceEvidence =
        serde_json::from_str(&raw).expect("deserialize golden fixture");
    let computed = ap
        .compute_record_sha256()
        .expect("compute canonical sha256");
    assert_eq!(
        computed, ap.record_sha256,
        "Rust canonical SHA-256 must match Python golden fixture SHA-256 byte-for-byte"
    );
    assert_eq!(
        computed,
        "ae629082690cfa15a290a935f269b7bdffc5808db460124e3d58e66390948124"
    );
}

#[test]
fn test_m687_project_id_and_model_hash_mismatch_rejected() {
    let model = cantilever_model(true);
    let bundle = cantilever_bundle(true);

    let mut ctx_pid = build_context(&model, &bundle, true);
    ctx_pid.project_id = Some("wrong-project-id".to_string());
    let rep_pid = verify_structural_engineering(&model, Some(&bundle), &ctx_pid);
    assert_eq!(chk16(&rep_pid).status, CheckStatus::Fail);
    assert!(!rep_pid.promotion.promoted_to_engineering_checked);

    // Model geometry modified -> model_sha256 mismatch -> stale & Level 7 blocked
    let mut modified_model = cantilever_model(true);
    modified_model.nodes[1].x = Length::meters(3.5);
    let rep_mod = verify_structural_engineering(
        &modified_model,
        Some(&bundle),
        &build_context(&model, &bundle, true),
    );
    assert_eq!(chk16(&rep_mod).status, CheckStatus::Fail);
    assert!(!rep_mod.provenance.evidence_fresh);
    assert!(!rep_mod.promotion.promoted_to_engineering_checked);
}
