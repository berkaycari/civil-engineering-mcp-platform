use cemp_dask::{
    convert_accelerogram_g_samples_to_mps2, parse_and_convert_dask_str,
    parse_and_convert_dask_to_extended_file, parse_and_convert_dask_to_extended_str,
    ConversionCompleteness, DaskAccelerogramInput, DaskEntityKind, DaskError,
    DaskExtendedConversionOptions, DaskJointStiffnessOverride, DaskOrthotropicMaterialOverride,
};
use cemp_structural::{
    AccelerationUnitTag, ConnectionModelKind, ExcitationAxis, InputProvenanceStatus,
    StructuralSurfaceClassification,
};
use cemp_units::STANDARD_GRAVITY_M_S2;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

fn synthetic_dask_1_3_json(wall_approved: bool) -> String {
    let approval = if wall_approved {
        json!({"status": "approved", "recordId": "REC-TEST"})
    } else {
        json!(null)
    };
    let continuity = if wall_approved {
        "tested-splice-continuity"
    } else {
        "geometric-only"
    };
    json!({
        "schemaVersion": "1.3.0",
        "version": "1",
        "projectId": "DASK-EXT-SYNTH",
        "alternativeId": "ALT-A",
        "scenarioId": "R04-SYNTH",
        "track": "structural",
        "scope": "Synthetic M6.7.5 full mapping test fixture",
        "units": { "length": "mm", "mass": "g", "angle": "deg" },
        "coordinates": {
            "handedness": "right",
            "vertical": "+Z",
            "origin": [0, 0, 0],
            "datum": "table-top"
        },
        "provenance": {
            "adapter": "unit-test",
            "source": "synthetic-fixture",
            "date": "2026-11-14",
            "limitations": []
        },
        "levels": [
            { "id": "L0", "index": 0, "name": "Base", "zMm": 0, "axisZMm": 0 },
            { "id": "L1", "index": 1, "name": "Level 1", "zMm": 100, "axisZMm": 100 }
        ],
        "nodes": [
            { "id": "N00", "position": [0, 0, 0] },
            { "id": "N10", "position": [100, 0, 0] },
            { "id": "N11", "position": [100, 100, 0] },
            { "id": "N01", "position": [0, 100, 0] },
            { "id": "T00", "position": [0, 0, 100] },
            { "id": "T10", "position": [100, 0, 100] },
            { "id": "T11", "position": [100, 100, 100] },
            { "id": "T01", "position": [0, 100, 100] },
            { "id": "O1", "position": [30, 30, 100] },
            { "id": "O2", "position": [70, 30, 100] },
            { "id": "O3", "position": [70, 70, 100] },
            { "id": "O4", "position": [30, 70, 100] }
        ],
        "sections": [
            { "id": "S6", "shape": "rectangle", "breadthMm": 6, "depthMm": 6, "material": "balsa" }
        ],
        "columnLines": [
            { "id": "CL-A", "tower": "A", "partIds": ["C01"] },
            { "id": "CL-B", "tower": "A", "partIds": ["C02"] }
        ],
        "parts": [
            {
                "id": "C01",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-A",
                "levelRange": [0, 1],
                "nodeA": "N00",
                "nodeB": "T00",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.5, "highG": 0.7, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "C02",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-B",
                "levelRange": [0, 1],
                "nodeA": "N10",
                "nodeB": "T10",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.5, "highG": 0.7, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "BASE-SILL",
                "kind": "rod",
                "role": "beam",
                "tower": "A",
                "levelRange": [0, 0],
                "nodeA": "N00",
                "nodeB": "N10",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "WALL-W1",
                "kind": "panel",
                "role": "wall",
                "tower": "A",
                "levelRange": [0, 1],
                "polygonNodeIds": ["N00", "N10", "T10", "T00"],
                "thicknessMm": 3,
                "localAxes": { "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] },
                "grainDirection": [0, 0, 1],
                "endMemberIds": ["C01", "C02"],
                "connectionEdges": [{ "edgeIndex": 0, "jointId": "J-BASE" }],
                "stockId": "STK-SHEET",
                "mass": { "lowG": 4.0, "highG": 5.0, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "GUSSET-G1",
                "kind": "panel",
                "role": "gusset",
                "tower": "A",
                "levelRange": [1, 1],
                "polygonNodeIds": ["N00", "N10", "T00"],
                "thicknessMm": 3,
                "localAxes": { "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] },
                "grainDirection": [1, 0, 0],
                "endMemberIds": ["C01"],
                "connectionEdges": [],
                "stockId": "STK-SHEET",
                "mass": { "lowG": 1.0, "highG": 1.0, "basis": "measured", "recordId": "REC-MASS" },
                "jointId": "J-TOP",
                "side": "positive"
            }
        ],
        "joints": [
            {
                "id": "J-BASE",
                "kind": "panel-edge",
                "nodeIds": ["N00"],
                "partIds": ["C01", "WALL-W1"],
                "behaviorRecordIds": ["REC-JOINT"],
                "adhesiveMass": { "lowG": 0.2, "highG": 0.2, "basis": "measured", "recordId": "REC-MASS" },
                "detail": "Column-to-panel edge splice"
            },
            {
                "id": "J-TOP",
                "kind": "column-splice",
                "nodeIds": ["T00"],
                "partIds": ["C01", "GUSSET-G1"],
                "behaviorRecordIds": [],
                "adhesiveMass": { "lowG": 0.2, "highG": 0.2, "basis": "measured", "recordId": "REC-MASS" },
                "detail": "Top gusset connection"
            }
        ],
        "stocks": [
            {
                "id": "STK-ROD",
                "kind": "rod",
                "lengthMm": 1000,
                "widthMm": 6,
                "thicknessMm": 6,
                "mass": { "lowG": 5.0, "highG": 7.0, "basis": "estimated", "recordId": "REC-MASS" }
            },
            {
                "id": "STK-SHEET",
                "kind": "sheet",
                "lengthMm": 1000,
                "widthMm": 100,
                "thicknessMm": 3,
                "mass": { "lowG": 40.0, "highG": 50.0, "basis": "estimated", "recordId": "REC-MASS" }
            }
        ],
        "inputRecords": [
            {
                "id": "REC-MASS",
                "kind": "measurement",
                "source": "Precision scale log",
                "date": "2026-11-14",
                "unit": "g",
                "value": 6.0,
                "basis": "measured"
            },
            {
                "id": "REC-JOINT",
                "kind": "measurement",
                "source": "Coupon joint test",
                "date": "2026-11-14",
                "unit": "N*m/rad",
                "value": 32.5,
                "basis": "measured"
            }
        ],
        "analysisSegments": [],
        "wallAssemblies": [
            {
                "id": "WA-1",
                "tower": "A",
                "partIds": ["WALL-W1"],
                "spliceJointIds": ["J-BASE"],
                "continuityBasis": continuity,
                "jointApproval": approval
            }
        ],
        "floorPlates": [
            {
                "id": "FP-L1",
                "levelId": "L1",
                "role": "tower",
                "groupId": "A",
                "polygonNodeIds": ["T00", "T10", "T11", "T01"],
                "boundaryMemberIds": ["C01", "C02"],
                "boundaryBasis": "outer-face",
                "checks": {}
            }
        ],
        "geometryDetails": {
            "coverage": { "roof": "complete" },
            "hardware": [
                {
                    "id": "ROOF-WEIGHT",
                    "massAttachmentFractions": { "T00": 0.5, "T11": 0.5 },
                    "role": "weight-rod",
                    "tower": "A",
                    "levelId": "L1",
                    "center": [50, 50, 100],
                    "sizeMm": [80, 10, 10],
                    "axes": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
                }
            ],
            "bridges": [],
            "openings": [
                {
                    "id": "OP-HOLE-L1",
                    "floorPlateId": "FP-L1",
                    "a": [30, 30, 100],
                    "b": [70, 30, 100],
                    "heightMm": 40
                },
                {
                    "id": "OP-DOOR-CLEARANCE",
                    "floorPlateId": "FP-L1",
                    "a": [10, 0, 100],
                    "b": [35, 0, 100],
                    "heightMm": 40
                }
            ]
        }
    })
    .to_string()
}

fn measured_options() -> DaskExtendedConversionOptions {
    let mut orthos = BTreeMap::new();
    orthos.insert(
        "balsa".to_string(),
        DaskOrthotropicMaterialOverride {
            e1_pa: 3.5e9,
            e2_pa: 1.75e8,
            e3_pa: Some(9.5e7),
            g12_pa: 1.9e8,
            g13_pa: Some(1.7e8),
            g23_pa: Some(5.0e7),
            nu12: 0.29,
            nu13: Some(0.27),
            nu23: Some(0.24),
            density_kg_m3: 155.0,
            parallel_strength_pa: Some(1.6e7),
            perpendicular_strength_pa: Some(1.2e6),
            shear_strength_pa: Some(2.5e6),
            provenance: InputProvenanceStatus::Measured,
            property_provenance: None,
            source_reference: Some("coupon-lab:BALSA-2026".into()),
        },
    );

    let mut joint_ov = BTreeMap::new();
    joint_ov.insert(
        "J-BASE".to_string(),
        DaskJointStiffnessOverride {
            rotational_stiffness_nm_rad: 32.5,
            axial_translational_stiffness_n_m: Some(1.2e5),
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("coupon-lab:JOINT-BASE".into()),
        },
    );
    joint_ov.insert(
        "J-TOP".to_string(),
        DaskJointStiffnessOverride {
            rotational_stiffness_nm_rad: 28.0,
            axial_translational_stiffness_n_m: None,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("coupon-lab:JOINT-TOP".into()),
        },
    );

    let mut hw_mass = BTreeMap::new();
    hw_mass.insert(
        "ROOF-WEIGHT".to_string(),
        (0.250, InputProvenanceStatus::Measured),
    );

    let mut floor_mass = BTreeMap::new();
    floor_mass.insert(
        "FP-L1".to_string(),
        (0.005, InputProvenanceStatus::Measured),
    );

    let mut coplanar_openings = BTreeMap::new();
    coplanar_openings.insert(
        "OP-HOLE-L1".to_string(),
        vec![
            "O1".to_string(),
            "O2".to_string(),
            "O3".to_string(),
            "O4".to_string(),
        ],
    );

    DaskExtendedConversionOptions {
        orthotropic_materials: orthos,
        floor_plate_thickness_m: Some(0.003),
        floor_plate_thickness_provenance: InputProvenanceStatus::Measured,
        part_mass_overrides_kg: floor_mass,
        hardware_mass_overrides_kg: hw_mass,
        joint_stiffness_overrides: joint_ov,
        damping_ratio: 0.02,
        damping_provenance: InputProvenanceStatus::Measured,
        kyh1: Some(DaskAccelerogramInput {
            name: "KYH1".into(),
            dt_s: 0.01,
            values: vec![0.0, 0.15, 0.42, -0.31, 0.08, 0.0],
            unit: AccelerationUnitTag::StandardGravityG,
            direction: ExcitationAxis::GlobalX,
            scale_factor: 1.0,
            source_kind: cemp_structural::AccelerogramSourceKind::OfficialRecord,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("DASK-2026:KYH1.txt".into()),
        }),
        kyh2: Some(DaskAccelerogramInput {
            name: "KYH2".into(),
            dt_s: 0.01,
            values: vec![0.0, -0.12, 0.35, 0.22, -0.05, 0.0],
            unit: AccelerationUnitTag::StandardGravityG,
            direction: ExcitationAxis::GlobalY,
            scale_factor: 1.0,
            source_kind: cemp_structural::AccelerogramSourceKind::OfficialRecord,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("DASK-2026:KYH2.txt".into()),
        }),
        coplanar_opening_polygons: coplanar_openings,
        ..DaskExtendedConversionOptions::default()
    }
}

#[test]
fn test_default_unmeasured_mapping_honestly_flags_unknown_provenance_and_validates() {
    let raw = synthetic_dask_1_3_json(false);
    let out =
        parse_and_convert_dask_to_extended_str(&raw, &DaskExtendedConversionOptions::default())
            .expect("default extended mapping");

    assert_eq!(out.completeness, ConversionCompleteness::Partial);
    assert!(out.extended_model.validate().is_ok());
    assert!(out.summary.critical_unmeasured_property_count >= 3);
    assert_eq!(out.summary.wall_surface_count, 1);
    assert_eq!(out.summary.gusset_surface_count, 1);
    assert_eq!(out.summary.floor_surface_count, 0);
    assert_eq!(out.summary.line_support_count, 1);
    assert_eq!(out.summary.semi_rigid_joint_count, 0);
    assert_eq!(out.summary.accelerogram_count, 2);
    assert_eq!(out.summary.time_history_case_count, 2);

    assert_eq!(
        out.extended_model.orthotropic_materials[0].provenance,
        Some(InputProvenanceStatus::Unknown)
    );
    assert!(out
        .extended_model
        .accelerograms
        .iter()
        .all(|a| a.provenance == InputProvenanceStatus::Unknown));
    assert_eq!(out.intermediate_model.floor_plates.len(), 1);
}

#[test]
fn test_full_calibrated_mapping_conserves_mass_converts_g_to_si_and_keeps_reversible_id_map() {
    let raw = synthetic_dask_1_3_json(true);
    let m671 = parse_and_convert_dask_str(&raw).expect("m6.7.1 baseline");
    let opts = measured_options();
    let out = parse_and_convert_dask_to_extended_str(&raw, &opts).expect("calibrated mapping");

    assert_eq!(out.completeness, ConversionCompleteness::Complete);
    assert_eq!(out.summary.critical_unmeasured_property_count, 0);
    assert!(out.extended_model.validate().is_ok());

    // Surfaces & classification
    assert_eq!(out.extended_model.surfaces.len(), 3);
    assert!(out
        .extended_model
        .surfaces
        .iter()
        .any(|s| s.classification == StructuralSurfaceClassification::WallPanel));
    assert!(out
        .extended_model
        .surfaces
        .iter()
        .any(|s| s.classification == StructuralSurfaceClassification::GussetPlate));
    let fp = out
        .extended_model
        .surfaces
        .iter()
        .find(|s| s.classification == StructuralSurfaceClassification::FloorPlate)
        .expect("floor surface");
    assert_eq!(fp.openings.len(), 1);
    assert_eq!(fp.openings[0].boundary_node_ids.len(), 4);
    assert_eq!(out.summary.surface_opening_count, 1);
    assert_eq!(out.summary.architectural_clearance_opening_count, 1);

    // Semi-rigid joints never emit unsupported NonlinearSpring by default
    assert_eq!(out.extended_model.semi_rigid_joints.len(), 2);
    assert!(out
        .extended_model
        .semi_rigid_joints
        .iter()
        .all(|j| j.connection_kind == ConnectionModelKind::SemiRigid));

    // Exact mass conservation (g -> kg)
    // Rods: 0.6 + 0.6 + 0.6 = 1.8 g
    // Wall: 4.5 g, Gusset: 1.0 g, Adhesive: 0.2 + 0.2 = 0.4 g => 7.7 g = 0.0077 kg
    // Hardware override: 0.250 kg, Floor plate override: 0.005 kg => total = 0.2627 kg
    assert!((out.summary.total_source_mass_kg - 0.2627).abs() < 1.0e-12);
    assert!(out.summary.mass_conservation_residual_kg < 1.0e-12);
    let summed_nodal: f64 = out
        .extended_model
        .nodal_masses
        .iter()
        .map(|nm| nm.mass_x.value())
        .sum();
    assert!((summed_nodal - 0.2627).abs() < 1.0e-12);

    // Exact KYH1 / KYH2 g -> m/s^2 conversion (no confusion with gram masses!)
    let kyh1 = &out.extended_model.accelerograms[0];
    assert_eq!(kyh1.name, "KYH1");
    assert_eq!(kyh1.source_unit, AccelerationUnitTag::StandardGravityG);
    assert!((kyh1.samples[2].acceleration.value() - 0.42 * STANDARD_GRAVITY_M_S2).abs() < 1.0e-12);
    assert!(
        (kyh1.peak_ground_acceleration().value() - 0.42 * STANDARD_GRAVITY_M_S2).abs() < 1.0e-12
    );

    let g_vec = convert_accelerogram_g_samples_to_mps2(&[0.0, 1.0, -0.5]).unwrap();
    assert!((g_vec[1] - STANDARD_GRAVITY_M_S2).abs() < 1.0e-12);
    assert!((g_vec[2] + 0.5 * STANDARD_GRAVITY_M_S2).abs() < 1.0e-12);

    // Deterministic reversible ID map & backward stability with M6.7.1
    assert_eq!(
        out.entity_id_map.get_cemp_id(DaskEntityKind::Node, "N00"),
        m671.entity_id_map.get_cemp_id(DaskEntityKind::Node, "N00")
    );
    assert_eq!(
        out.entity_id_map
            .get_cemp_id(DaskEntityKind::StructuralMember, "C01"),
        m671.entity_id_map
            .get_cemp_id(DaskEntityKind::StructuralMember, "C01")
    );
    let wall_cemp = out
        .entity_id_map
        .get_cemp_id(DaskEntityKind::StructuralSurface, "panel:WALL-W1")
        .expect("surface id");
    assert_eq!(
        out.entity_id_map
            .get_dask_id(DaskEntityKind::StructuralSurface, wall_cemp),
        Some("panel:WALL-W1")
    );
    let kyh2_cemp = out
        .entity_id_map
        .get_cemp_id(DaskEntityKind::Accelerogram, "KYH2")
        .expect("kyh2 id");
    assert_eq!(
        out.entity_id_map
            .get_dask_id(DaskEntityKind::Accelerogram, kyh2_cemp),
        Some("KYH2")
    );
}

#[test]
fn test_rejects_invalid_accelerogram_and_option_values() {
    let raw = synthetic_dask_1_3_json(false);

    let bad_opts = DaskExtendedConversionOptions {
        damping_ratio: 1.2,
        ..DaskExtendedConversionOptions::default()
    };
    assert!(matches!(
        parse_and_convert_dask_to_extended_str(&raw, &bad_opts),
        Err(DaskError::InvalidValue { .. })
    ));

    let nan_accel_opts = DaskExtendedConversionOptions {
        kyh1: Some(DaskAccelerogramInput {
            name: "KYH1-BAD".into(),
            dt_s: 0.01,
            values: vec![0.0, f64::NAN, 0.1],
            unit: AccelerationUnitTag::StandardGravityG,
            direction: ExcitationAxis::GlobalX,
            scale_factor: 1.0,
            source_kind: cemp_structural::AccelerogramSourceKind::OfficialRecord,
            provenance: InputProvenanceStatus::Measured,
            source_reference: None,
        }),
        ..DaskExtendedConversionOptions::default()
    };
    assert!(matches!(
        parse_and_convert_dask_to_extended_str(&raw, &nan_accel_opts),
        Err(DaskError::InvalidValue { .. })
    ));
}

#[test]
fn test_real_dask_workspace_extended_mapping_read_only_when_present() {
    let dask_root = Path::new(r"C:\Users\Berkay\Desktop\dask yarışma");
    let targets = [
        (
            "02_Gelistirme/06_Simulasyon_Laboratuvari/S01/PANEL-SIM_Model.json",
            3usize,
            0usize,
        ),
        (
            "02_Gelistirme/10_Ikili_Yarik/R02/Ikili_Yarik_R02_Model.json",
            56usize,
            58usize,
        ),
        (
            "02_Gelistirme/12_Orgu_Avlu/R04/Orgu_Avlu_R04_Model.json",
            72usize,
            44usize,
        ),
    ];

    let opts = DaskExtendedConversionOptions::default();
    for (rel, expected_panels, expected_floors) in targets {
        let full = dask_root.join(rel);
        if !full.exists() {
            continue;
        }
        let out = parse_and_convert_dask_to_extended_file(&full, &opts).expect(rel);
        assert!(out.extended_model.validate().is_ok());
        assert_eq!(out.completeness, ConversionCompleteness::Partial);
        assert_eq!(
            out.summary.wall_surface_count + out.summary.gusset_surface_count,
            expected_panels
        );
        assert_eq!(out.summary.floor_surface_count, 0);
        assert_eq!(out.intermediate_model.floor_plates.len(), expected_floors);
        assert!(out.summary.mass_conservation_residual_kg < 1.0e-12);
        assert!(out.summary.critical_unmeasured_property_count > 0);
        if rel.ends_with("Orgu_Avlu_R04_Model.json") {
            assert_eq!(out.summary.wall_surface_count, 16);
            assert_eq!(out.summary.gusset_surface_count, 56);
            assert_eq!(out.summary.floor_surface_count, 0);
            assert_eq!(out.extended_model.surfaces.len(), 72);
            assert_eq!(out.summary.base_supported_node_count, 52);
            assert!(out.summary.total_distributed_nodal_mass_kg > 0.0);
        }
    }
}

#[test]
fn explicit_rigid_contacts_preserve_source_ids_and_reject_eccentric_merges() {
    let mut document: serde_json::Value =
        serde_json::from_str(&synthetic_dask_1_3_json(false)).unwrap();
    document["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": "BASE-COPY", "position": [0, 0, 0] }));
    document["parts"][0]["nodeA"] = serde_json::json!("BASE-COPY");
    document["joints"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "J-RIGID",
            "kind": "other",
            "partIds": ["BASE-SILL", "C01"],
            "nodeIds": ["N00", "BASE-COPY"],
        "adhesiveMass": { "basis": "unknown" },
            "rigidNodePairs": [["N00", "BASE-COPY"]]
        }));
    let options = DaskExtendedConversionOptions::default();
    let output = parse_and_convert_dask_to_extended_str(&document.to_string(), &options).unwrap();
    let ids = &output.entity_id_map;
    let a = ids.get_cemp_id(DaskEntityKind::Node, "N00").unwrap();
    let b = ids.get_cemp_id(DaskEntityKind::Node, "BASE-COPY").unwrap();
    let lines = &output.extended_model.base.lines;
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.node_ids.contains(&a.min(b)))
            .count(),
        2
    );
    assert!(!output
        .extended_model
        .base
        .nodes
        .iter()
        .any(|node| node.id == a.max(b)));
    assert_eq!(output.summary.semi_rigid_joint_count, 0);

    let last = document["nodes"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    last["position"][0] = serde_json::json!(3);
    let error =
        parse_and_convert_dask_to_extended_str(&document.to_string(), &options).unwrap_err();
    assert!(error.to_string().contains("eccentric connection"));
    let joint = document["joints"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    joint["rigidOffsetNodePairs"] = joint
        .as_object_mut()
        .unwrap()
        .remove("rigidNodePairs")
        .unwrap();
    let offset = parse_and_convert_dask_to_extended_str(&document.to_string(), &options).unwrap();
    assert_eq!(
        offset.extended_model.rigid_body_node_groups,
        vec![vec![a.min(b), a.max(b)]]
    );
}

#[test]
fn weight_overrides_require_attachment_fractions() {
    let mut document: serde_json::Value =
        serde_json::from_str(&synthetic_dask_1_3_json(true)).unwrap();
    document["geometryDetails"]["hardware"][0]
        .as_object_mut()
        .unwrap()
        .remove("massAttachmentFractions");
    let error = parse_and_convert_dask_to_extended_str(&document.to_string(), &measured_options())
        .unwrap_err();
    assert!(error.to_string().contains("massAttachmentFractions"));
}

#[test]
fn explicit_station_splits_a_rod_without_changing_physical_mass() {
    let json = synthetic_dask_1_3_json(false);
    let options = DaskExtendedConversionOptions::default();
    let original = parse_and_convert_dask_to_extended_str(&json, &options).unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    doc["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "C01-MID", "position": [0, 0, 50]
        }));
    doc["parts"][0]["analysisStationNodeIds"] = serde_json::json!(["C01-MID"]);
    let split = parse_and_convert_dask_to_extended_str(&doc.to_string(), &options).unwrap();
    assert_eq!(
        split.extended_model.base.members.len(),
        original.extended_model.base.members.len() + 1
    );
    let node = split
        .entity_id_map
        .get_cemp_id(DaskEntityKind::Node, "C01-MID")
        .unwrap();
    assert_eq!(
        split
            .extended_model
            .base
            .lines
            .iter()
            .filter(|line| line.node_ids.contains(&node))
            .count(),
        2
    );
    assert!(split
        .extended_model
        .nodal_masses
        .iter()
        .any(|mass| mass.node_id == node));
    assert!(
        (split.summary.total_source_mass_kg - original.summary.total_source_mass_kg).abs() < 1e-12
    );
    assert!(split.summary.mass_conservation_residual_kg < 1e-12);
}

#[test]
fn bridge_geometry_sets_both_competition_axes_and_rejects_transverse_input() {
    let mut doc: serde_json::Value = serde_json::from_str(&synthetic_dask_1_3_json(true)).unwrap();
    doc["geometryDetails"]["bridges"] = serde_json::json!([{
        "id": "BR", "fromLevelId": "L0", "toLevelId": "L1",
        "partIds": ["BASE-SILL"]
    }]);
    doc["parts"][2]["role"] = serde_json::json!("bridge");
    let options = DaskExtendedConversionOptions::default();
    let output = parse_and_convert_dask_to_extended_str(&doc.to_string(), &options).unwrap();
    assert!(output
        .extended_model
        .time_history_cases
        .iter()
        .all(|case| case.excitations[0].direction == ExcitationAxis::GlobalX));
    let error =
        parse_and_convert_dask_to_extended_str(&doc.to_string(), &measured_options()).unwrap_err();
    assert!(error.to_string().contains("Bridge-parallel excitation"));
}

#[test]
fn face_offset_joint_coupling_splits_columns_and_tags_estimated_provenance() {
    use cemp_dask::DaskFaceOffsetJointCouplingOptions;
    use cemp_structural::{
        verify_extended_structural_engineering, CheckStatus, VerificationEvidenceContext,
    };

    // 2-story DASK 1.4.0 model with 6 mm beam-to-column face offset and 3 mm wall-to-column offset.
    let doc = json!({
        "schemaVersion": "1.4.0",
        "version": "SYN-FACE-OFFSET",
        "projectId": "DASK-FACE-OFFSET",
        "alternativeId": "ALT-A",
        "scenarioId": "R05-FACE",
        "track": "structural",
        "scope": "Face-offset 3-6mm joint coupling test",
        "units": { "length": "mm", "mass": "g", "angle": "deg" },
        "coordinates": { "handedness": "right", "vertical": "+Z", "origin": [0, 0, 0] },
        "provenance": { "adapter": "unit-test", "limitations": [] },
        "levels": [
            { "id": "L00", "index": 0, "name": "Base", "zMm": 0.0, "axisZMm": 0.0 },
            { "id": "L01", "index": 1, "name": "Story 1", "zMm": 100.0, "axisZMm": 100.0 },
            { "id": "L02", "index": 2, "name": "Story 2", "zMm": 200.0, "axisZMm": 200.0 }
        ],
        "nodes": [
            { "id": "C1_B", "position": [0.0, 0.0, 0.0] },
            { "id": "C1_T", "position": [0.0, 0.0, 200.0] },
            { "id": "C2_B", "position": [100.0, 0.0, 0.0] },
            { "id": "C2_T", "position": [100.0, 0.0, 200.0] },
            { "id": "B1_A", "position": [-6.0, -6.0, 100.0] },
            { "id": "B1_B", "position": [106.0, -6.0, 100.0] },
            { "id": "B2_A", "position": [-6.0, -6.0, 200.0] },
            { "id": "B2_B", "position": [106.0, -6.0, 200.0] },
            { "id": "W0", "position": [3.0, 0.0, 0.0] },
            { "id": "W1", "position": [97.0, 0.0, 0.0] },
            { "id": "W2", "position": [97.0, 0.0, 200.0] },
            { "id": "W3", "position": [3.0, 0.0, 200.0] }
        ],
        "sections": [
            { "id": "S6", "shape": "rectangle", "breadthMm": 6.0, "depthMm": 6.0, "material": "balsa" }
        ],
        "columnLines": [
            { "id": "CL-1", "tower": "A", "partIds": ["C01"] },
            { "id": "CL-2", "tower": "A", "partIds": ["C02"] }
        ],
        "parts": [
            {
                "id": "C01", "kind": "rod", "role": "column", "tower": "A",
                "columnLineId": "CL-1", "levelRange": [0, 2],
                "nodeA": "C1_B", "nodeB": "C1_T", "sectionId": "S6",
                "mass": { "lowG": 1.2, "highG": 1.2, "basis": "measured" }
            },
            {
                "id": "C02", "kind": "rod", "role": "column", "tower": "A",
                "columnLineId": "CL-2", "levelRange": [0, 2],
                "nodeA": "C2_B", "nodeB": "C2_T", "sectionId": "S6",
                "mass": { "lowG": 1.2, "highG": 1.2, "basis": "measured" }
            },
            {
                "id": "K01", "kind": "rod", "role": "beam", "tower": "A",
                "levelRange": [1, 1], "nodeA": "B1_A", "nodeB": "B1_B", "sectionId": "S6",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured" }
            },
            {
                "id": "K02", "kind": "rod", "role": "beam", "tower": "A",
                "levelRange": [2, 2], "nodeA": "B2_A", "nodeB": "B2_B", "sectionId": "S6",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured" }
            },
            {
                "id": "WALL-1", "kind": "panel", "role": "wall", "tower": "A",
                "levelRange": [0, 2], "polygonNodeIds": ["W0", "W1", "W2", "W3"],
                "thicknessMm": 3.0,
                "localAxes": { "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] },
                "grainDirection": [0, 0, 1],
                "mass": { "lowG": 3.0, "highG": 3.0, "basis": "measured" }
            }
        ],
        "joints": [
            {
                "id": "J-C1-K1", "kind": "other",
                "nodeIds": ["C1_B", "C1_T", "B1_A", "B1_B"],
                "partIds": ["C01", "K01"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            },
            {
                "id": "J-C2-K1", "kind": "other",
                "nodeIds": ["C2_B", "C2_T", "B1_A", "B1_B"],
                "partIds": ["C02", "K01"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            },
            {
                "id": "J-C1-K2", "kind": "other",
                "nodeIds": ["C1_B", "C1_T", "B2_A", "B2_B"],
                "partIds": ["C01", "K02"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            },
            {
                "id": "J-C2-K2", "kind": "other",
                "nodeIds": ["C2_B", "C2_T", "B2_A", "B2_B"],
                "partIds": ["C02", "K02"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            },
            {
                "id": "J-W-C1", "kind": "panel-edge",
                "nodeIds": ["W0", "W3", "C1_B", "C1_T"],
                "partIds": ["WALL-1", "C01"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            },
            {
                "id": "J-W-C2", "kind": "panel-edge",
                "nodeIds": ["W1", "W2", "C2_B", "C2_T"],
                "partIds": ["WALL-1", "C02"],
                "adhesiveMass": { "lowG": 0.05, "highG": 0.05, "basis": "measured" }
            }
        ],
        "stocks": [],
        "inputRecords": []
    });

    // 1. Default strict mode: rectangular dims carried, but continuity gaps flagged & CHK-02 fails.
    let strict = parse_and_convert_dask_to_extended_str(
        &doc.to_string(),
        &DaskExtendedConversionOptions::default(),
    )
    .unwrap();
    let sec = &strict.extended_model.base.cross_sections[0];
    assert_eq!(sec.depth_m.map(|v| v.value()), Some(0.006));
    assert_eq!(sec.breadth_m.map(|v| v.value()), Some(0.006));
    assert!(strict.extended_model.links.is_empty());
    assert!(strict.summary.column_story_continuity_gap_count > 0);
    assert!(strict
        .diagnostics
        .iter()
        .any(|d| d.code == "COLUMN_STORY_CONTINUITY_GAP"));
    let strict_rep = verify_extended_structural_engineering(
        &strict.extended_model,
        None,
        &VerificationEvidenceContext::default(),
    );
    assert_eq!(
        strict_rep
            .checks
            .iter()
            .find(|c| c.check_id == "CHK-02-CONNECTIVITY")
            .unwrap()
            .status,
        CheckStatus::Fail
    );

    // 2. Attempting Measured provenance on uncalibrated analytic glue links is rejected.
    let bad_opts = DaskExtendedConversionOptions {
        face_offset_joint_coupling: Some(DaskFaceOffsetJointCouplingOptions {
            stiffness_provenance: InputProvenanceStatus::Measured,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(parse_and_convert_dask_to_extended_str(&doc.to_string(), &bad_opts).is_err());

    // 3. Analytic face-offset mode with Estimated provenance splits columns, creates glue links, conserves mass, and passes CHK-02.
    let mut opts = measured_options();
    opts.face_offset_joint_coupling = Some(DaskFaceOffsetJointCouplingOptions {
        enabled: true,
        max_face_offset_m: 0.009,
        translational_stiffness_n_m: 1.0e8,
        rotational_stiffness_nm_rad: 25.0,
        stiffness_provenance: InputProvenanceStatus::Estimated,
        generate_story_diaphragms: true,
    });
    let coupled = parse_and_convert_dask_to_extended_str(&doc.to_string(), &opts).unwrap();
    assert!(coupled.summary.generated_station_node_count >= 4);
    assert!(coupled.summary.generated_glue_link_count >= 6);
    assert_eq!(coupled.summary.column_story_continuity_gap_count, 0);
    assert!(coupled.summary.mass_conservation_residual_kg < 1.0e-12);
    assert_eq!(coupled.extended_model.diaphragm_groups.len(), 2);
    assert!(coupled.provenance_records.iter().any(|p| {
        p.entity_type == "link_property"
            && p.status == InputProvenanceStatus::Estimated
            && p.critical
    }));

    let coupled_rep = verify_extended_structural_engineering(
        &coupled.extended_model,
        None,
        &VerificationEvidenceContext::default(),
    );
    assert_eq!(
        coupled_rep
            .checks
            .iter()
            .find(|c| c.check_id == "CHK-02-CONNECTIVITY")
            .unwrap()
            .status,
        CheckStatus::Pass
    );
    assert!(!coupled_rep.promotion.promoted_to_engineering_checked);

    // 4. Read-only test against real R05 model when present on disk:
    let r05_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R05\Orgu_Avlu_R05_Model.json",
    );
    if r05_path.exists() {
        let r05_opts = DaskExtendedConversionOptions {
            face_offset_joint_coupling: Some(DaskFaceOffsetJointCouplingOptions {
                enabled: true,
                max_face_offset_m: 0.009,
                translational_stiffness_n_m: 1.0e8,
                rotational_stiffness_nm_rad: 25.0,
                stiffness_provenance: InputProvenanceStatus::Estimated,
                generate_story_diaphragms: true,
            }),
            ..Default::default()
        };
        let r05_strict = parse_and_convert_dask_to_extended_file(
            r05_path,
            &DaskExtendedConversionOptions::default(),
        )
        .unwrap();
        let r05_coupled = parse_and_convert_dask_to_extended_file(r05_path, &r05_opts).unwrap();
        assert!(r05_strict.summary.column_story_continuity_gap_count > 0);
        assert!(
            r05_coupled.summary.column_story_continuity_gap_count
                < r05_strict.summary.column_story_continuity_gap_count
        );
        assert!(r05_coupled.summary.generated_glue_link_count > 100);
        assert!(r05_coupled.summary.mass_conservation_residual_kg < 1.0e-9);
    }
}
