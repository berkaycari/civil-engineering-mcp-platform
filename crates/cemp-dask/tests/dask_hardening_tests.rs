use cemp_dask::{
    apply_dask_calibration_update, build_dask_assembly_schedule, compare_dask_models,
    reconcile_dask_mass_and_stock, DaskCalibrationUpdateRequest, DaskError,
    DaskJointStiffnessOverride, DaskMassComplianceBand, DaskMassReconciliationOptions, DaskModel,
    DaskOrthotropicMaterialOverride,
};
use cemp_structural::InputProvenanceStatus;
use std::path::Path;

fn sample_synthetic_dask_json() -> &'static str {
    r#"{
      "schemaVersion": "1.4.0",
      "version": "SYN-R04",
      "projectId": "11-orgu_avlu",
      "alternativeId": "SYN-ALT",
      "scenarioId": "nominal",
      "track": "DESIGN",
      "scope": "synthetic H8 test",
      "units": { "length": "mm", "mass": "g", "angle": "deg" },
      "coordinates": { "handedness": "right", "vertical": "+Z", "origin": [0, 0, 0] },
      "provenance": { "adapter": "test", "limitations": [] },
      "levels": [
        { "id": "L00", "index": 0, "name": "Base", "zMm": 0.0 },
        { "id": "L01", "index": 1, "name": "Story 1", "zMm": 90.0 },
        { "id": "L02", "index": 2, "name": "Story 2", "zMm": 150.0 }
      ],
      "nodes": [
        { "id": "N0", "position": [-50.0, -50.0, 0.0] },
        { "id": "N1", "position": [-50.0, -50.0, 90.0] },
        { "id": "N2", "position": [-50.0, -50.0, 150.0] },
        { "id": "N3", "position": [-10.0, -50.0, 0.0] },
        { "id": "N4", "position": [-10.0, -50.0, 150.0] },
        { "id": "W0", "position": [-47.0, -50.0, 0.0] },
        { "id": "W1", "position": [-13.0, -50.0, 0.0] },
        { "id": "W2", "position": [-13.0, -50.0, 150.0] },
        { "id": "W3", "position": [-47.0, -50.0, 150.0] }
      ],
      "sections": [
        { "id": "S6", "shape": "rectangle", "breadthMm": 6.0, "depthMm": 6.0, "material": "balsa" }
      ],
      "columnLines": [
        { "id": "A-C01", "tower": "A", "partIds": ["A-C01-P01", "A-C01-P02"] }
      ],
      "parts": [
        {
          "id": "A-C01-P01", "kind": "rod", "role": "column", "tower": "A",
          "columnLineId": "A-C01", "levelRange": [0, 1], "nodeA": "N0", "nodeB": "N1",
          "sectionId": "S6", "cutLengthMm": 90.0,
          "mass": { "lowG": 0.4, "highG": 0.6, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-C01-P02", "kind": "rod", "role": "column", "tower": "A",
          "columnLineId": "A-C01", "levelRange": [1, 2], "nodeA": "N1", "nodeB": "N2",
          "sectionId": "S6", "cutLengthMm": 60.0,
          "mass": { "lowG": 0.25, "highG": 0.4, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-C02-P01", "kind": "rod", "role": "column", "tower": "A",
          "levelRange": [0, 2], "nodeA": "N3", "nodeB": "N4",
          "sectionId": "S6", "cutLengthMm": 150.0,
          "mass": { "lowG": 0.6, "highG": 1.0, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-K01-B1", "kind": "rod", "role": "beam", "tower": "A",
          "levelRange": [1, 1], "nodeA": "N1", "nodeB": "N4",
          "sectionId": "S6",
          "mass": { "lowG": 0.3, "highG": 0.5, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-WX1-1", "kind": "panel", "role": "wall", "tower": "A",
          "levelRange": [0, 2],
          "polygonNodeIds": ["W0", "W1", "W2", "W3"],
          "thicknessMm": 3.0,
          "endMemberIds": ["A-C01-P01", "A-C02-P01"],
          "stockId": "SHEET-01",
          "mass": { "lowG": 1.0, "highG": 2.0, "basis": "estimated", "recordId": "SHEET-G" }
        }
      ],
      "joints": [
        {
          "id": "J-A-C01", "kind": "column-splice",
          "nodeIds": ["N1"], "partIds": ["A-C01-P01", "A-C01-P02"],
          "adhesiveMass": { "basis": "estimated", "lowG": 0.01, "highG": 0.02 }
        }
      ],
      "stocks": [
        {
          "id": "SHEET-01", "kind": "sheet", "lengthMm": 1000.0, "widthMm": 100.0, "thicknessMm": 3.0,
          "mass": { "lowG": 36.0, "highG": 54.0, "basis": "estimated", "recordId": "SHEET-G" },
          "recordId": "SHEET-G"
        }
      ],
      "inputRecords": [
        { "id": "ROD-G", "kind": "assumption", "source": "spec", "basis": "estimated", "range": [4.3, 6.5] },
        { "id": "SHEET-G", "kind": "assumption", "source": "spec", "basis": "estimated", "range": [36.0, 54.0] }
      ],
      "wallAssemblies": [
        {
          "id": "WA-X1", "tower": "A", "partIds": ["A-WX1-1"],
          "spliceJointIds": [], "continuityBasis": "geometric-only"
        }
      ],
      "designRelations": [
        {
          "id": "REL-01", "family": "wall-end", "applicable": true,
          "purpose": "verify wall contact", "revisionReason": "baseline",
          "basis": { "kind": "rule", "reference": "§5.4.b" },
          "source": { "path": "model.json", "sha256": "abc" },
          "scope": { "partIds": ["A-WX1-1"], "columnLineIds": ["A-C01"], "jointIds": ["J-A-C01"], "levelIds": ["L00"] },
          "expected": { "minContact": 0.9 }
        }
      ]
    }"#
}

#[test]
fn design_relations_accept_dask_versioned_records_and_reject_unknown_versions() {
    let mut source: serde_json::Value = serde_json::from_str(sample_synthetic_dask_json()).unwrap();
    let legacy: DaskModel = serde_json::from_value(source.clone()).unwrap();
    let records = source["designRelations"].take();
    source["designRelations"] = serde_json::json!({"schemaVersion": 1, "records": records});
    let versioned: DaskModel = serde_json::from_value(source.clone()).unwrap();
    assert_eq!(versioned.design_relations, legacy.design_relations);

    source["designRelations"]["schemaVersion"] = serde_json::json!(2);
    let error = serde_json::from_value::<DaskModel>(source).unwrap_err();
    assert!(error
        .to_string()
        .contains("unsupported designRelations schemaVersion 2"));
}

#[test]
fn mass_envelope_covers_density_override_and_rejects_negative_reserves() {
    let model: DaskModel = serde_json::from_str(sample_synthetic_dask_json()).unwrap();
    let mut opts = DaskMassReconciliationOptions {
        measured_density_kg_m3: Some(400.0),
        ..Default::default()
    };
    let r = reconcile_dask_mass_and_stock(&model, Some(&opts)).unwrap();
    assert!(r.net_mass_high_g >= r.net_mass_nominal_g);
    assert_eq!(
        r.adhesive_and_reserves_g,
        r.joint_allowance_g + r.glue_reserve_g + r.label_allowance_g
    );
    assert!(r
        .rule_checks
        .iter()
        .any(|rule| rule.status == "ESTIMATE_WITHIN_LIMITS"));
    opts.glue_reserve_g = -1.0;
    assert!(reconcile_dask_mass_and_stock(&model, Some(&opts)).is_err());
}

#[test]
fn reconciliation_and_calibration_fail_closed_without_measured_provenance() {
    let model: DaskModel = serde_json::from_str(sample_synthetic_dask_json()).unwrap();
    let rec =
        reconcile_dask_mass_and_stock(&model, Some(&DaskMassReconciliationOptions::default()))
            .unwrap();

    assert_eq!(rec.rod_count, 4);
    assert_eq!(rec.wall_panel_count, 1);
    assert_eq!(rec.mass_provenance, InputProvenanceStatus::Estimated);
    assert_eq!(
        rec.nominal_compliance_band,
        DaskMassComplianceBand::WithinLimit
    );
    assert!(rec.stock_within_limits);
    assert_eq!(rec.design_relations_audit.total_relations, 1);
    assert!(rec.design_relations_audit.unresolved_references.is_empty());
    assert!(!rec.eligible_for_engineering_checked);
    assert_eq!(
        rec.wall_assembly_audits[0].status,
        "HUMAN_VALIDATION_REQUIRED"
    );

    // Measured orthotropic input without lab reference must be rejected cleanly.
    let bad_req = DaskCalibrationUpdateRequest {
        orthotropic_materials: [(
            "balsa".into(),
            DaskOrthotropicMaterialOverride {
                e1_pa: 3.5e9,
                e2_pa: 1.8e8,
                e3_pa: None,
                g12_pa: 2.0e8,
                g13_pa: None,
                g23_pa: None,
                nu12: 0.30,
                nu13: None,
                nu23: None,
                density_kg_m3: 160.0,
                parallel_strength_pa: None,
                perpendicular_strength_pa: None,
                shear_strength_pa: None,
                provenance: InputProvenanceStatus::Measured,
                property_provenance: None,
                source_reference: None,
            },
        )]
        .into(),
        ..Default::default()
    };
    let err = apply_dask_calibration_update(&model, None, &bad_req).unwrap_err();
    assert!(matches!(err, DaskError::InvalidValue { .. }));

    // Partial measured calibration updates cleanly while still reporting uncalibrated joints/parts.
    let ok_req = DaskCalibrationUpdateRequest {
        orthotropic_materials: [(
            "balsa".into(),
            DaskOrthotropicMaterialOverride {
                e1_pa: 3.5e9,
                e2_pa: 1.8e8,
                e3_pa: None,
                g12_pa: 2.0e8,
                g13_pa: None,
                g23_pa: None,
                nu12: 0.30,
                nu13: None,
                nu23: None,
                density_kg_m3: 165.0,
                parallel_strength_pa: None,
                perpendicular_strength_pa: None,
                shear_strength_pa: None,
                provenance: InputProvenanceStatus::Measured,
                property_provenance: None,
                source_reference: Some("LAB-COUPON-2026-11".into()),
            },
        )]
        .into(),
        joint_stiffness_overrides: [(
            "J-A-C01".into(),
            DaskJointStiffnessOverride {
                rotational_stiffness_nm_rad: 42.0,
                axial_translational_stiffness_n_m: Some(1.5e6),
                provenance: InputProvenanceStatus::Measured,
                source_reference: Some("JOINT-RIG-01".into()),
            },
        )]
        .into(),
        lab_source_reference: Some("LAB-COUPON-2026-11".into()),
        ..Default::default()
    };
    let cal = apply_dask_calibration_update(&model, None, &ok_req).unwrap();
    assert_eq!(cal.provenance_summary.measured_material_count, 1);
    assert_eq!(cal.provenance_summary.measured_joint_stiffness_count, 1);
    assert!(
        !cal.provenance_summary
            .eligible_for_engineering_checked_when_live_solved
    );
}

#[test]
fn assembly_schedule_and_model_comparison_work_on_synthetic_and_real_r04_read_only() {
    let base: DaskModel = serde_json::from_str(sample_synthetic_dask_json()).unwrap();
    let sched = build_dask_assembly_schedule(&base, None).unwrap();
    assert_eq!(sched.dask_part_count, 5);
    assert!(sched.total_duration_seconds > 0);
    assert!(!sched.critical_path_activity_ids.is_empty());
    assert!(sched.schedule_model.validate().is_valid);

    // Relocate wall W0..W3 -> W0' in a candidate clone and compare.
    let mut cand = base.clone();
    cand.version = "SYN-R05".into();
    for n in &mut cand.nodes {
        if n.id.starts_with('W') {
            n.position[1] = -25.0;
        }
    }
    let diff = compare_dask_models(&base, &cand).unwrap();
    assert_eq!(diff.moved_or_changed_walls.len(), 1);
    assert_eq!(diff.moved_or_changed_walls[0].element_id, "A-WX1-1");

    // Read-only test on real R04 1,139-part DASK model when present on disk.
    let r04_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R04\Orgu_Avlu_R04_Model.json",
    );
    if r04_path.exists() {
        let raw = std::fs::read_to_string(r04_path).unwrap();
        let r04: DaskModel = serde_json::from_str(&raw).unwrap();
        let r04_rec = reconcile_dask_mass_and_stock(&r04, None).unwrap();
        assert_eq!(
            r04_rec.rod_count + r04_rec.wall_panel_count + r04_rec.gusset_panel_count,
            1139
        );
        assert!(r04_rec.net_mass_nominal_g > 100.0);

        let r04_sched = build_dask_assembly_schedule(&r04, None).unwrap();
        assert_eq!(r04_sched.dask_part_count, 1139);
        assert!(r04_sched.schedule_model.validate().is_valid);
        assert!(r04_sched.total_duration_seconds > 0);
    }
}
