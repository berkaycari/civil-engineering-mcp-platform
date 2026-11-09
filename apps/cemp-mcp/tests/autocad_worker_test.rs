//! M5.2 Integration tests for the AutoCAD .NET worker shim, instance discovery,
//! security guardrails, and M4 `WorkerRuntime` orchestration.

#[cfg(windows)]
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, WorkerHealthStatus};
use cemp_adapter_api::{PermissionScope, PlatformConstraint, SupportedArch, SupportedOs};
use cemp_mcp::workers::{
    autocad_m5_2_capabilities, build_autocad_worker_spec, register_autocad_worker,
    AutoCadPrerequisiteChecker, RuntimePrerequisiteChecker, WorkerAuditLog, WorkerRegistry,
    AUTOCAD_INSTANCE_DIR_ENV, AUTOCAD_WORKER_ID,
};
#[cfg(windows)]
use cemp_mcp::workers::{
    AutoCadInstanceRecord, DocumentListRequest, InstanceListRequest, InstanceListResponse,
    WorkerExecutionRequest, WorkerLifecycleState, WorkerRuntime, CAP_AUTOCAD_DOCUMENT_LIST,
    CAP_AUTOCAD_INSTANCE_LIST,
};
#[cfg(windows)]
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[cfg(windows)]
fn locate_built_worker_exe() -> Option<PathBuf> {
    let root = workspace_root();
    let release_exe = root.join(
        "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Release/net10.0/Cemp.AutoCad.Worker.exe",
    );
    if release_exe.is_file() {
        return Some(release_exe);
    }
    let debug_exe = root.join(
        "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Debug/net10.0/Cemp.AutoCad.Worker.exe",
    );
    if debug_exe.is_file() {
        return Some(debug_exe);
    }
    None
}

#[test]
fn test_autocad_worker_spec_and_prerequisite_validation() {
    let spec = build_autocad_worker_spec("Cemp.AutoCad.Worker.exe", ".");
    assert!(
        spec.validate().is_ok(),
        "AutoCAD worker spec must validate cleanly"
    );
    assert_eq!(spec.worker_id, AUTOCAD_WORKER_ID);
    assert!(!spec.environment_policy.inherit_parent_env);
    assert!(spec
        .environment_policy
        .allowlisted_parent_vars
        .contains(&"LOCALAPPDATA".to_string()));
    assert!(spec
        .environment_policy
        .allowlisted_parent_vars
        .contains(&AUTOCAD_INSTANCE_DIR_ENV.to_string()));
    assert_eq!(spec.allowed_capabilities.len(), 3);

    let checker = AutoCadPrerequisiteChecker::new();
    let win_x64 = PlatformConstraint::new(SupportedOs::Windows, SupportedArch::X86_64);
    let linux_x64 = PlatformConstraint::new(SupportedOs::Linux, SupportedArch::X86_64);

    assert!(checker.check_prerequisites(&spec, win_x64).is_ok());
    let linux_err = checker
        .check_prerequisites(&spec, linux_x64)
        .expect_err("Linux must be rejected for AutoCAD worker");
    assert!(linux_err.contains("Windows/x86_64"));

    let missing_acad_checker = AutoCadPrerequisiteChecker::with_required_autocad_executable(
        r"C:\NonExistent\AutoCAD\acad.exe",
    );
    let missing_err = missing_acad_checker
        .check_prerequisites(&spec, win_x64)
        .expect_err("Missing required AutoCAD executable must fail prerequisite check");
    assert!(missing_err.contains("not found"));

    let temp_dir = TempDir::new().unwrap();
    let mut reg = WorkerRegistry::new(
        vec![temp_dir.path().to_path_buf()],
        vec![temp_dir.path().to_path_buf()],
        WorkerAuditLog::new(32),
    )
    .unwrap();
    register_autocad_worker(&mut reg, "Cemp.AutoCad.Worker.exe", ".").unwrap();
    assert!(reg.get(AUTOCAD_WORKER_ID).is_some());
}

#[test]
fn test_forbidden_command_and_dynamic_execution_repository_scan() {
    let src_dir = workspace_root().join("workers/autocad-dotnet/src");
    assert!(
        src_dir.is_dir(),
        "workers/autocad-dotnet/src directory must exist"
    );

    let forbidden_tokens = [
        "SendStringToExecute",
        "SendCommand",
        "PostCommand",
        "ExecuteCommand",
        "acedCommand",
        "acedCmd",
        "InvokeLisp",
        "acedInvoke",
        "Process.Start",
    ];

    let mut cs_files = Vec::new();
    collect_cs_files(&src_dir, &mut cs_files);
    assert!(
        !cs_files.is_empty(),
        "Expected C# source files under workers/autocad-dotnet/src"
    );

    for file in cs_files {
        let content = fs::read_to_string(&file).expect("read C# source file");
        for token in forbidden_tokens {
            assert!(
                !content.contains(token),
                "Forbidden dynamic/command API token '{}' found in '{}'",
                token,
                file.display()
            );
        }
    }
}

fn collect_cs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name != "bin" && name != "obj" {
                collect_cs_files(&path, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("cs") {
            out.push(path);
        }
    }
}

#[test]
fn test_autocad_capabilities_contract_definitions() {
    let caps_m5_2 = autocad_m5_2_capabilities();
    assert_eq!(caps_m5_2.len(), 2);
    for cap in &caps_m5_2 {
        assert!(cap.validate().is_ok());
        assert_eq!(cap.required_permission, PermissionScope::ReadOnly);
        assert!(!cap.requires_approval);
    }

    let caps = cemp_mcp::workers::autocad_m5_capabilities();
    assert_eq!(caps.len(), 3);
    assert!(caps
        .iter()
        .any(|c| c.id == cemp_mcp::workers::CAP_AUTOCAD_DRAWING_INSPECT));
    for cap in &caps {
        assert!(cap.validate().is_ok());
        assert_eq!(cap.required_permission, PermissionScope::ReadOnly);
        assert!(!cap.requires_approval);
    }
}

#[cfg(windows)]
#[tokio::test]
async fn test_real_csharp_shim_handshake_zero_instances_and_degraded_health() {
    let Some(worker_exe) = locate_built_worker_exe() else {
        panic!("Cemp.AutoCad.Worker.exe must be built before running Windows integration tests");
    };

    let exe_dir = worker_exe.parent().expect("worker exe dir").to_path_buf();
    let temp_dir = TempDir::new().expect("temp dir");
    let instance_dir = temp_dir.path().join("instances");
    fs::create_dir_all(&instance_dir).expect("create instance dir");

    let audit_log = WorkerAuditLog::new(128);
    let mut registry = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp_dir.path().to_path_buf()],
        audit_log,
    )
    .expect("create registry");

    let mut spec = build_autocad_worker_spec(&worker_exe, temp_dir.path());
    spec.environment_policy.fixed_env.insert(
        AUTOCAD_INSTANCE_DIR_ENV.to_string(),
        instance_dir.display().to_string(),
    );
    spec.environment_policy
        .fixed_env
        .insert("CEMP_AUTOCAD_ALLOW_TEST_HOST".to_string(), "1".to_string());
    registry.register(spec).expect("register cemp-autocad");

    let mut runtime = WorkerRuntime::new(registry, Some(temp_dir.path().to_path_buf()));

    let snapshot = runtime
        .start_worker(AUTOCAD_WORKER_ID)
        .await
        .expect("start cemp-autocad worker with 0 instances");
    assert_eq!(snapshot.state, WorkerLifecycleState::Ready);
    assert!(snapshot
        .negotiated_capabilities
        .contains(&CAP_AUTOCAD_INSTANCE_LIST.to_string()));
    assert!(snapshot
        .negotiated_capabilities
        .contains(&CAP_AUTOCAD_DOCUMENT_LIST.to_string()));

    let health = runtime
        .check_worker_health(AUTOCAD_WORKER_ID, false)
        .await
        .expect("check worker health");
    assert!(
        matches!(health, WorkerHealthStatus::Degraded { .. }),
        "Expected Degraded health when 0 AutoCAD instances are attached, got {health:?}"
    );

    // 1. Execute autocad.instance.list -> 0 instances
    let list_outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: "op-inst-list-empty".to_string(),
            capability_id: CAP_AUTOCAD_INSTANCE_LIST.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 3_000,
            payload: serde_json::to_value(InstanceListRequest {
                include_unreachable: false,
            })
            .unwrap(),
        })
        .await
        .expect("execute autocad.instance.list");

    assert_eq!(list_outcome.state, OperationState::Succeeded);
    let parsed_list: InstanceListResponse =
        serde_json::from_value(list_outcome.data.expect("instance list data")).unwrap();
    assert!(parsed_list.instances.is_empty());

    // 2. Execute autocad.document.list with 0 instances -> deterministic NO_AUTOCAD_INSTANCE failure
    let doc_outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: "op-doc-list-no-inst".to_string(),
            capability_id: CAP_AUTOCAD_DOCUMENT_LIST.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 3_000,
            payload: serde_json::to_value(DocumentListRequest { instance_id: None }).unwrap(),
        })
        .await
        .expect("execute autocad.document.list");

    assert_eq!(doc_outcome.state, OperationState::Failed);
    let err = doc_outcome.error.expect("structured error");
    assert_eq!(err.code, "NO_AUTOCAD_INSTANCE");

    runtime
        .stop_worker(AUTOCAD_WORKER_ID, "test complete")
        .await
        .expect("stop cemp-autocad worker");
    assert_eq!(
        runtime.worker_state(AUTOCAD_WORKER_ID).unwrap(),
        WorkerLifecycleState::Stopped
    );
}

#[cfg(windows)]
#[tokio::test]
async fn test_real_csharp_shim_stale_and_unsupported_instance_diagnostics() {
    let Some(worker_exe) = locate_built_worker_exe() else {
        panic!("Cemp.AutoCad.Worker.exe must be built before running Windows integration tests");
    };

    let exe_dir = worker_exe.parent().expect("worker exe dir").to_path_buf();
    let temp_dir = TempDir::new().expect("temp dir");
    let instance_dir = temp_dir.path().join("instances");
    fs::create_dir_all(&instance_dir).expect("create instance dir");

    // Write an AutoCAD LT record and a dead PID record
    let lt_record = AutoCadInstanceRecord {
        schema_version: "1.0".to_string(),
        instance_id: "acad-lt-test".to_string(),
        pid: std::process::id(),
        process_start_time_utc_filetime: 134_000_000_000_000_000,
        process_start_time_utc: "2026-11-09T00:00:00Z".to_string(),
        executable_path: r"C:\Program Files\Autodesk\AutoCAD LT 2027\acadlt.exe".to_string(),
        product_name: "AutoCAD LT 2027".to_string(),
        product_series: "R26.0".to_string(),
        product_version: "26.0.0.0".to_string(),
        hosted_runtime: ".NET 10.0".to_string(),
        plugin_version: "0.1.0".to_string(),
        bridge_protocol_version: "cemp.autocad.bridge.v1".to_string(),
        pipe_name: "cemp-acad-lt-pipe".to_string(),
        handshake_nonce_hex: "a".repeat(64),
    };
    fs::write(
        instance_dir.join("instance-lt.json"),
        serde_json::to_string_pretty(&lt_record).unwrap(),
    )
    .unwrap();

    let dead_pid_record = AutoCadInstanceRecord {
        schema_version: "1.0".to_string(),
        instance_id: "acad-dead-pid".to_string(),
        pid: 999_999_999,
        process_start_time_utc_filetime: 134_000_000_000_000_000,
        process_start_time_utc: "2026-11-09T00:00:00Z".to_string(),
        executable_path: r"D:\Autocad\AutoCAD 2027\acad.exe".to_string(),
        product_name: "AutoCAD 2027".to_string(),
        product_series: "R26.0".to_string(),
        product_version: "26.0.0.0".to_string(),
        hosted_runtime: ".NET 10.0".to_string(),
        plugin_version: "0.1.0".to_string(),
        bridge_protocol_version: "cemp.autocad.bridge.v1".to_string(),
        pipe_name: "cemp-acad-dead-pipe".to_string(),
        handshake_nonce_hex: "b".repeat(64),
    };
    fs::write(
        instance_dir.join("instance-dead.json"),
        serde_json::to_string_pretty(&dead_pid_record).unwrap(),
    )
    .unwrap();

    let audit_log = WorkerAuditLog::new(128);
    let mut registry = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp_dir.path().to_path_buf()],
        audit_log,
    )
    .unwrap();

    let mut spec = build_autocad_worker_spec(&worker_exe, temp_dir.path());
    spec.environment_policy.fixed_env.insert(
        AUTOCAD_INSTANCE_DIR_ENV.to_string(),
        instance_dir.display().to_string(),
    );
    spec.environment_policy
        .fixed_env
        .insert("CEMP_AUTOCAD_ALLOW_TEST_HOST".to_string(), "1".to_string());
    registry.register(spec).unwrap();

    let mut runtime = WorkerRuntime::new(registry, Some(temp_dir.path().to_path_buf()));
    runtime.start_worker(AUTOCAD_WORKER_ID).await.unwrap();

    let list_outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: "op-inst-list-diag".to_string(),
            capability_id: CAP_AUTOCAD_INSTANCE_LIST.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 3_000,
            payload: json!({ "include_unreachable": false }),
        })
        .await
        .unwrap();

    assert_eq!(list_outcome.state, OperationState::Succeeded);
    let parsed: InstanceListResponse = serde_json::from_value(list_outcome.data.unwrap()).unwrap();
    assert!(parsed.instances.is_empty());
    assert_eq!(parsed.skipped_records.len(), 2);
    assert!(parsed
        .skipped_records
        .iter()
        .any(|s| s.reason_code == "UNSUPPORTED_HOST_PRODUCT"));
    assert!(parsed
        .skipped_records
        .iter()
        .any(|s| s.reason_code == "PROCESS_NOT_RUNNING"));

    // Verify doc list returns UNSUPPORTED_HOST_PRODUCT when an unsupported host record is present
    let doc_outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: "op-doc-list-lt".to_string(),
            capability_id: CAP_AUTOCAD_DOCUMENT_LIST.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 3_000,
            payload: json!({}),
        })
        .await
        .unwrap();

    assert_eq!(doc_outcome.state, OperationState::Failed);
    assert_eq!(doc_outcome.error.unwrap().code, "UNSUPPORTED_HOST_PRODUCT");

    runtime
        .stop_worker(AUTOCAD_WORKER_ID, "done")
        .await
        .unwrap();
}
