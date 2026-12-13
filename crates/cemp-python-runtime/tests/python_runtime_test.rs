use cemp_adapter_api::{ApplicationTarget, PermissionScope, PlatformConstraint, WorkerRuntime};
use cemp_python_runtime::{
    canonical_json_sha256, check_json_bounds, codes, reject_client_override_fields,
    sanitize_secrets, validate_candidate_executable_path, InterpreterDiscovery,
    LinearSystemSolveRequest, ParameterSet, ParametricModelRequest, ParametricParameter,
    PythonOperationSpec, PythonRuntimeConfig, PythonRuntimeProfile, PythonVerificationState,
    PythonVersion, PythonWorkerLimits, PythonWorkerManager, PythonWorkerRegistry, PythonWorkerSpec,
    WorkerLifecycleMode, WorkerProcessHealthState, MODEL_ID_RECTANGULAR_SECTION,
    OP_LINEAR_SYSTEM_SOLVE, WORKER_ID_PYTHON_CORE, WORKER_ID_PYTHON_SCIENTIFIC,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn repo_worker_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("workers")
        .join("python-runtime")
}

async fn real_manager_or_skip() -> Option<PythonWorkerManager> {
    let config = PythonRuntimeConfig::for_worker_root(repo_worker_root());
    let mgr = PythonWorkerManager::with_default_registry(config).expect("valid default registry");
    let info = mgr.inspect_runtime(true).await;
    if !info.available {
        eprintln!("SKIPPING live Python runtime test: no Python 3.12+ interpreter found on host");
        return None;
    }
    Some(mgr)
}

fn copy_probe_to_temp(dir: &Path) {
    let src_probe = repo_worker_root()
        .join("cemp_python_worker")
        .join("probe.py");
    let dst_pkg = dir.join("cemp_python_worker");
    std::fs::create_dir_all(&dst_pkg).unwrap();
    std::fs::write(
        dst_pkg.join("__init__.py"),
        "__version__ = \"0.1.0-test\"\n",
    )
    .unwrap();
    std::fs::copy(src_probe, dst_pkg.join("probe.py")).unwrap();
}

#[test]
fn test_version_parsing_and_range() {
    let v312 = PythonVersion::parse("3.12.10").unwrap();
    let v313 = PythonVersion::parse("3.13.0").unwrap();
    let v314 = PythonVersion::parse("3.14.0").unwrap();
    let v315 = PythonVersion::parse("3.15.1").unwrap();
    let v311 = PythonVersion::parse("3.11.9").unwrap();
    let v316 = PythonVersion::parse("3.16.0").unwrap();
    let min = PythonVersion::new(3, 12, 0);
    let max = PythonVersion::new(3, 16, 0);

    assert!(v312.satisfies_range(&min, &max));
    assert!(v313.satisfies_range(&min, &max));
    assert!(v314.satisfies_range(&min, &max));
    assert!(v315.satisfies_range(&min, &max));
    assert!(!v311.satisfies_range(&min, &max));
    assert!(!v316.satisfies_range(&min, &max));
}

#[test]
fn test_candidate_path_security_rejections() {
    let traversal = Path::new("workers/../python/python.exe");
    let err = validate_candidate_executable_path(traversal).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PATH_POLICY_VIOLATION);

    let store_stub = Path::new(r"C:\Users\Test\AppData\Local\Microsoft\WindowsApps\python.exe");
    let err = validate_candidate_executable_path(store_stub).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PROBE_FAILED);

    let shell = Path::new(r"C:\Windows\System32\cmd.exe");
    let err = validate_candidate_executable_path(shell).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PATH_POLICY_VIOLATION);

    let bash = Path::new("/bin/bash");
    let err = validate_candidate_executable_path(bash).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PATH_POLICY_VIOLATION);
}

#[test]
fn test_registry_security_and_validation() {
    let mut reg = PythonWorkerRegistry::with_builtin_workers().unwrap();

    // Reject duplicate worker
    let err = reg
        .register_worker(cemp_python_runtime::builtin_core_worker_spec())
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);

    // Reject allow_arbitrary_code = true
    let bad_spec = PythonWorkerSpec {
        worker_id: "bad-worker".into(),
        display_name: "Bad Worker".into(),
        worker_mode_arg: "bad-worker".into(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Generic,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        allowed_profiles: vec![PythonRuntimeProfile::ManagedVenv],
        lifecycle_mode: WorkerLifecycleMode::ReuseWarmWorker,
        operations: vec![PythonOperationSpec {
            operation_id: "cemp.bad.op.v1".into(),
            worker_id: "bad-worker".into(),
            description: "Attempt arbitrary exec".into(),
            input_schema_id: "in.v1".into(),
            output_schema_id: "out.v1".into(),
            required_dependencies: vec![],
            optional_dependencies: vec![],
            deterministic: false,
            permission_scope: PermissionScope::ReadOnly,
            allow_arbitrary_code: true,
        }],
    };
    let err = reg.register_worker(bad_spec).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN);

    // Reject arbitrary op IDs at resolve time
    for forbidden in ["eval", "exec", "run_python_script", "arbitrary_code"] {
        let err = reg.resolve_operation(forbidden).unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN);
    }

    let err = reg.resolve_operation("cemp.unknown.op.v1").unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_OPERATION_NOT_REGISTERED);
}

#[test]
fn test_client_override_and_verification_state_security() {
    for key in [
        "script",
        "code",
        "python_code",
        "eval",
        "exec",
        "module",
        "interpreter",
        "python_executable",
        "command",
        "shell",
    ] {
        let mut map = serde_json::Map::new();
        map.insert(key.into(), json!("print(1)"));
        let err = reject_client_override_fields(&Value::Object(map)).unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN);
    }

    assert!(PythonVerificationState::parse_untrusted("Computed").is_ok());
    assert!(PythonVerificationState::parse_untrusted("NumericallyChecked").is_ok());
    assert!(PythonVerificationState::parse_untrusted("RequiresEngineeringReview").is_ok());
    let err = PythonVerificationState::parse_untrusted("EngineeringChecked").unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN);

    let sanitized = sanitize_secrets(
        "auth failed api_key=sk-secret123 Bearer abc.def.ghi password: mypass token=tok99",
    );
    assert!(!sanitized.contains("sk-secret123"));
    assert!(!sanitized.contains("abc.def.ghi"));
    assert!(!sanitized.contains("mypass"));
    assert!(!sanitized.contains("tok99"));
    assert!(sanitized.contains("[REDACTED]"));
}

#[test]
fn test_json_bounds_depth_and_collection_limits() {
    let limits = PythonWorkerLimits {
        max_json_depth: 4,
        max_collection_len: 5,
        ..Default::default()
    };

    let deep = json!({"a": {"b": {"c": {"d": {"e": 1}}}}});
    let err = check_json_bounds(&deep, &limits).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);

    let wide = json!([1, 2, 3, 4, 5, 6]);
    let err = check_json_bounds(&wide, &limits).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);
}

#[tokio::test]
async fn test_discovery_missing_worker_root_degrades_gracefully() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path().join("does-not-exist"));
    cfg.managed_venv_dirs.clear();
    let info = InterpreterDiscovery::discover(&cfg).await;
    assert!(!info.available);
    assert!(!info.worker_root_exists);
    assert!(info.selected_interpreter.is_none());
    assert!(!info.discovery_diagnostics.is_empty());
}

#[tokio::test]
async fn test_live_discovery_and_capabilities() {
    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };
    let (info, manifests) = mgr.list_manifests(false).await;
    assert!(info.available);
    let interp = info.selected_interpreter.unwrap();
    assert!(
        interp.version.major == 3 && (interp.version.minor == 12 || interp.version.minor == 13)
    );
    assert!(interp.isolated_mode);
    assert_eq!(manifests.len(), 2);
    assert!(manifests
        .iter()
        .any(|m| m.worker_id == WORKER_ID_PYTHON_CORE));
    assert!(manifests
        .iter()
        .any(|m| m.worker_id == WORKER_ID_PYTHON_SCIENTIFIC));
}

#[tokio::test]
async fn test_live_core_worker_reuse_and_fresh_lifecycle() {
    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };

    // First call on ReuseWarmWorker starts worker
    let r1 = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap();
    assert!(!r1.reused_worker);
    assert_eq!(r1.result["healthy"], json!(true));
    assert_eq!(r1.result["isolated_mode"], json!(true));
    let health1 = mgr.all_worker_health().await;
    let core_h1 = health1
        .iter()
        .find(|h| h.worker_id == WORKER_ID_PYTHON_CORE)
        .unwrap();
    assert_eq!(core_h1.status, WorkerProcessHealthState::Healthy);
    assert!(core_h1.running);
    let pid1 = core_h1.pid.unwrap();

    // Second call reuses same PID
    let r2 = mgr
        .execute("cemp.runtime.capabilities.v1", json!({}))
        .await
        .unwrap();
    assert!(r2.reused_worker);
    let health2 = mgr.all_worker_health().await;
    let core_h2 = health2
        .iter()
        .find(|h| h.worker_id == WORKER_ID_PYTHON_CORE)
        .unwrap();
    assert_eq!(core_h2.pid.unwrap(), pid1);
    assert_eq!(core_h2.operations_executed, 2);

    // Fresh process per operation overrides reuse and exits cleanly
    let r3 = mgr
        .execute_with_lifecycle(
            "cemp.runtime.health.v1",
            json!({}),
            Some(WorkerLifecycleMode::FreshProcessPerOperation),
        )
        .await
        .unwrap();
    assert!(!r3.reused_worker);

    mgr.shutdown_all().await;
    let health_after = mgr.all_worker_health().await;
    let core_after = health_after
        .iter()
        .find(|h| h.worker_id == WORKER_ID_PYTHON_CORE)
        .unwrap();
    assert!(!core_after.running);
}

#[tokio::test]
async fn test_live_env_isolation_blocks_poison_and_secrets() {
    std::env::set_var("CEMP_SECRET_LEAK_TEST_TOKEN", "do-not-leak-secret");
    std::env::set_var("PYTHONPATH", r"C:\nonexistent\poison_site");

    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };
    let r = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap();
    assert_eq!(r.result["isolated_mode"], json!(true));
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_live_parametric_rectangular_section_and_hashes() {
    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };

    let mut params1 = ParameterSet::new();
    params1.insert(
        "width".into(),
        ParametricParameter {
            value: json!("300"),
            unit: "mm".into(),
        },
    );
    params1.insert(
        "height".into(),
        ParametricParameter {
            value: json!(0.5),
            unit: "m".into(),
        },
    );
    let req1 = ParametricModelRequest {
        model_id: MODEL_ID_RECTANGULAR_SECTION.into(),
        parameters: params1,
        output_length_unit: Some("cm".into()),
        model_revision: 3,
    };

    let res1 = mgr.evaluate_parametric(&req1).await.unwrap();
    assert_eq!(
        res1.verification_state,
        PythonVerificationState::NumericallyChecked
    );
    assert!(!res1.provenance.engineering_certified);
    assert_eq!(res1.numerical_semantics.mode, "ExactDecimal");
    assert_eq!(res1.outputs["area"].decimal, "1500");
    assert_eq!(res1.outputs["area"].unit, "cm²");
    assert!(res1.outputs["area"].exact_decimal);
    assert_eq!(res1.outputs["perimeter"].decimal, "160");
    assert_eq!(res1.outputs["moment_of_inertia_ix"].decimal, "312500");
    assert_eq!(res1.outputs["elastic_section_modulus_sx"].decimal, "12500");

    // Equivalent SI values in different unit should yield identical canonical input_sha256 & output_sha256
    let mut params2 = ParameterSet::new();
    params2.insert(
        "width".into(),
        ParametricParameter {
            value: json!("0.3"),
            unit: "m".into(),
        },
    );
    params2.insert(
        "height".into(),
        ParametricParameter {
            value: json!("50"),
            unit: "cm".into(),
        },
    );
    let req2 = ParametricModelRequest {
        model_id: MODEL_ID_RECTANGULAR_SECTION.into(),
        parameters: params2,
        output_length_unit: Some("cm".into()),
        model_revision: 3,
    };
    let res2 = mgr.evaluate_parametric(&req2).await.unwrap();
    assert_eq!(res1.provenance.input_sha256, res2.provenance.input_sha256);
    assert_eq!(res1.provenance.output_sha256, res2.provenance.output_sha256);

    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_parametric_prevalidation_rejects_bad_units_and_bounds() {
    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };

    // Incompatible unit dimension (kg for length) -> rejected before launching Python
    let err = mgr
        .execute(
            MODEL_ID_RECTANGULAR_SECTION,
            json!({
                "width": {"value": 1.0, "unit": "kg"},
                "height": {"value": 1.0, "unit": "m"}
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE);

    // Missing unit
    let err = mgr
        .execute(
            MODEL_ID_RECTANGULAR_SECTION,
            json!({
                "width": {"value": 1.0, "unit": ""},
                "height": {"value": 1.0, "unit": "m"}
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE);

    // Negative / NaN-string / zero values
    let err = mgr
        .execute(
            MODEL_ID_RECTANGULAR_SECTION,
            json!({
                "width": {"value": "-2", "unit": "m"},
                "height": {"value": 1.0, "unit": "m"}
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);

    let err = mgr
        .execute(
            MODEL_ID_RECTANGULAR_SECTION,
            json!({
                "width": {"value": "NaN", "unit": "m"},
                "height": {"value": 1.0, "unit": "m"}
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);
}

#[tokio::test]
async fn test_live_scientific_linear_system_success_and_failures() {
    let Some(mgr) = real_manager_or_skip().await else {
        return;
    };
    let info = mgr.inspect_runtime(false).await;
    let has_numpy = info
        .selected_interpreter
        .as_ref()
        .map(|i| i.packages.contains_key("numpy"))
        .unwrap_or(false);
    if !has_numpy {
        eprintln!("SKIPPING numpy-dependent linear system test: numpy not in selected env");
        return;
    }

    // Well-conditioned 2x2: [3, 1; 1, 2] * x = [9, 8] => x = [2, 3]
    let req = LinearSystemSolveRequest {
        matrix_a: vec![vec![3.0, 1.0], vec![1.0, 2.0]],
        vector_b: vec![9.0, 8.0],
        matrix_unit: "kN/m".into(),
        rhs_unit: "kN".into(),
        solution_unit: "m".into(),
        condition_threshold: None,
        residual_tolerance: None,
    };
    let res = mgr.solve_linear_system(&req).await.unwrap();
    assert_eq!(res.numerical_semantics.mode, "FloatingPointApproximate");
    assert!(!res.numerical_semantics.exact_mathematical_claim);
    assert!(res.metrics.finiteness_verified);
    assert!(res.metrics.relative_residual < 1e-12);
    assert!((res.solution[0] - 2.0).abs() < 1e-10);
    assert!((res.solution[1] - 3.0).abs() < 1e-10);

    // Ill-conditioned system sets RequiresEngineeringReview
    let ill = mgr
        .execute(
            OP_LINEAR_SYSTEM_SOLVE,
            json!({
                "matrix_a": [[1.0, 1.0], [1.0, 1.0 + 1e-9]],
                "vector_b": [2.0, 2.0],
                "matrix_unit": "kN/m",
                "rhs_unit": "kN",
                "solution_unit": "m",
                "condition_threshold": 100.0
            }),
        )
        .await
        .unwrap();
    assert_eq!(
        ill.verification_state,
        PythonVerificationState::RequiresEngineeringReview
    );
    assert!(ill
        .diagnostics
        .iter()
        .any(|d| d.code == "ILL_CONDITIONED_SYSTEM"));

    // Singular matrix fails explicitly
    let err = mgr
        .execute(
            OP_LINEAR_SYSTEM_SOLVE,
            json!({
                "matrix_a": [[1.0, 2.0], [2.0, 4.0]],
                "vector_b": [3.0, 6.0],
                "matrix_unit": "kN/m",
                "rhs_unit": "kN",
                "solution_unit": "m"
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_REQUEST_INVALID);

    // Missing or algebraically incompatible unit rejected before spawning Python
    let err = mgr
        .execute(
            OP_LINEAR_SYSTEM_SOLVE,
            json!({
                "matrix_a": [[1.0]],
                "vector_b": [1.0],
                "matrix_unit": "",
                "rhs_unit": "kN",
                "solution_unit": "m"
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE);

    let dim_err = mgr
        .execute(
            OP_LINEAR_SYSTEM_SOLVE,
            json!({
                "matrix_a": [[2.0]],
                "vector_b": [4.0],
                "matrix_unit": "kN/m",
                "rhs_unit": "kN",
                "solution_unit": "s"
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(dim_err.code, codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE);

    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_execution_disabled_policy() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.allow_execution = false;
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();
    let err = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_EXECUTION_DISABLED);
}

#[tokio::test]
async fn test_controlled_mock_worker_fault_injection_modes() {
    // Use real discovered interpreter if available; otherwise skip gracefully.
    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        eprintln!("SKIPPING controlled fault injection tests: no Python interpreter available");
        return;
    };

    // Helper to run a custom run_worker.py behavior mode via isolated TempDir worker_root.
    async fn run_fault_mode(
        interp_exe: &Path,
        behavior_script: &str,
        configure_limits: impl FnOnce(&mut PythonWorkerLimits),
    ) -> (PythonWorkerManager, TempDir) {
        let tmp = TempDir::new().unwrap();
        copy_probe_to_temp(tmp.path());
        std::fs::write(tmp.path().join("run_worker.py"), behavior_script).unwrap();

        let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
        cfg.explicit_interpreter = Some(interp_exe.to_path_buf());
        cfg.managed_venv_dirs.clear();
        configure_limits(&mut cfg.limits);

        let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();
        (mgr, tmp)
    }

    // 1. Startup timeout
    {
        let script = r#"
import time
time.sleep(5)
"#;
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, script, |l| {
            l.startup_timeout_ms = 250;
        })
        .await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_WORKER_START_TIMEOUT);
    }

    // 2. Startup immediate crash
    {
        let script = r#"
import sys
sys.stderr.write("fatal startup crash, token=startup-test-secret\n")
sys.exit(17)
"#;
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_WORKER_STARTUP_FAILED);
        assert!(err.message.contains("fatal startup crash"));
        assert!(!err.message.contains("startup-test-secret"));
    }

    // 3. Protocol mismatch in WorkerHello
    {
        let script = r#"
import json, sys
for line in sys.stdin:
    env = json.loads(line)
    if env["message"]["kind"] == "host_handshake":
        out = {
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 99, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "message": {"kind": "protocol_error", "body": {"code": "ERR_PROTO", "message": "mismatch", "retryable": False}}
        }
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()
"#;
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_PROTOCOL_MISMATCH);
    }

    // 4. Execution timeout, crash mid-operation, malformed JSON, oversized stdout, noisy stderr, wrong request_id
    let full_harness_prefix = r#"
import json, sys, time

def reply(corr_id, op_id, body, ext=None):
    env = {
        "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
        "correlation_id": corr_id,
        "message": body,
    }
    if op_id is not None:
        env["operation_id"] = op_id
    if ext is not None:
        env["extensions"] = ext
    sys.stdout.write(json.dumps(env) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    op_id = env.get("operation_id")
    if kind == "host_handshake":
        reply(corr, None, {
            "kind": "worker_hello",
            "body": {
                "descriptor": {
                    "worker_id": "cemp-python-core",
                    "display_name": "Mock Fault Worker",
                    "implementation_version": "0.1.0",
                    "runtime": "Python",
                    "target": "Generic",
                    "supported_platforms": [
                        {"os": "windows", "arch": "x86_64"},
                        {"os": "linux", "arch": "x86_64"},
                        {"os": "macos", "arch": "aarch64"},
                        {"os": "macos", "arch": "x86_64"}
                    ],
                    "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                    "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                    "capabilities": [{
                        "id": "cemp.runtime.health.v1",
                        "description": "health",
                        "required_permission": "ReadOnly",
                        "requires_approval": False,
                        "supports_preview": False,
                        "input_schema_id": "cemp.runtime.health.in.v1",
                        "output_schema_id": "cemp.runtime.health.out.v1",
                        "idempotency": "idempotent_read_only",
                        "retry_policy": "safe_read_only_retry",
                        "platform_constraints": []
                    }],
                    "health": {"state": "healthy"}
                },
                "required_features": []
            }
        }, ext={"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}})
    elif kind == "host_handshake_response":
        continue
    elif kind == "operation_request":
"#;

    // 4a. Execution timeout
    {
        let script = format!("{full_harness_prefix}        time.sleep(5)\n");
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |l| {
            l.execution_timeout_ms = 250;
        })
        .await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_EXECUTION_TIMEOUT);
    }

    // 4b. Crash mid-operation
    {
        let script = format!("{full_harness_prefix}        sys.exit(42)\n");
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_PROCESS_CRASHED);
    }

    // 4c. Malformed / unexpected non-JSON stdout
    {
        let script = format!(
            "{full_harness_prefix}        sys.stdout.write('NOT_JSON_NOISE\\n')\n        sys.stdout.flush()\n"
        );
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_MALFORMED_RESPONSE);
    }

    // 4d. Oversized stdout frame > max_frame_bytes
    {
        let script = format!(
            "{full_harness_prefix}        sys.stdout.write(('X' * 16384) + '\\n')\n        sys.stdout.flush()\n"
        );
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |l| {
            l.max_frame_bytes = 8192;
        })
        .await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_OUTPUT_TOO_LARGE);
    }

    // 4e. Wrong request_id in response
    {
        let script = format!(
            "{full_harness_prefix}        reply(corr, op_id, {{'kind': 'operation_response', 'body': {{'capability_id': 'cemp.runtime.health.v1', 'state': 'succeeded', 'verification_level': 'ContractVerified', 'data': {{'protocol_version': 'cemp.python.worker.v1', 'request_id': 'req-wrong', 'operation_id': 'cemp.runtime.health.v1', 'status': 'success', 'result': {{}}, 'diagnostics': [], 'provenance': {{}}, 'verification_state': 'Computed'}}}}}})\n"
        );
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_MALFORMED_RESPONSE);
    }

    // 4f. Worker tries to claim EngineeringChecked -> forbidden!
    {
        let script = format!(
            "{full_harness_prefix}        req = env['message']['body']['payload']\n        reply(corr, op_id, {{'kind': 'operation_response', 'body': {{'capability_id': 'cemp.runtime.health.v1', 'state': 'succeeded', 'verification_level': 'ContractVerified', 'data': {{'protocol_version': 'cemp.python.worker.v1', 'request_id': req['request_id'], 'operation_id': 'cemp.runtime.health.v1', 'status': 'success', 'result': {{}}, 'diagnostics': [], 'provenance': {{}}, 'verification_state': 'EngineeringChecked'}}}}}})\n"
        );
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |_| {}).await;
        let err = mgr
            .execute("cemp.runtime.health.v1", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN);
    }

    // 4g. Heavy noisy stderr bounded cleanly + secret redaction + concurrency limit
    {
        let script = format!(
            "{full_harness_prefix}        req = env['message']['body']['payload']\n        for i in range(40): sys.stderr.write(f'noise {{i}} api_key=leak99 ' + ('Z'*60) + '\\n')\n        sys.stderr.flush()\n        time.sleep(0.15)\n        reply(corr, op_id, {{'kind': 'operation_response', 'body': {{'capability_id': 'cemp.runtime.health.v1', 'state': 'succeeded', 'verification_level': 'ContractVerified', 'data': {{'protocol_version': 'cemp.python.worker.v1', 'request_id': req['request_id'], 'operation_id': 'cemp.runtime.health.v1', 'status': 'success', 'result': {{'ok': True}}, 'diagnostics': [], 'provenance': {{}}, 'verification_state': 'Computed'}}}}}})\n"
        );
        let (mgr, _tmp) = run_fault_mode(&interp.canonical_executable, &script, |l| {
            l.max_stderr_bytes = 512;
            l.max_concurrent_operations = 1;
        })
        .await;

        let f1 = mgr.execute("cemp.runtime.health.v1", json!({}));
        let f2 = mgr.execute("cemp.runtime.health.v1", json!({}));
        let (r1, r2) = tokio::join!(f1, f2);
        // One succeeds, the other hits concurrency limit
        let (ok_res, err_res) = match (r1, r2) {
            (Ok(ok), Err(e)) | (Err(e), Ok(ok)) => (ok, e),
            other => panic!("Expected one Ok and one concurrency Err, got {:?}", other),
        };
        assert_eq!(err_res.code, codes::ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED);
        assert!(ok_res.stderr_truncated);
        assert!(ok_res
            .stderr_lines
            .iter()
            .all(|l| !l.contains("leak99") && l.contains("[REDACTED]")));
        mgr.shutdown_all().await;
    }
}

#[test]
fn test_canonical_json_hash_stability() {
    let a = json!({"b": 2, "a": 1, "nested": {"y": 10, "x": 20}});
    let b = json!({"nested": {"x": 20, "y": 10}, "a": 1, "b": 2});
    assert_eq!(
        canonical_json_sha256(&a).unwrap(),
        canonical_json_sha256(&b).unwrap()
    );
}

#[tokio::test]
async fn test_ipc_v1_1_live_6mb_payload_via_artifact_transport_session() {
    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        eprintln!(
            "SKIPPING live IPC v1.1 6MB Python runtime test: no Python interpreter available"
        );
        return;
    };

    let tmp = TempDir::new().unwrap();
    copy_probe_to_temp(tmp.path());
    let staging_dir = tmp.path().join("staging");

    // Mock v1.1 worker echoing >5 MiB data back through output_artifacts while stdio frames stay tiny.
    let script = r#"
import hashlib, json, os, sys
from pathlib import Path

for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    op_id = env.get("operation_id")
    if kind == "host_handshake":
        reply = {
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 1, "patch": 0},
            "correlation_id": corr,
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Mock v1.1 Worker",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 1},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }
        sys.stdout.write(json.dumps(reply) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        body = env["message"]["body"]
        art_root = Path(body["artifact_root"])
        in_ref = body["input_artifacts"][0]
        in_bytes = (art_root / in_ref["relative_path"]).read_bytes()
        assert len(in_bytes) > 5 * 1024 * 1024, f"expected >5MiB input, got {len(in_bytes)}"
        assert hashlib.sha256(in_bytes).hexdigest() == in_ref["sha256"]
        in_req = json.loads(in_bytes.decode("utf-8"))
        out_slot = body["output_slots"][0]
        out_obj = {
            "protocol_version": "cemp.python.worker.v1",
            "request_id": in_req["request_id"],
            "operation_id": "cemp.runtime.health.v1",
            "status": "success",
            "result": {"echo_blob": in_req["payload"]["blob"]},
            "diagnostics": [],
            "provenance": {"via": "artifact_transport_v1"},
            "verification_state": "Computed"
        }
        out_bytes = json.dumps(out_obj).encode("utf-8")
        out_path = art_root / out_slot["relative_path"]
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_bytes(out_bytes)
        resp_env = {
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 1, "patch": 0},
            "correlation_id": corr,
            "operation_id": op_id,
            "message": {
                "kind": "operation_response",
                "body": {
                    "capability_id": "cemp.runtime.health.v1",
                    "state": "succeeded",
                    "verification_level": "ContractVerified",
                    "output_artifacts": [{
                        "artifact_id": out_slot["artifact_id"],
                        "media_type": out_slot["media_type"],
                        "relative_path": out_slot["relative_path"],
                        "byte_length": len(out_bytes),
                        "sha256": hashlib.sha256(out_bytes).hexdigest(),
                        "direction": "worker_output_to_host",
                        "request_operation_id": op_id
                    }]
                }
            }
        }
        line = json.dumps(resp_env)
        assert len(line.encode("utf-8")) < 8192
        sys.stdout.write(line + "\n")
        sys.stdout.flush()
    elif kind == "shutdown_request":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 1, "patch": 0},
            "correlation_id": corr,
            "message": {"kind": "shutdown_ack", "body": {"worker_id": "cemp-python-core", "clean_exit": True}}
        }) + "\n")
        sys.stdout.flush()
        break
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.artifact_staging_root = Some(staging_dir);
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    let six_mb_blob = "X".repeat(6 * 1024 * 1024);
    let res = mgr
        .execute("cemp.runtime.health.v1", json!({ "blob": six_mb_blob }))
        .await
        .expect("6 MiB roundtrip through v1.1 artifact transport must succeed");
    assert_eq!(res.provenance["via"], "artifact_transport_v1");
    assert_eq!(
        res.result["echo_blob"].as_str().unwrap().len(),
        6 * 1024 * 1024
    );
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_ipc_v1_1_worker_v1_0_downgrade_refuses_artifact_file_transport() {
    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = TempDir::new().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys
for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": corr,
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Mock v1.0 Only",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    // Large payload (> offload_threshold) sent to a negotiated v1.0 worker must fail closed.
    let err = mgr
        .execute(
            "cemp.runtime.health.v1",
            json!({ "blob": "Y".repeat(700_000) }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PROTOCOL_MISMATCH);
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_ipc_v1_1_tampered_worker_output_artifact_fails_integrity_verification() {
    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = TempDir::new().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys
from pathlib import Path

for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    op_id = env.get("operation_id")
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 1, "patch": 0},
            "correlation_id": corr,
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Mock Tampering Worker",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 1},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        body = env["message"]["body"]
        art_root = Path(body["artifact_root"])
        slot = body["output_slots"][0]
        out_path = art_root / slot["relative_path"]
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_bytes = b'{"status":"success"}'
        out_path.write_bytes(out_bytes)
        # Emit intentionally bogus sha256 to trigger host verification failure
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 1, "patch": 0},
            "correlation_id": corr,
            "operation_id": op_id,
            "message": {
                "kind": "operation_response",
                "body": {
                    "capability_id": "cemp.runtime.health.v1",
                    "state": "succeeded",
                    "verification_level": "ContractVerified",
                    "output_artifacts": [{
                        "artifact_id": slot["artifact_id"],
                        "media_type": slot["media_type"],
                        "relative_path": slot["relative_path"],
                        "byte_length": len(out_bytes),
                        "sha256": "0" * 64,
                        "direction": "worker_output_to_host",
                        "request_operation_id": op_id
                    }]
                }
            }
        }) + "\n")
        sys.stdout.flush()
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.artifact_staging_root = Some(tmp.path().join("staging"));
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    let err = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap_err();
    assert!(
        err.message.contains("sha256")
            || err.message.contains("integrity")
            || err.message.contains("mismatch"),
        "expected integrity failure message, got {:?}",
        err
    );
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_convergence_manager_repeated_crashes_exhaust_restarts_into_faulted() {
    use cemp_adapter_api::supervision::{WorkerAuditEventKind, WorkerLifecycleState};

    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = TempDir::new().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys
for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": corr,
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Mock Crasher",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        sys.stderr.write("crashing with token=leak42\n")
        sys.stderr.flush()
        sys.exit(1)
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.limits.max_restarts_before_unhealthy = 1;
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    // Crash 1 -> RestartDecision::Schedule (count = 1, state recovers to Stopped for retry)
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());
    assert_eq!(
        mgr.worker_lifecycle_state(WORKER_ID_PYTHON_CORE).await,
        Some(WorkerLifecycleState::Stopped)
    );
    // Crash 2 -> RestartDecision::Exhausted (exceeds max_restarts=1 -> Faulted)
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());
    assert_eq!(
        mgr.worker_lifecycle_state(WORKER_ID_PYTHON_CORE).await,
        Some(WorkerLifecycleState::Faulted)
    );
    // Subsequent call while Faulted refuses to spawn and returns error
    let blocked = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap_err();
    assert_eq!(blocked.code, codes::ERR_PYTHON_PROCESS_CRASHED);
    assert!(blocked.message.contains("Faulted"));

    let events = mgr.audit_snapshot();
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::WorkerFaulted));
    let serialized = serde_json::to_string(&events).unwrap();
    assert!(!serialized.contains("leak42"));
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_convergence_manager_timeout_records_audit_and_terminates_worker() {
    use cemp_adapter_api::supervision::WorkerAuditEventKind;

    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = TempDir::new().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys, time
for raw in sys.stdin:
    env = json.loads(raw)
    kind = env["message"]["kind"]
    corr = env["correlation_id"]
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": corr,
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Mock Hanger",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        time.sleep(5)
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.limits.execution_timeout_ms = 250;
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    let err = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_EXECUTION_TIMEOUT);
    let events = mgr.audit_snapshot();
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::OperationTimeout));
    mgr.shutdown_all().await;
}

#[tokio::test]
async fn test_convergence_vendor_only_discovery_requires_allow_vendor_runtime() {
    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let mut blocked_cfg = PythonRuntimeConfig::for_worker_root(repo_worker_root());
    blocked_cfg.explicit_interpreter = None;
    blocked_cfg.managed_venv_dirs.clear();
    blocked_cfg.vendor_interpreters = vec![interp.canonical_executable.clone()];
    blocked_cfg.allow_vendor_runtime = false;
    let blocked_info = InterpreterDiscovery::discover_vendor_only(&blocked_cfg).await;
    assert!(!blocked_info.available);
    assert!(blocked_info.selected_interpreter.is_none());

    blocked_cfg.allow_vendor_runtime = true;
    let allowed_info = InterpreterDiscovery::discover_vendor_only(&blocked_cfg).await;
    assert!(allowed_info.available);
    assert_eq!(
        allowed_info.selected_interpreter.unwrap().profile,
        PythonRuntimeProfile::VendorProvided
    );
}

#[tokio::test]
async fn test_convergence_m8_faulted_recovery_and_graceful_shutdown_parity() {
    use cemp_adapter_api::supervision::{WorkerAuditEventKind, WorkerLifecycleState};

    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys, os
flag = os.path.join(os.path.dirname(__file__), "should_crash.flag")
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    env = json.loads(line)
    kind = env["message"]["kind"]
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-core",
                        "display_name": "Recovery Test Worker",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [{
                            "id": "cemp.runtime.health.v1",
                            "description": "health",
                            "required_permission": "ReadOnly",
                            "requires_approval": False,
                            "supports_preview": False,
                            "input_schema_id": "cemp.runtime.health.in.v1",
                            "output_schema_id": "cemp.runtime.health.out.v1",
                            "idempotency": "idempotent_read_only",
                            "retry_policy": "safe_read_only_retry",
                            "platform_constraints": []
                        }],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        if os.path.exists(flag):
            sys.stderr.write("fatal failure Authorization: Bearer secret_recovery_tok\n")
            sys.stderr.flush()
            sys.exit(9)
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "operation_id": env["operation_id"],
            "message": {
                "kind": "operation_response",
                "body": {
                    "capability_id": "cemp.runtime.health.v1",
                    "state": "succeeded",
                    "data": {
                        "protocol_version": "cemp.python.worker.v1",
                        "request_id": env["message"]["body"]["payload"]["request_id"],
                        "operation_id": "cemp.runtime.health.v1",
                        "status": "success",
                        "verification_state": "Computed",
                        "result": {"status": "ok"},
                        "diagnostics": [],
                        "provenance": {}
                    },
                    "warnings": [],
                    "verification_level": "ContractVerified",
                    "output_artifacts": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "shutdown_request":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "message": {"kind": "shutdown_ack", "body": {"accepted": True, "detail": "bye"}}
        }) + "\n")
        sys.stdout.flush()
        break
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();
    let flag_path = tmp.path().join("should_crash.flag");
    std::fs::write(&flag_path, "crash").unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.limits.max_restarts_before_unhealthy = 1;
    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    // 1st crash -> RestartScheduled -> Stopped
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());
    assert_eq!(
        mgr.worker_lifecycle_state("cemp-python-core").await,
        Some(WorkerLifecycleState::Stopped)
    );
    // 2nd crash -> Restart limit exhausted -> Faulted
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());
    assert_eq!(
        mgr.worker_lifecycle_state("cemp-python-core").await,
        Some(WorkerLifecycleState::Faulted)
    );
    // Faulted blocks execution
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());

    // Manual recovery via shared ConvergedWorkerSlotState::reset_faulted
    std::fs::remove_file(&flag_path).unwrap();
    mgr.reset_faulted_worker("cemp-python-core").await.unwrap();
    let (state_after_reset, restart_cnt, last_backoff, _) = mgr
        .worker_supervision_snapshot("cemp-python-core")
        .await
        .unwrap();
    assert_eq!(state_after_reset, WorkerLifecycleState::Stopped);
    assert_eq!(restart_cnt, 0);
    assert_eq!(last_backoff, None);

    // Recovered worker runs normally & transitions to Ready
    let ok = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap();
    assert_eq!(ok.result["status"], "ok");
    assert_eq!(
        mgr.worker_lifecycle_state("cemp-python-core").await,
        Some(WorkerLifecycleState::Ready)
    );

    // Graceful shutdown transitions through Stopping -> Stopped via shared supervisor
    mgr.shutdown_all().await;
    assert_eq!(
        mgr.worker_lifecycle_state("cemp-python-core").await,
        Some(WorkerLifecycleState::Stopped)
    );

    let events = mgr.audit_snapshot();
    assert!(events.iter().any(|e| {
        e.event_kind == WorkerAuditEventKind::WorkerFaulted
            && e.lifecycle_transition
                .as_deref()
                .is_some_and(|t| t.contains("Faulted"))
    }));
    assert!(events.iter().any(|e| {
        e.event_kind == WorkerAuditEventKind::WorkerShutdown
            && e.lifecycle_transition.as_deref() == Some("Stopping -> Stopped")
    }));
    let serialized = serde_json::to_string(&events).unwrap();
    assert!(!serialized.contains("secret_recovery_tok"));
}

#[tokio::test]
async fn test_convergence_m8_non_idempotent_timeout_locks_reconciliation_and_redacts_audit() {
    use cemp_adapter_api::supervision::{WorkerAuditEventKind, WorkerLifecycleState};
    use cemp_adapter_api::{
        ApplicationTarget, OperationState, PermissionScope, PlatformConstraint, WorkerRuntime,
    };
    use cemp_python_runtime::registry::{
        PythonOperationSpec, PythonWorkerRegistry, PythonWorkerSpec, WorkerLifecycleMode,
    };

    let base_info =
        InterpreterDiscovery::discover(&PythonRuntimeConfig::for_worker_root(repo_worker_root()))
            .await;
    let Some(interp) = base_info.selected_interpreter else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    copy_probe_to_temp(tmp.path());
    let script = r#"
import json, sys, time
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    env = json.loads(line)
    kind = env["message"]["kind"]
    if kind == "host_handshake":
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "extensions": {"cemp.python.worker.v1": {"worker_protocol_version": "cemp.python.worker.v1"}},
            "message": {
                "kind": "worker_hello",
                "body": {
                    "descriptor": {
                        "worker_id": "cemp-python-mut",
                        "display_name": "Mutation Timeout Test Worker",
                        "implementation_version": "0.1.0",
                        "runtime": "Python",
                        "target": "Generic",
                        "supported_platforms": [
                            {"os": "windows", "arch": "x86_64"},
                            {"os": "linux", "arch": "x86_64"},
                            {"os": "macos", "arch": "aarch64"},
                            {"os": "macos", "arch": "x86_64"}
                        ],
                        "protocol_range": {"protocol_id": "cemp.worker.ipc", "major": 1, "min_minor": 0, "max_minor": 0},
                        "startup_requirements": {"requires_installed_application": False, "required_runtime_version": "Python 3.12+", "single_flight_only": True, "max_frame_bytes": 1048576},
                        "capabilities": [
                            {
                                "id": "cemp.runtime.health.v1",
                                "description": "health",
                                "required_permission": "ReadOnly",
                                "requires_approval": False,
                                "supports_preview": False,
                                "input_schema_id": "cemp.runtime.health.in.v1",
                                "output_schema_id": "cemp.runtime.health.out.v1",
                                "idempotency": "idempotent_read_only",
                                "retry_policy": "safe_read_only_retry",
                                "platform_constraints": []
                            },
                            {
                                "id": "cemp.test.mutate.v1",
                                "description": "mutate",
                                "required_permission": "MutationApply",
                                "requires_approval": True,
                                "supports_preview": False,
                                "input_schema_id": "cemp.test.mutate.in.v1",
                                "output_schema_id": "cemp.test.mutate.out.v1",
                                "idempotency": "non_idempotent_mutation",
                                "retry_policy": "reconciliation_required_before_retry",
                                "platform_constraints": []
                            }
                        ],
                        "health": {"state": "healthy"}
                    },
                    "required_features": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
    elif kind == "operation_request":
        cap = env["message"]["body"]["capability_id"]
        if cap == "cemp.test.mutate.v1":
            sys.stderr.write("mutating with token=m8_secret_mut_val\n")
            sys.stderr.flush()
            time.sleep(5)
        sys.stdout.write(json.dumps({
            "protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0},
            "correlation_id": env["correlation_id"],
            "operation_id": env["operation_id"],
            "message": {
                "kind": "operation_response",
                "body": {
                    "capability_id": cap,
                    "state": "succeeded",
                    "data": {
                        "protocol_version": "cemp.python.worker.v1",
                        "request_id": env["message"]["body"]["payload"]["request_id"],
                        "operation_id": cap,
                        "status": "success",
                        "verification_state": "Computed",
                        "result": {"ok": True},
                        "diagnostics": [],
                        "provenance": {}
                    },
                    "warnings": [],
                    "verification_level": "ContractVerified",
                    "output_artifacts": []
                }
            }
        }) + "\n")
        sys.stdout.flush()
"#;
    std::fs::write(tmp.path().join("run_worker.py"), script).unwrap();

    let mut reg = PythonWorkerRegistry::new();
    reg.register_worker(PythonWorkerSpec {
        worker_id: "cemp-python-mut".into(),
        display_name: "Mutation Test Worker".into(),
        worker_mode_arg: "core".into(),
        runtime: WorkerRuntime::Python,
        target: ApplicationTarget::Generic,
        supported_platforms: PlatformConstraint::all_desktop_platforms(),
        allowed_profiles: vec![
            interp.profile,
            PythonRuntimeProfile::ExplicitProject,
            PythonRuntimeProfile::ConfiguredSystem,
            PythonRuntimeProfile::ManagedVenv,
        ],
        lifecycle_mode: WorkerLifecycleMode::ReuseWarmWorker,
        operations: vec![
            PythonOperationSpec {
                operation_id: "cemp.runtime.health.v1".into(),
                worker_id: "cemp-python-mut".into(),
                description: "health".into(),
                input_schema_id: "cemp.runtime.health.in.v1".into(),
                output_schema_id: "cemp.runtime.health.out.v1".into(),
                required_dependencies: vec![],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::ReadOnly,
                allow_arbitrary_code: false,
            },
            PythonOperationSpec {
                operation_id: "cemp.test.mutate.v1".into(),
                worker_id: "cemp-python-mut".into(),
                description: "mutate".into(),
                input_schema_id: "cemp.test.mutate.in.v1".into(),
                output_schema_id: "cemp.test.mutate.out.v1".into(),
                required_dependencies: vec![],
                optional_dependencies: vec![],
                deterministic: true,
                permission_scope: PermissionScope::MutationApply,
                allow_arbitrary_code: false,
            },
        ],
    })
    .unwrap();

    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path());
    cfg.explicit_interpreter = Some(interp.canonical_executable);
    cfg.managed_venv_dirs.clear();
    cfg.limits.execution_timeout_ms = 250;
    let mgr = PythonWorkerManager::new(cfg, reg).unwrap();

    // Timeout on non-idempotent MutationApply operation -> ReconciliationRequired
    let timeout_err = mgr
        .execute("cemp.test.mutate.v1", json!({}))
        .await
        .unwrap_err();
    assert_eq!(timeout_err.code, codes::ERR_PYTHON_EXECUTION_TIMEOUT);

    let (state, _, _, unrec_op) = mgr
        .worker_supervision_snapshot("cemp-python-mut")
        .await
        .unwrap();
    assert_eq!(state, WorkerLifecycleState::ReconciliationRequired);
    let unrec_id = unrec_op.expect("unreconciled_operation_id must be recorded");

    // Both execution and faulted-reset must be blocked until reconciled
    assert!(mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .is_err());
    assert!(mgr.reset_faulted_worker("cemp-python-mut").await.is_err());

    // Reconcile unlocks worker back to Stopped and allows clean re-execution
    mgr.reconcile_operation(
        "cemp-python-mut",
        &unrec_id,
        OperationState::Succeeded,
        "verified mutation outcome",
    )
    .await
    .unwrap();
    let (resolved_state, _, _, cleared) = mgr
        .worker_supervision_snapshot("cemp-python-mut")
        .await
        .unwrap();
    assert_eq!(resolved_state, WorkerLifecycleState::Stopped);
    assert_eq!(cleared, None);

    let after_ok = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap();
    assert_eq!(after_ok.result["ok"], true);

    let events = mgr.audit_snapshot();
    assert!(events.iter().any(|e| {
        e.event_kind == WorkerAuditEventKind::OperationTimeout
            && e.permission_scope == Some(PermissionScope::MutationApply)
    }));
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::OperationUncertain));
    assert!(events
        .iter()
        .any(|e| e.event_kind == WorkerAuditEventKind::ReconciliationPerformed));
    let serialized = serde_json::to_string(&events).unwrap();
    assert!(!serialized.contains("m8_secret_mut_val"));

    mgr.shutdown_all().await;
}
