//! # CEMP Schedule (`cemp-schedule`)
//!
//! Vendor-neutral canonical construction scheduling domain model for CEMP.
//!
//! This crate establishes the foundational types for projects, hierarchical WBS
//! elements, activities, logical dependencies, working calendars, resources,
//! resource assignments, exact decimal monetary costs, schedule constraints,
//! CPM result data structures, schema versioning, and structural validation.
//!
//! ## Architecture Boundaries (M7.1)
//!
//! - Completely decoupled from `cemp-structural` and `cemp-dask`.
//! - Zero dependency on the M8 Python Engineering Worker Runtime or external apps.
//! - Zero floating-point representation for durations or money.
//! - Does **not** implement CPM calculation (M7.2), cash-flow distribution (M7.3),
//!   PDF extraction/review workflows (M7.4), or Primavera XER/PMXML I/O (M7.5–M7.6).

pub mod activity;
pub mod calendar;
pub mod constraints;
pub mod cost;
pub mod dependency;
pub mod ids;
pub mod project;
pub mod resource;
pub mod result;
pub mod schema;
pub mod time;
pub mod validation;
pub mod wbs;

pub use activity::{Activity, ActivityStatus, ActivityType, PercentComplete, PercentCompleteType};
pub use calendar::{
    Calendar, CalendarException, CalendarExceptionKind, CalendarType, DaySchedule,
    HolidayDefinition, Weekday, WorkingInterval, WorkingWeek,
};
pub use constraints::{ConstraintScope, ConstraintStrength, ConstraintType, ScheduleConstraint};
pub use cost::{
    CostAccount, CostAmount, CostError, CurrencyCode, ExactDecimal, ExchangeRateRecord, Money,
    MAX_DECIMAL_SCALE,
};
pub use dependency::{Dependency, LagCalendarBasis, RelationshipType};
pub use ids::{
    ActivityId, CalendarId, ConstraintId, CostAccountId, CriticalPathId, DependencyId, ProjectId,
    ResourceAssignmentId, ResourceId, ScheduleIdError, WbsId, MAX_SCHEDULE_ID_LENGTH,
};
pub use project::{Project, ScheduleMode};
pub use resource::{Resource, ResourceAssignment, ResourceType, ResourceUnit};
pub use result::{
    CpmActivityResult, CpmCalculationMetadata, CriticalPathSummary, ScheduleCalculationResult,
};
pub use schema::{
    ArtifactProvenanceRef, CempRevisionBinding, ExtensionMap, ScheduleAuthorityStatus,
    ScheduleModel, ScheduleSchemaError, SourceProvenance,
    SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION, SCHEDULE_MODEL_SCHEMA_VERSION,
};
pub use time::{
    CalendarDate, DurationUnit, LocalCalendarDateTime, ScheduleDateTime, ScheduleDuration,
    ScheduleTickInstant, ScheduleTimeError, SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc,
    CANONICAL_TICK_SECONDS, SECONDS_PER_CALENDAR_DAY, SECONDS_PER_HOUR, SECONDS_PER_MINUTE,
};
pub use validation::{
    ScheduleEntityKind, ScheduleValidationError, ValidationIssue, ValidationReport,
    ValidationSeverity,
};
pub use wbs::WbsElement;
