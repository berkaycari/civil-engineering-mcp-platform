use cemp_project::*;

#[test]
fn test_project_creation_and_canonical_hash_determinism() {
    let mut p1 = Project::new("Suspension Bridge Pier", UnitSystemPreset::SiMmN);
    p1.id = "CEMP-TEST1234".to_string();
    p1.created_at = "2026-01-01T00:00:00Z".to_string();
    p1.updated_at = "2026-01-01T00:00:00Z".to_string();

    let mut p2 = p1.clone();
    // Simulate updating timestamp
    p2.updated_at = "2026-11-02T21:00:00Z".to_string();
    p2.created_at = "2026-10-15T12:00:00Z".to_string();

    // Canonical hash MUST be identical regardless of volatile timestamp differences
    assert_eq!(p1.canonical_hash(), p2.canonical_hash());

    // Bumping revision MUST change the canonical hash
    p2.bump_revision();
    assert_ne!(p1.canonical_hash(), p2.canonical_hash());
    assert_eq!(p2.revision, 2);
}
