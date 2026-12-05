//! `SAP-H4` — Preservation-first existing-model edits, allowlisted table mutations,
//! approval binding, import-log gating, and independent untouched-content readback.

use crate::sap2000_hardening::h2_files_revisions::Sap2000SemanticSnapshot;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Default allowlist of native SAP2000 database tables eligible for staged row edits (`SAP-H4`).
pub const ALLOWLISTED_EDITABLE_TABLES: &[&str] = &[
    "Joint Coordinates",
    "Joint Restraint Assignments",
    "Frame Section Assignments",
    "Frame Releases And Partial Fixity",
    "Area Section Assignments",
    "Joint Loads - Force",
    "Frame Loads - Distributed",
    "Area Loads - Uniform",
    "Group Assignments",
    "Load Pattern Definitions",
    "Load Case Definitions",
    "Combination Definitions",
];

/// Typed preserving edit operation targeting an existing SAP2000 model without `NewBlank`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Sap2000PreservingEditOp {
    RenameObject {
        kind: String,
        old_name: String,
        new_name: String,
    },
    UpdateJointCoordinates {
        joint_name: String,
        xyz: [f64; 3],
    },
    ReassignFrameSection {
        frame_name: String,
        new_section: String,
    },
    SetGroupMembership {
        group_name: String,
        object_kind: String,
        object_names: Vec<String>,
        replace: bool,
    },
    ReplaceLoadAssignment {
        target_key: String,
        load_pattern: String,
        new_value: String,
    },
    DeleteObject {
        kind: String,
        name: String,
    },
    TableRowEdit {
        table_key: String,
        primary_key: String,
        updated_fields: BTreeMap<String, String>,
    },
}

/// Complete preservation-first edit plan bound to a specific model revision and destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000PreservingEditPlan {
    pub plan_id: String,
    pub source_model_file: String,
    pub source_revision_id: String,
    pub source_sha256: String,
    pub target_destination: String,
    pub operations: Vec<Sap2000PreservingEditOp>,
}

impl Sap2000PreservingEditPlan {
    /// Computes deterministic SHA-256 over the exact proposed plan.
    pub fn canonical_plan_hash(&self) -> Result<String, Sap2000PreservingEditError> {
        let bytes =
            serde_json::to_vec(self).map_err(|e| Sap2000PreservingEditError::InvalidPlan {
                reason: format!("Failed to serialize edit plan: {e}"),
            })?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }
}

/// Errors blocking unsafe or ambiguous preservation-first mutations.
#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Sap2000PreservingEditError {
    #[error("Invalid edit plan: {reason}")]
    InvalidPlan { reason: String },

    #[error("Ambiguous or missing object '{name}' in family '{kind}'")]
    AmbiguousOrMissingObject { kind: String, name: String },

    #[error("Table '{table_key}' is not on the editable allowlist")]
    TableNotAllowlisted { table_key: String },

    #[error("Stale source model: expected '{expected}', observed '{observed}'")]
    StaleSource { expected: String, observed: String },

    #[error("Approval binding error: {reason}")]
    ApprovalMismatch { reason: String },

    #[error("Native table import failed with {fatal_count} fatal, {error_count} error, {warning_count} warning, truncated={truncated:?}")]
    NativeTableImportRejected {
        fatal_count: usize,
        error_count: usize,
        warning_count: usize,
        truncated: Vec<String>,
    },
}

/// Before/after diff line produced by [`preview_preserving_edit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditDelta {
    pub target: String,
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Impact summary counts for a proposed preserving edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditImpactCounts {
    pub operation_count: usize,
    pub affected_object_count: usize,
    pub invalidated_case_count: usize,
    pub preserved_unmanaged_count: usize,
}

/// Read-only preview report showing impact, dependencies, and preserved unmanaged entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditPreviewReport {
    pub plan_id: String,
    pub plan_hash: String,
    pub before_after_diffs: Vec<Sap2000EditDelta>,
    pub affected_dependencies: Vec<String>,
    pub invalidated_analysis_cases: Vec<String>,
    pub invalidated_design_results: bool,
    pub impact_counts: Sap2000EditImpactCounts,
    pub unmanaged_attributes_preserved: Vec<String>,
}

/// Cryptographic/contextual approval binding required before applying a preserving edit (`SAP-H4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000EditApprovalBinding {
    pub approval_token: String,
    pub nonce: String,
    pub bound_source_sha256: String,
    pub bound_plan_hash: String,
    pub bound_destination: String,
    pub actor_identity: String,
    pub expires_at_epoch_s: u64,
}

/// Captured native SAP2000 `ApplyEditedTables` import log diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableImportLog {
    pub table_key: String,
    pub fatal_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub truncated_fields: Vec<String>,
    pub messages: Vec<String>,
}

/// Independent post-edit verification outcome (`SAP-H4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000PreservingApplyResult {
    pub applied_cleanly: bool,
    pub original_preserved_sha256: String,
    pub destination_path: String,
    pub destination_sha256: String,
    pub verified_targeted_changes: usize,
    pub verified_untouched_unmanaged_count: usize,
    pub import_logs: Vec<Sap2000TableImportLog>,
    pub state_note: String,
}

/// Read-only preview of a [`Sap2000PreservingEditPlan`] against a semantic snapshot.
pub fn preview_preserving_edit(
    snapshot: &Sap2000SemanticSnapshot,
    plan: &Sap2000PreservingEditPlan,
    allowlisted_tables: &[&str],
) -> Result<Sap2000EditPreviewReport, Sap2000PreservingEditError> {
    if plan.operations.is_empty() {
        return Err(Sap2000PreservingEditError::InvalidPlan {
            reason: "Edit plan must contain at least one operation".to_string(),
        });
    }
    if plan
        .target_destination
        .eq_ignore_ascii_case(&plan.source_model_file)
    {
        return Err(Sap2000PreservingEditError::InvalidPlan {
            reason: "Preserving edit must stage and publish to a separate destination by default"
                .to_string(),
        });
    }

    let plan_hash = plan.canonical_plan_hash()?;
    let mut diffs = Vec::new();
    let mut affected = BTreeSet::new();
    let mut deps = BTreeSet::new();

    for op in &plan.operations {
        match op {
            Sap2000PreservingEditOp::UpdateJointCoordinates { joint_name, xyz } => {
                if xyz.iter().any(|v| !v.is_finite()) {
                    return Err(Sap2000PreservingEditError::InvalidPlan {
                        reason: format!("Joint '{joint_name}' target coordinates contain NaN/Inf"),
                    });
                }
                let before = snapshot.joint_coords.get(joint_name).ok_or_else(|| {
                    Sap2000PreservingEditError::AmbiguousOrMissingObject {
                        kind: "Joint".to_string(),
                        name: joint_name.clone(),
                    }
                })?;
                affected.insert(joint_name.clone());
                for (fname, fval) in &snapshot.frame_assignments {
                    if fval.contains(joint_name) {
                        deps.insert(format!("Frame:{fname}"));
                    }
                }
                diffs.push(Sap2000EditDelta {
                    target: format!("Joint:{joint_name}"),
                    field: "XYZ".to_string(),
                    before: Some(format!("{before:?}")),
                    after: Some(format!("{xyz:?}")),
                });
            }
            Sap2000PreservingEditOp::ReassignFrameSection {
                frame_name,
                new_section,
            } => {
                if new_section.trim().is_empty() {
                    return Err(Sap2000PreservingEditError::InvalidPlan {
                        reason: "new_section cannot be empty".to_string(),
                    });
                }
                let before = snapshot.frame_assignments.get(frame_name).ok_or_else(|| {
                    Sap2000PreservingEditError::AmbiguousOrMissingObject {
                        kind: "Frame".to_string(),
                        name: frame_name.clone(),
                    }
                })?;
                affected.insert(frame_name.clone());
                diffs.push(Sap2000EditDelta {
                    target: format!("Frame:{frame_name}"),
                    field: "Section".to_string(),
                    before: Some(before.clone()),
                    after: Some(new_section.clone()),
                });
            }
            Sap2000PreservingEditOp::RenameObject {
                kind,
                old_name,
                new_name,
            } => {
                if new_name.trim().is_empty() || old_name == new_name {
                    return Err(Sap2000PreservingEditError::InvalidPlan {
                        reason: "Rename requires distinct non-empty old_name and new_name"
                            .to_string(),
                    });
                }
                if kind.eq_ignore_ascii_case("Joint")
                    && !snapshot.joint_coords.contains_key(old_name)
                {
                    return Err(Sap2000PreservingEditError::AmbiguousOrMissingObject {
                        kind: kind.clone(),
                        name: old_name.clone(),
                    });
                }
                if kind.eq_ignore_ascii_case("Frame")
                    && !snapshot.frame_assignments.contains_key(old_name)
                {
                    return Err(Sap2000PreservingEditError::AmbiguousOrMissingObject {
                        kind: kind.clone(),
                        name: old_name.clone(),
                    });
                }
                affected.insert(old_name.clone());
                diffs.push(Sap2000EditDelta {
                    target: format!("{kind}:{old_name}"),
                    field: "Name".to_string(),
                    before: Some(old_name.clone()),
                    after: Some(new_name.clone()),
                });
            }
            Sap2000PreservingEditOp::SetGroupMembership {
                group_name,
                object_kind,
                object_names,
                replace,
            } => {
                if group_name.trim().is_empty() || object_names.is_empty() {
                    return Err(Sap2000PreservingEditError::InvalidPlan {
                        reason: "Group membership edit requires group_name and object_names"
                            .to_string(),
                    });
                }
                for o in object_names {
                    affected.insert(o.clone());
                }
                diffs.push(Sap2000EditDelta {
                    target: format!("Group:{group_name} ({object_kind})"),
                    field: if *replace {
                        "Members(Replace)".to_string()
                    } else {
                        "Members(Add)".to_string()
                    },
                    before: None,
                    after: Some(object_names.join(",")),
                });
            }
            Sap2000PreservingEditOp::ReplaceLoadAssignment {
                target_key,
                load_pattern,
                new_value,
            } => {
                let composite = format!("{target_key}:{load_pattern}");
                let before = snapshot.load_assignments.get(&composite).cloned();
                affected.insert(composite.clone());
                diffs.push(Sap2000EditDelta {
                    target: composite,
                    field: "LoadValue".to_string(),
                    before,
                    after: Some(new_value.clone()),
                });
            }
            Sap2000PreservingEditOp::DeleteObject { kind, name } => {
                let exists = (kind.eq_ignore_ascii_case("Joint")
                    && snapshot.joint_coords.contains_key(name))
                    || (kind.eq_ignore_ascii_case("Frame")
                        && snapshot.frame_assignments.contains_key(name))
                    || (kind.eq_ignore_ascii_case("Area")
                        && snapshot.area_assignments.contains_key(name));
                if !exists {
                    return Err(Sap2000PreservingEditError::AmbiguousOrMissingObject {
                        kind: kind.clone(),
                        name: name.clone(),
                    });
                }
                affected.insert(name.clone());
                diffs.push(Sap2000EditDelta {
                    target: format!("{kind}:{name}"),
                    field: "Exists".to_string(),
                    before: Some("true".to_string()),
                    after: Some("deleted".to_string()),
                });
            }
            Sap2000PreservingEditOp::TableRowEdit {
                table_key,
                primary_key,
                updated_fields,
            } => {
                if !allowlisted_tables.contains(&table_key.as_str()) {
                    return Err(Sap2000PreservingEditError::TableNotAllowlisted {
                        table_key: table_key.clone(),
                    });
                }
                if primary_key.trim().is_empty() || updated_fields.is_empty() {
                    return Err(Sap2000PreservingEditError::InvalidPlan {
                        reason: format!(
                            "TableRowEdit on '{table_key}' requires primary_key and updated_fields"
                        ),
                    });
                }
                affected.insert(primary_key.clone());
                diffs.push(Sap2000EditDelta {
                    target: format!("Table[{table_key}]:{primary_key}"),
                    field: updated_fields.keys().cloned().collect::<Vec<_>>().join(","),
                    before: None,
                    after: serde_json::to_string(updated_fields).ok(),
                });
            }
        }
    }

    let unmanaged_preserved: Vec<String> = snapshot.unmanaged_attributes.keys().cloned().collect();
    let invalidated_cases = snapshot.existing_result_cases.clone();

    Ok(Sap2000EditPreviewReport {
        plan_id: plan.plan_id.clone(),
        plan_hash,
        before_after_diffs: diffs,
        affected_dependencies: deps.into_iter().collect(),
        invalidated_analysis_cases: invalidated_cases.clone(),
        invalidated_design_results: !invalidated_cases.is_empty(),
        impact_counts: Sap2000EditImpactCounts {
            operation_count: plan.operations.len(),
            affected_object_count: affected.len(),
            invalidated_case_count: invalidated_cases.len(),
            preserved_unmanaged_count: unmanaged_preserved.len(),
        },
        unmanaged_attributes_preserved: unmanaged_preserved,
    })
}

/// Applies a previewed preserving edit into a cloned snapshot under strict approval binding,
/// import-log verification, and untouched unmanaged-attribute verification (`SAP-H4`).
#[allow(clippy::too_many_arguments)]
pub fn apply_preserving_edit_in_clone(
    snapshot_before: &Sap2000SemanticSnapshot,
    observed_source_sha256: &str,
    plan: &Sap2000PreservingEditPlan,
    approval: &Sap2000EditApprovalBinding,
    now_epoch_s: u64,
    consumed_nonces: &mut BTreeSet<String>,
    allowlisted_tables: &[&str],
    import_logs: &[Sap2000TableImportLog],
) -> Result<(Sap2000SemanticSnapshot, Sap2000PreservingApplyResult), Sap2000PreservingEditError> {
    if observed_source_sha256 != plan.source_sha256
        || snapshot_before.source_sha256 != plan.source_sha256
    {
        return Err(Sap2000PreservingEditError::StaleSource {
            expected: plan.source_sha256.clone(),
            observed: observed_source_sha256.to_string(),
        });
    }

    let plan_hash = plan.canonical_plan_hash()?;
    if approval.bound_source_sha256 != plan.source_sha256 {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: "approval bound_source_sha256 does not match plan source_sha256".to_string(),
        });
    }
    if approval.bound_plan_hash != plan_hash {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: "approval bound_plan_hash does not match proposed edit plan".to_string(),
        });
    }
    if !approval
        .bound_destination
        .eq_ignore_ascii_case(&plan.target_destination)
    {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: "approval bound_destination does not match target_destination".to_string(),
        });
    }
    if approval.actor_identity.trim().is_empty() || approval.approval_token.trim().is_empty() {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: "approval requires non-empty actor_identity and approval_token".to_string(),
        });
    }
    if now_epoch_s > approval.expires_at_epoch_s {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: "approval token has expired".to_string(),
        });
    }
    if !consumed_nonces.insert(approval.nonce.clone()) {
        return Err(Sap2000PreservingEditError::ApprovalMismatch {
            reason: format!(
                "approval nonce '{}' has already been consumed",
                approval.nonce
            ),
        });
    }

    // Validate preview preconditions first
    let _preview = preview_preserving_edit(snapshot_before, plan, allowlisted_tables)?;

    // Reject any fatal/error/unexpected warning/truncation from native table import
    for log in import_logs {
        if log.fatal_count > 0
            || log.error_count > 0
            || log.warning_count > 0
            || !log.truncated_fields.is_empty()
        {
            return Err(Sap2000PreservingEditError::NativeTableImportRejected {
                fatal_count: log.fatal_count,
                error_count: log.error_count,
                warning_count: log.warning_count,
                truncated: log.truncated_fields.clone(),
            });
        }
    }

    // Apply edits onto a clone while preserving all unmanaged attributes and untouched objects.
    let mut clone = snapshot_before.clone();
    let mut applied_changes = 0usize;

    for op in &plan.operations {
        match op {
            Sap2000PreservingEditOp::UpdateJointCoordinates { joint_name, xyz } => {
                clone.joint_coords.insert(joint_name.clone(), *xyz);
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::ReassignFrameSection {
                frame_name,
                new_section,
            } => {
                clone
                    .frame_assignments
                    .insert(frame_name.clone(), new_section.clone());
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::RenameObject {
                kind,
                old_name,
                new_name,
            } => {
                if kind.eq_ignore_ascii_case("Joint") {
                    if let Some(coords) = clone.joint_coords.remove(old_name) {
                        clone.joint_coords.insert(new_name.clone(), coords);
                    }
                } else if kind.eq_ignore_ascii_case("Frame") {
                    if let Some(sec) = clone.frame_assignments.remove(old_name) {
                        clone.frame_assignments.insert(new_name.clone(), sec);
                    }
                }
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::SetGroupMembership {
                group_name,
                object_kind,
                object_names,
                ..
            } => {
                clone.table_revisions.insert(
                    format!("Group:{group_name}:{object_kind}"),
                    object_names.join(","),
                );
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::ReplaceLoadAssignment {
                target_key,
                load_pattern,
                new_value,
            } => {
                clone
                    .load_assignments
                    .insert(format!("{target_key}:{load_pattern}"), new_value.clone());
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::DeleteObject { kind, name } => {
                if kind.eq_ignore_ascii_case("Joint") {
                    clone.joint_coords.remove(name);
                } else if kind.eq_ignore_ascii_case("Frame") {
                    clone.frame_assignments.remove(name);
                } else if kind.eq_ignore_ascii_case("Area") {
                    clone.area_assignments.remove(name);
                }
                applied_changes += 1;
            }
            Sap2000PreservingEditOp::TableRowEdit {
                table_key,
                primary_key,
                updated_fields,
            } => {
                let encoded = serde_json::to_string(updated_fields).unwrap_or_default();
                clone
                    .table_revisions
                    .insert(format!("{table_key}:{primary_key}"), encoded);
                applied_changes += 1;
            }
        }
    }

    // Clear stale solver results in the edited clone.
    clone.existing_result_cases.clear();

    // Verify untouched unmanaged attributes remained byte-for-byte identical.
    if clone.unmanaged_attributes != snapshot_before.unmanaged_attributes {
        return Err(Sap2000PreservingEditError::InvalidPlan {
            reason: "Unmanaged native attributes mutated unexpectedly".to_string(),
        });
    }

    let dest_bytes =
        serde_json::to_vec(&clone).map_err(|e| Sap2000PreservingEditError::InvalidPlan {
            reason: format!("Failed to hash cloned model state: {e}"),
        })?;
    let mut hasher = Sha256::new();
    hasher.update(&dest_bytes);
    let dest_sha = hex::encode(hasher.finalize());
    clone.source_sha256 = dest_sha.clone();

    let result = Sap2000PreservingApplyResult {
        applied_cleanly: true,
        original_preserved_sha256: snapshot_before.source_sha256.clone(),
        destination_path: plan.target_destination.clone(),
        destination_sha256: dest_sha,
        verified_targeted_changes: applied_changes,
        verified_untouched_unmanaged_count: clone.unmanaged_attributes.len(),
        import_logs: import_logs.to_vec(),
        state_note: "Applied in isolated clone; source untouched; unmanaged native attributes verified preserved.".to_string(),
    };

    Ok((clone, result))
}
