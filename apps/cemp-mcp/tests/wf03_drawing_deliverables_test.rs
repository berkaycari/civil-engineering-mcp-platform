mod common;

use cemp_dxf::{
    apply_isolated_drawing_revision, execute_checked_drawing_deliverable,
    preview_isolated_drawing_revision, query_dxf_entities, validate_drawing_intent_inputs,
    DrawingDeliverableIntent, DxfDrawingUnits, DxfMutationOp, DxfQueryRequest,
    FoundationAndFootingPlanDraftRequest, GridAxisSpec, IsolatedFootingSpec,
    StructuralGridGenerateRequest,
};
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf03_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn wf03_foundation_deliverable_validates_missing_inputs_then_drafts_and_verifies_readback() {
    common::configure_test_signing_key();
    let ws = temp_dir("foundation");

    // 1. Missing units/standards/level triggers structured preflight questions
    let incomplete = DrawingDeliverableIntent {
        project_id: Some("proj-wf03".to_string()),
        project_revision: Some(1),
        units: None,
        grid: None,
        foundation: None,
        framing: None,
        rebar_schedule: None,
        standard_label: None,
        level_label: None,
    };
    let preflight = validate_drawing_intent_inputs(&incomplete);
    assert!(!preflight.ready);
    assert!(preflight.missing_inputs.len() >= 4);

    // 2. Complete Turkish/English foundation intent builds DXF and reopens for readback QA
    let out_dxf = ws.join("temel_plani.dxf");
    let complete = DrawingDeliverableIntent {
        project_id: Some("proj-wf03".to_string()),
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
        foundation: Some(FoundationAndFootingPlanDraftRequest {
            isolated_footings: vec![
                IsolatedFootingSpec {
                    id: "TP-01".to_string(),
                    center_m: [0.0, 0.0],
                    footing_lx_m: 2.0,
                    footing_ly_m: 2.0,
                    footing_depth_cm: Some(50.0),
                    pedestal_bx_m: Some(0.5),
                    pedestal_hy_m: Some(0.5),
                    blinding_offset_m: 0.1,
                    rotation_deg: 0.0,
                    include_dimensions: true,
                },
                IsolatedFootingSpec {
                    id: "TP-02".to_string(),
                    center_m: [6.0, 5.0],
                    footing_lx_m: 2.2,
                    footing_ly_m: 2.2,
                    footing_depth_cm: Some(55.0),
                    pedestal_bx_m: Some(0.5),
                    pedestal_hy_m: Some(0.5),
                    blinding_offset_m: 0.1,
                    rotation_deg: 0.0,
                    include_dimensions: true,
                },
            ],
            strip_footings: vec![],
            pile_caps: vec![],
            tag_text_height_m: 0.25,
        }),
        framing: None,
        rebar_schedule: None,
        standard_label: Some("TBDY-2018 / TS-500".to_string()),
        level_label: Some("-1.50m Temel Kotu".to_string()),
    };

    let report = execute_checked_drawing_deliverable(&ws, &out_dxf, &complete)
        .expect("execute checked foundation deliverable");
    assert!(report.readback_verified);
    assert!(report.reopened_coverage.reconciles());
    assert!(report.reopened_coverage.total_discovered > 10);
    assert_eq!(report.units, DxfDrawingUnits::Meters);
    assert!(!report.quantity_summary.layers.is_empty());

    // 3. Isolated-copy targeted revision: move only targeted beam/footing handle while
    //    preserving untouched entities and keeping source file byte-identical.
    let entities = query_dxf_entities(
        &out_dxf,
        &DxfQueryRequest {
            offset: Some(0),
            limit: Some(50),
            unit_override: Some(DxfDrawingUnits::Meters),
            ..Default::default()
        },
    )
    .unwrap();
    let target_handle = entities
        .entities
        .iter()
        .find_map(|e| e.handle.clone())
        .expect("at least one entity with handle");
    let ops = vec![DxfMutationOp::Move {
        handles: vec![target_handle.clone()],
        delta_m: [0.25, 0.0, 0.0],
    }];

    let preview = preview_isolated_drawing_revision(
        &out_dxf,
        &[target_handle],
        &[],
        ops.clone(),
        Some("proj-wf03".to_string()),
        Some(1),
        Some(DxfDrawingUnits::Meters),
    )
    .expect("preview isolated revision");

    let rev_out = ws.join("temel_plani_rev2.dxf");
    let apply_res = apply_isolated_drawing_revision(
        &ws,
        &preview,
        &out_dxf,
        &rev_out,
        ops.clone(),
        true,
        "eng-approval-wf03",
        Some("proj-wf03".to_string()),
        Some(1),
        Some(DxfDrawingUnits::Meters),
    )
    .expect("apply isolated revision");

    assert!(apply_res.source_preserved_unchanged);
    assert!(apply_res.units_preserved);
    assert!(apply_res.untouched_entities_preserved);
    assert_ne!(apply_res.source_sha256_before, apply_res.output_sha256);

    // 4. Stale source rejection: mutate source bytes after preview and verify apply refuses
    let mut modified_src = fs::read(&out_dxf).unwrap();
    modified_src.extend_from_slice(b"\n");
    fs::write(&out_dxf, modified_src).unwrap();

    let rev_stale = ws.join("temel_plani_stale.dxf");
    let stale_err = apply_isolated_drawing_revision(
        &ws,
        &preview,
        &out_dxf,
        &rev_stale,
        ops,
        true,
        "eng-approval-wf03",
        Some("proj-wf03".to_string()),
        Some(1),
        Some(DxfDrawingUnits::Meters),
    )
    .expect_err("stale source must be rejected");
    assert!(stale_err.to_string().contains("Stale source DXF"));

    let _ = fs::remove_dir_all(&ws);
}
