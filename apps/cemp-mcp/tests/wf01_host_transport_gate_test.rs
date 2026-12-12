use cemp_adapter_api::McpProfile;
use cemp_mcp::{
    desktop_introspection::build_wf01_host_probe_report,
    http_transport::{generate_http_token, BoundHttpServer, HttpTransportConfig},
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tokio::sync::watch;

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf01_{tag}_{}", uuid::Uuid::new_v4()));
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

async fn read_chunked_body(response: reqwest::Response) -> String {
    assert_eq!(response.headers()["transfer-encoding"], "chunked");
    assert!(!response.headers().contains_key("content-length"));
    response.text().await.expect("decode HTTP/1.1 chunks")
}

#[tokio::test]
async fn wf01_streamable_http_framing_large_catalog_profile_switch_and_reconnect() {
    let ws = temp_workspace("http_gate");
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
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    let client = reqwest::Client::builder()
        .http1_only()
        .no_proxy()
        .build()
        .unwrap();

    // Session 1: initialize + full 109-tool catalog + profile change + large SAP2000 matrix call
    let init_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "wf01-gate", "version": "0.3.0" }
            }
        }))
        .send()
        .await
        .expect("initialize POST");
    assert_eq!(init_resp.status(), reqwest::StatusCode::OK);
    let session_1 = init_resp
        .headers()
        .get("mcp-session-id")
        .expect("Mcp-Session-Id")
        .to_str()
        .unwrap()
        .to_string();
    let init_json = parse_sse_first_json(&read_chunked_body(init_resp).await);
    assert_eq!(init_json["result"]["protocolVersion"], "2025-03-26");

    let notification = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert_eq!(notification.status(), reqwest::StatusCode::ACCEPTED);
    assert!(read_chunked_body(notification).await.is_empty());

    // Large full-catalog tools/list call (109 tools, tens of KB)
    let list_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .send()
        .await
        .expect("tools/list POST");
    assert_eq!(list_resp.status(), reqwest::StatusCode::OK);
    let list_json = parse_sse_first_json(&read_chunked_body(list_resp).await);
    assert_eq!(list_json["result"]["tools"].as_array().unwrap().len(), 117);

    // Large payload tool call: cemp_sap2000_capability_matrix
    let sap_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "cemp_sap2000_capability_matrix",
                "arguments": { "query": "kesit tablosu" }
            }
        }))
        .send()
        .await
        .expect("cemp_sap2000_capability_matrix POST");
    assert_eq!(sap_resp.status(), reqwest::StatusCode::OK);
    let sap_json = parse_sse_first_json(&read_chunked_body(sap_resp).await);
    assert_eq!(sap_json["result"]["isError"], Value::Bool(false));

    // Profile switch via cemp_capabilities_search
    let prof_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "cemp_capabilities_search",
                "arguments": { "set_profiles": ["minimal"] }
            }
        }))
        .send()
        .await
        .expect("profile switch POST");
    assert_eq!(prof_resp.status(), reqwest::StatusCode::OK);
    assert!(!read_chunked_body(prof_resp).await.is_empty());

    let min_list_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list"}))
        .send()
        .await
        .unwrap();
    let min_list_json = parse_sse_first_json(&min_list_resp.text().await.unwrap());
    assert!(min_list_json["result"]["tools"].as_array().unwrap().len() < 117);

    // Close session 1 and verify clean reconnect with session 2
    let del_resp = client
        .delete(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_1)
        .send()
        .await
        .unwrap();
    assert_eq!(del_resp.status(), reqwest::StatusCode::ACCEPTED);
    assert!(read_chunked_body(del_resp).await.is_empty());

    let init2 = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "wf01-reconnect", "version": "0.3.0" }
            }
        }))
        .send()
        .await
        .expect("reconnect initialize");
    assert_eq!(init2.status(), reqwest::StatusCode::OK);
    let session_2 = init2
        .headers()
        .get("mcp-session-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_ne!(session_1, session_2);

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = fs::remove_dir_all(ws);
}

#[tokio::test]
async fn wf01_host_probe_reports_honest_host_availability_and_worker_hashes() {
    let ws = temp_workspace("host_probe");
    let sys = cemp_mcp::tools::detect_system_info(&cemp_mcp::tools::SystemEnvironment, &ws);
    let probe = build_wf01_host_probe_report(&ws).await;
    assert_eq!(probe.schema_version, "cemp.wf01.host_probe.v1");
    assert!(!probe.process_username.is_empty());

    assert_eq!(probe.autocad_host_installed, sys.autocad_installed);
    assert_eq!(probe.sap2000_host_installed, sys.sap2000_installed);
    if sys.autocad_installed {
        assert_eq!(probe.autocad_gate_status, "ready_for_live_gate");
        if let Some(ref p) = probe.autocad_detected_path {
            assert!(std::path::Path::new(p).exists());
        }
    } else {
        assert_eq!(probe.autocad_gate_status, "host_blocked");
    }
    if sys.sap2000_installed {
        assert_eq!(probe.sap2000_gate_status, "ready_for_live_gate");
        if let Some(ref p) = probe.sap2000_detected_path {
            assert!(std::path::Path::new(p).exists());
        }
    } else {
        assert_eq!(probe.sap2000_gate_status, "host_blocked");
    }

    let _ = fs::remove_dir_all(ws);
}
