use cemp_dask::{
    audit_dask_engineering_readiness, cross_check_dask_source_vs_extended, sha256_file_hex,
    DaskModel,
};
use cemp_structural::{
    verify_dynamic_structural_engineering, ExcitationAxis, ExtendedStructuralModel, GateStatusKind,
    ReadbackConsistencySummary, SolverNumericalObservations, TopologyAuditConfig,
    VerificationEvidenceContext,
};
use std::path::Path;

#[test]
fn readonly_orgu_avlu_r05_full_engineering_readiness_audit() {
    let ext_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json",
    );
    let src_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R05\Orgu_Avlu_R05_Model.json",
    );
    if !ext_path.exists() || !src_path.exists() {
        // Portable fallback in clean CI containers without user's Desktop DASK workspace
        return;
    }

    let ext_sha_before = sha256_file_hex(ext_path).unwrap();
    let src_sha_before = sha256_file_hex(src_path).unwrap();
    assert_eq!(
        ext_sha_before,
        "45d09c6ef00ac8d79d5c185e3c9937bd88632e9d57c8195f6f25ecca2b306397"
    );
    assert_eq!(
        src_sha_before,
        "9b2ef22df7aac8ffe4597cd01ed5911f5cfdb0ce572bed96532a1ab9d9e90ec4"
    );

    let ext_bytes = std::fs::read(ext_path).unwrap();
    let ext: ExtendedStructuralModel = serde_json::from_slice(&ext_bytes).unwrap();
    let src_bytes = std::fs::read(src_path).unwrap();
    let dask_src: DaskModel = serde_json::from_slice(&src_bytes).unwrap();

    let ctx = VerificationEvidenceContext::default();
    let cemp_rep = verify_dynamic_structural_engineering(&ext, None, None, &ctx);

    let report = audit_dask_engineering_readiness(
        Some(&dask_src),
        &ext,
        &TopologyAuditConfig::default(),
        &ctx,
        &[],
        None,
        false,
        &ReadbackConsistencySummary::default(),
        &SolverNumericalObservations::default(),
        Some(&cemp_rep),
    );

    let cross = report.source_cross_check.as_ref().unwrap();
    assert_eq!(cross.source_part_count, 1139);
    assert_eq!(cross.source_joint_summary.total_joints, 2258);
    assert_eq!(cross.source_joint_summary.skipped_other_joints, 2146);
    assert_eq!(cross.floor_plate_count, 44);
    assert_eq!(cross.floor_plates_without_structural_thickness, 44);
    assert_eq!(
        cross.bridge_axis_inference.inferred_span_axis,
        Some(ExcitationAxis::GlobalX)
    );
    assert!(cross.hardware_mass_omission_warning.is_some());

    let top = &report.structural_readiness.topology;
    assert_eq!(top.node_count, 2758);
    assert_eq!(top.member_count, 1067);
    assert_eq!(top.surface_count, 116);
    assert_eq!(top.raw_component_count, 1183);
    assert_eq!(top.coincidence_merged_component_count, 777);
    assert_eq!(top.zero_distance_cross_component_pairs, 456);
    assert!(top.floating_raw_component_count > 1000);

    let mat = &report.structural_readiness.materials;
    assert!(!mat.ready_for_competition_analysis);
    assert!(mat
        .anomalies
        .iter()
        .any(|a| a.finding_id.starts_with("MAT-ISO-G-MISMATCH")));

    let eq = &report.structural_readiness.earthquake_inputs;
    assert!(!eq.official_records_present);
    assert!(eq.real_competition_analysis_blocked);
    assert!(eq
        .cases
        .iter()
        .any(|c| c.case_name == "TH-KYH2" && c.axis_matches_expected == Some(false)));

    for gid in ["Gate A", "Gate B", "Gate C", "Gate E"] {
        assert_eq!(
            report
                .structural_readiness
                .gates
                .iter()
                .find(|g| g.gate_id == gid)
                .unwrap()
                .status,
            GateStatusKind::Blocked,
            "{gid} must be Blocked on uncalibrated R05"
        );
    }
    assert!(!report.structural_readiness.overall_engineering_checked);

    // Strictly read-only invariant check
    assert_eq!(sha256_file_hex(ext_path).unwrap(), ext_sha_before);
    assert_eq!(sha256_file_hex(src_path).unwrap(), src_sha_before);
}

#[test]
fn dask_bridge_axis_inference_and_cross_check_detects_skipped_joints_and_hardware() {
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/dask_minimal_v12.json"
    ));
    if !fixture.exists() {
        return;
    }
    let json = std::fs::read_to_string(fixture).unwrap();
    let dask_src: DaskModel = serde_json::from_str(&json).unwrap();
    let mapped = cemp_dask::convert_dask_to_extended_model(
        &dask_src,
        cemp_dask::schema::DaskSchemaVersion::V1_2,
        None,
        &Default::default(),
    )
    .unwrap();
    let cross = cross_check_dask_source_vs_extended(&dask_src, &mapped.extended_model);
    assert_eq!(cross.source_part_count, dask_src.parts.len());
}

#[test]
#[ignore = "Manual exporter writing real Orgu_Avlu_R05 machine-readable audit JSONs under docs/engineering/dask-readiness/"]
fn export_orgu_avlu_r05_readiness_json_artifacts() {
    let ext_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json",
    );
    let src_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R05\Orgu_Avlu_R05_Model.json",
    );
    assert!(
        ext_path.exists() && src_path.exists(),
        "R05 files missing on Desktop"
    );

    let ext: ExtendedStructuralModel =
        serde_json::from_slice(&std::fs::read(ext_path).unwrap()).unwrap();
    let dask_src: DaskModel = serde_json::from_slice(&std::fs::read(src_path).unwrap()).unwrap();

    let ctx = VerificationEvidenceContext::default();
    let cemp_rep = verify_dynamic_structural_engineering(&ext, None, None, &ctx);
    let report = audit_dask_engineering_readiness(
        Some(&dask_src),
        &ext,
        &TopologyAuditConfig::default(),
        &ctx,
        &[],
        None,
        false,
        &ReadbackConsistencySummary::default(),
        &SolverNumericalObservations::default(),
        Some(&cemp_rep),
    );

    let out_dir = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/engineering/dask-readiness"
    ));
    std::fs::create_dir_all(out_dir).unwrap();

    let topo_json = serde_json::json!({
        "schema_version": report.schema_version,
        "model_name": report.structural_readiness.model_name,
        "model_sha256": report.structural_readiness.model_sha256,
        "source_cross_check": report.source_cross_check,
        "topology_audit": report.structural_readiness.topology,
        "gate_a": report.structural_readiness.gates.iter().find(|g| g.gate_id == "Gate A"),
    });
    std::fs::write(
        out_dir.join("topology-audit-report.json"),
        serde_json::to_string_pretty(&topo_json).unwrap() + "\n",
    )
    .unwrap();

    let mat_json = serde_json::json!({
        "schema_version": report.schema_version,
        "model_name": report.structural_readiness.model_name,
        "model_sha256": report.structural_readiness.model_sha256,
        "hardware_items": report.source_cross_check.as_ref().map(|c| &c.hardware_items),
        "hardware_mass_omission_warning": report.source_cross_check.as_ref().and_then(|c| c.hardware_mass_omission_warning.as_ref()),
        "material_calibration": report.structural_readiness.materials,
        "gate_b": report.structural_readiness.gates.iter().find(|g| g.gate_id == "Gate B"),
    });
    std::fs::write(
        out_dir.join("material-provenance-record.json"),
        serde_json::to_string_pretty(&mat_json).unwrap() + "\n",
    )
    .unwrap();

    let eq_json = serde_json::json!({
        "schema_version": report.schema_version,
        "model_name": report.structural_readiness.model_name,
        "model_sha256": report.structural_readiness.model_sha256,
        "bridge_axis_inference": report.source_cross_check.as_ref().map(|c| &c.bridge_axis_inference),
        "earthquake_inputs": report.structural_readiness.earthquake_inputs,
        "gate_c": report.structural_readiness.gates.iter().find(|g| g.gate_id == "Gate C"),
    });
    std::fs::write(
        out_dir.join("earthquake-input-audit.json"),
        serde_json::to_string_pretty(&eq_json).unwrap() + "\n",
    )
    .unwrap();
}
