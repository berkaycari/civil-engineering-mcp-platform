//! CEMP Live RFEM Acceptance & Diagnostic Harness (M6.3.1.2 / M6.3.2).
//!
//! Provides a staged, two-stage CLI entrypoint for preflight diagnostics, non-mutating preview,
//! and plan-specific human-authorized live scratch model creation.
//!
//! Supported Execution Modes:
//! 1. `--preflight-only`:
//!    Validates host environment, RFEM GUI process, loopback gRPC endpoint, API key,
//!    signing key, Python runtime, and worker script without mutating any RFEM state.
//!    Exits 0 on PREFLIGHT_PASSED, 2 on BLOCKED.
//!
//! 2. `--preview-only --target-model-name <NAME>`:
//!    Runs preflight, constructs the canonical benchmark portal frame, and generates a
//!    non-mutating engineering preview with canonical plan SHA-256 hash.
//!    Never mutates, never calls apply, never starts mutation worker, never consumes nonce.
//!    Exits 0 on PREVIEW_READY, 2 on preflight blockers, 3 on invalid arguments.
//!
//! 3. `--apply-live --target-model-name <NAME> --expected-plan-hash <HASH>`:
//!    Validates preflight, regenerates preview and enforces exact plan hash equality.
//!    Verifies an interactive terminal (stdin.is_terminal()), prompts the operator for
//!    an explicit confirmation phrase (`CREATE <NAME> <HASH_PREFIX>`), and executes
//!    the genuine mutation workflow with closed-loop readback verification.
//!    Exits 0 on VERIFIED_MATCH, 4 on plan hash mismatch, 5 on non-interactive terminal,
//!    6 on confirmation phrase mismatch, 7 on DISCREPANCY_DETECTED, 8 on RECONCILIATION_REQUIRED.
//!
//! Deprecated:
//! - `--approve-live-creation`: Rejected with exit 3 and migration guidance.

use cemp_mcp::workers::rfem::{
    get_approval_signing_key, locate_rfem_python_exe, locate_rfem_worker_script, RfemHealthParams,
    RfemHealthReport, RfemModelApplyParams, RfemModelPreviewParams,
};
use cemp_mcp::workflows::rfem::{
    apply_rfem_model_workflow, build_confirmation_phrase, build_harness_preview_details,
    classify_apply_outcome, create_benchmark_portal_frame, get_rfem_health_workflow,
    preview_rfem_model_workflow, validate_harness_plan_hash, verify_confirmation_phrase,
};
use serde_json::json;
use std::env;
use std::io::{stdin, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::exit;

fn print_help() {
    eprintln!(
        "Usage: cemp-rfem-harness [MODE] [OPTIONS]\n\n\
         Modes (choose exactly one):\n\
         --preflight-only                             Run read-only preflight diagnostics and exit\n\
         --preview-only --target-model-name <NAME>    Run preflight and generate non-mutating preview plan hash\n\
         --apply-live --target-model-name <NAME> --expected-plan-hash <HASH>\n\
                                                      Verify plan hash, prompt for confirmation, and execute mutation\n\n\
         Options:\n\
         --target-model-name <NAME>                   Target RFEM model name (required for preview and apply)\n\
         --expected-plan-hash <HASH>                  Expected plan SHA-256 hash from preview (required for apply)\n\
         --host <HOST>                                gRPC host (default: 127.0.0.1)\n\
         --port <PORT>                                gRPC port (default: 9000)\n\
         --workspace <DIR>                            Workspace directory (default: current dir)\n\
         -h, --help                                   Show help\n\n\
         Note: `--approve-live-creation` has been deprecated in favor of `--preview-only` followed by `--apply-live`."
    );
}

async fn run_preflight_checks(
    workspace: &Path,
    host: &str,
    port: u16,
) -> (
    bool,
    Vec<String>,
    Option<PathBuf>,
    Option<PathBuf>,
    bool,
    Option<RfemHealthReport>,
) {
    let mut blockers: Vec<String> = Vec::new();

    let python_exe = locate_rfem_python_exe();
    if python_exe.is_none() {
        blockers.push(
            "RFEM Python interpreter not found (CEMP_RFEM_PYTHON_EXE not set or default path missing)"
                .to_string(),
        );
    }

    let worker_script = locate_rfem_worker_script();
    if worker_script.is_none() {
        blockers.push(
            "RFEM worker script not found (workers/rfem-python/cemp_rfem_worker.py)".to_string(),
        );
    }

    let signing_key_res = get_approval_signing_key();
    let signing_key_configured = signing_key_res.is_ok();
    if let Err(key_err) = &signing_key_res {
        blockers.push(format!("Approval signing key not configured: {key_err}"));
    }

    let health_report = if python_exe.is_some() && worker_script.is_some() {
        match get_rfem_health_workflow(
            workspace,
            &RfemHealthParams {
                host: Some(host.to_string()),
                port: Some(port),
            },
        )
        .await
        {
            Ok(h) => {
                if !h.installed {
                    blockers.push("RFEM 6 executable not installed".to_string());
                }
                if !h.process_running {
                    blockers.push("RFEM 6 process (RFEM6.exe) is not running".to_string());
                }
                if !h.grpc_port_reachable {
                    blockers.push(format!("gRPC port {port} is not reachable on host {host}"));
                }
                if !h.api_key_configured {
                    blockers.push("Dlubal API key is not configured".to_string());
                }
                if h.status != "READY" {
                    blockers.push(format!(
                        "RFEM health status is not READY (status: {}, details: {})",
                        h.status, h.details
                    ));
                }
                Some(h)
            }
            Err(e) => {
                blockers.push(format!("RFEM health check workflow failed: {e}"));
                None
            }
        }
    } else {
        None
    };

    let preflight_passed = blockers.is_empty();
    (
        preflight_passed,
        blockers,
        python_exe,
        worker_script,
        signing_key_configured,
        health_report,
    )
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let mut preflight_only = false;
    let mut preview_only = false;
    let mut apply_live = false;
    let mut deprecated_approve = false;
    let mut target_model_name: Option<String> = None;
    let mut expected_plan_hash: Option<String> = None;
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 9000;
    let mut workspace = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--preflight-only" => preflight_only = true,
            "--preview-only" => preview_only = true,
            "--apply-live" => apply_live = true,
            "--approve-live-creation" => deprecated_approve = true,
            "--target-model-name" => {
                if i + 1 < args.len() {
                    target_model_name = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--expected-plan-hash" => {
                if i + 1 < args.len() {
                    expected_plan_hash = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--host" => {
                if i + 1 < args.len() {
                    host = args[i + 1].clone();
                    i += 1;
                }
            }
            "--port" => {
                if i + 1 < args.len() {
                    if let Ok(p) = args[i + 1].parse::<u16>() {
                        port = p;
                    }
                    i += 1;
                }
            }
            "--workspace" => {
                if i + 1 < args.len() {
                    workspace = PathBuf::from(&args[i + 1]);
                    i += 1;
                }
            }
            "--help" | "-h" => {
                print_help();
                exit(0);
            }
            other => {
                eprintln!("[harness] Unknown argument: {other}");
                print_help();
                exit(3);
            }
        }
        i += 1;
    }

    // 1. Enforce Deprecation of Single-Step --approve-live-creation
    if deprecated_approve {
        let err = json!({
            "status": "BLOCKED — DEPRECATED FLAG",
            "message": "The `--approve-live-creation` flag has been deprecated and replaced with a staged approval workflow.",
            "migration": {
                "step_1_preview": "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-only --target-model-name <NAME>",
                "step_2_apply": "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name <NAME> --expected-plan-hash <HASH>"
            }
        });
        println!("{}", serde_json::to_string_pretty(&err).unwrap());
        exit(3);
    }

    // 2. Enforce Single Mode Selection
    let modes_selected = (preflight_only as u8) + (preview_only as u8) + (apply_live as u8);
    if modes_selected == 0 {
        eprintln!(
            "[harness] ERROR: Must specify exactly one mode: `--preflight-only`, `--preview-only`, or `--apply-live`."
        );
        print_help();
        exit(3);
    }
    if modes_selected > 1 {
        eprintln!(
            "[harness] ERROR: Conflicting modes specified. Choose only one of: `--preflight-only`, `--preview-only`, or `--apply-live`."
        );
        exit(3);
    }

    // 3. Mode Execution

    // Mode A: Preflight Only
    if preflight_only {
        let (passed, blockers, py_exe, script, signing_ok, health) =
            run_preflight_checks(&workspace, &host, port).await;
        let status = if passed {
            "PREFLIGHT_PASSED"
        } else {
            "BLOCKED"
        };
        let out = json!({
            "status": status,
            "preflight_passed": passed,
            "blockers": blockers,
            "python_exe": py_exe.map(|p| p.to_string_lossy().to_string()),
            "worker_script": script.map(|p| p.to_string_lossy().to_string()),
            "signing_key_configured": signing_ok,
            "health": health,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        if !passed {
            exit(2);
        }
        exit(0);
    }

    // Mode B: Preview Only
    if preview_only {
        let target_name = match target_model_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => {
                eprintln!(
                    "[harness] ERROR: `--preview-only` requires `--target-model-name <NAME>`."
                );
                exit(3);
            }
        };

        let (passed, blockers, py_exe, script, signing_ok, health) =
            run_preflight_checks(&workspace, &host, port).await;
        if !passed {
            let out = json!({
                "status": "BLOCKED",
                "message": "Preflight checks failed; preview cannot be safely performed.",
                "preflight_passed": false,
                "blockers": blockers,
                "python_exe": py_exe.map(|p| p.to_string_lossy().to_string()),
                "worker_script": script.map(|p| p.to_string_lossy().to_string()),
                "signing_key_configured": signing_ok,
                "health": health,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            exit(2);
        }

        let model = create_benchmark_portal_frame();
        let preview_params = RfemModelPreviewParams {
            model,
            target_model_name: target_name.clone(),
            project_id: Some("CEMP-M6-3-2".to_string()),
            revision: Some("1".to_string()),
            host: Some(host.clone()),
            port: Some(port),
        };

        let preview_report = match preview_rfem_model_workflow(&workspace, &preview_params) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[harness] ERROR: Preview workflow failed: {e}");
                exit(1);
            }
        };

        let out = build_harness_preview_details(&preview_report);
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        exit(0);
    }

    // Mode C: Apply Live
    if apply_live {
        let target_name = match target_model_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => {
                eprintln!("[harness] ERROR: `--apply-live` requires `--target-model-name <NAME>`.");
                exit(3);
            }
        };

        let expected_hash = match expected_plan_hash.as_deref().map(str::trim) {
            Some(h) if !h.is_empty() => h.to_string(),
            _ => {
                eprintln!(
                    "[harness] ERROR: `--apply-live` requires `--expected-plan-hash <HASH>`."
                );
                exit(3);
            }
        };

        let (passed, blockers, py_exe, script, signing_ok, health) =
            run_preflight_checks(&workspace, &host, port).await;
        if !passed {
            let out = json!({
                "status": "BLOCKED",
                "message": "Preflight checks failed; live apply aborted.",
                "preflight_passed": false,
                "blockers": blockers,
                "python_exe": py_exe.map(|p| p.to_string_lossy().to_string()),
                "worker_script": script.map(|p| p.to_string_lossy().to_string()),
                "signing_key_configured": signing_ok,
                "health": health,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            exit(2);
        }

        let model = create_benchmark_portal_frame();
        let preview_params = RfemModelPreviewParams {
            model: model.clone(),
            target_model_name: target_name.clone(),
            project_id: Some("CEMP-M6-3-2".to_string()),
            revision: Some("1".to_string()),
            host: Some(host.clone()),
            port: Some(port),
        };

        let preview_report = match preview_rfem_model_workflow(&workspace, &preview_params) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[harness] ERROR: Preview generation failed: {e}");
                exit(1);
            }
        };

        // 1. Verify Plan Hash
        if let Err(mismatch_msg) =
            validate_harness_plan_hash(&expected_hash, &preview_report.plan_hash)
        {
            let out = json!({
                "status": "BLOCKED — PLAN HASH MISMATCH",
                "message": mismatch_msg,
                "expected_plan_hash": expected_hash,
                "actual_plan_hash": preview_report.plan_hash,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            exit(4);
        }

        // 2. Interactive Terminal Check
        if !stdin().is_terminal() {
            let out = json!({
                "status": "BLOCKED — INTERACTIVE TERMINAL REQUIRED",
                "message": "Live model mutation requires an interactive terminal (TTY) for human operator confirmation.",
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            exit(5);
        }

        // 3. Confirmation Phrase Verification
        let expected_phrase = build_confirmation_phrase(&target_name, &preview_report.plan_hash);
        eprintln!("\n=== CEMP LIVE RFEM ACCEPTANCE AUTHORIZATION GATE ===");
        eprintln!("Target model name     : {}", target_name);
        eprintln!("Canonical plan hash   : {}", preview_report.plan_hash);
        eprintln!(
            "Estimated Core quota  : {} calls",
            preview_report.estimated_core_requests
        );
        eprintln!(
            "\nType exactly '{}' to authorize live creation:",
            expected_phrase
        );

        let mut user_input = String::new();
        if stdin().read_line(&mut user_input).is_err()
            || !verify_confirmation_phrase(&target_name, &preview_report.plan_hash, &user_input)
        {
            let out = json!({
                "status": "BLOCKED — CONFIRMATION MISMATCH",
                "message": "Operator confirmation did not match required confirmation phrase.",
                "expected_phrase": expected_phrase,
                "received_input": user_input.trim(),
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            exit(6);
        }

        // 4. Execute Apply Workflow
        eprintln!("[harness] Confirmation verified. Applying model mutation...");
        let apply_params = RfemModelApplyParams {
            model,
            target_model_name: target_name.clone(),
            approved: true,
            approval_token: preview_report.approval_token,
            project_id: Some("CEMP-M6-3-2".to_string()),
            revision: Some("1".to_string()),
            host: Some(host),
            port: Some(port),
            client_authorization_reference: Some("cemp-rfem-harness-cli".to_string()),
        };

        let apply_result = apply_rfem_model_workflow(&workspace, &apply_params).await;
        let (outcome_status, exit_code) = classify_apply_outcome(&apply_result);

        match apply_result {
            Ok(report) => {
                let out = json!({
                    "status": outcome_status,
                    "lifecycle_policy": "PRESERVED_IN_GUI",
                    "report": report,
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
                exit(exit_code);
            }
            Err(err) => {
                let out = json!({
                    "status": outcome_status,
                    "error": err.to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
                exit(exit_code);
            }
        }
    }
}
