use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate, CalendarException,
    CalendarExceptionKind, CalendarId, CalendarType, CempRevisionBinding, ConstraintId,
    ConstraintScope, ConstraintStrength, ConstraintType, CostAccount, CostAccountId, CostAmount,
    CpmActivityResult, CpmCalculationMetadata, CriticalPathId, CriticalPathSummary, CurrencyCode,
    DaySchedule, Dependency, DependencyId, ExactDecimal, ExchangeRateRecord, HolidayDefinition,
    LagCalendarBasis, Money, PercentComplete, PercentCompleteType, Project, ProjectId,
    RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType,
    ResourceUnit, ScheduleAuthorityStatus, ScheduleCalculationResult, ScheduleConstraint,
    ScheduleDateTime, ScheduleDuration, ScheduleEntityKind, ScheduleMode, ScheduleModel,
    ScheduleSchemaError, ScheduleTickInstant, SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc,
    WbsElement, WbsId, Weekday, WorkingInterval, WorkingWeek,
    SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION, SCHEDULE_MODEL_SCHEMA_VERSION,
};
use std::collections::BTreeMap;

fn sample_complete_model() -> ScheduleModel {
    let pid = ProjectId::new("PRJ-TOWER-01").unwrap();
    let cal_5d_id = CalendarId::new("CAL-5D").unwrap();
    let cal_6d_id = CalendarId::new("CAL-6D").unwrap();
    let cal_7d_id = CalendarId::new("CAL-7D").unwrap();

    let morning = WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(12, 0).unwrap());
    let afternoon =
        WorkingInterval::new(TimeOfDay::hm(13, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap());

    let tz = TimeZoneId::new("Europe/Istanbul").unwrap();

    let cal_5d = Calendar {
        calendar_id: cal_5d_id.clone(),
        project_id: pid.clone(),
        name: "Standard 5-Day Shift".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: tz.clone(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![morning, afternoon]),
        holidays: vec![HolidayDefinition {
            date: CalendarDate::from_ymd(2026, 1, 1).unwrap(),
            name: "New Year".to_string(),
            is_recurring_annual: true,
            description: None,
        }],
        exceptions: vec![
            CalendarException {
                start_date: CalendarDate::from_ymd(2026, 6, 6).unwrap(),
                end_date: CalendarDate::from_ymd(2026, 6, 6).unwrap(),
                kind: CalendarExceptionKind::Working,
                intervals: vec![morning],
                reason: Some("Saturday concrete pour makeup".to_string()),
            },
            CalendarException {
                start_date: CalendarDate::from_ymd(2026, 7, 15).unwrap(),
                end_date: CalendarDate::from_ymd(2026, 7, 15).unwrap(),
                kind: CalendarExceptionKind::NonWorking,
                intervals: vec![],
                reason: Some("Site shutdown".to_string()),
            },
        ],
        adapter_extensions: BTreeMap::new(),
    };

    let cal_6d = Calendar {
        calendar_id: cal_6d_id.clone(),
        project_id: pid.clone(),
        name: "6-Day Site Structural".to_string(),
        calendar_type: CalendarType::ActivitySpecific,
        time_zone: tz.clone(),
        default_working_week: WorkingWeek::six_day_mon_sat(vec![morning, afternoon]),
        holidays: vec![],
        exceptions: vec![],
        adapter_extensions: BTreeMap::new(),
    };

    let cal_7d = Calendar {
        calendar_id: cal_7d_id.clone(),
        project_id: pid.clone(),
        name: "7-Day Curing".to_string(),
        calendar_type: CalendarType::Global,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::seven_day(vec![WorkingInterval::new(
            TimeOfDay::MIDNIGHT_START,
            TimeOfDay::END_OF_DAY,
        )]),
        holidays: vec![],
        exceptions: vec![],
        adapter_extensions: BTreeMap::new(),
    };

    let project = Project {
        project_id: pid.clone(),
        project_code: "BLD-2026".to_string(),
        name: "Mixed-Use Tower".to_string(),
        description: Some("Canonical schedule test project".to_string()),
        project_start: ScheduleDateTime::date(2026, 5, 1),
        planned_project_finish: None, // Explicitly missing; must not be fabricated.
        data_date: ScheduleDateTime::date(2026, 5, 1),
        default_calendar_id: Some(cal_5d_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(tz),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let wbs_root = WbsId::new("WBS-ROOT").unwrap();
    let wbs_sub = WbsId::new("WBS-SUB").unwrap();
    let wbs_leaf = WbsId::new("WBS-FOUND").unwrap();

    let wbs = vec![
        WbsElement {
            wbs_id: wbs_root.clone(),
            project_id: pid.clone(),
            wbs_code: "1".to_string(),
            name: "Project Root".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: wbs_sub.clone(),
            project_id: pid.clone(),
            wbs_code: "1.1".to_string(),
            name: "Substructure".to_string(),
            parent_wbs_id: Some(wbs_root),
            display_order: 2,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: wbs_leaf.clone(),
            project_id: pid.clone(),
            wbs_code: "1.1.1".to_string(),
            name: "Foundation".to_string(),
            parent_wbs_id: Some(wbs_sub),
            display_order: 3,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let ca_id = CostAccountId::new("CST-STRUCT").unwrap();
    let cost_accounts = vec![CostAccount {
        cost_account_id: ca_id.clone(),
        project_id: pid.clone(),
        account_code: "CA-0300".to_string(),
        name: "Concrete & Rebar".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    let usd = CurrencyCode::new("USD").unwrap();
    let eur = CurrencyCode::new("EUR").unwrap();
    let exchange_rates = vec![ExchangeRateRecord {
        source_currency: eur.clone(),
        target_currency: usd.clone(),
        rate: ExactDecimal::parse("1.085").unwrap(),
        effective_date: CalendarDate::from_ymd(2026, 5, 1).unwrap(),
        rate_source: "ECB Reference".to_string(),
        reference_id: Some("ECB-2026-05-01".to_string()),
        recorded_at: TimestampUtc::from_ymd_hms(2026, 5, 1, 14, 0, 0),
    }];

    let act_start_id = ActivityId::new("ACT-M0").unwrap();
    let act_excav_id = ActivityId::new("ACT-EXC").unwrap();
    let act_pour_id = ActivityId::new("ACT-POUR").unwrap();
    let act_finish_id = ActivityId::new("ACT-M9").unwrap();

    let activities = vec![
        Activity {
            activity_id: act_start_id.clone(),
            project_id: pid.clone(),
            activity_code: "A1000".to_string(),
            name: "Notice to Proceed".to_string(),
            description: None,
            wbs_id: Some(wbs_leaf.clone()),
            activity_type: ActivityType::StartMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: Some(ScheduleDuration::ZERO),
            actual_duration: None,
            planned_start: ScheduleDateTime::date(2026, 5, 1),
            planned_finish: ScheduleDateTime::date(2026, 5, 1),
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: None,
            budgeted_cost: CostAmount::known_zero(usd.clone()),
            actual_cost: CostAmount::known_zero(usd.clone()),
            remaining_cost: CostAmount::known_zero(usd.clone()),
            cost_account_id: Some(ca_id.clone()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: act_excav_id.clone(),
            project_id: pid.clone(),
            activity_code: "A1010".to_string(),
            name: "Bulk Excavation".to_string(),
            description: None,
            wbs_id: Some(wbs_leaf.clone()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(40).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(40).unwrap()),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Physical,
            calendar_id: Some(cal_6d_id.clone()),
            budgeted_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("45000.50").unwrap(),
                usd.clone(),
            )),
            actual_cost: CostAmount::known_zero(usd.clone()),
            remaining_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("45000.50").unwrap(),
                usd.clone(),
            )),
            cost_account_id: Some(ca_id.clone()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: act_pour_id.clone(),
            project_id: pid.clone(),
            activity_code: "A1020".to_string(),
            name: "Foundation Concrete Pour".to_string(),
            description: None,
            wbs_id: Some(wbs_leaf.clone()),
            activity_type: ActivityType::ResourceDependent,
            original_duration: ScheduleDuration::from_hours(24).unwrap(),
            remaining_duration: None,
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Units,
            calendar_id: Some(cal_7d_id.clone()),
            budgeted_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("120000").unwrap(),
                eur.clone(),
            )),
            actual_cost: CostAmount::known_zero(eur.clone()),
            remaining_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("120000").unwrap(),
                eur.clone(),
            )),
            cost_account_id: Some(ca_id.clone()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: act_finish_id.clone(),
            project_id: pid.clone(),
            activity_code: "A1090".to_string(),
            name: "Foundation Complete".to_string(),
            description: None,
            wbs_id: Some(wbs_leaf),
            activity_type: ActivityType::FinishMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: None,
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: None,
            budgeted_cost: CostAmount::known_zero(usd.clone()),
            actual_cost: CostAmount::known_zero(usd.clone()),
            remaining_cost: CostAmount::known_zero(usd.clone()),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("DEP-1").unwrap(),
            project_id: pid.clone(),
            predecessor_activity_id: act_start_id.clone(),
            successor_activity_id: act_excav_id.clone(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-2").unwrap(),
            project_id: pid.clone(),
            predecessor_activity_id: act_excav_id.clone(),
            successor_activity_id: act_pour_id.clone(),
            relationship_type: RelationshipType::Ss,
            lag: SignedDuration::from_hours(16).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-3").unwrap(),
            project_id: pid.clone(),
            predecessor_activity_id: act_excav_id.clone(),
            successor_activity_id: act_pour_id.clone(),
            relationship_type: RelationshipType::Ff,
            lag: SignedDuration::from_hours(8).unwrap(),
            lag_calendar_basis: LagCalendarBasis::SuccessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-4").unwrap(),
            project_id: pid.clone(),
            predecessor_activity_id: act_pour_id.clone(),
            successor_activity_id: act_finish_id.clone(),
            relationship_type: RelationshipType::Sf,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ExplicitCalendar(cal_7d_id.clone()),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let res_labor_id = ResourceId::new("RES-CREW").unwrap();
    let res_equip_id = ResourceId::new("RES-CRANE").unwrap();
    let res_mat_id = ResourceId::new("RES-CONC").unwrap();

    let resources = vec![
        Resource {
            resource_id: res_labor_id.clone(),
            project_id: pid.clone(),
            resource_code: "L-CREW".to_string(),
            name: "Structural Crew".to_string(),
            description: None,
            resource_type: ResourceType::Labor,
            unit_of_measure: ResourceUnit::PersonDays,
            default_calendar_id: Some(cal_6d_id),
            default_currency: Some(usd.clone()),
            unit_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("350").unwrap(),
                usd.clone(),
            )),
            adapter_extensions: BTreeMap::new(),
        },
        Resource {
            resource_id: res_equip_id,
            project_id: pid.clone(),
            resource_code: "E-CRANE".to_string(),
            name: "Tower Crane".to_string(),
            description: None,
            resource_type: ResourceType::Equipment,
            unit_of_measure: ResourceUnit::EquipmentHours,
            default_calendar_id: Some(cal_5d_id),
            default_currency: Some(usd.clone()),
            unit_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("225").unwrap(),
                usd.clone(),
            )),
            adapter_extensions: BTreeMap::new(),
        },
        Resource {
            resource_id: res_mat_id.clone(),
            project_id: pid.clone(),
            resource_code: "M-C35".to_string(),
            name: "Ready-Mix Concrete C35".to_string(),
            description: None,
            resource_type: ResourceType::Material,
            unit_of_measure: ResourceUnit::CubicMeters,
            default_calendar_id: None,
            default_currency: Some(eur.clone()),
            unit_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("120").unwrap(),
                eur.clone(),
            )),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let resource_assignments = vec![
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-1").unwrap(),
            project_id: pid.clone(),
            activity_id: act_excav_id,
            resource_id: res_labor_id,
            cost_account_id: Some(ca_id.clone()),
            unit_of_measure: ResourceUnit::PersonDays,
            planned_quantity: Some(ExactDecimal::parse("40").unwrap()),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::parse("40").unwrap()),
            planned_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("14000").unwrap(),
                usd.clone(),
            )),
            actual_cost: CostAmount::known_zero(usd.clone()),
            remaining_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("14000").unwrap(),
                usd.clone(),
            )),
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-2").unwrap(),
            project_id: pid.clone(),
            activity_id: act_pour_id,
            resource_id: res_mat_id,
            cost_account_id: Some(ca_id),
            unit_of_measure: ResourceUnit::CubicMeters,
            planned_quantity: Some(ExactDecimal::parse("1000").unwrap()),
            actual_quantity: None,
            remaining_quantity: Some(ExactDecimal::parse("1000").unwrap()),
            planned_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("120000").unwrap(),
                eur.clone(),
            )),
            actual_cost: CostAmount::known_zero(eur.clone()),
            remaining_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("120000").unwrap(),
                eur,
            )),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let constraints = vec![
        ScheduleConstraint {
            constraint_id: ConstraintId::new("CON-1").unwrap(),
            project_id: pid.clone(),
            scope: ConstraintScope::Activity(act_start_id),
            constraint_type: ConstraintType::StartOnOrAfter,
            strength: ConstraintStrength::PreferredTarget,
            constraint_date: ScheduleDateTime::date(2026, 5, 1),
            description: Some("Site mobilization date".to_string()),
            source: Some("Contract Clause 4.1".to_string()),
            metadata: BTreeMap::new(),
        },
        ScheduleConstraint {
            constraint_id: ConstraintId::new("CON-2").unwrap(),
            project_id: pid.clone(),
            scope: ConstraintScope::Activity(act_finish_id),
            constraint_type: ConstraintType::MandatoryFinish,
            strength: ConstraintStrength::Hard,
            constraint_date: ScheduleDateTime::date(2026, 6, 30),
            description: Some("Contractual foundation milestone".to_string()),
            source: Some("Schedule B".to_string()),
            metadata: BTreeMap::new(),
        },
    ];

    ScheduleModel {
        schema_version: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
        project,
        wbs,
        activities,
        dependencies,
        calendars: vec![cal_5d, cal_6d, cal_7d],
        resources,
        resource_assignments,
        cost_accounts,
        exchange_rates,
        constraints,
        calculation_results: None,
        revision: CempRevisionBinding {
            cemp_project_id: Some("CEMP-AABB1122".to_string()),
            cemp_project_revision: Some(1),
            schedule_revision: 1,
            model_sha256: None,
            source_artifacts: vec![],
            export_artifacts: vec![],
        },
        authority_status: ScheduleAuthorityStatus::Draft,
        adapter_extensions: BTreeMap::new(),
    }
}

#[test]
fn valid_complete_model_passes_validation_and_round_trips_deterministically() {
    let mut model = sample_complete_model();
    let report = model.validate();
    assert!(report.is_valid, "Unexpected errors: {:?}", report.issues);
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 0);

    let sha1 = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha1.clone());

    // Reordering collections must not alter canonical JSON or canonical SHA-256.
    let mut reordered = model.clone();
    reordered.wbs.reverse();
    reordered.activities.reverse();
    reordered.dependencies.reverse();
    reordered.calendars.reverse();
    reordered.resources.reverse();
    reordered.resource_assignments.reverse();
    reordered.constraints.reverse();

    assert_eq!(reordered.canonical_sha256().unwrap(), sha1);
    assert_eq!(
        reordered.to_canonical_json().unwrap(),
        model.to_canonical_json().unwrap()
    );

    let json = model.to_canonical_json_pretty().unwrap();
    let decoded = ScheduleModel::from_json_str(&json).unwrap();
    assert_eq!(decoded, model.canonicalized());
    assert!(decoded.validate().is_valid);
}

#[test]
fn unsupported_schema_version_and_unknown_fields_are_rejected() {
    let model = sample_complete_model();
    let mut val: serde_json::Value = serde_json::to_value(&model).unwrap();
    val["schema_version"] = serde_json::json!("cemp.schedule.model.v99");
    let bad_ver_json = serde_json::to_string(&val).unwrap();

    assert!(matches!(
        ScheduleModel::from_json_str(&bad_ver_json),
        Err(ScheduleSchemaError::UnsupportedSchemaVersion { .. })
    ));

    let bad_model: ScheduleModel = serde_json::from_value(val).unwrap();
    let report = bad_model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("UNSUPPORTED_SCHEMA_VERSION"));

    // deny_unknown_fields rejects unexpected keys.
    let mut val_unknown: serde_json::Value = serde_json::to_value(&model).unwrap();
    val_unknown["project"]["unexpected_primavera_field"] = serde_json::json!(42);
    let unknown_json = serde_json::to_string(&val_unknown).unwrap();
    assert!(ScheduleModel::from_json_str(&unknown_json).is_err());
}

#[test]
fn project_validation_catches_missing_fields_bad_currency_and_bad_dates() {
    let mut model = sample_complete_model();
    model.project.project_code = "  ".to_string();
    model.project.name = "".to_string();
    model.project.base_currency = CurrencyCode::new("USD").unwrap();
    model.project.project_start = ScheduleDateTime::date(2026, 6, 1);
    model.project.planned_project_finish = ScheduleDateTime::date(2026, 5, 1);
    model.project.default_calendar_id = Some(CalendarId::new("CAL-NONEXISTENT").unwrap());

    // Inject invalid currency via JSON to bypass constructor guard.
    let mut raw: serde_json::Value = serde_json::to_value(&model).unwrap();
    raw["project"]["base_currency"] = serde_json::json!("usd");
    let mutated: ScheduleModel = serde_json::from_value(raw).unwrap();

    let report = mutated.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("EMPTY_REQUIRED_FIELD"));
    assert!(report.has_code("INVALID_CURRENCY"));
    assert!(report.has_code("INVALID_DATE_RANGE"));
    assert!(report.has_code("MISSING_CALENDAR_REFERENCE"));
}

#[test]
fn wbs_validation_catches_missing_parent_duplicate_codes_and_cycles() {
    let mut model = sample_complete_model();
    // Duplicate WBS code
    model.wbs[1].wbs_code = "1".to_string();
    // Missing parent
    model.wbs[2].parent_wbs_id = Some(WbsId::new("WBS-MISSING").unwrap());
    let report = model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("DUPLICATE_WBS_CODE"));
    assert!(report.has_code("MISSING_WBS_PARENT"));

    // Multi-node cycle: ROOT -> SUB -> FOUND -> ROOT
    let mut cyclic = sample_complete_model();
    let found_id = cyclic.wbs[2].wbs_id.clone();
    cyclic.wbs[0].parent_wbs_id = Some(found_id);
    let cyc_report = cyclic.validate();
    assert!(!cyc_report.is_valid);
    assert!(cyc_report.has_code("CIRCULAR_WBS_HIERARCHY"));
}

#[test]
fn activity_validation_catches_negative_duration_bad_percent_milestone_and_unknown_cost_warning() {
    let mut model = sample_complete_model();
    // Non-zero milestone duration
    model.activities[0].original_duration = ScheduleDuration::from_hours(8).unwrap();
    // Unknown cost on activity[1] -> warning, NOT error
    model.activities[1].budgeted_cost = CostAmount::unknown_with_reason("Missing BOQ line");
    // Bad WBS reference
    model.activities[1].wbs_id = Some(WbsId::new("WBS-NOPE").unwrap());
    // Invalid date range
    model.activities[1].planned_start = ScheduleDateTime::date(2026, 8, 10);
    model.activities[1].planned_finish = ScheduleDateTime::date(2026, 8, 5);

    // Negative duration and invalid percentage via JSON
    let mut raw: serde_json::Value = serde_json::to_value(&model).unwrap();
    raw["activities"][1]["original_duration"] = serde_json::json!(-3600);
    raw["activities"][1]["percent_complete"] = serde_json::json!("105.5");
    let mutated: ScheduleModel = serde_json::from_value(raw).unwrap();

    let report = mutated.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("NON_ZERO_MILESTONE_DURATION"));
    assert!(report.has_code("NEGATIVE_DURATION"));
    assert!(report.has_code("INVALID_PERCENT_COMPLETE"));
    assert!(report.has_code("MISSING_WBS_REFERENCE"));
    assert!(report.has_code("INVALID_DATE_RANGE"));
    assert!(report.has_code("UNKNOWN_COST_FLAGGED"));
    assert!(report.warnings().any(|w| w.code == "UNKNOWN_COST_FLAGGED"));
}

#[test]
fn dependency_validation_catches_self_duplicate_missing_and_cycles_while_allowing_negative_lag() {
    let mut model = sample_complete_model();
    // Negative lag is valid with warning.
    model.dependencies[1].lag = SignedDuration::from_hours(-4).unwrap();
    let valid_lead_report = model.validate();
    assert!(valid_lead_report.is_valid);
    assert!(valid_lead_report.has_code("NEGATIVE_LAG_LEAD"));

    // Add self-dependency, duplicate dependency, missing ref, and cycle.
    let pid = model.project.project_id.clone();
    let a1 = model.activities[1].activity_id.clone();
    let a2 = model.activities[2].activity_id.clone();

    model.dependencies.push(Dependency {
        dependency_id: DependencyId::new("DEP-SELF").unwrap(),
        project_id: pid.clone(),
        predecessor_activity_id: a1.clone(),
        successor_activity_id: a1.clone(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
        adapter_extensions: BTreeMap::new(),
    });
    model.dependencies.push(Dependency {
        dependency_id: DependencyId::new("DEP-DUP").unwrap(),
        project_id: pid.clone(),
        predecessor_activity_id: model.dependencies[0].predecessor_activity_id.clone(),
        successor_activity_id: model.dependencies[0].successor_activity_id.clone(),
        relationship_type: model.dependencies[0].relationship_type,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
        adapter_extensions: BTreeMap::new(),
    });
    model.dependencies.push(Dependency {
        dependency_id: DependencyId::new("DEP-CYCLE").unwrap(),
        project_id: pid.clone(),
        predecessor_activity_id: a2,
        successor_activity_id: a1,
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::TwentyFourHourCalendar,
        adapter_extensions: BTreeMap::new(),
    });
    model.dependencies.push(Dependency {
        dependency_id: DependencyId::new("DEP-MISSING").unwrap(),
        project_id: pid,
        predecessor_activity_id: ActivityId::new("ACT-GHOST").unwrap(),
        successor_activity_id: ActivityId::new("ACT-GHOST-2").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::ExplicitCalendar(
            CalendarId::new("CAL-GHOST").unwrap(),
        ),
        adapter_extensions: BTreeMap::new(),
    });

    let report = model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("SELF_DEPENDENCY"));
    assert!(report.has_code("DUPLICATE_DEPENDENCY"));
    assert!(report.has_code("CIRCULAR_DEPENDENCY"));
    assert!(report.has_code("MISSING_PREDECESSOR_ACTIVITY"));
    assert!(report.has_code("MISSING_SUCCESSOR_ACTIVITY"));
    assert!(report.has_code("MISSING_CALENDAR_REFERENCE"));
}

#[test]
fn calendar_validation_catches_invalid_and_overlapping_intervals_and_bad_exceptions() {
    let mut model = sample_complete_model();
    let cal = &mut model.calendars[0];
    // Reversed interval + overlapping intervals on Monday
    cal.default_working_week.days.insert(
        Weekday::Monday,
        DaySchedule::working(vec![
            WorkingInterval::new(TimeOfDay::hm(10, 0).unwrap(), TimeOfDay::hm(14, 0).unwrap()),
            WorkingInterval::new(TimeOfDay::hm(12, 0).unwrap(), TimeOfDay::hm(16, 0).unwrap()),
            WorkingInterval::new(TimeOfDay::hm(17, 0).unwrap(), TimeOfDay::hm(15, 0).unwrap()),
        ]),
    );
    // Non-working day with intervals
    cal.default_working_week
        .days
        .insert(Weekday::Sunday, DaySchedule::non_working());
    cal.default_working_week
        .days
        .get_mut(&Weekday::Sunday)
        .unwrap()
        .intervals
        .push(WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(9, 0).unwrap(),
        ));
    // Working exception with empty intervals & reversed date range
    cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2026, 9, 10).unwrap(),
        end_date: CalendarDate::from_ymd(2026, 9, 5).unwrap(),
        kind: CalendarExceptionKind::Working,
        intervals: vec![],
        reason: None,
    });

    let report = model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("OVERLAPPING_WORKING_INTERVALS"));
    assert!(report.has_code("INVALID_WORKING_INTERVAL"));
    assert!(report.has_code("NON_WORKING_DAY_WITH_INTERVALS"));
    assert!(report.has_code("EMPTY_WORKING_DAY_INTERVALS"));
    assert!(report.has_code("INVALID_DATE_RANGE"));
}

#[test]
fn resource_cost_constraint_and_result_validation_checks() {
    let mut model = sample_complete_model();
    // Remove EUR->USD FX rate while EUR costs exist -> MISSING_FX_RATE
    model.exchange_rates.clear();
    // Mismatch resource assignment unit
    model.resource_assignments[0].unit_of_measure = ResourceUnit::Hours;
    // Constraint missing date & non-hard mandatory
    model.constraints[1].strength = ConstraintStrength::PreferredTarget;
    model.constraints[1].constraint_date = None;
    // Stale CPM result with invalid interval
    let act0 = model.activities[0].activity_id.clone();
    let cp_id = CriticalPathId::new("CP-1").unwrap();
    let mut activity_results = BTreeMap::new();
    activity_results.insert(
        act0.clone(),
        CpmActivityResult {
            activity_id: act0,
            early_start: ScheduleTickInstant::from_ticks(100),
            early_finish: ScheduleTickInstant::from_ticks(50),
            late_start: ScheduleTickInstant::from_ticks(100),
            late_finish: ScheduleTickInstant::from_ticks(100),
            total_float: SignedDuration::ZERO,
            free_float: SignedDuration::ZERO,
            is_critical: true,
            critical_path_ids: vec![cp_id.clone()],
        },
    );
    model.calculation_results = Some(ScheduleCalculationResult {
        schema_version: SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION.to_string(),
        project_id: model.project.project_id.clone(),
        source_schedule_revision: 99,
        source_model_sha256: model.canonical_sha256().unwrap(),
        metadata: CpmCalculationMetadata {
            engine_name: "cemp-cpm-placeholder".to_string(),
            engine_version: "0.1.0".to_string(),
            tick_resolution_seconds: 1,
            critical_float_threshold: SignedDuration::ZERO,
            calculated_at: TimestampUtc::from_ymd_hms(2026, 5, 1, 0, 0, 0).unwrap(),
            calculated_project_start: ScheduleTickInstant::from_ticks(0),
            calculated_project_finish: ScheduleTickInstant::from_ticks(100),
            warnings: vec![],
        },
        activity_results,
        critical_paths: vec![CriticalPathSummary {
            critical_path_id: cp_id,
            activity_ids: vec![ActivityId::new("ACT-UNKNOWN").unwrap()],
            total_duration: ScheduleDuration::ZERO,
            total_float: SignedDuration::ZERO,
        }],
    });

    let report = model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("MISSING_FX_RATE"));
    assert!(report.has_code("RESOURCE_UNIT_MISMATCH"));
    assert!(report.has_code("INVALID_CONSTRAINT_STRENGTH"));
    assert!(report.has_code("MISSING_CONSTRAINT_DATE"));
    assert!(report.has_code("STALE_CALCULATION_REVISION"));
    assert!(report.has_code("INVALID_RESULT_INTERVAL"));
    assert!(report.has_code("MISSING_ACTIVITY_REFERENCE"));

    // Verify structured issue metadata is always populated.
    for err in report.errors() {
        assert!(!err.code.is_empty());
        assert!(!err.message.is_empty());
    }
    assert!(report
        .errors()
        .any(|e| e.entity_type == ScheduleEntityKind::CalculationResult));
}

#[test]
fn fx_validation_cost_account_cycles_and_constraint_types_coverage() {
    let mut model = sample_complete_model();
    let pid = model.project.project_id.clone();
    let usd = CurrencyCode::new("USD").unwrap();

    // Zero FX rate, same-currency non-1 rate, empty rate source.
    model.exchange_rates.push(ExchangeRateRecord {
        source_currency: CurrencyCode::new("GBP").unwrap(),
        target_currency: usd.clone(),
        rate: ExactDecimal::ZERO,
        effective_date: CalendarDate::from_ymd(2026, 5, 1).unwrap(),
        rate_source: "  ".to_string(),
        reference_id: None,
        recorded_at: None,
    });
    model.exchange_rates.push(ExchangeRateRecord {
        source_currency: usd.clone(),
        target_currency: usd,
        rate: ExactDecimal::parse("1.2").unwrap(),
        effective_date: CalendarDate::from_ymd(2026, 5, 1).unwrap(),
        rate_source: "Manual".to_string(),
        reference_id: None,
        recorded_at: None,
    });

    // Multi-node cost account cycle: CA-A -> CA-B -> CA-A
    let ca_a = CostAccountId::new("CST-A").unwrap();
    let ca_b = CostAccountId::new("CST-B").unwrap();
    model.cost_accounts.push(CostAccount {
        cost_account_id: ca_a.clone(),
        project_id: pid.clone(),
        account_code: "CA-A".to_string(),
        name: "Account A".to_string(),
        parent_cost_account_id: Some(ca_b.clone()),
        description: None,
        adapter_extensions: BTreeMap::new(),
    });
    model.cost_accounts.push(CostAccount {
        cost_account_id: ca_b,
        project_id: pid.clone(),
        account_code: "CA-B".to_string(),
        name: "Account B".to_string(),
        parent_cost_account_id: Some(ca_a),
        description: None,
        adapter_extensions: BTreeMap::new(),
    });

    // ASAP constraint with unexpected date
    model.constraints.push(ScheduleConstraint {
        constraint_id: ConstraintId::new("CON-ASAP-BAD").unwrap(),
        project_id: pid.clone(),
        scope: ConstraintScope::Project(pid),
        constraint_type: ConstraintType::AsSoonAsPossible,
        strength: ConstraintStrength::PreferredTarget,
        constraint_date: ScheduleDateTime::date(2026, 5, 2),
        description: None,
        source: None,
        metadata: BTreeMap::new(),
    });

    let report = model.validate();
    assert!(!report.is_valid);
    assert!(report.has_code("INVALID_EXCHANGE_RATE"));
    assert!(report.has_code("IDENTITY_FX_RATE_MISMATCH"));
    assert!(report.has_code("EMPTY_REQUIRED_FIELD"));
    assert!(report.has_code("CIRCULAR_COST_ACCOUNT_HIERARCHY"));
    assert!(report.has_code("UNEXPECTED_CONSTRAINT_DATE"));
}

#[test]
fn all_activity_and_constraint_enums_round_trip_and_provenance_preserved() {
    let mut model = sample_complete_model();
    let pid = model.project.project_id.clone();

    // Add LevelOfEffort and WbsSummary activities with SourceProvenance placeholder.
    let loe_id = ActivityId::new("ACT-LOE").unwrap();
    let sum_id = ActivityId::new("ACT-SUM").unwrap();
    let usd = CurrencyCode::new("USD").unwrap();
    let wbs_id = model.wbs[0].wbs_id.clone();

    model.activities.push(Activity {
        activity_id: loe_id.clone(),
        project_id: pid.clone(),
        activity_code: "A2000".to_string(),
        name: "Site Supervision".to_string(),
        description: None,
        wbs_id: Some(wbs_id.clone()),
        activity_type: ActivityType::LevelOfEffort,
        original_duration: ScheduleDuration::from_hours(160).unwrap(),
        remaining_duration: None,
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: CostAmount::known_zero(usd.clone()),
        actual_cost: CostAmount::known_zero(usd.clone()),
        remaining_cost: CostAmount::known_zero(usd.clone()),
        cost_account_id: None,
        status: ActivityStatus::InProgress,
        source_provenance: Some(cemp_schedule::SourceProvenance {
            source_document: Some("tender_boq.pdf".to_string()),
            pdf_page: Some(3),
            table_id: Some("T-2".to_string()),
            row_index: Some(14),
            uncertainty_flags: vec![],
            confidence_note: Some("Extracted cleanly".to_string()),
            ..Default::default()
        }),
        adapter_extensions: BTreeMap::new(),
    });
    model.activities.push(Activity {
        activity_id: sum_id,
        project_id: pid.clone(),
        activity_code: "A2010".to_string(),
        name: "Phase 1 Summary".to_string(),
        description: None,
        wbs_id: Some(wbs_id),
        activity_type: ActivityType::WbsSummary,
        original_duration: ScheduleDuration::from_hours(160).unwrap(),
        remaining_duration: None,
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: CostAmount::known_zero(usd.clone()),
        actual_cost: CostAmount::known_zero(usd.clone()),
        remaining_cost: CostAmount::known_zero(usd),
        cost_account_id: None,
        status: ActivityStatus::Suspended,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    });

    // Exercise remaining ConstraintType variants.
    let constraint_specs = [
        (
            "CON-ALAP",
            ConstraintType::AsLateAsPossible,
            ConstraintStrength::PreferredTarget,
            None,
        ),
        (
            "CON-SO",
            ConstraintType::StartOn,
            ConstraintStrength::PreferredTarget,
            ScheduleDateTime::date(2026, 5, 2),
        ),
        (
            "CON-SOB",
            ConstraintType::StartOnOrBefore,
            ConstraintStrength::PreferredTarget,
            ScheduleDateTime::date(2026, 5, 3),
        ),
        (
            "CON-FO",
            ConstraintType::FinishOn,
            ConstraintStrength::PreferredTarget,
            ScheduleDateTime::date(2026, 6, 1),
        ),
        (
            "CON-FOA",
            ConstraintType::FinishOnOrAfter,
            ConstraintStrength::PreferredTarget,
            ScheduleDateTime::date(2026, 6, 2),
        ),
        (
            "CON-FOB",
            ConstraintType::FinishOnOrBefore,
            ConstraintStrength::PreferredTarget,
            ScheduleDateTime::date(2026, 6, 3),
        ),
        (
            "CON-MS",
            ConstraintType::MandatoryStart,
            ConstraintStrength::Hard,
            ScheduleDateTime::date(2026, 5, 1),
        ),
    ];
    for (id, ctype, strength, date) in constraint_specs {
        model.constraints.push(ScheduleConstraint {
            constraint_id: ConstraintId::new(id).unwrap(),
            project_id: pid.clone(),
            scope: ConstraintScope::Activity(loe_id.clone()),
            constraint_type: ctype,
            strength,
            constraint_date: date,
            description: None,
            source: None,
            metadata: BTreeMap::new(),
        });
    }

    assert!(model.validate_strict().is_ok());
    let json = model.to_canonical_json().unwrap();
    let round_tripped = ScheduleModel::from_json_str(&json).unwrap();
    assert_eq!(round_tripped, model.canonicalized());
}
