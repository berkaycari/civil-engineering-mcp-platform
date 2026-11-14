//! M7.8 Live Primavera P6 Interoperability, Cross-Format Round-Trip & Deterministic Reproducibility Tests.
//!
//! Focuses on:
//! - Genuine Primavera P6 `.xer` format conventions (`15.2`, `23.12`, `25.12`: 9-token `ERMHDR`,
//!   `PROJWBS` project root `proj_node_flag=Y` external EPS parent references, multi-currency
//!   `CURRTYPE.base_exch_rate` + `RSRC.curr_id`, split-shift S-expression calendars, `PROJCOST`,
//!   all dependency types and constraints).
//! - Non-destructive read-only smoke verification against genuine P6 `.xer` exports when present on
//!   the local operator workstation (skipped cleanly on CI hosts lacking private local `.xer` files).
//! - P6 `25.12` XER & PMXML cross-format equivalence, CPM round-trip fidelity, byte-for-byte
//!   deterministic reproducibility, and strict certification gating (never claiming `ImportReady`
//!   without verified P6 checksum / authoritative Oracle XSD).

use cemp_primavera::{
    build_synthetic_test_xer_template, compute_xer_bytes_sha256, export_schedule_model_to_pmxml,
    export_schedule_model_to_xer, parse_xer_bytes, read_and_map_xer_bytes, CompatibilityGatePolicy,
    ExportArtifactCertification, ExportAuthorizationPolicy, ExportExecutionMetadata,
    P6ChecksumStatus, PmxmlExportError, PmxmlExportOptions, PmxmlSchemaSource, PrimaveraExportMode,
    PrimaveraExportVersion, ReservedP6Ids, XerAuditSeverity, XerEncoding, XerExportError,
    XerExportOptions, XerParseMode, XerReadOptions, XerSecurityLimits,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate, CalendarException,
    CalendarExceptionKind, CalendarId, CalendarType, ConstraintId, ConstraintScope,
    ConstraintStrength, ConstraintType, CostAmount, CurrencyCode, Dependency, DependencyId,
    ExactDecimal, ExtensionMap, HumanReviewId, HumanReviewRecord, LagCalendarBasis,
    LocalCalendarDateTime, Money, PercentComplete, PercentCompleteType, Project, ProjectId,
    RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType,
    ResourceUnit, ReviewDecision, ReviewerId, ReviewerIdentity, ScheduleAuthorityStatus,
    ScheduleConstraint, ScheduleDateTime, ScheduleDuration, ScheduleEngine, ScheduleMode,
    ScheduleModel, SignedDuration, SourceProvenance, TimeOfDay, TimeZoneId, TimestampUtc,
    WbsElement, WbsId, WorkingInterval, WorkingWeek, HUMAN_REVIEW_SCHEMA_VERSION,
};
use chrono::{NaiveDate, NaiveTime};
use std::collections::BTreeMap;
use std::path::Path;

fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> ScheduleDateTime {
    let nd = NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let nt = NaiveTime::from_hms_opt(h, min, 0).unwrap();
    ScheduleDateTime::LocalDateTime {
        date_time: LocalCalendarDateTime(nd.and_time(nt)),
        time_zone: Some(TimeZoneId::utc()),
    }
}

fn tod(h: u8, m: u8) -> TimeOfDay {
    TimeOfDay::new(h, m, 0).unwrap()
}

fn build_genuine_style_p6_xer(version: &str, er_currency: &str) -> String {
    format!(
        "ERMHDR\t{version}\t2026-11-02\tProject\tadmin\tadmin\tdbxDatabaseNoName\tProject Management\t{er_currency}\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tdecimal_digit_cnt\tcurr_symbol\tdecimal_symbol\tdigit_group_symbol\tpos_curr_fmt_type\tneg_curr_fmt_type\tcurr_type\tcurr_short_name\tgroup_digit_cnt\tbase_exch_rate\n\
%R\t1\t2\t$\t.\t,\t#1.1\t(#1.1)\tUS Dollar\tUSD\t3\t1\n\
%R\t2\t2\t€\t.\t,\t#1.1\t(#1.1)\tEuro\tEUR\t3\t0.85\n\
%T\tUMEASURE\n\
%F\tunit_id\tunit_abbrev\tunit_name\n\
%R\t10\thr\tHour\n\
%R\t11\tm3\tCubic Meter\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\torig_proj_id\tclndr_id\tcurr_id\tplan_start_date\tplan_end_date\tlast_recalc_date\tdef_complete_pct_type\tlast_checksum\n\
%R\t501\tP6-OFIS-M78\t501\t701\t2\t2026-06-01 08:00\t2026-06-03 17:00\t2026-06-01 08:00\tCP_Drtn\t\n\
%T\tCALENDAR\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tproj_id\tbase_clndr_id\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\tclndr_data\n\
%R\t701\tY\tStandard 5d Split\t\t\tCA_Base\t8\t40\t172\t2000\t(0||CalendarData()((0||DaysOfWeek()((0||1())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||3()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||4()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||5()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||6()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7())))(0||Exceptions()((0||0|d|46188())))))\n\
%T\tPROJWBS\n\
%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\tproj_node_flag\tstatus_code\n\
%R\t8001\t501\t10136\tOFIS\tOffice Building Root\t1\tY\tWS_Open\n\
%R\t8002\t501\t8001\tSUB\tSubstructure Package\t2\tN\tWS_Open\n\
%T\tRSRC\n\
%F\trsrc_id\tparent_rsrc_id\tclndr_id\trsrc_short_name\trsrc_name\trsrc_type\tunit_id\tcurr_id\tlast_checksum\n\
%R\t900\t\t701\tRES-GRP\tAll Project Resources\tRT_Labor\t10\t1\t\n\
%R\t901\t900\t701\tCREW-A\tExcavation Crew A\tRT_Labor\t10\t1\t\n\
%T\tRSRCRATE\n\
%F\trsrc_rate_id\trsrc_id\tmax_qty_per_hr\tcost_per_qty\tstart_date\n\
%R\t951\t901\t1\t50.00\t2026-06-01 00:00\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\tcomplete_pct_type\tphys_complete_pct\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\ttarget_start_date\ttarget_end_date\tearly_start_date\tearly_end_date\tlate_start_date\tlate_end_date\ttotal_float_hr_cnt\tfree_float_hr_cnt\tcstr_type\tcstr_date\n\
%R\t1001\t501\t8002\t701\tM01\tNotice to Proceed\tTT_Mile\tTK_NotStart\tCP_Drtn\t0\t0\t0\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t2026-06-01 08:00\t0\t0\t\t\n\
%R\t1002\t501\t8002\t701\tA10\tSite Excavation\tTT_Task\tTK_NotStart\tCP_Drtn\t0\t16\t16\t2026-06-01 08:00\t2026-06-02 17:00\t2026-06-01 08:00\t2026-06-02 17:00\t2026-06-01 08:00\t2026-06-02 17:00\t0\t0\t\t\n\
%R\t1003\t501\t8002\t701\tA20\tLean Concrete\tTT_Task\tTK_NotStart\tCP_Drtn\t0\t8\t8\t2026-06-03 08:00\t2026-06-03 17:00\t2026-06-03 08:00\t2026-06-03 17:00\t2026-06-03 08:00\t2026-06-03 17:00\t0\t0\tCS_MSO\t2026-06-03 08:00\n\
%R\t1004\t501\t8002\t701\tM02\tFoundation Ready\tTT_FinMile\tTK_NotStart\tCP_Drtn\t0\t0\t0\t2026-06-03 17:00\t2026-06-03 17:00\t2026-06-03 17:00\t2026-06-03 17:00\t2026-06-03 17:00\t2026-06-03 17:00\t0\t0\t\t\n\
%T\tTASKPRED\n\
%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_proj_id\tpred_type\tlag_hr_cnt\n\
%R\t2001\t1002\t1001\t501\t501\tPR_FS\t0\n\
%R\t2002\t1003\t1002\t501\t501\tPR_FS\t0\n\
%R\t2003\t1004\t1003\t501\t501\tPR_FS\t0\n\
%T\tTASKRSRC\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\ttarget_qty\tremain_qty\tact_reg_qty\ttarget_cost\tremain_cost\tact_reg_cost\n\
%R\t3001\t1002\t501\t901\t16\t16\t0\t800.00\t800.00\t0.00\n\
%T\tPROJCOST\n\
%F\tcost_item_id\tproj_id\twbs_id\tcost_name\ttarget_cost\n\
%R\t4001\t501\t8002\tMobilization Lump Sum\t2500.00\n\
%E\n"
    )
}

#[test]
fn genuine_p6_23_12_and_25_12_xer_conventions_parse_audit_map_and_recalculate_cpm() {
    for (version, expected_hdr_curr) in [("23.12", "EUR"), ("25.12", "USD")] {
        let xer_text = build_genuine_style_p6_xer(version, expected_hdr_curr);
        let opts = XerReadOptions {
            encoding: XerEncoding::Auto,
            parse_mode: XerParseMode::Strict,
            limits: XerSecurityLimits::default(),
            selected_project_id: None,
            compute_cpm_after_import: true,
            imported_at: Some(TimestampUtc::from_ymd_hms(2026, 11, 14, 12, 0, 0).unwrap()),
        };

        let result = read_and_map_xer_bytes(xer_text.as_bytes(), &opts)
            .unwrap_or_else(|e| panic!("XER {version} should parse and map cleanly: {e}"));

        // 1. 9-token ERMHDR extracts genuine P6 version & trailing currency cleanly.
        assert_eq!(result.document.header.version, version);
        assert_eq!(
            result.document.header.currency_code.as_deref(),
            Some(expected_hdr_curr)
        );
        assert_eq!(
            result.document.header.database_name.as_deref(),
            Some("dbxDatabaseNoName")
        );
        assert_eq!(
            result.document.header.application.as_deref(),
            Some("Project Management")
        );

        // 2. External EPS parent on proj_node_flag=Y root WBS becomes Info + root WbsElement.
        assert!(
            result.audit.is_valid,
            "Audit issues for {version}: {:?}",
            result.audit.issues
        );
        assert_eq!(result.audit.counts.error, 0);
        assert_eq!(result.audit.counts.fatal, 0);
        assert!(result.audit.issues.iter().any(
            |i| i.code == "XER_PROJECT_ROOT_EPS_PARENT" && i.severity == XerAuditSeverity::Info
        ));
        assert!(!result
            .audit
            .issues
            .iter()
            .any(|i| i.code == "XER_CURRENCY_UNSPECIFIED"));

        let root_wbs = result
            .model
            .wbs
            .iter()
            .find(|w| w.wbs_code == "OFIS")
            .expect("root WBS mapped");
        assert!(root_wbs.parent_wbs_id.is_none());
        assert_eq!(
            root_wbs
                .adapter_extensions
                .get("primavera_p6")
                .and_then(|m| m.get("p6_eps_parent_wbs_id"))
                .and_then(|v| v.as_str()),
            Some("10136")
        );

        // 3. Unsupported P6 tables (PROJCOST) preserved losslessly in raw document & provenance.
        assert!(result.document.table("PROJCOST").is_some());
        assert_eq!(result.provenance.table_row_counts.get("PROJCOST"), Some(&1));

        // 4. Multi-currency CURRTYPE.base_exch_rate (USD RSRC vs EUR project) produces valid ExchangeRateRecord.
        assert_eq!(result.model.project.base_currency.as_str(), "EUR");
        assert!(
            result
                .model
                .exchange_rates
                .iter()
                .any(|fx| fx.source_currency.as_str() == "USD"
                    && fx.target_currency.as_str() == "EUR"
                    && fx.rate == ExactDecimal::parse("0.85").unwrap()),
            "Expected USD->EUR FX rate from CURRTYPE.base_exch_rate, got: {:?}",
            result.model.exchange_rates
        );

        // 5. Validation passes cleanly and CEMP recalculates CPM separately from P6 columns.
        let val = result.model.validate();
        assert!(
            val.is_valid,
            "Canonical validation failed: {:?}",
            val.issues
        );
        assert!(result.model.calculation_results.is_none());
        let cpm = result
            .recalculated_cpm
            .as_ref()
            .expect("CEMP CPM recalculated separately");
        assert!(!cpm.result.critical_paths.is_empty());
        assert_eq!(
            cpm.result.critical_paths[0].total_duration.ticks(),
            24 * 3600
        );
    }
}

#[test]
fn local_genuine_p6_xer_files_smoke_verification_when_present() {
    let candidate_files = [
        r"C:\Users\Berkay\Downloads\ARR19-SOL_S0_P6.xer",
        r"C:\Users\Berkay\Downloads\OFIS-KEY_P6_2026-11-02.xer",
        r"C:\Users\Berkay\Downloads\CE491_W04_OFIS_Cozum_v1.0.xer",
        r"C:\Users\Berkay\Desktop\Primavera\Berkay-Carı-23050411020-Quiz-OFIS.xer",
        r"C:\Users\Berkay\Desktop\Primavera\CE491_W02_23050411020_CARI_v01.xer",
        r"C:\Users\Berkay\Desktop\Primavera\CE491_W03_23050411020_CARI_v01.xer",
    ];

    let existing: Vec<&str> = candidate_files
        .iter()
        .copied()
        .filter(|p| Path::new(p).exists())
        .collect();

    if existing.is_empty() {
        // CI runners (Linux/macOS/clean Windows) do not host user-owned P6 .xer exports.
        return;
    }

    for path in existing {
        let bytes = std::fs::read(path).expect("read genuine P6 .xer file read-only");
        let mut opts = XerReadOptions {
            encoding: XerEncoding::Auto,
            parse_mode: XerParseMode::Strict,
            limits: XerSecurityLimits::default(),
            selected_project_id: None,
            compute_cpm_after_import: true,
            imported_at: None,
        };

        let doc = match parse_xer_bytes(&bytes, &opts) {
            Ok(doc) => doc,
            Err(cemp_primavera::XerParseError::Encoding(
                cemp_primavera::XerEncodingError::InvalidOrAmbiguousUtf8 { .. },
            )) => {
                // Legacy P6 Windows exports without BOM can use ANSI CP1252/CP1254 bytes;
                // M7.5 intentionally requires explicit `XerEncoding::Windows1252` opt-in.
                opts.encoding = XerEncoding::Windows1252;
                parse_xer_bytes(&bytes, &opts).unwrap_or_else(|e| {
                    panic!("Genuine P6 XER '{path}' failed Windows1252 parse_xer_bytes: {e}")
                })
            }
            Err(e) => panic!("Genuine P6 XER '{path}' failed parse_xer_bytes: {e}"),
        };
        assert!(
            doc.header.currency_code.is_some(),
            "Genuine P6 XER '{path}' should have non-empty ERMHDR currency_code"
        );

        let mapped = read_and_map_xer_bytes(&bytes, &opts).unwrap_or_else(|e| {
            panic!("Genuine P6 XER '{path}' failed read_and_map_xer_bytes: {e}")
        });
        eprintln!(
            "REAL P6 XER OK: path={path} version={} currency={:?} encoding={:?} projects={} wbs={} tasks={} is_valid={} issues={:?}",
            doc.header.version,
            doc.header.currency_code,
            doc.detected_encoding,
            mapped.model.project.project_code,
            mapped.model.wbs.len(),
            mapped.model.activities.len(),
            mapped.audit.is_valid,
            mapped.audit.issues.iter().map(|i| format!("{:?}:{}", i.severity, i.code)).collect::<Vec<_>>(),
        );
        assert!(
            mapped.audit.is_valid,
            "Genuine P6 XER '{path}' had blocking/error audit issues: {:?}",
            mapped.audit.issues
        );
        let val = mapped.model.validate();
        assert!(
            val.is_valid,
            "Genuine P6 XER '{path}' failed canonical validation: {:?}",
            val.issues
        );
        assert!(
            mapped.recalculated_cpm.is_some(),
            "Genuine P6 XER '{path}' did not produce recalculated_cpm"
        );
        assert!(
            mapped.model.calculation_results.is_none(),
            "Imported P6 CPM dates must never populate model.calculation_results"
        );
    }
}

fn build_m78_approved_model() -> (ScheduleModel, HumanReviewRecord) {
    let proj_id = ProjectId::new("PRJ-M78-RT").unwrap();
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let wbs_root = WbsId::new("WBS-ROOT").unwrap();
    let wbs_pkg = WbsId::new("WBS-PKG").unwrap();
    let eur = CurrencyCode::new("EUR").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "M78-RT".to_string(),
        name: "M7.8 Interoperability Round-Trip Schedule".to_string(),
        description: Some("Cross-format P6 25.12 round-trip verification".to_string()),
        project_start: Some(dt(2026, 7, 6, 8, 0)),
        planned_project_finish: Some(dt(2026, 7, 15, 17, 0)),
        data_date: Some(dt(2026, 7, 6, 8, 0)),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: eur.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: ExtensionMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5x8 Split".to_string(),
        calendar_type: CalendarType::Global,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![
            WorkingInterval::new(tod(8, 0), tod(12, 0)),
            WorkingInterval::new(tod(13, 0), tod(17, 0)),
        ]),
        holidays: Vec::new(),
        exceptions: vec![CalendarException {
            start_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 7, 9).unwrap()),
            end_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 7, 9).unwrap()),
            kind: CalendarExceptionKind::NonWorking,
            intervals: Vec::new(),
            reason: Some("Site Holiday".to_string()),
        }],
        time_zone: TimeZoneId::utc(),
        adapter_extensions: ExtensionMap::new(),
    };

    let wbs = vec![
        WbsElement {
            wbs_id: wbs_root.clone(),
            project_id: proj_id.clone(),
            wbs_code: "ROOT".to_string(),
            name: "Project Root".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: ExtensionMap::new(),
        },
        WbsElement {
            wbs_id: wbs_pkg.clone(),
            project_id: proj_id.clone(),
            wbs_code: "CIVIL".to_string(),
            name: "Civil Works".to_string(),
            parent_wbs_id: Some(wbs_root),
            display_order: 2,
            description: None,
            adapter_extensions: ExtensionMap::new(),
        },
    ];

    let a1 = ActivityId::new("ACT-100").unwrap();
    let a2 = ActivityId::new("ACT-200").unwrap();
    let a3 = ActivityId::new("ACT-300").unwrap();
    let a4 = ActivityId::new("ACT-400").unwrap();
    let unknown = || CostAmount::unknown_with_reason("Carried on TASKRSRC");

    let activities = vec![
        Activity {
            activity_id: a1.clone(),
            project_id: proj_id.clone(),
            activity_code: "C100".to_string(),
            name: "Mobilization Milestone".to_string(),
            description: None,
            wbs_id: Some(wbs_pkg.clone()),
            activity_type: ActivityType::StartMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: Some(ScheduleDuration::ZERO),
            actual_duration: None,
            planned_start: Some(dt(2026, 7, 6, 8, 0)),
            planned_finish: Some(dt(2026, 7, 6, 8, 0)),
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete(ExactDecimal::ZERO)),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: ExtensionMap::new(),
        },
        Activity {
            activity_id: a2.clone(),
            project_id: proj_id.clone(),
            activity_code: "C200".to_string(),
            name: "Footing Excavation".to_string(),
            description: None,
            wbs_id: Some(wbs_pkg.clone()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: ExtensionMap::new(),
        },
        Activity {
            activity_id: a3.clone(),
            project_id: proj_id.clone(),
            activity_code: "C300".to_string(),
            name: "Reinforcement & Formwork".to_string(),
            description: None,
            wbs_id: Some(wbs_pkg.clone()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(24).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(24).unwrap()),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Physical,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: ExtensionMap::new(),
        },
        Activity {
            activity_id: a4.clone(),
            project_id: proj_id.clone(),
            activity_code: "C400".to_string(),
            name: "Substructure Finish".to_string(),
            description: None,
            wbs_id: Some(wbs_pkg),
            activity_type: ActivityType::FinishMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: Some(ScheduleDuration::ZERO),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: ExtensionMap::new(),
        },
    ];

    let dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("D1").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a1,
            successor_activity_id: a2.clone(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D2").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a2.clone(),
            successor_activity_id: a3.clone(),
            relationship_type: RelationshipType::Ss,
            lag: SignedDuration::from_hours(8).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D3").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a3.clone(),
            successor_activity_id: a4,
            relationship_type: RelationshipType::Ff,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::new(),
        },
    ];

    let rsrc_id = ResourceId::new("RES-CREW").unwrap();
    let resources = vec![Resource {
        resource_id: rsrc_id.clone(),
        project_id: proj_id.clone(),
        resource_code: "CREW".to_string(),
        name: "Structural Crew".to_string(),
        description: None,
        resource_type: ResourceType::Labor,
        unit_of_measure: ResourceUnit::Hours,
        default_calendar_id: None,
        default_currency: Some(eur.clone()),
        unit_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(75), eur.clone())),
        adapter_extensions: ExtensionMap::new(),
    }];

    let resource_assignments = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("RA-1").unwrap(),
        project_id: proj_id.clone(),
        activity_id: a3,
        resource_id: rsrc_id,
        cost_account_id: None,
        unit_of_measure: ResourceUnit::Hours,
        planned_quantity: Some(ExactDecimal::from_i64(24)),
        actual_quantity: Some(ExactDecimal::ZERO),
        remaining_quantity: Some(ExactDecimal::from_i64(24)),
        planned_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1800), eur.clone())),
        actual_cost: CostAmount::known_zero(eur.clone()),
        remaining_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1800), eur)),
        adapter_extensions: ExtensionMap::new(),
    }];

    let constraints = vec![ScheduleConstraint {
        constraint_id: ConstraintId::new("CON-1").unwrap(),
        project_id: proj_id.clone(),
        scope: ConstraintScope::Activity(a2),
        constraint_type: ConstraintType::StartOnOrAfter,
        strength: ConstraintStrength::PreferredTarget,
        constraint_date: Some(dt(2026, 7, 6, 8, 0)),
        description: None,
        source: Some("m78_test".to_string()),
        metadata: BTreeMap::new(),
    }];

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = vec![cal];
    model.activities = activities;
    model.dependencies = dependencies;
    model.resources = resources;
    model.resource_assignments = resource_assignments;
    model.constraints = constraints;
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    model.revision.schedule_revision = 4;
    let model_sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(model_sha.clone());
    model.validate_strict().unwrap();

    let review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-M78-01").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("reviewer-m78").unwrap(),
            display_name: "Lead Scheduler".to_string(),
            role: Some("Project Controls".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 7, 6, 9, 0, 0).unwrap(),
        decision_rationale: Some("Approved for M7.8 cross-format round-trip".to_string()),
        review_policy_version: "cemp.review_policy.v1".to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: model_sha,
        bound_project_id: proj_id,
        bound_schedule_revision: 4,
        field_decisions: Vec::new(),
    };

    (model, review)
}

#[test]
fn p6_25_12_xer_and_pmxml_cross_format_consistency_and_round_trip() {
    let (model, review) = build_m78_approved_model();
    let baseline_cpm = ScheduleEngine::calculate(&model).expect("baseline CPM succeeds");

    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R25_12);
    let xer_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::RequireHumanReview,
        template: Some(tpl),
        ..Default::default()
    };
    let pmxml_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::RequireHumanReview,
        reserved_ids: ReservedP6Ids {
            template_currency_ids: BTreeMap::from([
                ("USD".into(), 1),
                ("EUR".into(), 2),
                ("TRY".into(), 3),
            ]),
            template_unit_ids: BTreeMap::from([("hr".into(), 10), ("day".into(), 11)]),
            reserved_by_table: BTreeMap::from([
                ("CURRTYPE".into(), [1, 2, 3].into_iter().collect()),
                (
                    "UMEASURE".into(),
                    [10, 11, 12, 13, 14, 15, 16].into_iter().collect(),
                ),
            ]),
        },
        ..Default::default()
    };

    let xer_res = export_schedule_model_to_xer(&model, &xer_opts, None, Some(&review))
        .expect("25.12 XER export succeeds");
    let pmxml_res = export_schedule_model_to_pmxml(&model, &pmxml_opts, None, Some(&review))
        .expect("25.12 PMXML export succeeds");

    // 1. Version 25.12 markers in both formats.
    assert!(xer_res.text_utf8.starts_with("ERMHDR\t25.12\t"));
    assert!(pmxml_res
        .text_utf8
        .contains("http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects"));

    // 2. Cross-format canonical consistency (counts, ID mapping, source/review digests).
    assert_eq!(
        xer_res.manifest.entity_counts,
        pmxml_res.manifest.entity_counts
    );
    assert_eq!(
        xer_res.manifest.id_mapping.entries,
        pmxml_res.manifest.id_mapping.entries
    );
    assert_eq!(
        xer_res.manifest.source_model_sha256,
        pmxml_res.manifest.source_model_sha256
    );
    assert_eq!(
        xer_res.manifest.human_review_sha256,
        pmxml_res.manifest.human_review_sha256
    );
    assert_eq!(
        xer_res.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );
    assert_eq!(
        pmxml_res.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );

    // 3. Re-import exported XER and verify CPM round-trip invariance!
    let read_opts = XerReadOptions {
        encoding: XerEncoding::Utf8,
        parse_mode: XerParseMode::Strict,
        limits: XerSecurityLimits::default(),
        selected_project_id: None,
        compute_cpm_after_import: true,
        imported_at: None,
    };
    let rt = read_and_map_xer_bytes(&xer_res.bytes, &read_opts).expect("re-import exported XER");
    assert!(rt.audit.is_valid);
    assert_eq!(rt.model.wbs.len(), model.wbs.len());
    assert_eq!(rt.model.calendars.len(), model.calendars.len());
    assert_eq!(rt.model.activities.len(), model.activities.len());
    assert_eq!(rt.model.dependencies.len(), model.dependencies.len());
    assert_eq!(
        rt.model.resource_assignments.len(),
        model.resource_assignments.len()
    );

    let rt_cpm = rt
        .recalculated_cpm
        .expect("recalculated CPM must succeed after XER round-trip");
    assert_eq!(
        rt_cpm.result.metadata.calculated_project_start,
        baseline_cpm.result.metadata.calculated_project_start
    );
    assert_eq!(
        rt_cpm.result.metadata.calculated_project_finish,
        baseline_cpm.result.metadata.calculated_project_finish
    );

    // Compare per-activity total float & early start by activity_code across round-trip.
    let src_code_by_id: BTreeMap<_, _> = model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a.activity_code.clone()))
        .collect();
    let rt_code_by_id: BTreeMap<_, _> = rt
        .model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a.activity_code.clone()))
        .collect();

    let src_res_by_code: BTreeMap<_, _> = baseline_cpm
        .result
        .activity_results
        .values()
        .map(|r| (src_code_by_id[&r.activity_id].clone(), r))
        .collect();
    let rt_res_by_code: BTreeMap<_, _> = rt_cpm
        .result
        .activity_results
        .values()
        .map(|r| (rt_code_by_id[&r.activity_id].clone(), r))
        .collect();

    for (code, src_r) in &src_res_by_code {
        let rt_r = rt_res_by_code
            .get(code)
            .unwrap_or_else(|| panic!("Missing round-tripped activity code '{code}'"));
        assert_eq!(rt_r.early_start, src_r.early_start, "ES drift on {code}");
        assert_eq!(rt_r.early_finish, src_r.early_finish, "EF drift on {code}");
        assert_eq!(rt_r.total_float, src_r.total_float, "TF drift on {code}");
        assert_eq!(
            rt_r.is_critical, src_r.is_critical,
            "Critical flag drift on {code}"
        );
    }
}

#[test]
fn deterministic_reproducibility_and_truthful_certification_gates() {
    let (model, review) = build_m78_approved_model();
    let ts1 = TimestampUtc::from_ymd_hms(2026, 11, 14, 10, 0, 0).unwrap();
    let ts2 = TimestampUtc::from_ymd_hms(2026, 11, 14, 15, 30, 0).unwrap();

    // 1. Deterministic byte-for-byte & manifest hash reproducibility across different execution timestamps.
    let xer_opts_1 = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::RequireHumanReview,
        template: Some(build_synthetic_test_xer_template(
            &PrimaveraExportVersion::P6R25_12,
        )),
        execution_metadata: ExportExecutionMetadata {
            exported_at: Some(ts1),
        },
        ..Default::default()
    };
    let mut xer_opts_2 = xer_opts_1.clone();
    xer_opts_2.execution_metadata = ExportExecutionMetadata {
        exported_at: Some(ts2),
    };

    let xer_1 = export_schedule_model_to_xer(&model, &xer_opts_1, None, Some(&review)).unwrap();
    let xer_2 = export_schedule_model_to_xer(&model, &xer_opts_2, None, Some(&review)).unwrap();
    assert_eq!(xer_1.bytes, xer_2.bytes);
    assert_eq!(xer_1.manifest.output_sha256, xer_2.manifest.output_sha256);
    assert_eq!(
        compute_xer_bytes_sha256(&xer_1.bytes),
        xer_1.manifest.output_sha256
    );
    assert_eq!(
        xer_1.manifest.deterministic_manifest_sha256,
        xer_2.manifest.deterministic_manifest_sha256
    );
    assert_eq!(
        xer_1.manifest.compute_deterministic_hash().unwrap(),
        xer_1.manifest.deterministic_manifest_sha256
    );

    let pmxml_opts_1 = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::RequireHumanReview,
        execution_metadata: ExportExecutionMetadata {
            exported_at: Some(ts1),
        },
        ..Default::default()
    };
    let mut pmxml_opts_2 = pmxml_opts_1.clone();
    pmxml_opts_2.execution_metadata = ExportExecutionMetadata {
        exported_at: Some(ts2),
    };

    let xml_1 = export_schedule_model_to_pmxml(&model, &pmxml_opts_1, None, Some(&review)).unwrap();
    let xml_2 = export_schedule_model_to_pmxml(&model, &pmxml_opts_2, None, Some(&review)).unwrap();
    assert_eq!(xml_1.bytes, xml_2.bytes);
    assert_eq!(xml_1.manifest.output_sha256, xml_2.manifest.output_sha256);
    assert_eq!(
        xml_1.manifest.deterministic_manifest_sha256,
        xml_2.manifest.deterministic_manifest_sha256
    );

    // 2. Strict ImportReady blocked without genuine template+checksum (XER) or official XSD (PMXML).
    let mut strict_xer_opts = xer_opts_1.clone();
    strict_xer_opts.compatibility_policy =
        CompatibilityGatePolicy::RequireVerifiedNativeCompatibility;
    assert!(matches!(
        export_schedule_model_to_xer(&model, &strict_xer_opts, None, Some(&review)),
        Err(XerExportError::Blocked { .. } | XerExportError::Template(_))
    ));

    let mut strict_pmxml_opts = pmxml_opts_1.clone();
    strict_pmxml_opts.schema_source = PmxmlSchemaSource::NoneAvailable;
    strict_pmxml_opts.compatibility_policy =
        CompatibilityGatePolicy::RequireVerifiedNativeCompatibility;
    assert!(matches!(
        export_schedule_model_to_pmxml(&model, &strict_pmxml_opts, None, Some(&review)),
        Err(PmxmlExportError::Blocked { .. })
    ));

    // Confirm checksum status is never fabricated as Verified offline.
    assert!(matches!(
        xer_1.manifest.checksum_status,
        P6ChecksumStatus::NotGeneratedUnverified { .. }
    ));
    assert_ne!(
        xer_1.manifest.certification,
        ExportArtifactCertification::ImportReady
    );
    assert_ne!(
        xml_1.manifest.certification,
        ExportArtifactCertification::ImportReady
    );
}
