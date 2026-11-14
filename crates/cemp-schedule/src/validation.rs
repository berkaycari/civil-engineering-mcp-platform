//! Structural, referential, semantic, and graph cycle validation for [`ScheduleModel`].
//!
//! Validation never panics on invalid user-provided payloads and returns
//! structured [`ValidationIssue`] diagnostics identifying entity type, entity ID,
//! field name, stable error code, and human-readable explanation.
//!
//! No CPM forward/backward pass, float calculation, or working-time date stepping
//! is performed here (those belong to M7.2).

use crate::activity::Activity;
use crate::calendar::{Calendar, CalendarExceptionKind, Weekday, WorkingInterval};
use crate::constraints::ConstraintScope;
use crate::cost::{CostAmount, CurrencyCode, ExactDecimal};
use crate::dependency::{Dependency, LagCalendarBasis, RelationshipType};
use crate::ids::{ActivityId, CalendarId, CostAccountId, ProjectId, ResourceId, WbsId};
use crate::result::ScheduleCalculationResult;
use crate::schema::{
    ScheduleModel, SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION, SCHEDULE_MODEL_SCHEMA_VERSION,
};
use crate::time::{ScheduleDateTime, ScheduleDuration};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Entity classification attached to each validation diagnostic.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleEntityKind {
    Schema,
    Model,
    Project,
    Wbs,
    Activity,
    Dependency,
    Calendar,
    Resource,
    ResourceAssignment,
    CostAccount,
    ExchangeRate,
    Constraint,
    CalculationResult,
    RevisionBinding,
}

/// Severity level of a validation issue.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ValidationSeverity {
    Error,
    Warning,
}

/// Structured diagnostic produced by [`ScheduleModel::validate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidationIssue {
    pub severity: ValidationSeverity,
    pub entity_type: ScheduleEntityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub code: String,
    pub message: String,
}

/// Aggregated validation result for a [`ScheduleModel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidationReport {
    pub schema_version: String,
    pub is_valid: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    /// Returns an iterator over error-level issues.
    pub fn errors(&self) -> impl Iterator<Item = &ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
    }

    /// Returns an iterator over warning-level issues.
    pub fn warnings(&self) -> impl Iterator<Item = &ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Warning)
    }

    /// Returns `true` if any issue carries the given error/warning code.
    pub fn has_code(&self, code: &str) -> bool {
        self.issues.iter().any(|i| i.code == code)
    }

    /// Converts the report into `Ok(())` if valid or `Err(ScheduleValidationError)` otherwise.
    pub fn into_result(self) -> Result<(), ScheduleValidationError> {
        if self.is_valid {
            Ok(())
        } else {
            Err(ScheduleValidationError::InvalidModel(self))
        }
    }
}

/// Error returned by strict validation when one or more error-severity issues exist.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScheduleValidationError {
    #[error("Schedule model failed validation with {} error(s)", .0.error_count)]
    InvalidModel(ValidationReport),
}

struct ValidationContext {
    issues: Vec<ValidationIssue>,
}

impl ValidationContext {
    fn new() -> Self {
        Self { issues: Vec::new() }
    }

    fn error(
        &mut self,
        entity_type: ScheduleEntityKind,
        entity_id: Option<String>,
        field: Option<&str>,
        code: &str,
        message: impl Into<String>,
    ) {
        self.issues.push(ValidationIssue {
            severity: ValidationSeverity::Error,
            entity_type,
            entity_id,
            field: field.map(ToString::to_string),
            code: code.to_string(),
            message: message.into(),
        });
    }

    fn warning(
        &mut self,
        entity_type: ScheduleEntityKind,
        entity_id: Option<String>,
        field: Option<&str>,
        code: &str,
        message: impl Into<String>,
    ) {
        self.issues.push(ValidationIssue {
            severity: ValidationSeverity::Warning,
            entity_type,
            entity_id,
            field: field.map(ToString::to_string),
            code: code.to_string(),
            message: message.into(),
        });
    }

    fn into_report(mut self) -> ValidationReport {
        self.issues.sort_by(|a, b| {
            (
                a.severity,
                a.entity_type,
                &a.entity_id,
                &a.field,
                &a.code,
                &a.message,
            )
                .cmp(&(
                    b.severity,
                    b.entity_type,
                    &b.entity_id,
                    &b.field,
                    &b.code,
                    &b.message,
                ))
        });
        let error_count = self
            .issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .count();
        let warning_count = self
            .issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Warning)
            .count();
        ValidationReport {
            schema_version: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
            is_valid: error_count == 0,
            error_count,
            warning_count,
            issues: self.issues,
        }
    }
}

impl ScheduleModel {
    /// Runs complete structural, referential, semantic, and DAG-cycle validation.
    ///
    /// Never panics on invalid inputs. Returns a deterministic [`ValidationReport`].
    pub fn validate(&self) -> ValidationReport {
        let mut ctx = ValidationContext::new();

        validate_schema_and_revision(self, &mut ctx);

        let calendar_ids = validate_calendars(self, &mut ctx);
        validate_project(self, &calendar_ids, &mut ctx);

        let cost_account_ids = validate_cost_accounts(self, &mut ctx);
        let fx_pairs = validate_exchange_rates(self, &mut ctx);
        let wbs_ids = validate_wbs(self, &mut ctx);
        let activity_ids = validate_activities(
            self,
            &wbs_ids,
            &calendar_ids,
            &cost_account_ids,
            &fx_pairs,
            &mut ctx,
        );
        validate_dependencies(self, &activity_ids, &calendar_ids, &mut ctx);
        let resource_units = validate_resources(self, &calendar_ids, &fx_pairs, &mut ctx);
        validate_resource_assignments(
            self,
            &activity_ids,
            &resource_units,
            &cost_account_ids,
            &fx_pairs,
            &mut ctx,
        );
        validate_constraints(self, &activity_ids, &mut ctx);

        if let Some(calc) = &self.calculation_results {
            validate_calculation_result(self, calc, &activity_ids, &mut ctx);
        }

        ctx.into_report()
    }

    /// Validates the model and returns `Err` if any error-severity issue is present.
    pub fn validate_strict(&self) -> Result<(), ScheduleValidationError> {
        self.validate().into_result()
    }
}

fn check_non_empty_text(
    ctx: &mut ValidationContext,
    entity_type: ScheduleEntityKind,
    entity_id: Option<String>,
    field: &str,
    value: &str,
) {
    if value.trim().is_empty() {
        ctx.error(
            entity_type,
            entity_id,
            Some(field),
            "EMPTY_REQUIRED_FIELD",
            format!("Field '{field}' must not be empty or whitespace-only"),
        );
    }
}

fn check_project_ownership(
    ctx: &mut ValidationContext,
    entity_type: ScheduleEntityKind,
    entity_id: &str,
    actual: &ProjectId,
    expected: &ProjectId,
) {
    if actual != expected {
        ctx.error(
            entity_type,
            Some(entity_id.to_string()),
            Some("project_id"),
            "PROJECT_MISMATCH",
            format!(
                "Entity '{entity_id}' belongs to project '{}' rather than '{}'",
                actual.as_str(),
                expected.as_str()
            ),
        );
    }
}

fn check_date_range(
    ctx: &mut ValidationContext,
    entity_type: ScheduleEntityKind,
    entity_id: Option<String>,
    start_field: &str,
    finish_field: &str,
    start: Option<&ScheduleDateTime>,
    finish: Option<&ScheduleDateTime>,
) {
    if let Some(s) = start {
        if let Err(err) = s.validate() {
            ctx.error(
                entity_type,
                entity_id.clone(),
                Some(start_field),
                "INVALID_TIME_ZONE",
                err.to_string(),
            );
        }
    }
    if let Some(f) = finish {
        if let Err(err) = f.validate() {
            ctx.error(
                entity_type,
                entity_id.clone(),
                Some(finish_field),
                "INVALID_TIME_ZONE",
                err.to_string(),
            );
        }
    }
    if let (Some(s), Some(f)) = (start, finish) {
        match s.try_compare(f) {
            Ok(std::cmp::Ordering::Greater) => {
                ctx.error(
                    entity_type,
                    entity_id,
                    Some(finish_field),
                    "INVALID_DATE_RANGE",
                    format!("'{finish_field}' precedes '{start_field}'"),
                );
            }
            Ok(_) => {}
            Err(_) => {
                ctx.error(
                    entity_type,
                    entity_id,
                    Some(finish_field),
                    "INCOMPATIBLE_DATE_COMPARISON",
                    format!(
                        "Cannot compare '{start_field}' and '{finish_field}' across incompatible date/time representations"
                    ),
                );
            }
        }
    }
}

fn validate_schema_and_revision(model: &ScheduleModel, ctx: &mut ValidationContext) {
    if model.schema_version != SCHEDULE_MODEL_SCHEMA_VERSION {
        ctx.error(
            ScheduleEntityKind::Schema,
            None,
            Some("schema_version"),
            "UNSUPPORTED_SCHEMA_VERSION",
            format!(
                "Unsupported schema_version '{}'; expected '{}'",
                model.schema_version, SCHEDULE_MODEL_SCHEMA_VERSION
            ),
        );
    }
    if model.revision.schedule_revision == 0 {
        ctx.error(
            ScheduleEntityKind::RevisionBinding,
            None,
            Some("schedule_revision"),
            "INVALID_REVISION",
            "schedule_revision must be >= 1",
        );
    }
    if let Some(hash) = &model.revision.model_sha256 {
        let valid_hex =
            hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !valid_hex {
            ctx.error(
                ScheduleEntityKind::RevisionBinding,
                None,
                Some("model_sha256"),
                "INVALID_HASH_FORMAT",
                "model_sha256 must be a 64-character lowercase SHA-256 hex digest",
            );
        }
    }
}

fn validate_project(
    model: &ScheduleModel,
    calendar_ids: &BTreeSet<CalendarId>,
    ctx: &mut ValidationContext,
) {
    let p = &model.project;
    let pid_str = Some(p.project_id.as_str().to_string());

    if let Err(err) = p.project_id.validate() {
        ctx.error(
            ScheduleEntityKind::Project,
            pid_str.clone(),
            Some("project_id"),
            "INVALID_ID",
            err.to_string(),
        );
    }
    check_non_empty_text(
        ctx,
        ScheduleEntityKind::Project,
        pid_str.clone(),
        "project_code",
        &p.project_code,
    );
    check_non_empty_text(
        ctx,
        ScheduleEntityKind::Project,
        pid_str.clone(),
        "name",
        &p.name,
    );
    if let Err(err) = p.base_currency.validate() {
        ctx.error(
            ScheduleEntityKind::Project,
            pid_str.clone(),
            Some("base_currency"),
            "INVALID_CURRENCY",
            err.to_string(),
        );
    }
    if let Some(tz) = &p.time_zone {
        if let Err(err) = tz.validate() {
            ctx.error(
                ScheduleEntityKind::Project,
                pid_str.clone(),
                Some("time_zone"),
                "INVALID_TIME_ZONE",
                err.to_string(),
            );
        }
    }
    match &p.default_calendar_id {
        Some(cal_id) => {
            if !calendar_ids.contains(cal_id) {
                ctx.error(
                    ScheduleEntityKind::Project,
                    pid_str.clone(),
                    Some("default_calendar_id"),
                    "MISSING_CALENDAR_REFERENCE",
                    format!(
                        "Default calendar '{}' does not exist in model.calendars",
                        cal_id
                    ),
                );
            }
        }
        None if !calendar_ids.is_empty() => {
            ctx.warning(
                ScheduleEntityKind::Project,
                pid_str.clone(),
                Some("default_calendar_id"),
                "NO_DEFAULT_CALENDAR_SELECTED",
                "Calendars exist in model, but project.default_calendar_id is None",
            );
        }
        None => {}
    }

    check_date_range(
        ctx,
        ScheduleEntityKind::Project,
        pid_str.clone(),
        "project_start",
        "planned_project_finish",
        p.project_start.as_ref(),
        p.planned_project_finish.as_ref(),
    );
    if let Some(dd) = &p.data_date {
        if let Err(err) = dd.validate() {
            ctx.error(
                ScheduleEntityKind::Project,
                pid_str,
                Some("data_date"),
                "INVALID_TIME_ZONE",
                err.to_string(),
            );
        }
    }
}

fn validate_intervals(
    ctx: &mut ValidationContext,
    cal_id: &str,
    field: &str,
    intervals: &[WorkingInterval],
) {
    let mut prev_end: Option<u32> = None;
    let mut sorted = intervals.to_vec();
    sorted.sort();
    for interval in sorted {
        let start_s = match interval.start.to_seconds_of_day() {
            Ok(v) => v,
            Err(err) => {
                ctx.error(
                    ScheduleEntityKind::Calendar,
                    Some(cal_id.to_string()),
                    Some(field),
                    "INVALID_TIME_OF_DAY",
                    err.to_string(),
                );
                continue;
            }
        };
        let end_s = match interval.end.to_seconds_of_day() {
            Ok(v) => v,
            Err(err) => {
                ctx.error(
                    ScheduleEntityKind::Calendar,
                    Some(cal_id.to_string()),
                    Some(field),
                    "INVALID_TIME_OF_DAY",
                    err.to_string(),
                );
                continue;
            }
        };
        if start_s >= end_s {
            ctx.error(
                ScheduleEntityKind::Calendar,
                Some(cal_id.to_string()),
                Some(field),
                "INVALID_WORKING_INTERVAL",
                format!(
                    "Working interval {}..{} must have start strictly before end",
                    interval.start, interval.end
                ),
            );
        }
        if let Some(pe) = prev_end {
            if start_s < pe {
                ctx.error(
                    ScheduleEntityKind::Calendar,
                    Some(cal_id.to_string()),
                    Some(field),
                    "OVERLAPPING_WORKING_INTERVALS",
                    format!(
                        "Overlapping working interval starting at {} inside '{}'",
                        interval.start, field
                    ),
                );
            }
        }
        prev_end = Some(end_s.max(prev_end.unwrap_or(0)));
    }
}

fn validate_calendars(model: &ScheduleModel, ctx: &mut ValidationContext) -> BTreeSet<CalendarId> {
    let mut seen = BTreeSet::new();
    for cal in &model.calendars {
        let cid = cal.calendar_id.as_str().to_string();
        if let Err(err) = cal.calendar_id.validate() {
            ctx.error(
                ScheduleEntityKind::Calendar,
                Some(cid.clone()),
                Some("calendar_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if !seen.insert(cal.calendar_id.clone()) {
            ctx.error(
                ScheduleEntityKind::Calendar,
                Some(cid.clone()),
                Some("calendar_id"),
                "DUPLICATE_ID",
                format!("Duplicate calendar_id '{}'", cid),
            );
        }

        check_project_ownership(
            ctx,
            ScheduleEntityKind::Calendar,
            &cid,
            &cal.project_id,
            &model.project.project_id,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Calendar,
            Some(cid.clone()),
            "name",
            &cal.name,
        );
        if let Err(err) = cal.time_zone.validate() {
            ctx.error(
                ScheduleEntityKind::Calendar,
                Some(cid.clone()),
                Some("time_zone"),
                "INVALID_TIME_ZONE",
                err.to_string(),
            );
        }

        for day in Weekday::ALL {
            match cal.default_working_week.days.get(&day) {
                None => ctx.error(
                    ScheduleEntityKind::Calendar,
                    Some(cid.clone()),
                    Some("default_working_week"),
                    "INCOMPLETE_WORKING_WEEK",
                    format!("Missing weekday {:?} in default_working_week", day),
                ),
                Some(sched) => {
                    if sched.is_working && sched.intervals.is_empty() {
                        ctx.error(
                            ScheduleEntityKind::Calendar,
                            Some(cid.clone()),
                            Some("default_working_week"),
                            "EMPTY_WORKING_DAY_INTERVALS",
                            format!("Working day {:?} must define at least one interval", day),
                        );
                    }
                    if !sched.is_working && !sched.intervals.is_empty() {
                        ctx.error(
                            ScheduleEntityKind::Calendar,
                            Some(cid.clone()),
                            Some("default_working_week"),
                            "NON_WORKING_DAY_WITH_INTERVALS",
                            format!("Non-working day {:?} cannot define working intervals", day),
                        );
                    }
                    validate_intervals(ctx, &cid, "default_working_week", &sched.intervals);
                }
            }
        }

        validate_calendar_holidays_and_exceptions(cal, &cid, ctx);
    }
    seen
}

fn validate_calendar_holidays_and_exceptions(
    cal: &Calendar,
    cid: &str,
    ctx: &mut ValidationContext,
) {
    let mut holiday_dates = BTreeSet::new();
    for holiday in &cal.holidays {
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Calendar,
            Some(cid.to_string()),
            "holidays",
            &holiday.name,
        );
        if !holiday_dates.insert((holiday.date, holiday.is_recurring_annual)) {
            ctx.warning(
                ScheduleEntityKind::Calendar,
                Some(cid.to_string()),
                Some("holidays"),
                "DUPLICATE_HOLIDAY_DATE",
                format!("Duplicate holiday entry for date {}", holiday.date),
            );
        }
    }

    let mut seen_exceptions: BTreeMap<
        (crate::time::CalendarDate, crate::time::CalendarDate),
        CalendarExceptionKind,
    > = BTreeMap::new();
    for exc in &cal.exceptions {
        if exc.start_date > exc.end_date {
            ctx.error(
                ScheduleEntityKind::Calendar,
                Some(cid.to_string()),
                Some("exceptions"),
                "INVALID_DATE_RANGE",
                format!(
                    "Calendar exception start_date {} is after end_date {}",
                    exc.start_date, exc.end_date
                ),
            );
        }
        match exc.kind {
            CalendarExceptionKind::Working => {
                if exc.intervals.is_empty() {
                    ctx.error(
                        ScheduleEntityKind::Calendar,
                        Some(cid.to_string()),
                        Some("exceptions"),
                        "EMPTY_WORKING_DAY_INTERVALS",
                        "Working calendar exception must define at least one interval",
                    );
                }
                validate_intervals(ctx, cid, "exceptions", &exc.intervals);
            }
            CalendarExceptionKind::NonWorking => {
                if !exc.intervals.is_empty() {
                    ctx.error(
                        ScheduleEntityKind::Calendar,
                        Some(cid.to_string()),
                        Some("exceptions"),
                        "NON_WORKING_DAY_WITH_INTERVALS",
                        "Non-working calendar exception cannot contain working intervals",
                    );
                }
            }
        }
        if let Some(prev_kind) = seen_exceptions.insert((exc.start_date, exc.end_date), exc.kind) {
            if prev_kind != exc.kind {
                ctx.error(
                    ScheduleEntityKind::Calendar,
                    Some(cid.to_string()),
                    Some("exceptions"),
                    "CONFLICTING_CALENDAR_EXCEPTION",
                    format!(
                        "Conflicting calendar exceptions for {}..{}",
                        exc.start_date, exc.end_date
                    ),
                );
            }
        }
    }
}

fn validate_wbs(model: &ScheduleModel, ctx: &mut ValidationContext) -> BTreeSet<WbsId> {
    let mut ids = BTreeSet::new();
    let mut codes = BTreeSet::new();
    let mut parent_map: BTreeMap<WbsId, WbsId> = BTreeMap::new();

    for node in &model.wbs {
        let wid = node.wbs_id.as_str().to_string();
        if let Err(err) = node.wbs_id.validate() {
            ctx.error(
                ScheduleEntityKind::Wbs,
                Some(wid.clone()),
                Some("wbs_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if !ids.insert(node.wbs_id.clone()) {
            ctx.error(
                ScheduleEntityKind::Wbs,
                Some(wid.clone()),
                Some("wbs_id"),
                "DUPLICATE_ID",
                format!("Duplicate wbs_id '{}'", wid),
            );
        }

        check_project_ownership(
            ctx,
            ScheduleEntityKind::Wbs,
            &wid,
            &node.project_id,
            &model.project.project_id,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Wbs,
            Some(wid.clone()),
            "wbs_code",
            &node.wbs_code,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Wbs,
            Some(wid.clone()),
            "name",
            &node.name,
        );

        let trimmed_code = node.wbs_code.trim().to_string();
        if !trimmed_code.is_empty() && !codes.insert(trimmed_code.clone()) {
            ctx.error(
                ScheduleEntityKind::Wbs,
                Some(wid.clone()),
                Some("wbs_code"),
                "DUPLICATE_WBS_CODE",
                format!("Duplicate project-level wbs_code '{trimmed_code}'"),
            );
        }

        if let Some(pid) = &node.parent_wbs_id {
            if pid == &node.wbs_id {
                ctx.error(
                    ScheduleEntityKind::Wbs,
                    Some(wid.clone()),
                    Some("parent_wbs_id"),
                    "WBS_SELF_PARENT",
                    format!("WBS '{}' cannot be its own parent", wid),
                );
            } else {
                parent_map.insert(node.wbs_id.clone(), pid.clone());
            }
        }
    }

    for (child, parent) in &parent_map {
        if !ids.contains(parent) {
            ctx.error(
                ScheduleEntityKind::Wbs,
                Some(child.as_str().to_string()),
                Some("parent_wbs_id"),
                "MISSING_WBS_PARENT",
                format!(
                    "WBS '{}' references missing parent_wbs_id '{}'",
                    child, parent
                ),
            );
        }
    }

    // Cycle detection across parent_wbs_id pointers.
    detect_parent_cycles(
        &parent_map,
        ScheduleEntityKind::Wbs,
        "parent_wbs_id",
        "CIRCULAR_WBS_HIERARCHY",
        ctx,
    );

    ids
}

fn detect_parent_cycles<Id>(
    parent_map: &BTreeMap<Id, Id>,
    entity_type: ScheduleEntityKind,
    field: &str,
    code: &str,
    ctx: &mut ValidationContext,
) where
    Id: Ord + Clone + AsRef<str> + std::fmt::Display,
{
    let mut visited_global = BTreeSet::new();
    for start in parent_map.keys() {
        if visited_global.contains(start) {
            continue;
        }
        let mut chain: Vec<Id> = Vec::new();
        let mut in_chain = BTreeSet::new();
        let mut cur = Some(start.clone());
        while let Some(node_id) = cur {
            if !in_chain.insert(node_id.clone()) {
                let cycle_start = chain.iter().position(|x| x == &node_id).unwrap_or(0);
                let cycle_names: Vec<&str> =
                    chain[cycle_start..].iter().map(AsRef::as_ref).collect();
                ctx.error(
                    entity_type,
                    Some(node_id.as_ref().to_string()),
                    Some(field),
                    code,
                    format!(
                        "Circular hierarchy detected: {} -> {}",
                        cycle_names.join(" -> "),
                        node_id
                    ),
                );
                break;
            }
            if !visited_global.insert(node_id.clone()) {
                break;
            }
            chain.push(node_id.clone());
            cur = parent_map.get(&node_id).cloned();
        }
    }
}

fn validate_cost_accounts(
    model: &ScheduleModel,
    ctx: &mut ValidationContext,
) -> BTreeSet<CostAccountId> {
    let mut ids = BTreeSet::new();
    let mut codes = BTreeSet::new();
    let mut parent_map = BTreeMap::new();

    for acc in &model.cost_accounts {
        let cid = acc.cost_account_id.as_str().to_string();
        if let Err(err) = acc.cost_account_id.validate() {
            ctx.error(
                ScheduleEntityKind::CostAccount,
                Some(cid.clone()),
                Some("cost_account_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if !ids.insert(acc.cost_account_id.clone()) {
            ctx.error(
                ScheduleEntityKind::CostAccount,
                Some(cid.clone()),
                Some("cost_account_id"),
                "DUPLICATE_ID",
                format!("Duplicate cost_account_id '{}'", cid),
            );
        }
        check_project_ownership(
            ctx,
            ScheduleEntityKind::CostAccount,
            &cid,
            &acc.project_id,
            &model.project.project_id,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::CostAccount,
            Some(cid.clone()),
            "account_code",
            &acc.account_code,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::CostAccount,
            Some(cid.clone()),
            "name",
            &acc.name,
        );
        let code = acc.account_code.trim().to_string();
        if !code.is_empty() && !codes.insert(code.clone()) {
            ctx.error(
                ScheduleEntityKind::CostAccount,
                Some(cid.clone()),
                Some("account_code"),
                "DUPLICATE_COST_ACCOUNT_CODE",
                format!("Duplicate cost account_code '{code}'"),
            );
        }
        if let Some(parent) = &acc.parent_cost_account_id {
            parent_map.insert(acc.cost_account_id.clone(), parent.clone());
        }
    }

    for (child, parent) in &parent_map {
        if child == parent {
            ctx.error(
                ScheduleEntityKind::CostAccount,
                Some(child.as_str().to_string()),
                Some("parent_cost_account_id"),
                "CIRCULAR_COST_ACCOUNT_HIERARCHY",
                format!("CostAccount '{}' cannot be its own parent", child),
            );
        } else if !ids.contains(parent) {
            ctx.error(
                ScheduleEntityKind::CostAccount,
                Some(child.as_str().to_string()),
                Some("parent_cost_account_id"),
                "MISSING_COST_ACCOUNT_PARENT",
                format!(
                    "CostAccount '{}' references missing parent '{}'",
                    child, parent
                ),
            );
        }
    }
    let non_self_parents: BTreeMap<CostAccountId, CostAccountId> =
        parent_map.into_iter().filter(|(c, p)| c != p).collect();
    detect_parent_cycles(
        &non_self_parents,
        ScheduleEntityKind::CostAccount,
        "parent_cost_account_id",
        "CIRCULAR_COST_ACCOUNT_HIERARCHY",
        ctx,
    );

    ids
}

fn validate_exchange_rates(
    model: &ScheduleModel,
    ctx: &mut ValidationContext,
) -> BTreeSet<(CurrencyCode, CurrencyCode)> {
    let mut pairs = BTreeSet::new();
    for fx in &model.exchange_rates {
        let pair_label = format!("{}->{}", fx.source_currency, fx.target_currency);
        if let Err(err) = fx.source_currency.validate() {
            ctx.error(
                ScheduleEntityKind::ExchangeRate,
                Some(pair_label.clone()),
                Some("source_currency"),
                "INVALID_CURRENCY",
                err.to_string(),
            );
        }
        if let Err(err) = fx.target_currency.validate() {
            ctx.error(
                ScheduleEntityKind::ExchangeRate,
                Some(pair_label.clone()),
                Some("target_currency"),
                "INVALID_CURRENCY",
                err.to_string(),
            );
        }
        if !fx.rate.is_positive() {
            ctx.error(
                ScheduleEntityKind::ExchangeRate,
                Some(pair_label.clone()),
                Some("rate"),
                "INVALID_EXCHANGE_RATE",
                format!("Exchange rate for {} must be strictly positive", pair_label),
            );
        } else if fx.source_currency == fx.target_currency && fx.rate != ExactDecimal::ONE {
            ctx.error(
                ScheduleEntityKind::ExchangeRate,
                Some(pair_label.clone()),
                Some("rate"),
                "IDENTITY_FX_RATE_MISMATCH",
                format!(
                    "Same-currency exchange rate for {} must equal 1",
                    fx.source_currency
                ),
            );
        }
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::ExchangeRate,
            Some(pair_label),
            "rate_source",
            &fx.rate_source,
        );
        if fx.source_currency.validate().is_ok()
            && fx.target_currency.validate().is_ok()
            && fx.rate.is_positive()
        {
            pairs.insert((fx.source_currency.clone(), fx.target_currency.clone()));
        }
    }
    pairs
}

fn validate_cost_amount(
    ctx: &mut ValidationContext,
    entity_type: ScheduleEntityKind,
    entity_id: &str,
    field: &str,
    cost: &CostAmount,
    base_currency: &CurrencyCode,
    fx_pairs: &BTreeSet<(CurrencyCode, CurrencyCode)>,
) {
    match cost {
        CostAmount::Known(money) => {
            if let Err(err) = money.currency.validate() {
                ctx.error(
                    entity_type,
                    Some(entity_id.to_string()),
                    Some(field),
                    "INVALID_CURRENCY",
                    err.to_string(),
                );
                return;
            }
            if money.amount.is_negative() {
                ctx.error(
                    entity_type,
                    Some(entity_id.to_string()),
                    Some(field),
                    "NEGATIVE_COST",
                    format!("Field '{field}' cannot be negative: {}", money.amount),
                );
            }
            if base_currency.validate().is_ok()
                && &money.currency != base_currency
                && !fx_pairs.contains(&(money.currency.clone(), base_currency.clone()))
            {
                ctx.error(
                    entity_type,
                    Some(entity_id.to_string()),
                    Some(field),
                    "MISSING_FX_RATE",
                    format!(
                        "Cost currency '{}' differs from project base_currency '{}' without an explicit ExchangeRateRecord",
                        money.currency, base_currency
                    ),
                );
            }
        }
        CostAmount::Unknown { .. } => {
            ctx.warning(
                entity_type,
                Some(entity_id.to_string()),
                Some(field),
                "UNKNOWN_COST_FLAGGED",
                format!("Field '{field}' is explicitly unknown and will not be treated as zero"),
            );
        }
    }
}

fn check_non_negative_duration(
    ctx: &mut ValidationContext,
    entity_id: &str,
    field: &str,
    duration: ScheduleDuration,
) {
    if let Err(err) = duration.validate() {
        ctx.error(
            ScheduleEntityKind::Activity,
            Some(entity_id.to_string()),
            Some(field),
            "NEGATIVE_DURATION",
            err.to_string(),
        );
    }
}

fn validate_activities(
    model: &ScheduleModel,
    wbs_ids: &BTreeSet<WbsId>,
    calendar_ids: &BTreeSet<CalendarId>,
    cost_account_ids: &BTreeSet<CostAccountId>,
    fx_pairs: &BTreeSet<(CurrencyCode, CurrencyCode)>,
    ctx: &mut ValidationContext,
) -> BTreeSet<ActivityId> {
    let mut ids = BTreeSet::new();
    let mut codes = BTreeSet::new();

    for act in &model.activities {
        validate_single_activity(
            model,
            act,
            wbs_ids,
            calendar_ids,
            cost_account_ids,
            fx_pairs,
            &mut ids,
            &mut codes,
            ctx,
        );
    }
    ids
}

#[allow(clippy::too_many_arguments)]
fn validate_single_activity(
    model: &ScheduleModel,
    act: &Activity,
    wbs_ids: &BTreeSet<WbsId>,
    calendar_ids: &BTreeSet<CalendarId>,
    cost_account_ids: &BTreeSet<CostAccountId>,
    fx_pairs: &BTreeSet<(CurrencyCode, CurrencyCode)>,
    ids: &mut BTreeSet<ActivityId>,
    codes: &mut BTreeSet<String>,
    ctx: &mut ValidationContext,
) {
    let aid = act.activity_id.as_str().to_string();
    if let Err(err) = act.activity_id.validate() {
        ctx.error(
            ScheduleEntityKind::Activity,
            Some(aid.clone()),
            Some("activity_id"),
            "INVALID_ID",
            err.to_string(),
        );
    } else if !ids.insert(act.activity_id.clone()) {
        ctx.error(
            ScheduleEntityKind::Activity,
            Some(aid.clone()),
            Some("activity_id"),
            "DUPLICATE_ID",
            format!("Duplicate activity_id '{}'", aid),
        );
    }

    check_project_ownership(
        ctx,
        ScheduleEntityKind::Activity,
        &aid,
        &act.project_id,
        &model.project.project_id,
    );
    check_non_empty_text(
        ctx,
        ScheduleEntityKind::Activity,
        Some(aid.clone()),
        "activity_code",
        &act.activity_code,
    );
    check_non_empty_text(
        ctx,
        ScheduleEntityKind::Activity,
        Some(aid.clone()),
        "name",
        &act.name,
    );

    let trimmed_code = act.activity_code.trim().to_string();
    if !trimmed_code.is_empty() && !codes.insert(trimmed_code.clone()) {
        ctx.error(
            ScheduleEntityKind::Activity,
            Some(aid.clone()),
            Some("activity_code"),
            "DUPLICATE_ACTIVITY_CODE",
            format!("Duplicate project-level activity_code '{trimmed_code}'"),
        );
    }

    if let Some(wbs_id) = &act.wbs_id {
        if !wbs_ids.contains(wbs_id) {
            ctx.error(
                ScheduleEntityKind::Activity,
                Some(aid.clone()),
                Some("wbs_id"),
                "MISSING_WBS_REFERENCE",
                format!("Activity '{}' references missing wbs_id '{}'", aid, wbs_id),
            );
        }
    }
    if let Some(cal_id) = &act.calendar_id {
        if !calendar_ids.contains(cal_id) {
            ctx.error(
                ScheduleEntityKind::Activity,
                Some(aid.clone()),
                Some("calendar_id"),
                "MISSING_CALENDAR_REFERENCE",
                format!(
                    "Activity '{}' references missing calendar_id '{}'",
                    aid, cal_id
                ),
            );
        }
    }
    if let Some(ca_id) = &act.cost_account_id {
        if !cost_account_ids.contains(ca_id) {
            ctx.error(
                ScheduleEntityKind::Activity,
                Some(aid.clone()),
                Some("cost_account_id"),
                "MISSING_COST_ACCOUNT_REFERENCE",
                format!(
                    "Activity '{}' references missing cost_account_id '{}'",
                    aid, ca_id
                ),
            );
        }
    }

    check_non_negative_duration(ctx, &aid, "original_duration", act.original_duration);
    if let Some(rem) = act.remaining_duration {
        check_non_negative_duration(ctx, &aid, "remaining_duration", rem);
    }
    if let Some(actual) = act.actual_duration {
        check_non_negative_duration(ctx, &aid, "actual_duration", actual);
    }

    if act.activity_type.is_milestone() && act.original_duration.ticks() > 0 {
        ctx.error(
            ScheduleEntityKind::Activity,
            Some(aid.clone()),
            Some("original_duration"),
            "NON_ZERO_MILESTONE_DURATION",
            format!(
                "Milestone activity '{}' must have original_duration = 0 (found {} s)",
                aid,
                act.original_duration.ticks()
            ),
        );
    }

    if let Some(pct) = act.percent_complete {
        if !pct.is_within_bounds() {
            ctx.error(
                ScheduleEntityKind::Activity,
                Some(aid.clone()),
                Some("percent_complete"),
                "INVALID_PERCENT_COMPLETE",
                format!("percent_complete '{}' must lie within [0, 100]", pct.0),
            );
        }
    }

    check_date_range(
        ctx,
        ScheduleEntityKind::Activity,
        Some(aid.clone()),
        "planned_start",
        "planned_finish",
        act.planned_start.as_ref(),
        act.planned_finish.as_ref(),
    );
    check_date_range(
        ctx,
        ScheduleEntityKind::Activity,
        Some(aid.clone()),
        "actual_start",
        "actual_finish",
        act.actual_start.as_ref(),
        act.actual_finish.as_ref(),
    );

    validate_cost_amount(
        ctx,
        ScheduleEntityKind::Activity,
        &aid,
        "budgeted_cost",
        &act.budgeted_cost,
        &model.project.base_currency,
        fx_pairs,
    );
    validate_cost_amount(
        ctx,
        ScheduleEntityKind::Activity,
        &aid,
        "actual_cost",
        &act.actual_cost,
        &model.project.base_currency,
        fx_pairs,
    );
    validate_cost_amount(
        ctx,
        ScheduleEntityKind::Activity,
        &aid,
        "remaining_cost",
        &act.remaining_cost,
        &model.project.base_currency,
        fx_pairs,
    );
}

fn validate_dependencies(
    model: &ScheduleModel,
    activity_ids: &BTreeSet<ActivityId>,
    calendar_ids: &BTreeSet<CalendarId>,
    ctx: &mut ValidationContext,
) {
    let mut seen_ids = BTreeSet::new();
    let mut seen_links: BTreeSet<(ActivityId, ActivityId, RelationshipType)> = BTreeSet::new();
    let mut adj: BTreeMap<ActivityId, BTreeSet<ActivityId>> = BTreeMap::new();

    for dep in &model.dependencies {
        validate_single_dependency(
            model,
            dep,
            activity_ids,
            calendar_ids,
            &mut seen_ids,
            &mut seen_links,
            &mut adj,
            ctx,
        );
    }

    detect_dependency_cycles(&adj, ctx);
}

#[allow(clippy::too_many_arguments)]
fn validate_single_dependency(
    model: &ScheduleModel,
    dep: &Dependency,
    activity_ids: &BTreeSet<ActivityId>,
    calendar_ids: &BTreeSet<CalendarId>,
    seen_ids: &mut BTreeSet<crate::ids::DependencyId>,
    seen_links: &mut BTreeSet<(ActivityId, ActivityId, RelationshipType)>,
    adj: &mut BTreeMap<ActivityId, BTreeSet<ActivityId>>,
    ctx: &mut ValidationContext,
) {
    let did = dep.dependency_id.as_str().to_string();
    if let Err(err) = dep.dependency_id.validate() {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("dependency_id"),
            "INVALID_ID",
            err.to_string(),
        );
    } else if !seen_ids.insert(dep.dependency_id.clone()) {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("dependency_id"),
            "DUPLICATE_ID",
            format!("Duplicate dependency_id '{}'", did),
        );
    }

    check_project_ownership(
        ctx,
        ScheduleEntityKind::Dependency,
        &did,
        &dep.project_id,
        &model.project.project_id,
    );

    let pred_ok = activity_ids.contains(&dep.predecessor_activity_id);
    if !pred_ok {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("predecessor_activity_id"),
            "MISSING_PREDECESSOR_ACTIVITY",
            format!(
                "Dependency '{}' references missing predecessor '{}'",
                did, dep.predecessor_activity_id
            ),
        );
    }
    let succ_ok = activity_ids.contains(&dep.successor_activity_id);
    if !succ_ok {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("successor_activity_id"),
            "MISSING_SUCCESSOR_ACTIVITY",
            format!(
                "Dependency '{}' references missing successor '{}'",
                did, dep.successor_activity_id
            ),
        );
    }

    if dep.predecessor_activity_id == dep.successor_activity_id {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("successor_activity_id"),
            "SELF_DEPENDENCY",
            format!(
                "Activity '{}' cannot depend on itself",
                dep.predecessor_activity_id
            ),
        );
    }

    let key = (
        dep.predecessor_activity_id.clone(),
        dep.successor_activity_id.clone(),
        dep.relationship_type,
    );
    if !seen_links.insert(key) {
        ctx.error(
            ScheduleEntityKind::Dependency,
            Some(did.clone()),
            Some("relationship_type"),
            "DUPLICATE_DEPENDENCY",
            format!(
                "Duplicate {:?} dependency from '{}' to '{}'",
                dep.relationship_type, dep.predecessor_activity_id, dep.successor_activity_id
            ),
        );
    }

    if let LagCalendarBasis::ExplicitCalendar(cal_id) = &dep.lag_calendar_basis {
        if !calendar_ids.contains(cal_id) {
            ctx.error(
                ScheduleEntityKind::Dependency,
                Some(did.clone()),
                Some("lag_calendar_basis"),
                "MISSING_CALENDAR_REFERENCE",
                format!(
                    "Dependency '{}' references missing lag calendar '{}'",
                    did, cal_id
                ),
            );
        }
    }

    if dep.lag.is_negative() {
        ctx.warning(
            ScheduleEntityKind::Dependency,
            Some(did),
            Some("lag"),
            "NEGATIVE_LAG_LEAD",
            format!(
                "Dependency uses negative lag (lead) of {} ticks",
                dep.lag.ticks()
            ),
        );
    }

    if pred_ok && succ_ok && dep.predecessor_activity_id != dep.successor_activity_id {
        adj.entry(dep.predecessor_activity_id.clone())
            .or_default()
            .insert(dep.successor_activity_id.clone());
    }
}

fn detect_dependency_cycles(
    adj: &BTreeMap<ActivityId, BTreeSet<ActivityId>>,
    ctx: &mut ValidationContext,
) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Color {
        Visiting,
        Visited,
    }

    let mut state: BTreeMap<&ActivityId, Color> = BTreeMap::new();
    let mut reported_cycles: BTreeSet<Vec<String>> = BTreeSet::new();

    for start_node in adj.keys() {
        if state.contains_key(start_node) {
            continue;
        }
        let mut path: Vec<&ActivityId> = Vec::new();
        let initial_neighbors: Vec<&ActivityId> = adj
            .get(start_node)
            .map(|set| set.iter().collect())
            .unwrap_or_default();
        state.insert(start_node, Color::Visiting);
        path.push(start_node);
        let mut work: Vec<(&ActivityId, Vec<&ActivityId>, usize)> =
            vec![(start_node, initial_neighbors, 0)];

        while let Some(frame) = work.last_mut() {
            let (node, neighbors, idx) = frame;
            if *idx >= neighbors.len() {
                let finished = *node;
                path.pop();
                state.insert(finished, Color::Visited);
                work.pop();
                continue;
            }
            let next = neighbors[*idx];
            *idx += 1;

            match state.get(next) {
                Some(Color::Visiting) => {
                    let start_idx = path.iter().position(|&id| id == next).unwrap_or(0);
                    let cycle: Vec<String> = path[start_idx..]
                        .iter()
                        .map(|id| id.as_str().to_string())
                        .collect();
                    let mut canonical_key = cycle.clone();
                    canonical_key.sort();
                    if reported_cycles.insert(canonical_key) {
                        ctx.error(
                            ScheduleEntityKind::Dependency,
                            Some(next.as_str().to_string()),
                            Some("predecessor_activity_id"),
                            "CIRCULAR_DEPENDENCY",
                            format!(
                                "Circular dependency detected: {} -> {}",
                                cycle.join(" -> "),
                                next
                            ),
                        );
                    }
                }
                Some(Color::Visited) => {}
                None => {
                    let next_neighbors: Vec<&ActivityId> = adj
                        .get(next)
                        .map(|set| set.iter().collect())
                        .unwrap_or_default();
                    state.insert(next, Color::Visiting);
                    path.push(next);
                    work.push((next, next_neighbors, 0));
                }
            }
        }
    }
}

fn validate_resources(
    model: &ScheduleModel,
    calendar_ids: &BTreeSet<CalendarId>,
    fx_pairs: &BTreeSet<(CurrencyCode, CurrencyCode)>,
    ctx: &mut ValidationContext,
) -> BTreeMap<ResourceId, crate::resource::ResourceUnit> {
    let mut units = BTreeMap::new();
    let mut codes = BTreeSet::new();

    for res in &model.resources {
        let rid = res.resource_id.as_str().to_string();
        if let Err(err) = res.resource_id.validate() {
            ctx.error(
                ScheduleEntityKind::Resource,
                Some(rid.clone()),
                Some("resource_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if units
            .insert(res.resource_id.clone(), res.unit_of_measure.clone())
            .is_some()
        {
            ctx.error(
                ScheduleEntityKind::Resource,
                Some(rid.clone()),
                Some("resource_id"),
                "DUPLICATE_ID",
                format!("Duplicate resource_id '{}'", rid),
            );
        }

        check_project_ownership(
            ctx,
            ScheduleEntityKind::Resource,
            &rid,
            &res.project_id,
            &model.project.project_id,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Resource,
            Some(rid.clone()),
            "resource_code",
            &res.resource_code,
        );
        check_non_empty_text(
            ctx,
            ScheduleEntityKind::Resource,
            Some(rid.clone()),
            "name",
            &res.name,
        );
        let code = res.resource_code.trim().to_string();
        if !code.is_empty() && !codes.insert(code.clone()) {
            ctx.error(
                ScheduleEntityKind::Resource,
                Some(rid.clone()),
                Some("resource_code"),
                "DUPLICATE_RESOURCE_CODE",
                format!("Duplicate project-level resource_code '{code}'"),
            );
        }
        if !res.unit_of_measure.is_valid() {
            ctx.error(
                ScheduleEntityKind::Resource,
                Some(rid.clone()),
                Some("unit_of_measure"),
                "INVALID_RESOURCE_UNIT",
                "Custom resource unit_of_measure must be non-empty and trimmed",
            );
        }
        if let Some(cal_id) = &res.default_calendar_id {
            if !calendar_ids.contains(cal_id) {
                ctx.error(
                    ScheduleEntityKind::Resource,
                    Some(rid.clone()),
                    Some("default_calendar_id"),
                    "MISSING_CALENDAR_REFERENCE",
                    format!(
                        "Resource '{}' references missing default_calendar_id '{}'",
                        rid, cal_id
                    ),
                );
            }
        }
        if let Some(cur) = &res.default_currency {
            if let Err(err) = cur.validate() {
                ctx.error(
                    ScheduleEntityKind::Resource,
                    Some(rid.clone()),
                    Some("default_currency"),
                    "INVALID_CURRENCY",
                    err.to_string(),
                );
            } else if let Some(money) = res.unit_cost.as_known() {
                if &money.currency != cur {
                    ctx.error(
                        ScheduleEntityKind::Resource,
                        Some(rid.clone()),
                        Some("unit_cost"),
                        "CURRENCY_MISMATCH",
                        format!(
                            "Resource unit_cost currency '{}' does not match default_currency '{}'",
                            money.currency, cur
                        ),
                    );
                }
            }
        }
        validate_cost_amount(
            ctx,
            ScheduleEntityKind::Resource,
            &rid,
            "unit_cost",
            &res.unit_cost,
            &model.project.base_currency,
            fx_pairs,
        );
    }

    units
}

fn check_optional_quantity(
    ctx: &mut ValidationContext,
    entity_id: &str,
    field: &str,
    qty: Option<ExactDecimal>,
) {
    if let Some(q) = qty {
        if q.is_negative() {
            ctx.error(
                ScheduleEntityKind::ResourceAssignment,
                Some(entity_id.to_string()),
                Some(field),
                "NEGATIVE_QUANTITY",
                format!("Field '{field}' cannot be negative: {q}"),
            );
        }
    }
}

fn validate_resource_assignments(
    model: &ScheduleModel,
    activity_ids: &BTreeSet<ActivityId>,
    resource_units: &BTreeMap<ResourceId, crate::resource::ResourceUnit>,
    cost_account_ids: &BTreeSet<CostAccountId>,
    fx_pairs: &BTreeSet<(CurrencyCode, CurrencyCode)>,
    ctx: &mut ValidationContext,
) {
    let mut seen_ids = BTreeSet::new();
    for asn in &model.resource_assignments {
        let aid = asn.resource_assignment_id.as_str().to_string();
        if let Err(err) = asn.resource_assignment_id.validate() {
            ctx.error(
                ScheduleEntityKind::ResourceAssignment,
                Some(aid.clone()),
                Some("resource_assignment_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if !seen_ids.insert(asn.resource_assignment_id.clone()) {
            ctx.error(
                ScheduleEntityKind::ResourceAssignment,
                Some(aid.clone()),
                Some("resource_assignment_id"),
                "DUPLICATE_ID",
                format!("Duplicate resource_assignment_id '{}'", aid),
            );
        }

        check_project_ownership(
            ctx,
            ScheduleEntityKind::ResourceAssignment,
            &aid,
            &asn.project_id,
            &model.project.project_id,
        );
        if !activity_ids.contains(&asn.activity_id) {
            ctx.error(
                ScheduleEntityKind::ResourceAssignment,
                Some(aid.clone()),
                Some("activity_id"),
                "MISSING_ACTIVITY_REFERENCE",
                format!(
                    "ResourceAssignment '{}' references missing activity '{}'",
                    aid, asn.activity_id
                ),
            );
        }
        match resource_units.get(&asn.resource_id) {
            None => {
                ctx.error(
                    ScheduleEntityKind::ResourceAssignment,
                    Some(aid.clone()),
                    Some("resource_id"),
                    "MISSING_RESOURCE_REFERENCE",
                    format!(
                        "ResourceAssignment '{}' references missing resource '{}'",
                        aid, asn.resource_id
                    ),
                );
            }
            Some(res_unit) => {
                if crate::resource_cost::traceable_unit_conversion_factor(
                    &asn.unit_of_measure,
                    res_unit,
                )
                .is_none()
                {
                    ctx.error(
                        ScheduleEntityKind::ResourceAssignment,
                        Some(aid.clone()),
                        Some("unit_of_measure"),
                        "RESOURCE_UNIT_MISMATCH",
                        format!(
                            "Assignment unit {:?} is incompatible with resource unit {:?}",
                            asn.unit_of_measure, res_unit
                        ),
                    );
                }
            }
        }
        if !asn.unit_of_measure.is_valid() {
            ctx.error(
                ScheduleEntityKind::ResourceAssignment,
                Some(aid.clone()),
                Some("unit_of_measure"),
                "INVALID_RESOURCE_UNIT",
                "Custom assignment unit_of_measure must be non-empty and trimmed",
            );
        }
        if let Some(ca_id) = &asn.cost_account_id {
            if !cost_account_ids.contains(ca_id) {
                ctx.error(
                    ScheduleEntityKind::ResourceAssignment,
                    Some(aid.clone()),
                    Some("cost_account_id"),
                    "MISSING_COST_ACCOUNT_REFERENCE",
                    format!(
                        "ResourceAssignment '{}' references missing cost_account_id '{}'",
                        aid, ca_id
                    ),
                );
            }
        }

        check_optional_quantity(ctx, &aid, "planned_quantity", asn.planned_quantity);
        check_optional_quantity(ctx, &aid, "actual_quantity", asn.actual_quantity);
        check_optional_quantity(ctx, &aid, "remaining_quantity", asn.remaining_quantity);

        validate_cost_amount(
            ctx,
            ScheduleEntityKind::ResourceAssignment,
            &aid,
            "planned_cost",
            &asn.planned_cost,
            &model.project.base_currency,
            fx_pairs,
        );
        validate_cost_amount(
            ctx,
            ScheduleEntityKind::ResourceAssignment,
            &aid,
            "actual_cost",
            &asn.actual_cost,
            &model.project.base_currency,
            fx_pairs,
        );
        validate_cost_amount(
            ctx,
            ScheduleEntityKind::ResourceAssignment,
            &aid,
            "remaining_cost",
            &asn.remaining_cost,
            &model.project.base_currency,
            fx_pairs,
        );
    }
}

fn validate_constraints(
    model: &ScheduleModel,
    activity_ids: &BTreeSet<ActivityId>,
    ctx: &mut ValidationContext,
) {
    let mut seen_ids = BTreeSet::new();
    for c in &model.constraints {
        let cid = c.constraint_id.as_str().to_string();
        if let Err(err) = c.constraint_id.validate() {
            ctx.error(
                ScheduleEntityKind::Constraint,
                Some(cid.clone()),
                Some("constraint_id"),
                "INVALID_ID",
                err.to_string(),
            );
        } else if !seen_ids.insert(c.constraint_id.clone()) {
            ctx.error(
                ScheduleEntityKind::Constraint,
                Some(cid.clone()),
                Some("constraint_id"),
                "DUPLICATE_ID",
                format!("Duplicate constraint_id '{}'", cid),
            );
        }

        check_project_ownership(
            ctx,
            ScheduleEntityKind::Constraint,
            &cid,
            &c.project_id,
            &model.project.project_id,
        );

        match &c.scope {
            ConstraintScope::Activity(act_id) => {
                if !activity_ids.contains(act_id) {
                    ctx.error(
                        ScheduleEntityKind::Constraint,
                        Some(cid.clone()),
                        Some("scope"),
                        "MISSING_ACTIVITY_REFERENCE",
                        format!("Constraint '{}' targets missing activity '{}'", cid, act_id),
                    );
                }
            }
            ConstraintScope::Project(pid) => {
                if pid != &model.project.project_id {
                    ctx.error(
                        ScheduleEntityKind::Constraint,
                        Some(cid.clone()),
                        Some("scope"),
                        "PROJECT_MISMATCH",
                        format!(
                            "Constraint '{}' targets project '{}' instead of '{}'",
                            cid, pid, model.project.project_id
                        ),
                    );
                }
            }
        }

        match (c.constraint_type.requires_date(), &c.constraint_date) {
            (true, None) => ctx.error(
                ScheduleEntityKind::Constraint,
                Some(cid.clone()),
                Some("constraint_date"),
                "MISSING_CONSTRAINT_DATE",
                format!(
                    "Constraint type {:?} requires an explicit constraint_date",
                    c.constraint_type
                ),
            ),
            (false, Some(_)) => ctx.error(
                ScheduleEntityKind::Constraint,
                Some(cid.clone()),
                Some("constraint_date"),
                "UNEXPECTED_CONSTRAINT_DATE",
                format!(
                    "Constraint type {:?} must not carry a constraint_date",
                    c.constraint_type
                ),
            ),
            (true, Some(dt)) => {
                if let Err(err) = dt.validate() {
                    ctx.error(
                        ScheduleEntityKind::Constraint,
                        Some(cid.clone()),
                        Some("constraint_date"),
                        "INVALID_TIME_ZONE",
                        err.to_string(),
                    );
                }
            }
            (false, None) => {}
        }

        if c.constraint_type.is_mandatory()
            && c.strength != crate::constraints::ConstraintStrength::Hard
        {
            ctx.error(
                ScheduleEntityKind::Constraint,
                Some(cid),
                Some("strength"),
                "INVALID_CONSTRAINT_STRENGTH",
                format!(
                    "Constraint type {:?} must use Hard strength",
                    c.constraint_type
                ),
            );
        }
    }
}

fn validate_calculation_result(
    model: &ScheduleModel,
    calc: &ScheduleCalculationResult,
    activity_ids: &BTreeSet<ActivityId>,
    ctx: &mut ValidationContext,
) {
    if calc.schema_version != SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION {
        ctx.error(
            ScheduleEntityKind::CalculationResult,
            None,
            Some("schema_version"),
            "UNSUPPORTED_RESULT_SCHEMA_VERSION",
            format!(
                "Unsupported calculation result schema_version '{}'; expected '{}'",
                calc.schema_version, SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION
            ),
        );
    }
    if calc.project_id != model.project.project_id {
        ctx.error(
            ScheduleEntityKind::CalculationResult,
            None,
            Some("project_id"),
            "PROJECT_MISMATCH",
            format!(
                "Calculation result project_id '{}' does not match model project_id '{}'",
                calc.project_id, model.project.project_id
            ),
        );
    }
    if calc.source_schedule_revision != model.revision.schedule_revision {
        ctx.error(
            ScheduleEntityKind::CalculationResult,
            None,
            Some("source_schedule_revision"),
            "STALE_CALCULATION_REVISION",
            format!(
                "Calculation result revision {} does not match schedule_revision {}",
                calc.source_schedule_revision, model.revision.schedule_revision
            ),
        );
    }

    let path_ids: BTreeSet<_> = calc
        .critical_paths
        .iter()
        .map(|p| p.critical_path_id.clone())
        .collect();

    for cp in &calc.critical_paths {
        for aid in &cp.activity_ids {
            if !activity_ids.contains(aid) {
                ctx.error(
                    ScheduleEntityKind::CalculationResult,
                    Some(cp.critical_path_id.as_str().to_string()),
                    Some("critical_paths"),
                    "MISSING_ACTIVITY_REFERENCE",
                    format!("Critical path references missing activity '{}'", aid),
                );
            }
        }
    }

    for (aid, row) in &calc.activity_results {
        if !activity_ids.contains(aid) {
            ctx.error(
                ScheduleEntityKind::CalculationResult,
                Some(aid.as_str().to_string()),
                Some("activity_results"),
                "MISSING_ACTIVITY_REFERENCE",
                format!("Calculation result references missing activity '{}'", aid),
            );
        }
        if row.early_start > row.early_finish {
            ctx.error(
                ScheduleEntityKind::CalculationResult,
                Some(aid.as_str().to_string()),
                Some("early_finish"),
                "INVALID_RESULT_INTERVAL",
                format!("Activity '{}' has early_start > early_finish", aid),
            );
        }
        if row.late_start > row.late_finish {
            ctx.error(
                ScheduleEntityKind::CalculationResult,
                Some(aid.as_str().to_string()),
                Some("late_finish"),
                "INVALID_RESULT_INTERVAL",
                format!("Activity '{}' has late_start > late_finish", aid),
            );
        }
        for cpid in &row.critical_path_ids {
            if !path_ids.contains(cpid) {
                ctx.error(
                    ScheduleEntityKind::CalculationResult,
                    Some(aid.as_str().to_string()),
                    Some("critical_path_ids"),
                    "MISSING_CRITICAL_PATH_REFERENCE",
                    format!(
                        "Activity '{}' references unknown critical_path_id '{}'",
                        aid, cpid
                    ),
                );
            }
        }
    }
}
