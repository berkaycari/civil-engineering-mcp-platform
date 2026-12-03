//! Cheap, bounded Primavera P6 XER inventory inspection (`P6-H2`).
//!
//! Allows callers and MCP clients to inspect available projects, detected vs
//! requested encoding, calendars, baseline links, external relationships, and
//! unsupported tables before choosing a `selected_project_id` or full model map.

use crate::encoding::{DetectedEncoding, XerEncoding};
use crate::xer_model::{XerDocument, XerReadOptions};
use crate::xer_parser::{parse_xer_bytes, XerParseError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Schema version for [`XerInventoryReport`].
pub const XER_INVENTORY_SCHEMA_VERSION: &str = "cemp.primavera.xer_inventory.v1";

/// Summary of one `PROJECT` record inside an XER document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerProjectInventoryItem {
    pub proj_id: String,
    pub proj_short_name: String,
    pub wbs_count: usize,
    pub task_count: usize,
    pub relationship_count: usize,
    pub resource_assignment_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_proj_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_calendar_id: Option<String>,
}

/// Summary of one `CALENDAR` record inside an XER document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerCalendarInventoryItem {
    pub clndr_id: String,
    pub clndr_name: String,
    pub clndr_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proj_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_clndr_id: Option<String>,
    pub is_default: bool,
}

/// Baseline link discovered on a `PROJECT` row (`(proj_id, sum_base_proj_id)`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerBaselineLink {
    pub proj_id: String,
    pub baseline_proj_id: String,
    pub embedded_in_xer: bool,
}

/// Non-core table count preserved in XER provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerUnsupportedTableCount {
    pub table_name: String,
    pub row_count: usize,
}

/// Cheap inventory report emitted without requiring full canonical mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerInventoryReport {
    pub schema_version: String,
    pub version_header: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency_code: Option<String>,
    pub source_sha256: String,
    pub byte_len: usize,
    pub requested_encoding: XerEncoding,
    pub detected_encoding: DetectedEncoding,
    pub encoding_override_applied: bool,
    pub encoding_ambiguous: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoding_warnings: Vec<String>,
    pub projects: Vec<XerProjectInventoryItem>,
    pub selection_required: bool,
    pub calendars: Vec<XerCalendarInventoryItem>,
    pub baseline_links: Vec<XerBaselineLink>,
    pub external_relationship_count: usize,
    pub unsupported_tables: Vec<XerUnsupportedTableCount>,
}

const KNOWN_CORE_TABLES: &[&str] = &[
    "CURRTYPE",
    "UMEASURE",
    "PROJECT",
    "PROJWBS",
    "CALENDAR",
    "TASK",
    "TASKPRED",
    "RSRC",
    "RSRCRATE",
    "TASKRSRC",
    "ACCOUNT",
    "ACTVTYPE",
    "ACTVCODE",
    "TASKACTV",
    "UDFTYPE",
    "UDFVALUE",
    "SCHEDOPTIONS",
    "FINTMPL",
    "OBS",
];

/// Parses an XER payload using `options` and produces a cheap [`XerInventoryReport`]
/// even when multiple projects are present without `selected_project_id`.
pub fn inspect_xer_inventory(
    bytes: &[u8],
    options: &XerReadOptions,
) -> Result<XerInventoryReport, XerParseError> {
    let doc = parse_xer_bytes(bytes, options)?;
    Ok(build_xer_inventory_from_doc(&doc, options.encoding))
}

/// Extracts a [`XerInventoryReport`] from an already-parsed [`XerDocument`].
pub fn build_xer_inventory_from_doc(
    doc: &XerDocument,
    requested_encoding: XerEncoding,
) -> XerInventoryReport {
    let mut wbs_counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(t) = doc.table("PROJWBS") {
        for r in &t.rows {
            if let Some(pid) = r.get_non_empty("proj_id") {
                *wbs_counts.entry(pid.to_string()).or_insert(0) += 1;
            }
        }
    }

    let mut task_counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(t) = doc.table("TASK") {
        for r in &t.rows {
            if let Some(pid) = r.get_non_empty("proj_id") {
                *task_counts.entry(pid.to_string()).or_insert(0) += 1;
            }
        }
    }

    let mut rel_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut external_relationship_count = 0usize;
    if let Some(t) = doc.table("TASKPRED") {
        for r in &t.rows {
            let pid = r.get_non_empty("proj_id");
            let pred_pid = r.get_non_empty("pred_proj_id");
            if let Some(p) = pid {
                *rel_counts.entry(p.to_string()).or_insert(0) += 1;
                if let Some(pp) = pred_pid {
                    if pp != p {
                        external_relationship_count += 1;
                    }
                }
            }
        }
    }

    let mut assign_counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(t) = doc.table("TASKRSRC") {
        for r in &t.rows {
            if let Some(pid) = r.get_non_empty("proj_id") {
                *assign_counts.entry(pid.to_string()).or_insert(0) += 1;
            }
        }
    }

    let mut all_proj_ids: BTreeSet<String> = BTreeSet::new();
    if let Some(t) = doc.table("PROJECT") {
        for r in &t.rows {
            if let Some(pid) = r.get_non_empty("proj_id") {
                all_proj_ids.insert(pid.to_string());
            }
        }
    }

    let mut projects = Vec::new();
    let mut baseline_links = Vec::new();
    if let Some(t) = doc.table("PROJECT") {
        for r in &t.rows {
            let Some(pid) = r.get_non_empty("proj_id") else {
                continue;
            };
            let short = r
                .get_non_empty("proj_short_name")
                .unwrap_or(pid)
                .to_string();
            let bl = r.get_non_empty("sum_base_proj_id").map(ToString::to_string);
            if let Some(ref bl_id) = bl {
                baseline_links.push(XerBaselineLink {
                    proj_id: pid.to_string(),
                    baseline_proj_id: bl_id.clone(),
                    embedded_in_xer: all_proj_ids.contains(bl_id),
                });
            }
            projects.push(XerProjectInventoryItem {
                proj_id: pid.to_string(),
                proj_short_name: short,
                wbs_count: *wbs_counts.get(pid).unwrap_or(&0),
                task_count: *task_counts.get(pid).unwrap_or(&0),
                relationship_count: *rel_counts.get(pid).unwrap_or(&0),
                resource_assignment_count: *assign_counts.get(pid).unwrap_or(&0),
                baseline_proj_id: bl,
                data_date: r.get_non_empty("last_recalc_date").map(ToString::to_string),
                default_calendar_id: r.get_non_empty("clndr_id").map(ToString::to_string),
            });
        }
    }

    let calendars = doc
        .table("CALENDAR")
        .map(|t| {
            t.rows
                .iter()
                .filter_map(|r| {
                    let cid = r.get_non_empty("clndr_id")?.to_string();
                    let name = r.get_non_empty("clndr_name").unwrap_or(&cid).to_string();
                    let ctype = r
                        .get_non_empty("clndr_type")
                        .unwrap_or("CA_Base")
                        .to_string();
                    let is_default = r
                        .get_non_empty("default_flag")
                        .is_some_and(|v| v.eq_ignore_ascii_case("Y"));
                    Some(XerCalendarInventoryItem {
                        clndr_id: cid,
                        clndr_name: name,
                        clndr_type: ctype,
                        proj_id: r.get_non_empty("proj_id").map(ToString::to_string),
                        base_clndr_id: r.get_non_empty("base_clndr_id").map(ToString::to_string),
                        is_default,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let known: BTreeSet<&str> = KNOWN_CORE_TABLES.iter().copied().collect();
    let unsupported_tables = doc
        .tables
        .iter()
        .filter(|(name, _)| !known.contains(name.as_str()))
        .map(|(name, t)| XerUnsupportedTableCount {
            table_name: name.clone(),
            row_count: t.rows.len(),
        })
        .collect();

    let encoding_override_applied = !matches!(
        requested_encoding,
        XerEncoding::Auto | XerEncoding::AutoWithLegacyFallback
    );
    let encoding_ambiguous = matches!(
        doc.detected_encoding,
        DetectedEncoding::Windows1252Heuristic | DetectedEncoding::Windows1254Heuristic
    );

    XerInventoryReport {
        schema_version: XER_INVENTORY_SCHEMA_VERSION.to_string(),
        version_header: doc.header.version.clone(),
        currency_code: doc.header.currency_code.clone(),
        source_sha256: doc.source_sha256.clone(),
        byte_len: doc.byte_len,
        requested_encoding,
        detected_encoding: doc.detected_encoding,
        encoding_override_applied,
        encoding_ambiguous,
        encoding_warnings: doc.encoding_warnings.clone(),
        selection_required: projects.len() > 1,
        projects,
        calendars,
        baseline_links,
        external_relationship_count,
        unsupported_tables,
    }
}
