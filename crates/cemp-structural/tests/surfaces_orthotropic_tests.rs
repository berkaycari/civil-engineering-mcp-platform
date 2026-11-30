use cemp_adapter_api::VerificationLevel;
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultSource, StructuralSupportReaction,
};
use cemp_structural::*;
use cemp_units::{
    Angle, Area, Density, FiniteFactor, Force, Length, Meter, Moment, NewtonMeterPerRadian,
    PoissonRatio, RotationalStiffness, SecondMomentOfArea, SpecificWeight, Stress,
    ThermalExpansion, TranslationalStiffness,
};

fn base_portal_frame_1d() -> StructuralModel {
    // Same unit weights and masses:
    // 2 columns x 4 m + 1 beam x 4 m = 12 m * 0.00781 m^2 * 78500 N/m^3 = 7357.02 N
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "HYBRID_TIMBER_STEEL_M672".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            software_source: Some("Synthetic M6.7.2 Fixture".to_string()),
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
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: None,
            },
        ],
        lines: vec![
            StructuralLine {
                id: 1,
                node_ids: vec![1, 2],
                line_type: LineType::Polyline,
                comment: None,
            },
            StructuralLine {
                id: 2,
                node_ids: vec![2, 3],
                line_type: LineType::Polyline,
                comment: None,
            },
            StructuralLine {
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
            elastic_modulus: Stress::pascals(2.1e11),
            shear_modulus: Some(Stress::pascals(8.076923e10)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(8_004.767)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
            yield_strength: Some(Stress::pascals(2.35e8)),
            ultimate_strength: Some(Stress::pascals(3.6e8)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            shape_type: "I-Section".to_string(),
            material_id: 1,
            area: Area::square_meters(0.00781),
            depth_m: None,
            breadth_m: None,
            shear_area_y: Some(Area::square_meters(0.0030)),
            shear_area_z: Some(Area::square_meters(0.0025)),
            moment_of_inertia_y: SecondMomentOfArea::meters4(5.696e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(2.003e-5),
            torsion_constant: SecondMomentOfArea::meters4(5.93e-7),
            comment: None,
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                section_id: 1,
                member_type: MemberType::Column,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                section_id: 1,
                member_type: MemberType::Beam,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                section_id: 1,
                member_type: MemberType::Column,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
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
        member_hinges: Vec::new(),
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "Self-Weight".to_string(),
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
                name: "Lateral Wind".to_string(),
                action_category: LoadActionCategory::Wind,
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
            name: "ULS".to_string(),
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
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Geometrically Linear".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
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
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    }
}

fn valid_balsa_orthotropic(provenance: InputProvenanceStatus) -> StructuralOrthotropicMaterial {
    StructuralOrthotropicMaterial {
        id: 101,
        name: "Balsa-LowDensity-GrainX".to_string(),
        category: MaterialCategory::Timber,
        e1: Stress::pascals(3.0e9),
        e2: Stress::pascals(1.2e8),
        e3: Some(Stress::pascals(5.0e7)),
        g12: Stress::pascals(1.5e8),
        g13: Some(Stress::pascals(1.1e8)),
        g23: Some(Stress::pascals(3.5e7)),
        nu12: FiniteFactor::try_new(0.25).unwrap(),
        nu13: Some(FiniteFactor::try_new(0.30).unwrap()),
        nu23: Some(FiniteFactor::try_new(0.20).unwrap()),
        unit_weight: SpecificWeight::newton_per_cubic_meter(1_569.064),
        density: Some(Density::kilogram_per_cubic_meter(160.0)),
        fiber_axis_convention: OrthotropicAxisConvention::LocalX,
        parallel_strength: Some(Stress::pascals(18.0e6)),
        perpendicular_strength: Some(Stress::pascals(1.2e6)),
        shear_strength: Some(Stress::pascals(2.5e6)),
        provenance: Some(provenance),
        property_provenance: Some(cemp_structural::OrthotropicPropertyProvenance::uniform(
            provenance,
        )),
        comment: None,
    }
}

fn portal_results_for_1d_model() -> StructuralResultBundle {
    let lc1_r1_z = -3_678.51;
    let lc1_r4_z = -3_678.51;
    let lc2_r1_x = 5_000.0;
    let lc2_r4_x = 5_000.0;
    let lc2_r1_z = 10_000.0;
    let lc2_r4_z = -10_000.0;

    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: "HYBRID_TIMBER_STEEL_M672".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            extraction_timestamp_utc: Some("2026-11-14T09:00:00Z".to_string()),
        },
        unit_metadata: std::collections::BTreeMap::new(),
        loading_catalog: vec![
            StructuralLoadingMetadata {
                loading: "LC1".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(1),
                loading_name: Some("Self-Weight".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "LC2".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(2),
                loading_name: Some("Lateral Wind".to_string()),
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
                u_x: Length::meters(0.0),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0002),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "LC2".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0020),
                u_y: Length::meters(0.0),
                u_z: Length::meters(0.0001),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0005),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(1.5 * 0.0020),
                u_y: Length::meters(0.0),
                u_z: Length::meters(1.35 * -0.0002 + 1.5 * 0.0001),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(1.5 * 0.0005),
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
                r_x: Force::newtons(1.5 * lc2_r1_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * lc1_r1_z + 1.5 * lc2_r1_z),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(1.5 * lc2_r4_x),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * lc1_r4_z + 1.5 * lc2_r4_z),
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
                n: Force::newtons(-10_000.0),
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
                n: Force::newtons(1.35 * -3_678.51 + 1.5 * -10_000.0),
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
    StructuralResultBundle::build_si(set, Some("proj-m672".to_string()), Some(1))
        .expect("result bundle builds")
}

fn attach_valid_wall_panel_and_opening(ext: &mut ExtendedStructuralModel) {
    // Nodes 5..8 form a coplanar rectangular opening inside wall panel (1-4-3-2) in XZ plane
    ext.base.nodes.extend([
        StructuralNode {
            id: 5,
            x: Length::meters(1.0),
            y: Length::meters(0.0),
            z: Length::meters(1.0),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 6,
            x: Length::meters(3.0),
            y: Length::meters(0.0),
            z: Length::meters(1.0),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 7,
            x: Length::meters(3.0),
            y: Length::meters(0.0),
            z: Length::meters(3.0),
            support_id: None,
            comment: None,
        },
        StructuralNode {
            id: 8,
            x: Length::meters(1.0),
            y: Length::meters(0.0),
            z: Length::meters(3.0),
            support_id: None,
            comment: None,
        },
    ]);
    ext.orthotropic_materials
        .push(valid_balsa_orthotropic(InputProvenanceStatus::Measured));
    ext.surface_thicknesses.push(StructuralSurfaceThickness {
        id: 1,
        name: "Balsa-3mm".to_string(),
        thickness: Length::millimeters(3.0).to::<Meter>(),
        material: MaterialReference::Orthotropic(101),
        orthotropic_rotation_rad: Angle::radians(0.0),
        provenance: Some(InputProvenanceStatus::Measured),
        comment: None,
    });
    ext.surfaces.push(StructuralSurface {
        id: 1,
        name: "ShearWall-XZ".to_string(),
        surface_type: SurfaceStiffnessType::Standard,
        classification: StructuralSurfaceClassification::WallPanel,
        thickness_id: 1,
        boundary_node_ids: vec![1, 4, 3, 2],
        boundary_line_ids: vec![1, 2, 3],
        openings: vec![StructuralSurfaceOpening {
            id: 1,
            name: Some("Window-Opening".to_string()),
            boundary_node_ids: vec![5, 6, 7, 8],
            comment: None,
        }],
        local_axes: StructuralSurfaceLocalAxes::default(),
        diaphragm_rigid_in_plane: false,
        planarity_tolerance_m: Length::millimeters(0.1).to::<Meter>(),
        comment: None,
    });
}

fn context_for_extended(
    model: &ExtendedStructuralModel,
    bundle: &StructuralResultBundle,
) -> VerificationEvidenceContext {
    let model_hash = model.canonical_sha256().expect("extended hash");
    let bundle_hash = bundle.canonical_sha256().expect("bundle hash");
    VerificationEvidenceContext {
        project_id: Some("proj-m672".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_hash.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "run-m672-001".to_string(),
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: model_hash,
            result_bundle_sha256: Some(bundle_hash),
            result_archive_path: Some("results/hybrid_co1.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T09:05:00Z".to_string()),
        }),
        ..Default::default()
    }
}

#[test]
fn test_empty_extended_model_matches_base_serialization_and_hash() {
    let base = base_portal_frame_1d();
    let extended = ExtendedStructuralModel::from_base(base.clone());

    let base_json = serde_json::to_string(&base).expect("base json");
    let ext_json = serde_json::to_string(&extended).expect("ext json");
    assert_eq!(base_json, ext_json);

    assert_eq!(
        base.canonical_sha256().expect("base sha"),
        extended.canonical_sha256().expect("ext sha")
    );
    extended.validate().expect("validates cleanly");
}

#[test]
fn test_orthotropic_material_thermodynamic_and_axis_validation() {
    let valid = valid_balsa_orthotropic(InputProvenanceStatus::Measured);
    valid.validate().expect("valid 3D balsa orthotropic");

    let mut invalid_nu = valid.clone();
    invalid_nu.nu12 = FiniteFactor::try_new(5.5).unwrap();
    // E2/E1 * nu12^2 = 0.04 * 30.25 = 1.21 >= 1 => unstable
    assert!(invalid_nu.validate().is_err());

    let mut invalid_3d_det = valid.clone();
    invalid_3d_det.nu12 = FiniteFactor::try_new(-2.0).unwrap();
    invalid_3d_det.nu13 = Some(FiniteFactor::try_new(6.0).unwrap());
    invalid_3d_det.nu23 = Some(FiniteFactor::try_new(1.4).unwrap());
    assert!(invalid_3d_det.validate().is_err());

    let mut zero_vec = valid.clone();
    zero_vec.fiber_axis_convention = OrthotropicAxisConvention::ExplicitVector([0.0, 0.0, 0.0]);
    assert!(zero_vec.validate().is_err());

    let mut nan_mod = valid;
    nan_mod.g12 = Stress::pascals(f64::NAN);
    assert!(nan_mod.validate().is_err());
}

#[test]
fn test_2d_surface_opening_line_support_and_semi_rigid_joint_validation() {
    let mut ext = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut ext);
    ext.base.lines.push(StructuralLine {
        id: 4,
        node_ids: vec![1, 4],
        line_type: LineType::Polyline,
        comment: None,
    });
    ext.line_supports.push(StructuralLineSupport {
        id: 1,
        name: "Sill-Anchor-Line".to_string(),
        line_ids: vec![4],
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Spring(TranslationalStiffness::newtons_per_meter(
            250_000.0,
        )),
        rotation_x: RotationalDofBehavior::Free,
        rotation_y: RotationalDofBehavior::Spring(
            RotationalStiffness::kilonewton_meters_per_radian(12.5).to::<NewtonMeterPerRadian>(),
        ),
        rotation_z: RotationalDofBehavior::Free,
        coordinate_system: LineSupportCoordinateSystem::Global,
        comment: None,
    });
    ext.semi_rigid_joints.push(StructuralSemiRigidJoint {
        id: 1,
        name: "Eave-Gusset-PinSpring".to_string(),
        node_id: 2,
        connected_member_ids: vec![1, 2],
        connected_surface_ids: vec![1],
        connection_kind: ConnectionModelKind::SemiRigid,
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Fixed,
        rotation_y: RotationalDofBehavior::Spring(
            RotationalStiffness::kilonewton_meters_per_radian(45.0).to::<NewtonMeterPerRadian>(),
        ),
        rotation_z: RotationalDofBehavior::Fixed,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });

    ext.validate().expect("complete extended model validates");
    let roundtrip: ExtendedStructuralModel =
        serde_json::from_str(&serde_json::to_string(&ext).unwrap()).unwrap();
    assert_eq!(ext, roundtrip);
    assert_eq!(ext.summary().surface_count, 1);
    assert_eq!(ext.summary().surface_opening_count, 1);
    assert_eq!(ext.summary().line_support_count, 1);
    assert_eq!(ext.summary().semi_rigid_joint_count, 1);
}

#[test]
fn test_surface_rejects_nonplanar_degenerate_and_bad_openings() {
    let mut non_planar = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut non_planar);
    non_planar.base.nodes[2].y = Length::millimeters(20.0).to::<Meter>();
    assert!(non_planar.validate().is_err());

    let mut non_coplanar_opening = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut non_coplanar_opening);
    non_coplanar_opening.base.nodes[5].y = Length::millimeters(15.0).to::<Meter>();
    assert!(non_coplanar_opening.validate().is_err());

    let mut duplicate_node = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut duplicate_node);
    duplicate_node.surfaces[0].boundary_node_ids = vec![1, 4, 4, 2];
    assert!(duplicate_node.validate().is_err());

    let mut missing_thickness = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut missing_thickness);
    missing_thickness.surfaces[0].thickness_id = 999;
    assert!(missing_thickness.validate().is_err());
}

#[test]
fn test_joint_and_support_spring_reject_zero_and_missing_references() {
    let mut bad_spring = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    bad_spring.semi_rigid_joints.push(StructuralSemiRigidJoint {
        id: 1,
        name: "Zero-Spring".to_string(),
        node_id: 2,
        connected_member_ids: vec![1],
        connected_surface_ids: vec![],
        connection_kind: ConnectionModelKind::SemiRigid,
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Fixed,
        rotation_y: RotationalDofBehavior::Spring(RotationalStiffness::newton_meters_per_radian(
            0.0,
        )),
        rotation_z: RotationalDofBehavior::Fixed,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    assert!(bad_spring.validate().is_err());

    let mut unattached_joint = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut unattached_joint);
    unattached_joint
        .semi_rigid_joints
        .push(StructuralSemiRigidJoint {
            id: 1,
            name: "Unattached".to_string(),
            node_id: 4,
            // Member 2 connects nodes 2..3, not node 4!
            connected_member_ids: vec![2],
            connected_surface_ids: vec![],
            connection_kind: ConnectionModelKind::SemiRigid,
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Spring(
                RotationalStiffness::kilonewton_meters_per_radian(10.0)
                    .to::<NewtonMeterPerRadian>(),
            ),
            rotation_z: RotationalDofBehavior::Fixed,
            provenance: InputProvenanceStatus::Measured,
            comment: None,
        });
    assert!(unattached_joint.validate().is_err());
}

#[test]
fn test_extended_verification_promotes_valid_hybrid_model_and_enforces_review_and_unsupported() {
    let mut ext = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut ext);
    ext.semi_rigid_joints.push(StructuralSemiRigidJoint {
        id: 1,
        name: "Eave-Gusset-Joint".to_string(),
        node_id: 2,
        connected_member_ids: vec![1, 2],
        connected_surface_ids: vec![1],
        connection_kind: ConnectionModelKind::SemiRigid,
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Fixed,
        rotation_y: RotationalDofBehavior::Spring(
            RotationalStiffness::kilonewton_meters_per_radian(35.0).to::<NewtonMeterPerRadian>(),
        ),
        rotation_z: RotationalDofBehavior::Fixed,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });

    let bundle = portal_results_for_1d_model();
    let ctx = context_for_extended(&ext, &bundle);
    let report = verify_extended_structural_engineering(&ext, Some(&bundle), &ctx);
    assert_eq!(
        report.promotion.gate_status,
        GateStatus::Promoted,
        "blocking reasons: {:?}",
        report.promotion.blocking_reasons
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );

    // Assumed semi-rigid joint provenance blocks without HumanEngineeringReview, then promotes when reviewed
    let mut assumed_ext = ext.clone();
    assumed_ext.semi_rigid_joints[0].provenance = InputProvenanceStatus::Assumed;
    let assumed_ctx = context_for_extended(&assumed_ext, &bundle);
    let blocked_report =
        verify_extended_structural_engineering(&assumed_ext, Some(&bundle), &assumed_ctx);
    assert_eq!(blocked_report.promotion.gate_status, GateStatus::Blocked);
    assert!(blocked_report.promotion.human_review_required);

    let mut reviewed_ctx = assumed_ctx;
    reviewed_ctx.human_review = Some(HumanEngineeringReview {
        reviewer_name: "Lead Structural Engineer".to_string(),
        reviewer_credential: Some("PE-42".to_string()),
        reviewed_model_sha256: assumed_ext.canonical_sha256().unwrap(),
        reviewed_result_sha256: Some(bundle.canonical_sha256().unwrap()),
        approved: true,
        notes: Some("Semi-rigid rotational stiffness verified against coupon test.".to_string()),
        reviewed_at_utc: Some("2026-11-14T09:10:00Z".to_string()),
    });
    let approved_report =
        verify_extended_structural_engineering(&assumed_ext, Some(&bundle), &reviewed_ctx);
    assert_eq!(
        approved_report.promotion.gate_status,
        GateStatus::Promoted,
        "blocking reasons: {:?}",
        approved_report.promotion.blocking_reasons
    );

    // Nonlinear spring emits explicit UnsupportedEntityNotice and blocks Level 7
    let mut nonlinear_ext = ext.clone();
    nonlinear_ext.semi_rigid_joints[0].connection_kind = ConnectionModelKind::NonlinearSpring;
    let nl_ctx = context_for_extended(&nonlinear_ext, &bundle);
    let nl_report = verify_extended_structural_engineering(&nonlinear_ext, Some(&bundle), &nl_ctx);
    assert_eq!(nl_report.promotion.gate_status, GateStatus::Blocked);
    assert!(nl_report
        .unsupported_findings
        .iter()
        .any(|f| f.kind == UnsupportedEntityKind::NonLinearSupportOrHinge));

    // Inconsistent orthotropic density vs unit_weight fails CHK-13-SURFACES-AND-ORTHOTROPY
    let mut bad_rho_ext = ext;
    bad_rho_ext.orthotropic_materials[0].density = Some(Density::kilogram_per_cubic_meter(500.0));
    let bad_rho_ctx = context_for_extended(&bad_rho_ext, &bundle);
    let bad_rho_report =
        verify_extended_structural_engineering(&bad_rho_ext, Some(&bundle), &bad_rho_ctx);
    assert_eq!(bad_rho_report.promotion.gate_status, GateStatus::Failed);
    assert!(bad_rho_report
        .checks
        .iter()
        .any(|c| c.check_id == "CHK-13-SURFACES-AND-ORTHOTROPY" && c.status == CheckStatus::Fail));
}

#[test]
fn test_h5_extended_loads_stability_spectra_and_result_models() {
    use cemp_structural::{
        DirectionalCombinationRule, ExcitationAxis, ResponseSpectrumPoint, SpectralCombinationRule,
        StabilityAnalysisType, StructuralLineLoad, StructuralModalModeShapeNode,
        StructuralModalResultSet, StructuralResponseSpectrum, StructuralSpectralAnalysisSettings,
        StructuralStabilityAnalysisSettings, StructuralSurfaceInternalForce, StructuralSurfaceLoad,
        StructuralTemperatureLoad, TemperatureLoadTarget,
    };
    use cemp_units::{
        Acceleration, DampingRatio, ForcePerLength, Mass, MomentPerLength, NonNegativeFactor,
        Pressure, TemperatureDelta, Time,
    };

    let mut ext = ExtendedStructuralModel::from_base(base_portal_frame_1d());
    attach_valid_wall_panel_and_opening(&mut ext);
    ext.modal_analysis_settings
        .push(StructuralModalAnalysisSettings {
            id: 1,
            name: "Modal 4".to_string(),
            mode_count: 4,
            mass_matrix_type: MassMatrixType::DiagonalLumped,
            eigen_solver: ModalEigenSolverMethod::Lanczos,
            neglect_masses_in_z: false,
            target_cumulative_mass_ratio: Some(NonNegativeFactor::try_new(0.90).unwrap()),
            comment: None,
        });
    ext.nodal_masses.push(StructuralNodalMass {
        id: 1,
        name: "M1".to_string(),
        node_id: 2,
        mass_x: Mass::kilograms(1000.0),
        mass_y: Mass::kilograms(1000.0),
        mass_z: Mass::kilograms(1000.0),
        inertia_xx_kg_m2: None,
        inertia_yy_kg_m2: None,
        inertia_zz_kg_m2: None,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.surface_loads.push(StructuralSurfaceLoad {
        id: 1,
        load_case_id: 1,
        surface_ids: vec![1],
        direction: LoadDirection::GlobalY,
        magnitude: Pressure::newtons_per_square_meter(1200.0),
        comment: None,
    });
    ext.line_loads.push(StructuralLineLoad {
        id: 1,
        load_case_id: 1,
        line_ids: vec![1],
        direction: LoadDirection::GlobalZ,
        magnitude: ForcePerLength::newtons_per_meter(-3500.0),
        comment: None,
    });
    ext.temperature_loads.push(StructuralTemperatureLoad {
        id: 1,
        load_case_id: 1,
        target: TemperatureLoadTarget::Members {
            member_ids: vec![1],
        },
        uniform_temperature_change: TemperatureDelta::kelvin(20.0),
        temperature_gradient: Some(TemperatureDelta::kelvin(5.0)),
        comment: None,
    });
    ext.stability_analysis_settings
        .push(StructuralStabilityAnalysisSettings {
            id: 1,
            name: "Buckling 4".to_string(),
            analysis_type: StabilityAnalysisType::EigenvalueMethod,
            number_of_lowest_eigenvalues: 4,
            critical_load_factor_limit: Some(FiniteFactor::try_new(10.0).unwrap()),
            comment: None,
        });
    ext.response_spectra.push(StructuralResponseSpectrum {
        id: 1,
        name: "Eurocode Spec".to_string(),
        damping_ratio: DampingRatio::try_new(0.05).unwrap(),
        points: vec![
            ResponseSpectrumPoint {
                period: Time::seconds(0.0),
                acceleration: Acceleration::meters_per_second_squared(2.5),
            },
            ResponseSpectrumPoint {
                period: Time::seconds(0.5),
                acceleration: Acceleration::meters_per_second_squared(6.25),
            },
        ],
        comment: None,
    });
    ext.spectral_analysis_settings
        .push(StructuralSpectralAnalysisSettings {
            id: 1,
            name: "CQC X".to_string(),
            modal_analysis_setting_id: 1,
            response_spectrum_id: 1,
            combination_rule: SpectralCombinationRule::Cqc,
            directional_combination: DirectionalCombinationRule::Srss,
            excitation_direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            comment: None,
        });

    assert!(ext.validate().is_ok());
    let summary = ext.summary();
    assert_eq!(summary.surface_load_count, 1);
    assert_eq!(summary.line_load_count, 1);
    assert_eq!(summary.temperature_load_count, 1);
    assert_eq!(summary.stability_analysis_setting_count, 1);
    assert_eq!(summary.response_spectrum_count, 1);
    assert_eq!(summary.spectral_analysis_setting_count, 1);

    let sf = StructuralSurfaceInternalForce {
        loading: "CO1".to_string(),
        surface_id: 1,
        point_id: 1,
        x: Some(Length::meters(2.0)),
        y: Some(Length::meters(0.0)),
        z: Some(Length::meters(1.5)),
        m_x: MomentPerLength::newton_meters_per_meter(12_000.0),
        m_y: MomentPerLength::newton_meters_per_meter(8_500.0),
        m_xy: MomentPerLength::newton_meters_per_meter(-900.0),
        n_x: ForcePerLength::newtons_per_meter(-4_000.0),
        n_y: ForcePerLength::newtons_per_meter(-2_000.0),
        n_xy: ForcePerLength::newtons_per_meter(250.0),
        v_x: Some(ForcePerLength::newtons_per_meter(5_100.0)),
        v_y: Some(ForcePerLength::newtons_per_meter(3_200.0)),
        axes_system: "surface_local_xyz".to_string(),
        tag: None,
    };
    assert!((sf.m_x.value() - 12_000.0).abs() < 1e-9);

    let ms = StructuralModalModeShapeNode {
        mode_number: 1,
        node_id: 2,
        u_x: Length::meters(1.0),
        u_y: Length::meters(0.02),
        u_z: Length::meters(0.0),
        phi_x: None,
        phi_y: Some(Angle::radians(0.1)),
        phi_z: None,
    };
    let modal_set = StructuralModalResultSet {
        modal_setting_id: 1,
        total_participating_mass_x: None,
        total_participating_mass_y: None,
        total_participating_mass_z: None,
        modes: vec![],
        mode_shapes: vec![ms],
    };
    assert_eq!(modal_set.mode_shapes.len(), 1);
}
