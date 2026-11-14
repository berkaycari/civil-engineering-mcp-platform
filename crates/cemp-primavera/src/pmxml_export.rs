//! Version-aware, deterministic Oracle Primavera P6 XML (PMXML) Export Adapter (`M7.6`).
//!
//! Serializes a validated canonical [`cemp_schedule::ScheduleModel`] into native
//! Oracle Primavera P6 PMXML (`<APIBusinessObjects>`), **never** Microsoft Project
//! XML, using the shared [`crate::export_canonical`] mapping, enforcing M7.4
//! approval/provenance rules, running a `quick-xml` streaming self-validator for
//! well-formedness, namespace/version, unique `ObjectId`s, ISO 8601 `xsd:dateTime`
//! formatting, and foreign-key integrity, and separating offline structural
//! verification from absent Oracle XSD validation.

use crate::encoding::compute_xer_bytes_sha256;
use crate::export_canonical::{
    build_canonical_export_package, CanonicalExportPackage, ExportActivity,
    ExportAuthorizationContext, ExportCalendar, ReservedP6Ids,
};
use crate::export_profile::{
    ComparisonEquivalence, CompatibilityGatePolicy, ExportArtifactCertification,
    ExportAuthorizationPolicy, ExportDiagnosticSeverity, ExportExecutionMetadata,
    FeatureLossRecord, P6ChecksumStatus, PrimaveraExportCapabilities, PrimaveraExportDiagnostic,
    PrimaveraExportFormat, PrimaveraExportManifest, PrimaveraExportMode, PrimaveraExportResult,
    PrimaveraExportValidationReport, PrimaveraExportVersion,
    PRIMAVERA_EXPORT_MANIFEST_SCHEMA_VERSION, PRIMAVERA_EXPORT_VALIDATION_SCHEMA_VERSION,
};
use cemp_schedule::{
    ExtractionBatch, ExtractionLimits, HumanReviewRecord, RelationshipType, ScheduleModel, Weekday,
};
use chrono::{DateTime, NaiveDateTime};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use thiserror::Error;

/// Provenance of the external XSD schema against which PMXML is declared/checked.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PmxmlSchemaSource {
    /// No Oracle Primavera P6 XSD is bundled in this offline workspace.
    #[default]
    NoneAvailable,
    /// Caller supplies an explicit verified Oracle P6 XSD provenance record.
    VerifiedXsdSource {
        schema_version: String,
        xsd_sha256: String,
        description: String,
    },
}

/// Options controlling deterministic Oracle Primavera P6 PMXML export.
#[derive(Debug, Clone)]
pub struct PmxmlExportOptions {
    pub target_version: PrimaveraExportVersion,
    pub mode: PrimaveraExportMode,
    pub compatibility_policy: CompatibilityGatePolicy,
    pub authorization_policy: ExportAuthorizationPolicy,
    pub preserve_existing_p6_ids: bool,
    pub schema_source: PmxmlSchemaSource,
    pub reserved_ids: ReservedP6Ids,
    pub execution_metadata: ExportExecutionMetadata,
    pub extraction_limits: ExtractionLimits,
}

impl Default for PmxmlExportOptions {
    fn default() -> Self {
        Self {
            target_version: PrimaveraExportVersion::P6R22_12,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            preserve_existing_p6_ids: true,
            schema_source: PmxmlSchemaSource::NoneAvailable,
            reserved_ids: ReservedP6Ids::default(),
            execution_metadata: ExportExecutionMetadata::default(),
            extraction_limits: ExtractionLimits::default(),
        }
    }
}

/// Errors terminating strict PMXML export when schema/validation/approval gates block output.
#[derive(Error, Debug, Clone)]
pub enum PmxmlExportError {
    #[error(
        "PMXML export blocked with {diagnostic_count} error/blocking diagnostic(s): {summary}"
    )]
    Blocked {
        summary: String,
        diagnostic_count: usize,
        report: Box<PrimaveraExportValidationReport>,
        diagnostics: Vec<PrimaveraExportDiagnostic>,
    },
    #[error("Internal PMXML serialization failure: {0}")]
    Internal(String),
}

/// Exports a validated CEMP [`ScheduleModel`] into Oracle Primavera P6 PMXML (`APIBusinessObjects`).
pub fn export_schedule_model_to_pmxml(
    model: &ScheduleModel,
    options: &PmxmlExportOptions,
    extraction_batch: Option<&ExtractionBatch>,
    human_review: Option<&HumanReviewRecord>,
) -> Result<PrimaveraExportResult, PmxmlExportError> {
    let capabilities = PrimaveraExportCapabilities::for_version(
        PrimaveraExportFormat::Pmxml,
        options.target_version.clone(),
    );

    let auth = ExportAuthorizationContext {
        policy: options.authorization_policy,
        extraction_batch,
        human_review,
        limits: options.extraction_limits.clone(),
    };

    let mut pkg = build_canonical_export_package(
        model,
        PrimaveraExportFormat::Pmxml,
        &capabilities,
        options.mode,
        options.preserve_existing_p6_ids,
        &options.reserved_ids,
        &auth,
    );

    let xsd_schema_validated = matches!(
        &options.schema_source,
        PmxmlSchemaSource::VerifiedXsdSource { xsd_sha256, .. } if !xsd_sha256.trim().is_empty()
    );

    if !xsd_schema_validated
        && options.mode == PrimaveraExportMode::Strict
        && options.compatibility_policy
            == CompatibilityGatePolicy::RequireVerifiedNativeCompatibility
    {
        pkg.diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "PMXML_OFFICIAL_XSD_UNAVAILABLE".to_string(),
            entity_kind: Some("PmxmlSchema".to_string()),
            entity_id: None,
            field: Some("schema_source".to_string()),
            message: "Authoritative Oracle Primavera P6 PMXML XSD schema is not present in workspace; refusing native ImportReady claim offline.".to_string(),
            remediation: Some(
                "Supply VerifiedXsdSource with Oracle P6 XSD or select CompatibilityGatePolicy::AllowSyntheticProfileOnly / Preview mode explicitly."
                    .to_string(),
            ),
        });
    } else if !xsd_schema_validated {
        pkg.feature_notes.push(FeatureLossRecord {
            entity_kind: "PmxmlSchema".to_string(),
            entity_id: None,
            field: "xsd_schema_validated".to_string(),
            equivalence: ComparisonEquivalence::VersionTransformed,
            detail: "Validated against internal PMXML profile & foreign keys only; official Oracle P6 XSD schema not bundled offline."
                .to_string(),
        });
    }

    check_disallowed_xml_chars(&mut pkg, options.mode);

    let expected_namespace = options
        .target_version
        .pmxml_namespace()
        .unwrap_or("http://xmlns.oracle.com/Primavera/P6/V22.12/API/BusinessObjects")
        .to_string();

    let bytes = serialize_pmxml(&pkg, &expected_namespace, options.mode)
        .map_err(|e| PmxmlExportError::Internal(e.to_string()))?;
    let text_utf8 = String::from_utf8(bytes.clone())
        .map_err(|e| PmxmlExportError::Internal(format!("PMXML bytes not valid UTF-8: {e}")))?;
    let output_sha256 = compute_xer_bytes_sha256(&bytes);

    let (syntax_well_formed, foreign_keys_verified, pmxml_profile_validated) =
        validate_pmxml_bytes(&bytes, &expected_namespace, &pkg);

    let checksum_status = P6ChecksumStatus::NotGeneratedUnverified {
        reason:
            "No Oracle P6 PMXML digital signature or proprietary checksum is generated offline."
                .to_string(),
    };

    pkg.diagnostics.sort();
    pkg.diagnostics.dedup();
    pkg.feature_notes.sort();
    pkg.feature_notes.dedup();

    let has_blocking_or_error = pkg.diagnostics.iter().any(|d| {
        matches!(
            d.severity,
            ExportDiagnosticSeverity::Error | ExportDiagnosticSeverity::Blocking
        )
    });

    let certification = if options.mode == PrimaveraExportMode::Preview {
        ExportArtifactCertification::PreviewDiagnosticOnly
    } else if has_blocking_or_error
        || !syntax_well_formed
        || !foreign_keys_verified
        || !pmxml_profile_validated
    {
        ExportArtifactCertification::Blocked
    } else if xsd_schema_validated && matches!(checksum_status, P6ChecksumStatus::Verified { .. }) {
        ExportArtifactCertification::ImportReady
    } else {
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    };

    let is_valid = match options.mode {
        PrimaveraExportMode::Strict => {
            !has_blocking_or_error
                && syntax_well_formed
                && foreign_keys_verified
                && pmxml_profile_validated
        }
        PrimaveraExportMode::Preview => syntax_well_formed && foreign_keys_verified,
    };

    let report = PrimaveraExportValidationReport {
        schema_version: PRIMAVERA_EXPORT_VALIDATION_SCHEMA_VERSION.to_string(),
        format: PrimaveraExportFormat::Pmxml,
        target_version: options.target_version.clone(),
        certification,
        syntax_well_formed,
        foreign_keys_verified,
        xsd_schema_validated: false,
        xer_round_trip_audited: false,
        pmxml_profile_validated,
        is_valid,
        entity_counts: pkg.entity_counts.clone(),
        diagnostics: pkg.diagnostics.clone(),
        feature_notes: pkg.feature_notes.clone(),
    };

    if options.mode == PrimaveraExportMode::Strict && !report.is_valid {
        let error_diags: Vec<PrimaveraExportDiagnostic> = pkg
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(
                    d.severity,
                    ExportDiagnosticSeverity::Error | ExportDiagnosticSeverity::Blocking
                )
            })
            .cloned()
            .collect();
        let summary = error_diags
            .first()
            .map(|d| format!("{}: {}", d.code, d.message))
            .unwrap_or_else(|| "Strict PMXML validation failed".to_string());
        return Err(PmxmlExportError::Blocked {
            summary,
            diagnostic_count: error_diags.len().max(1),
            report: Box::new(report),
            diagnostics: pkg.diagnostics,
        });
    }

    let mut manifest = PrimaveraExportManifest {
        schema_version: PRIMAVERA_EXPORT_MANIFEST_SCHEMA_VERSION.to_string(),
        exporter_crate_version: env!("CARGO_PKG_VERSION").to_string(),
        format: PrimaveraExportFormat::Pmxml,
        target_version: options.target_version.clone(),
        mode: options.mode,
        certification,
        source_model_sha256: pkg.source_model_sha256,
        source_schedule_revision: pkg.source_schedule_revision,
        source_cemp_project_id: pkg.source_cemp_project_id,
        source_document_hashes: pkg.source_document_hashes,
        human_review_id: pkg.human_review_id,
        human_review_sha256: pkg.human_review_sha256,
        review_eligibility: pkg.eligibility,
        template_sha256: match &options.schema_source {
            PmxmlSchemaSource::VerifiedXsdSource { xsd_sha256, .. } => Some(xsd_sha256.clone()),
            PmxmlSchemaSource::NoneAvailable => None,
        },
        template_origin: Some(match &options.schema_source {
            PmxmlSchemaSource::VerifiedXsdSource { .. } => "verified_xsd_source".to_string(),
            PmxmlSchemaSource::NoneAvailable => "synthetic_profile_no_xsd".to_string(),
        }),
        output_sha256,
        output_byte_len: bytes.len(),
        checksum_status,
        entity_counts: pkg.entity_counts,
        id_mapping: pkg.id_manifest,
        capabilities,
        feature_notes: pkg.feature_notes,
        diagnostics: pkg.diagnostics,
        deterministic_manifest_sha256: String::new(),
        execution: options.execution_metadata.clone(),
    };

    manifest.deterministic_manifest_sha256 = manifest
        .compute_deterministic_hash()
        .map_err(|e| PmxmlExportError::Internal(e.to_string()))?;

    Ok(PrimaveraExportResult {
        bytes,
        text_utf8,
        manifest,
        validation_report: report,
    })
}

fn check_disallowed_xml_chars(pkg: &mut CanonicalExportPackage, mode: PrimaveraExportMode) {
    let mut scan = |kind: &str, id: &str, text: &str| {
        if text.chars().any(is_disallowed_xml10_char) {
            pkg.diagnostics.push(PrimaveraExportDiagnostic {
                severity: if mode == PrimaveraExportMode::Strict {
                    ExportDiagnosticSeverity::Blocking
                } else {
                    ExportDiagnosticSeverity::Warning
                },
                code: "EXPORT_XML_DISALLOWED_CONTROL_CHAR".to_string(),
                entity_kind: Some(kind.to_string()),
                entity_id: Some(id.to_string()),
                field: None,
                message: format!(
                    "{kind} '{id}' contains disallowed XML 1.0 control character (such as NUL/BEL)."
                ),
                remediation: Some("Remove non-XML control bytes before PMXML export.".to_string()),
            });
        }
    };

    scan("Project", &pkg.project.cemp_id, &pkg.project.name);
    scan("Project", &pkg.project.cemp_id, &pkg.project.short_name);
    for w in &pkg.wbs {
        scan("WBS", &w.cemp_id, &w.wbs_code);
        scan("WBS", &w.cemp_id, &w.name);
    }
    for c in &pkg.calendars {
        scan("Calendar", &c.cemp_id, &c.name);
    }
    for a in &pkg.activities {
        scan("Activity", &a.cemp_id, &a.activity_code);
        scan("Activity", &a.cemp_id, &a.name);
    }
    for r in &pkg.resources {
        scan("Resource", &r.cemp_id, &r.code);
        scan("Resource", &r.cemp_id, &r.name);
        if let Some(n) = &r.notes {
            scan("Resource", &r.cemp_id, n);
        }
    }
}

fn is_disallowed_xml10_char(c: char) -> bool {
    let code = c as u32;
    (code < 0x20 && code != 0x09 && code != 0x0A && code != 0x0D)
        || (0x7F..=0x84).contains(&code)
        || (0x86..=0x9F).contains(&code)
}

fn clean_xml_text(s: &str) -> String {
    s.chars()
        .map(|c| if is_disallowed_xml10_char(c) { ' ' } else { c })
        .collect()
}

fn serialize_pmxml(
    pkg: &CanonicalExportPackage,
    namespace: &str,
    _mode: PrimaveraExportMode,
) -> Result<Vec<u8>, std::io::Error> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::with_capacity(4096)), b' ', 2);
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;

    let mut root = BytesStart::new("APIBusinessObjects");
    root.push_attribute(("xmlns", namespace));
    writer.write_event(Event::Start(root))?;

    // 1. Currencies.
    for curr in &pkg.currencies {
        writer.write_event(Event::Start(BytesStart::new("Currency")))?;
        write_text_elem(&mut writer, "ObjectId", &curr.p6_curr_id.to_string())?;
        write_text_elem(&mut writer, "Id", &curr.code)?;
        write_text_elem(&mut writer, "Name", &curr.code)?;
        write_text_elem(&mut writer, "Symbol", &curr.symbol)?;
        write_text_elem(&mut writer, "DecimalPlaces", "2")?;
        writer.write_event(Event::End(BytesEnd::new("Currency")))?;
    }

    // 2. Calendars.
    for cal in &pkg.calendars {
        write_pmxml_calendar(&mut writer, cal)?;
    }

    // 3. Resources.
    for rsrc in &pkg.resources {
        writer.write_event(Event::Start(BytesStart::new("Resource")))?;
        write_text_elem(&mut writer, "ObjectId", &rsrc.p6_rsrc_id.to_string())?;
        write_text_elem(&mut writer, "Id", &rsrc.code)?;
        write_text_elem(&mut writer, "Name", &rsrc.name)?;
        write_text_elem(
            &mut writer,
            "Type",
            match rsrc.p6_rsrc_type {
                "RT_Equip" => "Nonlabor",
                "RT_Mat" => "Material",
                _ => "Labor",
            },
        )?;
        write_text_elem(
            &mut writer,
            "CurrencyObjectId",
            &rsrc.p6_curr_id.to_string(),
        )?;
        if let Some(cid) = rsrc.p6_clndr_id {
            write_text_elem(&mut writer, "CalendarObjectId", &cid.to_string())?;
        }
        if let Some(rate) = rsrc.unit_cost {
            writer.write_event(Event::Start(BytesStart::new("ResourceRate")))?;
            write_text_elem(&mut writer, "ObjectId", &rsrc.p6_rate_id.to_string())?;
            write_text_elem(&mut writer, "PricePerUnit", &rate.to_string())?;
            writer.write_event(Event::End(BytesEnd::new("ResourceRate")))?;
        }
        if let Some(notes) = &rsrc.notes {
            write_text_elem(&mut writer, "ResourceNotes", notes)?;
        }
        writer.write_event(Event::End(BytesEnd::new("Resource")))?;
    }

    // 4. Project container with WBS, Activities, Relationships, and ResourceAssignments.
    writer.write_event(Event::Start(BytesStart::new("Project")))?;
    write_text_elem(&mut writer, "ObjectId", &pkg.project.p6_proj_id.to_string())?;
    write_text_elem(&mut writer, "Id", &pkg.project.short_name)?;
    write_text_elem(&mut writer, "Name", &pkg.project.name)?;
    write_text_elem(
        &mut writer,
        "CurrencyObjectId",
        &pkg.project.base_currency_id.to_string(),
    )?;
    if let Some(def_cal) = pkg.project.default_p6_clndr_id {
        write_text_elem(&mut writer, "DefaultCalendarObjectId", &def_cal.to_string())?;
    }
    if let Some(ps) = &pkg.project.planned_start {
        write_text_elem(&mut writer, "PlannedStartDate", ps)?;
    }
    if let Some(pf) = &pkg.project.planned_finish {
        write_text_elem(&mut writer, "MustFinishByDate", pf)?;
    }
    if let Some(dd) = &pkg.project.data_date {
        write_text_elem(&mut writer, "DataDate", dd)?;
    }

    for w in &pkg.wbs {
        writer.write_event(Event::Start(BytesStart::new("WBS")))?;
        write_text_elem(&mut writer, "ObjectId", &w.p6_wbs_id.to_string())?;
        write_text_elem(
            &mut writer,
            "ProjectObjectId",
            &pkg.project.p6_proj_id.to_string(),
        )?;
        if let Some(pid) = w.parent_p6_wbs_id {
            write_text_elem(&mut writer, "ParentObjectId", &pid.to_string())?;
        }
        write_text_elem(&mut writer, "Code", &w.wbs_code)?;
        write_text_elem(&mut writer, "Name", &w.name)?;
        write_text_elem(&mut writer, "SequenceNumber", &w.seq_num.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("WBS")))?;
    }

    for a in &pkg.activities {
        write_pmxml_activity(&mut writer, pkg.project.p6_proj_id, a)?;
    }

    for d in &pkg.dependencies {
        writer.write_event(Event::Start(BytesStart::new("Relationship")))?;
        write_text_elem(&mut writer, "ObjectId", &d.p6_task_pred_id.to_string())?;
        write_text_elem(
            &mut writer,
            "PredecessorProjectObjectId",
            &pkg.project.p6_proj_id.to_string(),
        )?;
        write_text_elem(
            &mut writer,
            "SuccessorProjectObjectId",
            &pkg.project.p6_proj_id.to_string(),
        )?;
        write_text_elem(
            &mut writer,
            "PredecessorActivityObjectId",
            &d.pred_p6_task_id.to_string(),
        )?;
        write_text_elem(
            &mut writer,
            "SuccessorActivityObjectId",
            &d.succ_p6_task_id.to_string(),
        )?;
        write_text_elem(
            &mut writer,
            "Type",
            match d.relationship_type {
                RelationshipType::Fs => "Finish to Start",
                RelationshipType::Ss => "Start to Start",
                RelationshipType::Ff => "Finish to Finish",
                RelationshipType::Sf => "Start to Finish",
            },
        )?;
        write_text_elem(&mut writer, "Lag", &d.lag_hours.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("Relationship")))?;
    }

    for ra in &pkg.resource_assignments {
        writer.write_event(Event::Start(BytesStart::new("ResourceAssignment")))?;
        write_text_elem(&mut writer, "ObjectId", &ra.p6_taskrsrc_id.to_string())?;
        write_text_elem(
            &mut writer,
            "ProjectObjectId",
            &pkg.project.p6_proj_id.to_string(),
        )?;
        write_text_elem(&mut writer, "ActivityObjectId", &ra.p6_task_id.to_string())?;
        write_text_elem(&mut writer, "ResourceObjectId", &ra.p6_rsrc_id.to_string())?;
        write_text_elem(&mut writer, "CurrencyObjectId", &ra.p6_curr_id.to_string())?;
        if let Some(v) = ra.planned_qty {
            write_text_elem(&mut writer, "PlannedUnits", &v.to_string())?;
        }
        if let Some(v) = ra.actual_qty {
            write_text_elem(&mut writer, "ActualUnits", &v.to_string())?;
        }
        if let Some(v) = ra.remaining_qty {
            write_text_elem(&mut writer, "RemainingUnits", &v.to_string())?;
        }
        if let Some(v) = ra.planned_cost {
            write_text_elem(&mut writer, "PlannedCost", &v.to_string())?;
        }
        if let Some(v) = ra.actual_cost {
            write_text_elem(&mut writer, "ActualCost", &v.to_string())?;
        }
        if let Some(v) = ra.remaining_cost {
            write_text_elem(&mut writer, "RemainingCost", &v.to_string())?;
        }
        writer.write_event(Event::End(BytesEnd::new("ResourceAssignment")))?;
    }

    writer.write_event(Event::End(BytesEnd::new("Project")))?;
    writer.write_event(Event::End(BytesEnd::new("APIBusinessObjects")))?;
    Ok(writer.into_inner().into_inner())
}

fn write_pmxml_calendar<W: std::io::Write>(
    writer: &mut Writer<W>,
    cal: &ExportCalendar,
) -> Result<(), std::io::Error> {
    writer.write_event(Event::Start(BytesStart::new("Calendar")))?;
    write_text_elem(writer, "ObjectId", &cal.p6_clndr_id.to_string())?;
    write_text_elem(writer, "Name", &cal.name)?;
    write_text_elem(
        writer,
        "Type",
        match cal.p6_clndr_type {
            "CA_Project" => "Project",
            "CA_Rsrc" => "Resource",
            _ => "Global",
        },
    )?;
    if let Some(pid) = cal.p6_proj_id {
        write_text_elem(writer, "ProjectObjectId", &pid.to_string())?;
    }
    write_text_elem(
        writer,
        "IsDefault",
        if cal.is_default { "true" } else { "false" },
    )?;

    writer.write_event(Event::Start(BytesStart::new("StandardWorkWeek")))?;
    for (wd, name) in [
        (Weekday::Sunday, "Sunday"),
        (Weekday::Monday, "Monday"),
        (Weekday::Tuesday, "Tuesday"),
        (Weekday::Wednesday, "Wednesday"),
        (Weekday::Thursday, "Thursday"),
        (Weekday::Friday, "Friday"),
        (Weekday::Saturday, "Saturday"),
    ] {
        writer.write_event(Event::Start(BytesStart::new("StandardWorkHours")))?;
        write_text_elem(writer, "DayOfWeek", name)?;
        if let Some(ivs) = cal.week_days.get(&wd) {
            for iv in ivs {
                writer.write_event(Event::Start(BytesStart::new("WorkTime")))?;
                write_text_elem(
                    writer,
                    "Start",
                    &format!("{:02}:{:02}:00", iv.start.hour, iv.start.minute),
                )?;
                write_text_elem(
                    writer,
                    "Finish",
                    &format!("{:02}:{:02}:00", iv.end.hour, iv.end.minute),
                )?;
                writer.write_event(Event::End(BytesEnd::new("WorkTime")))?;
            }
        }
        writer.write_event(Event::End(BytesEnd::new("StandardWorkHours")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("StandardWorkWeek")))?;

    if !cal.exceptions.is_empty() {
        writer.write_event(Event::Start(BytesStart::new("HolidayOrExceptions")))?;
        for ex in &cal.exceptions {
            writer.write_event(Event::Start(BytesStart::new("HolidayOrException")))?;
            write_text_elem(writer, "Date", &format!("{}T00:00:00", ex.iso_date))?;
            if ex.is_working && !ex.intervals.is_empty() {
                for iv in &ex.intervals {
                    writer.write_event(Event::Start(BytesStart::new("WorkTime")))?;
                    write_text_elem(
                        writer,
                        "Start",
                        &format!("{:02}:{:02}:00", iv.start.hour, iv.start.minute),
                    )?;
                    write_text_elem(
                        writer,
                        "Finish",
                        &format!("{:02}:{:02}:00", iv.end.hour, iv.end.minute),
                    )?;
                    writer.write_event(Event::End(BytesEnd::new("WorkTime")))?;
                }
            }
            writer.write_event(Event::End(BytesEnd::new("HolidayOrException")))?;
        }
        writer.write_event(Event::End(BytesEnd::new("HolidayOrExceptions")))?;
    }

    writer.write_event(Event::End(BytesEnd::new("Calendar")))?;
    Ok(())
}

fn write_pmxml_activity<W: std::io::Write>(
    writer: &mut Writer<W>,
    p6_proj_id: u64,
    a: &ExportActivity,
) -> Result<(), std::io::Error> {
    writer.write_event(Event::Start(BytesStart::new("Activity")))?;
    write_text_elem(writer, "ObjectId", &a.p6_task_id.to_string())?;
    write_text_elem(writer, "ProjectObjectId", &p6_proj_id.to_string())?;
    if let Some(wid) = a.p6_wbs_id {
        write_text_elem(writer, "WBSObjectId", &wid.to_string())?;
    }
    if let Some(cid) = a.p6_clndr_id {
        write_text_elem(writer, "CalendarObjectId", &cid.to_string())?;
    }
    write_text_elem(writer, "Id", &a.activity_code)?;
    write_text_elem(writer, "Name", &a.name)?;
    write_text_elem(
        writer,
        "Type",
        match a.p6_task_type {
            "TT_Rsrc" => "Resource Dependent",
            "TT_Mile" => "Start Milestone",
            "TT_FinMile" => "Finish Milestone",
            "TT_LOE" => "Level of Effort",
            "TT_WBS" => "WBS Summary",
            _ => "Task Dependent",
        },
    )?;
    write_text_elem(
        writer,
        "Status",
        match a.p6_status_code {
            "TK_Active" => "In Progress",
            "TK_Complete" => "Completed",
            _ => "Not Started",
        },
    )?;
    write_text_elem(
        writer,
        "PercentCompleteType",
        match a.p6_pct_type {
            "CP_Phys" => "Physical",
            "CP_Units" => "Units",
            _ => "Duration",
        },
    )?;
    write_text_elem(
        writer,
        "PlannedDuration",
        &a.original_duration_hours.to_string(),
    )?;
    if let Some(rd) = a.remaining_duration_hours {
        write_text_elem(writer, "RemainingDuration", &rd.to_string())?;
    }
    if let Some(ad) = a.actual_duration_hours {
        write_text_elem(writer, "ActualDuration", &ad.to_string())?;
    }
    if let Some(pct) = a.percent_complete {
        write_text_elem(writer, "PercentComplete", &pct.to_string())?;
    }
    if let Some(ps) = &a.planned_start {
        write_text_elem(writer, "PlannedStartDate", ps)?;
    }
    if let Some(pf) = &a.planned_finish {
        write_text_elem(writer, "PlannedFinishDate", pf)?;
    }
    if let Some(acs) = &a.actual_start {
        write_text_elem(writer, "ActualStartDate", acs)?;
    }
    if let Some(acf) = &a.actual_finish {
        write_text_elem(writer, "ActualFinishDate", acf)?;
    }
    if let Some(c1) = &a.primary_constraint {
        write_text_elem(
            writer,
            "PrimaryConstraintType",
            pmxml_constraint_label(c1.p6_type),
        )?;
        if let Some(dt) = &c1.date_str {
            write_text_elem(writer, "PrimaryConstraintDate", dt)?;
        }
    }
    if let Some(c2) = &a.secondary_constraint {
        write_text_elem(
            writer,
            "SecondaryConstraintType",
            pmxml_constraint_label(c2.p6_type),
        )?;
        if let Some(dt) = &c2.date_str {
            write_text_elem(writer, "SecondaryConstraintDate", dt)?;
        }
    }
    writer.write_event(Event::End(BytesEnd::new("Activity")))?;
    Ok(())
}

fn pmxml_constraint_label(code: &str) -> &'static str {
    match code {
        "CS_ASAP" => "As Soon as Possible",
        "CS_ALAP" => "As Late as Possible",
        "CS_MSO" => "Start On",
        "CS_SNET" => "Start On or After",
        "CS_SNLT" => "Start On or Before",
        "CS_MFO" => "Finish On",
        "CS_FNET" => "Finish On or After",
        "CS_FNLT" => "Finish On or Before",
        "CS_MSOB" => "Mandatory Start",
        "CS_MFOB" => "Mandatory Finish",
        _ => "As Soon as Possible",
    }
}

fn write_text_elem<W: std::io::Write>(
    writer: &mut Writer<W>,
    tag: &str,
    text: &str,
) -> Result<(), std::io::Error> {
    writer.write_event(Event::Start(BytesStart::new(tag)))?;
    let cleaned = clean_xml_text(text);
    writer.write_event(Event::Text(BytesText::new(&cleaned)))?;
    writer.write_event(Event::End(BytesEnd::new(tag)))?;
    Ok(())
}

/// Validates generated PMXML stream via `quick_xml::Reader` for XML well-formedness,
/// `<APIBusinessObjects>` root + namespace, unique entity `ObjectId`s, valid ISO dates,
/// foreign-key integrity, and exact entity count agreement with `pkg`.
fn validate_pmxml_bytes(
    bytes: &[u8],
    expected_namespace: &str,
    pkg: &CanonicalExportPackage,
) -> (bool, bool, bool) {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);

    let mut stack: Vec<String> = Vec::new();
    let mut root_verified = false;
    let mut current_entity: Option<String> = None;
    let mut current_field: Option<String> = None;

    let mut ids_by_entity: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    let mut fks_to_check: Vec<(String, String, u64)> = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut valid_dates = true;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if stack.is_empty() && name == "APIBusinessObjects" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == "xmlns" && attr.value.as_ref() == expected_namespace
                        {
                            root_verified = true;
                        }
                    }
                }
                if matches!(
                    name.as_str(),
                    "Currency"
                        | "Calendar"
                        | "Resource"
                        | "Project"
                        | "WBS"
                        | "Activity"
                        | "Relationship"
                        | "ResourceAssignment"
                ) {
                    current_entity = Some(name.clone());
                    *counts.entry(name.clone()).or_insert(0) += 1;
                } else if current_entity.is_some() {
                    current_field = Some(name.clone());
                }
                stack.push(name);
            }
            Ok(Event::Text(e)) => {
                if let (Some(ent), Some(field)) = (&current_entity, &current_field) {
                    let val = e.as_ref().trim().to_string();
                    if !val.is_empty() {
                        match (ent.as_str(), field.as_str()) {
                            (_, "ObjectId") => {
                                // Only top-level entity ObjectId (parent of ObjectId == entity name)
                                if stack.len() >= 2 && stack[stack.len() - 2] == *ent {
                                    if let Ok(id) = val.parse::<u64>() {
                                        if !ids_by_entity.entry(ent.clone()).or_default().insert(id)
                                        {
                                            return (true, false, false);
                                        }
                                    } else {
                                        return (true, false, false);
                                    }
                                }
                            }
                            ("Project", "CurrencyObjectId")
                            | ("Resource", "CurrencyObjectId")
                            | ("ResourceAssignment", "CurrencyObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Currency".to_string(), id));
                                }
                            }
                            ("Project", "DefaultCalendarObjectId")
                            | ("Activity", "CalendarObjectId")
                            | ("Resource", "CalendarObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Calendar".to_string(), id));
                                }
                            }
                            ("WBS", "ParentObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "WBS".to_string(), id));
                                }
                            }
                            ("Activity", "WBSObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "WBS".to_string(), id));
                                }
                            }
                            ("Relationship", "PredecessorActivityObjectId")
                            | ("Relationship", "SuccessorActivityObjectId")
                            | ("ResourceAssignment", "ActivityObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Activity".to_string(), id));
                                }
                            }
                            ("ResourceAssignment", "ResourceObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Resource".to_string(), id));
                                }
                            }
                            (
                                _,
                                "PlannedStartDate"
                                | "PlannedFinishDate"
                                | "MustFinishByDate"
                                | "DataDate"
                                | "ActualStartDate"
                                | "ActualFinishDate"
                                | "PrimaryConstraintDate"
                                | "SecondaryConstraintDate"
                                | "Date",
                            ) => {
                                let ok_rfc3339 = DateTime::parse_from_rfc3339(&val).is_ok();
                                let ok_local =
                                    NaiveDateTime::parse_from_str(&val, "%Y-%m-%dT%H:%M:%S")
                                        .is_ok();
                                if !ok_rfc3339 && !ok_local {
                                    valid_dates = false;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = e.name().as_ref().to_string();
                if stack.pop().as_deref() != Some(name.as_str()) {
                    return (false, false, false);
                }
                if current_field.as_deref() == Some(name.as_str()) {
                    current_field = None;
                } else if current_entity.as_deref() == Some(name.as_str()) {
                    // Restore outer entity when finishing a child inside `<Project>`
                    current_entity = stack
                        .iter()
                        .rev()
                        .find(|s| {
                            matches!(
                                s.as_str(),
                                "Currency"
                                    | "Calendar"
                                    | "Resource"
                                    | "Project"
                                    | "WBS"
                                    | "Activity"
                                    | "Relationship"
                                    | "ResourceAssignment"
                            )
                        })
                        .cloned();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return (false, false, false),
            _ => {}
        }
        buf.clear();
    }

    if !stack.is_empty() {
        return (false, false, false);
    }

    let fks_ok = fks_to_check.iter().all(|(_src, target_kind, id)| {
        ids_by_entity
            .get(target_kind)
            .is_some_and(|set| set.contains(id))
    });

    let counts_ok = counts.get("Project").copied().unwrap_or(0) == 1
        && counts.get("WBS").copied().unwrap_or(0) == pkg.wbs.len()
        && counts.get("Calendar").copied().unwrap_or(0) == pkg.calendars.len()
        && counts.get("Activity").copied().unwrap_or(0) == pkg.activities.len()
        && counts.get("Relationship").copied().unwrap_or(0) == pkg.dependencies.len()
        && counts.get("Resource").copied().unwrap_or(0) == pkg.resources.len()
        && counts.get("ResourceAssignment").copied().unwrap_or(0) == pkg.resource_assignments.len();

    (true, fks_ok, root_verified && valid_dates && counts_ok)
}
