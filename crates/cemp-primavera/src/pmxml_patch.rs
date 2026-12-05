//! Preservation-first Oracle Primavera P6 XML (PMXML `<APIBusinessObjects>`)
//! patching, signed preview approval, advisory-locked atomic publishing, and
//! independent readback verification (`PR-13`).
//!
//! Mutates only the targeted child elements inside the selected `<Project>`,
//! leaving sibling `<Project>` subtrees, XML declarations, namespaces, calendars,
//! baselines, UDFs, and untouched entities byte-for-byte unchanged.

use crate::encoding::compute_xer_bytes_sha256;
use crate::pmxml_parser::{read_and_map_pmxml_bytes, PmxmlReadOptions, PmxmlSecurityLimits};
use crate::xer_patch::{
    PublicationJournal, PublicationJournalEntry, PublicationJournalState, PublicationRecoveryKind,
    XER_PUBLISH_JOURNAL_REL_PATH, XER_PUBLISH_LOCK_REL_PATH,
};
use cemp_project::manifest::{normalize_rel_path_str, resolve_safe_workspace_path};
use cemp_project::{
    acquire_advisory_lock, write_file_atomically, ArtifactManifest, ArtifactType,
    SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use cemp_schedule::ExactDecimal;
use quick_xml::events::Event;
use quick_xml::Reader;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Signed approval token domain for PR-13 PMXML patch publication.
pub const PMXML_PATCH_APPROVAL_DOMAIN: &str = "cemp.primavera.pmxml_patch.apply.v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PmxmlPatchOperation {
    PatchActivity {
        object_id_or_code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_planned_duration_hours: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_remaining_duration_hours: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_planned_start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_planned_finish: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_actual_start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_actual_finish: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_wbs_object_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_calendar_object_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        primary_constraint_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        primary_constraint_date: Option<String>,
    },
    PatchWbs {
        object_id_or_code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_parent_object_id: Option<String>,
    },
    PatchResourceAssignment {
        activity_object_id_or_code: String,
        resource_object_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        planned_units: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_units: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining_units: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        planned_cost: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_cost: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining_cost: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlPatchFieldChange {
    pub element: String,
    pub entity_key: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlPatchPlan {
    pub selected_project_id: String,
    pub operations: Vec<PmxmlPatchOperation>,
    pub destination_rel_path: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub require_manifest_registration: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlPatchPreviewReport {
    pub selected_project_id: String,
    pub original_pmxml_sha256: String,
    pub canonical_patch_sha256: String,
    pub projected_output_sha256: String,
    pub field_changes: Vec<PmxmlPatchFieldChange>,
    pub impacted_activity_keys: Vec<String>,
    pub preserved_sibling_projects: usize,
    pub approval_token: String,
    pub plan_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PmxmlPatchApplyResult {
    pub selected_project_id: String,
    pub destination_rel_path: String,
    pub verified_output_sha256: String,
    pub field_changes_count: usize,
    pub readback_valid: bool,
    pub preserved_sibling_projects: usize,
    pub manifest_registered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmxmlPatchError {
    pub code: String,
    pub message: String,
}

impl PmxmlPatchError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PmxmlPatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for PmxmlPatchError {}

#[derive(Debug, Clone)]
struct XmlChildSpan {
    tag: String,
    full_start: usize,
    full_end: usize,
    inner_text: String,
}

#[derive(Debug, Clone)]
struct XmlEntitySpan {
    tag: String,
    close_tag_start: usize,
    children: Vec<XmlChildSpan>,
}

impl XmlEntitySpan {
    fn child_val(&self, tag: &str) -> Option<&str> {
        self.children
            .iter()
            .find(|c| c.tag == tag)
            .map(|c| c.inner_text.as_str())
    }
}

#[derive(Debug, Clone)]
struct IndexedProjectBlock {
    start: usize,
    end: usize,
    id: Option<String>,
    object_id: Option<String>,
    entities: Vec<XmlEntitySpan>,
}

fn local_xml_name(qname: &str) -> String {
    qname.rsplit(':').next().unwrap_or(qname).to_string()
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn index_pmxml_projects(xml: &str) -> Result<Vec<IndexedProjectBlock>, PmxmlPatchError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut projects = Vec::new();

    #[derive(Debug)]
    struct OpenChild {
        tag: String,
        full_start: usize,
        text: String,
    }
    #[derive(Debug)]
    struct OpenEntity {
        tag: String,
        children: Vec<XmlChildSpan>,
        open_child: Option<OpenChild>,
    }
    #[derive(Debug)]
    struct OpenProject {
        start: usize,
        id: Option<String>,
        object_id: Option<String>,
        entities: Vec<XmlEntitySpan>,
        open_entity: Option<OpenEntity>,
    }

    let mut depth: usize = 0;
    let mut active_project: Option<OpenProject> = None;

    loop {
        let prev_pos = reader.buffer_position() as usize;
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_)) => {
                return Err(PmxmlPatchError::new(
                    "PMXML_PATCH_DTD_FORBIDDEN",
                    "DTD/ENTITY declarations are forbidden in PMXML files.",
                ));
            }
            Ok(Event::Start(ref e)) => {
                let end_pos = reader.buffer_position() as usize;
                let tag_start = xml[prev_pos..end_pos]
                    .rfind('<')
                    .map(|off| prev_pos + off)
                    .unwrap_or(prev_pos);
                let local = local_xml_name(e.name().as_ref());
                depth += 1;
                if depth == 1 && local != "APIBusinessObjects" {
                    return Err(PmxmlPatchError::new(
                        "PMXML_PATCH_INVALID_ROOT",
                        format!("Expected <APIBusinessObjects>, found <{local}>."),
                    ));
                }
                if depth == 2 && local == "Project" {
                    active_project = Some(OpenProject {
                        start: tag_start,
                        id: None,
                        object_id: None,
                        entities: Vec::new(),
                        open_entity: None,
                    });
                } else if let Some(ref mut proj) = active_project {
                    if depth == 3 {
                        if matches!(local.as_str(), "WBS" | "Activity" | "ResourceAssignment") {
                            proj.open_entity = Some(OpenEntity {
                                tag: local,
                                children: Vec::new(),
                                open_child: None,
                            });
                        } else if matches!(local.as_str(), "Id" | "ObjectId") {
                            proj.open_entity = Some(OpenEntity {
                                tag: local,
                                children: Vec::new(),
                                open_child: Some(OpenChild {
                                    tag: "__self__".to_string(),
                                    full_start: tag_start,
                                    text: String::new(),
                                }),
                            });
                        }
                    } else if depth == 4 {
                        if let Some(ref mut ent) = proj.open_entity {
                            ent.open_child = Some(OpenChild {
                                tag: local,
                                full_start: tag_start,
                                text: String::new(),
                            });
                        }
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                let end_pos = reader.buffer_position() as usize;
                let tag_start = xml[prev_pos..end_pos]
                    .rfind('<')
                    .map(|off| prev_pos + off)
                    .unwrap_or(prev_pos);
                let local = local_xml_name(e.name().as_ref());
                if depth == 3 {
                    if let Some(ref mut proj) = active_project {
                        if let Some(ref mut ent) = proj.open_entity {
                            ent.children.push(XmlChildSpan {
                                tag: local,
                                full_start: tag_start,
                                full_end: end_pos,
                                inner_text: String::new(),
                            });
                        }
                    }
                }
            }
            Ok(Event::Text(ref t)) => {
                if let Some(ref mut proj) = active_project {
                    if let Some(ref mut ent) = proj.open_entity {
                        if let Some(ref mut child) = ent.open_child {
                            let decoded =
                                quick_xml::escape::unescape(t.as_ref()).map_err(|err| {
                                    PmxmlPatchError::new("PMXML_PATCH_XML_ERROR", err.to_string())
                                })?;
                            child.text.push_str(&decoded);
                        }
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let end_pos = reader.buffer_position() as usize;
                let close_start = xml[prev_pos..end_pos]
                    .rfind("</")
                    .map(|off| prev_pos + off)
                    .unwrap_or(prev_pos);
                let local = local_xml_name(e.name().as_ref());
                if let Some(ref mut proj) = active_project {
                    if depth == 2 && local == "Project" {
                        let done = active_project.take().unwrap();
                        projects.push(IndexedProjectBlock {
                            start: done.start,
                            end: end_pos,
                            id: done.id,
                            object_id: done.object_id,
                            entities: done.entities,
                        });
                    } else if depth == 3 {
                        if let Some(ent) = proj.open_entity.take() {
                            if let Some(ref self_c) = ent.open_child {
                                if self_c.tag == "__self__" {
                                    let val = self_c.text.trim().to_string();
                                    if ent.tag == "Id" {
                                        proj.id = Some(val);
                                    } else if ent.tag == "ObjectId" {
                                        proj.object_id = Some(val);
                                    }
                                }
                            } else {
                                proj.entities.push(XmlEntitySpan {
                                    tag: ent.tag,
                                    close_tag_start: close_start,
                                    children: ent.children,
                                });
                            }
                        }
                    } else if depth == 4 {
                        if let Some(ref mut ent) = proj.open_entity {
                            if let Some(child) = ent.open_child.take() {
                                ent.children.push(XmlChildSpan {
                                    tag: child.tag,
                                    full_start: child.full_start,
                                    full_end: end_pos,
                                    inner_text: child.text.trim().to_string(),
                                });
                            }
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(PmxmlPatchError::new(
                    "PMXML_PATCH_MALFORMED_XML",
                    err.to_string(),
                ));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(projects)
}

fn canonical_pmxml_plan_hash(
    plan: &PmxmlPatchPlan,
    original_sha256: &str,
) -> Result<String, PmxmlPatchError> {
    let val = serde_json::json!({
        "domain": PMXML_PATCH_APPROVAL_DOMAIN,
        "selected_project_id": plan.selected_project_id,
        "original_pmxml_sha256": original_sha256,
        "operations": plan.operations,
        "destination_rel_path": plan.destination_rel_path,
        "overwrite_authorized": plan.overwrite_authorized,
        "require_manifest_registration": plan.require_manifest_registration,
        "expected_cemp_project_id": plan.expected_cemp_project_id,
        "expected_cemp_project_revision": plan.expected_cemp_project_revision,
    });
    let bytes = serde_json::to_vec(&val)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_HASH_FAILED", e.to_string()))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

#[derive(Debug)]
struct ByteEdit {
    start: usize,
    end: usize,
    replacement: String,
}

fn validate_non_negative_decimal(val: &str, label: &str) -> Result<(), PmxmlPatchError> {
    let dec = ExactDecimal::parse(val.trim()).map_err(|_| {
        PmxmlPatchError::new(
            "PMXML_PATCH_INVALID_DECIMAL",
            format!("Invalid decimal '{val}' for {label}."),
        )
    })?;
    if dec.is_negative() {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_NEGATIVE_VALUE",
            format!("Negative value '{val}' rejected for {label}."),
        ));
    }
    Ok(())
}

struct InMemoryPmxmlPatch {
    patched_bytes: Vec<u8>,
    field_changes: Vec<PmxmlPatchFieldChange>,
    impacted: Vec<String>,
    sibling_count: usize,
}

fn apply_pmxml_patch_in_memory(
    original_bytes: &[u8],
    plan: &PmxmlPatchPlan,
) -> Result<InMemoryPmxmlPatch, PmxmlPatchError> {
    if plan.operations.is_empty() {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_EMPTY_PLAN",
            "PMXML patch plan requires at least one operation.",
        ));
    }

    let xml_text = std::str::from_utf8(original_bytes)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_UTF8", e.to_string()))?;

    // Validate source PMXML parses & maps cleanly prior to surgery.
    read_and_map_pmxml_bytes(
        original_bytes,
        &PmxmlReadOptions {
            selected_project_id: Some(plan.selected_project_id.clone()),
            compute_cpm_after_import: false,
            ..Default::default()
        },
    )
    .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_SOURCE", e.to_string()))?;

    let projects = index_pmxml_projects(xml_text)?;
    let selected = projects
        .iter()
        .find(|p| {
            p.id.as_deref() == Some(plan.selected_project_id.as_str())
                || p.object_id.as_deref() == Some(plan.selected_project_id.as_str())
        })
        .ok_or_else(|| {
            PmxmlPatchError::new(
                "PMXML_PATCH_PROJECT_NOT_FOUND",
                format!(
                    "Selected PMXML project '{}' not found.",
                    plan.selected_project_id
                ),
            )
        })?;
    let sibling_subtrees: Vec<&str> = projects
        .iter()
        .filter(|p| p.start != selected.start)
        .map(|p| &xml_text[p.start..p.end])
        .collect();
    let sibling_count = sibling_subtrees.len();

    // Index entities in selected project; support multiple ops editing same entity by merging field updates per entity.
    let mut updates_by_entity: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
    let mut field_changes = Vec::new();
    let mut impacted = Vec::new();

    for op in &plan.operations {
        match op {
            PmxmlPatchOperation::PatchActivity {
                object_id_or_code,
                new_name,
                new_planned_duration_hours,
                new_remaining_duration_hours,
                new_planned_start,
                new_planned_finish,
                new_actual_start,
                new_actual_finish,
                new_wbs_object_id,
                new_calendar_object_id,
                primary_constraint_type,
                primary_constraint_date,
            } => {
                let Some((e_idx, ent)) = selected.entities.iter().enumerate().find(|(_, e)| {
                    e.tag == "Activity"
                        && (e.child_val("ObjectId") == Some(object_id_or_code.as_str())
                            || e.child_val("Id") == Some(object_id_or_code.as_str()))
                }) else {
                    return Err(PmxmlPatchError::new(
                        "PMXML_PATCH_ACTIVITY_NOT_FOUND",
                        format!("Activity '{object_id_or_code}' not found in selected project."),
                    ));
                };
                if let Some(ref d) = new_planned_duration_hours {
                    validate_non_negative_decimal(d, "PlannedDuration")?;
                }
                if let Some(ref d) = new_remaining_duration_hours {
                    validate_non_negative_decimal(d, "RemainingDuration")?;
                }
                let ent_map = updates_by_entity.entry(e_idx).or_default();
                let pairs = [
                    ("Name", new_name),
                    ("PlannedDuration", new_planned_duration_hours),
                    ("RemainingDuration", new_remaining_duration_hours),
                    ("PlannedStartDate", new_planned_start),
                    ("PlannedFinishDate", new_planned_finish),
                    ("ActualStartDate", new_actual_start),
                    ("ActualFinishDate", new_actual_finish),
                    ("WBSObjectId", new_wbs_object_id),
                    ("CalendarObjectId", new_calendar_object_id),
                    ("PrimaryConstraintType", primary_constraint_type),
                    ("PrimaryConstraintDate", primary_constraint_date),
                ];
                for (tag, val_opt) in pairs {
                    if let Some(val) = val_opt {
                        let before = ent.child_val(tag).map(ToString::to_string);
                        if before.as_deref() != Some(val.as_str()) {
                            ent_map.insert(tag.to_string(), val.clone());
                            field_changes.push(PmxmlPatchFieldChange {
                                element: "Activity".to_string(),
                                entity_key: object_id_or_code.clone(),
                                field: tag.to_string(),
                                before_value: before,
                                after_value: Some(val.clone()),
                            });
                        }
                    }
                }
                if !impacted.contains(object_id_or_code) {
                    impacted.push(object_id_or_code.clone());
                }
            }
            PmxmlPatchOperation::PatchWbs {
                object_id_or_code,
                new_name,
                new_parent_object_id,
            } => {
                let Some((e_idx, ent)) = selected.entities.iter().enumerate().find(|(_, e)| {
                    e.tag == "WBS"
                        && (e.child_val("ObjectId") == Some(object_id_or_code.as_str())
                            || e.child_val("Code") == Some(object_id_or_code.as_str()))
                }) else {
                    return Err(PmxmlPatchError::new(
                        "PMXML_PATCH_WBS_NOT_FOUND",
                        format!("WBS '{object_id_or_code}' not found in selected project."),
                    ));
                };
                let ent_map = updates_by_entity.entry(e_idx).or_default();
                for (tag, val_opt) in [("Name", new_name), ("ParentObjectId", new_parent_object_id)]
                {
                    if let Some(val) = val_opt {
                        let before = ent.child_val(tag).map(ToString::to_string);
                        if before.as_deref() != Some(val.as_str()) {
                            ent_map.insert(tag.to_string(), val.clone());
                            field_changes.push(PmxmlPatchFieldChange {
                                element: "WBS".to_string(),
                                entity_key: object_id_or_code.clone(),
                                field: tag.to_string(),
                                before_value: before,
                                after_value: Some(val.clone()),
                            });
                        }
                    }
                }
            }
            PmxmlPatchOperation::PatchResourceAssignment {
                activity_object_id_or_code,
                resource_object_id,
                planned_units,
                actual_units,
                remaining_units,
                planned_cost,
                actual_cost,
                remaining_cost,
            } => {
                // Resolve activity ObjectId if an Activity Id was provided.
                let resolved_act_oid = selected
                    .entities
                    .iter()
                    .find(|e| {
                        e.tag == "Activity"
                            && (e.child_val("ObjectId")
                                == Some(activity_object_id_or_code.as_str())
                                || e.child_val("Id") == Some(activity_object_id_or_code.as_str()))
                    })
                    .and_then(|e| e.child_val("ObjectId"))
                    .unwrap_or(activity_object_id_or_code.as_str());

                let Some((e_idx, ent)) = selected.entities.iter().enumerate().find(|(_, e)| {
                    e.tag == "ResourceAssignment"
                        && e.child_val("ActivityObjectId") == Some(resolved_act_oid)
                        && e.child_val("ResourceObjectId") == Some(resource_object_id.as_str())
                }) else {
                    return Err(PmxmlPatchError::new(
                        "PMXML_PATCH_RESOURCE_ASSIGNMENT_NOT_FOUND",
                        format!(
                            "ResourceAssignment ({activity_object_id_or_code}, {resource_object_id}) not found."
                        ),
                    ));
                };
                for (tag, val_opt) in [
                    ("PlannedUnits", planned_units),
                    ("ActualUnits", actual_units),
                    ("RemainingUnits", remaining_units),
                    ("PlannedCost", planned_cost),
                    ("ActualRegularCost", actual_cost),
                    ("RemainingCost", remaining_cost),
                ] {
                    if let Some(val) = val_opt {
                        validate_non_negative_decimal(val, tag)?;
                    }
                }
                let entity_key = format!("{activity_object_id_or_code}:{resource_object_id}");
                let ent_map = updates_by_entity.entry(e_idx).or_default();
                for (tag, val_opt) in [
                    ("PlannedUnits", planned_units),
                    ("ActualUnits", actual_units),
                    ("RemainingUnits", remaining_units),
                    ("PlannedCost", planned_cost),
                    ("ActualRegularCost", actual_cost),
                    ("RemainingCost", remaining_cost),
                ] {
                    if let Some(val) = val_opt {
                        let before = ent.child_val(tag).map(ToString::to_string);
                        if before.as_deref() != Some(val.as_str()) {
                            ent_map.insert(tag.to_string(), val.clone());
                            field_changes.push(PmxmlPatchFieldChange {
                                element: "ResourceAssignment".to_string(),
                                entity_key: entity_key.clone(),
                                field: tag.to_string(),
                                before_value: before,
                                after_value: Some(val.clone()),
                            });
                        }
                    }
                }
            }
        }
    }

    let mut edits: Vec<ByteEdit> = Vec::new();
    for (e_idx, fields) in updates_by_entity {
        let ent = &selected.entities[e_idx];
        let mut missing_tags = String::new();
        for (tag, val) in fields {
            let escaped = escape_xml_text(&val);
            if let Some(child) = ent.children.iter().find(|c| c.tag == tag) {
                edits.push(ByteEdit {
                    start: child.full_start,
                    end: child.full_end,
                    replacement: format!("<{tag}>{escaped}</{tag}>"),
                });
            } else {
                missing_tags.push_str(&format!("\n      <{tag}>{escaped}</{tag}>"));
            }
        }
        if !missing_tags.is_empty() {
            edits.push(ByteEdit {
                start: ent.close_tag_start,
                end: ent.close_tag_start,
                replacement: format!("{missing_tags}\n    "),
            });
        }
    }

    edits.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)));
    let mut out = String::with_capacity(xml_text.len() + 256);
    let mut cursor = 0usize;
    for edit in edits {
        if edit.start < cursor || edit.end > xml_text.len() || edit.start > edit.end {
            return Err(PmxmlPatchError::new(
                "PMXML_PATCH_OVERLAPPING_EDIT",
                "Internal non-monotonic edit span computed during PMXML patch.",
            ));
        }
        out.push_str(&xml_text[cursor..edit.start]);
        out.push_str(&edit.replacement);
        cursor = edit.end;
    }
    out.push_str(&xml_text[cursor..]);
    let out_bytes = out.into_bytes();

    // Independent readback + sibling isolation check
    read_and_map_pmxml_bytes(
        &out_bytes,
        &PmxmlReadOptions {
            selected_project_id: Some(plan.selected_project_id.clone()),
            compute_cpm_after_import: false,
            limits: PmxmlSecurityLimits::default(),
            ..Default::default()
        },
    )
    .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_READBACK_FAILED", e.to_string()))?;

    let out_str = std::str::from_utf8(&out_bytes).unwrap_or("");
    for sib in sibling_subtrees {
        if !out_str.contains(sib) {
            return Err(PmxmlPatchError::new(
                "PMXML_PATCH_ISOLATION_VIOLATION",
                "Preservation PMXML patch altered an unrelated sibling <Project> subtree.",
            ));
        }
    }

    Ok(InMemoryPmxmlPatch {
        patched_bytes: out_bytes,
        field_changes,
        impacted,
        sibling_count,
    })
}

pub fn preview_pmxml_patch(
    workspace: &Path,
    source_pmxml_rel_path: &str,
    plan: &PmxmlPatchPlan,
) -> Result<PmxmlPatchPreviewReport, PmxmlPatchError> {
    let source_canon = resolve_safe_workspace_path(workspace, source_pmxml_rel_path)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_SOURCE", e.to_string()))?;
    let _dest_check = resolve_safe_workspace_path(workspace, &plan.destination_rel_path)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_DEST", e.to_string()))?;
    let _ = normalize_rel_path_str(&plan.destination_rel_path)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_DEST", e.to_string()))?;

    let original_bytes = fs::read(&source_canon)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_READ_FAILED", e.to_string()))?;
    let original_pmxml_sha256 = compute_xer_bytes_sha256(&original_bytes);
    let canonical_patch_sha256 = canonical_pmxml_plan_hash(plan, &original_pmxml_sha256)?;

    let InMemoryPmxmlPatch {
        patched_bytes,
        field_changes,
        impacted: impacted_activity_keys,
        sibling_count: preserved_sibling_projects,
    } = apply_pmxml_patch_in_memory(&original_bytes, plan)?;
    let projected_output_sha256 = compute_xer_bytes_sha256(&patched_bytes);

    let token = SignedApprovalToken::issue(
        PMXML_PATCH_APPROVAL_DOMAIN,
        &canonical_patch_sha256,
        plan.expected_cemp_project_id.as_deref(),
        plan.expected_cemp_project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_TOKEN_ISSUE_FAILED", e.to_string()))?;

    Ok(PmxmlPatchPreviewReport {
        selected_project_id: plan.selected_project_id.clone(),
        original_pmxml_sha256,
        canonical_patch_sha256: canonical_patch_sha256.clone(),
        projected_output_sha256,
        field_changes,
        impacted_activity_keys,
        preserved_sibling_projects,
        approval_token: token,
        plan_sha256: canonical_patch_sha256,
    })
}

pub fn apply_pmxml_patch_transactional(
    workspace: &Path,
    source_pmxml_rel_path: &str,
    expected_original_pmxml_sha256: &str,
    approved: bool,
    approval_token: &str,
    plan: &PmxmlPatchPlan,
) -> Result<PmxmlPatchApplyResult, PmxmlPatchError> {
    if !approved {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_APPROVAL_REQUIRED",
            "Explicit approved=true is required to apply a PMXML patch.",
        ));
    }
    let source_canon = resolve_safe_workspace_path(workspace, source_pmxml_rel_path)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_SOURCE", e.to_string()))?;
    let dest_rel = normalize_rel_path_str(&plan.destination_rel_path)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_DEST", e.to_string()))?;
    let dest_abs = resolve_safe_workspace_path(workspace, &dest_rel)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_INVALID_DEST", e.to_string()))?;

    if dest_abs == source_canon {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_INPLACE_FORBIDDEN",
            "In-place overwrite of the source PMXML file is forbidden.",
        ));
    }
    if dest_abs.exists() && !plan.overwrite_authorized {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_OVERWRITE_DENIED",
            format!("Destination '{dest_rel}' exists and overwrite_authorized=false."),
        ));
    }

    let original_bytes = fs::read(&source_canon)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_READ_FAILED", e.to_string()))?;
    let actual_sha = compute_xer_bytes_sha256(&original_bytes);
    if !actual_sha.eq_ignore_ascii_case(expected_original_pmxml_sha256.trim()) {
        return Err(PmxmlPatchError::new(
            "PMXML_PATCH_STALE_INPUT",
            format!(
                "Source PMXML SHA-256 mismatch: expected '{expected_original_pmxml_sha256}', actual '{actual_sha}'."
            ),
        ));
    }

    let canonical_hash = canonical_pmxml_plan_hash(plan, &actual_sha)?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        approval_token,
        PMXML_PATCH_APPROVAL_DOMAIN,
        &canonical_hash,
        plan.expected_cemp_project_id.as_deref(),
        plan.expected_cemp_project_revision,
    )
    .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_TOKEN_INVALID", e.to_string()))?;

    let lock_path = workspace.join(XER_PUBLISH_LOCK_REL_PATH);
    if let Some(parent) = lock_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _lock = acquire_advisory_lock(&lock_path, Duration::from_secs(5))
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_LOCK_FAILED", e.to_string()))?;

    let InMemoryPmxmlPatch {
        patched_bytes,
        field_changes,
        sibling_count: preserved_sibling_projects,
        ..
    } = apply_pmxml_patch_in_memory(&original_bytes, plan)?;
    let verified_output_sha256 = compute_xer_bytes_sha256(&patched_bytes);

    write_file_atomically(&dest_abs, &patched_bytes)
        .map_err(|e| PmxmlPatchError::new("PMXML_PATCH_WRITE_FAILED", e.to_string()))?;

    let mut manifest_registered = false;
    if workspace.join("manifest.json").is_file() || plan.require_manifest_registration {
        match ArtifactManifest::register_artifact_with_lock(
            workspace,
            &dest_rel,
            ArtifactType::SchedulePmxml,
        ) {
            Ok(reg) => manifest_registered = reg,
            Err(e) => {
                return Err(PmxmlPatchError::new(
                    "PMXML_PATCH_MANIFEST_FAILED",
                    e.to_string(),
                ));
            }
        }
    }

    // Best-effort publication journal trace
    let journal_path = workspace.join(XER_PUBLISH_JOURNAL_REL_PATH);
    let mut journal = if journal_path.is_file() {
        fs::read_to_string(&journal_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<PublicationJournal>(&raw).ok())
            .unwrap_or_default()
    } else {
        PublicationJournal::default()
    };
    journal.entries.push(PublicationJournalEntry {
        operation_id: format!("pmxml-{}", &canonical_hash[..12]),
        source_xer_rel_path: source_pmxml_rel_path.to_string(),
        source_xer_sha256: actual_sha,
        canonical_patch_sha256: canonical_hash.clone(),
        destination_rel_path: dest_rel.clone(),
        expected_output_sha256: verified_output_sha256.clone(),
        backup_rel_path: None,
        state: if manifest_registered {
            PublicationJournalState::ManifestCommitted
        } else {
            PublicationJournalState::ReadbackVerified
        },
        recovery_kind: if plan.overwrite_authorized {
            PublicationRecoveryKind::ApprovedOverwrite
        } else {
            PublicationRecoveryKind::NewArtifact
        },
        project_id: plan.expected_cemp_project_id.clone(),
        project_revision: plan.expected_cemp_project_revision,
        detail: Some("PR-13 preservation-first PMXML patch committed".to_string()),
    });
    if let Ok(jb) = serde_json::to_vec_pretty(&journal) {
        let _ = write_file_atomically(&journal_path, &jb);
    }

    Ok(PmxmlPatchApplyResult {
        selected_project_id: plan.selected_project_id.clone(),
        destination_rel_path: dest_rel,
        verified_output_sha256,
        field_changes_count: field_changes.len(),
        readback_valid: true,
        preserved_sibling_projects,
        manifest_registered,
    })
}
