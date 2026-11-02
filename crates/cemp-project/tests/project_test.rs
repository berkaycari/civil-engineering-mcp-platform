use cemp_project::*;
use std::fs;

#[test]
fn test_project_creation_and_canonical_hash_determinism() {
    let mut p1 = Project::new("Suspension Bridge Pier", UnitSystemPreset::SiMmN);
    p1.id = "CEMP-TEST1234".to_string();
    p1.created_at = "2026-01-01T00:00:00Z".to_string();
    p1.updated_at = "2026-01-01T00:00:00Z".to_string();

    let mut p2 = p1.clone();
    p2.updated_at = "2026-11-02T21:00:00Z".to_string();
    p2.created_at = "2026-10-15T12:00:00Z".to_string();

    // Canonical hash MUST be identical regardless of volatile timestamp differences
    assert_eq!(p1.canonical_hash(), p2.canonical_hash());

    // Bumping revision MUST change the canonical hash
    p2.bump_revision();
    assert_ne!(p1.canonical_hash(), p2.canonical_hash());
    assert_eq!(p2.revision, 2);
}

#[test]
fn test_project_name_validation() {
    // Valid names
    assert!(validate_project_name("Warehouse Core").is_ok());
    assert!(validate_project_name(" Köprü Ayağı 2026 ").is_ok());

    // Empty or whitespace only
    assert!(validate_project_name("").is_err());
    assert!(validate_project_name("   \t\n  ").is_err());

    // Exceeds max length
    let long_name = "A".repeat(129);
    assert!(validate_project_name(&long_name).is_err());

    let exact_128 = "B".repeat(128);
    assert!(validate_project_name(&exact_128).is_ok());
}

#[test]
fn test_unit_preset_validation() {
    assert_eq!(
        UnitSystemPreset::parse("SI_MM_N").unwrap(),
        UnitSystemPreset::SiMmN
    );
    assert_eq!(
        UnitSystemPreset::parse("SI_M_KN").unwrap(),
        UnitSystemPreset::SiMKn
    );

    // Invalid unit presets must return explicit error
    assert!(UnitSystemPreset::parse("IMPERIAL_IN_LBF").is_err());
    assert!(UnitSystemPreset::parse("INVALID_PRESET").is_err());
    assert!(UnitSystemPreset::parse("").is_err());
}

#[test]
fn test_atomic_project_creation_and_overwrite_protection() {
    let temp_dir = std::env::temp_dir().join(format!("cemp_proj_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    // 1. First creation succeeds
    let res1 =
        Project::create_new_in_workspace(&temp_dir, "Metro Viaduct", UnitSystemPreset::SiMmN);
    assert!(res1.is_ok());
    assert!(temp_dir.join("cemp_project.json").exists());
    assert!(temp_dir.join("manifest.json").exists());

    // 2. Second creation in the same workspace MUST be rejected (no overwrite)
    let res2 =
        Project::create_new_in_workspace(&temp_dir, "Different Project", UnitSystemPreset::SiMKn);
    assert!(res2.is_err());
    match res2.unwrap_err() {
        ProjectError::AlreadyExists(path) => {
            assert!(path.contains("cemp_project.json"));
        }
        other => panic!("Expected AlreadyExists error, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&temp_dir);
}
