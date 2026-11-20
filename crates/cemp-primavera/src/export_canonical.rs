//! Shared canonical mapping, M7.4 export eligibility enforcement, and deterministic
//! Primavera P6 numeric ID allocation consumed by both XER and PMXML exporters.

use crate::export_profile::{
    ComparisonEquivalence, ExportAuthorizationPolicy, ExportDiagnosticSeverity,
    ExportIdMappingEntry, ExportIdMappingManifest, FeatureLossRecord, IdAllocationOrigin,
    PrimaveraExportCapabilities, PrimaveraExportDiagnostic, PrimaveraExportEntityCounts,
    PrimaveraExportFormat, PrimaveraExportMode,
};
use crate::p6_extensions::{
    read_p6_extension_field, PrimaveraActivityCodeAssignment, PrimaveraActivityCodeType,
    PrimaveraActivityCodeValue, PrimaveraBaselineSummary, PrimaveraUdfDataType,
    PrimaveraUdfDefinition, PrimaveraUdfTargetTable, PrimaveraUdfValue, EXT_ACTIVITY_CODES,
    EXT_ACTIVITY_CODE_TYPES, EXT_ACTIVITY_CODE_VALUES, EXT_BASELINE, EXT_P6_ACCT_ID, EXT_UDFS,
    EXT_UDF_DEFINITIONS, PRIMAVERA_EXT_KEY,
};
use cemp_schedule::{
    check_schedule_export_eligibility, Activity, ActivityStatus, ActivityType, Calendar,
    CalendarExceptionKind, CalendarId, CalendarType, ConstraintScope, ConstraintType, CostAccount,
    CostAccountId, CostAmount, Dependency, ExactDecimal, ExportEligibilityReport,
    ExportEligibilityStatus, ExtensionMap, ExtractionBatch, ExtractionLimits, HumanReviewRecord,
    LagCalendarBasis, PercentCompleteType, RelationshipType, Resource, ResourceAssignment,
    ResourceType, ResourceUnit, ScheduleConstraint, ScheduleDateTime, ScheduleDuration,
    ScheduleModel, SignedDuration, TimeZoneId, WbsElement, Weekday, WorkingInterval,
};
use chrono::{Datelike, NaiveDate};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Caller authorization context enforcing M7.4 provenance and approval rules before export.
#[derive(Debug, Clone)]
pub struct ExportAuthorizationContext<'a> {
    pub policy: ExportAuthorizationPolicy,
    pub extraction_batch: Option<&'a ExtractionBatch>,
    pub human_review: Option<&'a HumanReviewRecord>,
    pub limits: ExtractionLimits,
}

impl<'a> Default for ExportAuthorizationContext<'a> {
    fn default() -> Self {
        Self {
            policy: ExportAuthorizationPolicy::SourceAware,
            extraction_batch: None,
            human_review: None,
            limits: ExtractionLimits::default(),
        }
    }
}

/// Pre-resolved numeric ID pools preserved from an optional XER template or prior session.
#[derive(Debug, Clone, Default)]
pub struct ReservedP6Ids {
    pub reserved_by_table: BTreeMap<String, BTreeSet<u64>>,
    pub template_currency_ids: BTreeMap<String, u64>,
    pub template_unit_ids: BTreeMap<String, u64>,
}

/// Deterministic P6 numeric ID allocator & collision detector.
#[derive(Debug, Clone)]
pub struct P6IdRegistry {
    used: BTreeMap<String, BTreeSet<u64>>,
    next_cursor: BTreeMap<String, u64>,
    assigned: BTreeMap<(String, String), u64>,
    entries: Vec<ExportIdMappingEntry>,
}

impl P6IdRegistry {
    pub fn new(reserved: &ReservedP6Ids) -> Self {
        let mut used = reserved.reserved_by_table.clone();
        let mut next_cursor = BTreeMap::new();
        for (tbl, set) in &used {
            let max_val = set.iter().copied().max().unwrap_or(0);
            next_cursor.insert(tbl.clone(), max_val.saturating_add(1).max(1));
        }
        for tbl in [
            "PROJECT", "PROJWBS", "CALENDAR", "ACCOUNT", "ACTVTYPE", "ACTVCODE", "UDFTYPE", "TASK",
            "TASKPRED", "RSRC", "RSRCRATE", "TASKRSRC", "CURRTYPE", "UMEASURE",
        ] {
            used.entry(tbl.to_string()).or_default();
            next_cursor.entry(tbl.to_string()).or_insert(1);
        }
        Self {
            used,
            next_cursor,
            assigned: BTreeMap::new(),
            entries: Vec::new(),
        }
    }

    /// Assigns or preserves a numeric P6 ID deterministically for `(table, cemp_id)`.
    #[allow(clippy::too_many_arguments)]
    pub fn assign_or_preserve(
        &mut self,
        table: &str,
        entity_type: &str,
        cemp_id: &str,
        explicit_original: Option<&str>,
        prefix_fallback: Option<&str>,
        preserve_existing: bool,
        diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
    ) -> u64 {
        let key = (table.to_string(), cemp_id.to_string());
        if let Some(&existing) = self.assigned.get(&key) {
            return existing;
        }

        let candidate_raw =
            explicit_original.or_else(|| prefix_fallback.and_then(|pfx| cemp_id.strip_prefix(pfx)));

        let table_used = self.used.entry(table.to_string()).or_default();

        if preserve_existing {
            if let Some(raw) = candidate_raw {
                if let Ok(parsed) = raw.trim().parse::<u64>() {
                    if parsed > 0 {
                        if !table_used.contains(&parsed) {
                            table_used.insert(parsed);
                            let cur = self.next_cursor.entry(table.to_string()).or_insert(1);
                            if *cur <= parsed {
                                *cur = parsed.saturating_add(1);
                            }
                            self.assigned.insert(key, parsed);
                            self.entries.push(ExportIdMappingEntry {
                                entity_type: entity_type.to_string(),
                                cemp_id: cemp_id.to_string(),
                                p6_internal_id: parsed,
                                original_p6_id: Some(raw.to_string()),
                                origin: IdAllocationOrigin::PreservedOriginalP6,
                                reason: format!(
                                    "Preserved existing P6 {table} ID {parsed} without collision"
                                ),
                            });
                            return parsed;
                        } else {
                            diagnostics.push(PrimaveraExportDiagnostic {
                                severity: ExportDiagnosticSeverity::Warning,
                                code: "EXPORT_P6_ID_COLLISION_REALLOCATED".to_string(),
                                entity_kind: Some(entity_type.to_string()),
                                entity_id: Some(cemp_id.to_string()),
                                field: None,
                                message: format!(
                                    "Original P6 {table} ID '{parsed}' for '{cemp_id}' collided with an already claimed/template ID; deterministically allocating a fresh non-colliding ID."
                                ),
                                remediation: Some(
                                    "Review ExportIdMappingManifest if stable ID round-trip is required."
                                        .to_string(),
                                ),
                            });
                        }
                    }
                }
            }
        }

        let mut next = *self.next_cursor.get(table).unwrap_or(&1);
        while next == 0 || table_used.contains(&next) {
            next = next.saturating_add(1);
        }
        table_used.insert(next);
        self.next_cursor
            .insert(table.to_string(), next.saturating_add(1));
        self.assigned.insert(key, next);
        self.entries.push(ExportIdMappingEntry {
            entity_type: entity_type.to_string(),
            cemp_id: cemp_id.to_string(),
            p6_internal_id: next,
            original_p6_id: candidate_raw.map(ToString::to_string),
            origin: IdAllocationOrigin::AllocatedDeterministic,
            reason: if preserve_existing {
                format!("Deterministically allocated new P6 {table} ID {next}")
            } else {
                format!("Allocated fresh P6 {table} ID {next} (id preservation disabled)")
            },
        });
        next
    }

    pub fn into_manifest(mut self) -> ExportIdMappingManifest {
        self.entries.sort();
        ExportIdMappingManifest {
            entries: self.entries,
        }
    }
}

/// Shared canonical representation consumed by both XER and PMXML serializers.
#[derive(Debug, Clone)]
pub struct CanonicalExportPackage {
    pub source_model_sha256: String,
    pub source_schedule_revision: u64,
    pub source_cemp_project_id: Option<String>,
    pub source_document_hashes: BTreeMap<String, String>,
    pub human_review_id: Option<String>,
    pub human_review_sha256: Option<String>,
    pub eligibility: ExportEligibilityReport,
    pub currencies: Vec<ExportCurrency>,
    pub units: Vec<ExportUnit>,
    pub calendars: Vec<ExportCalendar>,
    pub cost_accounts: Vec<ExportCostAccount>,
    pub project: ExportProject,
    pub wbs: Vec<ExportWbs>,
    pub activities: Vec<ExportActivity>,
    pub dependencies: Vec<ExportDependency>,
    pub resources: Vec<ExportResource>,
    pub resource_assignments: Vec<ExportResourceAssignment>,
    pub activity_code_types: Vec<ExportActivityCodeType>,
    pub activity_code_values: Vec<ExportActivityCodeValue>,
    pub activity_code_assignments: Vec<ExportActivityCodeAssignment>,
    pub udf_types: Vec<ExportUdfType>,
    pub udf_values: Vec<ExportUdfValue>,
    pub baseline: Option<ExportBaselineProject>,
    pub id_manifest: ExportIdMappingManifest,
    pub entity_counts: PrimaveraExportEntityCounts,
    pub diagnostics: Vec<PrimaveraExportDiagnostic>,
    pub feature_notes: Vec<FeatureLossRecord>,
}

#[derive(Debug, Clone)]
pub struct ExportCurrency {
    pub p6_curr_id: u64,
    pub code: String,
    pub symbol: String,
    pub from_template: bool,
}

#[derive(Debug, Clone)]
pub struct ExportUnit {
    pub p6_unit_id: u64,
    pub abbrev: String,
    pub name: String,
    pub from_template: bool,
}

#[derive(Debug, Clone)]
pub struct ExportCostAccount {
    pub cemp_id: String,
    pub p6_acct_id: u64,
    pub parent_p6_acct_id: Option<u64>,
    pub account_code: String,
    pub name: String,
    pub description: Option<String>,
    pub seq_num: u32,
}

#[derive(Debug, Clone)]
pub struct ExportActivityCodeType {
    pub cemp_id: String,
    pub p6_actv_code_type_id: u64,
    pub p6_proj_id: Option<u64>,
    pub name: String,
    pub xer_scope: &'static str,
    pub pmxml_scope: &'static str,
    pub short_len: u32,
    pub seq_num: u32,
}

#[derive(Debug, Clone)]
pub struct ExportActivityCodeValue {
    pub cemp_id: String,
    pub p6_actv_code_id: u64,
    pub p6_actv_code_type_id: u64,
    pub parent_p6_actv_code_id: Option<u64>,
    pub short_name: String,
    pub name: String,
    pub seq_num: u32,
}

#[derive(Debug, Clone)]
pub struct ExportActivityCodeAssignment {
    pub p6_task_id: u64,
    pub p6_actv_code_type_id: u64,
    pub p6_actv_code_id: u64,
}

#[derive(Debug, Clone)]
pub struct ExportUdfType {
    pub cemp_id: String,
    pub p6_udf_type_id: u64,
    pub target_table: PrimaveraUdfTargetTable,
    pub xer_table_name: &'static str,
    pub pmxml_subject_area: &'static str,
    pub name: String,
    pub label: String,
    pub data_type: PrimaveraUdfDataType,
    pub xer_logical_data_type: &'static str,
    pub pmxml_data_type: &'static str,
    pub super_flag: bool,
}

#[derive(Debug, Clone)]
pub struct ExportUdfValue {
    pub p6_udf_type_id: u64,
    pub target_table: PrimaveraUdfTargetTable,
    pub xer_table_name: &'static str,
    pub fk_p6_id: u64,
    pub p6_proj_id: u64,
    pub data_type: PrimaveraUdfDataType,
    pub text_value: Option<String>,
    pub number_value: Option<ExactDecimal>,
    pub date_value: Option<String>,
    pub code_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExportBaselineActivity {
    pub p6_task_id: u64,
    pub activity_code: String,
    pub name: String,
    pub planned_start: Option<String>,
    pub planned_finish: Option<String>,
    pub planned_duration_hours: Option<ExactDecimal>,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExportBaselineProject {
    pub baseline_id: String,
    pub p6_proj_id: u64,
    pub short_name: String,
    pub name: String,
    pub baseline_type: Option<String>,
    pub is_embedded_in_source: bool,
    pub data_date: Option<String>,
    pub planned_start: Option<String>,
    pub planned_finish: Option<String>,
    pub activities: Vec<ExportBaselineActivity>,
}

#[derive(Debug, Clone)]
pub struct ExportProject {
    pub cemp_id: String,
    pub p6_proj_id: u64,
    pub short_name: String,
    pub name: String,
    pub planned_start: Option<String>,
    pub planned_finish: Option<String>,
    pub data_date: Option<String>,
    pub default_p6_clndr_id: Option<u64>,
    pub base_currency_id: u64,
    pub base_currency_code: String,
    pub sum_base_p6_proj_id: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ExportWbs {
    pub cemp_id: String,
    pub p6_wbs_id: u64,
    pub parent_p6_wbs_id: Option<u64>,
    pub wbs_code: String,
    pub name: String,
    pub seq_num: u32,
    pub is_project_root_node: bool,
}

#[derive(Debug, Clone)]
pub struct ExportCalendarException {
    pub excel_serial: i64,
    pub iso_date: String,
    pub is_working: bool,
    pub intervals: Vec<WorkingInterval>,
}

#[derive(Debug, Clone)]
pub struct ExportCalendar {
    pub cemp_id: String,
    pub p6_clndr_id: u64,
    pub p6_clndr_type: &'static str,
    pub p6_proj_id: Option<u64>,
    pub name: String,
    pub is_default: bool,
    pub week_days: BTreeMap<Weekday, Vec<WorkingInterval>>,
    pub exceptions: Vec<ExportCalendarException>,
}

#[derive(Debug, Clone)]
pub struct ExportConstraintInfo {
    pub p6_type: &'static str,
    pub date_str: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExportActivity {
    pub cemp_id: String,
    pub p6_task_id: u64,
    pub p6_wbs_id: Option<u64>,
    pub p6_clndr_id: Option<u64>,
    pub p6_acct_id: Option<u64>,
    pub activity_code: String,
    pub name: String,
    pub p6_task_type: &'static str,
    pub p6_status_code: &'static str,
    pub p6_pct_type: &'static str,
    pub original_duration_hours: ExactDecimal,
    pub remaining_duration_hours: Option<ExactDecimal>,
    pub actual_duration_hours: Option<ExactDecimal>,
    pub percent_complete: Option<ExactDecimal>,
    pub planned_start: Option<String>,
    pub planned_finish: Option<String>,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub primary_constraint: Option<ExportConstraintInfo>,
    pub secondary_constraint: Option<ExportConstraintInfo>,
}

#[derive(Debug, Clone)]
pub struct ExportDependency {
    pub cemp_id: String,
    pub p6_task_pred_id: u64,
    pub pred_p6_task_id: u64,
    pub succ_p6_task_id: u64,
    pub p6_pred_type: &'static str,
    pub relationship_type: RelationshipType,
    pub lag_hours: ExactDecimal,
}

#[derive(Debug, Clone)]
pub struct ExportResource {
    pub cemp_id: String,
    pub p6_rsrc_id: u64,
    pub p6_rate_id: u64,
    pub code: String,
    pub name: String,
    pub notes: Option<String>,
    pub p6_rsrc_type: &'static str,
    pub p6_unit_id: u64,
    pub p6_curr_id: u64,
    pub p6_clndr_id: Option<u64>,
    pub unit_cost: Option<ExactDecimal>,
    pub max_qty_per_hr: Option<ExactDecimal>,
}

#[derive(Debug, Clone)]
pub struct ExportResourceAssignment {
    pub cemp_id: String,
    pub p6_taskrsrc_id: u64,
    pub p6_task_id: u64,
    pub p6_rsrc_id: u64,
    pub p6_curr_id: u64,
    pub p6_acct_id: Option<u64>,
    pub planned_qty: Option<ExactDecimal>,
    pub actual_qty: Option<ExactDecimal>,
    pub remaining_qty: Option<ExactDecimal>,
    pub planned_cost: Option<ExactDecimal>,
    pub actual_cost: Option<ExactDecimal>,
    pub remaining_cost: Option<ExactDecimal>,
}

/// Evaluates authorization, validation, provenance, and canonical mapping into [`CanonicalExportPackage`].
#[allow(clippy::too_many_arguments)]
pub fn build_canonical_export_package(
    model: &ScheduleModel,
    format: PrimaveraExportFormat,
    capabilities: &PrimaveraExportCapabilities,
    mode: PrimaveraExportMode,
    preserve_existing_p6_ids: bool,
    reserved: &ReservedP6Ids,
    auth: &ExportAuthorizationContext<'_>,
) -> CanonicalExportPackage {
    let mut diagnostics: Vec<PrimaveraExportDiagnostic> = Vec::new();
    let mut feature_notes: Vec<FeatureLossRecord> = Vec::new();

    if !capabilities.is_supported {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "EXPORT_UNSUPPORTED_VERSION".to_string(),
            entity_kind: Some("VersionProfile".to_string()),
            entity_id: None,
            field: Some("target_version".to_string()),
            message: format!(
                "Primavera target version '{:?}' is unsupported for {:?}; refusing silent fallback.",
                capabilities.version, format
            ),
            remediation: Some(
                "Select a supported PrimaveraExportVersion (20.12..=24.12).".to_string(),
            ),
        });
    }

    let source_model_sha256 = model.canonical_sha256().unwrap_or_else(|e| {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "EXPORT_MODEL_HASH_FAILED".to_string(),
            entity_kind: Some("ScheduleModel".to_string()),
            entity_id: Some(model.project.project_id.as_str().to_string()),
            field: None,
            message: format!("Failed to compute canonical ScheduleModel SHA-256: {e}"),
            remediation: None,
        });
        String::new()
    });

    let eligibility = evaluate_authorization(model, auth, &source_model_sha256, &mut diagnostics);

    if !model.exchange_rates.is_empty() {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Error,
            code: "EXPORT_UNSUPPORTED_FX_RATES".to_string(),
            entity_kind: Some("ExchangeRateRecord".to_string()),
            entity_id: None,
            field: Some("exchange_rates".to_string()),
            message: format!(
                "{} ExchangeRateRecord entries are not exported to P6 exchange tables.",
                model.exchange_rates.len()
            ),
            remediation: None,
        });
        feature_notes.push(FeatureLossRecord {
            entity_kind: "ExchangeRateRecord".to_string(),
            entity_id: None,
            field: "exchange_rates".to_string(),
            equivalence: ComparisonEquivalence::UnsupportedDroppedOrBlocked,
            detail: "Offline FX table provenance not mapped to Primavera output".to_string(),
        });
    }

    let mut registry = P6IdRegistry::new(reserved);

    // Build currencies (template first + project/resource additions).
    let mut currency_map: BTreeMap<String, ExportCurrency> = BTreeMap::new();
    for (code, id) in &reserved.template_currency_ids {
        currency_map.insert(
            code.clone(),
            ExportCurrency {
                p6_curr_id: *id,
                code: code.clone(),
                symbol: default_currency_symbol(code).to_string(),
                from_template: true,
            },
        );
    }

    let mut required_currencies: BTreeSet<String> = BTreeSet::new();
    required_currencies.insert(model.project.base_currency.as_str().to_string());
    for res in &model.resources {
        if let Some(c) = &res.default_currency {
            required_currencies.insert(c.as_str().to_string());
        }
        if let Some(money) = res.unit_cost.as_known() {
            required_currencies.insert(money.currency.as_str().to_string());
        }
    }
    for asn in &model.resource_assignments {
        for cost in [&asn.planned_cost, &asn.actual_cost, &asn.remaining_cost] {
            if let Some(money) = cost.as_known() {
                required_currencies.insert(money.currency.as_str().to_string());
            }
        }
    }
    for code in required_currencies {
        if !currency_map.contains_key(&code) {
            let cid = registry.assign_or_preserve(
                "CURRTYPE",
                "Currency",
                &code,
                None,
                None,
                preserve_existing_p6_ids,
                &mut diagnostics,
            );
            currency_map.insert(
                code.clone(),
                ExportCurrency {
                    p6_curr_id: cid,
                    code: code.clone(),
                    symbol: default_currency_symbol(&code).to_string(),
                    from_template: false,
                },
            );
        }
    }

    // Build units of measure.
    let mut unit_map: BTreeMap<String, ExportUnit> = BTreeMap::new();
    for (abbr, id) in &reserved.template_unit_ids {
        unit_map.insert(
            abbr.clone(),
            ExportUnit {
                p6_unit_id: *id,
                abbrev: abbr.clone(),
                name: abbr.clone(),
                from_template: true,
            },
        );
    }

    // Project ID.
    let orig_proj_id = model
        .project
        .adapter_extensions
        .get("primavera_p6")
        .and_then(|m| m.get("p6_proj_id"))
        .and_then(|v| v.as_str());
    let p6_proj_id = registry.assign_or_preserve(
        "PROJECT",
        "Project",
        model.project.project_id.as_str(),
        orig_proj_id,
        Some("P6-PROJ-"),
        preserve_existing_p6_ids,
        &mut diagnostics,
    );

    // Calendars (sorted deterministically by calendar_id).
    let mut sorted_calendars: Vec<&Calendar> = model.calendars.iter().collect();
    sorted_calendars.sort_by(|a, b| a.calendar_id.cmp(&b.calendar_id));

    let mut calendar_p6_ids: BTreeMap<CalendarId, u64> = BTreeMap::new();
    let mut export_calendars: Vec<ExportCalendar> = Vec::with_capacity(sorted_calendars.len());
    for cal in &sorted_calendars {
        let orig_cal = cal
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_clndr_id"))
            .and_then(|v| v.as_str());
        let p6_cid = registry.assign_or_preserve(
            "CALENDAR",
            "Calendar",
            cal.calendar_id.as_str(),
            orig_cal,
            Some("P6-CAL-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );
        calendar_p6_ids.insert(cal.calendar_id.clone(), p6_cid);
    }
    for cal in sorted_calendars {
        let p6_cid = calendar_p6_ids[&cal.calendar_id];
        let is_default = model
            .project
            .default_calendar_id
            .as_ref()
            .is_some_and(|def_id| def_id == &cal.calendar_id);
        export_calendars.push(map_calendar(
            cal,
            p6_cid,
            p6_proj_id,
            is_default,
            &mut diagnostics,
            &mut feature_notes,
        ));
    }

    let base_curr_code = model.project.base_currency.as_str().to_string();
    let base_currency_id = currency_map[&base_curr_code].p6_curr_id;
    let default_p6_clndr_id = model
        .project
        .default_calendar_id
        .as_ref()
        .and_then(|id| calendar_p6_ids.get(id).copied());

    let format_dt = |dt_opt: Option<&ScheduleDateTime>,
                     ent: &str,
                     ent_id: &str,
                     fld: &str,
                     diags: &mut Vec<PrimaveraExportDiagnostic>|
     -> Option<String> {
        let dt = dt_opt?;
        match schedule_datetime_to_p6_str(dt, format) {
            Ok(s) => Some(s),
            Err(reason) => {
                diags.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Error,
                    code: "EXPORT_UNREPRESENTABLE_DATETIME".to_string(),
                    entity_kind: Some(ent.to_string()),
                    entity_id: Some(ent_id.to_string()),
                    field: Some(fld.to_string()),
                    message: reason,
                    remediation: None,
                });
                None
            }
        }
    };

    let mut project = ExportProject {
        cemp_id: model.project.project_id.as_str().to_string(),
        p6_proj_id,
        short_name: model.project.project_code.clone(),
        name: model.project.name.clone(),
        planned_start: format_dt(
            model.project.project_start.as_ref(),
            "Project",
            model.project.project_id.as_str(),
            "project_start",
            &mut diagnostics,
        ),
        planned_finish: format_dt(
            model.project.planned_project_finish.as_ref(),
            "Project",
            model.project.project_id.as_str(),
            "planned_project_finish",
            &mut diagnostics,
        ),
        data_date: format_dt(
            model.project.data_date.as_ref(),
            "Project",
            model.project.project_id.as_str(),
            "data_date",
            &mut diagnostics,
        ),
        default_p6_clndr_id,
        base_currency_id,
        base_currency_code: base_curr_code.clone(),
        sum_base_p6_proj_id: None,
    };

    // Cost Accounts (topologically ordered parents before children).
    let (export_cost_accounts, cost_account_p6_ids) = build_export_cost_accounts(
        model,
        &mut registry,
        preserve_existing_p6_ids,
        &mut diagnostics,
    );

    // Project-level constraints are not natively supported on XER/PMXML Project rows without losing semantics.
    for c in model
        .constraints
        .iter()
        .filter(|c| matches!(c.scope, ConstraintScope::Project(_)))
    {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Error,
            code: "EXPORT_UNSUPPORTED_PROJECT_CONSTRAINT".to_string(),
            entity_kind: Some("ScheduleConstraint".to_string()),
            entity_id: Some(c.constraint_id.as_str().to_string()),
            field: Some("scope".to_string()),
            message: format!(
                "Project-scoped constraint '{}' ({:?}) cannot be represented directly on Primavera PROJECT/TASK records.",
                c.constraint_id, c.constraint_type
            ),
            remediation: Some(
                "Attach contractual milestones with Hard MandatoryFinish/MandatoryStart constraints on activities instead."
                    .to_string(),
            ),
        });
    }

    // WBS: assign IDs deterministically, sort parents before children iteratively.
    let ordered_wbs = sort_wbs_topological_iterative(&model.wbs);
    let mut wbs_p6_ids = BTreeMap::new();
    for node in &ordered_wbs {
        let orig = node
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_wbs_id"))
            .and_then(|v| v.as_str());
        let id = registry.assign_or_preserve(
            "PROJWBS",
            "WbsElement",
            node.wbs_id.as_str(),
            orig,
            Some("P6-WBS-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );
        wbs_p6_ids.insert(node.wbs_id.clone(), id);
    }
    let export_wbs: Vec<ExportWbs> = ordered_wbs
        .iter()
        .map(|node| ExportWbs {
            cemp_id: node.wbs_id.as_str().to_string(),
            p6_wbs_id: wbs_p6_ids[&node.wbs_id],
            parent_p6_wbs_id: node
                .parent_wbs_id
                .as_ref()
                .and_then(|pid| wbs_p6_ids.get(pid).copied()),
            wbs_code: node.wbs_code.clone(),
            name: node.name.clone(),
            seq_num: node.display_order,
            is_project_root_node: node.parent_wbs_id.is_none(),
        })
        .collect();

    // Group activity constraints deterministically (max 2 constraint slots in Primavera P6).
    let mut constraints_by_act: BTreeMap<&cemp_schedule::ActivityId, Vec<&ScheduleConstraint>> =
        BTreeMap::new();
    for c in &model.constraints {
        if let ConstraintScope::Activity(aid) = &c.scope {
            constraints_by_act.entry(aid).or_default().push(c);
        }
    }
    for list in constraints_by_act.values_mut() {
        list.sort_by(|a, b| a.constraint_id.cmp(&b.constraint_id));
    }

    // Activities (sorted by activity_id).
    let mut sorted_activities: Vec<&Activity> = model.activities.iter().collect();
    sorted_activities.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));

    let mut activity_p6_ids = BTreeMap::new();
    for act in &sorted_activities {
        let orig = act
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_task_id"))
            .and_then(|v| v.as_str());
        let tid = registry.assign_or_preserve(
            "TASK",
            "Activity",
            act.activity_id.as_str(),
            orig,
            Some("P6-ACT-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );
        activity_p6_ids.insert(act.activity_id.clone(), tid);
    }

    // Check which activities have resource assignments (to detect unrepresentable direct control costs).
    let mut act_has_assignments: BTreeSet<&cemp_schedule::ActivityId> = BTreeSet::new();
    for asn in &model.resource_assignments {
        act_has_assignments.insert(&asn.activity_id);
    }

    let mut export_activities: Vec<ExportActivity> = Vec::with_capacity(sorted_activities.len());
    for act in sorted_activities {
        let p6_task_id = activity_p6_ids[&act.activity_id];
        let act_cstr_list = constraints_by_act
            .get(&act.activity_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if act_cstr_list.len() > 2 {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "EXPORT_TOO_MANY_ACTIVITY_CONSTRAINTS".to_string(),
                entity_kind: Some("Activity".to_string()),
                entity_id: Some(act.activity_id.as_str().to_string()),
                field: Some("constraints".to_string()),
                message: format!(
                    "Activity '{}' has {} constraints; Primavera P6 supports at most 2 constraint slots (Primary/Secondary).",
                    act.activity_code,
                    act_cstr_list.len()
                ),
                remediation: None,
            });
        }

        // Direct activity budget detection (XER TASK & canonical mapping store costs on TASKRSRC).
        for (phase_name, cost) in [
            ("budgeted_cost", &act.budgeted_cost),
            ("actual_cost", &act.actual_cost),
            ("remaining_cost", &act.remaining_cost),
        ] {
            if let CostAmount::Known(money) = cost {
                if !money.amount.is_zero() || !act_has_assignments.contains(&act.activity_id) {
                    diagnostics.push(PrimaveraExportDiagnostic {
                        severity: ExportDiagnosticSeverity::Error,
                        code: "EXPORT_UNSUPPORTED_ACTIVITY_DIRECT_COST".to_string(),
                        entity_kind: Some("Activity".to_string()),
                        entity_id: Some(act.activity_id.as_str().to_string()),
                        field: Some(phase_name.to_string()),
                        message: format!(
                            "Activity '{}' carries direct {phase_name} ({} {}), which cannot be losslessly serialized onto P6 TASK/Activity without a ResourceAssignment.",
                            act.activity_code, money.amount, money.currency
                        ),
                        remediation: Some(
                            "Model activity costs explicitly as ResourceAssignments for P6 export."
                                .to_string(),
                        ),
                    });
                    feature_notes.push(FeatureLossRecord {
                        entity_kind: "Activity".to_string(),
                        entity_id: Some(act.activity_id.as_str().to_string()),
                        field: phase_name.to_string(),
                        equivalence: ComparisonEquivalence::UnsupportedDroppedOrBlocked,
                        detail: "Direct activity monetary amount cannot serialize without TASKRSRC"
                            .to_string(),
                    });
                }
            }
        }

        if act.status == ActivityStatus::Suspended {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Warning,
                code: "EXPORT_SUSPENDED_STATUS_NORMALIZED".to_string(),
                entity_kind: Some("Activity".to_string()),
                entity_id: Some(act.activity_id.as_str().to_string()),
                field: Some("status".to_string()),
                message: format!(
                    "ActivityStatus::Suspended on '{}' maps to Primavera TK_Active / InProgress without an explicit suspend_date.",
                    act.activity_code
                ),
                remediation: None,
            });
        }

        let original_duration_hours = duration_seconds_to_exact_hours(
            act.original_duration,
            "Activity",
            act.activity_id.as_str(),
            "original_duration",
            &mut diagnostics,
        );
        let remaining_duration_hours = act.remaining_duration.map(|d| {
            duration_seconds_to_exact_hours(
                d,
                "Activity",
                act.activity_id.as_str(),
                "remaining_duration",
                &mut diagnostics,
            )
        });
        let actual_duration_hours = act.actual_duration.map(|d| {
            duration_seconds_to_exact_hours(
                d,
                "Activity",
                act.activity_id.as_str(),
                "actual_duration",
                &mut diagnostics,
            )
        });

        let p6_wbs_id = act
            .wbs_id
            .as_ref()
            .and_then(|wid| wbs_p6_ids.get(wid).copied());
        let p6_clndr_id = act
            .calendar_id
            .as_ref()
            .and_then(|cid| calendar_p6_ids.get(cid).copied())
            .or(default_p6_clndr_id);
        let p6_acct_id = resolve_cost_account_p6_id(
            act.cost_account_id.as_ref(),
            "Activity",
            act.activity_id.as_str(),
            &cost_account_p6_ids,
            &mut diagnostics,
        );

        if p6_clndr_id.is_none() && mode == PrimaveraExportMode::Strict {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Warning,
                code: "EXPORT_ACTIVITY_NO_CALENDAR".to_string(),
                entity_kind: Some("Activity".to_string()),
                entity_id: Some(act.activity_id.as_str().to_string()),
                field: Some("calendar_id".to_string()),
                message: format!(
                    "Activity '{}' has neither calendar_id nor project default_calendar_id.",
                    act.activity_code
                ),
                remediation: None,
            });
        }

        let map_cstr = |c: &ScheduleConstraint, diags: &mut Vec<PrimaveraExportDiagnostic>| {
            ExportConstraintInfo {
                p6_type: constraint_type_to_p6(c.constraint_type, c.strength, act, c, diags),
                date_str: format_dt(
                    c.constraint_date.as_ref(),
                    "ScheduleConstraint",
                    c.constraint_id.as_str(),
                    "constraint_date",
                    diags,
                ),
            }
        };

        export_activities.push(ExportActivity {
            cemp_id: act.activity_id.as_str().to_string(),
            p6_task_id,
            p6_wbs_id,
            p6_clndr_id,
            p6_acct_id,
            activity_code: act.activity_code.clone(),
            name: act.name.clone(),
            p6_task_type: match act.activity_type {
                ActivityType::TaskDependent => "TT_Task",
                ActivityType::ResourceDependent => "TT_Rsrc",
                ActivityType::StartMilestone => "TT_Mile",
                ActivityType::FinishMilestone => "TT_FinMile",
                ActivityType::LevelOfEffort => "TT_LOE",
                ActivityType::WbsSummary => "TT_WBS",
            },
            p6_status_code: match act.status {
                ActivityStatus::NotStarted => "TK_NotStart",
                ActivityStatus::InProgress | ActivityStatus::Suspended => "TK_Active",
                ActivityStatus::Completed => "TK_Complete",
            },
            p6_pct_type: match act.percent_complete_type {
                PercentCompleteType::Duration => "CP_Drtn",
                PercentCompleteType::Physical => "CP_Phys",
                PercentCompleteType::Units => "CP_Units",
            },
            original_duration_hours,
            remaining_duration_hours,
            actual_duration_hours,
            percent_complete: act.percent_complete.map(|p| p.0),
            planned_start: format_dt(
                act.planned_start.as_ref(),
                "Activity",
                act.activity_id.as_str(),
                "planned_start",
                &mut diagnostics,
            ),
            planned_finish: format_dt(
                act.planned_finish.as_ref(),
                "Activity",
                act.activity_id.as_str(),
                "planned_finish",
                &mut diagnostics,
            ),
            actual_start: format_dt(
                act.actual_start.as_ref(),
                "Activity",
                act.activity_id.as_str(),
                "actual_start",
                &mut diagnostics,
            ),
            actual_finish: format_dt(
                act.actual_finish.as_ref(),
                "Activity",
                act.activity_id.as_str(),
                "actual_finish",
                &mut diagnostics,
            ),
            primary_constraint: act_cstr_list.first().map(|c| map_cstr(c, &mut diagnostics)),
            secondary_constraint: act_cstr_list.get(1).map(|c| map_cstr(c, &mut diagnostics)),
        });
    }

    // Dependencies (sorted deterministically by dependency_id).
    let mut sorted_deps: Vec<&Dependency> = model.dependencies.iter().collect();
    sorted_deps.sort_by(|a, b| a.dependency_id.cmp(&b.dependency_id));

    let mut export_dependencies: Vec<ExportDependency> = Vec::with_capacity(sorted_deps.len());
    for dep in sorted_deps {
        let orig = dep
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_task_pred_id"))
            .and_then(|v| v.as_str());
        let pid = registry.assign_or_preserve(
            "TASKPRED",
            "Dependency",
            dep.dependency_id.as_str(),
            orig,
            Some("P6-DEP-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );

        let pred_p6_task_id = activity_p6_ids
            .get(&dep.predecessor_activity_id)
            .copied()
            .unwrap_or_else(|| {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Blocking,
                    code: "EXPORT_MISSING_PREDECESSOR_ACTIVITY".to_string(),
                    entity_kind: Some("Dependency".to_string()),
                    entity_id: Some(dep.dependency_id.as_str().to_string()),
                    field: Some("predecessor_activity_id".to_string()),
                    message: format!(
                        "Dependency '{}' references unknown predecessor '{}'.",
                        dep.dependency_id, dep.predecessor_activity_id
                    ),
                    remediation: None,
                });
                0
            });
        let succ_p6_task_id = activity_p6_ids
            .get(&dep.successor_activity_id)
            .copied()
            .unwrap_or_else(|| {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Blocking,
                    code: "EXPORT_MISSING_SUCCESSOR_ACTIVITY".to_string(),
                    entity_kind: Some("Dependency".to_string()),
                    entity_id: Some(dep.dependency_id.as_str().to_string()),
                    field: Some("successor_activity_id".to_string()),
                    message: format!(
                        "Dependency '{}' references unknown successor '{}'.",
                        dep.dependency_id, dep.successor_activity_id
                    ),
                    remediation: None,
                });
                0
            });

        if !dep.lag.is_zero()
            && !matches!(
                dep.lag_calendar_basis,
                LagCalendarBasis::PredecessorCalendar | LagCalendarBasis::ProjectDefaultCalendar
            )
        {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_UNSUPPORTED_LAG_CALENDAR_BASIS".to_string(),
                entity_kind: Some("Dependency".to_string()),
                entity_id: Some(dep.dependency_id.as_str().to_string()),
                field: Some("lag_calendar_basis".to_string()),
                message: format!(
                    "Dependency '{}' specifies non-zero lag ({}s) under {:?}, which Primavera XER/PMXML per-link lag representation cannot preserve without altering schedule semantics.",
                    dep.dependency_id,
                    dep.lag.ticks(),
                    dep.lag_calendar_basis
                ),
                remediation: Some(
                    "Do not silently convert calendar-based lag; adjust model lag basis or use Preview mode."
                        .to_string(),
                ),
            });
            feature_notes.push(FeatureLossRecord {
                entity_kind: "Dependency".to_string(),
                entity_id: Some(dep.dependency_id.as_str().to_string()),
                field: "lag_calendar_basis".to_string(),
                equivalence: ComparisonEquivalence::UnsupportedDroppedOrBlocked,
                detail: format!(
                    "{:?} cannot be serialized per-link cleanly",
                    dep.lag_calendar_basis
                ),
            });
        }

        let lag_hours = signed_duration_to_exact_hours(
            dep.lag,
            "Dependency",
            dep.dependency_id.as_str(),
            "lag",
            &mut diagnostics,
        );

        export_dependencies.push(ExportDependency {
            cemp_id: dep.dependency_id.as_str().to_string(),
            p6_task_pred_id: pid,
            pred_p6_task_id,
            succ_p6_task_id,
            p6_pred_type: match dep.relationship_type {
                RelationshipType::Fs => "PR_FS",
                RelationshipType::Ss => "PR_SS",
                RelationshipType::Ff => "PR_FF",
                RelationshipType::Sf => "PR_SF",
            },
            relationship_type: dep.relationship_type,
            lag_hours,
        });
    }

    // Resources (sorted deterministically by resource_id).
    let mut sorted_resources: Vec<&Resource> = model.resources.iter().collect();
    sorted_resources.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));

    let mut resource_p6_ids = BTreeMap::new();
    for r in &sorted_resources {
        let orig = r
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_rsrc_id"))
            .and_then(|v| v.as_str());
        let rid = registry.assign_or_preserve(
            "RSRC",
            "Resource",
            r.resource_id.as_str(),
            orig,
            Some("P6-RSRC-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );
        resource_p6_ids.insert(r.resource_id.clone(), rid);
    }

    let mut export_resources: Vec<ExportResource> = Vec::with_capacity(sorted_resources.len());
    for r in sorted_resources {
        let p6_rsrc_id = resource_p6_ids[&r.resource_id];
        let p6_rate_id = registry.assign_or_preserve(
            "RSRCRATE",
            "ResourceRate",
            r.resource_id.as_str(),
            None,
            None,
            false,
            &mut diagnostics,
        );
        let (abbr, full_name) = resource_unit_to_p6(&r.unit_of_measure);
        let key = abbr.to_ascii_lowercase();
        let p6_unit_id = if let Some(existing) = unit_map.get(&key) {
            existing.p6_unit_id
        } else {
            let uid = registry.assign_or_preserve(
                "UMEASURE",
                "UnitOfMeasure",
                &abbr,
                None,
                None,
                preserve_existing_p6_ids,
                &mut diagnostics,
            );
            unit_map.insert(
                key,
                ExportUnit {
                    p6_unit_id: uid,
                    abbrev: abbr,
                    name: full_name,
                    from_template: false,
                },
            );
            uid
        };
        let curr_code = r
            .unit_cost
            .as_known()
            .map(|m| m.currency.as_str().to_string())
            .or_else(|| r.default_currency.as_ref().map(|c| c.as_str().to_string()))
            .unwrap_or_else(|| base_curr_code.clone());
        let p6_curr_id = currency_map[&curr_code].p6_curr_id;

        let max_qty_per_hr = r
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("max_qty_per_hr"))
            .and_then(|v| {
                if let Some(s) = v.as_str() {
                    ExactDecimal::parse(s).ok()
                } else {
                    v.as_f64()
                        .and_then(|n| ExactDecimal::parse(&n.to_string()).ok())
                }
            });

        export_resources.push(ExportResource {
            cemp_id: r.resource_id.as_str().to_string(),
            p6_rsrc_id,
            p6_rate_id,
            code: r.resource_code.clone(),
            name: r.name.clone(),
            notes: r.description.clone(),
            p6_rsrc_type: match r.resource_type {
                ResourceType::Labor => "RT_Labor",
                ResourceType::Equipment => "RT_Equip",
                ResourceType::Material | ResourceType::Other => "RT_Mat",
            },
            p6_unit_id,
            p6_curr_id,
            p6_clndr_id: r
                .default_calendar_id
                .as_ref()
                .and_then(|cid| calendar_p6_ids.get(cid).copied()),
            unit_cost: r.unit_cost.as_known().map(|m| m.amount),
            max_qty_per_hr,
        });
    }

    // Resource assignments.
    let mut sorted_asns: Vec<&ResourceAssignment> = model.resource_assignments.iter().collect();
    sorted_asns.sort_by(|a, b| a.resource_assignment_id.cmp(&b.resource_assignment_id));

    let mut assignment_p6_ids = BTreeMap::new();
    let mut export_asns: Vec<ExportResourceAssignment> = Vec::with_capacity(sorted_asns.len());
    for asn in sorted_asns {
        let orig = asn
            .adapter_extensions
            .get("primavera_p6")
            .and_then(|m| m.get("p6_taskrsrc_id"))
            .and_then(|v| v.as_str());
        let trid = registry.assign_or_preserve(
            "TASKRSRC",
            "ResourceAssignment",
            asn.resource_assignment_id.as_str(),
            orig,
            Some("P6-TR-"),
            preserve_existing_p6_ids,
            &mut diagnostics,
        );
        assignment_p6_ids.insert(asn.resource_assignment_id.clone(), trid);
        let p6_task_id = activity_p6_ids.get(&asn.activity_id).copied().unwrap_or(0);
        let p6_rsrc_id = resource_p6_ids.get(&asn.resource_id).copied().unwrap_or(0);

        let asn_curr = asn
            .planned_cost
            .as_known()
            .or_else(|| asn.actual_cost.as_known())
            .or_else(|| asn.remaining_cost.as_known())
            .map(|m| m.currency.as_str().to_string())
            .unwrap_or_else(|| base_curr_code.clone());
        let p6_curr_id = currency_map
            .get(&asn_curr)
            .map(|c| c.p6_curr_id)
            .unwrap_or(base_currency_id);
        let p6_acct_id = resolve_cost_account_p6_id(
            asn.cost_account_id.as_ref(),
            "ResourceAssignment",
            asn.resource_assignment_id.as_str(),
            &cost_account_p6_ids,
            &mut diagnostics,
        );

        export_asns.push(ExportResourceAssignment {
            cemp_id: asn.resource_assignment_id.as_str().to_string(),
            p6_taskrsrc_id: trid,
            p6_task_id,
            p6_rsrc_id,
            p6_curr_id,
            p6_acct_id,
            planned_qty: asn.planned_quantity,
            actual_qty: asn.actual_quantity,
            remaining_qty: asn.remaining_quantity,
            planned_cost: asn.planned_cost.as_known().map(|m| m.amount),
            actual_cost: asn.actual_cost.as_known().map(|m| m.amount),
            remaining_cost: asn.remaining_cost.as_known().map(|m| m.amount),
        });
    }

    let (activity_code_types, activity_code_values, activity_code_assignments) =
        build_export_activity_codes(
            model,
            p6_proj_id,
            &activity_p6_ids,
            &mut registry,
            preserve_existing_p6_ids,
            &mut diagnostics,
        );

    let (udf_types, udf_values) = build_export_udfs(
        model,
        p6_proj_id,
        &wbs_p6_ids,
        &activity_p6_ids,
        &resource_p6_ids,
        &assignment_p6_ids,
        &mut registry,
        preserve_existing_p6_ids,
        &mut diagnostics,
    );

    let baseline = build_export_baseline(
        model,
        p6_proj_id,
        &mut registry,
        preserve_existing_p6_ids,
        &mut diagnostics,
        &mut feature_notes,
    );
    if let Some(ref base) = baseline {
        if !base.activities.is_empty() {
            project.sum_base_p6_proj_id = Some(base.p6_proj_id);
        }
    }

    let mut currencies: Vec<ExportCurrency> = currency_map.into_values().collect();
    currencies.sort_by_key(|c| c.p6_curr_id);
    let mut units: Vec<ExportUnit> = unit_map.into_values().collect();
    units.sort_by_key(|u| u.p6_unit_id);

    let baseline_activity_count = baseline.as_ref().map_or(0, |b| b.activities.len());
    let entity_counts = PrimaveraExportEntityCounts {
        project_count: 1,
        wbs_count: export_wbs.len(),
        calendar_count: export_calendars.len(),
        activity_count: export_activities.len(),
        dependency_count: export_dependencies.len(),
        constraint_count: export_activities
            .iter()
            .map(|a| {
                usize::from(a.primary_constraint.is_some())
                    + usize::from(a.secondary_constraint.is_some())
            })
            .sum(),
        resource_count: export_resources.len(),
        resource_assignment_count: export_asns.len(),
        currency_count: currencies.len(),
        cost_account_count: export_cost_accounts.len(),
        activity_code_type_count: activity_code_types.len(),
        activity_code_value_count: activity_code_values.len(),
        activity_code_assignment_count: activity_code_assignments.len(),
        udf_type_count: udf_types.len(),
        udf_value_count: udf_values.len(),
        baseline_activity_count,
    };

    let source_document_hashes: BTreeMap<String, String> = auth
        .human_review
        .map(|r| {
            r.bound_source_document_hashes
                .iter()
                .map(|(k, v)| (k.as_str().to_string(), v.clone()))
                .collect()
        })
        .unwrap_or_else(|| {
            model
                .revision
                .source_artifacts
                .iter()
                .map(|a| (a.artifact_id.clone(), a.sha256.clone()))
                .collect()
        });

    let human_review_id = auth.human_review.map(|r| r.review_id.as_str().to_string());
    let human_review_sha256 = auth.human_review.and_then(|r| r.canonical_sha256().ok());

    diagnostics.sort();
    diagnostics.dedup();
    feature_notes.sort();
    feature_notes.dedup();

    CanonicalExportPackage {
        source_model_sha256,
        source_schedule_revision: model.revision.schedule_revision,
        source_cemp_project_id: model.revision.cemp_project_id.clone(),
        source_document_hashes,
        human_review_id,
        human_review_sha256,
        eligibility,
        currencies,
        units,
        calendars: export_calendars,
        cost_accounts: export_cost_accounts,
        project,
        wbs: export_wbs,
        activities: export_activities,
        dependencies: export_dependencies,
        resources: export_resources,
        resource_assignments: export_asns,
        activity_code_types,
        activity_code_values,
        activity_code_assignments,
        udf_types,
        udf_values,
        baseline,
        id_manifest: registry.into_manifest(),
        entity_counts,
        diagnostics,
        feature_notes,
    }
}

fn evaluate_authorization(
    model: &ScheduleModel,
    auth: &ExportAuthorizationContext<'_>,
    computed_model_sha: &str,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> ExportEligibilityReport {
    let requires_m74_review = auth.policy == ExportAuthorizationPolicy::RequireHumanReview
        || auth.extraction_batch.is_some()
        || auth.human_review.is_some()
        || model_originates_from_pdf(model);

    if requires_m74_review {
        let report = check_schedule_export_eligibility(
            model,
            auth.extraction_batch,
            auth.human_review,
            &auth.limits,
        );
        if !report.is_eligible {
            for reason in &report.blocking_reasons {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Blocking,
                    code: format!("EXPORT_ELIGIBILITY_{:?}", report.status).to_ascii_uppercase(),
                    entity_kind: Some("HumanReview".to_string()),
                    entity_id: auth
                        .human_review
                        .map(|r| r.review_id.as_str().to_string()),
                    field: None,
                    message: reason.clone(),
                    remediation: Some(
                        "Supply a current approving M7.4 HumanReviewRecord bound to the exact canonical model SHA-256 and revision."
                            .to_string(),
                    ),
                });
            }
        }
        return report;
    }

    // Trusted non-PDF source path: enforce full strict model validation & revision hash integrity
    // without inventing a synthetic PDF review record.
    let mut reasons = Vec::new();
    if let Err(err) = model.validate_strict() {
        let msg = format!("Canonical schedule model failed strict validation: {err}");
        reasons.push(msg.clone());
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "EXPORT_INVALID_SCHEDULE_MODEL".to_string(),
            entity_kind: Some("ScheduleModel".to_string()),
            entity_id: Some(model.project.project_id.as_str().to_string()),
            field: None,
            message: msg,
            remediation: Some(
                "Fix all validation errors in ScheduleModel before export.".to_string(),
            ),
        });
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedInvalidScheduleModel,
            is_eligible: false,
            model_sha256: Some(computed_model_sha.to_string()),
            review_sha256: None,
            blocking_reasons: reasons,
        };
    }

    if let Some(declared_sha) = &model.revision.model_sha256 {
        if declared_sha != computed_model_sha {
            let msg = format!(
                "Stale model revision.model_sha256 '{declared_sha}' does not match canonical SHA '{computed_model_sha}'"
            );
            reasons.push(msg.clone());
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "EXPORT_STALE_MODEL_REVISION_HASH".to_string(),
                entity_kind: Some("RevisionBinding".to_string()),
                entity_id: Some(model.project.project_id.as_str().to_string()),
                field: Some("model_sha256".to_string()),
                message: msg,
                remediation: Some("Rebind model.revision.model_sha256 after edits.".to_string()),
            });
            return ExportEligibilityReport {
                status: ExportEligibilityStatus::BlockedStaleApproval,
                is_eligible: false,
                model_sha256: Some(computed_model_sha.to_string()),
                review_sha256: None,
                blocking_reasons: reasons,
            };
        }
    }

    ExportEligibilityReport {
        status: ExportEligibilityStatus::EligibleForExport,
        is_eligible: true,
        model_sha256: Some(computed_model_sha.to_string()),
        review_sha256: None,
        blocking_reasons: Vec::new(),
    }
}

fn model_originates_from_pdf(model: &ScheduleModel) -> bool {
    if model.revision.source_artifacts.iter().any(|art| {
        art.artifact_type
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains("pdf"))
    }) {
        return true;
    }
    model.activities.iter().any(|act| {
        act.source_provenance.as_ref().is_some_and(|p| {
            p.pdf_page.is_some()
                || p.source_document_id.is_some()
                || !p.field_provenance.is_empty()
                || p.source_document
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains("pdf"))
        })
    })
}

fn sort_wbs_topological_iterative(wbs: &[WbsElement]) -> Vec<&WbsElement> {
    let mut sorted_input: Vec<&WbsElement> = wbs.iter().collect();
    sorted_input.sort_by(|a, b| {
        (a.display_order, &a.wbs_code, &a.wbs_id).cmp(&(b.display_order, &b.wbs_code, &b.wbs_id))
    });

    let by_id: BTreeMap<&cemp_schedule::WbsId, &WbsElement> =
        sorted_input.iter().map(|w| (&w.wbs_id, *w)).collect();
    let mut children: BTreeMap<&cemp_schedule::WbsId, Vec<&WbsElement>> = BTreeMap::new();
    let mut roots: VecDeque<&WbsElement> = VecDeque::new();

    for &node in &sorted_input {
        match &node.parent_wbs_id {
            Some(pid) if by_id.contains_key(pid) => {
                children.entry(pid).or_default().push(node);
            }
            _ => roots.push_back(node),
        }
    }

    let mut result = Vec::with_capacity(sorted_input.len());
    let mut visited = BTreeSet::new();
    while let Some(node) = roots.pop_front() {
        if !visited.insert(&node.wbs_id) {
            continue;
        }
        result.push(node);
        if let Some(kids) = children.get(&node.wbs_id) {
            for &kid in kids {
                if !visited.contains(&kid.wbs_id) {
                    roots.push_back(kid);
                }
            }
        }
    }

    // Fallback for any disconnected cycle nodes so Preview diagnostics never lose rows.
    for node in sorted_input {
        if visited.insert(&node.wbs_id) {
            result.push(node);
        }
    }
    result
}

fn map_calendar(
    cal: &Calendar,
    p6_clndr_id: u64,
    p6_proj_id: u64,
    is_default: bool,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
    feature_notes: &mut Vec<FeatureLossRecord>,
) -> ExportCalendar {
    let mut week_days = BTreeMap::new();
    for day in [
        Weekday::Sunday,
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
    ] {
        let intervals = cal
            .default_working_week
            .days
            .get(&day)
            .filter(|d| d.is_working)
            .map(|d| d.intervals.clone())
            .unwrap_or_default();
        for iv in &intervals {
            if iv.start.second != 0 || iv.end.second != 0 {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Error,
                    code: "EXPORT_CALENDAR_SUBMINUTE_INTERVAL".to_string(),
                    entity_kind: Some("Calendar".to_string()),
                    entity_id: Some(cal.calendar_id.as_str().to_string()),
                    field: Some("default_working_week".to_string()),
                    message: format!(
                        "Calendar '{}' working interval {}-{} contains non-zero seconds; P6 XER clndr_data represents HH:MM resolution.",
                        cal.name, iv.start, iv.end
                    ),
                    remediation: None,
                });
            }
        }
        week_days.insert(day, intervals);
    }

    let mut exceptions: Vec<ExportCalendarException> = Vec::new();
    for holiday in &cal.holidays {
        if holiday.is_recurring_annual {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_RECURRING_HOLIDAY_UNREPRESENTABLE".to_string(),
                entity_kind: Some("Calendar".to_string()),
                entity_id: Some(cal.calendar_id.as_str().to_string()),
                field: Some("holidays".to_string()),
                message: format!(
                    "Recurring annual holiday '{}' ({}) cannot be represented losslessly as a single finite P6 calendar exception date.",
                    holiday.name, holiday.date
                ),
                remediation: Some(
                    "Expand recurring holidays into explicit CalendarException dates for the project window."
                        .to_string(),
                ),
            });
            feature_notes.push(FeatureLossRecord {
                entity_kind: "Calendar".to_string(),
                entity_id: Some(cal.calendar_id.as_str().to_string()),
                field: "holidays.is_recurring_annual".to_string(),
                equivalence: ComparisonEquivalence::UnsupportedDroppedOrBlocked,
                detail: format!("Recurring annual rule on '{}' omitted", holiday.name),
            });
        }
        if let Some(serial) = naive_date_to_excel_serial(holiday.date.0) {
            exceptions.push(ExportCalendarException {
                excel_serial: serial,
                iso_date: holiday.date.to_string(),
                is_working: false,
                intervals: Vec::new(),
            });
        }
    }

    for exc in &cal.exceptions {
        let mut cur = exc.start_date.0;
        let max_days = 3660;
        let mut count = 0usize;
        while cur <= exc.end_date.0 {
            count += 1;
            if count > max_days {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Blocking,
                    code: "EXPORT_CALENDAR_EXCEPTION_RANGE_TOO_LARGE".to_string(),
                    entity_kind: Some("Calendar".to_string()),
                    entity_id: Some(cal.calendar_id.as_str().to_string()),
                    field: Some("exceptions".to_string()),
                    message: "Calendar exception date range exceeds 10-year expansion bound."
                        .to_string(),
                    remediation: None,
                });
                break;
            }
            if let Some(serial) = naive_date_to_excel_serial(cur) {
                exceptions.push(ExportCalendarException {
                    excel_serial: serial,
                    iso_date: cur.format("%Y-%m-%d").to_string(),
                    is_working: exc.kind == CalendarExceptionKind::Working,
                    intervals: exc.intervals.clone(),
                });
            }
            let Some(next) = cur.succ_opt() else {
                break;
            };
            cur = next;
        }
    }

    exceptions.sort_by_key(|e| (e.excel_serial, !e.is_working));
    exceptions.dedup_by_key(|e| e.excel_serial);

    let p6_clndr_type = match cal.calendar_type {
        CalendarType::Global => "CA_Base",
        CalendarType::Project | CalendarType::ActivitySpecific => "CA_Project",
        CalendarType::Resource => "CA_Rsrc",
    };

    ExportCalendar {
        cemp_id: cal.calendar_id.as_str().to_string(),
        p6_clndr_id,
        p6_clndr_type,
        p6_proj_id: if matches!(
            cal.calendar_type,
            CalendarType::Project | CalendarType::ActivitySpecific
        ) {
            Some(p6_proj_id)
        } else {
            None
        },
        name: cal.name.clone(),
        is_default,
        week_days,
        exceptions,
    }
}

fn naive_date_to_excel_serial(date: NaiveDate) -> Option<i64> {
    let epoch = NaiveDate::from_ymd_opt(1899, 12, 30)?;
    let days = (date - epoch).num_days();
    (days > 0).then_some(days)
}

fn schedule_datetime_to_p6_str(
    dt: &ScheduleDateTime,
    format: PrimaveraExportFormat,
) -> Result<String, String> {
    match dt {
        ScheduleDateTime::DateOnly(d) => match format {
            PrimaveraExportFormat::Xer => Ok(format!("{:04}-{:02}-{:02}", d.0.year(), d.0.month(), d.0.day())),
            PrimaveraExportFormat::Pmxml => {
                Err(format!(
                    "DateOnly value '{}' cannot be serialized to PMXML xsd:dateTime without fabricating a time-of-day.",
                    d
                ))
            }
        },
        ScheduleDateTime::LocalDateTime { date_time, time_zone } => {
            if let Some(tz) = time_zone {
                if tz != &TimeZoneId::utc() && format == PrimaveraExportFormat::Xer {
                    return Err(format!(
                        "Non-UTC time zone '{}' cannot be represented in Primavera XER local timestamp fields without silent shift.",
                        tz
                    ));
                }
            }
            let fmt = match format {
                PrimaveraExportFormat::Xer => "%Y-%m-%d %H:%M",
                PrimaveraExportFormat::Pmxml => "%Y-%m-%dT%H:%M:%S",
            };
            Ok(date_time.0.format(fmt).to_string())
        }
        ScheduleDateTime::Utc(ts) => {
            let fmt = match format {
                PrimaveraExportFormat::Xer => "%Y-%m-%d %H:%M",
                PrimaveraExportFormat::Pmxml => "%Y-%m-%dT%H:%M:%SZ",
            };
            Ok(ts.0.format(fmt).to_string())
        }
    }
}

fn duration_seconds_to_exact_hours(
    dur: ScheduleDuration,
    entity_kind: &str,
    entity_id: &str,
    field: &str,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> ExactDecimal {
    signed_seconds_to_exact_hours(
        dur.ticks() as i128,
        entity_kind,
        entity_id,
        field,
        diagnostics,
    )
}

fn signed_duration_to_exact_hours(
    dur: SignedDuration,
    entity_kind: &str,
    entity_id: &str,
    field: &str,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> ExactDecimal {
    signed_seconds_to_exact_hours(
        dur.ticks() as i128,
        entity_kind,
        entity_id,
        field,
        diagnostics,
    )
}

fn signed_seconds_to_exact_hours(
    secs: i128,
    entity_kind: &str,
    entity_id: &str,
    field: &str,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> ExactDecimal {
    // Convert `secs / 3600` using base-10 scale 12 exact rational check:
    // `(secs * 10^12) / 3600` has remainder 0 whenever fractional hours terminate cleanly in base 10.
    let scale_factor: i128 = 1_000_000_000_000;
    if let Some(num) = secs.checked_mul(scale_factor) {
        if num % 3_600 == 0 {
            if let Ok(dec) = ExactDecimal::from_scaled(num / 3_600, 12) {
                return dec;
            }
        }
    }
    diagnostics.push(PrimaveraExportDiagnostic {
        severity: ExportDiagnosticSeverity::Error,
        code: "EXPORT_NON_TERMINATING_DECIMAL_HOURS".to_string(),
        entity_kind: Some(entity_kind.to_string()),
        entity_id: Some(entity_id.to_string()),
        field: Some(field.to_string()),
        message: format!(
            "Duration {secs}s cannot be represented exactly as a finite base-10 hour decimal without rounding (e.g. non-terminating 1/3h)."
        ),
        remediation: Some(
            "Use minute/quarter-hour multiples representable cleanly in decimal hours."
                .to_string(),
        ),
    });
    let rounded = (secs * scale_factor) / 3_600;
    ExactDecimal::from_scaled(rounded, 12).unwrap_or(ExactDecimal::ZERO)
}

fn constraint_type_to_p6(
    ctype: ConstraintType,
    strength: cemp_schedule::ConstraintStrength,
    act: &Activity,
    cstr: &ScheduleConstraint,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> &'static str {
    if ctype.requires_date() && cstr.constraint_date.is_none() {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Blocking,
            code: "EXPORT_CONSTRAINT_MISSING_DATE".to_string(),
            entity_kind: Some("ScheduleConstraint".to_string()),
            entity_id: Some(cstr.constraint_id.as_str().to_string()),
            field: Some("constraint_date".to_string()),
            message: format!(
                "Constraint '{:?}' on activity '{}' requires an explicit constraint_date.",
                ctype, act.activity_code
            ),
            remediation: None,
        });
    }
    if strength == cemp_schedule::ConstraintStrength::Hard && !ctype.is_mandatory() {
        diagnostics.push(PrimaveraExportDiagnostic {
            severity: ExportDiagnosticSeverity::Warning,
            code: "EXPORT_CONSTRAINT_STRENGTH_NORMALIZED".to_string(),
            entity_kind: Some("ScheduleConstraint".to_string()),
            entity_id: Some(cstr.constraint_id.as_str().to_string()),
            field: Some("strength".to_string()),
            message: format!(
                "Hard constraint strength on {:?} normalized to standard Primavera P6 constraint code.",
                ctype
            ),
            remediation: None,
        });
    }
    match ctype {
        ConstraintType::AsSoonAsPossible => "CS_ASAP",
        ConstraintType::AsLateAsPossible => "CS_ALAP",
        ConstraintType::StartOn => "CS_MSO",
        ConstraintType::StartOnOrAfter => "CS_MSOA",
        ConstraintType::StartOnOrBefore => "CS_SNLT",
        ConstraintType::FinishOn => "CS_MFO",
        ConstraintType::FinishOnOrAfter => "CS_FNET",
        ConstraintType::FinishOnOrBefore => "CS_FNLT",
        ConstraintType::MandatoryStart => "CS_MSOB",
        ConstraintType::MandatoryFinish => "CS_MFOB",
    }
}

fn resource_unit_to_p6(unit: &ResourceUnit) -> (String, String) {
    match unit {
        ResourceUnit::Hours => ("hr".to_string(), "Hour".to_string()),
        ResourceUnit::PersonDays => ("pd".to_string(), "Person Day".to_string()),
        ResourceUnit::EquipmentHours => ("eh".to_string(), "Equipment Hour".to_string()),
        ResourceUnit::Days => ("day".to_string(), "Day".to_string()),
        ResourceUnit::CubicMeters => ("m3".to_string(), "Cubic Meter".to_string()),
        ResourceUnit::SquareMeters => ("m2".to_string(), "Square Meter".to_string()),
        ResourceUnit::LinearMeters => ("lm".to_string(), "Linear Meter".to_string()),
        ResourceUnit::Kilograms => ("kg".to_string(), "Kilogram".to_string()),
        ResourceUnit::Tonnes => ("t".to_string(), "Tonne".to_string()),
        ResourceUnit::Each => ("ea".to_string(), "Each".to_string()),
        ResourceUnit::LumpSum => ("ls".to_string(), "Lump Sum".to_string()),
        ResourceUnit::Custom(s) => (s.clone(), s.clone()),
    }
}

fn default_currency_symbol(code: &str) -> &'static str {
    match code {
        "USD" => "$",
        "EUR" => "EUR",
        "TRY" => "TRY",
        "GBP" => "GBP",
        _ => "$",
    }
}

fn sort_items_topological<'a, T, K, FId, FParent>(
    mut sorted_input: Vec<&'a T>,
    id_fn: FId,
    parent_fn: FParent,
) -> Vec<&'a T>
where
    K: Ord + Clone,
    FId: Fn(&'a T) -> K,
    FParent: Fn(&'a T) -> Option<K>,
{
    let by_id: BTreeMap<K, &'a T> = sorted_input.iter().map(|it| (id_fn(it), *it)).collect();
    let mut children: BTreeMap<K, Vec<&'a T>> = BTreeMap::new();
    let mut roots: VecDeque<&'a T> = VecDeque::new();

    for &node in &sorted_input {
        match parent_fn(node) {
            Some(pid) if by_id.contains_key(&pid) => {
                children.entry(pid).or_default().push(node);
            }
            _ => roots.push_back(node),
        }
    }

    let mut result = Vec::with_capacity(sorted_input.len());
    let mut visited = BTreeSet::new();
    while let Some(node) = roots.pop_front() {
        let key = id_fn(node);
        if !visited.insert(key.clone()) {
            continue;
        }
        result.push(node);
        if let Some(kids) = children.get(&key) {
            for &kid in kids {
                if !visited.contains(&id_fn(kid)) {
                    roots.push_back(kid);
                }
            }
        }
    }
    for node in sorted_input.drain(..) {
        if visited.insert(id_fn(node)) {
            result.push(node);
        }
    }
    result
}

fn resolve_cost_account_p6_id(
    ca_opt: Option<&CostAccountId>,
    entity_kind: &str,
    entity_id: &str,
    cost_account_p6_ids: &BTreeMap<CostAccountId, u64>,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> Option<u64> {
    let cid = ca_opt?;
    match cost_account_p6_ids.get(cid).copied() {
        Some(id) => Some(id),
        None => {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "EXPORT_MISSING_COST_ACCOUNT_REF".to_string(),
                entity_kind: Some(entity_kind.to_string()),
                entity_id: Some(entity_id.to_string()),
                field: Some("cost_account_id".to_string()),
                message: format!(
                    "{entity_kind} '{entity_id}' references unknown cost_account_id '{cid}'."
                ),
                remediation: None,
            });
            None
        }
    }
}

fn build_export_cost_accounts(
    model: &ScheduleModel,
    registry: &mut P6IdRegistry,
    preserve_existing_p6_ids: bool,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> (Vec<ExportCostAccount>, BTreeMap<CostAccountId, u64>) {
    let mut sorted_input: Vec<&CostAccount> = model.cost_accounts.iter().collect();
    sorted_input.sort_by(|a, b| {
        (&a.account_code, &a.cost_account_id).cmp(&(&b.account_code, &b.cost_account_id))
    });
    let ordered = sort_items_topological(
        sorted_input,
        |c| c.cost_account_id.clone(),
        |c| c.parent_cost_account_id.clone(),
    );

    let mut id_map = BTreeMap::new();
    for ca in &ordered {
        let orig = ca
            .adapter_extensions
            .get(PRIMAVERA_EXT_KEY)
            .and_then(|m| m.get(EXT_P6_ACCT_ID))
            .and_then(|v| v.as_str());
        let aid = registry.assign_or_preserve(
            "ACCOUNT",
            "CostAccount",
            ca.cost_account_id.as_str(),
            orig,
            Some("P6-ACCT-"),
            preserve_existing_p6_ids,
            diagnostics,
        );
        id_map.insert(ca.cost_account_id.clone(), aid);
    }

    let exports = ordered
        .iter()
        .enumerate()
        .map(|(idx, ca)| {
            let seq_num = ca
                .adapter_extensions
                .get(PRIMAVERA_EXT_KEY)
                .and_then(|m| m.get("acct_seq_num"))
                .and_then(|v| v.as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or((idx + 1) as u32 * 10);
            ExportCostAccount {
                cemp_id: ca.cost_account_id.as_str().to_string(),
                p6_acct_id: id_map[&ca.cost_account_id],
                parent_p6_acct_id: ca
                    .parent_cost_account_id
                    .as_ref()
                    .and_then(|pid| id_map.get(pid).copied()),
                account_code: ca.account_code.clone(),
                name: ca.name.clone(),
                description: ca.description.clone(),
                seq_num,
            }
        })
        .collect();

    (exports, id_map)
}

fn read_ext_or_diagnose<T: for<'de> serde::Deserialize<'de>>(
    exts: &ExtensionMap,
    subkey: &str,
    entity_kind: &str,
    entity_id: &str,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> Option<T> {
    match read_p6_extension_field::<T>(exts, subkey) {
        Ok(val) => val,
        Err(msg) => {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Blocking,
                code: "EXPORT_INVALID_PRIMAVERA_EXTENSION".to_string(),
                entity_kind: Some(entity_kind.to_string()),
                entity_id: Some(entity_id.to_string()),
                field: Some(subkey.to_string()),
                message: msg,
                remediation: Some(
                    "Provide schema-valid typed Primavera extension metadata under adapter_extensions['primavera_p6'].".to_string(),
                ),
            });
            None
        }
    }
}

#[allow(clippy::type_complexity)]
fn build_export_activity_codes(
    model: &ScheduleModel,
    p6_proj_id: u64,
    activity_p6_ids: &BTreeMap<cemp_schedule::ActivityId, u64>,
    registry: &mut P6IdRegistry,
    preserve_existing_p6_ids: bool,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> (
    Vec<ExportActivityCodeType>,
    Vec<ExportActivityCodeValue>,
    Vec<ExportActivityCodeAssignment>,
) {
    let mut raw_types: Vec<PrimaveraActivityCodeType> = read_ext_or_diagnose(
        &model.adapter_extensions,
        EXT_ACTIVITY_CODE_TYPES,
        "ScheduleModel",
        model.project.project_id.as_str(),
        diagnostics,
    )
    .unwrap_or_default();
    raw_types.sort_by(|a, b| (a.seq_num, &a.code_type_id).cmp(&(b.seq_num, &b.code_type_id)));

    let mut type_p6_ids: BTreeMap<String, u64> = BTreeMap::new();
    let mut export_types: Vec<ExportActivityCodeType> = Vec::with_capacity(raw_types.len());
    for ct in &raw_types {
        if type_p6_ids.contains_key(&ct.code_type_id) {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_DUPLICATE_ACTIVITY_CODE_TYPE".to_string(),
                entity_kind: Some("ActivityCodeType".to_string()),
                entity_id: Some(ct.code_type_id.clone()),
                field: Some("code_type_id".to_string()),
                message: format!("Duplicate ActivityCodeType '{}'.", ct.code_type_id),
                remediation: None,
            });
            continue;
        }
        let pid = registry.assign_or_preserve(
            "ACTVTYPE",
            "ActivityCodeType",
            &ct.code_type_id,
            ct.p6_actv_code_type_id.as_deref(),
            Some("P6-ACTVT-"),
            preserve_existing_p6_ids,
            diagnostics,
        );
        type_p6_ids.insert(ct.code_type_id.clone(), pid);
        export_types.push(ExportActivityCodeType {
            cemp_id: ct.code_type_id.clone(),
            p6_actv_code_type_id: pid,
            p6_proj_id: matches!(
                ct.scope,
                crate::p6_extensions::PrimaveraActivityCodeScope::Project
            )
            .then_some(p6_proj_id),
            name: ct.name.clone(),
            xer_scope: ct.scope.to_p6_xer(),
            pmxml_scope: ct.scope.to_pmxml_scope(),
            short_len: ct.short_len.max(1),
            seq_num: ct.seq_num,
        });
    }

    let mut raw_values: Vec<PrimaveraActivityCodeValue> = read_ext_or_diagnose(
        &model.adapter_extensions,
        EXT_ACTIVITY_CODE_VALUES,
        "ScheduleModel",
        model.project.project_id.as_str(),
        diagnostics,
    )
    .unwrap_or_default();
    raw_values.sort_by(|a, b| (a.seq_num, &a.code_value_id).cmp(&(b.seq_num, &b.code_value_id)));
    let ordered_values = sort_items_topological(
        raw_values.iter().collect(),
        |v| v.code_value_id.clone(),
        |v| v.parent_code_value_id.clone(),
    );

    let mut value_p6_ids: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut export_values: Vec<ExportActivityCodeValue> = Vec::with_capacity(ordered_values.len());
    for cv in &ordered_values {
        if value_p6_ids.contains_key(&cv.code_value_id) {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_DUPLICATE_ACTIVITY_CODE_VALUE".to_string(),
                entity_kind: Some("ActivityCodeValue".to_string()),
                entity_id: Some(cv.code_value_id.clone()),
                field: Some("code_value_id".to_string()),
                message: format!("Duplicate ActivityCodeValue '{}'.", cv.code_value_id),
                remediation: None,
            });
            continue;
        }
        let Some(&type_p6_id) = type_p6_ids.get(&cv.code_type_id) else {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_DANGLING_ACTIVITY_CODE_TYPE".to_string(),
                entity_kind: Some("ActivityCodeValue".to_string()),
                entity_id: Some(cv.code_value_id.clone()),
                field: Some("code_type_id".to_string()),
                message: format!(
                    "ActivityCodeValue '{}' references unknown code_type_id '{}'.",
                    cv.code_value_id, cv.code_type_id
                ),
                remediation: None,
            });
            continue;
        };
        let pid = registry.assign_or_preserve(
            "ACTVCODE",
            "ActivityCodeValue",
            &cv.code_value_id,
            cv.p6_actv_code_id.as_deref(),
            Some("P6-ACTVC-"),
            preserve_existing_p6_ids,
            diagnostics,
        );
        value_p6_ids.insert(cv.code_value_id.clone(), (pid, type_p6_id));
        export_values.push(ExportActivityCodeValue {
            cemp_id: cv.code_value_id.clone(),
            p6_actv_code_id: pid,
            p6_actv_code_type_id: type_p6_id,
            parent_p6_actv_code_id: cv
                .parent_code_value_id
                .as_ref()
                .and_then(|p| value_p6_ids.get(p).map(|(id, _)| *id)),
            short_name: cv.short_name.clone(),
            name: cv.name.clone(),
            seq_num: cv.seq_num,
        });
    }

    let mut export_assignments = Vec::new();
    let mut sorted_acts: Vec<&Activity> = model.activities.iter().collect();
    sorted_acts.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    for act in sorted_acts {
        let Some(&p6_task_id) = activity_p6_ids.get(&act.activity_id) else {
            continue;
        };
        let mut items: Vec<PrimaveraActivityCodeAssignment> = read_ext_or_diagnose(
            &act.adapter_extensions,
            EXT_ACTIVITY_CODES,
            "Activity",
            act.activity_id.as_str(),
            diagnostics,
        )
        .unwrap_or_default();
        items.sort_by(|a, b| {
            (&a.code_type_id, &a.code_value_id).cmp(&(&b.code_type_id, &b.code_value_id))
        });
        for item in items {
            let Some(&p6_actv_code_type_id) = type_p6_ids.get(&item.code_type_id) else {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Error,
                    code: "EXPORT_DANGLING_ACTIVITY_CODE_REF".to_string(),
                    entity_kind: Some("Activity".to_string()),
                    entity_id: Some(act.activity_id.as_str().to_string()),
                    field: Some(EXT_ACTIVITY_CODES.to_string()),
                    message: format!(
                        "Activity '{}' references unknown ActivityCodeType '{}'.",
                        act.activity_code, item.code_type_id
                    ),
                    remediation: None,
                });
                continue;
            };
            let Some(&(p6_actv_code_id, val_type_id)) = value_p6_ids.get(&item.code_value_id)
            else {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Error,
                    code: "EXPORT_DANGLING_ACTIVITY_CODE_REF".to_string(),
                    entity_kind: Some("Activity".to_string()),
                    entity_id: Some(act.activity_id.as_str().to_string()),
                    field: Some(EXT_ACTIVITY_CODES.to_string()),
                    message: format!(
                        "Activity '{}' references unknown ActivityCodeValue '{}'.",
                        act.activity_code, item.code_value_id
                    ),
                    remediation: None,
                });
                continue;
            };
            if val_type_id != p6_actv_code_type_id {
                diagnostics.push(PrimaveraExportDiagnostic {
                    severity: ExportDiagnosticSeverity::Error,
                    code: "EXPORT_ACTIVITY_CODE_TYPE_MISMATCH".to_string(),
                    entity_kind: Some("Activity".to_string()),
                    entity_id: Some(act.activity_id.as_str().to_string()),
                    field: Some(EXT_ACTIVITY_CODES.to_string()),
                    message: format!(
                        "Activity '{}' ActivityCodeValue '{}' does not belong to ActivityCodeType '{}'.",
                        act.activity_code, item.code_value_id, item.code_type_id
                    ),
                    remediation: None,
                });
                continue;
            }
            export_assignments.push(ExportActivityCodeAssignment {
                p6_task_id,
                p6_actv_code_type_id,
                p6_actv_code_id,
            });
        }
    }

    (export_types, export_values, export_assignments)
}

#[allow(clippy::too_many_arguments)]
fn collect_entity_udfs(
    exts: &ExtensionMap,
    expected_table: PrimaveraUdfTargetTable,
    entity_kind: &str,
    entity_id: &str,
    fk_p6_id: u64,
    p6_proj_id: u64,
    udf_defs: &BTreeMap<String, (u64, PrimaveraUdfTargetTable, PrimaveraUdfDataType)>,
    out_values: &mut Vec<ExportUdfValue>,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) {
    let mut vals: Vec<PrimaveraUdfValue> =
        read_ext_or_diagnose(exts, EXT_UDFS, entity_kind, entity_id, diagnostics)
            .unwrap_or_default();
    vals.sort_by(|a, b| a.udf_type_id.cmp(&b.udf_type_id));
    for v in vals {
        let Some(&(p6_udf_type_id, def_table, data_type)) = udf_defs.get(&v.udf_type_id) else {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_DANGLING_UDF_REF".to_string(),
                entity_kind: Some(entity_kind.to_string()),
                entity_id: Some(entity_id.to_string()),
                field: Some(EXT_UDFS.to_string()),
                message: format!(
                    "{entity_kind} '{entity_id}' references unknown UDF type '{}'.",
                    v.udf_type_id
                ),
                remediation: None,
            });
            continue;
        };
        if def_table != expected_table {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_UDF_TABLE_MISMATCH".to_string(),
                entity_kind: Some(entity_kind.to_string()),
                entity_id: Some(entity_id.to_string()),
                field: Some(EXT_UDFS.to_string()),
                message: format!(
                    "{entity_kind} '{entity_id}' uses UDF '{}' defined for {:?}, expected {:?}.",
                    v.udf_type_id, def_table, expected_table
                ),
                remediation: None,
            });
            continue;
        }
        out_values.push(ExportUdfValue {
            p6_udf_type_id,
            target_table: expected_table,
            xer_table_name: expected_table.to_p6_xer(),
            fk_p6_id,
            p6_proj_id,
            data_type,
            text_value: v.text_value,
            number_value: v.number_value,
            date_value: v.date_value,
            code_id: v.code_id,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn build_export_udfs(
    model: &ScheduleModel,
    p6_proj_id: u64,
    wbs_p6_ids: &BTreeMap<cemp_schedule::WbsId, u64>,
    activity_p6_ids: &BTreeMap<cemp_schedule::ActivityId, u64>,
    resource_p6_ids: &BTreeMap<cemp_schedule::ResourceId, u64>,
    assignment_p6_ids: &BTreeMap<cemp_schedule::ResourceAssignmentId, u64>,
    registry: &mut P6IdRegistry,
    preserve_existing_p6_ids: bool,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
) -> (Vec<ExportUdfType>, Vec<ExportUdfValue>) {
    let mut raw_defs: Vec<PrimaveraUdfDefinition> = read_ext_or_diagnose(
        &model.adapter_extensions,
        EXT_UDF_DEFINITIONS,
        "ScheduleModel",
        model.project.project_id.as_str(),
        diagnostics,
    )
    .unwrap_or_default();
    raw_defs.sort_by(|a, b| (&a.table, &a.udf_type_id).cmp(&(&b.table, &b.udf_type_id)));

    let mut def_map: BTreeMap<String, (u64, PrimaveraUdfTargetTable, PrimaveraUdfDataType)> =
        BTreeMap::new();
    let mut export_defs: Vec<ExportUdfType> = Vec::with_capacity(raw_defs.len());
    for def in raw_defs {
        if def_map.contains_key(&def.udf_type_id) {
            diagnostics.push(PrimaveraExportDiagnostic {
                severity: ExportDiagnosticSeverity::Error,
                code: "EXPORT_DUPLICATE_UDF_TYPE".to_string(),
                entity_kind: Some("UdfType".to_string()),
                entity_id: Some(def.udf_type_id.clone()),
                field: Some("udf_type_id".to_string()),
                message: format!("Duplicate UDF definition '{}'.", def.udf_type_id),
                remediation: None,
            });
            continue;
        }
        let pid = registry.assign_or_preserve(
            "UDFTYPE",
            "UdfType",
            &def.udf_type_id,
            def.p6_udf_type_id.as_deref(),
            Some("P6-UDF-"),
            preserve_existing_p6_ids,
            diagnostics,
        );
        def_map.insert(def.udf_type_id.clone(), (pid, def.table, def.data_type));
        export_defs.push(ExportUdfType {
            cemp_id: def.udf_type_id,
            p6_udf_type_id: pid,
            target_table: def.table,
            xer_table_name: def.table.to_p6_xer(),
            pmxml_subject_area: def.table.to_pmxml_subject_area(),
            name: def.name,
            label: def.label,
            data_type: def.data_type,
            xer_logical_data_type: def.data_type.to_p6_xer(),
            pmxml_data_type: def.data_type.to_pmxml_type(),
            super_flag: def.super_flag,
        });
    }

    let mut values = Vec::new();
    collect_entity_udfs(
        &model.project.adapter_extensions,
        PrimaveraUdfTargetTable::Project,
        "Project",
        model.project.project_id.as_str(),
        p6_proj_id,
        p6_proj_id,
        &def_map,
        &mut values,
        diagnostics,
    );
    for w in &model.wbs {
        if let Some(&wid) = wbs_p6_ids.get(&w.wbs_id) {
            collect_entity_udfs(
                &w.adapter_extensions,
                PrimaveraUdfTargetTable::ProjWbs,
                "WbsElement",
                w.wbs_id.as_str(),
                wid,
                p6_proj_id,
                &def_map,
                &mut values,
                diagnostics,
            );
        }
    }
    for act in &model.activities {
        if let Some(&tid) = activity_p6_ids.get(&act.activity_id) {
            collect_entity_udfs(
                &act.adapter_extensions,
                PrimaveraUdfTargetTable::Task,
                "Activity",
                act.activity_id.as_str(),
                tid,
                p6_proj_id,
                &def_map,
                &mut values,
                diagnostics,
            );
        }
    }
    for r in &model.resources {
        if let Some(&rid) = resource_p6_ids.get(&r.resource_id) {
            collect_entity_udfs(
                &r.adapter_extensions,
                PrimaveraUdfTargetTable::Rsrc,
                "Resource",
                r.resource_id.as_str(),
                rid,
                p6_proj_id,
                &def_map,
                &mut values,
                diagnostics,
            );
        }
    }
    for asn in &model.resource_assignments {
        if let Some(&trid) = assignment_p6_ids.get(&asn.resource_assignment_id) {
            collect_entity_udfs(
                &asn.adapter_extensions,
                PrimaveraUdfTargetTable::TaskRsrc,
                "ResourceAssignment",
                asn.resource_assignment_id.as_str(),
                trid,
                p6_proj_id,
                &def_map,
                &mut values,
                diagnostics,
            );
        }
    }
    values.sort_by_key(|a| (a.p6_udf_type_id, a.fk_p6_id));
    (export_defs, values)
}

fn build_export_baseline(
    model: &ScheduleModel,
    _primary_p6_proj_id: u64,
    registry: &mut P6IdRegistry,
    preserve_existing_p6_ids: bool,
    diagnostics: &mut Vec<PrimaveraExportDiagnostic>,
    feature_notes: &mut Vec<FeatureLossRecord>,
) -> Option<ExportBaselineProject> {
    let mut base: PrimaveraBaselineSummary = read_ext_or_diagnose(
        &model.adapter_extensions,
        EXT_BASELINE,
        "ScheduleModel",
        model.project.project_id.as_str(),
        diagnostics,
    )?;

    let p6_proj_id = registry.assign_or_preserve(
        "PROJECT",
        "BaselineProject",
        &base.baseline_id,
        base.p6_baseline_proj_id.as_deref(),
        Some("P6-BLPROJ-"),
        preserve_existing_p6_ids,
        diagnostics,
    );

    base.activities
        .sort_by(|a, b| (&a.activity_code, &a.p6_task_id).cmp(&(&b.activity_code, &b.p6_task_id)));
    let mut activities = Vec::with_capacity(base.activities.len());
    for (idx, item) in base.activities.iter().enumerate() {
        let key = format!("{}:{}", base.baseline_id, item.activity_code);
        let p6_task_id = registry.assign_or_preserve(
            "TASK",
            "BaselineActivity",
            &key,
            item.p6_task_id.as_deref(),
            Some("P6-BLTASK-"),
            preserve_existing_p6_ids,
            diagnostics,
        );
        let _ = idx;
        activities.push(ExportBaselineActivity {
            p6_task_id,
            activity_code: item.activity_code.clone(),
            name: item.name.clone(),
            planned_start: item.planned_start.clone(),
            planned_finish: item.planned_finish.clone(),
            planned_duration_hours: item.planned_duration_hours,
            actual_start: item.actual_start.clone(),
            actual_finish: item.actual_finish.clone(),
        });
    }

    if activities.is_empty() {
        feature_notes.push(FeatureLossRecord {
            entity_kind: "Baseline".to_string(),
            entity_id: Some(base.baseline_id.clone()),
            field: "baseline_activities".to_string(),
            equivalence: ComparisonEquivalence::NormalizedRepresentation,
            detail: "Baseline summary has zero embedded task snapshots (reference-only metadata); no linked baseline TASK rows emitted.".to_string(),
        });
    }

    Some(ExportBaselineProject {
        baseline_id: base.baseline_id,
        p6_proj_id,
        short_name: base.short_name,
        name: base.name,
        baseline_type: base.baseline_type,
        is_embedded_in_source: base.is_embedded_in_source,
        data_date: base.data_date,
        planned_start: base.planned_start,
        planned_finish: base.planned_finish,
        activities,
    })
}
