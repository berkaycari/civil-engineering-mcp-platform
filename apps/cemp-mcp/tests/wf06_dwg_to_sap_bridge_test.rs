mod common;

use cemp_adapter_api::McpProfile;
use cemp_dxf::{
    apply_dxf_batch, preview_dxf_batch, DxfBatchApplyRequest, DxfBatchPreviewRequest,
    DxfDrawingUnits, DxfExportOptions, DxfMutationOp, DxfPolylineEncoding, DxfVertex2D, DxfWriter,
};
use cemp_geometry::GeometryModel;
use cemp_mcp::{
    tools::handle_project_init,
    workflows::{
        m11::M11StorySpec,
        m11_cad_bridge::{
            compute_cad_bridge_revision_delta, interpret_cad_for_m11,
            materialize_cad_to_sap2000_via_m11, CadEngineeringInputs, CadLayerMappingRules,
        },
    },
    CempServer,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf06_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

fn seed_frame_dxf(ws: &Path, rel_path: &str, beam_end_x: f64) {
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
            vertices: col_rect(6.0, 0.0),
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
            approval_reference: "wf06-seed".to_string(),
            output_path: Some(abs.to_string_lossy().to_string()),
            fail_on_chunk_index: None,
            operations: ops,
        },
    )
    .unwrap();
}

#[tokio::test]
async fn wf06_cad_interpretation_continuity_m11_sap2000_and_rev2_delta() {
    common::configure_test_signing_key();
    let ws = temp_workspace("cad_sap");
    let proj_res = handle_project_init(&ws, "WF06 Cad To Sap", Some("SI_M_KN")).unwrap();
    let project_id = proj_res.project_id;
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let rev1_rel = "cad/frame_rev1.dxf";
    seed_frame_dxf(&ws, rev1_rel, 6.0);
    let rev1_sha_before = format!("{:x}", Sha256::digest(fs::read(ws.join(rev1_rel)).unwrap()));

    // 1. Ambiguous / incomplete engineering inputs -> paused with batched questions, source untouched
    let incomplete_draft = interpret_cad_for_m11(
        &ws,
        rev1_rel,
        &CadLayerMappingRules::default(),
        &CadEngineeringInputs::default(),
        0.05,
    )
    .unwrap();
    assert!(!incomplete_draft.ready_for_materialization);
    assert!(incomplete_draft.batched_questions.len() >= 4);
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(ws.join(rev1_rel)).unwrap())),
        rev1_sha_before
    );

    // 2. Approved inputs -> zero continuity issues, materializes M11 + builds SAP2000 model via worker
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

    let draft1 = interpret_cad_for_m11(
        &ws,
        rev1_rel,
        &CadLayerMappingRules::default(),
        &inputs,
        0.05,
    )
    .unwrap();
    assert!(draft1.ready_for_materialization);
    assert!(draft1.continuity_issues.is_empty());
    assert_eq!(draft1.candidates.len(), 3);

    if cfg!(all(windows, target_arch = "x86_64")) {
        let bridge_res = materialize_cad_to_sap2000_via_m11(
            &ws,
            &server.sap2000_runtime,
            &project_id,
            &draft1,
            &inputs,
            "models/wf06_frame.sdb",
            true,
        )
        .await
        .expect("CAD to M11 to SAP2000 bridge");
        assert_eq!(bridge_res["sap2000_build"]["status"], "APPLIED");
        assert!(
            bridge_res["sap2000_build"]["joints_written"]
                .as_u64()
                .unwrap()
                >= 4
        );
        assert!(
            bridge_res["sap2000_build"]["frames_written"]
                .as_u64()
                .unwrap()
                >= 3
        );
    }

    // 3. Revision 2 changes beam length (creating both delta and a continuity warning)
    let rev2_rel = "cad/frame_rev2.dxf";
    seed_frame_dxf(&ws, rev2_rel, 4.5);
    let draft2 = interpret_cad_for_m11(
        &ws,
        rev2_rel,
        &CadLayerMappingRules::default(),
        &inputs,
        0.05,
    )
    .unwrap();
    assert!(!draft2.continuity_issues.is_empty());
    assert_eq!(
        draft2.continuity_issues[0].issue_code,
        "DISCONNECTED_BEAM_END"
    );

    let delta = compute_cad_bridge_revision_delta(&draft1, &draft2);
    assert_eq!(delta.changed_canonical_ids, vec!["BM-L1-001".to_string()]);
    assert!(!delta.invalidated_outputs.is_empty());

    let _ = fs::remove_dir_all(&ws);
}
