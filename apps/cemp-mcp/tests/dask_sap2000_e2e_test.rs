use cemp_adapter_api::VerificationLevel;
use cemp_dask::DaskEntityIdMap;
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workers::sap2000::locate_sap2000_worker_exe;
use cemp_mcp::workflows::sap2000::{
    build_sap2000_scratch_model_with_slot, handle_sap2000_analysis_preview_with_slot,
    handle_sap2000_analysis_provenance, handle_sap2000_analysis_run_with_slot,
    handle_sap2000_results_extract_with_slot, Sap2000AnalysisPreviewParams,
    Sap2000AnalysisProvenanceParams, Sap2000AnalysisRunParams, Sap2000ResultsExtractParams,
};
use cemp_mcp::workflows::verification::{
    run_structural_verification_workflow, StructuralVerifyParams,
};
use cemp_structural::{
    build_sap2000_model_build_spec, map_sap2000_results_to_bundles, AccelerationTimeHistory,
    AccelerogramSourceKind, DampingModel, ExcitationAxis, ExtendedStructuralModel, GateStatus,
    HumanEngineeringReview, InputProvenanceStatus, LineType, LoadActionCategory,
    LoadToMassConversion, MassMatrixType, MaterialCategory, MaterialReference, MemberType,
    ModalEigenSolverMethod, OrthotropicAxisConvention, OrthotropicPropertyProvenance,
    RotationalDofBehavior, Sap2000BuildGroupAssign, Sap2000RawJointAccAbsRow,
    Sap2000RawJointDisplRow, Sap2000RawModalPeriodRow, Sap2000RawResultsSnapshot,
    Sap2000UnitPreset, SolverExecutionEvidence, SolverLifecycleState, StaticAnalysisType,
    StructuralCrossSection, StructuralDampingDefinition, StructuralDynamicResultBundle,
    StructuralLine, StructuralLoadCase, StructuralMaterial, StructuralMember,
    StructuralModalAnalysisSettings, StructuralModel, StructuralModelMetadata, StructuralNodalMass,
    StructuralNodalSupport, StructuralNode, StructuralOrthotropicMaterial,
    StructuralStaticAnalysisSettings, StructuralSurface, StructuralSurfaceClassification,
    StructuralSurfaceLocalAxes, StructuralSurfaceThickness, StructuralTimeHistoryAnalysisSettings,
    StructuralTimeHistoryCase, SupportReactionConvention, SurfaceNormalSense, SurfaceStiffnessType,
    TimeHistoryExcitation, TimeIntegrationScheme, TranslationalDofBehavior,
    VerificationEvidenceContext,
};
use cemp_units::{
    AngleRad, AreaM2, DampingRatio, DensityKgM3, FiniteFactor, LengthMeter, MassKg,
    NonNegativeFactor, PoissonRatio, SecondMomentOfAreaM4, SpecificWeightNM3, StressPa,
    ThermalExpansionPerK, TimeS, STANDARD_GRAVITY_M_S2,
};
use sha2::{Digest, Sha256};
use std::path::Path;

fn configure_test_signing_key() {
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    std::env::set_var(
        "CEMP_APPROVAL_KEY",
        "4242424242424242424242424242424242424242424242424242424242424242",
    );
}

fn solve_sdof_newmark_beta(
    m_kg: f64,
    k_n_per_m: f64,
    zeta: f64,
    dt_s: f64,
    ag_mps2: &[f64],
) -> (f64, f64) {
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
    let mut a = -ag_mps2[0];
    let mut peak_u = u.abs();
    let mut peak_a_abs = (a + ag_mps2[0]).abs();

    for &ag_next in ag_mps2.iter().skip(1) {
        let p_eff =
            -m_kg * ag_next + m_kg * (a0 * u + a2 * v + a3 * a) + c * (a1 * u + a4 * v + a5 * a);
        let u_next = p_eff / k_eff;
        let a_next = a0 * (u_next - u) - a2 * v - a3 * a;
        let v_next = v + dt_s * ((1.0 - gamma) * a + gamma * a_next);
        u = u_next;
        v = v_next;
        a = a_next;
        peak_u = peak_u.max(u.abs());
        peak_a_abs = peak_a_abs.max((a + ag_next).abs());
    }
    (peak_u, peak_a_abs)
}

fn build_b6_sdof_extended_model(
    dt_s: f64,
    duration_s: f64,
    ag_g: &[f64],
) -> ExtendedStructuralModel {
    let f_n = 2.0_f64;
    let m_kg = 10_000.0_f64;
    let omega_n = 2.0 * std::f64::consts::PI * f_n;
    let k_n_per_m = omega_n * omega_n * m_kg;
    let l_m = 1.0_f64;
    let e_pa = 2.1e11_f64;
    // Cantilever tip lateral stiffness k = 3*E*I / L^3 => I = k * L^3 / (3 * E)
    let i_m4 = k_n_per_m * l_m.powi(3) / (3.0 * e_pa);

    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "B6_SDOF_TH".to_string(),
            model_id: Some("B6-SDOF-TH".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("CEMP SAP-6".to_string()),
            comment: None,
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.0),
                support_id: Some(1),
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(l_m),
                support_id: None,
                comment: None,
            },
        ],
        lines: vec![StructuralLine {
            id: 1,
            line_type: LineType::Line,
            node_ids: vec![1, 2],
            comment: None,
        }],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "ZERO_MASS_STEEL".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: StressPa::new(e_pa),
            shear_modulus: Some(StressPa::new(e_pa / 2.6)),
            poisson_ratio: PoissonRatio::from_valid_unchecked(0.3),
            unit_weight: SpecificWeightNM3::new(1.0e-6), // massless column; all mass at tip node 2
            density: Some(DensityKgM3::new(1.0e-7)),
            thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(1.2e-5)),
            yield_strength: Some(StressPa::new(235.0e6)),
            ultimate_strength: Some(StressPa::new(360.0e6)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "SDOF_COL".to_string(),
            material_id: 1,
            shape_type: "General".to_string(),
            area: AreaM2::new(0.1),
            depth_m: None,
            breadth_m: None,
            moment_of_inertia_y: SecondMomentOfAreaM4::new(i_m4),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(i_m4),
            torsion_constant: SecondMomentOfAreaM4::new(1.0e-4),
            shear_area_y: None, // pure Euler-Bernoulli k = 3EI/L^3
            shear_area_z: None,
            comment: None,
        }],
        member_hinges: Vec::new(),
        members: vec![StructuralMember {
            id: 1,
            line_id: 1,
            member_type: MemberType::Column,
            section_id: 1,
            start_hinge_id: None,
            end_hinge_id: None,
            rotation_angle_rad: AngleRad::new(0.0),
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
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Linear Static".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![StructuralLoadCase {
            id: 1,
            name: "DEAD".to_string(),
            action_category: LoadActionCategory::Permanent,
            self_weight_active: false,
            self_weight_factor: [
                FiniteFactor::from_finite_unchecked(0.0),
                FiniteFactor::from_finite_unchecked(0.0),
                FiniteFactor::from_finite_unchecked(0.0),
            ],
            static_analysis_setting_id: Some(1),
            comment: None,
        }],
        load_combinations: Vec::new(),
        nodal_forces: Vec::new(),
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    };

    let mut acc = AccelerationTimeHistory::from_uniform_g0(
        1,
        "B6_HARMONIC_G",
        TimeS::new(dt_s),
        ag_g,
        InputProvenanceStatus::Measured,
        Some("B6 harmonic waveform".to_string()),
    )
    .expect("valid accelerogram");
    acc.source_kind = AccelerogramSourceKind::SyntheticTest;

    let mut ext = ExtendedStructuralModel::from_base(base);
    ext.nodal_masses.push(StructuralNodalMass {
        id: 1,
        name: "TIP_MASS".to_string(),
        node_id: 2,
        mass_x: MassKg::new(m_kg),
        mass_y: MassKg::new(0.0),
        mass_z: MassKg::new(0.0),
        inertia_xx_kg_m2: None,
        inertia_yy_kg_m2: None,
        inertia_zz_kg_m2: None,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.load_to_mass_conversions.push(LoadToMassConversion {
        id: 1,
        name: "DEAD_MASS".to_string(),
        load_case_id: 1,
        factor: NonNegativeFactor::try_new(0.0).unwrap(),
        mass_directions: [true, false, false],
        comment: None,
    });
    ext.damping_definitions.push(StructuralDampingDefinition {
        id: 1,
        name: "MODAL_2PCT".to_string(),
        model: DampingModel::ConstantModalDamping {
            damping_ratio: DampingRatio::try_new(0.02).unwrap(),
        },
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.modal_analysis_settings
        .push(StructuralModalAnalysisSettings {
            id: 1,
            name: "MODAL".to_string(),
            mode_count: 1,
            mass_matrix_type: MassMatrixType::DiagonalLumped,
            eigen_solver: ModalEigenSolverMethod::SubspaceIteration,
            neglect_masses_in_z: true,
            target_cumulative_mass_ratio: Some(NonNegativeFactor::try_new(0.9).unwrap()),
            comment: None,
        });
    ext.accelerograms.push(acc);
    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 1,
            name: "TH_MODAL_SETTING".to_string(),
            integration_scheme: TimeIntegrationScheme::ModalSuperposition {
                include_all_defined_modes: true,
                mode_limit: Some(1),
            },
            time_step: TimeS::new(dt_s),
            duration: TimeS::new(duration_s),
            output_interval_steps: 1,
            damping_id: 1,
            modal_analysis_setting_id: Some(1),
            comment: None,
        });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 1,
        name: "TH-B6".to_string(),
        analysis_setting_id: 1,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::from_finite_unchecked(1.0),
            arrival_time_offset: TimeS::new(0.0),
        }],
        initial_load_case_id: None,
        load_to_mass_conversion_ids: Vec::new(),
        comment: None,
    });

    ext.validate().expect("B6 extended model valid");
    ext
}

#[test]
fn sap6_offline_dask_th_kpi_and_placeholder_blocks_level7() {
    let dt_s = 0.005_f64;
    let ag_g: Vec<f64> = (0..=100)
        .map(|i| 0.2 * (2.0 * std::f64::consts::PI * 2.0 * (i as f64) * dt_s).sin())
        .collect();
    let ext = build_b6_sdof_extended_model(dt_s, 0.5, &ag_g);
    let ag_mps2: Vec<f64> = ag_g.iter().map(|g| g * STANDARD_GRAVITY_M_S2).collect();
    assert!(
        (ext.accelerograms[0].samples[1].acceleration.value() - ag_mps2[1]).abs() < 1e-9,
        "g0 -> m/s^2 conversion must use STANDARD_GRAVITY_M_S2 (9.80665)"
    );

    let spec = build_sap2000_model_build_spec(
        &ext,
        vec![Sap2000BuildGroupAssign {
            group_name: "DASK_ROOF_MONITOR".to_string(),
            joint_names: vec!["2".to_string()],
        }],
    )
    .expect("build spec");
    assert_eq!(spec.th_cases.len(), 1);
    assert_eq!(spec.groups[0].group_name, "DASK_ROOF_MONITOR");

    let raw = Sap2000RawResultsSnapshot {
        model_file: "orgu_avlu_r05.sdb".to_string(),
        present_eunits_code: 10,
        program_version: Some("26.2.0.3006".to_string()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![
            Sap2000RawJointDisplRow {
                joint_name: "2".to_string(),
                load_case: "TH-KYH1".to_string(),
                step_type: Some("StepByStep".to_string()),
                step_num: 0.0,
                u1: 0.0,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
            Sap2000RawJointDisplRow {
                joint_name: "2".to_string(),
                load_case: "TH-KYH1".to_string(),
                step_type: Some("StepByStep".to_string()),
                step_num: 0.25,
                u1: 0.0185,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
        ],
        joint_react_rows: Vec::new(),
        base_react_rows: Vec::new(),
        frame_force_rows: Vec::new(),
        area_force_rows: Vec::new(),
        modal_period_rows: vec![Sap2000RawModalPeriodRow {
            load_case: "MODAL".to_string(),
            mode_num: 1,
            period_s: 0.5,
            frequency_hz: 2.0,
            circ_freq_rad_s: 12.5663706,
            eigen_value: 157.91367,
            ux: 1.0,
            uy: 0.0,
            uz: 0.0,
            sum_ux: 1.0,
            sum_uy: 0.0,
            sum_uz: 0.0,
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
            sum_rx: 0.0,
            sum_ry: 0.0,
            sum_rz: 0.0,
        }],
        mode_shape_rows: Vec::new(),
        link_force_rows: Vec::new(),
        joint_acc_abs_rows: vec![
            Sap2000RawJointAccAbsRow {
                joint_name: "2".to_string(),
                load_case: "TH-KYH1".to_string(),
                step_type: Some("StepByStep".to_string()),
                step_num: 0.0,
                u1: 0.0,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
            Sap2000RawJointAccAbsRow {
                joint_name: "2".to_string(),
                load_case: "TH-KYH1".to_string(),
                step_type: Some("StepByStep".to_string()),
                step_num: 0.25,
                u1: 3.12,
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            },
        ],
    };

    let mapped = map_sap2000_results_to_bundles(&raw, None, Some("DASK-R05".into()), Some(1), None)
        .expect("map th");
    let dyn_bundle: &StructuralDynamicResultBundle =
        mapped.dynamic_result_bundle.as_ref().expect("dyn_bundle");
    let peak = &dyn_bundle.result_set.time_history_results[0].nodal_peaks[0];
    assert!((peak.max_abs_displacement_x.value() - 0.0185).abs() < 1e-9);
    assert!((peak.max_abs_acceleration_x.unwrap().value() - 3.12).abs() < 1e-9);

    // Placeholder / SyntheticTest accelerogram must block Level 7 EngineeringChecked!
    let ws = tempfile::tempdir().unwrap();
    let model_sha = ext.canonical_sha256().unwrap();
    let rep = run_structural_verification_workflow(
        ws.path(),
        &StructuralVerifyParams {
            extended_model: Some(ext),
            result_bundle: Some(mapped.result_bundle),
            dynamic_result_bundle: Some(dyn_bundle.clone()),
            context: VerificationEvidenceContext {
                baseline_level: VerificationLevel::WorkflowVerified,
                reaction_convention: SupportReactionConvention::ReactionOnStructure,
                solver_evidence: Some(SolverExecutionEvidence {
                    solver_run_id: "SAP6-OFFLINE".to_string(),
                    application: "CSI SAP2000".to_string(),
                    application_version: Some("26.2.0.3006".to_string()),
                    lifecycle_state: SolverLifecycleState::Completed,
                    is_fake_solver: false,
                    has_results: true,
                    solved_model_sha256: model_sha.clone(),
                    result_bundle_sha256: Some(mapped.result_bundle_sha256),
                    result_archive_path: None,
                    manifest_integrity_valid: Some(true),
                    manifest_freshness_current: Some(true),
                    executed_at_utc: None,
                }),
                human_review: Some(HumanEngineeringReview {
                    reviewer_name: "Engineer".to_string(),
                    reviewer_credential: Some("PE".to_string()),
                    reviewed_model_sha256: model_sha,
                    reviewed_result_sha256: None,
                    approved: true,
                    notes: None,
                    reviewed_at_utc: None,
                }),
                require_human_review_for_level7: true,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("verify runs");
    assert_ne!(
        rep.report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_ne!(rep.report.promotion.gate_status, GateStatus::Promoted);
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn sap6_live_windows_b6_sdof_th_and_orgu_avlu_r05_e2e() {
    configure_test_signing_key();
    if locate_sap2000_worker_exe().is_none() {
        return;
    }

    let slot = PersistentWorkerSlot::new();

    // Part 1: Live B6 SDOF Time-History benchmark (f_n = 2.0 Hz, zeta = 0.02, dt = 0.005 s, T = 2.0 s)
    {
        let ws = tempfile::tempdir().expect("tempdir b6");
        let dt_s = 0.005_f64;
        let duration_s = 2.0_f64;
        let n_steps = (duration_s / dt_s).round() as usize;
        let omega_n = 2.0 * std::f64::consts::PI * 2.0;
        let ag_g: Vec<f64> = (0..=n_steps)
            .map(|i| 0.2 * (omega_n * (i as f64) * dt_s).sin())
            .collect();
        let ag_mps2: Vec<f64> = ag_g.iter().map(|g| g * STANDARD_GRAVITY_M_S2).collect();
        let m_kg = 10_000.0_f64;
        let k_n_per_m = omega_n * omega_n * m_kg;
        let (ref_peak_u, ref_peak_a_abs) =
            solve_sdof_newmark_beta(m_kg, k_n_per_m, 0.02, dt_s, &ag_mps2);

        let ext = build_b6_sdof_extended_model(dt_s, duration_s, &ag_g);
        let spec = build_sap2000_model_build_spec(
            &ext,
            vec![Sap2000BuildGroupAssign {
                group_name: "DASK_ROOF_MONITOR".to_string(),
                joint_names: vec!["2".to_string()],
            }],
        )
        .expect("b6 spec");

        let sdb_rel = "b6_sdof_live.sdb";
        let built =
            build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
                .await
                .expect("build b6 sdb");
        assert_eq!(built["is_mock_data"], false);

        let preview = handle_sap2000_analysis_preview_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisPreviewParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(vec!["MODAL".to_string(), "TH-B6".to_string()]),
                allow_mock_host: false,
            },
        )
        .await
        .expect("b6 preview");
        let token = preview["approval_token"].as_str().unwrap().to_string();

        let run = handle_sap2000_analysis_run_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisRunParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(vec!["MODAL".to_string(), "TH-B6".to_string()]),
                allow_unlock_before_run: true,
                approved: true,
                approval_token: token,
                timeout_ms: Some(300_000),
                allow_mock_host: false,
                simulate_timeout: false,
            },
        )
        .await
        .expect("b6 live run");
        assert_eq!(run["is_locked"], true);
        let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

        let extract = handle_sap2000_results_extract_with_slot(
            ws.path(),
            &slot,
            &Sap2000ResultsExtractParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(vec!["MODAL".to_string(), "TH-B6".to_string()]),
                load_combos: None,
                unit_preset: Sap2000UnitPreset::NMeterC,
                include_mode_shapes: false,
                include_database_tables_cross_check: false,
                include_element_forces: true,
                expected_sdb_sha256: Some(solved_sha),
                output_bundle_path: None,
                project_id: Some("SAP6-B6".to_string()),
                project_revision: Some(1),
                name_map: None,
                target_group: Some("DASK_ROOF_MONITOR".to_string()),
                detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
                raw_output_path: None,
                top_critical_count: 10,
                tower_definitions: Vec::new(),
                allow_mock_host: false,
            },
        )
        .await
        .expect("b6 live extract");

        let dyn_bundle: StructuralDynamicResultBundle =
            serde_json::from_value(extract["dynamic_result_bundle"].clone())
                .expect("dynamic_result_bundle present");
        let modal = &dyn_bundle.result_set.modal_results[0];
        let f1_sap = modal.modes[0].frequency.value();
        assert!(
            (f1_sap - 2.0).abs() / 2.0 <= 0.005,
            "B6 modal frequency f1={f1_sap} Hz vs 2.0 Hz"
        );
        let th_peak = &dyn_bundle.result_set.time_history_results[0].nodal_peaks[0];
        let u_sap = th_peak.max_abs_displacement_x.value();
        let a_sap = th_peak.max_abs_acceleration_x.expect("acc_x").value();
        let u_err = (u_sap - ref_peak_u).abs() / ref_peak_u;
        let a_err = (a_sap - ref_peak_a_abs).abs() / ref_peak_a_abs;
        println!(
            "SAP-6 LIVE B6 SDOF TH: f1={f1_sap:.4} Hz, u_sap={u_sap:.6} m (ref={ref_peak_u:.6}, err={:.3}%), a_abs_sap={a_sap:.4} m/s2 (ref={ref_peak_a_abs:.4}, err={:.3}%)",
            u_err * 100.0,
            a_err * 100.0
        );
        assert!(
            u_err <= 0.015,
            "B6 peak displacement error {u_err:.4} > 1.5%"
        );
        assert!(
            a_err <= 0.015,
            "B6 peak abs acceleration error {a_err:.4} > 1.5%"
        );
    }

    fn build_dask_connected_tower_extended_model() -> (ExtendedStructuralModel, Vec<String>) {
        // 4-story 3D connected balsa tower (0.30m x 0.30m footprint, 0.25m story height => H = 1.00m)
        let coords = [(0.0_f64, 0.0_f64), (0.30, 0.0), (0.30, 0.30), (0.0, 0.30)];
        let mut nodes = Vec::new();
        for story in 0..=4u32 {
            let z = (story as f64) * 0.25;
            for (corner, &(x, y)) in coords.iter().enumerate() {
                let id = story * 4 + (corner as u32) + 1;
                nodes.push(StructuralNode {
                    id,
                    x: LengthMeter::new(x),
                    y: LengthMeter::new(y),
                    z: LengthMeter::new(z),
                    support_id: if story == 0 { Some(1) } else { None },
                    comment: None,
                });
            }
        }

        let mut lines = Vec::new();
        let mut members = Vec::new();
        let mut next_id = 1u32;
        for story in 0..4u32 {
            for corner in 0..4u32 {
                let a = story * 4 + corner + 1;
                let b = (story + 1) * 4 + corner + 1;
                lines.push(StructuralLine {
                    id: next_id,
                    node_ids: vec![a, b],
                    line_type: LineType::Line,
                    comment: None,
                });
                members.push(StructuralMember {
                    id: next_id,
                    line_id: next_id,
                    member_type: MemberType::Column,
                    section_id: 1,
                    rotation_angle_rad: AngleRad::new(0.0),
                    start_hinge_id: None,
                    end_hinge_id: None,
                    comment: None,
                });
                next_id += 1;
            }
        }
        for story in 1..=4u32 {
            for corner in 0..4u32 {
                let a = story * 4 + corner + 1;
                let b = story * 4 + ((corner + 1) % 4) + 1;
                lines.push(StructuralLine {
                    id: next_id,
                    node_ids: vec![a, b],
                    line_type: LineType::Line,
                    comment: None,
                });
                members.push(StructuralMember {
                    id: next_id,
                    line_id: next_id,
                    member_type: MemberType::Beam,
                    section_id: 1,
                    rotation_angle_rad: AngleRad::new(0.0),
                    start_hinge_id: None,
                    end_hinge_id: None,
                    comment: None,
                });
                next_id += 1;
            }
        }

        let base = StructuralModel {
            metadata: StructuralModelMetadata {
                model_name: "Connected 3D Balsa DASK Frame + Orthotropic Slab Tower".to_string(),
                model_id: Some("DASK-CONNECTED-TOWER-SAP6".to_string()),
                unit_system: "MetricSI".to_string(),
                coordinate_system: "cartesian_z_up".to_string(),
                gravity_direction: [0.0, 0.0, -1.0],
                software_source: Some("CEMP".to_string()),
                comment: None,
            },
            nodes,
            lines,
            members,
            materials: vec![StructuralMaterial {
                id: 1,
                name: "BALSA".to_string(),
                category: MaterialCategory::Timber,
                elastic_modulus: StressPa::new(3.2e9),
                shear_modulus: Some(StressPa::new(1.8e8)),
                poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
                unit_weight: SpecificWeightNM3::new(1470.9975),
                density: Some(DensityKgM3::new(150.0)),
                thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(1.0e-5)),
                yield_strength: None,
                ultimate_strength: None,
                comment: None,
            }],
            cross_sections: vec![StructuralCrossSection {
                id: 1,
                name: "B6X6".to_string(),
                shape_type: "rectangle:6x6mm".to_string(),
                material_id: 1,
                area: AreaM2::new(3.6e-5),
                depth_m: Some(LengthMeter::new(0.006)),
                breadth_m: Some(LengthMeter::new(0.006)),
                shear_area_y: Some(AreaM2::new(3.0e-5)),
                shear_area_z: Some(AreaM2::new(3.0e-5)),
                moment_of_inertia_y: SecondMomentOfAreaM4::new(1.08e-10),
                moment_of_inertia_z: SecondMomentOfAreaM4::new(1.08e-10),
                torsion_constant: SecondMomentOfAreaM4::new(1.8252e-10),
                comment: None,
            }],
            nodal_supports: vec![StructuralNodalSupport {
                id: 1,
                node_ids: vec![1, 2, 3, 4],
                translation_x: TranslationalDofBehavior::Fixed,
                translation_y: TranslationalDofBehavior::Fixed,
                translation_z: TranslationalDofBehavior::Fixed,
                rotation_x: RotationalDofBehavior::Fixed,
                rotation_y: RotationalDofBehavior::Fixed,
                rotation_z: RotationalDofBehavior::Fixed,
                comment: Some("Base fixed nodes".to_string()),
            }],
            member_hinges: Vec::new(),
            load_cases: vec![StructuralLoadCase {
                id: 1,
                name: "DEAD".to_string(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: true,
                self_weight_factor: [
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(0.0),
                    FiniteFactor::from_finite_unchecked(1.0),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            }],
            load_combinations: Vec::new(),
            static_analysis_settings: vec![StructuralStaticAnalysisSettings {
                id: 1,
                name: "STATIC".to_string(),
                analysis_type: StaticAnalysisType::GeometricallyLinear,
                max_iterations: 100,
                comment: None,
            }],
            nodal_forces: Vec::new(),
            nodal_moments: Vec::new(),
            member_loads: Vec::new(),
        };

        let mut ext = ExtendedStructuralModel::from_base(base);
        ext.orthotropic_materials
            .push(StructuralOrthotropicMaterial {
                id: 1,
                name: "BALSA_ORTHO".to_string(),
                category: MaterialCategory::Timber,
                e1: StressPa::new(3.2e9),
                e2: StressPa::new(1.6e8),
                e3: Some(StressPa::new(9.0e7)),
                g12: StressPa::new(1.8e8),
                g13: Some(StressPa::new(1.6e8)),
                g23: Some(StressPa::new(4.5e7)),
                nu12: FiniteFactor::from_finite_unchecked(0.3),
                nu13: Some(FiniteFactor::from_finite_unchecked(0.28)),
                nu23: Some(FiniteFactor::from_finite_unchecked(0.24)),
                unit_weight: SpecificWeightNM3::new(1470.9975),
                density: Some(DensityKgM3::new(150.0)),
                fiber_axis_convention: OrthotropicAxisConvention::LocalX,
                parallel_strength: None,
                perpendicular_strength: None,
                shear_strength: None,
                provenance: Some(InputProvenanceStatus::Measured),
                property_provenance: Some(OrthotropicPropertyProvenance::uniform(
                    InputProvenanceStatus::Measured,
                )),
                comment: None,
            });
        ext.surface_thicknesses.push(StructuralSurfaceThickness {
            id: 1,
            name: "FLOOR_3MM".to_string(),
            thickness: LengthMeter::new(0.003),
            material: MaterialReference::Orthotropic(1),
            orthotropic_rotation_rad: AngleRad::new(0.0),
            provenance: Some(InputProvenanceStatus::Measured),
            comment: None,
        });
        for story in 1..=4u32 {
            let base_n = story * 4 + 1;
            ext.surfaces.push(StructuralSurface {
                id: story,
                name: format!("SLAB_{story}"),
                surface_type: SurfaceStiffnessType::Standard,
                classification: StructuralSurfaceClassification::FloorPlate,
                thickness_id: 1,
                boundary_node_ids: vec![base_n, base_n + 1, base_n + 2, base_n + 3],
                boundary_line_ids: Vec::new(),
                openings: Vec::new(),
                local_axes: StructuralSurfaceLocalAxes {
                    explicit_x_axis: Some([1.0, 0.0, 0.0]),
                    local_rotation_rad: AngleRad::new(0.0),
                    normal_sense: SurfaceNormalSense::PositiveZ,
                },
                diaphragm_rigid_in_plane: false,
                planarity_tolerance_m: LengthMeter::new(1.0e-4),
                comment: None,
            });
        }
        for nid in 5..=20u32 {
            ext.nodal_masses.push(StructuralNodalMass {
                id: nid,
                name: format!("MASS_{nid}"),
                node_id: nid,
                mass_x: MassKg::new(0.25),
                mass_y: MassKg::new(0.25),
                mass_z: MassKg::new(0.25),
                inertia_xx_kg_m2: None,
                inertia_yy_kg_m2: None,
                inertia_zz_kg_m2: None,
                provenance: InputProvenanceStatus::Measured,
                comment: None,
            });
        }
        ext.load_to_mass_conversions.push(LoadToMassConversion {
            id: 1,
            name: "DEAD_MASS".to_string(),
            load_case_id: 1,
            factor: NonNegativeFactor::try_new(0.0).unwrap(),
            mass_directions: [true, true, false],
            comment: None,
        });
        ext.damping_definitions.push(StructuralDampingDefinition {
            id: 1,
            name: "MODAL_2PCT".to_string(),
            model: DampingModel::ConstantModalDamping {
                damping_ratio: DampingRatio::try_new(0.02).unwrap(),
            },
            provenance: InputProvenanceStatus::Measured,
            comment: None,
        });
        ext.modal_analysis_settings
            .push(StructuralModalAnalysisSettings {
                id: 1,
                name: "MODAL".to_string(),
                mode_count: 12,
                mass_matrix_type: MassMatrixType::DiagonalLumped,
                eigen_solver: ModalEigenSolverMethod::SubspaceIteration,
                neglect_masses_in_z: false,
                target_cumulative_mass_ratio: Some(NonNegativeFactor::try_new(0.9).unwrap()),
                comment: None,
            });

        let dt_s = 0.005_f64;
        let duration_s = 0.25_f64;
        let n_pts = ((duration_s / dt_s).round() as usize) + 1;
        let kyh1_g: Vec<f64> = (0..n_pts)
            .map(|i| 0.25 * (2.0 * std::f64::consts::PI * 3.5 * (i as f64) * dt_s).sin())
            .collect();
        let kyh2_g: Vec<f64> = (0..n_pts)
            .map(|i| 0.30 * (2.0 * std::f64::consts::PI * 4.5 * (i as f64) * dt_s).sin())
            .collect();
        for (id, name, series) in [(1u32, "KYH1_FUNC", kyh1_g), (2u32, "KYH2_FUNC", kyh2_g)] {
            let mut acc = AccelerationTimeHistory::from_uniform_g0(
                id,
                name,
                TimeS::new(dt_s),
                &series,
                InputProvenanceStatus::Measured,
                None,
            )
            .expect("valid KYH accelerogram");
            acc.source_kind = AccelerogramSourceKind::SyntheticTest;
            ext.accelerograms.push(acc);
        }
        ext.time_history_analysis_settings
            .push(StructuralTimeHistoryAnalysisSettings {
                id: 1,
                name: "TH_SETTING".to_string(),
                integration_scheme: TimeIntegrationScheme::ModalSuperposition {
                    include_all_defined_modes: true,
                    mode_limit: Some(12),
                },
                time_step: TimeS::new(dt_s),
                duration: TimeS::new(duration_s),
                output_interval_steps: 1,
                damping_id: 1,
                modal_analysis_setting_id: Some(1),
                comment: None,
            });
        for (id, name, acc_id, dir) in [
            (1u32, "TH-KYH1", 1u32, ExcitationAxis::GlobalX),
            (2u32, "TH-KYH2", 2u32, ExcitationAxis::GlobalY),
        ] {
            ext.time_history_cases.push(StructuralTimeHistoryCase {
                id,
                name: name.to_string(),
                analysis_setting_id: 1,
                excitations: vec![TimeHistoryExcitation {
                    accelerogram_id: acc_id,
                    direction: dir,
                    scale_factor: FiniteFactor::from_finite_unchecked(1.0),
                    arrival_time_offset: TimeS::new(0.0),
                }],
                initial_load_case_id: None,
                load_to_mass_conversion_ids: Vec::new(),
                comment: None,
            });
        }
        ext.validate().expect("connected DASK balsa tower valid");
        (
            ext,
            vec!["17".into(), "18".into(), "19".into(), "20".into()],
        )
    }

    // Part 2: Connected 3D DASK Balsa Frame + Orthotropic Shell Tower -> MODAL + TH-KYH1 + TH-KYH2 -> KPI + Provenance
    {
        let (ext, roof_joints) = build_dask_connected_tower_extended_model();
        let ws = tempfile::tempdir().expect("tempdir dask tower");
        let proj =
            cemp_project::Project::new("DASK-TOWER-SAP6", cemp_project::UnitSystemPreset::SiMKn);
        proj.save_to_file(&ws.path().join("cemp_project.json"))
            .unwrap();
        cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
            .save_atomically(&ws.path().join("manifest.json"))
            .unwrap();

        let spec = build_sap2000_model_build_spec(
            &ext,
            vec![Sap2000BuildGroupAssign {
                group_name: "DASK_ROOF_MONITOR".to_string(),
                joint_names: roof_joints,
            }],
        )
        .expect("tower build spec");
        let sdb_rel = "dask_balsa_tower_sap6.sdb";
        let built =
            build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
                .await
                .expect("build connected balsa tower sdb");
        assert_eq!(built["is_mock_data"], false);

        let target_cases = vec![
            "MODAL".to_string(),
            "TH-KYH1".to_string(),
            "TH-KYH2".to_string(),
        ];
        let preview = handle_sap2000_analysis_preview_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisPreviewParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(target_cases.clone()),
                allow_mock_host: false,
            },
        )
        .await
        .expect("tower preview");
        let token = preview["approval_token"].as_str().unwrap().to_string();

        let run = handle_sap2000_analysis_run_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisRunParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(target_cases.clone()),
                allow_unlock_before_run: true,
                approved: true,
                approval_token: token,
                timeout_ms: Some(180_000),
                allow_mock_host: false,
                simulate_timeout: false,
            },
        )
        .await
        .expect("tower live run");
        assert_eq!(run["is_locked"], true);
        let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

        let bundle_rel = "results/tower_static_bundle.json";
        let extract = handle_sap2000_results_extract_with_slot(
            ws.path(),
            &slot,
            &Sap2000ResultsExtractParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(target_cases),
                load_combos: None,
                unit_preset: Sap2000UnitPreset::NMeterC,
                include_mode_shapes: false,
                include_database_tables_cross_check: false,
                include_element_forces: true,
                expected_sdb_sha256: Some(solved_sha),
                output_bundle_path: Some(bundle_rel.to_string()),
                project_id: Some(proj.id.clone()),
                project_revision: Some(proj.revision),
                name_map: None,
                target_group: Some("DASK_ROOF_MONITOR".to_string()),
                detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
                raw_output_path: None,
                top_critical_count: 10,
                tower_definitions: Vec::new(),
                allow_mock_host: false,
            },
        )
        .await
        .expect("tower extract");

        let dyn_bundle: StructuralDynamicResultBundle =
            serde_json::from_value(extract["dynamic_result_bundle"].clone())
                .expect("tower dynamic bundle");
        let modes = &dyn_bundle.result_set.modal_results[0].modes;
        assert!(
            modes.len() >= 10,
            "expected >= 10 modes, got {}",
            modes.len()
        );
        assert!(modes[0].frequency.value() > 0.0);
        assert_eq!(dyn_bundle.result_set.time_history_results.len(), 2);
        for th in &dyn_bundle.result_set.time_history_results {
            assert_eq!(th.nodal_peaks.len(), 4);
            assert!(!th.step_series.is_empty());
        }

        let kyh1_peak_u = dyn_bundle.result_set.time_history_results[0]
            .nodal_peaks
            .iter()
            .map(|p| p.max_abs_displacement_x.value())
            .fold(0.0_f64, f64::max);
        let kyh1_peak_a = dyn_bundle.result_set.time_history_results[0]
            .nodal_peaks
            .iter()
            .filter_map(|p| p.max_abs_acceleration_x.map(|a| a.value()))
            .fold(0.0_f64, f64::max);
        let kyh2_peak_u = dyn_bundle.result_set.time_history_results[1]
            .nodal_peaks
            .iter()
            .map(|p| p.max_abs_displacement_y.value())
            .fold(0.0_f64, f64::max);
        let kyh2_peak_a = dyn_bundle.result_set.time_history_results[1]
            .nodal_peaks
            .iter()
            .filter_map(|p| p.max_abs_acceleration_y.map(|a| a.value()))
            .fold(0.0_f64, f64::max);
        assert!(kyh1_peak_u > 0.0 && kyh1_peak_a > 0.0);
        assert!(kyh2_peak_u > 0.0 && kyh2_peak_a > 0.0);

        let prov = handle_sap2000_analysis_provenance(
            ws.path(),
            &Sap2000AnalysisProvenanceParams {
                model_file: sdb_rel.to_string(),
                analysis_id: "SAP6-TOWER-DYNAMIC".to_string(),
                result_bundle_path: bundle_rel.to_string(),
                result_bundle_sha256: extract["result_bundle_sha256"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                solver_version: extract["program_version"].as_str().map(ToString::to_string),
                api_version: Some("2.006".to_string()),
                model_sha256: None,
                load_case_ids: vec![1],
                load_combination_ids: vec![],
                analysis_type: Some("modal_and_time_history".to_string()),
            },
        )
        .expect("tower provenance");
        assert_eq!(prov["status"], "PROVENANCE_SEALED");
        println!(
            "SAP-6 LIVE CONNECTED TOWER: modes={}, f1={:.4} Hz, th_sets={}, kyh1_roof_ux={kyh1_peak_u:.6} m, kyh1_acc_x={kyh1_peak_a:.4} m/s2, kyh2_roof_uy={kyh2_peak_u:.6} m, kyh2_acc_y={kyh2_peak_a:.4} m/s2",
            modes.len(),
            modes[0].frequency.value(),
            dyn_bundle.result_set.time_history_results.len()
        );
    }

    // Part 3: Read-only Orgu_Avlu_R05 -> isolated build + modal run -> honest mechanism detection & SHA-256 non-mutation
    let r05_model_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json",
    );
    let r05_map_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_EntityIdMap.json",
    );
    if r05_model_path.is_file() && r05_map_path.is_file() {
        let sha_before = format!(
            "{:x}",
            Sha256::digest(std::fs::read(r05_model_path).unwrap())
        );
        let ext: ExtendedStructuralModel =
            serde_json::from_slice(&std::fs::read(r05_model_path).unwrap()).expect("parse R05 ext");
        let id_map: DaskEntityIdMap =
            serde_json::from_slice(&std::fs::read(r05_map_path).unwrap()).expect("parse R05 map");
        assert!(!id_map.entries().is_empty());

        let max_z = ext
            .base
            .nodes
            .iter()
            .map(|n| n.z.value())
            .fold(f64::NEG_INFINITY, f64::max);
        let roof_joints: Vec<String> = ext
            .base
            .nodes
            .iter()
            .filter(|n| (n.z.value() - max_z).abs() < 1e-3)
            .take(8)
            .map(|n| n.id.to_string())
            .collect();
        assert!(!roof_joints.is_empty());

        let ws = tempfile::tempdir().expect("tempdir r05");
        let proj =
            cemp_project::Project::new("DASK-R05-SAP6", cemp_project::UnitSystemPreset::SiMKn);
        proj.save_to_file(&ws.path().join("cemp_project.json"))
            .unwrap();
        cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
            .save_atomically(&ws.path().join("manifest.json"))
            .unwrap();

        let spec = build_sap2000_model_build_spec(
            &ext,
            vec![Sap2000BuildGroupAssign {
                group_name: "DASK_ROOF_MONITOR".to_string(),
                joint_names: roof_joints,
            }],
        )
        .expect("r05 build spec");

        let sdb_rel = "Orgu_Avlu_R05_sap6.sdb";
        let built =
            build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
                .await
                .expect("build R05 sdb");
        assert_eq!(built["is_mock_data"], false);

        let modal_only = vec!["MODAL-DASK-EIGEN".to_string()];
        let preview = handle_sap2000_analysis_preview_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisPreviewParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(modal_only.clone()),
                allow_mock_host: false,
            },
        )
        .await
        .expect("r05 modal preview");
        let token = preview["approval_token"].as_str().unwrap().to_string();

        let run = handle_sap2000_analysis_run_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisRunParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(modal_only.clone()),
                allow_unlock_before_run: true,
                approved: true,
                approval_token: token,
                timeout_ms: Some(180_000),
                allow_mock_host: false,
                simulate_timeout: false,
            },
        )
        .await
        .expect("r05 modal live run");
        assert_eq!(run["is_locked"], true);
        let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

        let extract_res = handle_sap2000_results_extract_with_slot(
            ws.path(),
            &slot,
            &Sap2000ResultsExtractParams {
                model_file: sdb_rel.to_string(),
                load_cases: Some(modal_only),
                load_combos: None,
                unit_preset: Sap2000UnitPreset::NMeterC,
                include_mode_shapes: false,
                include_database_tables_cross_check: false,
                include_element_forces: true,
                expected_sdb_sha256: Some(solved_sha),
                output_bundle_path: Some("results/r05_modal.json".to_string()),
                project_id: Some(proj.id.clone()),
                project_revision: Some(proj.revision),
                name_map: None,
                target_group: Some("DASK_ROOF_MONITOR".to_string()),
                detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
                raw_output_path: None,
                top_critical_count: 10,
                tower_definitions: Vec::new(),
                allow_mock_host: false,
            },
        )
        .await;
        let err = extract_res.expect_err(
            "R05 uncoupled components must fail-closed on rigid-body mode frequency <= 0",
        );
        assert!(
            err.contains("frequency must be strictly positive"),
            "unexpected R05 mechanism detection message: {err}"
        );

        let sha_after = format!(
            "{:x}",
            Sha256::digest(std::fs::read(r05_model_path).unwrap())
        );
        assert_eq!(
            sha_before, sha_after,
            "DASK workspace must NEVER be modified!"
        );
        println!("SAP-6 LIVE R05 AUDIT: solved MODAL-DASK-EIGEN and honestly rejected uncoupled rigid-body mechanism ({err}); original SHA-256 unchanged.");
    }

    let _ = slot.shutdown("sap6 live e2e done").await;
}
