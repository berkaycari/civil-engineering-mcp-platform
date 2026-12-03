//! P6-H10 Complete Resource, Schedule, Financial Period, and Earned Value Control Tests.

use cemp_schedule::{
    compute_earned_value, compute_resource_usage_by_period,
    evaluate_effective_dated_assignment_cost, level_resources_local, reconcile_spread_sources,
    resolve_effective_rate_band, spread_activity_expense, ActivityExpense, ActivityId,
    ActivityStatus, AssignmentPeriodWindow, AssignmentSpreadEvaluationInput, CalendarDate,
    CalendarId, CostAccountId, CostAmount, CostOrigin, CurrencyCode, EacFormula,
    EarnedValueActivityInput, EarnedValueMethod, EarnedValuePolicy, EvMetricValue, ExactDecimal,
    ExpenseAccrualRule, FinancialPeriod, FinancialPeriodAuditAction, FinancialPeriodError,
    FinancialPeriodLedger, FinancialPeriodPostingBatch, FinancialPeriodPostingEntry,
    FinancialPeriodStatus, LevelingActivityInput, LevelingResourceCapacity, ManualFutureBucket,
    Money, PeriodCapacitySlot, PeriodUsageDemandEntry, ProjectId, RateType, ResourceAssignmentId,
    ResourceControlsError, ResourceCurve, ResourceHierarchyNode, ResourceId, ResourceRateBand,
    ResourceUnit, RoleDefinition, RoleSubstitutionRule, SpreadSourceOrigin,
    LOCAL_LEVELING_METHOD_LABEL,
};
use std::collections::BTreeMap;

fn usd(raw: &str) -> CostAmount {
    CostAmount::known(Money::new(
        ExactDecimal::parse(raw).unwrap(),
        CurrencyCode::new("USD").unwrap(),
    ))
}

#[test]
fn p6_h10_rate_bands_roles_curves_overloads_leveling_expenses_financial_periods_and_ev() {
    let prj_id = ProjectId::new("PRJ-H10").unwrap();
    let res_crew = ResourceId::new("RES-CREW").unwrap();
    let res_parent = ResourceId::new("RES-CORP").unwrap();
    let cal_id = CalendarId::new("CAL-5X8").unwrap();
    let usd_curr = CurrencyCode::new("USD").unwrap();

    // 1. Resource hierarchy + shared role + substitution rule
    let node = ResourceHierarchyNode {
        resource_id: res_crew.clone(),
        parent_resource_id: Some(res_parent),
        calendar_id: Some(cal_id.clone()),
        max_units_per_hour: ExactDecimal::from_i64(8),
    };
    let role = RoleDefinition {
        role_id: "ROLE-STRUCT-ENG".to_string(),
        name: "Structural Engineer".to_string(),
        primary_resource_id: Some(res_crew.clone()),
        unit_of_measure: ResourceUnit::Hours,
    };
    let _sub = RoleSubstitutionRule {
        from_role_id: role.role_id.clone(),
        to_role_id: "ROLE-SR-ENG".to_string(),
        equivalency_factor: ExactDecimal::ONE,
        priority_rank: 1,
    };

    // 2. Two effective-dated rate bands (including shuffled order invariance + overtime + override check)
    let band1 = ResourceRateBand {
        band_id: "BAND-2025-Q1".to_string(),
        resource_id: Some(node.resource_id.clone()),
        role_id: Some(role.role_id.clone()),
        rate_type: RateType::PricePerUnit,
        effective_from: CalendarDate::from_ymd(2025, 1, 1).unwrap(),
        unit_rate: ExactDecimal::from_i64(100),
        currency: usd_curr.clone(),
        max_units_per_period: Some(ExactDecimal::from_i64(80)),
        overtime_multiplier: Some(ExactDecimal::parse("1.5").unwrap()),
        rate_source: "Union CBA 2025 Q1".to_string(),
    };
    let band2 = ResourceRateBand {
        band_id: "BAND-2025-Q2".to_string(),
        resource_id: Some(node.resource_id.clone()),
        role_id: Some(role.role_id.clone()),
        rate_type: RateType::PricePerUnit,
        effective_from: CalendarDate::from_ymd(2025, 4, 1).unwrap(),
        unit_rate: ExactDecimal::from_i64(125),
        currency: usd_curr.clone(),
        max_units_per_period: Some(ExactDecimal::from_i64(80)),
        overtime_multiplier: Some(ExactDecimal::parse("1.5").unwrap()),
        rate_source: "Escalation Index 2025 Q2".to_string(),
    };

    let shuffled_bands = vec![band2.clone(), band1.clone()];
    let resolved_mar = resolve_effective_rate_band(
        &[band1.clone(), band2.clone()],
        Some(&res_crew),
        None,
        RateType::PricePerUnit,
        CalendarDate::from_ymd(2025, 3, 15).unwrap(),
    )
    .unwrap();
    let resolved_mar_shuffled = resolve_effective_rate_band(
        &shuffled_bands,
        Some(&res_crew),
        None,
        RateType::PricePerUnit,
        CalendarDate::from_ymd(2025, 3, 15).unwrap(),
    )
    .unwrap();
    assert_eq!(resolved_mar, resolved_mar_shuffled);
    assert_eq!(resolved_mar.unit_rate, ExactDecimal::from_i64(100));

    // Curve (4000 bps in P1, 6000 bps in P2 = 10000 bps total) across two effective rate dates + overtime
    let curve = ResourceCurve {
        curve_id: "CURVE-BACK-LOAD".to_string(),
        name: "Back-loaded 40/60".to_string(),
        interval_bps: vec![4_000, 6_000],
    };
    let assign_id = ResourceAssignmentId::new("ASN-1").unwrap();
    let act1 = ActivityId::new("ACT-1").unwrap();
    let eval_input = AssignmentSpreadEvaluationInput {
        assignment_id: assign_id.clone(),
        project_id: prj_id.clone(),
        activity_id: act1.clone(),
        resource_id: Some(res_crew.clone()),
        role_id: Some(role.role_id),
        rate_type: RateType::PricePerUnit,
        rate_override: None,
        period_windows: vec![
            AssignmentPeriodWindow {
                period_id: "2025-03".to_string(),
                effective_date: CalendarDate::from_ymd(2025, 3, 15).unwrap(),
                planned_units: ExactDecimal::from_i64(50),
                overtime_units: ExactDecimal::from_i64(0),
            },
            AssignmentPeriodWindow {
                period_id: "2025-04".to_string(),
                effective_date: CalendarDate::from_ymd(2025, 4, 15).unwrap(),
                planned_units: ExactDecimal::from_i64(50),
                overtime_units: ExactDecimal::from_i64(4),
            },
        ],
        curve: Some(curve),
        imported_posted_actual_cost: Some(Money::new(
            ExactDecimal::from_i64(11_000),
            usd_curr.clone(),
        )),
        costing_policy_note: "Use effective rate bands with 1.5x overtime factor".to_string(),
    };
    let eval = evaluate_effective_dated_assignment_cost(&eval_input, &shuffled_bands).unwrap();
    // P1: 40 units * 100 = 4000; P2: 60 units * 125 + 4 * 125 * 1.5 = 7500 + 750 = 8250; total = 12250
    assert_eq!(eval.calculated_total_cost, ExactDecimal::from_i64(12_250));
    assert_eq!(
        eval.variance_calculated_minus_posted,
        Some(ExactDecimal::from_i64(1_250))
    );
    assert_eq!(
        eval.lines[0].cost_origin,
        CostOrigin::CalculatedFromEffectiveRate
    );

    // 3. Cross-project overload + local heuristic leveling preserving Completed work cleanly
    let prj_b = ProjectId::new("PRJ-OTHER").unwrap();
    let act2 = ActivityId::new("ACT-2").unwrap();
    let act_done = ActivityId::new("ACT-DONE").unwrap();
    let milestone = ActivityId::new("MIL-FIN").unwrap();

    let usage = compute_resource_usage_by_period(
        &[
            PeriodUsageDemandEntry {
                project_id: prj_id.clone(),
                activity_id: act1.clone(),
                resource_id: res_crew.clone(),
                period_id: "2025-04".to_string(),
                demanded_units: ExactDecimal::from_i64(60),
            },
            PeriodUsageDemandEntry {
                project_id: prj_b,
                activity_id: act2.clone(),
                resource_id: res_crew.clone(),
                period_id: "2025-04".to_string(),
                demanded_units: ExactDecimal::from_i64(40),
            },
        ],
        &[PeriodCapacitySlot {
            resource_id: res_crew.clone(),
            period_id: "2025-04".to_string(),
            calendar_id: cal_id,
            eligible_capacity_units: ExactDecimal::from_i64(80),
        }],
    )
    .unwrap();
    assert_eq!(usage.len(), 1);
    assert!(usage[0].is_overloaded);
    assert_eq!(usage[0].overload_units, ExactDecimal::from_i64(20));

    let mut d8 = BTreeMap::new();
    d8.insert(res_crew.clone(), ExactDecimal::from_i64(8));
    let mut level_inputs = vec![
        LevelingActivityInput {
            activity_id: act_done.clone(),
            status: ActivityStatus::Completed,
            is_milestone: false,
            early_start_day: 0,
            duration_days: 2,
            priority: 50,
            predecessors: Vec::new(),
            resource_demands: d8.clone(),
            max_permitted_delay_days: None,
        },
        LevelingActivityInput {
            activity_id: act1.clone(),
            status: ActivityStatus::NotStarted,
            is_milestone: false,
            early_start_day: 0,
            duration_days: 3,
            priority: 10,
            predecessors: Vec::new(),
            resource_demands: d8.clone(),
            max_permitted_delay_days: Some(0),
        },
        LevelingActivityInput {
            activity_id: act2.clone(),
            status: ActivityStatus::NotStarted,
            is_milestone: false,
            early_start_day: 0,
            duration_days: 2,
            priority: 20,
            predecessors: Vec::new(),
            resource_demands: d8,
            max_permitted_delay_days: Some(2),
        },
        LevelingActivityInput {
            activity_id: milestone.clone(),
            status: ActivityStatus::NotStarted,
            is_milestone: true,
            early_start_day: 3,
            duration_days: 0,
            priority: 100,
            predecessors: vec![act1.clone(), act2.clone()],
            resource_demands: BTreeMap::new(),
            max_permitted_delay_days: Some(1),
        },
    ];
    let caps = vec![LevelingResourceCapacity {
        resource_id: res_crew.clone(),
        daily_capacity: ExactDecimal::from_i64(8),
    }];
    let lvl1 = level_resources_local(&level_inputs, &caps).unwrap();
    level_inputs.reverse();
    let lvl2 = level_resources_local(&level_inputs, &caps).unwrap();
    assert_eq!(lvl1.method_label, LOCAL_LEVELING_METHOD_LABEL);
    assert_eq!(lvl1.repeatability_sha256, lvl2.repeatability_sha256);
    assert_eq!(lvl1.outcomes[&act_done].delay_days, 0);
    assert_eq!(lvl1.outcomes[&act1].leveled_start_day, 0);
    assert_eq!(lvl1.outcomes[&act2].leveled_start_day, 3);
    assert!(lvl1.impacted_milestone_ids.contains(&milestone));
    assert!(lvl1.exceeded_permitted_delay_ids.contains(&act2));

    // 4. Activity expense (Uniform accrual with residual precision) + manual future bucket deduplication
    let exp = ActivityExpense {
        expense_id: "EXP-MOB".to_string(),
        activity_id: act1.clone(),
        cost_account_id: Some(CostAccountId::new("CA-MOB").unwrap()),
        description: "Crane Mobilization".to_string(),
        accrual_rule: ExpenseAccrualRule::UniformOverActivity,
        planned_amount: usd("100.00"),
        actual_amount: usd("0.00"),
        remaining_amount: usd("100.00"),
    };
    let exp_lines = spread_activity_expense(
        &exp,
        &[
            "2025-03".to_string(),
            "2025-04".to_string(),
            "2025-05".to_string(),
        ],
    )
    .unwrap();
    assert_eq!(
        exp_lines[0]
            .planned
            .checked_add(exp_lines[1].planned)
            .unwrap()
            .checked_add(exp_lines[2].planned)
            .unwrap(),
        ExactDecimal::from_i64(100)
    );

    // Manual bucket in non-overlapping period succeeds; overlapping with curve slot fails closed!
    let mb_ok = ManualFutureBucket {
        bucket_id: "MB-MAY".to_string(),
        assignment_id: assign_id.clone(),
        period_id: "2025-05".to_string(),
        amount: ExactDecimal::from_i64(1_000),
        currency: usd_curr.clone(),
        origin: SpreadSourceOrigin::ManualFutureBucket,
    };
    let rec = reconcile_spread_sources(std::slice::from_ref(&eval), &[mb_ok], &exp_lines).unwrap();
    assert_eq!(
        rec.grand_totals_by_currency.get("USD"),
        Some(&ExactDecimal::from_i64(13_350))
    );

    let mb_overlap = ManualFutureBucket {
        bucket_id: "MB-DUP".to_string(),
        assignment_id: assign_id.clone(),
        period_id: "2025-04".to_string(),
        amount: ExactDecimal::from_i64(500),
        currency: usd_curr.clone(),
        origin: SpreadSourceOrigin::ManualFutureBucket,
    };
    assert!(matches!(
        reconcile_spread_sources(&[eval], &[mb_overlap], &exp_lines),
        Err(ResourceControlsError::DuplicateSpreadAllocation { .. })
    ));

    // 5. Financial periods: 2 stored periods + close/reopen evidence + zero duplicate actuals
    let mut ledger = FinancialPeriodLedger::new(
        prj_id.clone(),
        vec![
            FinancialPeriod {
                period_id: "FP-2025-01".to_string(),
                name: "Jan 2025".to_string(),
                start_date: CalendarDate::from_ymd(2025, 1, 1).unwrap(),
                end_date: CalendarDate::from_ymd(2025, 1, 31).unwrap(),
                status: FinancialPeriodStatus::Open,
            },
            FinancialPeriod {
                period_id: "FP-2025-02".to_string(),
                name: "Feb 2025".to_string(),
                start_date: CalendarDate::from_ymd(2025, 2, 1).unwrap(),
                end_date: CalendarDate::from_ymd(2025, 2, 28).unwrap(),
                status: FinancialPeriodStatus::Open,
            },
        ],
    );
    let batch1 = FinancialPeriodPostingBatch {
        batch_id: "BATCH-01".to_string(),
        project_id: prj_id.clone(),
        active_baseline_id: Some("BL-1".to_string()),
        schedule_data_date_label: "2025-01-31".to_string(),
        period_id: "FP-2025-01".to_string(),
        actor: "cost-controller".to_string(),
        authority_note: "Approved Jan period close".to_string(),
        timestamp_utc: "2025-02-01T10:00:00Z".to_string(),
        entries: vec![FinancialPeriodPostingEntry {
            activity_id: act1.clone(),
            resource_assignment_id: Some(assign_id.clone()),
            period_actual_cost: ExactDecimal::from_i64(2_000),
            currency: usd_curr.clone(),
        }],
        batch_sha256: String::new(),
    }
    .seal()
    .unwrap();
    ledger.post_batch(batch1.clone()).unwrap();
    // Duplicate batch rejected
    assert!(matches!(
        ledger.post_batch(batch1),
        Err(FinancialPeriodError::DuplicateBatch(_))
    ));
    ledger
        .close_period(
            "FP-2025-01",
            "finance-mgr",
            "Month-end lock",
            "2025-02-02T09:00:00Z",
        )
        .unwrap();
    // Posting into closed period rejected
    let dup_slot_batch = FinancialPeriodPostingBatch {
        batch_id: "BATCH-01-FIX".to_string(),
        project_id: prj_id.clone(),
        active_baseline_id: Some("BL-1".to_string()),
        schedule_data_date_label: "2025-01-31".to_string(),
        period_id: "FP-2025-01".to_string(),
        actor: "cost-controller".to_string(),
        authority_note: "Adjustment".to_string(),
        timestamp_utc: "2025-02-03T10:00:00Z".to_string(),
        entries: vec![],
        batch_sha256: String::new(),
    };
    assert!(matches!(
        ledger.post_batch(dup_slot_batch),
        Err(FinancialPeriodError::PostingToClosedPeriod(_))
    ));
    ledger
        .reopen_period(
            "FP-2025-01",
            "cfo",
            "Audited correction logged",
            "2025-02-03T11:00:00Z",
        )
        .unwrap();
    assert!(ledger
        .audit_events
        .iter()
        .any(|e| e.action == FinancialPeriodAuditAction::Reopened));

    let batch2 = FinancialPeriodPostingBatch {
        batch_id: "BATCH-02".to_string(),
        project_id: prj_id,
        active_baseline_id: Some("BL-1".to_string()),
        schedule_data_date_label: "2025-02-28".to_string(),
        period_id: "FP-2025-02".to_string(),
        actor: "cost-controller".to_string(),
        authority_note: "Approved Feb period close".to_string(),
        timestamp_utc: "2025-03-01T10:00:00Z".to_string(),
        entries: vec![FinancialPeriodPostingEntry {
            activity_id: act1.clone(),
            resource_assignment_id: Some(assign_id),
            period_actual_cost: ExactDecimal::from_i64(3_500),
            currency: usd_curr.clone(),
        }],
        batch_sha256: String::new(),
    }
    .seal()
    .unwrap();
    ledger.post_batch(batch2).unwrap();

    let mut cur_p = BTreeMap::new();
    cur_p.insert(usd_curr.clone(), ExactDecimal::from_i64(500));
    let mut exp_life = BTreeMap::new();
    exp_life.insert(usd_curr.clone(), ExactDecimal::from_i64(6_000));
    let fp_rec = ledger
        .reconcile_period_vs_lifetime_actuals(&cur_p, &exp_life)
        .unwrap();
    assert!(fp_rec.matches_expected_lifetime);

    // 6. Earned Value Management: PV, EV, AC, BAC, CV, SV, CPI, SPI, ETC, EAC + zero-denominator handling
    let policy = EarnedValuePolicy {
        baseline_id: "BL-MAIN".to_string(),
        ev_method: EarnedValueMethod::PhysicalPercentComplete,
        eac_formula: EacFormula::CpiTypical,
    };
    let ev_report = compute_earned_value(
        &policy,
        &[
            EarnedValueActivityInput {
                activity_id: act1.clone(),
                wbs_id: None,
                currency: usd_curr.clone(),
                status: ActivityStatus::InProgress,
                planned_value_pv: usd("5000.00"),
                actual_cost_ac: usd("4000.00"),
                budget_at_completion_bac: usd("10000.00"),
                physical_percent: Some(ExactDecimal::from_i64(40)),
                duration_percent: None,
                weighted_steps_bps: None,
                manual_etc: None,
            },
            EarnedValueActivityInput {
                activity_id: act2.clone(),
                wbs_id: None,
                currency: usd_curr.clone(),
                status: ActivityStatus::NotStarted,
                planned_value_pv: usd("0.00"),
                actual_cost_ac: usd("0.00"),
                budget_at_completion_bac: usd("5000.00"),
                physical_percent: Some(ExactDecimal::ZERO),
                duration_percent: None,
                weighted_steps_bps: None,
                manual_etc: None,
            },
        ],
    )
    .unwrap();

    // ACT-1: EV=4000, AC=4000 => CPI=1, PV=5000 => SV=-1000, SPI=0.8, ETC=6000, EAC=10000
    let r1 = &ev_report.by_activity[&act1];
    assert_eq!(
        r1.ev,
        EvMetricValue::Known {
            value: ExactDecimal::from_i64(4_000)
        }
    );
    assert_eq!(
        r1.cv,
        EvMetricValue::Known {
            value: ExactDecimal::ZERO
        }
    );
    assert_eq!(
        r1.sv,
        EvMetricValue::Known {
            value: ExactDecimal::from_i64(-1_000)
        }
    );
    assert_eq!(
        r1.cpi,
        EvMetricValue::Known {
            value: ExactDecimal::ONE
        }
    );
    assert_eq!(
        r1.spi,
        EvMetricValue::Known {
            value: ExactDecimal::parse("0.8").unwrap()
        }
    );
    assert_eq!(
        r1.eac,
        EvMetricValue::Known {
            value: ExactDecimal::from_i64(10_000)
        }
    );

    // ACT-2: AC=0, PV=0 -> explicit UndefinedZeroDenominator (NEVER NaN or misleading 0!)
    let r2 = &ev_report.by_activity[&act2];
    assert!(matches!(
        r2.cpi,
        EvMetricValue::UndefinedZeroDenominator { ref denominator } if denominator == "AC"
    ));
    assert!(matches!(
        r2.spi,
        EvMetricValue::UndefinedZeroDenominator { ref denominator } if denominator == "PV"
    ));
}
