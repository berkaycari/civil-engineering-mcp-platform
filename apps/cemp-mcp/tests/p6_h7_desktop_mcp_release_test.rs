//! P6-H7 Desktop capability status, Turkish & English MCP discoverability,
//! Streamable HTTP + stdio transport parity, paging, artifact-ref offloading,
//! safe-boundary cancellation, and release gate tests.

use cemp_adapter_api::McpProfile;
use cemp_mcp::{
    catalog::{self, CapabilitiesSearchParams},
    desktop_introspection::{
        build_integrations_report, build_primavera_desktop_status_summary,
        classify_primavera_desktop_capability,
    },
    http_transport::{generate_http_token, BoundHttpServer, HttpTransportConfig},
    workflows::p6_h7_release::{
        check_stage_boundary, evaluate_p6_release_readiness_gates, paginate_schedule_items,
        verify_hash_verified_artifact_ref, write_hash_verified_artifact_ref, P6ReleaseError,
        P6WorkflowStage, StageCancellationGuard, DEFAULT_SCHEDULE_PAGE_MAX_LIMIT,
    },
    CempServer,
};
use cemp_primavera::default_primavera_capability_matrix;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tokio::sync::watch;

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_p6_h7_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp ws");
    dir
}

fn parse_sse_first_json(body: &str) -> Value {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let payload = data.trim();
            if !payload.is_empty() {
                return serde_json::from_str(payload).expect("valid SSE JSON");
            }
        }
    }
    serde_json::from_str(body).expect("valid JSON body")
}

#[tokio::test]
async fn p6_h7_desktop_status_and_bilingual_schedule_discoverability() {
    let ws = temp_ws("desktop_bilingual");
    let matrix = default_primavera_capability_matrix();

    let summary = build_primavera_desktop_status_summary(true, Some("25.12.0.54843"), &matrix);
    assert!(summary.p6_professional_installed);
    assert_eq!(
        summary.p6_professional_build.as_deref(),
        Some("25.12.0.54843")
    );
    assert!(summary
        .local_file_exchange_lane
        .contains("Local File Exchange"));
    assert!(summary
        .connected_adapter_lane
        .contains("disabled by default"));
    assert!(summary.last_trusted_xsd_status.contains("Unverified"));
    assert!(summary.live_host_verification_status.contains("Unverified"));
    assert_eq!(summary.operator_workflow_steps.len(), 5);

    let (cap_status, cap_notes) = classify_primavera_desktop_capability(true, &matrix);
    assert_eq!(cap_status, "PARTIAL");
    assert!(cap_notes
        .iter()
        .any(|n| n.contains("Local File Exchange (XER / PMXML)")));
    assert!(cap_notes.iter().any(|n| n.contains("EPPM REST Adapter")));

    let inv = build_integrations_report(&ws).await;
    let p6_item = inv
        .integrations
        .iter()
        .find(|i| i.id == "primavera")
        .expect("primavera item in integrations report");
    assert_eq!(p6_item.capability_status, "PARTIAL");

    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    for query in [
        "xer audit",
        "duplicate activity",
        "baseline variance",
        "schedule health",
        "reporting",
        "xer denetim",
        "mukerrer aktivite",
        "temel sapma",
        "program sagligi",
        "raporlama",
    ] {
        let params = CapabilitiesSearchParams {
            query: Some(query.to_string()),
            profile: Some("schedule".to_string()),
            ..CapabilitiesSearchParams::default()
        };
        let report = catalog::handle_capabilities_search(&server, &params)
            .unwrap_or_else(|e| panic!("search '{query}' failed: {e}"));
        assert!(
            report.matched_tool_count > 0,
            "Expected schedule profile tools to match query '{query}'"
        );
    }

    let _ = fs::remove_dir_all(ws);
}

#[tokio::test]
async fn p6_h7_streamable_http_schedule_tool_paging_offload_cancel_and_release_gates() {
    let ws = temp_ws("http_and_gates");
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
    .expect("bind loopback streamable http");

    let endpoint = bound.readiness.endpoint.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    let client = reqwest::Client::new();
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "p6-h7-test", "version": "1.0" }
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
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let notif = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert!(notif.status().is_success());

    let sample_xer = concat!(
        "ERMHDR\t23.12\t2026-06-01\tProject\tcemp\tTestDB\tUSD\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_id\tcurr_short_name\n",
        "%R\t1\tUSD\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tlast_recalc_date\tplan_start_date\n",
        "%R\t10\tH7DEMO\t2026-06-01 08:00\t2026-06-01 08:00\n",
        "%E\n"
    );
    let call_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "cemp_schedule_xer_audit",
                "arguments": {
                    "xer_text": sample_xer,
                    "inventory_only": true
                }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(call_resp.status(), reqwest::StatusCode::OK);
    let call_json = parse_sse_first_json(&call_resp.text().await.unwrap());
    assert!(
        call_json.get("error").is_none(),
        "Expected clean cemp_schedule_xer_audit result over HTTP: {call_json:?}"
    );

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;

    // Paging test
    let items: Vec<usize> = (0..55).collect();
    let page1 = paginate_schedule_items(&items, 0, 25, DEFAULT_SCHEDULE_PAGE_MAX_LIMIT).unwrap();
    assert_eq!(page1.total_count, 55);
    assert_eq!(page1.returned_count, 25);
    assert!(page1.has_more);
    assert_eq!(page1.next_offset, Some(25));
    let page_err = paginate_schedule_items(&items, 0, 500, DEFAULT_SCHEDULE_PAGE_MAX_LIMIT)
        .expect_err("limit above max_limit must fail");
    assert!(matches!(
        page_err,
        P6ReleaseError::InvalidPaginationLimit { .. }
    ));

    // Hash-verified artifact reference offloading
    let art_ref =
        write_hash_verified_artifact_ref(&ws, "offload/large_cpm.json", b"{\"ok\":true}", "json")
            .unwrap();
    assert!(verify_hash_verified_artifact_ref(&ws, &art_ref).unwrap());

    // Safe-boundary cancellation
    let guard = StageCancellationGuard::new();
    check_stage_boundary(&guard, P6WorkflowStage::Ingest, &[]).unwrap();
    guard.cancel();
    let cancel_err = check_stage_boundary(
        &guard,
        P6WorkflowStage::Export,
        &[P6WorkflowStage::Ingest, P6WorkflowStage::Audit],
    )
    .expect_err("cancelled guard must fail cleanly at safe boundary");
    assert!(matches!(
        cancel_err,
        P6ReleaseError::CancelledAtBoundary {
            stage: P6WorkflowStage::Export,
            recoverable: true,
            ..
        }
    ));

    // Release gates report offline truthfulness cleanly
    let matrix = default_primavera_capability_matrix();
    let gates = evaluate_p6_release_readiness_gates(
        &matrix,
        true,
        true,
        true,
        true,
        true,
        &["host_p6_25_12_live_roundtrip".to_string()],
    );
    assert!(gates.release_candidate_ready_for_file_exchange);
    assert!(
        !gates.release_candidate_ready_for_live_host_claims,
        "Live host claims must stay blocked when XSD/host fixtures are skipped/unverified"
    );

    let _ = fs::remove_dir_all(ws);
}
