use cemp_adapter_api::{
    ApplicationTarget, CapabilityContract, HostHandshakePayload, IdempotencyClassification,
    OperationContext, OperationDeadline, OperationState, PermissionContext, PermissionScope,
    PlatformConstraint, ProtocolVersionRange, RetryClassification, SupportedArch, SupportedOs,
    VerificationLevel, VersionedOperationRequest, WorkerHealthStatus, WorkerMessage,
    WorkerMessageEnvelope, WorkerRuntime, DEFAULT_MAX_IPC_FRAME_BYTES,
};
use cemp_mcp::tools::handle_project_init;
use cemp_mcp::workers::{
    default_registered_worker_spec, EnvironmentPolicy, ManagedWorkerProcess, RegisteredWorkerSpec,
    RuntimePrerequisiteChecker, StdoutFrameEvent, WorkerAuditEventKind, WorkerAuditLog,
    WorkerConcurrencyPolicy, WorkerExecutionRequest, WorkerLifecycleState, WorkerRegistry,
    WorkerRegistryError, WorkerRestartPolicy, WorkerRuntime as HostWorkerRuntime,
    WorkerRuntimeError,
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&copied_exe).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&copied_exe, perms).unwrap();
    }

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

    let escape_exe_spec = default_registered_worker_spec(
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
        .any(|e| e.event_kind == WorkerAuditEventKind::WorkerDiscovery));
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::WorkerStartup));
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::WorkerShutdown));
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
            artifact_root: None,
            input_artifacts: Vec::new(),
            output_slots: Vec::new(),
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
            artifact_root: None,
            input_artifacts: Vec::new(),
            output_slots: Vec::new(),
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

// =============================================================================
// M4.3 — Worker IPC, Handshake, Lifecycle, Timeout, Cancellation & Reconciliation
// =============================================================================

#[tokio::test]
async fn test_handshake_and_capability_negotiation_matrix() {
    let temp = tempfile::tempdir().unwrap();

    // 1. Valid handshake transitions to Ready and negotiates capabilities
    let (reg_valid, _) = build_test_registry_and_spec(temp.path(), "valid");
    let mut rt_valid = HostWorkerRuntime::new(reg_valid, Some(temp.path().to_path_buf()));
    let snap = rt_valid.start_worker("cemp-test-worker").await.unwrap();
    assert_eq!(snap.state, WorkerLifecycleState::Ready);
    assert_eq!(
        snap.negotiated_capabilities,
        vec![
            "test.analyze".to_string(),
            "test.echo".to_string(),
            "test.mutate".to_string()
        ]
    );
    let health = rt_valid
        .check_worker_health("cemp-test-worker", false)
        .await
        .unwrap();
    assert!(matches!(health, WorkerHealthStatus::Healthy { .. }));
    let _ = rt_valid.shutdown_all("test complete").await;
    assert_eq!(
        rt_valid.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Stopped
    );

    // 2. Negative handshake modes must all fail before Ready and leave worker Faulted/Crashed
    let failure_modes = [
        "incompatible_major",
        "incompatible_minor",
        "wrong_worker_id",
        "wrong_runtime_target",
        "duplicate_capability",
        "unregistered_capability",
        "permission_escalation",
        "unknown_required_feature",
        "invalid_handshake_json",
        "oversized_handshake",
        "unexpected_stdout",
        "startup_crash",
    ];

    for mode in failure_modes {
        let (reg, _) = build_test_registry_and_spec(temp.path(), mode);
        let mut rt = HostWorkerRuntime::new(reg, None);
        let err = rt
            .start_worker("cemp-test-worker")
            .await
            .expect_err(&format!("handshake mode '{mode}' must be rejected"));
        let state = rt.worker_state("cemp-test-worker").unwrap();
        assert!(
            matches!(
                state,
                WorkerLifecycleState::Faulted | WorkerLifecycleState::Crashed
            ),
            "mode '{mode}' produced unexpected state {state:?} (err={err})"
        );
    }

    // 3. Startup hang timeout
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let mut reg_hang = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();
    let mut hang_spec = default_registered_worker_spec(
        "hang-worker",
        "Hang Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    hang_spec.fixed_args = vec!["--mode".into(), "startup_hang".into()];
    hang_spec.startup_timeout_ms = 150;
    reg_hang.register(hang_spec).unwrap();

    let mut rt_hang = HostWorkerRuntime::new(reg_hang, None);
    let hang_err = rt_hang.start_worker("hang-worker").await.unwrap_err();
    assert!(matches!(
        hang_err,
        WorkerRuntimeError::HandshakeTimeout { .. }
    ));
    assert_eq!(
        rt_hang.worker_state("hang-worker").unwrap(),
        WorkerLifecycleState::Faulted
    );
}

#[tokio::test]
async fn test_operation_execution_permissions_approvals_revisions_and_correlation() {
    let temp = tempfile::tempdir().unwrap();
    let proj_init = handle_project_init(temp.path(), "RuntimeTestProject", None).unwrap();

    let (reg, _) = build_test_registry_and_spec(temp.path(), "valid");
    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    // 1. Read-only echo with progress event
    let echo_outcome = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-echo-1".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext {
                project_id: Some(proj_init.project_id.clone()),
                expected_revision: Some(1),
                preview_token: None,
                target_artifact_path: None,
            },
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "emit_progress": true, "beam": "B1" }),
        })
        .await
        .unwrap();
    assert_eq!(echo_outcome.state, OperationState::Succeeded);
    assert_eq!(echo_outcome.progress_events.len(), 1);
    assert_eq!(echo_outcome.progress_events[0].percent_complete, Some(50));
    assert_eq!(
        echo_outcome.verification_level,
        VerificationLevel::ContractVerified
    );

    // 2. Duplicate operation_id is rejected
    let dup_op_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-echo-1".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert_eq!(
        dup_op_err,
        WorkerRuntimeError::DuplicateOperationId("op-echo-1".into())
    );

    // 3. Insufficient permission for mutation (ReadOnly granted, MutationApply required)
    let perm_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-denied".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: true,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert_eq!(
        perm_err,
        WorkerRuntimeError::PermissionDenied {
            capability_id: "test.mutate".into(),
            required: PermissionScope::MutationApply,
            granted: PermissionScope::ReadOnly,
        }
    );

    // 4. Missing approval for mutation (approved = false)
    let approval_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-unapproved".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert_eq!(
        approval_err,
        WorkerRuntimeError::ApprovalRequired {
            capability_id: "test.mutate".into(),
        }
    );

    // 5. Revision precondition mismatch
    let rev_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-stale-rev".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext {
                project_id: Some(proj_init.project_id.clone()),
                expected_revision: Some(99),
                preview_token: None,
                target_artifact_path: None,
            },
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert_eq!(
        rev_err,
        WorkerRuntimeError::RevisionMismatch {
            expected: 99,
            actual: 1,
        }
    );

    // 6. Approved mutation with valid revision precondition succeeds
    let mut_outcome = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-valid".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext {
                project_id: Some(proj_init.project_id),
                expected_revision: Some(1),
                preview_token: Some("sha256:token".into()),
                target_artifact_path: None,
            },
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some("human-signoff-001".into()),
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "create_beam": "B2" }),
        })
        .await
        .unwrap();
    assert_eq!(mut_outcome.state, OperationState::Succeeded);
    assert!(mut_outcome.evidence_sha256.is_some());

    // 7. Worker-reported structured error
    let fail_outcome = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-worker-err".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "behavior": "worker_error" }),
        })
        .await
        .unwrap();
    assert_eq!(fail_outcome.state, OperationState::Failed);
    assert_eq!(
        fail_outcome.error.as_ref().unwrap().code,
        "ERR_DOMAIN_VALIDATION"
    );

    // 8. Mismatched correlation ID is rejected and faults worker
    let mismatch_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-bad-corr".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "behavior": "wrong_correlation_id" }),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        mismatch_err,
        WorkerRuntimeError::MismatchedCorrelationId { .. }
    ));
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Faulted
    );

    // Reset faulted worker, restart, and test duplicate response rejection
    rt.reset_faulted_worker("cemp-test-worker").unwrap();
    rt.start_worker("cemp-test-worker").await.unwrap();

    let dup_resp_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-dup-resp".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "behavior": "duplicate_response" }),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        dup_resp_err,
        WorkerRuntimeError::DuplicateResponse { .. }
    ));
}

#[tokio::test]
async fn test_timeout_cancellation_uncertainty_and_reconciliation_lifecycle() {
    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();

    let mut reg = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();
    let mut spec = default_registered_worker_spec(
        "cemp-test-worker",
        "Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.cancellation_grace_timeout_ms = 250;
    reg.register(spec).unwrap();

    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    // 1. Read-only timeout with acknowledged cancellation -> Cancelled, worker stays Ready
    let ro_cancel = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-ro-cancel".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 100,
            payload: serde_json::json!({ "behavior": "delay_ack_cancel" }),
        })
        .await
        .unwrap();
    assert_eq!(ro_cancel.state, OperationState::Cancelled);
    assert!(ro_cancel.cancellation_acknowledged);
    assert!(!ro_cancel.reconciliation_required);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Ready
    );

    // 2. Mutation timeout where worker acknowledges uncertain state, followed by live reconciliation!
    let mut_uncertain = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-reconcile-1".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: None,
            },
            timeout_ms: 100,
            payload: serde_json::json!({ "behavior": "reconcile_preset_succeeded" }),
        })
        .await
        .unwrap();
    assert_eq!(mut_uncertain.state, OperationState::Uncertain);
    assert!(mut_uncertain.reconciliation_required);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::ReconciliationRequired
    );

    // Subsequent operation while in ReconciliationRequired must be blocked!
    let blocked_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-blocked".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 500,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert_eq!(
        blocked_err,
        WorkerRuntimeError::WorkerReconciliationRequired {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-reconcile-1".into(),
        }
    );

    // Reconcile operation with the running worker -> resolves to Succeeded with SHA-256 evidence and restores Ready!
    let rec_report = rt
        .reconcile_operation("cemp-test-worker", "op-mut-reconcile-1")
        .await
        .unwrap();
    assert!(rec_report.resolved);
    assert_eq!(rec_report.state, OperationState::Succeeded);
    assert!(rec_report.evidence_sha256.is_some());
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Ready
    );

    // 3. Mutation timeout where worker ignores cancellation -> force-killed, Uncertain, reconciliation unavailable
    let mut_killed = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-ignore-cancel".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: None,
            },
            timeout_ms: 100,
            payload: serde_json::json!({ "behavior": "delay_ignore_cancel" }),
        })
        .await
        .unwrap();
    assert_eq!(mut_killed.state, OperationState::Uncertain);
    assert!(!mut_killed.cancellation_acknowledged);
    assert!(mut_killed.reconciliation_required);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::ReconciliationRequired
    );

    // Reconciling after worker was killed preserves uncertainty (resolved = false)
    let dead_rec = rt
        .reconcile_operation("cemp-test-worker", "op-mut-ignore-cancel")
        .await
        .unwrap();
    assert!(!dead_rec.resolved);
    assert_eq!(dead_rec.state, OperationState::Uncertain);
}

// =============================================================================
// M4.4 — Crash/Restart Bounds, Multi-Worker Isolation, Frame Limits & Audit
// =============================================================================

#[tokio::test]
async fn test_crash_recovery_bounded_restarts_and_unreconciled_mutation_protection() {
    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();

    let mut reg = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();
    let mut spec = default_registered_worker_spec(
        "cemp-test-worker",
        "Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.restart_policy = WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 10,
        max_backoff_ms: 40,
    };
    reg.register(spec).unwrap();

    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    // 1. Crash #1 during ReadOnly operation -> Failed, worker Crashed (not automatically replayed)
    let crash1 = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-ro-crash-1".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "crash" }),
        })
        .await
        .unwrap();
    assert_eq!(crash1.state, OperationState::Failed);
    assert!(!crash1.reconciliation_required);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Crashed
    );

    // Health check with allow_restart_on_crash=true triggers Restart #1 (backoff = 10ms)
    let health = rt
        .check_worker_health("cemp-test-worker", true)
        .await
        .unwrap();
    assert!(matches!(health, WorkerHealthStatus::Healthy { .. }));
    let snap1 = rt.worker_snapshot("cemp-test-worker").unwrap();
    assert_eq!(snap1.state, WorkerLifecycleState::Ready);
    assert_eq!(snap1.restart_count, 1);
    assert_eq!(snap1.last_backoff_ms, Some(10));

    // 2. Crash #2 during ReadOnly operation -> Restart #2 (backoff = 20ms)
    let _ = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-ro-crash-2".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "crash" }),
        })
        .await
        .unwrap();
    let snap2 = rt.try_restart_worker("cemp-test-worker").await.unwrap();
    assert_eq!(snap2.state, WorkerLifecycleState::Ready);
    assert_eq!(snap2.restart_count, 2);
    assert_eq!(snap2.last_backoff_ms, Some(20));

    // 3. Crash #3 exceeds max_restarts (2) -> transitions to Faulted!
    let _ = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-ro-crash-3".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "crash" }),
        })
        .await
        .unwrap();
    let exhausted_err = rt.try_restart_worker("cemp-test-worker").await.unwrap_err();
    assert_eq!(
        exhausted_err,
        WorkerRuntimeError::RestartLimitExhausted {
            worker_id: "cemp-test-worker".into(),
            max_restarts: 2,
        }
    );
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Faulted
    );

    // 4. Reset faulted worker, start, and crash during a MUTATION -> Uncertain / ReconciliationRequired
    rt.reset_faulted_worker("cemp-test-worker").unwrap();
    rt.start_worker("cemp-test-worker").await.unwrap();

    let mut_crash = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-crash-1".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "crash" }),
        })
        .await
        .unwrap();
    assert_eq!(mut_crash.state, OperationState::Uncertain);
    assert!(mut_crash.reconciliation_required);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::ReconciliationRequired
    );

    // Restarting while mutation is unreconciled must be blocked!
    assert_eq!(
        rt.try_restart_worker("cemp-test-worker").await.unwrap_err(),
        WorkerRuntimeError::WorkerReconciliationRequired {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-mut-crash-1".into(),
        }
    );

    // Operator acknowledges external reconciliation -> worker transitions to Crashed and can now restart
    let ack_rec = rt
        .acknowledge_external_reconciliation(
            "cemp-test-worker",
            "op-mut-crash-1",
            OperationState::Cancelled,
            None,
            "Verified external target file was not modified before crash",
        )
        .unwrap();
    assert!(ack_rec.resolved);
    assert_eq!(ack_rec.state, OperationState::Cancelled);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Crashed
    );

    let restarted = rt.try_restart_worker("cemp-test-worker").await.unwrap();
    assert_eq!(restarted.state, WorkerLifecycleState::Ready);
    let _ = rt.shutdown_all("done").await;
}

#[tokio::test]
async fn test_multi_worker_supervision_protocol_frame_violations_and_audit_redaction() {
    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();

    let mut reg = WorkerRegistry::new(
        vec![exe_dir],
        vec![temp.path().to_path_buf()],
        WorkerAuditLog::default(),
    )
    .unwrap();

    let mut spec_alpha = default_registered_worker_spec(
        "worker-alpha",
        "Worker Alpha",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec_alpha.fixed_args = vec!["--worker-id".into(), "worker-alpha".into()];
    reg.register(spec_alpha).unwrap();

    let mut spec_beta = default_registered_worker_spec(
        "worker-beta",
        "Worker Beta",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec_beta.fixed_args = vec!["--worker-id".into(), "worker-beta".into()];
    reg.register(spec_beta).unwrap();

    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("worker-alpha").await.unwrap();
    rt.start_worker("worker-beta").await.unwrap();

    // Execute operation with sensitive payload on both workers
    let res_alpha = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "worker-alpha".into(),
            operation_id: "op-alpha-1".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "secret_payload": "SENSITIVE_ENGINEERING_GEOMETRY_999" }),
        })
        .await
        .unwrap();
    assert_eq!(res_alpha.state, OperationState::Succeeded);

    // Malformed JSON on worker-alpha faults worker-alpha without affecting worker-beta
    let malformed_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "worker-alpha".into(),
            operation_id: "op-alpha-malformed".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "malformed_json" }),
        })
        .await
        .unwrap_err();
    assert!(matches!(malformed_err, WorkerRuntimeError::Protocol(_)));
    assert_eq!(
        rt.worker_state("worker-alpha").unwrap(),
        WorkerLifecycleState::Faulted
    );

    // Worker-beta is still Ready and executes operations normally
    assert_eq!(
        rt.worker_state("worker-beta").unwrap(),
        WorkerLifecycleState::Ready
    );
    let res_beta = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "worker-beta".into(),
            operation_id: "op-beta-1".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "beam": "B-BETA" }),
        })
        .await
        .unwrap();
    assert_eq!(res_beta.state, OperationState::Succeeded);

    // Oversized frame on worker-beta is caught and faults worker-beta
    let oversized_err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "worker-beta".into(),
            operation_id: "op-beta-oversized".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "behavior": "oversized_frame" }),
        })
        .await
        .unwrap_err();
    assert!(matches!(oversized_err, WorkerRuntimeError::Protocol(_)));

    let _ = rt.shutdown_all("test complete").await;

    // Verify audit log never leaks raw request payload contents
    let audit_events = rt.audit_log().snapshot();
    let serialized_audit = serde_json::to_string(&audit_events).unwrap();
    assert!(
        !serialized_audit.contains("SENSITIVE_ENGINEERING_GEOMETRY_999"),
        "Audit log must never record raw operation payloads"
    );
}

#[test]
fn test_lifecycle_state_machine_transition_matrix() {
    assert!(WorkerLifecycleState::Stopped.can_transition_to(WorkerLifecycleState::Starting));
    assert!(!WorkerLifecycleState::Stopped.can_transition_to(WorkerLifecycleState::Ready));
    assert!(!WorkerLifecycleState::Stopped.can_transition_to(WorkerLifecycleState::Busy));
    assert!(WorkerLifecycleState::Starting.can_transition_to(WorkerLifecycleState::Handshaking));
    assert!(WorkerLifecycleState::Handshaking.can_transition_to(WorkerLifecycleState::Ready));
    assert!(WorkerLifecycleState::Ready.can_transition_to(WorkerLifecycleState::Busy));
    assert!(WorkerLifecycleState::Busy.can_transition_to(WorkerLifecycleState::Ready));
    assert!(
        WorkerLifecycleState::Busy.can_transition_to(WorkerLifecycleState::ReconciliationRequired)
    );
    assert!(!WorkerLifecycleState::Faulted.can_transition_to(WorkerLifecycleState::Ready));
    assert!(WorkerLifecycleState::Faulted.can_transition_to(WorkerLifecycleState::Stopped));
}

#[tokio::test]
async fn test_ipc_v1_1_worker_runtime_transfers_6mb_payload_within_small_ndjson_frames() {
    let temp = tempfile::tempdir().unwrap();
    let (reg, _spec) = build_test_registry_and_spec(temp.path(), "valid");
    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    let big_blob = "B".repeat(6 * 1024 * 1024);
    let outcome = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-v11-6mb".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 10_000,
            payload: serde_json::json!({ "blob": big_blob }),
        })
        .await
        .unwrap();

    assert_eq!(outcome.state, OperationState::Succeeded);
    let echoed = outcome
        .data
        .as_ref()
        .and_then(|v| v.get("echo"))
        .and_then(|v| v.get("blob"))
        .and_then(|v| v.as_str())
        .unwrap();
    assert_eq!(echoed.len(), 6 * 1024 * 1024);

    // Staging dir for completed operation must be cleaned up automatically
    let op_staging = temp.path().join(".cemp-staging").join("op-v11-6mb");
    assert!(!op_staging.exists());

    let _ = rt.shutdown_all("test complete").await;
}

#[tokio::test]
async fn test_ipc_v1_1_worker_runtime_preserves_v1_0_compatibility_when_feature_absent() {
    let temp = tempfile::tempdir().unwrap();
    let (reg, _spec) = build_test_registry_and_spec(temp.path(), "v1_0_only");
    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    // Normal small operation still works cleanly on v1.0 worker
    let small_ok = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-v10-small".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "hello": "v1.0" }),
        })
        .await
        .unwrap();
    assert_eq!(small_ok.state, OperationState::Succeeded);
    assert_eq!(small_ok.data.unwrap()["echo"]["hello"], "v1.0");

    // Oversized payload cannot be offloaded on v1.0 and must fail cleanly on frame validation
    let oversized = "Z".repeat(DEFAULT_MAX_IPC_FRAME_BYTES + 4096);
    let err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-v10-oversized".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "oversized": oversized }),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, WorkerRuntimeError::Protocol(_)));

    let _ = rt.shutdown_all("test complete").await;
}

#[tokio::test]
async fn test_ipc_v1_1_worker_runtime_rejects_corrupted_output_artifact() {
    let temp = tempfile::tempdir().unwrap();
    let (reg, _spec) = build_test_registry_and_spec(temp.path(), "valid");
    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    let err = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-corrupt-out".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 2_000,
            payload: serde_json::json!({ "behavior": "corrupt_output_artifact" }),
        })
        .await
        .unwrap_err();

    assert!(
        matches!(err, WorkerRuntimeError::ArtifactTransport(_)),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Faulted
    );
}

#[test]
fn test_convergence_worker_runtime_shared_audit_log_redacts_secrets_and_evicts_cleanly() {
    use cemp_mcp::workers::WorkerAuditEvent;

    let audit = WorkerAuditLog::new(4);
    for idx in 0..6 {
        let mut ev = WorkerAuditEvent::new(WorkerAuditEventKind::OperationFailed, "w-audit");
        ev.detail = Some(format!(
            "idx={idx} Bearer super_secret_token_{idx} password=my_pw_{idx}"
        ));
        audit.record(ev);
    }

    let shared_snap = audit.snapshot();
    assert_eq!(shared_snap.len(), 4);

    for ev in &shared_snap {
        let detail = ev.detail.as_deref().unwrap();
        assert!(!detail.contains("super_secret_token"));
        assert!(!detail.contains("my_pw_"));
        assert!(detail.contains("[REDACTED]"));
        assert!(
            detail.contains("idx=2")
                || detail.contains("idx=3")
                || detail.contains("idx=4")
                || detail.contains("idx=5")
        );
    }
}

#[tokio::test]
async fn test_convergence_worker_runtime_timeout_locks_uncertain_mutation_until_reconciled() {
    use cemp_adapter_api::supervision::WorkerAuditEventKind as SharedAuditKind;

    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let audit = WorkerAuditLog::default();
    let mut reg =
        WorkerRegistry::new(vec![exe_dir], vec![temp.path().to_path_buf()], audit).unwrap();
    let mut spec = default_registered_worker_spec(
        "cemp-test-worker",
        "Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.cancellation_grace_timeout_ms = 250;
    reg.register(spec).unwrap();

    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    let uncertain = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-conv-uncertain".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some("APR-1".into()),
            },
            timeout_ms: 80,
            payload: serde_json::json!({ "behavior": "reconcile_preset_succeeded" }),
        })
        .await
        .unwrap();
    assert_eq!(uncertain.state, OperationState::Uncertain);
    assert!(uncertain.reconciliation_required);

    let blocked = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-conv-blocked".into(),
            capability_id: "test.echo".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 500,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        blocked,
        WorkerRuntimeError::WorkerReconciliationRequired { .. }
    ));

    let reconciled = rt
        .reconcile_operation("cemp-test-worker", "op-conv-uncertain")
        .await
        .unwrap();
    assert!(reconciled.resolved);
    assert_eq!(reconciled.state, OperationState::Succeeded);
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Ready
    );

    let shared_events = rt.audit_log().snapshot();
    assert!(shared_events
        .iter()
        .any(|e| e.event_kind == SharedAuditKind::OperationTimeout));
    assert!(shared_events
        .iter()
        .any(|e| e.event_kind == SharedAuditKind::ReconciliationPerformed));

    let _ = rt.shutdown_all("test complete").await;
}

#[test]
fn test_convergence_restart_policy_validation_and_backoff_consistency() {
    assert!(WorkerRestartPolicy::Never.validate().is_ok());
    assert_eq!(WorkerRestartPolicy::Never.backoff_ms_for_attempt(1), None);

    let valid = WorkerRestartPolicy::Bounded {
        max_restarts: 4,
        initial_backoff_ms: 100,
        max_backoff_ms: 350,
    };
    assert!(valid.validate().is_ok());
    assert_eq!(valid.backoff_ms_for_attempt(0), None);
    assert_eq!(valid.backoff_ms_for_attempt(1), Some(100));
    assert_eq!(valid.backoff_ms_for_attempt(2), Some(200));
    assert_eq!(valid.backoff_ms_for_attempt(3), Some(350));
    assert_eq!(valid.backoff_ms_for_attempt(4), Some(350));
    assert_eq!(valid.backoff_ms_for_attempt(5), None);

    assert!(WorkerRestartPolicy::Bounded {
        max_restarts: 0,
        initial_backoff_ms: 100,
        max_backoff_ms: 500,
    }
    .validate()
    .is_err());
    assert!(WorkerRestartPolicy::Bounded {
        max_restarts: 11,
        initial_backoff_ms: 100,
        max_backoff_ms: 500,
    }
    .validate()
    .is_err());
    assert!(WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 600,
        max_backoff_ms: 500,
    }
    .validate()
    .is_err());
    assert!(WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 100,
        max_backoff_ms: 30_001,
    }
    .validate()
    .is_err());
}

#[tokio::test]
async fn test_convergence_m4_shared_supervisor_parity_and_evidence_preservation() {
    use cemp_adapter_api::supervision::{
        ConvergedWorkerSlotState, RestartDecision, WorkerAuditEventKind as SharedAuditKind,
    };

    let temp = tempfile::tempdir().unwrap();
    let exe = test_worker_exe();
    let exe_dir = exe.parent().unwrap().to_path_buf();
    let audit = WorkerAuditLog::default();
    let mut reg =
        WorkerRegistry::new(vec![exe_dir], vec![temp.path().to_path_buf()], audit).unwrap();

    let policy = WorkerRestartPolicy::Bounded {
        max_restarts: 2,
        initial_backoff_ms: 10,
        max_backoff_ms: 25,
    };
    let mut spec = default_registered_worker_spec(
        "cemp-test-worker",
        "Parity Test Worker",
        PathBuf::from(exe.file_name().unwrap()),
        temp.path().to_path_buf(),
        WorkerRuntime::Rust,
        ApplicationTarget::Generic,
        test_capabilities(),
    );
    spec.restart_policy = policy;
    spec.cancellation_grace_timeout_ms = 200;
    reg.register(spec).unwrap();

    // Direct ConvergedWorkerSlotState parity oracle for restart budget & backoff
    let oracle_audit = WorkerAuditLog::default();
    let mut oracle = ConvergedWorkerSlotState::new("oracle", policy);
    assert_eq!(
        oracle.decide_restart(&oracle_audit),
        RestartDecision::Schedule {
            attempt: 1,
            backoff_ms: 10
        }
    );
    assert_eq!(
        oracle.decide_restart(&oracle_audit),
        RestartDecision::Schedule {
            attempt: 2,
            backoff_ms: 20
        }
    );
    assert_eq!(
        oracle.decide_restart(&oracle_audit),
        RestartDecision::Exhausted { max_restarts: 2 }
    );

    let mut rt = HostWorkerRuntime::new(reg, Some(temp.path().to_path_buf()));
    rt.start_worker("cemp-test-worker").await.unwrap();

    // 1. Crash twice -> bounded restarts; 3rd crash -> Faulted
    for idx in 1..=3 {
        let crash_out = rt
            .execute_operation(WorkerExecutionRequest {
                worker_id: "cemp-test-worker".into(),
                operation_id: format!("op-parity-crash-{idx}"),
                capability_id: "test.echo".into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 1_000,
                payload: serde_json::json!({ "behavior": "crash" }),
            })
            .await
            .unwrap();
        assert_eq!(crash_out.state, OperationState::Failed);

        let restart_res = rt.try_restart_worker("cemp-test-worker").await;
        if idx <= 2 {
            let snap = restart_res.unwrap();
            assert_eq!(snap.restart_count, idx as u32);
        } else {
            assert!(matches!(
                restart_res.unwrap_err(),
                WorkerRuntimeError::RestartLimitExhausted {
                    max_restarts: 2,
                    ..
                }
            ));
        }
    }
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Faulted
    );

    // 2. Manual reset via shared ConvergedWorkerSlotState::reset_faulted -> start & mutate
    rt.reset_faulted_worker("cemp-test-worker").unwrap();
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Stopped
    );
    assert_eq!(
        rt.worker_snapshot("cemp-test-worker")
            .unwrap()
            .restart_count,
        0
    );

    rt.start_worker("cemp-test-worker").await.unwrap();
    let mut_ok = rt
        .execute_operation(WorkerExecutionRequest {
            worker_id: "cemp-test-worker".into(),
            operation_id: "op-parity-mut-ok".into(),
            capability_id: "test.mutate".into(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some("APR-PARITY".into()),
            },
            timeout_ms: 1_000,
            payload: serde_json::json!({ "beam": "B1" }),
        })
        .await
        .unwrap();
    assert_eq!(mut_ok.state, OperationState::Succeeded);
    assert!(mut_ok.evidence_sha256.is_some());

    // 3. Graceful shutdown emits WorkerShutdown + Stopping -> Stopped transition
    rt.stop_worker("cemp-test-worker", "parity shutdown")
        .await
        .unwrap();
    assert_eq!(
        rt.worker_state("cemp-test-worker").unwrap(),
        WorkerLifecycleState::Stopped
    );

    // 4. Single authoritative audit log retains M4 evidence fields without duplicate buffers
    let events = rt.audit_log().snapshot();
    assert!(events.iter().any(|e| {
        e.event_kind == SharedAuditKind::OperationCompleted
            && e.permission_scope == Some(PermissionScope::MutationApply)
            && e.verification_level == Some(VerificationLevel::ContractVerified)
            && e.evidence_sha256.is_some()
    }));
    assert!(events.iter().any(|e| {
        e.event_kind == SharedAuditKind::WorkerFaulted
            && e.lifecycle_transition
                .as_deref()
                .is_some_and(|t| t.contains("Faulted"))
    }));
    assert!(events.iter().any(|e| {
        e.event_kind == SharedAuditKind::WorkerShutdown
            && e.lifecycle_transition.as_deref() == Some("Stopping -> Stopped")
    }));
}
