use cemp_schedule::{
    apply_progress_updates, assign_named_baseline, compute_baseline_variance_report,
    preview_progress_updates, reconcile_snapshot_identities, register_schedule_snapshot,
    run_schedule_health_audit, Activity, ActivityId, ActivityRemapRule, ActivityStatus,
    ActivityType, ApprovedProgressException, CalendarId, CostAmount, CurrencyCode, Dependency,
    DependencyId, ExactDecimal, ExtensionMap, HealthSeverity, IdentityMatchKind, LagCalendarBasis,
    Money, PercentComplete, PercentCompleteType, ProgressUpdatePolicy, ProgressUpdateRecord,
    Project, ProjectId, RelationshipType, ScheduleDateTime, ScheduleDuration, ScheduleHealthConfig,
    ScheduleMode, SignedDuration, SnapshotRole, TimeZoneId, VarianceRowClassification,
};

fn dt(y: i32, m: u32, d: u32, h: u32) -> ScheduleDateTime {
    ScheduleDateTime::local(y, m, d, h, 0, 0, Some(TimeZoneId::new("UTC").unwrap())).unwrap()
}

fn make_project() -> Project {
    Project {
        project_id: ProjectId::new("PRJ-H5").unwrap(),
        project_code: "H5-CTRL".to_string(),
        name: "P6-H5 Recurring Controls".to_string(),
        description: None,
        project_start: Some(dt(2026, 1, 5, 8)),
        planned_project_finish: Some(dt(2026, 1, 20, 17)),
        data_date: Some(dt(2026, 1, 5, 8)),
        default_calendar_id: Some(CalendarId::new("CAL-5D").unwrap()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::new("UTC").unwrap()),
        schedule_mode: ScheduleMode::RetainedLogic,
        adapter_extensions: ExtensionMap::default(),
    }
}

fn make_activity(
    id: &str,
    code: &str,
    kind: ActivityType,
    orig_hours: i64,
    finish: Option<ScheduleDateTime>,
) -> Activity {
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-H5").unwrap(),
        activity_code: code.to_string(),
        name: format!("Task {code}"),
        description: None,
        wbs_id: None,
        activity_type: kind,
        original_duration: ScheduleDuration::from_hours(orig_hours).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(orig_hours).unwrap()),
        actual_duration: None,
        planned_start: Some(dt(2026, 1, 5, 8)),
        planned_finish: finish,
        actual_start: None,
        actual_finish: None,
        percent_complete: Some(PercentComplete::ZERO),
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: Some(CalendarId::new("CAL-5D").unwrap()),
        budgeted_cost: CostAmount::known(Money::new(
            ExactDecimal::from_i64(1000),
            CurrencyCode::new("USD").unwrap(),
        )),
        actual_cost: CostAmount::known_zero(CurrencyCode::new("USD").unwrap()),
        remaining_cost: CostAmount::known(Money::new(
            ExactDecimal::from_i64(1000),
            CurrencyCode::new("USD").unwrap(),
        )),
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::default(),
    }
}

#[test]
fn p6_h5_baseline_and_two_progress_updates_preserve_hash_and_compute_variance() {
    let project = make_project();
    let a1 = make_activity(
        "A100",
        "A100",
        ActivityType::TaskDependent,
        40,
        Some(dt(2026, 1, 9, 17)),
    );
    let a2 = make_activity(
        "A200",
        "A200",
        ActivityType::TaskDependent,
        40,
        Some(dt(2026, 1, 16, 17)),
    );
    let m1 = make_activity(
        "M100",
        "M100",
        ActivityType::FinishMilestone,
        0,
        Some(dt(2026, 1, 16, 17)),
    );

    let deps = vec![
        Dependency {
            dependency_id: DependencyId::new("DEP-1").unwrap(),
            project_id: ProjectId::new("PRJ-H5").unwrap(),
            predecessor_activity_id: ActivityId::new("A100").unwrap(),
            successor_activity_id: ActivityId::new("A200").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::default(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-2").unwrap(),
            project_id: ProjectId::new("PRJ-H5").unwrap(),
            predecessor_activity_id: ActivityId::new("A200").unwrap(),
            successor_activity_id: ActivityId::new("M100").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::default(),
        },
    ];

    let baseline = register_schedule_snapshot(
        "SNAP-BL-1",
        SnapshotRole::Baseline,
        1,
        project.clone(),
        vec![a1.clone(), a2.clone(), m1.clone()],
        deps.clone(),
        Vec::new(),
        None,
    )
    .unwrap();
    let baseline_hash = baseline.snapshot_sha256.clone();
    let assignment = assign_named_baseline(
        "BL-CONTRACT",
        "Contract Baseline Rev 1",
        &baseline,
        "2026-01-05T08:00:00Z",
        "Approved baseline",
    );

    let current0 = register_schedule_snapshot(
        "SNAP-CUR-0",
        SnapshotRole::Current,
        1,
        project,
        vec![a1, a2, m1],
        deps,
        Vec::new(),
        None,
    )
    .unwrap();

    // Update 1: A100 completes 100%, A200 starts 25%.
    let upd1 = vec![
        ProgressUpdateRecord {
            activity_id: "A100".to_string(),
            target_status: ActivityStatus::Completed,
            percent_complete: PercentComplete::from_integer(100),
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: Some(dt(2026, 1, 5, 8)),
            actual_finish: Some(dt(2026, 1, 9, 17)),
            remaining_duration_hours: Some(ExactDecimal::ZERO),
            source_row: Some(2),
            source_digest: Some("sha256:row2".to_string()),
        },
        ProgressUpdateRecord {
            activity_id: "A200".to_string(),
            target_status: ActivityStatus::InProgress,
            percent_complete: PercentComplete::from_integer(25),
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: Some(dt(2026, 1, 12, 8)),
            actual_finish: None,
            remaining_duration_hours: Some(ExactDecimal::from_i64(30)),
            source_row: Some(3),
            source_digest: Some("sha256:row3".to_string()),
        },
    ];
    let policy = ProgressUpdatePolicy::default();
    let prev1 =
        preview_progress_updates(&current0, dt(2026, 1, 12, 17), &upd1, &policy, &[]).unwrap();
    assert_eq!(prev1.unapproved_blocking_count, 0);
    let app1 = apply_progress_updates(&current0, &prev1, &upd1, &[], "SNAP-CUR-1").unwrap();

    // Update 2: A200 completes, M100 completes 1 day late (24h slip).
    let upd2 = vec![
        ProgressUpdateRecord {
            activity_id: "A200".to_string(),
            target_status: ActivityStatus::Completed,
            percent_complete: PercentComplete::from_integer(100),
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: Some(dt(2026, 1, 12, 8)),
            actual_finish: Some(dt(2026, 1, 17, 17)),
            remaining_duration_hours: Some(ExactDecimal::ZERO),
            source_row: Some(4),
            source_digest: Some("sha256:row4".to_string()),
        },
        ProgressUpdateRecord {
            activity_id: "M100".to_string(),
            target_status: ActivityStatus::Completed,
            percent_complete: PercentComplete::from_integer(100),
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: None,
            actual_finish: Some(dt(2026, 1, 17, 17)),
            remaining_duration_hours: Some(ExactDecimal::ZERO),
            source_row: Some(5),
            source_digest: Some("sha256:row5".to_string()),
        },
    ];
    let prev2 = preview_progress_updates(
        &app1.updated_snapshot,
        dt(2026, 1, 19, 17),
        &upd2,
        &policy,
        &[],
    )
    .unwrap();
    assert_eq!(prev2.unapproved_blocking_count, 0);
    assert_eq!(prev2.impacted_milestone_ids, vec!["M100".to_string()]);
    let app2 =
        apply_progress_updates(&app1.updated_snapshot, &prev2, &upd2, &[], "SNAP-CUR-2").unwrap();

    assert_eq!(baseline.snapshot_sha256, baseline_hash);
    assert_eq!(assignment.snapshot_sha256, baseline_hash);

    let variance =
        compute_baseline_variance_report(&baseline, &assignment, &app2.updated_snapshot, &[], &[]);
    assert_eq!(variance.baseline_sha256, baseline_hash);
    let m_row = variance
        .rows
        .iter()
        .find(|r| r.activity_id == "M100")
        .unwrap();
    assert!(m_row.is_milestone);
    assert_eq!(m_row.finish_slip_hours, Some(ExactDecimal::from_i64(24)));
    assert_eq!(m_row.classification, VarianceRowClassification::Matched);
}

#[test]
fn p6_h5_blocks_regressions_duplicates_and_out_of_sequence_unless_approved() {
    let project = make_project();
    let mut a1 = make_activity(
        "A100",
        "A100",
        ActivityType::TaskDependent,
        40,
        Some(dt(2026, 1, 9, 17)),
    );
    a1.percent_complete = Some(PercentComplete::from_integer(60));
    a1.status = ActivityStatus::InProgress;
    let a2 = make_activity(
        "A200",
        "A200",
        ActivityType::TaskDependent,
        40,
        Some(dt(2026, 1, 16, 17)),
    );

    let deps = vec![Dependency {
        dependency_id: DependencyId::new("DEP-1").unwrap(),
        project_id: ProjectId::new("PRJ-H5").unwrap(),
        predecessor_activity_id: ActivityId::new("A100").unwrap(),
        successor_activity_id: ActivityId::new("A200").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: ExtensionMap::default(),
    }];

    let current = register_schedule_snapshot(
        "SNAP-CUR",
        SnapshotRole::Current,
        1,
        project,
        vec![a1, a2],
        deps,
        Vec::new(),
        None,
    )
    .unwrap();

    let bad_updates = vec![
        ProgressUpdateRecord {
            activity_id: "A100".to_string(),
            target_status: ActivityStatus::InProgress,
            percent_complete: PercentComplete::from_integer(40), // regression from 60 -> 40
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: Some(dt(2026, 1, 5, 8)),
            actual_finish: None,
            remaining_duration_hours: Some(ExactDecimal::from_i64(24)),
            source_row: Some(1),
            source_digest: None,
        },
        ProgressUpdateRecord {
            activity_id: "A200".to_string(),
            target_status: ActivityStatus::InProgress, // out of sequence while A100 is InProgress
            percent_complete: PercentComplete::from_integer(10),
            percent_complete_type: PercentCompleteType::Duration,
            actual_start: Some(dt(2026, 1, 8, 8)),
            actual_finish: None,
            remaining_duration_hours: Some(ExactDecimal::from_i64(36)),
            source_row: Some(2),
            source_digest: None,
        },
    ];

    let prev_blocked = preview_progress_updates(
        &current,
        dt(2026, 1, 10, 17),
        &bad_updates,
        &ProgressUpdatePolicy::default(),
        &[],
    )
    .unwrap();
    assert_eq!(prev_blocked.unapproved_blocking_count, 2);
    assert!(
        apply_progress_updates(&current, &prev_blocked, &bad_updates, &[], "SNAP-NEXT").is_err()
    );

    let exceptions = vec![
        ApprovedProgressException {
            activity_id: "A100".to_string(),
            code: "PROGRESS_REGRESSION".to_string(),
            reason: "Re-measured field quantity".to_string(),
        },
        ApprovedProgressException {
            activity_id: "A200".to_string(),
            code: "OUT_OF_SEQUENCE_PROGRESS".to_string(),
            reason: "Early mobilization approved".to_string(),
        },
    ];
    let prev_ok = preview_progress_updates(
        &current,
        dt(2026, 1, 10, 17),
        &bad_updates,
        &ProgressUpdatePolicy::default(),
        &exceptions,
    )
    .unwrap();
    assert_eq!(prev_ok.unapproved_blocking_count, 0);
    let applied =
        apply_progress_updates(&current, &prev_ok, &bad_updates, &exceptions, "SNAP-NEXT").unwrap();
    assert_eq!(applied.retained_exceptions.len(), 2);
}

#[test]
fn p6_h5_identity_reconciliation_and_health_audit() {
    let project = make_project();
    let a1 = make_activity(
        "A1",
        "CODE-1",
        ActivityType::TaskDependent,
        16,
        Some(dt(2026, 1, 7, 17)),
    );
    let a2 = make_activity(
        "A2",
        "CODE-2",
        ActivityType::TaskDependent,
        24,
        Some(dt(2026, 1, 10, 17)),
    );
    let a3 = make_activity(
        "A3",
        "CODE-3",
        ActivityType::FinishMilestone,
        0,
        Some(dt(2026, 1, 8, 17)),
    );

    let baseline = register_schedule_snapshot(
        "BL",
        SnapshotRole::Baseline,
        1,
        project.clone(),
        vec![a1.clone(), a2.clone()],
        Vec::new(),
        Vec::new(),
        None,
    )
    .unwrap();

    let a2_remapped = make_activity(
        "A2-NEW",
        "CODE-2",
        ActivityType::TaskDependent,
        48,
        Some(dt(2026, 1, 14, 17)),
    );
    let current = register_schedule_snapshot(
        "CUR",
        SnapshotRole::Current,
        2,
        Project {
            data_date: Some(dt(2026, 1, 12, 8)),
            ..project
        },
        vec![a1, a2_remapped, a3],
        vec![Dependency {
            dependency_id: DependencyId::new("DEP-LAG").unwrap(),
            project_id: ProjectId::new("PRJ-H5").unwrap(),
            predecessor_activity_id: ActivityId::new("A1").unwrap(),
            successor_activity_id: ActivityId::new("A2-NEW").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::from_hours(60).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::default(),
        }],
        Vec::new(),
        None,
    )
    .unwrap();

    let rules = vec![ActivityRemapRule {
        baseline_activity_id: "A2".to_string(),
        target_activity_ids: vec!["A2-NEW".to_string()],
        approval_note: "Approved WBS split remap".to_string(),
    }];
    let matches = reconcile_snapshot_identities(&baseline, &current, &rules);
    assert!(matches
        .iter()
        .any(|m| m.match_kind == IdentityMatchKind::ExactMatch));
    assert!(matches
        .iter()
        .any(|m| m.match_kind == IdentityMatchKind::ApprovedRemap));
    assert!(matches
        .iter()
        .any(|m| m.match_kind == IdentityMatchKind::Added));

    let health =
        run_schedule_health_audit(&current, Some(&baseline), &ScheduleHealthConfig::default());
    let lag_finding = health
        .findings
        .iter()
        .find(|f| f.rule_id == "HEALTH.EXCESSIVE_OR_NEGATIVE_LAG")
        .unwrap();
    assert_eq!(lag_finding.severity, HealthSeverity::Warning);
    assert_eq!(lag_finding.numerator, 1);

    let overdue = health
        .findings
        .iter()
        .find(|f| f.rule_id == "HEALTH.OVERDUE_MILESTONES")
        .unwrap();
    assert_eq!(overdue.severity, HealthSeverity::Error);
    assert_eq!(overdue.affected_ids, vec!["A3".to_string()]);
}
