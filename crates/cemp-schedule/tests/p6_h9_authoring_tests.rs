use cemp_schedule::{
    apply_bulk_authoring, apply_global_change, copy_wbs_subtree, create_project_from_template,
    preview_bulk_authoring, preview_global_change, preview_p6_xlsx_lane,
    preview_step_progress_impact, query_activities_paged, three_way_merge_reflection,
    ActivityStatus, ActivityStep, ActivityType, AuthoringError, BulkAuthoringOp, CodeScope,
    ExactDecimal, GlobalChangeAssignment, GlobalChangeCondition, GlobalChangeRule, P6DurationType,
    P6XlsxRowAction, P6XlsxSubjectArea, RelationshipType, SanitizedProjectTemplate,
    ScheduleDateTime, ScopedCodeEntry, TemplateActivitySeed, TemplateDependencySeed, TimeZoneId,
    TypedUdfValue, UdfAssignment,
};
use std::collections::BTreeMap;

fn sample_template() -> SanitizedProjectTemplate {
    SanitizedProjectTemplate {
        template_id: "TMPL-BLDG".to_string(),
        template_name: "Standard Building Template".to_string(),
        default_calendar_id: "CAL-5D".to_string(),
        base_currency: "USD".to_string(),
        wbs_codes_and_names: vec![
            ("1".to_string(), "Substructure".to_string(), None),
            (
                "1.1".to_string(),
                "Foundations".to_string(),
                Some("1".to_string()),
            ),
        ],
        activities: vec![
            TemplateActivitySeed {
                template_activity_id: "T10".to_string(),
                activity_code: "A100".to_string(),
                name: "Excavation".to_string(),
                wbs_code: Some("1.1".to_string()),
                activity_type: ActivityType::TaskDependent,
                duration_type: P6DurationType::FixedDurationAndUnits,
                original_duration_hours: 40,
            },
            TemplateActivitySeed {
                template_activity_id: "T20".to_string(),
                activity_code: "A200".to_string(),
                name: "Concrete Pour".to_string(),
                wbs_code: Some("1.1".to_string()),
                activity_type: ActivityType::TaskDependent,
                duration_type: P6DurationType::FixedUnits,
                original_duration_hours: 24,
            },
            TemplateActivitySeed {
                template_activity_id: "M10".to_string(),
                activity_code: "M100".to_string(),
                name: "Substructure Complete".to_string(),
                wbs_code: Some("1".to_string()),
                activity_type: ActivityType::FinishMilestone,
                duration_type: P6DurationType::FixedDurationAndUnits,
                original_duration_hours: 0,
            },
        ],
        dependencies: vec![
            TemplateDependencySeed {
                predecessor_template_id: "T10".to_string(),
                successor_template_id: "T20".to_string(),
                relationship_type: RelationshipType::Fs,
                lag_hours: 0,
            },
            TemplateDependencySeed {
                predecessor_template_id: "T20".to_string(),
                successor_template_id: "M10".to_string(),
                relationship_type: RelationshipType::Fs,
                lag_hours: 0,
            },
        ],
    }
}

#[test]
fn p6_h9_template_authoring_wbs_copy_steps_and_bulk_ops() {
    let start = ScheduleDateTime::local(2026, 2, 2, 8, 0, 0, Some(TimeZoneId::new("UTC").unwrap()))
        .unwrap();
    let mut state = create_project_from_template(
        "PRJ-H9",
        "H9-BLDG",
        "P6-H9 Authored Project",
        Some(start),
        &sample_template(),
    )
    .unwrap();
    assert_eq!(state.wbs.len(), 2);
    assert_eq!(state.activities.len(), 3);
    assert_eq!(state.dependencies.len(), 2);

    // Paged query
    let page = query_activities_paged(&state, None, Some("Concrete"), 0, 10);
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].activity_code, "A200");

    // Copy WBS subtree
    let root_wbs = state.wbs[0].wbs_id.as_str().to_string();
    let copied = copy_wbs_subtree(&state, &root_wbs, None, "PHASE2").unwrap();
    assert_eq!(copied.updated_state.wbs.len(), 4);
    assert_eq!(copied.updated_state.activities.len(), 6);
    state = copied.updated_state;

    // Scoped codes & typed UDFs
    state.scoped_codes.push(ScopedCodeEntry {
        scope: CodeScope::Project,
        code_type: "SECTOR".to_string(),
        code_value: "CIV".to_string(),
        target_id: "PRJ-H9".to_string(),
        hierarchy_path: vec!["CIVIL".to_string(), "STRUCTURAL".to_string()],
    });
    state.udfs.push(UdfAssignment {
        scope: CodeScope::Activity,
        udf_name: "POUR_VOLUME_M3".to_string(),
        target_id: "PRJ-H9-T20".to_string(),
        value: TypedUdfValue::Decimal(ExactDecimal::from_i64(420)),
    });
    state.recompute_hash().unwrap();

    // Weighted steps preview
    let cur_steps = vec![
        ActivityStep {
            step_id: "S1".to_string(),
            activity_id: "PRJ-H9-T10".to_string(),
            order: 1,
            name: "Markout".to_string(),
            weight: ExactDecimal::from_i64(25),
            completed: true,
            template_id: None,
        },
        ActivityStep {
            step_id: "S2".to_string(),
            activity_id: "PRJ-H9-T10".to_string(),
            order: 2,
            name: "Dig".to_string(),
            weight: ExactDecimal::from_i64(75),
            completed: false,
            template_id: None,
        },
    ];
    let mut prop_steps = cur_steps.clone();
    prop_steps[1].completed = true;
    let step_impact = preview_step_progress_impact(&cur_steps, &prop_steps, "PRJ-H9-T10");
    assert_eq!(
        step_impact.previous_weighted_percent,
        ExactDecimal::from_i64(25)
    );
    assert_eq!(
        step_impact.proposed_weighted_percent,
        ExactDecimal::from_i64(100)
    );

    // Bulk ops preview + apply
    let ops = vec![BulkAuthoringOp::ReviseActivityName {
        activity_id: "PRJ-H9-T10".to_string(),
        new_name: "Bulk Excavation Updated".to_string(),
    }];
    let prev = preview_bulk_authoring(&state, &ops).unwrap();
    let updated = apply_bulk_authoring(&state, &prev, &ops).unwrap();
    assert_eq!(
        updated
            .activities
            .iter()
            .find(|a| a.activity_id.as_str() == "PRJ-H9-T10")
            .unwrap()
            .name,
        "Bulk Excavation Updated"
    );
}

#[test]
fn p6_h9_global_change_prohibited_fields_reflection_merge_and_xlsx_lane() {
    let base =
        create_project_from_template("PRJ-GC", "GC", "Global Change", None, &sample_template())
            .unwrap();

    // Prohibited global edit rejected
    let bad_rule = GlobalChangeRule {
        rule_name: "Bad ID edit".to_string(),
        conditions: vec![GlobalChangeCondition::All],
        assignments: vec![GlobalChangeAssignment::SetField {
            field: "activity_id".to_string(),
            value: "HACKED".to_string(),
        }],
        max_rows: 10,
    };
    assert!(matches!(
        preview_global_change(&base, &bad_rule),
        Err(AuthoringError::ProhibitedField { .. })
    ));

    // Allowed global change: scale duration on NotStarted activities
    let ok_rule = GlobalChangeRule {
        rule_name: "Scale 150%".to_string(),
        conditions: vec![
            GlobalChangeCondition::StatusEquals {
                status: ActivityStatus::NotStarted,
            },
            GlobalChangeCondition::OriginalDurationAtLeastHours { hours: 1 },
        ],
        assignments: vec![GlobalChangeAssignment::ScaleOriginalDurationPercent { percent: 150 }],
        max_rows: 10,
    };
    let gc_prev = preview_global_change(&base, &ok_rule).unwrap();
    assert_eq!(gc_prev.matched_activity_ids.len(), 2);
    let source = apply_global_change(&base, &gc_prev, &ok_rule).unwrap();
    assert_eq!(source.activities[0].original_duration.ticks() / 3600, 60);

    // Reflection three-way merge: concurrent edit on T10 triggers conflict, non-conflicting edit on T20 merges
    let mut proposed = base.clone();
    proposed.activities[0].original_duration =
        cemp_schedule::ScheduleDuration::from_hours(80).unwrap();
    proposed.activities[1].name = "Concrete Pour Rev B".to_string();
    proposed.recompute_hash().unwrap();

    let merge = three_way_merge_reflection(&base, &source, &proposed).unwrap();
    assert_eq!(merge.conflicts.len(), 1);
    assert_eq!(merge.conflicts[0].activity_id, "PRJ-GC-T10");
    assert_eq!(merge.merged_state.activities[1].name, "Concrete Pour Rev B");

    // P6 XLSX lane preview
    let headers = vec![
        "task_code".to_string(),
        "task_name".to_string(),
        "status_code".to_string(),
    ];
    let mut row1 = BTreeMap::new();
    row1.insert("task_code".to_string(), "A100".to_string());
    row1.insert("task_name".to_string(), "Excavation".to_string());
    let mut row2 = BTreeMap::new();
    row2.insert("task_code".to_string(), "A999".to_string());
    row2.insert("create_date".to_string(), "2026-01-01".to_string());
    let xlsx_prev = preview_p6_xlsx_lane(&base, P6XlsxSubjectArea::Task, &headers, &[row1, row2]);
    assert!(xlsx_prev.headers_valid);
    assert_eq!(xlsx_prev.row_previews[0].action, P6XlsxRowAction::Change);
    assert_eq!(
        xlsx_prev.row_previews[1].action,
        P6XlsxRowAction::RejectedNonUpdateable
    );
}
