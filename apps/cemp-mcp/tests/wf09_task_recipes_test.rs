mod common;

use cemp_adapter_api::McpProfile;
use cemp_dxf::{
    apply_dxf_batch, preview_dxf_batch, DrawingDeliverableIntent, DxfBatchApplyRequest,
    DxfBatchPreviewRequest, DxfDrawingUnits, DxfExportOptions, DxfMutationOp, DxfPolylineEncoding,
    DxfVertex2D, DxfWriter, GridAxisSpec, StructuralGridGenerateRequest,
};
use cemp_geometry::GeometryModel;
use cemp_mcp::tools::handle_project_init;
use cemp_mcp::workflows::{
    execute_dwg_to_sap_building_frame_recipe, execute_existing_drawing_takeoff_recipe,
    execute_existing_sdb_table_update_recipe, execute_new_2d_structural_sheet_recipe,
    execute_two_revision_comparison_recipe, CadEngineeringInputs, CadLayerMappingRules,
    M11StorySpec,
};
use cemp_mcp::CempServer;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf09_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn seed_structural_frame_dxf(ws: &Path, rel_path: &str, beam_end_x: f64) {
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
            approval_reference: "wf09-seed".to_string(),
            output_path: Some(abs.to_string_lossy().to_string()),
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
}

#[tokio::test]
async fn wf09_all_five_recipes_execute_explain_repeat_and_reharvest_on_new_revision() {
    common::configure_test_signing_key();
    let ws = temp_dir("recipes");
    let proj = handle_project_init(&ws, "WF09 Recipes", Some("SI_M_KN")).unwrap();
    let project_id = proj.project_id;
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    // 1. Recipe: new_2d_structural_sheet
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

    let sheet_r1 = execute_new_2d_structural_sheet_recipe(&ws, "rev1.dxf", &intent, true, None)
        .expect("new 2d structural sheet rev1");
    assert_eq!(sheet_r1.status, "completed");
    assert_eq!(sheet_r1.handover.repeat_execution_effect, "fresh_execution");
    assert!(sheet_r1.handover.artifacts_produced[0].verified_on_reopen);

    // Repeat execution on SAME revision -> explainable idempotent reuse
    let sheet_repeat = execute_new_2d_structural_sheet_recipe(
        &ws,
        "rev1.dxf",
        &intent,
        true,
        Some(&sheet_r1.handover),
    )
    .expect("repeat sheet same revision");
    assert_eq!(
        sheet_repeat.handover.repeat_execution_effect,
        "idempotent_reused_same_revision"
    );
    assert!(!sheet_repeat.handover.reharvested_from_stale);

    // 2. Recipe: existing_drawing_takeoff
    let takeoff = execute_existing_drawing_takeoff_recipe(
        &ws,
        "rev1.dxf",
        Some(DxfDrawingUnits::Meters),
        &[],
        false,
        None,
    )
    .expect("existing drawing takeoff");
    assert_eq!(takeoff.status, "completed");
    assert!(takeoff.handover.can_rerun_from_sources);

    // 3. Recipe: two_revision_comparison (rev1 vs rev2 with modified beam span)
    seed_structural_frame_dxf(&ws, "cad/frame_r1.dxf", 6.0);
    seed_structural_frame_dxf(&ws, "cad/frame_r2.dxf", 7.5);

    // Verify reharvest when running takeoff on new revision with prior rev1 handover
    let takeoff_r2 = execute_existing_drawing_takeoff_recipe(
        &ws,
        "cad/frame_r2.dxf",
        Some(DxfDrawingUnits::Meters),
        &[],
        false,
        Some(&takeoff.handover),
    )
    .expect("takeoff rev2");
    assert_eq!(
        takeoff_r2.handover.repeat_execution_effect,
        "reharvested_on_new_revision"
    );
    assert!(takeoff_r2.handover.reharvested_from_stale);

    let cmp_inputs = CadEngineeringInputs {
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

    let cmp = execute_two_revision_comparison_recipe(
        &ws,
        "cad/frame_r1.dxf",
        "cad/frame_r2.dxf",
        Some(DxfDrawingUnits::Meters),
        &CadLayerMappingRules::default(),
        &cmp_inputs,
        None,
    )
    .expect("two revision comparison");
    assert_eq!(cmp.status, "completed");
    assert!(!cmp.handover.changed_entity_ids.is_empty());

    // 4. Recipe: dwg_to_sap_building_frame (`partial_needs_input` when unapproved, `completed` when approved)
    let paused_frame = execute_dwg_to_sap_building_frame_recipe(
        &ws,
        &server.sap2000_runtime,
        &project_id,
        "cad/frame_r1.dxf",
        "models/frame.sdb",
        &CadLayerMappingRules::default(),
        &cmp_inputs,
        false,
        true,
        None,
    )
    .await
    .expect("paused frame recipe");
    assert_eq!(paused_frame.status, "partial_needs_input");

    if cfg!(all(windows, target_arch = "x86_64")) {
        let built_frame = execute_dwg_to_sap_building_frame_recipe(
            &ws,
            &server.sap2000_runtime,
            &project_id,
            "cad/frame_r1.dxf",
            "models/frame.sdb",
            &CadLayerMappingRules::default(),
            &cmp_inputs,
            true,
            true,
            None,
        )
        .await
        .expect("dwg_to_sap_building_frame completed");
        assert_eq!(built_frame.status, "completed");
        assert_eq!(built_frame.payload["sap2000_build"]["status"], "APPLIED");
        assert!(
            !built_frame.handover.artifacts_produced[0].verified_on_reopen,
            "Mock DWG-to-SAP run must NOT report verified_on_reopen=true"
        );
        assert!(ws.join("m11/extended_model.json").exists());
        // 5. Recipe: existing_sdb_table_update against baseline.sdb
        let src_rel = "models/baseline.sdb";
        let dst_rel = "models/frame_updated.sdb";
        fs::create_dir_all(ws.join("models")).unwrap();
        fs::write(ws.join(src_rel), b"; SAP2000 WF-09 baseline\n").unwrap();
        let src_sha = format!("{:x}", Sha256::digest(fs::read(ws.join(src_rel)).unwrap()));

        let snapshot: cemp_structural::Sap2000SemanticSnapshot = serde_json::from_value(json!({
            "project_id": project_id,
            "revision_id": "R01",
            "source_sha256": src_sha,
            "unit_preset": "kn_meter_c",
            "joint_coords": { "J1": [0.0, 0.0, 0.0] },
            "frame_assignments": { "C1": "C40X40" },
            "area_assignments": {},
            "load_assignments": {},
            "table_revisions": {},
            "mesh_signature": "mesh-r1",
            "unmanaged_attributes": { "TENDON_1": "PT-Profile" },
            "existing_result_cases": ["DEAD"]
        }))
        .unwrap();

        let plan: cemp_structural::Sap2000PreservingEditPlan = serde_json::from_value(json!({
        "plan_id": "wf09-edit-1",
        "source_model_file": src_rel,
        "source_revision_id": "R01",
        "source_sha256": src_sha,
        "target_destination": dst_rel,
        "operations": [{ "op": "reassign_frame_section", "frame_name": "C1", "new_section": "C50X50" }]
    }))
    .unwrap();

        let sdb_upd = execute_existing_sdb_table_update_recipe(
            &ws,
            &server.sap2000_runtime,
            src_rel,
            dst_rel,
            "Frame Section Assignments",
            &snapshot,
            &plan,
            true,
            true,
            None,
        )
        .await
        .expect("existing_sdb_table_update completed");
        assert_eq!(sdb_upd.status, "completed");
        assert!(ws.join(dst_rel).exists());
    }

    assert!(
        cmp.handover
            .broken_links
            .iter()
            .any(|l| l == "sap2000_analysis_results"),
        "Revision 2 geometry change must invalidate downstream SAP2000 analysis results"
    );

    let _ = fs::remove_dir_all(&ws);
}
