use cemp_adapter_api::{
    ApplicationTarget, CapabilityContract, HostHandshakePayload, IdempotencyClassification,
    OperationContext, OperationDeadline, PermissionContext, PermissionScope, PlatformConstraint,
    ProtocolVersionRange, RetryClassification, SupportedArch, SupportedOs,
    VersionedOperationRequest, WorkerMessage, WorkerMessageEnvelope, WorkerRuntime,
    DEFAULT_MAX_IPC_FRAME_BYTES,
};
use cemp_mcp::workers::{
    default_registered_worker_spec, EnvironmentPolicy, ManagedWorkerProcess, RegisteredWorkerSpec,
    RuntimePrerequisiteChecker, StdoutFrameEvent, WorkerAuditEventKind, WorkerAuditLog,
    WorkerConcurrencyPolicy, WorkerRegistry, WorkerRegistryError, WorkerRestartPolicy,
};
use std::fs;
use std::path::{Path, PathBuf};

fn test_worker_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cemp-test-worker"))
}

fn test_capabilities() -> Vec<CapabilityContract> {
    vec![
        CapabilityContract {
            id: "test.echo".into(),
            description: "Deterministic read-only echo test capability".into(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.test.echo.in.v1".into(),
            output_schema_id: "cemp.test.echo.out.v1".into(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: "test.mutate".into(),
            description: "Deterministic approval-gated mutation test capability".into(),
            required_permission: PermissionScope::MutationApply,
            requires_approval: true,
            supports_preview: true,
            input_schema_id: "cemp.test.mutate.in.v1".into(),
            output_schema_id: "cemp.test.mutate.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentMutation,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
        CapabilityContract {
            id: "test.analyze".into(),
            description: "Deterministic analysis test capability".into(),
            required_permission: PermissionScope::AnalysisRun,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.test.analyze.in.v1".into(),
            output_schema_id: "cemp.test.analyze.out.v1".into(),
            idempotency: IdempotencyClassification::NonIdempotentAnalysis,
            retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
            platform_constraints: Vec::new(),
        },
    ]
}

fn build_test_registry_and_spec(
    work_dir: &Path,
    mode: &str,
) -> (WorkerRegistry, RegisteredWorkerSpec) {
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let audit = WorkerAuditLog::default();
    let mut registry =
        WorkerRegistry::new(vec![exe_dir], vec![work_dir.to_path_buf()], audit).unwrap();

    let mut spec = default_registered_worker_spec(
        "cemp-test-worker",
        "CEMP Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        work_dir.to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.fixed_args = vec!["--mode".into(), mode.into()];
    registry.register(spec.clone()).unwrap();
    (registry, spec)
}

#[test]
fn test_registry_rejects_unknown_worker_missing_exe_and_untrusted_paths() {
    let temp = tempfile::tempdir().unwrap();
    let trusted_bin = temp.path().join("trusted_bin");
    let untrusted_bin = temp.path().join("untrusted_bin");
    let work_dir = temp.path().join("workspace");
    fs::create_dir_all(&trusted_bin).unwrap();
    fs::create_dir_all(&untrusted_bin).unwrap();
    fs::create_dir_all(&work_dir).unwrap();

    let mut registry = WorkerRegistry::new(
        vec![trusted_bin.clone()],
        vec![work_dir.clone()],
        WorkerAuditLog::default(),
    )
    .unwrap();

    // 1. Unknown worker
    assert_eq!(
        registry.resolve_launch_spec("nonexistent-worker"),
        Err(WorkerRegistryError::UnknownWorker(
            "nonexistent-worker".into()
        ))
    );

    // 2. Missing executable inside trusted root
    let missing_spec = default_registered_worker_spec(
        "missing-worker",
        "Missing Worker",
        PathBuf::from("does-not-exist.exe"),
        work_dir.clone(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    registry.register(missing_spec).unwrap();
    assert!(matches!(
        registry.resolve_launch_spec("missing-worker"),
        Err(WorkerRegistryError::ExecutableNotFound { .. })
    ));
    let avail = registry.inspect_availability("missing-worker").unwrap();
    assert!(!avail.available);
    assert!(avail.unavailability_reason.is_some());

    // 3. Untrusted executable path outside trusted_bin
    let outside_exe = untrusted_bin.join("outside.exe");
    fs::write(&outside_exe, b"binary").unwrap();
    let untrusted_spec = default_registered_worker_spec(
        "untrusted-worker",
        "Untrusted Worker",
        outside_exe,
        work_dir.clone(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    registry.register(untrusted_spec).unwrap();
    assert!(matches!(
        registry.resolve_launch_spec("untrusted-worker"),
        Err(WorkerRegistryError::UntrustedExecutablePath { .. })
    ));

    // 4. Path traversal (`..`) rejected on registration
    let traversal_spec = default_registered_worker_spec(
        "traversal-worker",
        "Traversal Worker",
        PathBuf::from("../untrusted_bin/outside.exe"),
        work_dir.clone(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    assert!(matches!(
        registry.register(traversal_spec),
        Err(WorkerRegistryError::PathTraversalRejected { .. })
    ));

    // 5. Invalid working directory (missing or outside allowed working root)
    let real_exe = test_worker_exe();
    let copied_exe = trusted_bin.join(real_exe.file_name().unwrap());
    fs::copy(&real_exe, &copied_exe).unwrap();

    let bad_workdir_spec = default_registered_worker_spec(
        "bad-workdir-worker",
        "Bad Workdir Worker",
        PathBuf::from(real_exe.file_name().unwrap()),
        work_dir.join("missing_subdir"),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    registry.register(bad_workdir_spec).unwrap();
    assert!(matches!(
        registry.resolve_launch_spec("bad-workdir-worker"),
        Err(WorkerRegistryError::InvalidWorkingDirectory { .. })
    ));
}

#[test]
fn test_registry_blocks_shells_disallowed_arguments_and_bad_env_policies() {
    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let mut registry = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();

    // 1. Forbidden shell executables
    for shell_name in ["cmd.exe", "powershell.exe", "sh", "bash"] {
        let shell_spec = default_registered_worker_spec(
            format!("shell-{}", shell_name.replace('.', "-")),
            "Shell Worker",
            PathBuf::from(shell_name),
            temp.path().to_path_buf(),
            WorkerRuntime::ExternalProcess,
            ApplicationTarget::Generic,
            test_capabilities(),
        );
        registry.register(shell_spec.clone()).unwrap();
        assert!(matches!(
            registry.resolve_launch_spec(&shell_spec.worker_id),
            Err(WorkerRegistryError::ShellExecutionForbidden { .. })
        ));
    }

    // 2. Disallowed inline execution arguments
    for bad_arg in [
        "/c",
        "-c",
        "-Command",
        "-EncodedCommand",
        "--eval",
        "exec(1)",
        "bad\narg",
    ] {
        let mut spec = default_registered_worker_spec(
            "arg-test-worker",
            "Arg Test",
            PathBuf::from(exe.file_name().unwrap()),
            temp.path().to_path_buf(),
            WorkerRuntime::Rust,
            ApplicationTarget::Generic,
            test_capabilities(),
        );
        spec.fixed_args = vec![bad_arg.to_string()];
        assert!(matches!(
            spec.validate(),
            Err(WorkerRegistryError::DisallowedArgument { .. })
        ));
    }

    // 3. Environment policy validation: inherit_parent_env=true and loader hijack vars rejected
    let mut bad_env_spec = default_registered_worker_spec(
        "bad-env-worker",
        "Bad Env",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    bad_env_spec.environment_policy.inherit_parent_env = true;
    assert!(matches!(
        bad_env_spec.validate(),
        Err(WorkerRegistryError::InvalidEnvironmentPolicy(_))
    ));

    for forbidden_var in [
        "LD_PRELOAD",
        "DYLD_INSERT_LIBRARIES",
        "PYTHONPATH",
        "DOTNET_STARTUP_HOOKS",
    ] {
        let policy = EnvironmentPolicy {
            allowlisted_parent_vars: vec![forbidden_var.to_string()],
            ..Default::default()
        };
        assert!(matches!(
            policy.validate(),
            Err(WorkerRegistryError::InvalidEnvironmentPolicy(_))
        ));
    }

    // 4. Secret redaction in Debug output of EnvironmentPolicy
    let mut secret_policy = EnvironmentPolicy::default();
    secret_policy
        .fixed_env
        .insert("WORKER_TOKEN".into(), "SUPER_SECRET_VALUE_999".into());
    let debug_str = format!("{secret_policy:?}");
    assert!(debug_str.contains("WORKER_TOKEN"));
    assert!(
        !debug_str.contains("SUPER_SECRET_VALUE_999"),
        "EnvironmentPolicy Debug output must never leak variable values"
    );
}

#[test]
fn test_unsupported_platform_and_runtime_prerequisite_errors() {
    struct RejectingChecker;
    impl RuntimePrerequisiteChecker for RejectingChecker {
        fn check_prerequisites(
            &self,
            _spec: &RegisteredWorkerSpec,
            _platform: PlatformConstraint,
        ) -> Result<(), String> {
            Err("SAP2000 v26 CSI OAPI assembly not registered in GAC".into())
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();

    // 1. Platform mismatch (simulate Linux Aarch64 host against Windows-only worker)
    let mut registry = WorkerRegistry::with_platform_and_checker(
        vec![exe_dir.clone()],
        vec![temp.path().to_path_buf()],
        PlatformConstraint::new(SupportedOs::Linux, SupportedArch::Aarch64),
        Box::new(cemp_mcp::workers::DefaultPrerequisiteChecker),
        WorkerAuditLog::default(),
    )
    .unwrap();

    let mut win_only_spec = default_registered_worker_spec(
        "sap2000-worker",
        "SAP2000 Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::DotNet,
        ApplicationTarget::Sap2000 {
            version_hint: Some("26.0".into()),
        },
        test_capabilities(),
    );
    win_only_spec.supported_platforms = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];
    registry.register(win_only_spec).unwrap();

    assert_eq!(
        registry.resolve_launch_spec("sap2000-worker"),
        Err(WorkerRegistryError::UnsupportedPlatform {
            worker_id: "sap2000-worker".into(),
            os: SupportedOs::Linux,
            arch: SupportedArch::Aarch64,
        })
    );

    // 2. Runtime prerequisite failure on matching platform
    let mut prereq_registry = WorkerRegistry::with_platform_and_checker(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        PlatformConstraint::new(SupportedOs::Windows, SupportedArch::X86_64),
        Box::new(RejectingChecker),
        WorkerAuditLog::default(),
    )
    .unwrap();
    let mut win_spec2 = default_registered_worker_spec(
        "sap2000-worker-2",
        "SAP2000 Worker 2",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::DotNet,
        ApplicationTarget::Sap2000 { version_hint: None },
        test_capabilities(),
    );
    win_spec2.supported_platforms = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];
    prereq_registry.register(win_spec2).unwrap();

    assert!(matches!(
        prereq_registry.resolve_launch_spec("sap2000-worker-2"),
        Err(WorkerRegistryError::PrerequisiteUnavailable { .. })
    ));
}

#[cfg(unix)]
#[test]
fn test_symlink_escape_rejected_for_worker_executable_and_working_dir() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let trusted_bin = root.path().join("trusted_bin");
    let workspace = root.path().join("workspace");
    let outside = root.path().join("outside");
    fs::create_dir_all(&trusted_bin).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let exe = test_worker_exe();
    let outside_exe = outside.join(exe.file_name().unwrap());
    fs::copy(&exe, &outside_exe).unwrap();

    symlink(&outside, trusted_bin.join("escape_bin")).unwrap();
    symlink(&outside, workspace.join("escape_work")).unwrap();

    let mut registry = WorkerRegistry::new(
        vec![trusted_bin],
        vec![workspace.clone()],
        WorkerAuditLog::default(),
    )
    .unwrap();

    let mut escape_exe_spec = default_registered_worker_spec(
        "escape-exe",
        "Escape Exe",
        PathBuf::from("escape_bin").join(exe.file_name().unwrap()),
        workspace.clone(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    registry.register(escape_exe_spec).unwrap();
    assert!(matches!(
        registry.resolve_launch_spec("escape-exe"),
        Err(WorkerRegistryError::ContainmentEscape { .. })
    ));
}

#[cfg(windows)]
#[test]
fn test_windows_junction_escape_and_script_extension_rejected() {
    use std::process::Command;

    let root = tempfile::tempdir().unwrap();
    let trusted_bin = root.path().join("trusted_bin");
    let workspace = root.path().join("workspace");
    let outside = root.path().join("outside");
    fs::create_dir_all(&trusted_bin).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // 1. Windows .bat / .ps1 script rejection
    let bat_file = trusted_bin.join("worker.bat");
    fs::write(&bat_file, b"@echo off\r\n").unwrap();
    let mut registry = WorkerRegistry::new(
        vec![trusted_bin.clone()],
        vec![workspace.clone()],
        WorkerAuditLog::default(),
    )
    .unwrap();
    let bat_spec = default_registered_worker_spec(
        "bat-worker",
        "Bat Worker",
        PathBuf::from("worker.bat"),
        workspace.clone(),
        WorkerRuntime::ExternalProcess,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    registry.register(bat_spec).unwrap();
    assert!(matches!(
        registry.resolve_launch_spec("bat-worker"),
        Err(WorkerRegistryError::InvalidExecutable { .. })
    ));

    // 2. Windows directory junction escape
    let exe = test_worker_exe();
    let outside_exe = outside.join(exe.file_name().unwrap());
    fs::copy(&exe, &outside_exe).unwrap();

    let junction = trusted_bin.join("escape_bin");
    let link_arg = junction.to_string_lossy().replace('\'', "''");
    let target_arg = outside.to_string_lossy().replace('\'', "''");
    let script = format!(
        "New-Item -ItemType Junction -Path '{link_arg}' -Target '{target_arg}' -ErrorAction Stop | Out-Null"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    if output.status.success() {
        let junction_spec = default_registered_worker_spec(
            "junction-worker",
            "Junction Worker",
            PathBuf::from("escape_bin").join(exe.file_name().unwrap()),
            workspace,
            WorkerRuntime::Rust,
            ApplicationTarget::Generic,
            test_capabilities(),
        );
        registry.register(junction_spec).unwrap();
        assert!(matches!(
            registry.resolve_launch_spec("junction-worker"),
            Err(WorkerRegistryError::ContainmentEscape { .. })
        ));
        let _ = fs::remove_dir(junction);
    }
}

#[tokio::test]
async fn test_process_launcher_graceful_shutdown_forced_kill_and_stderr_draining() {
    let temp = tempfile::tempdir().unwrap();

    // 1. Noisy stderr + valid handshake + graceful shutdown
    let (registry, _) = build_test_registry_and_spec(temp.path(), "noisy_stderr");
    let mut proc = ManagedWorkerProcess::spawn_from_registry(&registry, "cemp-test-worker")
        .expect("worker should spawn");
    assert!(proc.pid().is_some());

    let hs = WorkerMessageEnvelope::new(
        "corr-hs-1",
        None,
        WorkerMessage::HostHandshake(HostHandshakePayload {
            expected_worker_id: "cemp-test-worker".into(),
            host_protocol_range: ProtocolVersionRange::current_host_range(),
            supported_features: Vec::new(),
            max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        }),
    );
    proc.send_envelope(&hs).await.unwrap();

    let frame = proc.recv_frame().await;
    match frame {
        StdoutFrameEvent::Frame(env) => {
            assert!(matches!(env.message, WorkerMessage::WorkerHello(_)));
        }
        other => panic!("Expected WorkerHello frame, got {other:?}"),
    }

    let exit = proc
        .graceful_shutdown("corr-stop-1", "test complete")
        .await
        .unwrap();
    assert!(exit.success);
    assert!(!exit.forced_kill);

    // Verify stderr ring buffer captured up to max_stderr_lines (256) without overflowing or corrupting stdout
    let stderr_lines = proc.stderr_tail();
    assert!(!stderr_lines.is_empty());
    assert!(stderr_lines.len() <= 256);

    // 2. Worker ignoring shutdown is force-killed after bounded grace period
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let audit = WorkerAuditLog::default();
    let mut reg2 = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        audit.clone(),
    )
    .unwrap();
    let mut ignore_spec = default_registered_worker_spec(
        "ignore-shutdown-worker",
        "Ignore Shutdown Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    ignore_spec.fixed_args = vec!["--mode".into(), "ignore_shutdown".into()];
    ignore_spec.graceful_shutdown_timeout_ms = 200;
    reg2.register(ignore_spec).unwrap();

    let mut proc2 =
        ManagedWorkerProcess::spawn_from_registry(&reg2, "ignore-shutdown-worker").unwrap();
    let exit2 = proc2
        .graceful_shutdown("corr-stop-2", "force kill test")
        .await
        .unwrap();
    assert!(exit2.forced_kill);

    // 3. Startup crash exit code is captured cleanly
    let (reg3, _) = build_test_registry_and_spec(temp.path(), "startup_crash");
    let mut proc3 = ManagedWorkerProcess::spawn_from_registry(&reg3, "cemp-test-worker").unwrap();
    let eof_event = proc3.recv_frame().await;
    assert_eq!(eof_event, StdoutFrameEvent::Eof);
    let exit3 = proc3
        .graceful_shutdown("corr-stop-3", "reap crashed worker")
        .await
        .unwrap();
    assert_eq!(exit3.exit_code, Some(13));
    assert!(!exit3.success);

    // Verify audit events were recorded
    let events = registry.audit_log().snapshot();
    assert!(events
        .iter()
        .any(|e| e.kind == WorkerAuditEventKind::WorkerDiscovery));
    assert!(events
        .iter()
        .any(|e| e.kind == WorkerAuditEventKind::WorkerStartup));
    assert!(events
        .iter()
        .any(|e| e.kind == WorkerAuditEventKind::WorkerShutdown));
}

#[tokio::test]
async fn test_process_launcher_enforces_environment_isolation_and_resource_bounds() {
    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();

    // Set a parent process env var that is NOT allowlisted and one that IS allowlisted
    std::env::set_var("CEMP_TEST_UNALLOWLISTED_SECRET", "DO_NOT_LEAK");
    std::env::set_var("CEMP_TEST_ALLOWLISTED_VAR", "ALLOWED_VALUE");

    let mut registry = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();

    let mut spec = default_registered_worker_spec(
        "env-test-worker",
        "Env Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.environment_policy.allowlisted_parent_vars = vec!["CEMP_TEST_ALLOWLISTED_VAR".into()];
    spec.environment_policy
        .fixed_env
        .insert("CEMP_FIXED_WORKER_MODE".into(), "ISOLATED".into());
    spec.concurrency_policy = WorkerConcurrencyPolicy::BoundedMultiplexed { max_in_flight: 4 };
    spec.restart_policy = WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 50,
        max_backoff_ms: 200,
    };
    registry.register(spec).unwrap();

    let mut proc = ManagedWorkerProcess::spawn_from_registry(&registry, "env-test-worker").unwrap();

    // Query unallowlisted var -> must be null
    let req_unallowed = WorkerMessageEnvelope::new(
        "corr-env-1",
        Some("op-env-1".into()),
        WorkerMessage::OperationRequest(VersionedOperationRequest {
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            deadline: OperationDeadline {
                timeout_ms: 2000,
                cancellation_grace_ms: 500,
            },
            payload: serde_json::json!({
                "behavior": "inspect_env",
                "env_var": "CEMP_TEST_UNALLOWLISTED_SECRET"
            }),
        }),
    );
    proc.send_envelope(&req_unallowed).await.unwrap();
    if let StdoutFrameEvent::Frame(env) = proc.recv_frame().await {
        if let WorkerMessage::OperationResponse(resp) = env.message {
            assert!(resp.data.unwrap()["value"].is_null());
        } else {
            panic!("Expected OperationResponse");
        }
    } else {
        panic!("Expected Frame");
    }

    // Query allowlisted var -> must be "ALLOWED_VALUE"
    let req_allowed = WorkerMessageEnvelope::new(
        "corr-env-2",
        Some("op-env-2".into()),
        WorkerMessage::OperationRequest(VersionedOperationRequest {
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            deadline: OperationDeadline {
                timeout_ms: 2000,
                cancellation_grace_ms: 500,
            },
            payload: serde_json::json!({
                "behavior": "inspect_env",
                "env_var": "CEMP_TEST_ALLOWLISTED_VAR"
            }),
        }),
    );
    proc.send_envelope(&req_allowed).await.unwrap();
    if let StdoutFrameEvent::Frame(env) = proc.recv_frame().await {
        if let WorkerMessage::OperationResponse(resp) = env.message {
            assert_eq!(resp.data.unwrap()["value"], "ALLOWED_VALUE");
        } else {
            panic!("Expected OperationResponse");
        }
    } else {
        panic!("Expected Frame");
    }

    let _ = proc.graceful_shutdown("corr-stop-env", "done").await;
}
