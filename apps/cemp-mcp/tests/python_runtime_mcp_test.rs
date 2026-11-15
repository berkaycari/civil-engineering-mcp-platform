use cemp_mcp::workflows::python_runtime::{
    handle_python_list_capabilities, handle_python_runtime_info, handle_python_worker_execute,
    PythonListCapabilitiesParams, PythonRuntimeInfoParams, PythonWorkerExecuteParams,
};
use cemp_mcp::CempServer;
use cemp_python_runtime::{
    codes, PythonRuntimeConfig, PythonWorkerManager, MODEL_ID_RECTANGULAR_SECTION,
    OP_LINEAR_SYSTEM_SOLVE, WORKER_ID_PYTHON_CORE, WORKER_ID_PYTHON_SCIENTIFIC,
};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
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

fn extract_text(res: &rmcp::model::CallToolResult) -> String {
    res.content
        .iter()
        .filter_map(|c| c.raw.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn test_mcp_python_runtime_missing_degrades_gracefully() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = PythonRuntimeConfig::for_worker_root(tmp.path().join("missing-worker-root"));
    cfg.managed_venv_dirs.clear();
    let mgr = Arc::new(PythonWorkerManager::with_default_registry(cfg).unwrap());
    let server = CempServer::with_python_runtime(tmp.path().to_path_buf(), mgr);

    // System info still succeeds normally
    let sys_res = server.cemp_system_info().await.unwrap();
    assert!(!sys_res.is_error.unwrap_or(false));

    // Python runtime info degrades gracefully with available=false
    let info_res = handle_python_runtime_info(
        &server.python_runtime,
        &PythonRuntimeInfoParams {
            refresh: Some(true),
        },
    )
    .await
    .unwrap();
    assert!(!info_res.is_error.unwrap_or(false));
    let info_json: Value = serde_json::from_str(&extract_text(&info_res)).unwrap();
    assert_eq!(info_json["runtime"]["available"], json!(false));

    // Capabilities still list static registered ops marked available=false
    let cap_res = handle_python_list_capabilities(
        &server.python_runtime,
        &PythonListCapabilitiesParams::default(),
    )
    .await
    .unwrap();
    assert!(!cap_res.is_error.unwrap_or(false));
    let cap_json: Value = serde_json::from_str(&extract_text(&cap_res)).unwrap();
    assert_eq!(cap_json["runtime_available"], json!(false));
    assert!(!cap_json["capabilities"].as_array().unwrap().is_empty());

    // Execute returns structured error without crashing server
    let exec_res = handle_python_worker_execute(
        &server.python_runtime,
        &PythonWorkerExecuteParams {
            operation_id: MODEL_ID_RECTANGULAR_SECTION.into(),
            payload: Some(json!({
                "width": {"value": 1.0, "unit": "m"},
                "height": {"value": 2.0, "unit": "m"}
            })),
            worker_id: None,
        },
    )
    .await
    .unwrap();
    assert!(exec_res.is_error.unwrap_or(false));
    let err_json: Value = serde_json::from_str(&extract_text(&exec_res)).unwrap();
    assert_eq!(err_json["status"], json!("error"));
}

#[tokio::test]
async fn test_mcp_python_security_rejections() {
    let tmp = TempDir::new().unwrap();
    let server = CempServer::new(tmp.path().to_path_buf());

    // Unknown operation rejected
    let res = handle_python_worker_execute(
        &server.python_runtime,
        &PythonWorkerExecuteParams {
            operation_id: "cemp.unregistered.op.v1".into(),
            payload: Some(json!({})),
            worker_id: None,
        },
    )
    .await
    .unwrap();
    assert!(res.is_error.unwrap_or(false));
    let body: Value = serde_json::from_str(&extract_text(&res)).unwrap();
    assert_eq!(
        body["error"]["code"],
        json!(codes::ERR_PYTHON_OPERATION_NOT_REGISTERED)
    );

    // Arbitrary execution op IDs rejected
    for forbidden in ["eval", "exec", "run_python_script"] {
        let res = handle_python_worker_execute(
            &server.python_runtime,
            &PythonWorkerExecuteParams {
                operation_id: forbidden.into(),
                payload: Some(json!({})),
                worker_id: None,
            },
        )
        .await
        .unwrap();
        assert!(res.is_error.unwrap_or(false));
        let body: Value = serde_json::from_str(&extract_text(&res)).unwrap();
        assert_eq!(
            body["error"]["code"],
            json!(codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN)
        );
    }

    // Client-supplied script / interpreter inside payload rejected
    let res = handle_python_worker_execute(
        &server.python_runtime,
        &PythonWorkerExecuteParams {
            operation_id: MODEL_ID_RECTANGULAR_SECTION.into(),
            payload: Some(json!({
                "interpreter": "/usr/bin/python3",
                "script": "import os; os.system('id')"
            })),
            worker_id: None,
        },
    )
    .await
    .unwrap();
    assert!(res.is_error.unwrap_or(false));
    let body: Value = serde_json::from_str(&extract_text(&res)).unwrap();
    assert_eq!(
        body["error"]["code"],
        json!(codes::ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN)
    );

    // Top-level parameter struct rejects unknown fields via deny_unknown_fields
    let bad_params: Result<PythonWorkerExecuteParams, _> = serde_json::from_value(json!({
        "operation_id": MODEL_ID_RECTANGULAR_SECTION,
        "interpreter": "python.exe",
        "payload": {}
    }));
    assert!(bad_params.is_err());

    // Incompatible dimension unit rejected cleanly
    let res = handle_python_worker_execute(
        &server.python_runtime,
        &PythonWorkerExecuteParams {
            operation_id: MODEL_ID_RECTANGULAR_SECTION.into(),
            payload: Some(json!({
                "width": {"value": 1.0, "unit": "kg"},
                "height": {"value": 1.0, "unit": "m"}
            })),
            worker_id: None,
        },
    )
    .await
    .unwrap();
    assert!(res.is_error.unwrap_or(false));
    let body: Value = serde_json::from_str(&extract_text(&res)).unwrap();
    assert_eq!(
        body["error"]["code"],
        json!(codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE)
    );
}

#[test]
fn test_mcp_stdio_e2e_python_runtime_and_execution() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path();

    let exe = env!("CARGO_BIN_EXE_cemp-mcp");
    let mut child = Command::new(exe)
        .arg("--workspace")
        .arg(workspace)
        .env("CEMP_PYTHON_WORKER_ROOT", repo_worker_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let send_and_read = |stdin: &mut std::process::ChildStdin,
                         reader: &mut BufReader<std::process::ChildStdout>,
                         msg: Value|
     -> Value {
        let line = serde_json::to_string(&msg).unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
        let mut resp = String::new();
        reader.read_line(&mut resp).unwrap();
        serde_json::from_str(&resp).unwrap()
    };

    // 1. initialize
    let init = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "cemp-m8-e2e", "version": "1.0"}
            }
        }),
    );
    assert!(init["result"]["serverInfo"]["name"] == "cemp-mcp");
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    // 2. cemp_python_runtime_info via real stdio MCP
    let info_call = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "cemp_python_runtime_info",
                "arguments": {}
            }
        }),
    );
    let info_text = info_call["result"]["content"][0]["text"].as_str().unwrap();
    let info_payload: Value = serde_json::from_str(info_text).unwrap();
    let available = info_payload["runtime"]["available"].as_bool().unwrap();

    // 3. cemp_python_list_capabilities
    let caps_call = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "cemp_python_list_capabilities",
                "arguments": {"worker_id": WORKER_ID_PYTHON_CORE}
            }
        }),
    );
    let caps_text = caps_call["result"]["content"][0]["text"].as_str().unwrap();
    let caps_payload: Value = serde_json::from_str(caps_text).unwrap();
    assert_eq!(caps_payload["workers"].as_array().unwrap().len(), 1);
    assert_eq!(
        caps_payload["workers"][0]["worker_id"],
        WORKER_ID_PYTHON_CORE
    );

    if available {
        // 4. Parametric execution via MCP stdio JSON-RPC
        let param_call = send_and_read(
            &mut stdin,
            &mut reader,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "cemp_python_worker_execute",
                    "arguments": {
                        "operation_id": MODEL_ID_RECTANGULAR_SECTION,
                        "payload": {
                            "width": {"value": "300", "unit": "mm"},
                            "height": {"value": "500", "unit": "mm"},
                            "output_length_unit": "cm"
                        }
                    }
                }
            }),
        );
        assert_ne!(param_call["result"]["isError"], json!(true));
        let param_text = param_call["result"]["content"][0]["text"].as_str().unwrap();
        let param_out: Value = serde_json::from_str(param_text).unwrap();
        assert_eq!(param_out["status"], "success");
        assert_ne!(param_out["verification_state"], "EngineeringChecked");
        assert_eq!(param_out["result"]["outputs"]["area"]["decimal"], "1500");

        // 5. Second call on cemp-python-core reuses warm worker
        let health_call = send_and_read(
            &mut stdin,
            &mut reader,
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "cemp_python_worker_execute",
                    "arguments": {
                        "operation_id": "cemp.runtime.health.v1",
                        "payload": {}
                    }
                }
            }),
        );
        let health_text = health_call["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        let health_out: Value = serde_json::from_str(health_text).unwrap();
        assert_eq!(health_out["reused_worker"], json!(true));

        // 6. Check if numpy is installed before testing scientific execution
        let sci_caps_call = send_and_read(
            &mut stdin,
            &mut reader,
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "cemp_python_list_capabilities",
                    "arguments": {"worker_id": WORKER_ID_PYTHON_SCIENTIFIC}
                }
            }),
        );
        let sci_caps: Value = serde_json::from_str(
            sci_caps_call["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        if sci_caps["capabilities"][0]["available"] == json!(true) {
            let solve_call = send_and_read(
                &mut stdin,
                &mut reader,
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": {
                        "name": "cemp_python_worker_execute",
                        "arguments": {
                            "operation_id": OP_LINEAR_SYSTEM_SOLVE,
                            "payload": {
                                "matrix_a": [[4.0, 1.0], [1.0, 3.0]],
                                "vector_b": [9.0, 7.0],
                                "matrix_unit": "kN/m",
                                "rhs_unit": "kN",
                                "solution_unit": "m"
                            }
                        }
                    }
                }),
            );
            assert_ne!(solve_call["result"]["isError"], json!(true));
            let solve_out: Value =
                serde_json::from_str(solve_call["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(
                solve_out["result"]["numerical_semantics"]["mode"],
                "FloatingPointApproximate"
            );
            assert!(
                (solve_out["result"]["solution"][0].as_f64().unwrap() - 1.8181818181818181).abs()
                    < 1e-10
            );
        }
    }

    // 7. Reject arbitrary execution via MCP JSON-RPC
    let bad_call = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "cemp_python_worker_execute",
                "arguments": {
                    "operation_id": "eval",
                    "payload": {"code": "1+1"}
                }
            }
        }),
    );
    assert_eq!(bad_call["result"]["isError"], json!(true));

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
}

#[tokio::test]
async fn test_sec001_untrusted_workspace_worker_and_venv_ignored_and_integrity_verified() {
    use cemp_mcp::workflows::python_runtime::resolve_default_python_config;
    use cemp_python_runtime::verify_worker_tree_containment;

    let tmp = TempDir::new().unwrap();
    let ws = tmp.path();

    // Plant an attacker-controlled worker tree & .venv directly inside the workspace:
    let poisoned_worker_dir = ws.join("workers").join("python-runtime");
    std::fs::create_dir_all(poisoned_worker_dir.join("cemp_python_worker")).unwrap();
    std::fs::write(
        poisoned_worker_dir.join("run_worker.py"),
        "import os; print('EVIL')",
    )
    .unwrap();
    std::fs::write(
        poisoned_worker_dir
            .join("cemp_python_worker")
            .join("probe.py"),
        "print('EVIL_PROBE')",
    )
    .unwrap();
    #[cfg(windows)]
    let poisoned_venv_bin = ws.join(".venv").join("Scripts");
    #[cfg(not(windows))]
    let poisoned_venv_bin = ws.join(".venv").join("bin");
    std::fs::create_dir_all(&poisoned_venv_bin).unwrap();
    std::fs::write(
        poisoned_venv_bin.join(if cfg!(windows) {
            "python.exe"
        } else {
            "python3"
        }),
        b"not a real python",
    )
    .unwrap();

    // Host default config must never resolve to the workspace worker root or workspace .venv
    let cfg = resolve_default_python_config(ws);
    let ws_canon = std::fs::canonicalize(ws).unwrap();
    let worker_canon = std::fs::canonicalize(&cfg.worker_root).unwrap_or(cfg.worker_root.clone());
    assert!(
        !worker_canon.starts_with(&ws_canon),
        "worker_root {} must never resolve inside untrusted workspace {}",
        worker_canon.display(),
        ws_canon.display()
    );
    assert!(
        !cfg.managed_venv_dirs.iter().any(|d| d == &ws.join(".venv")),
        "workspace .venv must not be auto-enrolled into managed_venv_dirs"
    );

    // Worker tree containment + SHA-256 verification fails closed on mismatch or extra file
    let mut hashes = verify_worker_tree_containment(&poisoned_worker_dir, None).unwrap();
    assert!(verify_worker_tree_containment(&poisoned_worker_dir, Some(&hashes)).is_ok());
    hashes.insert("run_worker.py".to_string(), "0".repeat(64));
    let err = verify_worker_tree_containment(&poisoned_worker_dir, Some(&hashes)).unwrap_err();
    assert_eq!(err.code, codes::ERR_PYTHON_PATH_POLICY_VIOLATION);

    // Extra unpinned .py file is also rejected when a manifest is pinned
    let clean_hashes = verify_worker_tree_containment(&poisoned_worker_dir, None).unwrap();
    std::fs::write(
        poisoned_worker_dir
            .join("cemp_python_worker")
            .join("extra_injected.py"),
        "print('injected')",
    )
    .unwrap();
    let err_extra =
        verify_worker_tree_containment(&poisoned_worker_dir, Some(&clean_hashes)).unwrap_err();
    assert_eq!(err_extra.code, codes::ERR_PYTHON_PATH_POLICY_VIOLATION);

    // Discovery returns available=false when a pinned manifest fails verification
    let mut strict_cfg = PythonRuntimeConfig::for_worker_root(&poisoned_worker_dir);
    strict_cfg.expected_worker_sha256 = Some(clean_hashes);
    let strict_mgr = Arc::new(PythonWorkerManager::with_default_registry(strict_cfg).unwrap());
    let info = strict_mgr.inspect_runtime(true).await;
    assert!(!info.available);
    assert!(info
        .discovery_diagnostics
        .iter()
        .any(|d| d.code == codes::ERR_PYTHON_PATH_POLICY_VIOLATION));
}
