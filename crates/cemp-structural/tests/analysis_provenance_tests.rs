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

fn cantilever_model() -> StructuralModel {
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "CEMP_M686_CANTILEVER".to_string(),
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
        load_combinations: vec![StructuralLoadCombination {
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
        }],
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

fn cantilever_bundle() -> StructuralResultBundle {
    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.6.370".to_string()),
            api_version: Some("2.16.6.370".to_string()),
            model_name: "CEMP_M686_CANTILEVER".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            extraction_timestamp_utc: Some("2026-11-14T16:00:00Z".to_string()),
        },
        unit_metadata: BTreeMap::new(),
        loading_catalog: vec![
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
            StructuralLoadingMetadata {
                loading: "CO1".into(),
                loading_type: Some("load_combination".into()),
                loading_id: Some(1),
                loading_name: Some("CO1".into()),
            },
        ],
        nodal_displacements: vec![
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
            StructuralNodalDisplacement {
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
            },
        ],
        support_reactions: vec![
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
            StructuralSupportReaction {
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
            },
        ],
        member_internal_forces: Vec::new(),
        surface_internal_forces: Vec::new(),
        warnings: Vec::new(),
    };
    StructuralResultBundle::build_si(set, Some("proj-m686".to_string()), Some(1))
        .expect("valid bundle")
}

fn valid_provenance(
    model: &StructuralModel,
    bundle: &StructuralResultBundle,
) -> AnalysisProvenanceEvidence {
    let model_sha = model.canonical_sha256().expect("model sha");
    let bundle_sha = bundle.canonical_sha256().expect("bundle sha");
    let manifest_sha =
        "1111111111111111111111111111111111111111111111111111111111111111".to_string();
    let mut loading_factors = BTreeMap::new();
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
    let mut result_units = BTreeMap::new();
    result_units.insert("displacement".to_string(), "m".to_string());
    result_units.insert("force".to_string(), "N".to_string());
    result_units.insert("moment".to_string(), "N·m".to_string());

    let mut ev = AnalysisProvenanceEvidence {
        schema_version: "cemp.analysis.provenance.v2".to_string(),
        project_id: "proj-m686".to_string(),
        manifest_sha256: manifest_sha.clone(),
        expected_manifest_sha256: Some(manifest_sha),
        solver_name: "Dlubal RFEM".to_string(),
        solver_version: "6.16.6.370".to_string(),
        api_version: "2.16.6.370".to_string(),
        model_name: "CEMP_M686_CANTILEVER".to_string(),
        model_guid: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string(),
        model_revision: 1,
        model_sha256: model_sha,
        analysis_id: "ana-001".to_string(),
        executed_at: "2026-11-14T16:00:00Z".to_string(),
        load_case_ids: vec![1, 2],
        load_combination_ids: vec![1],
        loading_factors,
        analysis_type: "LINEAR_STATIC".to_string(),
        solver_status: "COMPLETED".to_string(),
        result_units,
        result_bundle_sha256: bundle_sha,
        source: "rfem-6-live".to_string(),
        created_at: "2026-11-14T16:00:01Z".to_string(),
        solver_extensions: BTreeMap::new(),
        record_sha256: String::new(),
    };
    ev.record_sha256 = ev.compute_record_sha256().expect("record sha");
    ev
}

fn valid_context(
    model: &StructuralModel,
    bundle: &StructuralResultBundle,
) -> VerificationEvidenceContext {
    let model_sha = model.canonical_sha256().expect("model sha");
    let bundle_sha = bundle.canonical_sha256().expect("bundle sha");
    VerificationEvidenceContext {
        baseline_level: VerificationLevel::WorkflowVerified,
        project_id: Some("proj-m686".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_sha.clone()),
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        unit_spec: Some(UnitVerificationSpec {
            expected_project_unit_system: Some("MetricSI".to_string()),
            ..Default::default()
        }),
        loading_spec: Some(LoadingVerificationSpec {
            verified_load_case_ids: vec![1, 2],
            require_load_combinations: true,
            ..Default::default()
        }),
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "run-m686-001".to_string(),
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.6.370".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: model_sha.clone(),
            result_bundle_sha256: Some(bundle_sha.clone()),
            result_archive_path: Some("results/m686_bundle.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T16:00:00Z".to_string()),
        }),
        human_review: Some(HumanEngineeringReview {
            reviewer_name: "Dr. Structural Engineer".to_string(),
            reviewer_credential: Some("PE-12345".to_string()),
            reviewed_at_utc: Some("2026-11-14T16:05:00Z".to_string()),
            reviewed_model_sha256: model_sha,
            reviewed_result_sha256: Some(bundle_sha),
            approved: true,
            notes: None,
        }),
        analysis_provenance: Some(valid_provenance(model, bundle)),
        ..Default::default()
    }
}

fn chk16_status(report: &cemp_structural::StructuralVerificationReport) -> CheckStatus {
    report
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-16-ANALYSIS-PROVENANCE-INTEGRITY")
        .expect("CHK-16 present")
        .status
}

#[test]
fn test_valid_analysis_provenance_promotes_to_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let ctx = valid_context(&model, &bundle);

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Pass);
    assert!(
        report.promotion.promoted_to_engineering_checked,
        "expected promotion, blocking reasons: {:?}",
        report.promotion.blocking_reasons
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_eq!(report.promotion.gate_status, GateStatus::Promoted);
}

#[test]
fn test_result_hash_mismatch_blocks_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    let ap = ctx.analysis_provenance.as_mut().unwrap();
    ap.result_bundle_sha256 = "f".repeat(64);
    ap.record_sha256 = ap.compute_record_sha256().unwrap();

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_manifest_hash_mismatch_blocks_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    ctx.analysis_provenance
        .as_mut()
        .unwrap()
        .expected_manifest_sha256 = Some("2".repeat(64));

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_model_revision_bump_marks_analysis_stale_and_blocks_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    ctx.project_revision = Some(2);

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.provenance.evidence_fresh);
    assert!(!report.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_missing_load_case_or_combination_factors_blocks_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    let ap = ctx.analysis_provenance.as_mut().unwrap();
    ap.loading_factors.clear();
    ap.record_sha256 = ap.compute_record_sha256().unwrap();

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);

    let mut ctx2 = valid_context(&model, &bundle);
    let ap2 = ctx2.analysis_provenance.as_mut().unwrap();
    ap2.load_case_ids.clear();
    ap2.record_sha256 = ap2.compute_record_sha256().unwrap();
    let report2 = verify_structural_engineering(&model, Some(&bundle), &ctx2);
    assert_eq!(chk16_status(&report2), CheckStatus::Fail);
    assert!(!report2.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_solver_failure_and_missing_results_block_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    let ap = ctx.analysis_provenance.as_mut().unwrap();
    ap.solver_status = "FAILED".to_string();
    ap.record_sha256 = ap.compute_record_sha256().unwrap();

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);

    // Missing result bundle
    let ctx_no_res = valid_context(&model, &bundle);
    let report_no_res = verify_structural_engineering(&model, None, &ctx_no_res);
    assert_eq!(chk16_status(&report_no_res), CheckStatus::Fail);
    assert!(!report_no_res.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_wrong_result_units_and_unknown_rfem_fields_block_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    let ap = ctx.analysis_provenance.as_mut().unwrap();
    ap.result_units
        .insert("displacement".to_string(), "mm".to_string());
    ap.record_sha256 = ap.compute_record_sha256().unwrap();

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);

    let mut ctx_unknown = valid_context(&model, &bundle);
    let ap_unknown = ctx_unknown.analysis_provenance.as_mut().unwrap();
    ap_unknown.model_guid = "UNKNOWN".to_string();
    ap_unknown.record_sha256 = ap_unknown.compute_record_sha256().unwrap();

    let report_unknown = verify_structural_engineering(&model, Some(&bundle), &ctx_unknown);
    assert_eq!(chk16_status(&report_unknown), CheckStatus::Fail);
    assert!(!report_unknown.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_tampered_provenance_record_sha256_blocks_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();
    let mut ctx = valid_context(&model, &bundle);
    ctx.analysis_provenance.as_mut().unwrap().record_sha256 = "0".repeat(64);

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(chk16_status(&report), CheckStatus::Fail);
    assert!(!report.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_missing_human_review_and_hash_match_alone_never_grant_level7() {
    let model = cantilever_model();
    let bundle = cantilever_bundle();

    // 1. All hashes match, CHK-16 passes, but human_review is None -> Level 7 rejected!
    let mut ctx_no_review = valid_context(&model, &bundle);
    ctx_no_review.human_review = None;
    let report_no_review = verify_structural_engineering(&model, Some(&bundle), &ctx_no_review);
    assert_eq!(chk16_status(&report_no_review), CheckStatus::Pass);
    assert!(!report_no_review.promotion.promoted_to_engineering_checked);
    assert_eq!(report_no_review.promotion.gate_status, GateStatus::Blocked);

    // 2. All provenance hashes match + human_review present, but structural support is removed -> Level 7 rejected!
    let mut bad_model = cantilever_model();
    bad_model.nodal_supports.clear();
    let mut ctx_bad_eng = valid_context(&bad_model, &bundle);
    ctx_bad_eng.analysis_provenance = Some(valid_provenance(&bad_model, &bundle));
    let report_bad_eng = verify_structural_engineering(&bad_model, Some(&bundle), &ctx_bad_eng);
    assert_eq!(chk16_status(&report_bad_eng), CheckStatus::Pass);
    assert!(!report_bad_eng.promotion.promoted_to_engineering_checked);
    assert_eq!(report_bad_eng.promotion.gate_status, GateStatus::Failed);
}
