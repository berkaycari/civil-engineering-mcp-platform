use cemp_dask::{
    grams_to_kilograms, gravity_g_to_mps2, mm_to_meters, parse_and_convert_dask_file,
    parse_and_convert_dask_str, parse_unit_with_dimension, rectangular_section_mm_to_si,
    validate_dask_model, ConversionCompleteness, DaskEntityIdMap, DaskEntityKind, DaskError,
    DaskModel, DaskSchemaVersion, EntityDispositionStatus,
};
use cemp_structural::{InputProvenanceStatus, MemberType, UnsupportedEntityKind};
use cemp_units::{Dimension, EngineeringUnit, STANDARD_GRAVITY_M_S2};
use serde_json::json;
use std::path::Path;

fn minimal_1_0_json(extra_sections: &str) -> String {
    format!(
        r##"{{
  "schemaVersion": "1.0.0",
  "version": "1",
  "projectId": "DASK-TEST",
  "alternativeId": "ALT1",
  "scenarioId": "S01",
  "track": "test",
  "scope": "Synthetic 1.0 test",
  "units": {{ "length": "mm", "mass": "g", "angle": "deg" }},
  "coordinates": {{ "handedness": "right", "vertical": "+Z", "origin": [0, 0, 0], "datum": "test" }},
  "provenance": {{
    "adapter": "test-adapter",
    "source": "unit-test",
    "date": "2026-11-13",
    "limitations": ["Synthetic unit fixture"]
  }},
  "levels": [
    {{ "id": "L0", "index": 0, "name": "Base", "zMm": 0, "axisZMm": 0 }},
    {{ "id": "L1", "index": 1, "name": "Top", "zMm": 100, "axisZMm": 100 }}
  ],
  "nodes": [
    {{ "id": "N1", "position": [0, 0, 0] }},
    {{ "id": "N2", "position": [0, 0, 100] }},
    {{ "id": "N3", "position": [100, 0, 0] }},
    {{ "id": "N4", "position": [100, 0, 100] }}
  ],
  "sections": [
    {{ "id": "S6", "shape": "rectangle", "breadthMm": 6, "depthMm": 6, "material": "balsa" }}
  ],
  "columnLines": [
    {{ "id": "CL1", "tower": "A", "partIds": ["P-COL-1"] }}
  ],
  "parts": [
    {{
      "id": "P-COL-1",
      "kind": "rod",
      "role": "column",
      "tower": "A",
      "columnLineId": "CL1",
      "levelRange": [0, 1],
      "nodeA": "N1",
      "nodeB": "N2",
      "sectionId": "S6",
      "sectionRotationDeg": 90,
      "endA": {{ "jointId": null, "cutPlane": {{ "point": [0, 0, 0], "normal": [0, 0, 1] }} }},
      "endB": {{ "jointId": "J1", "cutPlane": {{ "point": [0, 0, 100], "normal": [0, 0, 1] }} }},
      "cutLengthMm": 100,
      "stockId": "ST1",
      "mass": {{ "lowG": 0.5, "highG": 0.8, "basis": "estimated", "recordId": "REC-G" }},
      "displayColor": "#bd985e",
      "note": "column rod"
    }},
    {{
      "id": "P-WALL-1",
      "kind": "panel",
      "role": "wall",
      "tower": "A",
      "levelRange": [0, 1],
      "polygonNodeIds": ["N1", "N3", "N4", "N2"],
      "thicknessMm": 3,
      "localAxes": {{ "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] }},
      "grainDirection": [0, 0, 1],
      "endMemberIds": ["P-COL-1"],
      "connectionEdges": [{{ "edgeIndex": 3, "jointId": "J1" }}],
      "stockId": "ST2",
      "mass": {{ "lowG": 1.2, "highG": 1.5, "basis": "measured", "recordId": "REC-G" }},
      "displayColor": "#aabbcc",
      "note": "wall panel"
    }},
    {{
      "id": "P-GUSSET-1",
      "kind": "panel",
      "role": "gusset",
      "tower": "A",
      "levelRange": [0, 1],
      "polygonNodeIds": ["N1", "N2", "N3"],
      "thicknessMm": 3,
      "localAxes": {{ "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] }},
      "grainDirection": [0, 0, 1],
      "endMemberIds": ["P-COL-1"],
      "connectionEdges": [],
      "stockId": "ST2",
      "mass": {{ "lowG": null, "highG": null, "basis": "unknown", "recordId": null }},
      "displayColor": "#112233",
      "note": "gusset",
      "jointId": "J1",
      "side": "positive"
    }}
  ],
  "joints": [
    {{
      "id": "J1",
      "kind": "panel-edge",
      "nodeIds": ["N1", "N2"],
      "partIds": ["P-COL-1", "P-WALL-1"],
      "behaviorRecordIds": [],
      "adhesiveMass": {{ "lowG": 0.1, "highG": 0.2, "basis": "assumed", "recordId": null }},
      "detail": "adhesive panel edge"
    }}
  ],
  "stocks": [
    {{
      "id": "ST1",
      "kind": "rod",
      "lengthMm": 1000,
      "widthMm": 6,
      "thicknessMm": 6,
      "mass": {{ "lowG": 4.0, "highG": 6.0, "basis": "estimated", "recordId": "REC-G" }},
      "recordId": "REC-G"
    }},
    {{
      "id": "ST2",
      "kind": "sheet",
      "lengthMm": 1000,
      "widthMm": 100,
      "thicknessMm": 3,
      "mass": {{ "lowG": 30.0, "highG": 45.0, "basis": "estimated", "recordId": "REC-G" }},
      "recordId": "REC-G"
    }}
  ],
  "inputRecords": [
    {{
      "id": "REC-G",
      "kind": "measurement",
      "source": "Scale balance batch-1",
      "date": "2026-11-10",
      "unit": "g",
      "value": 5.1,
      "range": [4.0, 6.0],
      "basis": "measured"
    }}
  ],
  "analysisSegments": []
  {extra_sections}
}}"##
    )
}

#[test]
fn test_parses_all_engineering_v1_schema_versions_1_0_to_1_4() {
    // 1.0.0
    let out10 = parse_and_convert_dask_str(&minimal_1_0_json("")).unwrap();
    assert_eq!(
        out10.intermediate_model.source_schema_version,
        DaskSchemaVersion::V1_0
    );
    assert_eq!(out10.completeness, ConversionCompleteness::Partial);
    // Panels and gussets must NOT be forced into 1D StructuralModel members!
    assert_eq!(out10.partial_structural_model.members.len(), 1);
    assert_eq!(
        out10.partial_structural_model.members[0].member_type,
        MemberType::Column
    );
    assert_eq!(out10.inventory.wall_panel_count, 1);
    assert_eq!(out10.inventory.gusset_count, 1);

    // 1.1.0 (+ floorPlates)
    let j11 = minimal_1_0_json(
        r#",
  "floorPlates": [
    {
      "id": "FP1",
      "levelId": "L1",
      "role": "tower",
      "groupId": "A",
      "polygonNodeIds": ["N1", "N3", "N4", "N2"],
      "boundaryMemberIds": ["P-COL-1"],
      "boundaryBasis": "beam-axis",
      "checks": {
        "framing": { "status": "unknown", "recordId": null }
      }
    }
  ]"#,
    )
    .replace(r#""schemaVersion": "1.0.0""#, r#""schemaVersion": "1.1.0""#);
    let out11 = parse_and_convert_dask_str(&j11).unwrap();
    assert_eq!(
        out11.intermediate_model.source_schema_version,
        DaskSchemaVersion::V1_1
    );
    assert_eq!(out11.inventory.floor_plate_count, 1);

    // 1.2.0 (+ geometryDetails)
    let j12 = minimal_1_0_json(
        r#",
  "floorPlates": [
    {
      "id": "FP1",
      "levelId": "L1",
      "role": "tower",
      "groupId": "A",
      "polygonNodeIds": ["N1", "N3", "N4", "N2"],
      "boundaryMemberIds": ["P-COL-1"],
      "boundaryBasis": "outer-face",
      "checks": {}
    }
  ],
  "geometryDetails": {
    "coverage": { "gussets": "complete", "panels": "complete", "hardware": "complete", "bridges": "complete", "openings": "complete" },
    "hardware": [
      {
        "id": "HW-ROOF",
        "role": "roof-ply",
        "tower": "A",
        "levelId": "L1",
        "center": [50, 0, 100],
        "sizeMm": [100, 100, 8],
        "axes": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
      }
    ],
    "bridges": [
      { "id": "BR1", "fromLevelId": "L0", "toLevelId": "L1", "partIds": ["P-COL-1"] }
    ],
    "openings": [
      { "id": "OP1", "floorPlateId": "FP1", "a": [10, 0, 0], "b": [50, 0, 0], "heightMm": 40 }
    ]
  }"#,
    )
    .replace(r#""schemaVersion": "1.0.0""#, r#""schemaVersion": "1.2.0""#);
    let out12 = parse_and_convert_dask_str(&j12).unwrap();
    assert_eq!(
        out12.intermediate_model.source_schema_version,
        DaskSchemaVersion::V1_2
    );
    assert_eq!(out12.inventory.hardware_count, 1);
    assert_eq!(out12.inventory.opening_count, 1);
    assert_eq!(out12.inventory.bridge_count, 1);

    // 1.3.0 (+ wallAssemblies, drawing)
    let j13 = minimal_1_0_json(
        r#",
  "wallAssemblies": [
    {
      "id": "WA1",
      "tower": "A",
      "partIds": ["P-WALL-1"],
      "spliceJointIds": ["J1"],
      "continuityBasis": "geometric-only",
      "jointApproval": null
    }
  ],
  "drawing": {
    "gridAxes": [{ "id": "AX1", "label": "A1", "direction": "X", "positionMm": 0, "tower": "A" }],
    "sections": [],
    "details": []
  }"#,
    )
    .replace(r#""schemaVersion": "1.0.0""#, r#""schemaVersion": "1.3.0""#);
    let out13 = parse_and_convert_dask_str(&j13).unwrap();
    assert_eq!(
        out13.intermediate_model.source_schema_version,
        DaskSchemaVersion::V1_3
    );
    assert_eq!(out13.inventory.wall_assembly_count, 1);

    // 1.4.0 (+ designRelations)
    let j14 = minimal_1_0_json(
        r#",
  "designRelations": [
    {
      "id": "DR1",
      "family": "wall-frame",
      "applicable": true,
      "purpose": "Wall to column connectivity",
      "revisionReason": "Baseline",
      "basis": { "kind": "specification", "reference": "§5.4.b" },
      "source": { "path": "rules.json", "sha256": "0000000000000000000000000000000000000000000000000000000000000000" },
      "scope": { "partIds": ["P-WALL-1"], "columnLineIds": ["CL1"], "jointIds": ["J1"], "levelIds": ["L1"] },
      "expected": { "toleranceMm": 1.0 }
    }
  ]"#,
    )
    .replace(r#""schemaVersion": "1.0.0""#, r#""schemaVersion": "1.4.0""#);
    let out14 = parse_and_convert_dask_str(&j14).unwrap();
    assert_eq!(
        out14.intermediate_model.source_schema_version,
        DaskSchemaVersion::V1_4
    );
    assert_eq!(out14.inventory.design_relation_count, 1);
}

#[test]
fn test_deterministic_and_reversible_entity_id_map() {
    // Same model with permuted nodes/parts arrays must produce identical CEMP IDs
    // and strict bijection in DaskEntityIdMap.
    let a = parse_and_convert_dask_str(&minimal_1_0_json("")).unwrap();

    let mut v: serde_json::Value = serde_json::from_str(&minimal_1_0_json("")).unwrap();
    v["nodes"].as_array_mut().unwrap().reverse();
    v["parts"].as_array_mut().unwrap().reverse();
    let permuted = serde_json::to_string(&v).unwrap();
    let b = parse_and_convert_dask_str(&permuted).unwrap();

    assert_eq!(
        a.entity_id_map.canonical_sha256().unwrap(),
        b.entity_id_map.canonical_sha256().unwrap()
    );

    for entry in a.entity_id_map.entries() {
        assert_eq!(
            a.entity_id_map.get_cemp_id(entry.kind, &entry.dask_id),
            Some(entry.cemp_id)
        );
        assert_eq!(
            a.entity_id_map.get_dask_id(entry.kind, entry.cemp_id),
            Some(entry.dask_id.as_str())
        );
    }

    // Serialize/deserialize round-trip + reindex preserves bijective lookup
    let serialized = serde_json::to_string(&a.entity_id_map).unwrap();
    let mut restored: DaskEntityIdMap = serde_json::from_str(&serialized).unwrap();
    restored.reindex().unwrap();
    let cid = restored
        .get_cemp_id(DaskEntityKind::RodPart, "P-COL-1")
        .unwrap();
    assert_eq!(
        restored.get_dask_id(DaskEntityKind::RodPart, cid),
        Some("P-COL-1")
    );
}

#[test]
fn test_unit_conversions_and_invalid_unit_rejection() {
    assert!((mm_to_meters(250.0, "len").unwrap().value() - 0.25).abs() < 1e-12);
    assert!((grams_to_kilograms(42.5, "mass").unwrap().value() - 0.0425).abs() < 1e-12);
    assert!(
        (gravity_g_to_mps2(0.35, "kyh").unwrap().value() - 0.35 * STANDARD_GRAVITY_M_S2).abs()
            < 1e-12
    );

    let (area, iy, iz, _j) = rectangular_section_mm_to_si(6.0, 6.0, "S6").unwrap();
    assert!((area.value() - 36e-6).abs() < 1e-12);
    assert!((iy.value() - 1.08e-10).abs() < 1e-18);
    assert!((iz.value() - 1.08e-10).abs() < 1e-18);

    // Explicit dimension scoping prevents mass "g" vs acceleration "g" mixup
    assert_eq!(
        parse_unit_with_dimension("g", Dimension::Mass, "mass").unwrap(),
        EngineeringUnit::G
    );
    assert_eq!(
        parse_unit_with_dimension("g", Dimension::Acceleration, "accel").unwrap(),
        EngineeringUnit::StandardGravityG
    );
    assert!(parse_unit_with_dimension("mm", Dimension::Mass, "bad").is_err());
    assert!(parse_unit_with_dimension("kg", Dimension::Acceleration, "bad").is_err());

    // Wrong root units in DASK JSON must be rejected
    let bad_units = minimal_1_0_json("").replace(r#""length": "mm""#, r#""length": "cm""#);
    assert!(matches!(
        parse_and_convert_dask_str(&bad_units),
        Err(DaskError::InvalidUnits {
            field: "units.length",
            ..
        })
    ));
    let bad_mass = minimal_1_0_json("").replace(r#""mass": "g""#, r#""mass": "kg""#);
    assert!(matches!(
        parse_and_convert_dask_str(&bad_mass),
        Err(DaskError::InvalidUnits {
            field: "units.mass",
            ..
        })
    ));
}

#[test]
fn test_rejects_missing_or_unsupported_schema_missing_refs_invalid_ids_and_nan() {
    // Unsupported schema version
    let bad_ver =
        minimal_1_0_json("").replace(r#""schemaVersion": "1.0.0""#, r#""schemaVersion": "2.0.0""#);
    assert!(matches!(
        parse_and_convert_dask_str(&bad_ver),
        Err(DaskError::UnsupportedSchemaVersion { .. })
    ));

    // Missing schemaVersion
    let mut v: serde_json::Value = serde_json::from_str(&minimal_1_0_json("")).unwrap();
    v.as_object_mut().unwrap().remove("schemaVersion");
    assert!(matches!(
        parse_and_convert_dask_str(&v.to_string()),
        Err(DaskError::MissingSchemaVersion)
    ));

    // Dangling node reference
    let bad_ref = minimal_1_0_json("").replace(r#""nodeB": "N2""#, r#""nodeB": "NON_EXISTENT""#);
    assert!(matches!(
        parse_and_convert_dask_str(&bad_ref),
        Err(DaskError::MissingReference { target: "node", .. })
    ));

    // Empty ID
    let empty_id = minimal_1_0_json("").replace(r#""id": "N4""#, r#""id": "   ""#);
    assert!(matches!(
        parse_and_convert_dask_str(&empty_id),
        Err(DaskError::EmptyId { entity: "node" })
    ));

    // Duplicate ID
    let dup_id = minimal_1_0_json("").replace(r#""id": "N4""#, r#""id": "N3""#);
    assert!(matches!(
        parse_and_convert_dask_str(&dup_id),
        Err(DaskError::DuplicateId { entity: "node", .. })
    ));

    // Programmatic NaN rejection in validation
    let mut model: DaskModel = serde_json::from_str(&minimal_1_0_json("")).unwrap();
    model.nodes[0].position[2] = f64::NAN;
    assert!(matches!(
        validate_dask_model(&model),
        Err(DaskError::NonFiniteValue { entity: "node", .. })
    ));
}

#[test]
fn test_unknown_fields_provenance_and_unsupported_notices_preserved() {
    let mut v: serde_json::Value = serde_json::from_str(&minimal_1_0_json("")).unwrap();
    v["customExperimentalMeta"] = json!({ "flag": true, "note": "keep me" });
    v["parts"][0]["customRodTag"] = json!("axial-test-7");

    let out = parse_and_convert_dask_str(&v.to_string()).unwrap();

    // Unknown fields preserved in intermediate model + flagged in diagnostics
    assert_eq!(
        out.intermediate_model.extra_root_fields["customExperimentalMeta"]["flag"],
        json!(true)
    );
    assert_eq!(
        out.intermediate_model.rods[0].extra_fields["customRodTag"],
        json!("axial-test-7")
    );
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == "UNKNOWN_EXTRA_FIELD_PRESERVED"
            && d.message.contains("customExperimentalMeta")));
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == "UNKNOWN_EXTRA_FIELD_PRESERVED" && d.message.contains("customRodTag")));

    // Unsupported entities clearly flagged via M6.6 UnsupportedEntityNotice
    assert!(out
        .unsupported_notices
        .iter()
        .any(|n| n.kind == UnsupportedEntityKind::Panel2D
            && n.entity_id.as_deref() == Some("P-WALL-1")));
    assert!(out
        .unsupported_notices
        .iter()
        .any(|n| n.kind == UnsupportedEntityKind::GussetPlate
            && n.entity_id.as_deref() == Some("P-GUSSET-1")));
    assert!(out
        .unsupported_notices
        .iter()
        .any(|n| n.kind == UnsupportedEntityKind::NonLinearSupportOrHinge
            && n.entity_id.as_deref() == Some("J1")));

    // Provenance records preserve Measured/Estimated/Assumed/Unknown accurately
    assert!(out
        .provenance_records
        .iter()
        .any(|p| p.status == InputProvenanceStatus::Unknown
            && p.property_name.contains("elastic_modulus")));
    assert!(out
        .provenance_records
        .iter()
        .any(|p| p.status == InputProvenanceStatus::Measured
            && p.source_reference
                .as_deref()
                .unwrap_or("")
                .contains("REC-G")));
    assert!(out
        .provenance_records
        .iter()
        .any(|p| p.status == InputProvenanceStatus::Assumed
            && p.source_reference.as_deref() == Some("dask:joint:J1")));

    // Non-convertible panels-only model reports ConversionCompleteness::Unsupported (never Complete/Partial)
    let mut no_rods: serde_json::Value = serde_json::from_str(&minimal_1_0_json("")).unwrap();
    no_rods["columnLines"] = json!([]);
    no_rods["parts"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["kind"] == "panel");
    // Update references inside panels/joints so referential check passes cleanly
    no_rods["parts"][0]["endMemberIds"] = json!([]);
    no_rods["parts"][1]["endMemberIds"] = json!([]);
    no_rods["joints"][0]["partIds"] = json!(["P-WALL-1"]);
    let out_panels_only = parse_and_convert_dask_str(&no_rods.to_string()).unwrap();
    assert_eq!(
        out_panels_only.completeness,
        ConversionCompleteness::Unsupported
    );
    assert_eq!(out_panels_only.partial_structural_model.members.len(), 0);
}

#[test]
fn test_real_dask_workspace_models_r04_r02_panel_sim_when_present() {
    let dask_root = Path::new(r"C:\Users\Berkay\Desktop\dask yarışma");
    let targets = [
        (
            "02_Gelistirme/06_Simulasyon_Laboratuvari/S01/PANEL-SIM_Model.json",
            DaskSchemaVersion::V1_0,
        ),
        (
            "02_Gelistirme/10_Ikili_Yarik/R02/Ikili_Yarik_R02_Model.json",
            DaskSchemaVersion::V1_2,
        ),
        (
            "02_Gelistirme/12_Orgu_Avlu/R04/Orgu_Avlu_R04_Model.json",
            DaskSchemaVersion::V1_3,
        ),
    ];

    for (rel, expected_ver) in targets {
        let full = dask_root.join(rel);
        if !full.exists() {
            // Optional local workspace validation; never fail on CI runners without external repo
            continue;
        }
        let out = parse_and_convert_dask_file(&full).expect(rel);
        println!(
            "DASK MODEL {}: schema={:?}, completeness={:?}, nodes={}, lines={}, members={}, materials={}, sections={}, complete={}, partial={}, unsupported={}, provenance={}, notices={}, diagnostics={}, inv={:?}",
            rel,
            out.intermediate_model.source_schema_version,
            out.completeness,
            out.partial_structural_model.nodes.len(),
            out.partial_structural_model.lines.len(),
            out.partial_structural_model.members.len(),
            out.partial_structural_model.materials.len(),
            out.partial_structural_model.cross_sections.len(),
            out.inventory.complete_entity_count,
            out.inventory.partial_entity_count,
            out.inventory.unsupported_entity_count,
            out.provenance_records.len(),
            out.unsupported_notices.len(),
            out.diagnostics.len(),
            out.inventory
        );
        assert_eq!(out.intermediate_model.source_schema_version, expected_ver);
        assert_eq!(out.completeness, ConversionCompleteness::Partial);
        assert_eq!(
            out.partial_structural_model.members.len(),
            out.inventory.rod_count
        );
        assert!(out
            .entity_dispositions
            .iter()
            .filter(|e| e.entity_kind == DaskEntityKind::PanelWallPart)
            .all(|e| e.status == EntityDispositionStatus::Unsupported));
        // Spot-check Orgu_Avlu_R04 exact counts
        if rel.ends_with("Orgu_Avlu_R04_Model.json") {
            assert_eq!(out.inventory.level_count, 21);
            assert_eq!(out.inventory.node_count, 2758);
            assert_eq!(out.inventory.rod_count, 1067);
            assert_eq!(out.inventory.wall_panel_count, 16);
            assert_eq!(out.inventory.gusset_count, 56);
            assert_eq!(out.inventory.wall_assembly_count, 8);
            assert_eq!(out.inventory.floor_plate_count, 44);
            assert_eq!(out.inventory.joint_count, 2258);
            assert_eq!(out.inventory.hardware_count, 16);
            assert_eq!(out.inventory.bridge_count, 3);
            assert_eq!(out.inventory.opening_count, 80);
            assert_eq!(out.inventory.stock_count, 110);
            assert_eq!(out.inventory.input_record_count, 2);
        }
    }
}
