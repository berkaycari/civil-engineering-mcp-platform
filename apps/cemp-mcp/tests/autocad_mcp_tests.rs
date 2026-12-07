use cemp_mcp::tools_cad_h3::{
    handle_autocad_block_xref_preview_with_slot, handle_autocad_document_apply_with_slot,
    handle_autocad_document_preview_with_slot, handle_autocad_drawing_set_apply_with_slot,
    handle_autocad_drawing_set_preview_with_slot, handle_autocad_layer_style_preview_with_slot,
    handle_autocad_layout_viewport_apply_with_slot,
    handle_autocad_layout_viewport_preview_with_slot, handle_autocad_measure_and_analyze_with_slot,
    handle_autocad_qa_and_compare_with_slot, handle_autocad_select_and_filter_with_slot,
    handle_dxf_batch_apply, handle_dxf_batch_preview, handle_dxf_blocks_and_text_inspect,
    handle_dxf_query_entities, DxfBatchApplyParams, DxfBatchPreviewParams, DxfBlocksAndTextParams,
    DxfQueryEntitiesParams,
};
use cemp_mcp::workers::autocad::{
    autocad_capabilities, autocad_m5_capabilities, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
    CAP_AUTOCAD_BLOCK_XREF_APPLY, CAP_AUTOCAD_BLOCK_XREF_PREVIEW, CAP_AUTOCAD_DOCUMENT_APPLY,
    CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY, CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE, CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
    CAP_AUTOCAD_DRAWING_QUERY_ENTITIES, CAP_AUTOCAD_LAYER_STYLE_APPLY,
    CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
};
#[cfg(windows)]
use cemp_mcp::workers::autocad::{
    CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY, CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW,
};
use cemp_mcp::workflows::{
    AutocadBlockXrefOpParams, AutocadBlockXrefPreviewParams, AutocadDocumentApplyParams,
    AutocadDocumentLifecycleParams, AutocadDrawingSetApplyParams, AutocadDrawingSetPreviewParams,
    AutocadDynamicBlockPropertyUpdateParams, AutocadEditOpParams, AutocadEditPreviewParams,
    AutocadLayerStyleOpParams, AutocadLayerStylePreviewParams, AutocadLayoutViewportApplyParams,
    AutocadLayoutViewportOpParams, AutocadLayoutViewportPreviewParams,
    AutocadMeasureAndAnalyzeParams, AutocadQaAndCompareParams, AutocadSelectAndFilterParams,
};
use cemp_mcp::CempServer;
use serde_json::json;
use std::sync::Once;
use tempfile::tempdir;

fn ensure_test_signing_key() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[cfg(debug_assertions)]
        cemp_project::security::set_test_approval_signing_key(Some(vec![0x7Cu8; 32])).unwrap();
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp_test_approval_secret_key_32_bytes_long!",
        );
    });
}

#[test]
fn h3_mcp_tool_router_exposes_all_10_new_cad_tools() {
    let dir = tempdir().unwrap();
    let server = CempServer::new(dir.path().to_path_buf());
    let tools = server.tool_router.list_all();
    let names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();

    for expected in [
        "cemp_dxf_query_entities",
        "cemp_dxf_blocks_and_text_inspect",
        "cemp_dxf_batch_preview",
        "cemp_dxf_batch_apply",
        "cemp_autocad_query_entities",
        "cemp_autocad_annotations_and_blocks_inspect",
        "cemp_autocad_edit_preview",
        "cemp_autocad_edit_apply",
        "cemp_autocad_document_preview",
        "cemp_autocad_document_apply",
        "cemp_autocad_measure_and_analyze",
        "cemp_autocad_qa_and_compare",
        "cemp_autocad_layer_style_preview",
        "cemp_autocad_layer_style_apply",
        "cemp_autocad_block_xref_preview",
        "cemp_autocad_block_xref_apply",
        "cemp_autocad_select_and_filter",
        // Existing CAD tools remain intact
        "cemp_dxf_inspect",
        "cemp_dxf_workflow",
        "cemp_autocad_status",
        "cemp_autocad_drawing_inspect",
        "cemp_autocad_drawing_preview_change",
        "cemp_autocad_drawing_apply_change",
        "cemp_autocad_drawing_export_dxf_copy",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "MCP server missing expected tool '{expected}'"
        );
    }

    assert_eq!(autocad_m5_capabilities().len(), 6);
    let all_caps = autocad_capabilities();
    assert_eq!(all_caps.len(), 21);
    for cap_id in [
        CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
        CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        CAP_AUTOCAD_DOCUMENT_PREVIEW,
        CAP_AUTOCAD_DOCUMENT_APPLY,
        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
        CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
        CAP_AUTOCAD_LAYER_STYLE_APPLY,
        CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
        CAP_AUTOCAD_BLOCK_XREF_APPLY,
        cemp_mcp::workers::autocad::CAP_AUTOCAD_SELECT_AND_FILTER,
    ] {
        assert!(
            all_caps.iter().any(|c| c.id == cap_id),
            "AutoCAD capabilities missing '{cap_id}'"
        );
    }
}

#[test]
fn h3_mcp_dxf_handlers_enforce_containment_and_round_trip() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let dxf_path = ws.join("sample.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nLINE\n5\n1A\n8\nBEAMS\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n\
         0\nTEXT\n5\n1B\n8\nNOTES\n10\n1.0\n20\n1.0\n30\n0.0\n40\n0.25\n1\nB1\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    // Traversal outside workspace must fail closed
    let escape_err = handle_dxf_query_entities(
        ws,
        &DxfQueryEntitiesParams {
            input_file: "../outside.dxf".into(),
            unit_override: None,
            expected_drawing_fingerprint: None,
            layer: None,
            layers: None,
            entity_types: None,
            handles: None,
            bbox: None,
            property_filters: None,
            offset: None,
            limit: None,
        },
    )
    .unwrap_err();
    assert!(
        escape_err.to_lowercase().contains("traversal")
            || escape_err.to_lowercase().contains("escape")
            || escape_err.to_lowercase().contains("invalid"),
        "unexpected error: {escape_err}"
    );

    let queried = handle_dxf_query_entities(
        ws,
        &DxfQueryEntitiesParams {
            input_file: "sample.dxf".into(),
            unit_override: None,
            expected_drawing_fingerprint: None,
            layer: Some("BEAMS".into()),
            layers: None,
            entity_types: None,
            handles: None,
            bbox: None,
            property_filters: None,
            offset: Some(0),
            limit: Some(50),
        },
    )
    .unwrap();
    assert_eq!(queried.total_matched_entities, 1);
    assert_eq!(queried.entities[0].entity_type, "LINE");

    let blocks_text = handle_dxf_blocks_and_text_inspect(
        ws,
        &DxfBlocksAndTextParams {
            input_file: "sample.dxf".into(),
            unit_override: None,
            expected_drawing_fingerprint: None,
            layer: None,
            include_block_entities: false,
            block_offset: None,
            block_limit: None,
            layer_offset: None,
            layer_limit: None,
        },
    )
    .unwrap();
    assert_eq!(blocks_text.model_annotation_counts.get("TEXT"), Some(&1));

    let ops = vec![json!({
        "op": "move",
        "handles": ["1A"],
        "delta_m": [2.0, 3.0, 0.0]
    })];
    let preview = handle_dxf_batch_preview(
        ws,
        &DxfBatchPreviewParams {
            input_file: "sample.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();

    let apply = handle_dxf_batch_apply(
        ws,
        &DxfBatchApplyParams {
            input_file: "sample.dxf".into(),
            output_file: None,
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: preview.source_fingerprint,
            preview_token: preview.preview_token,
            approved: true,
            approval_reference: "ENG-MCP-H3".into(),
            operations: ops,
        },
    )
    .unwrap();
    assert_eq!(apply.transaction_state, "committed");
    assert!(apply.readback_verified);
}

#[cfg(windows)]
#[tokio::test]
async fn h3_rust_host_negotiates_v1_1_and_new_capabilities_with_real_csharp_worker() {
    let Some(worker_exe) = cemp_mcp::workers::autocad::locate_autocad_worker_exe() else {
        panic!("Cemp.AutoCad.Worker.exe must be built before running Windows integration tests");
    };
    let exe_dir = worker_exe.parent().unwrap().to_path_buf();
    let dir = tempdir().unwrap();

    let audit_log = cemp_mcp::workers::WorkerAuditLog::new(128);
    let mut registry = cemp_mcp::workers::WorkerRegistry::new(
        vec![exe_dir],
        vec![dir.path().to_path_buf()],
        audit_log,
    )
    .unwrap();
    let spec = cemp_mcp::workers::autocad::build_autocad_worker_spec(&worker_exe, dir.path());
    registry.register(spec).unwrap();

    let mut runtime =
        cemp_mcp::workers::WorkerRuntime::new(registry, Some(dir.path().to_path_buf()));
    let snapshot = runtime
        .start_worker(cemp_mcp::workers::AUTOCAD_WORKER_ID)
        .await
        .unwrap();

    let version = snapshot.negotiated_version.expect("negotiated version");
    assert_eq!(version.major, 1);
    assert_eq!(version.minor, 1);
    for expected in [
        CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
        CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        CAP_AUTOCAD_DOCUMENT_PREVIEW,
        CAP_AUTOCAD_DOCUMENT_APPLY,
    ] {
        assert!(
            snapshot
                .negotiated_capabilities
                .contains(&expected.to_string()),
            "Real C# worker did not negotiate '{expected}'"
        );
    }

    let _ = runtime
        .stop_worker(cemp_mcp::workers::AUTOCAD_WORKER_ID, "test complete")
        .await;
}

#[tokio::test]
async fn cad_x1_catalog_discovery_dxf_fallback_and_region_rejection() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let server = CempServer::new(ws.to_path_buf());
    let edit_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_edit_preview")
        .unwrap();
    assert_eq!(edit_meta.operations.len(), 51);
    let dxf_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_dxf_batch_preview")
        .unwrap();
    assert_eq!(dxf_meta.operations.len(), 70);

    let dxf_path = ws.join("cadx1_fallback.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n100\n8\nWALLS\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n0.0\n31\n0.0\n\
         0\nLINE\n5\n101\n8\nWALLS\n10\n5.0\n20\n1.0\n30\n0.0\n11\n5.0\n21\n5.0\n31\n0.0\n\
         0\nLINE\n5\n102\n8\nDUP\n10\n0.0\n20\n10.0\n30\n0.0\n11\n4.0\n21\n10.0\n31\n0.0\n\
         0\nLINE\n5\n103\n8\nDUP\n10\n0.0\n20\n10.0\n30\n0.0\n11\n4.0\n21\n10.0\n31\n0.0\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    // create_region_2d must fail explicitly on headless DXF batch preview
    let reg_err = handle_dxf_batch_preview(
        ws,
        &DxfBatchPreviewParams {
            input_file: "cadx1_fallback.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![json!({
                "op": "create_region_2d",
                "outer_curve_handles": ["100"],
                "layer": "WALLS"
            })],
        },
    )
    .unwrap_err();
    assert!(reg_err.contains("LIVE_AUTOCAD_DOTNET"), "err={reg_err}");

    let slot = cemp_mcp::workers::runtime::PersistentWorkerSlot::default();
    let esc_err = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("../escape.dxf".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(
        esc_err.to_lowercase().contains("traversal")
            || esc_err.to_lowercase().contains("escape")
            || esc_err.to_lowercase().contains("workspace"),
        "err={esc_err}"
    );

    let meas = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx1_fallback.dxf".into()),
            action: "compute_intersections_and_osnaps".into(),
            handles: Some(vec!["100".into(), "101".into()]),
            extend_mode: Some("extend_both".into()),
            osnap_kinds: Some(vec!["endpoint".into(), "midpoint".into()]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(meas["pairwise_intersections"].as_array().unwrap().len(), 1);
    assert!(
        (meas["pairwise_intersections"][0]["point_m"][0]
            .as_f64()
            .unwrap()
            - 5.0)
            .abs()
            < 1e-6
    );
    assert_eq!(meas["osnap_points"].as_array().unwrap().len(), 6);

    let qa = handle_autocad_qa_and_compare_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx1_fallback.dxf".into()),
            action: "topology_gaps_overlaps_and_collisions".into(),
            layer: Some("DUP".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(qa["duplicate_pairs"].as_array().unwrap().len(), 1);
}

#[cfg(windows)]
#[tokio::test]
async fn cad_x1_rust_host_negotiates_18_capabilities_with_real_csharp_worker() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
    let fresh_release =
        repo_root.join("workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Release/net10.0/Cemp.AutoCad.Worker.exe");
    let worker_exe = if let Ok(p) = std::env::var("CEMP_AUTOCAD_WORKER_EXE") {
        std::path::PathBuf::from(p)
    } else if fresh_release.is_file() {
        fresh_release
    } else {
        cemp_mcp::workers::autocad::locate_autocad_worker_exe()
            .expect("Cemp.AutoCad.Worker.exe must be built")
    };
    let exe_dir = worker_exe.parent().unwrap().to_path_buf();
    let dir = tempdir().unwrap();

    let audit_log = cemp_mcp::workers::WorkerAuditLog::new(128);
    let mut registry = cemp_mcp::workers::WorkerRegistry::new(
        vec![exe_dir],
        vec![dir.path().to_path_buf()],
        audit_log,
    )
    .unwrap();
    let spec = cemp_mcp::workers::autocad::build_autocad_worker_spec(&worker_exe, dir.path());
    registry.register(spec).unwrap();

    let mut runtime =
        cemp_mcp::workers::WorkerRuntime::new(registry, Some(dir.path().to_path_buf()));
    let snapshot = runtime
        .start_worker(cemp_mcp::workers::AUTOCAD_WORKER_ID)
        .await
        .unwrap();
    assert_eq!(snapshot.negotiated_capabilities.len(), 21);
    for expected in [
        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
        CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
        CAP_AUTOCAD_LAYER_STYLE_APPLY,
        CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
        CAP_AUTOCAD_BLOCK_XREF_APPLY,
        CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW,
        CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY,
    ] {
        assert!(
            snapshot
                .negotiated_capabilities
                .contains(&expected.to_string()),
            "Worker missing '{expected}'"
        );
    }

    let _ = runtime
        .stop_worker(cemp_mcp::workers::AUTOCAD_WORKER_ID, "cad-x2 handshake ok")
        .await;
}

#[tokio::test]
async fn cad_x2_catalog_discovery_layer_style_block_xref_and_security_guards() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = ws.join("cadx2_mcp.dxf");

    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n100\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n2.0\n21\n0.0\n31\n0.0\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let seed_ops = vec![
        json!({ "op": "create_layer", "name": "EMPTY_CADX2", "color_index": 5 }),
        json!({
            "op": "block_define",
            "block_name": "TAG_BLK",
            "base_point_m": [0.0, 0.0, 0.0],
            "inline_entities": [
                { "op": "create_circle", "center_m": [0.0, 0.0, 0.0], "radius_m": 0.2, "layer": "0" }
            ],
            "attribute_definitions": [
                { "tag": "ELEM", "prompt": "Element", "default_value": "COL", "position_m": [0.0, 0.0, 0.0], "height_m": 0.2 }
            ]
        }),
        json!({
            "op": "insert_block",
            "block_name": "TAG_BLK",
            "insertion_point_m": [1.0, 1.0, 0.0],
            "layer": "0",
            "attributes": { "ELEM": "C-101" }
        }),
    ];
    let seed_prev = handle_dxf_batch_preview(
        ws,
        &DxfBatchPreviewParams {
            input_file: "cadx2_mcp.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: seed_ops.clone(),
        },
    )
    .unwrap();
    let seed_rep = handle_dxf_batch_apply(
        ws,
        &DxfBatchApplyParams {
            input_file: "cadx2_mcp.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: seed_prev.source_fingerprint,
            preview_token: seed_prev.preview_token,
            approved: true,
            approval_reference: "CADX2-SEED".into(),
            output_file: None,
            operations: seed_ops,
        },
    )
    .unwrap();
    assert!(seed_rep.readback_verified);

    // 1. Catalog indexes all 76 tools and new CAD-X2/CAD-X3/CAD-X4 operations
    let server = CempServer::new(ws.to_path_buf());
    let ops_indexed: usize = server.catalog().iter().map(|m| m.operations.len()).sum();
    assert_eq!(server.catalog().len(), 117);
    assert!(
        ops_indexed >= 280,
        "expected >= 280 catalog ops, got {ops_indexed}"
    );
    assert!(server
        .catalog()
        .iter()
        .any(|m| m.tool_name == "cemp_autocad_layer_style_apply"));
    assert!(server
        .catalog()
        .iter()
        .any(|m| m.tool_name == "cemp_autocad_block_xref_apply"));
    assert!(server
        .catalog()
        .iter()
        .any(|m| m.tool_name == "cemp_autocad_select_and_filter"));

    let slot = cemp_mcp::workers::runtime::PersistentWorkerSlot::default();

    // 2. DXF fallback for #44 block_attribute_extract_bom + validated EngineeringTable
    let bom = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx2_mcp.dxf".into()),
            action: "block_attribute_extract_bom".into(),
            block_names: Some(vec!["TAG_BLK".into()]),
            group_by_attribute_tags: Some(vec!["ELEM".into()]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(bom["total_instances"], 1);
    assert_eq!(bom["aggregated_bom_rows"][0]["count"], 1);
    assert!(bom["engineering_table"]["rows"].as_array().unwrap().len() == 1);

    // 3. DXF fallback for #12 layer_usage_and_orphan_audit
    let audit = handle_autocad_qa_and_compare_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx2_mcp.dxf".into()),
            action: "layer_usage_and_orphan_audit".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(audit["empty_purgeable_layers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "EMPTY_CADX2"));

    // 4. DXF fallback for #05 extents_and_limits_inspect
    let extents = handle_autocad_document_preview_with_slot(
        ws,
        &slot,
        &AutocadDocumentLifecycleParams {
            action: "extents_and_limits_inspect".into(),
            dxf_fallback_path: Some("cadx2_mcp.dxf".into()),
            include_per_layer_extents: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // True model-space entities in cadx2_mcp.dxf: LINE 100 + INSERT TAG_BLK (= 2; phantom empty attribute MTEXT stripped)
    assert_eq!(extents["evaluated_entities"], 2);

    // 5. Security guards BEFORE touching worker: forbidden sysvar, same-path recovery, workspace escape
    let err_sysvar = handle_autocad_document_preview_with_slot(
        ws,
        &slot,
        &AutocadDocumentLifecycleParams {
            action: "sysvars_inspect_and_set".into(),
            variable_names: Some(vec!["SECURELOAD".into()]),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(err_sysvar.contains("ERR_FORBIDDEN_SYSVAR"), "{err_sysvar}");

    let err_rec = handle_autocad_document_preview_with_slot(
        ws,
        &slot,
        &AutocadDocumentLifecycleParams {
            action: "recover_and_verify".into(),
            source_file_path: Some("same.dwg".into()),
            file_path: Some("same.dwg".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(err_rec.contains("ERR_PROTECTED_SOURCE_FILE"), "{err_rec}");

    let err_lin_escape = handle_autocad_layer_style_preview_with_slot(
        ws,
        &slot,
        &AutocadLayerStylePreviewParams {
            instance_id: None,
            document_id: None,
            project_id: None,
            project_revision: None,
            operations: vec![AutocadLayerStyleOpParams {
                op: "linetype_load_and_list".into(),
                linetypes_to_load: Some(vec!["DASHED".into()]),
                source_lin_file: Some("../outside.lin".into()),
                ..Default::default()
            }],
        },
    )
    .await
    .unwrap_err();
    assert!(
        err_lin_escape.to_lowercase().contains("parent")
            || err_lin_escape.to_lowercase().contains("escape")
            || err_lin_escape.to_lowercase().contains("traversal")
            || err_lin_escape.to_lowercase().contains("workspace"),
        "{err_lin_escape}"
    );

    let err_wblock_escape = handle_autocad_block_xref_preview_with_slot(
        ws,
        &slot,
        &AutocadBlockXrefPreviewParams {
            instance_id: None,
            document_id: None,
            project_id: None,
            project_revision: None,
            operations: vec![AutocadBlockXrefOpParams {
                op: "wblock_export".into(),
                block_name: Some("TAG_BLK".into()),
                target_file_path: Some("../../escape.dwg".into()),
                ..Default::default()
            }],
        },
    )
    .await
    .unwrap_err();
    assert!(
        err_wblock_escape.to_lowercase().contains("parent")
            || err_wblock_escape.to_lowercase().contains("escape")
            || err_wblock_escape.to_lowercase().contains("traversal")
            || err_wblock_escape.to_lowercase().contains("workspace"),
        "{err_wblock_escape}"
    );
}

#[tokio::test]
async fn cad_x3_catalog_discovery_select_filter_table_extract_boundary_qa_and_guards() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);
    let sel_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_select_and_filter")
        .expect("catalog must expose cemp_autocad_select_and_filter");
    assert_eq!(sel_meta.operations.len(), 7);
    let edit_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_edit_preview")
        .unwrap();
    assert_eq!(edit_meta.operations.len(), 51);
    let dxf_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_dxf_batch_preview")
        .unwrap();
    assert_eq!(dxf_meta.operations.len(), 70);

    // Seed DXF with room boundary, column island, dimension, formatted MText, block+attrib, and spatial table grid
    let dxf_path = ws.join("cadx3_mcp.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n201\n8\nWALLS\n62\n1\n10\n0.0\n20\n0.0\n30\n0.0\n11\n8.0\n21\n0.0\n31\n0.0\n\
         0\nLINE\n5\n202\n8\nWALLS\n62\n1\n10\n8.0\n20\n0.0\n30\n0.0\n11\n8.0\n21\n6.0\n31\n0.0\n\
         0\nLINE\n5\n203\n8\nWALLS\n62\n1\n10\n8.0\n20\n6.0\n30\n0.0\n11\n0.0\n21\n6.0\n31\n0.0\n\
         0\nLINE\n5\n204\n8\nWALLS\n62\n1\n10\n0.0\n20\n6.0\n30\n0.0\n11\n0.0\n21\n0.0\n31\n0.0\n\
         0\nMTEXT\n5\n205\n8\nNOTES\n10\n2.0\n20\n3.0\n30\n0.0\n40\n0.3\n1\n{\\fArial|b1;Beam   B101 \\P Check}\\P  Line2\n\
         0\nDIMENSION\n5\n206\n8\nDIMS\n10\n4.0\n20\n7.0\n30\n0.0\n11\n4.0\n21\n7.0\n31\n0.0\n70\n1\n1\n<>\n100\nAcDbAlignedDimension\n13\n0.0\n23\n6.0\n33\n0.0\n14\n8.0\n24\n6.0\n34\n0.0\n\
         0\nLINE\n5\n301\n8\nGRID\n10\n20.0\n20\n0.0\n30\n0.0\n11\n26.0\n21\n0.0\n31\n0.0\n\
         0\nLINE\n5\n302\n8\nGRID\n10\n20.0\n20\n2.0\n30\n0.0\n11\n26.0\n21\n2.0\n31\n0.0\n\
         0\nLINE\n5\n303\n8\nGRID\n10\n20.0\n20\n4.0\n30\n0.0\n11\n26.0\n21\n4.0\n31\n0.0\n\
         0\nLINE\n5\n304\n8\nGRID\n10\n20.0\n20\n0.0\n30\n0.0\n11\n20.0\n21\n4.0\n31\n0.0\n\
         0\nLINE\n5\n305\n8\nGRID\n10\n23.0\n20\n0.0\n30\n0.0\n11\n23.0\n21\n4.0\n31\n0.0\n\
         0\nLINE\n5\n306\n8\nGRID\n10\n26.0\n20\n0.0\n30\n0.0\n11\n26.0\n21\n4.0\n31\n0.0\n\
         0\nTEXT\n5\n310\n8\nGRID\n10\n21.0\n20\n3.0\n30\n0.0\n40\n0.3\n1\nItem\n\
         0\nTEXT\n5\n311\n8\nGRID\n10\n24.0\n20\n3.0\n30\n0.0\n40\n0.3\n1\nQty\n\
         0\nTEXT\n5\n312\n8\nGRID\n10\n21.0\n20\n1.0\n30\n0.0\n40\n0.3\n1\nC1\n\
         0\nTEXT\n5\n313\n8\nGRID\n10\n24.0\n20\n1.0\n30\n0.0\n40\n0.3\n1\n12\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    let slot = cemp_mcp::workers::runtime::PersistentWorkerSlot::default();

    // 1. select_and_filter crossing_polygon fence (#19) & by_visual_properties (#20) & text_find (#48)
    let fence = handle_autocad_select_and_filter_with_slot(
        ws,
        &slot,
        &AutocadSelectAndFilterParams {
            dxf_fallback_path: Some("cadx3_mcp.dxf".into()),
            mode: "crossing_polygon".into(),
            polygon_vertices: Some(vec![[-1.0, 3.0], [10.0, 3.0]]),
            is_fence: Some(true),
            layer_glob: Some("WALL*".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(fence["matched_count"], 2);
    assert_eq!(fence["fence_intersections"].as_array().unwrap().len(), 2);

    let tf = handle_autocad_select_and_filter_with_slot(
        ws,
        &slot,
        &AutocadSelectAndFilterParams {
            dxf_fallback_path: Some("cadx3_mcp.dxf".into()),
            mode: "text_find".into(),
            pattern: Some("B101".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(tf["matched_count"], 1);
    assert_eq!(tf["matches"][0]["handle"], "205");

    // 2. table_extract_to_engineering_table (#57) via spatial grid reconstruction
    let tbl = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx3_mcp.dxf".into()),
            action: "table_extract_to_engineering_table".into(),
            grid_window_min: Some([19.5, -0.5]),
            grid_window_max: Some([26.5, 4.5]),
            header_row_index: Some(0),
            target_table_id: Some("rebar-summary".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(tbl["num_rows"], 2);
    assert_eq!(tbl["num_columns"], 2);
    assert_eq!(
        tbl["engineering_table"]["rows"].as_array().unwrap().len(),
        1
    );

    // 3. boundary_trace (#61) + boundary_validate_closure_and_islands (#62)
    let trace_prev = handle_dxf_batch_preview(
        ws,
        &DxfBatchPreviewParams {
            input_file: "cadx3_mcp.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![json!({
                "op": "boundary_trace",
                "seed_points_m": [[4.0, 3.0, 0.0]],
                "layer_filter": ["WALLS"],
                "detect_islands": true,
                "target_layer": "TRACED_BOUNDARY"
            })],
        },
    )
    .unwrap();
    let trace_app = handle_dxf_batch_apply(
        ws,
        &DxfBatchApplyParams {
            input_file: "cadx3_mcp.dxf".into(),
            output_file: None,
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: trace_prev.source_fingerprint,
            preview_token: trace_prev.preview_token,
            approved: true,
            approval_reference: "APR-CADX3-MCP".into(),
            operations: vec![json!({
                "op": "boundary_trace",
                "seed_points_m": [[4.0, 3.0, 0.0]],
                "layer_filter": ["WALLS"],
                "detect_islands": true,
                "target_layer": "TRACED_BOUNDARY"
            })],
        },
    )
    .unwrap();
    assert!(trace_app.readback_verified);
    let traced_h = trace_app.created_handles[0].clone();

    let bqa = handle_autocad_qa_and_compare_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx3_mcp.dxf".into()),
            action: "boundary_validate_closure_and_islands".into(),
            outer_boundary_handles: Some(vec![traced_h]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(bqa["all_boundaries_valid"], true);
    assert!((bqa["net_valid_area_m2"].as_f64().unwrap() - 48.0).abs() < 1e-3);

    // 4. Negative guard: dimension measurement forge refused without allow_dimension_prefix_suffix
    let forge_ops = vec![json!({
        "op": "text_replace_and_normalize",
        "handles": ["206"],
        "find_pattern": "<>",
        "replace_with": "999",
        "scopes": ["dimensions"]
    })];
    let forge_prev = handle_dxf_batch_preview(
        ws,
        &DxfBatchPreviewParams {
            input_file: "cadx3_mcp.dxf".into(),
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: forge_ops.clone(),
        },
    )
    .unwrap();
    let forge_app = handle_dxf_batch_apply(
        ws,
        &DxfBatchApplyParams {
            input_file: "cadx3_mcp.dxf".into(),
            output_file: None,
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: forge_prev.source_fingerprint,
            preview_token: forge_prev.preview_token,
            approved: true,
            approval_reference: "APR-CADX3-FORGE".into(),
            operations: forge_ops,
        },
    )
    .unwrap();
    assert!(!forge_app.readback_verified);
    let forge_err = forge_app.chunks[0].error.as_deref().unwrap_or("");
    assert!(
        forge_err.contains("REFUSED_DIMENSION_MEASUREMENT_FORGE"),
        "{forge_err}"
    );
}

#[tokio::test]
async fn cad_x4_catalog_discovery_layout_viewport_named_view_chspace_and_guards() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);
    let lv_prev = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_layout_viewport_preview")
        .expect("catalog must expose cemp_autocad_layout_viewport_preview");
    assert_eq!(lv_prev.operations.len(), 6);
    let lv_app = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_layout_viewport_apply")
        .expect("catalog must expose cemp_autocad_layout_viewport_apply");
    assert_eq!(lv_app.operations.len(), 6);
    let doc_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_document_preview")
        .unwrap();
    assert_eq!(doc_meta.operations.len(), 17);
    assert!(doc_meta
        .operations
        .iter()
        .any(|o| o.operation_id.ends_with("named_view_manage")));
    assert!(doc_meta
        .operations
        .iter()
        .any(|o| o.operation_id.ends_with("checkpoint_manage")));

    let dxf_path = ws.join("cadx4_mcp.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n101\n8\nS-BEAM\n10\n5.0\n20\n4.0\n30\n0.0\n11\n7.0\n21\n4.0\n31\n0.0\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let slot = server.autocad_runtime.clone();

    // 1. Layout lifecycle + ViewportCreate via cemp_autocad_layout_viewport_* DXF fallback
    let ops1 = vec![
        AutocadLayoutViewportOpParams {
            op: "layout_lifecycle".into(),
            sub_action: Some("create".into()),
            layout_name: Some("S-101".into()),
            target_layout_name: None,
            activate_after: Some(true),
            tab_order: None,
            plot_device: None,
            canonical_media_name: None,
            stylesheet_ctb_or_stb: None,
            orientation: None,
            plot_type: None,
            plot_window_mm: None,
            scale_to_fit: None,
            center_plot: None,
            viewport_handle: None,
            paper_center_mm: None,
            paper_width_mm: None,
            paper_height_mm: None,
            model_view_center: None,
            standard_scale_ratio: None,
            custom_scale: None,
            twist_angle_deg: None,
            locked: None,
            frozen_layers_in_viewport: None,
            freeze_layers: None,
            thaw_layers: None,
            layer: None,
            inspect_only: None,
            source_handles: None,
            direction: None,
            layout_names: None,
            output_directory: None,
            filename_pattern: None,
            merge_into_single_pdf_path: None,
            stylesheet_ctb: None,
            overwrite: None,
        },
        AutocadLayoutViewportOpParams {
            op: "layout_lifecycle".into(),
            sub_action: Some("copy".into()),
            layout_name: Some("S-101".into()),
            target_layout_name: Some("S-102".into()),
            activate_after: None,
            tab_order: None,
            plot_device: None,
            canonical_media_name: None,
            stylesheet_ctb_or_stb: None,
            orientation: None,
            plot_type: None,
            plot_window_mm: None,
            scale_to_fit: None,
            center_plot: None,
            viewport_handle: None,
            paper_center_mm: None,
            paper_width_mm: None,
            paper_height_mm: None,
            model_view_center: None,
            standard_scale_ratio: None,
            custom_scale: None,
            twist_angle_deg: None,
            locked: None,
            frozen_layers_in_viewport: None,
            freeze_layers: None,
            thaw_layers: None,
            layer: None,
            inspect_only: None,
            source_handles: None,
            direction: None,
            layout_names: None,
            output_directory: None,
            filename_pattern: None,
            merge_into_single_pdf_path: None,
            stylesheet_ctb: None,
            overwrite: None,
        },
        AutocadLayoutViewportOpParams {
            op: "viewport_create".into(),
            sub_action: None,
            layout_name: Some("S-101".into()),
            target_layout_name: None,
            activate_after: None,
            tab_order: None,
            plot_device: None,
            canonical_media_name: None,
            stylesheet_ctb_or_stb: None,
            orientation: None,
            plot_type: None,
            plot_window_mm: None,
            scale_to_fit: None,
            center_plot: None,
            viewport_handle: None,
            paper_center_mm: Some(vec![200.0, 140.0]),
            paper_width_mm: Some(300.0),
            paper_height_mm: Some(200.0),
            model_view_center: Some(vec![5.0, 4.0]),
            standard_scale_ratio: Some("1:50".into()),
            custom_scale: None,
            twist_angle_deg: Some(0.0),
            locked: Some(true),
            frozen_layers_in_viewport: None,
            freeze_layers: None,
            thaw_layers: None,
            layer: Some("0".into()),
            inspect_only: None,
            source_handles: None,
            direction: None,
            layout_names: None,
            output_directory: None,
            filename_pattern: None,
            merge_into_single_pdf_path: None,
            stylesheet_ctb: None,
            overwrite: None,
        },
    ];
    let p1 = handle_autocad_layout_viewport_preview_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportPreviewParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            project_id: None,
            project_revision: None,
            operations: ops1.clone(),
        },
    )
    .await
    .unwrap();
    let a1 = handle_autocad_layout_viewport_apply_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportApplyParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            expected_drawing_fingerprint: Some(p1["drawing_fingerprint"].as_str().unwrap().into()),
            expected_drawing_state_digest: None,
            preview_token: p1["preview_token"].as_str().unwrap().into(),
            approved: true,
            approval_reference: "APR-CADX4-1".into(),
            project_id: None,
            project_revision: None,
            operations: ops1,
        },
    )
    .await
    .unwrap();
    assert_eq!(a1["readback_verified"], true);
    let vp_handle = a1["viewports"][0]["handle"].as_str().unwrap().to_string();
    assert!((a1["viewports"][0]["custom_scale"].as_f64().unwrap() - 20.0).abs() < 1e-6);

    // 2. ChangeSpace model_to_paper through cemp_autocad_layout_viewport_*
    let chg_op: AutocadLayoutViewportOpParams = serde_json::from_value(json!({
        "op": "change_space",
        "source_handles": ["101"],
        "direction": "model_to_paper",
        "layout_name": "S-101",
        "viewport_handle": vp_handle,
    }))
    .unwrap();
    let p2 = handle_autocad_layout_viewport_preview_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportPreviewParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            project_id: None,
            project_revision: None,
            operations: vec![chg_op.clone()],
        },
    )
    .await
    .unwrap();
    let a2 = handle_autocad_layout_viewport_apply_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportApplyParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            expected_drawing_fingerprint: Some(p2["drawing_fingerprint"].as_str().unwrap().into()),
            expected_drawing_state_digest: None,
            preview_token: p2["preview_token"].as_str().unwrap().into(),
            approved: true,
            approval_reference: "APR-CADX4-CHSP".into(),
            project_id: None,
            project_revision: None,
            operations: vec![chg_op],
        },
    )
    .await
    .unwrap();
    assert_eq!(a2["readback_verified"], true);

    // 3. named_view_manage save & delete via cemp_autocad_document_* DXF fallback
    let nv_req: AutocadDocumentLifecycleParams = serde_json::from_value(json!({
        "action": "named_view_manage",
        "view_action": "save",
        "view_name": "CORE_SHEAR",
        "view_bbox": [0.0, 0.0, 12.0, 8.0],
        "dxf_fallback_path": "cadx4_mcp.dxf"
    }))
    .unwrap();
    let nv_prev = handle_autocad_document_preview_with_slot(ws, &slot, &nv_req)
        .await
        .unwrap();
    let nv_app = handle_autocad_document_apply_with_slot(
        ws,
        &slot,
        &AutocadDocumentApplyParams {
            instance_id: None,
            document_id: "dxf".into(),
            expected_drawing_state_digest: nv_prev["drawing_fingerprint"].as_str().unwrap().into(),
            preview_token: nv_prev["preview_token"].as_str().unwrap().into(),
            approved: true,
            approval_reference: "APR-CADX4-NV".into(),
            request: nv_req,
        },
    )
    .await
    .unwrap();
    assert_eq!(nv_app["readback_verified"], true);
    assert_eq!(nv_app["named_views"][0]["name"], "CORE_SHEAR");

    // 4. Security & fail-closed guards: path traversal & LIVE_AUTOCAD_DOTNET requirement
    let esc_op: AutocadLayoutViewportOpParams = serde_json::from_value(json!({
        "op": "batch_plot_multi_layout_pdf",
        "output_directory": "../outside_ws"
    }))
    .unwrap();
    let esc_err = handle_autocad_layout_viewport_preview_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportPreviewParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            project_id: None,
            project_revision: None,
            operations: vec![esc_op],
        },
    )
    .await
    .unwrap_err();
    assert!(
        esc_err.to_lowercase().contains("traversal")
            || esc_err.to_lowercase().contains("escape")
            || esc_err.to_lowercase().contains("workspace"),
        "{esc_err}"
    );

    let ps_op: AutocadLayoutViewportOpParams = serde_json::from_value(json!({
        "op": "layout_reorder_and_page_setup",
        "layout_name": "S-101",
        "tab_order": 1
    }))
    .unwrap();
    let live_err = handle_autocad_layout_viewport_preview_with_slot(
        ws,
        &slot,
        &AutocadLayoutViewportPreviewParams {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: Some("cadx4_mcp.dxf".into()),
            unit_override: None,
            project_id: None,
            project_revision: None,
            operations: vec![ps_op],
        },
    )
    .await
    .unwrap_err();
    assert!(live_err.contains("LIVE_AUTOCAD_DOTNET"), "{live_err}");
}

#[tokio::test]
async fn cad_x5_catalog_discovery_measurements_section_properties_quantity_and_crosscheck() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);
    let meas_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_measure_and_analyze")
        .expect("catalog must expose cemp_autocad_measure_and_analyze");
    assert_eq!(meas_meta.operations.len(), 10);
    for op_suffix in [
        "measure_curves",
        "measure_area_and_perimeter",
        "measure_distance",
        "measure_angle_and_curvature",
        "measure_section_properties_2d",
        "layer_and_entity_quantity_summary",
        "dimension_and_text_quantity_crosscheck",
    ] {
        assert!(
            meas_meta
                .operations
                .iter()
                .any(|o| o.operation_id.ends_with(op_suffix)),
            "missing CAD-X5 catalog operation '{op_suffix}'"
        );
    }

    let dxf_path = ws.join("cadx5_mcp.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLWPOLYLINE\n5\n201\n8\nROOMS\n90\n4\n70\n1\n\
         10\n0.0\n20\n0.0\n10\n5.0\n20\n0.0\n10\n5.0\n20\n4.0\n10\n0.0\n20\n4.0\n\
         0\nCIRCLE\n5\n202\n8\nROOMS\n10\n2.5\n20\n2.0\n30\n0.0\n40\n0.5\n\
         0\nLWPOLYLINE\n5\n203\n8\nSTRUCT\n90\n4\n70\n1\n\
         10\n10.0\n20\n2.0\n10\n10.3\n20\n2.0\n10\n10.3\n20\n2.6\n10\n10.0\n20\n2.6\n\
         0\nLINE\n5\n204\n8\nSTRUCT\n10\n20.0\n20\n0.0\n30\n0.0\n11\n23.25\n21\n0.0\n31\n0.0\n\
         0\nLINE\n5\n205\n8\nSTRUCT\n10\n20.0\n20\n0.0\n30\n0.0\n11\n20.0\n21\n2.0\n31\n0.0\n\
         0\nTEXT\n5\n301\n8\nANNO\n10\n1.0\n20\n1.0\n30\n0.0\n40\n0.2\n1\n20.00 m2\n\
         0\nTEXT\n5\n302\n8\nANNO\n10\n4.0\n20\n3.0\n30\n0.0\n40\n0.2\n1\n27.50 m²\n\
         0\nTEXT\n5\n303\n8\nANNO\n10\n10.15\n20\n2.3\n30\n0.0\n40\n0.15\n1\n300x600 mm\n\
         0\nTEXT\n5\n304\n8\nANNO\n10\n21.5\n20\n0.2\n30\n0.0\n40\n0.2\n1\nL=3.25m\n\
         0\nTEXT\n5\n305\n8\nANNO\n10\n90.0\n20\n90.0\n30\n0.0\n40\n0.2\n1\nL=9.99m\n\
         0\nTEXT\n5\n306\n8\nANNO\n10\n1.0\n20\n3.5\n30\n0.0\n40\n0.2\n1\nKITCHEN\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let slot = server.autocad_runtime.clone();

    // 1. #71 measure_curves
    let r_cur = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_curves".into(),
            handles: Some(vec!["201".into(), "204".into()]),
            include_segment_breakdown: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!((r_cur["total_length_m"].as_f64().unwrap() - 21.25).abs() < 1e-6);
    assert!((r_cur["display_unit_totals"]["mm"].as_f64().unwrap() - 21_250.0).abs() < 1e-3);

    // 2. #72 measure_area_and_perimeter (with hole & volume)
    let r_area = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_area_and_perimeter".into(),
            outer_handles: Some(vec!["201".into()]),
            inner_hole_handles: Some(vec!["202".into()]),
            thickness_m_for_volume: Some(0.25),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let expected_net = 20.0 - std::f64::consts::PI * 0.25;
    assert!(
        (r_area["area_and_perimeter"]["net_area_m2"]
            .as_f64()
            .unwrap()
            - expected_net)
            .abs()
            < 1e-6
    );
    assert!(
        (r_area["area_and_perimeter"]["computed_volume_m3"]
            .as_f64()
            .unwrap()
            - expected_net * 0.25)
            .abs()
            < 1e-6
    );

    // 3. #73 measure_distance
    let r_dist = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_distance".into(),
            handle_a: Some("201".into()),
            handle_b: Some("203".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        (r_dist["distance_measurement"]["distance_2d_m"]
            .as_f64()
            .unwrap()
            - 5.0)
            .abs()
            < 1e-6
    );

    // 4. #74 measure_angle_and_curvature
    let r_ang = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_angle_and_curvature".into(),
            handle_a: Some("204".into()),
            handle_b: Some("205".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r_ang["angle_and_curvature"]["is_perpendicular"], true);

    // 5. #75 measure_section_properties_2d
    let r_sp = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_section_properties_2d".into(),
            outer_handle: Some("203".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!((r_sp["section_properties_2d"]["area_m2"].as_f64().unwrap() - 0.18).abs() < 1e-6);
    assert!(
        (r_sp["section_properties_2d"]["ixx_centroid_m4"]
            .as_f64()
            .unwrap()
            - 0.30 * 0.60_f64.powi(3) / 12.0)
            .abs()
            < 1e-6
    );

    // 6. #77 layer_and_entity_quantity_summary
    let r_qty = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "layer_and_entity_quantity_summary".into(),
            include_hatches_in_area: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(r_qty["engineering_table"]["rows"].as_array().unwrap().len() >= 3);

    // 7. #78 dimension_and_text_quantity_crosscheck
    let r_xc = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "dimension_and_text_quantity_crosscheck".into(),
            annotation_layer_filter: Some(vec!["ANNO".into()]),
            geometry_layer_filter: Some(vec!["ROOMS".into(), "STRUCT".into()]),
            area_rel_tolerance: Some(0.01),
            length_abs_tolerance_m: Some(0.005),
            max_search_radius_m: Some(2.0),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        r_xc["annotation_crosscheck"]["total_checked_annotations"],
        5
    );
    assert_eq!(r_xc["annotation_crosscheck"]["verified_matches_count"], 3);
    assert_eq!(
        r_xc["annotation_crosscheck"]["discrepancies"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        r_xc["annotation_crosscheck"]["unbound_annotations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(r_xc["annotation_crosscheck"]["is_clean"], false);

    // 8. Negative guards
    let bad_thickness = handle_autocad_measure_and_analyze_with_slot(
        ws,
        &slot,
        &AutocadMeasureAndAnalyzeParams {
            dxf_fallback_path: Some("cadx5_mcp.dxf".into()),
            action: "measure_area_and_perimeter".into(),
            outer_handles: Some(vec!["201".into()]),
            thickness_m_for_volume: Some(-0.5),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(bad_thickness.contains("thickness"), "{bad_thickness}");
}

#[tokio::test]
async fn cad_x6_catalog_discovery_preflight_standards_dimension_truth_diff_and_checkpoints() {
    use cemp_mcp::workflows::{
        apply_autocad_document_workflow_with_slot, preview_autocad_document_workflow_with_slot,
        qa_and_compare_autocad_workflow_with_slot, AutocadDocumentApplyParams,
        AutocadDocumentLifecycleParams, AutocadQaAndCompareParams,
    };

    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);

    let qa_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_qa_and_compare")
        .unwrap();
    assert_eq!(qa_meta.operations.len(), 7);
    for expected_op in [
        "drawing_preflight_and_completeness",
        "standards_and_bylayer_audit",
        "dimension_measurement_truth_audit",
        "drawing_diff_revisions",
    ] {
        assert!(
            qa_meta
                .operations
                .iter()
                .any(|o| o.operation_id.ends_with(expected_op)),
            "missing QA op {expected_op}"
        );
    }

    let doc_meta = server
        .catalog()
        .iter()
        .find(|t| t.tool_name == "cemp_autocad_document_preview")
        .unwrap();
    assert_eq!(doc_meta.operations.len(), 17);
    assert!(doc_meta
        .operations
        .iter()
        .any(|o| o.operation_id.ends_with("checkpoint_manage")));

    let slot = server.autocad_runtime.clone();

    let dxf_path = ws.join("cadx6_mcp.dxf");
    let base_src = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n\
0\nTABLE\n2\nLAYER\n70\n3\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nLAYER\n2\nA-WALL\n70\n0\n62\n1\n6\nCONTINUOUS\n\
0\nLAYER\n2\nBADLAYER\n70\n0\n62\n2\n6\nCONTINUOUS\n\
0\nENDTAB\n\
0\nTABLE\n2\nDIMSTYLE\n70\n2\n\
0\nDIMSTYLE\n2\nSTANDARD\n144\n1.0\n\
0\nDIMSTYLE\n2\nTAMPERED_2X\n144\n2.0\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n500\n8\nA-WALL\n370\n-1\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n\
0\nLINE\n5\n501\n8\n0\n62\n1\n370\n-2\n10\n0.0\n20\n1.0\n30\n0.0\n11\n5.0\n21\n1.0\n31\n0.0\n\
0\nDIMENSION\n5\n502\n100\nAcDbEntity\n8\nA-WALL\n100\nAcDbDimension\n3\nTAMPERED_2X\n1\n9999.0\n42\n10.0\n70\n32\n10\n5.0\n20\n2.0\n30\n0.0\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n5.0\n24\n0.0\n34\n0.0\n50\n0.0\n100\nAcDbRotatedDimension\n\
0\nENDSEC\n0\nEOF\n";
    std::fs::write(&dxf_path, base_src).unwrap();

    // #79 Preflight (unitless=false, titleblock NotChecked)
    let r_pf = qa_and_compare_autocad_workflow_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            action: "drawing_preflight_and_completeness".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r_pf["is_ready"], true);
    let lanes = r_pf["qa_coverage"].as_array().unwrap();
    assert_eq!(lanes.len(), 7);
    assert!(lanes
        .iter()
        .any(|l| l["lane"] == "titleblock_attributes" && l["status"] == "not_checked"));

    // #80 Standards & ByLayer
    let r_std = qa_and_compare_autocad_workflow_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            action: "standards_and_bylayer_audit".into(),
            allowed_layer_regex: Some("^[AS]-[A-Z0-9_]+$".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r_std["is_clean"], false);
    assert_eq!(r_std["bylayer_color_violation_count"], 1);
    assert_eq!(r_std["bylayer_lineweight_violation_count"], 1);

    // #81 Dimension Truth
    let r_dim = qa_and_compare_autocad_workflow_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            action: "dimension_measurement_truth_audit".into(),
            expected_dimlfac: Some(1.0),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r_dim["is_clean"], false);
    assert_eq!(r_dim["dimlfac_tampered_count"], 1);
    assert_eq!(r_dim["numeric_disagreement_count"], 1);

    // #84 Checkpoint Create -> Mutate DXF -> #83 Diff -> #84 Restore in-place
    let cp_prev = preview_autocad_document_workflow_with_slot(
        ws,
        &slot,
        &AutocadDocumentLifecycleParams {
            action: "checkpoint_manage".into(),
            checkpoint_action: Some("create".into()),
            doc_id: Some("mcp_x6".into()),
            checkpoint_id: Some("cp_1".into()),
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let cp_app = apply_autocad_document_workflow_with_slot(
        ws,
        &slot,
        &AutocadDocumentApplyParams {
            instance_id: None,
            document_id: "doc-1".into(),
            expected_drawing_state_digest: cp_prev["drawing_fingerprint"].as_str().unwrap().into(),
            preview_token: cp_prev["preview_token"].as_str().unwrap().into(),
            approved: true,
            approval_reference: "MCP-CAD-X6-CP".into(),
            request: AutocadDocumentLifecycleParams {
                action: "checkpoint_manage".into(),
                checkpoint_action: Some("create".into()),
                doc_id: Some("mcp_x6".into()),
                checkpoint_id: Some("cp_1".into()),
                dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(cp_app["succeeded"], true);
    let baseline_copy = ws.join("baseline_copy.dxf");
    std::fs::copy(
        cp_app["snapshot_file_path"].as_str().unwrap(),
        &baseline_copy,
    )
    .unwrap();

    // Mutate cadx6_mcp.dxf line 500
    let mod_src = base_src.replace(
        "10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0",
        "10\n1.0\n20\n0.0\n30\n0.0\n11\n6.0",
    );
    std::fs::write(&dxf_path, mod_src).unwrap();

    // #83 Diff
    let r_diff = qa_and_compare_autocad_workflow_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            action: "drawing_diff_revisions".into(),
            baseline_file_path: Some("baseline_copy.dxf".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r_diff["identical"], false);
    assert_eq!(r_diff["geometry_modified_count"], 1);

    // #84 Restore in-place + path-traversal rejection
    assert!(qa_and_compare_autocad_workflow_with_slot(
        ws,
        &slot,
        &AutocadQaAndCompareParams {
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            action: "drawing_diff_revisions".into(),
            baseline_file_path: Some("../outside.dxf".into()),
            ..Default::default()
        },
    )
    .await
    .is_err());

    let ip_prev = preview_autocad_document_workflow_with_slot(
        ws,
        &slot,
        &AutocadDocumentLifecycleParams {
            action: "checkpoint_manage".into(),
            checkpoint_action: Some("restore_in_place".into()),
            doc_id: Some("mcp_x6".into()),
            checkpoint_id: Some("cp_1".into()),
            dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let ip_app = apply_autocad_document_workflow_with_slot(
        ws,
        &slot,
        &AutocadDocumentApplyParams {
            instance_id: None,
            document_id: "doc-1".into(),
            expected_drawing_state_digest: ip_prev["drawing_fingerprint"].as_str().unwrap().into(),
            preview_token: ip_prev["preview_token"].as_str().unwrap().into(),
            approved: true,
            approval_reference: "MCP-CAD-X6-RESTORE".into(),
            request: AutocadDocumentLifecycleParams {
                action: "checkpoint_manage".into(),
                checkpoint_action: Some("restore_in_place".into()),
                doc_id: Some("mcp_x6".into()),
                checkpoint_id: Some("cp_1".into()),
                dxf_fallback_path: Some("cadx6_mcp.dxf".into()),
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(ip_app["succeeded"], true);
    assert!(ip_app["pre_restore_backup_checkpoint_id"]
        .as_str()
        .is_some());
}

#[tokio::test]
async fn cad_x7_catalog_discovery_civil2d_grid_plan_foundation_callouts_rebar_and_sheet() {
    use cemp_dxf::{
        Civil2dWorkflowRequest, FoundationAndFootingPlanDraftRequest, GridAxisSpec,
        IsolatedFootingSpec, PlanBeamSpec, PlanColumnSpec, RebarAnnotationAndBarScheduleRequest,
        RebarItemSpec, StructuralGridGenerateRequest, StructuralPlanElementsDraftRequest,
        StructuralSheetComposeRequest,
    };
    use cemp_mcp::workflows::autocad_h3::{
        apply_autocad_civil2d_workflow_with_slot, preview_autocad_civil2d_workflow_with_slot,
        AutocadCivil2dWorkflowApplyParams, AutocadCivil2dWorkflowPreviewParams,
    };
    use std::collections::BTreeMap;

    ensure_test_signing_key();
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);

    let slot = cemp_mcp::workers::runtime::PersistentWorkerSlot::default();
    let dxf_path = ws.join("cadx7_mcp.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    // Verify all 6 CAD-X7 workflows execute through preview -> apply with manifest registration
    std::fs::write(
        ws.join("manifest.json"),
        serde_json::json!({"project_id": "CADX7_MCP", "revision": 1, "artifacts": []}).to_string(),
    )
    .unwrap();

    let run = |req: Civil2dWorkflowRequest, ref_id: &'static str| {
        let ws = ws.to_path_buf();
        let slot = slot.clone();
        async move {
            let prev = preview_autocad_civil2d_workflow_with_slot(
                &ws,
                &slot,
                &AutocadCivil2dWorkflowPreviewParams {
                    instance_id: None,
                    document_id: None,
                    dxf_fallback_path: Some("cadx7_mcp.dxf".into()),
                    project_id: None,
                    project_revision: None,
                    unit_override: None,
                    chunk_size: None,
                    request: req.clone(),
                },
            )
            .await
            .unwrap();
            apply_autocad_civil2d_workflow_with_slot(
                &ws,
                &slot,
                &AutocadCivil2dWorkflowApplyParams {
                    instance_id: None,
                    document_id: None,
                    dxf_fallback_path: Some("cadx7_mcp.dxf".into()),
                    project_id: None,
                    project_revision: None,
                    unit_override: None,
                    chunk_size: None,
                    expected_drawing_state_digest: None,
                    expected_source_fingerprint: Some(
                        prev["source_fingerprint"].as_str().unwrap().into(),
                    ),
                    preview_token: prev["preview_token"].as_str().unwrap().into(),
                    approved: true,
                    approval_reference: ref_id.into(),
                    output_path: None,
                    request: req,
                },
            )
            .await
            .unwrap()
        }
    };

    let grid = run(
        Civil2dWorkflowRequest::StructuralGridGenerate(StructuralGridGenerateRequest {
            origin_m: [0.0, 0.0],
            rotation_deg: 0.0,
            x_axes: vec![
                GridAxisSpec {
                    label: "A".into(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "B".into(),
                    offset_m: 6.0,
                },
            ],
            y_axes: vec![
                GridAxisSpec {
                    label: "1".into(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "2".into(),
                    offset_m: 5.0,
                },
            ],
            extension_before_m: 2.0,
            extension_after_m: 2.0,
            bubble_radius_m: 0.45,
            bubble_ends: "both".into(),
            include_dimensions: true,
            grid_layer: None,
            bubble_layer: None,
            dimension_layer: None,
        }),
        "MCP-X7-1",
    )
    .await;
    assert_eq!(grid["readback_verified"], true);
    assert_eq!(grid["analytical_summary"]["x_total_span_m"], 6.0);

    let plan = run(
        Civil2dWorkflowRequest::StructuralPlanElementsDraft(StructuralPlanElementsDraftRequest {
            columns: vec![
                PlanColumnSpec {
                    id: "S101".into(),
                    center_m: [0.0, 0.0],
                    shape: Some("rect".into()),
                    width_m: Some(0.5),
                    depth_m: Some(0.5),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: None,
                },
                PlanColumnSpec {
                    id: "S102".into(),
                    center_m: [6.0, 0.0],
                    shape: Some("rect".into()),
                    width_m: Some(0.5),
                    depth_m: Some(0.5),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: None,
                },
            ],
            shear_walls: vec![],
            beams: vec![PlanBeamSpec {
                id: "K101".into(),
                start_m: [0.0, 0.0],
                end_m: [6.0, 0.0],
                width_m: 0.30,
                height_cm: Some(60.0),
                layer: None,
            }],
            slabs: vec![],
            slab_openings: vec![],
            trim_beams_at_supports: true,
            include_beam_centerlines: true,
            include_hatch: true,
            hatch_pattern: "ANSI31".into(),
            hatch_scale: 0.35,
            tag_text_height_m: 0.25,
        }),
        "MCP-X7-2",
    )
    .await;
    assert_eq!(plan["readback_verified"], true);
    assert_eq!(plan["analytical_summary"]["trimmed_beam_count"], 1);

    let fnd = run(
        Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(
            FoundationAndFootingPlanDraftRequest {
                isolated_footings: vec![IsolatedFootingSpec {
                    id: "T101".into(),
                    center_m: [0.0, 0.0],
                    footing_lx_m: 2.0,
                    footing_ly_m: 2.0,
                    footing_depth_cm: Some(50.0),
                    pedestal_bx_m: Some(0.5),
                    pedestal_hy_m: Some(0.5),
                    blinding_offset_m: 0.1,
                    rotation_deg: 0.0,
                    include_dimensions: true,
                }],
                strip_footings: vec![],
                pile_caps: vec![],
                tag_text_height_m: 0.25,
            },
        ),
        "MCP-X7-3",
    )
    .await;
    assert_eq!(fnd["readback_verified"], true);

    let rebar = run(
        Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(
            RebarAnnotationAndBarScheduleRequest {
                items: vec![RebarItemSpec {
                    bar_mark: "12".into(),
                    bar_kind: Some("longitudinal".into()),
                    diameter_mm: 16,
                    count: 8,
                    spacing_cm: None,
                    geometry_points_m: vec![[0.0, 0.0], [4.55, 0.0]],
                    stirrup_box_m: None,
                    hook_length_m: 0.15,
                    cutting_length_m: None,
                    callout_point_m: None,
                }],
                table_insertion_point_m: [10.0, 10.0],
                table_title: None,
                steel_density_kg_m3: 7850.0,
                text_height_m: 0.25,
                section_dot_visual_scale: 1.5,
            },
        ),
        "MCP-X7-4",
    )
    .await;
    assert_eq!(rebar["readback_verified"], true);
    assert!(
        rebar["analytical_summary"]["grand_total_steel_mass_kg"]
            .as_f64()
            .unwrap()
            > 60.0
    );

    let mut attrs = BTreeMap::new();
    attrs.insert("PROJECT_NAME".into(), "CEMP".into());
    attrs.insert("SHEET_NO".into(), "S-101".into());
    attrs.insert("SHEET_TITLE".into(), "FRAMING_PLAN".into());
    attrs.insert("SCALE".into(), "1:50".into());
    let sheet = run(
        Civil2dWorkflowRequest::StructuralSheetCompose(StructuralSheetComposeRequest {
            origin_m: [-2.0, -2.0],
            sheet_size: "ISO_A1".into(),
            orientation: "landscape".into(),
            drawing_scale: 50.0,
            titleblock_attributes: attrs,
            revisions: vec![],
            general_notes: vec!["C30/37 concrete.".into()],
            bootstrap_standard_layers: true,
            include_layer_legend: true,
            sheet_layer: None,
        }),
        "MCP-X7-5",
    )
    .await;
    assert_eq!(sheet["readback_verified"], true);
}

#[tokio::test]
async fn pr10_dynamic_block_3d_solid_validation_and_drawing_set_preflight_apply() {
    ensure_test_signing_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    // 1. Catalog exposes cemp_autocad_drawing_set_preview/apply & PR-10 operations
    let server = CempServer::new(ws.to_path_buf());
    assert_eq!(server.catalog().len(), 117);
    let blk_meta = server
        .catalog()
        .iter()
        .find(|m| m.tool_name == "cemp_autocad_block_xref_preview")
        .unwrap();
    assert!(blk_meta
        .operations
        .iter()
        .any(|o| o.operation_id == "autocad.block_xref.preview.set_dynamic_block_property"));
    let edit_meta = server
        .catalog()
        .iter()
        .find(|m| m.tool_name == "cemp_autocad_edit_preview")
        .unwrap();
    assert!(edit_meta
        .operations
        .iter()
        .any(|o| o.operation_id == "autocad.edit.preview.create_extruded_solid_3d"));

    // 2. PR-10 fast validation guards for set_dynamic_block_property and create_extruded_solid_3d
    let bad_dyn_err = handle_autocad_block_xref_preview_with_slot(
        ws,
        &server.autocad_runtime,
        &AutocadBlockXrefPreviewParams {
            instance_id: None,
            document_id: Some("doc-sim".into()),
            project_id: None,
            project_revision: None,
            operations: vec![AutocadBlockXrefOpParams {
                op: "set_dynamic_block_property".into(),
                dynamic_property_updates: Some(vec![AutocadDynamicBlockPropertyUpdateParams {
                    handle: "2A4".into(),
                    property_name: "DoorWidth".into(),
                    value: json!(true),
                    expected_unit_type: Some("Distance".into()),
                }]),
                ..Default::default()
            }],
        },
    )
    .await
    .unwrap_err();
    assert!(
        bad_dyn_err.contains("ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH"),
        "expected dynamic property type rejection, got: {bad_dyn_err}"
    );

    let bad_solid_err = cemp_mcp::tools_cad_h3::handle_autocad_edit_preview_with_slot(
        ws,
        &server.autocad_runtime,
        &AutocadEditPreviewParams {
            instance_id: None,
            document_id: Some("doc-sim".into()),
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![AutocadEditOpParams {
                op: "create_extruded_solid_3d".into(),
                layer: Some("S-FOOTING".into()),
                coordinate_system: Some("LOCAL".into()),
                extrusion_height: Some(0.6),
                points: Some(vec![vec![0.0, 0.0], vec![2.0, 0.0], vec![2.0, 2.0]]),
                ..Default::default()
            }],
        },
    )
    .await
    .unwrap_err();
    assert!(
        bad_solid_err.contains("ERR_INVALID_COORDINATE_SYSTEM"),
        "expected coordinate system rejection, got: {bad_solid_err}"
    );

    // 3. Multi-DWG drawing-set preflight: bounds enforcement + valid preflight + stale digest guard
    let too_many_err = handle_autocad_drawing_set_preview_with_slot(
        ws,
        &server.autocad_runtime,
        &AutocadDrawingSetPreviewParams {
            drawing_paths: vec!["a.dwg".into(), "b.dwg".into(), "c.dwg".into()],
            max_drawings: Some(2),
            layout_names: None,
            output_directory: "plots".into(),
            merge_into_single_pdf_path: None,
            stylesheet_ctb: None,
            overwrite: Some(true),
            unit_override: None,
            project_id: None,
            project_revision: None,
        },
    )
    .await
    .unwrap_err();
    assert!(too_many_err.contains("ERR_DRAWING_SET_LIMIT_EXCEEDED"));

    // Create two synthetic DWG files (valid AC1032 header bytes) inside workspace
    std::fs::create_dir_all(ws.join("drawings")).unwrap();
    std::fs::write(
        ws.join("drawings/sheet1.dwg"),
        b"AC1032\x00\x00\x00\x00stub1",
    )
    .unwrap();
    std::fs::write(
        ws.join("drawings/sheet2.dwg"),
        b"AC1032\x00\x00\x00\x00stub2",
    )
    .unwrap();

    let preview = handle_autocad_drawing_set_preview_with_slot(
        ws,
        &server.autocad_runtime,
        &AutocadDrawingSetPreviewParams {
            drawing_paths: vec!["drawings/sheet1.dwg".into(), "drawings/sheet2.dwg".into()],
            max_drawings: Some(10),
            layout_names: None,
            output_directory: "plots".into(),
            merge_into_single_pdf_path: Some("plots/combined_set.pdf".into()),
            stylesheet_ctb: None,
            overwrite: Some(true),
            unit_override: None,
            project_id: Some("proj-pr10".into()),
            project_revision: Some("1".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(preview["drawing_count"], 2);
    assert_eq!(preview["items"][0]["header_version"], "AC1032");
    let token = preview["preview_token"].as_str().unwrap().to_string();
    let mut sha_map = std::collections::BTreeMap::new();
    for (k, v) in preview["expected_drawing_set_sha256s"].as_object().unwrap() {
        sha_map.insert(k.clone(), v.as_str().unwrap().to_string());
    }

    // Mutate sheet1 on disk after preview -> apply must reject with STALE_DRAWING_SET
    std::fs::write(
        ws.join("drawings/sheet1.dwg"),
        b"AC1032\x00\x00\x00\x00modified",
    )
    .unwrap();
    let stale_err = handle_autocad_drawing_set_apply_with_slot(
        ws,
        &server.autocad_runtime,
        &AutocadDrawingSetApplyParams {
            drawing_paths: vec!["drawings/sheet1.dwg".into(), "drawings/sheet2.dwg".into()],
            max_drawings: Some(10),
            layout_names: None,
            output_directory: "plots".into(),
            merge_into_single_pdf_path: Some("plots/combined_set.pdf".into()),
            stylesheet_ctb: None,
            overwrite: Some(true),
            unit_override: None,
            project_id: Some("proj-pr10".into()),
            project_revision: Some("1".into()),
            expected_drawing_set_sha256s: sha_map,
            preview_token: token,
            approved: true,
            approval_reference: "PR10-CHECK-1".into(),
        },
    )
    .await
    .unwrap_err();
    assert!(
        stale_err.contains("STALE_DRAWING_SET"),
        "expected STALE_DRAWING_SET, got: {stale_err}"
    );
}
