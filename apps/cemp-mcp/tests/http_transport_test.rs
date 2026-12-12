use cemp_adapter_api::McpProfile;
use cemp_mcp::{
    desktop_introspection::{build_catalog_snapshot, build_integrations_report},
    http_transport::{
        generate_http_token, is_allowed_origin, is_valid_loopback_host, BoundHttpServer,
        HttpTransportConfig,
    },
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tokio::sync::watch;

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_http_test_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

fn parse_sse_first_json(body: &str) -> Value {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let payload = data.trim();
            if !payload.is_empty() {
                return serde_json::from_str(payload).expect("valid SSE JSON payload");
            }
        }
    }
    serde_json::from_str(body).expect("valid JSON body")
}

#[tokio::test]
async fn streamable_http_rejects_non_loopback_bind_and_weak_tokens() {
    let ws = temp_workspace("reject_non_loopback");
    let err = BoundHttpServer::bind(HttpTransportConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        workspace: ws.clone(),
        initial_profiles: McpProfile::all_set(),
        auth_token: generate_http_token(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .err()
    .expect("0.0.0.0 must be rejected");
    assert!(err.contains("non-loopback"));

    let err_tok = BoundHttpServer::bind(HttpTransportConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        workspace: ws.clone(),
        initial_profiles: McpProfile::all_set(),
        auth_token: "short".to_string(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .err()
    .expect("weak token must be rejected");
    assert!(err_tok.contains("16 characters"));

    let _ = fs::remove_dir_all(ws);
}

#[test]
fn host_and_origin_validators_block_rebinding_and_foreign_origins() {
    assert!(is_valid_loopback_host("127.0.0.1:45123", 45123));
    assert!(is_valid_loopback_host("localhost:45123", 45123));
    assert!(is_valid_loopback_host("[::1]:45123", 45123));
    assert!(!is_valid_loopback_host("evil.example:45123", 45123));
    assert!(!is_valid_loopback_host("127.0.0.1:9999", 45123));

    assert!(is_allowed_origin("http://127.0.0.1:1420"));
    assert!(is_allowed_origin("http://localhost:5173"));
    assert!(is_allowed_origin("tauri://localhost"));
    assert!(is_allowed_origin("http://tauri.localhost"));
    assert!(!is_allowed_origin("https://evil.example"));
    assert!(!is_allowed_origin("http://localhost.evil.example"));
    assert!(!is_allowed_origin("http://127.0.0.1@evil.example"));
}

#[tokio::test]
async fn streamable_http_security_handshake_tools_list_and_call() {
    let ws = temp_workspace("e2e");
    let token = generate_http_token();
    let bound = BoundHttpServer::bind(HttpTransportConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        workspace: ws.clone(),
        initial_profiles: McpProfile::all_set(),
        auth_token: token.clone(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .expect("bind streamable http server");

    let endpoint = bound.readiness.endpoint.clone();
    let health_url = bound.readiness.health_url.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    let client = reqwest::Client::new();

    // 1. Unauthenticated requests must be rejected
    let unauth_health = client.get(&health_url).send().await.unwrap();
    assert_eq!(unauth_health.status(), reqwest::StatusCode::UNAUTHORIZED);

    let unauth_mcp = client
        .post(&endpoint)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(unauth_mcp.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 2. Wrong bearer token rejected
    let bad_tok = client
        .get(&health_url)
        .bearer_auth("wrong-token-0000000000000000")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_tok.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 3. Disallowed Origin rejected
    let bad_origin = client
        .get(&health_url)
        .bearer_auth(&token)
        .header("Origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), reqwest::StatusCode::FORBIDDEN);

    // 4. DNS rebinding Host rejected
    let bad_host = client
        .get(&health_url)
        .bearer_auth(&token)
        .header("Host", "evil.example:8080")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_host.status(), reqwest::StatusCode::FORBIDDEN);

    // 5. Authorized /health succeeds
    let health_resp = client
        .get(&health_url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(health_resp.status(), reqwest::StatusCode::OK);
    let health_json: Value = health_resp.json().await.unwrap();
    assert_eq!(health_json["status"], "ok");
    assert_eq!(health_json["transport"], "streamable_http");
    assert_eq!(health_json["total_tool_calls"], 0);
    assert_eq!(health_json["tool_call_counts"], json!([]));
    let expected_total_tools = health_json["total_tool_count"].as_u64().unwrap() as usize;
    assert!(expected_total_tools > 0);

    // 6. MCP initialize over Streamable HTTP
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "cemp-desktop-test", "version": "0.1.0" }
        }
    });
    let init_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&init_req)
        .send()
        .await
        .unwrap();
    assert_eq!(init_resp.status(), reqwest::StatusCode::OK);
    assert_eq!(init_resp.headers()["transfer-encoding"], "chunked");
    assert!(!init_resp.headers().contains_key("content-length"));
    let session_id = init_resp
        .headers()
        .get("mcp-session-id")
        .expect("Mcp-Session-Id header")
        .to_str()
        .unwrap()
        .to_string();
    let init_body = init_resp.text().await.unwrap();
    let init_json = parse_sse_first_json(&init_body);
    assert_eq!(init_json["result"]["serverInfo"]["name"], "cemp-mcp");

    // 7. Send notifications/initialized
    let notif_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert!(notif_resp.status().is_success());

    // 8. tools/list matches canonical catalog count
    let list_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .send()
        .await
        .unwrap();
    assert_eq!(list_resp.status(), reqwest::StatusCode::OK);
    let list_json = parse_sse_first_json(&list_resp.text().await.unwrap());
    let live_tools = list_json["result"]["tools"].as_array().unwrap();
    assert_eq!(live_tools.len(), expected_total_tools);

    let offline_catalog = build_catalog_snapshot(&ws, &McpProfile::all_set());
    assert_eq!(offline_catalog.total_tools, live_tools.len());

    // 9. Safe tools/call cemp_system_info
    let call_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "cemp_system_info", "arguments": {} }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(call_resp.status(), reqwest::StatusCode::OK);
    let call_json = parse_sse_first_json(&call_resp.text().await.unwrap());
    assert_eq!(call_json["id"], 3);
    assert!(call_json["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("cemp_version"));

    // 10. Health reports active session = 1, then DELETE closes session
    let health_mid: Value = client
        .get(&health_url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health_mid["active_sessions"], 1);
    assert_eq!(health_mid["pid"], health_json["pid"]);
    assert_eq!(health_mid["total_tool_calls"], 1);
    assert_eq!(
        health_mid["tool_call_counts"],
        json!([{ "tool_name": "cemp_system_info", "count": 1 }])
    );
    let attrs_mid = health_mid["session_attributions"]
        .as_array()
        .expect("session_attributions array");
    assert_eq!(attrs_mid.len(), 1);
    assert_eq!(attrs_mid[0]["client_name"], "cemp-desktop-test");

    let del_resp = client
        .delete(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .send()
        .await
        .unwrap();
    assert!(del_resp.status().is_success());

    let health_after: Value = client
        .get(&health_url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health_after["active_sessions"], 0);
    assert!(health_after["session_attributions"]
        .as_array()
        .unwrap()
        .is_empty());

    // 11. Integrations report returns structured entries
    let integrations = build_integrations_report(&ws).await;
    assert!(integrations.total_integrations >= 8);
    assert!(integrations.integrations.iter().any(|i| i.id == "autocad"));
    assert!(integrations.integrations.iter().any(|i| i.id == "rfem"));
    assert!(integrations.integrations.iter().any(|i| i.id == "sap2000"));

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = fs::remove_dir_all(ws);
}

#[tokio::test]
async fn streamable_http_two_clients_session_local_profiles_and_structured_outputs() {
    let ws = temp_workspace("two_clients");
    let token = generate_http_token();
    let bound = BoundHttpServer::bind(HttpTransportConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        workspace: ws.clone(),
        initial_profiles: std::collections::BTreeSet::from([McpProfile::Core]),
        auth_token: token.clone(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .expect("bind http");

    let endpoint = bound.readiness.endpoint.clone();
    let health_url = bound.readiness.health_url.clone();
    let shared_sap_slot = bound.shared_server.sap2000_runtime.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    async fn open_session(
        client: &reqwest::Client,
        endpoint: &str,
        token: &str,
        name: &str,
    ) -> String {
        let init_resp = client
            .post(endpoint)
            .bearer_auth(token)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": name, "version": "0.1.0" }
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(init_resp.status(), reqwest::StatusCode::OK);
        let sid = init_resp
            .headers()
            .get("mcp-session-id")
            .expect("session header")
            .to_str()
            .unwrap()
            .to_string();
        let _ = client
            .post(endpoint)
            .bearer_auth(token)
            .header("Mcp-Session-Id", &sid)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .send()
            .await
            .unwrap();
        sid
    }

    let client_a = reqwest::Client::new();
    let client_b = reqwest::Client::new();
    let sid_a = open_session(&client_a, &endpoint, &token, "client-a").await;
    let sid_b = open_session(&client_b, &endpoint, &token, "client-b").await;

    // 1. Both start with focused Core profile and advertise outputSchema on critical tools
    let list_a0 = parse_sse_first_json(
        &client_a
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Mcp-Session-Id", &sid_a)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({"jsonrpc": "2.0", "id": 10, "method": "tools/list"}))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    );
    let tools_a0 = list_a0["result"]["tools"].as_array().unwrap();
    let project_init_tool = tools_a0
        .iter()
        .find(|t| t["name"] == "cemp_project_init")
        .expect("cemp_project_init active in Core");
    assert!(
        project_init_tool.get("outputSchema").is_some(),
        "critical workflow tool must expose outputSchema in tools/list"
    );

    // 2. Client A enables Sap2000 profile on ITS OWN session
    let enable_resp = client_a
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &sid_a)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "cemp_capabilities_search",
                "arguments": { "enable_profiles": ["sap2000"] }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(enable_resp.status(), reqwest::StatusCode::OK);

    // 3. Client A now sees cemp_sap2000_health + cemp_sap2000_reset with outputSchema; Client B still sees only Core!
    let list_a1 = parse_sse_first_json(
        &client_a
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Mcp-Session-Id", &sid_a)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({"jsonrpc": "2.0", "id": 12, "method": "tools/list"}))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    );
    let names_a1: Vec<&str> = list_a1["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names_a1.contains(&"cemp_sap2000_health"));
    assert!(names_a1.contains(&"cemp_sap2000_reset"));

    let list_b1 = parse_sse_first_json(
        &client_b
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Mcp-Session-Id", &sid_b)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({"jsonrpc": "2.0", "id": 13, "method": "tools/list"}))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    );
    let names_b1: Vec<&str> = list_b1["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(
        !names_b1.contains(&"cemp_sap2000_health"),
        "Client B must NOT receive Client A's session-local SAP2000 profile activation"
    );

    // 4. Critical workflow call returns BOTH text content AND validated structuredContent
    let call_init = parse_sse_first_json(
        &client_a
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Mcp-Session-Id", &sid_a)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "cemp_project_init",
                    "arguments": { "project_name": "HTTP-TWO-CLIENT", "unit_preset": "SI_M_KN" }
                }
            }))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    );
    assert!(call_init["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("HTTP-TWO-CLIENT"));
    assert_eq!(call_init["result"]["structuredContent"]["status"], "ok");
    assert_eq!(
        call_init["result"]["structuredContent"]["tool_name"],
        "cemp_project_init"
    );

    // 5. Exercise worker supervision on Windows and the unavailable worker response elsewhere.
    let call_sap = parse_sse_first_json(
        &client_a
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Mcp-Session-Id", &sid_a)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 15,
                "method": "tools/call",
                "params": {
                    "name": "cemp_sap2000_health",
                    "arguments": { "allow_mock_host": true }
                }
            }))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    );
    let sap_result = &call_sap["result"];
    let has_sap_runtime = shared_sap_slot.inspect(|runtime| runtime.is_some()).await;
    if cfg!(all(windows, target_arch = "x86_64")) {
        assert_eq!(sap_result["isError"], false, "SAP2000 health: {sap_result}");
        assert!(
            has_sap_runtime,
            "shared SAP2000 worker slot must be populated"
        );
    } else {
        assert_eq!(sap_result["isError"], true, "SAP2000 health: {sap_result}");
        assert!(
            sap_result["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.contains("SAP2000 worker binary not found")),
            "expected an unavailable SAP2000 worker: {sap_result}"
        );
        assert!(
            !has_sap_runtime,
            "unavailable worker must leave the slot empty"
        );
    }

    // 6. Client B calls cemp_system_info twice -> /health aggregates session tool call counts
    for req_id in [16, 17] {
        let call_sys = parse_sse_first_json(
            &client_b
                .post(&endpoint)
                .bearer_auth(&token)
                .header("Mcp-Session-Id", &sid_b)
                .header("Accept", "application/json, text/event-stream")
                .header("Content-Type", "application/json")
                .json(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "method": "tools/call",
                    "params": {
                        "name": "cemp_system_info",
                        "arguments": {}
                    }
                }))
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
        );
        assert_eq!(call_sys["result"]["isError"], false);
    }

    let health_resp: serde_json::Value = client_a
        .get(&health_url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health_resp["total_tool_calls"], 5);
    let counts = health_resp["tool_call_counts"].as_array().unwrap();
    assert_eq!(counts[0]["tool_name"], "cemp_system_info");
    assert_eq!(counts[0]["count"], 2);
    assert!(counts
        .iter()
        .any(|c| c["tool_name"] == "cemp_project_init" && c["count"] == 1));
    assert!(counts
        .iter()
        .any(|c| c["tool_name"] == "cemp_sap2000_health" && c["count"] == 1));
    assert!(counts
        .iter()
        .any(|c| c["tool_name"] == "cemp_capabilities_search" && c["count"] == 1));

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = fs::remove_dir_all(ws);
}
