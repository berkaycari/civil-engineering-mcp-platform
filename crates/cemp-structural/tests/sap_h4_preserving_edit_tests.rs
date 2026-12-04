use cemp_structural::{
    apply_preserving_edit_in_clone, preview_preserving_edit, Sap2000EditApprovalBinding,
    Sap2000PreservingEditError, Sap2000PreservingEditOp, Sap2000PreservingEditPlan,
    Sap2000SemanticSnapshot, Sap2000TableImportLog, Sap2000UnitPreset, ALLOWLISTED_EDITABLE_TABLES,
};
use std::collections::{BTreeMap, BTreeSet};

fn unmanaged_model_snapshot() -> Sap2000SemanticSnapshot {
    let mut joints = BTreeMap::new();
    joints.insert("J1".to_string(), [0.0, 0.0, 0.0]);
    joints.insert("J2".to_string(), [0.0, 0.0, 3.5]);

    let mut frames = BTreeMap::new();
    frames.insert("C1".to_string(), "W14X90".to_string());

    let mut unmanaged = BTreeMap::new();
    unmanaged.insert("TENDON_PT1".to_string(), "Parabolic-4Strands".to_string());
    unmanaged.insert(
        "STEEL_DESIGN_PREF".to_string(),
        "AISC360-16-LRFD".to_string(),
    );

    Sap2000SemanticSnapshot {
        project_id: "PRJ-H4".to_string(),
        revision_id: "R01".to_string(),
        source_sha256: "a".repeat(64),
        unit_preset: Sap2000UnitPreset::KnMeterC,
        joint_coords: joints,
        frame_assignments: frames,
        area_assignments: BTreeMap::new(),
        load_assignments: BTreeMap::new(),
        table_revisions: BTreeMap::new(),
        mesh_signature: "mesh-r1".to_string(),
        unmanaged_attributes: unmanaged,
        existing_result_cases: vec!["DEAD".to_string()],
    }
}

#[test]
fn sap_h4_preserving_edit_keeps_unmanaged_content_and_rejects_bad_rows_and_stale_source() {
    let snap = unmanaged_model_snapshot();
    let plan = Sap2000PreservingEditPlan {
        plan_id: "edit-1".to_string(),
        source_model_file: r"C:\src\bridge.sdb".to_string(),
        source_revision_id: "R01".to_string(),
        source_sha256: "a".repeat(64),
        target_destination: r"C:\out\bridge_r2.sdb".to_string(),
        operations: vec![Sap2000PreservingEditOp::ReassignFrameSection {
            frame_name: "C1".to_string(),
            new_section: "W14X120".to_string(),
        }],
    };

    let preview = preview_preserving_edit(&snap, &plan, ALLOWLISTED_EDITABLE_TABLES)
        .expect("preview succeeds");
    assert_eq!(preview.impact_counts.preserved_unmanaged_count, 2);
    assert!(preview.invalidated_design_results);

    let approval = Sap2000EditApprovalBinding {
        approval_token: "tok-h4".to_string(),
        nonce: "nonce-1".to_string(),
        bound_source_sha256: "a".repeat(64),
        bound_plan_hash: preview.plan_hash.clone(),
        bound_destination: r"C:\out\bridge_r2.sdb".to_string(),
        actor_identity: "engineer@cemp".to_string(),
        expires_at_epoch_s: 2_000_000_000,
    };

    // Stale source rejection
    let mut nonces = BTreeSet::new();
    let stale = apply_preserving_edit_in_clone(
        &snap,
        &"f".repeat(64),
        &plan,
        &approval,
        1_700_000_000,
        &mut nonces,
        ALLOWLISTED_EDITABLE_TABLES,
        &[],
    )
    .expect_err("stale source must fail");
    assert!(matches!(
        stale,
        Sap2000PreservingEditError::StaleSource { .. }
    ));

    // Unexpected native warning/truncation rejection
    let bad_log = Sap2000TableImportLog {
        table_key: "Frame Section Assignments".to_string(),
        fatal_count: 0,
        error_count: 0,
        warning_count: 1,
        truncated_fields: vec!["AnalSect".to_string()],
        messages: vec!["Truncated field".to_string()],
    };
    let rejected = apply_preserving_edit_in_clone(
        &snap,
        &"a".repeat(64),
        &plan,
        &approval,
        1_700_000_000,
        &mut nonces,
        ALLOWLISTED_EDITABLE_TABLES,
        &[bad_log],
    )
    .expect_err("warning/truncation must reject");
    assert!(matches!(
        rejected,
        Sap2000PreservingEditError::NativeTableImportRejected { .. }
    ));

    // Clean apply with a fresh nonce
    let mut fresh_nonces = BTreeSet::new();
    let (edited, apply_res) = apply_preserving_edit_in_clone(
        &snap,
        &"a".repeat(64),
        &plan,
        &approval,
        1_700_000_000,
        &mut fresh_nonces,
        ALLOWLISTED_EDITABLE_TABLES,
        &[],
    )
    .expect("clean apply succeeds");
    assert!(apply_res.applied_cleanly);
    assert_eq!(apply_res.verified_untouched_unmanaged_count, 2);
    assert_eq!(
        edited.unmanaged_attributes, snap.unmanaged_attributes,
        "unmanaged native settings must be preserved"
    );
    assert_eq!(
        edited.frame_assignments.get("C1").map(String::as_str),
        Some("W14X120")
    );

    // Replayed nonce must fail
    let replay = apply_preserving_edit_in_clone(
        &snap,
        &"a".repeat(64),
        &plan,
        &approval,
        1_700_000_000,
        &mut fresh_nonces,
        ALLOWLISTED_EDITABLE_TABLES,
        &[],
    )
    .expect_err("replayed nonce must fail");
    assert!(matches!(
        replay,
        Sap2000PreservingEditError::ApprovalMismatch { .. }
    ));
}

#[test]
fn sap_h4_rejects_non_allowlisted_table_and_missing_object() {
    let snap = unmanaged_model_snapshot();
    let mut fields = BTreeMap::new();
    fields.insert("Option".to_string(), "Unsafe".to_string());
    let plan = Sap2000PreservingEditPlan {
        plan_id: "edit-bad-table".to_string(),
        source_model_file: r"C:\src\bridge.sdb".to_string(),
        source_revision_id: "R01".to_string(),
        source_sha256: "a".repeat(64),
        target_destination: r"C:\out\bridge_r2.sdb".to_string(),
        operations: vec![Sap2000PreservingEditOp::TableRowEdit {
            table_key: "Program Control".to_string(),
            primary_key: "1".to_string(),
            updated_fields: fields,
        }],
    };
    let err = preview_preserving_edit(&snap, &plan, ALLOWLISTED_EDITABLE_TABLES)
        .expect_err("non-allowlisted table must fail");
    assert!(matches!(
        err,
        Sap2000PreservingEditError::TableNotAllowlisted { .. }
    ));
}
