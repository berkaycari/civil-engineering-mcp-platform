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
//! - Provides the deterministic M7.3 budget, resource costing, FX conversion,
//!   multi-level aggregation, and time-phased cash-flow / S-curve engine.
//! - Provides the M7.4 structured PDF-to-schedule extraction contract, cryptographic
//!   field-level provenance, human review/approval gates, and deterministic model
//!   draft materialization.
//! - Does **not** perform native PDF OCR or Primavera XER/PMXML I/O (M7.5–M7.6).

pub mod activity;
pub mod analysis;
pub mod authoring;
pub mod budget_engine;
pub mod calendar;
pub mod calendar_engine;
pub mod cash_flow;
pub mod constraints;
pub mod constraints_engine;
pub mod cost;
pub mod cost_aggregation;
pub mod cost_analysis;
pub mod cpm;
pub mod dependency;
pub mod earned_value;
pub mod extraction;
pub mod extraction_provenance;
pub mod extraction_validation;
pub mod financial_periods;
pub mod fx;
pub mod graph;
pub mod human_review;
pub mod ids;
pub mod import_draft;
pub mod p6_parity;
pub mod portfolio_governance;
pub mod project;
pub mod project_controls;
pub mod resource;
pub mod resource_controls;
pub mod resource_cost;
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
pub use authoring::{
    apply_bulk_authoring, apply_global_change, copy_wbs_subtree, create_project_from_template,
    preview_bulk_authoring, preview_global_change, preview_p6_xlsx_lane,
    preview_step_progress_impact, query_activities_paged, three_way_merge_reflection, ActivityNote,
    ActivityStep, AuthoringError, AuthoringModelState, BulkAuthoringOp, BulkAuthoringPreview,
    CodeScope, GlobalChangeAssignment, GlobalChangeCondition, GlobalChangePreview,
    GlobalChangeRule, MergeConflict, P6DurationType, P6XlsxLanePreview, P6XlsxRowAction,
    P6XlsxRowPreview, P6XlsxSubjectArea, ReflectionMergeResult, SanitizedProjectTemplate,
    ScheduleObjectPage, ScopedCodeEntry, StepProgressImpactPreview, StepTemplate,
    TemplateActivitySeed, TemplateDependencySeed, TypedUdfValue, UdfAssignment, WbsCopyOutcome,
    AUTHORING_SCHEMA_VERSION,
};
pub use budget_engine::{
    compose_activity_costs, ActivityCostBasis, ActivityCostComposition, BudgetDiagnostic,
    BudgetError, ComposedProjectCosts, ControlVsResourceVariance, ConvertedBucketTotal,
    CostBucketSummary, CostCompositionPolicy, UnknownCostRef,
};
pub use calendar::{
    Calendar, CalendarException, CalendarExceptionKind, CalendarType, DaySchedule,
    HolidayDefinition, Weekday, WorkingInterval, WorkingWeek,
};
pub use calendar_engine::{
    resolve_project_datetime, CalendarEngineError, CalendarRegistry, CompiledCalendar,
    CompiledTimeZone, DateResolutionRole, ResolvedLagCalendar, MAX_CALENDAR_SEARCH_DAYS,
};
pub use cash_flow::{
    compute_cash_flows, CashFlowActivityNotice, CashFlowConfig, CashFlowDiagnostics, CashFlowError,
    CashFlowGranularity, CashFlowPeriod, CashFlowPeriodEntry, CashFlowResult, CashFlowScenario,
    CostDistributionMethod, CumulativeCashFlowPoint,
};
pub use constraints::{ConstraintScope, ConstraintStrength, ConstraintType, ScheduleConstraint};
pub use constraints_engine::{
    collect_preferred_deviations, resolve_constraints, ActivityConstraintEnvelope,
    ConstraintDeviation, ConstraintError, ProjectConstraintEnvelope, ResolvedConstraints,
};
pub use cost::{
    CostAccount, CostAmount, CostError, CurrencyCode, ExactDecimal, ExchangeRateRecord, Money,
    RoundingMode, MAX_DECIMAL_SCALE,
};
pub use cost_aggregation::{
    aggregate_project_costs, BaseCurrencyConsolidation, BudgetReconciliationSummary,
    CostAggregationError, CostAggregationReport, CurrencySliceSummary, PhaseCostTotals,
    WbsCostRollup,
};
pub use cost_analysis::{
    calculate_project_costs, calculate_project_costs_with_config,
    compute_canonical_cost_result_sha256, CostCalculationOutput, CostCalculationProvenance,
    CostCalculationResult, CostEngine, CostEngineConfig, CostEngineError,
    COST_CALCULATION_RESULT_SCHEMA_VERSION, COST_ENGINE_NAME, COST_ENGINE_VERSION,
};
pub use cpm::{
    compute_input_model_sha256, compute_multiple_float_paths, run_cpm, CpmComputation, CpmConfig,
    CpmError, CriticalPathMethod, MultipleFloatPath, OutOfSequenceMode, DEFAULT_MAX_CRITICAL_PATHS,
};
pub use dependency::{Dependency, LagCalendarBasis, RelationshipType};
pub use earned_value::{
    compute_earned_value, EacFormula, EarnedValueActivityInput, EarnedValueError,
    EarnedValueMethod, EarnedValueMetricsRow, EarnedValuePolicy, EvMetricValue,
    ProjectEarnedValueReport,
};
pub use extraction::{
    enforce_json_nesting_depth, proposed_money_to_cost_amount, ExternalCpmReferenceNote,
    ExtractedActivityDraft, ExtractedCalendarDraft, ExtractedConstraintDraft,
    ExtractedConstraintScope, ExtractedCostAccountDraft, ExtractedDependencyDraft, ExtractedField,
    ExtractedProjectDraft, ExtractedResourceAssignmentDraft, ExtractedResourceDraft,
    ExtractedWbsDraft, ExtractionAlternative, ExtractionBatch, ExtractionDiagnostic,
    ExtractionError, ExtractionStatus, ProposedDuration, ProposedMoney,
    EXTRACTION_BATCH_SCHEMA_VERSION, MAX_CONFIDENCE_BPS,
};
pub use extraction_provenance::{
    compute_bytes_sha256, validate_document_display_name, validate_evidence_reference,
    validate_sha256_hex, validate_source_document, validate_untrusted_text,
    verify_source_document_bytes, BoundingRegion, EvidenceKind, EvidenceReference,
    ExtractionLimits, ExtractionProvenanceError, SourceDocumentDescriptor,
};
pub use extraction_validation::{
    validate_extraction_batch, ExtractionIssue, ExtractionIssueSeverity, ExtractionValidationReport,
};
pub use financial_periods::{
    FinancialPeriod, FinancialPeriodAuditAction, FinancialPeriodAuditEvent, FinancialPeriodError,
    FinancialPeriodLedger, FinancialPeriodPostingBatch, FinancialPeriodPostingEntry,
    FinancialPeriodStatus, PeriodVsLifetimeReconciliation,
};
pub use fx::{FxConfig, FxConversionRecord, FxConverter, FxError};
pub use graph::{DagEdge, GraphError, ScheduleDag};
pub use human_review::{
    apply_human_review_to_batch, validate_human_review_record, verify_review_batch_bindings,
    FieldReviewAction, FieldReviewDecision, HumanReviewError, HumanReviewRecord,
    ReviewApplicationResult, ReviewAuditChange, ReviewDecision, ReviewerIdentity,
    CURRENT_REVIEW_POLICY_VERSION, HUMAN_REVIEW_SCHEMA_VERSION,
};
pub use ids::{
    ActivityId, CalendarId, ConstraintId, CostAccountId, CriticalPathId, DependencyId,
    ExtractionId, ExtractionItemId, HumanReviewId, ProjectId, ResourceAssignmentId, ResourceId,
    ReviewerId, ScheduleIdError, SourceDocumentId, WbsId, MAX_SCHEDULE_ID_LENGTH,
};
pub use import_draft::{
    check_schedule_export_eligibility, materialize_extraction_draft, ExportEligibilityReport,
    ExportEligibilityStatus, MaterializationConfig, MaterializationReport, MaterializationStatus,
    MaterializedIdMap,
};
pub use p6_parity::{
    evaluate_cpm_parity, inspect_unsupported_scheduling_boundaries, CpmParityReport,
    ExpectedActivityReference, P6ParityMismatch, P6ScheduleSettingsProfile,
    UnsupportedSchedulingBoundaryDiagnostic, P6_PARITY_ENGINE_VERSION,
};
pub use portfolio_governance::{
    build_portfolio_read_model, evaluate_portfolio_thresholds, generate_headless_schedule_report,
    reconcile_pending_timesheets, validate_work_product_document_ref, CrossProjectLink, EpsNode,
    HeadlessReportArtifact, HeadlessReportKind, HeadlessReportSelection, IssueRegisterEntry,
    IssueStatus, ObsNode, PendingTimesheetEntry, PortfolioActivitySummary,
    PortfolioGovernanceError, PortfolioProjectEntry, PortfolioProjectScope, PortfolioReadModel,
    ResolvedCrossProjectLink, RiskRegisterEntry, ThresholdDefinition, ThresholdRuleKind,
    TimesheetApprovalStatus, TimesheetReconciliationReport, WorkProductDocumentRef,
    HEADLESS_REPORT_FORMAT_NATIVE_JSON,
};
pub use project::{Project, ScheduleMode};
pub use project_controls::{
    apply_progress_updates, assign_named_baseline, compute_baseline_variance_report,
    compute_snapshot_sha256, preview_progress_updates, reconcile_snapshot_identities,
    register_schedule_snapshot, run_schedule_health_audit, ActivityIdentityMatch,
    ActivityRemapRule, ApprovedProgressException, BaselineAssignment, BaselineVarianceReport,
    HealthSeverity, IdentityMatchKind, ProgressActivityDelta, ProgressFindingSeverity,
    ProgressUpdateApplied, ProgressUpdateFinding, ProgressUpdatePolicy, ProgressUpdatePreview,
    ProgressUpdateRecord, ProjectControlsError, ScheduleHealthConfig, ScheduleHealthFinding,
    ScheduleHealthReport, ScheduleSnapshotRecord, SnapshotRole, VarianceReportRow,
    VarianceRowClassification, PROJECT_CONTROLS_SCHEMA_VERSION,
};
pub use resource::{Resource, ResourceAssignment, ResourceType, ResourceUnit};
pub use resource_controls::{
    compute_resource_usage_by_period, evaluate_effective_dated_assignment_cost,
    level_resources_local, reconcile_spread_sources, resolve_effective_rate_band,
    spread_activity_expense, ActivityExpense, ActivityExpenseSpreadLine, AssignmentPeriodWindow,
    AssignmentSpreadEvaluationInput, CostOrigin, EvaluatedRateBandAssignment, ExpenseAccrualRule,
    HostLeveledReadbackSnapshot, LevelingActivityInput, LevelingResourceCapacity,
    LocalLeveledActivityOutcome, LocalLevelingResult, ManualFutureBucket, PeriodCapacitySlot,
    PeriodSpreadCostLine, PeriodUsageDemandEntry, RateType, ResourceControlsError, ResourceCurve,
    ResourceHierarchyNode, ResourceRateBand, ResourceUsagePeriodReport, RoleDefinition,
    RoleSubstitutionRule, SpreadSourceOrigin, SpreadSourceReconciliation,
    LOCAL_LEVELING_METHOD_LABEL,
};
pub use resource_cost::{
    evaluate_resource_assignments, traceable_unit_conversion_factor, ActualRateAssumptionPolicy,
    CostComponentSource, EvaluatedAssignmentCost, ResourceCostDiagnostic, ResourceCostError,
};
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
