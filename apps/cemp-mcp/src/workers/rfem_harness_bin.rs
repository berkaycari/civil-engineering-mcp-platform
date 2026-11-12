//! CEMP Live RFEM Acceptance & Diagnostic Harness (M6.3.1.1 / M6.3.2).
//!
//! Provides a standalone CLI entrypoint for running preflight diagnostics and
//! executing the complete CEMP mutation lifecycle through genuine Rust workflows
//! (`preview_rfem_model_workflow` -> `apply_rfem_model_workflow`).
//!
//! Safety controls:
//! - Fails closed if preflight conditions (Python exe, worker script, signing key, gRPC health) are unmet.
//! - Requires explicit `--approve-live-creation` flag to initiate any model mutation.
//! - Leaves the created scratch model open in RFEM GUI for manual operator inspection (`PRESERVED_IN_GUI`).

use cemp_mcp::workers::rfem::{
    get_approval_signing_key, locate_rfem_python_exe, locate_rfem_worker_script, RfemHealthParams,
    RfemModelApplyParams, RfemModelPreviewParams,
};
use cemp_mcp::workflows::rfem::{
    apply_rfem_model_workflow, create_benchmark_portal_frame, get_rfem_health_workflow,
    preview_rfem_model_workflow,
};
use serde_json::json;
use std::env;
use std::path::PathBuf;
use std::process::exit;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let mut preflight_only = false;
    let mut approve_live_creation = false;
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 9000;
    let mut workspace = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--preflight-only" => preflight_only = true,
            "--approve-live-creation" => approve_live_creation = true,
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
                eprintln!(
                    "Usage: cemp-rfem-harness [OPTIONS]\n\n\
                     Options:\n\
                     --preflight-only            Run preflight checks and report status\n\
                     --approve-live-creation     Explicit human approval for scratch model creation\n\
                     --host <HOST>               gRPC host (default: 127.0.0.1)\n\
                     --port <PORT>               gRPC port (default: 9000)\n\
                     --workspace <DIR>           Workspace directory (default: current dir)\n\
                     -h, --help                  Show help"
                );
                exit(0);
            }
            _ => {}
        }
        i += 1;
    }

    // 1. Evaluate Preflight Requirements
    let mut blockers: Vec<String> = Vec::new();

    let python_exe = locate_rfem_python_exe();
    if python_exe.is_none() {
        blockers.push("RFEM Python interpreter not found (CEMP_RFEM_PYTHON_EXE not set or default path missing)".to_string());
    }

    let worker_script = locate_rfem_worker_script();
    if worker_script.is_none() {
        blockers.push(
            "RFEM worker script not found (workers/rfem-python/cemp_rfem_worker.py)".to_string(),
        );
    }

    let signing_key_res = get_approval_signing_key();
    if let Err(key_err) = &signing_key_res {
        blockers.push(format!("Approval signing key not configured: {key_err}"));
    }

    let health_report = if python_exe.is_some() && worker_script.is_some() {
        match get_rfem_health_workflow(
            &workspace,
            &RfemHealthParams {
                host: Some(host.clone()),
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

    if preflight_only || !preflight_passed {
        let status = if preflight_passed {
            "PREFLIGHT_PASSED"
        } else {
            "BLOCKED"
        };
        let out = json!({
            "status": status,
            "preflight_passed": preflight_passed,
            "blockers": blockers,
            "python_exe": python_exe.map(|p| p.to_string_lossy().to_string()),
            "worker_script": worker_script.map(|p| p.to_string_lossy().to_string()),
            "signing_key_configured": signing_key_res.is_ok(),
            "health": health_report,
            "approved": approve_live_creation,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        if !preflight_passed {
            exit(2);
        }
        exit(0);
    }

    // 2. Enforce Explicit Live Creation Approval Gate
    if !approve_live_creation {
        let out = json!({
            "status": "BLOCKED — EXPLICIT LIVE MODEL APPROVAL REQUIRED",
            "message": "Live scratch model creation requires explicit --approve-live-creation flag.",
            "preflight_passed": true,
            "blockers": [],
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        exit(3);
    }

    // 3. Execute Canonical Benchmark Portal Frame Workflow
    eprintln!("[harness] Preflight passed and live model creation approved.");
    let model = create_benchmark_portal_frame();
    let scratch_name = format!("CEMP_SCRATCH_{}", chrono::Utc::now().timestamp());
    let project_id = "CEMP-M6-3-2".to_string();
    let revision = "1".to_string();

    eprintln!("[harness] Running cemp_model_preview workflow for target '{scratch_name}'...");
    let preview_params = RfemModelPreviewParams {
        model: model.clone(),
        target_model_name: scratch_name.clone(),
        project_id: Some(project_id.clone()),
        revision: Some(revision.clone()),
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

    eprintln!(
        "[harness] Preview OK: plan_hash={}, estimated_core_requests={}, validation_passed={}",
        preview_report.plan_hash,
        preview_report.estimated_core_requests,
        preview_report.validation_passed
    );

    // 4. Apply Model Mutation Workflow
    eprintln!("[harness] Running cemp_model_apply workflow...");
    let apply_params = RfemModelApplyParams {
        model,
        target_model_name: scratch_name.clone(),
        approved: true,
        approval_token: preview_report.approval_token,
        project_id: Some(project_id),
        revision: Some(revision),
        host: Some(host),
        port: Some(port),
        client_authorization_reference: Some("cemp-rfem-harness-cli".to_string()),
    };

    let apply_report = match apply_rfem_model_workflow(&workspace, &apply_params).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[harness] ERROR: Apply workflow failed: {e}");
            exit(1);
        }
    };

    eprintln!(
        "[harness] Apply OK: status={}, execution_mode={}, rfem_model_id={:?}",
        apply_report.status, apply_report.execution_mode, apply_report.rfem_model_id
    );
    eprintln!(
        "[harness] Requests: core_consumed={}, service_consumed={}",
        apply_report.core_requests_consumed, apply_report.service_requests_consumed
    );
    eprintln!(
        "[harness] Readback verification status: {}",
        apply_report.verification.status
    );
    eprintln!(
        "[harness] Lifecycle policy: Model PRESERVED_IN_GUI for engineer manual verification. No automatic deletion."
    );

    let output = json!({
        "status": "MUTATION_COMPLETED",
        "lifecycle_policy": "PRESERVED_IN_GUI",
        "report": apply_report,
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
    exit(0);
}
