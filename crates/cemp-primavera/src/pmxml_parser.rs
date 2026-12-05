//! Bounded, read-only Oracle Primavera P6 XML (PMXML `<APIBusinessObjects>`)
//! inventory, parser, validator, canonical `ScheduleModel` mapper, and
//! XER ↔ PMXML shared-field parity checker (`P6-H2`).

use crate::encoding::compute_xer_bytes_sha256;
use crate::export_profile::PrimaveraExportEntityCounts;
use crate::p6_extensions::{
    write_p6_extension_field, PrimaveraActivityCodeAssignment, PrimaveraActivityCodeScope,
    PrimaveraActivityCodeType, PrimaveraActivityCodeValue, PrimaveraBaselineActivitySnapshot,
    PrimaveraBaselineSummary, PrimaveraUdfDataType, PrimaveraUdfDefinition,
    PrimaveraUdfTargetTable, PrimaveraUdfValue, EXT_ACTIVITY_CODES, EXT_ACTIVITY_CODE_TYPES,
    EXT_ACTIVITY_CODE_VALUES, EXT_BASELINE, EXT_P6_ACCT_ID, EXT_UDFS, EXT_UDF_DEFINITIONS,
};
use crate::pmxml_export::PmxmlXsdValidationEvidence;
use crate::pmxml_xsd::validate_pmxml_against_local_xsd;
use crate::xer_audit::convert_domain_validation_issues;
use crate::xer_model::{XerAuditCategory, XerAuditIssue, XerAuditSeverity};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, ArtifactProvenanceRef, Calendar,
    CalendarDate, CalendarException, CalendarExceptionKind, CalendarId, CalendarType,
    CempRevisionBinding, ConstraintId, ConstraintScope, ConstraintStrength, ConstraintType,
    CostAccount, CostAccountId, CostAmount, CurrencyCode, DaySchedule, Dependency, DependencyId,
    ExactDecimal, ExtensionMap, LagCalendarBasis, LocalCalendarDateTime, Money, PercentComplete,
    PercentCompleteType, Project, ProjectId, RelationshipType, Resource, ResourceAssignment,
    ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, ScheduleAuthorityStatus,
    ScheduleCalculationOutput, ScheduleConstraint, ScheduleDateTime, ScheduleDuration,
    ScheduleEngine, ScheduleEngineError, ScheduleMode, ScheduleModel, ScheduleValidationError,
    SignedDuration, SourceProvenance, TimeOfDay, TimeZoneId, TimestampUtc, WbsElement, WbsId,
    Weekday, WorkingInterval, WorkingWeek,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use quick_xml::events::Event;
use quick_xml::Reader;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use thiserror::Error;

/// Schema version for [`PmxmlInventoryReport`].
pub const PMXML_INVENTORY_SCHEMA_VERSION: &str = "cemp.primavera.pmxml_inventory.v1";

/// Schema version for [`PmxmlImportProvenance`].
pub const PMXML_IMPORT_PROVENANCE_SCHEMA_VERSION: &str = "cemp.primavera.pmxml_import.v1";

/// Security & resource bounds enforced while reading untrusted PMXML documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlSecurityLimits {
    pub max_file_bytes: usize,
    pub max_xml_depth: usize,
    pub max_elements: usize,
    pub max_string_bytes: usize,
}

impl Default for PmxmlSecurityLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 32 * 1024 * 1024,
            max_xml_depth: 64,
            max_elements: 500_000,
            max_string_bytes: 1024 * 1024,
        }
    }
}

/// Errors raised while parsing untrusted PMXML bytes.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PmxmlParseError {
    #[error("PMXML payload ({actual_bytes} bytes) exceeds max_file_bytes ({limit_bytes})")]
    FileTooLarge {
        actual_bytes: usize,
        limit_bytes: usize,
    },
    #[error("PMXML payload is not valid UTF-8: {0}")]
    InvalidUtf8(String),
    #[error("PMXML contains disallowed DTD or ENTITY declaration (XXE protection): {0}")]
    DisallowedDtdOrEntity(String),
    #[error("PMXML nesting depth ({depth}) exceeds max_xml_depth ({limit})")]
    DepthLimitExceeded { depth: usize, limit: usize },
    #[error("PMXML element count ({count}) exceeds max_elements ({limit})")]
    ElementLimitExceeded { count: usize, limit: usize },
    #[error("PMXML text/attribute length ({len}) exceeds max_string_bytes ({limit})")]
    StringLimitExceeded { len: usize, limit: usize },
    #[error("PMXML document is not Oracle APIBusinessObjects: {0}")]
    InvalidRoot(String),
    #[error("Malformed PMXML syntax: {0}")]
    MalformedXml(String),
}

/// Errors raised while mapping parsed PMXML into a canonical [`ScheduleModel`].
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PmxmlMappingError {
    #[error("PMXML document contains no <Project> elements")]
    MissingProject,
    #[error("PMXML contains multiple projects ({available}); explicit 'selected_project_id' is required")]
    AmbiguousMultiProject { available: String },
    #[error("Selected PMXML project '{requested}' not found (available: {available})")]
    SelectedProjectNotFound {
        requested: String,
        available: String,
    },
    #[error("Failed to build canonical ScheduleModel: {0}")]
    InvalidCanonicalModel(String),
}

/// Combined error returned by [`read_and_map_pmxml_bytes`].
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PmxmlReadError {
    #[error(transparent)]
    Parse(#[from] PmxmlParseError),
    #[error(transparent)]
    Mapping(#[from] PmxmlMappingError),
}

/// Options controlling read-only PMXML ingestion and audit.
#[derive(Debug, Clone, Default)]
pub struct PmxmlReadOptions {
    pub limits: PmxmlSecurityLimits,
    pub selected_project_id: Option<String>,
    pub compute_cpm_after_import: bool,
    pub local_xsd_bytes: Option<Vec<u8>>,
    pub imported_at: Option<TimestampUtc>,
}

/// Summary of one `<Project>` inside a PMXML document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlProjectInventoryItem {
    pub object_id: String,
    pub id: String,
    pub name: String,
    pub wbs_count: usize,
    pub activity_count: usize,
    pub relationship_count: usize,
    pub assignment_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_project_object_id: Option<String>,
}

/// Cheap inventory summary returned by [`inspect_pmxml_inventory`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlInventoryReport {
    pub schema_version: String,
    pub source_sha256: String,
    pub byte_len: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inferred_version: Option<String>,
    pub projects: Vec<PmxmlProjectInventoryItem>,
    pub selection_required: bool,
    pub calendars_count: usize,
    pub resources_count: usize,
    pub baseline_projects_count: usize,
}

/// Provenance record for a read-only PMXML import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlImportProvenance {
    pub schema_version: String,
    pub source_sha256: String,
    pub byte_len: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inferred_version: Option<String>,
    pub selected_project_object_id: String,
    pub selected_project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<TimestampUtc>,
    pub object_counts: BTreeMap<String, usize>,
    pub authority_boundary_note: String,
}

/// Structured audit report for PMXML ingestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlAuditReport {
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inferred_version: Option<String>,
    pub selected_project_object_id: String,
    pub selected_project_id: String,
    pub syntax_well_formed: bool,
    pub foreign_keys_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xsd_validation: Option<PmxmlXsdValidationEvidence>,
    pub is_valid: bool,
    pub entity_counts: PrimaveraExportEntityCounts,
    pub diagnostics: Vec<XerAuditIssue>,
}

/// Complete output from [`read_and_map_pmxml_bytes`].
#[derive(Debug, Clone)]
pub struct PmxmlReadResult {
    pub model: ScheduleModel,
    pub audit: PmxmlAuditReport,
    pub provenance: PmxmlImportProvenance,
    pub recalculated_cpm: Option<ScheduleCalculationOutput>,
}

/// Single shared-field divergence detected between XER and PMXML models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SharedFieldParityDifference {
    pub entity_kind: String,
    pub stable_key: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xer_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmxml_value: Option<String>,
    pub blocking: bool,
}

/// Result of [`compare_xer_and_pmxml_shared_fields`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SharedFieldParityReport {
    pub passed: bool,
    pub blocking_difference_count: usize,
    pub differences: Vec<SharedFieldParityDifference>,
}

// --- Internal raw XML tree representation ---

#[derive(Debug, Clone, Default)]
struct RawXmlNode {
    name: String,
    fields: BTreeMap<String, String>,
    children: Vec<RawXmlNode>,
}

impl RawXmlNode {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Default)]
struct ParsedPmxmlDoc {
    source_sha256: String,
    byte_len: usize,
    namespace: Option<String>,
    inferred_version: Option<String>,
    object_counts: BTreeMap<String, usize>,
    currencies: Vec<RawXmlNode>,
    calendars: Vec<RawXmlNode>,
    cost_accounts: Vec<RawXmlNode>,
    activity_code_types: Vec<RawXmlNode>,
    activity_codes: Vec<RawXmlNode>,
    udf_types: Vec<RawXmlNode>,
    resources: Vec<RawXmlNode>,
    projects: Vec<RawXmlNode>,
    baseline_projects: Vec<RawXmlNode>,
}

fn infer_version_from_namespace(ns: Option<&str>) -> Option<String> {
    let raw = ns?;
    for segment in raw.split('/') {
        if let Some(rest) = segment.strip_prefix('V') {
            if rest.chars().any(|c| c.is_ascii_digit()) {
                return Some(rest.to_string());
            }
        }
    }
    None
}

fn parse_raw_pmxml(
    bytes: &[u8],
    limits: &PmxmlSecurityLimits,
) -> Result<ParsedPmxmlDoc, PmxmlParseError> {
    if bytes.len() > limits.max_file_bytes {
        return Err(PmxmlParseError::FileTooLarge {
            actual_bytes: bytes.len(),
            limit_bytes: limits.max_file_bytes,
        });
    }
    let text =
        std::str::from_utf8(bytes).map_err(|e| PmxmlParseError::InvalidUtf8(e.to_string()))?;

    if text.contains("<!ENTITY") {
        return Err(PmxmlParseError::DisallowedDtdOrEntity(
            "<!ENTITY declaration is forbidden".to_string(),
        ));
    }

    let source_sha256 = compute_xer_bytes_sha256(bytes);
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    let mut doc = ParsedPmxmlDoc {
        source_sha256,
        byte_len: bytes.len(),
        ..Default::default()
    };

    let mut stack: Vec<RawXmlNode> = Vec::new();
    let mut text_stack: Vec<String> = Vec::new();
    let mut element_count: usize = 0;
    let mut saw_root = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(e)) => {
                return Err(PmxmlParseError::DisallowedDtdOrEntity(format!(
                    "<!DOCTYPE {}> is forbidden",
                    e.as_ref()
                )));
            }
            Ok(Event::Start(ref e)) => {
                element_count += 1;
                if element_count > limits.max_elements {
                    return Err(PmxmlParseError::ElementLimitExceeded {
                        count: element_count,
                        limit: limits.max_elements,
                    });
                }
                let qname = e.name();
                let raw_name = qname.as_ref();
                let local = raw_name.rsplit(':').next().unwrap_or(raw_name).to_string();

                if !saw_root {
                    saw_root = true;
                    if local != "APIBusinessObjects" {
                        return Err(PmxmlParseError::InvalidRoot(format!(
                            "Expected <APIBusinessObjects>, found <{local}>"
                        )));
                    }
                    for attr in e.attributes().flatten() {
                        let k = attr.key.as_ref();
                        if k == "xmlns" {
                            let val = quick_xml::escape::unescape(attr.value.as_ref())
                                .map_err(|err| PmxmlParseError::MalformedXml(err.to_string()))?;
                            if val.len() > limits.max_string_bytes {
                                return Err(PmxmlParseError::StringLimitExceeded {
                                    len: val.len(),
                                    limit: limits.max_string_bytes,
                                });
                            }
                            doc.namespace = Some(val.to_string());
                            doc.inferred_version =
                                infer_version_from_namespace(doc.namespace.as_deref());
                        }
                    }
                }

                let depth = stack.len() + 1;
                if depth > limits.max_xml_depth {
                    return Err(PmxmlParseError::DepthLimitExceeded {
                        depth,
                        limit: limits.max_xml_depth,
                    });
                }

                stack.push(RawXmlNode {
                    name: local,
                    fields: BTreeMap::new(),
                    children: Vec::new(),
                });
                text_stack.push(String::new());
            }
            Ok(Event::Empty(ref e)) => {
                element_count += 1;
                if element_count > limits.max_elements {
                    return Err(PmxmlParseError::ElementLimitExceeded {
                        count: element_count,
                        limit: limits.max_elements,
                    });
                }
                let qname = e.name();
                let raw_name = qname.as_ref();
                let local = raw_name.rsplit(':').next().unwrap_or(raw_name).to_string();
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(RawXmlNode {
                        name: local,
                        fields: BTreeMap::new(),
                        children: Vec::new(),
                    });
                }
            }
            Ok(Event::Text(ref t)) => {
                if let Some(top_txt) = text_stack.last_mut() {
                    let unescaped = quick_xml::escape::unescape(t.as_ref())
                        .map_err(|err| PmxmlParseError::MalformedXml(err.to_string()))?;
                    if top_txt.len() + unescaped.len() > limits.max_string_bytes {
                        return Err(PmxmlParseError::StringLimitExceeded {
                            len: top_txt.len() + unescaped.len(),
                            limit: limits.max_string_bytes,
                        });
                    }
                    top_txt.push_str(unescaped.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref g)) => {
                if let Some(top_txt) = text_stack.last_mut() {
                    let resolved: String = if let Some(ch) = g
                        .resolve_char_ref()
                        .map_err(|err| PmxmlParseError::MalformedXml(err.to_string()))?
                    {
                        ch.to_string()
                    } else {
                        let name = g.as_ref();
                        quick_xml::escape::resolve_xml_entity(name)
                            .ok_or_else(|| {
                                PmxmlParseError::MalformedXml(format!(
                                    "Unsupported XML entity '&{name};'"
                                ))
                            })?
                            .to_string()
                    };
                    if top_txt.len() + resolved.len() > limits.max_string_bytes {
                        return Err(PmxmlParseError::StringLimitExceeded {
                            len: top_txt.len() + resolved.len(),
                            limit: limits.max_string_bytes,
                        });
                    }
                    top_txt.push_str(&resolved);
                }
            }
            Ok(Event::CData(ref c)) => {
                if let Some(top_txt) = text_stack.last_mut() {
                    let cdata = c.as_ref();
                    if top_txt.len() + cdata.len() > limits.max_string_bytes {
                        return Err(PmxmlParseError::StringLimitExceeded {
                            len: top_txt.len() + cdata.len(),
                            limit: limits.max_string_bytes,
                        });
                    }
                    top_txt.push_str(cdata);
                }
            }
            Ok(Event::End(_)) => {
                let node = stack.pop().ok_or_else(|| {
                    PmxmlParseError::MalformedXml("Unexpected closing tag".to_string())
                })?;
                let txt = text_stack.pop().unwrap_or_default();
                let trimmed = txt.trim();

                if let Some(parent) = stack.last_mut() {
                    if parent.name == "APIBusinessObjects" {
                        *doc.object_counts.entry(node.name.clone()).or_insert(0) += 1;
                        match node.name.as_str() {
                            "Currency" => doc.currencies.push(node),
                            "Calendar" => doc.calendars.push(node),
                            "CostAccount" => doc.cost_accounts.push(node),
                            "ActivityCodeType" => doc.activity_code_types.push(node),
                            "ActivityCode" => doc.activity_codes.push(node),
                            "UDFType" => doc.udf_types.push(node),
                            "Resource" => doc.resources.push(node),
                            "Project" => doc.projects.push(node),
                            "BaselineProject" => doc.baseline_projects.push(node),
                            _ => {}
                        }
                    } else if node.children.is_empty() && node.fields.is_empty() {
                        if !trimmed.is_empty() {
                            parent.fields.insert(node.name, trimmed.to_string());
                        }
                    } else {
                        parent.children.push(node);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(PmxmlParseError::MalformedXml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    if !saw_root {
        return Err(PmxmlParseError::InvalidRoot(
            "Empty XML document without <APIBusinessObjects>".to_string(),
        ));
    }

    Ok(doc)
}

/// Inspects PMXML bytes and returns a cheap [`PmxmlInventoryReport`].
pub fn inspect_pmxml_inventory(
    bytes: &[u8],
    limits: &PmxmlSecurityLimits,
) -> Result<PmxmlInventoryReport, PmxmlParseError> {
    let doc = parse_raw_pmxml(bytes, limits)?;
    let mut projects = Vec::with_capacity(doc.projects.len());
    for p in &doc.projects {
        let object_id = p.field("ObjectId").unwrap_or("").to_string();
        let id = p.field("Id").unwrap_or(&object_id).to_string();
        let name = p.field("Name").unwrap_or(&id).to_string();
        let wbs_count = p.children.iter().filter(|c| c.name == "WBS").count();
        let activity_count = p.children.iter().filter(|c| c.name == "Activity").count();
        let relationship_count = p
            .children
            .iter()
            .filter(|c| c.name == "Relationship")
            .count();
        let assignment_count = p
            .children
            .iter()
            .filter(|c| c.name == "ResourceAssignment")
            .count();
        projects.push(PmxmlProjectInventoryItem {
            object_id,
            id,
            name,
            wbs_count,
            activity_count,
            relationship_count,
            assignment_count,
            baseline_project_object_id: p
                .field("CurrentBaselineProjectObjectId")
                .map(ToString::to_string),
        });
    }

    Ok(PmxmlInventoryReport {
        schema_version: PMXML_INVENTORY_SCHEMA_VERSION.to_string(),
        source_sha256: doc.source_sha256,
        byte_len: doc.byte_len,
        namespace: doc.namespace,
        inferred_version: doc.inferred_version,
        selection_required: projects.len() > 1,
        projects,
        calendars_count: doc.calendars.len(),
        resources_count: doc.resources.len(),
        baseline_projects_count: doc.baseline_projects.len(),
    })
}

fn parse_pmxml_datetime(raw: Option<&str>) -> Option<ScheduleDateTime> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(ScheduleDateTime::LocalDateTime {
            date_time: LocalCalendarDateTime(dt.naive_local()),
            time_zone: Some(TimeZoneId::utc()),
        });
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(ScheduleDateTime::LocalDateTime {
                date_time: LocalCalendarDateTime(ndt),
                time_zone: Some(TimeZoneId::utc()),
            });
        }
    }
    if let Ok(nd) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(ScheduleDateTime::DateOnly(CalendarDate(nd)));
    }
    None
}

fn parse_pmxml_hours_to_duration(raw: Option<&str>) -> Option<ScheduleDuration> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let dec = ExactDecimal::parse(s).ok()?;
    if dec.is_negative() {
        return None;
    }
    let (secs, _) = crate::xer_mapping::exact_hours_decimal_to_seconds(dec).ok()?;
    ScheduleDuration::from_seconds(secs).ok()
}

fn parse_pmxml_hours_to_signed(raw: Option<&str>) -> SignedDuration {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return SignedDuration::ZERO;
    };
    if let Ok(dec) = ExactDecimal::parse(s) {
        if let Ok((secs, _)) = crate::xer_mapping::exact_hours_decimal_to_seconds(dec) {
            return SignedDuration::from_seconds(secs);
        }
    }
    SignedDuration::ZERO
}

fn parse_pmxml_time(raw: &str) -> Option<TimeOfDay> {
    let trimmed = raw.trim();
    let nt = NaiveTime::parse_from_str(trimmed, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(trimmed, "%H:%M"))
        .ok()?;
    use chrono::Timelike;
    TimeOfDay::new(nt.hour() as u8, nt.minute() as u8, nt.second() as u8).ok()
}

fn parse_pmxml_weekday(raw: &str) -> Option<Weekday> {
    match raw.trim() {
        "Sunday" => Some(Weekday::Sunday),
        "Monday" => Some(Weekday::Monday),
        "Tuesday" => Some(Weekday::Tuesday),
        "Wednesday" => Some(Weekday::Wednesday),
        "Thursday" => Some(Weekday::Thursday),
        "Friday" => Some(Weekday::Friday),
        "Saturday" => Some(Weekday::Saturday),
        _ => None,
    }
}

fn parse_pmxml_constraint_label(label: &str) -> Option<(ConstraintType, ConstraintStrength)> {
    match label.trim() {
        "As Soon as Possible" => Some((
            ConstraintType::AsSoonAsPossible,
            ConstraintStrength::PreferredTarget,
        )),
        "As Late as Possible" => Some((
            ConstraintType::AsLateAsPossible,
            ConstraintStrength::PreferredTarget,
        )),
        "Start On" => Some((ConstraintType::StartOn, ConstraintStrength::PreferredTarget)),
        "Start On or After" => Some((
            ConstraintType::StartOnOrAfter,
            ConstraintStrength::PreferredTarget,
        )),
        "Start On or Before" => Some((
            ConstraintType::StartOnOrBefore,
            ConstraintStrength::PreferredTarget,
        )),
        "Finish On" => Some((
            ConstraintType::FinishOn,
            ConstraintStrength::PreferredTarget,
        )),
        "Finish On or After" => Some((
            ConstraintType::FinishOnOrAfter,
            ConstraintStrength::PreferredTarget,
        )),
        "Finish On or Before" => Some((
            ConstraintType::FinishOnOrBefore,
            ConstraintStrength::PreferredTarget,
        )),
        "Mandatory Start" => Some((ConstraintType::MandatoryStart, ConstraintStrength::Hard)),
        "Mandatory Finish" => Some((ConstraintType::MandatoryFinish, ConstraintStrength::Hard)),
        _ => None,
    }
}

fn parse_pmxml_udfs(
    node: &RawXmlNode,
    udf_type_by_oid: &BTreeMap<String, &RawXmlNode>,
) -> Vec<PrimaveraUdfValue> {
    let mut out = Vec::new();
    for child in &node.children {
        if child.name != "UDF" {
            continue;
        }
        let Some(type_oid) = child.field("TypeObjectId") else {
            continue;
        };
        let data_type = udf_type_by_oid
            .get(type_oid)
            .and_then(|ut| ut.field("DataType"))
            .unwrap_or("Text");
        let number_value = child
            .field("IntegerValue")
            .or_else(|| child.field("DoubleValue"))
            .or_else(|| child.field("CostValue"))
            .and_then(|v| ExactDecimal::parse(v).ok());
        let date_value = child
            .field("StartDateValue")
            .or_else(|| child.field("FinishDateValue"))
            .map(ToString::to_string);
        let text_value = child.field("TextValue").map(ToString::to_string);
        let code_id = child.field("CodeValue").map(ToString::to_string);

        let _ = data_type;
        out.push(PrimaveraUdfValue {
            udf_type_id: format!("P6-UDF-{type_oid}"),
            text_value,
            number_value,
            date_value,
            code_id,
        });
    }
    out
}

/// Parses, validates (including optional local XSD validation), audits, and maps
/// PMXML `<APIBusinessObjects>` bytes into a canonical [`ScheduleModel`].
pub fn read_and_map_pmxml_bytes(
    bytes: &[u8],
    options: &PmxmlReadOptions,
) -> Result<PmxmlReadResult, PmxmlReadError> {
    let doc = parse_raw_pmxml(bytes, &options.limits)?;

    if doc.projects.is_empty() {
        return Err(PmxmlReadError::Mapping(PmxmlMappingError::MissingProject));
    }

    let selected_proj_node: &RawXmlNode = match &options.selected_project_id {
        None => {
            if doc.projects.len() > 1 {
                let avail = doc
                    .projects
                    .iter()
                    .map(|p| {
                        format!(
                            "{} ({})",
                            p.field("Id").unwrap_or("?"),
                            p.field("ObjectId").unwrap_or("?")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(PmxmlReadError::Mapping(
                    PmxmlMappingError::AmbiguousMultiProject { available: avail },
                ));
            }
            &doc.projects[0]
        }
        Some(req) => doc
            .projects
            .iter()
            .find(|p| {
                p.field("Id") == Some(req.as_str()) || p.field("ObjectId") == Some(req.as_str())
            })
            .ok_or_else(|| {
                let avail = doc
                    .projects
                    .iter()
                    .map(|p| {
                        format!(
                            "{} ({})",
                            p.field("Id").unwrap_or("?"),
                            p.field("ObjectId").unwrap_or("?")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                PmxmlReadError::Mapping(PmxmlMappingError::SelectedProjectNotFound {
                    requested: req.clone(),
                    available: avail,
                })
            })?,
    };

    let selected_proj_oid = selected_proj_node
        .field("ObjectId")
        .unwrap_or("1")
        .to_string();
    let selected_proj_code = selected_proj_node
        .field("Id")
        .unwrap_or(&selected_proj_oid)
        .to_string();
    let project_id = ProjectId::new(format!("P6-PRJ-{selected_proj_oid}")).map_err(|e| {
        PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
    })?;

    let mut diagnostics: Vec<XerAuditIssue> = Vec::new();
    let mut foreign_keys_verified = true;

    // 1. Currencies
    let mut curr_by_oid: BTreeMap<String, CurrencyCode> = BTreeMap::new();
    for c in &doc.currencies {
        if let (Some(oid), Some(id)) = (c.field("ObjectId"), c.field("Id")) {
            if let Ok(code) = CurrencyCode::new(id.to_ascii_uppercase()) {
                curr_by_oid.insert(oid.to_string(), code);
            }
        }
    }

    let base_currency = selected_proj_node
        .field("CurrencyObjectId")
        .and_then(|oid| curr_by_oid.get(oid).cloned())
        .unwrap_or_else(|| CurrencyCode::new("USD").expect("USD valid"));

    // 2. Calendars
    let mut calendars = Vec::new();
    let mut cal_by_oid: BTreeMap<String, CalendarId> = BTreeMap::new();
    for c in &doc.calendars {
        let Some(oid) = c.field("ObjectId") else {
            continue;
        };
        let cal_id = CalendarId::new(format!("P6-CAL-{oid}")).map_err(|e| {
            PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
        })?;
        let name = c.field("Name").unwrap_or(oid).to_string();
        let cal_type = match c.field("Type").unwrap_or("Global") {
            "Project" => CalendarType::Project,
            "Resource" => CalendarType::Resource,
            _ => CalendarType::Global,
        };

        let mut week_days = BTreeMap::from([
            (Weekday::Sunday, DaySchedule::non_working()),
            (Weekday::Monday, DaySchedule::non_working()),
            (Weekday::Tuesday, DaySchedule::non_working()),
            (Weekday::Wednesday, DaySchedule::non_working()),
            (Weekday::Thursday, DaySchedule::non_working()),
            (Weekday::Friday, DaySchedule::non_working()),
            (Weekday::Saturday, DaySchedule::non_working()),
        ]);

        if let Some(sww) = c.children.iter().find(|ch| ch.name == "StandardWorkWeek") {
            for swh in sww
                .children
                .iter()
                .filter(|ch| ch.name == "StandardWorkHours")
            {
                if let Some(wd) = swh.field("DayOfWeek").and_then(parse_pmxml_weekday) {
                    let mut ivs = Vec::new();
                    for wt in swh.children.iter().filter(|ch| ch.name == "WorkTime") {
                        if let (Some(st), Some(fn_t)) = (
                            wt.field("Start").and_then(parse_pmxml_time),
                            wt.field("Finish").and_then(parse_pmxml_time),
                        ) {
                            ivs.push(WorkingInterval::new(st, fn_t));
                        }
                    }
                    week_days.insert(
                        wd,
                        if ivs.is_empty() {
                            DaySchedule::non_working()
                        } else {
                            DaySchedule::working(ivs)
                        },
                    );
                }
            }
        }

        let mut exceptions = Vec::new();
        if let Some(hols) = c
            .children
            .iter()
            .find(|ch| ch.name == "HolidayOrExceptions")
        {
            for ho in hols
                .children
                .iter()
                .filter(|ch| ch.name == "HolidayOrException")
            {
                if let Some(d_str) = ho.field("Date") {
                    let date_part = d_str.split('T').next().unwrap_or(d_str);
                    if let Ok(nd) = NaiveDate::parse_from_str(date_part, "%Y-%m-%d") {
                        let mut ivs = Vec::new();
                        for wt in ho.children.iter().filter(|ch| ch.name == "WorkTime") {
                            if let (Some(st), Some(fn_t)) = (
                                wt.field("Start").and_then(parse_pmxml_time),
                                wt.field("Finish").and_then(parse_pmxml_time),
                            ) {
                                ivs.push(WorkingInterval::new(st, fn_t));
                            }
                        }
                        let kind = if ivs.is_empty() {
                            CalendarExceptionKind::NonWorking
                        } else {
                            CalendarExceptionKind::Working
                        };
                        exceptions.push(CalendarException {
                            start_date: CalendarDate(nd),
                            end_date: CalendarDate(nd),
                            kind,
                            intervals: ivs,
                            reason: None,
                        });
                    }
                }
            }
        }

        let mut p6_ext = BTreeMap::new();
        p6_ext.insert("p6_clndr_id".to_string(), json!(oid));
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

        cal_by_oid.insert(oid.to_string(), cal_id.clone());
        calendars.push(Calendar {
            calendar_id: cal_id,
            project_id: project_id.clone(),
            name,
            calendar_type: cal_type,
            time_zone: TimeZoneId::utc(),
            default_working_week: WorkingWeek::from_days(week_days),
            holidays: Vec::new(),
            exceptions,
            adapter_extensions,
        });
    }

    // 3. Cost Accounts
    let mut cost_accounts = Vec::new();
    let mut acct_by_oid: BTreeMap<String, CostAccountId> = BTreeMap::new();
    for ca in &doc.cost_accounts {
        let Some(oid) = ca.field("ObjectId") else {
            continue;
        };
        let ca_id = CostAccountId::new(format!("P6-ACCT-{oid}")).map_err(|e| {
            PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
        })?;
        acct_by_oid.insert(oid.to_string(), ca_id);
    }
    for ca in &doc.cost_accounts {
        let Some(oid) = ca.field("ObjectId") else {
            continue;
        };
        let ca_id = acct_by_oid[oid].clone();
        let parent_cost_account_id = ca
            .field("ParentObjectId")
            .and_then(|pid| acct_by_oid.get(pid).cloned());
        let mut p6_ext = BTreeMap::new();
        p6_ext.insert(EXT_P6_ACCT_ID.to_string(), json!(oid));
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

        cost_accounts.push(CostAccount {
            cost_account_id: ca_id,
            project_id: project_id.clone(),
            account_code: ca.field("Id").unwrap_or(oid).to_string(),
            name: ca.field("Name").unwrap_or(oid).to_string(),
            parent_cost_account_id,
            description: ca.field("Description").map(ToString::to_string),
            adapter_extensions,
        });
    }

    // 4. Activity Code Types & Values + UDF Types
    let mut code_types_out = Vec::new();
    let mut code_type_by_oid: BTreeMap<String, &RawXmlNode> = BTreeMap::new();
    for ct in &doc.activity_code_types {
        let Some(oid) = ct.field("ObjectId") else {
            continue;
        };
        code_type_by_oid.insert(oid.to_string(), ct);
        let scope = match ct.field("Scope").unwrap_or("Project") {
            "Global" => PrimaveraActivityCodeScope::Global,
            "EPS" => PrimaveraActivityCodeScope::Eps,
            _ => PrimaveraActivityCodeScope::Project,
        };
        code_types_out.push(PrimaveraActivityCodeType {
            code_type_id: format!("P6-ACTVTYPE-{oid}"),
            p6_actv_code_type_id: Some(oid.to_string()),
            name: ct.field("Name").unwrap_or(oid).to_string(),
            scope,
            short_len: ct
                .field("Length")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(20),
            seq_num: ct
                .field("SequenceNumber")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0),
        });
    }

    let mut code_values_out = Vec::new();
    let mut code_val_by_oid: BTreeMap<String, &RawXmlNode> = BTreeMap::new();
    for cv in &doc.activity_codes {
        let Some(oid) = cv.field("ObjectId") else {
            continue;
        };
        code_val_by_oid.insert(oid.to_string(), cv);
        let type_oid = cv.field("CodeTypeObjectId").unwrap_or("0");
        code_values_out.push(PrimaveraActivityCodeValue {
            code_value_id: format!("P6-ACTVCODE-{oid}"),
            p6_actv_code_id: Some(oid.to_string()),
            code_type_id: format!("P6-ACTVTYPE-{type_oid}"),
            parent_code_value_id: cv
                .field("ParentObjectId")
                .map(|p| format!("P6-ACTVCODE-{p}")),
            short_name: cv.field("CodeValue").unwrap_or(oid).to_string(),
            name: cv.field("Description").unwrap_or(oid).to_string(),
            seq_num: cv
                .field("SequenceNumber")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0),
        });
    }

    let mut udf_defs_out = Vec::new();
    let mut udf_type_by_oid: BTreeMap<String, &RawXmlNode> = BTreeMap::new();
    for ut in &doc.udf_types {
        let Some(oid) = ut.field("ObjectId") else {
            continue;
        };
        udf_type_by_oid.insert(oid.to_string(), ut);
        let table = match ut.field("SubjectArea").unwrap_or("Activity") {
            "Project" => PrimaveraUdfTargetTable::Project,
            "WBS" => PrimaveraUdfTargetTable::ProjWbs,
            "Resource" => PrimaveraUdfTargetTable::Rsrc,
            "Resource Assignment" => PrimaveraUdfTargetTable::TaskRsrc,
            _ => PrimaveraUdfTargetTable::Task,
        };
        let data_type = match ut.field("DataType").unwrap_or("Text") {
            "Integer" => PrimaveraUdfDataType::Integer,
            "Double" => PrimaveraUdfDataType::Number,
            "Cost" => PrimaveraUdfDataType::Cost,
            "Start Date" => PrimaveraUdfDataType::StartDate,
            "Finish Date" => PrimaveraUdfDataType::FinishDate,
            "Indicator" => PrimaveraUdfDataType::Indicator,
            _ => PrimaveraUdfDataType::Text,
        };
        udf_defs_out.push(PrimaveraUdfDefinition {
            udf_type_id: format!("P6-UDF-{oid}"),
            p6_udf_type_id: Some(oid.to_string()),
            table,
            name: ut.field("Title").unwrap_or(oid).to_string(),
            label: ut.field("Title").unwrap_or(oid).to_string(),
            data_type,
            super_flag: false,
        });
    }

    // 5. Resources
    let mut resources = Vec::new();
    let mut rsrc_by_oid: BTreeMap<String, ResourceId> = BTreeMap::new();
    for r in &doc.resources {
        let Some(oid) = r.field("ObjectId") else {
            continue;
        };
        let rid = ResourceId::new(format!("P6-RSRC-{oid}")).map_err(|e| {
            PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
        })?;
        let curr = r
            .field("CurrencyObjectId")
            .and_then(|coid| curr_by_oid.get(coid).cloned())
            .unwrap_or_else(|| base_currency.clone());
        let rtype = match r.field("Type").unwrap_or("Labor") {
            "Nonlabor" => ResourceType::Equipment,
            "Material" => ResourceType::Material,
            _ => ResourceType::Labor,
        };
        let unit = match rtype {
            ResourceType::Equipment => ResourceUnit::EquipmentHours,
            ResourceType::Material => ResourceUnit::Each,
            ResourceType::Labor => ResourceUnit::Hours,
            _ => ResourceUnit::Hours,
        };
        let price = r
            .children
            .iter()
            .find(|c| c.name == "ResourceRate")
            .and_then(|rr| rr.field("PricePerUnit"))
            .and_then(|p| ExactDecimal::parse(p).ok())
            .map(|dec| CostAmount::known(Money::new(dec, curr.clone())))
            .unwrap_or_else(|| CostAmount::unknown_with_reason("No PMXML ResourceRate"));

        let mut p6_ext = BTreeMap::new();
        p6_ext.insert("p6_rsrc_id".to_string(), json!(oid));
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);
        let r_udfs = parse_pmxml_udfs(r, &udf_type_by_oid);
        if !r_udfs.is_empty() {
            let _ = write_p6_extension_field(&mut adapter_extensions, EXT_UDFS, &r_udfs);
        }

        rsrc_by_oid.insert(oid.to_string(), rid.clone());
        resources.push(Resource {
            resource_id: rid,
            project_id: project_id.clone(),
            resource_code: r.field("Id").unwrap_or(oid).to_string(),
            name: r.field("Name").unwrap_or(oid).to_string(),
            description: r.field("ResourceNotes").map(ToString::to_string),
            resource_type: rtype,
            unit_of_measure: unit,
            default_calendar_id: r
                .field("CalendarObjectId")
                .and_then(|coid| cal_by_oid.get(coid).cloned()),
            default_currency: Some(curr),
            unit_cost: price,
            adapter_extensions,
        });
    }

    // 6. Project, WBS, Activities, Relationships, Assignments
    let default_calendar_id = selected_proj_node
        .field("DefaultCalendarObjectId")
        .and_then(|oid| cal_by_oid.get(oid).cloned());

    let mut proj_p6_ext = BTreeMap::new();
    proj_p6_ext.insert("p6_proj_id".to_string(), json!(selected_proj_oid));
    proj_p6_ext.insert("proj_short_name".to_string(), json!(selected_proj_code));
    let mut proj_adapter_ext = ExtensionMap::new();
    proj_adapter_ext.insert("primavera_p6".to_string(), proj_p6_ext);
    let proj_udfs = parse_pmxml_udfs(selected_proj_node, &udf_type_by_oid);
    if !proj_udfs.is_empty() {
        let _ = write_p6_extension_field(&mut proj_adapter_ext, EXT_UDFS, &proj_udfs);
    }

    let project = Project {
        project_id: project_id.clone(),
        project_code: selected_proj_code.clone(),
        name: selected_proj_node
            .field("Name")
            .unwrap_or(&selected_proj_code)
            .to_string(),
        description: None,
        project_start: parse_pmxml_datetime(selected_proj_node.field("PlannedStartDate")),
        planned_project_finish: parse_pmxml_datetime(selected_proj_node.field("MustFinishByDate")),
        data_date: parse_pmxml_datetime(selected_proj_node.field("DataDate")),
        default_calendar_id,
        base_currency: base_currency.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: proj_adapter_ext,
    };

    // WBS
    let mut wbs_by_oid: BTreeMap<String, WbsId> = BTreeMap::new();
    let wbs_nodes: Vec<&RawXmlNode> = selected_proj_node
        .children
        .iter()
        .filter(|c| c.name == "WBS")
        .collect();
    for w in &wbs_nodes {
        if let Some(oid) = w.field("ObjectId") {
            let wid = WbsId::new(format!("P6-WBS-{oid}")).map_err(|e| {
                PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
            })?;
            wbs_by_oid.insert(oid.to_string(), wid);
        }
    }
    let mut wbs = Vec::new();
    for (idx, w) in wbs_nodes.iter().enumerate() {
        let Some(oid) = w.field("ObjectId") else {
            continue;
        };
        let wid = wbs_by_oid[oid].clone();
        let parent_wbs_id = w
            .field("ParentObjectId")
            .and_then(|pid| wbs_by_oid.get(pid).cloned());
        let mut p6_ext = BTreeMap::new();
        p6_ext.insert("p6_wbs_id".to_string(), json!(oid));
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);
        let w_udfs = parse_pmxml_udfs(w, &udf_type_by_oid);
        if !w_udfs.is_empty() {
            let _ = write_p6_extension_field(&mut adapter_extensions, EXT_UDFS, &w_udfs);
        }
        wbs.push(WbsElement {
            wbs_id: wid,
            project_id: project_id.clone(),
            wbs_code: w.field("Code").unwrap_or(oid).to_string(),
            name: w.field("Name").unwrap_or(oid).to_string(),
            parent_wbs_id,
            display_order: w
                .field("SequenceNumber")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or((idx + 1) as u32),
            description: None,
            adapter_extensions,
        });
    }

    // Activities & Constraints
    let mut act_by_oid: BTreeMap<String, ActivityId> = BTreeMap::new();
    let act_nodes: Vec<&RawXmlNode> = selected_proj_node
        .children
        .iter()
        .filter(|c| c.name == "Activity")
        .collect();
    for a in &act_nodes {
        if let Some(oid) = a.field("ObjectId") {
            let aid = ActivityId::new(format!("P6-ACT-{oid}")).map_err(|e| {
                PmxmlReadError::Mapping(PmxmlMappingError::InvalidCanonicalModel(e.to_string()))
            })?;
            act_by_oid.insert(oid.to_string(), aid);
        }
    }

    let mut activities = Vec::new();
    let mut constraints = Vec::new();
    for (idx, a) in act_nodes.iter().enumerate() {
        let Some(oid) = a.field("ObjectId") else {
            continue;
        };
        let aid = act_by_oid[oid].clone();
        let wbs_id = match a.field("WBSObjectId") {
            Some(woid) => match wbs_by_oid.get(woid) {
                Some(id) => Some(id.clone()),
                None => {
                    foreign_keys_verified = false;
                    diagnostics.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::StructuralIntegrity,
                        code: "PMXML_ORPHAN_WBS_REF".to_string(),
                        table: Some("Activity".to_string()),
                        row_index: Some(idx + 1),
                        source_line: None,
                        field: Some("WBSObjectId".to_string()),
                        entity_id: Some(oid.to_string()),
                        message: format!(
                            "Activity '{oid}' references unknown WBSObjectId '{woid}'."
                        ),
                        remediation: None,
                    });
                    None
                }
            },
            None => None,
        };
        let calendar_id = match a.field("CalendarObjectId") {
            Some(coid) => match cal_by_oid.get(coid) {
                Some(id) => Some(id.clone()),
                None => {
                    foreign_keys_verified = false;
                    diagnostics.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Calendar,
                        code: "PMXML_ORPHAN_CALENDAR_REF".to_string(),
                        table: Some("Activity".to_string()),
                        row_index: Some(idx + 1),
                        source_line: None,
                        field: Some("CalendarObjectId".to_string()),
                        entity_id: Some(oid.to_string()),
                        message: format!(
                            "Activity '{oid}' references unknown CalendarObjectId '{coid}'."
                        ),
                        remediation: None,
                    });
                    None
                }
            },
            None => None,
        };

        let activity_type = match a.field("Type").unwrap_or("Task Dependent") {
            "Resource Dependent" => ActivityType::ResourceDependent,
            "Start Milestone" => ActivityType::StartMilestone,
            "Finish Milestone" => ActivityType::FinishMilestone,
            "Level of Effort" => ActivityType::LevelOfEffort,
            "WBS Summary" => ActivityType::WbsSummary,
            _ => ActivityType::TaskDependent,
        };
        let status = match a.field("Status").unwrap_or("Not Started") {
            "In Progress" => ActivityStatus::InProgress,
            "Completed" => ActivityStatus::Completed,
            _ => ActivityStatus::NotStarted,
        };
        let pct_type = match a.field("PercentCompleteType").unwrap_or("Duration") {
            "Physical" => PercentCompleteType::Physical,
            "Units" => PercentCompleteType::Units,
            _ => PercentCompleteType::Duration,
        };
        let orig_dur = parse_pmxml_hours_to_duration(a.field("PlannedDuration"))
            .unwrap_or(ScheduleDuration::ZERO);
        let rem_dur = parse_pmxml_hours_to_duration(a.field("RemainingDuration"));
        let act_dur = parse_pmxml_hours_to_duration(a.field("ActualDuration"));
        let pct = a
            .field("PercentComplete")
            .and_then(|p| PercentComplete::parse(p).ok())
            .filter(|p| p.is_within_bounds());

        for (slot, (t_field, d_field)) in [
            ("PrimaryConstraintType", "PrimaryConstraintDate"),
            ("SecondaryConstraintType", "SecondaryConstraintDate"),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(c_label) = a.field(t_field) {
                if let Some((ctype, cstrength)) = parse_pmxml_constraint_label(c_label) {
                    let cid = ConstraintId::new(format!("P6-CSTR-{oid}-{}", slot + 1)).unwrap();
                    constraints.push(ScheduleConstraint {
                        constraint_id: cid,
                        project_id: project_id.clone(),
                        scope: ConstraintScope::Activity(aid.clone()),
                        constraint_type: ctype,
                        strength: cstrength,
                        constraint_date: parse_pmxml_datetime(a.field(d_field)),
                        description: None,
                        source: Some("primavera_pmxml".to_string()),
                        metadata: BTreeMap::new(),
                    });
                }
            }
        }

        let mut p6_ext = BTreeMap::new();
        p6_ext.insert("p6_task_id".to_string(), json!(oid));
        let activity_code = a.field("Id").unwrap_or(oid).to_string();
        p6_ext.insert("p6_task_code".to_string(), json!(activity_code));
        if let Some(ca_oid) = a.field("CostAccountObjectId") {
            p6_ext.insert(EXT_P6_ACCT_ID.to_string(), json!(ca_oid));
        }

        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

        let mut act_codes = Vec::new();
        for c in a.children.iter().filter(|ch| ch.name == "Code") {
            if let (Some(toid), Some(void)) = (c.field("TypeObjectId"), c.field("ValueObjectId")) {
                let type_name = code_type_by_oid
                    .get(toid)
                    .and_then(|n| n.field("Name"))
                    .map(ToString::to_string);
                let val_node = code_val_by_oid.get(void);
                act_codes.push(PrimaveraActivityCodeAssignment {
                    code_type_id: format!("P6-ACTVTYPE-{toid}"),
                    code_value_id: format!("P6-ACTVCODE-{void}"),
                    type_name,
                    short_name: val_node
                        .and_then(|v| v.field("CodeValue"))
                        .map(ToString::to_string),
                    name: val_node
                        .and_then(|v| v.field("Description"))
                        .map(ToString::to_string),
                });
            }
        }
        if !act_codes.is_empty() {
            let _ =
                write_p6_extension_field(&mut adapter_extensions, EXT_ACTIVITY_CODES, &act_codes);
        }
        let act_udfs = parse_pmxml_udfs(a, &udf_type_by_oid);
        if !act_udfs.is_empty() {
            let _ = write_p6_extension_field(&mut adapter_extensions, EXT_UDFS, &act_udfs);
        }

        let unknown_cost =
            || CostAmount::unknown_with_reason("PMXML activity cost on ResourceAssignment");
        activities.push(Activity {
            activity_id: aid,
            project_id: project_id.clone(),
            wbs_id,
            activity_code,
            name: a.field("Name").unwrap_or(oid).to_string(),
            description: None,
            activity_type,
            status,
            percent_complete_type: pct_type,
            original_duration: orig_dur,
            remaining_duration: rem_dur,
            actual_duration: act_dur,
            percent_complete: pct,
            planned_start: parse_pmxml_datetime(a.field("PlannedStartDate")),
            planned_finish: parse_pmxml_datetime(a.field("PlannedFinishDate")),
            actual_start: parse_pmxml_datetime(a.field("ActualStartDate")),
            actual_finish: parse_pmxml_datetime(a.field("ActualFinishDate")),
            calendar_id,
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: a
                .field("CostAccountObjectId")
                .and_then(|ca_oid| acct_by_oid.get(ca_oid).cloned()),
            source_provenance: Some(SourceProvenance {
                source_document: Some("primavera_pmxml".to_string()),
                source_document_id: None,
                source_document_sha256: Some(doc.source_sha256.clone()),
                pdf_page: None,
                table_id: Some("Activity".to_string()),
                row_index: Some((idx + 1) as u32),
                uncertainty_flags: Vec::new(),
                confidence_note: Some("Read-only Primavera PMXML Activity ingestion.".to_string()),
                field_provenance: BTreeMap::new(),
                external_reference_notes: Vec::new(),
            }),
            adapter_extensions,
        });
    }

    // Relationships
    let mut dependencies = Vec::new();
    for (idx, r) in selected_proj_node
        .children
        .iter()
        .filter(|c| c.name == "Relationship")
        .enumerate()
    {
        let oid = r.field("ObjectId").unwrap_or("0");
        let pred_oid = r.field("PredecessorActivityObjectId");
        let succ_oid = r.field("SuccessorActivityObjectId");
        let (Some(p_id), Some(s_id)) = (
            pred_oid.and_then(|o| act_by_oid.get(o)),
            succ_oid.and_then(|o| act_by_oid.get(o)),
        ) else {
            foreign_keys_verified = false;
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Dependency,
                code: "PMXML_ORPHAN_RELATIONSHIP_REF".to_string(),
                table: Some("Relationship".to_string()),
                row_index: Some(idx + 1),
                source_line: None,
                field: None,
                entity_id: Some(oid.to_string()),
                message: format!("Relationship '{oid}' references missing predecessor/successor ActivityObjectId."),
                remediation: None,
            });
            continue;
        };
        let rtype = match r.field("Type").unwrap_or("Finish to Start") {
            "Start to Start" => RelationshipType::Ss,
            "Finish to Finish" => RelationshipType::Ff,
            "Start to Finish" => RelationshipType::Sf,
            _ => RelationshipType::Fs,
        };
        let lag = parse_pmxml_hours_to_signed(r.field("Lag"));
        let dep_id = DependencyId::new(format!("P6-REL-{oid}"))
            .unwrap_or_else(|_| DependencyId::new(format!("P6-REL-{}", idx + 1)).unwrap());
        dependencies.push(Dependency {
            dependency_id: dep_id,
            project_id: project_id.clone(),
            predecessor_activity_id: p_id.clone(),
            successor_activity_id: s_id.clone(),
            relationship_type: rtype,
            lag,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::new(),
        });
    }

    // Resource Assignments
    let mut resource_assignments = Vec::new();
    for (idx, ra) in selected_proj_node
        .children
        .iter()
        .filter(|c| c.name == "ResourceAssignment")
        .enumerate()
    {
        let oid = ra.field("ObjectId").unwrap_or("0");
        let (Some(aid), Some(rid)) = (
            ra.field("ActivityObjectId").and_then(|o| act_by_oid.get(o)),
            ra.field("ResourceObjectId")
                .and_then(|o| rsrc_by_oid.get(o)),
        ) else {
            foreign_keys_verified = false;
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Resource,
                code: "PMXML_ORPHAN_ASSIGNMENT_REF".to_string(),
                table: Some("ResourceAssignment".to_string()),
                row_index: Some(idx + 1),
                source_line: None,
                field: None,
                entity_id: Some(oid.to_string()),
                message: format!("ResourceAssignment '{oid}' references missing ActivityObjectId or ResourceObjectId."),
                remediation: None,
            });
            continue;
        };
        let curr = ra
            .field("CurrencyObjectId")
            .and_then(|o| curr_by_oid.get(o).cloned())
            .unwrap_or_else(|| base_currency.clone());
        let parse_cost = |field: &str| -> CostAmount {
            match ra.field(field).and_then(|v| ExactDecimal::parse(v).ok()) {
                Some(d) => CostAmount::known(Money::new(d, curr.clone())),
                None => CostAmount::unknown_with_reason(format!("PMXML {field} omitted")),
            }
        };
        let ra_id = ResourceAssignmentId::new(format!("P6-RA-{oid}"))
            .unwrap_or_else(|_| ResourceAssignmentId::new(format!("P6-RA-{}", idx + 1)).unwrap());
        let mut adapter_extensions = ExtensionMap::new();
        let ra_udfs = parse_pmxml_udfs(ra, &udf_type_by_oid);
        if !ra_udfs.is_empty() {
            let _ = write_p6_extension_field(&mut adapter_extensions, EXT_UDFS, &ra_udfs);
        }
        resource_assignments.push(ResourceAssignment {
            resource_assignment_id: ra_id,
            project_id: project_id.clone(),
            activity_id: aid.clone(),
            resource_id: rid.clone(),
            cost_account_id: ra
                .field("CostAccountObjectId")
                .and_then(|o| acct_by_oid.get(o).cloned()),
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: ra
                .field("PlannedUnits")
                .and_then(|v| ExactDecimal::parse(v).ok()),
            actual_quantity: ra
                .field("ActualUnits")
                .and_then(|v| ExactDecimal::parse(v).ok()),
            remaining_quantity: ra
                .field("RemainingUnits")
                .and_then(|v| ExactDecimal::parse(v).ok()),
            planned_cost: parse_cost("PlannedCost"),
            actual_cost: parse_cost("ActualCost"),
            remaining_cost: parse_cost("RemainingCost"),
            adapter_extensions,
        });
    }

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = calendars;
    model.cost_accounts = cost_accounts;
    model.resources = resources;
    model.activities = activities;
    model.dependencies = dependencies;
    model.constraints = constraints;
    model.resource_assignments = resource_assignments;
    model.calculation_results = None; // Never trust/import host CPM outputs as CEMP calculation_results.
    model.revision = CempRevisionBinding {
        cemp_project_id: None,
        cemp_project_revision: None,
        schedule_revision: 1,
        model_sha256: None,
        source_artifacts: vec![ArtifactProvenanceRef {
            artifact_id: format!(
                "PMXML-{}",
                &doc.source_sha256[..12.min(doc.source_sha256.len())]
            ),
            path: "source.xml".to_string(),
            sha256: doc.source_sha256.clone(),
            artifact_type: Some("primavera_p6_pmxml".to_string()),
            description: Some(format!(
                "Read-only Oracle Primavera P6 PMXML v{} payload",
                doc.inferred_version.as_deref().unwrap_or("unknown")
            )),
        }],
        export_artifacts: Vec::new(),
    };
    model.authority_status = ScheduleAuthorityStatus::Draft;

    let mut root_p6_ext = BTreeMap::new();
    root_p6_ext.insert("pmxml_namespace".to_string(), json!(doc.namespace));
    root_p6_ext.insert("pmxml_version".to_string(), json!(doc.inferred_version));
    root_p6_ext.insert("selected_p6_proj_id".to_string(), json!(selected_proj_oid));
    root_p6_ext.insert("source_sha256".to_string(), json!(doc.source_sha256));
    model
        .adapter_extensions
        .insert("primavera_p6".to_string(), root_p6_ext);

    if !code_types_out.is_empty() {
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_ACTIVITY_CODE_TYPES,
            &code_types_out,
        );
    }
    if !code_values_out.is_empty() {
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_ACTIVITY_CODE_VALUES,
            &code_values_out,
        );
    }
    if !udf_defs_out.is_empty() {
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_UDF_DEFINITIONS,
            &udf_defs_out,
        );
    }

    if let Some(bl) = doc.baseline_projects.iter().find(|bp| {
        bp.field("OriginalProjectObjectId") == Some(selected_proj_oid.as_str())
            || selected_proj_node.field("CurrentBaselineProjectObjectId") == bp.field("ObjectId")
    }) {
        let bl_acts = bl
            .children
            .iter()
            .filter(|c| c.name == "Activity")
            .map(|ba| PrimaveraBaselineActivitySnapshot {
                activity_code: ba
                    .field("Id")
                    .or_else(|| ba.field("ObjectId"))
                    .unwrap_or("?")
                    .to_string(),
                name: ba.field("Name").unwrap_or("").to_string(),
                p6_task_id: ba.field("ObjectId").map(ToString::to_string),
                planned_start: ba.field("PlannedStartDate").map(ToString::to_string),
                planned_finish: ba.field("PlannedFinishDate").map(ToString::to_string),
                planned_duration_hours: ba
                    .field("PlannedDuration")
                    .and_then(|d| ExactDecimal::parse(d).ok()),
                actual_start: ba.field("ActualStartDate").map(ToString::to_string),
                actual_finish: ba.field("ActualFinishDate").map(ToString::to_string),
            })
            .collect();
        let bl_summary = PrimaveraBaselineSummary {
            baseline_id: format!("P6-BL-{}", bl.field("ObjectId").unwrap_or("0")),
            p6_baseline_proj_id: bl.field("ObjectId").map(ToString::to_string),
            short_name: bl.field("Id").unwrap_or("BL").to_string(),
            name: bl.field("Name").unwrap_or("Baseline").to_string(),
            baseline_type: None,
            is_embedded_in_source: true,
            data_date: bl.field("DataDate").map(ToString::to_string),
            planned_start: bl.field("PlannedStartDate").map(ToString::to_string),
            planned_finish: bl.field("MustFinishByDate").map(ToString::to_string),
            activities: bl_acts,
        };
        let _ = write_p6_extension_field(&mut model.adapter_extensions, EXT_BASELINE, &bl_summary);
    }

    let domain_validation = model.validate();
    diagnostics.extend(convert_domain_validation_issues(&domain_validation));

    let xsd_validation = options.local_xsd_bytes.as_ref().map(|xsd| {
        let ev = validate_pmxml_against_local_xsd(bytes, xsd, "Caller-supplied local XSD");
        if !ev.validated_ok {
            for err in &ev.errors {
                diagnostics.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Syntax,
                    code: "PMXML_XSD_VALIDATION_FAILED".to_string(),
                    table: None,
                    row_index: None,
                    source_line: None,
                    field: None,
                    entity_id: None,
                    message: err.clone(),
                    remediation: Some("Verify PMXML against local Oracle XSD schema.".to_string()),
                });
            }
        }
        ev
    });

    let has_errors = diagnostics.iter().any(|d| {
        matches!(
            d.severity,
            XerAuditSeverity::Error | XerAuditSeverity::Fatal
        )
    });
    let xsd_ok = xsd_validation.as_ref().is_none_or(|ev| ev.validated_ok);
    let is_valid = foreign_keys_verified && domain_validation.is_valid && !has_errors && xsd_ok;

    if is_valid {
        model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    }

    let canonical_model_sha256 = model.canonical_sha256().ok();
    if let Some(ref sha) = canonical_model_sha256 {
        model.revision.model_sha256 = Some(sha.clone());
    }

    let recalculated_cpm = if options.compute_cpm_after_import && is_valid {
        match ScheduleEngine::calculate(&model) {
            Ok(out) => Some(out),
            Err(ScheduleEngineError::Validation(ScheduleValidationError::InvalidModel(v))) => {
                diagnostics.extend(convert_domain_validation_issues(&v));
                None
            }
            Err(err) => {
                diagnostics.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::DomainValidation,
                    code: "CEMP_CPM_RECALCULATION_FAILED".to_string(),
                    table: None,
                    row_index: None,
                    source_line: None,
                    field: None,
                    entity_id: None,
                    message: format!("CEMP CPM recalculation failed after PMXML import: {err}"),
                    remediation: None,
                });
                None
            }
        }
    } else {
        None
    };

    let entity_counts = PrimaveraExportEntityCounts {
        project_count: 1,
        wbs_count: model.wbs.len(),
        calendar_count: model.calendars.len(),
        activity_count: model.activities.len(),
        dependency_count: model.dependencies.len(),
        constraint_count: model.constraints.len(),
        resource_count: model.resources.len(),
        resource_assignment_count: model.resource_assignments.len(),
        currency_count: doc.currencies.len(),
        cost_account_count: model.cost_accounts.len(),
        activity_code_type_count: code_types_out.len(),
        activity_code_value_count: code_values_out.len(),
        activity_code_assignment_count: model
            .activities
            .iter()
            .filter_map(|a| {
                crate::p6_extensions::read_p6_extension_field::<
                    Vec<PrimaveraActivityCodeAssignment>,
                >(&a.adapter_extensions, EXT_ACTIVITY_CODES)
                .ok()
                .flatten()
            })
            .map(|v| v.len())
            .sum(),
        udf_type_count: udf_defs_out.len(),
        udf_value_count: 0,
        baseline_activity_count: 0,
    };

    let audit = PmxmlAuditReport {
        source_sha256: doc.source_sha256.clone(),
        namespace: doc.namespace.clone(),
        inferred_version: doc.inferred_version.clone(),
        selected_project_object_id: selected_proj_oid.clone(),
        selected_project_id: selected_proj_code.clone(),
        syntax_well_formed: true,
        foreign_keys_verified,
        xsd_validation,
        is_valid,
        entity_counts,
        diagnostics,
    };

    let provenance = PmxmlImportProvenance {
        schema_version: PMXML_IMPORT_PROVENANCE_SCHEMA_VERSION.to_string(),
        source_sha256: doc.source_sha256,
        byte_len: doc.byte_len,
        namespace: doc.namespace,
        inferred_version: doc.inferred_version,
        selected_project_object_id: selected_proj_oid,
        selected_project_id: selected_proj_code,
        canonical_model_sha256,
        imported_at: options.imported_at,
        object_counts: doc.object_counts,
        authority_boundary_note: "Read-only Oracle Primavera P6 PMXML import; host dates/floats are never placed into ScheduleCalculationResult.".to_string(),
    };

    Ok(PmxmlReadResult {
        model,
        audit,
        provenance,
        recalculated_cpm,
    })
}

/// Compares declared shared fields across an XER-mapped [`ScheduleModel`] and a
/// PMXML-mapped [`ScheduleModel`], returning blocking differences if any diverge.
pub fn compare_xer_and_pmxml_shared_fields(
    xer_model: &ScheduleModel,
    pmxml_model: &ScheduleModel,
) -> SharedFieldParityReport {
    let report = crate::host_roundtrip::compare_schedule_roundtrip(
        xer_model,
        pmxml_model,
        crate::host_roundtrip::HostRoundTripPhase::BeforeScheduleFidelity,
    );
    let differences: Vec<SharedFieldParityDifference> = report
        .before_schedule_deltas
        .into_iter()
        .map(|d| SharedFieldParityDifference {
            entity_kind: d.entity_kind,
            stable_key: d.stable_key,
            field: d.field,
            xer_value: d.source_value,
            pmxml_value: d.target_value,
            blocking: true,
        })
        .collect();
    let blocking_difference_count = differences.len();
    SharedFieldParityReport {
        passed: blocking_difference_count == 0,
        blocking_difference_count,
        differences,
    }
}
