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
