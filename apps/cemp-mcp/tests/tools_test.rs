#[path = "../src/tools.rs"]
mod tools;

use std::fs;

#[test]
fn test_system_info_tool() {
    let temp_dir = std::env::temp_dir();
    let report = tools::handle_system_info(&temp_dir);

    assert_eq!(report.os, "windows");
    assert!(
        report.autocad_installed,
        "AutoCAD 2025 should be detected on this machine"
    );
    assert!(
        !report.sap2000_installed,
        "SAP2000 should accurately be reported as not installed"
    );
    assert!(report
        .sap2000_details
        .unwrap()
        .contains("Mock/contract mode active"));
}

#[test]
fn test_project_init_and_manifest_verify_workflow() {
    let test_dir = std::env::temp_dir().join(format!("cemp_mcp_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&test_dir).unwrap();

    // 1. Initialize project via tool
    let init_res =
        tools::handle_project_init(&test_dir, "Skyline Tower Core", Some("SI_MM_N")).unwrap();
    assert!(init_res.success);
    assert_eq!(init_res.project_name, "Skyline Tower Core");
    assert_eq!(init_res.revision, 1);
    assert!(test_dir.join("cemp_project.json").exists());
    assert!(test_dir.join("manifest.json").exists());

    // 2. Verify manifest via tool
    let verify_res = tools::handle_manifest_verify(&test_dir, None).unwrap();
    assert!(verify_res.is_all_valid);

    let _ = fs::remove_dir_all(&test_dir);
}
