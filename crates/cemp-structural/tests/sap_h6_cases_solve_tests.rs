use cemp_structural::{
    check_case_license_entitlement, classify_solve_outcome, resolve_case_execution_order,
    Sap2000CaseDefinitionSpec, Sap2000CaseKind, Sap2000LicenseTier, Sap2000NonlinearControlMode,
    Sap2000SolveOutcomeKind,
};
use std::collections::BTreeMap;

fn make_case(name: &str, kind: Sap2000CaseKind, prereqs: Vec<&str>) -> Sap2000CaseDefinitionSpec {
    Sap2000CaseDefinitionSpec {
        case_name: name.to_string(),
        kind,
        prerequisites: prereqs.into_iter().map(str::to_string).collect(),
        load_patterns_and_scales: BTreeMap::new(),
        direction_axis: Some("U1".to_string()),
        gravity_scale_mps2: Some(9.80665),
        damping_ratio: Some(0.05),
        modal_combination: Some("CQC".to_string()),
        directional_combination: Some("SRSS".to_string()),
        time_step_s: None,
        num_steps: None,
        convergence_tol: Some(1e-4),
        max_iterations: Some(50),
        nonlinear_control: None,
        p_delta_enabled: false,
        target_build: "26.2.0.3006".to_string(),
        oapi_version: "2.006".to_string(),
    }
}

#[test]
fn sap_h6_dependency_graph_orders_cases_and_detects_cycles_and_missing_prereqs() {
    let mut push = make_case(
        "PUSH_X",
        Sap2000CaseKind::StaticNonlinearPushover,
        vec!["DEAD_NL"],
    );
    push.nonlinear_control = Some(Sap2000NonlinearControlMode::DisplacementControlled {
        monitor_joint: "ROOF".to_string(),
        monitor_dof: "U1".to_string(),
        target_disp_m: 0.15,
    });
    let dead = make_case("DEAD_NL", Sap2000CaseKind::StaticLinear, vec![]);
    let rs = make_case("RS_X", Sap2000CaseKind::ResponseSpectrum, vec!["MODAL"]);
    let modal = make_case("MODAL", Sap2000CaseKind::ModalRitz, vec!["DEAD_NL"]);

    let order = resolve_case_execution_order(&[push, rs, modal, dead]).expect("DAG resolves");
    assert_eq!(order[0], "DEAD_NL");
    let modal_pos = order.iter().position(|n| n == "MODAL").unwrap();
    let rs_pos = order.iter().position(|n| n == "RS_X").unwrap();
    assert!(modal_pos < rs_pos);

    // Cycle check
    let c1 = make_case("A", Sap2000CaseKind::StaticLinear, vec!["B"]);
    let c2 = make_case("B", Sap2000CaseKind::StaticLinear, vec!["A"]);
    assert!(resolve_case_execution_order(&[c1, c2]).is_err());

    // Missing prerequisite
    let orphan = make_case(
        "RS_ORPHAN",
        Sap2000CaseKind::ResponseSpectrum,
        vec!["NO_MODAL"],
    );
    assert!(resolve_case_execution_order(&[orphan]).is_err());
}

#[test]
fn sap_h6_license_tier_gating_and_solve_outcome_classification() {
    let push = make_case("PUSH", Sap2000CaseKind::StaticNonlinearPushover, vec![]);
    assert!(
        check_case_license_entitlement(Sap2000LicenseTier::Basic, std::slice::from_ref(&push))
            .is_err()
    );
    assert!(check_case_license_entitlement(Sap2000LicenseTier::Advanced, &[push]).is_ok());

    let instab = classify_solve_outcome(
        "BUCKLE1",
        4,
        10,
        10,
        2,
        &["LOST_STIFFNESS_AT_JOINT_4".to_string()],
        &[],
        &[],
    );
    assert_eq!(
        instab.outcome,
        Sap2000SolveOutcomeKind::NumericalInstability
    );
    assert!(!instab.eligible_for_design);

    let unconv = classify_solve_outcome("PUSH_X", 4, 100, 63, 0, &[], &[], &[]);
    assert_eq!(
        unconv.outcome,
        Sap2000SolveOutcomeKind::UnconvergedIncrements
    );
    assert!(!unconv.eligible_for_design);

    let missing = classify_solve_outcome(
        "TH_1",
        1,
        100,
        0,
        0,
        &[],
        &[],
        &["Time history function ACCEL_X not found".to_string()],
    );
    assert_eq!(missing.outcome, Sap2000SolveOutcomeKind::FailedMissingInput);

    let warn_ok = classify_solve_outcome(
        "DEAD",
        4,
        1,
        1,
        0,
        &[],
        &["Small diagonal stiffness scaled".to_string()],
        &[],
    );
    assert_eq!(
        warn_ok.outcome,
        Sap2000SolveOutcomeKind::CompletedWithWarnings
    );
    assert!(warn_ok.eligible_for_design);
}
