#[path = "../src/tools.rs"]
mod tools;

use std::fs;
use std::path::{Path, PathBuf};
use tools::{detect_system_info, EnvironmentDetector};

struct MockDetector {
    os: &'static str,
    arch: &'static str,
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    dir_entries: Vec<(PathBuf, Vec<String>)>,
}

impl EnvironmentDetector for MockDetector {
    fn os(&self) -> &str {
        self.os
    }
    fn arch(&self) -> &str {
        self.arch
    }
    fn check_file_exists(&self, path: &Path) -> bool {
        self.files.iter().any(|f| f == path)
    }
    fn check_dir_exists(&self, path: &Path) -> bool {
        self.dirs.iter().any(|d| d == path)
    }
    fn read_dir_entries(&self, path: &Path) -> Vec<String> {
        self.dir_entries
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, entries)| entries.clone())
            .unwrap_or_default()
    }
}

#[test]
fn test_system_info_on_non_windows_system() {
    let mock = MockDetector {
        os: "linux",
        arch: "x86_64",
        files: vec![],
        dirs: vec![PathBuf::from(
            "/usr/share/dotnet/shared/Microsoft.NETCore.App",
        )],
        dir_entries: vec![],
    };

    let temp_dir = std::env::temp_dir();
    let report = detect_system_info(&mock, &temp_dir);

    assert_eq!(report.os, "linux");
    assert!(!report.autocad_installed);
    assert!(report.autocad_details.unwrap().contains("Windows-only"));
    assert!(!report.sap2000_installed);
    assert!(report.sap2000_details.unwrap().contains("Windows-only"));
    assert!(report.dotnet_runtime_installed);
    assert!(!report.dotnet_sdk_installed);
}

#[test]
fn test_system_info_vendor_dir_without_sap2000_executable() {
    // Computers and Structures folder exists, but no SAP2000.exe
    let mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![],
        dirs: vec![PathBuf::from(r"C:\Program Files\Computers and Structures")],
        dir_entries: vec![(
            PathBuf::from(r"C:\Program Files\Computers and Structures"),
            vec!["SAP2000 26".into()],
        )],
    };

    let temp_dir = std::env::temp_dir();
    let report = detect_system_info(&mock, &temp_dir);

    // Must NOT report SAP2000 as installed when executable is absent!
    assert!(!report.sap2000_installed);
    assert!(report
        .sap2000_details
        .unwrap()
        .contains("executable not detected"));
}

#[test]
fn test_system_info_detects_installed_autocad_version_by_executable() {
    let autodesk = PathBuf::from(r"C:\Program Files\Autodesk");
    let acad = autodesk.join("AutoCAD 2022").join("acad.exe");
    let mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![acad],
        dirs: vec![autodesk.clone()],
        dir_entries: vec![(autodesk, vec!["AutoCAD 2022".into()])],
    };

    let report = detect_system_info(&mock, Path::new("workspace"));
    assert!(report.autocad_installed);
    assert!(report.autocad_details.unwrap().contains("AutoCAD 2022"));
}

#[test]
fn test_system_info_ignores_autocad_directory_without_executable() {
    let autodesk = PathBuf::from(r"C:\Program Files\Autodesk");
    let mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![],
        dirs: vec![autodesk.clone()],
        dir_entries: vec![(autodesk, vec!["AutoCAD 2026".into()])],
    };

    let report = detect_system_info(&mock, Path::new("workspace"));
    assert!(!report.autocad_installed);
    assert!(report
        .autocad_details
        .unwrap()
        .contains("no verified acad.exe"));
}

#[test]
fn test_system_info_real_system() {
    let temp_dir = std::env::temp_dir();
    let report = tools::handle_system_info(&temp_dir);

    assert_eq!(report.os, std::env::consts::OS);
    assert_eq!(report.arch, std::env::consts::ARCH);
    assert_eq!(report.workspace_path, temp_dir.to_string_lossy());
}

#[test]
fn test_project_init_validation_and_overwrite_protection() {
    let test_dir = std::env::temp_dir().join(format!("cemp_tools_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&test_dir).unwrap();

    // 1. Invalid unit preset must fail with explicit error
    let invalid_preset = tools::handle_project_init(&test_dir, "Project X", Some("INVALID_PRESET"));
    assert!(invalid_preset.is_err());
    assert!(invalid_preset
        .unwrap_err()
        .contains("Unit preset validation failed"));

    // 2. Empty or whitespace-only name must fail
    let empty_name = tools::handle_project_init(&test_dir, "   ", Some("SI_MM_N"));
    assert!(empty_name.is_err());
    assert!(empty_name.unwrap_err().contains("cannot be empty"));

    // 3. Valid init succeeds
    let init_res =
        tools::handle_project_init(&test_dir, "Skyline Tower Core", Some("SI_MM_N")).unwrap();
    assert!(init_res.success);
    assert_eq!(init_res.project_name, "Skyline Tower Core");
    assert_eq!(init_res.revision, 1);
    assert_eq!(init_res.unit_system, "SI_MM_N");
    assert!(test_dir.join("cemp_project.json").exists());
    assert!(test_dir.join("manifest.json").exists());

    // 4. Second init in same workspace MUST be blocked (no overwrite)
    let overwrite_attempt =
        tools::handle_project_init(&test_dir, "Attempt Overwrite", Some("SI_MM_N"));
    assert!(overwrite_attempt.is_err());
    assert!(overwrite_attempt
        .unwrap_err()
        .contains("already exists at path"));

    // 5. Verify manifest
    let verify_res = tools::handle_manifest_verify(&test_dir, None).unwrap();
    assert!(verify_res.is_all_valid);

    let _ = fs::remove_dir_all(&test_dir);
}

#[test]
fn test_dxf_workflow_rejects_escape_and_existing_output() {
    let workspace =
        std::env::temp_dir().join(format!("cemp_dxf_mcp_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&workspace).unwrap();
    let invalid = tools::handle_dxf_inspect(
        &workspace,
        &tools::DxfInspectParams {
            input_file: "../outside.dxf".into(),
            layer: None,
            policy: None,
            unit_override: None,
        },
    );
    assert!(invalid.is_err());

    fs::write(workspace.join("input.dxf"), b"not a DXF").unwrap();
    fs::write(workspace.join("output.dxf"), b"existing").unwrap();
    let existing = tools::handle_dxf_workflow(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: None,
            overwrite: Some(false),
        },
    );
    assert!(existing.unwrap_err().contains("already exists"));
    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_dxf_workflow_registers_verified_artifact_in_project_manifest() {
    let workspace =
        std::env::temp_dir().join(format!("cemp_dxf_manifest_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "DXF Workflow", None).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(fixture, workspace.join("input.dxf")).unwrap();
    let report = tools::handle_dxf_workflow(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: Some("meters".into()),
            overwrite: Some(false),
        },
    )
    .unwrap();
    assert!(report.readback_verified);
    assert!(matches!(
        report.manifest_registration,
        cemp_dxf::ManifestRegistrationStatus::Succeeded
    ));
    let manifest: cemp_project::ArtifactManifest =
        serde_json::from_str(&fs::read_to_string(workspace.join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest.artifacts.len(), 1);
    assert_eq!(manifest.artifacts[0].path, "output.dxf");
    assert!(!manifest.artifacts[0].sha256.is_empty());
    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_failed_manifest_update_preserves_previous_manifest_and_reports_failure() {
    let workspace = std::env::temp_dir().join(format!(
        "cemp_dxf_manifest_failure_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "DXF Workflow", None).unwrap();
    let manifest_path = workspace.join("manifest.json");
    let previous_manifest = fs::read(&manifest_path).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(fixture, workspace.join("input.dxf")).unwrap();
    fs::write(&manifest_path, b"{ invalid manifest").unwrap();
    let result = tools::handle_dxf_workflow(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: None,
            overwrite: Some(false),
        },
    );
    let report = result.unwrap();
    assert!(matches!(
        report.manifest_registration,
        cemp_dxf::ManifestRegistrationStatus::Failed { .. }
    ));
    assert_eq!(fs::read(manifest_path).unwrap(), b"{ invalid manifest");
    assert_ne!(previous_manifest, b"{ invalid manifest");
    let _ = fs::remove_dir_all(workspace);
}
