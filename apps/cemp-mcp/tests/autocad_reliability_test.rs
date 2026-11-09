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
    if install_script.is_file() {
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                install_script.to_str().unwrap(),
                "-DryRun",
            ])
            .output();

        if let Ok(out) = output {
            assert!(
                out.status.success(),
                "Install-CempAutoCad.ps1 -DryRun failed (code {:?}): stdout: {}, stderr: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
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
