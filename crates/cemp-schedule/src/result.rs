//! Canonical data structures for deterministic CPM calculation results (computed in M7.2).
//!
//! No CPM Forward Pass, Backward Pass, float, or critical-path calculation logic
//! is implemented in M7.1. These types represent and preserve future calculation outputs
//! using the canonical integer tick representation and explicit source-revision binding.

use crate::ids::{ActivityId, CriticalPathId, ProjectId};
use crate::time::{ScheduleDuration, ScheduleTickInstant, SignedDuration, TimestampUtc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Per-activity deterministic CPM output values in canonical integer ticks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CpmActivityResult {
    pub activity_id: ActivityId,
    pub early_start: ScheduleTickInstant,
    pub early_finish: ScheduleTickInstant,
    pub late_start: ScheduleTickInstant,
    pub late_finish: ScheduleTickInstant,
    pub total_float: SignedDuration,
    pub free_float: SignedDuration,
    pub is_critical: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub critical_path_ids: Vec<CriticalPathId>,
}

/// Ordered sequence of activities forming one critical path chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CriticalPathSummary {
    pub critical_path_id: CriticalPathId,
    pub activity_ids: Vec<ActivityId>,
    pub total_duration: ScheduleDuration,
    pub total_float: SignedDuration,
}

/// Provenance and configuration parameters of a CPM calculation run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CpmCalculationMetadata {
    pub engine_name: String,
    pub engine_version: String,
    pub tick_resolution_seconds: u32,
    pub critical_float_threshold: SignedDuration,
    pub calculated_at: TimestampUtc,
    pub calculated_project_start: ScheduleTickInstant,
    pub calculated_project_finish: ScheduleTickInstant,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Complete CPM result bundle bound to an exact source schedule revision and hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleCalculationResult {
    pub schema_version: String,
    pub project_id: ProjectId,
    pub source_schedule_revision: u64,
    pub source_model_sha256: String,
    pub metadata: CpmCalculationMetadata,
    pub activity_results: BTreeMap<ActivityId, CpmActivityResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub critical_paths: Vec<CriticalPathSummary>,
}
