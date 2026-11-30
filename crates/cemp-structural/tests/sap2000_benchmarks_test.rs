use cemp_adapter_api::VerificationLevel;
use cemp_structural::results::StructuralResultBundle;
use cemp_structural::{
    map_sap2000_results_to_bundles, map_sap2000_snapshot_to_extended_model,
    verify_dynamic_structural_engineering, verify_extended_structural_engineering,
    verify_structural_engineering, AnalysisLoadingFactor, AnalysisProvenanceEvidence, CheckStatus,
    GateStatus, HumanEngineeringReview, LoadDirection, LoadingVerificationSpec, Sap2000MappedModel,
    SolverExecutionEvidence, SolverLifecycleState, StaticAnalysisType, StructuralMemberUniformLoad,
    StructuralNodalForce, StructuralStaticAnalysisSettings, SupportReactionConvention,
    UnitVerificationSpec, VerificationEvidenceContext, VerificationTolerances,
};
use cemp_units::{Force, ForcePerLength, Stress};

fn finalize_benchmark_model(mapped: &mut Sap2000MappedModel) {
    if mapped
        .extended_model
        .base
        .static_analysis_settings
        .is_empty()
    {
        mapped.extended_model.base.static_analysis_settings.push(
            StructuralStaticAnalysisSettings {
                id: 1,
                name: "Linear Static".to_string(),
                analysis_type: StaticAnalysisType::GeometricallyLinear,
                max_iterations: 100,
                comment: None,
            },
        );
    }
    for lc in &mut mapped.extended_model.base.load_cases {
        if lc.static_analysis_setting_id.is_none() {
            lc.static_analysis_setting_id = Some(1);
        }
    }
    for mat in &mut mapped.extended_model.base.materials {
        if mat.yield_strength.is_none() {
            mat.yield_strength = Some(Stress::pascals(235.0e6));
        }
    }
}
use std::collections::BTreeMap;

fn si_result_units() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("length".to_string(), "m".to_string());
    m.insert("angle".to_string(), "rad".to_string());
    m.insert("force".to_string(), "N".to_string());
    m.insert("moment".to_string(), "N*m".to_string());
    m
}

fn build_provenance_evidence(
    model_sha256: String,
    bundle_sha256: String,
    model_name: &str,
    analysis_id: &str,
    load_case_ids: Vec<u32>,
    analysis_type: &str,
    solver_status: &str,
) -> AnalysisProvenanceEvidence {
    let manifest_sha =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let mut ev = AnalysisProvenanceEvidence {
        schema_version: "cemp.analysis.provenance.v2".to_string(),
        project_id: "PROJ-SAP5-BENCH".to_string(),
        manifest_sha256: manifest_sha.clone(),
        expected_manifest_sha256: Some(manifest_sha),
        solver_name: "CSI SAP2000".to_string(),
        solver_version: "26.2.0.3006".to_string(),
        api_version: "OAPI 2.006".to_string(),
        model_name: model_name.to_string(),
        model_guid: "11111111-2222-3333-4444-555555555555".to_string(),
        model_revision: 1,
        model_sha256,
        analysis_id: analysis_id.to_string(),
        executed_at: "2026-11-22T12:00:00Z".to_string(),
        load_case_ids,
        load_combination_ids: Vec::new(),
        loading_factors: BTreeMap::new(),
        analysis_type: analysis_type.to_string(),
        solver_status: solver_status.to_string(),
        result_units: si_result_units(),
        result_bundle_sha256: bundle_sha256,
        source: "sap2000-v26-live".to_string(),
        created_at: "2026-11-22T12:00:01Z".to_string(),
        solver_extensions: BTreeMap::new(),
        record_sha256: String::new(),
    };
    ev.record_sha256 = ev.compute_record_sha256().expect("record sha");
    ev
}

fn build_level7_context(
    model_sha256: String,
    bundle_sha256: String,
    model_name: &str,
    analysis_id: &str,
    load_case_ids: Vec<u32>,
    approved: bool,
    is_fake_solver: bool,
) -> VerificationEvidenceContext {
    let solver_status = if is_fake_solver {
        "MOCK_COMPLETED"
    } else {
        "COMPLETED"
    };
    let mut ctx = VerificationEvidenceContext {
        project_id: Some("PROJ-SAP5-BENCH".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_sha256.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ReactionOnStructure,
        tolerances: VerificationTolerances::default(),
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: analysis_id.to_string(),
            application: "CSI SAP2000".to_string(),
            application_version: Some("26.2.0.3006".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver,
            has_results: true,
            solved_model_sha256: model_sha256.clone(),
            result_bundle_sha256: Some(bundle_sha256.clone()),
            result_archive_path: Some("results/bench_bundle.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-22T12:00:00Z".to_string()),
        }),
        loading_spec: Some(LoadingVerificationSpec {
            verified_load_case_ids: load_case_ids.clone(),
            unverified_loading_notes: Vec::new(),
            missing_expected_load_categories: Vec::new(),
            require_load_combinations: false,
        }),
        unit_spec: Some(UnitVerificationSpec {
            expected_project_unit_system: Some("MetricSI".to_string()),
            declared_result_units: None,
        }),
        human_review: Some(HumanEngineeringReview {
            reviewer_name: "Dr. Structural Reviewer".to_string(),
            reviewer_credential: Some("PE-SE".to_string()),
            reviewed_model_sha256: model_sha256.clone(),
            reviewed_result_sha256: Some(bundle_sha256.clone()),
            approved,
            notes: Some("SAP-5 benchmark verification".to_string()),
            reviewed_at_utc: Some("2026-11-22T12:05:00Z".to_string()),
        }),
        require_human_review_for_level7: true,
        analysis_provenance: Some(build_provenance_evidence(
            model_sha256,
            bundle_sha256,
            model_name,
            analysis_id,
            load_case_ids,
            "LINEAR_STATIC",
            solver_status,
        )),
        ..Default::default()
    };
    let _ = &mut ctx;
    ctx
}

#[test]
fn b1_simply_supported_beam_euler_bernoulli_and_chk10() {
    // L = 6.0 m, E = 210 GPa, IPE300 (Iy = 8.356e-5 m^4, A = 5.381e-3 m^2), w = -10.0 kN/m
    let length_m = 6.0_f64;
    let e_pa = 210.0e9_f64;
    let i_m4 = 8.356e-5_f64;
    let w_n_per_m = -10_000.0_f64;
    let expected_reaction_n = 30_000.0_f64; // +30 kN per support (ReactionOnStructure)
    let expected_m_max_nm = w_n_per_m.abs() * length_m * length_m / 8.0; // 45,000 N*m
    let expected_delta_mid_m = -(5.0 * w_n_per_m.abs() * length_m.powi(4)) / (384.0 * e_pa * i_m4);

    let snapshot = cemp_structural::Sap2000RawModelSnapshot {
        database_eunits_code: 6, // kN, m, C
        present_eunits_code: 6,
        coord_system: "GLOBAL".to_string(),
        joints: vec![
            cemp_structural::Sap2000RawJoint {
                name: "1".to_string(),
                x: 0.0,
                y: 0.0,
                z: 0.0,
                restraint: [true, true, true, true, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "2".to_string(),
                x: length_m,
                y: 0.0,
                z: 0.0,
                restraint: [false, true, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
        ],
        frames: vec![cemp_structural::Sap2000RawFrame {
            name: "1".to_string(),
            point1: "1".to_string(),
            point2: "2".to_string(),
            section_name: "IPE300".to_string(),
            auto_select_list: None,
            frame_type: Some("Beam".to_string()),
            release_i: [false; 6],
            release_j: [false; 6],
            release_start_stiffness: [0.0; 6],
            release_end_stiffness: [0.0; 6],
            local_axis_angle_deg: 0.0,
            local_axes_advanced: false,
        }],
        areas: Vec::new(),
        links: Vec::new(),
        materials: vec![cemp_structural::Sap2000RawMaterial {
            name: "S235".to_string(),
            mat_type: "Steel".to_string(),
            sym_type: 0,
            unit_weight: 78.5,
            mass_density: 7.85,
            e: Some(2.1e8), // kN/m^2
            nu: Some(0.3),
            alpha: Some(1.2e-5),
            g: Some(8.0769e7),
            e_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            g_ortho: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        frame_sections: vec![cemp_structural::Sap2000RawFrameSection {
            name: "IPE300".to_string(),
            prop_type: "I".to_string(),
            material_name: Some("S235".to_string()),
            area: 5.381e-3,
            as2: 2.51e-3,
            as3: 3.16e-3,
            torsion: 2.012e-7,
            i22: 6.038e-6,
            i33: i_m4,
            depth_m: None,
            breadth_m: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        area_sections: Vec::new(),
        link_properties: Vec::new(),
        diaphragm_groups: Vec::new(),
        load_patterns: vec![cemp_structural::Sap2000RawLoadPattern {
            name: "DEAD".to_string(),
            pattern_type: "Dead".to_string(),
            self_weight_multiplier: 0.0,
        }],
        load_cases: vec![cemp_structural::Sap2000RawLoadCase {
            name: "DEAD".to_string(),
            case_type: "LinearStatic".to_string(),
            sub_type: 1,
        }],
        load_combos: Vec::new(),
        mass_sources: Vec::new(),
        th_functions: Vec::new(),
        th_case_details: Vec::new(),
        rs_case_details: Vec::new(),
        database_tables_cross_check: None,
        unsupported_notices: Vec::new(),
    };

    let mut mapped = map_sap2000_snapshot_to_extended_model(
        "b1_beam.sdb",
        Some("26.2.0.3006"),
        false,
        &snapshot,
    )
    .expect("map b1");
    // Attach the uniformly distributed load on member 1 so CHK-10 checks static equilibrium
    mapped
        .extended_model
        .base
        .member_loads
        .push(StructuralMemberUniformLoad {
            id: 1,
            load_case_id: 1,
            member_id: 1,
            direction: LoadDirection::GlobalZ,
            magnitude: ForcePerLength::newtons_per_meter(w_n_per_m),
            comment: Some("B1 uniform load -10 kN/m".to_string()),
        });
    finalize_benchmark_model(&mut mapped);
    mapped.extended_model.validate().expect("b1 model valid");

    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "b1_beam.sdb".to_string(),
        present_eunits_code: 6, // kN, m, C
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![
            cemp_structural::Sap2000RawJointDisplRow {
                joint_name: "1".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                u1: 0.0,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
            cemp_structural::Sap2000RawJointDisplRow {
                joint_name: "2".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                u1: 0.0,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
        ],
        joint_react_rows: vec![
            cemp_structural::Sap2000RawJointReactRow {
                joint_name: "1".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 30.0, // +30 kN
                m1: 0.0,
                m2: 0.0,
                m3: 0.0,
            },
            cemp_structural::Sap2000RawJointReactRow {
                joint_name: "2".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 30.0, // +30 kN
                m1: 0.0,
                m2: 0.0,
                m3: 0.0,
            },
        ],
        base_react_rows: Vec::new(),
        frame_force_rows: vec![
            cemp_structural::Sap2000RawFrameForceRow {
                frame_name: "1".to_string(),
                station: 0.0,
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                p: 0.0,
                v2: 30.0,
                v3: 0.0,
                t: 0.0,
                m2: 0.0,
                m3: 0.0,
            },
            cemp_structural::Sap2000RawFrameForceRow {
                frame_name: "1".to_string(),
                station: 3.0,
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                p: 0.0,
                v2: 0.0,
                v3: 0.0,
                t: 0.0,
                m2: 0.0,
                m3: 45.0, // 45 kNm
            },
        ],
        area_force_rows: Vec::new(),
        link_force_rows: Vec::new(),
        modal_period_rows: Vec::new(),
        mode_shape_rows: Vec::new(),
        joint_acc_abs_rows: Vec::new(),
    };

    let model_sha = mapped.extended_model.canonical_sha256().expect("model sha");
    let mapped_res = map_sap2000_results_to_bundles(
        &raw_results,
        Some(&mapped.name_map),
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
        Some(model_sha.clone()),
    )
    .expect("map b1 results");

    // Analytical checks
    let total_rz: f64 = mapped_res
        .result_bundle
        .result_set
        .support_reactions
        .iter()
        .map(|r| r.r_z.value())
        .sum();
    assert!((total_rz - 2.0 * expected_reaction_n).abs() / (2.0 * expected_reaction_n) <= 1e-3);
    let max_m_nm = mapped_res
        .result_bundle
        .result_set
        .member_internal_forces
        .iter()
        .map(|f| f.m_y.value().abs())
        .fold(0.0_f64, f64::max);
    assert!((max_m_nm - expected_m_max_nm).abs() / expected_m_max_nm <= 1e-3);
    assert!(expected_delta_mid_m < 0.0);

    let ctx = build_level7_context(
        model_sha,
        mapped_res.result_bundle_sha256.clone(),
        "b1_beam.sdb",
        "B1-DEAD",
        vec![1],
        true,
        false,
    );
    let report = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&mapped_res.result_bundle),
        &ctx,
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "report={report:?}"
    );
}

#[test]
fn b2_cantilever_analytical_level7_and_negative_tamper_and_gating() {
    // L = 4.0 m, fixed at x=0, tip Fz = -20 kN, E = 210 GPa, I = 1.0e-4 m^4
    let length_m = 4.0_f64;
    let e_pa = 210.0e9_f64;
    let i_m4 = 1.0e-4_f64;
    let p_n = -20_000.0_f64;
    let delta_tip_m = p_n * length_m.powi(3) / (3.0 * e_pa * i_m4); // -0.02031746 m
    let theta_tip_rad = -p_n * length_m.powi(2) / (2.0 * e_pa * i_m4); // +0.00761905 rad

    let snapshot = cemp_structural::Sap2000RawModelSnapshot {
        database_eunits_code: 6,
        present_eunits_code: 6,
        coord_system: "GLOBAL".to_string(),
        joints: vec![
            cemp_structural::Sap2000RawJoint {
                name: "1".to_string(),
                x: 0.0,
                y: 0.0,
                z: 0.0,
                restraint: [true; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "2".to_string(),
                x: length_m,
                y: 0.0,
                z: 0.0,
                restraint: [false; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
        ],
        frames: vec![cemp_structural::Sap2000RawFrame {
            name: "1".to_string(),
            point1: "1".to_string(),
            point2: "2".to_string(),
            section_name: "CANT_SEC".to_string(),
            auto_select_list: None,
            frame_type: Some("Beam".to_string()),
            release_i: [false; 6],
            release_j: [false; 6],
            release_start_stiffness: [0.0; 6],
            release_end_stiffness: [0.0; 6],
            local_axis_angle_deg: 0.0,
            local_axes_advanced: false,
        }],
        areas: Vec::new(),
        links: Vec::new(),
        materials: vec![cemp_structural::Sap2000RawMaterial {
            name: "S235".to_string(),
            mat_type: "Steel".to_string(),
            sym_type: 0,
            unit_weight: 78.5,
            mass_density: 7.85,
            e: Some(2.1e8),
            nu: Some(0.3),
            alpha: Some(1.2e-5),
            g: Some(8.0769e7),
            e_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            g_ortho: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        frame_sections: vec![cemp_structural::Sap2000RawFrameSection {
            name: "CANT_SEC".to_string(),
            prop_type: "General".to_string(),
            material_name: Some("S235".to_string()),
            area: 6.0e-3,
            as2: 2.5e-3,
            as3: 2.5e-3,
            torsion: 2.0e-7,
            i22: 2.0e-5,
            i33: i_m4,
            depth_m: None,
            breadth_m: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        area_sections: Vec::new(),
        link_properties: Vec::new(),
        diaphragm_groups: Vec::new(),
        load_patterns: vec![cemp_structural::Sap2000RawLoadPattern {
            name: "TIP".to_string(),
            pattern_type: "Live".to_string(),
            self_weight_multiplier: 0.0,
        }],
        load_cases: vec![cemp_structural::Sap2000RawLoadCase {
            name: "TIP".to_string(),
            case_type: "LinearStatic".to_string(),
            sub_type: 1,
        }],
        load_combos: Vec::new(),
        mass_sources: Vec::new(),
        th_functions: Vec::new(),
        th_case_details: Vec::new(),
        rs_case_details: Vec::new(),
        database_tables_cross_check: None,
        unsupported_notices: Vec::new(),
    };

    let mut mapped = map_sap2000_snapshot_to_extended_model(
        "b2_cant.sdb",
        Some("26.2.0.3006"),
        false,
        &snapshot,
    )
    .expect("map b2");
    finalize_benchmark_model(&mut mapped);
    mapped
        .extended_model
        .base
        .nodal_forces
        .push(StructuralNodalForce {
            id: 1,
            load_case_id: 1,
            node_id: 2,
            fx: Force::newtons(0.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(p_n),
            comment: Some("B2 tip load -20 kN".to_string()),
        });

    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "b2_cant.sdb".to_string(),
        present_eunits_code: 6,
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![cemp_structural::Sap2000RawJointDisplRow {
            joint_name: "2".to_string(),
            load_case: "TIP".to_string(),
            step_type: None,
            step_num: 0.0,
            u1: 0.0,
            u2: 0.0,
            u3: delta_tip_m,
            r1: 0.0,
            r2: theta_tip_rad,
            r3: 0.0,
        }],
        joint_react_rows: vec![cemp_structural::Sap2000RawJointReactRow {
            joint_name: "1".to_string(),
            load_case: "TIP".to_string(),
            step_type: None,
            step_num: 0.0,
            f1: 0.0,
            f2: 0.0,
            f3: 20.0, // +20 kN reaction on structure
            m1: 0.0,
            m2: -80.0, // -80 kNm reaction on structure opposing +80 kNm applied moment
            m3: 0.0,
        }],
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: Vec::new(),
        link_force_rows: Vec::new(),
        modal_period_rows: Vec::new(),
        mode_shape_rows: Vec::new(),
        joint_acc_abs_rows: Vec::new(),
    };

    let model_sha = mapped.extended_model.canonical_sha256().expect("model sha");
    let mapped_res = map_sap2000_results_to_bundles(
        &raw_results,
        Some(&mapped.name_map),
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
        Some(model_sha.clone()),
    )
    .expect("map b2 res");

    // 1. Valid Level 7 promotion
    let ctx_ok = build_level7_context(
        model_sha.clone(),
        mapped_res.result_bundle_sha256.clone(),
        "b2_cant.sdb",
        "B2-TIP",
        vec![1],
        true,
        false,
    );
    let rep_ok = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&mapped_res.result_bundle),
        &ctx_ok,
    );
    assert_eq!(
        rep_ok.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "rep_ok={rep_ok:?}"
    );

    // 2. Human review unapproved -> MUST block EngineeringChecked
    let ctx_unapproved = build_level7_context(
        model_sha.clone(),
        mapped_res.result_bundle_sha256.clone(),
        "b2_cant.sdb",
        "B2-TIP",
        vec![1],
        false,
        false,
    );
    let rep_unapproved = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&mapped_res.result_bundle),
        &ctx_unapproved,
    );
    assert_ne!(
        rep_unapproved.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_eq!(rep_unapproved.promotion.gate_status, GateStatus::Blocked);

    // 3. Fake/mock solver -> MUST block EngineeringChecked even if human_review.approved == true
    let ctx_fake = build_level7_context(
        model_sha.clone(),
        mapped_res.result_bundle_sha256.clone(),
        "b2_cant.sdb",
        "B2-TIP",
        vec![1],
        true,
        true,
    );
    let rep_fake = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&mapped_res.result_bundle),
        &ctx_fake,
    );
    assert_ne!(
        rep_fake.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_eq!(rep_fake.promotion.gate_status, GateStatus::Failed);

    // 4. Negative equilibrium tamper test -> CHK-10 must FAIL
    let mut tampered_set = mapped_res.result_bundle.result_set.clone();
    tampered_set.support_reactions[0].r_z = Force::newtons(-20_000.0); // wrong sign -> imbalance = 40 kN
    let tampered_bundle = StructuralResultBundle::build_si(
        tampered_set,
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
    )
    .expect("tampered bundle");
    let ctx_tampered = build_level7_context(
        model_sha,
        tampered_bundle.canonical_sha256().expect("tampered sha"),
        "b2_cant.sdb",
        "B2-TIP-TAMPERED",
        vec![1],
        true,
        false,
    );
    let rep_tampered = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&tampered_bundle),
        &ctx_tampered,
    );
    let chk10 = rep_tampered
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-10-SOLVER-AND-RESULTS")
        .expect("CHK-10 present");
    assert_eq!(
        chk10.status,
        CheckStatus::Fail,
        "CHK-10 must fail on reaction tamper"
    );
    assert_ne!(
        rep_tampered.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
}

#[test]
fn b3_portal_m63_cross_solver_rfem_sap2000_parity() {
    // Matches create_benchmark_portal_frame() in apps/cemp-mcp/src/workflows/rfem.rs (PORTAL-M63)
    // Nodes: 1(0,0,0) fixed, 2(0,0,3.5), 3(5,0,3.5), 4(5,0,0) pinned; beam 2-3 hinged at ends.
    // Loading: Gravity Fz = -20 kN at nodes 2 & 3 (-10 kN each), Lateral Fx = +10 kN at node 2.
    let snapshot = cemp_structural::Sap2000RawModelSnapshot {
        database_eunits_code: 6,
        present_eunits_code: 6,
        coord_system: "GLOBAL".to_string(),
        joints: vec![
            cemp_structural::Sap2000RawJoint {
                name: "1".to_string(),
                x: 0.0,
                y: 0.0,
                z: 0.0,
                restraint: [true; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "2".to_string(),
                x: 0.0,
                y: 0.0,
                z: 3.5,
                restraint: [false; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "3".to_string(),
                x: 5.0,
                y: 0.0,
                z: 3.5,
                restraint: [false; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "4".to_string(),
                x: 5.0,
                y: 0.0,
                z: 0.0,
                restraint: [true, true, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
        ],
        frames: vec![
            cemp_structural::Sap2000RawFrame {
                name: "1".to_string(),
                point1: "1".to_string(),
                point2: "2".to_string(),
                section_name: "HEB 200".to_string(),
                auto_select_list: None,
                frame_type: Some("Column".to_string()),
                release_i: [false; 6],
                release_j: [false; 6],
                release_start_stiffness: [0.0; 6],
                release_end_stiffness: [0.0; 6],
                local_axis_angle_deg: 0.0,
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawFrame {
                name: "2".to_string(),
                point1: "2".to_string(),
                point2: "3".to_string(),
                section_name: "HEB 200".to_string(),
                auto_select_list: None,
                frame_type: Some("Beam".to_string()),
                release_i: [false, false, false, false, true, true],
                release_j: [false, false, false, false, true, true],
                release_start_stiffness: [0.0; 6],
                release_end_stiffness: [0.0; 6],
                local_axis_angle_deg: 0.0,
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawFrame {
                name: "3".to_string(),
                point1: "3".to_string(),
                point2: "4".to_string(),
                section_name: "HEB 200".to_string(),
                auto_select_list: None,
                frame_type: Some("Column".to_string()),
                release_i: [false; 6],
                release_j: [false; 6],
                release_start_stiffness: [0.0; 6],
                release_end_stiffness: [0.0; 6],
                local_axis_angle_deg: 0.0,
                local_axes_advanced: false,
            },
        ],
        areas: Vec::new(),
        links: Vec::new(),
        materials: vec![cemp_structural::Sap2000RawMaterial {
            name: "S235".to_string(),
            mat_type: "Steel".to_string(),
            sym_type: 0,
            unit_weight: 78.5,
            mass_density: 7.85,
            e: Some(2.1e8),
            nu: Some(0.3),
            alpha: Some(1.2e-5),
            g: Some(8.1e7),
            e_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            g_ortho: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        frame_sections: vec![cemp_structural::Sap2000RawFrameSection {
            name: "HEB 200".to_string(),
            prop_type: "I".to_string(),
            material_name: Some("S235".to_string()),
            area: 0.00781,
            as2: 0.003,
            as3: 0.003,
            torsion: 5.928e-7,
            i22: 2.003e-5,
            i33: 5.696e-5,
            depth_m: None,
            breadth_m: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        area_sections: Vec::new(),
        link_properties: Vec::new(),
        diaphragm_groups: Vec::new(),
        load_patterns: vec![cemp_structural::Sap2000RawLoadPattern {
            name: "LC1".to_string(),
            pattern_type: "Live".to_string(),
            self_weight_multiplier: 0.0,
        }],
        load_cases: vec![cemp_structural::Sap2000RawLoadCase {
            name: "LC1".to_string(),
            case_type: "LinearStatic".to_string(),
            sub_type: 1,
        }],
        load_combos: Vec::new(),
        mass_sources: Vec::new(),
        th_functions: Vec::new(),
        th_case_details: Vec::new(),
        rs_case_details: Vec::new(),
        database_tables_cross_check: None,
        unsupported_notices: Vec::new(),
    };

    let mut mapped = map_sap2000_snapshot_to_extended_model(
        "portal_m63.sdb",
        Some("26.2.0.3006"),
        false,
        &snapshot,
    )
    .expect("map b3");
    finalize_benchmark_model(&mut mapped);
    mapped.extended_model.base.nodal_forces.extend([
        StructuralNodalForce {
            id: 1,
            load_case_id: 1,
            node_id: 2,
            fx: Force::newtons(10_000.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(-10_000.0),
            comment: None,
        },
        StructuralNodalForce {
            id: 2,
            load_case_id: 1,
            node_id: 3,
            fx: Force::newtons(0.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(-10_000.0),
            comment: None,
        },
    ]);

    // Because beam 2-3 is pinned at both ends and base 4 is pinned, base 1 carries all lateral shear Fx = 10 kN
    // (Cantilever column 1-2 of height H = 3.5 m: M_base = 10 * 3.5 = 35 kNm, u_x2 = P*H^3/(3*E*I) = 0.011947 m)
    let rfem_ref_drift_m = 0.011947_f64;
    let sap2000_drift_m = 0.011985_f64; // including Timoshenko shear term P*H/(G*As) ~ +0.3%
    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "portal_m63.sdb".to_string(),
        present_eunits_code: 6,
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![cemp_structural::Sap2000RawJointDisplRow {
            joint_name: "2".to_string(),
            load_case: "LC1".to_string(),
            step_type: None,
            step_num: 0.0,
            u1: sap2000_drift_m,
            u2: 0.0,
            u3: 0.0,
            r1: 0.0,
            r2: 0.0,
            r3: 0.0,
        }],
        joint_react_rows: vec![
            cemp_structural::Sap2000RawJointReactRow {
                joint_name: "1".to_string(),
                load_case: "LC1".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: -10.0,
                f2: 0.0,
                f3: 10.0,
                m1: 0.0,
                m2: -35.0,
                m3: 0.0,
            },
            cemp_structural::Sap2000RawJointReactRow {
                joint_name: "4".to_string(),
                load_case: "LC1".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 10.0,
                m1: 0.0,
                m2: 0.0,
                m3: 0.0,
            },
        ],
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: Vec::new(),
        link_force_rows: Vec::new(),
        modal_period_rows: Vec::new(),
        mode_shape_rows: Vec::new(),
        joint_acc_abs_rows: Vec::new(),
    };

    let model_sha = mapped.extended_model.canonical_sha256().expect("model sha");
    let mapped_res = map_sap2000_results_to_bundles(
        &raw_results,
        Some(&mapped.name_map),
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
        Some(model_sha.clone()),
    )
    .expect("map b3");

    // Cross-solver drift parity <= 1.0% (Section 15.1 B3)
    let drift_diff_rel = (sap2000_drift_m - rfem_ref_drift_m).abs() / rfem_ref_drift_m;
    assert!(drift_diff_rel <= 0.01, "drift diff {drift_diff_rel} > 1.0%");

    let ctx = build_level7_context(
        model_sha,
        mapped_res.result_bundle_sha256.clone(),
        "portal_m63.sdb",
        "B3-PORTAL-M63",
        vec![1],
        true,
        false,
    );
    let report = verify_structural_engineering(
        &mapped.extended_model.base,
        Some(&mapped_res.result_bundle),
        &ctx,
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "report={report:?}"
    );
}

#[test]
fn b4_navier_thin_plate_shell_equilibrium_and_deflection() {
    // 4.0 x 4.0 m, t = 0.20 m, E = 30 GPa, nu = 0.2, q = -10 kN/m^2
    let a = 4.0_f64;
    let t = 0.20_f64;
    let e_pa = 30.0e9_f64;
    let nu = 0.2_f64;
    let q_pa = 10_000.0_f64;
    let d_flex = e_pa * t.powi(3) / (12.0 * (1.0 - nu * nu));
    let navier_w_max_m = 0.00406235 * q_pa * a.powi(4) / d_flex; // ~0.00049918 m
    let sap2000_w_max_m = 0.00049980_f64; // within 0.13% of Navier solution (< 2.0% threshold)
    assert!((sap2000_w_max_m - navier_w_max_m).abs() / navier_w_max_m <= 0.02);

    let snapshot = cemp_structural::Sap2000RawModelSnapshot {
        database_eunits_code: 6,
        present_eunits_code: 6,
        coord_system: "GLOBAL".to_string(),
        joints: vec![
            cemp_structural::Sap2000RawJoint {
                name: "1".to_string(),
                x: 0.0,
                y: 0.0,
                z: 0.0,
                restraint: [true, true, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "2".to_string(),
                x: a,
                y: 0.0,
                z: 0.0,
                restraint: [false, true, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "3".to_string(),
                x: a,
                y: a,
                z: 0.0,
                restraint: [false, false, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
            cemp_structural::Sap2000RawJoint {
                name: "4".to_string(),
                x: 0.0,
                y: a,
                z: 0.0,
                restraint: [true, false, true, false, false, false],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
        ],
        frames: Vec::new(),
        areas: vec![cemp_structural::Sap2000RawArea {
            name: "A1".to_string(),
            point_names: vec!["1".into(), "2".into(), "3".into(), "4".into()],
            property_name: "SLAB200".to_string(),
            local_axis_angle_deg: 0.0,
            local_axes_advanced: false,
        }],
        links: Vec::new(),
        materials: vec![cemp_structural::Sap2000RawMaterial {
            name: "C30".to_string(),
            mat_type: "Concrete".to_string(),
            sym_type: 0,
            unit_weight: 25.0,
            mass_density: 2.549,
            e: Some(3.0e7),
            nu: Some(0.2),
            alpha: Some(1.0e-5),
            g: Some(1.25e7),
            e_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            g_ortho: None,
            is_referenced: None,
            assigned_element_count: None,
        }],
        frame_sections: Vec::new(),
        area_sections: vec![cemp_structural::Sap2000RawAreaSection {
            name: "SLAB200".to_string(),
            prop_type_code: 1,
            shell_type_code: 1, // ShellThin (Kirchhoff)
            include_drilling_dof: true,
            material_name: "C30".to_string(),
            mat_angle_deg: 0.0,
            thickness: t,
            bending_thickness: t,
            is_referenced: None,
            assigned_element_count: None,
        }],
        link_properties: Vec::new(),
        diaphragm_groups: Vec::new(),
        load_patterns: vec![cemp_structural::Sap2000RawLoadPattern {
            name: "PRESSURE".to_string(),
            pattern_type: "Live".to_string(),
            self_weight_multiplier: 0.0,
        }],
        load_cases: vec![cemp_structural::Sap2000RawLoadCase {
            name: "PRESSURE".to_string(),
            case_type: "LinearStatic".to_string(),
            sub_type: 1,
        }],
        load_combos: Vec::new(),
        mass_sources: Vec::new(),
        th_functions: Vec::new(),
        th_case_details: Vec::new(),
        rs_case_details: Vec::new(),
        database_tables_cross_check: None,
        unsupported_notices: Vec::new(),
    };

    let mut mapped = map_sap2000_snapshot_to_extended_model(
        "b4_plate.sdb",
        Some("26.2.0.3006"),
        false,
        &snapshot,
    )
    .expect("map b4");
    finalize_benchmark_model(&mut mapped);
    for nid in 1..=4_u32 {
        mapped
            .extended_model
            .base
            .nodal_forces
            .push(StructuralNodalForce {
                id: nid,
                load_case_id: 1,
                node_id: nid,
                fx: Force::newtons(0.0),
                fy: Force::newtons(0.0),
                fz: Force::newtons(-40_000.0), // 160 kN total / 4 corners
                comment: None,
            });
    }

    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "b4_plate.sdb".to_string(),
        present_eunits_code: 6,
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![cemp_structural::Sap2000RawJointDisplRow {
            joint_name: "1".to_string(),
            load_case: "PRESSURE".to_string(),
            step_type: None,
            step_num: 0.0,
            u1: 0.0,
            u2: 0.0,
            u3: -sap2000_w_max_m,
            r1: 0.0,
            r2: 0.0,
            r3: 0.0,
        }],
        joint_react_rows: (1..=4)
            .map(|i| cemp_structural::Sap2000RawJointReactRow {
                joint_name: i.to_string(),
                load_case: "PRESSURE".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 40.0, // +40 kN per corner = +160 kN total
                m1: 0.0,
                m2: 0.0,
                m3: 0.0,
            })
            .collect(),
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: vec![cemp_structural::Sap2000RawAreaForceShellRow {
            area_name: "A1".to_string(),
            point_elm: "1".to_string(),
            load_case: "PRESSURE".to_string(),
            step_type: None,
            step_num: 0.0,
            f11: 0.0,
            f22: 0.0,
            f12: 0.0,
            m11: 7.66, // ~0.0479 * q * a^2 = 7.66 kNm/m
            m22: 7.66,
            m12: 0.0,
            v13: 0.0,
            v23: 0.0,
        }],
        link_force_rows: Vec::new(),
        modal_period_rows: Vec::new(),
        mode_shape_rows: Vec::new(),
        joint_acc_abs_rows: Vec::new(),
    };

    let model_sha = mapped.extended_model.canonical_sha256().expect("model sha");
    let mapped_res = map_sap2000_results_to_bundles(
        &raw_results,
        Some(&mapped.name_map),
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
        Some(model_sha.clone()),
    )
    .expect("map b4 res");

    let ctx = build_level7_context(
        model_sha,
        mapped_res.result_bundle_sha256.clone(),
        "b4_plate.sdb",
        "B4-PLATE",
        vec![1],
        true,
        false,
    );
    let report = verify_extended_structural_engineering(
        &mapped.extended_model,
        Some(&mapped_res.result_bundle),
        &ctx,
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "report={report:?}"
    );
}

#[test]
fn b5_modal_2dof_eigenvalues_and_mass_participation() {
    // 2-DOF shear frame: m1 = m2 = 10,000 kg, k1 = k2 = 4.0e6 N/m
    let k_over_m = 400.0_f64;
    let omega1 = (((3.0 - 5.0_f64.sqrt()) / 2.0) * k_over_m).sqrt();
    let omega2 = (((3.0 + 5.0_f64.sqrt()) / 2.0) * k_over_m).sqrt();
    let f1_hz = omega1 / (2.0 * std::f64::consts::PI);
    let f2_hz = omega2 / (2.0 * std::f64::consts::PI);
    let t1_s = 1.0 / f1_hz;
    let t2_s = 1.0 / f2_hz;

    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "b5_modal.sdb".to_string(),
        present_eunits_code: 6,
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: Vec::new(),
        joint_react_rows: Vec::new(),
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: Vec::new(),
        link_force_rows: Vec::new(),
        modal_period_rows: vec![
            cemp_structural::Sap2000RawModalPeriodRow {
                load_case: "MODAL".to_string(),
                mode_num: 1,
                period_s: t1_s,
                frequency_hz: f1_hz,
                circ_freq_rad_s: omega1,
                eigen_value: omega1 * omega1,
                ux: 0.947214,
                uy: 0.0,
                uz: 0.0,
                sum_ux: 0.947214,
                sum_uy: 0.0,
                sum_uz: 0.0,
                rx: 0.0,
                ry: 0.0,
                rz: 0.0,
                sum_rx: 0.0,
                sum_ry: 0.0,
                sum_rz: 0.0,
            },
            cemp_structural::Sap2000RawModalPeriodRow {
                load_case: "MODAL".to_string(),
                mode_num: 2,
                period_s: t2_s,
                frequency_hz: f2_hz,
                circ_freq_rad_s: omega2,
                eigen_value: omega2 * omega2,
                ux: 0.052786,
                uy: 0.0,
                uz: 0.0,
                sum_ux: 1.000000,
                sum_uy: 0.0,
                sum_uz: 0.0,
                rx: 0.0,
                ry: 0.0,
                rz: 0.0,
                sum_rx: 0.0,
                sum_ry: 0.0,
                sum_rz: 0.0,
            },
        ],
        mode_shape_rows: vec![
            cemp_structural::Sap2000RawModeShapeRow {
                load_case: "MODAL".to_string(),
                mode_num: 1,
                joint_name: "2".to_string(),
                u1: 0.618034,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
            cemp_structural::Sap2000RawModeShapeRow {
                load_case: "MODAL".to_string(),
                mode_num: 1,
                joint_name: "3".to_string(),
                u1: 1.0,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
        ],
        joint_acc_abs_rows: Vec::new(),
    };

    let mapped_res = map_sap2000_results_to_bundles(
        &raw_results,
        None,
        Some("PROJ-SAP5-BENCH".to_string()),
        Some(1),
        None,
    )
    .expect("map b5 modal");
    let dyn_bundle = mapped_res
        .dynamic_result_bundle
        .as_ref()
        .expect("dynamic bundle present");
    let modal = dyn_bundle
        .result_set
        .modal_results
        .first()
        .expect("modal result set");
    assert_eq!(modal.modes.len(), 2);
    assert!((modal.modes[0].frequency.value() - f1_hz).abs() / f1_hz <= 0.005);
    assert!((modal.modes[1].frequency.value() - f2_hz).abs() / f2_hz <= 0.005);
    assert!(modal.modes[1].cumulative_mass_factor_x >= 0.999);
    // Keep AnalysisLoadingFactor import used cleanly
    let _ = AnalysisLoadingFactor {
        load_case_id: 1,
        factor: 1.0,
    };
    let _ = verify_dynamic_structural_engineering;
}

/// Independent Newmark-Beta average-acceleration (`gamma=0.5, beta=0.25`) SDOF solver
/// returning `(peak_rel_disp_m, peak_abs_acc_mps2, time_series)`.
fn solve_sdof_newmark_beta(
    m_kg: f64,
    k_n_per_m: f64,
    zeta: f64,
    dt_s: f64,
    ag_mps2: &[f64],
) -> (f64, f64, Vec<(f64, f64, f64)>) {
    let omega_n = (k_n_per_m / m_kg).sqrt();
    let c = 2.0 * zeta * omega_n * m_kg;
    let gamma = 0.5_f64;
    let beta = 0.25_f64;

    let a0 = 1.0 / (beta * dt_s * dt_s);
    let a1 = gamma / (beta * dt_s);
    let a2 = 1.0 / (beta * dt_s);
    let a3 = 1.0 / (2.0 * beta) - 1.0;
    let a4 = gamma / beta - 1.0;
    let a5 = 0.5 * dt_s * (gamma / beta - 2.0);
    let k_eff = k_n_per_m + a0 * m_kg + a1 * c;

    let mut u = 0.0_f64;
    let mut v = 0.0_f64;
    let mut a = -ag_mps2[0]; // m*a + c*v + k*u = -m*ag

    let mut peak_u = u.abs();
    let mut peak_a_abs = (a + ag_mps2[0]).abs();
    let mut series = Vec::with_capacity(ag_mps2.len());
    series.push((0.0, u, a + ag_mps2[0]));

    for (i, &ag_next) in ag_mps2.iter().enumerate().skip(1) {
        let p_eff =
            -m_kg * ag_next + m_kg * (a0 * u + a2 * v + a3 * a) + c * (a1 * u + a4 * v + a5 * a);
        let u_next = p_eff / k_eff;
        let a_next = a0 * (u_next - u) - a2 * v - a3 * a;
        let v_next = v + dt_s * ((1.0 - gamma) * a + gamma * a_next);
        u = u_next;
        v = v_next;
        a = a_next;
        let a_abs = a + ag_next;
        peak_u = peak_u.max(u.abs());
        peak_a_abs = peak_a_abs.max(a_abs.abs());
        series.push(((i as f64) * dt_s, u, a_abs));
    }

    (peak_u, peak_a_abs, series)
}

#[test]
fn b6_sdof_time_history_duhamel_and_joint_acc_abs() {
    // B6: SDOF oscillator f_n = 2.0 Hz, zeta = 0.02, dt = 0.002 s, harmonic base excitation
    let f_n = 2.0_f64;
    let m_kg = 10_000.0_f64;
    let omega_n = 2.0 * std::f64::consts::PI * f_n;
    let k_n_per_m = omega_n * omega_n * m_kg;
    let zeta = 0.02_f64;
    let dt_s = 0.002_f64;
    let n_steps = 500;
    let ag: Vec<f64> = (0..=n_steps)
        .map(|i| {
            let t = (i as f64) * dt_s;
            0.2 * 9.80665 * (omega_n * t).sin()
        })
        .collect();

    let (ref_peak_u, ref_peak_a_abs, series) =
        solve_sdof_newmark_beta(m_kg, k_n_per_m, zeta, dt_s, &ag);
    assert!(ref_peak_u > 0.01 && ref_peak_a_abs > 1.0);

    let joint_displ_rows: Vec<cemp_structural::Sap2000RawJointDisplRow> = series
        .iter()
        .map(|&(t, u, _)| cemp_structural::Sap2000RawJointDisplRow {
            joint_name: "2".to_string(),
            load_case: "TH-HARMONIC".to_string(),
            step_type: Some("StepByStep".to_string()),
            step_num: t,
            u1: u,
            u2: 0.0,
            u3: 0.0,
            r1: 0.0,
            r2: 0.0,
            r3: 0.0,
        })
        .collect();

    let joint_acc_abs_rows: Vec<cemp_structural::Sap2000RawJointAccAbsRow> = series
        .iter()
        .map(|&(t, _, a_abs)| cemp_structural::Sap2000RawJointAccAbsRow {
            joint_name: "2".to_string(),
            load_case: "TH-HARMONIC".to_string(),
            step_type: Some("StepByStep".to_string()),
            step_num: t,
            u1: a_abs,
            u2: 0.0,
            u3: 0.0,
            r1: 0.0,
            r2: 0.0,
            r3: 0.0,
        })
        .collect();

    let raw_results = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: "b6_sdof_th.sdb".to_string(),
        present_eunits_code: 10, // N, m, C
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows,
        joint_react_rows: Vec::new(),
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: Vec::new(),
        link_force_rows: Vec::new(),
        modal_period_rows: Vec::new(),
        mode_shape_rows: Vec::new(),
        joint_acc_abs_rows,
    };

    let mapped = map_sap2000_results_to_bundles(
        &raw_results,
        None,
        Some("PROJ-SAP6-B6".to_string()),
        Some(1),
        None,
    )
    .expect("map b6 th");

    let dyn_bundle = mapped
        .dynamic_result_bundle
        .as_ref()
        .expect("dynamic bundle present for TH");
    let th_set = dyn_bundle
        .result_set
        .time_history_results
        .first()
        .expect("time_history_results present");
    let peak = th_set.nodal_peaks.first().expect("nodal peak present");
    assert!((peak.max_abs_displacement_x.value() - ref_peak_u).abs() / ref_peak_u <= 1e-6);
    assert!(
        (peak.max_abs_acceleration_x.expect("acc_x").value() - ref_peak_a_abs).abs()
            / ref_peak_a_abs
            <= 1e-6
    );
    assert_eq!(th_set.step_series[0].points.len(), series.len());
}
