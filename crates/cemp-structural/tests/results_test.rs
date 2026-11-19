use cemp_structural::{
    StructuralMemberInternalForce, StructuralNodalDisplacement, StructuralResultBundle,
    StructuralResultSet, StructuralResultSource, StructuralResultValidationError,
    StructuralSupportReaction, STRUCTURAL_RESULTS_SCHEMA_VERSION,
};
use cemp_units::{Angle, EngineeringUnit, Force, Length, Moment};

fn sample_result_set() -> StructuralResultSet {
    StructuralResultSet {
        schema_version: STRUCTURAL_RESULTS_SCHEMA_VERSION.to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006.370".to_string()),
            api_version: Some("2.16.6.370".to_string()),
            model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
            model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            extraction_timestamp_utc: Some("2026-11-12T20:00:00Z".to_string()),
        },
        nodal_displacements: vec![
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 1,
                u_x: Length::meters(0.0),
                u_y: Length::meters(0.0),
                u_z: Length::meters(0.0),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0),
                phi_z: Angle::radians(0.0),
                coordinate_system: "global_xyz".to_string(),
                tag: None,
            },
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 3,
                u_x: Length::meters(0.0254),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0081),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(-0.0042),
                phi_z: Angle::radians(0.0),
                coordinate_system: "global_xyz".to_string(),
                tag: None,
            },
        ],
        support_reactions: vec![StructuralSupportReaction {
            loading: "CO1".to_string(),
            node_id: 1,
            r_x: Force::newtons(-7500.0),
            r_y: Force::newtons(0.0),
            r_z: Force::newtons(61215.0),
            m_x: Moment::newton_meters(0.0),
            m_y: Moment::newton_meters(18500.0),
            m_z: Moment::newton_meters(0.0),
            coordinate_system: "global_xyz".to_string(),
            tag: None,
        }],
        member_internal_forces: vec![
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                n: Force::newtons(-61215.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(7500.0),
                m_t: None,
                m_y: Moment::newton_meters(-18500.0),
                m_z: Moment::newton_meters(0.0),
                axes_system: "member_local_xyz".to_string(),
                tag: None,
            },
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 1,
                location_x: Length::meters(3.0),
                n: Force::newtons(-59000.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(7500.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(4000.0),
                m_z: Moment::newton_meters(0.0),
                axes_system: "member_local_xyz".to_string(),
                tag: None,
            },
        ],
        surface_internal_forces: Vec::new(),
        loading_catalog: Vec::new(),
        unit_metadata: Default::default(),
        warnings: Vec::new(),
    }
}

#[test]
fn test_result_bundle_builds_valid_tables_and_deterministic_hash() {
    let rs = sample_result_set();
    let bundle = StructuralResultBundle::build_si(rs.clone(), Some("CEMP-M6-5".into()), Some(1))
        .expect("bundle build succeeds");

    assert_eq!(bundle.summary.nodal_displacement_count, 2);
    assert_eq!(bundle.summary.support_reaction_count, 1);
    assert_eq!(bundle.summary.member_internal_force_count, 2);
    assert_eq!(bundle.summary.distinct_supported_nodes_with_reactions, 1);
    assert!(bundle.tables.nodal_displacements.validate().is_empty());
    assert!(bundle.tables.support_reactions.validate().is_empty());
    assert!(bundle.tables.member_internal_forces.validate().is_empty());

    let h1 = bundle.canonical_sha256().unwrap();
    let h2 = StructuralResultBundle::build_si(rs.clone(), Some("CEMP-M6-5".into()), Some(1))
        .unwrap()
        .canonical_sha256()
        .unwrap();
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);

    // Custom display units conversion (mm, deg, kN, kN·m) preserves integrity and passes validation
    let custom = rs
        .to_engineering_tables(
            None,
            None,
            EngineeringUnit::Mm,
            EngineeringUnit::Deg,
            EngineeringUnit::KN,
            EngineeringUnit::KNm,
        )
        .expect("custom display units conversion");
    assert!(custom.nodal_displacements.validate().is_empty());
    assert!(custom.support_reactions.validate().is_empty());
    assert!(custom.member_internal_forces.validate().is_empty());
}

#[test]
fn test_result_validation_rejects_nan_duplicates_negative_stations_and_bad_units() {
    let mut bad_nan = sample_result_set();
    bad_nan.nodal_displacements[1].u_z = Length::meters(f64::NAN);
    assert!(matches!(
        bad_nan.validate(),
        Err(StructuralResultValidationError::NonFiniteValue {
            entity: "nodal_displacement",
            field: "u_z",
            ..
        })
    ));

    let mut bad_dup = sample_result_set();
    bad_dup
        .support_reactions
        .push(bad_dup.support_reactions[0].clone());
    assert!(matches!(
        bad_dup.validate(),
        Err(StructuralResultValidationError::DuplicateRowKey {
            entity: "support_reaction",
            ..
        })
    ));

    let mut bad_station = sample_result_set();
    bad_station.member_internal_forces[0].location_x = Length::meters(-0.1);
    assert!(matches!(
        bad_station.validate(),
        Err(StructuralResultValidationError::NegativeStation {
            entity: "member_internal_force",
            field: "location_x",
            ..
        })
    ));

    let valid = sample_result_set();
    assert!(matches!(
        valid.to_engineering_tables(
            None,
            None,
            EngineeringUnit::N, // wrong dimension for length
            EngineeringUnit::Rad,
            EngineeringUnit::N,
            EngineeringUnit::Nm,
        ),
        Err(StructuralResultValidationError::IncompatibleDisplayUnit {
            role: "length_unit",
            ..
        })
    ));
}

#[test]
fn test_result_set_deserializes_without_optional_api_version_and_loading_catalog() {
    let legacy_json = r#"{
        "schema_version": "cemp.structural.results.v1",
        "source": {
            "application": "RFEM 6",
            "application_version": "6.16.0006.370.93dd93a295a",
            "model_name": "CEMP_SCRATCH_M63_20261112",
            "model_id": "4f97ca73-98b6-409e-a469-ae86570b3868",
            "extraction_timestamp_utc": "2026-11-12T21:18:33Z"
        },
        "nodal_displacements": [],
        "support_reactions": [],
        "member_internal_forces": []
    }"#;
    let parsed: StructuralResultSet = serde_json::from_str(legacy_json).expect("legacy parse");
    assert_eq!(parsed.source.api_version, None);
    assert!(parsed.loading_catalog.is_empty());
    parsed.validate().expect("legacy result set validates");
}
