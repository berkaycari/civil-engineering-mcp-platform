use cemp_dxf::{
    expand_block_hierarchy_checked, inspect_dxf_blocks_and_text, query_dxf_entities, DxfBboxQuery,
    DxfBlockDefinition, DxfBlocksAndTextRequest, DxfCadEntityKind, DxfDimensionSubtype,
    DxfDrawingUnits, DxfError, DxfPropertyFilter, DxfQueryRequest,
};
use cemp_geometry::Point3;
use std::path::Path;
use tempfile::tempdir;

const DASK_PAFTA_PATH: &str = r"C:\Users\Berkay\Desktop\dask yarışma\05_Yonetim_Merkezi\data\phase10\r04-cad-native-2\Pafta.dxf";

#[test]
fn h3_2_extracts_rich_cad_entities_layers_hatches_and_preserves_unsupported() {
    let dir = tempdir().unwrap();
    let dxf_path = dir.path().join("rich_entities.dxf");

    // Rich ASCII DXF in Millimeters ($INSUNITS=4) containing:
    // - Layer table with FROZEN (1) + LOCKED (4) + OFF (-7 color)
    // - BLOCK + ATTDEF + nested INSERT
    // - LINE (with non-zero Z), 3DFACE, 3DPOLY, TEXT, MTEXT, INSERT+ATTRIB, DIMENSION (overridden),
    //   SPLINE, ELLIPSE, HATCH, and an unsupported MULTILEADER entity.
    let content = "\
0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n\
0\nLAYER\n2\nWALLS\n70\n4\n62\n1\n6\nDASHED\n290\n1\n370\n30\n\
0\nLAYER\n2\nFROZEN_NOTES\n70\n1\n62\n-3\n6\nCONTINUOUS\n290\n0\n370\n-3\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\nCOL_TAG\n70\n2\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nATTDEF\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n250.0\n1\nC1\n2\nCOL_ID\n3\nColumn ID\n70\n0\n\
0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n300.0\n21\n0.0\n31\n0.0\n\
0\nENDBLK\n\
0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\nA1\n8\nWALLS\n10\n0.0\n20\n0.0\n30\n3000.0\n11\n5000.0\n21\n0.0\n31\n3000.0\n\
0\nTEXT\n5\nA2\n8\nFROZEN_NOTES\n10\n1000.0\n20\n2000.0\n30\n0.0\n40\n300.0\n1\nAXIS A-1\n50\n0.0\n\
0\nMTEXT\n5\nA3\n8\nWALLS\n10\n1500.0\n20\n2500.0\n30\n0.0\n40\n250.0\n41\n1200.0\n1\n{\\fArial|b1;SLAB T=200mm\\PC30/37}\n\
0\nINSERT\n5\nA4\n8\nWALLS\n66\n1\n2\nCOL_TAG\n10\n2000.0\n20\n3000.0\n30\n0.0\n41\n1.0\n42\n1.0\n43\n1.0\n50\n90.0\n\
0\nATTRIB\n5\nA5\n8\nWALLS\n10\n2050.0\n20\n3050.0\n30\n0.0\n40\n200.0\n1\nS104\n2\nCOL_ID\n70\n0\n\
0\nSEQEND\n5\nA6\n8\nWALLS\n\
0\nDIMENSION\n5\nA7\n8\nWALLS\n2\n*D1\n10\n5000.0\n20\n0.0\n30\n0.0\n11\n2500.0\n21\n500.0\n31\n0.0\n70\n0\n1\nFAKE 9999mm\n42\n5000.0\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n5000.0\n24\n0.0\n34\n0.0\n\
0\nELLIPSE\n5\nA8\n8\nWALLS\n10\n1000.0\n20\n1000.0\n30\n0.0\n11\n500.0\n21\n0.0\n31\n0.0\n40\n0.5\n41\n0.0\n42\n6.283185307179586\n\
0\nSPLINE\n5\nA9\n8\nWALLS\n70\n8\n71\n2\n72\n4\n73\n3\n74\n0\n40\n0.0\n40\n0.0\n40\n1.0\n40\n1.0\n10\n0.0\n20\n0.0\n30\n0.0\n10\n500.0\n20\n1000.0\n30\n200.0\n10\n1000.0\n20\n0.0\n30\n0.0\n\
0\n3DFACE\n5\nAA\n8\nWALLS\n10\n0.0\n20\n0.0\n30\n1000.0\n11\n1000.0\n21\n0.0\n31\n1000.0\n12\n1000.0\n22\n1000.0\n32\n2000.0\n13\n0.0\n23\n1000.0\n33\n2000.0\n70\n0\n\
0\nPOLYLINE\n5\nAB\n8\nWALLS\n66\n1\n70\n8\n\
0\nVERTEX\n5\nAC\n8\nWALLS\n70\n32\n10\n0.0\n20\n0.0\n30\n500.0\n\
0\nVERTEX\n5\nAD\n8\nWALLS\n70\n32\n10\n2000.0\n20\n1000.0\n30\n1500.0\n\
0\nSEQEND\n5\nAE\n8\nWALLS\n\
0\nHATCH\n5\nAF\n8\nWALLS\n2\nANSI31\n70\n0\n71\n1\n75\n0\n52\n45.0\n41\n10.0\n91\n1\n10\n0.0\n20\n0.0\n30\n0.0\n10\n1000.0\n20\n1000.0\n30\n0.0\n98\n1\n\
0\nMULTILEADER\n5\nB0\n8\nWALLS\n302\nBEAM B-101\n\
0\nENDSEC\n\
0\nEOF\n";

    std::fs::write(&dxf_path, content).unwrap();

    let blocks_report = inspect_dxf_blocks_and_text(
        &dxf_path,
        &DxfBlocksAndTextRequest {
            include_block_entities: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(blocks_report.source_units, DxfDrawingUnits::Millimeters);

    // Layer visual properties + frozen/locked/off state preserved cleanly
    let walls = blocks_report
        .layers
        .iter()
        .find(|l| l.name == "WALLS")
        .expect("WALLS layer missing");
    assert!(walls.is_locked);
    assert!(!walls.is_frozen);
    assert!(walls.is_on);
    assert_eq!(walls.linetype, "DASHED");

    let frozen = blocks_report
        .layers
        .iter()
        .find(|l| l.name == "FROZEN_NOTES")
        .expect("FROZEN_NOTES layer missing");
    assert!(frozen.is_frozen);
    assert!(!frozen.is_on);
    assert!(!frozen.is_plotted);

    let col_block = blocks_report
        .blocks
        .iter()
        .find(|b| b.name == "COL_TAG")
        .expect("COL_TAG block missing");
    assert_eq!(col_block.attribute_definitions.len(), 1);
    assert_eq!(col_block.attribute_definitions[0].tag, "COL_ID");
    assert_eq!(col_block.entity_count, 2);

    // Query all entities in page 1
    let resp = query_dxf_entities(&dxf_path, &DxfQueryRequest::default()).unwrap();
    assert_eq!(resp.counts_by_type.get("HATCH"), Some(&1));
    assert_eq!(resp.counts_by_type.get("MULTILEADER"), Some(&1));
    assert_eq!(resp.counts_by_type.get("3DFACE"), Some(&1));
    assert_eq!(resp.counts_by_type.get("3DPOLY"), Some(&1));
    assert_eq!(resp.counts_by_type.get("SPLINE"), Some(&1));
    assert_eq!(resp.counts_by_type.get("ELLIPSE"), Some(&1));
    assert_eq!(resp.counts_by_type.get("DIMENSION"), Some(&1));
    assert_eq!(resp.counts_by_type.get("INSERT"), Some(&1));
    assert_eq!(resp.counts_by_type.get("TEXT"), Some(&1));
    assert_eq!(resp.counts_by_type.get("MTEXT"), Some(&1));

    // Verify 3D coordinates are preserved in SI meters (not flattened to XY)
    let line = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "LINE")
        .unwrap();
    match &line.kind {
        DxfCadEntityKind::Line { start, end, .. } => {
            assert!((start.z.value() - 3.0).abs() < 1e-9);
            assert!((end.x.value() - 5.0).abs() < 1e-9);
        }
        other => panic!("expected LINE, got {other:?}"),
    }

    // Verify DIMENSION never trusts override_text ("FAKE 9999mm") as geometric actual_measurement (5.0 m)
    let dim = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "DIMENSION")
        .unwrap();
    match &dim.kind {
        DxfCadEntityKind::Dimension {
            subtype,
            actual_measurement,
            override_text,
            is_text_overridden,
            ..
        } => {
            assert_eq!(*subtype, DxfDimensionSubtype::LinearOrAligned);
            assert!((*actual_measurement - 5.0).abs() < 1e-9);
            assert_eq!(override_text.as_deref(), Some("FAKE 9999mm"));
            assert!(*is_text_overridden);
        }
        other => panic!("expected DIMENSION, got {other:?}"),
    }

    // Verify MTEXT plain text extraction + raw preservation
    let mtext = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "MTEXT")
        .unwrap();
    match &mtext.kind {
        DxfCadEntityKind::MText {
            raw_text,
            plain_text,
            ..
        } => {
            assert!(raw_text.contains("\\fArial"));
            assert_eq!(plain_text, "SLAB T=200mm\nC30/37");
        }
        other => panic!("expected MTEXT, got {other:?}"),
    }

    // Verify INSERT attributes preserved
    let ins = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "INSERT")
        .unwrap();
    match &ins.kind {
        DxfCadEntityKind::Insert {
            block_name,
            attributes,
            ..
        } => {
            assert_eq!(block_name, "COL_TAG");
            assert_eq!(attributes.len(), 1);
            assert_eq!(attributes[0].tag, "COL_ID");
            assert_eq!(attributes[0].value, "S104");
        }
        other => panic!("expected INSERT, got {other:?}"),
    }

    // Verify lossless raw capture for unsupported MULTILEADER and HATCH
    let hatch = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "HATCH")
        .unwrap();
    match &hatch.kind {
        DxfCadEntityKind::Hatch {
            pattern_name,
            raw_pairs,
            ..
        } => {
            assert_eq!(pattern_name, "ANSI31");
            assert!(!raw_pairs.is_empty());
        }
        other => panic!("expected HATCH, got {other:?}"),
    }
    let mleader = resp
        .entities
        .iter()
        .find(|e| e.entity_type == "MULTILEADER")
        .unwrap();
    match &mleader.kind {
        DxfCadEntityKind::Unsupported {
            entity_type,
            raw_pairs,
            ..
        } => {
            assert_eq!(entity_type, "MULTILEADER");
            assert!(raw_pairs
                .iter()
                .any(|p| p.code == 302 && p.value == "BEAM B-101"));
        }
        other => panic!("expected Unsupported MULTILEADER, got {other:?}"),
    }

    // Verify bbox + property filters + handle filter work accurately
    let text_filtered = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            property_filters: Some(DxfPropertyFilter {
                text_contains: Some("SLAB".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(text_filtered.total_matched_entities, 1);
    assert_eq!(text_filtered.entities[0].entity_type, "MTEXT");

    let handle_filtered = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            handles: Some(vec!["0xaf".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(handle_filtered.total_matched_entities, 1);
    assert_eq!(handle_filtered.entities[0].entity_type, "HATCH");
}

#[test]
fn h3_2_detects_cyclic_block_nesting_without_recursion_overflow() {
    let dummy_block = |name: &str, nested: Vec<&str>| DxfBlockDefinition {
        name: name.to_string(),
        layer: "0".to_string(),
        base_point: Point3::origin(),
        is_anonymous: false,
        is_xref: false,
        xref_path: None,
        description: None,
        is_in_paperspace: false,
        entity_count: nested.len(),
        counts_by_type: Default::default(),
        attribute_definitions: Vec::new(),
        nested_block_names: nested.into_iter().map(str::to_string).collect(),
        entities: Vec::new(),
    };

    let blocks = vec![
        dummy_block("BLK_A", vec!["BLK_B"]),
        dummy_block("BLK_B", vec!["BLK_A"]),
    ];

    let err = expand_block_hierarchy_checked(&blocks, "BLK_A", 32).unwrap_err();
    match err {
        DxfError::CyclicBlockReference { cycle_path } => {
            assert_eq!(cycle_path, vec!["BLK_A", "BLK_B", "BLK_A"]);
        }
        other => panic!("expected CyclicBlockReference, got {other:?}"),
    }
}

#[test]
fn h3_1_paginated_query_scales_above_10k_entities_and_detects_stale_fingerprint() {
    let dir = tempdir().unwrap();
    let dxf_path = dir.path().join("large_12k.dxf");

    let mut buf = String::with_capacity(1024 * 1024);
    buf.push_str("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for i in 0..10_500usize {
        let layer = if i % 2 == 0 { "GRID_X" } else { "GRID_Y" };
        let x = (i % 250) as f64;
        let y = (i / 250) as f64;
        buf.push_str(&format!(
            "0\nLINE\n5\n{:X}\n8\n{}\n10\n{:.3}\n20\n{:.3}\n30\n0.0\n11\n{:.3}\n21\n{:.3}\n31\n0.0\n",
            0x100 + i,
            layer,
            x,
            y,
            x + 1.0,
            y
        ));
    }
    buf.push_str("0\nENDSEC\n0\nEOF\n");
    std::fs::write(&dxf_path, &buf).unwrap();

    // First page limited to 500 entities matching layer GRID_X (5,250 total matches)
    let page1 = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            layer: Some("GRID_X".into()),
            limit: Some(500),
            offset: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page1.total_entities_in_drawing, 10_500);
    assert_eq!(page1.total_matched_entities, 5_250);
    assert_eq!(page1.returned_count, 500);
    assert!(page1.has_more);
    assert_eq!(page1.next_offset, Some(500));

    // Page 2 with valid drawing fingerprint succeeds
    let page2 = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            layer: Some("GRID_X".into()),
            expected_drawing_fingerprint: Some(page1.drawing_fingerprint.clone()),
            limit: Some(500),
            offset: page1.next_offset,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page2.returned_count, 500);
    assert_ne!(page1.entities[0].handle, page2.entities[0].handle);

    // BBox query shrinks matches deterministically
    let bbox_res = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            bbox: Some(DxfBboxQuery {
                min_x_m: 0.0,
                min_y_m: 0.0,
                max_x_m: 3.5,
                max_y_m: 1.5,
                min_z_m: None,
                max_z_m: None,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(bbox_res.total_matched_entities > 0 && bbox_res.total_matched_entities < 50);

    // Modify file and ensure stale pagination fails explicitly
    buf.push_str("\n");
    std::fs::write(&dxf_path, &buf).unwrap();
    let stale_err = query_dxf_entities(
        &dxf_path,
        &DxfQueryRequest {
            expected_drawing_fingerprint: Some(page1.drawing_fingerprint),
            offset: Some(1000),
            limit: Some(500),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(stale_err, DxfError::StaleDrawingRevision { .. }));
}

#[test]
fn h3_1_real_dask_pafta_read_only_copy_paginated_query_if_present() {
    let source = Path::new(DASK_PAFTA_PATH);
    if !source.is_file() {
        return;
    }

    // Strict READ-ONLY copy into isolated temp dir so DASK repository stays untouched
    let dir = tempdir().unwrap();
    let scratch_copy = dir.path().join("Pafta_copy.dxf");
    std::fs::copy(source, &scratch_copy).unwrap();

    // Unitless DXF without unit_override must fail closed
    let unitless_dxf = dir.path().join("unitless.dxf");
    std::fs::write(
        &unitless_dxf,
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n0\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let unitless_err = query_dxf_entities(&unitless_dxf, &DxfQueryRequest::default()).unwrap_err();
    assert!(matches!(
        unitless_err,
        DxfError::UnitlessDrawingWithoutOverride
    ));

    // Bounded paginated query against real 39,375-entity Pafta.dxf copy
    let start = std::time::Instant::now();
    let page1 = query_dxf_entities(
        &scratch_copy,
        &DxfQueryRequest {
            entity_types: Some(vec!["TEXT".into()]),
            limit: Some(250),
            offset: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(page1.source_units, DxfDrawingUnits::Millimeters);
    assert_eq!(page1.total_entities_in_drawing, 39_375);
    assert_eq!(page1.counts_by_type.get("LINE"), Some(&37_209));
    assert_eq!(page1.counts_by_type.get("CIRCLE"), Some(&543));
    assert_eq!(page1.counts_by_type.get("TEXT"), Some(&1_623));
    assert_eq!(page1.total_matched_entities, 1_623);
    assert_eq!(page1.returned_count, 250);
    assert!(page1.has_more);
    assert_eq!(page1.next_offset, Some(250));
    assert!(page1.layers_count >= 1_161);
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "Pafta query took too long: {elapsed:?}"
    );
}
