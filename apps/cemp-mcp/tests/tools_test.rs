use cemp_mcp::{tools, workflows};

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tools::{detect_system_info, EnvironmentDetector, ManifestFileSystem};

struct FailingManifestWriter;

impl Write for FailingManifestWriter {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("injected manifest write failure"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct InjectedManifestFileSystem {
    fail_write: bool,
    temp_count: usize,
    rename_count: usize,
    fail_rename_at: Vec<usize>,
}

impl ManifestFileSystem for InjectedManifestFileSystem {
    fn create_temp(&mut self, directory: &Path) -> Result<(PathBuf, Box<dyn Write>), String> {
        let path = directory.join(format!(
            ".injected-manifest-{}-{}",
            std::process::id(),
            self.temp_count
        ));
        self.temp_count += 1;
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| error.to_string())?;
        if self.fail_write {
            drop(file);
            fs::remove_file(&path).unwrap();
            Ok((path, Box::new(FailingManifestWriter)))
        } else {
            Ok((path, Box::new(file)))
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.rename_count += 1;
        if self.fail_rename_at.contains(&self.rename_count) {
            return Err("injected manifest rename failure".into());
        }
        fs::rename(from, to).map_err(|error| error.to_string())
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), String> {
        fs::remove_file(path).map_err(|error| error.to_string())
    }
}

fn norm_mock_path(_os: &str, path: &Path) -> String {
    path.to_string_lossy()
        .replace("\\/", "/")
        .replace('\\', "/")
}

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
        let target = norm_mock_path(self.os, path);
        self.files
            .iter()
            .any(|f| norm_mock_path(self.os, f) == target)
    }
    fn check_dir_exists(&self, path: &Path) -> bool {
        let target = norm_mock_path(self.os, path);
        self.dirs
            .iter()
            .any(|d| norm_mock_path(self.os, d) == target)
    }
    fn read_dir_entries(&self, path: &Path) -> Vec<String> {
        let target = norm_mock_path(self.os, path);
        self.dir_entries
            .iter()
            .find(|(p, _)| norm_mock_path(self.os, p) == target)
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

struct EnvMockDetector {
    base: MockDetector,
    env_vars: Vec<(&'static str, String)>,
}

impl EnvironmentDetector for EnvMockDetector {
    fn os(&self) -> &str {
        self.base.os()
    }
    fn arch(&self) -> &str {
        self.base.arch()
    }
    fn check_file_exists(&self, path: &Path) -> bool {
        self.base.check_file_exists(path)
    }
    fn check_dir_exists(&self, path: &Path) -> bool {
        self.base.check_dir_exists(path)
    }
    fn read_dir_entries(&self, path: &Path) -> Vec<String> {
        self.base.read_dir_entries(path)
    }
    fn env_var(&self, name: &str) -> Option<String> {
        self.env_vars
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.clone())
    }
}

#[test]
fn test_system_info_detects_non_c_drive_apps_and_env_overrides() {
    // 1. Non-C:\ multi-drive Windows discovery (D:\ and E:\)
    let autocad_dir = PathBuf::from(r"D:\Autocad");
    let acad_2027 = autocad_dir.join("AutoCAD 2027").join("acad.exe");
    let rfem_vendor = PathBuf::from(r"D:\Dlubal");
    let rfem_exe = rfem_vendor.join("RFEM 6.16").join("bin").join("RFEM6.exe");
    let excel_exe = PathBuf::from(r"D:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE");
    let primavera_exe = PathBuf::from(r"E:\Oracle\Primavera P6\P6 Professional\PM.exe");
    let csi_vendor = PathBuf::from(r"E:\Computers and Structures");
    let sap_exe = csi_vendor.join("SAP2000 26").join("SAP2000.exe");
    let dotnet_runtime = PathBuf::from(r"D:\Program Files\dotnet\shared\Microsoft.NETCore.App");
    let dotnet_sdk = PathBuf::from(r"D:\Program Files\dotnet\sdk");

    let mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![
            acad_2027.clone(),
            rfem_exe.clone(),
            excel_exe.clone(),
            primavera_exe.clone(),
            sap_exe.clone(),
        ],
        dirs: vec![
            autocad_dir.clone(),
            rfem_vendor.clone(),
            csi_vendor.clone(),
            dotnet_runtime,
            dotnet_sdk.clone(),
        ],
        dir_entries: vec![
            (autocad_dir, vec!["AutoCAD 2027".into()]),
            (rfem_vendor, vec!["RFEM 6.16".into()]),
            (csi_vendor, vec!["SAP2000 26".into()]),
            (dotnet_sdk, vec!["10.0.100".into()]),
        ],
    };

    let report = detect_system_info(&mock, Path::new("workspace"));
    assert!(report.autocad_installed);
    let acad_msg = report
        .autocad_details
        .unwrap()
        .replace("\\/", "\\")
        .replace('/', "\\");
    assert!(acad_msg.contains("AutoCAD 2027 (R26.0)"), "{acad_msg}");
    assert!(
        acad_msg.contains(r"D:\Autocad\AutoCAD 2027\acad.exe"),
        "{acad_msg}"
    );

    assert!(report.rfem_installed);
    let rfem_msg = report
        .rfem_details
        .unwrap()
        .replace("\\/", "\\")
        .replace('/', "\\");
    assert!(
        rfem_msg.contains(r"D:\Dlubal\RFEM 6.16\bin\RFEM6.exe"),
        "{rfem_msg}"
    );

    assert!(report.excel_installed);
    assert!(report.excel_details.unwrap().contains("EXCEL.EXE"));

    assert!(report.primavera_installed);
    assert!(report.primavera_details.unwrap().contains("PM.exe"));

    assert!(report.sap2000_installed);
    assert!(report.sap2000_details.unwrap().contains("SAP2000.exe"));

    assert!(report.dotnet_runtime_installed);
    assert!(report.dotnet_sdk_installed);

    // 2. Explicit environment variable overrides (CEMP_*_EXE)
    let custom_acad = PathBuf::from(r"Z:\CAD\acad.exe");
    let custom_rfem = PathBuf::from(r"Z:\FEA\RFEM6.exe");
    let custom_excel = PathBuf::from(r"Z:\Office\EXCEL.EXE");
    let custom_p6 = PathBuf::from(r"Z:\Sched\PM.exe");
    let env_mock = EnvMockDetector {
        base: MockDetector {
            os: "windows",
            arch: "x86_64",
            files: vec![
                custom_acad.clone(),
                custom_rfem.clone(),
                custom_excel.clone(),
                custom_p6.clone(),
            ],
            dirs: vec![],
            dir_entries: vec![],
        },
        env_vars: vec![
            ("CEMP_AUTOCAD_EXE", custom_acad.display().to_string()),
            ("CEMP_RFEM_EXE", custom_rfem.display().to_string()),
            ("CEMP_EXCEL_EXE", custom_excel.display().to_string()),
            ("CEMP_PRIMAVERA_EXE", custom_p6.display().to_string()),
        ],
    };

    let override_report = detect_system_info(&env_mock, Path::new("workspace"));
    assert!(override_report.autocad_installed);
    assert!(override_report
        .autocad_details
        .unwrap()
        .contains("CEMP_AUTOCAD_EXE"));
    assert!(override_report.rfem_installed);
    assert!(override_report
        .rfem_details
        .unwrap()
        .contains("CEMP_RFEM_EXE"));
    assert!(override_report.excel_installed);
    assert!(override_report
        .excel_details
        .unwrap()
        .contains("CEMP_EXCEL_EXE"));
    assert!(override_report.primavera_installed);
    assert!(override_report
        .primavera_details
        .unwrap()
        .contains("CEMP_PRIMAVERA_EXE"));
}

#[test]
fn test_primavera_detection_covers_versioned_subfolder() {
    let p6_base = PathBuf::from(r"C:\Program Files\Oracle\Primavera P6\P6 Professional");
    let p6_exe = p6_base.join("25.12.0").join("PM.exe");
    let mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![p6_exe],
        dirs: vec![p6_base.clone()],
        dir_entries: vec![(p6_base, vec!["25.12.0".into()])],
    };

    let report = detect_system_info(&mock, Path::new("workspace"));
    assert!(report.primavera_installed);
    let details = report
        .primavera_details
        .unwrap()
        .replace("\\/", "\\")
        .replace('/', "\\");
    assert!(
        details.contains(r"C:\Program Files\Oracle\Primavera P6\P6 Professional\25.12.0\PM.exe"),
        "{details}"
    );
}

struct RegistrySapMockDetector {
    base: MockDetector,
    env_vars: Vec<(&'static str, String)>,
    registry_exe: Option<PathBuf>,
}

impl EnvironmentDetector for RegistrySapMockDetector {
    fn os(&self) -> &str {
        self.base.os()
    }
    fn arch(&self) -> &str {
        self.base.arch()
    }
    fn check_file_exists(&self, path: &Path) -> bool {
        self.base.check_file_exists(path)
    }
    fn check_dir_exists(&self, path: &Path) -> bool {
        self.base.check_dir_exists(path)
    }
    fn read_dir_entries(&self, path: &Path) -> Vec<String> {
        self.base.read_dir_entries(path)
    }
    fn env_var(&self, name: &str) -> Option<String> {
        self.env_vars
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.clone())
    }
    fn windows_registry_sap2000_exe(&self) -> Option<PathBuf> {
        self.registry_exe.clone()
    }
}

#[test]
fn test_sap2000_detection_covers_flat_drive_root_registry_and_env_overrides() {
    // 1. Flat drive root D:\SAP2000.exe with D:\SAP2000v1.dll
    let flat_mock = MockDetector {
        os: "windows",
        arch: "x86_64",
        files: vec![
            PathBuf::from(r"D:\SAP2000.exe"),
            PathBuf::from(r"D:\SAP2000v1.dll"),
        ],
        dirs: vec![],
        dir_entries: vec![],
    };
    let flat_report = detect_system_info(&flat_mock, Path::new("workspace"));
    assert!(flat_report.sap2000_installed);
    let flat_msg = flat_report
        .sap2000_details
        .unwrap()
        .replace("\\/", "\\")
        .replace('/', "\\");
    assert!(flat_msg.contains(r"D:\SAP2000.exe"), "{flat_msg}");
    assert!(flat_msg.contains("SAP2000v1.dll present"), "{flat_msg}");

    // 2. Registry LocalServer32 discovery
    let reg_mock = RegistrySapMockDetector {
        base: MockDetector {
            os: "windows",
            arch: "x86_64",
            files: vec![PathBuf::from(r"F:\CustomCsi\SAP2000.exe")],
            dirs: vec![],
            dir_entries: vec![],
        },
        env_vars: vec![],
        registry_exe: Some(PathBuf::from(r"F:\CustomCsi\SAP2000.exe")),
    };
    let reg_report = detect_system_info(&reg_mock, Path::new("workspace"));
    assert!(reg_report.sap2000_installed);
    assert!(reg_report
        .sap2000_details
        .unwrap()
        .contains("Registry LocalServer32"));

    // 3. CEMP_SAP2000_INSTALL_DIR override
    let dir_mock = RegistrySapMockDetector {
        base: MockDetector {
            os: "windows",
            arch: "x86_64",
            files: vec![PathBuf::from(r"Z:\SapBin\SAP2000.exe")],
            dirs: vec![],
            dir_entries: vec![],
        },
        env_vars: vec![("CEMP_SAP2000_INSTALL_DIR", r"Z:\SapBin".into())],
        registry_exe: None,
    };
    let dir_report = detect_system_info(&dir_mock, Path::new("workspace"));
    assert!(dir_report.sap2000_installed);
    assert!(dir_report
        .sap2000_details
        .unwrap()
        .contains("CEMP_SAP2000_INSTALL_DIR"));

    // 4. reg.exe REG_SZ parser handles quoted and unquoted output
    let parsed_unquoted = tools::parse_reg_query_local_server_exe(
        "\r\nHKEY_CLASSES_ROOT\\CLSID\\{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}\\LocalServer32\r\n    (Default)    REG_SZ    D:\\SAP2000.exe\r\n",
    );
    assert_eq!(parsed_unquoted, Some(PathBuf::from(r"D:\SAP2000.exe")));

    let parsed_quoted = tools::parse_reg_query_local_server_exe(
        "    (Varsayilan)    REG_SZ    \"C:\\Program Files\\CSI\\SAP2000.exe\"\r\n",
    );
    assert_eq!(
        parsed_quoted,
        Some(PathBuf::from(r"C:\Program Files\CSI\SAP2000.exe"))
    );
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
    let mut filesystem = InjectedManifestFileSystem {
        fail_write: true,
        temp_count: 0,
        rename_count: 0,
        fail_rename_at: Vec::new(),
    };
    let result = tools::handle_dxf_workflow_with_manifest_filesystem(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: None,
            overwrite: Some(false),
        },
        &mut filesystem,
    );
    let report = result.unwrap();
    assert!(matches!(
        report.manifest_registration,
        cemp_dxf::ManifestRegistrationStatus::Failed { .. }
    ));
    assert_eq!(fs::read(manifest_path).unwrap(), previous_manifest);
    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_failed_manifest_replacement_restores_previous_manifest() {
    let workspace = std::env::temp_dir().join(format!(
        "cemp_dxf_manifest_replace_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "DXF Workflow", None).unwrap();
    let manifest_path = workspace.join("manifest.json");
    let previous_manifest = fs::read(&manifest_path).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(fixture, workspace.join("input.dxf")).unwrap();
    let mut filesystem = InjectedManifestFileSystem {
        fail_write: false,
        temp_count: 0,
        rename_count: 0,
        fail_rename_at: vec![2],
    };
    let report = tools::handle_dxf_workflow_with_manifest_filesystem(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: None,
            overwrite: Some(false),
        },
        &mut filesystem,
    )
    .unwrap();
    assert!(matches!(
        report.manifest_registration,
        cemp_dxf::ManifestRegistrationStatus::Failed { .. }
    ));
    assert_eq!(fs::read(manifest_path).unwrap(), previous_manifest);
    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_failed_manifest_restoration_reports_recovery_path() {
    let workspace = std::env::temp_dir().join(format!(
        "cemp_dxf_manifest_restore_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "DXF Workflow", None).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(fixture, workspace.join("input.dxf")).unwrap();
    let mut filesystem = InjectedManifestFileSystem {
        fail_write: false,
        temp_count: 0,
        rename_count: 0,
        fail_rename_at: vec![2, 3],
    };
    let report = tools::handle_dxf_workflow_with_manifest_filesystem(
        &workspace,
        &tools::DxfWorkflowParams {
            input_file: "input.dxf".into(),
            output_file: "output.dxf".into(),
            policy: None,
            unit_override: None,
            export_units: None,
            overwrite: Some(false),
        },
        &mut filesystem,
    )
    .unwrap();
    match report.manifest_registration {
        cemp_dxf::ManifestRegistrationStatus::Failed { reason } => {
            assert!(reason.contains("recovery artifact preserved at"));
        }
        other => panic!("unexpected registration status: {other:?}"),
    }
    let _ = fs::remove_dir_all(workspace);
}

fn ensure_test_signing_key() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        #[cfg(debug_assertions)]
        cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
            .expect("configure test approval signing key");
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp_test_approval_secret_key_32_bytes_long!",
        );
    });
}

#[test]
fn test_dxf_quantity_mcp_handlers_validation_preview_and_apply() {
    ensure_test_signing_key();
    use cemp_excel::GeometryMeasurementKind;
    use workflows::dxf_quantity::{
        ExpectedQuantityTotalInput, LayerRecipeOperation, LayerTakeoffRecipe,
    };

    let workspace =
        std::env::temp_dir().join(format!("cemp_dxf_qty_mcp_tool_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "DXF Quantity MCP Handler Test", Some("SI_M_KN"))
        .unwrap();

    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(&fixture, workspace.join("beams.dxf")).unwrap();

    let base_preview_params = tools::DxfQuantityPreviewParams {
        input_file: "beams.dxf".into(),
        output_file: "quantities.xlsx".into(),
        worksheet: Some("Takeoff".into()),
        selected_layers: vec!["GRID_LINES".into()],
        recipes: vec![LayerTakeoffRecipe::new(
            "GRID_LINES",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
        import_policy: Some("strict".into()),
        measurement_policy: Some("strict".into()),
        unit_override: None,
        tolerance: None,
        enabled_measurements: Some(vec!["length".into()]),
        expected_totals: Some(vec![ExpectedQuantityTotalInput {
            quantity_type: "length".into(),
            value: 4.0,
            unit: "m".into(),
        }]),
        expected_project_id: None,
        expected_project_revision: Some(1),
        max_preview_rows: None,
    };

    // 1. Invalid max_preview_rows rejected before work
    let mut bad_max = base_preview_params.clone();
    bad_max.max_preview_rows = Some(0);
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_max)
        .unwrap_err()
        .contains("max_preview_rows"));

    // 2. Invalid import_policy / measurement_policy / unit_override / enabled_measurements rejected
    let mut bad_policy = base_preview_params.clone();
    bad_policy.import_policy = Some("lenient".into());
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_policy)
        .unwrap_err()
        .contains("unsupported import_policy"));

    let mut bad_mpolicy = base_preview_params.clone();
    bad_mpolicy.measurement_policy = Some("lenient".into());
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_mpolicy)
        .unwrap_err()
        .contains("unsupported measurement_policy"));

    let mut bad_unit = base_preview_params.clone();
    bad_unit.unit_override = Some("unitless".into());
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_unit)
        .unwrap_err()
        .contains("unit_override cannot be 'unitless'"));

    let mut bad_meas = base_preview_params.clone();
    bad_meas.enabled_measurements = Some(vec!["volume".into()]);
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_meas)
        .unwrap_err()
        .contains("unsupported measurement kind"));

    // 3. Valid preview
    let preview = tools::handle_dxf_quantity_preview(&workspace, &base_preview_params).unwrap();
    assert!(preview.can_apply);
    assert_eq!(preview.quantity_row_count, 1);
    assert!(!preview.preview_rows_truncated);
    assert!(!workspace.join("quantities.xlsx").exists());

    // 4. Apply rejected when approved=false
    let base_apply_params = tools::DxfQuantityApplyParams {
        input_file: base_preview_params.input_file.clone(),
        output_file: base_preview_params.output_file.clone(),
        worksheet: base_preview_params.worksheet.clone(),
        selected_layers: base_preview_params.selected_layers.clone(),
        recipes: base_preview_params.recipes.clone(),
        import_policy: base_preview_params.import_policy.clone(),
        measurement_policy: base_preview_params.measurement_policy.clone(),
        unit_override: base_preview_params.unit_override.clone(),
        tolerance: base_preview_params.tolerance,
        enabled_measurements: base_preview_params.enabled_measurements.clone(),
        expected_totals: base_preview_params.expected_totals.clone(),
        expected_project_id: base_preview_params.expected_project_id.clone(),
        expected_project_revision: base_preview_params.expected_project_revision,
        preview_token: preview.preview_token.clone(),
        approved: false,
        allow_partial_results: None,
    };
    assert!(
        tools::handle_dxf_quantity_apply(&workspace, &base_apply_params)
            .unwrap_err()
            .contains("approved=true")
    );

    // 5. Apply rejected on stale preview token
    let mut stale_apply = base_apply_params.clone();
    stale_apply.approved = true;
    stale_apply.preview_token =
        "0000000000000000000000000000000000000000000000000000000000000000".into();
    assert!(tools::handle_dxf_quantity_apply(&workspace, &stale_apply)
        .unwrap_err()
        .contains("preview token is invalid or stale"));

    // 6. Successful apply, readback verification, and manifest verification
    let mut valid_apply = base_apply_params;
    valid_apply.approved = true;
    let apply_report = tools::handle_dxf_quantity_apply(&workspace, &valid_apply).unwrap();
    assert!(apply_report.committed);
    assert!(apply_report.readback_verified);
    assert!(apply_report.quantity_report_readback_verified);
    assert!(apply_report.manifest_registered);

    let manifest_report = tools::handle_manifest_verify(&workspace, None).unwrap();
    assert!(manifest_report.is_all_valid);
    assert!(manifest_report
        .items
        .iter()
        .any(|r| r.path == "quantities.xlsx" && r.is_deliverable));

    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_dxf_quantity_mcp_handlers_partial_reconciliation_units_and_row_truncation() {
    ensure_test_signing_key();
    use cemp_excel::GeometryMeasurementKind;
    use workflows::dxf_quantity::{
        ExpectedQuantityTotalInput, LayerRecipeOperation, LayerTakeoffRecipe, TakeoffCompleteness,
    };

    let workspace =
        std::env::temp_dir().join(format!("cemp_dxf_qty_mcp_ext_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(
        &workspace,
        "DXF Quantity Extended MCP Test",
        Some("SI_M_KN"),
    )
    .unwrap();

    // Write a unitless DXF with two valid LINEs on BEAMS and one unsupported POINT on BEAMS
    let dxf_content = "  0\nSECTION\n  2\nHEADER\n  9\n$INSUNITS\n 70\n     0\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n  5\n10\n  8\nBEAMS\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n3000.0\n 21\n0.0\n 31\n0.0\n  0\nLINE\n  5\n11\n  8\nBEAMS\n 10\n0.0\n 20\n1000.0\n 30\n0.0\n 11\n4000.0\n 21\n1000.0\n 31\n0.0\n  0\nPOINT\n  5\n12\n  8\nBEAMS\n 10\n500.0\n 20\n500.0\n 30\n0.0\n  0\nENDSEC\n  0\nEOF\n";
    fs::write(workspace.join("unitless_partial.dxf"), dxf_content).unwrap();

    let mut params = tools::DxfQuantityPreviewParams {
        input_file: "unitless_partial.dxf".into(),
        output_file: "out.xlsx".into(),
        worksheet: None,
        selected_layers: vec!["BEAMS".into()],
        recipes: vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
        import_policy: Some("permissive".into()),
        measurement_policy: Some("permissive".into()),
        unit_override: None,
        tolerance: None,
        enabled_measurements: None,
        expected_totals: None,
        expected_project_id: None,
        expected_project_revision: None,
        max_preview_rows: None,
    };

    // 1. Unitless DXF without override rejected
    assert!(tools::handle_dxf_quantity_preview(&workspace, &params).is_err());

    // 2. Missing DXF file rejected
    let mut missing = params.clone();
    missing.input_file = "nonexistent.dxf".into();
    missing.unit_override = Some("mm".into());
    assert!(tools::handle_dxf_quantity_preview(&workspace, &missing)
        .unwrap_err()
        .contains("does not exist"));

    // 3. Unknown quantity label and invalid unit in expected_totals rejected
    let mut bad_label = params.clone();
    bad_label.unit_override = Some("mm".into());
    bad_label.expected_totals = Some(vec![ExpectedQuantityTotalInput {
        quantity_type: "unknown_qty".into(),
        value: 7.0,
        unit: "m".into(),
    }]);
    assert!(tools::handle_dxf_quantity_preview(&workspace, &bad_label)
        .unwrap_err()
        .contains("unknown quantity label"));

    let mut bad_total_unit = params.clone();
    bad_total_unit.unit_override = Some("mm".into());
    bad_total_unit.expected_totals = Some(vec![ExpectedQuantityTotalInput {
        quantity_type: "length".into(),
        value: 7.0,
        unit: "lightyears".into(),
    }]);
    assert!(
        tools::handle_dxf_quantity_preview(&workspace, &bad_total_unit)
            .unwrap_err()
            .contains("unsupported engineering unit")
    );

    // 4. Reconciliation failure blocks apply
    let mut recon_fail = params.clone();
    recon_fail.unit_override = Some("mm".into());
    recon_fail.expected_totals = Some(vec![ExpectedQuantityTotalInput {
        quantity_type: "length".into(),
        value: 99.0,
        unit: "m".into(),
    }]);
    let recon_preview = tools::handle_dxf_quantity_preview(&workspace, &recon_fail).unwrap();
    assert_eq!(recon_preview.reconciliation_passed, Some(false));
    assert!(!recon_preview.can_apply);

    // 5. Explicit unit_override = "mm" with max_preview_rows = Some(1) truncates preview rows
    params.unit_override = Some("mm".into());
    params.max_preview_rows = Some(1);
    let partial_preview = tools::handle_dxf_quantity_preview(&workspace, &params).unwrap();
    assert_eq!(partial_preview.completeness, TakeoffCompleteness::Partial);
    assert!(partial_preview.requires_partial_approval);
    assert_eq!(partial_preview.quantity_row_count, 2);
    assert_eq!(partial_preview.quantity_rows.len(), 1);
    assert!(partial_preview.preview_rows_truncated);

    // 6. Apply of partial result rejected without allow_partial_results=true
    let mut apply_params = tools::DxfQuantityApplyParams {
        input_file: params.input_file.clone(),
        output_file: params.output_file.clone(),
        worksheet: None,
        selected_layers: params.selected_layers.clone(),
        recipes: params.recipes.clone(),
        import_policy: params.import_policy.clone(),
        measurement_policy: params.measurement_policy.clone(),
        unit_override: params.unit_override.clone(),
        tolerance: None,
        enabled_measurements: None,
        expected_totals: None,
        expected_project_id: None,
        expected_project_revision: None,
        preview_token: partial_preview.preview_token.clone(),
        approved: true,
        allow_partial_results: Some(false),
    };
    assert!(tools::handle_dxf_quantity_apply(&workspace, &apply_params)
        .unwrap_err()
        .contains("allow_partial_results=true"));

    // 7. Apply succeeds with allow_partial_results=true and writes all 2 rows (not truncated!)
    apply_params.allow_partial_results = Some(true);
    let apply_report = tools::handle_dxf_quantity_apply(&workspace, &apply_params).unwrap();
    assert!(apply_report.committed);
    assert!(apply_report.partial_results_approved);
    assert_eq!(apply_report.quantity_row_count, 2);

    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_excel_table_apply_with_pre_replacement_validator_failure_cleans_temp_and_preserves_target()
{
    ensure_test_signing_key();
    use cemp_units::{
        TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition, TableRow,
    };

    let workspace = std::env::temp_dir().join(format!(
        "cemp_excel_pre_replace_val_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "Pre-Replacement Validator Test", None).unwrap();

    let table = cemp_units::EngineeringTable {
        definition: TableDefinition {
            id: "schedule".into(),
            name: "Schedule".into(),
            worksheet: "Schedule".into(),
            columns: vec![TableColumn {
                id: "count".into(),
                name: "Count".into(),
                data_type: TableDataType::Integer,
                required: true,
            }],
            provenance: None,
        },
        rows: vec![TableRow {
            id: "R-1".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(42),
                source: None,
            }],
        }],
    };

    let preview_params = tools::ExcelTablePreviewParams {
        output_file: "schedule.xlsx".into(),
        worksheet: "Schedule".into(),
        table: table.clone(),
    };
    let preview = tools::handle_excel_table_preview(&workspace, &preview_params).unwrap();

    let apply_params = tools::ExcelTableApplyParams {
        output_file: preview_params.output_file.clone(),
        worksheet: preview_params.worksheet.clone(),
        table,
        preview_token: preview.preview_token,
        approved: true,
        expected_project_revision: None,
    };

    let failing_validator =
        || -> Result<(), String> { Err("simulated pre-replacement precondition violation".into()) };

    let mut filesystem = tools::StandardExcelFileSystem;
    let err = tools::handle_excel_table_apply_with_filesystem_and_validators(
        &workspace,
        &apply_params,
        &mut filesystem,
        None,
        Some(&failing_validator),
    )
    .unwrap_err();

    assert!(err.contains(
        "pre-replacement validation failed: simulated pre-replacement precondition violation"
    ));
    assert!(!workspace.join("schedule.xlsx").exists());

    // Check no temp files left behind
    for entry in fs::read_dir(&workspace).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(
            !name.contains(".workbook.cemp-tmp-"),
            "temp file was not cleaned up: {name}"
        );
    }

    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_sec002_excel_signed_token_tamper_replay_and_sec003_concurrent_manifest_lock() {
    ensure_test_signing_key();
    use cemp_project::manifest::{ArtifactManifest, ArtifactType};
    use cemp_units::{
        TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition, TableRow,
    };

    let workspace = std::env::temp_dir().join(format!("cemp_sec002_003_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&workspace).unwrap();
    tools::handle_project_init(&workspace, "Security H1 Test", None).unwrap();

    let table = cemp_units::EngineeringTable {
        definition: TableDefinition {
            id: "schedule".into(),
            name: "Schedule".into(),
            worksheet: "Schedule".into(),
            columns: vec![TableColumn {
                id: "count".into(),
                name: "Count".into(),
                data_type: TableDataType::Integer,
                required: true,
            }],
            provenance: None,
        },
        rows: vec![TableRow {
            id: "R-1".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(7),
                source: None,
            }],
        }],
    };

    let preview_params = tools::ExcelTablePreviewParams {
        output_file: "schedule.xlsx".into(),
        worksheet: "Schedule".into(),
        table: table.clone(),
    };
    let preview = tools::handle_excel_table_preview(&workspace, &preview_params).unwrap();
    assert!(preview.preview_token.starts_with("cemp.ptok.v1."));

    // 1. Unsigned 64-hex legacy SHA-256 token MUST be rejected
    let legacy_err = tools::handle_excel_table_apply(
        &workspace,
        &tools::ExcelTableApplyParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table.clone(),
            preview_token: "a".repeat(64),
            approved: true,
            expected_project_revision: None,
        },
    )
    .unwrap_err();
    assert!(legacy_err.contains("invalid or stale"));

    // 2. Tampered HMAC signature MUST be rejected
    let mut tampered = preview.preview_token.clone();
    let last_char = if tampered.ends_with('0') { '1' } else { '0' };
    tampered.pop();
    tampered.push(last_char);
    let tamper_err = tools::handle_excel_table_apply(
        &workspace,
        &tools::ExcelTableApplyParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table.clone(),
            preview_token: tampered,
            approved: true,
            expected_project_revision: None,
        },
    )
    .unwrap_err();
    assert!(tamper_err.contains("HMAC") || tamper_err.contains("invalid or stale"));

    // 3. Valid single-use token commits cleanly
    let applied = tools::handle_excel_table_apply(
        &workspace,
        &tools::ExcelTableApplyParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table.clone(),
            preview_token: preview.preview_token.clone(),
            approved: true,
            expected_project_revision: None,
        },
    )
    .unwrap();
    assert!(applied.committed);
    assert!(workspace
        .join(".cemp")
        .join("approval_ledger.json")
        .is_file());

    // 4. Deleting output and attempting replay of exact consumed token MUST still be rejected by nonce ledger
    fs::remove_file(workspace.join("schedule.xlsx")).unwrap();
    let replay_err = tools::handle_excel_table_apply(
        &workspace,
        &tools::ExcelTableApplyParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table,
            preview_token: preview.preview_token,
            approved: true,
            expected_project_revision: None,
        },
    )
    .unwrap_err();
    assert!(
        replay_err.contains("already been consumed"),
        "expected replay rejection, got: {replay_err}"
    );

    // 5. SEC-003: Concurrent locked manifest registrations never overwrite/drop each other's artifacts
    let mut handles = Vec::new();
    for idx in 0..8 {
        let ws_clone = workspace.clone();
        handles.push(std::thread::spawn(move || {
            let rel = format!("reports/concurrent_{idx}.txt");
            let full = ws_clone.join(&rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(&full, format!("payload-{idx}")).unwrap();
            ArtifactManifest::register_artifact_with_lock(&ws_clone, &rel, ArtifactType::Other)
                .unwrap()
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let manifest = ArtifactManifest::load_from_file(&workspace.join("manifest.json")).unwrap();
    for idx in 0..8 {
        let expected_rel = format!("reports/concurrent_{idx}.txt");
        assert!(
            manifest.artifacts.iter().any(|e| e.path == expected_rel),
            "missing concurrently registered artifact '{expected_rel}'"
        );
    }

    let _ = fs::remove_dir_all(workspace);
}
