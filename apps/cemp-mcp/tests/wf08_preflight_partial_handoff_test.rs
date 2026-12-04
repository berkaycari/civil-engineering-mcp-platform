use cemp_adapter_api::{
    evaluate_task_preflight, resume_workflow_with_decisions, BlockerReasonCode,
    TaskPreflightRequest,
};
use serde_json::json;
use std::collections::BTreeMap;

fn base_request() -> TaskPreflightRequest {
    TaskPreflightRequest {
        workflow_kind: "dwg_to_sap".to_string(),
        source_path: "models/frame_plan.dwg".to_string(),
        source_sha256: "abc123revision1".to_string(),
        model_revision: Some("rev-01".to_string()),
        intended_outcome: "Generate checked SAP2000 model and beam schedule".to_string(),
        write_scope: false,
        host_runtime: "autocad_2027".to_string(),
        host_installed: true,
        sap_tier: Some("Ultimate".to_string()),
        sap_tier_available: true,
        declared_units: Some("mm".to_string()),
        missing_xrefs: vec![],
        unsupported_objects: vec![],
        missing_structural_inputs: vec![],
        approval_granted: false,
        expected_source_sha256: Some("abc123revision1".to_string()),
        covered_items: vec!["grids:A-D".to_string(), "columns:C1-C8".to_string()],
        omitted_items: vec![],
        artifact_budget_bytes: 4 * 1024 * 1024,
    }
}

#[test]
fn wf08_blocker_fixtures_report_actionable_reasons_and_partial_scope() {
    // 1. Missing XREF
    let mut r1 = base_request();
    r1.missing_xrefs = vec!["grid_base.dwg".to_string()];
    let rep1 = evaluate_task_preflight(&r1);
    assert_eq!(rep1.status, "partial_needs_input");
    assert!(rep1.blockers.contains(&BlockerReasonCode::MissingXref));
    assert_eq!(
        rep1.partial_progress.answer_completeness,
        "partial_with_omissions"
    );
    assert!(rep1
        .partial_progress
        .omitted_scope
        .contains(&"xref:grid_base.dwg".to_string()));

    // 2. Unsupported Object
    let mut r2 = base_request();
    r2.unsupported_objects = vec!["AeccDbAlignment#104".to_string()];
    let rep2 = evaluate_task_preflight(&r2);
    assert!(rep2
        .blockers
        .contains(&BlockerReasonCode::UnsupportedObject));
    assert!(rep2
        .partial_progress
        .omitted_scope
        .contains(&"unsupported:AeccDbAlignment#104".to_string()));

    // 3. Unknown Units
    let mut r3 = base_request();
    r3.declared_units = None;
    let rep3 = evaluate_task_preflight(&r3);
    assert!(rep3.blockers.contains(&BlockerReasonCode::UnknownUnits));

    // 4. Missing Structural Input
    let mut r4 = base_request();
    r4.missing_structural_inputs = vec!["column_section_C300x500".to_string()];
    let rep4 = evaluate_task_preflight(&r4);
    assert!(rep4
        .blockers
        .contains(&BlockerReasonCode::MissingStructuralInput));

    // 5. Unavailable SAP Tier
    let mut r5 = base_request();
    r5.sap_tier = Some("NonlinearPlus".to_string());
    r5.sap_tier_available = false;
    let rep5 = evaluate_task_preflight(&r5);
    assert!(rep5
        .blockers
        .contains(&BlockerReasonCode::UnavailableSapTier));

    // 6. Interrupted Approval
    let mut r6 = base_request();
    r6.write_scope = true;
    r6.approval_granted = false;
    let rep6 = evaluate_task_preflight(&r6);
    assert!(rep6
        .blockers
        .contains(&BlockerReasonCode::InterruptedApproval));
    assert!(
        rep6.batched_decision_request
            .as_ref()
            .expect("batched request")
            .approval_required
    );
}

#[test]
fn wf08_resume_completes_workflow_after_batched_inputs_and_rejects_stale_source() {
    let mut req = base_request();
    req.write_scope = true;
    req.declared_units = None;
    req.missing_xrefs = vec!["xref_core.dwg".to_string()];
    req.missing_structural_inputs = vec!["concrete_grade".to_string()];

    let paused = evaluate_task_preflight(&req);
    assert_eq!(paused.status, "partial_needs_input");
    assert_eq!(paused.blockers.len(), 4);

    let mut decisions = BTreeMap::new();
    decisions.insert("declared_units".to_string(), json!("mm"));
    decisions.insert("attach_xrefs".to_string(), json!(["xref_core.dwg"]));
    decisions.insert(
        "structural_inputs".to_string(),
        json!({"concrete_grade": "C30/37"}),
    );

    let resumed = resume_workflow_with_decisions(
        &req,
        &paused.resume_token,
        &decisions,
        true,
        Some("lead_engineer"),
    )
    .expect("resume workflow");
    assert_eq!(resumed.status, "ready");
    assert!(resumed.blockers.is_empty());
    assert_eq!(resumed.partial_progress.answer_completeness, "exact");
    assert!(resumed.resume_token.approved);
    assert_eq!(
        resumed.resume_token.approved_by.as_deref(),
        Some("lead_engineer")
    );

    // Stale source rejects resumption cleanly
    let mut stale_req = req;
    stale_req.source_sha256 = "different_hash".to_string();
    let err = resume_workflow_with_decisions(
        &stale_req,
        &paused.resume_token,
        &decisions,
        true,
        Some("lead_engineer"),
    )
    .expect_err("stale revision must fail resume");
    assert!(err.contains("Stale resume token"));
}
