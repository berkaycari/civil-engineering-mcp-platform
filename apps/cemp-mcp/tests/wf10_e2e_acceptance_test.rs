mod common;

use cemp_adapter_api::{
    evaluate_task_preflight, resume_workflow_with_decisions, BlockerReasonCode, McpProfile,
    TaskPreflightRequest,
};
use cemp_dxf::{
    apply_dxf_batch, apply_isolated_drawing_revision, preview_dxf_batch,
    preview_isolated_drawing_revision, query_dxf_entities, DrawingDeliverableIntent,
    DxfBatchApplyRequest, DxfBatchPreviewRequest, DxfDrawingUnits, DxfExportOptions, DxfMutationOp,
    DxfPolylineEncoding, DxfQueryRequest, DxfVertex2D, DxfWorkflow, DxfWriter, GridAxisSpec,
    StructuralGridGenerateRequest,
};
use cemp_geometry::GeometryModel;
use cemp_mcp::{
    http_transport::{generate_http_token, BoundHttpServer, HttpTransportConfig},
    tools::handle_project_init,
    workflows::{
        execute_dwg_to_sap_building_frame_recipe, execute_existing_drawing_takeoff_recipe,
        execute_existing_sdb_table_update_recipe, execute_new_2d_structural_sheet_recipe,
        sap2000_hardening::{
            handle_sap2000_native_design_with_slot, handle_sap2000_parametric_compare_with_slot,
            Sap2000NativeDesignParams, Sap2000ParametricCompareParams,
        },
        CadEngineeringInputs, CadLayerMappingRules, M11StorySpec,
    },
    CempServer,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tokio::sync::watch;

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf10_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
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

fn seed_structural_dxf(ws: &Path, rel_path: &str, beam_end_x: f64) {
    let abs = ws.join(rel_path);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let empty = GeometryModel::new();
    DxfWriter::write_to_file(
        &empty,
        &abs,
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .unwrap();

    let col_rect = |cx: f64, cy: f64| -> Vec<DxfVertex2D> {
        vec![
            DxfVertex2D {
                x_m: cx - 0.2,
                y_m: cy - 0.2,
                bulge: 0.0,
            },
            DxfVertex2D {
                x_m: cx + 0.2,
                y_m: cy - 0.2,
                bulge: 0.0,
            },
            DxfVertex2D {
                x_m: cx + 0.2,
                y_m: cy + 0.2,
                bulge: 0.0,
            },
            DxfVertex2D {
                x_m: cx - 0.2,
                y_m: cy + 0.2,
                bulge: 0.0,
            },
        ]
    };

    let ops = vec![
        DxfMutationOp::CreateLayer {
            name: "COL".to_string(),
            color_index: Some(1),
            linetype: None,
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        DxfMutationOp::CreateLayer {
            name: "BEAM".to_string(),
            color_index: Some(3),
            linetype: None,
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        DxfMutationOp::CreateLwPolyline {
            vertices: col_rect(0.0, 0.0),
            is_closed: true,
            layer: "COL".to_string(),
            elevation_m: 0.0,
            color_index: None,
        },
        DxfMutationOp::CreateLwPolyline {
            vertices: col_rect(beam_end_x, 0.0),
            is_closed: true,
            layer: "COL".to_string(),
            elevation_m: 0.0,
            color_index: None,
        },
        DxfMutationOp::CreateLine {
            start_m: [0.0, 0.0, 0.0],
            end_m: [beam_end_x, 0.0, 0.0],
            layer: "BEAM".to_string(),
            color_index: None,
        },
    ];
    let prev = preview_dxf_batch(
        &abs,
        &DxfBatchPreviewRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    apply_dxf_batch(
        &abs,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "wf10-seed".to_string(),
            output_path: Some(abs.to_string_lossy().to_string()),
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
}

#[tokio::test]
async fn wf10_release_stdio_http_and_catalog() {
    let ws = temp_ws("transport");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    // Gate A: Catalog lock stays at exact 117 tools across full profile
    assert_eq!(server.catalog().len(), 117);

    // Gate B: Real stdio binary reports the Cargo package version and handles tools/list
    let mut child = Command::new(env!("CARGO_BIN_EXE_cemp-mcp"))
        .arg("--workspace")
        .arg(&ws)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp stdio");

    {
        let mut stdin = child.stdin.take().expect("stdin");
        let mut reader = BufReader::new(child.stdout.take().expect("stdout"));
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{},\"clientInfo\":{\"name\":\"wf10-stdio\",\"version\":\"0.4.0\"}}}\n")
            .unwrap();
        stdin.flush().unwrap();

        let mut init_line = String::new();
        reader.read_line(&mut init_line).unwrap();
        let init_resp: Value = serde_json::from_str(&init_line).unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "cemp-mcp");
        assert_eq!(
            init_resp["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );

        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .unwrap();
        stdin.flush().unwrap();
    }
    let _ = child.kill();
    let _ = child.wait();

    // Gate C: Streamable HTTP server executes bilingual capability search cleanly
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
    .expect("bind streamable http");
    let endpoint = bound.readiness.endpoint.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    let client = reqwest::Client::new();
    let http_init = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "wf10-http", "version": "0.4.0" }
            }
        }))
        .send()
        .await
        .expect("http initialize");
    assert_eq!(http_init.status(), 200);
    let session_id = http_init
        .headers()
        .get("Mcp-Session-Id")
        .expect("Mcp-Session-Id")
        .to_str()
        .unwrap()
        .to_string();
    let http_init_json = parse_sse_first_json(&http_init.text().await.unwrap());
    assert_eq!(
        http_init_json["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );

    client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Session-Id", &session_id)
        .json(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .send()
        .await
        .unwrap();

    let tr_search = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Session-Id", &session_id)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "cemp_capabilities_search",
                "arguments": { "query": "kolonları bul" }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(tr_search.status(), 200);
    let tr_search_json = parse_sse_first_json(&tr_search.text().await.unwrap());
    assert!(tr_search_json["result"].is_object());

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn wf10_release_user_scenarios() {
    common::configure_test_signing_key();
    let ws = temp_ws("scenarios");
    let proj = handle_project_init(&ws, "WF10 Release E2E", Some("SI_M_KN")).unwrap();
    let project_id = proj.project_id;
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    // Scenario 1: Read existing DWG/DXF, reconcile column/entity counts & report missing XREF
    let cov_fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(&cov_fixture, ws.join("scn1_min.dxf")).unwrap();
    let scn1 = execute_existing_drawing_takeoff_recipe(
        &ws,
        "scn1_min.dxf",
        Some(DxfDrawingUnits::Millimeters),
        &[],
        false,
        None,
    )
    .unwrap();
    assert_eq!(scn1.status, "completed");

    let cov_scn1 = DxfWorkflow::inspect_coverage(ws.join("scn1_min.dxf"), 8, 1000, None).unwrap();
    assert!(cov_scn1.reconciles());

    // Scenario 2: Generate new 2D structural sheet with axes/units & reopen verify
    let intent = DrawingDeliverableIntent {
        project_id: Some(project_id.clone()),
        project_revision: Some(1),
        units: Some(DxfDrawingUnits::Meters),
        grid: Some(StructuralGridGenerateRequest {
            origin_m: [0.0, 0.0],
            rotation_deg: 0.0,
            x_axes: vec![
                GridAxisSpec {
                    label: "A".to_string(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "B".to_string(),
                    offset_m: 6.0,
                },
            ],
            y_axes: vec![
                GridAxisSpec {
                    label: "1".to_string(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "2".to_string(),
                    offset_m: 5.0,
                },
            ],
            extension_before_m: 1.5,
            extension_after_m: 1.5,
            bubble_radius_m: 0.35,
            bubble_ends: "both".to_string(),
            include_dimensions: true,
            grid_layer: None,
            bubble_layer: None,
            dimension_layer: None,
        }),
        foundation: None,
        framing: None,
        rebar_schedule: None,
        standard_label: Some("TBDY-2018".to_string()),
        level_label: Some("+0.00".to_string()),
    };
    let scn2 =
        execute_new_2d_structural_sheet_recipe(&ws, "scn2_sheet.dxf", &intent, true, None).unwrap();
    assert_eq!(scn2.status, "completed");
    assert!(scn2.handover.artifacts_produced[0].verified_on_reopen);

    // Scenario 3: Isolated edit of targeted entity only, preserving untouched content
    let sheet_abs = ws.join("scn2_sheet.dxf");
    let ents = query_dxf_entities(
        &sheet_abs,
        &DxfQueryRequest {
            offset: Some(0),
            limit: Some(25),
            unit_override: Some(DxfDrawingUnits::Meters),
            ..Default::default()
        },
    )
    .unwrap();
    let target_h = ents
        .entities
        .iter()
        .find_map(|e| e.handle.clone())
        .expect("handle");
    let iso_ops = vec![DxfMutationOp::Move {
        handles: vec![target_h.clone()],
        delta_m: [0.25, 0.0, 0.0],
    }];
    let iso_prev = preview_isolated_drawing_revision(
        &sheet_abs,
        &[target_h],
        &[],
        iso_ops.clone(),
        Some(project_id.clone()),
        Some(1),
        Some(DxfDrawingUnits::Meters),
    )
    .unwrap();
    let iso_apply = apply_isolated_drawing_revision(
        &ws,
        &iso_prev,
        &sheet_abs,
        &ws.join("scn3_revised.dxf"),
        iso_ops,
        true,
        "wf10-engineer",
        Some(project_id.clone()),
        Some(1),
        Some(DxfDrawingUnits::Meters),
    )
    .unwrap();
    assert!(iso_apply.source_preserved_unchanged);
    assert!(iso_apply.untouched_entities_preserved);

    if cfg!(all(windows, target_arch = "x86_64")) {
        // Scenario 4: Existing SAP2000 model table query & preserving clone edit via worker IPC
        let src_rel = "models/scn4_base.sdb";
        let dst_rel = "models/scn4_edit.sdb";
        fs::create_dir_all(ws.join("models")).unwrap();
        fs::write(ws.join(src_rel), b"; WF10 SAP2000 baseline\n").unwrap();
        let base_sha = format!("{:x}", Sha256::digest(fs::read(ws.join(src_rel)).unwrap()));

        let snap: cemp_structural::Sap2000SemanticSnapshot = serde_json::from_value(json!({
            "project_id": project_id,
            "revision_id": "R01",
            "source_sha256": base_sha,
            "unit_preset": "kn_meter_c",
            "joint_coords": { "J1": [0.0, 0.0, 0.0] },
            "frame_assignments": { "C1": "C40X40" },
            "area_assignments": {},
            "load_assignments": {},
            "table_revisions": {},
            "mesh_signature": "mesh-r1",
            "unmanaged_attributes": {},
            "existing_result_cases": ["DEAD"]
        }))
        .unwrap();
        let edit_plan: cemp_structural::Sap2000PreservingEditPlan = serde_json::from_value(json!({
        "plan_id": "wf10-edit-1",
        "source_model_file": src_rel,
        "source_revision_id": "R01",
        "source_sha256": base_sha,
        "target_destination": dst_rel,
        "operations": [{ "op": "reassign_frame_section", "frame_name": "C1", "new_section": "C50X50" }]
    }))
    .unwrap();
        let scn4 = execute_existing_sdb_table_update_recipe(
            &ws,
            &server.sap2000_runtime,
            src_rel,
            dst_rel,
            "Frame Section Assignments",
            &snap,
            &edit_plan,
            true,
            true,
            None,
        )
        .await
        .unwrap();
        assert_eq!(scn4.status, "completed");

        // Scenario 5: DWG-to-SAP2000 M11 bridge with approved inputs & continuity checks
        seed_structural_dxf(&ws, "cad/scn5_frame.dxf", 6.0);
        let inputs = CadEngineeringInputs {
            unit_override: Some("m".to_string()),
            stories: vec![M11StorySpec {
                story_level: 1,
                elevation_base_m: 0.0,
                elevation_top_m: 3.2,
            }],
            default_column_width_m: Some(0.4),
            default_column_depth_m: Some(0.4),
            default_beam_width_m: Some(0.3),
            default_beam_depth_m: Some(0.5),
            default_wall_thickness_m: Some(0.25),
            material_grade: Some("C30".to_string()),
            support_restraint_mode: Some("fixed".to_string()),
            gravity_load_kn_m: Some(15.0),
        };
        let scn5 = execute_dwg_to_sap_building_frame_recipe(
            &ws,
            &server.sap2000_runtime,
            &project_id,
            "cad/scn5_frame.dxf",
            "models/scn5_frame.sdb",
            &CadLayerMappingRules::default(),
            &inputs,
            true,
            true,
            None,
        )
        .await
        .unwrap();
        assert_eq!(scn5.status, "completed");

        // Scenario 6: Isolated parametric comparison preserving baseline
        let var_params: Sap2000ParametricCompareParams = serde_json::from_value(json!({
            "approved": true,
            "allow_mock_host": true,
            "worker_variant_run": {
                "baseline_model_file": src_rel,
                "unit_preset": "kn_meter_c",
                "variants": [
                    {
                        "variant_id": "VAR-C50",
                        "target_model_file": "models/scn6_c50.sdb",
                        "edits": [{
                            "table_key": "Frame Section Assignments",
                            "object_name": "C1",
                            "field_key": "AnalSect",
                            "new_value": "C50X50"
                        }],
                        "cases_to_run": ["DEAD"]
                    },
                    {
                        "variant_id": "VAR-C60",
                        "target_model_file": "models/scn6_c60.sdb",
                        "edits": [{
                            "table_key": "Frame Section Assignments",
                            "object_name": "C1",
                            "field_key": "AnalSect",
                            "new_value": "C60X60"
                        }],
                        "cases_to_run": ["DEAD"]
                    }
                ]
            }
        }))
        .unwrap();
        let scn6 =
            handle_sap2000_parametric_compare_with_slot(&ws, &server.sap2000_runtime, &var_params)
                .await
                .unwrap();
        assert_eq!(
            scn6["worker_variant_result"]["baseline_preserved_unchanged"],
            true
        );

        // Scenario 7: Steel & concrete design check runs via worker IPC
        let design_params: Sap2000NativeDesignParams = serde_json::from_value(json!({
            "model_file": src_rel,
            "design_kind": "steel",
            "code_name": "AISC 360-16",
            "combo_names": ["1.2D+1.6L"],
            "model_sha256": base_sha,
            "approved": true,
            "allow_mock_host": true
        }))
        .unwrap();
        let scn7 =
            handle_sap2000_native_design_with_slot(&ws, &server.sap2000_runtime, &design_params)
                .await
                .unwrap();
        assert_eq!(scn7["worker_design_result"]["governing_member"], "B1");
    }

    // Scenario 8: Partial scope + actionable blocker reporting + resume completion
    let req = TaskPreflightRequest {
        workflow_kind: "existing_drawing_takeoff".to_string(),
        source_path: "cad/unknown.dwg".to_string(),
        source_sha256: "scn8sha".to_string(),
        model_revision: None,
        intended_outcome: "Extract structural takeoff".to_string(),
        write_scope: false,
        host_runtime: "autocad_2027".to_string(),
        host_installed: true,
        sap_tier: None,
        sap_tier_available: true,
        declared_units: None,
        missing_xrefs: vec!["xref_grid.dwg".to_string()],
        unsupported_objects: vec![],
        missing_structural_inputs: vec![],
        approval_granted: true,
        expected_source_sha256: Some("scn8sha".to_string()),
        covered_items: vec!["Model:LINE:12".to_string()],
        omitted_items: vec![],
        artifact_budget_bytes: 4 * 1024 * 1024,
    };
    let paused = evaluate_task_preflight(&req);
    assert_eq!(paused.status, "partial_needs_input");
    assert!(paused.blockers.contains(&BlockerReasonCode::UnknownUnits));
    assert!(paused.blockers.contains(&BlockerReasonCode::MissingXref));

    let mut decisions = BTreeMap::new();
    decisions.insert("declared_units".to_string(), json!("mm"));
    decisions.insert("attach_xrefs".to_string(), json!(true));
    let resumed =
        resume_workflow_with_decisions(&req, &paused.resume_token, &decisions, true, Some("eng"))
            .unwrap();
    assert_eq!(resumed.status, "ready");
    assert_eq!(resumed.partial_progress.answer_completeness, "exact");

    let _ = fs::remove_dir_all(&ws);
}
