//! Deterministic Primavera P6 XER to canonical `cemp_schedule::ScheduleModel` mapper.
//!
//! Safety and domain-boundary guarantees:
//! - Column lookup is strictly by header name (`%F`), never positional assumptions.
//! - Internal P6 `task_id` maps to canonical [`ActivityId`]; user-editable `task_code`
//!   maps to `Activity::activity_code` so duplicate/renamed codes never collide.
//! - Multi-project XER files require explicit `selected_project_id`; they never silently
//!   merge projects or silently take the first project.
//! - P6 pre-calculated CPM outputs (`early_start_date`, `early_end_date`, `late_start_date`,
//!   `late_end_date`, `total_float_hr_cnt`, `free_float_hr_cnt`) are NEVER placed into
//!   `ScheduleModel::calculation_results`. They are stored strictly in
//!   `adapter_extensions["primavera_p6"]` and `SourceProvenance::external_reference_notes`.
//! - Optional M7.2 CPM recalculation can run separately into `recalculated_cpm` without
//!   overwriting imported P6 reference notes or marking the model human-approved.

use crate::p6_extensions::{
    write_p6_extension_field, PrimaveraActivityCodeAssignment, PrimaveraActivityCodeScope,
    PrimaveraActivityCodeType, PrimaveraActivityCodeValue, PrimaveraBaselineActivitySnapshot,
    PrimaveraBaselineSummary, PrimaveraUdfDataType, PrimaveraUdfDefinition,
    PrimaveraUdfTargetTable, PrimaveraUdfValue, EXT_ACTIVITY_CODES, EXT_ACTIVITY_CODE_TYPES,
    EXT_ACTIVITY_CODE_VALUES, EXT_BASELINE, EXT_P6_ACCT_ID, EXT_UDFS, EXT_UDF_DEFINITIONS,
};
use crate::xer_audit::{
    collect_raw_xer_audit, convert_domain_validation_issues, XerScheduleAuditReport,
};
use crate::xer_calendar::parse_p6_calendar_row;
use crate::xer_model::{
    XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerDocument, XerReadOptions, XerRow,
};
use crate::xer_parser::{parse_xer_bytes, XerParseError};
use crate::xer_provenance::XerImportProvenance;
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate, CalendarId,
    CempRevisionBinding, ConstraintId, ConstraintScope, ConstraintStrength, ConstraintType,
    CostAccount, CostAccountId, CostAmount, CurrencyCode, Dependency, DependencyId, ExactDecimal,
    ExchangeRateRecord, ExtensionMap, LagCalendarBasis, LocalCalendarDateTime, Money,
    PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType, Resource,
    ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, RoundingMode,
    ScheduleAuthorityStatus, ScheduleCalculationOutput, ScheduleConstraint, ScheduleDateTime,
    ScheduleDuration, ScheduleEngine, ScheduleEngineError, ScheduleMode, ScheduleModel,
    ScheduleValidationError, SignedDuration, SourceProvenance, TimeZoneId, WbsElement, WbsId,
};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Errors that prevent producing a mapped [`ScheduleModel`] for an XER document.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum XerMappingError {
    #[error("Required P6 'PROJECT' table is missing or empty")]
    MissingProjectTable,
    #[error(
        "XER document contains multiple projects ({available}); explicit 'selected_project_id' is required"
    )]
    AmbiguousMultiProject { available: String },
    #[error("Selected P6 project '{requested}' not found (available: {available})")]
    SelectedProjectNotFound {
        requested: String,
        available: String,
    },
    #[error("Selected PROJECT row is missing required 'proj_id'")]
    MissingProjectId,
    #[error("Failed to build canonical ScheduleModel: {0}")]
    InvalidCanonicalModel(String),
}

/// Errors returned by the combined [`read_and_map_xer_bytes`] pipeline.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum XerReadError {
    #[error(transparent)]
    Parse(#[from] XerParseError),
    #[error(transparent)]
    Mapping(#[from] XerMappingError),
}

/// Output of mapping a parsed [`XerDocument`] into a canonical [`ScheduleModel`].
#[derive(Debug, Clone)]
pub struct XerScheduleMapping {
    pub model: ScheduleModel,
    pub selected_p6_proj_id: String,
    pub audit: XerScheduleAuditReport,
    pub provenance: XerImportProvenance,
    /// Optional CEMP M7.2 deterministic recalculation run strictly separate from P6 dates.
    pub recalculated_cpm: Option<ScheduleCalculationOutput>,
}

/// Combined output from [`read_and_map_xer_bytes`].
#[derive(Debug, Clone)]
pub struct XerReadResult {
    pub document: XerDocument,
    pub model: ScheduleModel,
    pub selected_p6_proj_id: String,
    pub audit: XerScheduleAuditReport,
    pub provenance: XerImportProvenance,
    pub recalculated_cpm: Option<ScheduleCalculationOutput>,
}

/// Parses, audits, and maps raw `.xer` bytes into a canonical [`ScheduleModel`].
pub fn read_and_map_xer_bytes(
    bytes: &[u8],
    options: &XerReadOptions,
) -> Result<XerReadResult, XerReadError> {
    let document = parse_xer_bytes(bytes, options)?;
    let mapping = map_xer_to_schedule_model(&document, options)?;
    Ok(XerReadResult {
        document,
        model: mapping.model,
        selected_p6_proj_id: mapping.selected_p6_proj_id,
        audit: mapping.audit,
        provenance: mapping.provenance,
        recalculated_cpm: mapping.recalculated_cpm,
    })
}

/// Parses raw `.xer` bytes in diagnostic mode (unless `Strict` is requested) and produces
/// a [`XerScheduleAuditReport`] even when the XER contains multi-project or missing-project errors.
pub fn inspect_and_audit_xer_bytes(
    bytes: &[u8],
    options: &XerReadOptions,
) -> Result<(XerDocument, XerScheduleAuditReport), XerParseError> {
    let doc = parse_xer_bytes(bytes, options)?;
    let report = match map_xer_to_schedule_model(&doc, options) {
        Ok(mapped) => mapped.audit,
        Err(_) => {
            crate::xer_audit::audit_xer_document(&doc, options.selected_project_id.as_deref())
        }
    };
    Ok((doc, report))
}

/// Maps an already-parsed [`XerDocument`] into a vendor-neutral [`ScheduleModel`] with audit & provenance.
pub fn map_xer_to_schedule_model(
    doc: &XerDocument,
    options: &XerReadOptions,
) -> Result<XerScheduleMapping, XerMappingError> {
    let (mut summary, mut issues) =
        collect_raw_xer_audit(doc, options.selected_project_id.as_deref());

    let project_table = doc
        .table("PROJECT")
        .filter(|t| !t.rows.is_empty())
        .ok_or(XerMappingError::MissingProjectTable)?;

    let project_row = select_project_row(project_table, options.selected_project_id.as_deref())?;
    let selected_p6_proj_id = project_row
        .get_non_empty("proj_id")
        .ok_or(XerMappingError::MissingProjectId)?
        .to_string();

    let project_id = make_project_id(&selected_p6_proj_id)
        .map_err(|e| XerMappingError::InvalidCanonicalModel(e.to_string()))?;

    let currency_lookup = build_currency_lookup(doc);
    let currency_rate_lookup = build_currency_rate_lookup(doc);
    let unit_lookup = build_unit_lookup(doc);
    let (rate_lookup, max_qty_lookup) = build_resource_rate_lookup(doc, &mut issues);
    let rsrc_curr_lookup = build_resource_currency_lookup(doc, &currency_lookup);

    // 1. Parse CALENDARS (needed to resolve project.default_calendar_id and activities).
    let mut selected_task_calendar_ids = BTreeSet::new();
    if let Some(task_tbl) = doc.table("TASK") {
        for row in &task_tbl.rows {
            if row.get_non_empty("proj_id") == Some(selected_p6_proj_id.as_str()) {
                if let Some(cid) = row.get_non_empty("clndr_id") {
                    selected_task_calendar_ids.insert(cid.to_string());
                }
            }
        }
    }
    let project_default_p6_clndr_id = project_row
        .get_non_empty("clndr_id")
        .map(ToString::to_string);

    let mut calendars: Vec<Calendar> = Vec::new();
    let mut p6_to_canonical_calendar: BTreeMap<String, CalendarId> = BTreeMap::new();
    let mut flag_default_calendar: Option<CalendarId> = None;

    if let Some(cal_tbl) = doc.table("CALENDAR") {
        for row in &cal_tbl.rows {
            let cal_proj = row.get_non_empty("proj_id");
            let cal_p6_id = row.get_non_empty("clndr_id");
            let relevant = cal_proj.is_none()
                || cal_proj == Some(selected_p6_proj_id.as_str())
                || cal_p6_id.is_some_and(|cid| {
                    selected_task_calendar_ids.contains(cid)
                        || project_default_p6_clndr_id.as_deref() == Some(cid)
                });
            if !relevant {
                continue;
            }
            if let Some(parsed) = parse_p6_calendar_row(row, &project_id) {
                if p6_to_canonical_calendar.contains_key(&parsed.p6_calendar_id) {
                    continue;
                }
                issues.extend(parsed.diagnostics);
                if parsed.is_default && flag_default_calendar.is_none() {
                    flag_default_calendar = Some(parsed.calendar.calendar_id.clone());
                }
                p6_to_canonical_calendar.insert(
                    parsed.p6_calendar_id.clone(),
                    parsed.calendar.calendar_id.clone(),
                );
                calendars.push(parsed.calendar);
            }
        }
    }

    // 2. Map PROJECT row.
    let project = map_project_row(
        doc,
        project_row,
        &project_id,
        &selected_p6_proj_id,
        &currency_lookup,
        &p6_to_canonical_calendar,
        flag_default_calendar,
        &mut issues,
    );

    // 3. Map PROJWBS rows scoped to selected_p6_proj_id.
    let mut wbs: Vec<WbsElement> = Vec::new();
    let mut p6_to_canonical_wbs: BTreeMap<String, WbsId> = BTreeMap::new();
    let mut selected_wbs_rows: Vec<&XerRow> = Vec::new();
    if let Some(wbs_tbl) = doc.table("PROJWBS") {
        for row in &wbs_tbl.rows {
            if row.get_non_empty("proj_id") == Some(selected_p6_proj_id.as_str()) {
                if let Some(raw_wid) = row.get_non_empty("wbs_id") {
                    if let Some(wid) = make_wbs_id(raw_wid) {
                        p6_to_canonical_wbs
                            .entry(raw_wid.to_string())
                            .or_insert(wid);
                        selected_wbs_rows.push(row);
                    }
                }
            }
        }
    }
    let mut seen_raw_wids = BTreeSet::new();
    let mut dedup_wbs_rows: Vec<&XerRow> = Vec::new();
    let mut raw_short_by_wid: BTreeMap<String, String> = BTreeMap::new();
    let mut raw_parent_by_wid: BTreeMap<String, String> = BTreeMap::new();
    let mut short_name_counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in selected_wbs_rows {
        let Some(raw_wid) = row.get_non_empty("wbs_id") else {
            continue;
        };
        if !seen_raw_wids.insert(raw_wid.to_string()) {
            continue;
        }
        let raw_short = row
            .get_non_empty("wbs_short_name")
            .map(ToString::to_string)
            .unwrap_or_else(|| raw_wid.to_string());
        *short_name_counts.entry(raw_short.clone()).or_insert(0) += 1;
        raw_short_by_wid.insert(raw_wid.to_string(), raw_short);
        if let Some(pid) = row.get_non_empty("parent_wbs_id") {
            if p6_to_canonical_wbs.contains_key(pid) {
                raw_parent_by_wid.insert(raw_wid.to_string(), pid.to_string());
            }
        }
        dedup_wbs_rows.push(row);
    }

    // P6 enforces uniqueness of `wbs_short_name` only among siblings under a parent WBS node,
    // whereas canonical `ScheduleModel` requires project-unique `wbs_code`. Preserve the exact
    // `wbs_short_name` whenever unique; disambiguate colliding nodes deterministically while
    // retaining the raw `p6_wbs_short_name` in adapter extensions.
    let mut candidate_wbs_codes: BTreeMap<String, String> = BTreeMap::new();
    let mut candidate_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (raw_wid, raw_short) in &raw_short_by_wid {
        let code = if short_name_counts.get(raw_short).copied().unwrap_or(0) <= 1 {
            raw_short.clone()
        } else {
            let mut segments = Vec::new();
            let mut visited = BTreeSet::new();
            let mut cursor: Option<&str> = Some(raw_wid.as_str());
            while let Some(curr) = cursor {
                if !visited.insert(curr) {
                    break;
                }
                if let Some(seg) = raw_short_by_wid.get(curr) {
                    segments.push(seg.as_str());
                }
                cursor = raw_parent_by_wid.get(curr).map(String::as_str);
            }
            segments.reverse();
            if segments.is_empty() {
                raw_short.clone()
            } else {
                segments.join(".")
            }
        };
        *candidate_counts.entry(code.clone()).or_insert(0) += 1;
        candidate_wbs_codes.insert(raw_wid.clone(), code);
    }

    let mut used_wbs_codes = BTreeSet::new();
    for row in dedup_wbs_rows {
        let Some(raw_wid) = row.get_non_empty("wbs_id") else {
            continue;
        };
        let wbs_id = p6_to_canonical_wbs[raw_wid].clone();
        let raw_short = raw_short_by_wid
            .get(raw_wid)
            .cloned()
            .unwrap_or_else(|| raw_wid.to_string());
        let candidate = candidate_wbs_codes
            .get(raw_wid)
            .cloned()
            .unwrap_or_else(|| raw_short.clone());
        let mut wbs_code = if candidate_counts.get(&candidate).copied().unwrap_or(0) <= 1
            && !used_wbs_codes.contains(&candidate)
        {
            candidate
        } else {
            let mut unique = format!("{candidate}~{raw_wid}");
            let mut suffix = 2usize;
            while used_wbs_codes.contains(&unique) {
                unique = format!("{candidate}~{raw_wid}_{suffix}");
                suffix += 1;
            }
            unique
        };
        if !used_wbs_codes.insert(wbs_code.clone()) {
            let mut suffix = 2usize;
            while used_wbs_codes.contains(&format!("{wbs_code}_{suffix}")) {
                suffix += 1;
            }
            wbs_code = format!("{wbs_code}_{suffix}");
            used_wbs_codes.insert(wbs_code.clone());
        }
        let name = row
            .get_non_empty("wbs_name")
            .map(ToString::to_string)
            .unwrap_or_else(|| raw_short.clone());
        let is_proj_root = row
            .get_non_empty("proj_node_flag")
            .is_some_and(|v| v.eq_ignore_ascii_case("Y"));
        let mut external_eps_parent: Option<String> = None;
        let parent_wbs_id = row.get_non_empty("parent_wbs_id").and_then(|pid| {
            if let Some(canonical_parent) = p6_to_canonical_wbs.get(pid) {
                Some(canonical_parent.clone())
            } else if is_proj_root {
                external_eps_parent = Some(pid.to_string());
                None
            } else {
                make_wbs_id(pid)
            }
        });
        let display_order = row
            .get_non_empty("seq_num")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(row.row_index as u32);

        let mut p6_ext = BTreeMap::new();
        p6_ext.insert("p6_wbs_id".to_string(), json!(raw_wid));
        if let Some(short) = row.get_non_empty("wbs_short_name") {
            p6_ext.insert("p6_wbs_short_name".to_string(), json!(short));
        }
        if let Some(proj_node) = row.get_non_empty("proj_node_flag") {
            p6_ext.insert("proj_node_flag".to_string(), json!(proj_node));
        }
        if let Some(eps_parent) = external_eps_parent {
            p6_ext.insert("p6_eps_parent_wbs_id".to_string(), json!(eps_parent));
        }
        if let Some(status) = row.get_non_empty("status_code") {
            p6_ext.insert("status_code".to_string(), json!(status));
        }
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

        wbs.push(WbsElement {
            wbs_id,
            project_id: project_id.clone(),
            wbs_code,
            name,
            parent_wbs_id,
            display_order,
            description: None,
            adapter_extensions,
        });
    }

    // 3b. Map ACCOUNT rows (global/project Cost Accounts).
    let (cost_accounts, p6_to_canonical_acct) = map_cost_accounts(doc, &project_id);

    // 4. Map TASK rows + TASK constraints.
    let mut activities: Vec<Activity> = Vec::new();
    let mut constraints: Vec<ScheduleConstraint> = Vec::new();
    let mut p6_to_canonical_task: BTreeMap<String, ActivityId> = BTreeMap::new();
    let mut seen_task_pks = BTreeSet::new();

    if let Some(task_tbl) = doc.table("TASK") {
        for row in &task_tbl.rows {
            if row.get_non_empty("proj_id") != Some(selected_p6_proj_id.as_str()) {
                continue;
            }
            let Some(raw_tid) = row.get_non_empty("task_id") else {
                continue;
            };
            if !seen_task_pks.insert(raw_tid.to_string()) {
                continue;
            }
            let Some(activity_id) = make_activity_id(raw_tid) else {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Activity,
                    code: "XER_INVALID_TASK_ID".to_string(),
                    table: Some("TASK".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some("task_id".to_string()),
                    entity_id: Some(raw_tid.to_string()),
                    message: format!(
                        "Cannot construct canonical ActivityId from P6 task_id '{raw_tid}'."
                    ),
                    remediation: None,
                });
                continue;
            };
            p6_to_canonical_task.insert(raw_tid.to_string(), activity_id.clone());

            let mapped = map_task_row(
                doc,
                row,
                raw_tid,
                &activity_id,
                &project_id,
                &p6_to_canonical_wbs,
                &p6_to_canonical_calendar,
                &p6_to_canonical_acct,
                &mut issues,
            );
            activities.push(mapped.activity);
            constraints.extend(mapped.constraints);
        }
    }

    // 5. Map TASKPRED rows (only intra-project or referencing selected tasks).
    let mut dependencies: Vec<Dependency> = Vec::new();
    let mut seen_pred_pks = BTreeSet::new();
    if let Some(pred_tbl) = doc.table("TASKPRED") {
        for row in &pred_tbl.rows {
            let raw_succ = row.get_non_empty("task_id");
            let raw_pred = row.get_non_empty("pred_task_id");
            let succ_canon = raw_succ.and_then(|id| p6_to_canonical_task.get(id));
            let pred_canon = raw_pred.and_then(|id| p6_to_canonical_task.get(id));

            let (Some(pred_act_id), Some(succ_act_id)) = (pred_canon, succ_canon) else {
                continue;
            };

            let raw_pk = row
                .get_non_empty("task_pred_id")
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("ROW-{}", row.row_index));
            if !seen_pred_pks.insert(raw_pk.clone()) {
                continue;
            }
            let dep_id = DependencyId::new(format!("P6-DEP-{raw_pk}")).unwrap_or_else(|_| {
                DependencyId::new(format!("P6-DEP-ROW-{}", row.row_index)).unwrap()
            });

            let rel_type = match row.get_non_empty("pred_type").unwrap_or("PR_FS") {
                "PR_FS" => RelationshipType::Fs,
                "PR_SS" => RelationshipType::Ss,
                "PR_FF" => RelationshipType::Ff,
                "PR_SF" => RelationshipType::Sf,
                other => {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Dependency,
                        code: "XER_UNKNOWN_PRED_TYPE".to_string(),
                        table: Some("TASKPRED".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("pred_type".to_string()),
                        entity_id: Some(raw_pk.clone()),
                        message: format!(
                            "Unsupported P6 pred_type '{other}' on TASKPRED '{raw_pk}'; defaulting representation to FS while marking error."
                        ),
                        remediation: None,
                    });
                    RelationshipType::Fs
                }
            };

            let lag = parse_p6_signed_hours_to_duration(
                row.get_non_empty("lag_hr_cnt"),
                "TASKPRED",
                row,
                "lag_hr_cnt",
                &raw_pk,
                &mut issues,
            );

            let mut p6_ext = BTreeMap::new();
            p6_ext.insert("p6_task_pred_id".to_string(), json!(raw_pk));
            p6_ext.insert("p6_pred_task_id".to_string(), json!(raw_pred.unwrap_or("")));
            p6_ext.insert("p6_task_id".to_string(), json!(raw_succ.unwrap_or("")));
            if let Some(lag_raw) = row.get_non_empty("lag_hr_cnt") {
                p6_ext.insert("p6_lag_hr_cnt".to_string(), json!(lag_raw));
            }
            if let Some(arel) = row.get_non_empty("arel_id") {
                p6_ext.insert("p6_arel_id".to_string(), json!(arel));
            }
            let mut adapter_extensions = ExtensionMap::new();
            adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

            dependencies.push(Dependency {
                dependency_id: dep_id,
                project_id: project_id.clone(),
                predecessor_activity_id: pred_act_id.clone(),
                successor_activity_id: succ_act_id.clone(),
                relationship_type: rel_type,
                lag,
                lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
                adapter_extensions,
            });
        }
    }

    // 6. Map TASKRSRC rows (scoped to selected activities) + referenced RSRC rows.
    let mut assignments: Vec<ResourceAssignment> = Vec::new();
    let mut p6_to_canonical_tr: BTreeMap<String, ResourceAssignmentId> = BTreeMap::new();
    let mut referenced_p6_rsrc_ids = BTreeSet::new();
    let mut seen_assign_pks = BTreeSet::new();

    if let Some(tr_tbl) = doc.table("TASKRSRC") {
        for row in &tr_tbl.rows {
            let Some(raw_tid) = row.get_non_empty("task_id") else {
                continue;
            };
            let Some(act_id) = p6_to_canonical_task.get(raw_tid) else {
                continue;
            };
            let Some(raw_rid) = row.get_non_empty("rsrc_id") else {
                continue;
            };
            let raw_pk = row
                .get_non_empty("taskrsrc_id")
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("ROW-{}", row.row_index));
            if !seen_assign_pks.insert(raw_pk.clone()) {
                continue;
            }

            referenced_p6_rsrc_ids.insert(raw_rid.to_string());
            let assign_id =
                ResourceAssignmentId::new(format!("P6-TR-{raw_pk}")).unwrap_or_else(|_| {
                    ResourceAssignmentId::new(format!("P6-TR-ROW-{}", row.row_index)).unwrap()
                });
            let rsrc_id = ResourceId::new(format!("P6-RSRC-{raw_rid}")).unwrap_or_else(|_| {
                ResourceId::new(format!("P6-RSRC-ROW-{}", row.row_index)).unwrap()
            });

            let rsrc_curr = row
                .get_non_empty("curr_id")
                .and_then(|cid| currency_lookup.get(cid).cloned())
                .or_else(|| rsrc_curr_lookup.get(raw_rid).cloned())
                .unwrap_or_else(|| project.base_currency.clone());

            let planned_qty = parse_optional_decimal(
                row.get_non_empty("target_qty"),
                "TASKRSRC",
                row,
                "target_qty",
                &raw_pk,
                false,
                &mut issues,
            );
            let actual_qty = parse_optional_decimal(
                row.get_non_empty("act_reg_qty")
                    .or_else(|| row.get_non_empty("act_qty")),
                "TASKRSRC",
                row,
                "act_reg_qty",
                &raw_pk,
                false,
                &mut issues,
            );
            let remaining_qty = parse_optional_decimal(
                row.get_non_empty("remain_qty"),
                "TASKRSRC",
                row,
                "remain_qty",
                &raw_pk,
                false,
                &mut issues,
            );

            let planned_cost = parse_optional_cost(
                row.get_non_empty("target_cost"),
                &rsrc_curr,
                "TASKRSRC",
                row,
                "target_cost",
                &raw_pk,
                &mut issues,
            );
            let actual_cost = parse_optional_cost(
                row.get_non_empty("act_reg_cost")
                    .or_else(|| row.get_non_empty("act_cost")),
                &rsrc_curr,
                "TASKRSRC",
                row,
                "act_reg_cost",
                &raw_pk,
                &mut issues,
            );
            let remaining_cost = parse_optional_cost(
                row.get_non_empty("remain_cost"),
                &rsrc_curr,
                "TASKRSRC",
                row,
                "remain_cost",
                &raw_pk,
                &mut issues,
            );

            let mut p6_ext = BTreeMap::new();
            p6_ext.insert("p6_taskrsrc_id".to_string(), json!(raw_pk));
            p6_ext.insert("p6_task_id".to_string(), json!(raw_tid));
            p6_ext.insert("p6_rsrc_id".to_string(), json!(raw_rid));
            let cost_account_id = row.get_non_empty("acct_id").and_then(|acct_id| {
                p6_ext.insert(EXT_P6_ACCT_ID.to_string(), json!(acct_id));
                p6_to_canonical_acct.get(acct_id).cloned()
            });
            let mut adapter_extensions = ExtensionMap::new();
            adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

            p6_to_canonical_tr.insert(raw_pk.clone(), assign_id.clone());
            assignments.push(ResourceAssignment {
                resource_assignment_id: assign_id,
                project_id: project_id.clone(),
                activity_id: act_id.clone(),
                resource_id: rsrc_id,
                cost_account_id,
                unit_of_measure: ResourceUnit::Hours, // refined below after reading RSRC
                planned_quantity: planned_qty,
                actual_quantity: actual_qty,
                remaining_quantity: remaining_qty,
                planned_cost,
                actual_cost,
                remaining_cost,
                adapter_extensions,
            });
        }
    }

    let mut resources: Vec<Resource> = Vec::new();
    let mut p6_to_canonical_rsrc: BTreeMap<String, ResourceId> = BTreeMap::new();
    let mut rsrc_units: BTreeMap<ResourceId, ResourceUnit> = BTreeMap::new();
    let mut seen_rsrc_pks = BTreeSet::new();
    if let Some(rsrc_tbl) = doc.table("RSRC") {
        for row in &rsrc_tbl.rows {
            let Some(raw_rid) = row.get_non_empty("rsrc_id") else {
                continue;
            };
            // Keep resources referenced by this project (or all if single-project XER).
            let include = doc.table("PROJECT").is_some_and(|p| p.rows.len() == 1)
                || referenced_p6_rsrc_ids.contains(raw_rid);
            if !include || !seen_rsrc_pks.insert(raw_rid.to_string()) {
                continue;
            }
            let Some(rsrc_id) = ResourceId::new(format!("P6-RSRC-{raw_rid}")).ok() else {
                continue;
            };
            let resource_code = row
                .get_non_empty("rsrc_short_name")
                .map(ToString::to_string)
                .unwrap_or_else(|| raw_rid.to_string());
            let name = row
                .get_non_empty("rsrc_name")
                .map(ToString::to_string)
                .unwrap_or_else(|| resource_code.clone());

            let resource_type = match row.get_non_empty("rsrc_type").unwrap_or("RT_Labor") {
                "RT_Labor" => ResourceType::Labor,
                "RT_Equip" => ResourceType::Equipment,
                "RT_Mat" => ResourceType::Material,
                other => {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Warning,
                        category: XerAuditCategory::Resource,
                        code: "XER_UNKNOWN_RESOURCE_TYPE".to_string(),
                        table: Some("RSRC".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("rsrc_type".to_string()),
                        entity_id: Some(raw_rid.to_string()),
                        message: format!(
                            "Unrecognized P6 resource type '{other}' on resource '{raw_rid}'; mapping to Other."
                        ),
                        remediation: None,
                    });
                    ResourceType::Other
                }
            };

            let unit_of_measure = match resource_type {
                ResourceType::Labor => ResourceUnit::Hours,
                ResourceType::Equipment => ResourceUnit::EquipmentHours,
                ResourceType::Material | ResourceType::Other => row
                    .get_non_empty("unit_id")
                    .and_then(|uid| unit_lookup.get(uid))
                    .map(|raw_u| map_unit_abbr(raw_u))
                    .unwrap_or_else(|| match resource_type {
                        ResourceType::Material => ResourceUnit::Each,
                        _ => ResourceUnit::Hours,
                    }),
            };
            let final_unit = row
                .get_non_empty("unit_id")
                .and_then(|uid| unit_lookup.get(uid))
                .map(|raw_u| map_unit_abbr(raw_u))
                .unwrap_or(unit_of_measure);
            rsrc_units.insert(rsrc_id.clone(), final_unit.clone());

            let rsrc_curr = row
                .get_non_empty("curr_id")
                .and_then(|cid| currency_lookup.get(cid).cloned())
                .unwrap_or_else(|| project.base_currency.clone());

            let unit_cost = match rate_lookup.get(raw_rid) {
                Some(rate_dec) => CostAmount::known(Money::new(*rate_dec, rsrc_curr.clone())),
                None => CostAmount::unknown_with_reason(
                    "No explicit RSRCRATE cost_per_qty found for Primavera P6 resource",
                ),
            };

            let default_calendar_id = row
                .get_non_empty("clndr_id")
                .and_then(|cid| p6_to_canonical_calendar.get(cid).cloned());

            let mut p6_ext = BTreeMap::new();
            p6_ext.insert("p6_rsrc_id".to_string(), json!(raw_rid));
            p6_ext.insert(
                "p6_rsrc_type".to_string(),
                json!(row.get_non_empty("rsrc_type").unwrap_or("")),
            );
            if let Some(uid) = row.get_non_empty("unit_id") {
                p6_ext.insert("p6_unit_id".to_string(), json!(uid));
            }
            if let Some(max_qty) = max_qty_lookup.get(raw_rid) {
                p6_ext.insert("max_qty_per_hr".to_string(), json!(max_qty.to_string()));
            }
            let mut adapter_extensions = ExtensionMap::new();
            adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

            p6_to_canonical_rsrc.insert(raw_rid.to_string(), rsrc_id.clone());
            resources.push(Resource {
                resource_id: rsrc_id,
                project_id: project_id.clone(),
                resource_code,
                name,
                description: row.get_non_empty("rsrc_notes").map(ToString::to_string),
                resource_type,
                unit_of_measure: final_unit,
                default_calendar_id,
                default_currency: Some(rsrc_curr),
                unit_cost,
                adapter_extensions,
            });
        }
    }
    for assign in &mut assignments {
        if let Some(unit) = rsrc_units.get(&assign.resource_id) {
            assign.unit_of_measure = unit.clone();
        }
    }

    let exchange_rates = build_model_exchange_rates(
        &project,
        &resources,
        &assignments,
        &currency_rate_lookup,
        options.imported_at,
    );

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.activities = activities;
    model.dependencies = dependencies;
    model.calendars = calendars;
    model.resources = resources;
    model.resource_assignments = assignments;
    model.cost_accounts = cost_accounts;
    model.constraints = constraints;
    model.exchange_rates = exchange_rates;
    // CRITICAL INVARIANT: never populate ScheduleModel.calculation_results with imported P6 CPM values.
    model.calculation_results = None;
    model.revision = CempRevisionBinding {
        cemp_project_id: None,
        cemp_project_revision: None,
        schedule_revision: 1,
        model_sha256: None,
        source_artifacts: vec![cemp_schedule::ArtifactProvenanceRef {
            artifact_id: format!(
                "XER-{}",
                &doc.source_sha256[..12.min(doc.source_sha256.len())]
            ),
            path: "source.xer".to_string(),
            sha256: doc.source_sha256.clone(),
            artifact_type: Some("primavera_p6_xer".to_string()),
            description: Some(format!(
                "Read-only Primavera P6 XER v{} source payload",
                doc.header.version
            )),
        }],
        export_artifacts: Vec::new(),
    };
    model.authority_status = ScheduleAuthorityStatus::Draft;

    let mut root_p6_ext = BTreeMap::new();
    root_p6_ext.insert("xer_version".to_string(), json!(doc.header.version));
    root_p6_ext.insert(
        "selected_p6_proj_id".to_string(),
        json!(selected_p6_proj_id),
    );
    root_p6_ext.insert("source_sha256".to_string(), json!(doc.source_sha256));
    let ext_rel_count = doc
        .table("TASKPRED")
        .map(|t| {
            t.rows
                .iter()
                .filter(|r| {
                    r.get_non_empty("proj_id") == Some(selected_p6_proj_id.as_str())
                        && r.get_non_empty("pred_proj_id")
                            .is_some_and(|pp| pp != selected_p6_proj_id.as_str())
                })
                .count()
        })
        .unwrap_or(0);
    if ext_rel_count > 0 {
        root_p6_ext.insert(
            "external_relationship_count".to_string(),
            json!(ext_rel_count),
        );
    }
    let projcost_count = doc
        .table("PROJCOST")
        .map(|t| {
            t.rows
                .iter()
                .filter(|r| {
                    r.get_non_empty("proj_id").is_none()
                        || r.get_non_empty("proj_id") == Some(selected_p6_proj_id.as_str())
                })
                .count()
        })
        .unwrap_or(0);
    if projcost_count > 0 {
        root_p6_ext.insert("projcost_row_count".to_string(), json!(projcost_count));
    }
    if let Some(rate_tbl) = doc.table("RSRCRATE") {
        let mut band_counts: BTreeMap<String, usize> = BTreeMap::new();
        for r in &rate_tbl.rows {
            if let Some(rid) = r.get_non_empty("rsrc_id") {
                *band_counts.entry(rid.to_string()).or_insert(0) += 1;
            }
        }
        let multi_band: BTreeMap<String, usize> =
            band_counts.into_iter().filter(|(_, c)| *c > 1).collect();
        if !multi_band.is_empty() {
            root_p6_ext.insert("multi_rate_band_resources".to_string(), json!(multi_band));
        }
    }
    model
        .adapter_extensions
        .insert("primavera_p6".to_string(), root_p6_ext);

    attach_activity_codes(doc, &selected_p6_proj_id, &p6_to_canonical_task, &mut model);
    attach_udfs(
        doc,
        &selected_p6_proj_id,
        &p6_to_canonical_wbs,
        &p6_to_canonical_task,
        &p6_to_canonical_rsrc,
        &p6_to_canonical_tr,
        &mut model,
        &mut issues,
    );
    if let Some(baseline) = extract_baseline_summary(doc, project_row, &selected_p6_proj_id) {
        let _ = write_p6_extension_field(&mut model.adapter_extensions, EXT_BASELINE, &baseline);
    }

    // Run canonical cemp-schedule structural & domain validation.
    let domain_validation = model.validate();
    issues.extend(convert_domain_validation_issues(&domain_validation));

    summary.selected_project_id = Some(selected_p6_proj_id.clone());
    summary.wbs_count = model.wbs.len();
    summary.activity_count = model.activities.len();
    summary.dependency_count = model.dependencies.len();
    summary.calendar_count = model.calendars.len();
    summary.resource_count = model.resources.len();
    summary.resource_assignment_count = model.resource_assignments.len();
    summary.constraint_count = model.constraints.len();

    let canonical_model_sha256 = model.canonical_sha256().ok();
    if let Some(sha) = &canonical_model_sha256 {
        model.revision.model_sha256 = Some(sha.clone());
    }

    // Optional separate M7.2 CPM recalculation (never written into model.calculation_results).
    let recalculated_cpm = if options.compute_cpm_after_import && domain_validation.is_valid {
        match ScheduleEngine::calculate(&model) {
            Ok(out) => Some(out),
            Err(ScheduleEngineError::Validation(ScheduleValidationError::InvalidModel(v))) => {
                issues.extend(convert_domain_validation_issues(&v));
                None
            }
            Err(err) => {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::DomainValidation,
                    code: "CEMP_CPM_RECALCULATION_FAILED".to_string(),
                    table: None,
                    row_index: None,
                    source_line: None,
                    field: None,
                    entity_id: None,
                    message: format!("CEMP CPM recalculation failed after XER import: {err}"),
                    remediation: None,
                });
                None
            }
        }
    } else {
        None
    };

    let audit = XerScheduleAuditReport::build(
        doc.source_sha256.clone(),
        doc.detected_encoding,
        summary,
        issues,
        Some(domain_validation),
    );

    if audit.is_valid {
        model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    }

    let provenance = XerImportProvenance::from_document(
        doc,
        Some(selected_p6_proj_id.clone()),
        Some(model.project.project_code.clone()),
        canonical_model_sha256,
        options.imported_at,
    );

    Ok(XerScheduleMapping {
        model,
        selected_p6_proj_id,
        audit,
        provenance,
        recalculated_cpm,
    })
}

fn select_project_row<'a>(
    project_table: &'a crate::xer_model::XerTable,
    selected_project_id: Option<&str>,
) -> Result<&'a XerRow, XerMappingError> {
    let available: Vec<String> = project_table
        .rows
        .iter()
        .filter_map(|r| r.get_non_empty("proj_id").map(ToString::to_string))
        .collect();

    match selected_project_id {
        Some(req) => project_table
            .rows
            .iter()
            .find(|r| r.get_non_empty("proj_id") == Some(req))
            .ok_or_else(|| XerMappingError::SelectedProjectNotFound {
                requested: req.to_string(),
                available: available.join(", "),
            }),
        None => {
            if project_table.rows.len() == 1 {
                Ok(&project_table.rows[0])
            } else {
                Err(XerMappingError::AmbiguousMultiProject {
                    available: available.join(", "),
                })
            }
        }
    }
}

fn build_currency_lookup(doc: &XerDocument) -> BTreeMap<String, CurrencyCode> {
    let mut map = BTreeMap::new();
    let Some(tbl) = doc.table("CURRTYPE") else {
        return map;
    };
    for row in &tbl.rows {
        let Some(curr_id) = row.get_non_empty("curr_id") else {
            continue;
        };
        let Some(short) = row.get_non_empty("curr_short_name") else {
            continue;
        };
        let upper = short.to_ascii_uppercase();
        if let Ok(code) = CurrencyCode::new(upper) {
            map.insert(curr_id.to_string(), code);
        }
    }
    map
}

fn build_currency_rate_lookup(doc: &XerDocument) -> BTreeMap<CurrencyCode, ExactDecimal> {
    let mut map = BTreeMap::new();
    let Some(tbl) = doc.table("CURRTYPE") else {
        return map;
    };
    for row in &tbl.rows {
        let Some(short) = row.get_non_empty("curr_short_name") else {
            continue;
        };
        let Some(raw_rate) = row.get_non_empty("base_exch_rate") else {
            continue;
        };
        let Ok(code) = CurrencyCode::new(short.to_ascii_uppercase()) else {
            continue;
        };
        let Ok(rate) = ExactDecimal::parse(raw_rate) else {
            continue;
        };
        if rate.is_positive() {
            map.entry(code).or_insert(rate);
        }
    }
    map
}

fn build_resource_currency_lookup(
    doc: &XerDocument,
    currency_lookup: &BTreeMap<String, CurrencyCode>,
) -> BTreeMap<String, CurrencyCode> {
    let mut map = BTreeMap::new();
    let Some(tbl) = doc.table("RSRC") else {
        return map;
    };
    for row in &tbl.rows {
        let Some(rid) = row.get_non_empty("rsrc_id") else {
            continue;
        };
        let Some(cid) = row.get_non_empty("curr_id") else {
            continue;
        };
        if let Some(code) = currency_lookup.get(cid) {
            map.insert(rid.to_string(), code.clone());
        }
    }
    map
}

fn project_effective_calendar_date(project: &Project) -> CalendarDate {
    let from_dt = |opt: Option<&ScheduleDateTime>| -> Option<CalendarDate> {
        match opt? {
            ScheduleDateTime::DateOnly(d) => Some(*d),
            ScheduleDateTime::LocalDateTime { date_time, .. } => {
                Some(CalendarDate(date_time.0.date()))
            }
            ScheduleDateTime::Utc(ts) => Some(CalendarDate(ts.0.date_naive())),
        }
    };
    from_dt(project.data_date.as_ref())
        .or_else(|| from_dt(project.project_start.as_ref()))
        .unwrap_or_else(|| CalendarDate::from_ymd(2000, 1, 1).expect("valid fallback date"))
}

fn build_model_exchange_rates(
    project: &Project,
    resources: &[Resource],
    assignments: &[ResourceAssignment],
    currency_rate_lookup: &BTreeMap<CurrencyCode, ExactDecimal>,
    recorded_at: Option<cemp_schedule::TimestampUtc>,
) -> Vec<ExchangeRateRecord> {
    let mut foreign_currencies: BTreeSet<CurrencyCode> = BTreeSet::new();
    let mut record_cost_curr = |cost: &CostAmount| {
        if let Some(money) = cost.as_known() {
            if money.currency != project.base_currency {
                foreign_currencies.insert(money.currency.clone());
            }
        }
    };

    for res in resources {
        record_cost_curr(&res.unit_cost);
    }
    for assign in assignments {
        record_cost_curr(&assign.planned_cost);
        record_cost_curr(&assign.actual_cost);
        record_cost_curr(&assign.remaining_cost);
    }

    let Some(&target_rate) = currency_rate_lookup.get(&project.base_currency) else {
        return Vec::new();
    };
    if !target_rate.is_positive() {
        return Vec::new();
    }

    let effective_date = project_effective_calendar_date(project);
    let mut rates = Vec::new();
    for src_curr in foreign_currencies {
        let Some(&src_rate) = currency_rate_lookup.get(&src_curr) else {
            continue;
        };
        if !src_rate.is_positive() {
            continue;
        }
        let Ok(rate) = target_rate.checked_div_rounded(src_rate, 8, RoundingMode::HalfUp) else {
            continue;
        };
        if !rate.is_positive() {
            continue;
        }
        rates.push(ExchangeRateRecord {
            source_currency: src_curr,
            target_currency: project.base_currency.clone(),
            rate,
            effective_date,
            rate_source: "Primavera P6 CURRTYPE.base_exch_rate".to_string(),
            reference_id: None,
            recorded_at,
        });
    }
    rates
}

fn build_unit_lookup(doc: &XerDocument) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(tbl) = doc.table("UMEASURE") else {
        return map;
    };
    for row in &tbl.rows {
        if let (Some(id), Some(abbr)) = (
            row.get_non_empty("unit_id"),
            row.get_non_empty("unit_abbrev")
                .or_else(|| row.get_non_empty("unit_name")),
        ) {
            map.insert(id.to_string(), abbr.to_string());
        }
    }
    map
}

fn build_resource_rate_lookup(
    doc: &XerDocument,
    issues: &mut Vec<XerAuditIssue>,
) -> (
    BTreeMap<String, ExactDecimal>,
    BTreeMap<String, ExactDecimal>,
) {
    let mut cost_map = BTreeMap::new();
    let mut max_qty_map = BTreeMap::new();
    let Some(tbl) = doc.table("RSRCRATE") else {
        return (cost_map, max_qty_map);
    };
    let mut sorted_rows: Vec<_> = tbl.rows.iter().collect();
    sorted_rows.sort_by(|a, b| {
        let sa = a.get_non_empty("start_date").unwrap_or("");
        let sb = b.get_non_empty("start_date").unwrap_or("");
        let ra = a.get_non_empty("rsrc_rate_id").unwrap_or("");
        let rb = b.get_non_empty("rsrc_rate_id").unwrap_or("");
        sa.cmp(sb)
            .then_with(|| ra.cmp(rb))
            .then_with(|| a.row_index.cmp(&b.row_index))
    });
    for row in sorted_rows {
        let Some(rid) = row.get_non_empty("rsrc_id") else {
            continue;
        };
        if let Some(raw_max) = row.get_non_empty("max_qty_per_hr") {
            if let Ok(dec) = ExactDecimal::parse(raw_max) {
                if !dec.is_negative() {
                    max_qty_map.entry(rid.to_string()).or_insert(dec);
                }
            }
        }
        let Some(raw_rate) = row.get_non_empty("cost_per_qty") else {
            continue;
        };
        match ExactDecimal::parse(raw_rate) {
            Ok(dec) if !dec.is_negative() => {
                cost_map.entry(rid.to_string()).or_insert(dec);
            }
            Ok(_) => {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Cost,
                    code: "XER_NEGATIVE_RESOURCE_RATE".to_string(),
                    table: Some("RSRCRATE".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some("cost_per_qty".to_string()),
                    entity_id: Some(rid.to_string()),
                    message: format!(
                        "Negative resource unit rate '{raw_rate}' for resource '{rid}'."
                    ),
                    remediation: None,
                });
            }
            Err(_) => {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Cost,
                    code: "XER_INVALID_RESOURCE_RATE".to_string(),
                    table: Some("RSRCRATE".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some("cost_per_qty".to_string()),
                    entity_id: Some(rid.to_string()),
                    message: format!(
                        "Invalid decimal cost_per_qty '{raw_rate}' for resource '{rid}'."
                    ),
                    remediation: None,
                });
            }
        }
    }
    (cost_map, max_qty_map)
}

fn map_unit_abbr(raw: &str) -> ResourceUnit {
    match raw.trim().to_ascii_lowercase().as_str() {
        "h" | "hr" | "hrs" | "hour" | "hours" => ResourceUnit::Hours,
        "md" | "pd" | "person_day" | "person_days" => ResourceUnit::PersonDays,
        "eh" | "equipment_hours" => ResourceUnit::EquipmentHours,
        "d" | "day" | "days" => ResourceUnit::Days,
        "m3" | "cum" => ResourceUnit::CubicMeters,
        "m2" | "sqm" => ResourceUnit::SquareMeters,
        "m" | "lm" => ResourceUnit::LinearMeters,
        "kg" => ResourceUnit::Kilograms,
        "t" | "ton" | "tonne" | "tonnes" | "mt" => ResourceUnit::Tonnes,
        "ea" | "each" | "pcs" | "nr" => ResourceUnit::Each,
        "ls" | "lump" | "lump_sum" => ResourceUnit::LumpSum,
        _ => ResourceUnit::Custom(raw.trim().to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn map_project_row(
    doc: &XerDocument,
    row: &XerRow,
    project_id: &ProjectId,
    selected_p6_proj_id: &str,
    currency_lookup: &BTreeMap<String, CurrencyCode>,
    p6_to_canonical_calendar: &BTreeMap<String, CalendarId>,
    flag_default_calendar: Option<CalendarId>,
    issues: &mut Vec<XerAuditIssue>,
) -> Project {
    let project_code = row
        .get_non_empty("proj_short_name")
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("P6-{selected_p6_proj_id}"));
    let name = row
        .get_non_empty("proj_name")
        .or_else(|| row.get_non_empty("proj_short_name"))
        .map(ToString::to_string)
        .unwrap_or_else(|| project_code.clone());

    let base_currency = resolve_project_currency(doc, row, currency_lookup, issues);

    let default_calendar_id = row
        .get_non_empty("clndr_id")
        .and_then(|cid| p6_to_canonical_calendar.get(cid).cloned())
        .or(flag_default_calendar);

    let project_start = parse_p6_optional_datetime(
        row.get_non_empty("plan_start_date"),
        "PROJECT",
        row,
        "plan_start_date",
        selected_p6_proj_id,
        issues,
    );
    let planned_project_finish = parse_p6_optional_datetime(
        row.get_non_empty("plan_end_date")
            .or_else(|| row.get_non_empty("scd_end_date")),
        "PROJECT",
        row,
        "plan_end_date",
        selected_p6_proj_id,
        issues,
    );
    let data_date = parse_p6_optional_datetime(
        row.get_non_empty("last_recalc_date"),
        "PROJECT",
        row,
        "last_recalc_date",
        selected_p6_proj_id,
        issues,
    );

    let mut p6_ext = BTreeMap::new();
    p6_ext.insert("p6_proj_id".to_string(), json!(selected_p6_proj_id));
    if let Some(short) = row.get_non_empty("proj_short_name") {
        p6_ext.insert("proj_short_name".to_string(), json!(short));
    }
    if let Some(cid) = row.get_non_empty("clndr_id") {
        p6_ext.insert("p6_default_clndr_id".to_string(), json!(cid));
    }
    if let Some(pct_type) = row.get_non_empty("def_complete_pct_type") {
        p6_ext.insert("def_complete_pct_type".to_string(), json!(pct_type));
    }
    if let Some(outer_dep) = row.get_non_empty("sched_outer_depend_type") {
        p6_ext.insert("sched_outer_depend_type".to_string(), json!(outer_dep));
    }
    if let Some(mode) = row.get_non_empty("sched_mode") {
        p6_ext.insert("p6_sched_mode".to_string(), json!(mode));
    }
    if let Some(sched_tbl) = doc.table("SCHEDOPTIONS") {
        if let Some(srow) = sched_tbl
            .rows
            .iter()
            .find(|r| r.get_non_empty("proj_id") == Some(selected_p6_proj_id))
            .or_else(|| {
                sched_tbl
                    .rows
                    .iter()
                    .find(|r| r.get_non_empty("proj_id").is_none())
            })
        {
            let mut sched_opts: BTreeMap<String, String> = BTreeMap::new();
            for (col, val) in &srow.fields_by_name {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    sched_opts.insert(col.clone(), trimmed.to_string());
                }
            }
            if !sched_opts.is_empty() {
                p6_ext.insert("sched_options".to_string(), json!(sched_opts));
            }
        }
    }
    let mut adapter_extensions = ExtensionMap::new();
    adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

    Project {
        project_id: project_id.clone(),
        project_code,
        name,
        description: row.get_non_empty("proj_url").map(ToString::to_string),
        project_start,
        planned_project_finish,
        data_date,
        default_calendar_id,
        base_currency,
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions,
    }
}

fn resolve_project_currency(
    doc: &XerDocument,
    project_row: &XerRow,
    currency_lookup: &BTreeMap<String, CurrencyCode>,
    issues: &mut Vec<XerAuditIssue>,
) -> CurrencyCode {
    if let Some(cid) = project_row.get_non_empty("curr_id") {
        if let Some(code) = currency_lookup.get(cid) {
            return code.clone();
        }
        if let Ok(code) = CurrencyCode::new(cid.to_ascii_uppercase()) {
            return code;
        }
    }
    if let Some(hdr_curr) = doc.header.currency_code.as_deref() {
        if let Ok(code) = CurrencyCode::new(hdr_curr.to_ascii_uppercase()) {
            return code;
        }
    }
    issues.push(XerAuditIssue {
        severity: XerAuditSeverity::Warning,
        category: XerAuditCategory::Cost,
        code: "XER_CURRENCY_UNSPECIFIED".to_string(),
        table: Some("PROJECT".to_string()),
        row_index: Some(project_row.row_index),
        source_line: Some(project_row.source_line),
        field: Some("curr_id".to_string()),
        entity_id: project_row.get_non_empty("proj_id").map(ToString::to_string),
        message: "PROJECT row lacks resolvable CURRTYPE currency; using explicit fallback currency 'USD' with warning.".to_string(),
        remediation: Some("Verify CURRTYPE and PROJECT.curr_id in P6 XER export.".to_string()),
    });
    CurrencyCode::new("USD").expect("USD is a valid ISO-4217 currency")
}

struct MappedTask {
    activity: Activity,
    constraints: Vec<ScheduleConstraint>,
}

#[allow(clippy::too_many_arguments)]
fn map_task_row(
    doc: &XerDocument,
    row: &XerRow,
    raw_tid: &str,
    activity_id: &ActivityId,
    project_id: &ProjectId,
    p6_to_canonical_wbs: &BTreeMap<String, WbsId>,
    p6_to_canonical_calendar: &BTreeMap<String, CalendarId>,
    p6_to_canonical_acct: &BTreeMap<String, CostAccountId>,
    issues: &mut Vec<XerAuditIssue>,
) -> MappedTask {
    let activity_code = row
        .get_non_empty("task_code")
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("P6-TASK-{raw_tid}"));
    let name = row
        .get_non_empty("task_name")
        .map(ToString::to_string)
        .unwrap_or_else(|| activity_code.clone());

    let wbs_id = row.get_non_empty("wbs_id").and_then(|wid| {
        p6_to_canonical_wbs
            .get(wid)
            .cloned()
            .or_else(|| make_wbs_id(wid))
    });

    let activity_type = match row.get_non_empty("task_type").unwrap_or("TT_Task") {
        "TT_Task" => ActivityType::TaskDependent,
        "TT_Rsrc" => ActivityType::ResourceDependent,
        "TT_Mile" => ActivityType::StartMilestone,
        "TT_FinMile" => ActivityType::FinishMilestone,
        "TT_LOE" => ActivityType::LevelOfEffort,
        "TT_WBS" => ActivityType::WbsSummary,
        other => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Activity,
                code: "XER_UNKNOWN_TASK_TYPE".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("task_type".to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!("Unsupported P6 task_type '{other}' on TASK '{raw_tid}'."),
                remediation: None,
            });
            ActivityType::TaskDependent
        }
    };

    let status = match row.get_non_empty("status_code").unwrap_or("TK_NotStart") {
        "TK_NotStart" => ActivityStatus::NotStarted,
        "TK_Active" => ActivityStatus::InProgress,
        "TK_Complete" => ActivityStatus::Completed,
        other => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Activity,
                code: "XER_UNKNOWN_STATUS_CODE".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("status_code".to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!("Unsupported P6 status_code '{other}' on TASK '{raw_tid}'."),
                remediation: None,
            });
            ActivityStatus::NotStarted
        }
    };

    let percent_complete_type = match row.get_non_empty("complete_pct_type").unwrap_or("CP_Drtn") {
        "CP_Drtn" => PercentCompleteType::Duration,
        "CP_Phys" => PercentCompleteType::Physical,
        "CP_Units" => PercentCompleteType::Units,
        other => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Warning,
                category: XerAuditCategory::Activity,
                code: "XER_UNKNOWN_PCT_TYPE".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("complete_pct_type".to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!(
                    "Unrecognized P6 complete_pct_type '{other}' on TASK '{raw_tid}'; defaulting to Duration."
                ),
                remediation: None,
            });
            PercentCompleteType::Duration
        }
    };

    let original_duration = parse_p6_nonneg_hours_to_duration(
        row.get_non_empty("target_drtn_hr_cnt"),
        "TASK",
        row,
        "target_drtn_hr_cnt",
        raw_tid,
        issues,
    )
    .unwrap_or_else(|| {
        if !matches!(
            activity_type,
            ActivityType::StartMilestone | ActivityType::FinishMilestone
        ) {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Warning,
                category: XerAuditCategory::Activity,
                code: "XER_MISSING_TARGET_DURATION".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("target_drtn_hr_cnt".to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!(
                    "Non-milestone TASK '{raw_tid}' is missing 'target_drtn_hr_cnt'; imported duration recorded as 0s."
                ),
                remediation: None,
            });
        }
        ScheduleDuration::from_seconds(0).expect("zero seconds is valid")
    });

    let remaining_duration = parse_p6_nonneg_hours_to_duration(
        row.get_non_empty("remain_drtn_hr_cnt"),
        "TASK",
        row,
        "remain_drtn_hr_cnt",
        raw_tid,
        issues,
    );
    let actual_duration = parse_p6_nonneg_hours_to_duration(
        row.get_non_empty("act_drtn_hr_cnt"),
        "TASK",
        row,
        "act_drtn_hr_cnt",
        raw_tid,
        issues,
    );

    let percent_complete = parse_p6_percent_complete(row, raw_tid, percent_complete_type, issues);

    let planned_start = parse_p6_optional_datetime(
        row.get_non_empty("target_start_date"),
        "TASK",
        row,
        "target_start_date",
        raw_tid,
        issues,
    );
    let planned_finish = parse_p6_optional_datetime(
        row.get_non_empty("target_end_date"),
        "TASK",
        row,
        "target_end_date",
        raw_tid,
        issues,
    );
    let actual_start = parse_p6_optional_datetime(
        row.get_non_empty("act_start_date"),
        "TASK",
        row,
        "act_start_date",
        raw_tid,
        issues,
    );
    let actual_finish = parse_p6_optional_datetime(
        row.get_non_empty("act_end_date"),
        "TASK",
        row,
        "act_end_date",
        raw_tid,
        issues,
    );

    let calendar_id = row.get_non_empty("clndr_id").map(|cid| {
        p6_to_canonical_calendar
            .get(cid)
            .cloned()
            .unwrap_or_else(|| {
                CalendarId::new(format!("P6-CAL-{cid}")).unwrap_or_else(|_| {
                    CalendarId::new(format!("P6-CAL-ROW-{}", row.row_index)).unwrap()
                })
            })
    });

    // Preserve exported P6 CPM outputs strictly as external reference provenance (never in calculation_results).
    let mut p6_ext = BTreeMap::new();
    p6_ext.insert("p6_task_id".to_string(), json!(raw_tid));
    p6_ext.insert("p6_task_code".to_string(), json!(activity_code));
    if let Some(wid) = row.get_non_empty("wbs_id") {
        p6_ext.insert("p6_wbs_id".to_string(), json!(wid));
    }
    let cost_account_id = row.get_non_empty("acct_id").and_then(|acct_id| {
        p6_ext.insert(EXT_P6_ACCT_ID.to_string(), json!(acct_id));
        p6_to_canonical_acct.get(acct_id).cloned()
    });
    let mut reference_notes = Vec::new();
    for (col, label) in [
        ("early_start_date", "P6 exported early_start_date"),
        ("early_end_date", "P6 exported early_end_date"),
        ("late_start_date", "P6 exported late_start_date"),
        ("late_end_date", "P6 exported late_end_date"),
        ("total_float_hr_cnt", "P6 exported total_float_hr_cnt"),
        ("free_float_hr_cnt", "P6 exported free_float_hr_cnt"),
    ] {
        if let Some(val) = row.get_non_empty(col) {
            p6_ext.insert(format!("p6_{col}"), json!(val));
            reference_notes.push(format!("{label}: {val}"));
        }
    }
    for col in ["cstr_type", "cstr_date", "cstr_type2", "cstr_date2"] {
        if let Some(val) = row.get_non_empty(col) {
            p6_ext.insert(format!("p6_{col}"), json!(val));
        }
    }

    let mut adapter_extensions = ExtensionMap::new();
    adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

    let budgeted_cost = CostAmount::unknown_with_reason(
        "Primavera P6 TASK rows do not store standalone budgets; resource costs reside on TASKRSRC",
    );
    let actual_cost = CostAmount::unknown_with_reason(
        "Primavera P6 TASK rows do not store standalone actual costs; resource costs reside on TASKRSRC",
    );
    let remaining_cost = CostAmount::unknown_with_reason(
        "Primavera P6 TASK rows do not store standalone remaining costs; resource costs reside on TASKRSRC",
    );

    let source_provenance = SourceProvenance {
        source_document: Some("primavera_p6_xer".to_string()),
        source_document_id: None,
        source_document_sha256: Some(doc.source_sha256.clone()),
        pdf_page: None,
        table_id: Some("TASK".to_string()),
        row_index: Some(row.row_index as u32),
        uncertainty_flags: Vec::new(),
        confidence_note: Some(
            "Imported deterministically from Primavera P6 XER TASK record.".to_string(),
        ),
        field_provenance: BTreeMap::new(),
        external_reference_notes: reference_notes,
    };

    let mut constraints = Vec::new();
    for (idx, (type_col, date_col)) in [("cstr_type", "cstr_date"), ("cstr_type2", "cstr_date2")]
        .into_iter()
        .enumerate()
    {
        if let Some(raw_cstr) = row.get_non_empty(type_col) {
            if let Some(cstr) = map_task_constraint(
                row,
                raw_tid,
                activity_id,
                project_id,
                idx + 1,
                raw_cstr,
                row.get_non_empty(date_col),
                date_col,
                issues,
            ) {
                constraints.push(cstr);
            }
        }
    }

    let activity = Activity {
        activity_id: activity_id.clone(),
        project_id: project_id.clone(),
        activity_code,
        name,
        description: None,
        wbs_id,
        activity_type,
        original_duration,
        remaining_duration,
        actual_duration,
        planned_start,
        planned_finish,
        actual_start,
        actual_finish,
        percent_complete,
        percent_complete_type,
        calendar_id,
        budgeted_cost,
        actual_cost,
        remaining_cost,
        cost_account_id,
        status,
        source_provenance: Some(source_provenance),
        adapter_extensions,
    };

    MappedTask {
        activity,
        constraints,
    }
}

#[allow(clippy::too_many_arguments)]
fn map_task_constraint(
    row: &XerRow,
    raw_tid: &str,
    activity_id: &ActivityId,
    project_id: &ProjectId,
    slot: usize,
    raw_type: &str,
    raw_date: Option<&str>,
    date_col: &str,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<ScheduleConstraint> {
    let (constraint_type, default_strength) = match raw_type {
        "CS_ASAP" => (
            ConstraintType::AsSoonAsPossible,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_ALAP" => (
            ConstraintType::AsLateAsPossible,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_SNET" | "CS_MSOA" => (
            ConstraintType::StartOnOrAfter,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_SNLT" => (
            ConstraintType::StartOnOrBefore,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_FNET" => (
            ConstraintType::FinishOnOrAfter,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_FNLT" => (
            ConstraintType::FinishOnOrBefore,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_MSO" => (ConstraintType::StartOn, ConstraintStrength::PreferredTarget),
        "CS_MFO" => (
            ConstraintType::FinishOn,
            ConstraintStrength::PreferredTarget,
        ),
        "CS_MSOB" => (ConstraintType::MandatoryStart, ConstraintStrength::Hard),
        "CS_MFOB" => (ConstraintType::MandatoryFinish, ConstraintStrength::Hard),
        other => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Warning,
                category: XerAuditCategory::Constraint,
                code: "XER_UNSUPPORTED_CONSTRAINT_TYPE".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(if slot == 1 { "cstr_type" } else { "cstr_type2" }.to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!(
                    "Unsupported Primavera P6 constraint type '{other}' on TASK '{raw_tid}'; skipped in canonical constraints."
                ),
                remediation: None,
            });
            return None;
        }
    };

    let constraint_date =
        parse_p6_optional_datetime(raw_date, "TASK", row, date_col, raw_tid, issues);
    if constraint_type.requires_date() && constraint_date.is_none() {
        issues.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Constraint,
            code: "XER_CONSTRAINT_MISSING_DATE".to_string(),
            table: Some("TASK".to_string()),
            row_index: Some(row.row_index),
            source_line: Some(row.source_line),
            field: Some(date_col.to_string()),
            entity_id: Some(raw_tid.to_string()),
            message: format!(
                "Constraint '{raw_type}' on TASK '{raw_tid}' requires a valid date in '{date_col}'."
            ),
            remediation: None,
        });
    }

    let constraint_id =
        ConstraintId::new(format!("P6-CSTR-{raw_tid}-{slot}")).unwrap_or_else(|_| {
            ConstraintId::new(format!("P6-CSTR-ROW-{}-{slot}", row.row_index)).unwrap()
        });

    let mut metadata = BTreeMap::new();
    metadata.insert("p6_cstr_type".to_string(), raw_type.to_string());

    Some(ScheduleConstraint {
        constraint_id,
        project_id: project_id.clone(),
        scope: ConstraintScope::Activity(activity_id.clone()),
        constraint_type,
        strength: default_strength,
        constraint_date,
        description: Some(format!("Imported from P6 TASK {raw_type}")),
        source: Some("primavera_p6_xer".to_string()),
        metadata,
    })
}

fn parse_p6_percent_complete(
    row: &XerRow,
    raw_tid: &str,
    pct_type: PercentCompleteType,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<PercentComplete> {
    let preferred_col = match pct_type {
        PercentCompleteType::Physical => "phys_complete_pct",
        PercentCompleteType::Duration => "drtn_complete_pct",
        PercentCompleteType::Units => "units_complete_pct",
    };
    let (col, raw_val) = if let Some(v) = row.get_non_empty(preferred_col) {
        (preferred_col, v)
    } else if let Some(v) = row.get_non_empty("phys_complete_pct") {
        ("phys_complete_pct", v)
    } else {
        let v = row.get_non_empty("drtn_complete_pct")?;
        ("drtn_complete_pct", v)
    };

    match ExactDecimal::parse(raw_val) {
        Ok(dec) => {
            if dec < ExactDecimal::ZERO || dec > ExactDecimal::from_i64(100) {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Activity,
                    code: "XER_INVALID_PERCENT_COMPLETE".to_string(),
                    table: Some("TASK".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some(col.to_string()),
                    entity_id: Some(raw_tid.to_string()),
                    message: format!(
                        "Percent complete '{raw_val}' out of [0, 100] on TASK '{raw_tid}'."
                    ),
                    remediation: None,
                });
            }
            Some(PercentComplete(dec))
        }
        Err(_) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Activity,
                code: "XER_MALFORMED_PERCENT_COMPLETE".to_string(),
                table: Some("TASK".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(col.to_string()),
                entity_id: Some(raw_tid.to_string()),
                message: format!("Malformed decimal '{raw_val}' in '{col}' on TASK '{raw_tid}'."),
                remediation: None,
            });
            None
        }
    }
}

fn parse_p6_nonneg_hours_to_duration(
    raw_opt: Option<&str>,
    table: &str,
    row: &XerRow,
    field: &str,
    entity_id: &str,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<ScheduleDuration> {
    let raw = raw_opt?;
    let dec = match ExactDecimal::parse(raw) {
        Ok(d) => d,
        Err(_) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Activity,
                code: "XER_INVALID_DURATION_DECIMAL".to_string(),
                table: Some(table.to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(field.to_string()),
                entity_id: Some(entity_id.to_string()),
                message: format!("Invalid decimal duration '{raw}' in '{table}.{field}'."),
                remediation: None,
            });
            return None;
        }
    };
    if dec.is_negative() {
        issues.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Activity,
            code: "XER_NEGATIVE_DURATION".to_string(),
            table: Some(table.to_string()),
            row_index: Some(row.row_index),
            source_line: Some(row.source_line),
            field: Some(field.to_string()),
            entity_id: Some(entity_id.to_string()),
            message: format!("Negative duration '{raw}' is invalid in '{table}.{field}'."),
            remediation: None,
        });
        return None;
    }

    match exact_hours_decimal_to_seconds(dec) {
        Ok((secs, exact)) => {
            if !exact {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Warning,
                    category: XerAuditCategory::Activity,
                    code: "XER_DURATION_SUBSECOND_ROUNDED".to_string(),
                    table: Some(table.to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some(field.to_string()),
                    entity_id: Some(entity_id.to_string()),
                    message: format!(
                        "Hour duration '{raw}' in '{table}.{field}' had sub-second fractional precision and was rounded deterministically to {secs}s."
                    ),
                    remediation: None,
                });
            }
            match ScheduleDuration::from_seconds(secs) {
                Ok(dur) => Some(dur),
                Err(_) => {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Activity,
                        code: "XER_NEGATIVE_DURATION".to_string(),
                        table: Some(table.to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some(field.to_string()),
                        entity_id: Some(entity_id.to_string()),
                        message: format!(
                            "Duration '{raw}' seconds {secs} invalid in '{table}.{field}'."
                        ),
                        remediation: None,
                    });
                    None
                }
            }
        }
        Err(()) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Activity,
                code: "XER_DURATION_OVERFLOW".to_string(),
                table: Some(table.to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(field.to_string()),
                entity_id: Some(entity_id.to_string()),
                message: format!("Hour duration '{raw}' exceeds i64 second range."),
                remediation: None,
            });
            None
        }
    }
}

fn parse_p6_signed_hours_to_duration(
    raw_opt: Option<&str>,
    table: &str,
    row: &XerRow,
    field: &str,
    entity_id: &str,
    issues: &mut Vec<XerAuditIssue>,
) -> SignedDuration {
    let Some(raw) = raw_opt else {
        return SignedDuration::from_seconds(0);
    };
    let Ok(dec) = ExactDecimal::parse(raw) else {
        issues.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Dependency,
            code: "XER_INVALID_LAG_DECIMAL".to_string(),
            table: Some(table.to_string()),
            row_index: Some(row.row_index),
            source_line: Some(row.source_line),
            field: Some(field.to_string()),
            entity_id: Some(entity_id.to_string()),
            message: format!("Invalid decimal lag '{raw}' in '{table}.{field}'."),
            remediation: None,
        });
        return SignedDuration::from_seconds(0);
    };

    match exact_hours_decimal_to_seconds(dec) {
        Ok((secs, exact)) => {
            if !exact {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Warning,
                    category: XerAuditCategory::Dependency,
                    code: "XER_LAG_SUBSECOND_ROUNDED".to_string(),
                    table: Some(table.to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some(field.to_string()),
                    entity_id: Some(entity_id.to_string()),
                    message: format!(
                        "Signed lag '{raw}' hours in '{table}.{field}' rounded to {secs}s."
                    ),
                    remediation: None,
                });
            }
            SignedDuration::from_seconds(secs)
        }
        Err(()) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Dependency,
                code: "XER_LAG_OVERFLOW".to_string(),
                table: Some(table.to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(field.to_string()),
                entity_id: Some(entity_id.to_string()),
                message: format!("Signed lag '{raw}' exceeds i64 second range."),
                remediation: None,
            });
            SignedDuration::from_seconds(0)
        }
    }
}

pub(crate) fn exact_hours_decimal_to_seconds(dec: ExactDecimal) -> Result<(i64, bool), ()> {
    let mantissa = dec.mantissa();
    let scale = u32::from(dec.scale());
    let denom = 10_i128.checked_pow(scale).ok_or(())?;
    let scaled_secs = mantissa.checked_mul(3_600).ok_or(())?;
    let rem = scaled_secs % denom;
    let mut quot = scaled_secs / denom;
    let exact = rem == 0;
    if !exact && rem.unsigned_abs() * 2 >= denom.unsigned_abs() {
        quot += if scaled_secs >= 0 { 1 } else { -1 };
    }
    i64::try_from(quot).map(|v| (v, exact)).map_err(|_| ())
}

fn parse_optional_decimal(
    raw_opt: Option<&str>,
    table: &str,
    row: &XerRow,
    field: &str,
    entity_id: &str,
    allow_negative: bool,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<ExactDecimal> {
    let raw = raw_opt?;
    match ExactDecimal::parse(raw) {
        Ok(dec) => {
            if !allow_negative && dec.is_negative() {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Resource,
                    code: "XER_NEGATIVE_QUANTITY".to_string(),
                    table: Some(table.to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some(field.to_string()),
                    entity_id: Some(entity_id.to_string()),
                    message: format!("Negative quantity '{raw}' in '{table}.{field}'."),
                    remediation: None,
                });
            }
            Some(dec)
        }
        Err(_) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Resource,
                code: "XER_INVALID_QUANTITY_DECIMAL".to_string(),
                table: Some(table.to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(field.to_string()),
                entity_id: Some(entity_id.to_string()),
                message: format!("Invalid decimal '{raw}' in '{table}.{field}'."),
                remediation: None,
            });
            None
        }
    }
}

fn parse_optional_cost(
    raw_opt: Option<&str>,
    currency: &CurrencyCode,
    table: &str,
    row: &XerRow,
    field: &str,
    entity_id: &str,
    issues: &mut Vec<XerAuditIssue>,
) -> CostAmount {
    let Some(raw) = raw_opt else {
        return CostAmount::unknown_with_reason(format!(
            "Missing or empty '{table}.{field}' in P6 XER source"
        ));
    };
    match ExactDecimal::parse(raw) {
        Ok(dec) => {
            if dec.is_negative() {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Cost,
                    code: "XER_NEGATIVE_COST".to_string(),
                    table: Some(table.to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some(field.to_string()),
                    entity_id: Some(entity_id.to_string()),
                    message: format!("Negative monetary cost '{raw}' in '{table}.{field}'."),
                    remediation: None,
                });
            }
            CostAmount::known(Money::new(dec, currency.clone()))
        }
        Err(_) => {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Cost,
                code: "XER_INVALID_COST_DECIMAL".to_string(),
                table: Some(table.to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some(field.to_string()),
                entity_id: Some(entity_id.to_string()),
                message: format!("Invalid decimal cost '{raw}' in '{table}.{field}'."),
                remediation: None,
            });
            CostAmount::unknown_with_reason(format!(
                "Unparseable value '{raw}' in '{table}.{field}'"
            ))
        }
    }
}

fn parse_p6_optional_datetime(
    raw_opt: Option<&str>,
    table: &str,
    row: &XerRow,
    field: &str,
    entity_id: &str,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<ScheduleDateTime> {
    let raw = raw_opt?.trim();
    for fmt in [
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(raw, fmt) {
            return Some(ScheduleDateTime::LocalDateTime {
                date_time: LocalCalendarDateTime(ndt),
                time_zone: Some(TimeZoneId::utc()),
            });
        }
    }
    if let Ok(nd) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Some(ScheduleDateTime::DateOnly(cemp_schedule::CalendarDate(nd)));
    }

    issues.push(XerAuditIssue {
        severity: XerAuditSeverity::Error,
        category: XerAuditCategory::Activity,
        code: "XER_UNPARSEABLE_DATE".to_string(),
        table: Some(table.to_string()),
        row_index: Some(row.row_index),
        source_line: Some(row.source_line),
        field: Some(field.to_string()),
        entity_id: Some(entity_id.to_string()),
        message: format!("Unparseable Primavera P6 date/time '{raw}' in '{table}.{field}'."),
        remediation: None,
    });
    None
}

fn make_project_id(raw: &str) -> Result<ProjectId, cemp_schedule::ScheduleIdError> {
    ProjectId::new(format!("P6-PROJ-{raw}"))
}

fn make_wbs_id(raw: &str) -> Option<WbsId> {
    WbsId::new(format!("P6-WBS-{raw}")).ok()
}

fn make_activity_id(raw: &str) -> Option<ActivityId> {
    ActivityId::new(format!("P6-ACT-{raw}")).ok()
}

fn make_cost_account_id(raw: &str) -> Option<CostAccountId> {
    CostAccountId::new(format!("P6-ACCT-{raw}")).ok()
}

fn map_cost_accounts(
    doc: &XerDocument,
    project_id: &ProjectId,
) -> (Vec<CostAccount>, BTreeMap<String, CostAccountId>) {
    let mut accounts = Vec::new();
    let mut p6_to_canonical = BTreeMap::new();
    let Some(acct_tbl) = doc.table("ACCOUNT") else {
        return (accounts, p6_to_canonical);
    };

    let mut seen_pks = BTreeSet::new();
    let mut rows: Vec<&XerRow> = Vec::new();
    let mut raw_short_by_id = BTreeMap::new();
    let mut raw_parent_by_id = BTreeMap::new();
    let mut short_counts: BTreeMap<String, usize> = BTreeMap::new();

    for row in &acct_tbl.rows {
        let Some(raw_aid) = row.get_non_empty("acct_id") else {
            continue;
        };
        if !seen_pks.insert(raw_aid.to_string()) {
            continue;
        }
        let Some(ca_id) = make_cost_account_id(raw_aid) else {
            continue;
        };
        p6_to_canonical.insert(raw_aid.to_string(), ca_id);
        let raw_short = row
            .get_non_empty("acct_short_name")
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("ACCT-{raw_aid}"));
        *short_counts.entry(raw_short.clone()).or_insert(0) += 1;
        raw_short_by_id.insert(raw_aid.to_string(), raw_short);
        if let Some(pid) = row.get_non_empty("parent_acct_id") {
            raw_parent_by_id.insert(raw_aid.to_string(), pid.to_string());
        }
        rows.push(row);
    }

    let mut used_codes = BTreeSet::new();
    for row in rows {
        let Some(raw_aid) = row.get_non_empty("acct_id") else {
            continue;
        };
        let ca_id = p6_to_canonical[raw_aid].clone();
        let raw_short = raw_short_by_id[raw_aid].clone();
        let mut account_code = if short_counts.get(&raw_short).copied().unwrap_or(0) <= 1 {
            raw_short.clone()
        } else {
            let mut segments = Vec::new();
            let mut visited = BTreeSet::new();
            let mut cursor = Some(raw_aid);
            while let Some(c) = cursor {
                if !visited.insert(c) {
                    break;
                }
                if let Some(s) = raw_short_by_id.get(c) {
                    segments.push(s.as_str());
                }
                cursor = raw_parent_by_id.get(c).map(String::as_str);
            }
            segments.reverse();
            if segments.is_empty() {
                raw_short.clone()
            } else {
                segments.join(".")
            }
        };
        if !used_codes.insert(account_code.clone()) {
            account_code = format!("{account_code}#{raw_aid}");
            used_codes.insert(account_code.clone());
        }

        let name = row
            .get_non_empty("acct_name")
            .map(ToString::to_string)
            .unwrap_or_else(|| account_code.clone());
        let description = row.get_non_empty("acct_descr").map(ToString::to_string);
        let parent_cost_account_id = row
            .get_non_empty("parent_acct_id")
            .and_then(|pid| p6_to_canonical.get(pid).cloned());

        let mut p6_ext = BTreeMap::new();
        p6_ext.insert(EXT_P6_ACCT_ID.to_string(), json!(raw_aid));
        p6_ext.insert("p6_acct_short_name".to_string(), json!(raw_short));
        if let Some(seq) = row
            .get_non_empty("acct_seq_num")
            .and_then(|s| s.parse::<u32>().ok())
        {
            p6_ext.insert("acct_seq_num".to_string(), json!(seq));
        }
        let mut adapter_extensions = ExtensionMap::new();
        adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

        accounts.push(CostAccount {
            cost_account_id: ca_id,
            project_id: project_id.clone(),
            account_code,
            name,
            parent_cost_account_id,
            description,
            adapter_extensions,
        });
    }

    (accounts, p6_to_canonical)
}

fn attach_activity_codes(
    doc: &XerDocument,
    selected_p6_proj_id: &str,
    p6_to_canonical_task: &BTreeMap<String, ActivityId>,
    model: &mut ScheduleModel,
) {
    let mut act_by_id: BTreeMap<ActivityId, usize> = BTreeMap::new();
    for (idx, act) in model.activities.iter().enumerate() {
        act_by_id.insert(act.activity_id.clone(), idx);
    }

    let mut assigned_by_act: BTreeMap<ActivityId, Vec<PrimaveraActivityCodeAssignment>> =
        BTreeMap::new();
    let mut referenced_type_pks = BTreeSet::new();

    if let Some(ta_tbl) = doc.table("TASKACTV") {
        for row in &ta_tbl.rows {
            let Some(tid) = row.get_non_empty("task_id") else {
                continue;
            };
            let Some(act_id) = p6_to_canonical_task.get(tid) else {
                continue;
            };
            let Some(cid) = row.get_non_empty("actv_code_id") else {
                continue;
            };
            let type_pk = row.get_non_empty("actv_code_type_id").unwrap_or("");
            if !type_pk.is_empty() {
                referenced_type_pks.insert(type_pk.to_string());
            }
            assigned_by_act.entry(act_id.clone()).or_default().push(
                PrimaveraActivityCodeAssignment {
                    code_type_id: if type_pk.is_empty() {
                        String::new()
                    } else {
                        format!("P6-ACTVT-{type_pk}")
                    },
                    code_value_id: format!("P6-ACTVC-{cid}"),
                    type_name: None,
                    short_name: None,
                    name: None,
                },
            );
        }
    }

    let mut types_by_pk: BTreeMap<String, PrimaveraActivityCodeType> = BTreeMap::new();
    if let Some(at_tbl) = doc.table("ACTVTYPE") {
        for row in &at_tbl.rows {
            let Some(pk) = row.get_non_empty("actv_code_type_id") else {
                continue;
            };
            let row_proj = row.get_non_empty("proj_id");
            let scope = row
                .get_non_empty("actv_code_type_scope")
                .map(PrimaveraActivityCodeScope::from_p6_xer)
                .unwrap_or(if row_proj.is_some() {
                    PrimaveraActivityCodeScope::Project
                } else {
                    PrimaveraActivityCodeScope::Global
                });
            let relevant = row_proj.is_none()
                || row_proj == Some(selected_p6_proj_id)
                || referenced_type_pks.contains(pk);
            if !relevant {
                continue;
            }
            let type_id = format!("P6-ACTVT-{pk}");
            let name = row
                .get_non_empty("actv_code_type")
                .map(ToString::to_string)
                .unwrap_or_else(|| type_id.clone());
            let short_len = row
                .get_non_empty("actv_short_len")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(20);
            let seq_num = row
                .get_non_empty("seq_num")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            types_by_pk.insert(
                pk.to_string(),
                PrimaveraActivityCodeType {
                    code_type_id: type_id,
                    p6_actv_code_type_id: Some(pk.to_string()),
                    name,
                    scope,
                    short_len,
                    seq_num,
                },
            );
        }
    }

    let mut values_by_pk: BTreeMap<String, PrimaveraActivityCodeValue> = BTreeMap::new();
    if let Some(ac_tbl) = doc.table("ACTVCODE") {
        for row in &ac_tbl.rows {
            let Some(pk) = row.get_non_empty("actv_code_id") else {
                continue;
            };
            let Some(type_pk) = row.get_non_empty("actv_code_type_id") else {
                continue;
            };
            if !types_by_pk.contains_key(type_pk) {
                continue;
            }
            let value_id = format!("P6-ACTVC-{pk}");
            let short_name = row
                .get_non_empty("short_name")
                .map(ToString::to_string)
                .unwrap_or_else(|| pk.to_string());
            let name = row
                .get_non_empty("actv_code_name")
                .map(ToString::to_string)
                .unwrap_or_else(|| short_name.clone());
            let seq_num = row
                .get_non_empty("seq_num")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let parent_code_value_id = row
                .get_non_empty("parent_actv_code_id")
                .map(|p| format!("P6-ACTVC-{p}"));
            values_by_pk.insert(
                pk.to_string(),
                PrimaveraActivityCodeValue {
                    code_value_id: value_id,
                    p6_actv_code_id: Some(pk.to_string()),
                    code_type_id: format!("P6-ACTVT-{type_pk}"),
                    parent_code_value_id,
                    short_name,
                    name,
                    seq_num,
                },
            );
        }
    }

    let mut val_lookup: BTreeMap<String, PrimaveraActivityCodeValue> = values_by_pk
        .values()
        .map(|v| (v.code_value_id.clone(), v.clone()))
        .collect();
    let mut type_lookup: BTreeMap<String, PrimaveraActivityCodeType> = types_by_pk
        .values()
        .map(|t| (t.code_type_id.clone(), t.clone()))
        .collect();

    for (act_id, mut list) in assigned_by_act {
        for item in &mut list {
            if let Some(val) = val_lookup.get(&item.code_value_id) {
                if item.code_type_id.is_empty() {
                    item.code_type_id = val.code_type_id.clone();
                }
                item.short_name = Some(val.short_name.clone());
                item.name = Some(val.name.clone());
            }
            if let Some(tp) = type_lookup.get(&item.code_type_id) {
                item.type_name = Some(tp.name.clone());
            }
        }
        list.sort();
        list.dedup();
        if let Some(&idx) = act_by_id.get(&act_id) {
            let _ = write_p6_extension_field(
                &mut model.activities[idx].adapter_extensions,
                EXT_ACTIVITY_CODES,
                &list,
            );
        }
    }

    let mut types_vec: Vec<PrimaveraActivityCodeType> = types_by_pk.into_values().collect();
    types_vec.sort();
    let mut vals_vec: Vec<PrimaveraActivityCodeValue> = values_by_pk.into_values().collect();
    vals_vec.sort();
    val_lookup.clear();
    type_lookup.clear();

    if !types_vec.is_empty() {
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_ACTIVITY_CODE_TYPES,
            &types_vec,
        );
    }
    if !vals_vec.is_empty() {
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_ACTIVITY_CODE_VALUES,
            &vals_vec,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn attach_udfs(
    doc: &XerDocument,
    selected_p6_proj_id: &str,
    p6_to_canonical_wbs: &BTreeMap<String, WbsId>,
    p6_to_canonical_task: &BTreeMap<String, ActivityId>,
    p6_to_canonical_rsrc: &BTreeMap<String, ResourceId>,
    p6_to_canonical_tr: &BTreeMap<String, ResourceAssignmentId>,
    model: &mut ScheduleModel,
    issues: &mut Vec<XerAuditIssue>,
) {
    let mut defs_by_pk: BTreeMap<String, PrimaveraUdfDefinition> = BTreeMap::new();
    if let Some(ut_tbl) = doc.table("UDFTYPE") {
        for row in &ut_tbl.rows {
            let Some(pk) = row.get_non_empty("udf_type_id") else {
                continue;
            };
            let Some(table) = row
                .get_non_empty("table_name")
                .and_then(PrimaveraUdfTargetTable::from_p6_xer)
            else {
                continue;
            };
            let name = row
                .get_non_empty("udf_type_name")
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("UDF-{pk}"));
            let label = row
                .get_non_empty("udf_type_label")
                .map(ToString::to_string)
                .unwrap_or_else(|| name.clone());
            let data_type = row
                .get_non_empty("logical_data_type")
                .map(PrimaveraUdfDataType::from_p6_xer)
                .unwrap_or(PrimaveraUdfDataType::Text);
            let super_flag = row
                .get_non_empty("super_flag")
                .is_some_and(|s| s.eq_ignore_ascii_case("Y"));
            defs_by_pk.insert(
                pk.to_string(),
                PrimaveraUdfDefinition {
                    udf_type_id: format!("P6-UDF-{pk}"),
                    p6_udf_type_id: Some(pk.to_string()),
                    table,
                    name,
                    label,
                    data_type,
                    super_flag,
                },
            );
        }
    }

    if let Some(uv_tbl) = doc.table("UDFVALUE") {
        let mut proj_udfs: Vec<PrimaveraUdfValue> = Vec::new();
        let mut wbs_udfs: BTreeMap<WbsId, Vec<PrimaveraUdfValue>> = BTreeMap::new();
        let mut task_udfs: BTreeMap<ActivityId, Vec<PrimaveraUdfValue>> = BTreeMap::new();
        let mut rsrc_udfs: BTreeMap<ResourceId, Vec<PrimaveraUdfValue>> = BTreeMap::new();
        let mut tr_udfs: BTreeMap<ResourceAssignmentId, Vec<PrimaveraUdfValue>> = BTreeMap::new();

        for row in &uv_tbl.rows {
            let Some(type_pk) = row.get_non_empty("udf_type_id") else {
                continue;
            };
            let Some(def) = defs_by_pk.get(type_pk) else {
                continue;
            };
            let Some(fk_id) = row.get_non_empty("fk_id") else {
                continue;
            };
            if let Some(rp) = row.get_non_empty("proj_id") {
                if rp != selected_p6_proj_id && def.table != PrimaveraUdfTargetTable::Rsrc {
                    continue;
                }
            }

            let number_value = row.get_non_empty("udf_number").and_then(|raw| {
                ExactDecimal::parse(raw)
                    .map_err(|_| {
                        issues.push(XerAuditIssue {
                            severity: XerAuditSeverity::Warning,
                            category: XerAuditCategory::StructuralIntegrity,
                            code: "XER_INVALID_UDF_NUMBER".to_string(),
                            table: Some("UDFVALUE".to_string()),
                            row_index: Some(row.row_index),
                            source_line: Some(row.source_line),
                            field: Some("udf_number".to_string()),
                            entity_id: Some(fk_id.to_string()),
                            message: format!("Malformed numeric UDF '{raw}' on fk_id '{fk_id}'."),
                            remediation: None,
                        });
                    })
                    .ok()
            });

            let val = PrimaveraUdfValue {
                udf_type_id: def.udf_type_id.clone(),
                text_value: row.get_non_empty("udf_text").map(ToString::to_string),
                number_value,
                date_value: row.get_non_empty("udf_date").map(ToString::to_string),
                code_id: row.get_non_empty("udf_code_id").map(ToString::to_string),
            };

            match def.table {
                PrimaveraUdfTargetTable::Project if fk_id == selected_p6_proj_id => {
                    proj_udfs.push(val);
                }
                PrimaveraUdfTargetTable::ProjWbs => {
                    if let Some(wid) = p6_to_canonical_wbs.get(fk_id) {
                        wbs_udfs.entry(wid.clone()).or_default().push(val);
                    }
                }
                PrimaveraUdfTargetTable::Task => {
                    if let Some(aid) = p6_to_canonical_task.get(fk_id) {
                        task_udfs.entry(aid.clone()).or_default().push(val);
                    }
                }
                PrimaveraUdfTargetTable::Rsrc => {
                    if let Some(rid) = p6_to_canonical_rsrc.get(fk_id) {
                        rsrc_udfs.entry(rid.clone()).or_default().push(val);
                    }
                }
                PrimaveraUdfTargetTable::TaskRsrc => {
                    if let Some(trid) = p6_to_canonical_tr.get(fk_id) {
                        tr_udfs.entry(trid.clone()).or_default().push(val);
                    }
                }
                _ => {}
            }
        }

        if !proj_udfs.is_empty() {
            proj_udfs.sort();
            let _ = write_p6_extension_field(
                &mut model.project.adapter_extensions,
                EXT_UDFS,
                &proj_udfs,
            );
        }
        for w in &mut model.wbs {
            if let Some(mut list) = wbs_udfs.remove(&w.wbs_id) {
                list.sort();
                let _ = write_p6_extension_field(&mut w.adapter_extensions, EXT_UDFS, &list);
            }
        }
        for act in &mut model.activities {
            if let Some(mut list) = task_udfs.remove(&act.activity_id) {
                list.sort();
                let _ = write_p6_extension_field(&mut act.adapter_extensions, EXT_UDFS, &list);
            }
        }
        for r in &mut model.resources {
            if let Some(mut list) = rsrc_udfs.remove(&r.resource_id) {
                list.sort();
                let _ = write_p6_extension_field(&mut r.adapter_extensions, EXT_UDFS, &list);
            }
        }
        for asn in &mut model.resource_assignments {
            if let Some(mut list) = tr_udfs.remove(&asn.resource_assignment_id) {
                list.sort();
                let _ = write_p6_extension_field(&mut asn.adapter_extensions, EXT_UDFS, &list);
            }
        }
    }

    if !defs_by_pk.is_empty() {
        let mut defs_vec: Vec<PrimaveraUdfDefinition> = defs_by_pk.into_values().collect();
        defs_vec.sort();
        let _ = write_p6_extension_field(
            &mut model.adapter_extensions,
            EXT_UDF_DEFINITIONS,
            &defs_vec,
        );
    }
}

fn extract_baseline_summary(
    doc: &XerDocument,
    project_row: &XerRow,
    selected_p6_proj_id: &str,
) -> Option<PrimaveraBaselineSummary> {
    let proj_tbl = doc.table("PROJECT")?;
    let linked_row = project_row
        .get_non_empty("sum_base_proj_id")
        .and_then(|base_id| {
            proj_tbl
                .rows
                .iter()
                .find(|r| r.get_non_empty("proj_id") == Some(base_id))
        })
        .or_else(|| {
            proj_tbl
                .rows
                .iter()
                .find(|r| r.get_non_empty("orig_proj_id") == Some(selected_p6_proj_id))
        });

    if let Some(bl_row) = linked_row {
        let bl_pid = bl_row.get_non_empty("proj_id")?.to_string();
        let short_name = bl_row
            .get_non_empty("proj_short_name")
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("BL-{bl_pid}"));
        let name = bl_row
            .get_non_empty("proj_name")
            .or_else(|| bl_row.get_non_empty("proj_short_name"))
            .map(ToString::to_string)
            .unwrap_or_else(|| short_name.clone());

        let mut snapshots = Vec::new();
        if let Some(task_tbl) = doc.table("TASK") {
            for trow in &task_tbl.rows {
                if trow.get_non_empty("proj_id") != Some(bl_pid.as_str()) {
                    continue;
                }
                let raw_tid = trow.get_non_empty("task_id").map(ToString::to_string);
                let code = trow
                    .get_non_empty("task_code")
                    .map(ToString::to_string)
                    .unwrap_or_else(|| raw_tid.clone().unwrap_or_default());
                let tname = trow
                    .get_non_empty("task_name")
                    .map(ToString::to_string)
                    .unwrap_or_else(|| code.clone());
                let planned_duration_hours = trow
                    .get_non_empty("target_drtn_hr_cnt")
                    .and_then(|s| ExactDecimal::parse(s).ok());
                snapshots.push(PrimaveraBaselineActivitySnapshot {
                    activity_code: code,
                    name: tname,
                    p6_task_id: raw_tid,
                    planned_start: trow
                        .get_non_empty("target_start_date")
                        .map(ToString::to_string),
                    planned_finish: trow
                        .get_non_empty("target_end_date")
                        .map(ToString::to_string),
                    planned_duration_hours,
                    actual_start: trow
                        .get_non_empty("act_start_date")
                        .map(ToString::to_string),
                    actual_finish: trow.get_non_empty("act_end_date").map(ToString::to_string),
                });
            }
        }
        snapshots.sort();

        return Some(PrimaveraBaselineSummary {
            baseline_id: format!("P6-BLPROJ-{bl_pid}"),
            p6_baseline_proj_id: Some(bl_pid),
            short_name,
            name,
            baseline_type: bl_row
                .get_non_empty("orig_proj_id")
                .map(|_| "Project Baseline".to_string()),
            is_embedded_in_source: true,
            data_date: bl_row
                .get_non_empty("last_recalc_date")
                .map(ToString::to_string),
            planned_start: bl_row
                .get_non_empty("plan_start_date")
                .map(ToString::to_string),
            planned_finish: bl_row
                .get_non_empty("plan_end_date")
                .map(ToString::to_string),
            activities: snapshots,
        });
    }

    let external_bl_id = project_row.get_non_empty("sum_base_proj_id")?;
    Some(PrimaveraBaselineSummary {
        baseline_id: format!("P6-BLREF-{external_bl_id}"),
        p6_baseline_proj_id: Some(external_bl_id.to_string()),
        short_name: format!("EXT-BL-{external_bl_id}"),
        name: format!("External Primavera P6 Baseline Reference {external_bl_id}"),
        baseline_type: Some("ExternalReferenceOnly".to_string()),
        is_embedded_in_source: false,
        data_date: None,
        planned_start: None,
        planned_finish: None,
        activities: Vec::new(),
    })
}
