use cemp_adapter_api::{McpProfile, PermissionScope, ToolRiskClass};
use cemp_mcp::{
    catalog::{
        self, CapabilitiesSearchReport, CapabilityDescribeReport, ALWAYS_LOADED_TOOLS,
        ENV_MCP_PROFILES,
    },
    CempServer,
};
use rmcp::{
    model::{CallToolRequestParam, ClientInfo, ErrorCode},
    service::{NotificationContext, RoleClient},
    ClientHandler, ServiceError, ServiceExt,
};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::Duration;
use tokio::sync::mpsc as tokio_mpsc;

fn new_temp_workspace(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[derive(Clone)]
struct NotifyingClientHandler {
    list_changed_count: Arc<AtomicUsize>,
    list_changed_tx: Arc<Mutex<tokio_mpsc::UnboundedSender<()>>>,
}

impl NotifyingClientHandler {
    fn new() -> (Self, tokio_mpsc::UnboundedReceiver<()>) {
        let (tx, rx) = tokio_mpsc::unbounded_channel();
        (
            Self {
                list_changed_count: Arc::new(AtomicUsize::new(0)),
                list_changed_tx: Arc::new(Mutex::new(tx)),
            },
            rx,
        )
    }

    fn count(&self) -> usize {
        self.list_changed_count.load(Ordering::SeqCst)
    }
}

impl ClientHandler for NotifyingClientHandler {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }

    fn on_tool_list_changed(
        &self,
        _context: NotificationContext<RoleClient>,
    ) -> impl Future<Output = ()> + Send + '_ {
        self.list_changed_count.fetch_add(1, Ordering::SeqCst);
        if let Ok(tx) = self.list_changed_tx.lock() {
            let _ = tx.send(());
        }
        std::future::ready(())
    }
}

fn assert_invalid_params(err: ServiceError, context: &str) {
    match err {
        ServiceError::McpError(data) => {
            assert_eq!(
                data.code,
                ErrorCode::INVALID_PARAMS,
                "{context}: expected JSON-RPC -32602 INVALID_PARAMS, got {:?}",
                data
            );
        }
        other => panic!("{context}: expected ServiceError::McpError, got {other:?}"),
    }
}

#[test]
fn catalog_completeness_and_router_parity_61_tools_over_240_operations() {
    let ws = new_temp_workspace("cemp_h7_catalog_parity");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let router_tools = server.tool_router.list_all();
    catalog::verify_catalog_against_router(server.catalog(), &router_tools)
        .expect("static catalog must match ToolRouter tools 1:1");

    assert_eq!(
        server.catalog().len(),
        114,
        "Consolidated catalog must contain 114 tools"
    );

    let total_ops: usize = server.catalog().iter().map(|t| t.operations.len()).sum();
    assert!(
        total_ops > 240,
        "H7 catalog must index >240 discrete sub-operations, got {total_ops}"
    );

    let mut seen_op_ids = HashSet::new();
    for tool_meta in server.catalog() {
        for op in &tool_meta.operations {
            assert!(
                seen_op_ids.insert(op.operation_id.clone()),
                "duplicate operation_id detected: {}",
                op.operation_id
            );
        }
    }

    for always_name in ALWAYS_LOADED_TOOLS {
        let meta = server
            .catalog()
            .iter()
            .find(|m| m.tool_name == always_name)
            .unwrap_or_else(|| panic!("missing always-loaded tool {always_name}"));
        assert!(meta.always_loaded, "{always_name} must set always_loaded");
        assert_eq!(meta.profile, McpProfile::Core);
    }

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn strict_json_schemas_and_runtime_unknown_field_rejection() {
    let ws = new_temp_workspace("cemp_h7_strict_schemas");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    // 1. Inspect every registered JSON Schema at the schema level.
    for tool in server.tool_router.list_all() {
        let schema_val = Value::Object(tool.input_schema.as_ref().clone());
        if tool.name.as_ref() != "cemp_system_info" {
            assert_eq!(
                schema_val.get("additionalProperties"),
                Some(&Value::Bool(false)),
                "tool '{}' top-level input_schema must set additionalProperties: false (got {})",
                tool.name,
                schema_val
            );
        }

        if matches!(
            tool.name.as_ref(),
            "cemp_dxf_batch_preview" | "cemp_dxf_batch_apply"
        ) {
            let schema_json = serde_json::to_string(&schema_val).unwrap();
            assert_eq!(
                schema_val["properties"]["operations"]["type"], "array",
                "{} operations field must be a typed array schema",
                tool.name
            );
            for variant in [
                "create_layer",
                "create_line",
                "insert_block",
                "create_circle",
            ] {
                assert!(
                    schema_json.contains(variant),
                    "{} schema must expose typed DxfMutationOp variant '{variant}'",
                    tool.name
                );
            }
        }
    }

    // 2. Runtime JSON-RPC call_tool checks over real duplex transport.
    let (server_transport, client_transport) = tokio::io::duplex(65536);
    let server_handle = tokio::spawn(async move {
        let running = server.serve(server_transport).await?;
        running.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });

    let (client_handler, _rx) = NotifyingClientHandler::new();
    let client = client_handler.serve(client_transport).await.unwrap();

    // Valid parameterless call succeeds
    let sys_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_system_info".into(),
            arguments: Some(serde_json::Map::new()),
        })
        .await
        .expect("empty {} on cemp_system_info should succeed");
    assert_eq!(sys_res.is_error, Some(false));

    // Unexpected argument on parameterless cemp_system_info fails closed with -32602
    let sys_bad = client
        .call_tool(CallToolRequestParam {
            name: "cemp_system_info".into(),
            arguments: Some(
                serde_json::json!({ "unexpected_h7_field": true })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        })
        .await
        .expect_err("unknown field on cemp_system_info must be rejected");
    assert_invalid_params(sys_bad, "cemp_system_info unknown field");

    // Unknown field on cemp_project_init fails closed with -32602
    let init_bad = client
        .call_tool(CallToolRequestParam {
            name: "cemp_project_init".into(),
            arguments: Some(
                serde_json::json!({
                    "project_name": "Bridge",
                    "unexpected_h7_field": "reject_me"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .expect_err("unknown field on cemp_project_init must be rejected");
    assert_invalid_params(init_bad, "cemp_project_init unknown field");

    // Unknown field on cemp_capabilities_search fails closed with -32602
    let search_bad = client
        .call_tool(CallToolRequestParam {
            name: "cemp_capabilities_search".into(),
            arguments: Some(
                serde_json::json!({ "unexpected_h7_field": 123 })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        })
        .await
        .expect_err("unknown field on cemp_capabilities_search must be rejected");
    assert_invalid_params(search_bad, "cemp_capabilities_search unknown field");

    // Unknown top-level field on cemp_dxf_batch_preview fails closed with -32602
    let dxf_unknown = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_batch_preview".into(),
            arguments: Some(
                serde_json::json!({
                    "input_file": "plan.dxf",
                    "operations": [],
                    "unexpected_h7_field": true
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .expect_err("unknown field on cemp_dxf_batch_preview must fail with -32602");
    assert_invalid_params(dxf_unknown, "cemp_dxf_batch_preview unknown field");

    // Invalid DxfMutationOp tag returns deterministic tool error
    let dxf_file = ws.join("plan.dxf");
    fs::write(&dxf_file, "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n").unwrap();
    let dxf_bad_op = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_batch_preview".into(),
            arguments: Some(
                serde_json::json!({
                    "input_file": "plan.dxf",
                    "operations": [{ "op": "unknown_dynamic_op" }]
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .expect("handler should return CallToolResult::error for invalid op");
    assert_eq!(dxf_bad_op.is_error, Some(true));

    let _ = client.cancel().await;
    let _ = server_handle.await;
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn selective_profiles_and_token_budget_reduction_exceeds_85_percent() {
    let ws = new_temp_workspace("cemp_h7_profile_budget");

    // Core profile -> 5 tools (3 always loaded + 2 project tools)
    let core_server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Core]));
    let active_core = core_server.list_active_tools();
    assert_eq!(active_core.len(), 5);
    let active_core_names: BTreeSet<String> =
        active_core.iter().map(|t| t.name.to_string()).collect();
    for expected in [
        "cemp_system_info",
        "cemp_capabilities_search",
        "cemp_capability_describe",
        "cemp_project_init",
        "cemp_manifest_verify",
    ] {
        assert!(active_core_names.contains(expected));
    }

    let budget = catalog::compute_token_budget(
        &core_server.tool_router.list_all(),
        &core_server.active_profiles(),
        core_server.catalog(),
    );
    eprintln!(
        "[H7 token budget] active_tools={} total_tools={} ops={} active_bytes={} full_bytes={} active_tokens={} full_tokens={} reduction={}%",
        budget.active_tool_count,
        budget.total_catalog_tool_count,
        budget.total_operation_count,
        budget.active_schema_json_bytes,
        budget.full_catalog_schema_json_bytes,
        budget.estimated_active_schema_tokens,
        budget.estimated_full_catalog_schema_tokens,
        budget.schema_token_reduction_percent
    );
    assert_eq!(budget.total_catalog_tool_count, 114);
    assert_eq!(budget.active_tool_count, 5);
    assert!(budget.total_operation_count > 240);
    assert!(
        budget.schema_token_reduction_percent > 85,
        "core/minimal profile must achieve >85% token reduction vs all tools, got {}%",
        budget.schema_token_reduction_percent
    );

    // Empty profile set -> strictly the 3 always-loaded discovery/system tools
    let discovery_only = CempServer::with_profiles(ws.clone(), BTreeSet::new());
    let active_minimal = discovery_only.list_active_tools();
    assert_eq!(active_minimal.len(), 3);
    let minimal_names: BTreeSet<String> =
        active_minimal.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(
        minimal_names,
        ALWAYS_LOADED_TOOLS
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    );

    // Single domain profiles: RFEM (3 + 15 = 18), Excel (3 + 10 = 13)
    let rfem_server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Rfem]));
    assert_eq!(rfem_server.list_active_tools().len(), 18);
    assert!(rfem_server.is_tool_active("cemp_rfem_model_preview"));
    assert!(!rfem_server.is_tool_active("cemp_sap2000_health"));

    let excel_server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Excel]));
    assert_eq!(excel_server.list_active_tools().len(), 13);
    assert!(excel_server.is_tool_active("cemp_excel_patch_preview"));
    assert!(!excel_server.is_tool_active("cemp_project_init"));

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn duplex_client_dynamic_discovery_and_tool_list_changed_notifications() {
    let ws = new_temp_workspace("cemp_h7_duplex_discovery");
    let server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Core]));

    let (server_transport, client_transport) = tokio::io::duplex(65536);
    let server_handle = tokio::spawn(async move {
        let running = server.serve(server_transport).await?;
        running.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });

    let (client_handler, mut list_changed_rx) = NotifyingClientHandler::new();
    let handler_probe = client_handler.clone();
    let client = client_handler.serve(client_transport).await.unwrap();

    // Server capabilities must advertise listChanged = true
    let peer_info = client.peer_info().expect("peer_info");
    assert_eq!(
        peer_info
            .capabilities
            .tools
            .as_ref()
            .and_then(|t| t.list_changed),
        Some(true)
    );

    // Initially only Core (5 tools) are active
    let initial_tools = client.list_tools(None).await.unwrap().tools;
    assert_eq!(initial_tools.len(), 5);

    // Calling inactive RFEM tool fails closed with -32602 naming the owner profile
    let inactive_err = client
        .call_tool(CallToolRequestParam {
            name: "cemp_rfem_model_preview".into(),
            arguments: Some(serde_json::Map::new()),
        })
        .await
        .expect_err("calling inactive RFEM tool must fail closed");
    match &inactive_err {
        ServiceError::McpError(data) => {
            assert_eq!(data.code, ErrorCode::INVALID_PARAMS);
            assert!(
                data.message.contains("rfem"),
                "inactive tool error should mention owning profile 'rfem': {}",
                data.message
            );
        }
        other => panic!("unexpected error variant: {other:?}"),
    }

    // 1. Read-only searches across inactive profiles (orthotropic modal, openpyxl, primavera)
    for (query, expected_tool, expected_op) in [
        (
            "orthotropic modal",
            "cemp_structural_verify",
            "CHK-13-SURFACES-AND-ORTHOTROPY",
        ),
        (
            "openpyxl",
            "cemp_excel_inspect_formulas",
            "excel.formulas.inspect_drawings_and_charts",
        ),
        (
            "primavera",
            "cemp_schedule_primavera_export",
            "schedule.primavera.export_xer",
        ),
    ] {
        let search_res = client
            .call_tool(CallToolRequestParam {
                name: "cemp_capabilities_search".into(),
                arguments: Some(
                    serde_json::json!({ "query": query, "limit": 15 })
                        .as_object()
                        .unwrap()
                        .clone(),
                ),
            })
            .await
            .unwrap();
        assert_eq!(search_res.is_error, Some(false));
        let report: CapabilitiesSearchReport =
            serde_json::from_str(&search_res.content[0].as_text().unwrap().text).unwrap();
        assert!(!report.profiles_changed);
        let item = report
            .tools
            .iter()
            .find(|t| t.tool_name == expected_tool)
            .unwrap_or_else(|| panic!("query '{query}' must return '{expected_tool}'"));
        assert!(
            item.matched_operations
                .iter()
                .any(|op| op.operation_id == expected_op),
            "query '{query}' must match operation '{expected_op}' inside '{expected_tool}'"
        );
    }
    assert_eq!(handler_probe.count(), 0);
    assert_eq!(client.list_tools(None).await.unwrap().tools.len(), 5);

    // 2. Filtered search by risk_class & permission_scope
    let export_search = client
        .call_tool(CallToolRequestParam {
            name: "cemp_capabilities_search".into(),
            arguments: Some(
                serde_json::json!({
                    "profile": "cad",
                    "risk_class": "EXP",
                    "permission_scope": "deliverable_export"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .unwrap();
    let export_report: CapabilitiesSearchReport =
        serde_json::from_str(&export_search.content[0].as_text().unwrap().text).unwrap();
    assert!(!export_report.tools.is_empty());
    assert!(export_report.tools.iter().all(|t| {
        t.profile == McpProfile::Cad
            && t.risk_class == ToolRiskClass::ManifestExport
            && t.permission_scope == PermissionScope::DeliverableExport
    }));

    // 3. Activate matched profiles via cemp_capabilities_search -> emits notifications/tools/list_changed
    let activate_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_capabilities_search".into(),
            arguments: Some(
                serde_json::json!({
                    "query": "orthotropic modal",
                    "activate_matched_profiles": true
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .unwrap();
    let activate_report: CapabilitiesSearchReport =
        serde_json::from_str(&activate_res.content[0].as_text().unwrap().text).unwrap();
    assert!(activate_report.profiles_changed);
    assert!(activate_report.active_profiles.contains(&McpProfile::Rfem));

    tokio::time::timeout(Duration::from_secs(5), list_changed_rx.recv())
        .await
        .expect("timed out waiting for first notifications/tools/list_changed")
        .expect("notification channel closed");
    assert_eq!(handler_probe.count(), 1);

    let tools_after_rfem = client.list_tools(None).await.unwrap().tools;
    assert_eq!(tools_after_rfem.len(), 20); // Core (5) + RFEM (15)
    assert!(tools_after_rfem
        .iter()
        .any(|t| t.name.as_ref() == "cemp_rfem_model_preview"));

    // 4. Inspect & enable schedule profile via cemp_capability_describe(operation_id=...)
    let describe_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_capability_describe".into(),
            arguments: Some(
                serde_json::json!({
                    "operation_id": "schedule.primavera.export_xer",
                    "include_schema": true,
                    "enable_profile": true
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        })
        .await
        .unwrap();
    let describe_report: CapabilityDescribeReport =
        serde_json::from_str(&describe_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(
        describe_report.tool.tool_name,
        "cemp_schedule_primavera_export"
    );
    assert!(describe_report.active);
    assert!(describe_report.profile_enabled_now);
    assert_eq!(
        describe_report
            .focused_operation
            .as_ref()
            .map(|o| o.operation_id.as_str()),
        Some("schedule.primavera.export_xer")
    );
    let described_schema = describe_report
        .input_schema
        .expect("include_schema=true must return live schema");
    assert_eq!(
        described_schema.get("additionalProperties"),
        Some(&Value::Bool(false))
    );

    tokio::time::timeout(Duration::from_secs(5), list_changed_rx.recv())
        .await
        .expect("timed out waiting for second notifications/tools/list_changed")
        .expect("notification channel closed");
    assert_eq!(handler_probe.count(), 2);

    let tools_after_schedule = client.list_tools(None).await.unwrap().tools;
    assert_eq!(tools_after_schedule.len(), 39); // Core (5) + RFEM (15) + Schedule (19)
    assert!(tools_after_schedule
        .iter()
        .any(|t| t.name.as_ref() == "cemp_schedule_primavera_export"));

    let _ = client.cancel().await;
    let _ = server_handle.await;
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn real_subprocess_stdio_profiles_cli_env_and_list_changed_e2e() {
    let bin = env!("CARGO_BIN_EXE_cemp-mcp");

    // A) Startup via --profiles minimal exposes 5 tools and dynamically emits notifications/tools/list_changed
    let ws_a = new_temp_workspace("cemp_h7_stdio_profiles");
    let mut child = Command::new(bin)
        .args([
            "--workspace",
            &ws_a.to_string_lossy(),
            "--profiles",
            "minimal",
        ])
        .env_remove(ENV_MCP_PROFILES)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp with --profiles minimal");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (line_tx, line_rx) = mpsc::channel::<Value>();
    let reader_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line_res in reader.lines() {
            let Ok(line) = line_res else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if line_tx.send(val).is_err() {
                    break;
                }
            }
        }
    });

    // 1. initialize + initialized notification
    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{},\"clientInfo\":{\"name\":\"h7-e2e\",\"version\":\"1.0\"}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();
    let init_resp = line_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive initialize response");
    assert_eq!(init_resp["id"], 1);
    assert_eq!(
        init_resp["result"]["capabilities"]["tools"]["listChanged"],
        true
    );

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    // 2. Initial tools/list -> 5 tools (core + always-loaded)
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n")
        .unwrap();
    stdin.flush().unwrap();
    let list_initial = line_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive initial tools/list");
    assert_eq!(list_initial["id"], 2);
    assert_eq!(list_initial["result"]["tools"].as_array().unwrap().len(), 5);

    // 3. Call cemp_capabilities_search enabling schedule profile -> expect call response AND notifications/tools/list_changed
    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"cemp_capabilities_search\",\"arguments\":{\"enable_profiles\":[\"schedule\"]}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();

    let mut call_resp = None;
    let mut saw_list_changed = false;
    for _ in 0..8 {
        let msg = line_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("receive response or notifications/tools/list_changed");
        if msg.get("id") == Some(&Value::from(3)) {
            call_resp = Some(msg);
        } else if msg.get("method").and_then(Value::as_str)
            == Some("notifications/tools/list_changed")
        {
            saw_list_changed = true;
        }
        if call_resp.is_some() && saw_list_changed {
            break;
        }
    }
    let call_resp = call_resp.expect("tools/call id=3 response must arrive");
    assert!(
        saw_list_changed,
        "server must emit notifications/tools/list_changed on profile activation"
    );
    let text = call_resp["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let report: CapabilitiesSearchReport = serde_json::from_str(text).unwrap();
    assert!(report.profiles_changed);
    assert!(report.active_profiles.contains(&McpProfile::Schedule));

    // 4. Subsequent tools/list -> 5 + 8 = 13 tools
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/list\",\"params\":{}}\n")
        .unwrap();
    stdin.flush().unwrap();
    let list_updated = line_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("receive updated tools/list");
    assert_eq!(list_updated["id"], 4);
    let updated_tools = list_updated["result"]["tools"].as_array().unwrap();
    assert_eq!(updated_tools.len(), 24);
    assert!(updated_tools
        .iter()
        .any(|t| t["name"] == "cemp_schedule_primavera_export"));

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "cemp-mcp should exit cleanly on stdin EOF"
    );
    let _ = reader_handle.join();
    let _ = fs::remove_dir_all(&ws_a);

    // B) Startup via CEMP_MCP_PROFILES=excel -> 3 always-loaded + 8 excel = 11 tools
    let ws_b = new_temp_workspace("cemp_h7_env_excel");
    let mut child_b = Command::new(bin)
        .args(["--workspace", &ws_b.to_string_lossy()])
        .env(ENV_MCP_PROFILES, "excel")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp with CEMP_MCP_PROFILES=excel");

    let mut stdin_b = child_b.stdin.take().unwrap();
    let mut reader_b = BufReader::new(child_b.stdout.take().unwrap());
    stdin_b
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{},\"clientInfo\":{\"name\":\"h7-env\",\"version\":\"1.0\"}}}\n\
              {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
              {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n",
        )
        .unwrap();
    stdin_b.flush().unwrap();

    let mut init_line = String::new();
    reader_b.read_line(&mut init_line).unwrap();
    let mut list_line = String::new();
    reader_b.read_line(&mut list_line).unwrap();
    let list_b: Value = serde_json::from_str(&list_line).unwrap();
    let tools_b = list_b["result"]["tools"].as_array().unwrap();
    assert_eq!(tools_b.len(), 13);
    assert!(tools_b
        .iter()
        .any(|t| t["name"] == "cemp_excel_patch_preview"));
    assert!(!tools_b.iter().any(|t| t["name"] == "cemp_project_init"));
    drop(stdin_b);
    assert!(child_b.wait().unwrap().success());
    let _ = fs::remove_dir_all(&ws_b);

    // C) Invalid --profiles exits non-zero (fail closed)
    let ws_c = new_temp_workspace("cemp_h7_invalid_profile");
    let bad_output = Command::new(bin)
        .args([
            "--workspace",
            &ws_c.to_string_lossy(),
            "--profiles",
            "nonexistent_profile",
        ])
        .output()
        .expect("run cemp-mcp with invalid profile");
    assert!(
        !bad_output.status.success(),
        "invalid --profiles must fail closed with non-zero exit"
    );
    let _ = fs::remove_dir_all(&ws_c);
}

#[test]
fn cad_x8_natural_language_discovery_corpus_and_operation_count_verification() {
    use cemp_adapter_api::{McpProfile, ProfileTokenBudgetMetrics};
    use cemp_mcp::catalog::{handle_capabilities_search, CapabilitiesSearchParams};

    let ws = new_temp_workspace("cemp_cadx8_corpus");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());
    let router_tools = server.tool_router.list_all();
    catalog::verify_catalog_against_router(server.catalog(), &router_tools)
        .expect("CAD-X7/CAD-X8 catalog must match ToolRouter 1:1");
    assert_eq!(server.catalog().len(), 114);

    // Count unique logical AutoCAD operations across all cemp_autocad_* tools
    let mut unique_autocad_ops = std::collections::BTreeSet::new();
    for meta in server.catalog() {
        if meta.tool_name.starts_with("cemp_autocad_") {
            for op in &meta.operations {
                unique_autocad_ops.insert(op.operation_id.clone());
            }
        }
    }
    assert!(
        unique_autocad_ops.len() >= 124,
        "CAD-X8 expects >= 124 logical AutoCAD operations across preview/apply/query tools, got {}",
        unique_autocad_ops.len()
    );

    // Benchmark 10 natural-language engineering queries -> expected (tool_name, op_id)
    let benchmark: [(&str, &str, &str); 10] = [
        (
            "rename a layer",
            "cemp_autocad_layer_style_preview",
            "autocad.layer_style.preview.layer_rename",
        ),
        (
            "merge two layers",
            "cemp_autocad_layer_style_preview",
            "autocad.layer_style.preview.layer_merge",
        ),
        (
            "find duplicate lines",
            "cemp_autocad_edit_preview",
            "autocad.edit.preview.overkill_and_snap_endpoints",
        ),
        (
            "trim geometry",
            "cemp_autocad_edit_preview",
            "autocad.edit.preview.trim_curves",
        ),
        (
            "create a revision cloud",
            "cemp_autocad_edit_preview",
            "autocad.edit.preview.create_revision_cloud",
        ),
        (
            "dimension all columns",
            "cemp_autocad_edit_preview",
            "autocad.edit.preview.create_dimension_chain_or_baseline",
        ),
        (
            "measure closed polyline area",
            "cemp_autocad_measure_and_analyze",
            "autocad.drawing.measure_and_analyze.measure_area_and_perimeter",
        ),
        (
            "compare two drawing revisions",
            "cemp_autocad_qa_and_compare",
            "autocad.drawing.qa_and_compare.drawing_diff_revisions",
        ),
        (
            "generate a column grid",
            "cemp_autocad_civil2d_preview",
            "autocad.civil2d.preview.structural_grid_generate",
        ),
        (
            "export all layouts to PDF",
            "cemp_autocad_layout_viewport_apply",
            "autocad.layout_viewport.apply.batch_plot_multi_layout_pdf",
        ),
    ];

    for (query, expected_tool, expected_op) in benchmark {
        let report = handle_capabilities_search(
            &server,
            &CapabilitiesSearchParams {
                query: Some(query.into()),
                include_operations: true,
                limit: Some(10),
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("search failed for '{query}': {e}"));
        let top = report
            .tools
            .first()
            .unwrap_or_else(|| panic!("no matches for benchmark query '{query}'"));
        assert_eq!(
            top.tool_name,
            expected_tool,
            "query '{query}' ranked '{}' instead of '{expected_tool}' (top ops={:?})",
            top.tool_name,
            top.matched_operations
                .iter()
                .map(|o| o.operation_id.as_str())
                .collect::<Vec<_>>()
        );
        let top_op = top
            .matched_operations
            .first()
            .unwrap_or_else(|| panic!("tool '{expected_tool}' returned no ops for '{query}'"));
        assert_eq!(
            top_op.operation_id, expected_op,
            "query '{query}' ranked top op '{}' instead of '{expected_op}'",
            top_op.operation_id
        );
    }

    // Minimal startup token budget stays < 1,500 tokens even at 78 tools
    let min_server = CempServer::with_profiles(
        ws.clone(),
        McpProfile::parse_profile_list("minimal").unwrap(),
    );
    let active_bytes = serde_json::to_vec(&min_server.list_active_tools())
        .unwrap()
        .len();
    let full_bytes = serde_json::to_vec(&router_tools).unwrap().len();
    let budget = ProfileTokenBudgetMetrics::from_byte_sizes(
        min_server.list_active_tools().len(),
        server.catalog().len(),
        server.catalog().iter().map(|t| t.operations.len()).sum(),
        active_bytes,
        full_bytes,
    );
    assert!(
        budget.estimated_active_schema_tokens < 1500,
        "minimal startup schema budget {} exceeded 1,500 tokens",
        budget.estimated_active_schema_tokens
    );
    assert!(budget.schema_token_reduction_percent >= 85);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn pr09_operation_availability_execution_modes_and_profile_guidance() {
    let ws = new_temp_workspace("cemp_pr09_availability");
    let server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Core]));

    // 1. From core profile, searching for Excel reports DisabledProfile + clear activation next_step
    let excel_search = catalog::handle_capabilities_search(
        &server,
        &catalog::CapabilitiesSearchParams {
            query: Some("excel patch".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let excel_item = excel_search
        .tools
        .iter()
        .find(|t| t.tool_name == "cemp_excel_patch_apply")
        .expect("excel patch apply in search results");
    let av = excel_item
        .availability
        .as_ref()
        .expect("availability populated");
    assert_eq!(
        av.status,
        catalog::OperationAvailabilityStatus::DisabledProfile
    );
    assert_eq!(
        av.execution_mode,
        catalog::ExecutionMode::HybridFileOrNative
    );
    assert!(av.next_step.contains("enable_profiles"));
    assert!(av
        .missing_prerequisites
        .contains(&"profile:excel".to_string()));

    // 2. Describe cemp_sap2000_mesh_and_loads with enable_profile=true -> PlanOnly mode
    let mesh_desc = catalog::handle_capability_describe(
        &server,
        &catalog::CapabilityDescribeParams {
            tool_name: Some("cemp_sap2000_mesh_and_loads".to_string()),
            enable_profile: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(mesh_desc.active);
    let mesh_av = mesh_desc.availability.as_ref().unwrap();
    assert_eq!(mesh_av.execution_mode, catalog::ExecutionMode::PlanOnly);

    // 3. Turkish query "is programi" finds schedule tools and FileEngine export reports Ready
    let sched_search = catalog::handle_capabilities_search(
        &server,
        &catalog::CapabilitiesSearchParams {
            query: Some("is programi".to_string()),
            activate_matched_profiles: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!sched_search.tools.is_empty());

    let export_desc = catalog::handle_capability_describe(
        &server,
        &catalog::CapabilityDescribeParams {
            tool_name: Some("cemp_schedule_primavera_export".to_string()),
            enable_profile: true,
            ..Default::default()
        },
    )
    .unwrap();
    let export_av = export_desc.availability.as_ref().unwrap();
    assert_eq!(export_av.execution_mode, catalog::ExecutionMode::FileEngine);
    assert_eq!(
        export_av.status,
        catalog::OperationAvailabilityStatus::Ready
    );

    let _ = fs::remove_dir_all(&ws);
}
