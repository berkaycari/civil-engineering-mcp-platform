use cemp_structural::*;
use cemp_units::{
    Area, Density, Force, ForcePerLength, Length, Moment, SecondMomentOfArea, SpecificWeight,
    Stress,
};

fn create_valid_test_model() -> StructuralModel {
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "2D Portal Frame".to_string(),
            model_id: Some("PORTAL-001".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("RFEM 6.16".to_string()),
            comment: Some("Test frame model".to_string()),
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
                x: Length::meters(6.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: Length::meters(6.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(2),
                comment: None,
            },
        ],
        lines: vec![
            StructuralLine {
                id: 1,
                line_type: LineType::Line,
                node_ids: vec![1, 2],
                comment: None,
            },
            StructuralLine {
                id: 2,
                line_type: LineType::Line,
                node_ids: vec![2, 3],
                comment: None,
            },
            StructuralLine {
                id: 3,
                line_type: LineType::Line,
                node_ids: vec![3, 4],
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(2.1e11),
            shear_modulus: Some(Stress::pascals(8.1e10)),
            poisson_ratio: 0.3,
            unit_weight: SpecificWeight::newton_per_cubic_meter(78500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(1.2e-5),
            yield_strength: Some(Stress::pascals(2.35e8)),
            ultimate_strength: Some(Stress::pascals(3.6e8)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "IPE 300".to_string(),
            shape_type: "I-Section".to_string(),
            material_id: 1,
            area: Area::square_meters(0.00538),
            shear_area_y: Some(Area::square_meters(0.0025)),
            shear_area_z: Some(Area::square_meters(0.0028)),
            moment_of_inertia_y: SecondMomentOfArea::meters4(8.356e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(6.038e-6),
            torsion_constant: SecondMomentOfArea::meters4(2.01e-7),
            comment: None,
        }],
        member_hinges: vec![StructuralMemberHinge {
            id: 1,
            axial_x: HingeRelease::Fixed,
            shear_y: HingeRelease::Fixed,
            shear_z: HingeRelease::Fixed,
            torsion_x: HingeRelease::Fixed,
            bending_y: HingeRelease::Free,
            bending_z: HingeRelease::Free,
            comment: None,
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: Some(1),
                end_hinge_id: Some(1),
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
        ],
        nodal_supports: vec![
            StructuralNodalSupport {
                id: 1,
                node_ids: vec![1],
                translation_x: SupportSpring::Fixed,
                translation_y: SupportSpring::Fixed,
                translation_z: SupportSpring::Fixed,
                rotation_x: SupportSpring::Fixed,
                rotation_y: SupportSpring::Fixed,
                rotation_z: SupportSpring::Fixed,
                comment: None,
            },
            StructuralNodalSupport {
                id: 2,
                node_ids: vec![4],
                translation_x: SupportSpring::Fixed,
                translation_y: SupportSpring::Fixed,
                translation_z: SupportSpring::Fixed,
                rotation_x: SupportSpring::Fixed,
                rotation_y: SupportSpring::Fixed,
                rotation_z: SupportSpring::Fixed,
                comment: None,
            },
        ],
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
                self_weight_factor: [0.0, 0.0, -1.0],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Imposed Load".to_string(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [0.0, 0.0, 0.0],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: vec![StructuralLoadCombination {
            id: 1,
            name: "ULS Combination 1".to_string(),
            combination_type: CombinationType::Uls,
            items: vec![
                LoadCombinationItem {
                    load_case_id: 1,
                    factor: 1.35,
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: 1.5,
                },
            ],
            comment: None,
        }],
        nodal_forces: vec![],
        nodal_moments: vec![],
        member_loads: vec![],
    }
}

#[test]
fn test_valid_model_validates_cleanly() {
    let model = create_valid_test_model();
    assert!(model.validate().is_ok());

    let summary = model.summary();
    assert_eq!(summary.node_count, 4);
    assert_eq!(summary.line_count, 3);
    assert_eq!(summary.member_count, 3);
    assert_eq!(summary.material_count, 1);
    assert_eq!(summary.cross_section_count, 1);
    assert_eq!(summary.load_case_count, 2);
    assert_eq!(summary.load_combination_count, 1);

    let bbox = summary.bounding_box_meters.unwrap();
    assert_eq!(bbox, [0.0, 0.0, 0.0, 6.0, 0.0, 4.0]);
}

#[test]
fn test_duplicate_node_id_rejected() {
    let mut model = create_valid_test_model();
    model.nodes[1].id = 1; // Duplicate of node 1
    let err = model.validate().unwrap_err();
    assert_eq!(
        err,
        StructuralValidationError::DuplicateId {
            entity: "node",
            id: 1,
        }
    );
}

#[test]
fn test_missing_line_node_reference_rejected() {
    let mut model = create_valid_test_model();
    model.lines[0].node_ids = vec![1, 99]; // Node 99 does not exist
    let err = model.validate().unwrap_err();
    assert_eq!(
        err,
        StructuralValidationError::MissingReference {
            entity: "line",
            id: 1,
            target: "node",
            target_id: 99,
        }
    );
}

#[test]
fn test_missing_member_section_reference_rejected() {
    let mut model = create_valid_test_model();
    model.members[0].section_id = 99; // Section 99 does not exist
    let err = model.validate().unwrap_err();
    assert_eq!(
        err,
        StructuralValidationError::MissingReference {
            entity: "member",
            id: 1,
            target: "cross_section",
            target_id: 99,
        }
    );
}

#[test]
fn test_missing_section_material_reference_rejected() {
    let mut model = create_valid_test_model();
    model.cross_sections[0].material_id = 99; // Material 99 does not exist
    let err = model.validate().unwrap_err();
    assert_eq!(
        err,
        StructuralValidationError::MissingReference {
            entity: "cross_section",
            id: 1,
            target: "material",
            target_id: 99,
        }
    );
}

#[test]
fn test_missing_load_case_reference_in_combination_rejected() {
    let mut model = create_valid_test_model();
    model.load_combinations[0].items[1].load_case_id = 99; // LC 99 does not exist
    let err = model.validate().unwrap_err();
    assert_eq!(
        err,
        StructuralValidationError::MissingReference {
            entity: "load_combination",
            id: 1,
            target: "load_case",
            target_id: 99,
        }
    );
}

#[test]
fn test_serialization_roundtrip_preserves_model() {
    let model = create_valid_test_model();
    let json = serde_json::to_string_pretty(&model).unwrap();
    let deserialized: StructuralModel = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized, model);
    assert!(deserialized.validate().is_ok());
}

#[test]
fn test_invalid_material_properties_rejected() {
    // 1. Non-positive elastic modulus
    let mut m1 = create_valid_test_model();
    m1.materials[0].elastic_modulus = Stress::pascals(0.0);
    assert_eq!(
        m1.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "material",
            id: 1,
            field: "elastic_modulus",
        }
    );

    // 2. Unphysical Poisson ratio
    let mut m2 = create_valid_test_model();
    m2.materials[0].poisson_ratio = 0.6; // Exceeds upper limit 0.5
    assert_eq!(
        m2.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "material",
            id: 1,
            field: "poisson_ratio",
        }
    );

    // 3. Non-positive unit weight
    let mut m3 = create_valid_test_model();
    m3.materials[0].unit_weight = SpecificWeight::newton_per_cubic_meter(0.0);
    assert_eq!(
        m3.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "material",
            id: 1,
            field: "unit_weight",
        }
    );

    // 4. Non-positive density
    let mut m4 = create_valid_test_model();
    m4.materials[0].density = Some(Density::kilogram_per_cubic_meter(0.0));
    assert_eq!(
        m4.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "material",
            id: 1,
            field: "density",
        }
    );
}

#[test]
fn test_invalid_cross_section_properties_rejected() {
    // 1. Non-positive area
    let mut m1 = create_valid_test_model();
    m1.cross_sections[0].area = Area::square_meters(0.0);
    assert_eq!(
        m1.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "cross_section",
            id: 1,
            field: "area",
        }
    );

    // 2. Non-positive torsion constant
    let mut m2 = create_valid_test_model();
    m2.cross_sections[0].torsion_constant = SecondMomentOfArea::meters4(0.0);
    assert_eq!(
        m2.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "cross_section",
            id: 1,
            field: "torsion_constant",
        }
    );
}

#[test]
fn test_empty_load_combination_items_rejected() {
    let mut model = create_valid_test_model();
    model.load_combinations[0].items.clear();
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::EmptyCollection {
            entity: "load_combination",
            id: 1,
            field: "items",
        }
    );
}

#[test]
fn test_empty_support_nodes_rejected() {
    let mut model = create_valid_test_model();
    model.nodal_supports[0].node_ids.clear();
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::EmptyCollection {
            entity: "nodal_support",
            id: 1,
            field: "node_ids",
        }
    );
}

#[test]
fn test_invalid_support_spring_rejected() {
    let mut model = create_valid_test_model();
    model.nodal_supports[0].translation_x = SupportSpring::Spring(-100.0);
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "nodal_support",
            id: 1,
            field: "translation_x",
        }
    );
}

#[test]
fn test_invalid_hinge_spring_rejected() {
    let mut model = create_valid_test_model();
    model.member_hinges[0].bending_y = HingeRelease::Spring(0.0);
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::NonFiniteValue {
            entity: "member_hinge",
            id: 1,
            field: "bending_y",
        }
    );
}

#[test]
fn test_other_combination_type_serializes_and_validates() {
    let mut model = create_valid_test_model();
    model.load_combinations[0].combination_type = CombinationType::Other;
    assert!(model.validate().is_ok());

    let json = serde_json::to_string(&model.load_combinations[0]).unwrap();
    assert!(json.contains(r#""combination_type":"other""#));
}

#[test]
fn test_static_loads_validation_and_summary() {
    let mut model = create_valid_test_model();
    model.nodal_forces.push(StructuralNodalForce {
        id: 1,
        load_case_id: 2,
        node_id: 2,
        fx: Force::newtons(1000.0),
        fy: Force::newtons(0.0),
        fz: Force::newtons(-5000.0),
        comment: Some("Nodal wind / vertical load".to_string()),
    });
    model.nodal_moments.push(StructuralNodalMoment {
        id: 1,
        load_case_id: 2,
        node_id: 3,
        mx: Moment::newton_meters(0.0),
        my: Moment::newton_meters(2500.0),
        mz: Moment::newton_meters(0.0),
        comment: Some("Applied overturning moment".to_string()),
    });
    model.member_loads.push(StructuralMemberUniformLoad {
        id: 1,
        load_case_id: 2,
        member_id: 2,
        direction: LoadDirection::GlobalZ,
        magnitude: ForcePerLength::newtons_per_meter(-8000.0),
        comment: Some("Uniform beam line load".to_string()),
    });

    assert!(model.validate().is_ok());
    let summary = model.summary();
    assert_eq!(summary.nodal_force_count, 1);
    assert_eq!(summary.nodal_moment_count, 1);
    assert_eq!(summary.member_load_count, 1);

    // Serialization roundtrip
    let json = serde_json::to_string(&model).expect("serialize model with loads");
    let deserialized: StructuralModel = serde_json::from_str(&json).expect("deserialize model");
    assert_eq!(deserialized.nodal_forces.len(), 1);
    assert_eq!(deserialized.nodal_moments.len(), 1);
    assert_eq!(deserialized.member_loads.len(), 1);
    assert_eq!(
        deserialized.member_loads[0].direction,
        LoadDirection::GlobalZ
    );
    assert_eq!(deserialized.member_loads[0].magnitude.value(), -8000.0);
}

#[test]
fn test_static_load_missing_reference_rejected() {
    let mut model = create_valid_test_model();
    model.nodal_forces.push(StructuralNodalForce {
        id: 1,
        load_case_id: 999, // Non-existent load case
        node_id: 2,
        fx: Force::newtons(1000.0),
        fy: Force::newtons(0.0),
        fz: Force::newtons(-5000.0),
        comment: None,
    });
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::MissingReference {
            entity: "nodal_force",
            id: 1,
            target: "load_case",
            target_id: 999,
        }
    );

    let mut model2 = create_valid_test_model();
    model2.nodal_moments.push(StructuralNodalMoment {
        id: 1,
        load_case_id: 2,
        node_id: 888, // Non-existent node
        mx: Moment::newton_meters(0.0),
        my: Moment::newton_meters(100.0),
        mz: Moment::newton_meters(0.0),
        comment: None,
    });
    assert_eq!(
        model2.validate().unwrap_err(),
        StructuralValidationError::MissingReference {
            entity: "nodal_moment",
            id: 1,
            target: "node",
            target_id: 888,
        }
    );

    let mut model3 = create_valid_test_model();
    model3.member_loads.push(StructuralMemberUniformLoad {
        id: 1,
        load_case_id: 2,
        member_id: 777, // Non-existent member
        direction: LoadDirection::GlobalZ,
        magnitude: ForcePerLength::newtons_per_meter(-5000.0),
        comment: None,
    });
    assert_eq!(
        model3.validate().unwrap_err(),
        StructuralValidationError::MissingReference {
            entity: "member_load",
            id: 1,
            target: "member",
            target_id: 777,
        }
    );
}

#[test]
fn test_static_load_duplicate_id_rejected() {
    let mut model = create_valid_test_model();
    model.nodal_forces.push(StructuralNodalForce {
        id: 1,
        load_case_id: 2,
        node_id: 2,
        fx: Force::newtons(100.0),
        fy: Force::newtons(0.0),
        fz: Force::newtons(0.0),
        comment: None,
    });
    model.nodal_forces.push(StructuralNodalForce {
        id: 1, // Duplicate ID
        load_case_id: 2,
        node_id: 3,
        fx: Force::newtons(200.0),
        fy: Force::newtons(0.0),
        fz: Force::newtons(0.0),
        comment: None,
    });
    assert_eq!(
        model.validate().unwrap_err(),
        StructuralValidationError::DuplicateId {
            entity: "nodal_force",
            id: 1,
        }
    );
}
