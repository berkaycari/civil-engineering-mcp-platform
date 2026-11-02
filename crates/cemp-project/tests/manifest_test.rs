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
fn test_manifest_disk_verification_and_tampering() {
    let temp_dir = std::env::temp_dir().join(format!("cemp_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    let file_rel = "drawings/beam.dxf";
    let full_path = temp_dir.join(file_rel);
    fs::create_dir_all(full_path.parent().unwrap()).unwrap();
    fs::write(&full_path, "SECTION HEADER 0 0 ENDSEC").unwrap();

    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    manifest
        .add_artifact_from_file(&temp_dir, file_rel, ArtifactType::DrawingDxf)
        .unwrap();

    // 1. Initial verification should pass
    let report1 = manifest.verify_on_disk(&temp_dir);
    assert!(report1.is_all_valid);
    assert_eq!(report1.items.len(), 1);
    assert_eq!(report1.items[0].status, VerificationStatus::Valid);

    // 2. Tampering / modifying file content should trigger Modified status
    fs::write(&full_path, "MODIFIED SECTION CONTENT").unwrap();
    let report2 = manifest.verify_on_disk(&temp_dir);
    assert!(!report2.is_all_valid);
    match &report2.items[0].status {
        VerificationStatus::Modified { .. } => {}
        _ => panic!("Expected status to be Modified"),
    }

    // 3. Deleting file should trigger Missing status
    fs::remove_file(&full_path).unwrap();
    let report3 = manifest.verify_on_disk(&temp_dir);
    assert!(!report3.is_all_valid);
    assert_eq!(report3.items[0].status, VerificationStatus::Missing);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_path_traversal_is_blocked() {
    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    let base_dir = std::env::temp_dir();

    let res = manifest.add_artifact_from_file(&base_dir, "../secret.txt", ArtifactType::Other);
    assert!(res.is_err());
}

#[test]
fn test_stale_detection_on_revision_bump() {
    let mut manifest = ArtifactManifest::new("CEMP-TEST", 1);
    manifest.artifacts.push(ArtifactEntry {
        path: "beam.dxf".into(),
        artifact_type: ArtifactType::DrawingDxf,
        sha256: "dummy".into(),
        size_bytes: 100,
        stale: false,
        source_revision: 1,
    });

    // When manifest project_revision is bumped to 2
    manifest.project_revision = 2;
    manifest.update_stale_flags();

    assert!(manifest.artifacts[0].stale);
}
