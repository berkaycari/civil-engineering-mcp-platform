use cemp_primavera::{
    audit_xer_document, compute_xer_bytes_sha256, inspect_and_audit_xer_bytes, parse_xer_bytes,
    read_and_map_xer_bytes, XerAuditOverallStatus, XerMappingError, XerParseMode, XerReadError,
    XerReadOptions, XER_AUDIT_REPORT_SCHEMA_VERSION, XER_IMPORT_PROVENANCE_SCHEMA_VERSION,
};
use cemp_schedule::{
    compose_activity_costs, evaluate_resource_assignments, ActivityType,
    ActualRateAssumptionPolicy, CostAmount, CostCompositionPolicy, Dependency, ExactDecimal,
    RelationshipType, ScheduleAuthorityStatus, Weekday,
};

fn five_day_split_clndr() -> &'static str {
    // Sun(1)=off, Mon(2)..Fri(6)=08:00-12:00 & 13:00-17:00, Sat(7)=off; Exception 2026-06-15 (serial 46188) non-working holiday, 2026-06-20 (serial 46193) working 08:00-12:00
    "(0||CalendarData()(0||DaysOfWeek()(0||1())(0||2()(0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))(0||3()(0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))(0||4()(0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))(0||5()(0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))(0||6()(0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))(0||7()))(0||Exceptions()(0||0(d|46188)())(0||1(d|46193)(0||0(s|08:00|f|12:00)()))))"
}

fn six_day_clndr() -> &'static str {
    "(0||CalendarData()(0||DaysOfWeek()(0||1()())(0||2()(0||0(s|08:00|f|17:00)()))(0||3()(0||0(s|08:00|f|17:00)()))(0||4()(0||0(s|08:00|f|17:00)()))(0||5()(0||0(s|08:00|f|17:00)()))(0||6()(0||0(s|08:00|f|17:00)()))(0||7()(0||0(s|08:00|f|17:00)()))))"
}

fn sample_construction_xer() -> String {
    format!(
        concat!(
            "ERMHDR\t22.12\t2026-06-01\tProjectManagement\tengineer\tPMDB\tTRY\n",
            "%T\tCURRTYPE\n",
            "%F\tcurr_id\tcurr_short_name\tcurr_symbol\n",
            "%R\t1\tTRY\t₺\n",
            "%R\t2\tUSD\t$\n",
            "%T\tUMEASURE\n",
            "%F\tunit_id\tunit_abbrev\tunit_name\n",
            "%R\t10\tm3\tCubic Meter\n",
            "%R\t11\thr\tHour\n",
            "%T\tCALENDAR\n",
            "%F\tclndr_id\tclndr_name\tclndr_type\tproj_id\tdefault_flag\tclndr_data\n",
            "%R\t50\tStandart 5 Gün (Çift Vardiya)\tCA_Base\t\tY\t{cal5}\n",
            "%R\t51\tSaha 6 Gün Beton\tCA_Project\t1000\tN\t{cal6}\n",
            "%T\tPROJECT\n",
            "%F\tproj_id\tproj_short_name\tproj_name\tplan_start_date\tplan_end_date\tlast_recalc_date\tclndr_id\tcurr_id\n",
            "%R\t1000\tKULE-A\tYıldırım Kule A Blok İnşaatı\t2026-06-01 08:00\t2026-07-01 17:00\t2026-06-01 08:00\t50\t1\n",
            "%T\tPROJWBS\n",
            "%F\twbs_id\tproj_id\twbs_short_name\twbs_name\tparent_wbs_id\tseq_num\tproj_node_flag\n",
            "%R\t200\t1000\tKULE\tAna Proje WBS\t\t1\tY\n",
            "%R\t201\t1000\tKABA\tKaba Yapı İşleri\t200\t2\tN\n",
            "%T\tTASK\n",
            "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\tcomplete_pct_type\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tphys_complete_pct\ttarget_start_date\ttarget_end_date\tearly_start_date\tearly_end_date\tlate_start_date\tlate_end_date\ttotal_float_hr_cnt\tfree_float_hr_cnt\tcstr_type\tcstr_date\n",
            "%R\t300\t1000\t201\t50\tM100\tİş Başlangıcı\tTT_Mile\tTK_Complete\tCP_Drtn\t0\t0\t100\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t0\t0\tCS_MSOB\t2026-06-01 08:00\n",
            "%R\t301\t1000\t201\t50\tA1010\tTemel Kazısı\tTT_Task\tTK_NotStart\tCP_Phys\t24\t24\t0\t2026-06-01 08:00\t2026-06-03 17:00\t2026-06-01 08:00\t2026-06-03 17:00\t2026-06-01 08:00\t2026-06-03 17:00\t0\t0\tCS_SNET\t2026-06-01 08:00\n",
            "%R\t302\t1000\t201\t51\tA1020\tTemel Betonu C30\tTT_Task\tTK_NotStart\tCP_Phys\t16.5\t16.5\t0\t2026-06-04 08:00\t2026-06-05 17:00\t2026-06-04 08:00\t2026-06-05 17:00\t2026-06-04 08:00\t2026-06-05 17:00\t0\t0\t\t\n",
            "%R\t303\t1000\t201\t50\tA1030\tKür ve Kontrol\tTT_Task\tTK_NotStart\tCP_Drtn\t16\t16\t0\t2026-06-05 08:00\t2026-06-08 17:00\t2026-06-05 08:00\t2026-06-08 17:00\t2026-06-05 08:00\t2026-06-08 17:00\t0\t0\tCS_ALAP\t\n",
            "%R\t304\t1000\t201\t50\tM200\tTemel Bitişi\tTT_FinMile\tTK_NotStart\tCP_Drtn\t0\t0\t0\t2026-06-08 17:00\t2026-06-08 17:00\t2026-06-08 17:00\t2026-06-08 17:00\t2026-06-08 17:00\t2026-06-08 17:00\t0\t0\tCS_FNLT\t2026-06-25 17:00\n",
            "%T\tTASKPRED\n",
            "%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_type\tlag_hr_cnt\n",
            "%R\t400\t301\t300\t1000\tPR_SS\t0\n",
            "%R\t401\t302\t301\t1000\tPR_FS\t8\n",
            "%R\t402\t303\t302\t1000\tPR_FF\t-4\n",
            "%R\t403\t304\t303\t1000\tPR_SF\t0\n",
            "%T\tRSRC\n",
            "%F\trsrc_id\trsrc_short_name\trsrc_name\trsrc_type\tunit_id\tcurr_id\tclndr_id\n",
            "%R\t600\tBETON-C30\tHazır Beton C30/37\tRT_Mat\t10\t1\t51\n",
            "%R\t601\tKAZI-EKIP\tHafriyat Ekibi\tRT_Labor\t11\t1\t50\n",
            "%T\tRSRCRATE\n",
            "%F\trsrc_rate_id\trsrc_id\tcost_per_qty\n",
            "%R\t700\t600\t3200\n",
            "%R\t701\t601\t450\n",
            "%T\tTASKRSRC\n",
            "%F\ttaskrsrc_id\ttask_id\trsrc_id\tproj_id\tcurr_id\ttarget_qty\tact_reg_qty\tremain_qty\ttarget_cost\tact_reg_cost\tremain_cost\n",
            "%R\t800\t302\t600\t1000\t1\t120\t0\t120\t384000\t0\t384000\n",
            "%R\t801\t301\t601\t1000\t1\t24\t\t24\t\t0\t\n",
            "%E\n"
        ),
        cal5 = five_day_split_clndr(),
        cal6 = six_day_clndr()
    )
}

#[test]
fn end_to_end_concrete_xer_mapping_audit_provenance_and_boundary_guarantees() {
    let raw = sample_construction_xer();
    let expected_sha = compute_xer_bytes_sha256(raw.as_bytes());
    let opts = XerReadOptions {
        compute_cpm_after_import: true,
        ..Default::default()
    };

    let result = read_and_map_xer_bytes(raw.as_bytes(), &opts).expect("valid XER reads cleanly");

    // 1. Audit & Provenance checks
    assert_eq!(result.audit.schema_version, XER_AUDIT_REPORT_SCHEMA_VERSION);
    assert_eq!(result.audit.source_sha256, expected_sha);
    assert!(
        result.audit.is_valid,
        "unexpected audit errors: {:?}",
        result.audit.issues
    );
    assert_eq!(
        result.audit.overall_status,
        XerAuditOverallStatus::PassedWithWarnings
    );
    assert_eq!(
        result.provenance.schema_version,
        XER_IMPORT_PROVENANCE_SCHEMA_VERSION
    );
    assert_eq!(result.provenance.source_sha256, expected_sha);
    assert_eq!(
        result.provenance.selected_p6_proj_id.as_deref(),
        Some("1000")
    );
    assert_eq!(
        result.provenance.selected_project_short_name.as_deref(),
        Some("KULE-A")
    );
    assert!(result
        .provenance
        .authority_boundary_note
        .contains("adapter_extensions"));

    // 2. Canonical model boundary: P6 early/late/float dates NEVER populate model.calculation_results!
    assert_eq!(result.model.calculation_results, None);
    assert_eq!(
        result.model.authority_status,
        ScheduleAuthorityStatus::ModelSchemaValidated
    );

    // 3. Separate optional M7.2 CPM calculation works independently into `recalculated_cpm`.
    assert!(result.recalculated_cpm.is_some());

    // 4. Calendar verification (5-day split with exceptions & 6-day calendar)
    assert_eq!(result.model.calendars.len(), 2);
    let cal5 = result
        .model
        .calendars
        .iter()
        .find(|c| c.calendar_id.as_str() == "P6-CAL-50")
        .unwrap();
    assert_eq!(
        cal5.default_working_week.days[&Weekday::Monday]
            .intervals
            .len(),
        2
    );
    assert!(!cal5.default_working_week.days[&Weekday::Saturday].is_working);
    assert_eq!(cal5.exceptions.len(), 2);

    let cal6 = result
        .model
        .calendars
        .iter()
        .find(|c| c.calendar_id.as_str() == "P6-CAL-51")
        .unwrap();
    assert!(cal6.default_working_week.days[&Weekday::Saturday].is_working);
    assert!(!cal6.default_working_week.days[&Weekday::Sunday].is_working);

    // 5. Activities & exact duration (16.5h = 59400s), types, constraints, and external reference notes
    assert_eq!(result.model.activities.len(), 5);
    let act_beton = result
        .model
        .activities
        .iter()
        .find(|a| a.activity_code == "A1020")
        .unwrap();
    assert_eq!(act_beton.activity_id.as_str(), "P6-ACT-302");
    assert_eq!(act_beton.original_duration.ticks(), 59_400);
    assert!(act_beton
        .source_provenance
        .as_ref()
        .unwrap()
        .external_reference_notes
        .iter()
        .any(|n| n.contains("P6 exported early_start_date")));
    assert!(act_beton.adapter_extensions["primavera_p6"].contains_key("p6_total_float_hr_cnt"));

    let act_m100 = result
        .model
        .activities
        .iter()
        .find(|a| a.activity_code == "M100")
        .unwrap();
    assert_eq!(act_m100.activity_type, ActivityType::StartMilestone);

    // 6. Dependencies (FS, SS, FF, SF + positive lag +8h = 28800s & negative lead -4h = -14400s)
    assert_eq!(result.model.dependencies.len(), 4);
    let find_dep = |id: &str| -> &Dependency {
        result
            .model
            .dependencies
            .iter()
            .find(|d| d.dependency_id.as_str() == id)
            .unwrap()
    };
    assert_eq!(
        find_dep("P6-DEP-400").relationship_type,
        RelationshipType::Ss
    );
    assert_eq!(
        find_dep("P6-DEP-401").relationship_type,
        RelationshipType::Fs
    );
    assert_eq!(find_dep("P6-DEP-401").lag.ticks(), 28_800);
    assert_eq!(
        find_dep("P6-DEP-402").relationship_type,
        RelationshipType::Ff
    );
    assert_eq!(find_dep("P6-DEP-402").lag.ticks(), -14_400);
    assert_eq!(
        find_dep("P6-DEP-403").relationship_type,
        RelationshipType::Sf
    );

    // 7. Unknown vs Explicit Zero cost preservation + M7.3 budget composition with no double counting
    let tr_beton = result
        .model
        .resource_assignments
        .iter()
        .find(|r| r.resource_assignment_id.as_str() == "P6-TR-800")
        .unwrap();
    assert!(matches!(tr_beton.actual_cost, CostAmount::Known(ref m) if m.amount.is_zero()));
    assert!(matches!(
        tr_beton.planned_cost,
        CostAmount::Known(ref m) if m.amount == ExactDecimal::parse("384000").unwrap()
    ));

    let tr_kazi = result
        .model
        .resource_assignments
        .iter()
        .find(|r| r.resource_assignment_id.as_str() == "P6-TR-801")
        .unwrap();
    assert!(tr_kazi.actual_quantity.is_none());
    assert!(tr_kazi.planned_cost.is_unknown());
    assert!(tr_kazi.actual_cost.is_known_zero());

    let (evals, _eval_diags) = evaluate_resource_assignments(
        &result.model.resources,
        &result.model.resource_assignments,
        ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
    )
    .expect("M7.3 resource assignment evaluation operates on imported XER model");
    let composed = compose_activity_costs(
        &result.model,
        &evals,
        CostCompositionPolicy::ResourceDetailTakesPrecedence,
        None,
    )
    .expect("M7.3 cost composition operates on imported XER model");
    let beton_cost = composed
        .activities
        .get(&act_beton.activity_id)
        .expect("beton activity composed");
    assert_eq!(
        beton_cost.planned.known_totals_by_currency[&result.model.project.base_currency],
        ExactDecimal::parse("384000").unwrap()
    );

    // 8. Determinism: identical input -> byte-identical report JSON & canonical model SHA-256
    let result_again = read_and_map_xer_bytes(raw.as_bytes(), &opts).unwrap();
    assert_eq!(
        result.model.canonical_sha256().unwrap(),
        result_again.model.canonical_sha256().unwrap()
    );
    assert_eq!(
        result.audit.canonical_report_sha256,
        result_again.audit.canonical_report_sha256
    );
    assert_eq!(
        result.audit.to_canonical_json().unwrap(),
        result_again.audit.to_canonical_json().unwrap()
    );
    assert!(result
        .audit
        .render_human_readable()
        .contains("Selected P6 ID : 1000"));
}

#[test]
fn column_reordering_does_not_alter_canonical_mapping() {
    let xer_order_a = concat!(
        "ERMHDR\t20.12\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_id\tcurr_short_name\n",
        "%R\t1\tUSD\n",
        "%T\tCALENDAR\n",
        "%F\tclndr_id\tclndr_name\tclndr_type\tclndr_data\n",
        "%R\t50\tBase5\tCA_Base\t(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))))\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tcurr_id\tclndr_id\n",
        "%R\t10\tPROJ-X\t1\t50\n",
        "%T\tTASK\n",
        "%F\ttask_id\tproj_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\tclndr_id\n",
        "%R\t101\t10\tT1\tFoundation\t16\t50\n",
        "%E\n"
    );

    let xer_order_b = concat!(
        "ERMHDR\t20.12\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_short_name\tcurr_id\n",
        "%R\tUSD\t1\n",
        "%T\tCALENDAR\n",
        "%F\tclndr_type\tclndr_data\tclndr_name\tclndr_id\n",
        "%R\tCA_Base\t(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))))\tBase5\t50\n",
        "%T\tPROJECT\n",
        "%F\tcurr_id\tclndr_id\tproj_short_name\tproj_id\n",
        "%R\t1\t50\tPROJ-X\t10\n",
        "%T\tTASK\n",
        "%F\tclndr_id\ttarget_drtn_hr_cnt\ttask_name\ttask_code\tproj_id\ttask_id\n",
        "%R\t50\t16\tFoundation\tT1\t10\t101\n",
        "%E\n"
    );

    let a = read_and_map_xer_bytes(xer_order_a.as_bytes(), &XerReadOptions::default()).unwrap();
    let b = read_and_map_xer_bytes(xer_order_b.as_bytes(), &XerReadOptions::default()).unwrap();

    assert_eq!(a.model.project.project_id, b.model.project.project_id);
    assert_eq!(a.model.activities[0].name, b.model.activities[0].name);
    assert_eq!(
        a.model.activities[0].original_duration,
        b.model.activities[0].original_duration
    );
    // Semantic entities equal (source_document_sha256 differs because raw column headers reordered).
    assert_eq!(
        a.model.activities[0].activity_code,
        b.model.activities[0].activity_code
    );
    assert_eq!(
        a.model.calendars[0].default_working_week,
        b.model.calendars[0].default_working_week
    );
}

#[test]
fn multi_project_selection_and_cross_project_link_audit() {
    let multi = concat!(
        "ERMHDR\t20.12\n",
        "%T\tCALENDAR\n",
        "%F\tclndr_id\tclndr_name\tclndr_type\tclndr_data\n",
        "%R\t1\tC5\tCA_Base\t(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))))\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tclndr_id\n",
        "%R\t10\tPROJ-A\t1\n",
        "%R\t20\tPROJ-B\t1\n",
        "%T\tPROJWBS\n",
        "%F\twbs_id\tproj_id\twbs_short_name\twbs_name\n",
        "%R\t100\t10\tW-A\tWBS A\n",
        "%R\t200\t20\tW-B\tWBS B\n",
        "%T\tTASK\n",
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\n",
        "%R\t1001\t10\t100\t1\tA1\tAct A1\t8\n",
        "%R\t2001\t20\t200\t1\tB1\tAct B1\t8\n",
        "%T\tTASKPRED\n",
        "%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_type\tlag_hr_cnt\n",
        "%R\t9001\t1001\t2001\t10\tPR_FS\t0\n",
        "%E\n"
    );

    // 1. Ambiguous without selected_project_id
    assert!(matches!(
        read_and_map_xer_bytes(multi.as_bytes(), &XerReadOptions::default()),
        Err(XerReadError::Mapping(
            XerMappingError::AmbiguousMultiProject { .. }
        ))
    ));
    let doc = parse_xer_bytes(multi.as_bytes(), &XerReadOptions::default()).unwrap();
    let raw_audit = audit_xer_document(&doc, None);
    assert!(!raw_audit.is_valid);
    assert!(raw_audit
        .issues
        .iter()
        .any(|i| i.code == "XER_MULTI_PROJECT_SELECTION_REQUIRED"));

    // 2. Non-existent selected_project_id
    let missing_sel = XerReadOptions {
        selected_project_id: Some("999".to_string()),
        ..Default::default()
    };
    assert!(matches!(
        read_and_map_xer_bytes(multi.as_bytes(), &missing_sel),
        Err(XerReadError::Mapping(
            XerMappingError::SelectedProjectNotFound { .. }
        ))
    ));

    // 3. Explicit selection of proj_id=10 detects cross-project link cleanly and scopes WBS/tasks
    let sel_a = XerReadOptions {
        selected_project_id: Some("10".to_string()),
        ..Default::default()
    };
    let mapped_a = read_and_map_xer_bytes(multi.as_bytes(), &sel_a).unwrap();
    assert_eq!(mapped_a.model.activities.len(), 1);
    assert_eq!(mapped_a.model.activities[0].activity_code, "A1");
    assert_eq!(mapped_a.model.dependencies.len(), 0); // cross-project edge not silently internalized
    assert!(!mapped_a.audit.is_valid);
    assert!(mapped_a
        .audit
        .issues
        .iter()
        .any(|i| i.code == "XER_CROSS_PROJECT_DEPENDENCY"));
}

#[test]
fn relational_integrity_calendar_corruption_cycles_and_duplicate_codes_audited() {
    // Tests: missing calendar data (never guessed 8h/day), duplicate task_code without losing distinct task_id,
    // orphan wbs_id, orphan dependency task, self-loop, 2-node cycle, negative duration & negative cost.
    let corrupted = concat!(
        "ERMHDR\t20.12\n",
        "%T\tCALENDAR\n",
        "%F\tclndr_id\tclndr_name\tclndr_type\tclndr_data\n",
        "%R\t1\tEmpty Calendar\tCA_Base\t\n",
        "%R\t2\tBad Sexp\tCA_Base\t(0||Broken(\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tclndr_id\n",
        "%R\t1\tAUDIT-TEST\t1\n",
        "%T\tPROJWBS\n",
        "%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\n",
        "%R\t10\t1\t9999\tW1\tOrphan WBS\n",
        "%T\tTASK\n",
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\n",
        "%R\t101\t1\t7777\t8888\tDUP\tFirst Dup\t8\n",
        "%R\t102\t1\t10\t1\tDUP\tSecond Dup\t-5\n",
        "%T\tTASKPRED\n",
        "%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_type\tlag_hr_cnt\n",
        "%R\t500\t101\t102\t1\tPR_FS\t0\n",
        "%R\t501\t102\t101\t1\tPR_FS\t0\n",
        "%R\t502\t101\t101\t1\tPR_FS\t0\n",
        "%R\t503\t101\t99999\t1\tPR_FS\t0\n",
        "%T\tRSRC\n",
        "%F\trsrc_id\trsrc_short_name\trsrc_name\trsrc_type\n",
        "%R\t1\tR1\tRes1\tRT_Labor\n",
        "%T\tTASKRSRC\n",
        "%F\ttaskrsrc_id\ttask_id\trsrc_id\tproj_id\ttarget_cost\n",
        "%R\t700\t101\t999\t1\t-100\n",
        "%E\n"
    );

    let opts = XerReadOptions {
        parse_mode: XerParseMode::Diagnostic,
        ..Default::default()
    };
    let mapped = read_and_map_xer_bytes(corrupted.as_bytes(), &opts).unwrap();
    let codes: Vec<&str> = mapped
        .audit
        .issues
        .iter()
        .map(|i| i.code.as_str())
        .collect();

    // Missing/unparseable calendars NEVER default to 8h/day working week.
    for cal in &mapped.model.calendars {
        assert!(!cal.default_working_week.days[&Weekday::Monday].is_working);
    }
    assert!(codes.contains(&"XER_CALENDAR_DATA_MISSING"));
    assert!(codes.contains(&"XER_CALENDAR_DATA_UNPARSEABLE"));

    // Distinct ActivityId kept even with duplicate task_code
    assert_eq!(mapped.model.activities.len(), 2);
    assert_eq!(
        mapped.model.activities[0].activity_id.as_str(),
        "P6-ACT-101"
    );
    assert_eq!(
        mapped.model.activities[1].activity_id.as_str(),
        "P6-ACT-102"
    );
    assert!(codes.contains(&"XER_DUPLICATE_TASK_CODE"));

    // Relational & value integrity flags
    assert!(!mapped.audit.is_valid);
    assert!(codes.contains(&"XER_ORPHAN_WBS_PARENT"));
    assert!(codes.contains(&"XER_ORPHAN_TASK_WBS"));
    assert!(codes.contains(&"XER_ORPHAN_TASK_CALENDAR"));
    assert!(codes.contains(&"XER_NEGATIVE_DURATION"));
    assert!(codes.contains(&"XER_DEPENDENCY_CYCLE"));
    assert!(codes.contains(&"XER_SELF_LOOP_DEPENDENCY"));
    assert!(codes.contains(&"XER_ORPHAN_DEPENDENCY_TASK"));
    assert!(codes.contains(&"XER_ORPHAN_ASSIGNMENT_RESOURCE"));
    assert!(codes.contains(&"XER_NEGATIVE_COST"));

    // Missing PROJECT table caught cleanly by inspect_and_audit_xer_bytes
    let no_proj = "ERMHDR\t20.12\n%T\tTASK\n%F\ttask_id\n%R\t1\n%E\n";
    let (_doc, audit_no_proj) =
        inspect_and_audit_xer_bytes(no_proj.as_bytes(), &XerReadOptions::default()).unwrap();
    assert_eq!(audit_no_proj.overall_status, XerAuditOverallStatus::Fatal);
    assert!(audit_no_proj
        .issues
        .iter()
        .any(|i| i.code == "XER_MISSING_PROJECT_TABLE"));
}
