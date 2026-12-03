//! Preservation-first Primavera P6 XER patching, signed preview approval,
//! advisory-locked transactional publishing, and recovery journaling (`P6-H3`).
//!
//! Patches existing `.xer` files at the exact table/row/field level so untouched
//! rows, columns, table order, character encoding, line endings, unrelated
//! projects, and shared dictionaries survive byte-for-byte unchanged.

use crate::encoding::{
    compute_xer_bytes_sha256, decode_xer_bytes_with_warnings, encode_xer_text, DetectedEncoding,
    XerEncoding, XerSecurityLimits,
};
use crate::host_roundtrip::check_update_existing_isolation;
use crate::xer_audit::audit_xer_document;
use crate::xer_model::{XerParseMode, XerReadOptions};
use crate::xer_parser::parse_xer_bytes;
use cemp_project::manifest::{normalize_rel_path_str, resolve_safe_workspace_path};
use cemp_project::{
    acquire_advisory_lock, write_file_atomically, ArtifactManifest, ArtifactType,
    SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use cemp_schedule::{ExactDecimal, RelationshipType};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

/// Signed approval token domain for P6-H3 XER patch publication.
pub const XER_PATCH_APPROVAL_DOMAIN: &str = "cemp.primavera.xer_patch.apply.v1";

/// Workspace-relative lock file path for XER patch publication critical sections.
pub const XER_PUBLISH_LOCK_REL_PATH: &str = ".cemp/xer_publish.lock";

/// Workspace-relative publication journal path.
pub const XER_PUBLISH_JOURNAL_REL_PATH: &str = ".cemp/xer_publish_journal.json";

/// Schema version for [`PublicationJournal`].
pub const XER_PUBLICATION_JOURNAL_SCHEMA_VERSION: &str = "cemp.primavera.xer_publish_journal.v1";

/// Bounded typed edit operations supported against an existing XER project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum XerPatchOperation {
    PatchActivity {
        task_code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_original_duration_hours: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_remaining_duration_hours: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_planned_start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_planned_finish: Option<String>,
    },
    CreateActivity {
        task_code: String,
        wbs_short_name: String,
        task_name: String,
        original_duration_hours: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calendar_id: Option<String>,
    },
    DeleteActivity {
        task_code: String,
        #[serde(default)]
        explicit_delete_authorized: bool,
    },
    AddRelationship {
        pred_task_code: String,
        succ_task_code: String,
        relationship_type: RelationshipType,
        lag_hours: String,
    },
    PatchRelationship {
        pred_task_code: String,
        succ_task_code: String,
        relationship_type: RelationshipType,
        new_lag_hours: String,
    },
    DeleteRelationship {
        pred_task_code: String,
        succ_task_code: String,
        relationship_type: RelationshipType,
        #[serde(default)]
        explicit_delete_authorized: bool,
    },
}

/// Recovery strategy classification for a publication journal entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PublicationRecoveryKind {
    NewArtifact,
    ApprovedOverwrite,
    HostAppliedLater,
}

/// Lifecycle state recorded in the transactional publication journal.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PublicationJournalState {
    Staged,
    ReadbackVerified,
    ManifestCommitted,
    RolledBack,
    Failed,
}

/// Single persisted publication attempt record for idempotent retry or reconciliation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicationJournalEntry {
    pub operation_id: String,
    pub state: PublicationJournalState,
    pub recovery_kind: PublicationRecoveryKind,
    pub source_xer_rel_path: String,
    pub source_xer_sha256: String,
    pub canonical_patch_sha256: String,
    pub destination_rel_path: String,
    pub expected_output_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Persistent publication journal stored under `.cemp/xer_publish_journal.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicationJournal {
    pub schema_version: String,
    pub entries: Vec<PublicationJournalEntry>,
}

impl Default for PublicationJournal {
    fn default() -> Self {
        Self {
            schema_version: XER_PUBLICATION_JOURNAL_SCHEMA_VERSION.to_string(),
            entries: Vec::new(),
        }
    }
}

/// Single field-level before/after delta produced by [`preview_xer_patch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchFieldChange {
    pub table: String,
    pub entity_key: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_value: Option<String>,
}

/// Request specification for [`preview_xer_patch`] and [`apply_xer_patch_transactional`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchPlan {
    pub selected_p6_proj_id: String,
    #[serde(default)]
    pub source_encoding: XerEncoding,
    pub operations: Vec<XerPatchOperation>,
    pub destination_rel_path: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub require_manifest_registration: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_revision: Option<u64>,
    #[serde(default)]
    pub recovery_kind: Option<PublicationRecoveryKind>,
}

/// Read-only preview output returned by [`preview_xer_patch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchPreviewReport {
    pub selected_p6_proj_id: String,
    pub detected_encoding: DetectedEncoding,
    pub original_xer_sha256: String,
    pub canonical_patch_sha256: String,
    pub projected_output_sha256: String,
    pub field_changes: Vec<XerPatchFieldChange>,
    pub impacted_activity_codes: Vec<String>,
    pub probable_schedule_impact_notes: Vec<String>,
    pub format_metadata_changes: Vec<String>,
    pub approval_token: String,
    pub token_binding_sha256: String,
    pub patched_bytes: Vec<u8>,
}

/// Result returned by [`apply_xer_patch_transactional`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchApplyResult {
    pub destination_rel_path: String,
    pub verified_output_sha256: String,
    pub original_xer_sha256: String,
    pub canonical_patch_sha256: String,
    pub bytes_written: usize,
    pub readback_audit_valid: bool,
    pub isolation_leak_count: usize,
    pub manifest_registered: bool,
    pub journal_state: PublicationJournalState,
    pub idempotent_replay: bool,
}

/// Optional structured diagnostics attached to [`XerPatchError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XerPatchErrorDetails {
    pub affected_field_ids: Vec<String>,
    pub expected_value: Option<String>,
    pub actual_value: Option<String>,
    pub recovery_note: Option<String>,
}

/// Structured error with stable error codes, affected fields, and recovery details.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[error("{code}: {message}")]
pub struct XerPatchError {
    pub code: &'static str,
    pub message: String,
    pub details: Option<Box<XerPatchErrorDetails>>,
}

impl XerPatchError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    fn with_details(
        mut self,
        fields: Vec<String>,
        expected: Option<String>,
        actual: Option<String>,
        recovery: Option<String>,
    ) -> Self {
        self.details = Some(Box::new(XerPatchErrorDetails {
            affected_field_ids: fields,
            expected_value: expected,
            actual_value: actual,
            recovery_note: recovery,
        }));
        self
    }
}

fn rel_type_to_xer(rt: RelationshipType) -> &'static str {
    match rt {
        RelationshipType::Fs => "PR_FS",
        RelationshipType::Ss => "PR_SS",
        RelationshipType::Ff => "PR_FF",
        RelationshipType::Sf => "PR_SF",
    }
}

fn compute_canonical_patch_sha256(plan: &XerPatchPlan) -> Result<String, XerPatchError> {
    let bytes = serde_json::to_vec(&plan.operations).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_SERIALIZE_FAILED",
            format!("Failed to canonicalize patch operations: {e}"),
        )
    })?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

fn compute_token_binding_sha256(
    plan: &XerPatchPlan,
    original_xer_sha256: &str,
    canonical_patch_sha256: &str,
    norm_dest: &str,
) -> Result<String, XerPatchError> {
    let binding = serde_json::json!({
        "selected_p6_proj_id": plan.selected_p6_proj_id,
        "original_xer_sha256": original_xer_sha256,
        "canonical_patch_sha256": canonical_patch_sha256,
        "destination_rel_path": norm_dest,
        "overwrite_authorized": plan.overwrite_authorized,
        "require_manifest_registration": plan.require_manifest_registration,
    });
    let bytes = serde_json::to_vec(&binding).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_SERIALIZE_FAILED",
            format!("Failed to hash token binding: {e}"),
        )
    })?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

struct LineRecord {
    raw: String,
    line_ending: String,
}

#[derive(Debug, Clone)]
struct TableSpan {
    columns: Vec<String>,
    col_idx: BTreeMap<String, usize>,
    row_line_indices: Vec<usize>,
    last_line_idx: usize,
}

fn split_preserving_line_endings(text: &str) -> (Vec<LineRecord>, String) {
    let mut records = Vec::new();
    let mut dominant_ending = "\n".to_string();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            dominant_ending = "\r\n".to_string();
            records.push(LineRecord {
                raw: text[start..i].to_string(),
                line_ending: "\r\n".to_string(),
            });
            i += 2;
            start = i;
        } else if bytes[i] == b'\n' {
            records.push(LineRecord {
                raw: text[start..i].to_string(),
                line_ending: "\n".to_string(),
            });
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        records.push(LineRecord {
            raw: text[start..].to_string(),
            line_ending: String::new(),
        });
    }
    (records, dominant_ending)
}

fn index_tables(lines: &[LineRecord]) -> BTreeMap<String, TableSpan> {
    let mut tables: BTreeMap<String, TableSpan> = BTreeMap::new();
    let mut current: Option<String> = None;

    for (idx, lr) in lines.iter().enumerate() {
        if let Some(rest) = lr.raw.strip_prefix("%T\t") {
            let name = rest.trim().to_string();
            current = Some(name.clone());
            tables.entry(name.clone()).or_insert(TableSpan {
                columns: Vec::new(),
                col_idx: BTreeMap::new(),
                row_line_indices: Vec::new(),
                last_line_idx: idx,
            });
        } else if let Some(rest) = lr.raw.strip_prefix("%F\t") {
            if let Some(ref name) = current {
                if let Some(t) = tables.get_mut(name) {
                    let cols: Vec<String> =
                        rest.split('\t').map(|s| s.trim().to_string()).collect();
                    for (ci, c) in cols.iter().enumerate() {
                        t.col_idx.insert(c.clone(), ci);
                    }
                    t.columns = cols;
                    t.last_line_idx = idx;
                }
            }
        } else if lr.raw.starts_with("%R\t") {
            if let Some(ref name) = current {
                if let Some(t) = tables.get_mut(name) {
                    t.row_line_indices.push(idx);
                    t.last_line_idx = idx;
                }
            }
        }
    }
    tables
}

fn get_col<'a>(fields: &'a [String], span: &TableSpan, col: &str) -> Option<&'a str> {
    span.col_idx
        .get(col)
        .and_then(|&ci| fields.get(ci))
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

struct InMemoryPatchOutput {
    patched_bytes: Vec<u8>,
    detected_encoding: DetectedEncoding,
    field_changes: Vec<XerPatchFieldChange>,
    impacted_activity_codes: Vec<String>,
    impact_notes: Vec<String>,
    format_metadata_changes: Vec<String>,
}

fn patch_xer_bytes_in_memory(
    original_bytes: &[u8],
    plan: &XerPatchPlan,
) -> Result<InMemoryPatchOutput, XerPatchError> {
    let limits = XerSecurityLimits::default();
    let orig_doc = parse_xer_bytes(
        original_bytes,
        &XerReadOptions {
            encoding: plan.source_encoding,
            parse_mode: XerParseMode::Strict,
            limits: limits.clone(),
            selected_project_id: Some(plan.selected_p6_proj_id.clone()),
            compute_cpm_after_import: false,
            imported_at: None,
        },
    )
    .map_err(|e| XerPatchError::new("XER_PATCH_SOURCE_PARSE_FAILED", e.to_string()))?;

    let project_tbl = orig_doc
        .table("PROJECT")
        .ok_or_else(|| XerPatchError::new("XER_PATCH_WRONG_PROJECT", "Missing PROJECT table"))?;
    let project_exists = project_tbl
        .rows
        .iter()
        .any(|r| r.get_non_empty("proj_id") == Some(plan.selected_p6_proj_id.as_str()));
    if !project_exists {
        return Err(XerPatchError::new(
            "XER_PATCH_WRONG_PROJECT",
            format!(
                "Selected P6 project '{}' does not exist in source XER.",
                plan.selected_p6_proj_id
            ),
        )
        .with_details(
            vec!["PROJECT.proj_id".to_string()],
            Some(plan.selected_p6_proj_id.clone()),
            None,
            None,
        ));
    }

    let (decoded_text, detected_encoding, _) =
        decode_xer_bytes_with_warnings(original_bytes, plan.source_encoding, &limits)
            .map_err(|e| XerPatchError::new("XER_PATCH_ENCODING_FAILED", e.to_string()))?;

    let had_bom = detected_encoding == DetectedEncoding::Utf8Bom;
    let body_text = decoded_text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(&decoded_text);
    let (mut lines, dominant_ending) = split_preserving_line_endings(body_text);
    let mut deleted_line_indices: BTreeSet<usize> = BTreeSet::new();
    let mut insertions_after_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();

    let mut tables = index_tables(&lines);
    let task_span = tables
        .get("TASK")
        .cloned()
        .ok_or_else(|| XerPatchError::new("XER_PATCH_MISSING_TASK_TABLE", "Missing TASK table"))?;

    // Check duplicate activity codes in selected project and index row locations.
    let mut code_to_lines: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut code_to_task_id: BTreeMap<String, String> = BTreeMap::new();
    let mut task_id_to_code: BTreeMap<String, String> = BTreeMap::new();
    let mut max_task_id: u64 = 1000;

    for &line_idx in &task_span.row_line_indices {
        let fields: Vec<String> = lines[line_idx]
            .raw
            .strip_prefix("%R\t")
            .unwrap_or("")
            .split('\t')
            .map(ToString::to_string)
            .collect();
        if let Some(tid) = get_col(&fields, &task_span, "task_id") {
            if let Ok(n) = tid.parse::<u64>() {
                max_task_id = max_task_id.max(n);
            }
        }
        if get_col(&fields, &task_span, "proj_id") == Some(plan.selected_p6_proj_id.as_str()) {
            if let (Some(tid), Some(tcode)) = (
                get_col(&fields, &task_span, "task_id"),
                get_col(&fields, &task_span, "task_code"),
            ) {
                code_to_lines
                    .entry(tcode.to_string())
                    .or_default()
                    .push(line_idx);
                code_to_task_id.insert(tcode.to_string(), tid.to_string());
                task_id_to_code.insert(tid.to_string(), tcode.to_string());
            }
        }
    }

    for (code, matched_lines) in &code_to_lines {
        if matched_lines.len() > 1 {
            return Err(XerPatchError::new(
                "XER_PATCH_DUPLICATE_ACTIVITY_ID",
                format!(
                    "Source XER contains duplicate task_code '{code}' ({} rows) in project '{}'.",
                    matched_lines.len(),
                    plan.selected_p6_proj_id
                ),
            )
            .with_details(
                vec![format!("TASK.task_code:{code}")],
                Some("unique task_code".to_string()),
                Some(format!("{} rows", matched_lines.len())),
                None,
            ));
        }
    }

    // Index WBS short names for CreateActivity
    let mut wbs_short_to_id: BTreeMap<String, String> = BTreeMap::new();
    if let Some(wbs_span) = tables.get("PROJWBS") {
        for &line_idx in &wbs_span.row_line_indices {
            let fields: Vec<String> = lines[line_idx]
                .raw
                .strip_prefix("%R\t")
                .unwrap_or("")
                .split('\t')
                .map(ToString::to_string)
                .collect();
            if get_col(&fields, wbs_span, "proj_id") == Some(plan.selected_p6_proj_id.as_str()) {
                if let (Some(wid), Some(short)) = (
                    get_col(&fields, wbs_span, "wbs_id"),
                    get_col(&fields, wbs_span, "wbs_short_name"),
                ) {
                    wbs_short_to_id.insert(short.to_string(), wid.to_string());
                }
            }
        }
    }

    // Index TASKPRED rows for selected project
    let pred_span_opt = tables.get("TASKPRED").cloned();
    let mut max_pred_id: u64 = 2000;
    let mut active_rels: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    if let Some(ref ps) = pred_span_opt {
        for &line_idx in &ps.row_line_indices {
            let fields: Vec<String> = lines[line_idx]
                .raw
                .strip_prefix("%R\t")
                .unwrap_or("")
                .split('\t')
                .map(ToString::to_string)
                .collect();
            if let Some(pid) = get_col(&fields, ps, "task_pred_id") {
                if let Ok(n) = pid.parse::<u64>() {
                    max_pred_id = max_pred_id.max(n);
                }
            }
            if get_col(&fields, ps, "proj_id") == Some(plan.selected_p6_proj_id.as_str()) {
                if let (Some(pred_tid), Some(succ_tid), Some(ptype)) = (
                    get_col(&fields, ps, "pred_task_id"),
                    get_col(&fields, ps, "task_id"),
                    get_col(&fields, ps, "pred_type"),
                ) {
                    active_rels.insert(
                        (
                            pred_tid.to_string(),
                            succ_tid.to_string(),
                            ptype.to_string(),
                        ),
                        line_idx,
                    );
                }
            }
        }
    }

    let default_clndr_id = project_tbl
        .rows
        .iter()
        .find(|r| r.get_non_empty("proj_id") == Some(plan.selected_p6_proj_id.as_str()))
        .and_then(|r| r.get_non_empty("clndr_id"))
        .map(ToString::to_string);

    let mut field_changes = Vec::new();
    let mut impacted_codes: BTreeSet<String> = BTreeSet::new();
    let mut impact_notes: Vec<String> = Vec::new();

    for op in &plan.operations {
        match op {
            XerPatchOperation::PatchActivity {
                task_code,
                new_name,
                new_original_duration_hours,
                new_remaining_duration_hours,
                new_planned_start,
                new_planned_finish,
            } => {
                let Some(line_indices) = code_to_lines.get(task_code) else {
                    return Err(XerPatchError::new(
                        "XER_PATCH_ACTIVITY_NOT_FOUND",
                        format!(
                            "Activity '{task_code}' not found in selected project '{}'.",
                            plan.selected_p6_proj_id
                        ),
                    ));
                };
                if line_indices.len() != 1 {
                    return Err(XerPatchError::new(
                        "XER_PATCH_AMBIGUOUS_MATCH",
                        format!(
                            "Activity '{task_code}' matched {} rows.",
                            line_indices.len()
                        ),
                    ));
                }
                let line_idx = line_indices[0];
                let mut fields: Vec<String> = lines[line_idx]
                    .raw
                    .strip_prefix("%R\t")
                    .unwrap_or("")
                    .split('\t')
                    .map(ToString::to_string)
                    .collect();
                if fields.len() < task_span.columns.len() {
                    fields.resize(task_span.columns.len(), String::new());
                }

                let mut apply_col = |col: &str,
                                     new_val_opt: &Option<String>,
                                     is_dec: bool|
                 -> Result<(), XerPatchError> {
                    let Some(new_val) = new_val_opt else {
                        return Ok(());
                    };
                    if is_dec {
                        let dec = ExactDecimal::parse(new_val).map_err(|_| {
                            XerPatchError::new(
                                "XER_PATCH_INVALID_DURATION",
                                format!("Invalid decimal '{new_val}' for {task_code}.{col}"),
                            )
                        })?;
                        if dec.is_negative() {
                            return Err(XerPatchError::new(
                                "XER_PATCH_NEGATIVE_DURATION",
                                format!(
                                    "Negative duration '{new_val}' rejected on {task_code}.{col}"
                                ),
                            ));
                        }
                    }
                    let Some(&ci) = task_span.col_idx.get(col) else {
                        return Err(XerPatchError::new(
                            "XER_PATCH_COLUMN_MISSING",
                            format!("Column '{col}' missing in TASK table header"),
                        ));
                    };
                    let before = fields.get(ci).cloned().unwrap_or_default();
                    if &before != new_val {
                        fields[ci] = new_val.clone();
                        field_changes.push(XerPatchFieldChange {
                            table: "TASK".to_string(),
                            entity_key: task_code.clone(),
                            field: col.to_string(),
                            before_value: Some(before),
                            after_value: Some(new_val.clone()),
                        });
                    }
                    Ok(())
                };

                apply_col("task_name", new_name, false)?;
                apply_col("target_drtn_hr_cnt", new_original_duration_hours, true)?;
                apply_col("remain_drtn_hr_cnt", new_remaining_duration_hours, true)?;
                apply_col("target_start_date", new_planned_start, false)?;
                apply_col("target_end_date", new_planned_finish, false)?;

                lines[line_idx].raw = format!("%R\t{}", fields.join("\t"));
                impacted_codes.insert(task_code.clone());
                if new_original_duration_hours.is_some() || new_remaining_duration_hours.is_some() {
                    impact_notes.push(format!(
                        "Duration change on '{task_code}' may affect downstream early/late dates and critical path when re-scheduled in P6."
                    ));
                }
            }
            XerPatchOperation::CreateActivity {
                task_code,
                wbs_short_name,
                task_name,
                original_duration_hours,
                calendar_id,
            } => {
                if code_to_lines.contains_key(task_code) {
                    return Err(XerPatchError::new(
                        "XER_PATCH_DUPLICATE_ACTIVITY_ID",
                        format!("Cannot create duplicate activity '{task_code}'."),
                    ));
                }
                let dec = ExactDecimal::parse(original_duration_hours).map_err(|_| {
                    XerPatchError::new(
                        "XER_PATCH_INVALID_DURATION",
                        format!("Invalid duration '{original_duration_hours}' for CreateActivity"),
                    )
                })?;
                if dec.is_negative() {
                    return Err(XerPatchError::new(
                        "XER_PATCH_NEGATIVE_DURATION",
                        "Negative duration rejected for CreateActivity",
                    ));
                }
                let wbs_id = wbs_short_to_id
                    .get(wbs_short_name)
                    .cloned()
                    .ok_or_else(|| {
                        XerPatchError::new(
                            "XER_PATCH_DANGLING_REFERENCE",
                            format!(
                                "WBS '{wbs_short_name}' not found in project '{}'.",
                                plan.selected_p6_proj_id
                            ),
                        )
                    })?;
                max_task_id += 1;
                let new_tid = max_task_id.to_string();
                let mut row_vals = vec![String::new(); task_span.columns.len()];
                let mut set_col = |col: &str, val: &str| {
                    if let Some(&ci) = task_span.col_idx.get(col) {
                        row_vals[ci] = val.to_string();
                    }
                };
                set_col("task_id", &new_tid);
                set_col("proj_id", &plan.selected_p6_proj_id);
                set_col("wbs_id", &wbs_id);
                if let Some(cid) = calendar_id.as_ref().or(default_clndr_id.as_ref()) {
                    set_col("clndr_id", cid);
                }
                set_col("task_code", task_code);
                set_col("task_name", task_name);
                set_col("task_type", "TT_Task");
                set_col("status_code", "TK_NotStart");
                set_col("target_drtn_hr_cnt", original_duration_hours);
                set_col("remain_drtn_hr_cnt", original_duration_hours);

                let line_str = format!("%R\t{}", row_vals.join("\t"));
                insertions_after_line
                    .entry(task_span.last_line_idx)
                    .or_default()
                    .push(line_str);
                code_to_task_id.insert(task_code.clone(), new_tid.clone());
                task_id_to_code.insert(new_tid, task_code.clone());
                impacted_codes.insert(task_code.clone());
                field_changes.push(XerPatchFieldChange {
                    table: "TASK".to_string(),
                    entity_key: task_code.clone(),
                    field: "row_create".to_string(),
                    before_value: None,
                    after_value: Some(format!("{task_code}:{task_name}")),
                });
            }
            XerPatchOperation::DeleteActivity {
                task_code,
                explicit_delete_authorized,
            } => {
                if !explicit_delete_authorized {
                    return Err(XerPatchError::new(
                        "XER_PATCH_IMPLICIT_DELETE_REJECTED",
                        format!("DeleteActivity for '{task_code}' requires explicit_delete_authorized=true."),
                    ));
                }
                let Some(line_indices) = code_to_lines.get(task_code) else {
                    return Err(XerPatchError::new(
                        "XER_PATCH_ACTIVITY_NOT_FOUND",
                        format!("Activity '{task_code}' not found for deletion."),
                    ));
                };
                let tid = &code_to_task_id[task_code];
                let has_dangling = active_rels.iter().any(|((p, s, _), lidx)| {
                    !deleted_line_indices.contains(lidx) && (p == tid || s == tid)
                });
                if has_dangling {
                    return Err(XerPatchError::new(
                        "XER_PATCH_DANGLING_REFERENCE",
                        format!("Cannot delete activity '{task_code}' while TASKPRED relationships still reference it."),
                    ));
                }
                deleted_line_indices.insert(line_indices[0]);
                impacted_codes.insert(task_code.clone());
                field_changes.push(XerPatchFieldChange {
                    table: "TASK".to_string(),
                    entity_key: task_code.clone(),
                    field: "row_delete".to_string(),
                    before_value: Some(task_code.clone()),
                    after_value: None,
                });
            }
            XerPatchOperation::AddRelationship {
                pred_task_code,
                succ_task_code,
                relationship_type,
                lag_hours,
            } => {
                let ps = pred_span_opt.as_ref().ok_or_else(|| {
                    XerPatchError::new("XER_PATCH_MISSING_TASKPRED_TABLE", "Missing TASKPRED table")
                })?;
                let pred_tid = code_to_task_id
                    .get(pred_task_code)
                    .cloned()
                    .ok_or_else(|| {
                        XerPatchError::new(
                            "XER_PATCH_DANGLING_REFERENCE",
                            format!(
                                "Predecessor '{pred_task_code}' not found in selected project."
                            ),
                        )
                    })?;
                let succ_tid = code_to_task_id
                    .get(succ_task_code)
                    .cloned()
                    .ok_or_else(|| {
                        XerPatchError::new(
                            "XER_PATCH_DANGLING_REFERENCE",
                            format!("Successor '{succ_task_code}' not found in selected project."),
                        )
                    })?;
                let _ = ExactDecimal::parse(lag_hours).map_err(|_| {
                    XerPatchError::new(
                        "XER_PATCH_INVALID_DURATION",
                        format!("Invalid lag_hours '{lag_hours}'"),
                    )
                })?;
                let ptype = rel_type_to_xer(*relationship_type).to_string();
                max_pred_id += 1;
                let new_pid = max_pred_id.to_string();
                let mut row_vals = vec![String::new(); ps.columns.len()];
                let mut set_col = |col: &str, val: &str| {
                    if let Some(&ci) = ps.col_idx.get(col) {
                        row_vals[ci] = val.to_string();
                    }
                };
                set_col("task_pred_id", &new_pid);
                set_col("task_id", &succ_tid);
                set_col("pred_task_id", &pred_tid);
                set_col("proj_id", &plan.selected_p6_proj_id);
                set_col("pred_proj_id", &plan.selected_p6_proj_id);
                set_col("pred_type", &ptype);
                set_col("lag_hr_cnt", lag_hours);

                insertions_after_line
                    .entry(ps.last_line_idx)
                    .or_default()
                    .push(format!("%R\t{}", row_vals.join("\t")));
                impacted_codes.insert(pred_task_code.clone());
                impacted_codes.insert(succ_task_code.clone());
                field_changes.push(XerPatchFieldChange {
                    table: "TASKPRED".to_string(),
                    entity_key: format!("{pred_task_code}->{succ_task_code}:{ptype}"),
                    field: "row_create".to_string(),
                    before_value: None,
                    after_value: Some(format!("lag={lag_hours}")),
                });
            }
            XerPatchOperation::PatchRelationship {
                pred_task_code,
                succ_task_code,
                relationship_type,
                new_lag_hours,
            } => {
                let ps = pred_span_opt.as_ref().ok_or_else(|| {
                    XerPatchError::new("XER_PATCH_MISSING_TASKPRED_TABLE", "Missing TASKPRED table")
                })?;
                let pred_tid = code_to_task_id.get(pred_task_code).ok_or_else(|| {
                    XerPatchError::new(
                        "XER_PATCH_DANGLING_REFERENCE",
                        format!("Predecessor '{pred_task_code}' not found"),
                    )
                })?;
                let succ_tid = code_to_task_id.get(succ_task_code).ok_or_else(|| {
                    XerPatchError::new(
                        "XER_PATCH_DANGLING_REFERENCE",
                        format!("Successor '{succ_task_code}' not found"),
                    )
                })?;
                let _ = ExactDecimal::parse(new_lag_hours).map_err(|_| {
                    XerPatchError::new(
                        "XER_PATCH_INVALID_DURATION",
                        format!("Invalid lag '{new_lag_hours}'"),
                    )
                })?;
                let ptype = rel_type_to_xer(*relationship_type).to_string();
                let Some(&line_idx) =
                    active_rels.get(&(pred_tid.clone(), succ_tid.clone(), ptype.clone()))
                else {
                    return Err(XerPatchError::new(
                        "XER_PATCH_RELATIONSHIP_NOT_FOUND",
                        format!(
                            "Relationship {pred_task_code}->{succ_task_code} ({ptype}) not found"
                        ),
                    ));
                };
                let mut fields: Vec<String> = lines[line_idx]
                    .raw
                    .strip_prefix("%R\t")
                    .unwrap_or("")
                    .split('\t')
                    .map(ToString::to_string)
                    .collect();
                if let Some(&ci) = ps.col_idx.get("lag_hr_cnt") {
                    if fields.len() <= ci {
                        fields.resize(ci + 1, String::new());
                    }
                    let before = fields[ci].clone();
                    fields[ci] = new_lag_hours.clone();
                    lines[line_idx].raw = format!("%R\t{}", fields.join("\t"));
                    impacted_codes.insert(pred_task_code.clone());
                    impacted_codes.insert(succ_task_code.clone());
                    field_changes.push(XerPatchFieldChange {
                        table: "TASKPRED".to_string(),
                        entity_key: format!("{pred_task_code}->{succ_task_code}:{ptype}"),
                        field: "lag_hr_cnt".to_string(),
                        before_value: Some(before),
                        after_value: Some(new_lag_hours.clone()),
                    });
                }
            }
            XerPatchOperation::DeleteRelationship {
                pred_task_code,
                succ_task_code,
                relationship_type,
                explicit_delete_authorized,
            } => {
                if !explicit_delete_authorized {
                    return Err(XerPatchError::new(
                        "XER_PATCH_IMPLICIT_DELETE_REJECTED",
                        "DeleteRelationship requires explicit_delete_authorized=true.",
                    ));
                }
                let pred_tid = code_to_task_id.get(pred_task_code).ok_or_else(|| {
                    XerPatchError::new(
                        "XER_PATCH_DANGLING_REFERENCE",
                        format!("Predecessor '{pred_task_code}' not found"),
                    )
                })?;
                let succ_tid = code_to_task_id.get(succ_task_code).ok_or_else(|| {
                    XerPatchError::new(
                        "XER_PATCH_DANGLING_REFERENCE",
                        format!("Successor '{succ_task_code}' not found"),
                    )
                })?;
                let ptype = rel_type_to_xer(*relationship_type).to_string();
                let Some(&line_idx) =
                    active_rels.get(&(pred_tid.clone(), succ_tid.clone(), ptype.clone()))
                else {
                    return Err(XerPatchError::new(
                        "XER_PATCH_RELATIONSHIP_NOT_FOUND",
                        format!(
                            "Relationship {pred_task_code}->{succ_task_code} ({ptype}) not found"
                        ),
                    ));
                };
                deleted_line_indices.insert(line_idx);
                active_rels.remove(&(pred_tid.clone(), succ_tid.clone(), ptype.clone()));
                impacted_codes.insert(pred_task_code.clone());
                impacted_codes.insert(succ_task_code.clone());
                field_changes.push(XerPatchFieldChange {
                    table: "TASKPRED".to_string(),
                    entity_key: format!("{pred_task_code}->{succ_task_code}:{ptype}"),
                    field: "row_delete".to_string(),
                    before_value: Some(ptype),
                    after_value: None,
                });
            }
        }
    }

    // Rebuild exact preserved XER text
    let mut out_text = String::with_capacity(body_text.len() + 256);
    for (idx, lr) in lines.iter().enumerate() {
        if !deleted_line_indices.contains(&idx) {
            out_text.push_str(&lr.raw);
            out_text.push_str(&lr.line_ending);
        }
        if let Some(inserted) = insertions_after_line.get(&idx) {
            for ins in inserted {
                out_text.push_str(ins);
                out_text.push_str(&dominant_ending);
            }
        }
    }

    let encode_target = match detected_encoding {
        DetectedEncoding::Windows1254Explicit | DetectedEncoding::Windows1254Heuristic => {
            XerEncoding::Windows1254
        }
        DetectedEncoding::Windows1252Explicit | DetectedEncoding::Windows1252Heuristic => {
            XerEncoding::Windows1252
        }
        DetectedEncoding::Utf8Bom => XerEncoding::Utf8BomRequired,
        _ => XerEncoding::Utf8,
    };

    let mut out_bytes = if had_bom {
        let mut v = vec![0xEF, 0xBB, 0xBF];
        v.extend_from_slice(out_text.as_bytes());
        v
    } else {
        encode_xer_text(&out_text, encode_target)
            .map_err(|e| XerPatchError::new("XER_PATCH_ENCODE_FAILED", e.to_string()))?
            .0
    };
    let _ = &mut out_bytes;

    // Independent readback & isolation verification against original XerDocument
    let patched_doc = parse_xer_bytes(
        &out_bytes,
        &XerReadOptions {
            encoding: plan.source_encoding,
            parse_mode: XerParseMode::Strict,
            limits,
            selected_project_id: Some(plan.selected_p6_proj_id.clone()),
            compute_cpm_after_import: false,
            imported_at: None,
        },
    )
    .map_err(|e| XerPatchError::new("XER_PATCH_READBACK_PARSE_FAILED", e.to_string()))?;

    let leaks = check_update_existing_isolation(&orig_doc, &patched_doc, &plan.selected_p6_proj_id);
    if !leaks.is_empty() {
        return Err(XerPatchError::new(
            "XER_PATCH_ISOLATION_VIOLATION",
            format!(
                "Preservation patch leaked {} change(s) to unrelated projects or shared dictionaries.",
                leaks.len()
            ),
        ));
    }

    let _ = &mut tables;
    let format_metadata_changes = Vec::new();
    Ok(InMemoryPatchOutput {
        patched_bytes: out_bytes,
        detected_encoding,
        field_changes,
        impacted_activity_codes: impacted_codes.into_iter().collect(),
        impact_notes,
        format_metadata_changes,
    })
}

/// Read-only preview of a preservation-first XER patch, issuing a signed approval token
/// bound to the canonical patch hash, original XER hash, project/revision, and destination.
pub fn preview_xer_patch(
    workspace: &Path,
    source_xer_rel_path: &str,
    plan: &XerPatchPlan,
) -> Result<XerPatchPreviewReport, XerPatchError> {
    let source_canon = resolve_safe_workspace_path(workspace, source_xer_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_SOURCE_PATH", e.to_string()))?;
    let _dest_check = resolve_safe_workspace_path(workspace, &plan.destination_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_DESTINATION", e.to_string()))?;
    let norm_dest = normalize_rel_path_str(&plan.destination_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_DESTINATION", e.to_string()))?;

    let orig_bytes = fs::read(&source_canon).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_SOURCE_READ_FAILED",
            format!("Failed reading '{}': {e}", source_xer_rel_path),
        )
    })?;
    let original_xer_sha256 = compute_xer_bytes_sha256(&orig_bytes);
    let canonical_patch_sha256 = compute_canonical_patch_sha256(plan)?;

    let InMemoryPatchOutput {
        patched_bytes,
        detected_encoding,
        field_changes,
        impacted_activity_codes,
        impact_notes: probable_schedule_impact_notes,
        format_metadata_changes,
    } = patch_xer_bytes_in_memory(&orig_bytes, plan)?;

    let projected_output_sha256 = compute_xer_bytes_sha256(&patched_bytes);
    let token_binding_sha256 = compute_token_binding_sha256(
        plan,
        &original_xer_sha256,
        &canonical_patch_sha256,
        &norm_dest,
    )?;

    let approval_token = SignedApprovalToken::issue(
        XER_PATCH_APPROVAL_DOMAIN,
        &token_binding_sha256,
        plan.expected_cemp_project_id.as_deref(),
        plan.expected_cemp_project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(|e| XerPatchError::new("XER_PATCH_APPROVAL_KEY_UNAVAILABLE", e))?;

    Ok(XerPatchPreviewReport {
        selected_p6_proj_id: plan.selected_p6_proj_id.clone(),
        detected_encoding,
        original_xer_sha256,
        canonical_patch_sha256,
        projected_output_sha256,
        field_changes,
        impacted_activity_codes,
        probable_schedule_impact_notes,
        format_metadata_changes,
        approval_token,
        token_binding_sha256,
        patched_bytes,
    })
}

fn load_journal(journal_path: &Path) -> Result<PublicationJournal, XerPatchError> {
    if !journal_path.is_file() {
        return Ok(PublicationJournal::default());
    }
    let raw = fs::read_to_string(journal_path).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_JOURNAL_READ_FAILED",
            format!("Failed reading publication journal: {e}"),
        )
    })?;
    serde_json::from_str(&raw).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_JOURNAL_CORRUPT",
            format!("Corrupt publication journal: {e}"),
        )
    })
}

fn save_journal(journal_path: &Path, journal: &PublicationJournal) -> Result<(), XerPatchError> {
    let bytes = serde_json::to_vec_pretty(journal).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_JOURNAL_SERIALIZE_FAILED",
            format!("Failed serializing publication journal: {e}"),
        )
    })?;
    write_file_atomically(journal_path, &bytes).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_JOURNAL_WRITE_FAILED",
            format!("Failed persisting publication journal: {e}"),
        )
    })
}

/// Applies an approved preservation-first XER patch inside an exclusive advisory
/// lock critical section with source/revision rechecks, journaled atomic commit,
/// independent readback verification, rollback on failure, and manifest registration.
#[allow(clippy::too_many_arguments)]
pub fn apply_xer_patch_transactional(
    workspace: &Path,
    source_xer_rel_path: &str,
    expected_original_xer_sha256: &str,
    approval_token: &str,
    plan: &XerPatchPlan,
    simulate_fail_after_write: bool,
) -> Result<XerPatchApplyResult, XerPatchError> {
    let lock_path = workspace.join(XER_PUBLISH_LOCK_REL_PATH);
    let _lock = acquire_advisory_lock(&lock_path, Duration::from_secs(10))
        .map_err(|e| XerPatchError::new("XER_PATCH_LOCK_TIMEOUT", e))?;

    let canon_src = resolve_safe_workspace_path(workspace, source_xer_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_SOURCE_PATH", e.to_string()))?;
    let norm_src = normalize_rel_path_str(source_xer_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_SOURCE_PATH", e.to_string()))?;
    let canon_dest = resolve_safe_workspace_path(workspace, &plan.destination_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_DESTINATION", e.to_string()))?;
    let norm_dest = normalize_rel_path_str(&plan.destination_rel_path)
        .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_DESTINATION", e.to_string()))?;

    if norm_src == norm_dest || canon_src == canon_dest {
        return Err(XerPatchError::new(
            "XER_PATCH_SOURCE_OVERWRITE_FORBIDDEN",
            "Refusing to overwrite original source XER; publish to a distinct destination path.",
        ));
    }

    let manifest_path = workspace.join("manifest.json");
    if manifest_path.is_file() {
        let manifest = ArtifactManifest::load_from_file(&manifest_path)
            .map_err(|e| XerPatchError::new("XER_PATCH_INVALID_MANIFEST", e.to_string()))?;
        if let Some(ref exp_pid) = plan.expected_cemp_project_id {
            if exp_pid != &manifest.project_id {
                return Err(XerPatchError::new(
                    "XER_PATCH_STALE_REVISION",
                    format!(
                        "Project ID '{}' does not match manifest '{}'.",
                        exp_pid, manifest.project_id
                    ),
                ));
            }
        }
        if let Some(exp_rev) = plan.expected_cemp_project_revision {
            if exp_rev != manifest.project_revision {
                return Err(XerPatchError::new(
                    "XER_PATCH_STALE_REVISION",
                    format!(
                        "Project revision {} does not match manifest revision {}.",
                        exp_rev, manifest.project_revision
                    ),
                ));
            }
        }
    } else if plan.require_manifest_registration {
        return Err(XerPatchError::new(
            "XER_PATCH_MANIFEST_REQUIRED",
            "manifest.json is missing while require_manifest_registration=true.",
        ));
    }

    let current_src_bytes = fs::read(&canon_src).map_err(|e| {
        XerPatchError::new(
            "XER_PATCH_SOURCE_READ_FAILED",
            format!("Failed reading source XER inside critical section: {e}"),
        )
    })?;
    let actual_src_sha256 = compute_xer_bytes_sha256(&current_src_bytes);
    if actual_src_sha256 != expected_original_xer_sha256 {
        return Err(XerPatchError::new(
            "XER_PATCH_STALE_SOURCE",
            "Source XER changed since preview was generated.",
        )
        .with_details(
            vec!["source_xer_sha256".to_string()],
            Some(expected_original_xer_sha256.to_string()),
            Some(actual_src_sha256),
            Some("Re-run preview_xer_patch against the latest XER file.".to_string()),
        ));
    }

    let canonical_patch_sha256 = compute_canonical_patch_sha256(plan)?;
    let token_binding_sha256 = compute_token_binding_sha256(
        plan,
        &actual_src_sha256,
        &canonical_patch_sha256,
        &norm_dest,
    )?;

    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        approval_token,
        XER_PATCH_APPROVAL_DOMAIN,
        &token_binding_sha256,
        plan.expected_cemp_project_id.as_deref(),
        plan.expected_cemp_project_revision,
    )
    .map_err(|e| XerPatchError::new("XER_PATCH_STALE_PREVIEW", e))?;

    if canon_dest.exists() && !plan.overwrite_authorized {
        return Err(XerPatchError::new(
            "XER_PATCH_UNAPPROVED_OVERWRITE",
            format!(
                "Destination '{}' already exists and overwrite_authorized=false.",
                norm_dest
            ),
        ));
    }

    let backup_bytes = if plan.overwrite_authorized && canon_dest.is_file() {
        Some(fs::read(&canon_dest).map_err(|e| {
            XerPatchError::new(
                "XER_PATCH_BACKUP_READ_FAILED",
                format!("Failed reading existing destination for rollback backup: {e}"),
            )
        })?)
    } else {
        None
    };

    let patched_bytes = patch_xer_bytes_in_memory(&current_src_bytes, plan)?.patched_bytes;
    let expected_output_sha256 = compute_xer_bytes_sha256(&patched_bytes);

    let journal_path = workspace.join(XER_PUBLISH_JOURNAL_REL_PATH);
    let mut journal = load_journal(&journal_path)?;
    let recovery_kind = plan.recovery_kind.unwrap_or(if backup_bytes.is_some() {
        PublicationRecoveryKind::ApprovedOverwrite
    } else {
        PublicationRecoveryKind::NewArtifact
    });
    let op_id = format!(
        "xp-{}-{}",
        &canonical_patch_sha256[..8],
        journal.entries.len() + 1
    );
    journal.entries.push(PublicationJournalEntry {
        operation_id: op_id.clone(),
        state: PublicationJournalState::Staged,
        recovery_kind,
        source_xer_rel_path: norm_src.clone(),
        source_xer_sha256: actual_src_sha256.clone(),
        canonical_patch_sha256: canonical_patch_sha256.clone(),
        destination_rel_path: norm_dest.clone(),
        expected_output_sha256: expected_output_sha256.clone(),
        backup_rel_path: None,
        project_id: plan.expected_cemp_project_id.clone(),
        project_revision: plan.expected_cemp_project_revision,
        detail: None,
    });
    save_journal(&journal_path, &journal)?;

    let rollback = |dest: &Path, prev: Option<&[u8]>| -> String {
        match prev {
            Some(bytes) => match write_file_atomically(dest, bytes) {
                Ok(_) => "restored prior destination bytes".to_string(),
                Err(e) => format!("failed restoring prior destination bytes: {e}"),
            },
            None => match fs::remove_file(dest) {
                Ok(_) => "removed partially staged destination file".to_string(),
                Err(e) => format!("failed removing staged destination file: {e}"),
            },
        }
    };

    if let Err(e) = write_file_atomically(&canon_dest, &patched_bytes) {
        let msg = e.to_string();
        if let Some(last) = journal.entries.last_mut() {
            last.state = PublicationJournalState::Failed;
            last.detail = Some(msg.clone());
        }
        let _ = save_journal(&journal_path, &journal);
        return Err(XerPatchError::new("XER_PATCH_WRITE_FAILED", msg));
    }

    if simulate_fail_after_write {
        let rb_note = rollback(&canon_dest, backup_bytes.as_deref());
        if let Some(last) = journal.entries.last_mut() {
            last.state = PublicationJournalState::RolledBack;
            last.detail = Some(format!("Simulated interruption after write; {rb_note}"));
        }
        let _ = save_journal(&journal_path, &journal);
        return Err(XerPatchError::new(
            "XER_PATCH_INTERRUPTED_ROLLED_BACK",
            format!("Simulated interruption triggered rollback: {rb_note}"),
        )
        .with_details(Vec::new(), None, None, Some(rb_note)));
    }

    // Independent readback verification from disk
    let disk_bytes = fs::read(&canon_dest).map_err(|e| {
        let rb = rollback(&canon_dest, backup_bytes.as_deref());
        XerPatchError::new(
            "XER_PATCH_READBACK_IO_FAILED",
            format!("Readback failed ({e}); {rb}"),
        )
    })?;
    let actual_out_sha = compute_xer_bytes_sha256(&disk_bytes);
    if actual_out_sha != expected_output_sha256 {
        let rb = rollback(&canon_dest, backup_bytes.as_deref());
        return Err(XerPatchError::new(
            "XER_PATCH_READBACK_DIGEST_MISMATCH",
            format!("Post-write SHA-256 mismatch; {rb}"),
        ));
    }

    let readback_doc = parse_xer_bytes(
        &disk_bytes,
        &XerReadOptions {
            encoding: plan.source_encoding,
            parse_mode: XerParseMode::Strict,
            limits: XerSecurityLimits::default(),
            selected_project_id: Some(plan.selected_p6_proj_id.clone()),
            compute_cpm_after_import: false,
            imported_at: None,
        },
    )
    .map_err(|e| {
        let rb = rollback(&canon_dest, backup_bytes.as_deref());
        XerPatchError::new(
            "XER_PATCH_READBACK_PARSE_FAILED",
            format!("Readback XER parse failed ({e}); {rb}"),
        )
    })?;
    let audit = audit_xer_document(&readback_doc, Some(&plan.selected_p6_proj_id));
    if let Some(last) = journal.entries.last_mut() {
        last.state = PublicationJournalState::ReadbackVerified;
    }
    save_journal(&journal_path, &journal)?;

    let mut manifest_registered = false;
    if manifest_path.is_file() || plan.require_manifest_registration {
        match ArtifactManifest::register_artifact_with_lock(
            workspace,
            &norm_dest,
            ArtifactType::ScheduleXer,
        ) {
            Ok(true) => {
                manifest_registered = true;
            }
            Ok(false) => {
                let rb = rollback(&canon_dest, backup_bytes.as_deref());
                return Err(XerPatchError::new(
                    "XER_PATCH_MANIFEST_REQUIRED",
                    format!("manifest.json disappeared during publish; {rb}"),
                ));
            }
            Err(e) => {
                let rb = rollback(&canon_dest, backup_bytes.as_deref());
                if let Some(last) = journal.entries.last_mut() {
                    last.state = PublicationJournalState::RolledBack;
                    last.detail = Some(format!("Manifest registration failed ({e}); {rb}"));
                }
                let _ = save_journal(&journal_path, &journal);
                return Err(XerPatchError::new(
                    "XER_PATCH_MANIFEST_COMMIT_FAILED",
                    format!("Manifest registration failed ({e}); {rb}"),
                ));
            }
        }
    }

    if let Some(last) = journal.entries.last_mut() {
        last.state = PublicationJournalState::ManifestCommitted;
    }
    save_journal(&journal_path, &journal)?;

    let _ = PathBuf::from(&norm_dest);
    Ok(XerPatchApplyResult {
        destination_rel_path: norm_dest,
        verified_output_sha256: actual_out_sha,
        original_xer_sha256: actual_src_sha256,
        canonical_patch_sha256,
        bytes_written: disk_bytes.len(),
        readback_audit_valid: audit.is_valid,
        isolation_leak_count: 0,
        manifest_registered,
        journal_state: PublicationJournalState::ManifestCommitted,
        idempotent_replay: false,
    })
}

/// Reconciles an existing publication journal entry after an interruption by checking
/// whether the expected output artifact already exists cleanly on disk with its exact SHA-256.
pub fn reconcile_publication_journal(
    workspace: &Path,
) -> Result<Vec<PublicationJournalEntry>, XerPatchError> {
    let journal_path = workspace.join(XER_PUBLISH_JOURNAL_REL_PATH);
    let mut journal = load_journal(&journal_path)?;
    for entry in &mut journal.entries {
        if entry.state == PublicationJournalState::Staged {
            if let Ok(canon) = resolve_safe_workspace_path(workspace, &entry.destination_rel_path) {
                if let Ok(bytes) = fs::read(&canon) {
                    if compute_xer_bytes_sha256(&bytes) == entry.expected_output_sha256 {
                        entry.state = PublicationJournalState::ReadbackVerified;
                        entry.detail =
                            Some("Reconciled matching staged output on disk.".to_string());
                    } else {
                        entry.state = PublicationJournalState::Failed;
                        entry.detail =
                            Some("Staged output digest mismatch during reconcile.".to_string());
                    }
                } else {
                    entry.state = PublicationJournalState::RolledBack;
                    entry.detail =
                        Some("No partial file found on disk during reconcile.".to_string());
                }
            }
        }
    }
    save_journal(&journal_path, &journal)?;
    Ok(journal.entries)
}
