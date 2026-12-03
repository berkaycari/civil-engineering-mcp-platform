//! P6-H2 Read Fidelity, Cheap XER Inventory, Bounded PMXML Ingestion,
//! Local XSD Validation & XER <-> PMXML Shared-Field Parity Tests.

use cemp_primavera::{
    build_sanitized_fixture_corpus, build_synthetic_test_xer_template,
    compare_xer_and_pmxml_shared_fields, encode_xer_text, export_schedule_model_to_pmxml,
    export_schedule_model_to_xer, inspect_pmxml_inventory, inspect_xer_inventory,
    primavera_field_mapping_matrix, read_and_map_pmxml_bytes, read_and_map_xer_bytes,
    validate_pmxml_against_local_xsd, CompatibilityGatePolicy, DetectedEncoding,
    ExportAuthorizationPolicy, FieldFidelityLevel, PmxmlExportError, PmxmlExportOptions,
    PmxmlParseError, PmxmlReadOptions, PmxmlSchemaSource, PmxmlSecurityLimits, PrimaveraExportMode,
    PrimaveraExportVersion, XerEncoding, XerExportOptions, XerReadOptions, XerSecurityLimits,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CostAmount, CurrencyCode, Dependency, DependencyId, LagCalendarBasis, LocalCalendarDateTime,
    PercentCompleteType, Project, ProjectId, RelationshipType, ScheduleAuthorityStatus,
    ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay,
    TimeZoneId, WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use chrono::{NaiveDate, NaiveTime};
use std::collections::BTreeMap;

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

fn build_h2_model() -> ScheduleModel {
    let pid = ProjectId::new("PRJ-H2-01").unwrap();
    let cid = CalendarId::new("CAL-H2").unwrap();
    let wid = WbsId::new("WBS-H2").unwrap();
    let curr = CurrencyCode::new("TRY").unwrap();
    let a1 = ActivityId::new("ACT-1").unwrap();
    let a2 = ActivityId::new("ACT-2").unwrap();
    let unknown = || CostAmount::unknown_with_reason("Unpriced");

    let mut m = ScheduleModel::new(Project {
        project_id: pid.clone(),
        project_code: "H2-PARITY".to_string(),
        name: "P6-H2 Şantiye Parity Testi".to_string(),
        description: None,
        project_start: Some(dt(2026, 10, 5, 8, 0)),
        planned_project_finish: Some(dt(2026, 10, 8, 17, 0)),
        data_date: Some(dt(2026, 10, 5, 8, 0)),
        default_calendar_id: Some(cid.clone()),
        base_currency: curr,
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    });
    m.calendars = vec![Calendar {
        calendar_id: cid.clone(),
        project_id: pid.clone(),
        name: "Standart 5G".to_string(),
        calendar_type: CalendarType::Project,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![
            WorkingInterval::new(tod(8, 0), tod(12, 0)),
            WorkingInterval::new(tod(13, 0), tod(17, 0)),
        ]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    }];
    m.wbs = vec![WbsElement {
        wbs_id: wid.clone(),
        project_id: pid.clone(),
        wbs_code: "STR".to_string(),
        name: "Taşıyıcı Sistem".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    m.activities = vec![
        Activity {
            activity_id: a1.clone(),
            project_id: pid.clone(),
            wbs_id: Some(wid.clone()),
            activity_code: "H2-10".to_string(),
            name: "Temel Kazısı — İıŞşĞğÇçÖöÜü".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: Some(dt(2026, 10, 5, 8, 0)),
            planned_finish: Some(dt(2026, 10, 6, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cid.clone()),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a2.clone(),
            project_id: pid.clone(),
            wbs_id: Some(wid),
            activity_code: "H2-20".to_string(),
            name: "Kolon Kalıp".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: Some(dt(2026, 10, 7, 8, 0)),
            planned_finish: Some(dt(2026, 10, 8, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cid),
            budgeted_cost: unknown(),
            actual_cost: unknown(),
            remaining_cost: unknown(),
            cost_account_id: None,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    m.dependencies = vec![Dependency {
        dependency_id: DependencyId::new("DEP-H2-1").unwrap(),
        project_id: pid,
        predecessor_activity_id: a1,
        successor_activity_id: a2,
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: BTreeMap::new(),
    }];
    m.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let sha = m.canonical_sha256().unwrap();
    m.revision.model_sha256 = Some(sha);
    m.validate_strict().unwrap();
    m
}

#[test]
fn p6_h2_cheap_xer_inventory_and_cp1254_turkish_roundtrip() {
    let corpus = build_sanitized_fixture_corpus();
    let multi = corpus
        .iter()
        .find(|e| e.fixture_id == "sanitized_progressed_codes_udfs_linked_baselines_unknowns")
        .unwrap();

    // Inventory succeeds on multi-project XER without selected_project_id!
    let inv = inspect_xer_inventory(&multi.bytes, &XerReadOptions::default()).unwrap();
    assert!(inv.selection_required);
    assert_eq!(inv.projects.len(), 4); // 2 main + 2 baseline projects
    assert_eq!(inv.external_relationship_count, 1);
    assert!(inv
        .unsupported_tables
        .iter()
        .any(|t| t.table_name == "CUSTOM_UNKNOWN_TABLE" && t.row_count == 1));
    assert!(!inv.baseline_links.is_empty());

    // CP1254 fixture inventory + full decode/encode/decode Turkish preservation
    let tr_entry = corpus
        .iter()
        .find(|e| e.fixture_id == "sanitized_cp1254_turkish")
        .unwrap();
    let tr_inv = inspect_xer_inventory(
        &tr_entry.bytes,
        &XerReadOptions {
            encoding: XerEncoding::Windows1254,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        tr_inv.detected_encoding,
        DetectedEncoding::Windows1254Explicit
    );
    assert!(tr_inv.encoding_override_applied);
    assert!(!tr_inv.encoding_ambiguous);

    let mapped = read_and_map_xer_bytes(
        &tr_entry.bytes,
        &XerReadOptions {
            encoding: XerEncoding::Windows1254,
            ..Default::default()
        },
    )
    .unwrap();
    let reencoded = encode_xer_text(&mapped.model.activities[0].name, XerEncoding::Windows1254)
        .unwrap()
        .0;
    let (decoded, _, _) = cemp_primavera::decode_xer_bytes_with_warnings(
        &reencoded,
        XerEncoding::Windows1254,
        &XerSecurityLimits::default(),
    )
    .unwrap();
    assert!(decoded.contains("İıŞşĞğÇçÖöÜü"));
}

#[test]
fn p6_h2_extended_xer_read_fidelity_and_field_mapping_matrix() {
    let matrix = primavera_field_mapping_matrix();
    assert!(matrix
        .entries
        .iter()
        .any(|e| e.fidelity == FieldFidelityLevel::Exact));
    assert!(matrix
        .entries
        .iter()
        .any(|e| e.fidelity == FieldFidelityLevel::PreservedRaw));
    assert!(matrix
        .entries
        .iter()
        .any(|e| e.fidelity == FieldFidelityLevel::Unsupported));

    let xer = "ERMHDR\t25.12\t2026-06-01\tProject\tcemp\tcemp\tdbx\tP6\tUSD\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\n\
%R\t1\tUSD\tUS Dollar\t1\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\n\
%R\t10\tFID-01\t20\t1\t2026-06-01 08:00\n\
%T\tSCHEDOPTIONS\n\
%F\tschedoptions_id\tproj_id\tsched_outer_depend_type\tsched_lag_early_start_flag\n\
%R\t1\t10\tSD_Retained\tY\n\
%T\tCALENDAR\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tproj_id\tbase_clndr_id\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tclndr_data\n\
%R\t20\tY\tProject 5d\t10\t19\tCA_Project\t8\t40\t(0||CalendarData()((0||DaysOfWeek()((0||1())(0||2()((0||0(s|08:00|f|17:00)())))(0||3()((0||0(s|08:00|f|17:00)())))(0||4()((0||0(s|08:00|f|17:00)())))(0||5()((0||0(s|08:00|f|17:00)())))(0||6()((0||0(s|08:00|f|17:00)())))(0||7())))(0||Exceptions()())))\n\
%T\tPROJWBS\n\
%F\twbs_id\tproj_id\twbs_short_name\twbs_name\tproj_node_flag\n\
%R\t30\t10\tROOT\tRoot\tY\n\
%T\tRSRC\n\
%F\trsrc_id\trsrc_short_name\trsrc_name\trsrc_type\tcurr_id\n\
%R\t40\tCRW\tCrew\tRT_Labor\t1\n\
%T\tRSRCRATE\n\
%F\trsrc_rate_id\trsrc_id\tcost_per_qty\tmax_qty_per_hr\tstart_date\n\
%R\t41\t40\t50\t1\t2026-06-01 00:00\n\
%R\t42\t40\t65\t1\t2026-09-01 00:00\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tcstr_type\tcstr_date\tcstr_type2\tcstr_date2\n\
%R\t50\t10\t30\t20\tA10\tConstrained Task\tTT_Task\tTK_NotStart\t16\t16\tCS_SNET\t2026-06-01 08:00\tCS_FNLT\t2026-06-05 17:00\n\
%T\tTASKRSRC\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\ttarget_qty\tremain_qty\tact_reg_qty\ttarget_cost\tremain_cost\tact_reg_cost\n\
%R\t60\t50\t10\t40\t16\t16\t0\t800\t800\t0\n\
%T\tPROJCOST\n\
%F\tcost_item_id\tproj_id\tcost_name\ttarget_cost\n\
%R\t70\t10\tPermit Fee\t500\n\
%E\n";

    let res = read_and_map_xer_bytes(xer.as_bytes(), &XerReadOptions::default()).unwrap();
    assert!(res.model.project.adapter_extensions["primavera_p6"]["sched_options"].is_object());
    assert_eq!(
        res.model.calendars[0].adapter_extensions["primavera_p6"]["base_clndr_id"],
        "19"
    );
    assert_eq!(
        res.model.activities[0].adapter_extensions["primavera_p6"]["p6_cstr_type2"],
        "CS_FNLT"
    );
    assert_eq!(res.model.constraints.len(), 2);
    assert_eq!(
        res.model.adapter_extensions["primavera_p6"]["projcost_row_count"],
        1
    );
    assert_eq!(
        res.model.adapter_extensions["primavera_p6"]["multi_rate_band_resources"]["40"],
        2
    );
}

#[test]
fn p6_h2_pmxml_bounded_ingestion_security_and_local_xsd_validation() {
    let model = build_h2_model();
    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R25_12);

    let xer_res = export_schedule_model_to_xer(
        &model,
        &XerExportOptions {
            target_version: PrimaveraExportVersion::P6R25_12,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            encoding: XerEncoding::Utf8,
            template: Some(tpl),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();

    let pmxml_res = export_schedule_model_to_pmxml(
        &model,
        &PmxmlExportOptions {
            target_version: PrimaveraExportVersion::P6R25_12,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();

    // 1. Inventory + full bounded PMXML ingestion + CPM recalculation
    let inv = inspect_pmxml_inventory(&pmxml_res.bytes, &PmxmlSecurityLimits::default()).unwrap();
    assert_eq!(inv.projects.len(), 1);
    assert!(!inv.selection_required);
    assert_eq!(inv.inferred_version.as_deref(), Some("25.12"));

    let pmxml_read = read_and_map_pmxml_bytes(
        &pmxml_res.bytes,
        &PmxmlReadOptions {
            compute_cpm_after_import: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(pmxml_read.audit.is_valid);
    assert!(pmxml_read.model.calculation_results.is_none());
    assert!(pmxml_read.recalculated_cpm.is_some());

    // 2. XER <-> PMXML shared-field parity passes cleanly on matching models,
    //    and reports a blocking difference when a shared field diverges.
    let xer_read = read_and_map_xer_bytes(&xer_res.bytes, &XerReadOptions::default()).unwrap();
    let parity_ok = compare_xer_and_pmxml_shared_fields(&xer_read.model, &pmxml_read.model);
    assert!(
        parity_ok.passed,
        "Expected shared-field parity to pass, got diffs: {:?}",
        parity_ok.differences
    );

    let mut diverged = pmxml_read.model.clone();
    diverged.activities[0].name = "Altered Name".to_string();
    let parity_fail = compare_xer_and_pmxml_shared_fields(&xer_read.model, &diverged);
    assert!(!parity_fail.passed);
    assert!(parity_fail.blocking_difference_count >= 1);
    assert!(parity_fail.differences.iter().all(|d| d.blocking));

    // 3. DTD / XXE & resource limit security rejections
    let dtd_xml = br#"<?xml version="1.0"?><!DOCTYPE APIBusinessObjects [<!ENTITY xxe "bad">]><APIBusinessObjects></APIBusinessObjects>"#;
    assert!(matches!(
        inspect_pmxml_inventory(dtd_xml, &PmxmlSecurityLimits::default()),
        Err(PmxmlParseError::DisallowedDtdOrEntity(_))
    ));
    assert!(matches!(
        inspect_pmxml_inventory(
            &pmxml_res.bytes,
            &PmxmlSecurityLimits {
                max_xml_depth: 2,
                ..Default::default()
            }
        ),
        Err(PmxmlParseError::DepthLimitExceeded { .. })
    ));
    assert!(matches!(
        inspect_pmxml_inventory(
            &pmxml_res.bytes,
            &PmxmlSecurityLimits {
                max_elements: 5,
                ..Default::default()
            }
        ),
        Err(PmxmlParseError::ElementLimitExceeded { .. })
    ));

    // 4. Local XSD validator: well-formed but XSD-invalid XML MUST fail strict gate!
    let strict_test_xsd = r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
           targetNamespace="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects"
           elementFormDefault="qualified">
  <xs:element name="APIBusinessObjects">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="Currency" minOccurs="0" maxOccurs="unbounded"/>
        <xs:element name="Calendar" minOccurs="0" maxOccurs="unbounded"/>
        <xs:element name="Project" minOccurs="1" maxOccurs="unbounded"/>
        <xs:element name="MandatoryAuditToken" type="xs:string" minOccurs="1"/>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
</xs:schema>"#;

    let xsd_fail = export_schedule_model_to_pmxml(
        &model,
        &PmxmlExportOptions {
            target_version: PrimaveraExportVersion::P6R25_12,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            schema_source: PmxmlSchemaSource::LocalXsdBundle {
                schema_version: "25.12".to_string(),
                xsd_bytes_utf8: strict_test_xsd.to_string(),
                description: "Strict test XSD requiring MandatoryAuditToken".to_string(),
            },
            ..Default::default()
        },
        None,
        None,
    )
    .expect_err("Well-formed XML missing required XSD child must fail strict gate");
    match xsd_fail {
        PmxmlExportError::Blocked {
            diagnostics,
            report,
            ..
        } => {
            assert!(!report.xsd_schema_validated);
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "PMXML_XSD_VALIDATION_FAILED"));
        }
        other => panic!("{other}"),
    }

    // Valid local XSD passes and populates xsd_schema_validated=true with bound XML & XSD SHA-256s.
    let valid_test_xsd = r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
           targetNamespace="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects"
           elementFormDefault="qualified">
  <xs:element name="APIBusinessObjects">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="Currency" minOccurs="0" maxOccurs="unbounded"/>
        <xs:element name="Calendar" minOccurs="0" maxOccurs="unbounded"/>
        <xs:element name="Project" minOccurs="1" maxOccurs="unbounded"/>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
</xs:schema>"#;

    let ev = validate_pmxml_against_local_xsd(
        &pmxml_res.bytes,
        valid_test_xsd.as_bytes(),
        "Matching test XSD",
    );
    assert!(ev.validated_ok, "XSD errors: {:?}", ev.errors);

    let xsd_ok_export = export_schedule_model_to_pmxml(
        &model,
        &PmxmlExportOptions {
            target_version: PrimaveraExportVersion::P6R25_12,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            schema_source: PmxmlSchemaSource::LocalXsdBundle {
                schema_version: "25.12".to_string(),
                xsd_bytes_utf8: valid_test_xsd.to_string(),
                description: "Matching test XSD".to_string(),
            },
            ..Default::default()
        },
        None,
        None,
    )
    .expect("Matching local XSD passes strict XSD check");
    assert!(xsd_ok_export.validation_report.xsd_schema_validated);
}
