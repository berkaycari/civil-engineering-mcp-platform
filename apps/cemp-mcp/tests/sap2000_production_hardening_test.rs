use cemp_adapter_api::McpProfile;
use cemp_mcp::catalog::build_platform_tool_catalog;
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workflows::sap2000::{
    build_sap2000_scratch_model_with_slot, handle_sap2000_analysis_preview_with_slot,
    handle_sap2000_analysis_reconcile_with_slot, handle_sap2000_analysis_run_with_slot,
    handle_sap2000_results_extract_with_slot, Sap2000AnalysisPreviewParams,
    Sap2000AnalysisReconcileParams, Sap2000AnalysisRunParams, Sap2000ResultsExtractParams,
};
use cemp_structural::{
    build_sap2000_model_build_spec, DampingModel, ExtendedStructuralModel, InputProvenanceStatus,
    LineType, LoadActionCategory, LoadToMassConversion, MassMatrixType, MaterialCategory,
    MaterialReference, MemberType, ModalEigenSolverMethod, OrthotropicAxisConvention,
    OrthotropicPropertyProvenance, RotationalDofBehavior, Sap2000BuildGroupAssign,
    Sap2000BuildRsCase, Sap2000BuildRsFunc, Sap2000UnitPreset, StaticAnalysisType,
    StructuralCrossSection, StructuralDampingDefinition, StructuralDynamicResultBundle,
    StructuralLine, StructuralLoadCase, StructuralMaterial, StructuralMember,
    StructuralModalAnalysisSettings, StructuralModel, StructuralModelMetadata, StructuralNodalMass,
    StructuralNodalSupport, StructuralNode, StructuralOrthotropicMaterial,
    StructuralStaticAnalysisSettings, StructuralSurface, StructuralSurfaceClassification,
    StructuralSurfaceLocalAxes, StructuralSurfaceThickness, SurfaceNormalSense,
    SurfaceStiffnessType, TranslationalDofBehavior,
};
use cemp_units::{
    AngleRad, AreaM2, DampingRatio, DensityKgM3, FiniteFactor, LengthMeter, MassKg,
    NonNegativeFactor, PoissonRatio, SecondMomentOfAreaM4, SpecificWeightNM3, StressPa,
    ThermalExpansionPerK, STANDARD_GRAVITY_M_S2,
};
use std::collections::BTreeSet;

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

fn build_rs_balsa_tower_spec() -> cemp_structural::Sap2000ModelBuildSpec {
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
            model_name: "DASK-RS-TOWER-SAP8".to_string(),
            model_id: Some("DASK-RS-TOWER-SAP8".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("CEMP SAP-8".to_string()),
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
            comment: None,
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
        let b = story * 4 + 1;
        ext.surfaces.push(StructuralSurface {
            id: story,
            name: format!("SLAB_{story}"),
            surface_type: SurfaceStiffnessType::Standard,
            classification: StructuralSurfaceClassification::FloorPlate,
            thickness_id: 1,
            boundary_node_ids: vec![b, b + 1, b + 2, b + 3],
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
    ext.validate().expect("RS tower model valid");

    let mut spec = build_sap2000_model_build_spec(
        &ext,
        vec![Sap2000BuildGroupAssign {
            group_name: "DASK_ROOF_MONITOR".to_string(),
            joint_names: vec!["17".into(), "18".into(), "19".into(), "20".into()],
        }],
    )
    .expect("build spec");

    spec.rs_functions.push(Sap2000BuildRsFunc {
        name: "EK_C_RS".to_string(),
        periods_s: vec![0.0, 0.1, 0.4, 1.0, 2.0, 4.0],
        values_g: vec![0.4, 1.0, 1.0, 0.5, 0.25, 0.1],
        func_damp: 0.02,
    });
    spec.rs_cases.push(Sap2000BuildRsCase {
        name: "RS-X".to_string(),
        modal_case_name: Some("MODAL".to_string()),
        rs_func_name: "EK_C_RS".to_string(),
        direction_dof: "U1".to_string(),
        scale_factor: STANDARD_GRAVITY_M_S2,
        modal_comb_type: 1, // CQC
        damping_ratio: 0.02,
        dir_comb_type: 1, // SRSS
    });
    spec
}

#[tokio::test]
async fn sap8_profile_10_tool_parity_and_failure_recovery_ledger() {
    configure_test_signing_key();

    // 1. All 10 SAP2000 tools must be registered under McpProfile::Sap2000
    let catalog = build_platform_tool_catalog();
    let sap_tools: BTreeSet<&str> = catalog
        .iter()
        .filter(|t| t.profile == McpProfile::Sap2000)
        .map(|t| t.tool_name.as_str())
        .collect();
    let expected: BTreeSet<&str> = [
        "cemp_sap2000_health",
        "cemp_sap2000_model_inspect",
        "cemp_sap2000_model_preview",
        "cemp_sap2000_model_apply",
        "cemp_sap2000_analysis_preview",
        "cemp_sap2000_analysis_run",
        "cemp_sap2000_analysis_reconcile",
        "cemp_sap2000_results_preview",
        "cemp_sap2000_results_extract",
        "cemp_sap2000_analysis_provenance",
    ]
    .into_iter()
    .collect();
    assert_eq!(
        sap_tools, expected,
        "McpProfile::Sap2000 must expose all 10 tools"
    );

    // 2. Verify Response Spectrum spec serialization roundtrip
    let spec = build_rs_balsa_tower_spec();
    assert_eq!(spec.rs_functions.len(), 1);
    assert_eq!(spec.rs_cases.len(), 1);
    let json = serde_json::to_string(&spec).unwrap();
    let roundtrip: cemp_structural::Sap2000ModelBuildSpec = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.rs_cases[0].name, "RS-X");

    // 3. Timeout failure-injection locks retry until read-only reconcile clears ledger
    let ws = tempfile::tempdir().expect("tempdir sap8 offline");
    let slot = PersistentWorkerSlot::new();
    let prev = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview");
    let tok1 = prev["approval_token"].as_str().unwrap().to_string();

    let err_timeout = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: tok1,
            timeout_ms: Some(60_000),
            allow_mock_host: true,
            simulate_timeout: true,
        },
    )
    .await
    .expect_err("simulated timeout must block and leave ledger unresolved");
    assert!(err_timeout.contains("RECONCILIATION_REQUIRED"));

    let prev2 = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview2");
    let tok2 = prev2["approval_token"].as_str().unwrap().to_string();

    let err_locked_out = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: tok2,
            timeout_ms: Some(60_000),
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect_err("retry before reconcile must be blocked by ledger");
    assert!(!err_locked_out.is_empty());

    let reconciled = handle_sap2000_analysis_reconcile_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisReconcileParams {
            model_file: "rs_tower.sdb".to_string(),
            target_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("reconcile clears unresolved ledger");
    assert_eq!(reconciled["ledger_reconciled"], true);

    let prev3 = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview3");
    let tok3 = prev3["approval_token"].as_str().unwrap().to_string();

    let run_ok = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "rs_tower.sdb".to_string(),
            load_cases: Some(vec!["MODAL".to_string(), "RS-X".to_string()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: tok3,
            timeout_ms: Some(60_000),
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect("run after reconcile succeeds");
    assert_eq!(run_ok["is_mock_data"], true);
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn sap8_live_windows_response_spectrum_cqc_and_group_scaling() {
    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir sap8 live");
    let proj = cemp_project::Project::new("SAP8-RS-LIVE", cemp_project::UnitSystemPreset::SiMKn);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
        .save_atomically(&ws.path().join("manifest.json"))
        .unwrap();

    let slot = PersistentWorkerSlot::new();
    let spec = build_rs_balsa_tower_spec();
    let sdb_rel = "dask_tower_rs_sap8.sdb";

    let built =
        build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
            .await
            .expect("build RS tower sdb");
    assert_eq!(built["is_mock_data"], false);
    assert_eq!(built["rs_case_count"], 1);

    let cases = vec!["MODAL".to_string(), "RS-X".to_string()];
    let preview = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(cases.clone()),
            allow_mock_host: false,
        },
    )
    .await
    .expect("RS preview");
    let token = preview["approval_token"].as_str().unwrap().to_string();

    let run = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(cases.clone()),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: token,
            timeout_ms: Some(180_000),
            allow_mock_host: false,
            simulate_timeout: false,
        },
    )
    .await
    .expect("RS live run");
    assert_eq!(run["is_locked"], true);
    let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

    let extract = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsExtractParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(cases),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::NMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: false,
            expected_sdb_sha256: Some(solved_sha),
            output_bundle_path: Some("results/rs_tower_bundle.json".to_string()),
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
    .expect("RS extract");

    let dyn_bundle: StructuralDynamicResultBundle =
        serde_json::from_value(extract["dynamic_result_bundle"].clone())
            .expect("dynamic bundle present");
    assert!(dyn_bundle.result_set.modal_results[0].modes.len() >= 10);

    let displ_rows = extract["joint_displ_rows"]
        .as_array()
        .expect("joint_displ_rows");
    let max_rs_ux = displ_rows
        .iter()
        .filter(|r| r["load_case"].as_str() == Some("RS-X"))
        .filter_map(|r| r["u1"].as_f64().map(f64::abs))
        .fold(0.0_f64, f64::max);
    assert!(
        max_rs_ux > 0.0,
        "expected positive RS-X roof displacement, got {max_rs_ux}"
    );

    let base_rows = extract["base_react_rows"]
        .as_array()
        .expect("base_react_rows");
    let rs_base_vx = base_rows
        .iter()
        .filter(|r| r["load_case"].as_str() == Some("RS-X"))
        .filter_map(|r| r["fx"].as_f64().map(f64::abs))
        .fold(0.0_f64, f64::max);
    assert!(
        rs_base_vx > 0.0,
        "expected positive RS-X base shear, got {rs_base_vx}"
    );

    println!(
        "SAP-8 LIVE RESPONSE SPECTRUM: modes={}, f1={:.4} Hz, rs_roof_ux={max_rs_ux:.6} m, rs_base_vx={rs_base_vx:.4} N",
        dyn_bundle.result_set.modal_results[0].modes.len(),
        dyn_bundle.result_set.modal_results[0].modes[0].frequency.value()
    );

    slot.shutdown("sap8 live test done").await;
}
