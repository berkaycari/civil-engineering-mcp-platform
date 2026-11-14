//! Strongly typed entity identifiers for the canonical schedule domain.
//!
//! Each entity kind uses a distinct Rust newtype so accidental interchange
//! between entity identifiers (for example passing a [`WbsId`] where an
//! [`ActivityId`] is expected) fails to compile:
//!
//! ```compile_fail
//! use cemp_schedule::{ActivityId, WbsId};
//!
//! fn takes_activity(_id: ActivityId) {}
//! let wbs_id = WbsId::new("WBS-1").unwrap();
//! takes_activity(wbs_id);
//! ```

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;
use uuid::Uuid;

/// Maximum permitted length for a canonical schedule identifier.
pub const MAX_SCHEDULE_ID_LENGTH: usize = 128;

/// Error returned when constructing or validating a strongly typed schedule ID.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScheduleIdError {
    #[error("{kind} identifier cannot be empty or whitespace-only")]
    Empty { kind: &'static str },
    #[error("{kind} identifier '{value}' contains leading or trailing whitespace")]
    UntrimmedWhitespace { kind: &'static str, value: String },
    #[error("{kind} identifier '{value}' contains control or whitespace characters")]
    InvalidCharacters { kind: &'static str, value: String },
    #[error("{kind} identifier exceeds maximum length of {max} characters (got {len})")]
    TooLong {
        kind: &'static str,
        len: usize,
        max: usize,
    },
}

fn validate_id_str(kind: &'static str, raw: &str) -> Result<(), ScheduleIdError> {
    if raw.trim().is_empty() {
        return Err(ScheduleIdError::Empty { kind });
    }
    if raw != raw.trim() {
        return Err(ScheduleIdError::UntrimmedWhitespace {
            kind,
            value: raw.to_string(),
        });
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ScheduleIdError::InvalidCharacters {
            kind,
            value: raw.to_string(),
        });
    }
    let len = raw.chars().count();
    if len > MAX_SCHEDULE_ID_LENGTH {
        return Err(ScheduleIdError::TooLong {
            kind,
            len,
            max: MAX_SCHEDULE_ID_LENGTH,
        });
    }
    Ok(())
}

macro_rules! define_schedule_id {
    ($(#[$meta:meta])* $name:ident, $kind:literal, $prefix:literal) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
        )]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Entity kind label for diagnostics.
            pub const KIND: &'static str = $kind;
            /// Canonical prefix used when generating new identifiers.
            pub const PREFIX: &'static str = $prefix;

            /// Constructs a validated identifier from an explicit non-empty string.
            pub fn new(raw: impl Into<String>) -> Result<Self, ScheduleIdError> {
                let s = raw.into();
                validate_id_str(Self::KIND, &s)?;
                Ok(Self(s))
            }

            /// Generates a new globally unique identifier using UUID v4.
            pub fn generate() -> Self {
                Self::from_uuid(Uuid::new_v4())
            }

            /// Deterministically formats an identifier from a given UUID.
            pub fn from_uuid(id: Uuid) -> Self {
                Self(format!("{}-{}", Self::PREFIX, id))
            }

            /// Returns the underlying string slice.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Validates identifier syntax (useful after deserializing untrusted payloads).
            pub fn validate(&self) -> Result<(), ScheduleIdError> {
                validate_id_str(Self::KIND, &self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<&str> for $name {
            type Error = ScheduleIdError;

            fn try_from(value: &str) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl TryFrom<String> for $name {
            type Error = ScheduleIdError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }
    };
}

define_schedule_id!(
    /// Unique identifier for a canonical schedule project.
    ProjectId,
    "ProjectId",
    "PRJ"
);

define_schedule_id!(
    /// Unique identifier for a Work Breakdown Structure (WBS) node.
    WbsId,
    "WbsId",
    "WBS"
);

define_schedule_id!(
    /// Unique identifier for a schedule activity or milestone.
    ActivityId,
    "ActivityId",
    "ACT"
);

define_schedule_id!(
    /// Unique identifier for a logical dependency between two activities.
    DependencyId,
    "DependencyId",
    "DEP"
);

define_schedule_id!(
    /// Unique identifier for a working-time calendar definition.
    CalendarId,
    "CalendarId",
    "CAL"
);

define_schedule_id!(
    /// Unique identifier for a labor, equipment, material, or other resource.
    ResourceId,
    "ResourceId",
    "RES"
);

define_schedule_id!(
    /// Unique identifier for a resource assignment on an activity.
    ResourceAssignmentId,
    "ResourceAssignmentId",
    "ASN"
);

define_schedule_id!(
    /// Unique identifier for a project cost account.
    CostAccountId,
    "CostAccountId",
    "CST"
);

define_schedule_id!(
    /// Unique identifier for a schedule constraint.
    ConstraintId,
    "ConstraintId",
    "CON"
);

define_schedule_id!(
    /// Identifier for a critical path chain in CPM calculation results.
    CriticalPathId,
    "CriticalPathId",
    "CP"
);

define_schedule_id!(
    /// Identifier for a source document supplied for schedule extraction.
    SourceDocumentId,
    "SourceDocumentId",
    "DOC"
);

define_schedule_id!(
    /// Identifier for a structured PDF-to-schedule extraction batch.
    ExtractionId,
    "ExtractionId",
    "EXT"
);

define_schedule_id!(
    /// Extraction-local stable identifier for a proposed entity within an extraction batch.
    ExtractionItemId,
    "ExtractionItemId",
    "ITEM"
);

define_schedule_id!(
    /// Unique identifier for a human review and approval record.
    HumanReviewId,
    "HumanReviewId",
    "REV"
);

define_schedule_id!(
    /// Identifier or reference for the human reviewer recording a review decision.
    ReviewerId,
    "ReviewerId",
    "USR"
);
