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
    ExportAuthorizationContext, ExportCalendar, ExportUdfValue, ReservedP6Ids,
};
use crate::export_profile::{
    ComparisonEquivalence, CompatibilityGatePolicy, ExportArtifactCertification,
    ExportAuthorizationPolicy, ExportDiagnosticSeverity, ExportExecutionMetadata,
    FeatureLossRecord, P6ChecksumStatus, PrimaveraExportCapabilities, PrimaveraExportDiagnostic,
    PrimaveraExportFormat, PrimaveraExportManifest, PrimaveraExportMode, PrimaveraExportResult,
    PrimaveraExportValidationReport, PrimaveraExportVersion,
    PRIMAVERA_EXPORT_MANIFEST_SCHEMA_VERSION, PRIMAVERA_EXPORT_VALIDATION_SCHEMA_VERSION,
};
use crate::p6_extensions::{PrimaveraUdfDataType, PrimaveraUdfTargetTable};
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

/// Recorded result of executing an XSD validator against exact PMXML bytes (`P6-H0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlXsdValidationEvidence {
    pub xml_sha256: String,
    pub xsd_bundle_sha256: String,
    pub validator_version: String,
    pub validated_ok: bool,
    #[serde(default)]
    pub errors: Vec<String>,
}

/// Provenance of the external XSD schema against which PMXML is declared/checked.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PmxmlSchemaSource {
    /// No Oracle Primavera P6 XSD is bundled in this offline workspace.
    #[default]
    NoneAvailable,
    /// Legacy metadata-only XSD source claim. Kept for input compatibility, but NEVER
    /// satisfies `xsd_schema_validated` or strict native compatibility without executed
    /// validator evidence against the exact output XML bytes.
    VerifiedXsdSource {
        schema_version: String,
        xsd_sha256: String,
        description: String,
    },
    /// Executed XSD validation evidence bound to the exact output XML SHA-256.
    ExecutedXsdValidation {
        evidence: PmxmlXsdValidationEvidence,
        description: String,
    },
    /// Local UTF-8 Oracle P6 XSD bundle executed directly against the exact serialized XML bytes.
    LocalXsdBundle {
        schema_version: String,
        xsd_bytes_utf8: String,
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

    let metadata_only_xsd_claim = matches!(
        &options.schema_source,
        PmxmlSchemaSource::VerifiedXsdSource { .. }
    );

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

    let mut xsd_validation_errors: Vec<String> = Vec::new();
    let xsd_schema_validated = match &options.schema_source {
        PmxmlSchemaSource::ExecutedXsdValidation { evidence, .. } => {
            evidence.validated_ok
                && evidence.errors.is_empty()
                && !evidence.xsd_bundle_sha256.trim().is_empty()
                && evidence.xml_sha256 == output_sha256
        }
        PmxmlSchemaSource::LocalXsdBundle {
            xsd_bytes_utf8,
            description,
            ..
        } => {
            let ev = crate::pmxml_xsd::validate_pmxml_against_local_xsd(
                &bytes,
                xsd_bytes_utf8.as_bytes(),
                description,
            );
            xsd_validation_errors = ev.errors.clone();
            ev.validated_ok
        }
        PmxmlSchemaSource::NoneAvailable | PmxmlSchemaSource::VerifiedXsdSource { .. } => false,
    };

    if !xsd_validation_errors.is_empty() {
        pkg.diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "PMXML_XSD_VALIDATION_FAILED".to_string(),
            entity_kind: Some("PmxmlSchema".to_string()),
            entity_id: None,
            field: Some("schema_source".to_string()),
            message: format!(
                "PMXML output failed local XSD validation: {}",
                xsd_validation_errors.join("; ")
            ),
            remediation: Some(
                "Resolve schema violations against the local Oracle P6 XSD bundle.".to_string(),
            ),
        });
    } else if !xsd_schema_validated
        && options.mode == PrimaveraExportMode::Strict
        && options.compatibility_policy
            == CompatibilityGatePolicy::RequireVerifiedNativeCompatibility
    {
        if metadata_only_xsd_claim {
            pkg.diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "PMXML_XSD_NOT_EXECUTED".to_string(),
                entity_kind: Some("PmxmlSchema".to_string()),
                entity_id: None,
                field: Some("schema_source".to_string()),
                message: "Metadata-only VerifiedXsdSource cannot satisfy strict XSD validation without executing an authoritative XSD validator against the exact output XML bytes.".to_string(),
                remediation: Some(
                    "Execute a local Oracle P6 XSD validation pass over the exact XML bytes or select CompatibilityGatePolicy::AllowSyntheticProfileOnly / Preview mode explicitly."
                        .to_string(),
                ),
            });
        } else {
            pkg.diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "PMXML_OFFICIAL_XSD_UNAVAILABLE".to_string(),
                entity_kind: Some("PmxmlSchema".to_string()),
                entity_id: None,
                field: Some("schema_source".to_string()),
                message: "Authoritative Oracle Primavera P6 PMXML XSD schema is not present in workspace; refusing native ImportReady claim offline.".to_string(),
                remediation: Some(
                    "Supply executed Oracle P6 XSD validation evidence or select CompatibilityGatePolicy::AllowSyntheticProfileOnly / Preview mode explicitly."
                        .to_string(),
                ),
            });
        }
    } else if !xsd_schema_validated {
        let detail = if metadata_only_xsd_claim {
            "Metadata-only VerifiedXsdSource supplied without validator execution; xsd_schema_validated remains false."
        } else {
            "Validated against internal PMXML profile & foreign keys only; official Oracle P6 XSD schema not bundled offline."
        };
        pkg.feature_notes.push(FeatureLossRecord {
            entity_kind: "PmxmlSchema".to_string(),
            entity_id: None,
            field: "xsd_schema_validated".to_string(),
            equivalence: ComparisonEquivalence::VersionTransformed,
            detail: detail.to_string(),
        });
    }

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
        xsd_schema_validated,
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
            PmxmlSchemaSource::ExecutedXsdValidation { evidence, .. } => {
                Some(evidence.xsd_bundle_sha256.clone())
            }
            PmxmlSchemaSource::LocalXsdBundle { xsd_bytes_utf8, .. } => {
                Some(compute_xer_bytes_sha256(xsd_bytes_utf8.as_bytes()))
            }
            PmxmlSchemaSource::NoneAvailable => None,
        },
        template_origin: Some(match &options.schema_source {
            PmxmlSchemaSource::VerifiedXsdSource { .. } => {
                "metadata_only_xsd_unexecuted".to_string()
            }
            PmxmlSchemaSource::ExecutedXsdValidation { .. } => {
                "executed_xsd_validation".to_string()
            }
            PmxmlSchemaSource::LocalXsdBundle { .. } => "local_xsd_bundle".to_string(),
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
    for ca in &pkg.cost_accounts {
        scan("CostAccount", &ca.cemp_id, &ca.account_code);
        scan("CostAccount", &ca.cemp_id, &ca.name);
        if let Some(d) = &ca.description {
            scan("CostAccount", &ca.cemp_id, d);
        }
    }
    for ct in &pkg.activity_code_types {
        scan("ActivityCodeType", &ct.cemp_id, &ct.name);
    }
    for cv in &pkg.activity_code_values {
        scan("ActivityCode", &cv.cemp_id, &cv.short_name);
        scan("ActivityCode", &cv.cemp_id, &cv.name);
    }
    for ut in &pkg.udf_types {
        scan("UDFType", &ut.cemp_id, &ut.name);
        scan("UDFType", &ut.cemp_id, &ut.label);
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

    // 2b. Cost Accounts.
    for ca in &pkg.cost_accounts {
        writer.write_event(Event::Start(BytesStart::new("CostAccount")))?;
        write_text_elem(&mut writer, "ObjectId", &ca.p6_acct_id.to_string())?;
        if let Some(pid) = ca.parent_p6_acct_id {
            write_text_elem(&mut writer, "ParentObjectId", &pid.to_string())?;
        }
        write_text_elem(&mut writer, "Id", &ca.account_code)?;
        write_text_elem(&mut writer, "Name", &ca.name)?;
        if let Some(desc) = &ca.description {
            write_text_elem(&mut writer, "Description", desc)?;
        }
        write_text_elem(&mut writer, "SequenceNumber", &ca.seq_num.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("CostAccount")))?;
    }

    // 2c. Activity Code Types & Values.
    for ct in &pkg.activity_code_types {
        writer.write_event(Event::Start(BytesStart::new("ActivityCodeType")))?;
        write_text_elem(
            &mut writer,
            "ObjectId",
            &ct.p6_actv_code_type_id.to_string(),
        )?;
        if let Some(pid) = ct.p6_proj_id {
            write_text_elem(&mut writer, "ProjectObjectId", &pid.to_string())?;
        }
        write_text_elem(&mut writer, "Name", &ct.name)?;
        write_text_elem(&mut writer, "Scope", ct.pmxml_scope)?;
        write_text_elem(&mut writer, "Length", &ct.short_len.to_string())?;
        write_text_elem(&mut writer, "SequenceNumber", &ct.seq_num.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("ActivityCodeType")))?;
    }
    for cv in &pkg.activity_code_values {
        writer.write_event(Event::Start(BytesStart::new("ActivityCode")))?;
        write_text_elem(&mut writer, "ObjectId", &cv.p6_actv_code_id.to_string())?;
        write_text_elem(
            &mut writer,
            "CodeTypeObjectId",
            &cv.p6_actv_code_type_id.to_string(),
        )?;
        if let Some(pid) = cv.parent_p6_actv_code_id {
            write_text_elem(&mut writer, "ParentObjectId", &pid.to_string())?;
        }
        write_text_elem(&mut writer, "CodeValue", &cv.short_name)?;
        write_text_elem(&mut writer, "Description", &cv.name)?;
        write_text_elem(&mut writer, "SequenceNumber", &cv.seq_num.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("ActivityCode")))?;
    }

    // 2d. User Defined Field Definitions.
    for ut in &pkg.udf_types {
        writer.write_event(Event::Start(BytesStart::new("UDFType")))?;
        write_text_elem(&mut writer, "ObjectId", &ut.p6_udf_type_id.to_string())?;
        write_text_elem(&mut writer, "Title", &ut.label)?;
        write_text_elem(&mut writer, "SubjectArea", ut.pmxml_subject_area)?;
        write_text_elem(&mut writer, "DataType", ut.pmxml_data_type)?;
        writer.write_event(Event::End(BytesEnd::new("UDFType")))?;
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
        write_pmxml_udfs(
            &mut writer,
            &pkg.udf_values,
            PrimaveraUdfTargetTable::Rsrc,
            rsrc.p6_rsrc_id,
        )?;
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
    if let Some(bl_id) = pkg.project.sum_base_p6_proj_id {
        write_text_elem(
            &mut writer,
            "CurrentBaselineProjectObjectId",
            &bl_id.to_string(),
        )?;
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
    write_pmxml_udfs(
        &mut writer,
        &pkg.udf_values,
        PrimaveraUdfTargetTable::Project,
        pkg.project.p6_proj_id,
    )?;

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
        write_pmxml_udfs(
            &mut writer,
            &pkg.udf_values,
            PrimaveraUdfTargetTable::ProjWbs,
            w.p6_wbs_id,
        )?;
        writer.write_event(Event::End(BytesEnd::new("WBS")))?;
    }

    for a in &pkg.activities {
        write_pmxml_activity(&mut writer, pkg, a)?;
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
        if let Some(acct_id) = ra.p6_acct_id {
            write_text_elem(&mut writer, "CostAccountObjectId", &acct_id.to_string())?;
        }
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
        write_pmxml_udfs(
            &mut writer,
            &pkg.udf_values,
            PrimaveraUdfTargetTable::TaskRsrc,
            ra.p6_taskrsrc_id,
        )?;
        writer.write_event(Event::End(BytesEnd::new("ResourceAssignment")))?;
    }

    writer.write_event(Event::End(BytesEnd::new("Project")))?;

    if let Some(base) = &pkg.baseline {
        if !base.activities.is_empty() {
            writer.write_event(Event::Start(BytesStart::new("BaselineProject")))?;
            write_text_elem(&mut writer, "ObjectId", &base.p6_proj_id.to_string())?;
            write_text_elem(&mut writer, "Id", &base.short_name)?;
            write_text_elem(&mut writer, "Name", &base.name)?;
            write_text_elem(
                &mut writer,
                "OriginalProjectObjectId",
                &pkg.project.p6_proj_id.to_string(),
            )?;
            if let Some(ps) = base.planned_start.as_deref().and_then(normalize_pmxml_dt) {
                write_text_elem(&mut writer, "PlannedStartDate", &ps)?;
            }
            if let Some(pf) = base.planned_finish.as_deref().and_then(normalize_pmxml_dt) {
                write_text_elem(&mut writer, "MustFinishByDate", &pf)?;
            }
            if let Some(dd) = base.data_date.as_deref().and_then(normalize_pmxml_dt) {
                write_text_elem(&mut writer, "DataDate", &dd)?;
            }
            for ba in &base.activities {
                writer.write_event(Event::Start(BytesStart::new("Activity")))?;
                write_text_elem(&mut writer, "ObjectId", &ba.p6_task_id.to_string())?;
                write_text_elem(&mut writer, "ProjectObjectId", &base.p6_proj_id.to_string())?;
                write_text_elem(&mut writer, "Id", &ba.activity_code)?;
                write_text_elem(&mut writer, "Name", &ba.name)?;
                if let Some(dur) = ba.planned_duration_hours {
                    write_text_elem(&mut writer, "PlannedDuration", &dur.to_string())?;
                }
                if let Some(ps) = ba.planned_start.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(&mut writer, "PlannedStartDate", &ps)?;
                }
                if let Some(pf) = ba.planned_finish.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(&mut writer, "PlannedFinishDate", &pf)?;
                }
                if let Some(acs) = ba.actual_start.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(&mut writer, "ActualStartDate", &acs)?;
                }
                if let Some(acf) = ba.actual_finish.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(&mut writer, "ActualFinishDate", &acf)?;
                }
                writer.write_event(Event::End(BytesEnd::new("Activity")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("BaselineProject")))?;
        }
    }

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
    pkg: &CanonicalExportPackage,
    a: &ExportActivity,
) -> Result<(), std::io::Error> {
    writer.write_event(Event::Start(BytesStart::new("Activity")))?;
    write_text_elem(writer, "ObjectId", &a.p6_task_id.to_string())?;
    write_text_elem(
        writer,
        "ProjectObjectId",
        &pkg.project.p6_proj_id.to_string(),
    )?;
    if let Some(wid) = a.p6_wbs_id {
        write_text_elem(writer, "WBSObjectId", &wid.to_string())?;
    }
    if let Some(cid) = a.p6_clndr_id {
        write_text_elem(writer, "CalendarObjectId", &cid.to_string())?;
    }
    if let Some(aid) = a.p6_acct_id {
        write_text_elem(writer, "CostAccountObjectId", &aid.to_string())?;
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
    for assign in pkg
        .activity_code_assignments
        .iter()
        .filter(|ta| ta.p6_task_id == a.p6_task_id)
    {
        writer.write_event(Event::Start(BytesStart::new("Code")))?;
        write_text_elem(
            writer,
            "TypeObjectId",
            &assign.p6_actv_code_type_id.to_string(),
        )?;
        write_text_elem(writer, "ValueObjectId", &assign.p6_actv_code_id.to_string())?;
        writer.write_event(Event::End(BytesEnd::new("Code")))?;
    }
    write_pmxml_udfs(
        writer,
        &pkg.udf_values,
        PrimaveraUdfTargetTable::Task,
        a.p6_task_id,
    )?;
    writer.write_event(Event::End(BytesEnd::new("Activity")))?;
    Ok(())
}

fn write_pmxml_udfs<W: std::io::Write>(
    writer: &mut Writer<W>,
    all_values: &[ExportUdfValue],
    table: PrimaveraUdfTargetTable,
    fk_p6_id: u64,
) -> Result<(), std::io::Error> {
    for uv in all_values
        .iter()
        .filter(|v| v.target_table == table && v.fk_p6_id == fk_p6_id)
    {
        writer.write_event(Event::Start(BytesStart::new("UDF")))?;
        write_text_elem(writer, "TypeObjectId", &uv.p6_udf_type_id.to_string())?;
        match uv.data_type {
            PrimaveraUdfDataType::Integer => {
                if let Some(num) = uv.number_value {
                    write_text_elem(writer, "IntegerValue", &num.to_string())?;
                }
            }
            PrimaveraUdfDataType::Number => {
                if let Some(num) = uv.number_value {
                    write_text_elem(writer, "DoubleValue", &num.to_string())?;
                }
            }
            PrimaveraUdfDataType::Cost => {
                if let Some(num) = uv.number_value {
                    write_text_elem(writer, "CostValue", &num.to_string())?;
                }
            }
            PrimaveraUdfDataType::StartDate => {
                if let Some(dt) = uv.date_value.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(writer, "StartDateValue", &dt)?;
                } else if let Some(raw) = &uv.date_value {
                    write_text_elem(writer, "TextValue", raw)?;
                }
            }
            PrimaveraUdfDataType::FinishDate => {
                if let Some(dt) = uv.date_value.as_deref().and_then(normalize_pmxml_dt) {
                    write_text_elem(writer, "FinishDateValue", &dt)?;
                } else if let Some(raw) = &uv.date_value {
                    write_text_elem(writer, "TextValue", raw)?;
                }
            }
            PrimaveraUdfDataType::Text | PrimaveraUdfDataType::Indicator => {
                if let Some(txt) = &uv.text_value {
                    write_text_elem(writer, "TextValue", txt)?;
                } else if let Some(cid) = &uv.code_id {
                    write_text_elem(writer, "CodeValue", cid)?;
                }
            }
        }
        writer.write_event(Event::End(BytesEnd::new("UDF")))?;
    }
    Ok(())
}

fn normalize_pmxml_dt(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if DateTime::parse_from_rfc3339(trimmed).is_ok()
        || NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S").is_ok()
    {
        return Some(trimmed.to_string());
    }
    for fmt in ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(ndt.format("%Y-%m-%dT%H:%M:%S").to_string());
        }
    }
    if let Ok(nd) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(format!("{}T00:00:00", nd.format("%Y-%m-%d")));
    }
    None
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
                let is_in_baseline = stack.iter().any(|s| s == "BaselineProject");
                if name == "Activity" && is_in_baseline {
                    current_entity = Some("BaselineActivity".to_string());
                    *counts.entry("BaselineActivity".to_string()).or_insert(0) += 1;
                } else if matches!(
                    name.as_str(),
                    "Currency"
                        | "Calendar"
                        | "CostAccount"
                        | "ActivityCodeType"
                        | "ActivityCode"
                        | "UDFType"
                        | "Resource"
                        | "Project"
                        | "WBS"
                        | "Activity"
                        | "Relationship"
                        | "ResourceAssignment"
                        | "BaselineProject"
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
                    let parent_tag = stack
                        .len()
                        .checked_sub(2)
                        .and_then(|idx| stack.get(idx))
                        .map(String::as_str)
                        .unwrap_or("");
                    if !val.is_empty() {
                        match (ent.as_str(), parent_tag, field.as_str()) {
                            (_, _, "ObjectId") => {
                                let expected_parent = if ent == "BaselineActivity" {
                                    "Activity"
                                } else {
                                    ent.as_str()
                                };
                                // Only top-level entity ObjectId (parent of ObjectId == entity element)
                                if parent_tag == expected_parent {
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
                            (
                                "Project" | "Resource" | "ResourceAssignment",
                                _,
                                "CurrencyObjectId",
                            ) => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Currency".to_string(), id));
                                }
                            }
                            (
                                "Project" | "Activity" | "Resource",
                                _,
                                "DefaultCalendarObjectId" | "CalendarObjectId",
                            ) => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Calendar".to_string(), id));
                                }
                            }
                            ("CostAccount", _, "ParentObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "CostAccount".to_string(), id));
                                }
                            }
                            ("Activity" | "ResourceAssignment", _, "CostAccountObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "CostAccount".to_string(), id));
                                }
                            }
                            ("ActivityCode", _, "CodeTypeObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((
                                        ent.clone(),
                                        "ActivityCodeType".to_string(),
                                        id,
                                    ));
                                }
                            }
                            ("ActivityCode", _, "ParentObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((
                                        ent.clone(),
                                        "ActivityCode".to_string(),
                                        id,
                                    ));
                                }
                            }
                            ("Activity", "Code", "TypeObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((
                                        ent.clone(),
                                        "ActivityCodeType".to_string(),
                                        id,
                                    ));
                                }
                            }
                            ("Activity", "Code", "ValueObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((
                                        ent.clone(),
                                        "ActivityCode".to_string(),
                                        id,
                                    ));
                                }
                            }
                            (_, "UDF", "TypeObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "UDFType".to_string(), id));
                                }
                            }
                            ("Project", _, "CurrentBaselineProjectObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((
                                        ent.clone(),
                                        "BaselineProject".to_string(),
                                        id,
                                    ));
                                }
                            }
                            ("BaselineProject", _, "OriginalProjectObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Project".to_string(), id));
                                }
                            }
                            ("WBS", _, "ParentObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "WBS".to_string(), id));
                                }
                            }
                            ("Activity", _, "WBSObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "WBS".to_string(), id));
                                }
                            }
                            (
                                "Relationship" | "ResourceAssignment",
                                _,
                                "PredecessorActivityObjectId"
                                | "SuccessorActivityObjectId"
                                | "ActivityObjectId",
                            ) => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Activity".to_string(), id));
                                }
                            }
                            ("ResourceAssignment", _, "ResourceObjectId") => {
                                if let Ok(id) = val.parse::<u64>() {
                                    fks_to_check.push((ent.clone(), "Resource".to_string(), id));
                                }
                            }
                            (
                                _,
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
                let matches_entity = current_entity.as_deref() == Some(name.as_str())
                    || (current_entity.as_deref() == Some("BaselineActivity")
                        && name == "Activity");
                if current_field.as_deref() == Some(name.as_str()) {
                    current_field = None;
                } else if matches_entity {
                    let is_in_baseline = stack.iter().any(|s| s == "BaselineProject");
                    // Restore outer entity when finishing a child inside `<Project>` / `<BaselineProject>`
                    current_entity = stack
                        .iter()
                        .rev()
                        .find(|s| {
                            matches!(
                                s.as_str(),
                                "Currency"
                                    | "Calendar"
                                    | "CostAccount"
                                    | "ActivityCodeType"
                                    | "ActivityCode"
                                    | "UDFType"
                                    | "Resource"
                                    | "Project"
                                    | "WBS"
                                    | "Activity"
                                    | "Relationship"
                                    | "ResourceAssignment"
                                    | "BaselineProject"
                            )
                        })
                        .map(|s| {
                            if s == "Activity" && is_in_baseline {
                                "BaselineActivity".to_string()
                            } else {
                                s.clone()
                            }
                        });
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

    let expected_bl_acts = pkg.baseline.as_ref().map_or(0, |b| b.activities.len());
    let expected_bl_proj = usize::from(expected_bl_acts > 0);

    let counts_ok = counts.get("Project").copied().unwrap_or(0) == 1
        && counts.get("WBS").copied().unwrap_or(0) == pkg.wbs.len()
        && counts.get("Calendar").copied().unwrap_or(0) == pkg.calendars.len()
        && counts.get("CostAccount").copied().unwrap_or(0) == pkg.cost_accounts.len()
        && counts.get("ActivityCodeType").copied().unwrap_or(0) == pkg.activity_code_types.len()
        && counts.get("ActivityCode").copied().unwrap_or(0) == pkg.activity_code_values.len()
        && counts.get("UDFType").copied().unwrap_or(0) == pkg.udf_types.len()
        && counts.get("Activity").copied().unwrap_or(0) == pkg.activities.len()
        && counts.get("Relationship").copied().unwrap_or(0) == pkg.dependencies.len()
        && counts.get("Resource").copied().unwrap_or(0) == pkg.resources.len()
        && counts.get("ResourceAssignment").copied().unwrap_or(0) == pkg.resource_assignments.len()
        && counts.get("BaselineProject").copied().unwrap_or(0) == expected_bl_proj
        && counts.get("BaselineActivity").copied().unwrap_or(0) == expected_bl_acts;

    (true, fks_ok, root_verified && valid_dates && counts_ok)
}
