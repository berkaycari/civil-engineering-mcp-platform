//! M5.5 Packaging, Compatibility & Reliability Acceptance Test Suite.
//!
//! Tests:
//! - Preflight diagnostic checking across platforms.
//! - Status workflow reporting structured preflight diagnostics.
//! - UncertainState error mapping and handling.
//! - Windows packaging and installation dry-run script validation.

use cemp_mcp::workflows::autocad::{
    get_autocad_status_workflow, run_autocad_preflight_diagnostics, AutocadStatusParams,
    AutocadWorkflowError,
};
#[cfg(windows)]
use std::path::PathBuf;

#[test]
fn test_autocad_preflight_diagnostics_structure() {
    let preflight = run_autocad_preflight_diagnostics();

    assert_eq!(preflight.host_os, std::env::consts::OS);
    assert_eq!(preflight.host_arch, std::env::consts::ARCH);
    assert_eq!(preflight.is_windows, cfg!(windows));
    assert_eq!(preflight.ipc_protocol_version, 1);

    // Verify all 5 preflight checks are present
    let check_names: Vec<&str> = preflight.checks.iter().map(|c| c.check.as_str()).collect();
    assert!(
        check_names.contains(&"HOST_OS_ARCH"),
        "Must contain HOST_OS_ARCH check"
    );
    assert!(
        check_names.contains(&"DOTNET_RUNTIME"),
        "Must contain DOTNET_RUNTIME check"
    );
    assert!(
        check_names.contains(&"AUTOCAD_HOST"),
        "Must contain AUTOCAD_HOST check"
    );
    assert!(
        check_names.contains(&"WORKER_BINARY"),
        "Must contain WORKER_BINARY check"
    );
    assert!(
        check_names.contains(&"DISCOVERY_DIRECTORY"),
        "Must contain DISCOVERY_DIRECTORY check"
    );

    // Verify each check entry has valid codes and messages
    for check in &preflight.checks {
        assert!(!check.check.trim().is_empty());
        assert!(!check.code.trim().is_empty());
        assert!(!check.message.trim().is_empty());
    }

    if cfg!(windows) {
        assert!(preflight.is_windows);
        let os_check = preflight
            .checks
            .iter()
            .find(|c| c.check == "HOST_OS_ARCH")
            .unwrap();
        assert!(os_check.passed);
        assert_eq!(os_check.code, "OS_ARCH_COMPATIBLE");
    } else {
        assert!(!preflight.is_windows);
        assert!(!preflight.all_checks_passed);
        let os_check = preflight
            .checks
            .iter()
            .find(|c| c.check == "HOST_OS_ARCH")
            .unwrap();
        assert!(!os_check.passed);
        assert_eq!(os_check.code, "ERR_UNSUPPORTED_PLATFORM");
    }
}

#[tokio::test]
async fn test_autocad_status_workflow_includes_preflight() {
    let temp_workspace = tempfile::tempdir().expect("tempdir failed");
    let params = AutocadStatusParams::default();

    let result = get_autocad_status_workflow(temp_workspace.path(), &params).await;
    assert!(result.is_ok(), "Status workflow must return Ok report");

    let report = result.unwrap();
    assert_eq!(report.worker_id, "cemp-autocad");
    assert_eq!(report.preflight.host_os, std::env::consts::OS);
    assert!(!report.preflight.checks.is_empty());

    if !cfg!(windows) {
        assert_eq!(report.worker_health, "UnsupportedPlatform");
        assert!(report.instances.is_empty());
    }
}

#[test]
fn test_uncertain_state_error_mapping() {
    let err = AutocadWorkflowError::UncertainState("Disconnect occurred mid-apply".to_string());
    let display = format!("{err}").to_lowercase();
    assert!(
        display.contains("uncertain"),
        "Must mention uncertain in error string"
    );
    assert!(
        display.contains("reconciliation"),
        "Must mention reconciliation"
    );
}

#[test]
#[cfg(windows)]
fn test_powershell_dryrun_installation_script() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root");

    let install_script = repo_root.join("workers/autocad-dotnet/scripts/Install-CempAutoCad.ps1");
    if !install_script.is_file() {
        return;
    }

    let dist_bundle_dll = repo_root.join(
        "workers/autocad-dotnet/dist/CEMP.AutoCad.bundle/Contents/Win64/Cemp.AutoCad.Plugin.dll",
    );
    let repo_bundle_dll = repo_root.join(
        "workers/autocad-dotnet/bundle/CEMP.AutoCad.bundle/Contents/Win64/Cemp.AutoCad.Plugin.dll",
    );

    let _temp_dir_holder;
    let mut cmd = std::process::Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        install_script.to_str().unwrap(),
        "-DryRun",
    ]);

    if !dist_bundle_dll.is_file() && !repo_bundle_dll.is_file() {
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let bundle_dir = temp_dir.path().join("CEMP.AutoCad.bundle");
        let win64_dir = bundle_dir.join("Contents/Win64");
        std::fs::create_dir_all(&win64_dir).expect("create_dir_all");
        std::fs::write(
            bundle_dir.join("PackageContents.xml"),
            r#"<?xml version="1.0" encoding="utf-8"?><ApplicationPackage ProductCode="{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}" />"#,
        )
        .expect("write xml");
        std::fs::write(win64_dir.join("Cemp.AutoCad.Plugin.dll"), b"mock").expect("write dll");
        std::fs::write(win64_dir.join("Cemp.AutoCad.Core.dll"), b"mock").expect("write dll");
        std::fs::write(win64_dir.join("Cemp.AutoCad.Contracts.dll"), b"mock").expect("write dll");

        cmd.args(["-BundleSourcePath", bundle_dir.to_str().unwrap()]);
        _temp_dir_holder = Some(temp_dir);
    }

    let output = cmd.output().expect("execute powershell");
    assert!(
        output.status.success(),
        "Install-CempAutoCad.ps1 -DryRun failed (code {:?}): stdout: {}, stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[cfg(windows)]
fn test_powershell_test_installation_script() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root");

    let test_script =
        repo_root.join("workers/autocad-dotnet/scripts/Test-CempAutoCadInstallation.ps1");
    if test_script.is_file() {
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                test_script.to_str().unwrap(),
            ])
            .output();

        if let Ok(out) = output {
            assert!(
                out.status.success(),
                "Test-CempAutoCadInstallation.ps1 failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
