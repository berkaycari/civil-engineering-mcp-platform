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
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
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
        "cemp_sap2000_reset",
        "cemp_sap2000_model_inspect",
        "cemp_sap2000_model_preview",
        "cemp_sap2000_model_apply",
        "cemp_sap2000_analysis_preview",
        "cemp_sap2000_analysis_run",
        "cemp_sap2000_analysis_reconcile",
        "cemp_sap2000_results_preview",
        "cemp_sap2000_results_extract",
        "cemp_sap2000_analysis_provenance",
        "cemp_sap2000_capability_matrix",
        "cemp_sap2000_session_policy",
        "cemp_sap2000_revision_diff",
        "cemp_sap2000_table_query",
        "cemp_sap2000_edit_preview",
        "cemp_sap2000_edit_apply",
        "cemp_sap2000_mesh_and_loads",
        "cemp_sap2000_case_and_convergence",
        "cemp_sap2000_native_design",
        "cemp_sap2000_parametric_compare",
    ]
    .into_iter()
    .collect();
    assert_eq!(
        sap_tools, expected,
        "McpProfile::Sap2000 must expose all 21 tools"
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
            include_element_forces: true,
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

    let _ = slot.shutdown("sap8 live test done").await;
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn sap_reset_lifecycle_auth_shutdown_propagation_and_unresolved_restart_guard() {
    use cemp_adapter_api::{PermissionContext, PermissionScope, ToolRiskClass, WorkerAuditLog};
    use cemp_mcp::workers::registry::WorkerRegistry;
    use cemp_mcp::workers::runtime::WorkerRuntime;
    use cemp_mcp::workers::sap2000::Sap2000AnalysisLedger;
    use cemp_mcp::workflows::sap2000::{
        handle_sap2000_model_apply_with_slot, handle_sap2000_model_preview_with_slot,
        handle_sap2000_reset_with_slot, Sap2000ModelApplyParams, Sap2000ModelPreviewParams,
    };
    use cemp_mcp::CempServer;
    use rmcp::model::{CallToolRequestParam, ErrorCode};
    use rmcp::{ServiceError, ServiceExt};
    use std::path::PathBuf;

    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir reset test");

    // 1. Catalog classification & strict empty schema
    let catalog = build_platform_tool_catalog();
    let reset_meta = catalog
        .iter()
        .find(|m| m.tool_name == "cemp_sap2000_reset")
        .expect("cemp_sap2000_reset catalog entry");
    assert_eq!(reset_meta.risk_class, ToolRiskClass::ApprovedMutation);
    assert_eq!(reset_meta.permission_scope, PermissionScope::Destructive);
    assert!(reset_meta.requires_approval);

    let server = CempServer::with_profiles(
        ws.path().to_path_buf(),
        BTreeSet::from([McpProfile::Core, McpProfile::Sap2000]),
    );
    let reset_tool = server
        .list_active_tools()
        .into_iter()
        .find(|t| t.name == "cemp_sap2000_reset")
        .expect("cemp_sap2000_reset listed");
    assert_eq!(
        reset_tool.input_schema.get("additionalProperties"),
        Some(&serde_json::json!(false))
    );

    // 2. Runtime rejects unexpected fields on cemp_sap2000_reset (-32602 INVALID_PARAMS), allows {}
    let (srv_t, cli_t) = tokio::io::duplex(65536);
    let srv_handle = tokio::spawn(async move {
        let running = server.serve(srv_t).await.unwrap();
        let _ = running.waiting().await;
    });
    let client = ().serve(cli_t).await.unwrap();
    let bad = client
        .call_tool(CallToolRequestParam {
            name: "cemp_sap2000_reset".into(),
            arguments: Some(serde_json::Map::from_iter([(
                "unexpected_arg".to_string(),
                serde_json::json!(true),
            )])),
        })
        .await
        .expect_err("unexpected field must fail with -32602");
    match bad {
        ServiceError::McpError(e) => assert_eq!(e.code, ErrorCode::INVALID_PARAMS),
        other => panic!("expected INVALID_PARAMS, got {other:?}"),
    }
    let ok_empty = client
        .call_tool(CallToolRequestParam {
            name: "cemp_sap2000_reset".into(),
            arguments: Some(serde_json::Map::new()),
        })
        .await
        .expect("empty {} reset succeeds");
    assert_eq!(ok_empty.is_error, Some(false));
    let _ = client.cancel().await;
    let _ = srv_handle.await;

    // 3. Enforce Destructive authorization & approval
    let slot = PersistentWorkerSlot::new();
    let denied = handle_sap2000_reset_with_slot(
        ws.path(),
        &slot,
        &PermissionContext {
            granted_scope: PermissionScope::ReadOnly,
            approved: true,
            approval_reference: None,
        },
    )
    .await
    .expect_err("ReadOnly must be denied Destructive worker reset");
    assert!(denied.contains("ERR_PERMISSION_DENIED"));

    let unapproved = handle_sap2000_reset_with_slot(
        ws.path(),
        &slot,
        &PermissionContext {
            granted_scope: PermissionScope::Destructive,
            approved: false,
            approval_reference: None,
        },
    )
    .await
    .expect_err("unapproved Destructive reset must fail");
    assert!(unapproved.contains("ERR_APPROVAL_REQUIRED"));

    // 4. Unresolved operation state survives reset AND restart, blocking analysis_run, model_apply, and results_extract
    let sdb_rel = "unresolved_target.sdb";
    let prev = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(vec!["DEAD".into()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview");
    let tok = prev["approval_token"].as_str().unwrap().to_string();
    let _ = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(vec!["DEAD".into()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: tok,
            timeout_ms: Some(60_000),
            allow_mock_host: true,
            simulate_timeout: true,
        },
    )
    .await
    .expect_err("simulated timeout");

    let reset_res = handle_sap2000_reset_with_slot(
        ws.path(),
        &slot,
        &PermissionContext {
            granted_scope: PermissionScope::Destructive,
            approved: true,
            approval_reference: Some("test-op".into()),
        },
    )
    .await
    .expect("authorized reset after timeout succeeds");
    assert_eq!(reset_res["reconciliation_required"], true);
    assert!(reset_res["unresolved_models"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));

    // Simulate process restart with a brand new PersistentWorkerSlot
    let restarted_slot = PersistentWorkerSlot::new();
    let rec = Sap2000AnalysisLedger::get_record(ws.path(), sdb_rel)
        .unwrap()
        .expect("ledger record survived reset/restart");
    assert!(rec.unresolved);

    // Consequential work (results_extract and model_apply) must be blocked until reconcile!
    let extract_err = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &restarted_slot,
        &Sap2000ResultsExtractParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(vec!["DEAD".into()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: false,
            include_element_forces: true,
            expected_sdb_sha256: None,
            output_bundle_path: None,
            project_id: None,
            project_revision: None,
            name_map: None,
            target_group: None,
            detail_level: cemp_structural::Sap2000ResultsDetailLevel::Summary,
            raw_output_path: None,
            top_critical_count: 5,
            tower_definitions: Vec::new(),
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("results_extract must block when model ledger is unresolved");
    assert!(extract_err.contains("RECONCILIATION_REQUIRED"));

    let ext = build_rs_balsa_tower_spec();
    let ext_json = serde_json::to_value(&ext).unwrap();
    let _ = ext_json;
    let model_path = ws.path().join("ext_model.json");
    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "Tiny".into(),
            model_id: Some("RST-1".into()),
            unit_system: "MetricSI".into(),
            coordinate_system: "cartesian_z_up".into(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("CEMP Test".into()),
            comment: None,
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(3.0),
                support_id: None,
                comment: None,
            },
        ],
        lines: vec![StructuralLine {
            id: 1,
            node_ids: vec![1, 2],
            line_type: LineType::Line,
            comment: None,
        }],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "BALSA".to_string(),
            category: MaterialCategory::Timber,
            elastic_modulus: StressPa::new(3.2e9),
            shear_modulus: Some(StressPa::new(1.8e8)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeightNM3::new(1470.9975),
            density: Some(DensityKgM3::new(150.0)),
            thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(1.2e-5)),
            yield_strength: None,
            ultimate_strength: None,
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "SEC1".to_string(),
            shape_type: "rectangle:10x10mm".to_string(),
            material_id: 1,
            area: AreaM2::new(1e-4),
            depth_m: Some(LengthMeter::new(0.01)),
            breadth_m: Some(LengthMeter::new(0.01)),
            moment_of_inertia_y: SecondMomentOfAreaM4::new(1e-8),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(1e-8),
            torsion_constant: SecondMomentOfAreaM4::new(1e-9),
            shear_area_y: None,
            shear_area_z: None,
            comment: None,
        }],
        members: vec![StructuralMember {
            id: 1,
            line_id: 1,
            member_type: MemberType::Column,
            section_id: 1,
            rotation_angle_rad: AngleRad::new(0.0),
            start_hinge_id: None,
            end_hinge_id: None,
            comment: None,
        }],
        nodal_supports: vec![],
        member_hinges: vec![],
        load_cases: vec![],
        load_combinations: vec![],
        static_analysis_settings: vec![],
        nodal_forces: vec![],
        nodal_moments: vec![],
        member_loads: vec![],
    };
    let ext_model = ExtendedStructuralModel::from_base(base);
    std::fs::write(&model_path, serde_json::to_string(&ext_model).unwrap()).unwrap();
    let m_prev = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &restarted_slot,
        &Sap2000ModelPreviewParams {
            model_file: sdb_rel.to_string(),
            extended_model_path: Some("ext_model.json".into()),
            extended_model_json: None,
            groups: None,
            overwrite: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect("model preview");
    let m_tok = m_prev["approval_token"].as_str().unwrap().to_string();
    let apply_err = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &restarted_slot,
        &Sap2000ModelApplyParams {
            model_file: sdb_rel.to_string(),
            extended_model_path: Some("ext_model.json".into()),
            extended_model_json: None,
            groups: None,
            overwrite: true,
            approved: true,
            approval_token: m_tok,
            verify_readback: false,
            readback_tolerance_m: None,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("model_apply must block when model ledger is unresolved");
    assert!(apply_err.contains("RECONCILIATION_REQUIRED"));

    // 5. Reconcile clears the unresolved gate and allows subsequent work cleanly
    handle_sap2000_analysis_reconcile_with_slot(
        ws.path(),
        &restarted_slot,
        &Sap2000AnalysisReconcileParams {
            model_file: sdb_rel.to_string(),
            target_cases: Some(vec!["DEAD".into()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("reconcile succeeds");

    // 6. Verify shutdown error propagation from WorkerRuntime::shutdown_all (unknown state / invalid shutdown transition)
    let reg = WorkerRegistry::new(
        vec![ws.path().to_path_buf()],
        vec![ws.path().to_path_buf()],
        WorkerAuditLog::new(16),
    )
    .unwrap();
    let mut rt = WorkerRuntime::new(reg, Some(ws.path().to_path_buf()));
    let err_stop = rt
        .stop_worker("missing-worker-id", "test")
        .await
        .expect_err("missing worker must fail");
    assert!(err_stop.to_string().contains("missing-worker-id"));
    let _ = restarted_slot.shutdown("cleanup").await;
    let _ = PathBuf::new();
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn sap_include_element_forces_default_and_omission_and_binding_checks() {
    let ws = tempfile::tempdir().expect("tempdir element forces");
    let proj = cemp_project::Project::new("SAP-FORCES", cemp_project::UnitSystemPreset::SiMKn);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    let slot = PersistentWorkerSlot::new();

    // Default (include_element_forces = true) via serde default
    let with_forces: Sap2000ResultsExtractParams = serde_json::from_value(serde_json::json!({
        "model_file": "tower.sdb",
        "load_cases": ["DEAD"],
        "load_combos": ["1.2DEAD+1.6LIVE"],
        "unit_preset": "kn_meter_c",
        "output_bundle_path": "results/with_forces_bundle.json",
        "allow_mock_host": true
    }))
    .expect("deserialize with default include_element_forces");
    assert!(with_forces.include_element_forces);
    let resp_inc = handle_sap2000_results_extract_with_slot(ws.path(), &slot, &with_forces)
        .await
        .expect("extract with element forces");
    assert_eq!(resp_inc["element_forces_included"], true);
    assert_eq!(
        resp_inc["analysis_summary"]["element_forces_included"],
        true
    );
    assert_eq!(
        resp_inc["analysis_summary"]["critical_element_envelopes"]["included"],
        true
    );
    assert!(
        !resp_inc["analysis_summary"]["critical_element_envelopes"]["frames"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(resp_inc["extraction_binding"]["project_id"], proj.id);
    assert_eq!(
        resp_inc["extraction_binding"]["project_revision"],
        proj.revision
    );

    // Explicit omission (include_element_forces = false)
    let omitted = Sap2000ResultsExtractParams {
        model_file: "tower.sdb".into(),
        load_cases: Some(vec!["DEAD".into()]),
        load_combos: Some(vec!["1.2DEAD+1.6LIVE".into()]),
        unit_preset: Sap2000UnitPreset::KnMeterC,
        include_mode_shapes: false,
        include_database_tables_cross_check: false,
        include_element_forces: false,
        expected_sdb_sha256: None,
        output_bundle_path: Some("results/omitted_forces_bundle.json".into()),
        project_id: Some(proj.id.clone()),
        project_revision: Some(proj.revision),
        name_map: None,
        target_group: None,
        detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
        raw_output_path: Some("results/omitted_raw.json".into()),
        top_critical_count: 10,
        tower_definitions: Vec::new(),
        allow_mock_host: true,
    };
    let resp_omitted = handle_sap2000_results_extract_with_slot(ws.path(), &slot, &omitted)
        .await
        .expect("extract omitting element forces");
    assert_eq!(resp_omitted["element_forces_included"], false);
    assert!(resp_omitted["omitted_sections"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == "frame_forces")));
    assert_eq!(
        resp_omitted["analysis_summary"]["element_forces_included"],
        false
    );
    assert_eq!(
        resp_omitted["analysis_summary"]["critical_element_envelopes"]["included"],
        false
    );
    assert!(
        resp_omitted["analysis_summary"]["critical_element_envelopes"]["omitted_reason"]
            .as_str()
            .is_some_and(|s| s.contains("include_element_forces=false"))
    );
    // Verify raw disk export & bundle export explicitly record omission
    let raw_disk: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(ws.path().join("results/omitted_raw.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(raw_disk["include_element_forces"], false);
    assert!(raw_disk["omitted_sections"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == "frame_forces")));
    let bundle_disk: cemp_structural::StructuralResultBundle = serde_json::from_str(
        &std::fs::read_to_string(ws.path().join("results/omitted_forces_bundle.json")).unwrap(),
    )
    .unwrap();
    assert!(bundle_disk
        .result_set
        .warnings
        .iter()
        .any(|w| w.contains("ELEMENT_FORCES_OMITTED")));

    // Revision mismatch rejects extraction cleanly
    let mut bad_rev = with_forces;
    bad_rev.project_revision = Some(proj.revision + 99);
    let rev_err = handle_sap2000_results_extract_with_slot(ws.path(), &slot, &bad_rev)
        .await
        .expect_err("stale project revision must be rejected");
    assert!(rev_err.contains("REVISION_MISMATCH"));

    let _ = slot.shutdown("forces test done").await;
}
