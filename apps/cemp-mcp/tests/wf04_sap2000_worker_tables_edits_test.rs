mod common;

use cemp_adapter_api::McpProfile;
use cemp_mcp::{
    workflows::sap2000_hardening::{
        handle_sap2000_edit_apply_with_slot, handle_sap2000_edit_preview,
        handle_sap2000_mesh_and_loads, handle_sap2000_table_query_with_slot,
        Sap2000EditApplyParams, Sap2000EditPreviewParams, Sap2000MeshAndLoadsParams,
        Sap2000TableQueryParams,
    },
    CempServer,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf04_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn wf04_worker_table_query_preserving_clone_edit_and_second_readback() {
    common::configure_test_signing_key();
    let ws = temp_workspace("tables_edits");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let src_rel = "models/baseline.sdb";
    let dst_rel = "models/edited_clone.sdb";
    let src_abs = ws.join(src_rel);
    fs::create_dir_all(src_abs.parent().unwrap()).unwrap();
    fs::write(&src_abs, b"; SAP2000 WF-04 baseline fixture\n").unwrap();
    let src_sha = format!("{:x}", Sha256::digest(fs::read(&src_abs).unwrap()));

    // 1. Worker-backed table query without caller-supplied raw_rows
    let tbl_params: Sap2000TableQueryParams = serde_json::from_value(json!({
        "model_file": src_rel,
        "allow_mock_host": true,
        "query_request": {
            "table_key": "Frame Section Assignments",
            "model_sha256": src_sha,
            "unit_preset": "kn_meter_c",
            "offset": 0,
            "page_size": 50
        }
    }))
    .expect("deserialize table query params");

    let tbl_res = handle_sap2000_table_query_with_slot(&ws, &server.sap2000_runtime, &tbl_params)
        .await
        .expect("worker table query");
    assert_eq!(tbl_res["row_source"], "worker_mock");
    let rows = tbl_res["worker_query_response"]["rows"]
        .as_array()
        .expect("worker rows array");
    assert!(rows.len() >= 3);
    assert_eq!(rows[0]["Frame"], "C1");
    assert_eq!(rows[0]["AnalSect"], "C40X40");

    // 2. Preview preserving edit & verify HMAC approval binding
    let snap: cemp_structural::Sap2000SemanticSnapshot = serde_json::from_value(json!({
        "project_id": "PRJ-WF04",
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
        "plan_id": "wf04-edit-1",
        "source_model_file": src_rel,
        "source_revision_id": "R01",
        "source_sha256": src_sha,
        "target_destination": dst_rel,
        "operations": [{ "op": "reassign_frame_section", "frame_name": "C1", "new_section": "C50X50" }]
    }))
    .unwrap();

    let prev = handle_sap2000_edit_preview(
        &ws,
        &Sap2000EditPreviewParams {
            snapshot: snap.clone(),
            plan: plan.clone(),
        },
    )
    .expect("edit preview");
    let token = prev["approval_token"].as_str().unwrap().to_string();

    // 3. Stale source hash must be rejected before touching files
    let stale_err = handle_sap2000_edit_apply_with_slot(
        &ws,
        &server.sap2000_runtime,
        &Sap2000EditApplyParams {
            snapshot_before: snap.clone(),
            observed_source_sha256: "f".repeat(64),
            plan: plan.clone(),
            approved: true,
            approval_token: token.clone(),
            nonce: "nonce-stale".to_string(),
            actor_identity: "engineer@cemp".to_string(),
            expires_at_epoch_s: 2_500_000_000,
            now_epoch_s: 1_700_000_000,
            import_logs: Vec::new(),
            source_sdb_file: Some(src_rel.to_string()),
            target_sdb_file: Some(dst_rel.to_string()),
            allow_overwrite_target: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("stale source must fail");
    assert!(stale_err.contains("mismatch") || stale_err.contains("Stale"));

    // 4. Clean apply in isolated clone via worker IPC + second native-style table readback
    let prev2 = handle_sap2000_edit_preview(
        &ws,
        &Sap2000EditPreviewParams {
            snapshot: snap.clone(),
            plan: plan.clone(),
        },
    )
    .unwrap();
    let token2 = prev2["approval_token"].as_str().unwrap().to_string();

    let applied = handle_sap2000_edit_apply_with_slot(
        &ws,
        &server.sap2000_runtime,
        &Sap2000EditApplyParams {
            snapshot_before: snap,
            observed_source_sha256: src_sha.clone(),
            plan,
            approved: true,
            approval_token: token2,
            nonce: "nonce-ok".to_string(),
            actor_identity: "engineer@cemp".to_string(),
            expires_at_epoch_s: 2_500_000_000,
            now_epoch_s: 1_700_000_000,
            import_logs: Vec::new(),
            source_sdb_file: Some(src_rel.to_string()),
            target_sdb_file: Some(dst_rel.to_string()),
            allow_overwrite_target: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("clean worker edit apply");

    assert_eq!(applied["evidence_source"], "worker_clone_reopen");
    assert_eq!(
        applied["worker_edit_result"]["source_preserved_unchanged"],
        true
    );
    assert_eq!(applied["worker_edit_result"]["results_invalidated"], true);

    // Second independent readback from the saved target clone
    let readback_params: Sap2000TableQueryParams = serde_json::from_value(json!({
        "model_file": dst_rel,
        "allow_mock_host": true,
        "query_request": {
            "table_key": "Frame Section Assignments",
            "model_sha256": applied["worker_edit_result"]["target_sha256_after"],
            "unit_preset": "kn_meter_c",
            "offset": 0,
            "page_size": 50
        }
    }))
    .unwrap();
    let readback =
        handle_sap2000_table_query_with_slot(&ws, &server.sap2000_runtime, &readback_params)
            .await
            .expect("second readback from edited clone");
    let c1_after = readback["worker_query_response"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["Frame"] == "C1")
        .unwrap();
    assert_eq!(c1_after["AnalSect"], "C50X50");

    // Verify source bytes unchanged on disk
    let src_sha_after = format!("{:x}", Sha256::digest(fs::read(&src_abs).unwrap()));
    assert_eq!(src_sha, src_sha_after);

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn pr11_mixed_batch_all_preserving_edit_variants_and_mesh_plan_only() {
    common::configure_test_signing_key();
    let ws = temp_workspace("pr11_mixed_batch");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let src_rel = "models/pr11_base.sdb";
    let dst_rel = "models/pr11_edited.sdb";
    let src_abs = ws.join(src_rel);
    fs::create_dir_all(src_abs.parent().unwrap()).unwrap();
    fs::write(&src_abs, b"; SAP2000 PR-11 mixed batch fixture\n").unwrap();
    let src_sha = format!("{:x}", Sha256::digest(fs::read(&src_abs).unwrap()));

    let snap: cemp_structural::Sap2000SemanticSnapshot = serde_json::from_value(json!({
        "project_id": "PRJ-PR11",
        "revision_id": "R01",
        "source_sha256": src_sha,
        "unit_preset": "kn_meter_c",
        "joint_coords": { "J1": [0.0, 0.0, 0.0], "J2": [0.0, 0.0, 3.0] },
        "frame_assignments": { "C1": "C40X40", "C2": "C40X40", "B1": "B30X60" },
        "area_assignments": { "S1": "SLAB15" },
        "load_assignments": { "Frame:B1:LIVE": "-12.0" },
        "table_revisions": {},
        "mesh_signature": "mesh-pr11",
        "unmanaged_attributes": { "LINK_NONLINEAR": "preserved" },
        "existing_result_cases": ["DEAD"]
    }))
    .unwrap();

    // Mixed batch across coordinates, sections, groups, loads, table row edits (releases/restraints/area), rename, delete
    let plan: cemp_structural::Sap2000PreservingEditPlan = serde_json::from_value(json!({
        "plan_id": "pr11-mixed-1",
        "source_model_file": src_rel,
        "source_revision_id": "R01",
        "source_sha256": src_sha,
        "target_destination": dst_rel,
        "operations": [
            { "op": "update_joint_coordinates", "joint_name": "J2", "xyz": [0.0, 0.0, 3.6] },
            { "op": "reassign_frame_section", "frame_name": "C1", "new_section": "C50X50" },
            { "op": "set_group_membership", "group_name": "WALLS_CORE", "object_kind": "Frame", "object_names": ["C1"], "replace": false },
            { "op": "replace_load_assignment", "target_key": "Frame:B1", "load_pattern": "LIVE", "new_value": "-16.5" },
            {
                "op": "table_row_edit",
                "table_key": "Frame Releases And Partial Fixity",
                "primary_key": "B1",
                "updated_fields": { "M3J": "Yes" }
            },
            {
                "op": "table_row_edit",
                "table_key": "Joint Restraint Assignments",
                "primary_key": "J1",
                "updated_fields": { "R3": "No" }
            },
            {
                "op": "table_row_edit",
                "table_key": "Area Section Assignments",
                "primary_key": "S1",
                "updated_fields": { "Section": "SLAB22" }
            },
            { "op": "rename_object", "kind": "Frame", "old_name": "C2", "new_name": "C2_RENAMED" }
        ]
    }))
    .unwrap();

    let prev = handle_sap2000_edit_preview(
        &ws,
        &Sap2000EditPreviewParams {
            snapshot: snap.clone(),
            plan: plan.clone(),
        },
    )
    .unwrap();
    assert_eq!(prev["requested_op_count"], 8);
    // UpdateJointCoordinates expands to 3 field edits (XorR, Y, Z), others 1 each => 10 worker edits
    assert_eq!(prev["mapped_worker_edit_count"], 10);
    assert_eq!(prev["unsupported_op_count"], 0);
    let token = prev["approval_token"].as_str().unwrap().to_string();

    let applied = handle_sap2000_edit_apply_with_slot(
        &ws,
        &server.sap2000_runtime,
        &Sap2000EditApplyParams {
            snapshot_before: snap,
            observed_source_sha256: src_sha.clone(),
            plan,
            approved: true,
            approval_token: token,
            nonce: "pr11-nonce".to_string(),
            actor_identity: "engineer@cemp".to_string(),
            expires_at_epoch_s: 2_500_000_000,
            now_epoch_s: 1_700_000_000,
            import_logs: Vec::new(),
            source_sdb_file: Some(src_rel.to_string()),
            target_sdb_file: Some(dst_rel.to_string()),
            allow_overwrite_target: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mixed batch preserving edit apply");

    assert_eq!(applied["requested_op_count"], 8);
    assert_eq!(applied["mapped_worker_edit_count"], 10);
    assert_eq!(applied["applied_worker_edit_count"], 10);
    assert_eq!(applied["rejected_op_count"], 0);
    assert_eq!(
        applied["worker_edit_result"]["source_preserved_unchanged"],
        true
    );

    // Follow-up delete_object on C2_RENAMED proves rename persisted in mock sidecar & delete maps 1:1
    let dst_sha = applied["worker_edit_result"]["target_sha256_after"]
        .as_str()
        .unwrap()
        .to_string();
    let mut del_snap: cemp_structural::Sap2000SemanticSnapshot =
        serde_json::from_value(applied["edited_snapshot"].clone()).unwrap();
    del_snap.source_sha256 = dst_sha.clone();
    let del_plan: cemp_structural::Sap2000PreservingEditPlan = serde_json::from_value(json!({
        "plan_id": "pr11-delete-renamed",
        "source_model_file": dst_rel,
        "source_revision_id": "R02",
        "source_sha256": dst_sha,
        "target_destination": "models/pr11_after_delete.sdb",
        "operations": [
            { "op": "delete_object", "kind": "Frame", "name": "C2_RENAMED" }
        ]
    }))
    .unwrap();
    let del_prev = handle_sap2000_edit_preview(
        &ws,
        &Sap2000EditPreviewParams {
            snapshot: del_snap.clone(),
            plan: del_plan.clone(),
        },
    )
    .unwrap();
    let del_tok = del_prev["approval_token"].as_str().unwrap().to_string();
    let del_applied = handle_sap2000_edit_apply_with_slot(
        &ws,
        &server.sap2000_runtime,
        &Sap2000EditApplyParams {
            snapshot_before: del_snap,
            observed_source_sha256: dst_sha,
            plan: del_plan,
            approved: true,
            approval_token: del_tok,
            nonce: "pr11-del-nonce".to_string(),
            actor_identity: "engineer@cemp".to_string(),
            expires_at_epoch_s: 2_500_000_000,
            now_epoch_s: 1_700_000_000,
            import_logs: Vec::new(),
            source_sdb_file: Some(dst_rel.to_string()),
            target_sdb_file: Some("models/pr11_after_delete.sdb".to_string()),
            allow_overwrite_target: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("delete_object on renamed frame");
    assert_eq!(del_applied["applied_worker_edit_count"], 1);

    // cemp_sap2000_mesh_and_loads explicitly surfaces plan_only semantics
    let mesh_res = handle_sap2000_mesh_and_loads(&Sap2000MeshAndLoadsParams {
        include_dask_6x6mm_fixture: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(mesh_res["execution_mode"], "plan_only");
    assert_eq!(mesh_res["applied_to_sdb"], false);

    let _ = fs::remove_dir_all(&ws);
}
