use cemp_structural::{
    assess_interchange_route, diff_sap2000_snapshots, Sap2000ExchangeFormat,
    Sap2000FileDependencyRef, Sap2000FileRevisionError, Sap2000ModelFileRecord,
    Sap2000SemanticSnapshot, Sap2000UnitPreset, StagedPublicationState,
    StagedPublicationStateMachine,
};
use std::collections::BTreeMap;

fn base_snapshot(sha: &str) -> Sap2000SemanticSnapshot {
    let mut joints = BTreeMap::new();
    joints.insert("J1".to_string(), [0.0, 0.0, 0.0]);
    joints.insert("J2".to_string(), [0.0, 0.0, 3.0]);

    let mut frames = BTreeMap::new();
    frames.insert("F1".to_string(), "W12X26".to_string());

    let mut loads = BTreeMap::new();
    loads.insert("F1:DEAD".to_string(), "10.0 kN/m".to_string());

    let mut unmanaged = BTreeMap::new();
    unmanaged.insert("TENDON_T1".to_string(), "PostTension-ProfileA".to_string());

    Sap2000SemanticSnapshot {
        project_id: "PRJ-01".to_string(),
        revision_id: "R01".to_string(),
        source_sha256: sha.to_string(),
        unit_preset: Sap2000UnitPreset::KnMeterC,
        joint_coords: joints,
        frame_assignments: frames,
        area_assignments: BTreeMap::new(),
        load_assignments: loads,
        table_revisions: BTreeMap::new(),
        mesh_signature: "mesh-v1".to_string(),
        unmanaged_attributes: unmanaged,
        existing_result_cases: vec!["DEAD".to_string(), "MODAL".to_string()],
    }
}

#[test]
fn sap_h2_rejects_missing_input_unknown_version_and_unauthorized_overwrite() {
    let valid = Sap2000ModelFileRecord {
        project_id: "PRJ-01".to_string(),
        revision_id: "R01".to_string(),
        format: Sap2000ExchangeFormat::Sdb,
        source_path: r"C:\input\model.sdb".to_string(),
        retained_clone_path: r"C:\work\clone_model.sdb".to_string(),
        destination_path: r"C:\out\model_rev2.sdb".to_string(),
        overwrite_authorized: false,
        source_build: "26.2.0.3006".to_string(),
        source_sha256: "a".repeat(64),
        capabilities: vec!["static".to_string()],
        external_dependencies: vec![Sap2000FileDependencyRef {
            kind: "TimeHistoryAccelerogram".to_string(),
            path: r"C:\input\elcentro.th".to_string(),
            sha256: Some("b".repeat(64)),
            present_on_disk: true,
        }],
    };
    valid
        .validate_open_and_clone()
        .expect("valid clone record must pass");

    let mut missing_dep = valid.clone();
    missing_dep.external_dependencies[0].present_on_disk = false;
    assert!(matches!(
        missing_dep.validate_open_and_clone(),
        Err(Sap2000FileRevisionError::MissingReferencedInput { .. })
    ));

    let mut old_ver = valid.clone();
    old_ver.source_build = "18.0.0.0".to_string();
    assert!(matches!(
        old_ver.validate_open_and_clone(),
        Err(Sap2000FileRevisionError::UnknownFileVersion { .. })
    ));

    let mut overwrite_src = valid;
    overwrite_src.destination_path = overwrite_src.source_path.clone();
    assert!(matches!(
        overwrite_src.validate_open_and_clone(),
        Err(Sap2000FileRevisionError::OverwriteNotAuthorized { .. })
    ));
}

#[test]
fn sap_h2_semantic_diff_detects_edits_and_invalidates_prior_results_safely() {
    let before = base_snapshot(&"a".repeat(64));
    let mut after = base_snapshot(&"b".repeat(64));
    after.revision_id = "R02".to_string();
    after
        .load_assignments
        .insert("F1:DEAD".to_string(), "15.0 kN/m".to_string());

    let (diff, invalidation) = diff_sap2000_snapshots(&before, &after).expect("diff succeeds");
    assert!(diff.semantic_changes_detected);
    assert_eq!(diff.changed_loads, vec!["F1:DEAD".to_string()]);
    assert!(diff.changed_unmanaged_attributes.is_empty());
    assert!(invalidation.results_invalidated);
    assert_eq!(invalidation.invalidated_cases, vec!["DEAD", "MODAL"]);
    assert_eq!(
        invalidation.preserved_prior_provenance_sha256,
        Some("a".repeat(64))
    );
}

#[test]
fn sap_h2_staged_publication_rejects_stale_source_and_documents_interchange_omissions() {
    let mut fsm = StagedPublicationStateMachine::new(
        "pub-1",
        "a".repeat(64),
        r"C:\work\.stage\model.sdb",
        r"C:\out\model.sdb",
    );
    let err = fsm
        .stage_and_verify_input(
            &"f".repeat(64),
            vec![r"C:\work\.stage\model.sdb".to_string()],
        )
        .expect_err("stale hash must roll back");
    assert!(matches!(
        err,
        Sap2000FileRevisionError::StaleRevision { .. }
    ));
    assert_eq!(fsm.state, StagedPublicationState::RolledBack);

    let mut fsm2 = StagedPublicationStateMachine::new(
        "pub-2",
        "a".repeat(64),
        r"C:\work\.stage\model.sdb",
        r"C:\out\model.sdb",
    );
    fsm2.stage_and_verify_input(&"a".repeat(64), Vec::new())
        .expect("matching hash verifies");
    fsm2.publish("manifest-art-42").expect("publish succeeds");
    assert_eq!(fsm2.state, StagedPublicationState::PublishedWithManifest);

    let dxf = assess_interchange_route(Sap2000ExchangeFormat::Dxf);
    assert!(!dxf.roundtrip_verified);
    assert!(!dxf.expected_omissions.is_empty());
    let s2k = assess_interchange_route(Sap2000ExchangeFormat::S2kText);
    assert!(s2k.roundtrip_verified);
}
