use cemp_structural::{
    classify_host_error, disambiguate_sessions, enforce_session_ownership_policy,
    Sap2000CancellationOutcome, Sap2000HostFailureKind, Sap2000LicenseTier, Sap2000ReconciledState,
    Sap2000ReconciliationGate, Sap2000SessionAction, Sap2000SessionIdentity,
    Sap2000SessionOwnershipMode, Sap2000TransientStateGuard, Sap2000TransientStateSnapshot,
    Sap2000UnitPreset,
};
use std::collections::BTreeMap;

fn sample_session(
    pid: u32,
    model: &str,
    ownership: Sap2000SessionOwnershipMode,
) -> Sap2000SessionIdentity {
    Sap2000SessionIdentity {
        session_id: format!("sess-{pid}"),
        install_path: r"D:\SAP2000\SAP2000.exe".to_string(),
        process_id: pid,
        process_start_utc: "2026-12-04T11:00:00Z".to_string(),
        workspace_dir: r"C:\work\sap".to_string(),
        model_file: model.to_string(),
        model_sha256: Some("a".repeat(64)),
        host_build: "26.2.0.3006".to_string(),
        oapi_version: "2.006".to_string(),
        license_tier: Sap2000LicenseTier::Ultimate,
        ownership,
        quarantined: false,
        quarantine_reason: None,
    }
}

#[test]
fn sap_h1_distinguishes_two_instances_with_different_model_identities() {
    let s1 = sample_session(
        1001,
        r"C:\models\tower_a.sdb",
        Sap2000SessionOwnershipMode::AttachedReadOnly,
    );
    let s2 = sample_session(
        1002,
        r"C:\models\bridge_b.sdb",
        Sap2000SessionOwnershipMode::AttachedReadOnly,
    );
    let sessions = vec![s1, s2];

    let picked_a = disambiguate_sessions(&sessions, None, Some(r"C:\models\tower_a.sdb"))
        .expect("model identity must disambiguate");
    assert_eq!(picked_a.process_id, 1001);

    let picked_b =
        disambiguate_sessions(&sessions, Some(1002), None).expect("PID must disambiguate");
    assert_eq!(picked_b.model_file, r"C:\models\bridge_b.sdb");

    let ambiguous = disambiguate_sessions(&sessions, None, None)
        .expect_err("multiple instances without filter must fail");
    assert_eq!(
        ambiguous.kind,
        Sap2000HostFailureKind::StaleOrDuplicateInstance
    );
}

#[test]
fn sap_h1_attached_session_allows_inspect_only_and_blocks_mutations() {
    let attached = sample_session(
        2001,
        r"C:\user\live.sdb",
        Sap2000SessionOwnershipMode::AttachedReadOnly,
    );
    enforce_session_ownership_policy(&attached, Sap2000SessionAction::InspectReadOnly)
        .expect("read-only inspect allowed");
    enforce_session_ownership_policy(&attached, Sap2000SessionAction::Preview)
        .expect("read-only preview allowed");

    for forbidden in [
        Sap2000SessionAction::MutateModel,
        Sap2000SessionAction::RunSolve,
        Sap2000SessionAction::ExtractResults,
    ] {
        let err = enforce_session_ownership_policy(&attached, forbidden)
            .expect_err("attached session must reject mutation/solve/extract");
        assert_eq!(err.kind, Sap2000HostFailureKind::OwnershipViolation);
    }

    let owned = sample_session(
        2002,
        r"C:\scratch\copy.sdb",
        Sap2000SessionOwnershipMode::OwnedIsolated,
    );
    enforce_session_ownership_policy(&owned, Sap2000SessionAction::RunSolve)
        .expect("owned isolated session may solve");
}

#[test]
fn sap_h1_transient_state_guard_quarantines_unrestored_session() {
    let mut flags = BTreeMap::new();
    flags.insert("DEAD".to_string(), true);

    let before = Sap2000TransientStateSnapshot {
        present_units: Sap2000UnitPreset::KnMeterC,
        selected_output_cases: vec!["DEAD".to_string()],
        selected_output_combos: vec!["ULS".to_string()],
        case_run_flags: flags.clone(),
        model_locked: true,
        current_model_file: r"C:\scratch\copy.sdb".to_string(),
        active_selection_names: vec!["J1".to_string()],
    };

    let clean_guard = Sap2000TransientStateGuard {
        session_id: "sess-1".to_string(),
        before: before.clone(),
        after_restoration: Some(before.clone()),
    };
    let clean_report = clean_guard.verify_restoration();
    assert!(clean_report.restored_cleanly);
    assert!(!clean_report.quarantine_required);

    let mut drifted = before.clone();
    drifted.present_units = Sap2000UnitPreset::KipFtF;
    drifted.active_selection_names.clear();
    let dirty_guard = Sap2000TransientStateGuard {
        session_id: "sess-1".to_string(),
        before,
        after_restoration: Some(drifted),
    };
    let dirty_report = dirty_guard.verify_restoration();
    assert!(!dirty_report.restored_cleanly);
    assert!(dirty_report.quarantine_required);
    assert_eq!(dirty_report.mismatches.len(), 2);
}

#[test]
fn sap_h1_interrupted_solve_blocks_retry_until_reconciled() {
    let mut gate = Sap2000ReconciliationGate {
        operation_id: "op-99".to_string(),
        model_file: r"C:\scratch\frame.sdb".to_string(),
        pre_run_sha256: "b".repeat(64),
        target_cases: vec!["DEAD".to_string(), "MODAL".to_string()],
        cancellation_outcome: Sap2000CancellationOutcome::UnknownFinalState,
        reconciled: None,
    };

    let blocked = gate
        .check_retry_allowed()
        .expect_err("interrupted solve must block retry before reconciliation");
    assert_eq!(blocked.kind, Sap2000HostFailureKind::ReconciliationRequired);

    gate.reconciled = Some(Sap2000ReconciledState {
        reopened_model_file: r"C:\scratch\frame.sdb".to_string(),
        observed_sha256: "c".repeat(64),
        model_locked: true,
        all_target_cases_finished: true,
        unfinished_cases: Vec::new(),
    });
    gate.check_retry_allowed()
        .expect("reconciled solve unlocks retry");

    let com_err = classify_host_error("SAP2000_NOT_INSTALLED", "COM ProgID missing");
    assert_eq!(com_err.kind, Sap2000HostFailureKind::MissingComRegistration);
    let dlg_err = classify_host_error("DIALOG", "Modal prompt blocking thread");
    assert_eq!(dlg_err.kind, Sap2000HostFailureKind::NativeDialogBlocking);
    assert!(dlg_err.requires_reconciliation);
}
