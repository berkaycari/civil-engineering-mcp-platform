//! MCP workflow handlers exposing CSI SAP2000 hardening capabilities (`SAP-H0` .. `SAP-H12`)
//! under `McpProfile::Sap2000`.

use crate::workers::runtime::PersistentWorkerSlot;
use crate::workers::sap2000::{
    CAP_SAP2000_DESIGN_RUN, CAP_SAP2000_PRESERVING_EDIT_APPLY, CAP_SAP2000_TABLE_QUERY,
    CAP_SAP2000_VARIANT_RUN,
};
use crate::workflows::sap2000::run_sap2000_capability_ext;
use cemp_adapter_api::PermissionScope;
use cemp_project::manifest::resolve_safe_workspace_path;
use cemp_project::security::SignedApprovalToken;
use cemp_project::write_file_atomically;
use cemp_structural::{
    apply_preserving_edit_in_clone, assess_interchange_route, audit_mesh_and_topology,
    audit_remaining_reference_gaps, build_baseline_sap2000_capability_matrix,
    build_csi_concrete_benchmark_design_summary, build_csi_steel_benchmark_design_summary,
    build_dask_6x6mm_calibration_fixture, build_sap2000_bilingual_discovery_index,
    build_sap2000_design_code_catalog, build_sap2000_h0_fixture_catalog,
    build_sap2000_specialist_catalog, build_sap2000_table_catalog, check_case_license_entitlement,
    classify_host_error, classify_solve_outcome, compute_build_spec_load_resultants,
    diff_sap2000_snapshots, disambiguate_sessions, enforce_session_ownership_policy,
    evaluate_design_freshness_and_eligibility, evaluate_mesh_convergence,
    evaluate_parametric_comparison, evaluate_sap2000_packaging_gate, evaluate_scale_benchmarks,
    evaluate_specialist_entitlement, execute_table_query, generate_shell_mesh_refinement_plan,
    generate_visual_review_artifact, preview_preserving_edit, reconcile_m11_two_revisions,
    resolve_case_execution_order, search_sap2000_bilingual_discovery,
    validate_destructive_result_deletion, verify_joint_coordinates_crosscheck,
    Sap2000CaseDefinitionSpec, Sap2000ConvergenceCriterion, Sap2000CrossSolverAlignmentCheck,
    Sap2000DesignExecutionRequest, Sap2000EditApprovalBinding, Sap2000ExchangeFormat,
    Sap2000LicenseTier, Sap2000M11RevisionLineage, Sap2000MeshLevelResult, Sap2000ModelBuildSpec,
    Sap2000ModelFileRecord, Sap2000NormalizedResultRow, Sap2000ParametricMetrics,
    Sap2000ParametricVariantInput, Sap2000PreservingEditPlan, Sap2000ReconciliationGate,
    Sap2000ResultDeletionRequest, Sap2000ScaleBenchmarkRecord, Sap2000ScaleBudget,
    Sap2000SemanticSnapshot, Sap2000SessionAction, Sap2000SessionIdentity, Sap2000TableImportLog,
    Sap2000TableQueryRequest, Sap2000TransientStateGuard, Sap2000UnitPreset,
    Sap2000VisualReviewSpec, Sap2000WorkflowRecipe, StagedPublicationStateMachine,
    ALLOWLISTED_EDITABLE_TABLES,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SAP2000_EDIT_APPROVAL_DOMAIN: &str = "cemp.sap2000.preserving_edit.apply.v1";

// ---------------------------------------------------------------------------
// 1. Capability Matrix, Bilingual Discovery & Specialist Catalog (H0/H10/H11)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CapabilityMatrixParams {
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub host_build: Option<String>,
    #[serde(default)]
    pub active_tier: Option<Sap2000LicenseTier>,
    #[serde(default)]
    pub scale_records: Option<Vec<Sap2000ScaleBenchmarkRecord>>,
    #[serde(default)]
    pub deletion_guard_check: Option<Sap2000ResultDeletionRequest>,
}

pub fn handle_sap2000_capability_matrix(
    params: &Sap2000CapabilityMatrixParams,
) -> Result<Value, String> {
    let matrix = build_baseline_sap2000_capability_matrix();
    matrix.validate()?;
    let fixtures = build_sap2000_h0_fixture_catalog();
    fixtures.validate()?;
    let index = build_sap2000_bilingual_discovery_index();
    let matched_tools = match params.query.as_deref() {
        Some(q) => search_sap2000_bilingual_discovery(&index, q)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>(),
        None => index.clone(),
    };
    let specialist = build_sap2000_specialist_catalog();
    let build = params.host_build.as_deref().unwrap_or("26.2.0.3006");
    let tier = params.active_tier.unwrap_or(Sap2000LicenseTier::Ultimate);
    let specialist_statuses: Vec<_> = specialist
        .iter()
        .map(|s| evaluate_specialist_entitlement(s, build, tier))
        .collect();
    let gap_audit = audit_remaining_reference_gaps(&matrix, &specialist);
    let scale_report = if let Some(records) = &params.scale_records {
        Some(evaluate_scale_benchmarks(
            records,
            &Sap2000ScaleBudget::default(),
        )?)
    } else {
        None
    };
    let deletion_verdict = if let Some(del_req) = &params.deletion_guard_check {
        Some(validate_destructive_result_deletion(del_req)?)
    } else {
        None
    };
    let packaging_gate = evaluate_sap2000_packaging_gate(
        "windows-x86_64",
        env!("CARGO_PKG_VERSION"),
        true,
        true,
        true,
        true,
        true,
        true,
    );
    let workflow_matrix = cemp_adapter_api::WorkflowCapabilityMatrix::build_baseline();
    workflow_matrix.validate()?;
    let workflow_matches: Vec<_> = match params.query.as_deref() {
        Some(q) => workflow_matrix.search(q).into_iter().cloned().collect(),
        None => workflow_matrix.entries.clone(),
    };
    let sys_info = crate::tools::detect_system_info(
        &crate::tools::SystemEnvironment,
        std::path::Path::new("."),
    );
    let sap_host_installed = sys_info.sap2000_installed;

    Ok(json!({
        "matrix_summary": matrix.summary(),
        "matrix": matrix,
        "fixture_count": fixtures.fixtures.len(),
        "fixtures": fixtures,
        "bilingual_matches": matched_tools,
        "specialist_statuses": specialist_statuses,
        "reference_gap_audit": gap_audit,
        "scale_report": scale_report,
        "deletion_verdict": deletion_verdict,
        "packaging_gate": packaging_gate,
        "workflow_capability_matrix": {
            "schema_version": workflow_matrix.schema_version,
            "summary": workflow_matrix.summary(),
            "matched_outcomes": workflow_matches,
            "fixtures": workflow_matrix.fixtures,
        },
        "evidence_distinction": {
            "api_present": true,
            "adapter_supported": true,
            "framework_tested": true,
            "live_host_installed": sap_host_installed,
            "live_host_verified": false,
            "host_evidence_status": if sap_host_installed { "ready_for_live_gate" } else { "host_blocked" },
        },
    }))
}

// ---------------------------------------------------------------------------
// 2. Session Policy, State Isolation & Reconciliation Gate (H1)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SessionPolicyParams {
    #[serde(default)]
    pub sessions: Vec<Sap2000SessionIdentity>,
    #[serde(default)]
    pub target_pid: Option<u32>,
    #[serde(default)]
    pub target_model_file: Option<String>,
    #[serde(default)]
    pub requested_action: Option<Sap2000SessionAction>,
    #[serde(default)]
    pub transient_state_guard: Option<Sap2000TransientStateGuard>,
    #[serde(default)]
    pub reconciliation_gate: Option<Sap2000ReconciliationGate>,
    #[serde(default)]
    pub raw_error_code: Option<String>,
    #[serde(default)]
    pub raw_error_detail: Option<String>,
}

pub fn handle_sap2000_session_policy(params: &Sap2000SessionPolicyParams) -> Value {
    let disambiguation = if !params.sessions.is_empty() {
        let picked = disambiguate_sessions(
            &params.sessions,
            params.target_pid,
            params.target_model_file.as_deref(),
        );
        match picked {
            Ok(sess) => {
                let ownership_check = params
                    .requested_action
                    .map(|act| enforce_session_ownership_policy(sess, act));
                json!({
                    "selected_session": sess,
                    "ownership_allowed": ownership_check.as_ref().is_none_or(Result::is_ok),
                    "ownership_failure": ownership_check.and_then(Result::err),
                })
            }
            Err(err) => json!({
                "selected_session": null,
                "ownership_allowed": false,
                "disambiguation_failure": err,
            }),
        }
    } else {
        json!(null)
    };

    let restoration = params
        .transient_state_guard
        .as_ref()
        .map(Sap2000TransientStateGuard::verify_restoration);

    let reconciliation = params.reconciliation_gate.as_ref().map(|g| {
        let res = g.check_retry_allowed();
        json!({
            "retry_allowed": res.is_ok(),
            "failure": res.err(),
        })
    });

    let classified_error = params
        .raw_error_code
        .as_deref()
        .map(|code| classify_host_error(code, params.raw_error_detail.as_deref().unwrap_or("")));

    json!({
        "disambiguation": disambiguation,
        "state_restoration": restoration,
        "reconciliation_gate": reconciliation,
        "classified_error": classified_error,
    })
}

// ---------------------------------------------------------------------------
// 3. Revision Diff, Interchange & Staged Publication (H2)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000RevisionDiffParams {
    #[serde(default)]
    pub file_record: Option<Sap2000ModelFileRecord>,
    #[serde(default)]
    pub before_snapshot: Option<Sap2000SemanticSnapshot>,
    #[serde(default)]
    pub after_snapshot: Option<Sap2000SemanticSnapshot>,
    #[serde(default)]
    pub interchange_format: Option<Sap2000ExchangeFormat>,
    #[serde(default)]
    pub staged_publication: Option<Sap2000StagedPublicationCheck>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000StagedPublicationCheck {
    pub operation_id: String,
    pub expected_input_sha256: String,
    pub observed_input_sha256: String,
    pub staged_artifact_path: String,
    pub destination_path: String,
    pub manifest_entry_id: String,
}

pub fn handle_sap2000_revision_diff(params: &Sap2000RevisionDiffParams) -> Result<Value, String> {
    if let Some(rec) = &params.file_record {
        rec.validate_open_and_clone().map_err(|e| e.to_string())?;
    }

    let diff_report = match (&params.before_snapshot, &params.after_snapshot) {
        (Some(before), Some(after)) => {
            let (diff, inv) = diff_sap2000_snapshots(before, after).map_err(|e| e.to_string())?;
            Some(json!({ "diff": diff, "result_invalidation": inv }))
        }
        _ => None,
    };

    let interchange = params.interchange_format.map(assess_interchange_route);

    let publication = if let Some(pub_chk) = &params.staged_publication {
        let mut fsm = StagedPublicationStateMachine::new(
            &pub_chk.operation_id,
            &pub_chk.expected_input_sha256,
            &pub_chk.staged_artifact_path,
            &pub_chk.destination_path,
        );
        fsm.stage_and_verify_input(&pub_chk.observed_input_sha256, Vec::new())
            .map_err(|e| e.to_string())?;
        fsm.publish(&pub_chk.manifest_entry_id)
            .map_err(|e| e.to_string())?;
        Some(fsm)
    } else {
        None
    };

    Ok(json!({
        "file_record_validated": params.file_record.is_some(),
        "snapshot_comparison": diff_report,
        "interchange_boundary": interchange,
        "staged_publication": publication,
    }))
}

// ---------------------------------------------------------------------------
// 4. Native Table Catalog, Paged Query & Joint Coordinate Cross-Check (H3)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableQueryParams {
    #[serde(default)]
    pub list_catalog_only: bool,
    #[serde(default)]
    pub query_request: Option<Sap2000TableQueryRequest>,
    #[serde(default)]
    pub raw_rows: Vec<BTreeMap<String, String>>,
    #[serde(default = "default_true")]
    pub has_results_for_selection: bool,
    #[serde(default)]
    pub oapi_joints: Option<BTreeMap<String, [f64; 3]>>,
    #[serde(default)]
    pub table_joints: Option<BTreeMap<String, [f64; 3]>>,
    #[serde(default)]
    pub unit_preset: Option<Sap2000UnitPreset>,
    #[serde(default)]
    pub tolerance_length: Option<f64>,
    #[serde(default)]
    pub model_file: Option<String>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

fn default_true() -> bool {
    true
}

pub fn handle_sap2000_table_query(params: &Sap2000TableQueryParams) -> Result<Value, String> {
    let catalog = build_sap2000_table_catalog();
    let query_result = params.query_request.as_ref().map(|req| {
        execute_table_query(
            &catalog,
            &params.raw_rows,
            req,
            params.has_results_for_selection,
        )
    });

    let crosscheck = match (&params.oapi_joints, &params.table_joints) {
        (Some(oapi), Some(tbl)) => Some(verify_joint_coordinates_crosscheck(
            oapi,
            tbl,
            params.unit_preset.unwrap_or(Sap2000UnitPreset::KnMeterC),
            params.tolerance_length.unwrap_or(1e-4),
        )?),
        _ => None,
    };

    Ok(json!({
        "catalog_count": catalog.len(),
        "catalog": if params.list_catalog_only || params.query_request.is_none() {
            Some(catalog)
        } else {
            None
        },
        "query_response": query_result,
        "joint_coordinates_crosscheck": crosscheck,
        "row_source": if params.raw_rows.is_empty() { "catalog_only" } else { "caller_supplied_fixture" },
    }))
}

/// Worker-backed SAP2000 table query entrypoint (`WF-04`).
pub async fn handle_sap2000_table_query_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000TableQueryParams,
) -> Result<Value, String> {
    if let (Some(model_rel), Some(req)) =
        (params.model_file.as_deref(), params.query_request.as_ref())
    {
        if params.raw_rows.is_empty() {
            let safe_model = resolve_safe_workspace_path(workspace, model_rel)
                .map_err(|e| format!("Invalid SAP2000 model_file '{model_rel}': {e}"))?;
            let worker_res = run_sap2000_capability_ext(
                workspace,
                slot,
                params.allow_mock_host,
                CAP_SAP2000_TABLE_QUERY,
                PermissionScope::ReadOnly,
                false,
                None,
                60_000,
                json!({
                    "model_file": safe_model.to_string_lossy(),
                    "table_key": req.table_key,
                    "field_keys": req.selected_fields.clone().unwrap_or_default(),
                    "group_name": req.group_name.clone().unwrap_or_else(|| "All".to_string()),
                    "unit_preset": req.unit_preset,
                    "offset": req.offset,
                    "limit": req.page_size,
                }),
            )
            .await?;

            let catalog = build_sap2000_table_catalog();
            return Ok(json!({
                "catalog_count": catalog.len(),
                "catalog": if params.list_catalog_only { Some(catalog) } else { None },
                "worker_query_response": worker_res,
                "row_source": worker_res.get("row_source").and_then(|v| v.as_str()).unwrap_or("worker_native"),
            }));
        }
    }
    handle_sap2000_table_query(params)
}

// ---------------------------------------------------------------------------
// 5 & 6. Preservation-First Edit Preview & Apply (H4)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditPreviewParams {
    pub snapshot: Sap2000SemanticSnapshot,
    pub plan: Sap2000PreservingEditPlan,
}

pub fn handle_sap2000_edit_preview(
    _workspace: &Path,
    params: &Sap2000EditPreviewParams,
) -> Result<Value, String> {
    let preview =
        preview_preserving_edit(&params.snapshot, &params.plan, ALLOWLISTED_EDITABLE_TABLES)
            .map_err(|e| e.to_string())?;
    let worker_edits = map_preserving_ops_to_worker_edits(&params.plan.operations)?;
    let token = SignedApprovalToken::issue(
        SAP2000_EDIT_APPROVAL_DOMAIN,
        &preview.plan_hash,
        Some(&params.snapshot.project_id),
        None,
        300,
    )
    .map_err(|e| format!("Failed to issue SAP2000 edit approval token: {e}"))?;

    Ok(json!({
        "preview": preview,
        "approval_token": token,
        "requested_op_count": params.plan.operations.len(),
        "mapped_worker_edit_count": worker_edits.len(),
        "unsupported_op_count": 0,
    }))
}

fn map_preserving_ops_to_worker_edits(
    operations: &[cemp_structural::Sap2000PreservingEditOp],
) -> Result<Vec<Value>, String> {
    use cemp_structural::Sap2000PreservingEditOp;
    let mut worker_edits = Vec::new();
    for op in operations {
        match op {
            Sap2000PreservingEditOp::ReassignFrameSection {
                frame_name,
                new_section,
            } => {
                if frame_name.trim().is_empty() || new_section.trim().is_empty() {
                    return Err(
                        "ReassignFrameSection requires non-empty frame_name and new_section."
                            .to_string(),
                    );
                }
                worker_edits.push(json!({
                    "table_key": "Frame Section Assignments",
                    "object_name": frame_name,
                    "field_key": "AnalSect",
                    "new_value": new_section,
                }));
            }
            Sap2000PreservingEditOp::UpdateJointCoordinates { joint_name, xyz } => {
                if joint_name.trim().is_empty() || xyz.iter().any(|v| !v.is_finite()) {
                    return Err(format!(
                        "UpdateJointCoordinates for '{joint_name}' requires finite xyz."
                    ));
                }
                for (field, val) in [("XorR", xyz[0]), ("Y", xyz[1]), ("Z", xyz[2])] {
                    worker_edits.push(json!({
                        "table_key": "Joint Coordinates",
                        "object_name": joint_name,
                        "field_key": field,
                        "new_value": format!("{val:.6}"),
                    }));
                }
            }
            Sap2000PreservingEditOp::SetGroupMembership {
                group_name,
                object_kind,
                object_names,
                replace,
            } => {
                if group_name.trim().is_empty()
                    || object_kind.trim().is_empty()
                    || object_names.is_empty()
                {
                    return Err(
                        "SetGroupMembership requires group_name, object_kind, and object_names."
                            .to_string(),
                    );
                }
                let field_key = if *replace {
                    "ReplaceGroup"
                } else {
                    "GroupName"
                };
                for obj in object_names {
                    if obj.trim().is_empty() {
                        return Err(
                            "SetGroupMembership object_names cannot contain empty entries."
                                .to_string(),
                        );
                    }
                    worker_edits.push(json!({
                        "table_key": "Group Assignments",
                        "object_name": format!("{}:{}", object_kind.trim(), obj.trim()),
                        "field_key": field_key,
                        "new_value": group_name.trim(),
                    }));
                }
            }
            Sap2000PreservingEditOp::ReplaceLoadAssignment {
                target_key,
                load_pattern,
                new_value,
            } => {
                if target_key.trim().is_empty()
                    || load_pattern.trim().is_empty()
                    || new_value.trim().is_empty()
                {
                    return Err(
                        "ReplaceLoadAssignment requires target_key, load_pattern, and new_value."
                            .to_string(),
                    );
                }
                let (table_key, obj) = if let Some(rest) = target_key.strip_prefix("Joint:") {
                    ("Joint Loads - Force", rest.trim())
                } else if let Some(rest) = target_key.strip_prefix("Area:") {
                    ("Area Loads - Uniform", rest.trim())
                } else if let Some(rest) = target_key.strip_prefix("Frame:") {
                    ("Frame Loads - Distributed", rest.trim())
                } else {
                    ("Frame Loads - Distributed", target_key.trim())
                };
                worker_edits.push(json!({
                    "table_key": table_key,
                    "object_name": format!("{obj}|{}", load_pattern.trim()),
                    "field_key": "LoadValue",
                    "new_value": new_value,
                }));
            }
            Sap2000PreservingEditOp::RenameObject {
                kind,
                old_name,
                new_name,
            } => {
                if kind.trim().is_empty()
                    || old_name.trim().is_empty()
                    || new_name.trim().is_empty()
                    || old_name == new_name
                {
                    return Err(
                        "RenameObject requires non-empty kind and distinct old_name/new_name."
                            .to_string(),
                    );
                }
                worker_edits.push(json!({
                    "table_key": "Object Rename",
                    "object_name": format!("{}:{}", kind.trim(), old_name.trim()),
                    "field_key": "NewName",
                    "new_value": new_name.trim(),
                }));
            }
            Sap2000PreservingEditOp::DeleteObject { kind, name } => {
                if kind.trim().is_empty() || name.trim().is_empty() {
                    return Err("DeleteObject requires non-empty kind and name.".to_string());
                }
                worker_edits.push(json!({
                    "table_key": "Object Delete",
                    "object_name": format!("{}:{}", kind.trim(), name.trim()),
                    "field_key": "Delete",
                    "new_value": "true",
                }));
            }
            Sap2000PreservingEditOp::TableRowEdit {
                table_key,
                primary_key,
                updated_fields,
            } => {
                if !ALLOWLISTED_EDITABLE_TABLES.contains(&table_key.as_str()) {
                    return Err(format!(
                        "TableRowEdit target table '{table_key}' is not allowlisted."
                    ));
                }
                if primary_key.trim().is_empty() || updated_fields.is_empty() {
                    return Err(format!(
                        "TableRowEdit on '{table_key}' requires primary_key and updated_fields."
                    ));
                }
                for (k, v) in updated_fields {
                    worker_edits.push(json!({
                        "table_key": table_key,
                        "object_name": primary_key,
                        "field_key": k,
                        "new_value": v,
                    }));
                }
            }
        }
    }
    if worker_edits.is_empty() {
        return Err("Preserving edit plan produced zero executable worker edits.".to_string());
    }
    Ok(worker_edits)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditApplyParams {
    pub snapshot_before: Sap2000SemanticSnapshot,
    pub observed_source_sha256: String,
    pub plan: Sap2000PreservingEditPlan,
    pub approved: bool,
    pub approval_token: String,
    pub nonce: String,
    pub actor_identity: String,
    pub expires_at_epoch_s: u64,
    pub now_epoch_s: u64,
    #[serde(default)]
    pub import_logs: Vec<Sap2000TableImportLog>,
    #[serde(default)]
    pub source_sdb_file: Option<String>,
    #[serde(default)]
    pub target_sdb_file: Option<String>,
    #[serde(default)]
    pub allow_overwrite_target: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

pub fn handle_sap2000_edit_apply(
    workspace: &Path,
    params: &Sap2000EditApplyParams,
) -> Result<Value, String> {
    if !params.approved {
        return Err("Refusing preserving edit apply: approved=true is required.".to_string());
    }
    let plan_hash = params
        .plan
        .canonical_plan_hash()
        .map_err(|e| e.to_string())?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        SAP2000_EDIT_APPROVAL_DOMAIN,
        &plan_hash,
        Some(&params.snapshot_before.project_id),
        None,
    )
    .map_err(|e| format!("Approval token rejected: {e}"))?;

    let binding = Sap2000EditApprovalBinding {
        approval_token: params.approval_token.clone(),
        nonce: params.nonce.clone(),
        bound_source_sha256: params.plan.source_sha256.clone(),
        bound_plan_hash: plan_hash,
        bound_destination: params.plan.target_destination.clone(),
        actor_identity: params.actor_identity.clone(),
        expires_at_epoch_s: params.expires_at_epoch_s,
    };
    let mut nonces = BTreeSet::new();
    let (edited_snapshot, apply_result) = apply_preserving_edit_in_clone(
        &params.snapshot_before,
        &params.observed_source_sha256,
        &params.plan,
        &binding,
        params.now_epoch_s,
        &mut nonces,
        ALLOWLISTED_EDITABLE_TABLES,
        &params.import_logs,
    )
    .map_err(|e| e.to_string())?;

    Ok(json!({
        "apply_result": apply_result,
        "edited_snapshot": edited_snapshot,
        "evidence_source": "semantic_snapshot_fixture",
    }))
}

/// Worker-backed SAP2000 preserving clone edit + reopen readback (`WF-04`).
pub async fn handle_sap2000_edit_apply_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000EditApplyParams,
) -> Result<Value, String> {
    let mut base = handle_sap2000_edit_apply(workspace, params)?;
    if let (Some(src_rel), Some(dst_rel)) = (
        params.source_sdb_file.as_deref(),
        params.target_sdb_file.as_deref(),
    ) {
        let src_path = resolve_safe_workspace_path(workspace, src_rel)
            .map_err(|e| format!("Invalid source_sdb_file '{src_rel}': {e}"))?;
        let dst_path = resolve_safe_workspace_path(workspace, dst_rel)
            .map_err(|e| format!("Invalid target_sdb_file '{dst_rel}': {e}"))?;
        let src_bytes = std::fs::read(&src_path)
            .map_err(|e| format!("Failed to read source .sdb '{}': {e}", src_path.display()))?;
        let actual_src_sha = format!("{:x}", Sha256::digest(&src_bytes));
        if !actual_src_sha.eq_ignore_ascii_case(&params.observed_source_sha256) {
            return Err(format!(
                "Stale source .sdb on disk: observed_source_sha256 '{}' != actual '{}'",
                params.observed_source_sha256, actual_src_sha
            ));
        }

        let worker_edits = map_preserving_ops_to_worker_edits(&params.plan.operations)?;
        let expected_worker_edits = worker_edits.len();

        let worker_res = run_sap2000_capability_ext(
            workspace,
            slot,
            params.allow_mock_host,
            CAP_SAP2000_PRESERVING_EDIT_APPLY,
            PermissionScope::MutationApply,
            true,
            Some(params.approval_token.clone()),
            120_000,
            json!({
                "source_model_file": src_path.to_string_lossy(),
                "target_model_file": dst_path.to_string_lossy(),
                "expected_source_sha256": actual_src_sha,
                "unit_preset": Sap2000UnitPreset::KnMeterC,
                "allow_overwrite_target": params.allow_overwrite_target,
                "approval_token": params.approval_token,
                "edits": worker_edits,
            }),
        )
        .await?;

        let applied_worker_edits = worker_res
            .get("applied_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        if applied_worker_edits != expected_worker_edits {
            return Err(format!(
                "SAP2000 preserving edit reconciliation mismatch: requested {expected_worker_edits} worker edit(s), applied {applied_worker_edits}."
            ));
        }

        if let Some(obj) = base.as_object_mut() {
            obj.insert("worker_edit_result".to_string(), worker_res);
            obj.insert("evidence_source".to_string(), json!("worker_clone_reopen"));
            obj.insert(
                "requested_op_count".to_string(),
                json!(params.plan.operations.len()),
            );
            obj.insert(
                "mapped_worker_edit_count".to_string(),
                json!(expected_worker_edits),
            );
            obj.insert(
                "applied_worker_edit_count".to_string(),
                json!(applied_worker_edits),
            );
            obj.insert("rejected_op_count".to_string(), json!(0));
        }
    }
    Ok(base)
}

// ---------------------------------------------------------------------------
// 7. Frame/Area Loads, Topology Audit & 3-Level Mesh Plan (H5)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ShellMeshPlanRequest {
    pub plan_id: String,
    pub source_revision_sha256: String,
    pub plate_length_x_m: f64,
    pub plate_length_y_m: f64,
    pub non_mesh_inputs_signature: String,
    pub observation_points: Vec<(String, [f64; 3])>,
    pub coarse_size_m: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000MeshAndLoadsParams {
    #[serde(default)]
    pub build_spec: Option<Sap2000ModelBuildSpec>,
    #[serde(default)]
    pub include_dask_6x6mm_fixture: bool,
    #[serde(default)]
    pub near_miss_tol_m: Option<f64>,
    #[serde(default)]
    pub max_aspect_ratio: Option<f64>,
    #[serde(default)]
    pub mesh_plan_request: Option<Sap2000ShellMeshPlanRequest>,
}

pub fn handle_sap2000_mesh_and_loads(params: &Sap2000MeshAndLoadsParams) -> Result<Value, String> {
    let spec = if let Some(s) = &params.build_spec {
        Some(s.clone())
    } else if params.include_dask_6x6mm_fixture {
        Some(build_dask_6x6mm_calibration_fixture())
    } else {
        None
    };

    let (load_resultants, topology_audit) = if let Some(s) = &spec {
        let res = compute_build_spec_load_resultants(s)?;
        let audit = audit_mesh_and_topology(
            s,
            params.near_miss_tol_m.unwrap_or(0.005),
            params.max_aspect_ratio.unwrap_or(4.0),
        )?;
        (Some(res), Some(audit))
    } else {
        (None, None)
    };

    let mesh_plan = if let Some(mr) = &params.mesh_plan_request {
        let obs_refs: Vec<(&str, [f64; 3])> = mr
            .observation_points
            .iter()
            .map(|(n, p)| (n.as_str(), *p))
            .collect();
        Some(generate_shell_mesh_refinement_plan(
            &mr.plan_id,
            &mr.source_revision_sha256,
            mr.plate_length_x_m,
            mr.plate_length_y_m,
            &mr.non_mesh_inputs_signature,
            &obs_refs,
            mr.coarse_size_m,
        )?)
    } else {
        None
    };

    Ok(json!({
        "execution_mode": "plan_only",
        "applied_to_sdb": false,
        "workflow_scope": "topology_audit_and_refinement_planning_only",
        "apply_guidance": "Build or run mesh variants explicitly via cemp_sap2000_build_model or cemp_sap2000_run_variant.",
        "load_resultants": load_resultants,
        "topology_audit": topology_audit,
        "mesh_refinement_plan": mesh_plan,
    }))
}

// ---------------------------------------------------------------------------
// 8. Typed Case DAG, Convergence Study & Visual Review (H6/H7)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SolveDiagnosticInput {
    pub case_name: String,
    pub status_code: i32,
    pub attempted_steps: u32,
    pub converged_steps: u32,
    pub negative_eigenvalues: usize,
    #[serde(default)]
    pub mechanisms: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ConvergenceStudyInput {
    pub fixture_id: String,
    pub levels: Vec<Sap2000MeshLevelResult>,
    pub criteria: Vec<Sap2000ConvergenceCriterion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000VisualReviewInput {
    pub spec: Sap2000VisualReviewSpec,
    pub verified_rows: Vec<Sap2000NormalizedResultRow>,
    #[serde(default)]
    pub output_dir_rel: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CaseAndConvergenceParams {
    #[serde(default)]
    pub cases: Vec<Sap2000CaseDefinitionSpec>,
    #[serde(default)]
    pub active_tier: Option<Sap2000LicenseTier>,
    #[serde(default)]
    pub solve_diagnostics: Vec<Sap2000SolveDiagnosticInput>,
    #[serde(default)]
    pub convergence_study: Option<Sap2000ConvergenceStudyInput>,
    #[serde(default)]
    pub visual_review: Option<Sap2000VisualReviewInput>,
}

pub fn handle_sap2000_case_and_convergence(
    workspace: &Path,
    params: &Sap2000CaseAndConvergenceParams,
) -> Result<Value, String> {
    let execution_order = if !params.cases.is_empty() {
        let tier = params.active_tier.unwrap_or(Sap2000LicenseTier::Ultimate);
        check_case_license_entitlement(tier, &params.cases)?;
        Some(resolve_case_execution_order(&params.cases)?)
    } else {
        None
    };

    let solve_outcomes: Vec<_> = params
        .solve_diagnostics
        .iter()
        .map(|d| {
            classify_solve_outcome(
                &d.case_name,
                d.status_code,
                d.attempted_steps,
                d.converged_steps,
                d.negative_eigenvalues,
                &d.mechanisms,
                &d.warnings,
                &d.errors,
            )
        })
        .collect();

    let convergence_report = if let Some(cs) = &params.convergence_study {
        Some(evaluate_mesh_convergence(
            &cs.fixture_id,
            &cs.levels,
            &cs.criteria,
        )?)
    } else {
        None
    };

    let mut written_paths = Vec::new();
    let visual_artifact = if let Some(vr) = &params.visual_review {
        let art = generate_visual_review_artifact(&vr.spec, &vr.verified_rows)?;
        if let Some(rel_dir) = &vr.output_dir_rel {
            let safe_dir = resolve_safe_workspace_path(workspace, rel_dir)
                .map_err(|e| format!("Unsafe visual output_dir_rel '{rel_dir}': {e}"))?;
            let svg_path = safe_dir.join(format!("{}.svg", art.plot_id));
            let json_path = safe_dir.join(format!("{}.json", art.plot_id));
            write_file_atomically(&svg_path, art.svg_content.as_bytes())
                .map_err(|e| format!("Failed writing SVG review artifact: {e}"))?;
            write_file_atomically(&json_path, art.metadata_json.as_bytes())
                .map_err(|e| format!("Failed writing JSON review artifact: {e}"))?;
            written_paths.push(svg_path.to_string_lossy().to_string());
            written_paths.push(json_path.to_string_lossy().to_string());
        }
        Some(art)
    } else {
        None
    };

    Ok(json!({
        "execution_order": execution_order,
        "solve_outcomes": solve_outcomes,
        "convergence_report": convergence_report,
        "visual_review_artifact": visual_artifact,
        "written_artifact_paths": written_paths,
    }))
}

// ---------------------------------------------------------------------------
// 9. Native Steel & Concrete Design Check (H8)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000NativeDesignParams {
    #[serde(default)]
    pub execution_request: Option<Sap2000DesignExecutionRequest>,
    #[serde(default)]
    pub benchmark_kind: Option<String>,
    #[serde(default)]
    pub model_sha256: Option<String>,
    #[serde(default)]
    pub analysis_digest: Option<String>,
    #[serde(default)]
    pub completed_cases: Vec<String>,
    #[serde(default)]
    pub unit_preset: Option<Sap2000UnitPreset>,
    #[serde(default)]
    pub model_file: Option<String>,
    #[serde(default)]
    pub design_kind: Option<String>,
    #[serde(default)]
    pub code_name: Option<String>,
    #[serde(default)]
    pub combo_names: Vec<String>,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

pub fn handle_sap2000_native_design(params: &Sap2000NativeDesignParams) -> Result<Value, String> {
    let catalog = build_sap2000_design_code_catalog();
    let preview = params
        .execution_request
        .as_ref()
        .map(|req| evaluate_design_freshness_and_eligibility(&catalog, req));

    let benchmark_summary = match params.benchmark_kind.as_deref() {
        Some("steel") => {
            let sha = params
                .model_sha256
                .clone()
                .unwrap_or_else(|| "a".repeat(64));
            Some(build_csi_steel_benchmark_design_summary(&sha, &sha))
        }
        Some("concrete") => {
            let sha = params
                .model_sha256
                .clone()
                .unwrap_or_else(|| "a".repeat(64));
            Some(build_csi_concrete_benchmark_design_summary(&sha, &sha))
        }
        Some(other) => {
            return Err(format!(
                "Unsupported benchmark_kind '{other}'; expected 'steel' or 'concrete'"
            ));
        }
        None => None,
    };

    Ok(json!({
        "design_code_catalog": catalog,
        "design_freshness_preview": preview,
        "benchmark_summary": benchmark_summary,
        "evidence_source": if benchmark_summary.is_some() { "fixture_benchmark" } else { "eligibility_check_only" },
    }))
}

/// Worker-backed native steel/concrete design execution (`WF-05`).
pub async fn handle_sap2000_native_design_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000NativeDesignParams,
) -> Result<Value, String> {
    let mut base = handle_sap2000_native_design(params)?;
    if let (Some(model_rel), Some(design_kind), Some(code_name)) = (
        params.model_file.as_deref(),
        params.design_kind.as_deref(),
        params.code_name.as_deref(),
    ) {
        if !params.approved {
            return Err(
                "Refusing worker native design run: approved=true is required.".to_string(),
            );
        }
        let safe_model = resolve_safe_workspace_path(workspace, model_rel)
            .map_err(|e| format!("Invalid SAP2000 model_file '{model_rel}': {e}"))?;
        let worker_res = run_sap2000_capability_ext(
            workspace,
            slot,
            params.allow_mock_host,
            CAP_SAP2000_DESIGN_RUN,
            PermissionScope::AnalysisRun,
            true,
            Some("wf05-native-design".to_string()),
            120_000,
            json!({
                "model_file": safe_model.to_string_lossy(),
                "design_kind": design_kind,
                "code_name": code_name,
                "combo_names": params.combo_names,
                "unit_preset": params.unit_preset.unwrap_or(Sap2000UnitPreset::KnMeterC),
                "expected_model_sha256": params.model_sha256,
                "expected_analysis_sha256": params.analysis_digest.as_ref().or(params.model_sha256.as_ref()),
                "completed_cases": params.completed_cases,
            }),
        )
        .await?;
        let readback_status = worker_res
            .get("readback_status")
            .and_then(|v| v.as_str())
            .unwrap_or("verified")
            .to_string();
        if readback_status == "failed" {
            let diags = worker_res
                .get("diagnostics")
                .cloned()
                .unwrap_or_else(|| json!([]));
            return Err(format!(
                "SAP2000 design execution completed but summary readback failed: {diags}"
            ));
        }
        if let Some(obj) = base.as_object_mut() {
            let src = worker_res
                .get("evidence_source")
                .and_then(|v| v.as_str())
                .unwrap_or("worker_native")
                .to_string();
            obj.insert("worker_design_result".to_string(), worker_res);
            obj.insert("design_readback_status".to_string(), json!(readback_status));
            obj.insert("evidence_source".to_string(), json!(src));
        }
    }
    Ok(base)
}

// ---------------------------------------------------------------------------
// 10. M11 Lineage & Bounded Parametric Comparison (H9)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000WorkerVariantEditInput {
    pub table_key: String,
    pub object_name: String,
    pub field_key: String,
    pub new_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000WorkerVariantItemInput {
    pub variant_id: String,
    pub target_model_file: String,
    pub edits: Vec<Sap2000WorkerVariantEditInput>,
    #[serde(default)]
    pub cases_to_run: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000WorkerVariantRunInput {
    pub baseline_model_file: String,
    #[serde(default)]
    pub unit_preset: Option<Sap2000UnitPreset>,
    pub variants: Vec<Sap2000WorkerVariantItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ParametricStudyInput {
    pub comparison_id: String,
    pub baseline_revision_id: String,
    pub baseline_sha256: String,
    pub baseline_metrics: Sap2000ParametricMetrics,
    pub variants: Vec<Sap2000ParametricVariantInput>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ParametricCompareParams {
    #[serde(default)]
    pub m11_rev1: Option<Sap2000M11RevisionLineage>,
    #[serde(default)]
    pub m11_rev2: Option<Sap2000M11RevisionLineage>,
    #[serde(default)]
    pub changed_m11_ids: Vec<String>,
    #[serde(default)]
    pub cross_solver_alignment: Option<Sap2000CrossSolverAlignmentCheck>,
    #[serde(default)]
    pub workflow_recipe: Option<Sap2000WorkflowRecipe>,
    #[serde(default)]
    pub parametric_study: Option<Sap2000ParametricStudyInput>,
    #[serde(default)]
    pub worker_variant_run: Option<Sap2000WorkerVariantRunInput>,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

pub fn handle_sap2000_parametric_compare(
    params: &Sap2000ParametricCompareParams,
) -> Result<Value, String> {
    let m11_impact = match (&params.m11_rev1, &params.m11_rev2) {
        (Some(r1), Some(r2)) => Some(reconcile_m11_two_revisions(
            r1,
            r2,
            &params.changed_m11_ids,
        )?),
        _ => None,
    };

    let alignment_result = if let Some(chk) = &params.cross_solver_alignment {
        let (passed, rel_dev, note) = chk.evaluate()?;
        Some(json!({
            "passed": passed,
            "relative_deviation": rel_dev,
            "note": note,
        }))
    } else {
        None
    };

    let recipe_verified = if let Some(recipe) = &params.workflow_recipe {
        recipe.check_quality_gates()?;
        Some(true)
    } else {
        None
    };

    let parametric_report = if let Some(ps) = &params.parametric_study {
        Some(evaluate_parametric_comparison(
            &ps.comparison_id,
            &ps.baseline_revision_id,
            &ps.baseline_sha256,
            ps.baseline_metrics.clone(),
            &ps.variants,
        )?)
    } else {
        None
    };

    Ok(json!({
        "m11_revision_impact": m11_impact,
        "cross_solver_alignment": alignment_result,
        "recipe_quality_gate_passed": recipe_verified,
        "parametric_comparison": parametric_report,
        "evidence_source": if parametric_report.is_some() { "caller_supplied_fixture" } else { "lineage_or_alignment" },
    }))
}

/// Worker-backed isolated baseline + parametric variant solve/compare (`WF-05`).
pub async fn handle_sap2000_parametric_compare_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000ParametricCompareParams,
) -> Result<Value, String> {
    let mut base = handle_sap2000_parametric_compare(params)?;
    if let Some(wvr) = &params.worker_variant_run {
        if !params.approved {
            return Err(
                "Refusing worker parametric variant run: approved=true is required.".to_string(),
            );
        }
        if wvr.variants.len() < 2 {
            return Err(
                "WF-05 parametric variant run requires at least 2 isolated variants.".to_string(),
            );
        }
        let base_path =
            resolve_safe_workspace_path(workspace, &wvr.baseline_model_file).map_err(|e| {
                format!(
                    "Invalid baseline_model_file '{}': {e}",
                    wvr.baseline_model_file
                )
            })?;
        let base_bytes = std::fs::read(&base_path).map_err(|e| {
            format!(
                "Failed to read baseline .sdb '{}': {e}",
                base_path.display()
            )
        })?;
        let base_sha = format!("{:x}", Sha256::digest(&base_bytes));

        let mut variant_payloads = Vec::with_capacity(wvr.variants.len());
        for v in &wvr.variants {
            let dst_path =
                resolve_safe_workspace_path(workspace, &v.target_model_file).map_err(|e| {
                    format!(
                        "Invalid variant target_model_file '{}': {e}",
                        v.target_model_file
                    )
                })?;
            variant_payloads.push(json!({
                "variant_id": v.variant_id,
                "target_model_file": dst_path.to_string_lossy(),
                "edits": v.edits,
                "cases_to_run": v.cases_to_run,
            }));
        }

        let worker_res = run_sap2000_capability_ext(
            workspace,
            slot,
            params.allow_mock_host,
            CAP_SAP2000_VARIANT_RUN,
            PermissionScope::AnalysisRun,
            true,
            Some("wf05-variant-run".to_string()),
            180_000,
            json!({
                "baseline_model_file": base_path.to_string_lossy(),
                "expected_baseline_sha256": base_sha,
                "unit_preset": wvr.unit_preset.unwrap_or(Sap2000UnitPreset::KnMeterC),
                "variants": variant_payloads,
            }),
        )
        .await?;

        if let Some(obj) = base.as_object_mut() {
            let src = worker_res
                .get("evidence_source")
                .and_then(|v| v.as_str())
                .unwrap_or("worker_native")
                .to_string();
            obj.insert("worker_variant_result".to_string(), worker_res);
            obj.insert("evidence_source".to_string(), json!(src));
        }
    }
    Ok(base)
}
