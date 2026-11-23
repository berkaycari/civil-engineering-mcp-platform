use cemp_project::manifest::*;
use std::fs;

#[test]
fn test_manifest_canonical_hash_ignores_created_at() {
    let mut m1 = ArtifactManifest::new("CEMP-001", 1);
    m1.created_at = "2026-01-01T00:00:00Z".to_string();

    let mut m2 = ArtifactManifest::new("CEMP-001", 1);
    m2.created_at = "2026-11-02T21:00:00Z".to_string();

    assert_eq!(m1.canonical_hash(), m2.canonical_hash());
}

#[test]
fn test_manifest_disk_verification_integrity_and_freshness() {
    let temp_dir =
        std::env::temp_dir().join(format!("cemp_manifest_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    let file_rel = "drawings/beam.dxf";
    let full_path = temp_dir.join(file_rel);
    fs::create_dir_all(full_path.parent().unwrap()).unwrap();
    fs::write(&full_path, "SECTION HEADER 0 0 ENDSEC").unwrap();

    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    manifest
        .add_artifact_from_file(&temp_dir, file_rel, ArtifactType::DrawingDxf)
        .unwrap();

    // 1. Initial verification: both integrity and freshness are valid -> is_all_valid: true
    let report1 = manifest.verify_on_disk(&temp_dir);
    assert!(report1.is_all_valid);
    assert_eq!(report1.total_artifacts, 1);
    assert_eq!(report1.valid_count, 1);
    assert_eq!(report1.items[0].integrity, ArtifactIntegrity::Valid);
    assert_eq!(report1.items[0].freshness, ArtifactFreshness::Current);
    assert!(report1.items[0].is_deliverable);

    // 2. Tampering / modifying file content triggers Modified integrity
    fs::write(&full_path, "MODIFIED CONTENT - TAMPERED").unwrap();
    let report2 = manifest.verify_on_disk(&temp_dir);
    assert!(!report2.is_all_valid);
    assert_eq!(report2.modified_count, 1);
    assert_eq!(report2.items[0].integrity, ArtifactIntegrity::Modified);
    assert_eq!(report2.items[0].freshness, ArtifactFreshness::Current);
    assert!(!report2.items[0].is_deliverable);

    // 3. Stale AND Modified: project revision bumped while file is also modified
    manifest.project_revision = 2;
    manifest.update_stale_flags();
    let report3 = manifest.verify_on_disk(&temp_dir);
    assert!(!report3.is_all_valid);
    assert_eq!(report3.items[0].integrity, ArtifactIntegrity::Modified);
    assert_eq!(report3.items[0].freshness, ArtifactFreshness::Stale);
    assert_eq!(report3.stale_count, 1);
    assert_eq!(report3.modified_count, 1);
    assert!(!report3.items[0].is_deliverable);

    // 4. Hash is correct on disk, BUT artifact is marked stale: MUST NOT be deliverable/valid
    fs::write(&full_path, "SECTION HEADER 0 0 ENDSEC").unwrap(); // restore correct content
    let report4 = manifest.verify_on_disk(&temp_dir);
    assert!(
        !report4.is_all_valid,
        "Stale artifact must not pass is_all_valid"
    );
    assert_eq!(report4.items[0].integrity, ArtifactIntegrity::Valid);
    assert_eq!(report4.items[0].freshness, ArtifactFreshness::Stale);
    assert_eq!(report4.stale_count, 1);
    assert_eq!(
        report4.valid_count, 0,
        "Stale artifact cannot count as valid delivery"
    );
    assert!(!report4.items[0].is_deliverable);

    // 5. Deleting file triggers Missing integrity
    fs::remove_file(&full_path).unwrap();
    let report5 = manifest.verify_on_disk(&temp_dir);
    assert!(!report5.is_all_valid);
    assert_eq!(report5.missing_count, 1);
    assert_eq!(report5.items[0].integrity, ArtifactIntegrity::Missing);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_path_traversal_and_escapes_blocked() {
    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    let base_dir = std::env::temp_dir();

    // Parent directory traversal
    assert!(manifest
        .add_artifact_from_file(&base_dir, "../secret.txt", ArtifactType::Other)
        .is_err());

    // Absolute Unix path
    assert!(manifest
        .add_artifact_from_file(&base_dir, "/etc/passwd", ArtifactType::Other)
        .is_err());

    // Windows drive prefix path
    assert!(manifest
        .add_artifact_from_file(&base_dir, "C:\\Windows\\system.ini", ArtifactType::Other)
        .is_err());
    assert!(manifest
        .add_artifact_from_file(
            &base_dir,
            "\\\\server\\share\\secret.txt",
            ArtifactType::Other
        )
        .is_err());
}

#[cfg(unix)]
#[test]
fn test_symlink_escape_rejected_for_existing_and_missing_leaf() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!("cemp_symlink_test_{}", uuid::Uuid::new_v4()));
    let workspace = root.join("workspace");
    let outside = root.join("outside");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret").unwrap();
    symlink(&outside, workspace.join("escape")).unwrap();

    assert!(resolve_safe_workspace_path(&workspace, "escape/secret.txt").is_err());
    assert!(resolve_safe_workspace_path(&workspace, "escape/not-created.txt").is_err());

    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn test_junction_escape_rejected() {
    use std::process::Command;

    let root = std::env::temp_dir().join(format!("cemp_junction_test_{}", uuid::Uuid::new_v4()));
    let workspace = root.join("workspace");
    let outside = root.join("outside");
    let junction = workspace.join("escape");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret").unwrap();

    let link_arg = junction.to_string_lossy().replace('\'', "''");
    let target_arg = outside.to_string_lossy().replace('\'', "''");
    let script = format!("New-Item -ItemType Junction -Path '{link_arg}' -Target '{target_arg}' -ErrorAction Stop | Out-Null");
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap_or_else(|error| {
            panic!(
                "Could not execute PowerShell for junction setup: {error}; link={}, target={}",
                junction.display(),
                outside.display()
            )
        });
    if !output.status.success() {
        eprintln!(
            "Windows junction creation unavailable in this execution context: exit={:?}, stderr={}; skipping test",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = fs::remove_dir_all(root);
        return;
    }

    let resolved_junction = junction.canonicalize().expect("junction should resolve");
    let resolved_outside = outside.canonicalize().expect("target should resolve");
    assert_eq!(
        resolved_junction, resolved_outside,
        "setup must create a real directory junction to the outside target"
    );

    assert!(resolve_safe_workspace_path(&workspace, "escape/secret.txt").is_err());
    assert!(resolve_safe_workspace_path(&workspace, "escape/not-created.txt").is_err());
    let _ = fs::remove_dir(junction);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn test_directory_rejected_as_file_artifact() {
    let temp_dir = std::env::temp_dir().join(format!("cemp_dir_test_{}", uuid::Uuid::new_v4()));
    let sub_dir = temp_dir.join("subfolder");
    fs::create_dir_all(&sub_dir).unwrap();

    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    let res = manifest.add_artifact_from_file(&temp_dir, "subfolder", ArtifactType::Other);
    assert!(res.is_err());
    match res.unwrap_err() {
        ManifestError::IsADirectory(_) => {}
        other => panic!("Expected IsADirectory error, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_m687_manifest_hash_determinism_no_circular_ref_and_legacy_compat() {
    use cemp_project::manifest::{
        AnalysisProvenanceRecord, LoadingFactorEntry, ANALYSIS_PROVENANCE_SCHEMA_VERSION,
    };
    use std::collections::BTreeMap;

    let temp_dir = std::env::temp_dir().join(format!("cemp_m687_man_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    fs::write(temp_dir.join("model.json"), b"{\"nodes\":[]}").unwrap();
    fs::write(temp_dir.join("results.json"), b"{\"ok\":true}").unwrap();

    let mut manifest = ArtifactManifest::new("CEMP-M687", 1);
    manifest
        .add_artifact_from_file(&temp_dir, "model.json", ArtifactType::MetadataJson)
        .unwrap();
    manifest
        .add_artifact_from_file(&temp_dir, "results.json", ArtifactType::MetadataJson)
        .unwrap();

    // 1. Canonical manifest SHA-256 before registering any analysis record
    let sha_before = manifest.canonical_manifest_sha256().unwrap();

    let mut loading_factors = BTreeMap::new();
    loading_factors.insert(
        "CO1".to_string(),
        vec![LoadingFactorEntry {
            load_case_id: 1,
            factor: 1.35,
        }],
    );
    let mut result_units = BTreeMap::new();
    result_units.insert("displacement".to_string(), "m".to_string());
    result_units.insert("force".to_string(), "N".to_string());

    let make_rec = |aid: &str| {
        AnalysisProvenanceRecord {
            schema_version: ANALYSIS_PROVENANCE_SCHEMA_VERSION.to_string(),
            project_id: "CEMP-M687".to_string(),
            manifest_sha256: sha_before.clone(),
            solver_name: "Dlubal RFEM".to_string(),
            solver_version: "6.16.6.370".to_string(),
            api_version: "2.16.6.370".to_string(),
            model_name: "M687_SYNTH".to_string(),
            model_guid: "11111111-2222-3333-4444-555555555555".to_string(),
            model_revision: 1,
            model_sha256: "a".repeat(64),
            analysis_id: aid.to_string(),
            executed_at: "2026-11-14T16:50:00Z".to_string(),
            load_case_ids: vec![1],
            load_combination_ids: vec![1],
            loading_factors: loading_factors.clone(),
            analysis_type: "LINEAR_STATIC".to_string(),
            solver_status: "COMPLETED".to_string(),
            result_units: result_units.clone(),
            result_bundle_sha256: "b".repeat(64),
            source: "rfem-6-live".to_string(),
            created_at: "2026-11-14T16:50:01Z".to_string(),
            solver_extensions: BTreeMap::new(),
            record_sha256: String::new(),
        }
        .seal()
        .unwrap()
    };

    let rec1 = make_rec("ana-1");
    let rec2 = make_rec("ana-2");
    manifest.register_analysis_record(rec1).unwrap();
    manifest.register_analysis_record(rec2).unwrap();

    // 2. Registering analysis_records does NOT mutate canonical_manifest_sha256 (no circular hash)
    let sha_after = manifest.canonical_manifest_sha256().unwrap();
    assert_eq!(sha_before, sha_after);

    // 3. Serialize -> deserialize -> verify produces identical results
    let json = serde_json::to_string_pretty(&manifest).unwrap();
    let roundtrip: ArtifactManifest = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.canonical_manifest_sha256().unwrap(), sha_before);
    let v1 =
        roundtrip.verify_analysis_record("ana-1", Some(&"a".repeat(64)), Some(&"b".repeat(64)));
    assert!(v1.valid);

    // 4. Tampering one record does NOT corrupt canonical_manifest_sha256 or the other record
    let mut tampered = roundtrip.clone();
    tampered.analysis_records[0].solver_status = "FAILED".to_string();
    assert_eq!(tampered.canonical_manifest_sha256().unwrap(), sha_before);
    assert!(
        !tampered
            .verify_analysis_record("ana-1", Some(&"a".repeat(64)), Some(&"b".repeat(64)))
            .valid
    );
    assert!(
        tampered
            .verify_analysis_record("ana-2", Some(&"a".repeat(64)), Some(&"b".repeat(64)))
            .valid
    );

    // 5. Changing manifest project_revision changes canonical_manifest_sha256 and invalidates record
    let mut bumped = roundtrip;
    bumped.project_revision = 2;
    assert_ne!(bumped.canonical_manifest_sha256().unwrap(), sha_before);
    let v_bumped =
        bumped.verify_analysis_record("ana-1", Some(&"a".repeat(64)), Some(&"b".repeat(64)));
    assert!(!v_bumped.valid);
    assert!(!v_bumped.revision_current);
    assert!(!v_bumped.manifest_sha256_matches);

    // 6. Legacy v1.0.0 manifest without `analysis_records` deserializes cleanly
    let legacy_json = r#"{
        "manifest_version": "1.0.0",
        "project_id": "LEGACY-01",
        "project_revision": 1,
        "created_at": "2026-01-01T00:00:00Z",
        "artifacts": []
    }"#;
    let legacy: ArtifactManifest = serde_json::from_str(legacy_json).unwrap();
    assert!(legacy.analysis_records.is_empty());
    assert_eq!(legacy.project_id, "LEGACY-01");

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_h2_artifact_types_and_multi_solver_provenance() {
    use cemp_project::{
        AnalysisProvenanceRecord, ArtifactType, LoadingFactorEntry,
        ANALYSIS_PROVENANCE_SCHEMA_VERSION, LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1,
    };
    use std::collections::BTreeMap;

    // All new H2 vendor-neutral ArtifactType variants serialize and roundtrip cleanly
    for artifact_type in [
        ArtifactType::DrawingDwg,
        ArtifactType::ScheduleXer,
        ArtifactType::SchedulePmxml,
        ArtifactType::ModelRf6,
        ArtifactType::AnalysisResultJson,
        ArtifactType::ScientificResultJson,
    ] {
        let json = serde_json::to_string(&artifact_type).unwrap();
        let back: ArtifactType = serde_json::from_str(&json).unwrap();
        assert_eq!(back, artifact_type);
    }

    // Legacy v1 golden fixture compatibility (exact content from workers/rfem-python/tests/fixtures/analysis_provenance_golden.json)
    let v1_raw =
        include_str!("../../../workers/rfem-python/tests/fixtures/analysis_provenance_golden.json");
    let legacy_rec: AnalysisProvenanceRecord = serde_json::from_str(v1_raw).unwrap();
    assert_eq!(
        legacy_rec.schema_version,
        LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1
    );
    assert_eq!(legacy_rec.solver_name, "Dlubal RFEM");
    assert_eq!(legacy_rec.solver_version, "6.16.6.370");
    assert!(legacy_rec.verify_record_sha256().unwrap());

    // Multi-solver v2 records (CSI SAP2000 & cemp-python-scientific) with extensions + result unit validation
    let mut extensions = BTreeMap::new();
    extensions.insert("matrix_unit".to_string(), serde_json::json!("kN/m"));
    let mut units = BTreeMap::new();
    units.insert("displacement".to_string(), "mm".to_string());
    units.insert("force".to_string(), "kN".to_string());
    units.insert("stiffness".to_string(), "kN/m".to_string());

    let sap_rec = AnalysisProvenanceRecord {
        schema_version: ANALYSIS_PROVENANCE_SCHEMA_VERSION.to_string(),
        analysis_id: "sap-run-01".to_string(),
        project_id: "PROJ-MULTI".to_string(),
        manifest_sha256: "c".repeat(64),
        solver_name: "CSI SAP2000".to_string(),
        solver_version: "25.2.0".to_string(),
        api_version: "sap2000-oapi-v1".to_string(),
        model_name: "Tower_SAP".to_string(),
        model_guid: "sap-guid-1".to_string(),
        model_revision: 3,
        model_sha256: "d".repeat(64),
        executed_at: "2026-11-15T12:00:00Z".to_string(),
        load_case_ids: vec![1, 2],
        load_combination_ids: vec![10],
        loading_factors: BTreeMap::from([(
            "CO1".to_string(),
            vec![LoadingFactorEntry {
                load_case_id: 1,
                factor: 1.2,
            }],
        )]),
        analysis_type: "MODAL_RESPONSE_SPECTRUM".to_string(),
        solver_status: "COMPLETED".to_string(),
        result_units: units,
        result_bundle_sha256: "e".repeat(64),
        source: "sap2000-com".to_string(),
        created_at: "2026-11-15T12:00:00Z".to_string(),
        solver_extensions: extensions,
        record_sha256: String::new(),
    }
    .seal()
    .unwrap();
    assert!(sap_rec.verify_record_sha256().unwrap());
    assert!(sap_rec.validate_result_units().is_ok());

    let mut bad_units_rec = sap_rec.clone();
    bad_units_rec.result_units.insert(
        "weird_quantity".to_string(),
        "furlongs/fortnight".to_string(),
    );
    assert!(bad_units_rec.validate_result_units().is_err());
}

#[test]
fn test_h2_canonical_entity_map_and_provenance_chain() {
    use cemp_project::{
        sha256_workspace_file_safe, ArtifactManifest, ArtifactType, CanonicalEntityIdMap,
        CrossArtifactNode, CrossArtifactProvenanceChain, Project,
    };
    use std::collections::BTreeMap;

    let id_map = CanonicalEntityIdMap::build(vec![
        (
            "node".to_string(),
            vec!["N-2".to_string(), "N-1".to_string()],
        ),
        ("member".to_string(), vec!["M-1".to_string()]),
    ])
    .unwrap();
    assert_eq!(id_map.get_cemp_id(&"node".to_string(), "N-1"), Some(1));
    assert_eq!(id_map.get_cemp_id(&"node".to_string(), "N-2"), Some(2));
    assert_eq!(
        id_map.get_external_id(&"member".to_string(), 1),
        Some("M-1")
    );
    assert!(
        CanonicalEntityIdMap::build(vec![("node".to_string(), vec!["   ".to_string()])]).is_err()
    );

    let dir = std::env::temp_dir().join(format!("cemp_h2_chain_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let dxf_path = dir.join("plan.dxf");
    let rf6_path = dir.join("model.json");
    fs::write(&dxf_path, b"0\nSECTION\n0\nEOF\n").unwrap();
    fs::write(&rf6_path, b"{\"nodes\":[]}\n").unwrap();

    let (dxf_rel, dxf_sha) = sha256_workspace_file_safe(&dir, "plan.dxf").unwrap();
    let (rf6_rel, rf6_sha) = sha256_workspace_file_safe(&dir, "model.json").unwrap();

    let project = Project::new("H2 Canon Test", cemp_project::UnitSystemPreset::SiMmN);
    let mut manifest = ArtifactManifest::new(&project.id, project.revision);
    let mut chain = CrossArtifactProvenanceChain::new(
        &project,
        &manifest,
        vec![
            CrossArtifactNode {
                role: "source_drawing".to_string(),
                artifact_type: ArtifactType::DrawingDxf,
                rel_path: dxf_rel,
                sha256: dxf_sha,
                parent_roles: vec![],
                source_revision: Some(project.revision),
            },
            CrossArtifactNode {
                role: "structural_model".to_string(),
                artifact_type: ArtifactType::ModelRf6,
                rel_path: rf6_rel,
                sha256: rf6_sha,
                parent_roles: vec!["source_drawing".to_string()],
                source_revision: Some(project.revision),
            },
        ],
        BTreeMap::new(),
    );
    assert!(chain.validate_dag().is_ok());
    chain.register_all_in_manifest(&dir, &mut manifest).unwrap();
    chain.manifest_canonical_hash = manifest.canonical_hash();
    assert_eq!(manifest.artifacts.len(), 2);
    assert!(chain.verify_on_disk(&dir, &project, &manifest).all_valid);

    // Tampering a file on disk must fail chain verification
    fs::write(&rf6_path, b"{\"nodes\":[1]}\n").unwrap();
    assert!(!chain.verify_on_disk(&dir, &project, &manifest).all_valid);

    // Introducing a cycle must fail DAG validation
    let mut cyclic = chain.clone();
    cyclic.nodes[0]
        .parent_roles
        .push("structural_model".to_string());
    assert!(cyclic.validate_dag().is_err());

    let _ = fs::remove_dir_all(&dir);
}
