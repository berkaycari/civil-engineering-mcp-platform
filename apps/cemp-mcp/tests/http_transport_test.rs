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
