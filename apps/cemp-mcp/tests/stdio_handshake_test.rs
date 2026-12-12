use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn cemp_mcp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cemp-mcp")
}

fn create_temp_workspace(suffix: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_stdio_{suffix}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[test]
fn stdio_processes_persist_only_tool_names_and_count_each_call_once() {
    use cemp_mcp::stdio_tool_stats::{StdioToolStats, ENV_STDIO_STATS_DIR};

    let stats_dir = tempfile::tempdir().unwrap();
    let stats = StdioToolStats::for_desktop(stats_dir.path().to_owned());
    let run_client = || {
        let workspace = tempfile::tempdir().unwrap();
        let mut child = Command::new(cemp_mcp_bin())
            .args(["--profiles", "core", "--workspace"])
            .arg(workspace.path())
            .env(ENV_STDIO_STATS_DIR, stats_dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut request = |message: Value| {
            writeln!(stdin, "{message}").unwrap();
            stdin.flush().unwrap();
            if message.get("id").is_none() {
                return Value::Null;
            }
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            let reply: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(reply["id"], message["id"]);
            reply
        };
        let initialized = request(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26", "capabilities": {},
                "clientInfo": { "name": "private-client-marker", "version": "test" }
            }
        }));
        assert_eq!(initialized["result"]["serverInfo"]["name"], "cemp-mcp");
        request(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        let listed = request(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
        assert!(listed["result"]["tools"].is_array());
        let rejected = request(json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "cemp_system_info", "arguments": {"private_argument": "ignored"}}
        }));
        assert!(rejected["error"].is_object());
        let response = request(json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "cemp_system_info", "arguments": {}}
        }));
        assert_eq!(response["result"]["isError"], false);
        drop(stdin);
        assert!(child.wait().unwrap().success());
    };

    assert!(stats.snapshot().unwrap().is_empty());
    run_client();
    assert_eq!(stats.snapshot().unwrap()[0].count, 1);
    let desktop = stats.clone().begin_session();
    assert!(desktop.snapshot().unwrap().is_empty());
    std::thread::scope(|scope| {
        let first = scope.spawn(&run_client);
        let second = scope.spawn(&run_client);
        first.join().unwrap();
        second.join().unwrap();
    });
    let disk: Value =
        serde_json::from_slice(&fs::read(stats_dir.path().join("stdio-tool-counts.json")).unwrap())
            .unwrap();
    assert_eq!(disk, json!({"cemp_system_info": 3}));
    let counts = stats.snapshot().unwrap();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].tool_name, "cemp_system_info");
    assert_eq!(counts[0].count, 3);
    assert_eq!(desktop.snapshot().unwrap()[0].count, 2);
    assert!(stats.begin_session().snapshot().unwrap().is_empty());
}

#[test]
fn test_real_subprocess_mcp_handshake_and_tools_list() {
    let workspace = create_temp_workspace("handshake yarışma");

    let mut child = Command::new(cemp_mcp_bin())
        .arg("--workspace")
        .arg(&workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    // Send a leading blank line and UTF-8 BOM + initialize with experimental boolean flag
    stdin.write_all(b"\n").unwrap();
    stdin
        .write_all(
            "\u{FEFF}{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{\"roots\":{\"listChanged\":true},\"experimental\":{\"supportsStreaming\":true}},\"clientInfo\":{\"name\":\"cemp-stdio-test\",\"version\":\"1.0.0\"}}}\n"
                .as_bytes(),
        )
        .unwrap();
    stdin.flush().unwrap();

    let mut init_line = String::new();
    reader.read_line(&mut init_line).unwrap();
    let init_resp: Value = serde_json::from_str(&init_line).expect("valid initialize JSON-RPC");
    assert_eq!(init_resp["jsonrpc"], "2.0");
    assert_eq!(init_resp["id"], 1);
    assert_eq!(init_resp["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "cemp-mcp");
    assert!(init_resp["result"]["capabilities"]["tools"].is_object());
    assert_eq!(
        init_resp["result"]["capabilities"]["tools"]["listChanged"],
        true
    );

    // Send notifications/initialized
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    // Request tools/list
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    let mut tools_line = String::new();
    reader.read_line(&mut tools_line).unwrap();
    let tools_resp: Value = serde_json::from_str(&tools_line).expect("valid tools/list JSON-RPC");
    assert_eq!(tools_resp["id"], 2);
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let tool_names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    let unique_names: std::collections::BTreeSet<&str> = tool_names.iter().copied().collect();
    assert_eq!(
        unique_names.len(),
        tool_names.len(),
        "tools/list must never contain duplicate tool names"
    );
    assert!(tool_names.contains(&"cemp_system_info"));
    assert!(tool_names.contains(&"cemp_project_init"));
    assert!(tool_names.contains(&"cemp_manifest_verify"));
    assert!(tool_names.contains(&"cemp_dxf_inspect"));
    assert!(tool_names.contains(&"cemp_dxf_quantity_preview"));
    assert!(tool_names.contains(&"cemp_rfem_results_extract"));
    assert!(tool_names.contains(&"cemp_structural_verify"));
    assert!(tool_names.contains(&"cemp_rfem_analysis_provenance"));
    assert!(tool_names.contains(&"cemp_schedule_build"));
    assert!(tool_names.contains(&"cemp_schedule_validate"));
    assert!(tool_names.contains(&"cemp_schedule_primavera_export"));
    assert!(tool_names.contains(&"cemp_schedule_xer_audit"));
    assert!(tool_names.contains(&"cemp_schedule_pmxml_audit"));
    assert!(tool_names.contains(&"cemp_schedule_what_if"));
    assert!(tool_names.contains(&"cemp_schedule_compare"));
    assert!(tool_names.contains(&"cemp_schedule_pdf_extract"));
    for old_name in [
        "build_and_calculate_schedule",
        "validate_schedule_model",
        "export_primavera_file",
        "read_and_audit_schedule",
        "simulate_what_if_scenario",
        "compare_schedules",
    ] {
        assert!(
            !tool_names.contains(&old_name),
            "Old unnamespaced tool '{old_name}' must not remain in tools/list"
        );
    }
    assert!(tool_names.contains(&"cemp_python_runtime_info"));
    assert!(tool_names.contains(&"cemp_python_list_capabilities"));
    assert!(tool_names.contains(&"cemp_python_worker_execute"));
    assert!(tool_names.contains(&"cemp_dxf_query_entities"));
    assert!(tool_names.contains(&"cemp_dxf_blocks_and_text_inspect"));
    assert!(tool_names.contains(&"cemp_dxf_batch_preview"));
    assert!(tool_names.contains(&"cemp_dxf_batch_apply"));
    assert!(tool_names.contains(&"cemp_autocad_query_entities"));
    assert!(tool_names.contains(&"cemp_autocad_annotations_and_blocks_inspect"));
    assert!(tool_names.contains(&"cemp_autocad_edit_preview"));
    assert!(tool_names.contains(&"cemp_autocad_edit_apply"));
    assert!(tool_names.contains(&"cemp_autocad_document_preview"));
    assert!(tool_names.contains(&"cemp_autocad_document_apply"));
    assert!(tool_names.contains(&"cemp_sap2000_health"));
    assert!(tool_names.contains(&"cemp_sap2000_model_inspect"));
    assert!(tool_names.contains(&"cemp_sap2000_analysis_preview"));
    assert!(tool_names.contains(&"cemp_sap2000_results_extract"));
    assert!(tool_names.contains(&"cemp_excel_inspect_formulas"));
    assert!(tool_names.contains(&"cemp_excel_patch_preview"));
    assert!(tool_names.contains(&"cemp_excel_patch_apply"));
    assert!(tool_names.contains(&"cemp_excel_com_recalculate_export"));
    assert!(tool_names.contains(&"cemp_rfem_model_preview"));
    assert!(tool_names.contains(&"cemp_rfem_model_apply"));
    assert!(tool_names.contains(&"cemp_rfem_dynamic_results_extract"));
    assert!(tool_names.contains(&"cemp_rfem_export_preview"));
    assert!(tool_names.contains(&"cemp_rfem_export_apply"));
    assert!(tool_names.contains(&"cemp_capabilities_search"));
    assert!(tool_names.contains(&"cemp_capability_describe"));
    assert!(tool_names.contains(&"cemp_dask_inspect_and_validate"));
    assert!(tool_names.contains(&"cemp_dask_cross_artifact_verify"));
    assert!(
        !tool_names.contains(&"cemp_model_preview"),
        "Removed alias cemp_model_preview must not appear in tools/list"
    );
    assert!(
        !tool_names.contains(&"cemp_model_apply"),
        "Removed alias cemp_model_apply must not appear in tools/list"
    );
    assert_eq!(tools.len(), 117);
    assert!(tool_names.contains(&"cemp_sap2000_reset"));
    assert!(tool_names.contains(&"cemp_m11_workflow_preview"));
    assert!(tool_names.contains(&"cemp_m11_workflow_apply"));
    assert!(tool_names.contains(&"cemp_m11_workflow_verify"));

    let project_init_tool = tools
        .iter()
        .find(|t| t["name"] == "cemp_project_init")
        .expect("cemp_project_init in tools/list");
    assert!(
        project_init_tool["outputSchema"].is_object(),
        "critical workflow tools/list entry must include outputSchema"
    );
    let m11_apply_tool = tools
        .iter()
        .find(|t| t["name"] == "cemp_m11_workflow_apply")
        .expect("cemp_m11_workflow_apply in tools/list");
    assert!(
        m11_apply_tool["outputSchema"].is_object(),
        "M11 workflow tools/list entry must include outputSchema"
    );

    // Call cemp_system_info over real stdio
    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"cemp_system_info\",\"arguments\":{}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();

    let mut call_line = String::new();
    reader.read_line(&mut call_line).unwrap();
    let call_resp: Value = serde_json::from_str(&call_line).expect("valid tools/call JSON-RPC");
    assert_eq!(call_resp["id"], 3);
    assert_eq!(call_resp["result"]["isError"], false);
    let content_text = call_resp["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let sys_info: Value = serde_json::from_str(content_text).expect("valid system info JSON");
    assert!(sys_info["cemp_version"].is_string());

    // Call critical workflow tool cemp_project_init over stdio -> verifies structuredContent alongside content[0].text
    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"cemp_project_init\",\"arguments\":{\"project_name\":\"Stdio Test Project\",\"unit_preset\":\"SI_MM_N\"}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();

    let mut init_call_line = String::new();
    reader.read_line(&mut init_call_line).unwrap();
    let init_call_resp: Value =
        serde_json::from_str(&init_call_line).expect("valid cemp_project_init JSON-RPC");
    assert_eq!(init_call_resp["id"], 4);
    assert_eq!(init_call_resp["result"]["isError"], false);
    assert!(init_call_resp["result"]["content"][0]["text"].is_string());
    let sc = &init_call_resp["result"]["structuredContent"];
    assert_eq!(sc["schema_version"], "cemp.mcp.tool_result.v1");
    assert_eq!(sc["tool_name"], "cemp_project_init");
    assert_eq!(sc["status"], "ok");
    assert!(sc["verification"]["project_id"].is_string());

    // Close stdin -> clean shutdown
    drop(stdin);
    let output = child.wait_with_output().expect("wait for child");
    assert!(
        output.status.success(),
        "expected clean exit, got {:?}, stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("[cemp-mcp] Initializing CEMP MCP server"));

    let _ = fs::remove_dir_all(&workspace);
}

#[test]
fn test_real_subprocess_malformed_message_recovers_and_eof_before_init_fails_cleanly() {
    let workspace = create_temp_workspace("malformed");

    // 1. Malformed JSON before initialize -> returns -32700 error, logs to stderr, then succeeds on valid initialize
    let mut child = Command::new(cemp_mcp_bin())
        .arg("--workspace")
        .arg(&workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    stdin.write_all(b"{not valid json\n").unwrap();
    stdin.flush().unwrap();

    let mut err_line = String::new();
    reader.read_line(&mut err_line).unwrap();
    let err_resp: Value = serde_json::from_str(&err_line).expect("valid JSON-RPC error");
    assert_eq!(err_resp["error"]["code"], -32700);
    assert!(err_resp["id"].is_null());

    // Invalid MCP request with non-scalar id -> -32600 with id=null
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"tools/list\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    let mut invalid_req_line = String::new();
    reader.read_line(&mut invalid_req_line).unwrap();
    let invalid_req_resp: Value =
        serde_json::from_str(&invalid_req_line).expect("valid JSON-RPC invalid request error");
    assert_eq!(invalid_req_resp["error"]["code"], -32600);
    assert!(invalid_req_resp["id"].is_null());

    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"clientInfo\":{\"name\":\"recovery-test\",\"version\":\"1.0\"}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();

    let mut init_line = String::new();
    reader.read_line(&mut init_line).unwrap();
    let init_resp: Value = serde_json::from_str(&init_line).expect("valid initialize after error");
    assert_eq!(init_resp["id"], 10);
    assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();
    drop(stdin);

    let output = child.wait_with_output().expect("wait for child");
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Malformed JSON-RPC message"));

    // 2. Immediate EOF before initialize -> exits non-zero with empty stdout
    let eof_child = Command::new(cemp_mcp_bin())
        .arg("--workspace")
        .arg(&workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run cemp-mcp with null stdin");

    assert!(!eof_child.status.success());
    assert!(eof_child.stdout.is_empty());
    let eof_stderr = String::from_utf8_lossy(&eof_child.stderr);
    assert!(eof_stderr.contains("ConnectionClosed"));

    let _ = fs::remove_dir_all(&workspace);
}

#[test]
fn test_system_info_cli_flag_remains_functional() {
    let workspace = create_temp_workspace("sysinfo");
    let output = Command::new(cemp_mcp_bin())
        .arg("--workspace")
        .arg(&workspace)
        .arg("--system-info")
        .output()
        .expect("run --system-info");

    assert!(output.status.success());
    let parsed: Value =
        serde_json::from_slice(&output.stdout).expect("--system-info stdout must be valid JSON");
    assert!(parsed["cemp_version"].is_string());
    assert!(parsed["os"].is_string());

    let _ = fs::remove_dir_all(&workspace);
}
