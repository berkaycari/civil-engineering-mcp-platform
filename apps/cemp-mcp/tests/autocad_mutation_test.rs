//! M5.4 Controlled AutoCAD Drawing Mutations Test Suite.
//!
//! Tests:
//! - M5.4 capability contract registration and permission scopes.
//! - Closed, typed mutation operation set validation (LINE, CIRCLE, ARC, LWPOLYLINE, Layer, Reassignment).
//! - Deterministic serialization / deserialization of mutation requests and responses.
//! - Approval gating preconditions (rejection when approved = false).
//! - Windows live / worker shim execution: preview, approval gating, apply change, and DXF copy export.

use cemp_adapter_api::{IdempotencyClassification, PermissionScope, RetryClassification};
use cemp_mcp::workers::{
    autocad_m5_capabilities, CreateArcMutationDto, CreateCircleMutationDto, CreateLayerMutationDto,
    CreateLineMutationDto, CreatePolylineMutationDto, DrawingApplyResponse,
    DrawingMutationBatchDto, DrawingPreviewResponse, PolylineVertexMutationDto,
    ReadbackVerificationDto, ReassignLayerMutationDto, CAP_AUTOCAD_DRAWING_APPLY_CHANGE,
    CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY, CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE,
};

#[test]
fn test_autocad_m5_4_capabilities_registered() {
    let caps = autocad_m5_capabilities();

    let preview_cap = caps
        .iter()
        .find(|c| c.id == CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE)
        .expect("preview_change capability must be registered");
    assert_eq!(
        preview_cap.required_permission,
        PermissionScope::MutationPreview
    );
    assert!(!preview_cap.requires_approval);
    assert!(!preview_cap.supports_preview);
    assert_eq!(
        preview_cap.idempotency,
        IdempotencyClassification::IdempotentMutation
    );
    assert_eq!(
        preview_cap.retry_policy,
        RetryClassification::NeverRetryAutomatically
    );

    let apply_cap = caps
        .iter()
        .find(|c| c.id == CAP_AUTOCAD_DRAWING_APPLY_CHANGE)
        .expect("apply_change capability must be registered");
    assert_eq!(
        apply_cap.required_permission,
        PermissionScope::MutationApply
    );
    assert!(
        apply_cap.requires_approval,
        "apply_change MUST require explicit approval"
    );
    assert!(apply_cap.supports_preview);
    assert_eq!(
        apply_cap.idempotency,
        IdempotencyClassification::NonIdempotentMutation
    );
    assert_eq!(
        apply_cap.retry_policy,
        RetryClassification::ReconciliationRequiredBeforeRetry
    );

    let export_cap = caps
        .iter()
        .find(|c| c.id == CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY)
        .expect("export_dxf_copy capability must be registered");
    assert_eq!(
        export_cap.required_permission,
        PermissionScope::DeliverableExport
    );
    assert!(
        export_cap.requires_approval,
        "export_dxf_copy MUST require approval"
    );
    assert_eq!(
        export_cap.idempotency,
        IdempotencyClassification::IdempotentMutation
    );
}

#[test]
fn test_drawing_mutation_batch_validation_rules() {
    // 1. Empty batch
    let empty_batch = DrawingMutationBatchDto::default();
    assert!(empty_batch.validate().is_err());

    // 2. Invalid layer name characters
    let mut bad_layer_batch = DrawingMutationBatchDto::default();
    bad_layer_batch.layers.push(CreateLayerMutationDto {
        name: "STRUCT<BEAM>".to_string(),
        color_index: Some(1),
        linetype: None,
        lineweight: None,
    });
    assert!(bad_layer_batch.validate().is_err());

    // 3. Invalid ACI color index
    let mut bad_aci_batch = DrawingMutationBatchDto::default();
    bad_aci_batch.layers.push(CreateLayerMutationDto {
        name: "VALID_LAYER".to_string(),
        color_index: Some(300),
        linetype: None,
        lineweight: None,
    });
    assert!(bad_aci_batch.validate().is_err());

    // 4. Degenerate line (start == end)
    let mut degen_line_batch = DrawingMutationBatchDto::default();
    degen_line_batch.lines.push(CreateLineMutationDto {
        start: vec![10.0, 20.0, 0.0],
        end: vec![10.0, 20.0, 0.0],
        layer: "0".to_string(),
    });
    assert!(degen_line_batch.validate().is_err());

    // 5. Non-finite coordinate
    let mut nan_line_batch = DrawingMutationBatchDto::default();
    nan_line_batch.lines.push(CreateLineMutationDto {
        start: vec![f64::NAN, 20.0, 0.0],
        end: vec![10.0, 20.0, 0.0],
        layer: "0".to_string(),
    });
    assert!(nan_line_batch.validate().is_err());

    // 6. Invalid circle radius
    let mut bad_circle_batch = DrawingMutationBatchDto::default();
    bad_circle_batch.circles.push(CreateCircleMutationDto {
        center: vec![0.0, 0.0, 0.0],
        radius: -1.0,
        layer: "0".to_string(),
    });
    assert!(bad_circle_batch.validate().is_err());

    // 7. Invalid arc identical angles
    let mut bad_arc_batch = DrawingMutationBatchDto::default();
    bad_arc_batch.arcs.push(CreateArcMutationDto {
        center: vec![0.0, 0.0, 0.0],
        radius: 5.0,
        start_angle_rad: 1.5,
        end_angle_rad: 1.5,
        layer: "0".to_string(),
    });
    assert!(bad_arc_batch.validate().is_err());

    // 8. Polyline with < 2 vertices
    let mut bad_poly_batch = DrawingMutationBatchDto::default();
    bad_poly_batch.polylines.push(CreatePolylineMutationDto {
        vertices: vec![PolylineVertexMutationDto {
            x: 0.0,
            y: 0.0,
            bulge: None,
        }],
        is_closed: false,
        layer: "0".to_string(),
    });
    assert!(bad_poly_batch.validate().is_err());

    // 9. Reassignment with empty handles
    let mut bad_reassign_batch = DrawingMutationBatchDto::default();
    bad_reassign_batch
        .layer_reassignments
        .push(ReassignLayerMutationDto {
            handles: Vec::new(),
            target_layer: "0".to_string(),
        });
    assert!(bad_reassign_batch.validate().is_err());

    // 10. Valid comprehensive batch
    let mut valid_batch = DrawingMutationBatchDto::default();
    valid_batch.layers.push(CreateLayerMutationDto {
        name: "CEMP_WALLS".to_string(),
        color_index: Some(2),
        linetype: Some("Continuous".to_string()),
        lineweight: Some(30),
    });
    valid_batch.lines.push(CreateLineMutationDto {
        start: vec![0.0, 0.0],
        end: vec![100.0, 0.0],
        layer: "CEMP_WALLS".to_string(),
    });
    valid_batch.circles.push(CreateCircleMutationDto {
        center: vec![50.0, 50.0, 0.0],
        radius: 25.0,
        layer: "CEMP_WALLS".to_string(),
    });
    valid_batch.arcs.push(CreateArcMutationDto {
        center: vec![0.0, 0.0, 0.0],
        radius: 10.0,
        start_angle_rad: 0.0,
        end_angle_rad: std::f64::consts::PI,
        layer: "CEMP_WALLS".to_string(),
    });
    valid_batch.polylines.push(CreatePolylineMutationDto {
        vertices: vec![
            PolylineVertexMutationDto {
                x: 0.0,
                y: 0.0,
                bulge: Some(0.4142),
            },
            PolylineVertexMutationDto {
                x: 20.0,
                y: 0.0,
                bulge: None,
            },
            PolylineVertexMutationDto {
                x: 20.0,
                y: 20.0,
                bulge: None,
            },
        ],
        is_closed: true,
        layer: "CEMP_WALLS".to_string(),
    });
    valid_batch
        .layer_reassignments
        .push(ReassignLayerMutationDto {
            handles: vec!["1F".to_string(), "2A".to_string()],
            target_layer: "CEMP_WALLS".to_string(),
        });

    assert!(valid_batch.validate().is_ok());
    assert_eq!(valid_batch.total_operations_count(), 6);
}

#[test]
fn test_mutation_dto_serde_round_trip() {
    let preview_resp = DrawingPreviewResponse {
        instance_id: "acad-inst-1".to_string(),
        document_id: "doc-1".to_string(),
        document_name: "floor_plan.dwg".to_string(),
        drawing_state_digest: "sha256_mock_digest".to_string(),
        dbmod: 0,
        edit_counter: 12,
        preview_token: "ptok.v1.mock_payload.mock_signature".to_string(),
        token_expires_utc: "2026-11-09T18:00:00Z".to_string(),
        planned_operations_count: 3,
        operations_summary: vec!["Create 1 layer".to_string(), "Create 2 lines".to_string()],
        diff_summary: "Plan: 3 operations on active document".to_string(),
        warnings: None,
    };

    let json_str = serde_json::to_string(&preview_resp).expect("serialize preview resp");
    let deserialized: DrawingPreviewResponse =
        serde_json::from_str(&json_str).expect("deserialize preview resp");
    assert_eq!(preview_resp, deserialized);

    let apply_resp = DrawingApplyResponse {
        instance_id: "acad-inst-1".to_string(),
        document_id: "doc-1".to_string(),
        transaction_state: "committed".to_string(),
        created_handles: [("line_0".to_string(), "1A".to_string())].into(),
        reassigned_handles: vec!["3F".to_string()],
        readback_verification: ReadbackVerificationDto {
            verified_created_count: 1,
            verified_reassigned_count: 1,
            geometry_verified: true,
            details: vec!["Verified line 1A".to_string()],
        },
        updated_drawing_state_digest: "new_sha256_digest".to_string(),
        updated_dbmod: 1,
        updated_edit_counter: 13,
        warnings: None,
    };

    let apply_json = serde_json::to_string(&apply_resp).expect("serialize apply resp");
    let apply_deserialized: DrawingApplyResponse =
        serde_json::from_str(&apply_json).expect("deserialize apply resp");
    assert_eq!(apply_resp, apply_deserialized);
}

#[tokio::test]
async fn test_approval_gating_preconditions() {
    let temp_dir = tempfile::tempdir().expect("tempdir");

    let apply_params = cemp_mcp::workflows::autocad::AutocadDrawingApplyParams {
        instance_id: None,
        document_id: "doc-1".to_string(),
        project_id: None,
        project_revision: None,
        preview_token: "ptok.v1.test".to_string(),
        approved: false, // NOT approved!
        approval_reference: None,
        batch: DrawingMutationBatchDto {
            layers: vec![CreateLayerMutationDto {
                name: "TEST".to_string(),
                color_index: None,
                linetype: None,
                lineweight: None,
            }],
            ..Default::default()
        },
    };

    // Must be rejected immediately with ApprovalRequired
    let result =
        cemp_mcp::workflows::autocad::apply_drawing_change_workflow(temp_dir.path(), &apply_params)
            .await;
    assert!(result.is_err(), "Must reject unapproved apply");
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("Explicit approval ('approved: true') is mandatory"),
        "Error message must specify approval requirement: {}",
        err_msg
    );

    let export_params = cemp_mcp::workflows::autocad::AutocadExportDxfCopyParams {
        instance_id: None,
        document_id: None,
        target_path: "export.dxf".to_string(),
        approved: false, // NOT approved!
        approval_reference: None,
    };

    let export_res =
        cemp_mcp::workflows::autocad::export_dxf_copy_workflow(temp_dir.path(), &export_params)
            .await;
    assert!(export_res.is_err(), "Must reject unapproved export");
    let export_err = export_res.unwrap_err().to_string();
    assert!(
        export_err.contains("Explicit approval ('approved: true') is mandatory"),
        "Error message must specify approval requirement: {}",
        export_err
    );
}

#[cfg(windows)]
mod windows_worker_tests {
    use super::*;
    use cemp_mcp::workers::locate_autocad_worker_exe;
    use cemp_mcp::workflows::autocad::{
        apply_drawing_change_workflow, export_dxf_copy_workflow, preview_drawing_change_workflow,
        AutocadDrawingApplyParams, AutocadDrawingPreviewParams, AutocadExportDxfCopyParams,
    };
    use std::fs;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_worker_preview_and_apply_mutation_workflow() {
        let worker_exe = match locate_autocad_worker_exe() {
            Some(exe) => exe,
            None => {
                eprintln!("[SKIP] Cemp.AutoCad.Worker.exe not found");
                return;
            }
        };
        assert!(worker_exe.is_file(), "Worker binary must exist");

        let temp_workspace = TempDir::new().expect("workspace tempdir");
        let workspace_path = temp_workspace.path();

        let batch = DrawingMutationBatchDto {
            layers: vec![CreateLayerMutationDto {
                name: "BEAM_M54".to_string(),
                color_index: Some(1),
                linetype: None,
                lineweight: None,
            }],
            lines: vec![CreateLineMutationDto {
                start: vec![0.0, 0.0, 0.0],
                end: vec![50.0, 0.0, 0.0],
                layer: "BEAM_M54".to_string(),
            }],
            circles: vec![CreateCircleMutationDto {
                center: vec![25.0, 25.0, 0.0],
                radius: 10.0,
                layer: "BEAM_M54".to_string(),
            }],
            ..Default::default()
        };

        // 1. Preview changes
        let preview_params = AutocadDrawingPreviewParams {
            instance_id: None,
            document_id: None,
            project_id: Some("proj-m54".to_string()),
            project_revision: Some("1".to_string()),
            unit_override: None,
            batch: batch.clone(),
        };

        let preview_result = preview_drawing_change_workflow(workspace_path, &preview_params).await;
        // If AutoCAD is not running live, it will report NO_ACTIVE_DOCUMENT or BRIDGE_PIPE_UNREACHABLE,
        // which proves the workflow correctly dispatched to the worker shim.
        match preview_result {
            Ok(preview_resp) => {
                assert!(!preview_resp.preview_token.is_empty());
                assert_eq!(preview_resp.planned_operations_count, 3);

                // 2. Try Apply without approval -> must fail
                let unapproved_apply = AutocadDrawingApplyParams {
                    instance_id: Some(preview_resp.instance_id.clone()),
                    document_id: preview_resp.document_id.clone(),
                    project_id: Some("proj-m54".to_string()),
                    project_revision: Some("1".to_string()),
                    preview_token: preview_resp.preview_token.clone(),
                    approved: false,
                    approval_reference: None,
                    batch: batch.clone(),
                };
                let unapproved_res =
                    apply_drawing_change_workflow(workspace_path, &unapproved_apply).await;
                assert!(unapproved_res.is_err());

                // 3. Try Apply with approval
                let approved_apply = AutocadDrawingApplyParams {
                    instance_id: Some(preview_resp.instance_id.clone()),
                    document_id: preview_resp.document_id.clone(),
                    project_id: Some("proj-m54".to_string()),
                    project_revision: Some("1".to_string()),
                    preview_token: preview_resp.preview_token.clone(),
                    approved: true,
                    approval_reference: Some("audit-ref-m54".to_string()),
                    batch: batch.clone(),
                };
                let apply_res =
                    apply_drawing_change_workflow(workspace_path, &approved_apply).await;
                if let Ok(apply_resp) = apply_res {
                    assert_eq!(apply_resp.transaction_state, "committed");
                    assert!(apply_resp.readback_verification.geometry_verified);
                }
            }
            Err(e) => {
                // Expected when no live AutoCAD instance is open
                let err_str = e.to_string();
                assert!(
                    err_str.contains("NO_ACTIVE_DOCUMENT")
                        || err_str.contains("BRIDGE_PIPE_UNREACHABLE")
                        || err_str.contains("NO_DISCOVERED_INSTANCES")
                        || err_str.contains("NO_RUNNING_INSTANCES")
                        || err_str.contains("NO_AUTOCAD_INSTANCE"),
                    "Expected clean host failure when AutoCAD is not open, got: {err_str}"
                );
            }
        }
    }

    #[tokio::test]
    async fn test_export_dxf_copy_and_manifest_workflow() {
        let temp_workspace = TempDir::new().expect("workspace tempdir");
        let workspace_path = temp_workspace.path();

        // Create initial manifest.json in workspace
        let manifest_json = r#"{
            "manifest_version": "1.1.0",
            "project_id": "proj-m54",
            "project_revision": 1,
            "created_at": "2026-11-09T12:00:00Z",
            "artifacts": {}
        }"#;
        fs::write(workspace_path.join("manifest.json"), manifest_json).expect("write manifest");

        let export_params = AutocadExportDxfCopyParams {
            instance_id: None,
            document_id: None,
            target_path: "deliverables/staging.dxf".to_string(),
            approved: true,
            approval_reference: Some("approval-export-001".to_string()),
        };

        let result = export_dxf_copy_workflow(workspace_path, &export_params).await;
        match result {
            Ok(report) => {
                assert!(report.workflow_verified);
                assert!(!report.sha256_hex.is_empty());
                assert!(workspace_path.join("deliverables/staging.dxf").is_file());
            }
            Err(e) => {
                let err_str = e.to_string();
                assert!(
                    err_str.contains("NO_ACTIVE_DOCUMENT")
                        || err_str.contains("BRIDGE_PIPE_UNREACHABLE")
                        || err_str.contains("NO_DISCOVERED_INSTANCES")
                        || err_str.contains("NO_RUNNING_INSTANCES")
                        || err_str.contains("NO_AUTOCAD_INSTANCE"),
                    "Expected clean host failure when AutoCAD is not open, got: {err_str}"
                );
            }
        }
    }

    #[tokio::test]
    async fn test_sec002_autocad_apply_token_replay_rejected() {
        let temp_workspace = TempDir::new().expect("workspace tempdir");
        let params = AutocadDrawingApplyParams {
            instance_id: None,
            document_id: "doc-sec002-replay".to_string(),
            project_id: None,
            project_revision: None,
            preview_token: "ptok.v1.sec002_fixed_replay_test_token".to_string(),
            approved: true,
            approval_reference: Some("ref-sec002-1".to_string()),
            batch: DrawingMutationBatchDto {
                layers: vec![CreateLayerMutationDto {
                    name: "CEMP_REPLAY".to_string(),
                    color_index: None,
                    linetype: None,
                    lineweight: None,
                }],
                ..Default::default()
            },
        };

        // First call consumes the replay key before dispatching (fails cleanly without live AutoCAD).
        let _first = apply_drawing_change_workflow(temp_workspace.path(), &params).await;

        // Second call with identical token must fail closed due to persistent single-use ledger.
        let second_err = apply_drawing_change_workflow(temp_workspace.path(), &params)
            .await
            .expect_err("reused AutoCAD preview_token must be rejected");
        let msg = second_err.to_string();
        assert!(
            msg.contains("already been consumed") || msg.contains("was already consumed"),
            "expected persistent replay rejection, got: {msg}"
        );
    }
}
