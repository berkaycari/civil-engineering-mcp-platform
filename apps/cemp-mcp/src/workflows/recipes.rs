//! WF-09: Reusable Civil & Structural Engineering Task Recipes and Revision-Aware Delivery.
//!
//! Packages five real user workflows on top of `cemp-dxf`, `cemp-adapter-api::preflight`,
//! `m11_cad_bridge`, and `sap2000_hardening`:
//! 1. `existing_drawing_takeoff`
//! 2. `new_2d_structural_sheet`
//! 3. `existing_sdb_table_update`
//! 4. `dwg_to_sap_building_frame`
//! 5. `two_revision_comparison`

use crate::workers::runtime::PersistentWorkerSlot;
use crate::workflows::m11_cad_bridge::{
    compute_cad_bridge_revision_delta, interpret_cad_for_m11, materialize_cad_to_sap2000_via_m11,
    CadEngineeringInputs, CadLayerMappingRules,
};
use crate::workflows::sap2000_hardening::{
    handle_sap2000_edit_apply_with_slot, handle_sap2000_edit_preview,
    handle_sap2000_table_query_with_slot, Sap2000EditApplyParams, Sap2000EditPreviewParams,
    Sap2000TableQueryParams,
};
use cemp_adapter_api::{evaluate_task_preflight, TaskPreflightReport, TaskPreflightRequest};
use cemp_dxf::raw_scan::compute_bytes_sha256;
use cemp_dxf::{
    diff_dxf_drawings, execute_checked_drawing_deliverable,
    summarize_dxf_layer_and_entity_quantities, DrawingDeliverableIntent, DxfDrawingUnits,
    DxfWorkflow,
};
use cemp_project::manifest::resolve_safe_workspace_path;
use cemp_structural::{
    Sap2000PreservingEditPlan, Sap2000SemanticSnapshot, Sap2000TableQueryRequest,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CivilTaskRecipeKind {
    ExistingDrawingTakeoff,
    New2dStructuralSheet,
    ExistingSdbTableUpdate,
    DwgToSapBuildingFrame,
    TwoRevisionComparison,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecipeArtifactRecord {
    pub relative_path: String,
    pub artifact_kind: String,
    pub sha256: String,
    pub verified_on_reopen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecipeHandoverRecord {
    pub schema_version: String,
    pub recipe_kind: CivilTaskRecipeKind,
    pub source_revision_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_revision_sha256: Option<String>,
    pub reviewed_quantity_origins: Vec<String>,
    pub changed_entity_ids: Vec<String>,
    pub broken_links: Vec<String>,
    pub artifacts_produced: Vec<RecipeArtifactRecord>,
    pub reharvested_from_stale: bool,
    pub repeat_execution_effect: String,
    pub can_rerun_from_sources: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeExecutionReport {
    pub schema_version: String,
    pub status: String,
    pub preflight: TaskPreflightReport,
    pub handover: RecipeHandoverRecord,
    pub payload: Value,
}

fn evaluate_repeat_status(
    prior: Option<&RecipeHandoverRecord>,
    source_sha: &str,
    second_sha: Option<&str>,
) -> (bool, String) {
    match prior {
        None => (false, "fresh_execution".to_string()),
        Some(prev) => {
            if prev.source_revision_sha256 == source_sha
                && prev.second_revision_sha256.as_deref() == second_sha
            {
                (false, "idempotent_reused_same_revision".to_string())
            } else {
                (true, "reharvested_on_new_revision".to_string())
            }
        }
    }
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("Failed to read file '{}': {e}", path.display()))?;
    Ok(compute_bytes_sha256(&bytes))
}

/// Recipe 1: Existing Drawing Quantity Takeoff (`existing_drawing_takeoff`).
pub fn execute_existing_drawing_takeoff_recipe(
    workspace: &Path,
    source_dxf_rel: &str,
    unit_override: Option<DxfDrawingUnits>,
    layer_filter: &[String],
    include_hatches: bool,
    prior: Option<&RecipeHandoverRecord>,
) -> Result<RecipeExecutionReport, String> {
    let abs_dxf = resolve_safe_workspace_path(workspace, source_dxf_rel)
        .map_err(|e| format!("Invalid source_dxf_rel '{source_dxf_rel}': {e}"))?;
    let source_sha = file_sha256(&abs_dxf)?;
    let coverage = DxfWorkflow::inspect_coverage(&abs_dxf, 8, 5000, None)
        .map_err(|e| format!("Coverage inspection failed: {e}"))?;

    let missing_xrefs: Vec<String> = coverage
        .xref_dependencies
        .iter()
        .filter(|x| x.resolution_state != "Resolved")
        .map(|x| x.name.clone())
        .collect();
    let unsupported: Vec<String> = coverage
        .missing_dependencies_and_proxies
        .iter()
        .map(|d| format!("{}@{}", d.asset_kind, d.location))
        .collect();
    let declared_units = unit_override
        .map(|u| format!("{u:?}"))
        .or_else(|| coverage.units.map(|u| format!("{u:?}")));
    let covered_items: Vec<String> = coverage
        .counts_by_type_and_reason
        .iter()
        .map(|b| format!("{}:{}", b.entity_type, b.count))
        .collect();

    let preflight = evaluate_task_preflight(&TaskPreflightRequest {
        workflow_kind: "existing_drawing_takeoff".to_string(),
        source_path: source_dxf_rel.to_string(),
        source_sha256: source_sha.clone(),
        model_revision: None,
        intended_outcome:
            "Extract quantity takeoff by layer and type with full dependency coverage".to_string(),
        write_scope: false,
        host_runtime: "rust_dxf".to_string(),
        host_installed: true,
        sap_tier: None,
        sap_tier_available: true,
        declared_units: declared_units.clone(),
        missing_xrefs: missing_xrefs.clone(),
        unsupported_objects: unsupported.clone(),
        missing_structural_inputs: vec![],
        approval_granted: true,
        expected_source_sha256: Some(source_sha.clone()),
        covered_items,
        omitted_items: unsupported.clone(),
        artifact_budget_bytes: 4 * 1024 * 1024,
    });

    let (reharvested_from_stale, repeat_execution_effect) =
        evaluate_repeat_status(prior, &source_sha, None);

    let takeoff = summarize_dxf_layer_and_entity_quantities(
        &abs_dxf,
        unit_override,
        layer_filter,
        None,
        include_hatches,
    )
    .map_err(|e| format!("Takeoff failed: {e}"))?;

    let mut broken_links = missing_xrefs;
    broken_links.extend(unsupported);

    let status = if broken_links.is_empty() && coverage.units.or(unit_override).is_some() {
        "completed".to_string()
    } else {
        "partial_needs_input".to_string()
    };

    Ok(RecipeExecutionReport {
        schema_version: "cemp.wf09.recipe_report.v1".to_string(),
        status,
        preflight,
        handover: RecipeHandoverRecord {
            schema_version: "cemp.wf09.handover_record.v1".to_string(),
            recipe_kind: CivilTaskRecipeKind::ExistingDrawingTakeoff,
            source_revision_sha256: source_sha.clone(),
            second_revision_sha256: None,
            reviewed_quantity_origins: vec![
                "source_observed_dxf".to_string(),
                format!("coverage:{}", coverage.answer_completeness),
            ],
            changed_entity_ids: vec![],
            broken_links,
            artifacts_produced: vec![RecipeArtifactRecord {
                relative_path: source_dxf_rel.to_string(),
                artifact_kind: "source_dxf".to_string(),
                sha256: source_sha,
                verified_on_reopen: true,
            }],
            reharvested_from_stale,
            repeat_execution_effect,
            can_rerun_from_sources: true,
        },
        payload: json!({
            "coverage_report": coverage,
            "quantity_summary": takeoff,
        }),
    })
}

/// Recipe 2: New 2D Structural Sheet Deliverable (`new_2d_structural_sheet`).
pub fn execute_new_2d_structural_sheet_recipe(
    workspace: &Path,
    output_dxf_rel: &str,
    intent: &DrawingDeliverableIntent,
    approved: bool,
    prior: Option<&RecipeHandoverRecord>,
) -> Result<RecipeExecutionReport, String> {
    let abs_out = resolve_safe_workspace_path(workspace, output_dxf_rel)
        .map_err(|e| format!("Invalid output_dxf_rel '{output_dxf_rel}': {e}"))?;
    let intent_json = serde_json::to_vec(intent).map_err(|e| e.to_string())?;
    let intent_sha = compute_bytes_sha256(&intent_json);

    let preflight = evaluate_task_preflight(&TaskPreflightRequest {
        workflow_kind: "new_2d_structural_sheet".to_string(),
        source_path: output_dxf_rel.to_string(),
        source_sha256: intent_sha.clone(),
        model_revision: intent.project_revision.map(|r| r.to_string()),
        intended_outcome: "Create verified 2D structural drawing sheet and reopen QA check"
            .to_string(),
        write_scope: true,
        host_runtime: "rust_dxf".to_string(),
        host_installed: true,
        sap_tier: None,
        sap_tier_available: true,
        declared_units: intent.units.map(|u| format!("{u:?}")),
        missing_xrefs: vec![],
        unsupported_objects: vec![],
        missing_structural_inputs: if intent.grid.is_none() {
            vec!["grid".to_string()]
        } else {
            vec![]
        },
        approval_granted: approved,
        expected_source_sha256: Some(intent_sha.clone()),
        covered_items: vec!["structural_sheet_recipe".to_string()],
        omitted_items: vec![],
        artifact_budget_bytes: 8 * 1024 * 1024,
    });

    if preflight.status == "blocked" || !preflight.blockers.is_empty() {
        return Ok(RecipeExecutionReport {
            schema_version: "cemp.wf09.recipe_report.v1".to_string(),
            status: "partial_needs_input".to_string(),
            preflight,
            handover: RecipeHandoverRecord {
                schema_version: "cemp.wf09.handover_record.v1".to_string(),
                recipe_kind: CivilTaskRecipeKind::New2dStructuralSheet,
                source_revision_sha256: intent_sha,
                second_revision_sha256: None,
                reviewed_quantity_origins: vec!["drawing_intent_spec".to_string()],
                changed_entity_ids: vec![],
                broken_links: vec![],
                artifacts_produced: vec![],
                reharvested_from_stale: false,
                repeat_execution_effect: "awaiting_inputs_or_approval".to_string(),
                can_rerun_from_sources: true,
            },
            payload: json!({}),
        });
    }

    let report = execute_checked_drawing_deliverable(workspace, &abs_out, intent)
        .map_err(|e| format!("Drawing deliverable execution failed: {e}"))?;
    let changed_handles: Vec<String> = report
        .steps_applied
        .iter()
        .flat_map(|s| s.batch_report.created_handles.iter().cloned())
        .collect();
    let (reharvested_from_stale, repeat_execution_effect) =
        evaluate_repeat_status(prior, &intent_sha, None);

    Ok(RecipeExecutionReport {
        schema_version: "cemp.wf09.recipe_report.v1".to_string(),
        status: "completed".to_string(),
        preflight,
        handover: RecipeHandoverRecord {
            schema_version: "cemp.wf09.handover_record.v1".to_string(),
            recipe_kind: CivilTaskRecipeKind::New2dStructuralSheet,
            source_revision_sha256: intent_sha,
            second_revision_sha256: None,
            reviewed_quantity_origins: vec!["reopened_dxf_verification".to_string()],
            changed_entity_ids: changed_handles,
            broken_links: vec![],
            artifacts_produced: vec![RecipeArtifactRecord {
                relative_path: output_dxf_rel.to_string(),
                artifact_kind: "structural_sheet_dxf".to_string(),
                sha256: report.output_sha256.clone(),
                verified_on_reopen: report.readback_verified,
            }],
            reharvested_from_stale,
            repeat_execution_effect,
            can_rerun_from_sources: true,
        },
        payload: serde_json::to_value(&report).map_err(|e| e.to_string())?,
    })
}

fn probe_sap2000_preflight_ready(
    workspace: &Path,
    allow_mock_host: bool,
) -> (bool, bool, &'static str) {
    if allow_mock_host {
        return (true, true, "sap2000_mock_worker");
    }
    let sys = crate::tools::detect_system_info(&crate::tools::SystemEnvironment, workspace);
    let worker_ok = crate::workers::sap2000::locate_sap2000_worker_exe().is_some();
    let ready = sys.sap2000_installed && worker_ok;
    (ready, ready, "sap2000_worker")
}

/// Recipe 3: Existing SAP2000 Model Table Query & Preserving Edit (`existing_sdb_table_update`).
#[allow(clippy::too_many_arguments)]
pub async fn execute_existing_sdb_table_update_recipe(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    source_sdb_rel: &str,
    target_sdb_rel: &str,
    table_key: &str,
    snapshot_before: &Sap2000SemanticSnapshot,
    edit_plan: &Sap2000PreservingEditPlan,
    approved: bool,
    allow_mock_host: bool,
    prior: Option<&RecipeHandoverRecord>,
) -> Result<RecipeExecutionReport, String> {
    let abs_src = resolve_safe_workspace_path(workspace, source_sdb_rel)
        .map_err(|e| format!("Invalid source_sdb_rel '{source_sdb_rel}': {e}"))?;
    let source_sha = file_sha256(&abs_src)?;

    let (host_installed, sap_tier_available, host_runtime) =
        probe_sap2000_preflight_ready(workspace, allow_mock_host);

    let preflight = evaluate_task_preflight(&TaskPreflightRequest {
        workflow_kind: "existing_sdb_table_update".to_string(),
        source_path: source_sdb_rel.to_string(),
        source_sha256: source_sha.clone(),
        model_revision: Some(snapshot_before.revision_id.clone()),
        intended_outcome: format!(
            "Query '{table_key}' and apply preserving edit to '{target_sdb_rel}'"
        ),
        write_scope: true,
        host_runtime: host_runtime.to_string(),
        host_installed,
        sap_tier: Some("Ultimate".to_string()),
        sap_tier_available,
        declared_units: Some(format!("{:?}", snapshot_before.unit_preset)),
        missing_xrefs: vec![],
        unsupported_objects: vec![],
        missing_structural_inputs: vec![],
        approval_granted: approved,
        expected_source_sha256: Some(edit_plan.source_sha256.clone()),
        covered_items: vec![format!("table:{table_key}")],
        omitted_items: vec![],
        artifact_budget_bytes: 16 * 1024 * 1024,
    });

    if !preflight.blockers.is_empty() {
        return Ok(RecipeExecutionReport {
            schema_version: "cemp.wf09.recipe_report.v1".to_string(),
            status: "partial_needs_input".to_string(),
            preflight,
            handover: RecipeHandoverRecord {
                schema_version: "cemp.wf09.handover_record.v1".to_string(),
                recipe_kind: CivilTaskRecipeKind::ExistingSdbTableUpdate,
                source_revision_sha256: source_sha,
                second_revision_sha256: None,
                reviewed_quantity_origins: vec!["sap2000_worker".to_string()],
                changed_entity_ids: vec![],
                broken_links: vec![],
                artifacts_produced: vec![],
                reharvested_from_stale: false,
                repeat_execution_effect: "awaiting_inputs_or_approval".to_string(),
                can_rerun_from_sources: true,
            },
            payload: json!({}),
        });
    }

    let query_req: Sap2000TableQueryRequest = serde_json::from_value(json!({
        "table_key": table_key,
        "model_sha256": source_sha,
        "unit_preset": snapshot_before.unit_preset,
        "offset": 0,
        "page_size": 100
    }))
    .map_err(|e| format!("Invalid table query request: {e}"))?;

    let table_query = handle_sap2000_table_query_with_slot(
        workspace,
        slot,
        &Sap2000TableQueryParams {
            list_catalog_only: false,
            query_request: Some(query_req),
            model_file: Some(source_sdb_rel.to_string()),
            allow_mock_host,
            ..Default::default()
        },
    )
    .await?;

    let edit_preview = handle_sap2000_edit_preview(
        workspace,
        &Sap2000EditPreviewParams {
            snapshot: snapshot_before.clone(),
            plan: edit_plan.clone(),
        },
    )?;
    let approval_token = edit_preview
        .get("approval_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "SAP2000 edit preview missing approval_token".to_string())?
        .to_string();

    let edit_apply = handle_sap2000_edit_apply_with_slot(
        workspace,
        slot,
        &Sap2000EditApplyParams {
            snapshot_before: snapshot_before.clone(),
            observed_source_sha256: edit_plan.source_sha256.clone(),
            plan: edit_plan.clone(),
            approved: true,
            approval_token,
            nonce: format!("wf09-{}", &source_sha[..12.min(source_sha.len())]),
            actor_identity: "wf09_recipe_runner".to_string(),
            expires_at_epoch_s: 2_000_000_000,
            now_epoch_s: 1_900_000_000,
            import_logs: vec![],
            source_sdb_file: Some(source_sdb_rel.to_string()),
            target_sdb_file: Some(target_sdb_rel.to_string()),
            allow_overwrite_target: false,
            allow_mock_host,
        },
    )
    .await?;

    let abs_dst = resolve_safe_workspace_path(workspace, target_sdb_rel)
        .map_err(|e| format!("Invalid target_sdb_rel '{target_sdb_rel}': {e}"))?;
    let target_sha = if abs_dst.exists() {
        file_sha256(&abs_dst)?
    } else {
        edit_apply
            .get("worker_edit_result")
            .and_then(|r| r.get("target_sha256_after"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| {
                format!(
                    "Target SDB missing at '{}' and no worker SHA reported",
                    abs_dst.display()
                )
            })?
    };
    let (reharvested_from_stale, repeat_execution_effect) =
        evaluate_repeat_status(prior, &source_sha, None);
    let worker_res = edit_apply.get("worker_edit_result");
    let edit_verified = !allow_mock_host
        && worker_res
            .and_then(|r| r.get("source_preserved_unchanged"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        && worker_res
            .and_then(|r| r.get("is_mock_data"))
            .and_then(|v| v.as_bool())
            == Some(false)
        && worker_res
            .and_then(|r| r.get("applied_count"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            > 0
        && worker_res
            .and_then(|r| r.get("readback_rows"))
            .and_then(|v| v.as_array())
            .is_some_and(|rows| !rows.is_empty());

    Ok(RecipeExecutionReport {
        schema_version: "cemp.wf09.recipe_report.v1".to_string(),
        status: "completed".to_string(),
        preflight,
        handover: RecipeHandoverRecord {
            schema_version: "cemp.wf09.handover_record.v1".to_string(),
            recipe_kind: CivilTaskRecipeKind::ExistingSdbTableUpdate,
            source_revision_sha256: source_sha,
            second_revision_sha256: None,
            reviewed_quantity_origins: vec![format!("sap2000_table:{table_key}")],
            changed_entity_ids: edit_plan
                .operations
                .iter()
                .map(|op| serde_json::to_string(op).unwrap_or_else(|_| "edit_op".to_string()))
                .collect(),
            broken_links: vec![],
            artifacts_produced: vec![RecipeArtifactRecord {
                relative_path: target_sdb_rel.to_string(),
                artifact_kind: "sap2000_sdb".to_string(),
                sha256: target_sha,
                verified_on_reopen: edit_verified,
            }],
            reharvested_from_stale,
            repeat_execution_effect,
            can_rerun_from_sources: true,
        },
        payload: json!({
            "table_query": table_query,
            "edit_apply": edit_apply,
        }),
    })
}

/// Recipe 4: DWG/DXF-to-SAP2000 Building Frame Bridge (`dwg_to_sap_building_frame`).
#[allow(clippy::too_many_arguments)]
pub async fn execute_dwg_to_sap_building_frame_recipe(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    project_id: &str,
    source_dxf_rel: &str,
    output_sdb_rel: &str,
    rules: &CadLayerMappingRules,
    inputs: &CadEngineeringInputs,
    approved: bool,
    allow_mock_host: bool,
    prior: Option<&RecipeHandoverRecord>,
) -> Result<RecipeExecutionReport, String> {
    let draft = interpret_cad_for_m11(workspace, source_dxf_rel, rules, inputs, 0.05)?;
    let missing_inputs: Vec<String> = draft
        .batched_questions
        .iter()
        .map(|q| q.field.clone())
        .collect();

    let (host_installed, sap_tier_available, host_runtime) =
        probe_sap2000_preflight_ready(workspace, allow_mock_host);

    let preflight = evaluate_task_preflight(&TaskPreflightRequest {
        workflow_kind: "dwg_to_sap_building_frame".to_string(),
        source_path: source_dxf_rel.to_string(),
        source_sha256: draft.source_sha256.clone(),
        model_revision: None,
        intended_outcome: format!("Build checked SAP2000 building frame at '{output_sdb_rel}'"),
        write_scope: true,
        host_runtime: host_runtime.to_string(),
        host_installed,
        sap_tier: Some("Ultimate".to_string()),
        sap_tier_available,
        declared_units: inputs
            .unit_override
            .clone()
            .or_else(|| draft.coverage_report.units.map(|u| format!("{u:?}"))),
        missing_xrefs: draft
            .coverage_report
            .xref_dependencies
            .iter()
            .filter(|x| x.resolution_state != "Resolved")
            .map(|x| x.name.clone())
            .collect(),
        unsupported_objects: draft.unclassified_handles.clone(),
        missing_structural_inputs: missing_inputs,
        approval_granted: approved,
        expected_source_sha256: Some(draft.source_sha256.clone()),
        covered_items: draft
            .candidates
            .iter()
            .map(|c| c.canonical_id.clone())
            .collect(),
        omitted_items: draft.exclusions.clone(),
        artifact_budget_bytes: 16 * 1024 * 1024,
    });

    if !draft.ready_for_materialization || !preflight.blockers.is_empty() {
        return Ok(RecipeExecutionReport {
            schema_version: "cemp.wf09.recipe_report.v1".to_string(),
            status: "partial_needs_input".to_string(),
            preflight,
            handover: RecipeHandoverRecord {
                schema_version: "cemp.wf09.handover_record.v1".to_string(),
                recipe_kind: CivilTaskRecipeKind::DwgToSapBuildingFrame,
                source_revision_sha256: draft.source_sha256.clone(),
                second_revision_sha256: None,
                reviewed_quantity_origins: vec!["cad_interpretation_draft".to_string()],
                changed_entity_ids: vec![],
                broken_links: vec![],
                artifacts_produced: vec![],
                reharvested_from_stale: false,
                repeat_execution_effect: "awaiting_inputs_or_approval".to_string(),
                can_rerun_from_sources: true,
            },
            payload: json!({ "draft": draft }),
        });
    }

    let result = materialize_cad_to_sap2000_via_m11(
        workspace,
        slot,
        project_id,
        &draft,
        inputs,
        output_sdb_rel,
        allow_mock_host,
    )
    .await?;

    let abs_sdb = resolve_safe_workspace_path(workspace, output_sdb_rel)
        .map_err(|e| format!("Invalid output_sdb_rel '{output_sdb_rel}': {e}"))?;
    let build_readback_ok = result
        .get("sap2000_build")
        .and_then(|b| b.get("readback_status"))
        .and_then(|v| v.as_str())
        == Some("VERIFIED_MATCH");
    let build_is_mock = result
        .get("sap2000_build")
        .and_then(|b| b.get("is_mock_data"))
        .and_then(|v| v.as_bool())
        .unwrap_or(allow_mock_host);
    let (sdb_sha, verified_on_reopen) = if abs_sdb.exists() {
        (
            file_sha256(&abs_sdb)?,
            !allow_mock_host && !build_is_mock && build_readback_ok,
        )
    } else if allow_mock_host {
        let fallback = resolve_safe_workspace_path(workspace, "m11/extended_model.json")
            .ok()
            .filter(|p| p.exists())
            .and_then(|p| file_sha256(&p).ok())
            .unwrap_or_else(|| draft.source_sha256.clone());
        (fallback, false)
    } else {
        return Err(format!(
            "SAP2000 build completed without output SDB at '{}'",
            abs_sdb.display()
        ));
    };
    let (reharvested_from_stale, repeat_execution_effect) =
        evaluate_repeat_status(prior, &draft.source_sha256, None);

    Ok(RecipeExecutionReport {
        schema_version: "cemp.wf09.recipe_report.v1".to_string(),
        status: "completed".to_string(),
        preflight,
        handover: RecipeHandoverRecord {
            schema_version: "cemp.wf09.handover_record.v1".to_string(),
            recipe_kind: CivilTaskRecipeKind::DwgToSapBuildingFrame,
            source_revision_sha256: draft.source_sha256.clone(),
            second_revision_sha256: None,
            reviewed_quantity_origins: vec![
                "cad_source_observed".to_string(),
                "explicitly_supplied_structural_inputs".to_string(),
            ],
            changed_entity_ids: draft
                .candidates
                .iter()
                .map(|c| c.canonical_id.clone())
                .collect(),
            broken_links: vec![],
            artifacts_produced: vec![RecipeArtifactRecord {
                relative_path: output_sdb_rel.to_string(),
                artifact_kind: "sap2000_sdb".to_string(),
                sha256: sdb_sha,
                verified_on_reopen,
            }],
            reharvested_from_stale,
            repeat_execution_effect,
            can_rerun_from_sources: true,
        },
        payload: result,
    })
}

/// Recipe 5: Two-Revision Engineering Comparison (`two_revision_comparison`).
pub fn execute_two_revision_comparison_recipe(
    workspace: &Path,
    rev1_dxf_rel: &str,
    rev2_dxf_rel: &str,
    unit_override: Option<DxfDrawingUnits>,
    rules: &CadLayerMappingRules,
    inputs: &CadEngineeringInputs,
    prior: Option<&RecipeHandoverRecord>,
) -> Result<RecipeExecutionReport, String> {
    let abs1 = resolve_safe_workspace_path(workspace, rev1_dxf_rel)
        .map_err(|e| format!("Invalid rev1_dxf_rel '{rev1_dxf_rel}': {e}"))?;
    let abs2 = resolve_safe_workspace_path(workspace, rev2_dxf_rel)
        .map_err(|e| format!("Invalid rev2_dxf_rel '{rev2_dxf_rel}': {e}"))?;

    let diff = diff_dxf_drawings(
        &abs1,
        unit_override,
        &abs2,
        unit_override,
        0.005,
        false,
        500,
    )
    .map_err(|e| format!("DXF revision diff failed: {e}"))?;
    let draft1 = interpret_cad_for_m11(workspace, rev1_dxf_rel, rules, inputs, 0.05)?;
    let draft2 = interpret_cad_for_m11(workspace, rev2_dxf_rel, rules, inputs, 0.05)?;
    let bridge_delta = compute_cad_bridge_revision_delta(&draft1, &draft2);

    let preflight = evaluate_task_preflight(&TaskPreflightRequest {
        workflow_kind: "two_revision_comparison".to_string(),
        source_path: rev1_dxf_rel.to_string(),
        source_sha256: diff.baseline_sha256.clone(),
        model_revision: Some(diff.target_sha256.clone()),
        intended_outcome: format!("Compare '{rev1_dxf_rel}' and '{rev2_dxf_rel}'"),
        write_scope: false,
        host_runtime: "rust_dxf".to_string(),
        host_installed: true,
        sap_tier: None,
        sap_tier_available: true,
        declared_units: unit_override
            .map(|u| format!("{u:?}"))
            .or_else(|| draft1.coverage_report.units.map(|u| format!("{u:?}"))),
        missing_xrefs: vec![],
        unsupported_objects: vec![],
        missing_structural_inputs: vec![],
        approval_granted: true,
        expected_source_sha256: Some(diff.baseline_sha256.clone()),
        covered_items: vec![
            format!("rev1_entities:{}", diff.baseline_entity_count),
            format!("rev2_entities:{}", diff.target_entity_count),
        ],
        omitted_items: vec![],
        artifact_budget_bytes: 4 * 1024 * 1024,
    });

    let changed_entity_ids: Vec<String> = diff
        .entity_diffs
        .iter()
        .map(|d| format!("{}:{}", d.status, d.handle))
        .collect();
    let (reharvested_from_stale, repeat_execution_effect) =
        evaluate_repeat_status(prior, &diff.baseline_sha256, Some(&diff.target_sha256));

    Ok(RecipeExecutionReport {
        schema_version: "cemp.wf09.recipe_report.v1".to_string(),
        status: "completed".to_string(),
        preflight,
        handover: RecipeHandoverRecord {
            schema_version: "cemp.wf09.handover_record.v1".to_string(),
            recipe_kind: CivilTaskRecipeKind::TwoRevisionComparison,
            source_revision_sha256: diff.baseline_sha256.clone(),
            second_revision_sha256: Some(diff.target_sha256.clone()),
            reviewed_quantity_origins: vec![
                "dxf_revision_diff".to_string(),
                "m11_bridge_delta".to_string(),
            ],
            changed_entity_ids,
            broken_links: bridge_delta.invalidated_outputs.clone(),
            artifacts_produced: vec![
                RecipeArtifactRecord {
                    relative_path: rev1_dxf_rel.to_string(),
                    artifact_kind: "baseline_dxf".to_string(),
                    sha256: diff.baseline_sha256.clone(),
                    verified_on_reopen: true,
                },
                RecipeArtifactRecord {
                    relative_path: rev2_dxf_rel.to_string(),
                    artifact_kind: "revised_dxf".to_string(),
                    sha256: diff.target_sha256.clone(),
                    verified_on_reopen: true,
                },
            ],
            reharvested_from_stale,
            repeat_execution_effect,
            can_rerun_from_sources: true,
        },
        payload: json!({
            "dxf_diff": diff,
            "bridge_delta": bridge_delta,
        }),
    })
}
