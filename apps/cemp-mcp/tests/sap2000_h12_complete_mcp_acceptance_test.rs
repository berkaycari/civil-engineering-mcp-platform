//! `SAP-H12` — Real Public MCP Acceptance across stdio and Streamable HTTP.
//!
//! Spawns a production-shaped `cemp-mcp` process, verifies profile promotion into
//! `Sap2000`, checks all 10 newly exposed SAP2000 hardening tools (`109` total catalog
//! tools), and executes Journeys A, B, and C end-to-end via JSON-RPC `tools/list`
//! and `tools/call`.

use cemp_adapter_api::McpProfile;
use cemp_mcp::http_transport::{generate_http_token, BoundHttpServer, HttpTransportConfig};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use tokio::sync::watch;

struct StdioRpc {
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    next_id: u64,
    saw_list_changed: bool,
}

impl StdioRpc {
    fn send(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        self.stdin
            .write_all(format!("{req}\n").as_bytes())
            .expect("write rpc");
        self.stdin.flush().expect("flush rpc");
        loop {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line).expect("read rpc");
            assert!(n > 0, "EOF while waiting for JSON-RPC id={id}");
            let msg: Value = serde_json::from_str(&line).expect("parse rpc response");
            if msg.get("method").and_then(Value::as_str) == Some("notifications/tools/list_changed")
            {
                self.saw_list_changed = true;
                continue;
            }
            if msg.get("id") == Some(&json!(id)) {
                return msg;
            }
        }
    }

    fn call_tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let resp = self.send("tools/call", json!({ "name": name, "arguments": args }));
        let is_err = resp["result"]["isError"].as_bool().unwrap_or(false);
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("missing text for {name}: {resp}"));
        let parsed: Value = serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }));
        (is_err, parsed)
    }
}

#[test]
fn sap_h12_stdio_profile_promotion_and_journeys_a_b_c() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let ws = tmp.path();

    // Start in minimal core profile, then promote into Sap2000 via cemp_capabilities_search
    let mut child = Command::new(env!("CARGO_BIN_EXE_cemp-mcp"))
        .arg("--workspace")
        .arg(ws)
        .env("CEMP_MCP_PROFILES", "core")
        .env(
            "CEMP_APPROVAL_KEY",
            "9191919191919191919191919191919191919191919191919191919191919191",
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut rpc = StdioRpc {
        stdin: child.stdin.take().unwrap(),
        reader: BufReader::new(child.stdout.take().unwrap()),
        next_id: 1,
        saw_list_changed: false,
    };

    let init = rpc.send(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "sap-h12-stdio", "version": "1.0" }
        }),
    );
    assert_eq!(
        init["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    rpc.stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    rpc.stdin.flush().unwrap();

    // Promote Sap2000 profile dynamically
    let (err_promo, promo) = rpc.call_tool(
        "cemp_capabilities_search",
        json!({ "enable_profiles": ["sap2000"] }),
    );
    assert!(!err_promo, "profile promotion failed: {promo}");
    assert_eq!(promo["total_catalog_tools"], 111);
    assert!(
        rpc.saw_list_changed,
        "profile promotion must emit notifications/tools/list_changed"
    );

    let list_resp = rpc.send("tools/list", json!({}));
    let listed_names: BTreeSet<String> = list_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    for expected in [
        "cemp_sap2000_health",
        "cemp_sap2000_capability_matrix",
        "cemp_sap2000_session_policy",
        "cemp_sap2000_revision_diff",
        "cemp_sap2000_table_query",
        "cemp_sap2000_edit_preview",
        "cemp_sap2000_edit_apply",
        "cemp_sap2000_mesh_and_loads",
        "cemp_sap2000_case_and_convergence",
        "cemp_sap2000_native_design",
        "cemp_sap2000_parametric_compare",
    ] {
        assert!(listed_names.contains(expected), "Missing tool {expected}");
    }

    // -------------------------------------------------------------------------
    // Journey A: New model (4 CSI examples, loads, 3-level mesh, convergence, visual SVG, design)
    // -------------------------------------------------------------------------
    let (err_cap, cap) = rpc.call_tool(
        "cemp_sap2000_capability_matrix",
        json!({ "query": "betonarme" }),
    );
    assert!(!err_cap, "capability matrix failed: {cap}");
    assert_eq!(cap["fixture_count"], 8);
    assert!(cap["packaging_gate"]["gate_passed"].as_bool().unwrap());

    let (err_mesh, mesh_res) = rpc.call_tool(
        "cemp_sap2000_mesh_and_loads",
        json!({
            "include_dask_6x6mm_fixture": true,
            "mesh_plan_request": {
                "plan_id": "h12-shell-plate",
                "source_revision_sha256": "a".repeat(64),
                "plate_length_x_m": 6.0,
                "plate_length_y_m": 4.0,
                "non_mesh_inputs_signature": "mat=C30|t=0.20|q=-5kPa",
                "observation_points": [["MID", [3.0, 2.0, 0.0]]],
                "coarse_size_m": 1.0
            }
        }),
    );
    assert!(!err_mesh, "mesh_and_loads failed: {mesh_res}");
    assert_eq!(
        mesh_res["mesh_refinement_plan"]["variants"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let sha = "a".repeat(64);
    let (err_conv, conv_res) = rpc.call_tool(
        "cemp_sap2000_case_and_convergence",
        json!({
            "cases": [
                {
                    "case_name": "DEAD",
                    "kind": "static_linear",
                    "prerequisites": [],
                    "target_build": "26.2.0.3006",
                    "oapi_version": "2.006"
                },
                {
                    "case_name": "MODAL",
                    "kind": "modal_eigen",
                    "prerequisites": ["DEAD"],
                    "target_build": "26.2.0.3006",
                    "oapi_version": "2.006"
                }
            ],
            "active_tier": "ultimate",
            "convergence_study": {
                "fixture_id": "csi-ex-04-shell-eigenvalue-plate",
                "levels": [
                    { "level": "coarse", "element_size_m": 1.0, "solve_completed": true, "quantities": { "midspan_uz_m": -0.0080, "corner_s11": 1.2e6 } },
                    { "level": "medium", "element_size_m": 0.5, "solve_completed": true, "quantities": { "midspan_uz_m": -0.00848, "corner_s11": 2.1e6 } },
                    { "level": "fine", "element_size_m": 0.25, "solve_completed": true, "quantities": { "midspan_uz_m": -0.00850, "corner_s11": 3.9e6 } }
                ],
                "criteria": [
                    { "quantity_name": "midspan_uz_m", "unit": "m", "abs_tol": 5e-5, "rel_tol": 0.005, "singular_or_mesh_sensitive": false, "min_mac_threshold": null },
                    { "quantity_name": "corner_s11", "unit": "Pa", "abs_tol": 1e4, "rel_tol": 0.02, "singular_or_mesh_sensitive": true, "min_mac_threshold": null }
                ]
            },
            "visual_review": {
                "output_dir_rel": "artifacts/sap_h12_plots",
                "spec": {
                    "plot_id": "plate_def_1",
                    "kind": "undeformed_deformed_overlay",
                    "case_or_combo": "DEAD",
                    "step_label": "SingleStep",
                    "axes_label": "Global X-Z",
                    "component_label": "U3",
                    "shell_face": "top",
                    "unit_label": "m",
                    "deformation_magnification": 50.0,
                    "modal_normalization": null,
                    "model_sha256": sha,
                    "samples": [
                        { "label": "J1", "x_m": 0.0, "y_m": 0.0, "z_m": 0.0, "dx_m": 0.0, "dy_m": 0.0, "dz_m": 0.0, "scalar_value": 0.0, "source_row_id": "r1", "interpolated": false },
                        { "label": "J2", "x_m": 3.0, "y_m": 0.0, "z_m": 0.0, "dx_m": 0.0, "dy_m": 0.0, "dz_m": -0.0085, "scalar_value": -0.0085, "source_row_id": "r2", "interpolated": false }
                    ]
                },
                "verified_rows": [
                    {
                        "row_id": "r1",
                        "key": { "object_or_element_id": "J1", "is_analysis_element": false, "location_label": "node", "output_case_or_combo": "DEAD", "step_type": "SingleStep", "step_number_or_time": null, "coordinate_frame": "Global", "native_unit": "kn_meter_c", "result_kind": "joint_displacement", "envelope_mode": "sign_preserving_min", "shell_face": null },
                        "component": "U3",
                        "value": 0.0,
                        "si_unit": "m",
                        "source_model_sha256": sha
                    },
                    {
                        "row_id": "r2",
                        "key": { "object_or_element_id": "J2", "is_analysis_element": false, "location_label": "node", "output_case_or_combo": "DEAD", "step_type": "SingleStep", "step_number_or_time": null, "coordinate_frame": "Global", "native_unit": "kn_meter_c", "result_kind": "joint_displacement", "envelope_mode": "sign_preserving_min", "shell_face": null },
                        "component": "U3",
                        "value": -0.0085,
                        "si_unit": "m",
                        "source_model_sha256": sha
                    }
                ]
            }
        }),
    );
    assert!(!err_conv, "case_and_convergence failed: {conv_res}");
    assert_eq!(conv_res["convergence_report"]["converged_count"], 1);
    assert_eq!(conv_res["convergence_report"]["inconclusive_count"], 1);
    assert!(ws.join("artifacts/sap_h12_plots/plate_def_1.svg").is_file());
    assert!(ws
        .join("artifacts/sap_h12_plots/plate_def_1.json")
        .is_file());

    let (err_des, des_res) = rpc.call_tool(
        "cemp_sap2000_native_design",
        json!({ "benchmark_kind": "steel", "model_sha256": sha }),
    );
    assert!(!err_des, "native_design failed: {des_res}");
    assert_eq!(des_res["benchmark_summary"]["failed_count"], 1);

    // -------------------------------------------------------------------------
    // Journey B: Existing model (table query + preserving edit + stale failure + session reconcile)
    // -------------------------------------------------------------------------
    let (err_tbl, tbl_res) = rpc.call_tool(
        "cemp_sap2000_table_query",
        json!({
            "query_request": {
                "table_key": "Joint Coordinates",
                "model_sha256": sha,
                "unit_preset": "kn_meter_c",
                "offset": 0,
                "page_size": 10,
                "offload_csv": true
            },
            "raw_rows": [
                { "Joint": "J1", "CoordSys": "GLOBAL", "XorR": "0.0", "Y": "0.0", "Z": "0.0", "SpecialJt": "Yes" }
            ],
            "oapi_joints": { "J1": [0.0, 0.0, 0.0] },
            "table_joints": { "J1": [0.0, 0.0, 0.0] }
        }),
    );
    assert!(!err_tbl, "table_query failed: {tbl_res}");
    assert!(
        tbl_res["joint_coordinates_crosscheck"]["agrees_within_tolerance"]
            .as_bool()
            .unwrap()
    );

    let snap = json!({
        "project_id": "PRJ-H12",
        "revision_id": "R01",
        "source_sha256": sha,
        "unit_preset": "kn_meter_c",
        "joint_coords": { "J1": [0.0, 0.0, 0.0] },
        "frame_assignments": { "C1": "W14X90" },
        "area_assignments": {},
        "load_assignments": {},
        "table_revisions": {},
        "mesh_signature": "mesh-r1",
        "unmanaged_attributes": { "TENDON_PT1": "Parabolic-4Strands" },
        "existing_result_cases": ["DEAD"]
    });
    let plan = json!({
        "plan_id": "h12-edit-1",
        "source_model_file": "input/existing.sdb",
        "source_revision_id": "R01",
        "source_sha256": sha,
        "target_destination": "output/existing_r2.sdb",
        "operations": [{ "op": "reassign_frame_section", "frame_name": "C1", "new_section": "W14X120" }]
    });

    let (err_prev, prev_res) = rpc.call_tool(
        "cemp_sap2000_edit_preview",
        json!({ "snapshot": snap, "plan": plan }),
    );
    assert!(!err_prev, "edit_preview failed: {prev_res}");
    let approval_token = prev_res["approval_token"].as_str().unwrap().to_string();

    // Stale source failure check
    let (err_stale, _) = rpc.call_tool(
        "cemp_sap2000_edit_apply",
        json!({
            "snapshot_before": snap,
            "observed_source_sha256": "f".repeat(64),
            "plan": plan,
            "approved": true,
            "approval_token": approval_token,
            "nonce": "n-1",
            "actor_identity": "engineer@cemp",
            "expires_at_epoch_s": 2500000000u64,
            "now_epoch_s": 1700000000u64
        }),
    );
    assert!(err_stale, "stale source apply must fail");

    // Re-preview & clean apply
    let (_, prev2) = rpc.call_tool(
        "cemp_sap2000_edit_preview",
        json!({ "snapshot": snap, "plan": plan }),
    );
    let token2 = prev2["approval_token"].as_str().unwrap().to_string();
    let (err_app, app_res) = rpc.call_tool(
        "cemp_sap2000_edit_apply",
        json!({
            "snapshot_before": snap,
            "observed_source_sha256": sha,
            "plan": plan,
            "approved": true,
            "approval_token": token2,
            "nonce": "n-2",
            "actor_identity": "engineer@cemp",
            "expires_at_epoch_s": 2500000000u64,
            "now_epoch_s": 1700000000u64
        }),
    );
    assert!(!err_app, "clean edit_apply failed: {app_res}");
    assert_eq!(
        app_res["apply_result"]["verified_untouched_unmanaged_count"],
        1
    );

    let (err_sess, sess_res) = rpc.call_tool(
        "cemp_sap2000_session_policy",
        json!({
            "reconciliation_gate": {
                "operation_id": "op-timeout",
                "model_file": "output/existing_r2.sdb",
                "pre_run_sha256": sha,
                "target_cases": ["DEAD"],
                "cancellation_outcome": "unknown_final_state",
                "reconciled": null
            }
        }),
    );
    assert!(!err_sess);
    assert!(!sess_res["reconciliation_gate"]["retry_allowed"]
        .as_bool()
        .unwrap());

    // -------------------------------------------------------------------------
    // Journey C: CEMP project workflow (M11 2-revision stale check + parametric variants)
    // -------------------------------------------------------------------------
    let rev_link = json!({
        "canonical_m11_id": "M11-C1",
        "dxf_handle": "1A",
        "wbs_code": "1.1",
        "excel_row_ref": "Cols!R2",
        "sap2000_object_id": "C1",
        "sap2000_element_ids": ["C1-1"]
    });
    let (err_param, param_res) = rpc.call_tool(
        "cemp_sap2000_parametric_compare",
        json!({
            "m11_rev1": {
                "project_id": "PRJ-C",
                "revision_id": "R01",
                "model_sha256": "a".repeat(64),
                "excel_workbook_sha256": "1".repeat(64),
                "links": [rev_link],
                "critical_metrics": { "drift": 0.012 },
                "result_provenance_sha256": "r".repeat(64)
            },
            "m11_rev2": {
                "project_id": "PRJ-C",
                "revision_id": "R02",
                "model_sha256": "b".repeat(64),
                "excel_workbook_sha256": "2".repeat(64),
                "links": [rev_link],
                "critical_metrics": { "drift": 0.009 },
                "result_provenance_sha256": "r".repeat(64)
            },
            "changed_m11_ids": ["M11-C1"],
            "parametric_study": {
                "comparison_id": "h12-param",
                "baseline_revision_id": "R01",
                "baseline_sha256": sha,
                "baseline_metrics": { "total_mass_kg": 10000.0, "period_t1_s": 0.4, "max_displacement_m": 0.015, "base_shear_n": 40000.0 },
                "variants": [
                    {
                        "variant_id": "v1",
                        "label": "Stiff A",
                        "parameter_diffs": { "COL": "W14X120" },
                        "isolated_model_sha256": "1".repeat(64),
                        "observed_baseline_sha256_after": sha,
                        "solve_completed": true,
                        "metrics": { "total_mass_kg": 11000.0, "period_t1_s": 0.35, "max_displacement_m": 0.010, "base_shear_n": 44000.0 },
                        "failure_reason": null
                    },
                    {
                        "variant_id": "v_fail",
                        "label": "Unstable",
                        "parameter_diffs": { "K": "0.0" },
                        "isolated_model_sha256": "2".repeat(64),
                        "observed_baseline_sha256_after": sha,
                        "solve_completed": false,
                        "metrics": null,
                        "failure_reason": "NumericalInstability"
                    }
                ]
            }
        }),
    );
    assert!(!err_param, "parametric_compare failed: {param_res}");
    assert!(param_res["m11_revision_impact"]["dependent_results_stale"]
        .as_bool()
        .unwrap());
    assert!(param_res["parametric_comparison"]["baseline_unchanged"]
        .as_bool()
        .unwrap());
    assert_eq!(
        param_res["parametric_comparison"]["ranked_variants"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        param_res["parametric_comparison"]["failed_variants"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    drop(rpc);
    let _ = child.kill();
    let _ = child.wait();
}

#[tokio::test]
async fn sap_h12_streamable_http_discovers_and_calls_hardening_tools() {
    let ws = tempfile::tempdir().expect("tempdir");
    let token = generate_http_token();
    let bound = BoundHttpServer::bind(HttpTransportConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        workspace: ws.path().to_path_buf(),
        initial_profiles: McpProfile::all_set(),
        auth_token: token.clone(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .expect("bind streamable http");

    let url = bound.readiness.endpoint.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let handle = tokio::spawn(async move {
        let _ = bound.serve_until(shutdown_rx).await;
    });

    let client = reqwest::Client::new();

    let init = client
        .post(&url)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "sap-h12-http", "version": "1.0" }
            }
        }))
        .send()
        .await
        .expect("http init");
    assert!(init.status().is_success());
    let session_id = init
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .expect("mcp-session-id header");

    let _ = client
        .post(&url)
        .bearer_auth(&token)
        .header("mcp-session-id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .send()
        .await
        .expect("http initialized");

    let list = client
        .post(&url)
        .bearer_auth(&token)
        .header("mcp-session-id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }))
        .send()
        .await
        .expect("http tools/list")
        .text()
        .await
        .expect("http tools/list text");
    assert!(list.contains("cemp_sap2000_capability_matrix"));
    assert!(list.contains("cemp_sap2000_parametric_compare"));

    let call = client
        .post(&url)
        .bearer_auth(&token)
        .header("mcp-session-id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "cemp_sap2000_capability_matrix",
                "arguments": { "query": "parametric" }
            }
        }))
        .send()
        .await
        .expect("http tool call")
        .text()
        .await
        .expect("http tool call text");
    assert!(call.contains("cemp_sap2000_parametric_compare"));

    let _ = shutdown_tx.send(true);
    let _ = handle.await;
    let _ = fs::remove_dir_all(ws.path());
}
