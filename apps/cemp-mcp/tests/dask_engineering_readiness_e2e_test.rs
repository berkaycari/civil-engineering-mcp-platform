use cemp_dask::{audit_dask_engineering_readiness, sha256_file_hex, DaskModel};
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workers::sap2000::locate_sap2000_worker_exe;
use cemp_mcp::workflows::sap2000::{
    build_sap2000_scratch_model_with_slot, handle_sap2000_analysis_preview_with_slot,
    handle_sap2000_analysis_provenance, handle_sap2000_analysis_run_with_slot,
    handle_sap2000_model_inspect_with_slot, handle_sap2000_results_extract_with_slot,
    verify_sap2000_model_readback_against_spec, Sap2000AnalysisPreviewParams,
    Sap2000AnalysisProvenanceParams, Sap2000AnalysisRunParams, Sap2000ModelInspectParams,
    Sap2000ResultsExtractParams,
};
use cemp_structural::{
    build_sap2000_model_build_spec, evaluate_engineering_readiness_gates,
    verify_dynamic_structural_engineering, AccelerationTimeHistory, AccelerogramSourceKind,
    DampingModel, ExcitationAxis, ExtendedStructuralModel, GateStatusKind, InputProvenanceStatus,
    LineType, LoadActionCategory, MassMatrixType, MaterialCategory, MaterialReference, MemberType,
    ModalEigenSolverMethod, OrthotropicAxisConvention, OrthotropicPropertyProvenance,
    ReadbackConsistencySummary, RotationalDofBehavior, Sap2000BuildGroupAssign, Sap2000RawArea,
    Sap2000RawFrame, Sap2000RawJoint, Sap2000RawMaterial, Sap2000RawModelSnapshot,
    Sap2000UnitPreset, SolverNumericalObservations, StageValidityStatus, StaticAnalysisType,
    StructuralCrossSection, StructuralDampingDefinition, StructuralDynamicResultBundle,
    StructuralLine, StructuralLoadCase, StructuralMaterial, StructuralMember,
    StructuralModalAnalysisSettings, StructuralModel, StructuralModelMetadata, StructuralNodalMass,
    StructuralNodalSupport, StructuralNode, StructuralOrthotropicMaterial,
    StructuralStaticAnalysisSettings, StructuralSurface, StructuralSurfaceClassification,
    StructuralSurfaceLocalAxes, StructuralSurfaceThickness, StructuralTimeHistoryAnalysisSettings,
    StructuralTimeHistoryCase, SurfaceNormalSense, SurfaceStiffnessType, TimeHistoryExcitation,
    TimeIntegrationScheme, TopologyAuditConfig, TranslationalDofBehavior,
    VerificationEvidenceContext,
};
use cemp_units::{
    AngleRad, AreaM2, DampingRatio, DensityKgM3, FiniteFactor, LengthMeter, MassKg,
    NonNegativeFactor, PoissonRatio, SecondMomentOfAreaM4, SpecificWeightNM3, StressPa,
    ThermalExpansionPerK, TimeS,
};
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

fn minimal_readback_fixture() -> (
    cemp_structural::Sap2000ModelBuildSpec,
    Sap2000RawModelSnapshot,
) {
    let mut base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "READBACK_TEST".to_string(),
            model_id: None,
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: None,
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
                x: LengthMeter::new(0.3),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.0),
                support_id: Some(1),
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: LengthMeter::new(0.3),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.5),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.5),
                support_id: None,
                comment: None,
            },
        ],
        lines: vec![StructuralLine {
            id: 1,
            line_type: LineType::Line,
            node_ids: vec![1, 4],
            comment: None,
        }],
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
        materials: vec![StructuralMaterial {
            id: 1,
            name: "BALSA_S6".to_string(),
            category: MaterialCategory::Timber,
            elastic_modulus: StressPa::new(3.2e9),
            shear_modulus: Some(StressPa::new(1.2307692e9)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeightNM3::new(1470.9975),
            density: Some(DensityKgM3::new(150.0)),
            thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(0.0)),
            yield_strength: None,
            ultimate_strength: None,
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "S6".to_string(),
            shape_type: "Rectangular".to_string(),
            material_id: 1,
            area: AreaM2::new(3.6e-5),
            depth_m: Some(LengthMeter::new(0.006)),
            breadth_m: Some(LengthMeter::new(0.006)),
            shear_area_y: None,
            shear_area_z: None,
            moment_of_inertia_y: SecondMomentOfAreaM4::new(1.08e-10),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(1.08e-10),
            torsion_constant: SecondMomentOfAreaM4::new(1.82e-10),
            comment: None,
        }],
        nodal_supports: vec![StructuralNodalSupport {
            id: 1,
            node_ids: vec![1, 2],
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            comment: None,
        }],
        ..Default::default()
    };
    base.load_cases = Vec::new();
    let mut ext = ExtendedStructuralModel::from_base(base);
    ext.orthotropic_materials
        .push(StructuralOrthotropicMaterial {
            id: 2,
            name: "BALSA_ORTHO".to_string(),
            category: MaterialCategory::Timber,
            e1: StressPa::new(3.2e9),
            e2: StressPa::new(1.6e8),
            e3: Some(StressPa::new(9.0e7)),
            g12: StressPa::new(1.8e8),
            g13: Some(StressPa::new(1.6e8)),
            g23: Some(StressPa::new(4.5e7)),
            nu12: FiniteFactor::try_new(0.30).unwrap(),
            nu13: Some(FiniteFactor::try_new(0.28).unwrap()),
            nu23: Some(FiniteFactor::try_new(0.24).unwrap()),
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
        name: "WALL_3MM".to_string(),
        thickness: LengthMeter::new(0.003),
        material: MaterialReference::Orthotropic(2),
        orthotropic_rotation_rad: AngleRad::new(0.0),
        provenance: Some(InputProvenanceStatus::Measured),
        comment: None,
    });
    ext.surfaces.push(StructuralSurface {
        id: 1,
        name: "W1".to_string(),
        surface_type: SurfaceStiffnessType::Standard,
        classification: StructuralSurfaceClassification::WallPanel,
        thickness_id: 1,
        boundary_node_ids: vec![1, 2, 3, 4],
        boundary_line_ids: Vec::new(),
        openings: Vec::new(),
        local_axes: StructuralSurfaceLocalAxes::default(),
        diaphragm_rigid_in_plane: false,
        planarity_tolerance_m: LengthMeter::new(1.0e-4),
        comment: None,
    });
    ext.nodal_masses.push(StructuralNodalMass {
        id: 1,
        name: "M4".to_string(),
        node_id: 4,
        mass_x: MassKg::new(0.5),
        mass_y: MassKg::new(0.5),
        mass_z: MassKg::new(0.5),
        inertia_xx_kg_m2: None,
        inertia_yy_kg_m2: None,
        inertia_zz_kg_m2: None,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });

    let spec = build_sap2000_model_build_spec(&ext, Vec::new()).unwrap();
    let snap = Sap2000RawModelSnapshot {
        database_eunits_code: 10,
        present_eunits_code: 10,
        coord_system: "GLOBAL".to_string(),
        joints: spec.joints.clone(),
        frames: spec.frames.clone(),
        areas: spec.areas.clone(),
        links: Vec::new(),
        materials: spec.materials.clone(),
        frame_sections: spec.frame_sections.clone(),
        area_sections: spec.area_sections.clone(),
        link_properties: Vec::new(),
        diaphragm_groups: Vec::new(),
        load_patterns: spec.load_patterns.clone(),
        load_cases: Vec::new(),
        load_combos: Vec::new(),
        mass_sources: spec.mass_sources.clone(),
        th_functions: Vec::new(),
        th_case_details: Vec::new(),
        rs_case_details: Vec::new(),
        database_tables_cross_check: None,
        unsupported_notices: Vec::new(),
    };
    (spec, snap)
}

#[test]
fn readback_accepts_exact_orthotropic_and_mass_match_and_rejects_mismatches() {
    let (spec, snap) = minimal_readback_fixture();
    verify_sap2000_model_readback_against_spec(&snap, &spec, 1.0e-6).expect("exact match passes");

    // 1. Restraint mismatch
    let mut bad_restraint = snap.clone();
    bad_restraint.joints[0].restraint = [false; 6];
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_restraint, &spec, 1.0e-6)
            .unwrap_err()
            .contains("restraint mismatch")
    );

    // 2. Nodal mass mismatch
    let mut bad_mass = snap.clone();
    bad_mass.joints[3].mass[0] = 0.0;
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_mass, &spec, 1.0e-6)
            .unwrap_err()
            .contains("mass")
    );

    let mut bad_release = snap.clone();
    bad_release.frames[0].release_i[4] = true;
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_release, &spec, 1.0e-6)
            .unwrap_err()
            .contains("end releases")
    );

    let mut bad_axis = snap.clone();
    bad_axis.areas[0].local_axis_angle_deg += 90.0;
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_axis, &spec, 1.0e-6)
            .unwrap_err()
            .contains("local axis mismatch")
    );

    // 3. Frame connectivity mismatch
    let mut bad_frame = snap.clone();
    bad_frame.frames[0] = Sap2000RawFrame {
        point2: "3".to_string(),
        ..bad_frame.frames[0].clone()
    };
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_frame, &spec, 1.0e-6)
            .unwrap_err()
            .contains("connectivity mismatch")
    );

    // 4. Area connectivity mismatch
    let mut bad_area = snap.clone();
    bad_area.areas[0] = Sap2000RawArea {
        point_names: vec!["1".into(), "2".into(), "4".into(), "4".into()],
        ..bad_area.areas[0].clone()
    };
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_area, &spec, 1.0e-6)
            .unwrap_err()
            .contains("connectivity mismatch")
    );

    // 5. Silent orthotropic substitution detected (E3 overwritten by E2!)
    let mut bad_ortho = snap.clone();
    bad_ortho.materials[1] = Sap2000RawMaterial {
        e_ortho: Some([3.2e9, 1.6e8, 1.6e8]), // E3 silently set to E2 instead of 9.0e7
        ..bad_ortho.materials[1].clone()
    };
    assert!(
        verify_sap2000_model_readback_against_spec(&bad_ortho, &spec, 1.0e-6)
            .unwrap_err()
            .contains("orthotropic E[3] mismatch")
    );

    // 6. Extra built-in SAP2000 material does NOT break match; missing spec joint DOES
    let mut with_builtin_mat = snap.clone();
    with_builtin_mat.materials.push(Sap2000RawMaterial {
        name: "4000Psi".to_string(),
        mat_type: "Concrete".to_string(),
        sym_type: 0,
        unit_weight: 23_563.0,
        mass_density: 2_402.8,
        e: Some(2.48e10),
        nu: Some(0.2),
        alpha: Some(9.9e-6),
        g: None,
        e_ortho: None,
        nu_ortho: None,
        alpha_ortho: None,
        g_ortho: None,
        is_referenced: None,
        assigned_element_count: None,
    });
    verify_sap2000_model_readback_against_spec(&with_builtin_mat, &spec, 1.0e-6)
        .expect("extra built-in catalog material tolerated cleanly");

    let mut missing_joint = snap;
    missing_joint.joints[0] = Sap2000RawJoint {
        name: "999".to_string(),
        ..missing_joint.joints[0].clone()
    };
    assert!(
        verify_sap2000_model_readback_against_spec(&missing_joint, &spec, 1.0e-6)
            .unwrap_err()
            .contains("missing readback joint")
    );
}

fn build_connected_ortho_scratch_tower() -> (ExtendedStructuralModel, Vec<String>) {
    let coords = [(0.0_f64, 0.0_f64), (0.30, 0.0), (0.30, 0.30), (0.0, 0.30)];
    let mut nodes = Vec::new();
    for story in 0..=3u32 {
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
    for story in 0..3u32 {
        for corner in 0..4u32 {
            let a = story * 4 + corner + 1;
            let b = (story + 1) * 4 + corner + 1;
            lines.push(StructuralLine {
                id: next_id,
                line_type: LineType::Line,
                node_ids: vec![a, b],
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
    for story in 1..=3u32 {
        for corner in 0..4u32 {
            let a = story * 4 + corner + 1;
            let b = story * 4 + ((corner + 1) % 4) + 1;
            lines.push(StructuralLine {
                id: next_id,
                line_type: LineType::Line,
                node_ids: vec![a, b],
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
            model_name: "CONNECTED_ORTHO_SCRATCH_TOWER".to_string(),
            model_id: Some("22222222-3333-4444-5555-666666666666".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("Stage4ScratchTest".to_string()),
            comment: None,
        },
        nodes,
        lines,
        members,
        materials: vec![StructuralMaterial {
            id: 1,
            name: "BALSA_S6_ISO".to_string(),
            category: MaterialCategory::Timber,
            elastic_modulus: StressPa::new(3.2e9),
            shear_modulus: Some(StressPa::new(1.2307692e9)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeightNM3::new(1470.9975),
            density: Some(DensityKgM3::new(150.0)),
            thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(0.0)),
            yield_strength: None,
            ultimate_strength: None,
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "S6".to_string(),
            shape_type: "Rectangular".to_string(),
            material_id: 1,
            area: AreaM2::new(3.6e-5),
            depth_m: Some(LengthMeter::new(0.006)),
            breadth_m: Some(LengthMeter::new(0.006)),
            shear_area_y: Some(AreaM2::new(3.0e-5)),
            shear_area_z: Some(AreaM2::new(3.0e-5)),
            moment_of_inertia_y: SecondMomentOfAreaM4::new(1.08e-10),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(1.08e-10),
            torsion_constant: SecondMomentOfAreaM4::new(1.823e-10),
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
                FiniteFactor::try_new(0.0).unwrap(),
                FiniteFactor::try_new(0.0).unwrap(),
                FiniteFactor::try_new(-1.0).unwrap(),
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
            name: "BALSA_ORTHO_9C".to_string(),
            category: MaterialCategory::Timber,
            e1: StressPa::new(3.2e9),
            e2: StressPa::new(1.6e8),
            e3: Some(StressPa::new(9.0e7)),
            g12: StressPa::new(1.8e8),
            g13: Some(StressPa::new(1.6e8)),
            g23: Some(StressPa::new(4.5e7)),
            nu12: FiniteFactor::try_new(0.30).unwrap(),
            nu13: Some(FiniteFactor::try_new(0.28).unwrap()),
            nu23: Some(FiniteFactor::try_new(0.24).unwrap()),
            unit_weight: SpecificWeightNM3::new(1470.9975),
            density: Some(DensityKgM3::new(150.0)),
            fiber_axis_convention: OrthotropicAxisConvention::LocalX,
            parallel_strength: None,
            perpendicular_strength: None,
            shear_strength: None,
            provenance: Some(InputProvenanceStatus::Assumed),
            property_provenance: Some(OrthotropicPropertyProvenance::uniform(
                InputProvenanceStatus::Assumed,
            )),
            comment: None,
        });
    ext.surface_thicknesses.push(StructuralSurfaceThickness {
        id: 1,
        name: "WALL_3MM".to_string(),
        thickness: LengthMeter::new(0.003),
        material: MaterialReference::Orthotropic(1),
        orthotropic_rotation_rad: AngleRad::new(0.0),
        provenance: Some(InputProvenanceStatus::Assumed),
        comment: None,
    });
    // Vertical shear wall along Global X-Z with vertical explicit_x_axis = [0, 0, 1]
    ext.surfaces.push(StructuralSurface {
        id: 1,
        name: "WALL_XZ_1".to_string(),
        surface_type: SurfaceStiffnessType::Standard,
        classification: StructuralSurfaceClassification::WallPanel,
        thickness_id: 1,
        boundary_node_ids: vec![1, 2, 6, 5],
        boundary_line_ids: Vec::new(),
        openings: Vec::new(),
        local_axes: StructuralSurfaceLocalAxes {
            explicit_x_axis: Some([0.0, 0.0, 1.0]),
            local_rotation_rad: AngleRad::new(0.0),
            normal_sense: SurfaceNormalSense::AutoRightHandRule,
        },
        diaphragm_rigid_in_plane: false,
        planarity_tolerance_m: LengthMeter::new(1.0e-4),
        comment: None,
    });
    for nid in 5..=16u32 {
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
            provenance: InputProvenanceStatus::Assumed,
            comment: None,
        });
    }
    ext.damping_definitions.push(StructuralDampingDefinition {
        id: 1,
        name: "DAMP_2PCT".to_string(),
        model: DampingModel::ConstantModalDamping {
            damping_ratio: DampingRatio::try_new(0.02).unwrap(),
        },
        provenance: InputProvenanceStatus::Assumed,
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
    let syn_g: Vec<f64> = (0..n_pts)
        .map(|i| 0.25 * (2.0 * std::f64::consts::PI * 3.5 * (i as f64) * dt_s).sin())
        .collect();
    let mut acc = AccelerationTimeHistory::from_uniform_g0(
        1,
        "SYN_STAGE4_X",
        TimeS::new(dt_s),
        &syn_g,
        InputProvenanceStatus::Assumed,
        Some("Synthetic sine pulse for Stage 4 SAP2000 software verification".to_string()),
    )
    .unwrap();
    acc.source_kind = AccelerogramSourceKind::SyntheticTest;
    ext.accelerograms.push(acc);

    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 1,
            name: "TH_MOD_SET".to_string(),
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
    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 2,
            name: "TH_DIR_SET".to_string(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: TimeS::new(dt_s),
            duration: TimeS::new(duration_s),
            output_interval_steps: 1,
            damping_id: 1,
            modal_analysis_setting_id: None,
            comment: None,
        });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 1,
        name: "TH-MOD-X".to_string(),
        analysis_setting_id: 1,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            arrival_time_offset: TimeS::new(0.0),
        }],
        initial_load_case_id: None,
        load_to_mass_conversion_ids: Vec::new(),
        comment: None,
    });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 2,
        name: "TH-DIR-X".to_string(),
        analysis_setting_id: 2,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            arrival_time_offset: TimeS::new(0.0),
        }],
        initial_load_case_id: None,
        load_to_mass_conversion_ids: Vec::new(),
        comment: None,
    });
    ext.validate().expect("connected ortho scratch tower valid");
    (
        ext,
        vec!["13".into(), "14".into(), "15".into(), "16".into()],
    )
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn live_sap2000_connected_orthotropic_balsa_scratch_closed_loop() {
    configure_test_signing_key();
    if locate_sap2000_worker_exe().is_none() {
        return;
    }

    let slot = PersistentWorkerSlot::new();
    let (ext, roof_joints) = build_connected_ortho_scratch_tower();
    let ws = tempfile::tempdir().expect("tempdir stage4 connected");
    let proj = cemp_project::Project::new(
        "DASK-STAGE4-CONNECTED",
        cemp_project::UnitSystemPreset::SiMKn,
    );
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
        .save_atomically(&ws.path().join("manifest.json"))
        .unwrap();

    let spec = build_sap2000_model_build_spec(
        &ext,
        vec![Sap2000BuildGroupAssign {
            group_name: "ROOF_MON".to_string(),
            joint_names: roof_joints,
        }],
    )
    .expect("build spec");
    assert_eq!(spec.areas[0].local_axis_angle_deg.abs(), 90.0);

    let sdb_rel = "connected_ortho_scratch.sdb";
    let built =
        build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
            .await
            .expect("live SAP2000 build");
    assert_eq!(built["is_mock_data"], false);

    // Closed-loop full readback verification of 9 orthotropic constants + masses + connectivity
    let inspected = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: sdb_rel.to_string(),
            unit_preset: Sap2000UnitPreset::NMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live readback inspect");
    let snapshot: Sap2000RawModelSnapshot =
        serde_json::from_value(inspected["model_snapshot"].clone()).expect("raw snapshot");
    let (readback_hash, max_coord_err_m) =
        verify_sap2000_model_readback_against_spec(&snapshot, &spec, 1.0e-5)
            .expect("live full readback must verify all 9 ortho constants + masses + frames");
    let read_ortho = snapshot
        .materials
        .iter()
        .find(|m| m.name == "BALSA_ORTHO_9C")
        .expect("BALSA_ORTHO_9C read back");
    println!(
        "STAGE4 READBACK OK: readback_hash={readback_hash}, max_coord_err_m={max_coord_err_m:.3e}, e_ortho={:?}, g_ortho={:?}, nu_ortho={:?}, mass_sources={:?}",
        read_ortho.e_ortho, read_ortho.g_ortho, read_ortho.nu_ortho, snapshot.mass_sources
    );

    let cases = vec![
        "MODAL".to_string(),
        "TH-MOD-X".to_string(),
        "TH-DIR-X".to_string(),
    ];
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
    .expect("preview");
    let run = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(cases.clone()),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: preview["approval_token"].as_str().unwrap().to_string(),
            timeout_ms: Some(180_000),
            allow_mock_host: false,
            simulate_timeout: false,
        },
    )
    .await
    .expect("run");
    let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

    let bundle_rel = "results/stage4_connected.json";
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
            output_bundle_path: Some(bundle_rel.to_string()),
            project_id: Some(proj.id.clone()),
            project_revision: Some(proj.revision),
            name_map: None,
            target_group: Some("ROOF_MON".to_string()),
            detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
            raw_output_path: None,
            top_critical_count: 10,
            tower_definitions: Vec::new(),
            allow_mock_host: false,
        },
    )
    .await
    .expect("extract");

    let dyn_bundle: StructuralDynamicResultBundle =
        serde_json::from_value(extract["dynamic_result_bundle"].clone()).expect("dyn bundle");
    let f1_hz = dyn_bundle.result_set.modal_results[0].modes[0]
        .frequency
        .value();
    assert!(f1_hz > 0.0, "connected tower f1 must be > 0, got {f1_hz}");
    assert_eq!(dyn_bundle.result_set.time_history_results.len(), 2);

    let mod_peak_u = dyn_bundle.result_set.time_history_results[0]
        .nodal_peaks
        .iter()
        .map(|p| p.max_abs_displacement_x.value())
        .fold(0.0_f64, f64::max);
    let mod_peak_a = dyn_bundle.result_set.time_history_results[0]
        .nodal_peaks
        .iter()
        .filter_map(|p| p.max_abs_acceleration_x.map(|a| a.value()))
        .fold(0.0_f64, f64::max);
    let dir_peak_u = dyn_bundle.result_set.time_history_results[1]
        .nodal_peaks
        .iter()
        .map(|p| p.max_abs_displacement_x.value())
        .fold(0.0_f64, f64::max);
    let dir_peak_a = dyn_bundle.result_set.time_history_results[1]
        .nodal_peaks
        .iter()
        .filter_map(|p| p.max_abs_acceleration_x.map(|a| a.value()))
        .fold(0.0_f64, f64::max);
    assert!(mod_peak_u > 0.0 && mod_peak_a > 0.0);
    assert!(dir_peak_u > 0.0 && dir_peak_a > 0.0);

    let prov = handle_sap2000_analysis_provenance(
        ws.path(),
        &Sap2000AnalysisProvenanceParams {
            model_file: sdb_rel.to_string(),
            analysis_id: "STAGE4-CONNECTED-ORTHO".to_string(),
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
    .expect("seal provenance");
    assert_eq!(prov["status"], "PROVENANCE_SEALED");

    let summary = evaluate_engineering_readiness_gates(
        &ext,
        &TopologyAuditConfig::default(),
        &VerificationEvidenceContext::default(),
        &[],
        Some(ExcitationAxis::GlobalX),
        true,
        &ReadbackConsistencySummary {
            readback_executed: true,
            readback_passed: true,
            mismatches: Vec::new(),
        },
        &SolverNumericalObservations {
            solver_executed: true,
            solver_succeeded: true,
            first_modal_frequency_hz: Some(f1_hz),
            provenance_sealed: Some(true),
            numerical_anomalies: Vec::new(),
        },
        None,
    );
    assert_eq!(
        summary.verification_separation.software_execution,
        StageValidityStatus::Verified
    );
    assert_eq!(
        summary.verification_separation.model_consistency,
        StageValidityStatus::Verified
    );
    assert_eq!(
        summary.verification_separation.numerical_verification,
        StageValidityStatus::Verified
    );
    assert_eq!(
        summary
            .gates
            .iter()
            .find(|g| g.gate_id == "Gate D")
            .unwrap()
            .status,
        GateStatusKind::Pass
    );
    assert_eq!(
        summary
            .gates
            .iter()
            .find(|g| g.gate_id == "Gate C")
            .unwrap()
            .status,
        GateStatusKind::Blocked
    );
    assert!(!summary.overall_engineering_checked);

    println!(
        "STAGE4 CONNECTED BALSA LIVE SUMMARY: f1={f1_hz:.4} Hz, ModHist_ux={mod_peak_u:.6} m, ModHist_ax={mod_peak_a:.4} m/s2, DirHist_ux={dir_peak_u:.6} m, DirHist_ax={dir_peak_a:.4} m/s2, GateD=Pass, GateC=Blocked, GateE=Blocked"
    );
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 + Desktop read-only DASK R05 files"]
async fn live_sap2000_orgu_avlu_r05_isolated_readback_and_modal_diagnostic() {
    configure_test_signing_key();
    let r05_ext_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json",
    );
    let r05_src_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R05\Orgu_Avlu_R05_Model.json",
    );
    if locate_sap2000_worker_exe().is_none() || !r05_ext_path.exists() || !r05_src_path.exists() {
        return;
    }

    let ext_sha_before = sha256_file_hex(r05_ext_path).unwrap();
    let src_sha_before = sha256_file_hex(r05_src_path).unwrap();
    let ext: ExtendedStructuralModel =
        serde_json::from_slice(&std::fs::read(r05_ext_path).unwrap()).unwrap();
    let dask_src: DaskModel =
        serde_json::from_slice(&std::fs::read(r05_src_path).unwrap()).unwrap();

    let slot = PersistentWorkerSlot::new();
    let ws = tempfile::tempdir().expect("tempdir stage4 r05");
    let proj = cemp_project::Project::new("DASK-STAGE4-R05", cemp_project::UnitSystemPreset::SiMKn);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
        .save_atomically(&ws.path().join("manifest.json"))
        .unwrap();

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
    let spec = build_sap2000_model_build_spec(
        &ext,
        vec![Sap2000BuildGroupAssign {
            group_name: "DASK_ROOF_MON".to_string(),
            joint_names: roof_joints,
        }],
    )
    .expect("R05 spec builds without missing ortho 3D constants");

    let sdb_rel = "r05_isolated_scratch.sdb";
    build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
        .await
        .expect("isolated R05 build");

    let inspected = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: sdb_rel.to_string(),
            unit_preset: Sap2000UnitPreset::NMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: false,
        },
    )
    .await
    .expect("R05 live readback");
    let snapshot: Sap2000RawModelSnapshot =
        serde_json::from_value(inspected["model_snapshot"].clone()).expect("R05 raw snapshot");
    let rb = verify_sap2000_model_readback_against_spec(&snapshot, &spec, 1.0e-5);
    let readback_summary = match &rb {
        Ok((_h, _e)) => ReadbackConsistencySummary {
            readback_executed: true,
            readback_passed: true,
            mismatches: Vec::new(),
        },
        Err(msg) => ReadbackConsistencySummary {
            readback_executed: true,
            readback_passed: false,
            mismatches: vec![msg.clone()],
        },
    };
    println!(
        "STAGE4 R05 READBACK: spec_joints={}, readback_joints={}, readback_frames={}, readback_areas={}, result={:?}",
        spec.joints.len(),
        snapshot.joints.len(),
        snapshot.frames.len(),
        snapshot.areas.len(),
        rb
    );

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
    .expect("R05 modal preview");
    let run = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: sdb_rel.to_string(),
            load_cases: Some(modal_only.clone()),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: preview["approval_token"].as_str().unwrap().to_string(),
            timeout_ms: Some(180_000),
            allow_mock_host: false,
            simulate_timeout: false,
        },
    )
    .await
    .expect("R05 modal run");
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
            target_group: Some("DASK_ROOF_MON".to_string()),
            detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
            raw_output_path: None,
            top_critical_count: 10,
            tower_definitions: Vec::new(),
            allow_mock_host: false,
        },
    )
    .await;

    let (dyn_bundle_opt, f1_hz, modes_len, mechanism_err) = match extract_res {
        Ok(extract) => {
            let dyn_bundle: StructuralDynamicResultBundle =
                serde_json::from_value(extract["dynamic_result_bundle"].clone())
                    .expect("R05 dyn bundle");
            let modes_len = dyn_bundle.result_set.modal_results[0].modes.len();
            let f1 = dyn_bundle.result_set.modal_results[0].modes[0]
                .frequency
                .value();
            (Some(dyn_bundle), f1, modes_len, None)
        }
        Err(err) if err.contains("frequency must be strictly positive, got ") => {
            let parsed_f1 = err
                .rsplit("got ")
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(-1.0);
            (None, parsed_f1, 0, Some(err))
        }
        Err(other) => panic!("Unexpected R05 extract error: {other}"),
    };
    assert!(
        f1_hz <= 0.05,
        "Unconstrained R05 must exhibit mechanism/near-zero modal frequency, got f1={f1_hz}"
    );

    let ctx = VerificationEvidenceContext::default();
    let cemp_rep = verify_dynamic_structural_engineering(&ext, None, dyn_bundle_opt.as_ref(), &ctx);
    let mut numerical_anomalies = vec![format!(
        "Unconstrained mechanism first modal frequency f1={f1_hz:.9} Hz"
    )];
    if let Some(merr) = mechanism_err {
        numerical_anomalies.push(format!(
            "Extractor rejected negative eigenvalue fail-closed: {merr}"
        ));
    }
    let report = audit_dask_engineering_readiness(
        Some(&dask_src),
        &ext,
        &TopologyAuditConfig::default(),
        &ctx,
        &[],
        None,
        false,
        &readback_summary,
        &SolverNumericalObservations {
            solver_executed: true,
            solver_succeeded: true,
            first_modal_frequency_hz: Some(f1_hz),
            provenance_sealed: Some(true),
            numerical_anomalies,
        },
        Some(&cemp_rep),
    );
    assert!(!report.structural_readiness.overall_engineering_checked);
    assert_eq!(
        report
            .structural_readiness
            .gates
            .iter()
            .find(|g| g.gate_id == "Gate D")
            .unwrap()
            .status,
        GateStatusKind::Fail
    );

    println!(
        "STAGE4 R05 LIVE DIAGNOSTIC: modes={modes_len}, f1={f1_hz:.9} Hz, readback_mismatches={:?}, Gates={:?}",
        readback_summary.mismatches,
        report
            .structural_readiness
            .gates
            .iter()
            .map(|g| format!("{}:{:?}", g.gate_id, g.status))
            .collect::<Vec<_>>()
    );

    assert_eq!(sha256_file_hex(r05_ext_path).unwrap(), ext_sha_before);
    assert_eq!(sha256_file_hex(r05_src_path).unwrap(), src_sha_before);
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation and license on Windows"]
async fn live_sap2000_rigid_offset_and_lumped_mass_scratch() {
    configure_test_signing_key();
    assert!(
        locate_sap2000_worker_exe().is_some(),
        "SAP2000 worker is required"
    );
    let slot = PersistentWorkerSlot::new();
    let (mut spec, _) = minimal_readback_fixture();
    let points = &spec.frames[0];
    spec.rigid_body_joint_groups = vec![vec![points.point1.clone(), points.point2.clone()]];
    spec.suppress_automatic_element_mass = true;

    let workspace = tempfile::tempdir().expect("SAP2000 scratch workspace");
    let project = cemp_project::Project::new(
        "DASK-RIGID-MASS-SCRATCH",
        cemp_project::UnitSystemPreset::SiMKn,
    );
    project
        .save_to_file(&workspace.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(project.id.clone(), project.revision)
        .save_atomically(&workspace.path().join("manifest.json"))
        .unwrap();

    let output = build_sap2000_scratch_model_with_slot(
        workspace.path(),
        &slot,
        "rigid_mass.sdb",
        &spec,
        true,
        false,
    )
    .await
    .expect("live rigid constraint and mass modifier readback");
    assert_eq!(output["is_mock_data"], false);
}

#[test]
fn readback_rejects_10mm_inflated_general_section_and_accepts_6x6mm_rectangle() {
    let (spec, snap) = minimal_readback_fixture();
    verify_sap2000_model_readback_against_spec(&snap, &spec, 1.0e-6).expect("6x6mm rect match");

    let mut inflated_snap = snap.clone();
    inflated_snap.frame_sections[0].prop_type = "General".to_string();
    inflated_snap.frame_sections[0].depth_m = None;
    inflated_snap.frame_sections[0].breadth_m = None;
    let err =
        verify_sap2000_model_readback_against_spec(&inflated_snap, &spec, 1.0e-6).unwrap_err();
    assert!(err.contains("prop_type mismatch"));

    let mut wrong_dim_snap = snap.clone();
    wrong_dim_snap.frame_sections[0].depth_m = Some(0.01);
    let dim_err =
        verify_sap2000_model_readback_against_spec(&wrong_dim_snap, &spec, 1.0e-6).unwrap_err();
    assert!(dim_err.contains("depth_m (T3) mismatch"));
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn live_sap2000_verifies_6x6mm_rectangle_readback() {
    if locate_sap2000_worker_exe().is_none() {
        return;
    }
    let (spec, _) = minimal_readback_fixture();
    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir rect6");
    let slot = PersistentWorkerSlot::new();
    let health = cemp_mcp::workflows::sap2000::handle_sap2000_health_with_slot(
        ws.path(),
        &slot,
        &cemp_mcp::workflows::sap2000::Sap2000HealthParams {
            include_com_probe: true,
            attach_to_running: false,
            process_id: None,
            verify_oapi_version: true,
            allow_mock_host: false,
        },
    )
    .await;
    let Ok(hval) = health else {
        return;
    };
    if hval.get("sap2000_installed").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }

    let proj = cemp_project::Project::new("RECT-6X6-TEST", cemp_project::UnitSystemPreset::SiMKn);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
        .save_atomically(&ws.path().join("manifest.json"))
        .unwrap();

    let sdb_rel = "rect_6x6_verify.sdb";
    let built =
        build_sap2000_scratch_model_with_slot(ws.path(), &slot, sdb_rel, &spec, true, false)
            .await
            .expect("live SAP2000 build with 6x6mm rectangle");
    assert_eq!(built["is_mock_data"], false);

    let inspected = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: sdb_rel.to_string(),
            unit_preset: Sap2000UnitPreset::NMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live inspect rect_6x6");
    let live_snap: Sap2000RawModelSnapshot =
        serde_json::from_value(inspected["model_snapshot"].clone()).expect("live snapshot");
    let s6 = live_snap
        .frame_sections
        .iter()
        .find(|s| s.name == "S6")
        .expect("S6 readback present");
    assert_eq!(s6.prop_type, "Rectangular");
    assert!((s6.depth_m.expect("T3 depth_m") - 0.006).abs() < 1.0e-9);
    assert!((s6.breadth_m.expect("T2 breadth_m") - 0.006).abs() < 1.0e-9);
    verify_sap2000_model_readback_against_spec(&live_snap, &spec, 1.0e-5)
        .expect("live 6x6mm rectangular section readback matches spec");
}
