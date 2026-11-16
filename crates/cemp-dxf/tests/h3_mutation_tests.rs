use cemp_dxf::{
    apply_dxf_batch, preview_dxf_batch, query_dxf_entities, DxfBatchApplyRequest,
    DxfBatchPreviewRequest, DxfCadEntityKind, DxfDimensionSubtype, DxfError, DxfMutationOp,
    DxfQueryRequest, DxfVertex2D,
};
use std::collections::BTreeMap;
use std::sync::Once;
use tempfile::tempdir;

fn ensure_test_key() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[cfg(debug_assertions)]
        cemp_project::security::set_test_approval_signing_key(Some(vec![0x5Au8; 32])).unwrap();
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp_test_approval_secret_key_32_bytes_long!",
        );
    });
}

fn write_base_dxf(dir: &std::path::Path) -> std::path::PathBuf {
    let p = dir.join("base.dxf");
    let content = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nCOL_SYM\n70\n2\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nCIRCLE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n0.2\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n100\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n0.0\n31\n0.0\n\
0\nCIRCLE\n5\n101\n8\n0\n10\n5.0\n20\n5.0\n30\n0.0\n40\n2.0\n\
0\nHATCH\n5\n102\n8\n0\n2\nANSI31\n70\n0\n71\n1\n91\n0\n\
0\nMULTILEADER\n5\n103\n8\n0\n302\nRETAIN ME\n\
0\nENDSEC\n\
0\nEOF\n";
    std::fs::write(&p, content).unwrap();
    p
}

#[test]
fn h3_3_all_mutation_ops_preview_apply_readback_and_preserve_hatch_and_unsupported() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = write_base_dxf(ws);

    let ops = vec![
        DxfMutationOp::CreateLayer {
            name: "STRUCT".into(),
            color_index: Some(1),
            linetype: Some("CONTINUOUS".into()),
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        DxfMutationOp::Move {
            handles: vec!["100".into()],
            delta_m: [1.0, 2.0, 0.5],
        },
        DxfMutationOp::Copy {
            handles: vec!["100".into()],
            delta_m: [0.0, 3.0, 0.0],
            target_layer: Some("STRUCT".into()),
        },
        DxfMutationOp::Rotate {
            handles: vec!["100".into()],
            base_point_m: [1.0, 2.0, 0.5],
            angle_deg: 90.0,
        },
        DxfMutationOp::Scale {
            handles: vec!["101".into()],
            base_point_m: [5.0, 5.0, 0.0],
            factor: 1.5,
        },
        DxfMutationOp::Mirror {
            handles: vec!["100".into()],
            axis_p1_m: [0.0, 0.0, 0.0],
            axis_p2_m: [0.0, 10.0, 0.0],
            erase_source: false,
        },
        DxfMutationOp::Offset {
            handles: vec!["101".into()],
            distance_m: 1.0,
            side_point_m: None,
        },
        DxfMutationOp::SetProperties {
            handles: vec!["101".into()],
            target_layer: Some("STRUCT".into()),
            color_index: Some(3),
        },
        DxfMutationOp::InsertBlock {
            block_name: "COL_SYM".into(),
            insertion_point_m: [2.0, 2.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation_deg: 45.0,
            layer: "STRUCT".into(),
            attributes: BTreeMap::from([("TAG".into(), "C1".into())]),
        },
        DxfMutationOp::CreateText {
            value: "BEAM B1".into(),
            location_m: [3.0, 4.0, 0.0],
            height_m: 0.25,
            rotation_deg: 0.0,
            layer: "STRUCT".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateDimension {
            subtype: DxfDimensionSubtype::LinearOrAligned,
            point1_m: [0.0, 0.0, 0.0],
            point2_m: [6.0, 0.0, 0.0],
            text_mid_point_m: [3.0, 0.5, 0.0],
            layer: "STRUCT".into(),
            dim_style: None,
            override_text: None,
        },
        DxfMutationOp::CreateLwPolyline {
            vertices: vec![
                DxfVertex2D {
                    x_m: 0.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 4.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 4.0,
                    y_m: 4.0,
                    bulge: 0.0,
                },
            ],
            is_closed: true,
            layer: "STRUCT".into(),
            elevation_m: 0.0,
            color_index: Some(5),
        },
    ];

    let preview = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: Some("PROJ-H3".into()),
            project_revision: Some(7),
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    assert!(preview.globally_atomic);
    assert_eq!(preview.planned_chunk_count, 1);

    let report = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: Some("PROJ-H3".into()),
            project_revision: Some(7),
            chunk_size: None,
            expected_source_fingerprint: preview.source_fingerprint.clone(),
            preview_token: preview.preview_token.clone(),
            approved: true,
            approval_reference: "ENG-H3-001".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops.clone(),
        },
    )
    .unwrap();

    assert_eq!(report.transaction_state, "committed");
    assert!(report.readback_verified);
    assert_eq!(report.preserved_raw_entities_count, 2);

    // Nonce replay must be rejected cleanly
    let replay_err = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: Some("PROJ-H3".into()),
            project_revision: Some(7),
            chunk_size: None,
            expected_source_fingerprint: report.final_fingerprint.clone().unwrap(),
            preview_token: preview.preview_token,
            approved: true,
            approval_reference: "ENG-H3-001".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap_err();
    assert!(matches!(replay_err, DxfError::MutationError(_)));

    // Readback confirms created TEXT, DIMENSION, INSERT, LWPOLYLINE, offset CIRCLE,
    // scaled CIRCLE (radius 2.0 * 1.5 = 3.0 m), and untouched HATCH + MULTILEADER preserved!
    let queried = query_dxf_entities(&dxf_path, &DxfQueryRequest::default()).unwrap();
    assert_eq!(queried.counts_by_type.get("HATCH"), Some(&1));
    assert_eq!(queried.counts_by_type.get("MULTILEADER"), Some(&1));
    assert_eq!(queried.counts_by_type.get("TEXT"), Some(&1));
    assert_eq!(queried.counts_by_type.get("DIMENSION"), Some(&1));
    assert_eq!(queried.counts_by_type.get("INSERT"), Some(&1));
    assert_eq!(queried.counts_by_type.get("LWPOLYLINE"), Some(&1));

    let circle_101 = queried
        .entities
        .iter()
        .find(|e| e.handle.as_deref() == Some("101"))
        .unwrap();
    assert_eq!(circle_101.layer, "STRUCT");
    match &circle_101.kind {
        DxfCadEntityKind::Circle { radius_m, .. } => assert!((*radius_m - 3.0).abs() < 1e-6),
        other => panic!("expected scaled Circle, got {other:?}"),
    }
}

#[test]
fn h3_3_chunked_batch_over_1000_ops_commits_and_reports_partial_failure_honestly() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = write_base_dxf(ws);

    // Build 1,250 operations across chunks of 500 -> 3 chunks!
    let ops: Vec<DxfMutationOp> = (0..1_250usize)
        .map(|i| DxfMutationOp::CreateLine {
            start_m: [i as f64, 0.0, 0.0],
            end_m: [i as f64, 1.0, 0.0],
            layer: "GRID".into(),
            color_index: None,
        })
        .collect();

    let preview = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(500),
            operations: ops.clone(),
        },
    )
    .unwrap();
    assert!(!preview.globally_atomic);
    assert_eq!(preview.planned_chunk_count, 3);

    // Inject failure on chunk 1 (after chunk 0 committed): must report partial_chunk_failure honestly!
    let partial_report = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(500),
            expected_source_fingerprint: preview.source_fingerprint.clone(),
            preview_token: preview.preview_token,
            approved: true,
            approval_reference: "ENG-H3-PARTIAL".into(),
            output_path: None,
            fail_on_chunk_index: Some(1),
            operations: ops.clone(),
        },
    )
    .unwrap();

    assert!(!partial_report.globally_atomic);
    assert_eq!(partial_report.transaction_state, "partial_chunk_failure");
    assert!(partial_report.reconciliation_required);
    assert_eq!(partial_report.chunks.len(), 2);
    assert_eq!(partial_report.chunks[0].status, "committed");
    assert!(partial_report.chunks[0].committed_to_disk);
    assert_eq!(partial_report.chunks[0].created_handles.len(), 500);
    assert_eq!(partial_report.chunks[1].status, "rolled_back");
    assert!(!partial_report.chunks[1].committed_to_disk);

    // Now preview fresh state and execute full remaining 1,250 ops across all 3 chunks cleanly
    let preview_full = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(500),
            operations: ops.clone(),
        },
    )
    .unwrap();
    let full_report = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(500),
            expected_source_fingerprint: preview_full.source_fingerprint,
            preview_token: preview_full.preview_token,
            approved: true,
            approval_reference: "ENG-H3-FULL".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert_eq!(full_report.transaction_state, "committed");
    assert!(full_report.readback_verified);
    assert_eq!(full_report.chunk_count, 3);
    assert_eq!(full_report.created_handles.len(), 1_250);
}

#[test]
fn h3_3_rejects_stale_source_nan_values_and_unapproved_requests() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = write_base_dxf(ws);

    // Reject NaN coordinates during preview
    let nan_err = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::CreateLine {
                start_m: [f64::NAN, 0.0, 0.0],
                end_m: [1.0, 0.0, 0.0],
                layer: "0".into(),
                color_index: None,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(nan_err, DxfError::MutationError(_)));

    // Valid preview
    let valid_ops = vec![DxfMutationOp::Erase {
        handles: vec!["100".into()],
    }];
    let preview = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: valid_ops.clone(),
        },
    )
    .unwrap();

    // Unapproved apply must fail closed
    let unapproved = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: preview.source_fingerprint.clone(),
            preview_token: preview.preview_token.clone(),
            approved: false,
            approval_reference: "REF".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: valid_ops.clone(),
        },
    )
    .unwrap_err();
    assert!(matches!(unapproved, DxfError::MutationError(_)));

    // Mutate file externally -> stale fingerprint error
    let mut txt = std::fs::read_to_string(&dxf_path).unwrap();
    txt.push('\n');
    std::fs::write(&dxf_path, txt).unwrap();

    let stale = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: preview.source_fingerprint,
            preview_token: preview.preview_token,
            approved: true,
            approval_reference: "REF".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: valid_ops,
        },
    )
    .unwrap_err();
    assert!(matches!(stale, DxfError::StaleDrawingRevision { .. }));
}
