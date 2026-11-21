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
            lineweight: None,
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

#[test]
fn h3_cf3_preserves_unsupported_entities_in_blocks_and_entities_and_blocks_binary() {
    ensure_test_key();
    use cemp_dxf::{
        classify_dxf_entity, load_dxf_document, scan_raw_dxf_bytes, DxfEntitySupportClass,
    };

    // 1. Explicit support classification must NOT confuse parser recognition with full handling
    assert_eq!(
        classify_dxf_entity("LINE", true),
        DxfEntitySupportClass::FullyStructured
    );
    assert_eq!(
        classify_dxf_entity("HATCH", true),
        DxfEntitySupportClass::StructuredWithRawSupplement
    );
    assert_eq!(
        classify_dxf_entity("3DSOLID", true),
        DxfEntitySupportClass::UnsupportedRawPreserved
    );
    assert_eq!(
        classify_dxf_entity("ACAD_PROXY_ENTITY", true),
        DxfEntitySupportClass::UnsupportedRawPreserved
    );
    assert_eq!(
        classify_dxf_entity("MULTILEADER", true),
        DxfEntitySupportClass::UnsupportedRawPreserved
    );
    assert_eq!(
        classify_dxf_entity("LINE", false),
        DxfEntitySupportClass::UnsupportedMutationBlocking
    );

    // 2. Binary DXF must fail closed (never appear as empty valid ASCII scan)
    let mut binary_bytes = b"AutoCAD Binary DXF\r\n\x1a\0".to_vec();
    binary_bytes.extend_from_slice(&[0u8; 32]);
    let bin_scan = scan_raw_dxf_bytes(&binary_bytes);
    assert!(!bin_scan.is_ascii && bin_scan.is_binary);
    assert!(!bin_scan.preservation.mutation_eligible);
    assert!(!bin_scan.preservation.lossless);
    assert!(bin_scan.preservation.unsupported_blocking_count > 0);

    let dir = tempdir().unwrap();
    let ws = dir.path();
    let bin_path = ws.join("binary_sample.dxf");
    std::fs::write(&bin_path, &binary_bytes).unwrap();
    let bin_err = preview_dxf_batch(
        &bin_path,
        &DxfBatchPreviewRequest {
            unit_override: Some(cemp_dxf::units::DxfDrawingUnits::Meters),
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::CreateLine {
                start_m: [0.0, 0.0, 0.0],
                end_m: [1.0, 0.0, 0.0],
                layer: "0".into(),
                color_index: None,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(bin_err, DxfError::MutationError(_)));
    assert_eq!(std::fs::read(&bin_path).unwrap(), binary_bytes);

    // 3. Rich ASCII fixture covering model-space & block-space (nested + multiple + 3DSOLID +
    //    ACAD_PROXY_ENTITY + MULTILEADER + interleaved supported + handles + 330 owner refs)
    let dxf_path = ws.join("preserve_blocks_and_model.dxf");
    let fixture = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nINNER_BLK\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n5\nB1\n330\n1F\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n1.0\n21\n0.0\n31\n0.0\n\
0\n3DSOLID\n5\nB2\n330\n1F\n8\n0\n1\nACIS_INNER_PAYLOAD\n\
0\nENDBLK\n\
0\nBLOCK\n8\n0\n2\nOUTER_BLK\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nINSERT\n5\nB3\n330\n2F\n8\n0\n2\nINNER_BLK\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nMULTILEADER\n5\nB4\n330\n2F\n8\n0\n302\nBLOCK_ML_KEEP\n\
0\nACAD_PROXY_ENTITY\n5\nB5\n330\n2F\n8\n0\n310\nAABBCCDD\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\nE1\n330\n10\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n\
0\n3DSOLID\n5\nE2\n330\n10\n8\n0\n1\nACIS_MODEL_PAYLOAD\n\
0\nINSERT\n5\nE3\n330\n10\n8\n0\n2\nOUTER_BLK\n10\n2.0\n20\n2.0\n30\n0.0\n\
0\nACAD_PROXY_ENTITY\n5\nE4\n330\n10\n8\n0\n310\n11223344\n\
0\nMULTILEADER\n5\nE5\n330\n10\n8\n0\n302\nMODEL_ML_KEEP\n\
0\nENDSEC\n\
0\nEOF\n";
    std::fs::write(&dxf_path, fixture).unwrap();

    let ops = vec![DxfMutationOp::CreateLine {
        start_m: [0.0, 1.0, 0.0],
        end_m: [5.0, 1.0, 0.0],
        layer: "0".into(),
        color_index: Some(1),
    }];
    let preview = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    assert!(preview.preservation.lossless);
    assert!(preview.preservation.mutation_eligible);
    assert_eq!(preview.preserved_raw_entities_count, 6);

    let out_path = ws.join("preserve_out.dxf");
    let report = apply_dxf_batch(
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
            approval_reference: "CF3-ROUNDTRIP".into(),
            output_path: Some(out_path.to_string_lossy().into_owned()),
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert!(report.readback_verified);
    assert_eq!(report.preserved_raw_entities_count, 6);

    // Reopen saved DXF and verify model-space & block-space unsupported entities survived with ZERO duplicates
    let reloaded = load_dxf_document(&out_path).unwrap();
    assert_eq!(reloaded.raw_scan.model_unsupported.len(), 3);
    let inner_unsup = reloaded
        .raw_scan
        .block_unsupported
        .get("INNER_BLK")
        .unwrap_or_else(|| {
            panic!(
                "missing INNER_BLK in block_unsupported={:?}; model_unsupported={:?}\nDXF:\n{}",
                reloaded.raw_scan.block_unsupported,
                reloaded.raw_scan.model_unsupported,
                std::fs::read_to_string(&out_path).unwrap()
            )
        });
    assert_eq!(inner_unsup.len(), 1);
    assert_eq!(inner_unsup[0].entity_type, "3DSOLID");
    assert_eq!(inner_unsup[0].owner_handle.as_deref(), Some("1F"));

    let outer_unsup = reloaded
        .raw_scan
        .block_unsupported
        .get("OUTER_BLK")
        .unwrap();
    assert_eq!(outer_unsup.len(), 2);
    assert_eq!(outer_unsup[0].entity_type, "MULTILEADER");
    assert_eq!(outer_unsup[1].entity_type, "ACAD_PROXY_ENTITY");
    assert_eq!(outer_unsup[1].owner_handle.as_deref(), Some("2F"));

    // Verify block entities were NOT leaked into model space or duplicated
    let queried = query_dxf_entities(&out_path, &DxfQueryRequest::default()).unwrap();
    let solid_count = queried
        .entities
        .iter()
        .filter(|e| e.entity_type == "3DSOLID")
        .count();
    assert_eq!(
        solid_count, 1,
        "only model-space 3DSOLID must appear in model query (no block leak, no duplicate)"
    );
}

#[test]
fn h3_cf4_complete_layer_property_mutation_and_validation() {
    ensure_test_key();
    use cemp_dxf::{inspect_dxf_blocks_and_text, DxfBlocksAndTextRequest};

    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = ws.join("layers.dxf");
    let fixture = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n\
0\nTABLE\n2\nLTYPE\n70\n2\n\
0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0.0\n\
0\nLTYPE\n2\nDASHED\n70\n0\n3\nDashed\n72\n65\n73\n2\n40\n0.75\n49\n0.5\n49\n-0.25\n\
0\nENDTAB\n\
0\nTABLE\n2\nLAYER\n70\n2\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nLAYER\n2\nEXIST\n70\n16\n62\n4\n6\nCONTINUOUS\n370\n25\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n";
    std::fs::write(&dxf_path, fixture).unwrap();

    // Reject invalid lineweight and missing linetype (never substitute CONTINUOUS)
    let bad_lw = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::CreateLayer {
                name: "BAD".into(),
                color_index: Some(1),
                linetype: None,
                lineweight: Some(777),
                is_frozen: false,
                is_locked: false,
                is_on: true,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(bad_lw, DxfError::MutationError(_)));

    let missing_lt = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::SetLayerProperties {
                name: "EXIST".into(),
                color_index: None,
                linetype: Some("NONEXISTENT_LT".into()),
                lineweight: None,
                is_frozen: None,
                is_locked: None,
                is_off: None,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(missing_lt, DxfError::MutationError(_)));

    // Create full layer + independent partial updates on EXIST (preserving unrelated bit 16)
    let ops = vec![
        DxfMutationOp::CreateLayer {
            name: "FULL_NEW".into(),
            color_index: Some(2),
            linetype: Some("DASHED".into()),
            lineweight: Some(50),
            is_frozen: true,
            is_locked: true,
            is_on: false,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: Some(5),
            linetype: None,
            lineweight: None,
            is_frozen: None,
            is_locked: None,
            is_off: None,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: None,
            linetype: Some("DASHED".into()),
            lineweight: None,
            is_frozen: None,
            is_locked: None,
            is_off: None,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: None,
            linetype: None,
            lineweight: Some(35),
            is_frozen: None,
            is_locked: None,
            is_off: None,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: None,
            linetype: None,
            lineweight: None,
            is_frozen: Some(true),
            is_locked: None,
            is_off: None,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: None,
            linetype: None,
            lineweight: None,
            is_frozen: None,
            is_locked: Some(true),
            is_off: None,
        },
        DxfMutationOp::SetLayerProperties {
            name: "EXIST".into(),
            color_index: None,
            linetype: None,
            lineweight: None,
            is_frozen: None,
            is_locked: None,
            is_off: Some(true),
        },
    ];

    let preview = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();

    let out_path = ws.join("layers_out.dxf");
    let apply_req = DxfBatchApplyRequest {
        unit_override: None,
        project_id: None,
        project_revision: None,
        chunk_size: None,
        expected_source_fingerprint: preview.source_fingerprint,
        preview_token: preview.preview_token,
        approved: true,
        approval_reference: "CF4-LAYER-TEST".into(),
        output_path: Some(out_path.to_string_lossy().into_owned()),
        fail_on_chunk_index: None,
        operations: ops,
    };
    let report = apply_dxf_batch(&dxf_path, Some(ws), &apply_req).unwrap();
    assert!(report.readback_verified);

    // Nonce replay must fail closed
    assert!(apply_dxf_batch(&dxf_path, Some(ws), &apply_req).is_err());

    let reloaded = cemp_dxf::load_dxf_document(&out_path).unwrap();
    let exist_meta = reloaded.raw_scan.layer_flags.get("EXIST").unwrap();
    assert_eq!(exist_meta.flags, 16 | 1 | 4);
    assert_eq!(exist_meta.lineweight_raw, Some(35));

    let layers_rep = inspect_dxf_blocks_and_text(
        &out_path,
        &DxfBlocksAndTextRequest {
            include_block_entities: false,
            ..Default::default()
        },
    )
    .unwrap();
    let full_new = layers_rep
        .layers
        .iter()
        .find(|l| l.name == "FULL_NEW")
        .unwrap();
    assert_eq!(full_new.color_index, Some(2));
    assert_eq!(full_new.linetype, "DASHED");
    assert_eq!(full_new.lineweight, "50");
    assert!(full_new.is_frozen);
    assert!(full_new.is_locked);
    assert!(!full_new.is_on);

    let exist = layers_rep
        .layers
        .iter()
        .find(|l| l.name == "EXIST")
        .unwrap();
    assert_eq!(exist.color_index, Some(5));
    assert_eq!(exist.linetype, "DASHED");
    assert_eq!(exist.lineweight, "35");
    assert!(exist.is_frozen);
    assert!(exist.is_locked);
    assert!(!exist.is_on);
}

#[test]
fn h3_cf7_d_preserves_interleaved_raw_entity_ordering_across_mutations_and_round_trips() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();

    // 1-9, 11-12. Interleaved modelspace + two ordered blocks with leading, adjacent, middle, and trailing raw entities
    let dxf_path = ws.join("interleaved_order.dxf");
    let fixture = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nBLK_A\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n5\nA1\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n1.0\n21\n0.0\n31\n0.0\n\
0\nHATCH\n5\nA2\n8\n0\n2\nSOLID\n70\n1\n71\n0\n91\n0\n\
0\nCIRCLE\n5\nA3\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n0.5\n\
0\n3DSOLID\n5\nA4\n8\n0\n1\nACIS_A\n\
0\nMULTILEADER\n5\nA5\n8\n0\n302\nML_A\n\
0\nENDBLK\n\
0\nBLOCK\n8\n0\n2\nBLK_B\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nACAD_PROXY_ENTITY\n5\nB10\n8\n0\n310\nAABB\n\
0\nARC\n5\nB11\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n1.0\n50\n0.0\n51\n90.0\n\
0\nWIPEOUT\n5\nB12\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nWIPEOUT\n5\nE100\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n5\nE101\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n4.0\n21\n0.0\n31\n0.0\n\
0\nHATCH\n5\nE102\n8\n0\n2\nANSI31\n70\n0\n71\n1\n91\n0\n\
0\n3DSOLID\n5\nE103\n8\n0\n1\nSOLID_PAYLOAD\n\
0\nMULTILEADER\n5\nE104\n8\n0\n302\nADJ_ML\n\
0\nLINE\n5\nE105\n8\n0\n10\n1.0\n20\n1.0\n30\n0.0\n11\n3.0\n21\n1.0\n31\n0.0\n\
0\nACAD_PROXY_ENTITY\n5\nE106\n8\n0\n310\nDEADBEEF\n\
0\nCIRCLE\n5\nE107\n8\n0\n10\n5.0\n20\n5.0\n30\n0.0\n40\n2.0\n\
0\nLEADER\n5\nE108\n8\n0\n10\n2.0\n20\n2.0\n30\n0.0\n\
0\nENDSEC\n\
0\nEOF\n";
    std::fs::write(&dxf_path, fixture).unwrap();

    // Verify scan neighbor handles and sequence indices
    let pre_doc = cemp_dxf::load_dxf_document(&dxf_path).unwrap();
    assert!(pre_doc.raw_scan.preservation.order_preserved);
    assert_eq!(pre_doc.raw_scan.model_entity_order.len(), 9);
    let h102 = &pre_doc.raw_scan.model_hatches[0];
    assert_eq!(h102.sequence_index, 2);
    assert_eq!(h102.prev_entity_handle.as_deref(), Some("E101"));
    assert_eq!(h102.next_entity_handle.as_deref(), Some("E103"));

    // Batch 1: move adjacent LINE E105, move LINE E101, erase E107 (CIRCLE), erase raw E103 (3DSOLID), add new LINE
    let ops1 = vec![
        DxfMutationOp::Move {
            handles: vec!["E101".into(), "E105".into()],
            delta_m: [10.0, 0.0, 0.0],
        },
        DxfMutationOp::Erase {
            handles: vec!["E107".into(), "E103".into()],
        },
        DxfMutationOp::CreateLine {
            start_m: [0.0, 10.0, 0.0],
            end_m: [5.0, 10.0, 0.0],
            layer: "0".into(),
            color_index: None,
        },
    ];
    let p1 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops1.clone(),
        },
    )
    .unwrap();
    let r1 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p1.source_fingerprint,
            preview_token: p1.preview_token,
            approved: true,
            approval_reference: "CF7D-BATCH-1".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops1,
        },
    )
    .unwrap();
    assert!(r1.readback_verified, "r1 failed: {r1:?}");
    assert!(r1.preservation.order_preserved);

    // Batch 2 (multi-round-trip chained): add another line and scale remaining surviving handles
    let created_from_1 = r1.created_handles[0].clone();
    let ops2 = vec![
        DxfMutationOp::Move {
            handles: vec![created_from_1.clone()],
            delta_m: [0.0, 2.0, 0.0],
        },
        DxfMutationOp::CreateCircle {
            center_m: [20.0, 20.0, 0.0],
            radius_m: 1.0,
            layer: "0".into(),
            color_index: None,
        },
    ];
    let p2 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(1), // force multi-chunk ordering round trip!
            operations: ops2.clone(),
        },
    )
    .unwrap();
    let r2 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: Some(1),
            expected_source_fingerprint: p2.source_fingerprint,
            preview_token: p2.preview_token,
            approved: true,
            approval_reference: "CF7D-BATCH-2".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops2,
        },
    )
    .unwrap();
    assert!(r2.readback_verified);
    assert!(r2.preservation.order_preserved);

    let after_doc = cemp_dxf::load_dxf_document(&dxf_path).unwrap();
    let model_seq: Vec<(&str, Option<&str>)> = after_doc
        .raw_scan
        .model_entity_order
        .iter()
        .map(|t| (t.entity_type.as_str(), t.handle.as_deref()))
        .collect();
    assert_eq!(
        &model_seq[..7],
        &[
            ("WIPEOUT", Some("E100")),
            ("LINE", Some("E101")),
            ("HATCH", Some("E102")),
            ("MULTILEADER", Some("E104")),
            ("LINE", Some("E105")),
            ("ACAD_PROXY_ENTITY", Some("E106")),
            ("LEADER", Some("E108")),
        ],
        "Exact interleaved modelspace order (leading, adjacent, moved adjacent, erased skipped, trailing) must survive chained round trips"
    );
    assert_eq!(after_doc.raw_scan.model_entity_order.len(), 9); // 7 surviving + 2 newly created at end

    // Block sequences preserved in both independent blocks
    let blk_a: Vec<(&str, Option<&str>)> = after_doc.raw_scan.block_entity_order["BLK_A"]
        .iter()
        .map(|t| (t.entity_type.as_str(), t.handle.as_deref()))
        .collect();
    assert_eq!(blk_a[0].0, "LINE");
    assert_eq!(blk_a[1], ("HATCH", Some("A2")));
    assert_eq!(blk_a[2].0, "CIRCLE");
    assert_eq!(blk_a[3], ("3DSOLID", Some("A4")));
    assert_eq!(blk_a[4], ("MULTILEADER", Some("A5")));

    let blk_b: Vec<(&str, Option<&str>)> = after_doc.raw_scan.block_entity_order["BLK_B"]
        .iter()
        .map(|t| (t.entity_type.as_str(), t.handle.as_deref()))
        .collect();
    assert_eq!(blk_b[0], ("ACAD_PROXY_ENTITY", Some("B10")));
    assert_eq!(blk_b[1].0, "ARC");
    assert_eq!(blk_b[2], ("WIPEOUT", Some("B12")));

    // 10. Fail closed when handle-less raw-preserved entity exists and Erase / Mirror(erase_source=true) is requested
    let no_handle_dxf = ws.join("handleless_raw.dxf");
    let handleless_fixture = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n900\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n2.0\n21\n0.0\n31\n0.0\n\
0\nWIPEOUT\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n5\n902\n8\n0\n10\n3.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n\
0\nENDSEC\n\
0\nEOF\n";
    std::fs::write(&no_handle_dxf, handleless_fixture).unwrap();

    let err_erase = preview_dxf_batch(
        &no_handle_dxf,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::Erase {
                handles: vec!["900".into()],
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(err_erase, DxfError::MutationError(_)));

    let err_mirror_erase = preview_dxf_batch(
        &no_handle_dxf,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::Mirror {
                handles: vec!["900".into()],
                axis_p1_m: [0.0, 0.0, 0.0],
                axis_p2_m: [0.0, 1.0, 0.0],
                erase_source: true,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(err_mirror_erase, DxfError::MutationError(_)));

    // Non-erasing mutation on the handleless-raw drawing still preserves order cleanly!
    let ok_ops = vec![DxfMutationOp::Move {
        handles: vec!["900".into()],
        delta_m: [1.0, 1.0, 0.0],
    }];
    let p_ok = preview_dxf_batch(
        &no_handle_dxf,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ok_ops.clone(),
        },
    )
    .unwrap();
    let r_ok = apply_dxf_batch(
        &no_handle_dxf,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p_ok.source_fingerprint,
            preview_token: p_ok.preview_token,
            approved: true,
            approval_reference: "CF7D-HANDLELESS-MOVE".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ok_ops,
        },
    )
    .unwrap();
    assert!(r_ok.readback_verified && r_ok.preservation.order_preserved);
    let hl_after = cemp_dxf::load_dxf_document(&no_handle_dxf).unwrap();
    let hl_types: Vec<&str> = hl_after
        .raw_scan
        .model_entity_order
        .iter()
        .map(|t| t.entity_type.as_str())
        .collect();
    assert_eq!(hl_types, vec!["LINE", "WIPEOUT", "LINE"]);
}

#[test]
fn cad_x1_creation_geometry_ops_and_region_rejection() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = write_base_dxf(ws);

    // Explicit rejection of create_region_2d on headless DXF backend
    let reg_err = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::CreateRegion2d {
                outer_curve_handles: vec!["101".into()],
                inner_hole_curve_handles: None,
                keep_source_curves: Some(true),
                layer: "0".into(),
                color_index: None,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(reg_err, DxfError::MutationError(_)));
    assert!(reg_err.to_string().contains("LIVE_AUTOCAD_DOTNET"));

    let ops = vec![
        DxfMutationOp::CreatePointOrDivide {
            points_m: Some(vec![[1.0, 2.0, 0.0], [2.0, 3.0, 0.0]]),
            along_curve_handle: None,
            equal_segments: None,
            spacing_m: None,
            block_name: None,
            align_block_to_tangent: None,
            layer: "0".into(),
            color_index: Some(1),
        },
        DxfMutationOp::CreatePointOrDivide {
            points_m: None,
            along_curve_handle: Some("100".into()),
            equal_segments: Some(4),
            spacing_m: None,
            block_name: Some("COL_SYM".into()),
            align_block_to_tangent: Some(true),
            layer: "0".into(),
            color_index: None,
        },
        DxfMutationOp::CreateEllipse {
            center_m: [4.0, 4.0, 0.0],
            major_axis_m: [2.0, 0.0, 0.0],
            radius_ratio: 0.5,
            start_angle_rad: Some(0.0),
            end_angle_rad: Some(std::f64::consts::PI),
            layer: "0".into(),
            color_index: Some(2),
        },
        DxfMutationOp::CreateSpline {
            fit_points_m: Some(vec![[0.0, 8.0, 0.0], [2.0, 9.0, 0.0], [4.0, 8.0, 0.0]]),
            control_points_m: Some(vec![
                [0.0, 8.0, 0.0],
                [1.3, 9.5, 0.0],
                [2.7, 9.5, 0.0],
                [4.0, 8.0, 0.0],
            ]),
            knots: None,
            degree: Some(3),
            is_closed: Some(false),
            start_tangent: None,
            end_tangent: None,
            layer: "0".into(),
            color_index: Some(3),
        },
        DxfMutationOp::CreateRayOrXline {
            sub_kind: "ray".into(),
            base_point_m: [1.0, 1.0, 0.0],
            direction_vector: Some([1.0, 1.0, 0.0]),
            angle_deg: None,
            layer: "0".into(),
            color_index: None,
        },
        DxfMutationOp::CreateRayOrXline {
            sub_kind: "xline".into(),
            base_point_m: [0.0, 0.0, 0.0],
            direction_vector: None,
            angle_deg: Some(45.0),
            layer: "0".into(),
            color_index: None,
        },
        DxfMutationOp::CreateDonutOrSolid2d {
            sub_kind: "donut".into(),
            center_m: Some([12.0, 2.0, 0.0]),
            inner_diameter_m: Some(0.4),
            outer_diameter_m: Some(1.0),
            corners_m: None,
            layer: "0".into(),
            color_index: Some(4),
        },
        DxfMutationOp::CreateDonutOrSolid2d {
            sub_kind: "solid2d".into(),
            center_m: None,
            inner_diameter_m: None,
            outer_diameter_m: None,
            corners_m: Some(vec![
                [20.0, 0.0, 0.0],
                [22.0, 0.0, 0.0],
                [22.0, 1.0, 0.0],
                [20.0, 1.0, 0.0],
            ]),
            layer: "0".into(),
            color_index: Some(5),
        },
        DxfMutationOp::ArrayEntities {
            handles: vec!["100".into()],
            array_kind: "rectangular".into(),
            rows: Some(2),
            columns: Some(2),
            row_spacing_m: Some(10.0),
            column_spacing_m: Some(15.0),
            grid_angle_deg: Some(0.0),
            center_m: None,
            item_count: None,
            fill_angle_deg: None,
            rotate_items: None,
        },
        DxfMutationOp::ArrayEntities {
            handles: vec!["100".into()],
            array_kind: "polar".into(),
            rows: None,
            columns: None,
            row_spacing_m: None,
            column_spacing_m: None,
            grid_angle_deg: None,
            center_m: Some([0.0, 0.0, 0.0]),
            item_count: Some(3),
            fill_angle_deg: Some(180.0),
            rotate_items: Some(true),
        },
    ];

    let prev = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    let rep = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "CAD-X1-CREATE-DXF".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert!(rep.readback_verified);
    assert!(rep.preservation.order_preserved);

    let q = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            unit_override: None,
            expected_drawing_fingerprint: None,
            layer: None,
            layers: None,
            entity_types: None,
            bbox: None,
            handles: None,
            property_filters: None,
            limit: Some(100),
            offset: None,
            ..Default::default()
        },
    )
    .unwrap();
    let types: Vec<&str> = q.entities.iter().map(|e| e.entity_type.as_str()).collect();
    for expected_type in [
        "POINT",
        "INSERT",
        "ELLIPSE",
        "SPLINE",
        "RAY",
        "XLINE",
        "LWPOLYLINE",
        "SOLID",
        "HATCH",
        "MULTILEADER",
    ] {
        assert!(
            types.contains(&expected_type),
            "missing '{expected_type}' in {types:?}"
        );
    }
    let solid = q
        .entities
        .iter()
        .find(|e| e.entity_type == "SOLID")
        .unwrap();
    if let DxfCadEntityKind::Solid2d { corners, .. } = &solid.kind {
        assert_eq!(corners.len(), 4);
        assert!((corners[2].x.value() - 22.0).abs() < 1e-6);
        assert!((corners[2].y.value() - 1.0).abs() < 1e-6);
        assert!((corners[3].x.value() - 20.0).abs() < 1e-6);
    } else {
        panic!("expected Solid2d");
    }
}

#[test]
fn cad_x1_topology_editing_overkill_and_analysis_qa() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = ws.join("topo.dxf");
    let content = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nSYM\n70\n2\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n1.0\n21\n0.0\n31\n0.0\n\
0\nATTDEF\n8\n0\n10\n0.2\n20\n0.2\n30\n0.0\n40\n0.2\n1\nDEFVAL\n3\nTAG?\n2\nMARK\n70\n0\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n200\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n0.0\n31\n0.0\n\
0\nLINE\n5\n201\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n0.0\n21\n10.0\n31\n0.0\n\
0\nLINE\n5\n202\n8\n0\n10\n5.0\n20\n-2.0\n30\n0.0\n11\n5.0\n21\n5.0\n31\n0.0\n\
0\nLINE\n5\n203\n8\n0\n10\n8.0\n20\n1.0\n30\n0.0\n11\n8.0\n21\n4.0\n31\n0.0\n\
0\nLINE\n5\n204\n8\n0\n10\n0.0\n20\n20.0\n30\n0.0\n11\n5.0\n21\n20.0\n31\n0.0\n\
0\nLINE\n5\n205\n8\n0\n10\n0.0\n20\n20.0\n30\n0.0\n11\n5.0\n21\n20.0\n31\n0.0\n\
0\nLINE\n5\n206\n8\n0\n10\n4.996\n20\n25.0\n30\n0.0\n11\n0.0\n21\n25.0\n31\n0.0\n\
0\nLINE\n5\n207\n8\n0\n10\n5.0\n20\n25.0\n30\n0.0\n11\n10.0\n21\n25.0\n31\n0.0\n\
0\nLWPOLYLINE\n5\n208\n8\n0\n90\n3\n70\n0\n\
10\n30.0\n20\n0.0\n10\n32.0\n20\n0.0\n10\n35.0\n20\n0.0\n\
0\nCIRCLE\n5\n209\n8\n0\n10\n50.0\n20\n0.0\n30\n0.0\n40\n2.0\n\
0\nLINE\n5\n210\n8\n0\n10\n60.0\n20\n0.0\n30\n0.0\n11\n70.0\n21\n0.0\n31\n0.0\n\
0\nLINE\n5\n211\n8\n0\n10\n60.0\n20\n0.0\n30\n0.0\n11\n60.0\n21\n10.0\n31\n0.0\n\
0\nINSERT\n5\n212\n8\n0\n2\nSYM\n10\n40.0\n20\n40.0\n30\n0.0\n41\n1.0\n42\n1.0\n43\n1.0\n50\n0.0\n66\n1\n\
0\nATTRIB\n5\n213\n8\n0\n10\n40.2\n20\n40.2\n30\n0.0\n40\n0.2\n1\nK1\n2\nMARK\n70\n0\n\
0\nSEQEND\n5\n214\n8\n0\n\
0\nENDSEC\n\
0\nEOF\n";
    std::fs::write(&dxf_path, content).unwrap();

    // #76 measure_and_analyze on extended line 203 vs 200
    let ana = cemp_dxf::analyze_dxf_intersections_and_osnaps(
        &dxf_path,
        None,
        &["200".into(), "203".into()],
        None,
        cemp_geometry::topology2d::ExtendMode::ExtendBoth,
        &[
            cemp_geometry::topology2d::OsnapKind::Endpoint,
            cemp_geometry::topology2d::OsnapKind::Midpoint,
        ],
        None,
        1e-4,
    )
    .unwrap();
    assert_eq!(ana.pairwise_intersections.len(), 1);
    assert!((ana.pairwise_intersections[0].point_m[0] - 8.0).abs() < 1e-6);
    assert!((ana.pairwise_intersections[0].point_m[1] - 0.0).abs() < 1e-6);
    assert_eq!(ana.osnap_points.len(), 6);

    // #82 QA audit before cleanup detects duplicate (204/205) and near gap (206/207)
    let qa_before = cemp_dxf::audit_dxf_topology_gaps_overlaps_and_collisions(
        &dxf_path, None, None, 1e-4, 1e-6, 0.01, 0.0, false, 50,
    )
    .unwrap();
    assert_eq!(qa_before.duplicate_pairs.len(), 1);
    assert_eq!(qa_before.near_gap_pairs.len(), 1);

    let mut ins_attrs = BTreeMap::new();
    ins_attrs.insert("MARK".to_string(), "K1".to_string());

    let ops = vec![
        DxfMutationOp::TrimCurves {
            handles: vec!["202".into()],
            cutting_edge_handles: vec!["200".into()],
            pick_point_m: [5.0, -1.0, 0.0],
        },
        DxfMutationOp::ExtendCurves {
            handles: vec!["203".into()],
            boundary_edge_handles: vec!["200".into()],
            end_selector: Some("nearest_to_pick".into()),
            pick_point_m: Some([8.0, 0.5, 0.0]),
        },
        DxfMutationOp::FilletCurves {
            handles: vec!["200".into()],
            second_handle: Some("201".into()),
            radius_m: 1.0,
            trim_inputs: Some(true),
            first_pick_point_m: Some([5.0, 0.0, 0.0]),
            second_pick_point_m: Some([0.0, 5.0, 0.0]),
        },
        DxfMutationOp::JoinCurves {
            handles: vec!["200".into(), "201".into()],
            fuzz_tolerance_m: Some(2.0),
            target_layer: None,
        },
        DxfMutationOp::PolylineEditVertices {
            handles: vec!["208".into()],
            sub_action: "simplify".into(),
            vertex_index: None,
            point_1_m: None,
            bulge: None,
            vertices: None,
            is_closed: None,
            constant_width_m: None,
            simplify_tolerance_m: Some(0.01),
        },
        DxfMutationOp::PolylineEditVertices {
            handles: vec!["208".into()],
            sub_action: "set_constant_width".into(),
            vertex_index: None,
            point_1_m: None,
            bulge: None,
            vertices: None,
            is_closed: None,
            constant_width_m: Some(0.25),
            simplify_tolerance_m: None,
        },
        DxfMutationOp::BreakOrSplitCurve {
            handles: vec!["209".into()],
            point_1_m: [52.0, 0.0, 0.0],
            point_2_m: Some([50.0, 2.0, 0.0]),
        },
        DxfMutationOp::InsertBlock {
            block_name: "SYM".into(),
            insertion_point_m: [40.0, 40.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation_deg: 0.0,
            layer: "0".into(),
            attributes: ins_attrs,
        },
        DxfMutationOp::ExplodeEntities {
            handles: vec!["208".into(), "212".into()],
            convert_attributes_to_text: Some(true),
            erase_source: Some(true),
        },
        DxfMutationOp::ChamferCurves {
            handles: vec!["210".into()],
            second_handle: Some("211".into()),
            distance_1_m: 1.5,
            distance_2_m: 2.0,
            trim_inputs: Some(true),
            first_pick_point_m: Some([65.0, 0.0, 0.0]),
            second_pick_point_m: Some([60.0, 5.0, 0.0]),
        },
        DxfMutationOp::OverkillAndSnapEndpoints {
            handles: Some(vec!["204".into(), "205".into(), "206".into(), "207".into()]),
            layer: None,
            tolerance_m: Some(1e-4),
            merge_collinear_overlaps: Some(true),
            snap_micro_gaps: Some(true),
            max_snap_gap_m: Some(0.01),
        },
    ];

    let prev = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    let rep = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "CAD-X1-TOPO".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert!(rep.readback_verified);

    // Re-run QA on the overkill lines layer/entities: duplicate & near gap are gone!
    let qa_after = cemp_dxf::audit_dxf_topology_gaps_overlaps_and_collisions(
        &dxf_path, None, None, 1e-4, 1e-6, 0.01, 0.0, false, 50,
    )
    .unwrap();
    assert_eq!(qa_after.duplicate_pairs.len(), 0);
    assert_eq!(qa_after.near_gap_pairs.len(), 0);
}

#[test]
fn cad_x2_dxf_layer_style_block_units_extents_bom_audit_and_security_guards() {
    use cemp_dxf::{
        audit_dxf_layer_usage_and_orphans, extract_dxf_block_attributes_bom,
        inspect_dxf_extents_and_outliers, DxfAttdefSpec, DxfBlockAttributeUpdate,
    };

    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path();
    let dxf_path = ws.join("cadx2_suite.dxf");

    // Seed DXF in Meters with core cluster entities + one spatial outlier + layers
    let mut d = dxf::Drawing::new();
    d.header.version = dxf::enums::AcadVersion::R2000;
    d.header.default_drawing_units = dxf::enums::Units::Meters;
    for lname in ["STR_COL", "STR_OLD_LAYER", "EMPTY_LAYER"] {
        d.add_layer(dxf::tables::Layer {
            name: lname.into(),
            ..Default::default()
        });
    }
    for i in 0..5 {
        let mut e =
            dxf::entities::Entity::new(dxf::entities::EntityType::Line(dxf::entities::Line::new(
                dxf::Point::new(i as f64 * 2.0, 0.0, 0.0),
                dxf::Point::new(i as f64 * 2.0 + 1.0, 1.0, 0.0),
            )));
        e.common.layer = if i == 0 {
            "STR_OLD_LAYER".into()
        } else {
            "STR_COL".into()
        };
        d.add_entity(e);
    }
    let mut outlier =
        dxf::entities::Entity::new(dxf::entities::EntityType::Line(dxf::entities::Line::new(
            dxf::Point::new(5000.0, 5000.0, 0.0),
            dxf::Point::new(5001.0, 5001.0, 0.0),
        )));
    outlier.common.layer = "STR_COL".into();
    d.add_entity(outlier);
    d.save_file(&dxf_path).unwrap();

    // 1. Extents & IQR outlier check (#05)
    let ext = inspect_dxf_extents_and_outliers(&dxf_path, None, true, Some(2.0)).unwrap();
    assert_eq!(ext.evaluated_entities, 6);
    assert!(
        !ext.outlier_entities.is_empty(),
        "expected outlier at (5000,5000) to be flagged"
    );
    assert!(ext.core_cluster_extents.unwrap().max_x < 100.0);

    // 2. Security negative checks: forbidden sysvar, protected layers, binary .dwg WBLOCK, live-only XREF
    let bad_sysvar = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::SysvarsSet {
                updates: [("SECURELOAD".into(), serde_json::json!(0))]
                    .into_iter()
                    .collect(),
            }],
        },
    )
    .unwrap_err();
    assert!(bad_sysvar.to_string().contains("ERR_FORBIDDEN_SYSVAR"));

    let bad_rename = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::LayerRename {
                old_name: "0".into(),
                new_name: "NEW0".into(),
            }],
        },
    )
    .unwrap_err();
    assert!(bad_rename.to_string().contains("ERR_PROTECTED_LAYER"));

    let bad_xref = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: vec![DxfMutationOp::XrefAttachOrDetach {
                sub_action: "attach".into(),
                xref_name: "BASE".into(),
                xref_file_path: Some("base.dwg".into()),
            }],
        },
    )
    .unwrap_err();
    assert!(bad_xref.to_string().contains("LIVE_AUTOCAD_DOTNET"));

    // 3. Apply valid CAD-X2 governance + block ops
    let mut sysvars = std::collections::BTreeMap::new();
    sysvars.insert("LTSCALE".into(), serde_json::json!(10.0));
    sysvars.insert("DIMSCALE".into(), serde_json::json!(50.0));

    let ops = vec![
        DxfMutationOp::UnitsAndLimitsConfigure {
            insunits: Some("Meters".into()),
            measurement_system: Some("Metric".into()),
            linear_display_format: Some(2),
            linear_precision: Some(3),
            angular_display_format: Some(0),
            angular_precision: Some(2),
            limits_min_m: Some([0.0, 0.0]),
            limits_max_m: Some([100.0, 80.0]),
            limcheck: Some(true),
        },
        DxfMutationOp::SysvarsSet { updates: sysvars },
        DxfMutationOp::LayerRename {
            old_name: "STR_OLD_LAYER".into(),
            new_name: "STR_MERGED_SRC".into(),
        },
        DxfMutationOp::LinetypeLoadAndList {
            linetypes_to_load: vec!["CENTER".into(), "DASHED".into()],
            source_lin_file: None,
            list_only: None,
        },
        DxfMutationOp::TextstyleManage {
            style_action: "create_or_update".into(),
            style_name: Some("CEMP_ISO".into()),
            font_file_or_family: Some("isocp.shx".into()),
            fixed_height_m: Some(0.25),
            width_factor: Some(0.85),
            oblique_angle_deg: Some(0.0),
            set_active: Some(true),
        },
        DxfMutationOp::DimstyleAndTablestyleManage {
            style_kind: "dimstyle".into(),
            style_action: "create_or_update".into(),
            style_name: Some("CEMP_DIM_50".into()),
            text_style_name: Some("CEMP_ISO".into()),
            overall_scale: Some(50.0),
            text_height_m: Some(0.18),
            arrow_size_m: Some(0.15),
            linear_scale_factor: Some(1.0),
            decimal_places: Some(2),
            set_active: Some(true),
        },
        DxfMutationOp::LayerStateManage {
            state_action: "save".into(),
            state_name: Some("PLAN_STATE".into()),
            mask_flags: None,
        },
        DxfMutationOp::BlockDefine {
            block_name: "SYM_COL".into(),
            base_point_m: Some([0.0, 0.0, 0.0]),
            source_handles: None,
            inline_entities: Some(vec![DxfMutationOp::CreateCircle {
                center_m: [0.0, 0.0, 0.0],
                radius_m: 0.25,
                layer: "STR_COL".into(),
                color_index: Some(1),
            }]),
            attribute_definitions: Some(vec![
                DxfAttdefSpec {
                    tag: "MARK".into(),
                    prompt: "Column Mark".into(),
                    default_value: "C1".into(),
                    position_m: [0.3, 0.0, 0.0],
                    height_m: 0.2,
                    is_constant: None,
                    is_preset: None,
                    layer: Some("STR_COL".into()),
                },
                DxfAttdefSpec {
                    tag: "SIZE".into(),
                    prompt: "Section".into(),
                    default_value: "400x400".into(),
                    position_m: [0.3, -0.3, 0.0],
                    height_m: 0.2,
                    is_constant: None,
                    is_preset: None,
                    layer: Some("STR_COL".into()),
                },
            ]),
            source_entity_disposition: None,
            overwrite_existing: Some(true),
        },
    ];

    let prev = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    let rep = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "CAD-X2-STAGE1".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert!(rep.readback_verified);

    // Insert two SYM_COL blocks, then test LayerMerge, BlockAttributeEditOrSync, WblockExport, BOM & Audit
    let ins_ops = vec![
        DxfMutationOp::LayerMerge {
            source_layers: vec!["STR_MERGED_SRC".into()],
            target_layer: "STR_COL".into(),
            delete_merged_layers: Some(true),
            skip_locked_layers: None,
        },
        DxfMutationOp::InsertBlock {
            block_name: "SYM_COL".into(),
            insertion_point_m: [2.0, 2.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation_deg: 0.0,
            layer: "STR_COL".into(),
            attributes: [
                ("MARK".into(), "S1".into()),
                ("SIZE".into(), "500x500".into()),
            ]
            .into_iter()
            .collect(),
        },
        DxfMutationOp::InsertBlock {
            block_name: "SYM_COL".into(),
            insertion_point_m: [6.0, 2.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation_deg: 0.0,
            layer: "STR_COL".into(),
            attributes: [
                ("MARK".into(), "S2".into()),
                ("SIZE".into(), "500x500".into()),
            ]
            .into_iter()
            .collect(),
        },
        DxfMutationOp::WblockExport {
            block_name: Some("SYM_COL".into()),
            source_handles: None,
            base_point_m: Some([0.0, 0.0, 0.0]),
            target_file_path: "exported/sym_col.dxf".into(),
            overwrite: Some(true),
        },
    ];
    let prev2 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ins_ops.clone(),
        },
    )
    .unwrap();
    let rep2 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev2.source_fingerprint,
            preview_token: prev2.preview_token,
            approved: true,
            approval_reference: "CAD-X2-STAGE2".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ins_ops,
        },
    )
    .unwrap();
    assert_eq!(rep2.created_handles.len(), 2);
    assert!(ws.join("exported/sym_col.dxf").is_file());

    // Edit attribute on first insert & rename block definition
    let edit_ops = vec![
        DxfMutationOp::BlockAttributeEditOrSync {
            updates: Some(vec![DxfBlockAttributeUpdate {
                handle: rep2.created_handles[0].clone(),
                attributes: [("MARK".into(), "S1-REV".into())].into_iter().collect(),
            }]),
            attsync_block_names: Some(vec!["SYM_COL".into()]),
            fail_on_missing_tag: Some(true),
        },
        DxfMutationOp::BlockRenameOrReplace {
            sub_action: "rename_definition".into(),
            old_block_name: "SYM_COL".into(),
            new_block_name: "SYM_COL_V2".into(),
            target_insert_handles: None,
            purge_old_block_if_unreferenced: None,
        },
    ];
    let prev3 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: edit_ops.clone(),
        },
    )
    .unwrap();
    let rep3 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev3.source_fingerprint,
            preview_token: prev3.preview_token,
            approved: true,
            approval_reference: "CAD-X2-STAGE3".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: edit_ops,
        },
    )
    .unwrap();
    assert!(rep3.readback_verified);

    // 4. BOM extraction (#44) & Layer usage audit (#12)
    let bom = extract_dxf_block_attributes_bom(
        &dxf_path,
        None,
        &["SYM_COL_V2".into()],
        &[],
        false,
        &["SIZE".into()],
    )
    .unwrap();
    assert_eq!(bom.total_instances, 2);
    assert_eq!(bom.aggregated_bom_rows.len(), 1);
    assert_eq!(bom.aggregated_bom_rows[0].count, 2);
    assert!(bom.engineering_table.validate().is_empty());

    let audit = audit_dxf_layer_usage_and_orphans(&dxf_path, None, false, 100).unwrap();
    assert!(audit
        .empty_purgeable_layers
        .contains(&"EMPTY_LAYER".to_string()));
    assert!(!audit.is_clean);
}

#[test]
fn cad_x3_dxf_selection_annotations_tables_hatches_boundaries_and_guards() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = write_base_dxf(ws);

    // Stage 1: Create geometry, walls/beams, closed outer+island polylines, text, dim, wipeout, revcloud, table, leader
    let stage1 = vec![
        DxfMutationOp::CreateLwPolyline {
            vertices: vec![
                DxfVertex2D {
                    x_m: 0.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 10.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 10.0,
                    y_m: 8.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 0.0,
                    y_m: 8.0,
                    bulge: 0.0,
                },
            ],
            is_closed: true,
            layer: "S-SLAB".into(),
            elevation_m: 0.0,
            color_index: Some(1),
        },
        DxfMutationOp::CreateLwPolyline {
            vertices: vec![
                DxfVertex2D {
                    x_m: 2.0,
                    y_m: 2.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 4.0,
                    y_m: 2.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 4.0,
                    y_m: 4.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 2.0,
                    y_m: 4.0,
                    bulge: 0.0,
                },
            ],
            is_closed: true,
            layer: "S-OPENING".into(),
            elevation_m: 0.0,
            color_index: Some(3),
        },
        DxfMutationOp::CreateLine {
            start_m: [0.0, 5.0, 0.0],
            end_m: [3.0, 8.0, 0.0],
            layer: "S-DIAG".into(),
            color_index: Some(2),
        },
        DxfMutationOp::CreateText {
            value: "CONCRETE C25/30".into(),
            location_m: [1.0, 6.0, 0.0],
            height_m: 0.30,
            rotation_deg: 0.0,
            layer: "S-TEXT".into(),
            style: None,
            color_index: Some(4),
        },
        DxfMutationOp::CreateRevisionCloud {
            boundary_vertices_m: vec![[12.0, 0.0], [16.0, 0.0], [16.0, 4.0], [12.0, 4.0]],
            arc_chord_length_m: 1.0,
            revision_tag_text: Some("R05".into()),
            tag_position_m: None,
            layer: "S-REV".into(),
            color_index: Some(1),
        },
        DxfMutationOp::CreateWipeout {
            vertices_m: vec![[12.5, 0.5], [14.5, 0.5], [14.5, 1.5], [12.5, 1.5]],
            show_frame: Some(false),
            send_behind_target_handles: None,
            layer: "S-WIPEOUT".into(),
        },
        DxfMutationOp::CreateDimensionExtended {
            dimension_subtype: "angular_3point".into(),
            vertex_or_origin_m: Some([0.0, 0.0, 0.0]),
            point_1_m: [5.0, 0.0, 0.0],
            point_2_m: Some([0.0, 5.0, 0.0]),
            line_2_start_m: None,
            line_2_end_m: None,
            arc_line_point_m: [2.5, 2.5, 0.0],
            dim_style: None,
            layer: "S-DIM".into(),
            color_index: None,
        },
        DxfMutationOp::CreateDimensionChainOrBaseline {
            dim_chain_mode: "chain_with_overall".into(),
            points_m: Some(vec![[0.0, 10.0, 0.0], [4.0, 10.0, 0.0], [10.0, 10.0, 0.0]]),
            target_polyline_handle: None,
            offset_direction_angle_deg: 0.0,
            first_line_offset_m: 1.0,
            stack_spacing_m: 1.0,
            dim_style: None,
            layer: "S-DIM".into(),
            color_index: None,
        },
        DxfMutationOp::CreateLeaderOrMleader {
            sub_kind: "mleader".into(),
            arrow_points_m: vec![[5.0, 4.0, 0.0]],
            landing_point_m: [7.0, 6.0, 0.0],
            dogleg_length_m: Some(0.5),
            text_value: Some("NOTE C25/30".into()),
            text_height_m: Some(0.25),
            text_frame_box: Some(true),
            content_block_name: None,
            attributes: None,
            mleader_style: None,
            layer: "S-NOTE".into(),
            color_index: None,
        },
        DxfMutationOp::CreateTable {
            insertion_point_m: [20.0, 10.0, 0.0],
            title: None,
            headers: vec!["Mark".into(), "Length (m)".into()],
            table_rows: vec![
                vec!["B1".into(), "4.50".into()],
                vec!["B2".into(), "6.00".into()],
            ],
            column_widths_m: vec![3.0, 4.0],
            row_height_m: 1.0,
            text_height_m: 0.30,
            table_style: None,
            merged_ranges: None,
            layer: "S-TABLE".into(),
            color_index: None,
        },
    ];
    let p1 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: stage1.clone(),
        },
    )
    .unwrap();
    let r1 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p1.source_fingerprint,
            preview_token: p1.preview_token,
            approved: true,
            approval_reference: "CAD-X3-S1".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: stage1,
        },
    )
    .unwrap();
    assert!(r1.readback_verified, "r1 failed: {:?}", r1.chunks);
    let outer_h = r1.created_handles[0].clone();
    let island_h = r1.created_handles[1].clone();
    let text_h = r1.created_handles[3].clone();

    // Spatial selection (#16, #17, #18, #19, #20, #21, #48)
    let win_sel = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "window".into(),
            filter: cemp_dxf::DxfSelectionFilter {
                min_pt: Some([1.5, 1.5]),
                max_pt: Some([4.5, 4.5]),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(win_sel.matched_handles.contains(&island_h));
    assert!(!win_sel.matched_handles.contains(&outer_h));

    // Crossing window must EXCLUDE the diagonal line [0,5]->[3,8] relative to [2..6, 2..6]
    let cross_sel = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "crossing_window".into(),
            filter: cemp_dxf::DxfSelectionFilter {
                min_pt: Some([2.0, 2.0]),
                max_pt: Some([6.0, 6.0]),
                layer_glob: Some("S-DIAG".into()),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cross_sel.matched_count, 0);

    // Fence selection (#19)
    let fence_sel = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "crossing_polygon".into(),
            filter: cemp_dxf::DxfSelectionFilter {
                polygon_vertices: Some(vec![[5.0, -1.0], [5.0, 12.0]]),
                is_fence: Some(true),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!fence_sel.fence_intersections.unwrap_or_default().is_empty());

    // Text find (#48) finds both TEXT and MULTILEADER
    let tfind = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "text_find".into(),
            pattern: Some("C25/30".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(tfind.total_matches.unwrap_or(0) >= 2);

    // Table extract (#57) reconstructs spatial grid into EngineeringTable
    let tbl_rep = cemp_dxf::extract_dxf_table_to_engineering_table(
        &dxf_path,
        None,
        None,
        Some(cemp_dxf::DxfBbox2 {
            min_x: 19.5,
            min_y: 6.5,
            max_x: 27.5,
            max_y: 10.5,
        }),
        0,
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(tbl_rep.num_rows, 3);
    assert_eq!(tbl_rep.num_columns, 2);
    assert_eq!(tbl_rep.raw_cells[1][0], "B1");

    // Boundary closure validation (#62)
    let bqa = cemp_dxf::validate_dxf_boundary_closure_and_islands(
        &dxf_path,
        None,
        std::slice::from_ref(&outer_h),
        std::slice::from_ref(&island_h),
        &[],
        0.05,
    )
    .unwrap();
    assert!(bqa.all_boundaries_valid);
    assert!((bqa.net_valid_area_m2 - 76.0).abs() < 1e-5);

    // Stage 2: CreateHatch (#58), EditHatch (#59), Reconstruct (#60), Trace (#61), TextReplace (#49), TextEdit (#50), ModifyWhere (#22)
    let vis_sel = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "by_visual_properties".into(),
            filter: cemp_dxf::DxfSelectionFilter {
                layer_glob: Some("S-*".into()),
                has_any_bylayer_override: Some(true),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();

    let stage2 = vec![
        DxfMutationOp::ModifyWhere {
            where_filter: cemp_dxf::DxfSelectionFilter {
                layer_glob: Some("S-*".into()),
                has_any_bylayer_override: Some(true),
                ..Default::default()
            },
            expected_match_count: Some(vis_sel.matched_count),
            expected_resolved_handles_sha256: Some(vis_sel.selection_digest.clone()),
            set_action: cemp_dxf::DxfModifyWhereAction {
                reset_bylayer: Some(true),
                ..Default::default()
            },
        },
        DxfMutationOp::CreateHatch {
            outer_boundary_handles: vec![outer_h.clone()],
            inner_island_handles: Some(vec![island_h.clone()]),
            pattern_name: "ANSI31".into(),
            pattern_scale: Some(0.5),
            pattern_angle_deg: Some(45.0),
            associative: Some(true),
            hatch_style: Some("Normal".into()),
            layer: "S-HATCH".into(),
            color_index: None,
        },
        DxfMutationOp::TextReplaceAndNormalize {
            find_pattern: Some("C25/30".into()),
            replace_with: Some("C35/45".into()),
            is_regex: Some(false),
            case_sensitive: Some(true),
            strip_mtext_inline_formatting: Some(true),
            trim_whitespace: Some(true),
            allow_dimension_prefix_suffix: Some(false),
            handles: None,
            layer_filter: None,
            scopes: None,
        },
        DxfMutationOp::TextEditAndMask {
            handles: vec![text_h.clone()],
            text_value: None,
            text_height_m: Some(0.45),
            rotation_deg: None,
            text_style: None,
            width_m: None,
            justification_or_attachment: Some("MiddleCenter".into()),
            background_mask_enabled: None,
            background_scale_factor: None,
            background_aci_color: None,
        },
        DxfMutationOp::BoundaryTrace {
            seed_points_m: vec![[7.0, 5.0, 0.0]],
            layer_filter: Some(vec!["S-SLAB".into(), "S-OPENING".into()]),
            detect_islands: Some(true),
            fuzz_tolerance_m: Some(1e-4),
            target_layer: "S-TRACE".into(),
            color_index: Some(6),
        },
    ];
    let p2 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: stage2.clone(),
        },
    )
    .unwrap();
    let r2 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p2.source_fingerprint,
            preview_token: p2.preview_token,
            approved: true,
            approval_reference: "CAD-X3-S2".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: stage2,
        },
    )
    .unwrap();
    assert!(r2.readback_verified, "r2 failed: {:?}", r2.chunks);
    let hatch_h = r2.created_handles[0].clone();

    // Stage 3: EditHatch (#59) & HatchBoundaryReconstructOrEdit (#60)
    let stage3 = vec![
        DxfMutationOp::EditHatch {
            handles: vec![hatch_h.clone()],
            pattern_name: Some("SOLID".into()),
            pattern_scale: Some(1.0),
            pattern_angle_deg: Some(0.0),
            hatch_style: Some("Outer".into()),
            origin_pt_m: None,
            associative: Some(false),
        },
        DxfMutationOp::HatchBoundaryReconstructOrEdit {
            handle: hatch_h,
            sub_action: "reconstruct_boundary_entities".into(),
            inner_island_handles: None,
            loop_index: None,
            reassociate_hatch: None,
            target_layer: Some("S-RECON".into()),
        },
    ];
    let p3 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: stage3.clone(),
        },
    )
    .unwrap();
    let r3 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p3.source_fingerprint,
            preview_token: p3.preview_token,
            approved: true,
            approval_reference: "CAD-X3-S3".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: stage3,
        },
    )
    .unwrap();
    assert!(r3.readback_verified);
    assert_eq!(r3.created_handles.len(), 2);

    // Fail-closed guards: EditMleader, EditTableCells, ArcDimension in headless DXF + Dimension forge guard
    for bad_op in [
        DxfMutationOp::EditMleader {
            handle: "103".into(),
            text_value: Some("X".into()),
            landing_point_m: None,
            add_arrow_points_m: None,
            remove_leader_line_indices: None,
            text_height_m: None,
        },
        DxfMutationOp::EditTableCells {
            handle: "100".into(),
            cell_patches: None,
            insert_rows_at_index: None,
            insert_rows_count: None,
            insert_rows_height_m: None,
            delete_rows_at_index: None,
            delete_rows_count: None,
            merged_ranges: None,
        },
    ] {
        let err = preview_dxf_batch(
            &dxf_path,
            &DxfBatchPreviewRequest {
                unit_override: None,
                project_id: None,
                project_revision: None,
                chunk_size: None,
                operations: vec![bad_op],
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("LIVE_AUTOCAD_DOTNET"));
    }

    // Explicit dimension scope without allow_dimension_prefix_suffix=true must fail closed at apply
    let forge_ops = vec![DxfMutationOp::TextReplaceAndNormalize {
        find_pattern: Some("<>".into()),
        replace_with: Some("9999".into()),
        is_regex: Some(false),
        case_sensitive: Some(true),
        strip_mtext_inline_formatting: None,
        trim_whitespace: None,
        allow_dimension_prefix_suffix: Some(false),
        handles: None,
        layer_filter: None,
        scopes: Some(vec!["dimensions".into()]),
    }];
    let p_forge = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: forge_ops.clone(),
        },
    )
    .unwrap();
    let r_forge = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p_forge.source_fingerprint,
            preview_token: p_forge.preview_token,
            approved: true,
            approval_reference: "CAD-X3-FORGE".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: forge_ops,
        },
    )
    .unwrap();
    assert!(!r_forge.readback_verified);
    assert!(r_forge.chunks[0]
        .error
        .as_deref()
        .unwrap_or("")
        .contains("REFUSED_DIMENSION_MEASUREMENT_FORGE"));
}

#[test]
fn cad_x4_dxf_layout_viewport_named_view_chspace_and_live_guards() {
    ensure_test_key();
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let dxf_path = ws.join("cadx4_base.dxf");
    std::fs::write(
        &dxf_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n101\n8\n0\n10\n5.0\n20\n4.0\n30\n0.0\n11\n7.0\n21\n4.0\n31\n0.0\n\
         0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();

    // 1. LayoutLifecycle create + copy + rename, ViewportCreate (1:50 on meters -> 20.0 scale), NamedViewManage
    let ops1 = vec![
        DxfMutationOp::LayoutLifecycle {
            sub_action: "create".into(),
            layout_name: "S-101".into(),
            target_layout_name: None,
            activate_after: Some(true),
        },
        DxfMutationOp::LayoutLifecycle {
            sub_action: "copy".into(),
            layout_name: "S-101".into(),
            target_layout_name: Some("S-102-TEMP".into()),
            activate_after: Some(false),
        },
        DxfMutationOp::LayoutLifecycle {
            sub_action: "rename".into(),
            layout_name: "S-102-TEMP".into(),
            target_layout_name: Some("S-102".into()),
            activate_after: None,
        },
        DxfMutationOp::ViewportCreate {
            layout_name: "S-101".into(),
            paper_center_mm: [200.0, 150.0],
            paper_width_mm: 300.0,
            paper_height_mm: 200.0,
            model_view_center_m: [5.0, 4.0],
            standard_scale_ratio: Some("1:50".into()),
            custom_scale: None,
            twist_angle_deg: Some(0.0),
            locked: Some(true),
            frozen_layers_in_viewport: Some(vec!["NOTES".into()]),
            layer: Some("DEFPOINTS".into()),
        },
        DxfMutationOp::NamedViewManage {
            view_action: "save".into(),
            view_name: Some("CORE_ZONE".into()),
            view_center_m: Some([5.0, 4.0]),
            view_width_m: Some(15.0),
            view_height_m: Some(10.0),
            associated_layer_state: None,
        },
    ];
    let p1 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops1.clone(),
        },
    )
    .unwrap();
    let r1 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p1.source_fingerprint,
            preview_token: p1.preview_token,
            approved: true,
            approval_reference: "CAD-X4-1".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops1,
        },
    )
    .unwrap();
    assert!(r1.readback_verified);
    let vp_handle = r1.created_handles[0].clone();

    let layouts = cemp_dxf::list_dxf_layouts(&dxf_path).unwrap();
    assert!(layouts.iter().any(|l| l.name == "S-101" && l.is_current));
    assert!(layouts.iter().any(|l| l.name == "S-102"));
    let vps = cemp_dxf::list_dxf_viewports(&dxf_path, Some("S-101")).unwrap();
    assert_eq!(vps.len(), 1);
    assert!((vps[0].custom_scale - 20.0).abs() < 1e-6);
    assert!(vps[0].locked);
    let views = cemp_dxf::list_dxf_named_views(&dxf_path, None).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].name, "CORE_ZONE");

    // 2. ChangeSpace model_to_paper through 1:50 viewport (custom_scale = 20.0 -> line (5,4)-(7,4) becomes (200,150)-(240,150))
    let ops2 = vec![DxfMutationOp::ChangeSpace {
        source_handles: vec!["101".into()],
        direction: "model_to_paper".into(),
        layout_name: "S-101".into(),
        viewport_handle: vp_handle.clone(),
    }];
    let p2 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops2.clone(),
        },
    )
    .unwrap();
    let r2 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p2.source_fingerprint,
            preview_token: p2.preview_token,
            approved: true,
            approval_reference: "CAD-X4-CHSP-1".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops2,
        },
    )
    .unwrap();
    assert!(r2.readback_verified);
    let paper_sel = cemp_dxf::select_and_filter_dxf_entities(
        &dxf_path,
        &cemp_dxf::DxfSelectAndFilterRequest {
            mode: "by_visual_properties".into(),
            filter: cemp_dxf::DxfSelectionFilter {
                space: Some("PaperSpace".into()),
                ..Default::default()
            },
            offset: Some(0),
            limit: Some(50),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(paper_sel.matched_count, 1);
    let b = paper_sel.entities[0].bbox.unwrap();
    let paper_len = (b.max.x.value() - b.min.x.value()).hypot(b.max.y.value() - b.min.y.value());
    assert!((paper_len - 40.0).abs() < 1e-4);

    // 3. Inverse ChangeSpace paper_to_model restores original 2.0 m length + delete S-102 + viewport scale update
    let ops3 = vec![
        DxfMutationOp::ChangeSpace {
            source_handles: vec!["101".into()],
            direction: "paper_to_model".into(),
            layout_name: "S-101".into(),
            viewport_handle: vp_handle.clone(),
        },
        DxfMutationOp::ViewportInspectScaleLock {
            layout_name: Some("S-101".into()),
            viewport_handle: Some(vp_handle),
            inspect_only: Some(false),
            standard_scale_ratio: Some("1:100".into()),
            custom_scale: None,
            model_view_center_m: None,
            twist_angle_deg: None,
            locked: Some(false),
            freeze_layers: Some(vec!["TEMP".into()]),
            thaw_layers: Some(vec!["NOTES".into()]),
        },
        DxfMutationOp::LayoutLifecycle {
            sub_action: "delete".into(),
            layout_name: "S-102".into(),
            target_layout_name: None,
            activate_after: None,
        },
        DxfMutationOp::NamedViewManage {
            view_action: "delete".into(),
            view_name: Some("CORE_ZONE".into()),
            view_center_m: None,
            view_width_m: None,
            view_height_m: None,
            associated_layer_state: None,
        },
    ];
    let p3 = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops3.clone(),
        },
    )
    .unwrap();
    let r3 = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: p3.source_fingerprint,
            preview_token: p3.preview_token,
            approved: true,
            approval_reference: "CAD-X4-3".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops3,
        },
    )
    .unwrap();
    assert!(r3.readback_verified);
    let vps_after = cemp_dxf::list_dxf_viewports(&dxf_path, Some("S-101")).unwrap();
    assert!((vps_after[0].custom_scale - 10.0).abs() < 1e-6);
    assert!(!vps_after[0].locked);
    assert_eq!(
        cemp_dxf::list_dxf_named_views(&dxf_path, None)
            .unwrap()
            .len(),
        0
    );

    // 4. Negative guards: protected Model layout & LIVE_AUTOCAD_DOTNET fail-closed rejections
    for bad in [
        DxfMutationOp::LayoutLifecycle {
            sub_action: "delete".into(),
            layout_name: "Model".into(),
            target_layout_name: None,
            activate_after: None,
        },
        DxfMutationOp::LayoutReorderAndPageSetup {
            layout_name: "S-101".into(),
            tab_order: Some(1),
            plot_device: None,
            canonical_media_name: None,
            stylesheet_ctb_or_stb: None,
            orientation: None,
            plot_type: None,
            plot_window_mm: None,
            scale_to_fit: None,
            center_plot: None,
        },
        DxfMutationOp::BatchPlotMultiLayoutPdf {
            layout_names: None,
            output_directory: "out_pdf".into(),
            filename_pattern: None,
            merge_into_single_pdf_path: None,
            stylesheet_ctb: None,
            overwrite: Some(true),
        },
    ] {
        assert!(preview_dxf_batch(
            &dxf_path,
            &DxfBatchPreviewRequest {
                unit_override: None,
                project_id: None,
                project_revision: None,
                chunk_size: None,
                operations: vec![bad],
            }
        )
        .is_err());
    }
}

#[test]
fn cad_x5_dxf_measurements_section_properties_quantity_summary_and_crosscheck() {
    use cemp_dxf::{
        crosscheck_dxf_annotations_and_quantities, measure_dxf_angle_and_curvature,
        measure_dxf_area_and_perimeter, measure_dxf_curves, measure_dxf_distance,
        measure_dxf_section_properties_2d, summarize_dxf_layer_and_entity_quantities,
    };

    ensure_test_key();
    let tmp = tempdir().unwrap();
    let ws = tmp.path();
    let dxf_path = write_base_dxf(ws);

    let ops = vec![
        DxfMutationOp::CreateLayer {
            name: "ROOMS".into(),
            color_index: Some(3),
            linetype: None,
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        DxfMutationOp::CreateLayer {
            name: "STRUCT".into(),
            color_index: Some(1),
            linetype: None,
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        DxfMutationOp::CreateLayer {
            name: "TEXT_ANNO".into(),
            color_index: Some(2),
            linetype: None,
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        // Closed room rectangle: 5.0m x 4.0m = 20.0 m2 (perimeter = 18.0 m)
        DxfMutationOp::CreateLwPolyline {
            layer: "ROOMS".into(),
            vertices: vec![
                DxfVertex2D {
                    x_m: 0.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 5.0,
                    y_m: 0.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 5.0,
                    y_m: 4.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 0.0,
                    y_m: 4.0,
                    bulge: 0.0,
                },
            ],
            is_closed: true,
            elevation_m: 0.0,
            color_index: None,
        },
        // Inner circular shaft opening (R = 0.5m, area = pi*0.25)
        DxfMutationOp::CreateCircle {
            layer: "ROOMS".into(),
            center_m: [2.5, 2.0, 0.0],
            radius_m: 0.5,
            color_index: None,
        },
        // Structural column 0.30m x 0.60m centered at [10.15, 2.30]
        DxfMutationOp::CreateLwPolyline {
            layer: "STRUCT".into(),
            vertices: vec![
                DxfVertex2D {
                    x_m: 10.0,
                    y_m: 2.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 10.3,
                    y_m: 2.0,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 10.3,
                    y_m: 2.6,
                    bulge: 0.0,
                },
                DxfVertex2D {
                    x_m: 10.0,
                    y_m: 2.6,
                    bulge: 0.0,
                },
            ],
            is_closed: true,
            elevation_m: 0.0,
            color_index: None,
        },
        // Perpendicular lines & open rebar line of length 3.25m
        DxfMutationOp::CreateLine {
            layer: "STRUCT".into(),
            start_m: [20.0, 0.0, 0.0],
            end_m: [23.25, 0.0, 0.0],
            color_index: None,
        },
        DxfMutationOp::CreateLine {
            layer: "STRUCT".into(),
            start_m: [20.0, 0.0, 0.0],
            end_m: [20.0, 2.0, 0.0],
            color_index: None,
        },
        // Annotations: matching room area, falsified room area, matching 300x600 column, matching L=3.25m, unbound L=9.99m, non-quantity text
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [1.0, 1.0, 0.0],
            height_m: 0.2,
            rotation_deg: 0.0,
            value: "20.00 m2".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [4.0, 3.0, 0.0],
            height_m: 0.2,
            rotation_deg: 0.0,
            value: "28.00 m²".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [10.15, 2.3, 0.0],
            height_m: 0.15,
            rotation_deg: 0.0,
            value: "300x600 mm".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [21.5, 0.3, 0.0],
            height_m: 0.2,
            rotation_deg: 0.0,
            value: "O12/150 L=3.25m".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [80.0, 80.0, 0.0],
            height_m: 0.2,
            rotation_deg: 0.0,
            value: "L=9.99m".into(),
            style: None,
            color_index: None,
        },
        DxfMutationOp::CreateText {
            layer: "TEXT_ANNO".into(),
            location_m: [1.0, 3.5, 0.0],
            height_m: 0.2,
            rotation_deg: 0.0,
            value: "LIVING ROOM".into(),
            style: None,
            color_index: None,
        },
    ];
    let prev = preview_dxf_batch(
        &dxf_path,
        &DxfBatchPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            operations: ops.clone(),
        },
    )
    .unwrap();
    let applied = apply_dxf_batch(
        &dxf_path,
        Some(ws),
        &DxfBatchApplyRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "CAD-X5-DXF".into(),
            output_path: None,
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
    assert_eq!(applied.created_handles.len(), 11);
    let h_room = applied.created_handles[0].clone();
    let h_hole = applied.created_handles[1].clone();
    let h_col = applied.created_handles[2].clone();
    let h_l1 = applied.created_handles[3].clone();
    let h_l2 = applied.created_handles[4].clone();

    // #71 measure_dxf_curves
    let cur = measure_dxf_curves(&dxf_path, None, &[h_room.clone(), h_l1.clone()], true).unwrap();
    assert!((cur.total_length_m - 21.25).abs() < 1e-9);
    assert_eq!(cur.entities[0].segments.len(), 4);
    assert!((cur.display_unit_totals["mm"] - 21_250.0).abs() < 1e-6);

    // #72 measure_dxf_area_and_perimeter (with circular island & volume)
    let area = measure_dxf_area_and_perimeter(
        &dxf_path,
        None,
        std::slice::from_ref(&h_room),
        std::slice::from_ref(&h_hole),
        None,
        Some(0.20),
    )
    .unwrap();
    let expected_net = 20.0 - std::f64::consts::PI * 0.25;
    assert!((area.gross_area_m2 - 20.0).abs() < 1e-9);
    assert!((area.net_area_m2 - expected_net).abs() < 1e-9);
    assert!((area.computed_volume_m3.unwrap() - expected_net * 0.20).abs() < 1e-9);

    // #73 measure_dxf_distance (curve to curve: room [x<=5] vs col [x>=10] => 5.0m)
    let dist =
        measure_dxf_distance(&dxf_path, None, None, None, Some(&h_room), Some(&h_col)).unwrap();
    assert!((dist.distance_2d_m - 5.0).abs() < 1e-9);
    assert!(!dist.entities_intersect);

    // #74 measure_dxf_angle_and_curvature (perpendicular lines & circle radius)
    let ang =
        measure_dxf_angle_and_curvature(&dxf_path, None, &h_l1, None, Some(&h_l2), None, 0.01)
            .unwrap();
    assert_eq!(ang.is_perpendicular, Some(true));
    assert!((ang.acute_angle_deg.unwrap() - 90.0).abs() < 1e-9);
    let curv =
        measure_dxf_angle_and_curvature(&dxf_path, None, &h_hole, None, None, None, 0.01).unwrap();
    assert!((curv.radius_m.unwrap() - 0.5).abs() < 1e-9);

    // #75 measure_dxf_section_properties_2d (0.30 x 0.60 column)
    let sp = measure_dxf_section_properties_2d(&dxf_path, None, &h_col, &[]).unwrap();
    assert!((sp.properties.area_m2 - 0.18).abs() < 1e-9);
    assert!((sp.properties.ixx_centroid_m4 - 0.30 * 0.60_f64.powi(3) / 12.0).abs() < 1e-9);
    assert!((sp.properties.iyy_centroid_m4 - 0.60 * 0.30_f64.powi(3) / 12.0).abs() < 1e-9);

    // #77 summarize_dxf_layer_and_entity_quantities
    let qsum =
        summarize_dxf_layer_and_entity_quantities(&dxf_path, None, &[], None, false).unwrap();
    let rooms_row = qsum.layers.iter().find(|r| r.layer == "ROOMS").unwrap();
    assert!((rooms_row.total_closed_area_m2 - (20.0 + std::f64::consts::PI * 0.25)).abs() < 1e-6);
    assert!(qsum.engineering_table.validate().is_empty());

    // #78 crosscheck_dxf_annotations_and_quantities
    let xc = crosscheck_dxf_annotations_and_quantities(
        &dxf_path,
        None,
        &["TEXT_ANNO".into()],
        &["ROOMS".into(), "STRUCT".into()],
        0.01,
        0.005,
        2.0,
    )
    .unwrap();
    assert_eq!(xc.total_checked_annotations, 5);
    assert_eq!(xc.verified_matches_count, 3);
    assert_eq!(xc.discrepancies.len(), 1);
    assert_eq!(xc.unbound_annotations.len(), 1);
    assert_eq!(xc.skipped_non_quantity_texts_count, 1);
    assert!(!xc.is_clean);
    let _ = query_dxf_entities(&dxf_path, &DxfQueryRequest::default()).unwrap();
}

#[test]
fn cad_x6_dxf_preflight_standards_dimension_truth_revision_diff_and_checkpoints() {
    use cemp_dxf::{
        apply_dxf_checkpoint_manage, audit_dxf_dimension_measurement_truth,
        audit_dxf_drawing_preflight_and_completeness, audit_dxf_standards_and_bylayer,
        diff_dxf_drawings, list_dxf_checkpoints, preview_dxf_checkpoint_manage,
        DxfCheckpointManageApplyRequest, DxfCheckpointManagePreviewRequest,
        DxfStandardsAuditOptions, QaCoverageStatus,
    };

    ensure_test_key();
    let dir = tempdir().unwrap();

    // 1. #79 Preflight test: cyclic block + ACAD_PROXY_ENTITY + missing titleblock tag + NotChecked when omitted
    let preflight_dxf = dir.path().join("preflight.dxf");
    let preflight_src = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nLAYER\n2\nA-WALL\n70\n0\n62\n1\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nBLK_A\n70\n0\n10\n0\n20\n0\n30\n0\n\
0\nINSERT\n8\n0\n2\nBLK_B\n10\n0\n20\n0\n30\n0\n\
0\nENDBLK\n\
0\nBLOCK\n8\n0\n2\nBLK_B\n70\n0\n10\n0\n20\n0\n30\n0\n\
0\nINSERT\n8\n0\n2\nBLK_A\n10\n0\n20\n0\n30\n0\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n200\n8\nA-WALL\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n\
0\nACAD_PROXY_ENTITY\n5\n201\n8\nA-WALL\n90\n498\n91\n1\n\
0\nENDSEC\n0\nEOF\n";
    std::fs::write(&preflight_dxf, preflight_src).unwrap();

    let pf_untagged =
        audit_dxf_drawing_preflight_and_completeness(&preflight_dxf, None, &[], None, 100).unwrap();
    assert!(!pf_untagged.is_ready);
    assert!(pf_untagged.cyclic_block_count >= 1);
    assert!(pf_untagged.proxy_or_raw_preserved_count >= 1);
    let tb_lane = pf_untagged
        .qa_coverage
        .iter()
        .find(|l| l.lane == "titleblock_attributes")
        .unwrap();
    assert_eq!(tb_lane.status, QaCoverageStatus::NotChecked);
    assert!(tb_lane.reason.is_some());

    let pf_tagged = audit_dxf_drawing_preflight_and_completeness(
        &preflight_dxf,
        None,
        &["DWG_NO".into(), "REV".into()],
        None,
        100,
    )
    .unwrap();
    assert_eq!(pf_tagged.missing_titleblock_tags.len(), 2);
    assert_eq!(
        pf_tagged
            .qa_coverage
            .iter()
            .find(|l| l.lane == "titleblock_attributes")
            .unwrap()
            .status,
        QaCoverageStatus::CheckedFailed
    );

    // 2. #80 Standards & ByLayer audit (Color/Linetype/Lineweight including -1 vs -2 vs -3 vs 25 + Layer regex + Layer 0/DEFPOINTS)
    let std_dxf = dir.path().join("standards.dxf");
    let std_src = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n4\n\
0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nLAYER\n2\nDEFPOINTS\n70\n0\n62\n7\n6\nCONTINUOUS\n\
0\nLAYER\n2\nA-WALL\n70\n0\n62\n1\n6\nCONTINUOUS\n\
0\nLAYER\n2\nBADLAYER\n70\n0\n62\n2\n6\nCONTINUOUS\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n300\n8\nA-WALL\n370\n-1\n10\n0.0\n20\n0.0\n30\n0.0\n11\n4.0\n21\n0.0\n31\n0.0\n\
0\nLINE\n5\n301\n8\nA-WALL\n62\n1\n6\nDASHED\n370\n25\n10\n0.0\n20\n1.0\n30\n0.0\n11\n4.0\n21\n1.0\n31\n0.0\n\
0\nLINE\n5\n302\n8\nA-WALL\n370\n-2\n10\n0.0\n20\n2.0\n30\n0.0\n11\n4.0\n21\n2.0\n31\n0.0\n\
0\nLINE\n5\n303\n8\n0\n10\n0.0\n20\n3.0\n30\n0.0\n11\n4.0\n21\n3.0\n31\n0.0\n\
0\nLINE\n5\n304\n8\nDEFPOINTS\n10\n0.0\n20\n4.0\n30\n0.0\n11\n4.0\n21\n4.0\n31\n0.0\n\
0\nTEXT\n5\n305\n8\nBADLAYER\n10\n1.0\n20\n1.0\n30\n0.0\n40\n0.30\n1\nNOTE\n7\nCUSTOM_STYLE\n\
0\nENDSEC\n0\nEOF\n";
    std::fs::write(&std_dxf, std_src).unwrap();

    let std_rep = audit_dxf_standards_and_bylayer(
        &std_dxf,
        None,
        &DxfStandardsAuditOptions {
            allowed_layer_regex: Some("^[AS]-[A-Z0-9_]+$".into()),
            allowed_text_styles: vec!["STANDARD".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!std_rep.is_clean);
    assert_eq!(
        std_rep.noncompliant_layer_names,
        vec!["BADLAYER".to_string()]
    );
    assert_eq!(std_rep.layer_zero_geometry_handles, vec!["303".to_string()]);
    assert_eq!(std_rep.defpoints_violation_handles, vec!["304".to_string()]);
    assert_eq!(std_rep.bylayer_color_violation_count, 1);
    assert_eq!(std_rep.bylayer_linetype_violation_count, 1);
    // 300 has lineweight -1 (ByLayer -> OK); 301 has 25 (violation); 302 has -2 ByBlock (violation)
    assert_eq!(std_rep.bylayer_lineweight_violation_count, 2);
    assert_eq!(std_rep.text_style_or_height_violation_count, 1);

    // 3. #81 Dimension Measurement Truth Audit (stale block + DIMLFAC tamper + manual fake override)
    let dim_dxf = dir.path().join("dims.dxf");
    let dim_src = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n\
0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n\
0\nTABLE\n2\nDIMSTYLE\n70\n2\n\
0\nDIMSTYLE\n2\nSTANDARD\n144\n1.0\n\
0\nDIMSTYLE\n2\nTAMPERED_2X\n144\n2.0\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nDIMENSION\n5\n400\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n3\nSTANDARD\n1\n<>\n42\n5.0\n70\n32\n10\n5.0\n20\n1.0\n30\n0.0\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n5.0\n24\n0.0\n34\n0.0\n50\n0.0\n100\nAcDbRotatedDimension\n\
0\nDIMENSION\n5\n401\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n3\nTAMPERED_2X\n1\n9999.00\n42\n10.0\n70\n32\n10\n5.0\n20\n2.0\n30\n0.0\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n5.0\n24\n0.0\n34\n0.0\n50\n0.0\n100\nAcDbRotatedDimension\n\
0\nDIMENSION\n5\n402\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n3\nSTANDARD\n1\n<>\n42\n5.0\n70\n32\n10\n5.0\n20\n3.0\n30\n0.0\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n5.0\n24\n0.0\n34\n0.0\n50\n0.0\n100\nAcDbRotatedDimension\n1001\nACAD\n1000\nDSTYLE\n1002\n{\n1070\n144\n1040\n2.5\n1002\n}\n\
0\nENDSEC\n0\nEOF\n";
    std::fs::write(&dim_dxf, dim_src).unwrap();

    let dim_rep =
        audit_dxf_dimension_measurement_truth(&dim_dxf, None, 1.0, 1e-3, true, 50).unwrap();
    assert_eq!(dim_rep.total_dimensions_checked, 3);
    assert!(!dim_rep.is_clean);
    assert_eq!(dim_rep.dimlfac_tampered_count, 2);
    assert_eq!(dim_rep.stale_block_count, 1);
    assert_eq!(dim_rep.overridden_text_count, 1);
    assert_eq!(dim_rep.numeric_disagreement_count, 1);
    assert_eq!(dim_rep.findings.len(), 2);
    assert_eq!(dim_rep.findings[0].handle, "401");
    assert_eq!(dim_rep.findings[1].handle, "402");

    // 4. #84 Checkpoints + #83 Revision Diff
    let rev_dxf = dir.path().join("rev_work.dxf");
    std::fs::copy(&std_dxf, &rev_dxf).unwrap();
    let cp_prev = preview_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManagePreviewRequest {
            checkpoint_action: "create".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: Some("V1 Baseline".into()),
            note: None,
            restore_target_path: None,
            overwrite: false,
            expected_source_fingerprint: None,
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    let cp_apply = apply_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManageApplyRequest {
            checkpoint_action: "create".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: cp_prev.resolved_checkpoint_id.clone(),
            label: Some("V1 Baseline".into()),
            note: None,
            restore_target_path: None,
            overwrite: false,
            expected_source_fingerprint: cp_prev.source_fingerprint.clone(),
            preview_token: cp_prev.preview_token.unwrap(),
            approved: true,
            approval_reference: "CAD-X6-CP".into(),
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    assert!(cp_apply.committed);
    let baseline_sha = cp_apply.snapshot_sha256.clone().unwrap();

    // Mutate rev_work.dxf (translate entity 300 by dx=2.0 and modify text 305)
    let mut modified_src = std_src.replace(
        "0\nLINE\n5\n300\n8\nA-WALL\n370\n-1\n10\n0.0\n20\n0.0\n30\n0.0\n11\n4.0",
        "0\nLINE\n5\n300\n8\nA-WALL\n370\n-1\n10\n2.0\n20\n0.0\n30\n0.0\n11\n6.0",
    );
    modified_src = modified_src.replace("1\nNOTE\n", "1\nREVISED NOTE\n");
    std::fs::write(&rev_dxf, modified_src).unwrap();

    // Diff checkpoint snapshot vs mutated rev_work.dxf
    let diff = diff_dxf_drawings(
        cp_apply.snapshot_file_path.as_ref().unwrap(),
        None,
        &rev_dxf,
        None,
        1e-4,
        false,
        100,
    )
    .unwrap();
    assert!(!diff.identical);
    assert_eq!(diff.geometry_modified_count, 1);
    assert_eq!(diff.property_modified_count, 1);
    assert_eq!(diff.text_changes.len(), 1);
    assert_eq!(diff.text_changes[0].handle, "305");
    assert_eq!(diff.text_changes[0].before_text, "NOTE");
    assert_eq!(diff.text_changes[0].after_text, "REVISED NOTE");

    // Restore as copy + path traversal rejection
    assert!(preview_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManagePreviewRequest {
            checkpoint_action: "restore_as_copy".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: None,
            note: None,
            restore_target_path: Some("../escape.dxf".into()),
            overwrite: true,
            expected_source_fingerprint: None,
            project_id: None,
            project_revision: None,
        },
    )
    .is_err());

    let copy_prev = preview_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManagePreviewRequest {
            checkpoint_action: "restore_as_copy".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: None,
            note: None,
            restore_target_path: Some("restored_copy.dxf".into()),
            overwrite: true,
            expected_source_fingerprint: None,
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    let copy_res = apply_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManageApplyRequest {
            checkpoint_action: "restore_as_copy".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: None,
            note: None,
            restore_target_path: Some("restored_copy.dxf".into()),
            overwrite: true,
            expected_source_fingerprint: copy_prev.source_fingerprint,
            preview_token: copy_prev.preview_token.unwrap(),
            approved: true,
            approval_reference: "CAD-X6-RESTORE-COPY".into(),
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    assert_eq!(copy_res.post_operation_fingerprint, baseline_sha);

    // Restore in place (creates mandatory pre-restore backup checkpoint)
    let ip_prev = preview_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManagePreviewRequest {
            checkpoint_action: "restore_in_place".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: None,
            note: None,
            restore_target_path: None,
            overwrite: false,
            expected_source_fingerprint: None,
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    let ip_res = apply_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManageApplyRequest {
            checkpoint_action: "restore_in_place".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: Some("v1_baseline".into()),
            label: None,
            note: None,
            restore_target_path: None,
            overwrite: false,
            expected_source_fingerprint: ip_prev.source_fingerprint,
            preview_token: ip_prev.preview_token.unwrap(),
            approved: true,
            approval_reference: "CAD-X6-RESTORE-IP".into(),
            project_id: None,
            project_revision: None,
        },
    )
    .unwrap();
    assert_eq!(ip_res.post_operation_fingerprint, baseline_sha);
    assert!(ip_res.pre_restore_backup_checkpoint_id.is_some());
    let listed = list_dxf_checkpoints(&rev_dxf, Some(dir.path()), Some("proj_main")).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|c| c.integrity_verified));

    // Tamper check: corrupting backup snapshot causes integrity failure on restore
    let backup_snap = dir
        .path()
        .join(".cemp/cad_checkpoints/proj_main")
        .join(ip_res.pre_restore_backup_checkpoint_id.as_ref().unwrap())
        .join("snapshot.dxf");
    std::fs::write(&backup_snap, b"CORRUPTED").unwrap();
    assert!(preview_dxf_checkpoint_manage(
        &rev_dxf,
        Some(dir.path()),
        &DxfCheckpointManagePreviewRequest {
            checkpoint_action: "restore_in_place".into(),
            doc_id: Some("proj_main".into()),
            checkpoint_id: ip_res.pre_restore_backup_checkpoint_id.clone(),
            label: None,
            note: None,
            restore_target_path: None,
            overwrite: false,
            expected_source_fingerprint: None,
            project_id: None,
            project_revision: None,
        },
    )
    .is_err());
}

#[test]
fn cad_x7_dxf_structural_grid_plan_foundation_callouts_rebar_and_sheet_workflows() {
    use cemp_dxf::{
        apply_dxf_civil2d, preview_dxf_civil2d, Civil2dAnalyticalSummary, Civil2dWorkflowRequest,
        DetailCalloutSpec, DxfCivil2dApplyRequest, DxfCivil2dPreviewRequest, ElevationMarkerSpec,
        FoundationAndFootingPlanDraftRequest, GridAxisSpec, IsolatedFootingSpec, NorthArrowSpec,
        PileCapSpec, PlanBeamSpec, PlanColumnSpec, PlanShearWallSpec, PlanSlabOpeningSpec,
        PlanSlabSpec, RebarAnnotationAndBarScheduleRequest, RebarItemSpec, SectionCutSpec,
        SectionElevationAndDetailCalloutsRequest, SheetRevisionEntry, StripFootingSpec,
        StructuralGridGenerateRequest, StructuralPlanElementsDraftRequest,
        StructuralSheetComposeRequest,
    };

    ensure_test_key();
    let dir = tempdir().unwrap();
    let base_dxf = write_base_dxf(dir.path());
    let work_dxf = dir.path().join("civil2d_work.dxf");
    std::fs::copy(&base_dxf, &work_dxf).unwrap();

    // Helper closure for preview -> apply cycle on work_dxf
    let run_cycle = |req: Civil2dWorkflowRequest, ref_id: &str| {
        let prev = preview_dxf_civil2d(
            &work_dxf,
            &DxfCivil2dPreviewRequest {
                unit_override: None,
                project_id: Some("PROJ_CADX7".into()),
                project_revision: Some(1),
                chunk_size: None,
                request: req.clone(),
            },
        )
        .unwrap();
        apply_dxf_civil2d(
            &work_dxf,
            Some(dir.path()),
            &DxfCivil2dApplyRequest {
                unit_override: None,
                project_id: Some("PROJ_CADX7".into()),
                project_revision: Some(1),
                chunk_size: None,
                expected_source_fingerprint: prev.batch_preview.source_fingerprint.clone(),
                preview_token: prev.batch_preview.preview_token.clone(),
                approved: true,
                approval_reference: ref_id.into(),
                output_path: None,
                request: req,
            },
        )
        .unwrap()
    };

    // 1. #85 Structural Grid Generate (rotated 15 deg)
    let grid_rep = run_cycle(
        Civil2dWorkflowRequest::StructuralGridGenerate(StructuralGridGenerateRequest {
            origin_m: [1.0, 2.0],
            rotation_deg: 15.0,
            x_axes: vec![
                GridAxisSpec {
                    label: "A".into(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "B".into(),
                    offset_m: 5.0,
                },
                GridAxisSpec {
                    label: "C".into(),
                    offset_m: 11.0,
                },
            ],
            y_axes: vec![
                GridAxisSpec {
                    label: "1".into(),
                    offset_m: 0.0,
                },
                GridAxisSpec {
                    label: "2".into(),
                    offset_m: 4.5,
                },
                GridAxisSpec {
                    label: "3".into(),
                    offset_m: 9.0,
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
        "CAD-X7-GRID",
    );
    assert!(grid_rep.readback_verified);
    match &grid_rep.analytical_summary {
        Civil2dAnalyticalSummary::StructuralGrid {
            grid_intersections_m,
            x_total_span_m,
            y_total_span_m,
            grid_line_handles,
            bubble_insert_handles,
            dimension_handles,
            ..
        } => {
            assert_eq!(grid_intersections_m.len(), 9);
            assert!((x_total_span_m - 11.0).abs() < 1e-9);
            assert!((y_total_span_m - 9.0).abs() < 1e-9);
            assert_eq!(grid_line_handles.len(), 6);
            assert_eq!(bubble_insert_handles.len(), 12);
            assert_eq!(dimension_handles.len(), 6);
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // 2. #86 Structural Plan Elements Draft (columns, wall, trimmed beam, slab + opening)
    let plan_rep = run_cycle(
        Civil2dWorkflowRequest::StructuralPlanElementsDraft(StructuralPlanElementsDraftRequest {
            columns: vec![
                PlanColumnSpec {
                    id: "S101".into(),
                    center_m: [0.0, 0.0],
                    shape: Some("rect".into()),
                    width_m: Some(0.50),
                    depth_m: Some(0.50),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: None,
                },
                PlanColumnSpec {
                    id: "S102".into(),
                    center_m: [5.0, 0.0],
                    shape: Some("circle".into()),
                    width_m: None,
                    depth_m: None,
                    diameter_m: Some(0.60),
                    rotation_deg: 0.0,
                    layer: None,
                },
            ],
            shear_walls: vec![PlanShearWallSpec {
                id: "P101".into(),
                start_m: [0.0, 4.5],
                end_m: [3.0, 4.5],
                thickness_m: 0.25,
                layer: None,
            }],
            beams: vec![PlanBeamSpec {
                id: "K101".into(),
                start_m: [0.0, 0.0],
                end_m: [5.0, 0.0],
                width_m: 0.30,
                height_cm: Some(60.0),
                layer: None,
            }],
            slabs: vec![PlanSlabSpec {
                id: "D101".into(),
                boundary_m: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.5], [0.0, 4.5]],
                thickness_cm: Some(15.0),
                label_point_m: None,
                layer: None,
            }],
            slab_openings: vec![PlanSlabOpeningSpec {
                id: Some("B1".into()),
                boundary_m: vec![[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5]],
                layer: None,
            }],
            trim_beams_at_supports: true,
            include_beam_centerlines: true,
            include_hatch: true,
            hatch_pattern: "ANSI31".into(),
            hatch_scale: 0.35,
            tag_text_height_m: 0.25,
        }),
        "CAD-X7-PLAN",
    );
    assert!(plan_rep.readback_verified);
    match &plan_rep.analytical_summary {
        Civil2dAnalyticalSummary::StructuralPlan {
            total_concrete_plan_area_m2,
            trimmed_beam_count,
            created_column_handles,
            created_wall_handles,
            created_beam_handles,
            created_slab_handles,
            ..
        } => {
            assert_eq!(*trimmed_beam_count, 1);
            assert!(*total_concrete_plan_area_m2 > 22.0);
            assert!(!created_column_handles.is_empty());
            assert!(!created_wall_handles.is_empty());
            assert_eq!(created_beam_handles.len(), 3);
            assert_eq!(created_slab_handles.len(), 4);
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // 3. #87 Foundation & Footing Plan Draft
    let fnd_rep = run_cycle(
        Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(
            FoundationAndFootingPlanDraftRequest {
                isolated_footings: vec![IsolatedFootingSpec {
                    id: "T101".into(),
                    center_m: [0.0, 0.0],
                    footing_lx_m: 2.0,
                    footing_ly_m: 2.0,
                    footing_depth_cm: Some(50.0),
                    pedestal_bx_m: Some(0.50),
                    pedestal_hy_m: Some(0.50),
                    blinding_offset_m: 0.10,
                    rotation_deg: 0.0,
                    include_dimensions: true,
                }],
                strip_footings: vec![StripFootingSpec {
                    id: "ST1".into(),
                    start_m: [0.0, 0.0],
                    end_m: [5.0, 0.0],
                    web_width_m: 0.40,
                    base_width_m: 1.20,
                    blinding_offset_m: 0.10,
                }],
                pile_caps: vec![PileCapSpec {
                    id: "KB1".into(),
                    boundary_m: vec![[8.0, 0.0], [11.0, 0.0], [11.0, 3.0], [8.0, 3.0]],
                    pile_centers_m: vec![[8.8, 0.8], [10.2, 0.8], [8.8, 2.2], [10.2, 2.2]],
                    pile_diameter_m: 0.60,
                    blinding_offset_m: 0.10,
                }],
                tag_text_height_m: 0.25,
            },
        ),
        "CAD-X7-FNDN",
    );
    assert!(fnd_rep.readback_verified);
    match &fnd_rep.analytical_summary {
        Civil2dAnalyticalSummary::FoundationPlan {
            total_footing_footprint_m2,
            total_blinding_footprint_m2,
            created_footing_handles,
            created_blinding_handles,
            created_pile_handles,
            ..
        } => {
            // 4.0 + 6.0 + 9.0 = 19.0
            assert!((total_footing_footprint_m2 - 19.0).abs() < 1e-6);
            // (2.2*2.2) + (5.2*1.4) = 4.84 + 7.28 = 12.12
            assert!((total_blinding_footprint_m2 - 12.12).abs() < 1e-6);
            assert!(!created_footing_handles.is_empty());
            assert_eq!(created_blinding_handles.len(), 2);
            assert_eq!(created_pile_handles.len(), 12);
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // 4. #88 Section, Elevation & Detail Callouts
    let cal_rep = run_cycle(
        Civil2dWorkflowRequest::SectionElevationAndDetailCallouts(
            SectionElevationAndDetailCalloutsRequest {
                section_cuts: vec![SectionCutSpec {
                    section_label: "A".into(),
                    sheet_ref: "S-201".into(),
                    start_m: [-1.0, 2.25],
                    end_m: [6.0, 2.25],
                    view_direction: "left".into(),
                    bubble_radius_m: 0.45,
                }],
                elevation_markers: vec![
                    ElevationMarkerSpec {
                        point_m: [1.0, 2.0],
                        elevation_value_m: 0.0,
                        marker_style: "section_triangle".into(),
                        label_prefix: Some("FLOOR".into()),
                        text_height_m: 0.25,
                    },
                    ElevationMarkerSpec {
                        point_m: [3.0, 2.0],
                        elevation_value_m: 3.5,
                        marker_style: "plan_circle".into(),
                        label_prefix: None,
                        text_height_m: 0.25,
                    },
                ],
                detail_callouts: vec![DetailCalloutSpec {
                    detail_id: "D1".into(),
                    sheet_ref: "S-301".into(),
                    center_m: [0.0, 0.0],
                    radius_m: 0.80,
                    bubble_point_m: [2.0, -1.5],
                    bubble_radius_m: 0.45,
                }],
                north_arrow: Some(NorthArrowSpec {
                    origin_m: [14.0, 8.0],
                    radius_m: 0.80,
                    north_angle_deg: 20.0,
                }),
                symbol_layer: None,
            },
        ),
        "CAD-X7-CALLOUT",
    );
    assert!(cal_rep.readback_verified);
    match &cal_rep.analytical_summary {
        Civil2dAnalyticalSummary::SectionElevationCallouts {
            formatted_elevations,
            created_north_arrow_handle,
            ..
        } => {
            assert_eq!(formatted_elevations, &vec!["FLOOR ±0.00", "+3.50"]);
            assert!(created_north_arrow_handle.is_some());
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // 5. #89 Rebar Annotation & Bar Schedule
    let rebar_rep = run_cycle(
        Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(
            RebarAnnotationAndBarScheduleRequest {
                items: vec![
                    RebarItemSpec {
                        bar_mark: "12".into(),
                        bar_kind: Some("longitudinal".into()),
                        diameter_mm: 16,
                        count: 8,
                        spacing_cm: None,
                        geometry_points_m: vec![[0.0, 0.0], [4.55, 0.0]],
                        stirrup_box_m: None,
                        hook_length_m: 0.15,
                        cutting_length_m: None, // 4.55 + 2*0.15 = 4.85 m
                        callout_point_m: None,
                    },
                    RebarItemSpec {
                        bar_mark: "14".into(),
                        bar_kind: Some("stirrup".into()),
                        diameter_mm: 10,
                        count: 20,
                        spacing_cm: Some(15.0),
                        geometry_points_m: vec![[2.0, -2.0]],
                        stirrup_box_m: Some([0.25, 0.50]),
                        hook_length_m: 0.10,
                        cutting_length_m: None, // 2*(0.25+0.50) + 0.20 = 1.70 m
                        callout_point_m: None,
                    },
                ],
                table_insertion_point_m: [20.0, 10.0],
                table_title: None,
                steel_density_kg_m3: 7850.0,
                text_height_m: 0.25,
                section_dot_visual_scale: 1.5,
            },
        ),
        "CAD-X7-REBAR",
    );
    assert!(rebar_rep.readback_verified);
    match &rebar_rep.analytical_summary {
        Civil2dAnalyticalSummary::RebarSchedule {
            total_length_by_diameter_m,
            grand_total_steel_mass_kg,
            bar_schedule_table,
            created_table_handles,
            ..
        } => {
            assert!((total_length_by_diameter_m[&16] - 38.80).abs() < 1e-6);
            assert!((total_length_by_diameter_m[&10] - 34.00).abs() < 1e-6);
            let expected_mass = 38.80 * (std::f64::consts::PI * 0.016_f64.powi(2) / 4.0 * 7850.0)
                + 34.00 * (std::f64::consts::PI * 0.010_f64.powi(2) / 4.0 * 7850.0);
            assert!((grand_total_steel_mass_kg - expected_mass).abs() < 1e-6);
            assert_eq!(bar_schedule_table.rows.len(), 2);
            assert!(!created_table_handles.is_empty());
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // 6. #90 Structural Sheet Compose (ISO_A1 at 1:50)
    let mut tb_attrs = BTreeMap::new();
    tb_attrs.insert("PROJECT_NAME".into(), "CEMP_TOWER_B2".into());
    tb_attrs.insert("SHEET_NO".into(), "S-101".into());
    tb_attrs.insert("SHEET_TITLE".into(), "GROUND_FLOOR_PLAN".into());
    tb_attrs.insert("SCALE".into(), "1:50".into());
    tb_attrs.insert("REVISION".into(), "R1".into());
    let sheet_rep = run_cycle(
        Civil2dWorkflowRequest::StructuralSheetCompose(StructuralSheetComposeRequest {
            origin_m: [-5.0, -5.0],
            sheet_size: "ISO_A1".into(),
            orientation: "landscape".into(),
            drawing_scale: 50.0,
            titleblock_attributes: tb_attrs,
            revisions: vec![SheetRevisionEntry {
                rev: "R1".into(),
                date: "2026-11-22".into(),
                description: "Issued for Construction".into(),
                author: Some("CEMP".into()),
            }],
            general_notes: vec!["Concrete C30/37, Rebar B420C.".into()],
            bootstrap_standard_layers: true,
            include_layer_legend: true,
            sheet_layer: None,
        }),
        "CAD-X7-SHEET",
    );
    assert!(sheet_rep.readback_verified);
    match &sheet_rep.analytical_summary {
        Civil2dAnalyticalSummary::StructuralSheet {
            sheet_width_m,
            sheet_height_m,
            usable_drawing_area_bbox_m,
            titleblock_bbox_m,
            titleblock_insert_handle,
            bootstrapped_layers,
            ..
        } => {
            assert!((sheet_width_m - 42.05).abs() < 1e-6);
            assert!((sheet_height_m - 29.70).abs() < 1e-6);
            // Usable area strictly left of titleblock (disjoint X ranges)
            assert!(usable_drawing_area_bbox_m[2] < titleblock_bbox_m[0]);
            assert!(titleblock_insert_handle.is_some());
            assert!(bootstrapped_layers.len() >= 10);
        }
        other => panic!("unexpected summary: {other:?}"),
    }

    // Failure checks: pedestal > footing, unsupported rebar dia Ø15, missing SHEET_NO
    assert!(preview_dxf_civil2d(
        &work_dxf,
        &DxfCivil2dPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            request: Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(
                FoundationAndFootingPlanDraftRequest {
                    isolated_footings: vec![IsolatedFootingSpec {
                        id: "BAD_F".into(),
                        center_m: [0.0, 0.0],
                        footing_lx_m: 1.0,
                        footing_ly_m: 1.0,
                        footing_depth_cm: None,
                        pedestal_bx_m: Some(1.5),
                        pedestal_hy_m: Some(0.5),
                        blinding_offset_m: 0.0,
                        rotation_deg: 0.0,
                        include_dimensions: false,
                    }],
                    strip_footings: vec![],
                    pile_caps: vec![],
                    tag_text_height_m: 0.25,
                },
            ),
        },
    )
    .is_err());

    assert!(preview_dxf_civil2d(
        &work_dxf,
        &DxfCivil2dPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            request: Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(
                RebarAnnotationAndBarScheduleRequest {
                    items: vec![RebarItemSpec {
                        bar_mark: "99".into(),
                        bar_kind: Some("longitudinal".into()),
                        diameter_mm: 15,
                        count: 4,
                        spacing_cm: None,
                        geometry_points_m: vec![[0.0, 0.0], [2.0, 0.0]],
                        stirrup_box_m: None,
                        hook_length_m: 0.0,
                        cutting_length_m: None,
                        callout_point_m: None,
                    }],
                    table_insertion_point_m: [0.0, 0.0],
                    table_title: None,
                    steel_density_kg_m3: 7850.0,
                    text_height_m: 0.25,
                    section_dot_visual_scale: 1.5,
                },
            ),
        },
    )
    .is_err());

    let mut bad_tb = BTreeMap::new();
    bad_tb.insert("PROJECT_NAME".into(), "X".into());
    bad_tb.insert("SHEET_TITLE".into(), "Y".into());
    bad_tb.insert("SCALE".into(), "1:50".into());
    assert!(preview_dxf_civil2d(
        &work_dxf,
        &DxfCivil2dPreviewRequest {
            unit_override: None,
            project_id: None,
            project_revision: None,
            chunk_size: None,
            request: Civil2dWorkflowRequest::StructuralSheetCompose(
                StructuralSheetComposeRequest {
                    origin_m: [0.0, 0.0],
                    sheet_size: "ISO_A1".into(),
                    orientation: "landscape".into(),
                    drawing_scale: 50.0,
                    titleblock_attributes: bad_tb,
                    revisions: vec![],
                    general_notes: vec![],
                    bootstrap_standard_layers: false,
                    include_layer_legend: false,
                    sheet_layer: None,
                },
            ),
        },
    )
    .is_err());
}
