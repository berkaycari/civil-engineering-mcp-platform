//! Machine-readable and human-readable XER Schedule Audit engine and report.
//!
//! Validates both raw P6 XER relational structure (missing tables, duplicate IDs,
//! orphan foreign keys, cycle/self-loop hints, cross-project contamination,
//! missing calendars/units/costs) and integrates [`cemp_schedule::ValidationReport`]
//! issues deterministically.

use crate::encoding::DetectedEncoding;
use crate::xer_model::{XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerDocument, XerRow};
use cemp_schedule::{ValidationIssue, ValidationReport, ValidationSeverity};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Canonical schema version for [`XerScheduleAuditReport`].
pub const XER_AUDIT_REPORT_SCHEMA_VERSION: &str = "cemp.primavera.xer_audit.v1";

/// Overall classification of an audited XER import.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerAuditOverallStatus {
    Clean,
    PassedWithWarnings,
    FailedWithErrors,
    Fatal,
}

/// Severity counts for [`XerScheduleAuditReport`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerAuditCounts {
    pub info: usize,
    pub warning: usize,
    pub error: usize,
    pub fatal: usize,
}

/// Quantitative summary of parsed and mapped P6 entities.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerAuditSummary {
    pub table_count: usize,
    pub total_rows: usize,
    pub table_row_counts: BTreeMap<String, usize>,
    pub project_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_id: Option<String>,
    pub wbs_count: usize,
    pub activity_count: usize,
    pub dependency_count: usize,
    pub calendar_count: usize,
    pub resource_count: usize,
    pub resource_assignment_count: usize,
    pub constraint_count: usize,
    #[serde(default)]
    pub cost_account_count: usize,
    #[serde(default)]
    pub activity_code_type_count: usize,
    #[serde(default)]
    pub activity_code_assignment_count: usize,
    #[serde(default)]
    pub udf_type_count: usize,
    #[serde(default)]
    pub udf_value_count: usize,
}

/// Deterministic machine-readable and human-renderable Primavera P6 XER audit report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerScheduleAuditReport {
    pub schema_version: String,
    pub source_sha256: String,
    pub detected_encoding: DetectedEncoding,
    pub overall_status: XerAuditOverallStatus,
    pub is_valid: bool,
    pub counts: XerAuditCounts,
    pub summary: XerAuditSummary,
    pub issues: Vec<XerAuditIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_validation: Option<ValidationReport>,
    /// Deterministic SHA-256 computed over canonicalized report contents
    /// (excluding `canonical_report_sha256` itself).
    pub canonical_report_sha256: String,
}

impl XerScheduleAuditReport {
    /// Finalizes counts, sorting, overall status, and deterministic SHA-256.
    pub fn build(
        source_sha256: String,
        detected_encoding: DetectedEncoding,
        summary: XerAuditSummary,
        mut issues: Vec<XerAuditIssue>,
        domain_validation: Option<ValidationReport>,
    ) -> Self {
        issues.sort();
        issues.dedup();

        let mut counts = XerAuditCounts::default();
        for issue in &issues {
            match issue.severity {
                XerAuditSeverity::Info => counts.info += 1,
                XerAuditSeverity::Warning => counts.warning += 1,
                XerAuditSeverity::Error => counts.error += 1,
                XerAuditSeverity::Fatal => counts.fatal += 1,
            }
        }

        let overall_status = if counts.fatal > 0 {
            XerAuditOverallStatus::Fatal
        } else if counts.error > 0 {
            XerAuditOverallStatus::FailedWithErrors
        } else if counts.warning > 0 {
            XerAuditOverallStatus::PassedWithWarnings
        } else {
            XerAuditOverallStatus::Clean
        };

        let is_valid = counts.error == 0 && counts.fatal == 0;

        let mut report = Self {
            schema_version: XER_AUDIT_REPORT_SCHEMA_VERSION.to_string(),
            source_sha256,
            detected_encoding,
            overall_status,
            is_valid,
            counts,
            summary,
            issues,
            domain_validation,
            canonical_report_sha256: String::new(),
        };

        if let Ok(json) = serde_json::to_string(&report) {
            let mut hasher = Sha256::new();
            hasher.update(json.as_bytes());
            report.canonical_report_sha256 = hex::encode(hasher.finalize());
        }

        report
    }

    /// Serializes this audit report as deterministic canonical JSON.
    pub fn to_canonical_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Renders a structured human-readable report suitable for engineering review.
    pub fn render_human_readable(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== CEMP Primavera P6 XER Schedule Audit Report ===");
        let _ = writeln!(out, "Schema Version : {}", self.schema_version);
        let _ = writeln!(out, "Source SHA-256 : {}", self.source_sha256);
        let _ = writeln!(out, "Encoding       : {:?}", self.detected_encoding);
        let _ = writeln!(
            out,
            "Status         : {:?} (valid={})",
            self.overall_status, self.is_valid
        );
        let _ = writeln!(
            out,
            "Counts         : fatal={}, error={}, warning={}, info={}",
            self.counts.fatal, self.counts.error, self.counts.warning, self.counts.info
        );
        let _ = writeln!(
            out,
            "Entities       : projects={}, wbs={}, activities={}, dependencies={}, calendars={}, resources={}, assignments={}, constraints={}",
            self.summary.project_count,
            self.summary.wbs_count,
            self.summary.activity_count,
            self.summary.dependency_count,
            self.summary.calendar_count,
            self.summary.resource_count,
            self.summary.resource_assignment_count,
            self.summary.constraint_count
        );
        if let Some(pid) = &self.summary.selected_project_id {
            let _ = writeln!(out, "Selected P6 ID : {}", pid);
        }
        let _ = writeln!(out, "Report SHA-256 : {}", self.canonical_report_sha256);

        if !self.issues.is_empty() {
            let _ = writeln!(out, "\n--- Findings ({}) ---", self.issues.len());
            for (idx, issue) in self.issues.iter().enumerate() {
                let loc = match (&issue.table, issue.row_index, issue.source_line) {
                    (Some(tbl), Some(row), Some(line)) => format!("{tbl}[row {row}, line {line}]"),
                    (Some(tbl), Some(row), None) => format!("{tbl}[row {row}]"),
                    (Some(tbl), None, Some(line)) => format!("{tbl}[line {line}]"),
                    (Some(tbl), None, None) => tbl.clone(),
                    (None, _, Some(line)) => format!("line {line}"),
                    _ => "global".to_string(),
                };
                let _ = writeln!(
                    out,
                    "{}. [{:?}] [{}] ({}) {}",
                    idx + 1,
                    issue.severity,
                    issue.code,
                    loc,
                    issue.message
                );
                if let Some(remediation) = &issue.remediation {
                    let _ = writeln!(out, "   Remediation: {remediation}");
                }
            }
        }
        out
    }
}

/// Audits a parsed [`XerDocument`] for raw structural integrity and P6 relational consistency.
///
/// This can be run directly on a [`XerDocument`] before or independently of full mapping.
pub fn audit_xer_document(
    doc: &XerDocument,
    selected_project_id: Option<&str>,
) -> XerScheduleAuditReport {
    let (summary, issues) = collect_raw_xer_audit(doc, selected_project_id);
    XerScheduleAuditReport::build(
        doc.source_sha256.clone(),
        doc.detected_encoding,
        summary,
        issues,
        None,
    )
}

/// Converts [`cemp_schedule::ValidationIssue`] entries into [`XerAuditIssue`] entries.
pub fn convert_domain_validation_issues(report: &ValidationReport) -> Vec<XerAuditIssue> {
    report.issues.iter().map(map_domain_issue).collect()
}

fn map_domain_issue(issue: &ValidationIssue) -> XerAuditIssue {
    let severity = match issue.severity {
        ValidationSeverity::Error => XerAuditSeverity::Error,
        ValidationSeverity::Warning => XerAuditSeverity::Warning,
    };
    XerAuditIssue {
        severity,
        category: XerAuditCategory::DomainValidation,
        code: format!("CEMP_{}", issue.code),
        table: None,
        row_index: None,
        source_line: None,
        field: issue.field.clone(),
        entity_id: issue.entity_id.clone(),
        message: format!("[{:?}] {}", issue.entity_type, issue.message),
        remediation: None,
    }
}

/// Performs raw P6 structural & relational integrity checks directly against [`XerDocument`].
pub(crate) fn collect_raw_xer_audit(
    doc: &XerDocument,
    selected_project_id: Option<&str>,
) -> (XerAuditSummary, Vec<XerAuditIssue>) {
    let mut issues = doc.parse_diagnostics.clone();

    let projects_table = doc.table("PROJECT");
    let wbs_table = doc.table("PROJWBS");
    let acct_table = doc.table("ACCOUNT");
    let tasks_table = doc.table("TASK");
    let preds_table = doc.table("TASKPRED");
    let cals_table = doc.table("CALENDAR");
    let rsrcs_table = doc.table("RSRC");
    let task_rsrcs_table = doc.table("TASKRSRC");
    let actv_type_table = doc.table("ACTVTYPE");
    let actv_code_table = doc.table("ACTVCODE");
    let task_actv_table = doc.table("TASKACTV");
    let udf_type_table = doc.table("UDFTYPE");
    let udf_val_table = doc.table("UDFVALUE");

    if projects_table.is_none() {
        issues.push(XerAuditIssue {
            severity: XerAuditSeverity::Fatal,
            category: XerAuditCategory::StructuralIntegrity,
            code: "XER_MISSING_PROJECT_TABLE".to_string(),
            table: Some("PROJECT".to_string()),
            row_index: None,
            source_line: None,
            field: None,
            entity_id: None,
            message: "Required Primavera P6 'PROJECT' table is missing from XER document."
                .to_string(),
            remediation: Some("Verify that the XER export includes a PROJECT table.".to_string()),
        });
    }

    let mut project_ids = Vec::new();
    let mut project_id_set = BTreeSet::new();
    if let Some(proj_tbl) = projects_table {
        if proj_tbl.rows.is_empty() {
            issues.push(XerAuditIssue {
                severity: XerAuditSeverity::Fatal,
                category: XerAuditCategory::StructuralIntegrity,
                code: "XER_EMPTY_PROJECT_TABLE".to_string(),
                table: Some("PROJECT".to_string()),
                row_index: None,
                source_line: Some(proj_tbl.table_line),
                field: None,
                entity_id: None,
                message: "'PROJECT' table contains zero rows.".to_string(),
                remediation: None,
            });
        }
        for row in &proj_tbl.rows {
            match row.get_non_empty("proj_id") {
                Some(pid) => {
                    if !project_id_set.insert(pid.to_string()) {
                        issues.push(duplicate_pk_issue("PROJECT", row, "proj_id", pid));
                    } else {
                        project_ids.push(pid.to_string());
                    }
                }
                None => issues.push(missing_pk_issue("PROJECT", row, "proj_id")),
            }
        }
    }

    let resolved_proj_id =
        resolve_selected_project_id(&project_ids, selected_project_id, &mut issues);

    // Collect global calendars, project-filtered entities, and check duplicates/orphans.
    let mut account_ids = BTreeSet::new();
    let mut cost_account_count = 0usize;
    if let Some(acct_tbl) = acct_table {
        for row in &acct_tbl.rows {
            cost_account_count += 1;
            match row.get_non_empty("acct_id") {
                Some(aid) => {
                    if !account_ids.insert(aid.to_string()) {
                        issues.push(duplicate_pk_issue("ACCOUNT", row, "acct_id", aid));
                    }
                }
                None => issues.push(missing_pk_issue("ACCOUNT", row, "acct_id")),
            }
        }
    }

    let mut calendar_ids = BTreeSet::new();
    if let Some(cal_tbl) = cals_table {
        for row in &cal_tbl.rows {
            match row.get_non_empty("clndr_id") {
                Some(cid) => {
                    if !calendar_ids.insert(cid.to_string()) {
                        issues.push(duplicate_pk_issue("CALENDAR", row, "clndr_id", cid));
                    }
                }
                None => issues.push(missing_pk_issue("CALENDAR", row, "clndr_id")),
            }
        }
    }

    let mut wbs_ids = BTreeSet::new();
    let mut wbs_count = 0usize;
    let mut wbs_parent_links: Vec<(String, String, bool, usize, usize)> = Vec::new();
    if let Some(wbs_tbl) = wbs_table {
        for row in &wbs_tbl.rows {
            if !row_belongs_to_project(row, resolved_proj_id.as_deref()) {
                continue;
            }
            wbs_count += 1;
            let is_proj_root = row
                .get_non_empty("proj_node_flag")
                .is_some_and(|v| v.eq_ignore_ascii_case("Y"));
            if let Some(wid) = row.get_non_empty("wbs_id") {
                if !wbs_ids.insert(wid.to_string()) {
                    issues.push(duplicate_pk_issue("PROJWBS", row, "wbs_id", wid));
                }
                if let Some(parent_id) = row.get_non_empty("parent_wbs_id") {
                    wbs_parent_links.push((
                        wid.to_string(),
                        parent_id.to_string(),
                        is_proj_root,
                        row.row_index,
                        row.source_line,
                    ));
                }
            } else {
                issues.push(missing_pk_issue("PROJWBS", row, "wbs_id"));
            }
        }
    }
    for (wid, parent_id, is_proj_root, row_idx, line) in wbs_parent_links {
        if !wbs_ids.contains(&parent_id) {
            if is_proj_root {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Info,
                    category: XerAuditCategory::StructuralIntegrity,
                    code: "XER_PROJECT_ROOT_EPS_PARENT".to_string(),
                    table: Some("PROJWBS".to_string()),
                    row_index: Some(row_idx),
                    source_line: Some(line),
                    field: Some("parent_wbs_id".to_string()),
                    entity_id: Some(wid),
                    message: format!(
                        "Project root WBS element (proj_node_flag=Y) references external P6 EPS parent_wbs_id '{parent_id}' outside exported PROJWBS rows; mapped as canonical project root WBS."
                    ),
                    remediation: None,
                });
            } else {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::StructuralIntegrity,
                    code: "XER_ORPHAN_WBS_PARENT".to_string(),
                    table: Some("PROJWBS".to_string()),
                    row_index: Some(row_idx),
                    source_line: Some(line),
                    field: Some("parent_wbs_id".to_string()),
                    entity_id: Some(wid),
                    message: format!(
                        "WBS element references missing or cross-project parent_wbs_id '{parent_id}'."
                    ),
                    remediation: None,
                });
            }
        }
    }

    let mut task_ids_selected = BTreeSet::new();
    let mut all_task_proj_by_id: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut activity_count = 0usize;
    let mut task_codes_selected = BTreeSet::new();
    if let Some(task_tbl) = tasks_table {
        for row in &task_tbl.rows {
            let tid = row.get_non_empty("task_id");
            let tproj = row.get_non_empty("proj_id").map(ToString::to_string);
            if let Some(id) = tid {
                all_task_proj_by_id.insert(id.to_string(), tproj.clone());
            }
            if !row_belongs_to_project(row, resolved_proj_id.as_deref()) {
                continue;
            }
            activity_count += 1;
            let Some(id) = tid else {
                issues.push(missing_pk_issue("TASK", row, "task_id"));
                continue;
            };
            if !task_ids_selected.insert(id.to_string()) {
                issues.push(duplicate_pk_issue("TASK", row, "task_id", id));
            }
            if let Some(code) = row.get_non_empty("task_code") {
                if !task_codes_selected.insert(code.to_string()) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Activity,
                        code: "XER_DUPLICATE_TASK_CODE".to_string(),
                        table: Some("TASK".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("task_code".to_string()),
                        entity_id: Some(id.to_string()),
                        message: format!(
                            "Duplicate P6 user-visible 'task_code' '{code}' within selected project; canonical ActivityId remains distinct via 'task_id' '{id}'."
                        ),
                        remediation: Some("Assign unique activity codes in Primavera P6 or resolve duplicates during review.".to_string()),
                    });
                }
            } else {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Warning,
                    category: XerAuditCategory::Activity,
                    code: "XER_MISSING_TASK_CODE".to_string(),
                    table: Some("TASK".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some("task_code".to_string()),
                    entity_id: Some(id.to_string()),
                    message: format!("TASK '{id}' is missing user-visible 'task_code'."),
                    remediation: None,
                });
            }

            if let Some(wbs_id) = row.get_non_empty("wbs_id") {
                if wbs_table.is_some() && !wbs_ids.contains(wbs_id) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::StructuralIntegrity,
                        code: "XER_ORPHAN_TASK_WBS".to_string(),
                        table: Some("TASK".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("wbs_id".to_string()),
                        entity_id: Some(id.to_string()),
                        message: format!(
                            "TASK '{id}' references missing or cross-project wbs_id '{wbs_id}'."
                        ),
                        remediation: None,
                    });
                }
            }
            if let Some(clndr_id) = row.get_non_empty("clndr_id") {
                if !calendar_ids.contains(clndr_id) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Calendar,
                        code: "XER_ORPHAN_TASK_CALENDAR".to_string(),
                        table: Some("TASK".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("clndr_id".to_string()),
                        entity_id: Some(id.to_string()),
                        message: format!("TASK '{id}' references missing clndr_id '{clndr_id}'."),
                        remediation: None,
                    });
                }
            }
            if let Some(acct_id) = row.get_non_empty("acct_id") {
                if acct_table.is_some() && !account_ids.contains(acct_id) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Warning,
                        category: XerAuditCategory::Cost,
                        code: "XER_ORPHAN_TASK_COST_ACCOUNT".to_string(),
                        table: Some("TASK".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("acct_id".to_string()),
                        entity_id: Some(id.to_string()),
                        message: format!("TASK '{id}' references missing acct_id '{acct_id}'."),
                        remediation: None,
                    });
                }
            }
        }
    }

    let mut dependency_count = 0usize;
    let mut seen_pred_pks = BTreeSet::new();
    let mut seen_dep_edges = BTreeMap::new();
    let mut intra_proj_edges: Vec<(String, String)> = Vec::new();
    if let Some(pred_tbl) = preds_table {
        for row in &pred_tbl.rows {
            let pred_pk = row.get_non_empty("task_pred_id");
            let succ_id = row.get_non_empty("task_id");
            let pred_id = row.get_non_empty("pred_task_id");
            let row_proj = row.get_non_empty("proj_id");

            let succ_in_selected = succ_id.is_some_and(|s| task_ids_selected.contains(s));
            let pred_in_selected = pred_id.is_some_and(|p| task_ids_selected.contains(p));
            let explicit_selected_proj = resolved_proj_id
                .as_deref()
                .is_some_and(|sel| row_proj == Some(sel));

            if !(succ_in_selected || pred_in_selected || explicit_selected_proj) {
                continue;
            }
            dependency_count += 1;

            if let Some(pk) = pred_pk {
                if !seen_pred_pks.insert(pk.to_string()) {
                    issues.push(duplicate_pk_issue("TASKPRED", row, "task_pred_id", pk));
                }
            } else {
                issues.push(missing_pk_issue("TASKPRED", row, "task_pred_id"));
            }

            if let (Some(p), Some(s)) = (pred_id, succ_id) {
                if !all_task_proj_by_id.contains_key(p) || !all_task_proj_by_id.contains_key(s) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Dependency,
                        code: "XER_ORPHAN_DEPENDENCY_TASK".to_string(),
                        table: Some("TASKPRED".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("pred_task_id/task_id".to_string()),
                        entity_id: pred_pk.map(ToString::to_string),
                        message: format!(
                            "TASKPRED references missing task(s): pred_task_id='{p}', task_id='{s}'."
                        ),
                        remediation: None,
                    });
                } else if succ_in_selected != pred_in_selected {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Dependency,
                        code: "XER_CROSS_PROJECT_DEPENDENCY".to_string(),
                        table: Some("TASKPRED".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("pred_task_id/task_id".to_string()),
                        entity_id: pred_pk.map(ToString::to_string),
                        message: format!(
                            "TASKPRED links across project boundaries (pred_task_id='{p}', task_id='{s}'); cross-project external link requires explicit multi-project boundary handling."
                        ),
                        remediation: Some(
                            "Review external project interface before relying on single-project CPM results."
                                .to_string(),
                        ),
                    });
                }
                if p == s {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Dependency,
                        code: "XER_SELF_LOOP_DEPENDENCY".to_string(),
                        table: Some("TASKPRED".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: None,
                        entity_id: pred_pk.map(ToString::to_string),
                        message: format!("TASKPRED self-loop on task '{p}'."),
                        remediation: None,
                    });
                }
                let pred_type = row
                    .get_non_empty("pred_type")
                    .unwrap_or("PR_FS")
                    .to_string();
                let edge_key = (p.to_string(), s.to_string(), pred_type.clone());
                if pred_in_selected && succ_in_selected {
                    intra_proj_edges.push((p.to_string(), s.to_string()));
                }
                if let Some(first_row) = seen_dep_edges.insert(edge_key, row.row_index) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Warning,
                        category: XerAuditCategory::Dependency,
                        code: "XER_DUPLICATE_DEPENDENCY_EDGE".to_string(),
                        table: Some("TASKPRED".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: None,
                        entity_id: pred_pk.map(ToString::to_string),
                        message: format!(
                            "Duplicate dependency ({p} -> {s}, {pred_type}) also appeared at TASKPRED row {first_row}."
                        ),
                        remediation: None,
                    });
                }
            }
        }
    }

    let mut resource_ids = BTreeSet::new();
    let mut resource_count = 0usize;
    if let Some(rsrc_tbl) = rsrcs_table {
        for row in &rsrc_tbl.rows {
            resource_count += 1;
            match row.get_non_empty("rsrc_id") {
                Some(rid) => {
                    if !resource_ids.insert(rid.to_string()) {
                        issues.push(duplicate_pk_issue("RSRC", row, "rsrc_id", rid));
                    }
                }
                None => issues.push(missing_pk_issue("RSRC", row, "rsrc_id")),
            }
        }
    }

    let mut taskrsrc_count = 0usize;
    let mut taskrsrc_pks = BTreeSet::new();
    if let Some(tr_tbl) = task_rsrcs_table {
        for row in &tr_tbl.rows {
            let tid = row.get_non_empty("task_id");
            let in_proj = tid.is_some_and(|t| task_ids_selected.contains(t))
                || row_belongs_to_project(row, resolved_proj_id.as_deref());
            if !in_proj {
                continue;
            }
            taskrsrc_count += 1;
            let pk = row.get_non_empty("taskrsrc_id");
            if let Some(id) = pk {
                if !taskrsrc_pks.insert(id.to_string()) {
                    issues.push(duplicate_pk_issue("TASKRSRC", row, "taskrsrc_id", id));
                }
            } else {
                issues.push(missing_pk_issue("TASKRSRC", row, "taskrsrc_id"));
            }
            if let Some(t) = tid {
                if !task_ids_selected.contains(t) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Resource,
                        code: "XER_ORPHAN_ASSIGNMENT_TASK".to_string(),
                        table: Some("TASKRSRC".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("task_id".to_string()),
                        entity_id: pk.map(ToString::to_string),
                        message: format!("TASKRSRC references missing or external task_id '{t}'."),
                        remediation: None,
                    });
                }
            }
            if let Some(r) = row.get_non_empty("rsrc_id") {
                if !resource_ids.contains(r) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Resource,
                        code: "XER_ORPHAN_ASSIGNMENT_RESOURCE".to_string(),
                        table: Some("TASKRSRC".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("rsrc_id".to_string()),
                        entity_id: pk.map(ToString::to_string),
                        message: format!("TASKRSRC references missing rsrc_id '{r}'."),
                        remediation: None,
                    });
                }
            }
            if let Some(acct_id) = row.get_non_empty("acct_id") {
                if acct_table.is_some() && !account_ids.contains(acct_id) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Warning,
                        category: XerAuditCategory::Cost,
                        code: "XER_ORPHAN_ASSIGNMENT_COST_ACCOUNT".to_string(),
                        table: Some("TASKRSRC".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("acct_id".to_string()),
                        entity_id: pk.map(ToString::to_string),
                        message: format!("TASKRSRC references missing acct_id '{acct_id}'."),
                        remediation: None,
                    });
                }
            }
        }
    }

    let mut actv_type_ids = BTreeSet::new();
    let mut activity_code_type_count = 0usize;
    if let Some(tbl) = actv_type_table {
        for row in &tbl.rows {
            activity_code_type_count += 1;
            match row.get_non_empty("actv_code_type_id") {
                Some(tid) => {
                    if !actv_type_ids.insert(tid.to_string()) {
                        issues.push(duplicate_pk_issue(
                            "ACTVTYPE",
                            row,
                            "actv_code_type_id",
                            tid,
                        ));
                    }
                }
                None => issues.push(missing_pk_issue("ACTVTYPE", row, "actv_code_type_id")),
            }
        }
    }

    let mut actv_code_ids = BTreeSet::new();
    if let Some(tbl) = actv_code_table {
        for row in &tbl.rows {
            if let Some(cid) = row.get_non_empty("actv_code_id") {
                if !actv_code_ids.insert(cid.to_string()) {
                    issues.push(duplicate_pk_issue("ACTVCODE", row, "actv_code_id", cid));
                }
            } else {
                issues.push(missing_pk_issue("ACTVCODE", row, "actv_code_id"));
            }
            if let Some(tid) = row.get_non_empty("actv_code_type_id") {
                if actv_type_table.is_some() && !actv_type_ids.contains(tid) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Activity,
                        code: "XER_ORPHAN_ACTIVITY_CODE_TYPE".to_string(),
                        table: Some("ACTVCODE".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("actv_code_type_id".to_string()),
                        entity_id: row.get_non_empty("actv_code_id").map(ToString::to_string),
                        message: format!("ACTVCODE references missing actv_code_type_id '{tid}'."),
                        remediation: None,
                    });
                }
            }
        }
    }

    let mut activity_code_assignment_count = 0usize;
    if let Some(tbl) = task_actv_table {
        for row in &tbl.rows {
            let tid = row.get_non_empty("task_id");
            let in_proj = tid.is_some_and(|t| task_ids_selected.contains(t))
                || row_belongs_to_project(row, resolved_proj_id.as_deref());
            if !in_proj {
                continue;
            }
            activity_code_assignment_count += 1;
            if let Some(cid) = row.get_non_empty("actv_code_id") {
                if actv_code_table.is_some() && !actv_code_ids.contains(cid) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Activity,
                        code: "XER_ORPHAN_TASK_ACTIVITY_CODE".to_string(),
                        table: Some("TASKACTV".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("actv_code_id".to_string()),
                        entity_id: tid.map(ToString::to_string),
                        message: format!("TASKACTV references missing actv_code_id '{cid}'."),
                        remediation: None,
                    });
                }
            }
        }
    }

    let mut udf_type_ids = BTreeSet::new();
    let mut udf_type_count = 0usize;
    if let Some(tbl) = udf_type_table {
        for row in &tbl.rows {
            udf_type_count += 1;
            match row.get_non_empty("udf_type_id") {
                Some(uid) => {
                    if !udf_type_ids.insert(uid.to_string()) {
                        issues.push(duplicate_pk_issue("UDFTYPE", row, "udf_type_id", uid));
                    }
                }
                None => issues.push(missing_pk_issue("UDFTYPE", row, "udf_type_id")),
            }
        }
    }

    let mut udf_value_count = 0usize;
    if let Some(tbl) = udf_val_table {
        for row in &tbl.rows {
            let in_proj = row
                .get_non_empty("fk_id")
                .is_some_and(|f| task_ids_selected.contains(f) || wbs_ids.contains(f))
                || row_belongs_to_project(row, resolved_proj_id.as_deref());
            if !in_proj {
                continue;
            }
            udf_value_count += 1;
            if let Some(uid) = row.get_non_empty("udf_type_id") {
                if udf_type_table.is_some() && !udf_type_ids.contains(uid) {
                    issues.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::StructuralIntegrity,
                        code: "XER_ORPHAN_UDF_TYPE".to_string(),
                        table: Some("UDFVALUE".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("udf_type_id".to_string()),
                        entity_id: row.get_non_empty("fk_id").map(ToString::to_string),
                        message: format!("UDFVALUE references missing udf_type_id '{uid}'."),
                        remediation: None,
                    });
                }
            }
        }
    }

    if has_directed_cycle(&task_ids_selected, &intra_proj_edges) {
        issues.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Dependency,
            code: "XER_DEPENDENCY_CYCLE".to_string(),
            table: Some("TASKPRED".to_string()),
            row_index: None,
            source_line: None,
            field: None,
            entity_id: resolved_proj_id.clone(),
            message: "Circular dependency cycle detected in TASKPRED logic graph.".to_string(),
            remediation: Some(
                "Break circular predecessor/successor links in Primavera P6 before scheduling."
                    .to_string(),
            ),
        });
    }

    let summary = XerAuditSummary {
        table_count: doc.tables.len(),
        total_rows: doc.total_rows,
        table_row_counts: doc.table_row_counts(),
        project_count: project_ids.len(),
        selected_project_id: resolved_proj_id,
        wbs_count,
        activity_count,
        dependency_count,
        calendar_count: calendar_ids.len(),
        resource_count,
        resource_assignment_count: taskrsrc_count,
        constraint_count: 0,
        cost_account_count,
        activity_code_type_count,
        activity_code_assignment_count,
        udf_type_count,
        udf_value_count,
    };

    (summary, issues)
}

fn resolve_selected_project_id(
    project_ids: &[String],
    selected_project_id: Option<&str>,
    issues: &mut Vec<XerAuditIssue>,
) -> Option<String> {
    match selected_project_id {
        Some(requested) => {
            if project_ids.iter().any(|p| p == requested) {
                Some(requested.to_string())
            } else {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Fatal,
                    category: XerAuditCategory::ProjectSelection,
                    code: "XER_SELECTED_PROJECT_NOT_FOUND".to_string(),
                    table: Some("PROJECT".to_string()),
                    row_index: None,
                    source_line: None,
                    field: Some("proj_id".to_string()),
                    entity_id: Some(requested.to_string()),
                    message: format!(
                        "Requested selected_project_id '{requested}' was not found in PROJECT table (available: {}).",
                        if project_ids.is_empty() {
                            "<none>".to_string()
                        } else {
                            project_ids.join(", ")
                        }
                    ),
                    remediation: Some("Specify a valid 'proj_id' from the PROJECT table.".to_string()),
                });
                None
            }
        }
        None => match project_ids.len() {
            0 => None,
            1 => Some(project_ids[0].clone()),
            count => {
                issues.push(XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::ProjectSelection,
                    code: "XER_MULTI_PROJECT_SELECTION_REQUIRED".to_string(),
                    table: Some("PROJECT".to_string()),
                    row_index: None,
                    source_line: None,
                    field: Some("proj_id".to_string()),
                    entity_id: None,
                    message: format!(
                        "XER file contains {count} PROJECT rows ({}) and 'selected_project_id' was not specified.",
                        project_ids.join(", ")
                    ),
                    remediation: Some(
                        "Provide explicit XerReadOptions::selected_project_id so multi-project data is not silently merged or discarded."
                            .to_string(),
                    ),
                });
                None
            }
        },
    }
}

fn has_directed_cycle(nodes: &BTreeSet<String>, edges: &[(String, String)]) -> bool {
    if nodes.is_empty() || edges.is_empty() {
        return false;
    }
    let mut indegree: BTreeMap<&str, usize> = nodes.iter().map(|n| (n.as_str(), 0)).collect();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (u, v) in edges {
        if let Some(deg) = indegree.get_mut(v.as_str()) {
            *deg += 1;
            adj.entry(u.as_str()).or_default().push(v.as_str());
        }
    }
    let mut queue: std::collections::VecDeque<&str> = indegree
        .iter()
        .filter_map(|(&node, &deg)| if deg == 0 { Some(node) } else { None })
        .collect();
    let mut visited = 0usize;
    while let Some(u) = queue.pop_front() {
        visited += 1;
        if let Some(neighbors) = adj.get(u) {
            for &v in neighbors {
                if let Some(deg) = indegree.get_mut(v) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(v);
                    }
                }
            }
        }
    }
    visited < nodes.len()
}

fn row_belongs_to_project(row: &XerRow, selected_project_id: Option<&str>) -> bool {
    match selected_project_id {
        Some(sel) => row.get_non_empty("proj_id") == Some(sel),
        None => true,
    }
}

fn duplicate_pk_issue(table: &str, row: &XerRow, field: &str, id: &str) -> XerAuditIssue {
    XerAuditIssue {
        severity: XerAuditSeverity::Error,
        category: XerAuditCategory::StructuralIntegrity,
        code: format!("XER_DUPLICATE_{table}_PK"),
        table: Some(table.to_string()),
        row_index: Some(row.row_index),
        source_line: Some(row.source_line),
        field: Some(field.to_string()),
        entity_id: Some(id.to_string()),
        message: format!("Duplicate primary key '{field}={id}' in table '{table}'."),
        remediation: None,
    }
}

fn missing_pk_issue(table: &str, row: &XerRow, field: &str) -> XerAuditIssue {
    XerAuditIssue {
        severity: XerAuditSeverity::Error,
        category: XerAuditCategory::StructuralIntegrity,
        code: format!("XER_MISSING_{table}_PK"),
        table: Some(table.to_string()),
        row_index: Some(row.row_index),
        source_line: Some(row.source_line),
        field: Some(field.to_string()),
        entity_id: None,
        message: format!(
            "Row {} in table '{table}' is missing required '{field}'.",
            row.row_index
        ),
        remediation: None,
    }
}
