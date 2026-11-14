//! Comprehensive offline unit and integration tests for M7.3 ExactDecimal arithmetic,
//! resource costing, double-counting prevention, and deterministic FX conversion.

use cemp_schedule::{
    compose_activity_costs, evaluate_resource_assignments, traceable_unit_conversion_factor,
    Activity, ActivityCostBasis, ActivityId, ActivityStatus, ActivityType,
    ActualRateAssumptionPolicy, BudgetError, Calendar, CalendarDate, CalendarId, CalendarType,
    CostAccountId, CostAmount, CostComponentSource, CostCompositionPolicy, CostError, CurrencyCode,
    ExactDecimal, ExchangeRateRecord, FxConfig, FxConverter, FxError, Money, PercentComplete,
    PercentCompleteType, Project, ProjectId, Resource, ResourceAssignment, ResourceAssignmentId,
    ResourceId, ResourceType, ResourceUnit, RoundingMode, ScheduleDateTime, ScheduleDuration,
    ScheduleMode, ScheduleModel, TimeOfDay, TimeZoneId, TimestampUtc, WbsElement, WbsId,
    WorkingInterval, WorkingWeek,
};
use std::collections::BTreeMap;

fn dec(s: &str) -> ExactDecimal {
    ExactDecimal::parse(s).unwrap()
}

fn usd_code() -> CurrencyCode {
    CurrencyCode::new("USD").unwrap()
}

fn eur_code() -> CurrencyCode {
    CurrencyCode::new("EUR").unwrap()
}

fn usd(s: &str) -> Money {
    Money::new(dec(s), usd_code())
}

fn eur(s: &str) -> Money {
    Money::new(dec(s), eur_code())
}

fn make_res(
    id: &str,
    code: &str,
    name: &str,
    kind: ResourceType,
    unit: ResourceUnit,
    unit_cost: CostAmount,
) -> Resource {
    Resource {
        resource_id: ResourceId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-COST").unwrap(),
        resource_code: code.to_string(),
        name: name.to_string(),
        description: None,
        resource_type: kind,
        unit_of_measure: unit,
        default_calendar_id: None,
        default_currency: Some(usd_code()),
        unit_cost,
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_base_model() -> ScheduleModel {
    let proj_id = ProjectId::new("PRJ-COST").unwrap();
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let wbs_id = WbsId::new("WBS-ROOT").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "PRJ-COST".to_string(),
        name: "Cost Domain Test Project".to_string(),
        description: None,
        project_start: Some(
            ScheduleDateTime::local(2026, 3, 2, 8, 0, 0, Some(TimeZoneId::utc())).unwrap(),
        ),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: usd_code(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id,
        project_id: proj_id.clone(),
        name: "5-Day 8h UTC".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(16, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs = WbsElement {
        wbs_id,
        project_id: proj_id,
        wbs_code: "1".to_string(),
        name: "Root".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    };

    let mut model = ScheduleModel::new(project);
    model.calendars.push(cal);
    model.wbs.push(wbs);
    model
}

fn make_activity(
    id: &str,
    budgeted: CostAmount,
    actual: CostAmount,
    remaining: CostAmount,
) -> Activity {
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-COST").unwrap(),
        activity_code: id.to_string(),
        name: format!("Activity {id}"),
        description: None,
        wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_hours(16).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
        actual_duration: Some(ScheduleDuration::ZERO),
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: Some(PercentComplete::ZERO),
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        cost_account_id: Some(CostAccountId::new("CA-CIVIL").unwrap()),
        budgeted_cost: budgeted,
        actual_cost: actual,
        remaining_cost: remaining,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }
}

#[test]
fn exact_decimal_arithmetic_rounding_division_and_residual_allocation() {
    // 1. Normalization & basic signed ops
    assert_eq!(dec("12.3400"), dec("12.34"));
    assert_eq!(dec("-10.25").abs().unwrap(), dec("10.25"));
    assert_eq!(dec("10.25").checked_neg().unwrap(), dec("-10.25"));
    assert_eq!(
        ExactDecimal::ZERO.checked_neg().unwrap(),
        ExactDecimal::ZERO
    );

    // 2. HalfUp vs HalfEven vs TruncateTowardZero vs Floor on positive & negative halves
    assert_eq!(
        dec("2.5").round_to_scale(0, RoundingMode::HalfUp).unwrap(),
        dec("3")
    );
    assert_eq!(
        dec("-2.5").round_to_scale(0, RoundingMode::HalfUp).unwrap(),
        dec("-3")
    );
    assert_eq!(
        dec("2.5")
            .round_to_scale(0, RoundingMode::HalfEven)
            .unwrap(),
        dec("2")
    );
    assert_eq!(
        dec("3.5")
            .round_to_scale(0, RoundingMode::HalfEven)
            .unwrap(),
        dec("4")
    );
    assert_eq!(
        dec("-2.5")
            .round_to_scale(0, RoundingMode::HalfEven)
            .unwrap(),
        dec("-2")
    );
    assert_eq!(
        dec("-2.5")
            .round_to_scale(0, RoundingMode::TruncateTowardZero)
            .unwrap(),
        dec("-2")
    );
    assert_eq!(
        dec("-2.5").round_to_scale(0, RoundingMode::Floor).unwrap(),
        dec("-3")
    );
    assert_eq!(
        dec("2.5").round_to_scale(0, RoundingMode::Floor).unwrap(),
        dec("2")
    );

    // 3. Division & division-by-zero + scale overflow guards
    assert_eq!(
        dec("100")
            .checked_div_rounded(dec("3"), 2, RoundingMode::HalfUp)
            .unwrap(),
        dec("33.33")
    );
    assert_eq!(
        dec("100")
            .checked_div_rounded(dec("6"), 2, RoundingMode::HalfUp)
            .unwrap(),
        dec("16.67")
    );
    assert_eq!(
        dec("-100")
            .checked_div_rounded(dec("6"), 2, RoundingMode::HalfUp)
            .unwrap(),
        dec("-16.67")
    );
    assert_eq!(
        dec("100").checked_div_rounded(ExactDecimal::ZERO, 2, RoundingMode::HalfUp),
        Err(CostError::DivisionByZero)
    );
    assert_eq!(
        dec("1").round_to_scale(13, RoundingMode::HalfUp),
        Err(CostError::ScaleOverflow(13))
    );

    // Overflow guard
    let huge = ExactDecimal::from_scaled(i128::MAX / 2, 0).unwrap();
    assert_eq!(
        huge.checked_mul(dec("10")),
        Err(CostError::ArithmeticOverflow)
    );

    // 4. Proportional allocation with exact sum conservation (positive & negative, residual on last positive bucket)
    let (allocs, residual) =
        ExactDecimal::allocate_proportionally(dec("100"), &[1, 1, 1], 2, RoundingMode::HalfUp)
            .unwrap();
    assert_eq!(allocs, vec![dec("33.33"), dec("33.33"), dec("33.34")]);
    assert_eq!(residual, dec("0.01"));
    let total: ExactDecimal = allocs
        .iter()
        .fold(ExactDecimal::ZERO, |acc, &x| acc.checked_add(x).unwrap());
    assert_eq!(total, dec("100"));

    // Negative allocation (e.g., downward adjustment or variance)
    let (neg_allocs, neg_res) =
        ExactDecimal::allocate_proportionally(dec("-100"), &[1, 1, 1], 2, RoundingMode::HalfUp)
            .unwrap();
    assert_eq!(
        neg_allocs,
        vec![dec("-33.33"), dec("-33.33"), dec("-33.34")]
    );
    assert_eq!(neg_res, dec("-0.01"));
    let neg_sum = neg_allocs
        .iter()
        .fold(ExactDecimal::ZERO, |acc, &x| acc.checked_add(x).unwrap());
    assert_eq!(neg_sum, dec("-100"));

    // Zero weight handling & validation errors
    let (sparse, _) =
        ExactDecimal::allocate_proportionally(dec("50"), &[0, 3, 0, 1], 2, RoundingMode::HalfUp)
            .unwrap();
    assert_eq!(sparse, vec![dec("0"), dec("37.50"), dec("0"), dec("12.50")]);

    assert!(matches!(
        ExactDecimal::allocate_proportionally(dec("10"), &[0, 0], 2, RoundingMode::HalfUp),
        Err(CostError::InvalidAllocation(_))
    ));
    assert!(matches!(
        ExactDecimal::allocate_proportionally(dec("10"), &[2, -1], 2, RoundingMode::HalfUp),
        Err(CostError::InvalidAllocation(_))
    ));
}

#[test]
fn resource_assignment_costing_units_policies_and_unknown_vs_zero() {
    let proj_id = ProjectId::new("PRJ-COST").unwrap();
    let act_id = ActivityId::new("ACT-1").unwrap();

    let res_labor = make_res(
        "RES-LAB",
        "LAB",
        "Structural Crew",
        ResourceType::Labor,
        ResourceUnit::Hours,
        CostAmount::Known(usd("50")),
    );
    let res_eq = make_res(
        "RES-EQ",
        "EQ",
        "Tower Crane",
        ResourceType::Equipment,
        ResourceUnit::EquipmentHours,
        CostAmount::Known(usd("200")),
    );
    let res_mat = make_res(
        "RES-STL",
        "STL",
        "Rebar Steel",
        ResourceType::Material,
        ResourceUnit::Tonnes,
        CostAmount::Known(usd("900")),
    );
    let res_other_zero = make_res(
        "RES-OTH",
        "OTH",
        "Owner Supplied Free Item",
        ResourceType::Other,
        ResourceUnit::LumpSum,
        CostAmount::Known(usd("0")),
    );

    // Traceable SI conversion factor check
    assert_eq!(
        traceable_unit_conversion_factor(&ResourceUnit::Kilograms, &ResourceUnit::Tonnes),
        Some(dec("0.001"))
    );
    assert_eq!(
        traceable_unit_conversion_factor(&ResourceUnit::Tonnes, &ResourceUnit::Kilograms),
        Some(dec("1000"))
    );
    assert_eq!(
        traceable_unit_conversion_factor(&ResourceUnit::Hours, &ResourceUnit::Days),
        None
    );

    let assignments = vec![
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-1").unwrap(),
            project_id: proj_id.clone(),
            activity_id: act_id.clone(),
            resource_id: res_labor.resource_id.clone(),
            cost_account_id: Some(CostAccountId::new("CA-LAB").unwrap()),
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("10")),
            actual_quantity: Some(dec("4")),
            remaining_quantity: Some(dec("6")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Unknown { reason: None },
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-2").unwrap(),
            project_id: proj_id.clone(),
            activity_id: act_id.clone(),
            resource_id: res_eq.resource_id.clone(),
            cost_account_id: Some(CostAccountId::new("CA-EQ").unwrap()),
            unit_of_measure: ResourceUnit::EquipmentHours,
            planned_quantity: Some(dec("5")),
            actual_quantity: Some(dec("2")),
            remaining_quantity: Some(dec("3")),
            planned_cost: CostAmount::Known(usd("1200")),
            actual_cost: CostAmount::Known(usd("450")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-3").unwrap(),
            project_id: proj_id.clone(),
            activity_id: act_id.clone(),
            resource_id: res_mat.resource_id.clone(),
            cost_account_id: Some(CostAccountId::new("CA-MAT").unwrap()),
            unit_of_measure: ResourceUnit::Kilograms,
            planned_quantity: Some(dec("2500")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("2500")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-4").unwrap(),
            project_id: proj_id.clone(),
            activity_id: act_id.clone(),
            resource_id: res_other_zero.resource_id.clone(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::LumpSum,
            planned_quantity: Some(dec("1")),
            actual_quantity: None,
            remaining_quantity: Some(dec("1")),
            planned_cost: CostAmount::Known(usd("0")),
            actual_cost: CostAmount::Unknown {
                reason: Some("Not tracked yet".to_string()),
            },
            remaining_cost: CostAmount::Known(usd("0")),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let resources = vec![res_labor.clone(), res_eq, res_mat, res_other_zero];

    let (evals_audit, diags_audit) = evaluate_resource_assignments(
        &resources,
        &assignments,
        ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
    )
    .unwrap();

    assert_eq!(evals_audit[0].planned, CostAmount::Known(usd("500")));
    assert_eq!(
        evals_audit[0].planned_source,
        CostComponentSource::QuantityTimesUnitCost
    );
    assert_eq!(evals_audit[0].actual, CostAmount::Known(usd("200")));
    assert_eq!(
        evals_audit[0].actual_source,
        CostComponentSource::QuantityTimesUnitCostWithStaticRateAudit
    );
    assert_eq!(evals_audit[0].remaining, CostAmount::Known(usd("300")));
    assert!(diags_audit
        .iter()
        .any(|d| d.code == "ACTUAL_DERIVED_FROM_STATIC_UNIT_COST"));

    assert_eq!(evals_audit[1].planned, CostAmount::Known(usd("1200")));
    assert_eq!(
        evals_audit[1].planned_source,
        CostComponentSource::ExplicitAssignmentCost
    );
    assert_eq!(evals_audit[1].actual, CostAmount::Known(usd("450")));
    assert_eq!(evals_audit[1].remaining, CostAmount::Known(usd("600")));

    assert_eq!(evals_audit[2].planned, CostAmount::Known(usd("2250")));

    assert_eq!(evals_audit[3].planned, CostAmount::Known(usd("0")));
    assert!(matches!(evals_audit[3].actual, CostAmount::Unknown { .. }));

    let (evals_strict, _) = evaluate_resource_assignments(
        &resources,
        &assignments,
        ActualRateAssumptionPolicy::RequireExplicitActualCost,
    )
    .unwrap();
    assert!(matches!(evals_strict[0].actual, CostAmount::Unknown { .. }));
    assert_eq!(evals_strict[0].actual_source, CostComponentSource::Unknown);

    let bad_unit_assignment = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("ASN-BAD").unwrap(),
        project_id: proj_id,
        activity_id: act_id,
        resource_id: res_labor.resource_id.clone(),
        cost_account_id: None,
        unit_of_measure: ResourceUnit::Days,
        planned_quantity: Some(dec("2")),
        actual_quantity: Some(dec("0")),
        remaining_quantity: Some(dec("2")),
        planned_cost: CostAmount::Unknown { reason: None },
        actual_cost: CostAmount::Known(usd("0")),
        remaining_cost: CostAmount::Unknown { reason: None },
        adapter_extensions: BTreeMap::new(),
    }];
    let (bad_evals, bad_diags) = evaluate_resource_assignments(
        &[res_labor],
        &bad_unit_assignment,
        ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
    )
    .unwrap();
    assert!(matches!(bad_evals[0].planned, CostAmount::Unknown { .. }));
    assert!(bad_diags
        .iter()
        .any(|d| d.code == "INCOMPATIBLE_RESOURCE_UNIT"));
}

#[test]
fn budget_composition_prevents_double_counting_and_detects_ambiguity() {
    let mut model = make_base_model();
    let proj_id = model.project.project_id.clone();

    let res = make_res(
        "RES-1",
        "R1",
        "Concrete Crew",
        ResourceType::Labor,
        ResourceUnit::Hours,
        CostAmount::Known(usd("100")),
    );
    model.resources.push(res.clone());

    model.activities = vec![
        make_activity(
            "ACT-CTRL-ONLY",
            CostAmount::Known(usd("1000")),
            CostAmount::Known(usd("0")),
            CostAmount::Known(usd("1000")),
        ),
        make_activity(
            "ACT-AGREE",
            CostAmount::Known(usd("500")),
            CostAmount::Known(usd("0")),
            CostAmount::Known(usd("500")),
        ),
        make_activity(
            "ACT-DIFF",
            CostAmount::Known(usd("1200")),
            CostAmount::Known(usd("0")),
            CostAmount::Known(usd("1200")),
        ),
        make_activity(
            "ACT-AMBIG",
            CostAmount::Known(usd("400")),
            CostAmount::Known(usd("0")),
            CostAmount::Known(usd("400")),
        ),
    ];

    model.resource_assignments = vec![
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-AGREE").unwrap(),
            project_id: proj_id.clone(),
            activity_id: ActivityId::new("ACT-AGREE").unwrap(),
            resource_id: res.resource_id.clone(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("5")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("5")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-DIFF").unwrap(),
            project_id: proj_id.clone(),
            activity_id: ActivityId::new("ACT-DIFF").unwrap(),
            resource_id: res.resource_id.clone(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("8")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("8")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-AMB-K").unwrap(),
            project_id: proj_id.clone(),
            activity_id: ActivityId::new("ACT-AMBIG").unwrap(),
            resource_id: res.resource_id.clone(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("2")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("2")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-AMB-U").unwrap(),
            project_id: proj_id,
            activity_id: ActivityId::new("ACT-AMBIG").unwrap(),
            resource_id: ResourceId::new("RES-NORATE").unwrap(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("3")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("3")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.resources.push(make_res(
        "RES-NORATE",
        "NR",
        "No Rate",
        ResourceType::Material,
        ResourceUnit::Hours,
        CostAmount::Unknown { reason: None },
    ));

    let (evals, _) = evaluate_resource_assignments(
        &model.resources,
        &model.resource_assignments,
        ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
    )
    .unwrap();

    // 1. ResourceDetailTakesPrecedence (default)
    let res_first = compose_activity_costs(
        &model,
        &evals,
        CostCompositionPolicy::ResourceDetailTakesPrecedence,
        None,
    )
    .unwrap();

    let c_ctrl = &res_first.activities[&ActivityId::new("ACT-CTRL-ONLY").unwrap()];
    assert_eq!(
        c_ctrl.planned_basis,
        ActivityCostBasis::ActivityControlBudget
    );
    assert_eq!(
        c_ctrl.planned.known_totals_by_currency[&usd_code()],
        dec("1000")
    );

    let c_agree = &res_first.activities[&ActivityId::new("ACT-AGREE").unwrap()];
    assert_eq!(
        c_agree.planned_basis,
        ActivityCostBasis::AgreedBudgetAndResources
    );
    assert_eq!(
        c_agree.planned.known_totals_by_currency[&usd_code()],
        dec("500")
    );

    let c_diff = &res_first.activities[&ActivityId::new("ACT-DIFF").unwrap()];
    assert_eq!(
        c_diff.planned_basis,
        ActivityCostBasis::ResourceDetailWithControlVariance
    );
    assert_eq!(
        c_diff.planned.known_totals_by_currency[&usd_code()],
        dec("800")
    );
    assert!(res_first.variances.iter().any(|v| {
        v.activity_id == ActivityId::new("ACT-DIFF").unwrap()
            && v.phase == "planned"
            && v.variance == dec("400")
    }));

    let c_amb = &res_first.activities[&ActivityId::new("ACT-AMBIG").unwrap()];
    assert_eq!(
        c_amb.planned_basis,
        ActivityCostBasis::AmbiguousPartialResourcesVsControl
    );
    assert!(!c_amb.planned.is_complete);
    assert_eq!(c_amb.planned.unknown_item_count, 1);
    assert!(res_first
        .diagnostics
        .iter()
        .any(|d| d.code == "AMBIGUOUS_COST_COMPOSITION"));

    // 2. ActivityControlTakesPrecedence chooses 1200 on ACT-DIFF instead of 800
    let ctrl_first = compose_activity_costs(
        &model,
        &evals,
        CostCompositionPolicy::ActivityControlTakesPrecedence,
        None,
    )
    .unwrap();
    let c_diff_ctrl = &ctrl_first.activities[&ActivityId::new("ACT-DIFF").unwrap()];
    assert_eq!(
        c_diff_ctrl.planned_basis,
        ActivityCostBasis::ActivityControlWithResourceVariance
    );
    assert_eq!(
        c_diff_ctrl.planned.known_totals_by_currency[&usd_code()],
        dec("1200")
    );

    // 3. StrictReconciliation fails loudly on ACT-DIFF mismatch
    let strict_err = compose_activity_costs(
        &model,
        &evals,
        CostCompositionPolicy::StrictReconciliation,
        None,
    );
    assert!(matches!(
        strict_err,
        Err(BudgetError::ControlDetailMismatch { .. })
    ));
}

#[test]
fn fx_conversion_direct_inverse_effective_date_priority_and_ambiguity() {
    let eur_c = eur_code();
    let usd_c = usd_code();
    let gbp = CurrencyCode::new("GBP").unwrap();
    let d1 = CalendarDate::from_ymd(2026, 1, 10).unwrap();
    let d2 = CalendarDate::from_ymd(2026, 2, 15).unwrap();
    let d_future = CalendarDate::from_ymd(2026, 12, 1).unwrap();

    let records = vec![
        ExchangeRateRecord {
            source_currency: eur_c.clone(),
            target_currency: usd_c.clone(),
            rate: dec("1.10"),
            effective_date: d1,
            rate_source: "ECB".to_string(),
            reference_id: Some("ECB-01".to_string()),
            recorded_at: Some(TimestampUtc::from_ymd_hms(2026, 1, 10, 9, 0, 0).unwrap()),
        },
        ExchangeRateRecord {
            source_currency: eur_c.clone(),
            target_currency: usd_c.clone(),
            rate: dec("1.1234"),
            effective_date: d2,
            rate_source: "TCMB".to_string(),
            reference_id: None,
            recorded_at: Some(TimestampUtc::from_ymd_hms(2026, 2, 15, 9, 0, 0).unwrap()),
        },
        ExchangeRateRecord {
            source_currency: eur_c.clone(),
            target_currency: usd_c.clone(),
            rate: dec("1.15"),
            effective_date: d2,
            rate_source: "ECB".to_string(),
            reference_id: Some("ECB-02".to_string()),
            recorded_at: Some(TimestampUtc::from_ymd_hms(2026, 2, 15, 9, 0, 0).unwrap()),
        },
        ExchangeRateRecord {
            source_currency: eur_c.clone(),
            target_currency: usd_c.clone(),
            rate: dec("1.99"),
            effective_date: d_future,
            rate_source: "ECB".to_string(),
            reference_id: None,
            recorded_at: Some(TimestampUtc::from_ymd_hms(2026, 12, 1, 9, 0, 0).unwrap()),
        },
    ];

    let cfg = FxConfig {
        target_scale: 2,
        rounding: RoundingMode::HalfUp,
        allow_inverse: false,
        as_of_date: Some(CalendarDate::from_ymd(2026, 3, 1).unwrap()),
        source_priority: vec!["ECB".to_string(), "TCMB".to_string()],
    };
    let conv = FxConverter::new(&records, cfg).unwrap();

    // Same currency preserves exact scale without conversion
    let same = conv.convert(&usd("10.50"), &usd_c).unwrap();
    assert_eq!(same.target_money, usd("10.50"));
    assert_eq!(same.rate_source, "IDENTITY_SAME_CURRENCY");

    // Direct conversion chooses ECB 2026-02-15 @ 1.15 -> 100.05 * 1.15 = 115.0575 -> 115.06 (+0.0025 delta)
    let direct = conv.convert(&eur("100.05"), &usd_c).unwrap();
    assert_eq!(direct.record_rate, dec("1.15"));
    assert_eq!(direct.target_money, usd("115.06"));
    assert_eq!(direct.rounding_delta, dec("0.0025"));
    assert_eq!(direct.rate_source, "ECB");
    assert!(!direct.is_inverse);

    // Missing inverse when allow_inverse = false
    let inv_disabled = conv.convert(&usd("115"), &eur_c);
    assert!(matches!(
        inv_disabled,
        Err(FxError::MissingExchangeRate { .. })
    ));

    // Missing pair altogether
    assert!(matches!(
        conv.convert(&Money::new(dec("50"), gbp), &usd_c),
        Err(FxError::MissingExchangeRate { .. })
    ));

    // Opt-in inverse conversion enabled
    let inv_cfg = FxConfig {
        target_scale: 2,
        rounding: RoundingMode::HalfUp,
        allow_inverse: true,
        as_of_date: Some(CalendarDate::from_ymd(2026, 3, 1).unwrap()),
        source_priority: vec!["ECB".to_string()],
    };
    let inv_conv = FxConverter::new(&records, inv_cfg).unwrap();
    let inv_rec = inv_conv.convert(&usd("115"), &eur_c).unwrap();
    assert!(inv_rec.is_inverse);
    assert_eq!(inv_rec.target_money, eur("100.00"));

    // Equal date + equal/unspecified priority with conflicting rates triggers AmbiguousExchangeRate
    let ambig_cfg = FxConfig {
        as_of_date: Some(CalendarDate::from_ymd(2026, 3, 1).unwrap()),
        ..FxConfig::default()
    };
    let ambig_conv = FxConverter::new(&records, ambig_cfg).unwrap();
    let ambig = ambig_conv.convert(&eur("10"), &usd_c);
    assert!(matches!(ambig, Err(FxError::AmbiguousExchangeRate { .. })));

    // Invalid zero exchange rate record fails validation
    let bad_records = vec![ExchangeRateRecord {
        source_currency: eur_c,
        target_currency: usd_c,
        rate: ExactDecimal::ZERO,
        effective_date: d1,
        rate_source: "BAD".to_string(),
        reference_id: None,
        recorded_at: None,
    }];
    assert!(matches!(
        FxConverter::new(&bad_records, FxConfig::default()),
        Err(FxError::InvalidExchangeRateRecord { .. })
    ));
}
