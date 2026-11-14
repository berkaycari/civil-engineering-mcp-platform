//! Vendor-neutral structured extraction contract (`cemp.schedule.extraction_batch.v1`).
//!
//! Represents untrusted proposals submitted by an LLM or external document reader
//! together with field-level source provenance, ambiguity/conflict markers, and
//! deterministic canonical hashing. Extraction batches deliberately exclude any
//! review or approval flags (`#[serde(deny_unknown_fields)]`) so an LLM payload
//! can never self-approve or bypass [`crate::human_review::HumanReviewRecord`].

use crate::activity::{ActivityStatus, ActivityType, PercentComplete, PercentCompleteType};
use crate::calendar::{CalendarException, CalendarType, HolidayDefinition, WorkingWeek};
use crate::constraints::{ConstraintStrength, ConstraintType};
use crate::cost::{CostAmount, CurrencyCode, ExactDecimal, ExchangeRateRecord};
use crate::dependency::{LagCalendarBasis, RelationshipType};
use crate::extraction_provenance::{
    EvidenceReference, ExtractionLimits, ExtractionProvenanceError, SourceDocumentDescriptor,
};
use crate::ids::{
    ActivityId, CalendarId, ConstraintId, CostAccountId, DependencyId, ExtractionId,
    ExtractionItemId, ProjectId, ResourceAssignmentId, ResourceId, WbsId,
};
use crate::project::ScheduleMode;
use crate::resource::{ResourceType, ResourceUnit};
use crate::schema::ExtensionMap;
use crate::time::{
    DurationUnit, ScheduleDateTime, ScheduleDuration, SignedDuration, TimeZoneId, TimestampUtc,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Current canonical schema version for [`ExtractionBatch`].
pub const EXTRACTION_BATCH_SCHEMA_VERSION: &str = "cemp.schedule.extraction_batch.v1";

/// Maximum auxiliary confidence value in integer basis points (`10000` = `100.00%`).
pub const MAX_CONFIDENCE_BPS: u16 = 10_000;

/// Errors arising when parsing, hashing, or structurally inspecting an extraction batch.
#[derive(Error, Debug)]
pub enum ExtractionError {
    #[error("Malformed extraction JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Extraction JSON depth {depth} exceeds configured limit {max_depth}")]
    JsonDepthExceeded { depth: usize, max_depth: usize },
    #[error("Missing required top-level field 'schema_version'")]
    MissingSchemaVersion,
    #[error("Unsupported extraction schema_version '{found}'; expected '{expected}'")]
    UnsupportedSchemaVersion { found: String, expected: String },
    #[error("Collection '{collection}' length {count} exceeds configured limit {max}")]
    LimitExceeded {
        collection: String,
        count: usize,
        max: usize,
    },
    #[error("Provenance error: {0}")]
    Provenance(#[from] ExtractionProvenanceError),
    #[error("Invalid proposed duration: {0}")]
    InvalidDuration(String),
}

/// Authoritative epistemic classification for every extracted field.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionStatus {
    /// Value was read verbatim from clear document evidence.
    Explicit,
    /// Value was inferred or interpreted by the extractor and requires human confirmation.
    Inferred,
    /// Source document supports multiple plausible values.
    Ambiguous,
    /// Text/scan/cell was illegible or damaged and cannot be trusted without human input.
    Illegible,
    /// Expected information is absent from the source document.
    Missing,
    /// Multiple locations or documents disagree on the value.
    Conflicting,
    /// Value was explicitly supplied by the user outside the document.
    UserProvided,
    /// Initial uncertainty was resolved through a recorded human review decision.
    ResolvedByHuman,
}

impl ExtractionStatus {
    /// Returns `true` when this status blocks unattended schedule commitment or export.
    pub const fn requires_human_resolution(self) -> bool {
        matches!(
            self,
            Self::Inferred | Self::Ambiguous | Self::Illegible | Self::Missing | Self::Conflicting
        )
    }

    /// Returns `true` when the field was directly observed or explicitly verified.
    pub const fn is_resolved_state(self) -> bool {
        matches!(
            self,
            Self::Explicit | Self::UserProvided | Self::ResolvedByHuman
        )
    }
}

/// Candidate alternative recorded when a field is ambiguous or conflicting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionAlternative<T> {
    pub value: T,
    #[serde(default)]
    pub evidence: Vec<EvidenceReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// Auxiliary integer basis-points confidence (`0..=10000`), never used as authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_bps: Option<u16>,
}

/// Typed extracted field carrying provenance, epistemic status, and alternatives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct ExtractedField<T> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<T>,
    pub status: ExtractionStatus,
    #[serde(default)]
    pub evidence: Vec<EvidenceReference>,
    #[serde(default)]
    pub alternatives: Vec<ExtractionAlternative<T>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Auxiliary integer basis-points confidence (`0..=10000`), never used as authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_bps: Option<u16>,
}

impl<T> ExtractedField<T> {
    /// Constructs an explicitly cited field observed in source evidence.
    pub fn explicit(value: T, evidence: Vec<EvidenceReference>) -> Self {
        Self {
            value: Some(value),
            status: ExtractionStatus::Explicit,
            evidence,
            alternatives: Vec::new(),
            notes: None,
            confidence_bps: None,
        }
    }

    /// Constructs an inferred field that must be surfaced for human review.
    pub fn inferred(value: T, evidence: Vec<EvidenceReference>, notes: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            status: ExtractionStatus::Inferred,
            evidence,
            alternatives: Vec::new(),
            notes: Some(notes.into()),
            confidence_bps: None,
        }
    }

    /// Constructs an ambiguous field listing concrete candidate alternatives.
    pub fn ambiguous(
        proposed: Option<T>,
        alternatives: Vec<ExtractionAlternative<T>>,
        evidence: Vec<EvidenceReference>,
        notes: impl Into<String>,
    ) -> Self {
        Self {
            value: proposed,
            status: ExtractionStatus::Ambiguous,
            evidence,
            alternatives,
            notes: Some(notes.into()),
            confidence_bps: None,
        }
    }

    /// Constructs an illegible field with no fabricated replacement value.
    pub fn illegible(evidence: Vec<EvidenceReference>, notes: impl Into<String>) -> Self {
        Self {
            value: None,
            status: ExtractionStatus::Illegible,
            evidence,
            alternatives: Vec::new(),
            notes: Some(notes.into()),
            confidence_bps: None,
        }
    }

    /// Constructs a missing field without guessing or defaulting a value.
    pub fn missing(notes: impl Into<String>) -> Self {
        Self {
            value: None,
            status: ExtractionStatus::Missing,
            evidence: Vec::new(),
            alternatives: Vec::new(),
            notes: Some(notes.into()),
            confidence_bps: None,
        }
    }

    /// Constructs a conflicting field preserving each competing alternative and citation.
    pub fn conflicting(
        alternatives: Vec<ExtractionAlternative<T>>,
        evidence: Vec<EvidenceReference>,
        notes: impl Into<String>,
    ) -> Self {
        Self {
            value: None,
            status: ExtractionStatus::Conflicting,
            evidence,
            alternatives,
            notes: Some(notes.into()),
            confidence_bps: None,
        }
    }

    /// Constructs a field supplied directly by the user rather than extracted from PDF bytes.
    pub fn user_provided(
        value: T,
        evidence: Vec<EvidenceReference>,
        notes: Option<String>,
    ) -> Self {
        Self {
            value: Some(value),
            status: ExtractionStatus::UserProvided,
            evidence,
            alternatives: Vec::new(),
            notes,
            confidence_bps: None,
        }
    }

    /// Attaches auxiliary integer basis-points confidence (`0..=10000`).
    pub fn with_confidence_bps(mut self, confidence_bps: u16) -> Self {
        self.confidence_bps = Some(confidence_bps);
        self
    }

    /// Canonicalizes ordering inside evidence/note collections without losing meaning.
    pub fn canonicalized_refs(&mut self) {
        self.evidence.sort();
    }
}

/// Extracted non-negative or signed duration paired with its explicit source unit.
///
/// Stored with [`ExactDecimal`] + [`DurationUnit`] so source notation such as `"5 days"`
/// or `"40 hours"` stays traceable prior to deterministic M7.1 integer-second conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposedDuration {
    pub value: ExactDecimal,
    pub unit: DurationUnit,
}

impl ProposedDuration {
    /// Constructs a proposed duration with explicit decimal value and unit.
    pub fn new(value: ExactDecimal, unit: DurationUnit) -> Self {
        Self { value, unit }
    }

    /// Converts strictly to canonical [`ScheduleDuration`] when `value` is non-negative and
    /// maps to an exact whole number of seconds (never truncating or rounding silently).
    pub fn to_schedule_duration(&self) -> Result<ScheduleDuration, ExtractionError> {
        let signed = self.to_signed_duration()?;
        ScheduleDuration::from_seconds(signed.ticks())
            .map_err(|e| ExtractionError::InvalidDuration(e.to_string()))
    }

    /// Converts strictly to canonical [`SignedDuration`] when the unit product is an exact
    /// whole number of seconds (never truncating fractional seconds silently).
    pub fn to_signed_duration(&self) -> Result<SignedDuration, ExtractionError> {
        let unit_seconds: i64 = match self.unit {
            DurationUnit::Seconds => 1,
            DurationUnit::Minutes => 60,
            DurationUnit::Hours => 3_600,
            DurationUnit::CalendarDays24h => 86_400,
            DurationUnit::ExplicitWorkdays {
                minutes_per_workday,
            } => {
                if minutes_per_workday == 0 || minutes_per_workday > 1_440 {
                    return Err(ExtractionError::InvalidDuration(format!(
                        "ExplicitWorkdays minutes_per_workday {minutes_per_workday} must be in 1..=1440"
                    )));
                }
                i64::from(minutes_per_workday) * 60
            }
        };
        let total_seconds = self
            .value
            .checked_mul(ExactDecimal::from_i64(unit_seconds))
            .map_err(|e| ExtractionError::InvalidDuration(e.to_string()))?
            .normalized();
        if total_seconds.scale() != 0 {
            return Err(ExtractionError::InvalidDuration(format!(
                "Proposed duration '{} {:?}' yields non-integer seconds ({})",
                self.value, self.unit, total_seconds
            )));
        }
        let secs = i64::try_from(total_seconds.mantissa()).map_err(|_| {
            ExtractionError::InvalidDuration(format!(
                "Proposed duration '{} {:?}' exceeds i64 second bounds",
                self.value, self.unit
            ))
        })?;
        Ok(SignedDuration::from_seconds(secs))
    }
}

/// Extracted monetary amount + currency prior to converting into strict canonical `CostAmount`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposedMoney {
    pub amount: ExactDecimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<CurrencyCode>,
}

impl ProposedMoney {
    /// Creates a money proposal with an explicit currency.
    pub fn known(amount: ExactDecimal, currency: CurrencyCode) -> Self {
        Self {
            amount,
            currency: Some(currency),
        }
    }

    /// Creates a money proposal missing its currency (must fail unattended export).
    pub fn missing_currency(amount: ExactDecimal) -> Self {
        Self {
            amount,
            currency: None,
        }
    }
}

/// Untrusted external CPM/date/float figures quoted from a source document.
///
/// Preserved solely as audit reference notes (`SourceProvenance::external_reference_notes`),
/// never mapped into [`crate::result::ScheduleCalculationResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExternalCpmReferenceNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_code: Option<String>,
    pub metric_name: String,
    pub reported_text: String,
    #[serde(default)]
    pub evidence: Vec<EvidenceReference>,
}

/// Extracted project-level metadata proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedProjectDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_project_id: Option<ProjectId>,
    pub project_code: ExtractedField<String>,
    pub name: ExtractedField<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<ExtractedField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_start: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_project_finish: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_calendar_item_id: Option<ExtractedField<ExtractionItemId>>,
    pub base_currency: ExtractedField<CurrencyCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<ExtractedField<TimeZoneId>>,
    pub schedule_mode: ExtractedField<ScheduleMode>,
    #[serde(default)]
    pub exchange_rates: Vec<ExtractedField<ExchangeRateRecord>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted hierarchical WBS node proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedWbsDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_wbs_id: Option<WbsId>,
    pub wbs_code: ExtractedField<String>,
    pub name: ExtractedField<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_wbs_item_id: Option<ExtractedField<ExtractionItemId>>,
    pub display_order: ExtractedField<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<ExtractedField<String>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted calendar proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedCalendarDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_calendar_id: Option<CalendarId>,
    pub name: ExtractedField<String>,
    pub calendar_type: ExtractedField<CalendarType>,
    pub time_zone: ExtractedField<TimeZoneId>,
    pub default_working_week: ExtractedField<WorkingWeek>,
    #[serde(default)]
    pub holidays: Vec<ExtractedField<HolidayDefinition>>,
    #[serde(default)]
    pub exceptions: Vec<ExtractedField<CalendarException>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted activity proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedActivityDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_activity_id: Option<ActivityId>,
    pub activity_code: ExtractedField<String>,
    pub name: ExtractedField<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<ExtractedField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_item_id: Option<ExtractedField<ExtractionItemId>>,
    pub activity_type: ExtractedField<ActivityType>,
    pub original_duration: ExtractedField<ProposedDuration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_duration: Option<ExtractedField<ProposedDuration>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_duration: Option<ExtractedField<ProposedDuration>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_start: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_finish: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_complete: Option<ExtractedField<PercentComplete>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_complete_type: Option<ExtractedField<PercentCompleteType>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budgeted_cost: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_cost: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_cost: Option<ExtractedField<ProposedMoney>>,
    pub status: ExtractedField<ActivityStatus>,
    #[serde(default)]
    pub external_cpm_notes: Vec<ExternalCpmReferenceNote>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted logical dependency proposal between extracted activities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedDependencyDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_dependency_id: Option<DependencyId>,
    pub predecessor_activity_item_id: ExtractedField<ExtractionItemId>,
    pub successor_activity_item_id: ExtractedField<ExtractionItemId>,
    pub relationship_type: ExtractedField<RelationshipType>,
    pub lag: ExtractedField<ProposedDuration>,
    pub lag_calendar_basis: ExtractedField<LagCalendarBasis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_explicit_calendar_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted resource definition proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedResourceDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_resource_id: Option<ResourceId>,
    pub resource_code: ExtractedField<String>,
    pub name: ExtractedField<String>,
    pub resource_type: ExtractedField<ResourceType>,
    pub unit_of_measure: ExtractedField<ResourceUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_cost_per_unit: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted resource assignment proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedResourceAssignmentDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_assignment_id: Option<ResourceAssignmentId>,
    pub activity_item_id: ExtractedField<ExtractionItemId>,
    pub resource_item_id: ExtractedField<ExtractionItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_item_id: Option<ExtractedField<ExtractionItemId>>,
    pub planned_quantity: ExtractedField<ExactDecimal>,
    pub unit_of_measure: ExtractedField<ResourceUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cost_override: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_quantity: Option<ExtractedField<ExactDecimal>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_quantity: Option<ExtractedField<ExactDecimal>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_cost: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_cost: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_cost: Option<ExtractedField<ProposedMoney>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted cost account proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedCostAccountDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_cost_account_id: Option<CostAccountId>,
    pub account_code: ExtractedField<String>,
    pub name: ExtractedField<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_cost_account_item_id: Option<ExtractedField<ExtractionItemId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<ExtractedField<String>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extracted constraint scope prior to canonical ID binding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExtractedConstraintScope {
    Activity,
    Project,
}

/// Extracted schedule constraint proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractedConstraintDraft {
    pub extraction_item_id: ExtractionItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_constraint_id: Option<ConstraintId>,
    pub scope: ExtractedField<ExtractedConstraintScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_item_id: Option<ExtractedField<ExtractionItemId>>,
    pub constraint_type: ExtractedField<ConstraintType>,
    pub strength: ExtractedField<ConstraintStrength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_date: Option<ExtractedField<ScheduleDateTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<ExtractedField<String>>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Extractor note or diagnostic surfaced independently from deterministic CEMP validation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionDiagnostic {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub evidence: Vec<EvidenceReference>,
}

/// Complete structured extraction payload submitted by an LLM or external document reader.
///
/// Security boundary: `ExtractionBatch` carries `#[serde(deny_unknown_fields)]` and has
/// no approval/review fields, ensuring self-approved LLM outputs are rejected on parse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionBatch {
    pub schema_version: String,
    pub extraction_id: ExtractionId,
    pub extractor_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extractor_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extracted_at: Option<TimestampUtc>,
    #[serde(default)]
    pub source_documents: Vec<SourceDocumentDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ExtractedProjectDraft>,
    #[serde(default)]
    pub wbs_elements: Vec<ExtractedWbsDraft>,
    #[serde(default)]
    pub calendars: Vec<ExtractedCalendarDraft>,
    #[serde(default)]
    pub resources: Vec<ExtractedResourceDraft>,
    #[serde(default)]
    pub cost_accounts: Vec<ExtractedCostAccountDraft>,
    #[serde(default)]
    pub activities: Vec<ExtractedActivityDraft>,
    #[serde(default)]
    pub dependencies: Vec<ExtractedDependencyDraft>,
    #[serde(default)]
    pub resource_assignments: Vec<ExtractedResourceAssignmentDraft>,
    #[serde(default)]
    pub constraints: Vec<ExtractedConstraintDraft>,
    #[serde(default)]
    pub external_cpm_notes: Vec<ExternalCpmReferenceNote>,
    #[serde(default)]
    pub extractor_diagnostics: Vec<ExtractionDiagnostic>,
}

impl ExtractionBatch {
    /// Parses untrusted extraction JSON strictly while enforcing depth bounds before decoding.
    pub fn from_json_str(raw: &str, limits: &ExtractionLimits) -> Result<Self, ExtractionError> {
        enforce_json_nesting_depth(raw, limits.max_json_depth)?;
        let header: serde_json::Value = serde_json::from_str(raw)?;
        let Some(version) = header.get("schema_version").and_then(|v| v.as_str()) else {
            return Err(ExtractionError::MissingSchemaVersion);
        };
        if version != EXTRACTION_BATCH_SCHEMA_VERSION {
            return Err(ExtractionError::UnsupportedSchemaVersion {
                found: version.to_string(),
                expected: EXTRACTION_BATCH_SCHEMA_VERSION.to_string(),
            });
        }
        let batch: Self = serde_json::from_value(header)?;
        batch.check_collection_limits(limits)?;
        Ok(batch)
    }

    /// Checks collection counts against [`ExtractionLimits`] before deeper inspection.
    pub fn check_collection_limits(
        &self,
        limits: &ExtractionLimits,
    ) -> Result<(), ExtractionError> {
        let checks = [
            (
                "source_documents",
                self.source_documents.len(),
                limits.max_source_documents,
            ),
            (
                "wbs_elements",
                self.wbs_elements.len(),
                limits.max_wbs_nodes,
            ),
            ("calendars", self.calendars.len(), limits.max_calendars),
            ("resources", self.resources.len(), limits.max_resources),
            (
                "cost_accounts",
                self.cost_accounts.len(),
                limits.max_cost_accounts,
            ),
            ("activities", self.activities.len(), limits.max_activities),
            (
                "dependencies",
                self.dependencies.len(),
                limits.max_dependencies,
            ),
            (
                "resource_assignments",
                self.resource_assignments.len(),
                limits.max_resource_assignments,
            ),
            (
                "constraints",
                self.constraints.len(),
                limits.max_constraints,
            ),
        ];
        for (collection, count, max) in checks {
            if count > max {
                return Err(ExtractionError::LimitExceeded {
                    collection: collection.to_string(),
                    count,
                    max,
                });
            }
        }
        Ok(())
    }

    /// Returns a canonically ordered copy of the extraction batch for deterministic hashing.
    pub fn canonicalized(&self) -> Self {
        let mut copy = self.clone();
        copy.source_documents
            .sort_by(|a, b| a.source_document_id.cmp(&b.source_document_id));
        copy.wbs_elements
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.calendars
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.resources
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.cost_accounts
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.activities
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.dependencies
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.resource_assignments
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.constraints
            .sort_by(|a, b| a.extraction_item_id.cmp(&b.extraction_item_id));
        copy.external_cpm_notes.sort_by(|a, b| {
            (&a.activity_code, &a.metric_name, &a.reported_text).cmp(&(
                &b.activity_code,
                &b.metric_name,
                &b.reported_text,
            ))
        });
        copy.extractor_diagnostics.sort();
        copy
    }

    /// Computes a deterministic SHA-256 over the canonicalized extraction batch
    /// (excluding wall-clock `extracted_at` metadata so identical extracted content hashes identically).
    pub fn canonical_sha256(&self) -> Result<String, ExtractionError> {
        let mut canonical = self.canonicalized();
        canonical.extracted_at = None;
        let bytes = serde_json::to_vec(&canonical)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }
}

/// Converts a [`ProposedMoney`] into a strict [`CostAmount`] when currency is present.
pub fn proposed_money_to_cost_amount(
    proposed: Option<&ExtractedField<ProposedMoney>>,
    unknown_reason: &str,
) -> CostAmount {
    match proposed.and_then(|f| f.value.as_ref()) {
        Some(m) => match &m.currency {
            Some(currency) => {
                CostAmount::known(crate::cost::Money::new(m.amount, currency.clone()))
            }
            None => CostAmount::unknown_with_reason(unknown_reason),
        },
        None => CostAmount::unknown_with_reason(unknown_reason),
    }
}

/// Linear scan verifying JSON nesting depth does not exceed `max_depth` prior to DOM parsing.
pub fn enforce_json_nesting_depth(raw: &str, max_depth: usize) -> Result<(), ExtractionError> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in raw.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth = depth.saturating_add(1);
                if depth > max_depth {
                    return Err(ExtractionError::JsonDepthExceeded { depth, max_depth });
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}
