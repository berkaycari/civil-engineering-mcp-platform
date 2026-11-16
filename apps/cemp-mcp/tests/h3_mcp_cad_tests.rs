use cemp_mcp::tools_cad_h3::{
    handle_dxf_batch_apply, handle_dxf_batch_preview, handle_dxf_blocks_and_text_inspect,
    handle_dxf_query_entities, DxfBatchApplyParams, DxfBatchPreviewParams, DxfBlocksAndTextParams,
    DxfQueryEntitiesParams,
};
use cemp_mcp::workers::autocad::{
    autocad_capabilities, autocad_m5_capabilities, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
    CAP_AUTOCAD_DOCUMENT_APPLY, CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY,
    CAP_AUTOCAD_DRAWING_EDIT_PREVIEW, CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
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
    assert_eq!(all_caps.len(), 12);
    for cap_id in [
        CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
        CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        CAP_AUTOCAD_DOCUMENT_PREVIEW,
        CAP_AUTOCAD_DOCUMENT_APPLY,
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
