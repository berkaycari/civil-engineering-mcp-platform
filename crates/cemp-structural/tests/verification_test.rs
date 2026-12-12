use cemp_adapter_api::VerificationLevel;
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultSource, StructuralSupportReaction,
};
use cemp_structural::{
    verify_structural_engineering, CheckStatus, CombinationType, ConnectionClassification,
    ConnectionEnd, ConnectionStiffnessSpec, DeclaredResultUnits, GateStatus,
    HumanEngineeringReview, InputProvenanceStatus, LineType, LoadActionCategory,
    LoadCombinationItem, LoadDirection, LoadingVerificationSpec, MaterialCategory,
    MaterialConstitutiveModel, MemberType, PropertyProvenanceRecord, RotationalDofBehavior,
    SolverExecutionEvidence, SolverLifecycleState, StaticAnalysisType, StructuralCrossSection,
    StructuralLoadCase, StructuralLoadCombination, StructuralMaterial, StructuralMember,
    StructuralMemberHinge, StructuralMemberUniformLoad, StructuralModel, StructuralModelMetadata,
    StructuralNodalForce, StructuralNodalSupport, StructuralNode, StructuralResultBundle,
    StructuralResultSet, StructuralStaticAnalysisSettings, StructuralVerificationReport,
    SupportReactionConvention, TranslationalDofBehavior, UnitVerificationSpec,
    UnsupportedEntityKind, UnsupportedEntityNotice, VerificationEvidenceContext,
};
use cemp_units::{
    Angle, Area, Density, EngineeringUnit, FiniteFactor, Force, ForcePerLength, Length, Moment,
    PoissonRatio, SecondMomentOfArea, SpecificWeight, Stress, ThermalExpansion,
};

fn portal_frame_model() -> StructuralModel {
    // 2D Portal frame in XZ plane (nodes 1(0,0,0) - 2(0,0,4) - 3(4,0,4) - 4(4,0,0))
    // Column lengths = 4 m each, beam length = 4 m => total length = 12.0 m
    // HEB 200 area = 0.00781 m^2, S235 unit_weight = 78500 N/m^3
    // Total self-weight = 12.0 * 0.00781 * 78500 = 7357.02 N (-Z)
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "PORTAL_BENCHMARK_M66".to_string(),
            model_id: Some("11111111-2222-3333-4444-555555555555".to_string()),
            software_source: Some("Synthetic M6.6 Fixture".to_string()),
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
                comment: Some("Left Base".to_string()),
            },
            StructuralNode {
                id: 2,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: Some("Left Eave".to_string()),
            },
            StructuralNode {
                id: 3,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: Some("Right Eave".to_string()),
            },
            StructuralNode {
                id: 4,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: Some("Right Base".to_string()),
            },
        ],
        lines: vec![
            cemp_structural::StructuralLine {
                id: 1,
                node_ids: vec![1, 2],
                line_type: LineType::Polyline,
                comment: None,
            },
            cemp_structural::StructuralLine {
                id: 2,
                node_ids: vec![2, 3],
                line_type: LineType::Polyline,
                comment: None,
            },
            cemp_structural::StructuralLine {
                id: 3,
                node_ids: vec![3, 4],
                line_type: LineType::Polyline,
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(210.0e9),
            shear_modulus: Some(Stress::pascals(80.769e9)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
            yield_strength: Some(Stress::pascals(235.0e6)),
            ultimate_strength: Some(Stress::pascals(360.0e6)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            material_id: 1,
            shape_type: "HEB".to_string(),
            area: Area::square_meters(0.00781),
            depth_m: None,
            breadth_m: None,
            moment_of_inertia_y: SecondMomentOfArea::meters4(56.96e-6),
            moment_of_inertia_z: SecondMomentOfArea::meters4(20.03e-6),
            torsion_constant: SecondMomentOfArea::meters4(59.28e-8),
            shear_area_y: Some(Area::square_meters(0.0053)),
            shear_area_z: Some(Area::square_meters(0.00248)),
            comment: None,
        }],
        member_hinges: vec![StructuralMemberHinge {
            id: 1,
            axial_x: TranslationalDofBehavior::Fixed,
            shear_y: TranslationalDofBehavior::Fixed,
            shear_z: TranslationalDofBehavior::Fixed,
            torsion_x: RotationalDofBehavior::Fixed,
            bending_y: RotationalDofBehavior::Free,
            bending_z: RotationalDofBehavior::Fixed,
            comment: Some("Pinned Moment Release".to_string()),
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
        ],
        nodal_supports: vec![StructuralNodalSupport {
            id: 1,
            node_ids: vec![1, 4],
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            comment: None,
        }],
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Geometrically Linear".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "Self-weight".to_string(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: true,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(-1.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Wind + Beam UDL".to_string(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: vec![StructuralLoadCombination {
            id: 1,
            name: "CO1".to_string(),
            combination_type: CombinationType::Uls,
            items: vec![
                LoadCombinationItem {
                    load_case_id: 1,
                    factor: FiniteFactor::try_new(1.35).unwrap(),
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: FiniteFactor::try_new(1.50).unwrap(),
                },
            ],
            comment: None,
        }],
        nodal_forces: vec![StructuralNodalForce {
            id: 1,
            load_case_id: 2,
            node_id: 2,
            fx: Force::newtons(10_000.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(0.0),
            comment: None,
        }],
        nodal_moments: vec![],
        member_loads: vec![StructuralMemberUniformLoad {
            id: 1,
            load_case_id: 2,
            member_id: 2,
            direction: LoadDirection::GlobalZ,
            magnitude: ForcePerLength::newtons_per_meter(-18_750.0),
            comment: None,
        }],
    }
}

fn portal_result_bundle(sign_multiplier: f64) -> StructuralResultBundle {
    let m = sign_multiplier;
    let lc1_r1_z = m * -3678.51;
    let lc1_r4_z = m * -3678.51;
    let lc2_r1_x = m * 5_000.0;
    let lc2_r4_x = m * 5_000.0;
    let lc2_r1_z = m * -27_500.0;
    let lc2_r4_z = m * -47_500.0;
    let co1_r1_x = 1.5 * lc2_r1_x;
    let co1_r4_x = 1.5 * lc2_r4_x;
    let co1_r1_z = 1.35 * lc1_r1_z + 1.5 * lc2_r1_z;
    let co1_r4_z = 1.35 * lc1_r4_z + 1.5 * lc2_r4_z;

    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: "PORTAL_BENCHMARK_M66".to_string(),
            model_id: Some("11111111-2222-3333-4444-555555555555".to_string()),
            extraction_timestamp_utc: Some("2026-11-13T20:00:00Z".to_string()),
        },
        unit_metadata: std::collections::BTreeMap::new(),
        loading_catalog: vec![
            StructuralLoadingMetadata {
                loading: "LC1".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(1),
                loading_name: Some("Self-weight".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "LC2".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(2),
                loading_name: Some("Wind + Beam UDL".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "CO1".to_string(),
                loading_type: Some("load_combination".to_string()),
                loading_id: Some(1),
                loading_name: Some("1.35*LC1 + 1.50*LC2".to_string()),
            },
        ],
        nodal_displacements: vec![
            StructuralNodalDisplacement {
                loading: "LC1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0001),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0005),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0002),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "LC2".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0100),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0040),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0020),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(1.35 * 0.0001 + 1.5 * 0.0100),
                u_y: Length::meters(0.0),
                u_z: Length::meters(1.35 * -0.0005 + 1.5 * -0.0040),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(1.35 * 0.0002 + 1.5 * 0.0020),
                phi_z: Angle::radians(0.0),
            },
        ],
        support_reactions: vec![
            StructuralSupportReaction {
                loading: "LC1".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(0.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(lc1_r1_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(0.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(lc1_r4_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(lc2_r1_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(lc2_r1_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(lc2_r4_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(lc2_r4_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(co1_r1_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(co1_r1_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(co1_r4_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(co1_r4_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
        ],
        member_internal_forces: vec![
            StructuralMemberInternalForce {
                loading: "LC1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(-3_678.51),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(0.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralMemberInternalForce {
                loading: "LC2".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(-27_500.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(5_000.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(1.35 * -3_678.51 + 1.5 * -27_500.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(1.5 * 5_000.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
        ],
        surface_internal_forces: Vec::new(),
        warnings: vec![],
    };
    StructuralResultBundle::build_si(set, Some("proj-m66-test".to_string()), Some(1))
        .expect("benchmark bundle builds")
}

fn valid_context(
    model: &StructuralModel,
    bundle: &StructuralResultBundle,
) -> VerificationEvidenceContext {
    let model_hash = model.canonical_sha256().expect("model hash");
    let bundle_hash = bundle.canonical_sha256().expect("bundle hash");
    VerificationEvidenceContext {
        project_id: Some("proj-m66-test".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_hash.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "run-m66-001".to_string(),
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: model_hash,
            result_bundle_sha256: Some(bundle_hash),
            result_archive_path: Some("results/portal_co1_bundle.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-13T20:00:05Z".to_string()),
        }),
        ..Default::default()
    }
}

fn check_status(report: &StructuralVerificationReport, check_id: &str) -> CheckStatus {
    report
        .checks
        .iter()
        .find(|c| c.check_id == check_id)
        .unwrap_or_else(|| panic!("missing check {check_id}"))
        .status
}

#[test]
fn test_complete_synthetic_model_promotes_to_engineering_checked_deterministically() {
    let model = portal_frame_model();
    let bundle = portal_result_bundle(1.0);
    let ctx = valid_context(&model, &bundle);

    let report_a = verify_structural_engineering(&model, Some(&bundle), &ctx);
    let report_b = verify_structural_engineering(&model, Some(&bundle), &ctx);

    assert_eq!(report_a.checks.len(), 12);
    for chk in &report_a.checks {
        assert_eq!(
            chk.status,
            CheckStatus::Pass,
            "check {} failed/blocked: {}",
            chk.check_id,
            chk.message
        );
    }
    assert!(report_a.promotion.promoted_to_engineering_checked);
    assert_eq!(
        report_a.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_eq!(report_a.promotion.gate_status, GateStatus::Promoted);
    assert!(report_a.provenance.evidence_fresh);
    assert_eq!(report_a.report_sha256, report_b.report_sha256);
    assert_eq!(report_a, report_b);

    let freshness = report_a.verify_freshness(&model, Some(&bundle), Some(1), Some(true));
    assert!(freshness.is_fresh);
    assert!(freshness.model_hash_matches);
    assert!(freshness.result_hash_matches);
    assert!(freshness.revision_matches);
    assert!(freshness.manifest_valid);
}

#[test]
fn test_reaction_sign_conventions_both_promoted_and_inverted_sign_fails() {
    let model = portal_frame_model();

    let bundle_reaction_on_structure = portal_result_bundle(-1.0);
    let mut ctx = valid_context(&model, &bundle_reaction_on_structure);
    ctx.reaction_convention = SupportReactionConvention::ReactionOnStructure;
    let ok_report =
        verify_structural_engineering(&model, Some(&bundle_reaction_on_structure), &ctx);
    assert!(ok_report.promotion.promoted_to_engineering_checked);

    // Inverted sign under ActionOnSupport must fail CHK-10 equilibrium!
    ctx.reaction_convention = SupportReactionConvention::ActionOnSupport;
    let bad_report =
        verify_structural_engineering(&model, Some(&bundle_reaction_on_structure), &ctx);
    assert_eq!(
        check_status(&bad_report, "CHK-10-SOLVER-AND-RESULTS"),
        CheckStatus::Fail
    );
    assert!(!bad_report.promotion.promoted_to_engineering_checked);
    assert_eq!(bad_report.promotion.gate_status, GateStatus::Failed);
}

#[test]
fn test_anti_self_certification_and_baseline_level_gate() {
    let model = portal_frame_model();
    let bundle = portal_result_bundle(1.0);

    // Below Level 6 (ContractVerified) must block promotion.
    let mut ctx_low = valid_context(&model, &bundle);
    ctx_low.baseline_level = VerificationLevel::ContractVerified;
    let low_rep = verify_structural_engineering(&model, Some(&bundle), &ctx_low);
    assert!(!low_rep.promotion.promoted_to_engineering_checked);
    assert_eq!(low_rep.promotion.gate_status, GateStatus::Blocked);
    assert_eq!(
        low_rep.promotion.achieved_level,
        VerificationLevel::ContractVerified
    );

    // Pre-declaring Level 7 (EngineeringChecked) must be rejected (anti-self-certification).
    let mut ctx_self = valid_context(&model, &bundle);
    ctx_self.baseline_level = VerificationLevel::EngineeringChecked;
    let self_rep = verify_structural_engineering(&model, Some(&bundle), &ctx_self);
    assert!(!self_rep.promotion.promoted_to_engineering_checked);
    assert_eq!(self_rep.promotion.gate_status, GateStatus::Blocked);
    assert_eq!(
        self_rep.promotion.achieved_level,
        VerificationLevel::WorkflowVerified
    );
    assert!(self_rep
        .promotion
        .blocking_reasons
        .iter()
        .any(|r| r.contains("Self-certified")));
}

#[test]
fn test_missing_and_invalid_material_properties_block_or_fail_promotion() {
    let mut model = portal_frame_model();
    model.materials[0].shear_modulus = None;
    model.materials[0].density = None;
    model.materials[0].yield_strength = None;
    let bundle = portal_result_bundle(1.0);
    let ctx = valid_context(&model, &bundle);

    let report = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(
        check_status(&report, "CHK-03-MATERIAL-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert!(!report.promotion.promoted_to_engineering_checked);

    // Orthotropic constitutive model missing E2 and G12 must fail explicitly.
    let model_ok = portal_frame_model();
    let mut ctx_ortho = valid_context(&model_ok, &bundle);
    ctx_ortho.material_constitutive_specs = vec![MaterialConstitutiveModel::Orthotropic {
        material_id: 1,
        e1_pa: Some(3.5e9),
        e2_pa: None,
        e3_pa: Some(2.0e8),
        nu12: Some(0.35),
        nu13: Some(0.30),
        nu23: Some(0.25),
        g12_pa: None,
        g13_pa: Some(1.5e8),
        g23_pa: Some(0.8e8),
        source_status: InputProvenanceStatus::Estimated,
        property_provenance: None,
    }];
    let ortho_rep = verify_structural_engineering(&model_ok, Some(&bundle), &ctx_ortho);
    assert_eq!(
        check_status(&ortho_rep, "CHK-03-MATERIAL-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert!(!ortho_rep.promotion.promoted_to_engineering_checked);

    // Poisson-shear inconsistency E != 2G(1+nu) must fail.
    let mut bad_iso = portal_frame_model();
    bad_iso.materials[0].shear_modulus = Some(Stress::pascals(10.0e9));
    let ctx_iso = valid_context(&bad_iso, &bundle);
    let iso_rep = verify_structural_engineering(&bad_iso, Some(&bundle), &ctx_iso);
    assert_eq!(
        check_status(&iso_rep, "CHK-03-MATERIAL-COMPLETENESS"),
        CheckStatus::Fail
    );
}

#[test]
fn timber_missing_strength_blocks_capacity_without_requiring_steel_yield() {
    let mut model = portal_frame_model();
    model.materials[0].category = MaterialCategory::Timber;
    model.materials[0].yield_strength = None;
    let bundle = portal_result_bundle(1.0);
    let report =
        verify_structural_engineering(&model, Some(&bundle), &valid_context(&model, &bundle));
    assert_eq!(
        check_status(&report, "CHK-03-MATERIAL-COMPLETENESS"),
        CheckStatus::Blocked
    );
}

#[test]
fn support_graph_distinguishes_unrestrained_and_coupled_only_nodes() {
    use cemp_structural::{verify_extended_structural_engineering, ExtendedStructuralModel};
    let mut base = portal_frame_model();
    base.nodes.push(StructuralNode {
        id: 99,
        x: Length::meters(1.0),
        y: Length::meters(1.0),
        z: Length::meters(1.0),
        support_id: None,
        comment: None,
    });
    let ctx = valid_context(&base, &portal_result_bundle(1.0));
    let mut ext = ExtendedStructuralModel::from_base(base);
    ext.links.push(
        serde_json::from_value(
            serde_json::json!({"id":1,"name":"L","node_i":1,"node_j":99,"property_id":1}),
        )
        .unwrap(),
    );
    ext.link_properties.push(serde_json::from_value(serde_json::json!({"id":1,"name":"P","dof_active":[true,false,false,false,false,false],"dof_fixed":[false,false,false,false,false,false],"stiffness_si":[0,0,0,0,0,0]})).unwrap());
    let status = |m: &ExtendedStructuralModel| {
        check_status(
            &verify_extended_structural_engineering(m, None, &ctx),
            "CHK-05-SUPPORT-COMPLETENESS",
        )
    };
    assert_eq!(status(&ext), CheckStatus::Fail);
    ext.link_properties[0].stiffness_si[0] = 100.0;
    assert_eq!(status(&ext), CheckStatus::Blocked);
    ext.link_properties[0].dof_active[0] = false;
    assert_eq!(status(&ext), CheckStatus::Fail);
}

#[test]
fn test_missing_supports_and_collinear_spin_instability_rejected() {
    let mut no_sup = portal_frame_model();
    no_sup.nodal_supports.clear();
    let bundle = portal_result_bundle(1.0);
    let ctx_none = valid_context(&no_sup, &bundle);
    let rep_none = verify_structural_engineering(&no_sup, Some(&bundle), &ctx_none);
    assert_eq!(
        check_status(&rep_none, "CHK-01-MODEL-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert_eq!(
        check_status(&rep_none, "CHK-05-SUPPORT-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert!(!rep_none.promotion.promoted_to_engineering_checked);

    // Collinear pinned supports along X axis with free rotations allow 3D rigid spin.
    let mut spin = portal_frame_model();
    spin.nodal_supports[0].rotation_x = RotationalDofBehavior::Free;
    spin.nodal_supports[0].rotation_y = RotationalDofBehavior::Free;
    spin.nodal_supports[0].rotation_z = RotationalDofBehavior::Free;
    let ctx_spin = valid_context(&spin, &bundle);
    let rep_spin = verify_structural_engineering(&spin, Some(&bundle), &ctx_spin);
    assert_eq!(
        check_status(&rep_spin, "CHK-05-SUPPORT-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert!(!rep_spin.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_incomplete_load_cases_and_missing_combinations_blocked_or_failed() {
    let mut empty_lc = portal_frame_model();
    empty_lc.load_cases.push(StructuralLoadCase {
        id: 3,
        name: "Empty Snow".to_string(),
        action_category: LoadActionCategory::Snow,
        self_weight_active: false,
        self_weight_factor: [
            FiniteFactor::try_new(0.0).unwrap(),
            FiniteFactor::try_new(0.0).unwrap(),
            FiniteFactor::try_new(0.0).unwrap(),
        ],
        static_analysis_setting_id: Some(1),
        comment: None,
    });
    let bundle = portal_result_bundle(1.0);
    let ctx = valid_context(&empty_lc, &bundle);
    let rep_empty = verify_structural_engineering(&empty_lc, Some(&bundle), &ctx);
    assert_eq!(
        check_status(&rep_empty, "CHK-07-LOADING-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert!(!rep_empty.promotion.promoted_to_engineering_checked);

    let model_ok = portal_frame_model();
    let mut ctx_unver = valid_context(&model_ok, &bundle);
    ctx_unver.loading_spec = Some(LoadingVerificationSpec {
        verified_load_case_ids: vec![1],
        unverified_loading_notes: vec!["Snow/wind field measurements pending".into()],
        missing_expected_load_categories: vec![],
        require_load_combinations: true,
    });
    let rep_unver = verify_structural_engineering(&model_ok, Some(&bundle), &ctx_unver);
    assert_eq!(
        check_status(&rep_unver, "CHK-07-LOADING-COMPLETENESS"),
        CheckStatus::Blocked
    );
    assert!(!rep_unver.promotion.promoted_to_engineering_checked);

    let mut no_combo = portal_frame_model();
    no_combo.load_combinations.clear();
    let ctx_nc = valid_context(&no_combo, &bundle);
    let rep_nc = verify_structural_engineering(&no_combo, Some(&bundle), &ctx_nc);
    assert_eq!(
        check_status(&rep_nc, "CHK-07-LOADING-COMPLETENESS"),
        CheckStatus::Fail
    );
}

#[test]
fn test_unsupported_element_types_never_silently_discarded() {
    let mut model = portal_frame_model();
    model.lines[1].line_type = LineType::Spline;
    model.members[1].member_type = MemberType::Other;
    let bundle = portal_result_bundle(1.0);
    let mut ctx = valid_context(&model, &bundle);
    ctx.unsupported_entities.push(UnsupportedEntityNotice {
        kind: UnsupportedEntityKind::Panel2D,
        entity_id: Some("PANEL-W1".to_string()),
        name: Some("Shear Wall Panel".to_string()),
        reason: "2D orthotropic shell element cannot be verified by 1D beam verification".into(),
        blocking_for_level7: true,
    });

    let rep = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(
        check_status(&rep, "CHK-12-UNSUPPORTED-ELEMENTS"),
        CheckStatus::Blocked
    );
    assert_eq!(rep.unsupported_findings.len(), 3);
    assert!(!rep.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_estimated_vs_measured_vs_unknown_provenance_and_human_review_binding() {
    let model = portal_frame_model();
    let bundle = portal_result_bundle(1.0);
    let model_hash = model.canonical_sha256().unwrap();
    let bundle_hash = bundle.canonical_sha256().unwrap();

    // Critical estimated input WITHOUT human review -> Blocked.
    let mut ctx_est = valid_context(&model, &bundle);
    ctx_est.provenance_records.push(PropertyProvenanceRecord {
        entity_type: "material".into(),
        entity_id: Some(1),
        property_name: "yield_strength".into(),
        status: InputProvenanceStatus::Estimated,
        critical: true,
        source_reference: Some("Coupon extrapolation".into()),
        note: None,
    });
    let rep_no_rev = verify_structural_engineering(&model, Some(&bundle), &ctx_est);
    assert_eq!(
        check_status(&rep_no_rev, "CHK-11-INPUT-PROVENANCE"),
        CheckStatus::Blocked
    );
    assert!(rep_no_rev.promotion.human_review_required);
    assert!(!rep_no_rev.promotion.human_review_satisfied);
    assert!(!rep_no_rev.promotion.promoted_to_engineering_checked);

    // Same estimated input WITH hash-bound HumanEngineeringReview -> Promoted!
    ctx_est.human_review = Some(HumanEngineeringReview {
        reviewer_name: "Dr. Structural Reviewer".into(),
        reviewer_credential: Some("PE-1042".into()),
        reviewed_model_sha256: model_hash.clone(),
        reviewed_result_sha256: Some(bundle_hash),
        approved: true,
        notes: Some("Coupon estimate conservative for S235".into()),
        reviewed_at_utc: Some("2026-11-13T21:00:00Z".into()),
    });
    let rep_with_rev = verify_structural_engineering(&model, Some(&bundle), &ctx_est);
    assert_eq!(
        check_status(&rep_with_rev, "CHK-11-INPUT-PROVENANCE"),
        CheckStatus::Pass
    );
    assert!(rep_with_rev.promotion.promoted_to_engineering_checked);

    // Critical UNKNOWN input CANNOT promote even with HumanEngineeringReview!
    ctx_est.provenance_records.push(PropertyProvenanceRecord {
        entity_type: "connection".into(),
        entity_id: Some(1),
        property_name: "rotational_stiffness".into(),
        status: InputProvenanceStatus::Unknown,
        critical: true,
        source_reference: None,
        note: Some("No lab test data".into()),
    });
    let rep_unk = verify_structural_engineering(&model, Some(&bundle), &ctx_est);
    assert_eq!(
        check_status(&rep_unk, "CHK-11-INPUT-PROVENANCE"),
        CheckStatus::Blocked
    );
    assert!(!rep_unk.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_stale_solver_results_fake_solver_and_model_hash_mutation() {
    let model = portal_frame_model();
    let bundle = portal_result_bundle(1.0);

    // Fake solver rejected.
    let mut ctx_fake = valid_context(&model, &bundle);
    ctx_fake.solver_evidence.as_mut().unwrap().is_fake_solver = true;
    let rep_fake = verify_structural_engineering(&model, Some(&bundle), &ctx_fake);
    assert_eq!(
        check_status(&rep_fake, "CHK-10-SOLVER-AND-RESULTS"),
        CheckStatus::Blocked
    );
    assert!(!rep_fake.promotion.promoted_to_engineering_checked);

    // Stale solved_model_sha256 rejected and marked stale.
    let mut ctx_stale = valid_context(&model, &bundle);
    ctx_stale
        .solver_evidence
        .as_mut()
        .unwrap()
        .solved_model_sha256 = "0000stalehash".to_string();
    let rep_stale = verify_structural_engineering(&model, Some(&bundle), &ctx_stale);
    assert!(!rep_stale.provenance.evidence_fresh);
    assert!(!rep_stale.promotion.promoted_to_engineering_checked);

    // Report generated on valid model becomes stale after modifying a node coordinate!
    let ctx_ok = valid_context(&model, &bundle);
    let valid_rep = verify_structural_engineering(&model, Some(&bundle), &ctx_ok);
    assert!(valid_rep.promotion.promoted_to_engineering_checked);

    let mut mutated_model = model.clone();
    mutated_model.nodes[2].x = Length::meters(4.5);
    let freshness = valid_rep.verify_freshness(&mutated_model, Some(&bundle), Some(1), Some(true));
    assert!(!freshness.is_fresh);
    assert!(!freshness.model_hash_matches);
    assert!(!freshness.stale_reasons.is_empty());

    // Revision or manifest invalidation also marks report stale.
    let rev_stale = valid_rep.verify_freshness(&model, Some(&bundle), Some(2), Some(true));
    assert!(!rev_stale.is_fresh);
    assert!(!rev_stale.revision_matches);

    let man_stale = valid_rep.verify_freshness(&model, Some(&bundle), Some(1), Some(false));
    assert!(!man_stale.is_fresh);
    assert!(!man_stale.manifest_valid);
}

#[test]
fn test_invalid_unit_combinations_and_gravity_mismatch_fail() {
    let model = portal_frame_model();
    let bundle = portal_result_bundle(1.0);
    let mut ctx = valid_context(&model, &bundle);
    ctx.unit_spec = Some(UnitVerificationSpec {
        expected_project_unit_system: Some("MetricSI".to_string()),
        declared_result_units: Some(DeclaredResultUnits {
            length: EngineeringUnit::M,
            angle: EngineeringUnit::Rad,
            force: EngineeringUnit::KN,
            moment: EngineeringUnit::KN, // Invalid! Force unit given as Moment.
            coordinate_system: Some("cartesian_z_up".to_string()),
        }),
    });

    let rep = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(
        check_status(&rep, "CHK-09-UNIT-CONSISTENCY"),
        CheckStatus::Fail
    );
    assert!(!rep.promotion.promoted_to_engineering_checked);

    let mut bad_grav = portal_frame_model();
    bad_grav.metadata.gravity_direction = [0.0, 0.0, 1.0]; // Contradicts cartesian_z_up!
    let ctx_g = valid_context(&bad_grav, &bundle);
    let rep_g = verify_structural_engineering(&bad_grav, Some(&bundle), &ctx_g);
    assert_eq!(
        check_status(&rep_g, "CHK-09-UNIT-CONSISTENCY"),
        CheckStatus::Fail
    );
}

#[test]
fn test_failed_equilibrium_and_superposition_checks_block_promotion() {
    let model = portal_frame_model();

    // Corrupt support reaction by 200 N so global equilibrium fails.
    let mut bad_eq_bundle = portal_result_bundle(1.0);
    let mut set = bad_eq_bundle.result_set.clone();
    set.support_reactions[2].r_x = Force::newtons(5_200.0);
    bad_eq_bundle =
        StructuralResultBundle::build_si(set, Some("proj-m66-test".to_string()), Some(1)).unwrap();
    let ctx_eq = valid_context(&model, &bad_eq_bundle);
    let rep_eq = verify_structural_engineering(&model, Some(&bad_eq_bundle), &ctx_eq);
    assert_eq!(
        check_status(&rep_eq, "CHK-10-SOLVER-AND-RESULTS"),
        CheckStatus::Fail
    );
    assert!(!rep_eq.promotion.promoted_to_engineering_checked);

    // Equilibrium exact on LC1, LC2, CO1, but nodal displacement CO1 violates linear superposition!
    let mut bad_sup_set = portal_result_bundle(1.0).result_set;
    bad_sup_set.nodal_displacements[2].u_x = Length::meters(0.025);
    let bad_sup_bundle =
        StructuralResultBundle::build_si(bad_sup_set, Some("proj-m66-test".to_string()), Some(1))
            .unwrap();
    let ctx_sup = valid_context(&model, &bad_sup_bundle);
    let rep_sup = verify_structural_engineering(&model, Some(&bad_sup_bundle), &ctx_sup);
    assert_eq!(
        check_status(&rep_sup, "CHK-10-SOLVER-AND-RESULTS"),
        CheckStatus::Fail
    );
    assert!(!rep_sup.promotion.promoted_to_engineering_checked);
}

#[test]
fn test_generic_dask_compatible_multi_finding_diagnostics_without_silent_discard() {
    // Purely generic verification test (no DASK-specific code) verifying that
    // 2D panels, wall assemblies, gussets, missing orthotropic balsa constants,
    // unresolved connection stiffness, incomplete supports, and unverified loading
    // are ALL surfaced explicitly and simultaneously.
    let mut model = portal_frame_model();
    model.materials[0].name = "Balsa Wood".to_string();
    model.materials[0].category = MaterialCategory::Timber;
    model.nodal_supports = vec![StructuralNodalSupport {
        id: 1,
        node_ids: vec![1],
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Free,
        rotation_x: RotationalDofBehavior::Free,
        rotation_y: RotationalDofBehavior::Free,
        rotation_z: RotationalDofBehavior::Free,
        comment: None,
    }];

    let bundle = portal_result_bundle(1.0);
    let mut ctx = valid_context(&model, &bundle);
    ctx.material_constitutive_specs = vec![MaterialConstitutiveModel::Orthotropic {
        material_id: 1,
        e1_pa: Some(3.5e9),
        e2_pa: None,
        e3_pa: None,
        nu12: None,
        nu13: None,
        nu23: None,
        g12_pa: None,
        g13_pa: None,
        g23_pa: None,
        source_status: InputProvenanceStatus::Unknown,
        property_provenance: None,
    }];
    ctx.connection_specs = vec![ConnectionStiffnessSpec {
        member_id: 2,
        end: ConnectionEnd::Both,
        classification: ConnectionClassification::Unresolved,
        provenance: InputProvenanceStatus::Unknown,
        note: Some("Gusset pin/glue rotational stiffness unresolved".into()),
    }];
    ctx.loading_spec = Some(LoadingVerificationSpec {
        verified_load_case_ids: vec![1],
        unverified_loading_notes: vec!["Shaking-table base input not verified".into()],
        missing_expected_load_categories: vec![],
        require_load_combinations: true,
    });
    ctx.unsupported_entities = vec![
        UnsupportedEntityNotice {
            kind: UnsupportedEntityKind::Panel2D,
            entity_id: Some("SUR-1".into()),
            name: Some("Shear Panel".into()),
            reason: "2D panel element not verified by 1D M6.6 linear check".into(),
            blocking_for_level7: true,
        },
        UnsupportedEntityNotice {
            kind: UnsupportedEntityKind::WallAssembly,
            entity_id: Some("WALL-1".into()),
            name: Some("Core Wall Assembly".into()),
            reason: "Multi-layer wall assembly unsupported".into(),
            blocking_for_level7: true,
        },
        UnsupportedEntityNotice {
            kind: UnsupportedEntityKind::GussetPlate,
            entity_id: Some("GUS-1".into()),
            name: Some("Corner Gusset".into()),
            reason: "2D gusset plate element unsupported".into(),
            blocking_for_level7: true,
        },
    ];

    let rep = verify_structural_engineering(&model, Some(&bundle), &ctx);
    assert_eq!(
        check_status(&rep, "CHK-03-MATERIAL-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert_eq!(
        check_status(&rep, "CHK-05-SUPPORT-COMPLETENESS"),
        CheckStatus::Fail
    );
    assert_eq!(
        check_status(&rep, "CHK-06-HINGE-AND-CONNECTION"),
        CheckStatus::Blocked
    );
    assert_eq!(
        check_status(&rep, "CHK-07-LOADING-COMPLETENESS"),
        CheckStatus::Blocked
    );
    assert_eq!(
        check_status(&rep, "CHK-12-UNSUPPORTED-ELEMENTS"),
        CheckStatus::Blocked
    );
    assert_eq!(rep.unsupported_findings.len(), 3);
    assert!(!rep.promotion.promoted_to_engineering_checked);
    assert_eq!(rep.promotion.gate_status, GateStatus::Failed);
}

#[test]
fn test_column_story_continuity_gap_fails_chk02_and_passes_when_linked() {
    use cemp_structural::{
        verify_extended_structural_engineering, ExtendedStructuralModel, StructuralLine,
        StructuralLinearLinkProperty, StructuralLinkElement,
    };

    // Column 1 spans z = 0..0.20 m unsplit while Beam 3 at z = 0.10 m stops 6 mm away in Y.
    let mut base = portal_frame_model();
    base.nodes = vec![
        StructuralNode {
            id: 1,
            x: Length::meters(0.0),
            y: Length::meters(0.0),
            z: Length::meters(0.0),
            support_id: Some(1),
            comment: None,
        },
        StructuralNode {
            id: 2,
            x: Length::meters(0.0),
            y: Length::meters(0.0),
            z: Length::meters(0.20),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 3,
            x: Length::meters(0.20),
            y: Length::meters(0.0),
            z: Length::meters(0.0),
            support_id: Some(1),
            comment: None,
        },
        StructuralNode {
            id: 4,
            x: Length::meters(0.20),
            y: Length::meters(0.0),
            z: Length::meters(0.10),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 5,
            x: Length::meters(0.20),
            y: Length::meters(0.0),
            z: Length::meters(0.20),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 6,
            x: Length::meters(0.0),
            y: Length::meters(-0.006),
            z: Length::meters(0.10),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 7,
            x: Length::meters(0.20),
            y: Length::meters(-0.006),
            z: Length::meters(0.10),
            support_id: None,
            comment: None,
        },
    ];
    base.lines = vec![
        StructuralLine {
            id: 1,
            line_type: LineType::Line,
            node_ids: vec![1, 2],
            comment: None,
        },
        StructuralLine {
            id: 2,
            line_type: LineType::Line,
            node_ids: vec![3, 4],
            comment: None,
        },
        StructuralLine {
            id: 3,
            line_type: LineType::Line,
            node_ids: vec![4, 5],
            comment: None,
        },
        StructuralLine {
            id: 4,
            line_type: LineType::Line,
            node_ids: vec![2, 5],
            comment: None,
        },
        StructuralLine {
            id: 5,
            line_type: LineType::Line,
            node_ids: vec![6, 7],
            comment: None,
        },
    ];
    base.members = vec![
        StructuralMember {
            id: 1,
            line_id: 1,
            member_type: MemberType::Column,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        },
        StructuralMember {
            id: 2,
            line_id: 2,
            member_type: MemberType::Column,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        },
        StructuralMember {
            id: 3,
            line_id: 3,
            member_type: MemberType::Column,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        },
        StructuralMember {
            id: 4,
            line_id: 4,
            member_type: MemberType::Beam,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        },
        StructuralMember {
            id: 5,
            line_id: 5,
            member_type: MemberType::Beam,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: Angle::radians(0.0),
            comment: None,
        },
    ];
    base.nodal_supports = vec![StructuralNodalSupport {
        id: 1,
        node_ids: vec![1, 3],
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Fixed,
        rotation_y: RotationalDofBehavior::Fixed,
        rotation_z: RotationalDofBehavior::Fixed,
        comment: None,
    }];
    base.nodal_forces = vec![StructuralNodalForce {
        id: 1,
        load_case_id: 1,
        node_id: 2,
        fx: Force::newtons(10.0),
        fy: Force::newtons(0.0),
        fz: Force::newtons(0.0),
        comment: None,
    }];

    let mut ext = ExtendedStructuralModel::from_base(base);
    ext.link_properties.push(StructuralLinearLinkProperty {
        id: 1,
        name: "GLUE_6MM".into(),
        dof_active: [true; 6],
        dof_fixed: [false; 6],
        stiffness_si: [1.0e8, 1.0e8, 1.0e8, 25.0, 25.0, 25.0],
        damping_si: [0.0; 6],
        dj2_m: 0.0,
        dj3_m: 0.0,
        ke_coupled: false,
        ce_coupled: false,
        comment: None,
    });
    // Node 7 is linked to Node 4 at z=0.10, while Column 1 (Node 1 -> Node 2) bypasses z=0.10 completely!
    ext.links.push(StructuralLinkElement {
        id: 1,
        name: "LK_COL2_BEAM".into(),
        node_i: 4,
        node_j: 7,
        property_id: 1,
        local_axis_angle_deg: 0.0,
        comment: None,
    });

    let ctx = VerificationEvidenceContext::default();
    let rep_unsplit = verify_extended_structural_engineering(&ext, None, &ctx);
    let chk02 = rep_unsplit
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-02-CONNECTIVITY")
        .unwrap();
    assert_eq!(chk02.status, CheckStatus::Fail);
    assert!(chk02.message.contains("bypasses story elevation"));

    // Split Column 1 at z=0.10 (Node 8) and add glue link Node 8 <-> Node 6
    ext.base.nodes.push(StructuralNode {
        id: 8,
        x: Length::meters(0.0),
        y: Length::meters(0.0),
        z: Length::meters(0.10),
        support_id: None,
        comment: None,
    });
    ext.base.lines[0].node_ids = vec![1, 8];
    ext.base.lines.push(StructuralLine {
        id: 6,
        line_type: LineType::Line,
        node_ids: vec![8, 2],
        comment: None,
    });
    ext.base.members.push(StructuralMember {
        id: 6,
        line_id: 6,
        member_type: MemberType::Column,
        section_id: 1,
        start_hinge_id: None,
        end_hinge_id: None,
        rotation_angle_rad: Angle::radians(0.0),
        comment: None,
    });
    ext.links.push(StructuralLinkElement {
        id: 2,
        name: "LK_COL1_BEAM".into(),
        node_i: 8,
        node_j: 6,
        property_id: 1,
        local_axis_angle_deg: 0.0,
        comment: None,
    });

    let rep_fixed = verify_extended_structural_engineering(&ext, None, &ctx);
    assert_eq!(
        check_status(&rep_fixed, "CHK-02-CONNECTIVITY"),
        CheckStatus::Pass
    );
}
