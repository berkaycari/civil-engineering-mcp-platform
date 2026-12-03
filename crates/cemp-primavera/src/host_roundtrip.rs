//! Primavera P6 Professional host round-trip comparator, safe import allowlist,
//! operator handoff fixtures, and reviewable evidence contract (`P6-H1`).

use crate::capability_matrix::PrimaveraDatabaseMode;
use crate::export_profile::{P6ChecksumStatus, PrimaveraExportFormat};
use crate::p6_extensions::{
    read_p6_extension_field, PrimaveraActivityCodeAssignment, PrimaveraBaselineSummary,
    PrimaveraUdfValue, EXT_ACTIVITY_CODES, EXT_BASELINE, EXT_UDFS,
};
use crate::xer_model::XerDocument;
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    ConstraintId, ConstraintScope, ConstraintStrength, ConstraintType, CostAccount, CostAccountId,
    CostAmount, CurrencyCode, Dependency, DependencyId, ExactDecimal, LagCalendarBasis,
    LocalCalendarDateTime, Money, PercentCompleteType, Project, ProjectId, RelationshipType,
    Resource, ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit,
    ScheduleAuthorityStatus, ScheduleConstraint, ScheduleDateTime, ScheduleDuration, ScheduleMode,
    ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId, WbsElement, WbsId, WorkingInterval,
    WorkingWeek,
};
use chrono::{NaiveDate, NaiveTime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Schema version for [`HostRoundTripEvidenceRecord`].
pub const HOST_ROUNDTRIP_EVIDENCE_SCHEMA_VERSION: &str =
    "cemp.primavera.host_roundtrip_evidence.v1";

/// Target Primavera P6 Professional host environment captured in evidence records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct P6HostEnvironment {
    pub product_name: String,
    pub product_build: String,
    pub database_mode: PrimaveraDatabaseMode,
    pub os: String,
}

/// Primavera P6 v25 import action semantics.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum P6ImportAction {
    CreateNewProject,
    UpdateExistingProject,
    ReplaceExistingProject,
    AddIntoExistingProject,
}

/// Per-object action exposed in P6 Professional v25 import configuration.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum P6ImportObjectAction {
    KeepExisting,
    UpdateExisting,
    InsertNew,
    DoNotImport,
    Delete,
}

/// Explicit per-object allowlist for P6 import configuration (`P6-H1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct P6ImportSettingsAllowlist {
    pub projects: P6ImportObjectAction,
    pub wbs: P6ImportObjectAction,
    pub activities: P6ImportObjectAction,
    pub relationships: P6ImportObjectAction,
    pub calendars: P6ImportObjectAction,
    pub resources: P6ImportObjectAction,
    pub assignments: P6ImportObjectAction,
    pub activity_codes: P6ImportObjectAction,
    pub udfs: P6ImportObjectAction,
    pub baselines: P6ImportObjectAction,
    /// Must remain `false` unless an isolated test explicitly authorizes deletions.
    pub allow_deletions: bool,
}

impl Default for P6ImportSettingsAllowlist {
    fn default() -> Self {
        Self::safe_create_new()
    }
}

impl P6ImportSettingsAllowlist {
    /// Default safe allowlist for `CreateNewProject` in an isolated target EPS/project.
    pub fn safe_create_new() -> Self {
        Self {
            projects: P6ImportObjectAction::InsertNew,
            wbs: P6ImportObjectAction::InsertNew,
            activities: P6ImportObjectAction::InsertNew,
            relationships: P6ImportObjectAction::InsertNew,
            calendars: P6ImportObjectAction::KeepExisting,
            resources: P6ImportObjectAction::InsertNew,
            assignments: P6ImportObjectAction::InsertNew,
            activity_codes: P6ImportObjectAction::InsertNew,
            udfs: P6ImportObjectAction::InsertNew,
            baselines: P6ImportObjectAction::DoNotImport,
            allow_deletions: false,
        }
    }

    /// Safe preservation-oriented allowlist for `UpdateExistingProject` on an isolated copy.
    pub fn safe_update_existing() -> Self {
        Self {
            projects: P6ImportObjectAction::KeepExisting,
            wbs: P6ImportObjectAction::UpdateExisting,
            activities: P6ImportObjectAction::UpdateExisting,
            relationships: P6ImportObjectAction::UpdateExisting,
            calendars: P6ImportObjectAction::KeepExisting,
            resources: P6ImportObjectAction::KeepExisting,
            assignments: P6ImportObjectAction::UpdateExisting,
            activity_codes: P6ImportObjectAction::KeepExisting,
            udfs: P6ImportObjectAction::UpdateExisting,
            baselines: P6ImportObjectAction::DoNotImport,
            allow_deletions: false,
        }
    }

    /// Validates that an import action + object allowlist does not enable unapproved deletions
    /// or destructive project replacement.
    pub fn validate_safe_settings(&self, action: P6ImportAction) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if action == P6ImportAction::ReplaceExistingProject && !self.allow_deletions {
            errors.push(
                "P6ImportAction::ReplaceExistingProject requires allow_deletions=true on an isolated copy."
                    .to_string(),
            );
        }
        let objects = [
            ("projects", self.projects),
            ("wbs", self.wbs),
            ("activities", self.activities),
            ("relationships", self.relationships),
            ("calendars", self.calendars),
            ("resources", self.resources),
            ("assignments", self.assignments),
            ("activity_codes", self.activity_codes),
            ("udfs", self.udfs),
            ("baselines", self.baselines),
        ];
        for (name, obj_action) in objects {
            if obj_action == P6ImportObjectAction::Delete && !self.allow_deletions {
                errors.push(format!(
                    "Object '{name}' requests Delete while allow_deletions=false."
                ));
            }
        }
        if action == P6ImportAction::UpdateExistingProject
            && matches!(
                self.calendars,
                P6ImportObjectAction::Delete | P6ImportObjectAction::UpdateExisting
            )
        {
            errors.push(
                "Safe UpdateExistingProject allowlist requires shared calendars to stay KeepExisting or InsertNew."
                    .to_string(),
            );
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Phase within the P6-H1 host verification protocol.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HostRoundTripPhase {
    /// Unchanged P6 -> P6 baseline export/import/re-export to observe vendor normalization.
    BaselineP6ToP6,
    /// P6 import -> immediate inspect/re-export BEFORE running P6 Schedule.
    BeforeScheduleFidelity,
    /// P6 import -> P6 Schedule -> re-export parity check.
    AfterScheduleParity,
    /// Isolated `UpdateExistingProject` preservation check.
    UpdateExistingIsolation,
}

/// Records legitimate numeric P6 ID remapping across a host import/re-export cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntityIdentityRemap {
    pub entity_kind: String,
    pub stable_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_p6_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reexported_p6_id: Option<String>,
}

/// Classification of a single field delta between source and re-exported models.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FieldDeltaKind {
    Added,
    Removed,
    Changed,
    ExpectedVendorNormalization,
}

/// Field-level difference recorded with source and target values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldDelta {
    pub entity_kind: String,
    pub stable_key: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_value: Option<String>,
    pub kind: FieldDeltaKind,
}

/// Structured comparison report separating before-schedule fidelity from after-schedule parity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostRoundTripComparisonReport {
    pub phase: HostRoundTripPhase,
    pub identity_remaps: Vec<EntityIdentityRemap>,
    pub before_schedule_deltas: Vec<FieldDelta>,
    pub after_schedule_deltas: Vec<FieldDelta>,
    pub unrelated_project_leaks: Vec<FieldDelta>,
    pub shared_dictionary_mutations: Vec<FieldDelta>,
    pub unexplained_loss_count: usize,
    pub unexpected_addition_count: usize,
    pub passed: bool,
}

/// Review status of a host round-trip evidence record.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HostRoundTripEvidenceStatus {
    VerifiedPassed,
    VerifiedFailed,
    UnverifiedPendingHostExecution,
}

/// Reviewable evidence artifact for one P6-H1 round-trip test case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostRoundTripEvidenceRecord {
    pub schema_version: String,
    pub case_id: String,
    pub phase: HostRoundTripPhase,
    pub format: PrimaveraExportFormat,
    pub import_action: P6ImportAction,
    pub import_settings: P6ImportSettingsAllowlist,
    pub host_environment: P6HostEnvironment,
    pub source_artifact_sha256: String,
    pub cemp_export_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_reexport_sha256: Option<String>,
    /// Reported independently of SHA-256 and host acceptance.
    pub checksum_status: P6ChecksumStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_log_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_log_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<HostRoundTripComparisonReport>,
    pub status: HostRoundTripEvidenceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
}

fn p6_ext_str(exts: &cemp_schedule::ExtensionMap, key: &str) -> Option<String> {
    exts.get("primavera_p6")
        .and_then(|m| m.get(key))
        .and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
}

fn push_delta(
    deltas: &mut Vec<FieldDelta>,
    entity_kind: &str,
    stable_key: &str,
    field: &str,
    source_val: Option<String>,
    target_val: Option<String>,
) {
    if source_val != target_val {
        let kind = match (&source_val, &target_val) {
            (Some(_), None) => FieldDeltaKind::Removed,
            (None, Some(_)) => FieldDeltaKind::Added,
            _ => FieldDeltaKind::Changed,
        };
        deltas.push(FieldDelta {
            entity_kind: entity_kind.to_string(),
            stable_key: stable_key.to_string(),
            field: field.to_string(),
            source_value: source_val,
            target_value: target_val,
            kind,
        });
    }
}

fn fmt_opt_dt(dt: &Option<ScheduleDateTime>) -> Option<String> {
    dt.as_ref().map(|d| format!("{d:?}"))
}

fn fmt_opt_dur(dur: &Option<ScheduleDuration>) -> Option<String> {
    dur.as_ref().map(|d| d.ticks().to_string())
}

fn fmt_cost(c: &CostAmount) -> String {
    match c {
        CostAmount::Known(m) => format!("{} {}", m.amount, m.currency.as_str()),
        CostAmount::Unknown { reason, .. } => format!("Unknown({reason:?})"),
    }
}

/// Compares source and host-reexported [`ScheduleModel`]s using scoped stable identities,
/// capturing legitimate numeric P6 ID remapping separately from field deltas and keeping
/// before-schedule fidelity separate from after-schedule parity.
pub fn compare_schedule_roundtrip(
    source: &ScheduleModel,
    target: &ScheduleModel,
    phase: HostRoundTripPhase,
) -> HostRoundTripComparisonReport {
    let mut remaps = Vec::new();
    let mut deltas = Vec::new();

    // Project-level data date & base currency
    push_delta(
        &mut deltas,
        "Project",
        &source.project.project_code,
        "data_date",
        fmt_opt_dt(&source.project.data_date),
        fmt_opt_dt(&target.project.data_date),
    );
    push_delta(
        &mut deltas,
        "Project",
        &source.project.project_code,
        "base_currency",
        Some(source.project.base_currency.as_str().to_string()),
        Some(target.project.base_currency.as_str().to_string()),
    );

    // 1. WBS comparison by wbs_code
    let src_wbs_code_by_id: BTreeMap<&WbsId, &str> = source
        .wbs
        .iter()
        .map(|w| (&w.wbs_id, w.wbs_code.as_str()))
        .collect();
    let tgt_wbs_code_by_id: BTreeMap<&WbsId, &str> = target
        .wbs
        .iter()
        .map(|w| (&w.wbs_id, w.wbs_code.as_str()))
        .collect();
    let src_wbs: BTreeMap<&str, &WbsElement> = source
        .wbs
        .iter()
        .map(|w| (w.wbs_code.as_str(), w))
        .collect();
    let tgt_wbs: BTreeMap<&str, &WbsElement> = target
        .wbs
        .iter()
        .map(|w| (w.wbs_code.as_str(), w))
        .collect();

    for (code, sw) in &src_wbs {
        match tgt_wbs.get(code) {
            None => deltas.push(FieldDelta {
                entity_kind: "WBS".to_string(),
                stable_key: (*code).to_string(),
                field: "wbs_code".to_string(),
                source_value: Some((*code).to_string()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(tw) => {
                let s_pid = p6_ext_str(&sw.adapter_extensions, "p6_wbs_id");
                let t_pid = p6_ext_str(&tw.adapter_extensions, "p6_wbs_id");
                if s_pid != t_pid {
                    remaps.push(EntityIdentityRemap {
                        entity_kind: "WBS".to_string(),
                        stable_key: (*code).to_string(),
                        source_p6_id: s_pid,
                        reexported_p6_id: t_pid,
                    });
                }
                push_delta(
                    &mut deltas,
                    "WBS",
                    code,
                    "name",
                    Some(sw.name.clone()),
                    Some(tw.name.clone()),
                );
                let sp = sw
                    .parent_wbs_id
                    .as_ref()
                    .and_then(|id| src_wbs_code_by_id.get(id).copied())
                    .map(str::to_string);
                let tp = tw
                    .parent_wbs_id
                    .as_ref()
                    .and_then(|id| tgt_wbs_code_by_id.get(id).copied())
                    .map(str::to_string);
                push_delta(&mut deltas, "WBS", code, "parent_wbs_code", sp, tp);
            }
        }
    }
    for code in tgt_wbs.keys() {
        if !src_wbs.contains_key(code) {
            deltas.push(FieldDelta {
                entity_kind: "WBS".to_string(),
                stable_key: (*code).to_string(),
                field: "wbs_code".to_string(),
                source_value: None,
                target_value: Some((*code).to_string()),
                kind: FieldDeltaKind::Added,
            });
        }
    }

    // 2. Calendars by calendar name
    let src_cal_name_by_id: BTreeMap<&CalendarId, &str> = source
        .calendars
        .iter()
        .map(|c| (&c.calendar_id, c.name.as_str()))
        .collect();
    let tgt_cal_name_by_id: BTreeMap<&CalendarId, &str> = target
        .calendars
        .iter()
        .map(|c| (&c.calendar_id, c.name.as_str()))
        .collect();
    let src_cals: BTreeMap<&str, &Calendar> = source
        .calendars
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let tgt_cals: BTreeMap<&str, &Calendar> = target
        .calendars
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();

    for (name, sc) in &src_cals {
        match tgt_cals.get(name) {
            None => deltas.push(FieldDelta {
                entity_kind: "Calendar".to_string(),
                stable_key: (*name).to_string(),
                field: "name".to_string(),
                source_value: Some((*name).to_string()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(tc) => {
                let s_pid = p6_ext_str(&sc.adapter_extensions, "p6_clndr_id");
                let t_pid = p6_ext_str(&tc.adapter_extensions, "p6_clndr_id");
                if s_pid != t_pid {
                    remaps.push(EntityIdentityRemap {
                        entity_kind: "Calendar".to_string(),
                        stable_key: (*name).to_string(),
                        source_p6_id: s_pid,
                        reexported_p6_id: t_pid,
                    });
                }
                push_delta(
                    &mut deltas,
                    "Calendar",
                    name,
                    "default_working_week",
                    Some(format!("{:?}", sc.default_working_week)),
                    Some(format!("{:?}", tc.default_working_week)),
                );
                push_delta(
                    &mut deltas,
                    "Calendar",
                    name,
                    "exceptions_count",
                    Some(sc.exceptions.len().to_string()),
                    Some(tc.exceptions.len().to_string()),
                );
            }
        }
    }

    // 3. Activities by activity_code
    let src_act_code_by_id: BTreeMap<&ActivityId, &str> = source
        .activities
        .iter()
        .map(|a| (&a.activity_id, a.activity_code.as_str()))
        .collect();
    let tgt_act_code_by_id: BTreeMap<&ActivityId, &str> = target
        .activities
        .iter()
        .map(|a| (&a.activity_id, a.activity_code.as_str()))
        .collect();
    let src_acts: BTreeMap<&str, &Activity> = source
        .activities
        .iter()
        .map(|a| (a.activity_code.as_str(), a))
        .collect();
    let tgt_acts: BTreeMap<&str, &Activity> = target
        .activities
        .iter()
        .map(|a| (a.activity_code.as_str(), a))
        .collect();

    for (code, sa) in &src_acts {
        match tgt_acts.get(code) {
            None => deltas.push(FieldDelta {
                entity_kind: "Activity".to_string(),
                stable_key: (*code).to_string(),
                field: "activity_code".to_string(),
                source_value: Some((*code).to_string()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(ta) => {
                let s_pid = p6_ext_str(&sa.adapter_extensions, "p6_task_id");
                let t_pid = p6_ext_str(&ta.adapter_extensions, "p6_task_id");
                if s_pid != t_pid {
                    remaps.push(EntityIdentityRemap {
                        entity_kind: "Activity".to_string(),
                        stable_key: (*code).to_string(),
                        source_p6_id: s_pid,
                        reexported_p6_id: t_pid,
                    });
                }
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "name",
                    Some(sa.name.clone()),
                    Some(ta.name.clone()),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "activity_type",
                    Some(format!("{:?}", sa.activity_type)),
                    Some(format!("{:?}", ta.activity_type)),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "status",
                    Some(format!("{:?}", sa.status)),
                    Some(format!("{:?}", ta.status)),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "wbs_code",
                    sa.wbs_id
                        .as_ref()
                        .and_then(|id| src_wbs_code_by_id.get(id).copied())
                        .map(str::to_string),
                    ta.wbs_id
                        .as_ref()
                        .and_then(|id| tgt_wbs_code_by_id.get(id).copied())
                        .map(str::to_string),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "calendar_name",
                    sa.calendar_id
                        .as_ref()
                        .and_then(|id| src_cal_name_by_id.get(id).copied())
                        .map(str::to_string),
                    ta.calendar_id
                        .as_ref()
                        .and_then(|id| tgt_cal_name_by_id.get(id).copied())
                        .map(str::to_string),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "original_duration_s",
                    Some(sa.original_duration.ticks().to_string()),
                    Some(ta.original_duration.ticks().to_string()),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "remaining_duration_s",
                    fmt_opt_dur(&sa.remaining_duration),
                    fmt_opt_dur(&ta.remaining_duration),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "actual_duration_s",
                    fmt_opt_dur(&sa.actual_duration),
                    fmt_opt_dur(&ta.actual_duration),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "planned_start",
                    fmt_opt_dt(&sa.planned_start),
                    fmt_opt_dt(&ta.planned_start),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "planned_finish",
                    fmt_opt_dt(&sa.planned_finish),
                    fmt_opt_dt(&ta.planned_finish),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "actual_start",
                    fmt_opt_dt(&sa.actual_start),
                    fmt_opt_dt(&ta.actual_start),
                );
                push_delta(
                    &mut deltas,
                    "Activity",
                    code,
                    "actual_finish",
                    fmt_opt_dt(&sa.actual_finish),
                    fmt_opt_dt(&ta.actual_finish),
                );

                // Activity Codes & UDFs on activity
                let s_codes = read_p6_extension_field::<Vec<PrimaveraActivityCodeAssignment>>(
                    &sa.adapter_extensions,
                    EXT_ACTIVITY_CODES,
                )
                .ok()
                .flatten()
                .unwrap_or_default();
                let t_codes = read_p6_extension_field::<Vec<PrimaveraActivityCodeAssignment>>(
                    &ta.adapter_extensions,
                    EXT_ACTIVITY_CODES,
                )
                .ok()
                .flatten()
                .unwrap_or_default();
                if s_codes != t_codes {
                    push_delta(
                        &mut deltas,
                        "Activity",
                        code,
                        "activity_codes",
                        Some(format!("{s_codes:?}")),
                        Some(format!("{t_codes:?}")),
                    );
                }

                let s_udfs = read_p6_extension_field::<Vec<PrimaveraUdfValue>>(
                    &sa.adapter_extensions,
                    EXT_UDFS,
                )
                .ok()
                .flatten()
                .unwrap_or_default();
                let t_udfs = read_p6_extension_field::<Vec<PrimaveraUdfValue>>(
                    &ta.adapter_extensions,
                    EXT_UDFS,
                )
                .ok()
                .flatten()
                .unwrap_or_default();
                if s_udfs != t_udfs {
                    push_delta(
                        &mut deltas,
                        "Activity",
                        code,
                        "udfs",
                        Some(format!("{s_udfs:?}")),
                        Some(format!("{t_udfs:?}")),
                    );
                }
            }
        }
    }
    for code in tgt_acts.keys() {
        if !src_acts.contains_key(code) {
            deltas.push(FieldDelta {
                entity_kind: "Activity".to_string(),
                stable_key: (*code).to_string(),
                field: "activity_code".to_string(),
                source_value: None,
                target_value: Some((*code).to_string()),
                kind: FieldDeltaKind::Added,
            });
        }
    }

    // 4. Relationships by (pred_code, succ_code, relationship_type)
    let rel_key = |d: &Dependency, map: &BTreeMap<&ActivityId, &str>| -> String {
        let p = map.get(&d.predecessor_activity_id).copied().unwrap_or("?");
        let s = map.get(&d.successor_activity_id).copied().unwrap_or("?");
        format!("{p}->{s}:{:?}", d.relationship_type)
    };
    let src_rels: BTreeMap<String, &Dependency> = source
        .dependencies
        .iter()
        .map(|d| (rel_key(d, &src_act_code_by_id), d))
        .collect();
    let tgt_rels: BTreeMap<String, &Dependency> = target
        .dependencies
        .iter()
        .map(|d| (rel_key(d, &tgt_act_code_by_id), d))
        .collect();

    for (k, sd) in &src_rels {
        match tgt_rels.get(k) {
            None => deltas.push(FieldDelta {
                entity_kind: "Relationship".to_string(),
                stable_key: k.clone(),
                field: "link".to_string(),
                source_value: Some(k.clone()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(td) => {
                push_delta(
                    &mut deltas,
                    "Relationship",
                    k,
                    "lag_seconds",
                    Some(sd.lag.ticks().to_string()),
                    Some(td.lag.ticks().to_string()),
                );
            }
        }
    }
    for k in tgt_rels.keys() {
        if !src_rels.contains_key(k) {
            deltas.push(FieldDelta {
                entity_kind: "Relationship".to_string(),
                stable_key: k.clone(),
                field: "link".to_string(),
                source_value: None,
                target_value: Some(k.clone()),
                kind: FieldDeltaKind::Added,
            });
        }
    }

    // 5. Constraints by (activity_code, constraint_type, strength)
    let cstr_key = |c: &ScheduleConstraint, map: &BTreeMap<&ActivityId, &str>| -> String {
        let scope_label = match &c.scope {
            ConstraintScope::Activity(aid) => map.get(aid).copied().unwrap_or("?").to_string(),
            ConstraintScope::Project(p) => format!("PROJECT:{}", p.as_str()),
        };
        format!("{scope_label}:{:?}:{:?}", c.constraint_type, c.strength)
    };
    let src_cstrs: BTreeMap<String, &ScheduleConstraint> = source
        .constraints
        .iter()
        .map(|c| (cstr_key(c, &src_act_code_by_id), c))
        .collect();
    let tgt_cstrs: BTreeMap<String, &ScheduleConstraint> = target
        .constraints
        .iter()
        .map(|c| (cstr_key(c, &tgt_act_code_by_id), c))
        .collect();
    for (k, sc) in &src_cstrs {
        match tgt_cstrs.get(k) {
            None => deltas.push(FieldDelta {
                entity_kind: "Constraint".to_string(),
                stable_key: k.clone(),
                field: "constraint".to_string(),
                source_value: Some(k.clone()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(tc) => {
                push_delta(
                    &mut deltas,
                    "Constraint",
                    k,
                    "constraint_date",
                    fmt_opt_dt(&sc.constraint_date),
                    fmt_opt_dt(&tc.constraint_date),
                );
            }
        }
    }

    // 6. Resources & Assignments by resource_code and (activity_code, resource_code)
    let src_res_code_by_id: BTreeMap<&ResourceId, &str> = source
        .resources
        .iter()
        .map(|r| (&r.resource_id, r.resource_code.as_str()))
        .collect();
    let tgt_res_code_by_id: BTreeMap<&ResourceId, &str> = target
        .resources
        .iter()
        .map(|r| (&r.resource_id, r.resource_code.as_str()))
        .collect();
    let src_res: BTreeMap<&str, &Resource> = source
        .resources
        .iter()
        .map(|r| (r.resource_code.as_str(), r))
        .collect();
    let tgt_res: BTreeMap<&str, &Resource> = target
        .resources
        .iter()
        .map(|r| (r.resource_code.as_str(), r))
        .collect();

    for (code, sr) in &src_res {
        match tgt_res.get(code) {
            None => deltas.push(FieldDelta {
                entity_kind: "Resource".to_string(),
                stable_key: (*code).to_string(),
                field: "resource_code".to_string(),
                source_value: Some((*code).to_string()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(tr) => {
                let s_pid = p6_ext_str(&sr.adapter_extensions, "p6_rsrc_id");
                let t_pid = p6_ext_str(&tr.adapter_extensions, "p6_rsrc_id");
                if s_pid != t_pid {
                    remaps.push(EntityIdentityRemap {
                        entity_kind: "Resource".to_string(),
                        stable_key: (*code).to_string(),
                        source_p6_id: s_pid,
                        reexported_p6_id: t_pid,
                    });
                }
                push_delta(
                    &mut deltas,
                    "Resource",
                    code,
                    "unit_cost",
                    Some(fmt_cost(&sr.unit_cost)),
                    Some(fmt_cost(&tr.unit_cost)),
                );
            }
        }
    }

    let asgn_key = |ra: &ResourceAssignment,
                    amap: &BTreeMap<&ActivityId, &str>,
                    rmap: &BTreeMap<&ResourceId, &str>|
     -> String {
        let a = amap.get(&ra.activity_id).copied().unwrap_or("?");
        let r = rmap.get(&ra.resource_id).copied().unwrap_or("?");
        format!("{a}@{r}")
    };
    let src_asgns: BTreeMap<String, &ResourceAssignment> = source
        .resource_assignments
        .iter()
        .map(|ra| (asgn_key(ra, &src_act_code_by_id, &src_res_code_by_id), ra))
        .collect();
    let tgt_asgns: BTreeMap<String, &ResourceAssignment> = target
        .resource_assignments
        .iter()
        .map(|ra| (asgn_key(ra, &tgt_act_code_by_id, &tgt_res_code_by_id), ra))
        .collect();

    for (k, sra) in &src_asgns {
        match tgt_asgns.get(k) {
            None => deltas.push(FieldDelta {
                entity_kind: "ResourceAssignment".to_string(),
                stable_key: k.clone(),
                field: "assignment".to_string(),
                source_value: Some(k.clone()),
                target_value: None,
                kind: FieldDeltaKind::Removed,
            }),
            Some(tra) => {
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "planned_quantity",
                    sra.planned_quantity.map(|d| d.to_string()),
                    tra.planned_quantity.map(|d| d.to_string()),
                );
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "actual_quantity",
                    sra.actual_quantity.map(|d| d.to_string()),
                    tra.actual_quantity.map(|d| d.to_string()),
                );
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "remaining_quantity",
                    sra.remaining_quantity.map(|d| d.to_string()),
                    tra.remaining_quantity.map(|d| d.to_string()),
                );
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "planned_cost",
                    Some(fmt_cost(&sra.planned_cost)),
                    Some(fmt_cost(&tra.planned_cost)),
                );
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "actual_cost",
                    Some(fmt_cost(&sra.actual_cost)),
                    Some(fmt_cost(&tra.actual_cost)),
                );
                push_delta(
                    &mut deltas,
                    "ResourceAssignment",
                    k,
                    "remaining_cost",
                    Some(fmt_cost(&sra.remaining_cost)),
                    Some(fmt_cost(&tra.remaining_cost)),
                );
            }
        }
    }

    // 7. Baseline evidence
    let s_bl = read_p6_extension_field::<PrimaveraBaselineSummary>(
        &source.adapter_extensions,
        EXT_BASELINE,
    )
    .ok()
    .flatten();
    let t_bl = read_p6_extension_field::<PrimaveraBaselineSummary>(
        &target.adapter_extensions,
        EXT_BASELINE,
    )
    .ok()
    .flatten();
    if s_bl != t_bl {
        push_delta(
            &mut deltas,
            "Baseline",
            "primary",
            "baseline_summary",
            s_bl.map(|b| b.short_name),
            t_bl.map(|b| b.short_name),
        );
    }

    let unexplained_loss_count = deltas
        .iter()
        .filter(|d| matches!(d.kind, FieldDeltaKind::Removed | FieldDeltaKind::Changed))
        .count();
    let unexpected_addition_count = deltas
        .iter()
        .filter(|d| d.kind == FieldDeltaKind::Added)
        .count();

    let (before_schedule_deltas, after_schedule_deltas) = match phase {
        HostRoundTripPhase::AfterScheduleParity => (Vec::new(), deltas),
        HostRoundTripPhase::BaselineP6ToP6
        | HostRoundTripPhase::BeforeScheduleFidelity
        | HostRoundTripPhase::UpdateExistingIsolation => (deltas, Vec::new()),
    };

    HostRoundTripComparisonReport {
        phase,
        identity_remaps: remaps,
        before_schedule_deltas,
        after_schedule_deltas,
        unrelated_project_leaks: Vec::new(),
        shared_dictionary_mutations: Vec::new(),
        unexplained_loss_count,
        unexpected_addition_count,
        passed: unexplained_loss_count == 0 && unexpected_addition_count == 0,
    }
}

/// Verifies that an isolated `UpdateExistingProject` operation on `target_proj_id`
/// did not add, remove, or mutate unrelated `PROJECT` rows, unrelated `TASK` rows,
/// or shared dictionary entries (`CURRTYPE`, `UMEASURE`).
pub fn check_update_existing_isolation(
    before_doc: &XerDocument,
    after_doc: &XerDocument,
    target_proj_id: &str,
) -> Vec<FieldDelta> {
    let mut leaks = Vec::new();

    // 1. Unrelated PROJECT rows
    let before_projs: BTreeMap<String, BTreeMap<String, String>> = before_doc
        .table("PROJECT")
        .map(|t| {
            t.rows
                .iter()
                .filter_map(|r| {
                    let pid = r.get_non_empty("proj_id")?;
                    if pid == target_proj_id {
                        return None;
                    }
                    Some((pid.to_string(), r.fields_by_name.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let after_projs: BTreeMap<String, BTreeMap<String, String>> = after_doc
        .table("PROJECT")
        .map(|t| {
            t.rows
                .iter()
                .filter_map(|r| {
                    let pid = r.get_non_empty("proj_id")?;
                    if pid == target_proj_id {
                        return None;
                    }
                    Some((pid.to_string(), r.fields_by_name.clone()))
                })
                .collect()
        })
        .unwrap_or_default();

    let all_pids: BTreeSet<&String> = before_projs.keys().chain(after_projs.keys()).collect();
    for pid in all_pids {
        if before_projs.get(pid) != after_projs.get(pid) {
            push_delta(
                &mut leaks,
                "UnrelatedProject",
                pid,
                "row",
                before_projs.get(pid).map(|v| format!("{v:?}")),
                after_projs.get(pid).map(|v| format!("{v:?}")),
            );
        }
    }

    // 2. Unrelated TASK rows
    let collect_unrelated_tasks = |doc: &XerDocument| -> BTreeMap<String, String> {
        doc.table("TASK")
            .map(|t| {
                t.rows
                    .iter()
                    .filter_map(|r| {
                        let pid = r.get_non_empty("proj_id")?;
                        if pid == target_proj_id {
                            return None;
                        }
                        let tid = r.get_non_empty("task_id")?;
                        Some((format!("{pid}:{tid}"), format!("{:?}", r.fields_by_name)))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let b_tasks = collect_unrelated_tasks(before_doc);
    let a_tasks = collect_unrelated_tasks(after_doc);
    let all_tids: BTreeSet<&String> = b_tasks.keys().chain(a_tasks.keys()).collect();
    for tid in all_tids {
        if b_tasks.get(tid) != a_tasks.get(tid) {
            push_delta(
                &mut leaks,
                "UnrelatedTask",
                tid,
                "row",
                b_tasks.get(tid).cloned(),
                a_tasks.get(tid).cloned(),
            );
        }
    }

    // 3. Shared dictionaries: CURRTYPE, UMEASURE
    for dict in ["CURRTYPE", "UMEASURE"] {
        let b_rows = before_doc
            .table(dict)
            .map(|t| format!("{:?}", t.rows))
            .unwrap_or_default();
        let a_rows = after_doc
            .table(dict)
            .map(|t| format!("{:?}", t.rows))
            .unwrap_or_default();
        if b_rows != a_rows {
            leaks.push(FieldDelta {
                entity_kind: "SharedDictionary".to_string(),
                stable_key: dict.to_string(),
                field: "table_rows".to_string(),
                source_value: Some(b_rows),
                target_value: Some(a_rows),
                kind: FieldDeltaKind::Changed,
            });
        }
    }

    leaks
}

fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> ScheduleDateTime {
    let nd = NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let nt = NaiveTime::from_hms_opt(h, min, 0).unwrap();
    ScheduleDateTime::LocalDateTime {
        date_time: LocalCalendarDateTime(nd.and_time(nt)),
        time_zone: Some(TimeZoneId::utc()),
    }
}

fn tod(h: u8, m: u8) -> TimeOfDay {
    TimeOfDay::new(h, m, 0).unwrap()
}

/// Builds the two sanitized, disposable P6-H1 operator test schedules:
/// 1. `P6H1-TR-01`: Turkish CP1254 label preservation test project.
/// 2. `P6H1-PROG-01`: Progressed resource- and cost-loaded schedule with actuals and constraints.
pub fn build_p6_h1_operator_handoff_cases() -> Vec<ScheduleModel> {
    // Case 1: Turkish CP1254 project
    let tr_pid = ProjectId::new("P6H1-TR-01").unwrap();
    let tr_cal_id = CalendarId::new("CAL-TR-5D").unwrap();
    let tr_wbs_id = WbsId::new("WBS-TR-01").unwrap();
    let tr_curr = CurrencyCode::new("TRY").unwrap();

    let mut tr_model = ScheduleModel::new(Project {
        project_id: tr_pid.clone(),
        project_code: "P6H1-TR-01".to_string(),
        name: "Şantiye İlerleme Kontrolü — Ağaç İşleri".to_string(),
        description: None,
        project_start: Some(dt(2026, 9, 1, 8, 0)),
        planned_project_finish: Some(dt(2026, 9, 4, 17, 0)),
        data_date: Some(dt(2026, 9, 1, 8, 0)),
        default_calendar_id: Some(tr_cal_id.clone()),
        base_currency: tr_curr,
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    });
    tr_model.calendars = vec![Calendar {
        calendar_id: tr_cal_id.clone(),
        project_id: tr_pid.clone(),
        name: "İstanbul 5 Gün 8 Saat".to_string(),
        calendar_type: CalendarType::Project,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![
            WorkingInterval::new(tod(8, 0), tod(12, 0)),
            WorkingInterval::new(tod(13, 0), tod(17, 0)),
        ]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    }];
    tr_model.wbs = vec![WbsElement {
        wbs_id: tr_wbs_id.clone(),
        project_id: tr_pid.clone(),
        wbs_code: "TR-KABA".to_string(),
        name: "Kaba İnşaat — Çatı & Döşeme".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    let unknown_cost = || CostAmount::unknown_with_reason("Unpriced Turkish label test");
    let tr_a1 = ActivityId::new("TR-A10").unwrap();
    let tr_a2 = ActivityId::new("TR-A20").unwrap();
    tr_model.activities = vec![
        Activity {
            activity_id: tr_a1.clone(),
            project_id: tr_pid.clone(),
            wbs_id: Some(tr_wbs_id.clone()),
            activity_code: "TR-10".to_string(),
            name: "Temel Kazısı ve İksa — İıŞşĞğÇçÖöÜü".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: Some(dt(2026, 9, 1, 8, 0)),
            planned_finish: Some(dt(2026, 9, 2, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(tr_cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: tr_a2.clone(),
            project_id: tr_pid.clone(),
            wbs_id: Some(tr_wbs_id),
            activity_code: "TR-20".to_string(),
            name: "Ön Germeli Kiriş Montajı".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: Some(dt(2026, 9, 3, 8, 0)),
            planned_finish: Some(dt(2026, 9, 4, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(tr_cal_id),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    tr_model.dependencies = vec![Dependency {
        dependency_id: DependencyId::new("TR-DEP-1").unwrap(),
        project_id: tr_pid,
        predecessor_activity_id: tr_a1,
        successor_activity_id: tr_a2,
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: BTreeMap::new(),
    }];
    tr_model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let tr_sha = tr_model.canonical_sha256().unwrap();
    tr_model.revision.model_sha256 = Some(tr_sha);

    // Case 2: Progressed resource- and cost-loaded project
    let pr_pid = ProjectId::new("P6H1-PROG-01").unwrap();
    let pr_cal_id = CalendarId::new("CAL-PR-5D").unwrap();
    let pr_wbs_id = WbsId::new("WBS-PR-01").unwrap();
    let pr_curr = CurrencyCode::new("USD").unwrap();
    let pr_acct_id = CostAccountId::new("CA-CIV").unwrap();
    let pr_rsrc_id = ResourceId::new("RES-CREW").unwrap();

    let mut pr_model = ScheduleModel::new(Project {
        project_id: pr_pid.clone(),
        project_code: "P6H1-PROG-01".to_string(),
        name: "Progressed Resource & Cost Baseline Case".to_string(),
        description: None,
        project_start: Some(dt(2026, 9, 1, 8, 0)),
        planned_project_finish: Some(dt(2026, 9, 8, 17, 0)),
        data_date: Some(dt(2026, 9, 3, 8, 0)),
        default_calendar_id: Some(pr_cal_id.clone()),
        base_currency: pr_curr.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    });
    pr_model.calendars = vec![Calendar {
        calendar_id: pr_cal_id.clone(),
        project_id: pr_pid.clone(),
        name: "Standard 5d 8h".to_string(),
        calendar_type: CalendarType::Project,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            tod(8, 0),
            tod(17, 0),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    }];
    pr_model.wbs = vec![WbsElement {
        wbs_id: pr_wbs_id.clone(),
        project_id: pr_pid.clone(),
        wbs_code: "CIV".to_string(),
        name: "Civil Foundation Works".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    pr_model.cost_accounts = vec![CostAccount {
        cost_account_id: pr_acct_id.clone(),
        project_id: pr_pid.clone(),
        account_code: "03-CONC".to_string(),
        name: "Structural Concrete".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    pr_model.resources = vec![Resource {
        resource_id: pr_rsrc_id.clone(),
        project_id: pr_pid.clone(),
        resource_code: "CREW-CONC".to_string(),
        name: "Concrete Crew".to_string(),
        description: None,
        resource_type: ResourceType::Labor,
        unit_of_measure: ResourceUnit::Hours,
        default_calendar_id: Some(pr_cal_id.clone()),
        default_currency: Some(pr_curr.clone()),
        unit_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(75), pr_curr.clone())),
        adapter_extensions: BTreeMap::new(),
    }];

    let pr_a1 = ActivityId::new("PR-A10").unwrap();
    let pr_a2 = ActivityId::new("PR-A20").unwrap();
    let pr_a3 = ActivityId::new("PR-M99").unwrap();
    pr_model.activities = vec![
        Activity {
            activity_id: pr_a1.clone(),
            project_id: pr_pid.clone(),
            wbs_id: Some(pr_wbs_id.clone()),
            activity_code: "PR-10".to_string(),
            name: "Footing Excavation (Completed)".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::Completed,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            actual_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            percent_complete: None,
            planned_start: Some(dt(2026, 9, 1, 8, 0)),
            planned_finish: Some(dt(2026, 9, 2, 17, 0)),
            actual_start: Some(dt(2026, 9, 1, 8, 0)),
            actual_finish: Some(dt(2026, 9, 2, 17, 0)),
            calendar_id: Some(pr_cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: Some(pr_acct_id.clone()),
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: pr_a2.clone(),
            project_id: pr_pid.clone(),
            wbs_id: Some(pr_wbs_id.clone()),
            activity_code: "PR-20".to_string(),
            name: "Rebar & Formwork (In Progress)".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::InProgress,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(24).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: Some(ScheduleDuration::from_hours(8).unwrap()),
            percent_complete: None,
            planned_start: Some(dt(2026, 9, 2, 8, 0)),
            planned_finish: Some(dt(2026, 9, 4, 17, 0)),
            actual_start: Some(dt(2026, 9, 2, 8, 0)),
            actual_finish: None,
            calendar_id: Some(pr_cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: Some(pr_acct_id.clone()),
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: pr_a3.clone(),
            project_id: pr_pid.clone(),
            wbs_id: Some(pr_wbs_id),
            activity_code: "PR-M99".to_string(),
            name: "Pour Release Milestone".to_string(),
            description: None,
            activity_type: ActivityType::FinishMilestone,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_seconds(0).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: None,
            planned_finish: Some(dt(2026, 9, 8, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(pr_cal_id),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    pr_model.dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("PR-D1").unwrap(),
            project_id: pr_pid.clone(),
            predecessor_activity_id: pr_a1,
            successor_activity_id: pr_a2.clone(),
            relationship_type: RelationshipType::Ss,
            lag: SignedDuration::from_hours(8).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("PR-D2").unwrap(),
            project_id: pr_pid.clone(),
            predecessor_activity_id: pr_a2.clone(),
            successor_activity_id: pr_a3.clone(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    pr_model.constraints = vec![ScheduleConstraint {
        constraint_id: ConstraintId::new("PR-C1").unwrap(),
        project_id: pr_pid.clone(),
        scope: ConstraintScope::Activity(pr_a3),
        constraint_type: ConstraintType::FinishOnOrBefore,
        strength: ConstraintStrength::PreferredTarget,
        constraint_date: Some(dt(2026, 9, 8, 17, 0)),
        description: None,
        source: Some("contract".to_string()),
        metadata: BTreeMap::new(),
    }];
    pr_model.resource_assignments = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("PR-RA1").unwrap(),
        project_id: pr_pid,
        activity_id: pr_a2,
        resource_id: pr_rsrc_id,
        cost_account_id: Some(pr_acct_id),
        unit_of_measure: ResourceUnit::Hours,
        planned_quantity: Some(ExactDecimal::from_i64(24)),
        actual_quantity: Some(ExactDecimal::from_i64(8)),
        remaining_quantity: Some(ExactDecimal::from_i64(16)),
        planned_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1800), pr_curr.clone())),
        actual_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(600), pr_curr.clone())),
        remaining_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1200), pr_curr)),
        adapter_extensions: BTreeMap::new(),
    }];
    pr_model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let pr_sha = pr_model.canonical_sha256().unwrap();
    pr_model.revision.model_sha256 = Some(pr_sha);

    vec![tr_model, pr_model]
}
