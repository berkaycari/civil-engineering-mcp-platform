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
//! - Provides the deterministic M7.2 calendar engine, DAG topological analysis,
//!   constraint resolution, and CPM scheduling engine.
//! - Does **not** implement cash-flow distribution (M7.3), PDF extraction/review
//!   workflows (M7.4), or Primavera XER/PMXML I/O (M7.5–M7.6).

pub mod activity;
pub mod analysis;
pub mod calendar;
pub mod calendar_engine;
pub mod constraints;
pub mod constraints_engine;
pub mod cost;
pub mod cpm;
pub mod dependency;
pub mod graph;
pub mod ids;
pub mod project;
pub mod resource;
pub mod result;
pub mod schema;
pub mod time;
pub mod validation;
pub mod wbs;

pub use activity::{Activity, ActivityStatus, ActivityType, PercentComplete, PercentCompleteType};
pub use analysis::{
    calculate_schedule, calculate_schedule_with_config, compute_canonical_result_sha256,
    CalculationDiagnostic, DiagnosticSeverity, ScheduleCalculationOutput, ScheduleEngine,
    ScheduleEngineError,
};
pub use calendar::{
    Calendar, CalendarException, CalendarExceptionKind, CalendarType, DaySchedule,
    HolidayDefinition, Weekday, WorkingInterval, WorkingWeek,
};
pub use calendar_engine::{
    resolve_project_datetime, CalendarEngineError, CalendarRegistry, CompiledCalendar,
    CompiledTimeZone, DateResolutionRole, ResolvedLagCalendar, MAX_CALENDAR_SEARCH_DAYS,
};
pub use constraints::{ConstraintScope, ConstraintStrength, ConstraintType, ScheduleConstraint};
pub use constraints_engine::{
    collect_preferred_deviations, resolve_constraints, ActivityConstraintEnvelope,
    ConstraintDeviation, ConstraintError, ProjectConstraintEnvelope, ResolvedConstraints,
};
pub use cost::{
    CostAccount, CostAmount, CostError, CurrencyCode, ExactDecimal, ExchangeRateRecord, Money,
    MAX_DECIMAL_SCALE,
};
pub use cpm::{
    compute_input_model_sha256, run_cpm, CpmComputation, CpmConfig, CpmError,
    DEFAULT_MAX_CRITICAL_PATHS,
};
pub use dependency::{Dependency, LagCalendarBasis, RelationshipType};
pub use graph::{DagEdge, GraphError, ScheduleDag};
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
