//! Deterministic time-phased cash-flow distribution and S-curve generation.
//!
//! Distributes activity costs over scheduled working intervals using [`CalendarRegistry`],
//! project/calendar time zones, and exact decimal rounding with deterministic residual
//! allocation so period sums reconcile exactly to distributable totals.

use crate::activity::{Activity, ActivityStatus};
use crate::budget_engine::{ComposedProjectCosts, CostBucketSummary};
use crate::calendar_engine::{
    resolve_project_datetime, CalendarEngineError, CalendarRegistry, CompiledCalendar,
    CompiledTimeZone, DateResolutionRole,
};
use crate::cost::{CostError, CurrencyCode, ExactDecimal, RoundingMode};
use crate::ids::ActivityId;
use crate::result::ScheduleCalculationResult;
use crate::schema::ScheduleModel;
use crate::time::{CalendarDate, ScheduleTickInstant, TimeZoneId};
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, NaiveTime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

type PeriodKey = (NaiveDate, NaiveDate);
type ScenarioBucketMap =
    BTreeMap<CashFlowScenario, BTreeMap<PeriodKey, BTreeMap<CurrencyCode, ExactDecimal>>>;
type PeriodWeights = BTreeMap<PeriodKey, i128>;

/// Time-bucketing granularity for cash-flow series and S-curves.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CashFlowGranularity {
    Daily,
    /// Calendar weeks starting ISO Monday through Sunday.
    WeeklyIsoMonday,
    Monthly,
}

/// Cash-flow projection scenario.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CashFlowScenario {
    PlannedEarly,
    PlannedLate,
    Actual,
    RemainingForecast,
    ActualPlusRemaining,
}

impl CashFlowScenario {
    /// Deterministic fixed order of all supported scenarios.
    pub const ALL: [Self; 5] = [
        Self::PlannedEarly,
        Self::PlannedLate,
        Self::Actual,
        Self::RemainingForecast,
        Self::ActualPlusRemaining,
    ];
}

/// Strategy applied when spreading an activity amount over time.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CostDistributionMethod {
    LinearWorkingTime,
    MilestoneEventDate,
    ActualIntervalLinear,
    ActualCalendarElapsedFallback,
}

/// Errors raised during cash-flow modeling.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CashFlowError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error(transparent)]
    Calendar(#[from] CalendarEngineError),
    #[error("No valid time zone available for cash-flow bucketing")]
    MissingTimeZone,
    #[error(
        "Invalid actual interval on activity '{activity_id}': actual_finish precedes actual_start"
    )]
    InvertedActualInterval { activity_id: ActivityId },
}

/// Configuration for cash-flow distribution and rounding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowConfig {
    pub granularity: CashFlowGranularity,
    /// Fractional decimal scale for period allocations (default `2`, up to `12`).
    pub allocation_scale: u8,
    /// Deterministic rounding rule (default `HalfUp`).
    pub rounding: RoundingMode,
}

impl Default for CashFlowConfig {
    fn default() -> Self {
        Self {
            granularity: CashFlowGranularity::Monthly,
            allocation_scale: 2,
            rounding: RoundingMode::HalfUp,
        }
    }
}

/// Unambiguous time-ordered calendar period in the bucket time zone.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowPeriod {
    pub start_date: CalendarDate,
    pub end_date_exclusive: CalendarDate,
    pub period_id: String,
    pub start_instant: ScheduleTickInstant,
    pub end_instant: ScheduleTickInstant,
}

/// Non-cumulative periodic cost entry for one `(scenario, period)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowPeriodEntry {
    pub period: CashFlowPeriod,
    pub scenario: CashFlowScenario,
    pub amounts_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub is_complete: bool,
    pub unknown_activity_count: usize,
}

/// Cumulative S-curve point for one `(scenario, period)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CumulativeCashFlowPoint {
    pub period: CashFlowPeriod,
    pub scenario: CashFlowScenario,
    pub period_amounts_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub cumulative_amounts_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub is_complete: bool,
    pub unknown_activity_count: usize,
}

/// Activity-level note explaining non-fatal cash-flow conditions or fallbacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowActivityNotice {
    pub activity_id: ActivityId,
    pub scenario: CashFlowScenario,
    pub code: String,
    pub message: String,
}

/// Aggregated diagnostics documenting skipped, milestone, modeled, or incomplete cash-flow items.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowDiagnostics {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_missing_date_activities: Vec<ActivityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zero_duration_event_activities: Vec<ActivityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete_actual_activities: Vec<ActivityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete_forecast_activities: Vec<ActivityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_cost_activities: Vec<ActivityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<CashFlowActivityNotice>,
}

/// Complete time-phased cash-flow and S-curve output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CashFlowResult {
    pub granularity: CashFlowGranularity,
    pub time_zone: TimeZoneId,
    pub week_start_convention: String,
    pub distribution_method: CostDistributionMethod,
    pub allocation_scale: u8,
    pub rounding: RoundingMode,
    pub timeline: Vec<CashFlowPeriod>,
    pub period_series: BTreeMap<CashFlowScenario, Vec<CashFlowPeriodEntry>>,
    pub s_curves: BTreeMap<CashFlowScenario, Vec<CumulativeCashFlowPoint>>,
    /// Exact sum of period amounts across each scenario and currency for reconciliation.
    pub scenario_reconciliation_totals:
        BTreeMap<CashFlowScenario, BTreeMap<CurrencyCode, ExactDecimal>>,
    pub diagnostics: CashFlowDiagnostics,
}

/// Generates deterministic time-phased cash flows and cumulative S-curves across all scenarios.
pub fn compute_cash_flows(
    model: &ScheduleModel,
    cpm: &ScheduleCalculationResult,
    composed: &ComposedProjectCosts,
    registry: &CalendarRegistry,
    config: &CashFlowConfig,
) -> Result<CashFlowResult, CashFlowError> {
    let bucket_tz_id = resolve_bucket_timezone(model, registry)?;
    let bucket_tz = CompiledTimeZone::parse(&bucket_tz_id)?;

    let act_map: BTreeMap<ActivityId, &Activity> = model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a))
        .collect();

    let project_data_date_tick = model
        .project
        .data_date
        .as_ref()
        .map(|dt| {
            resolve_project_datetime(
                dt,
                registry.default_calendar(),
                model.project.time_zone.as_ref(),
                DateResolutionRole::StartBoundary,
                "project.data_date",
            )
        })
        .transpose()?;

    let mut scenario_buckets: ScenarioBucketMap = BTreeMap::new();
    let mut scenario_unknowns: BTreeMap<CashFlowScenario, BTreeSet<ActivityId>> = BTreeMap::new();
    let mut all_period_keys: BTreeSet<PeriodKey> = BTreeSet::new();

    for scenario in CashFlowScenario::ALL {
        scenario_buckets.insert(scenario, BTreeMap::new());
        scenario_unknowns.insert(scenario, BTreeSet::new());
    }

    let mut diagnostics = CashFlowDiagnostics::default();
    let mut skipped_missing = BTreeSet::new();
    let mut zero_dur_events = BTreeSet::new();
    let mut inc_actual = BTreeSet::new();
    let mut inc_forecast = BTreeSet::new();
    let mut unknown_acts = BTreeSet::new();

    for (act_id, comp) in &composed.activities {
        let act = act_map[act_id];
        let cal = registry.resolve_for_activity(act)?;
        let cpm_row = cpm.activity_results.get(act_id);

        // 1. PlannedEarly & PlannedLate
        if let Some(row) = cpm_row {
            distribute_scenario_bucket(
                CashFlowScenario::PlannedEarly,
                act_id,
                cal,
                row.early_start,
                row.early_finish,
                &comp.planned,
                &bucket_tz,
                &bucket_tz_id,
                config,
                false,
                &mut scenario_buckets,
                &mut scenario_unknowns,
                &mut all_period_keys,
                &mut zero_dur_events,
                &mut unknown_acts,
                &mut diagnostics.notices,
            )?;

            distribute_scenario_bucket(
                CashFlowScenario::PlannedLate,
                act_id,
                cal,
                row.late_start,
                row.late_finish,
                &comp.planned,
                &bucket_tz,
                &bucket_tz_id,
                config,
                false,
                &mut scenario_buckets,
                &mut scenario_unknowns,
                &mut all_period_keys,
                &mut zero_dur_events,
                &mut unknown_acts,
                &mut diagnostics.notices,
            )?;
        } else {
            skipped_missing.insert(act_id.clone());
            diagnostics.notices.push(CashFlowActivityNotice {
                activity_id: act_id.clone(),
                scenario: CashFlowScenario::PlannedEarly,
                code: "MISSING_CPM_SCHEDULE_DATES".to_string(),
                message: format!(
                    "Activity '{act_id}' lacks calculated CPM dates; omitted from time-phased distribution without fabricating periods"
                ),
            });
            if !comp.planned.is_complete {
                unknown_acts.insert(act_id.clone());
                scenario_unknowns
                    .get_mut(&CashFlowScenario::PlannedEarly)
                    .unwrap()
                    .insert(act_id.clone());
                scenario_unknowns
                    .get_mut(&CashFlowScenario::PlannedLate)
                    .unwrap()
                    .insert(act_id.clone());
            }
        }

        // 2. Actual
        let has_nonzero_actual = comp
            .actual
            .known_totals_by_currency
            .values()
            .any(|v| !v.is_zero());
        if !comp.actual.is_complete {
            unknown_acts.insert(act_id.clone());
            scenario_unknowns
                .get_mut(&CashFlowScenario::Actual)
                .unwrap()
                .insert(act_id.clone());
        } else if has_nonzero_actual {
            match resolve_actual_interval(act, cal, &bucket_tz_id, model, registry)? {
                Some((act_start, act_finish, is_estimated_to_data_date)) => {
                    if is_estimated_to_data_date {
                        diagnostics.notices.push(CashFlowActivityNotice {
                            activity_id: act_id.clone(),
                            scenario: CashFlowScenario::Actual,
                            code: "ACTUAL_ALLOCATED_LINEARLY_TO_DATA_DATE".to_string(),
                            message: format!(
                                "Activity '{act_id}' actual total allocated linearly across [actual_start, data_date); does not represent measured daily ledger"
                            ),
                        });
                    } else {
                        diagnostics.notices.push(CashFlowActivityNotice {
                            activity_id: act_id.clone(),
                            scenario: CashFlowScenario::Actual,
                            code: "ACTUAL_ALLOCATED_LINEARLY".to_string(),
                            message: format!(
                                "Activity '{act_id}' lump-sum actual cost allocated linearly over [actual_start, actual_finish); does not represent measured daily expenditure"
                            ),
                        });
                    }
                    distribute_scenario_bucket(
                        CashFlowScenario::Actual,
                        act_id,
                        cal,
                        act_start,
                        act_finish,
                        &comp.actual,
                        &bucket_tz,
                        &bucket_tz_id,
                        config,
                        true,
                        &mut scenario_buckets,
                        &mut scenario_unknowns,
                        &mut all_period_keys,
                        &mut zero_dur_events,
                        &mut unknown_acts,
                        &mut diagnostics.notices,
                    )?;
                }
                None => {
                    inc_actual.insert(act_id.clone());
                    scenario_unknowns
                        .get_mut(&CashFlowScenario::Actual)
                        .unwrap()
                        .insert(act_id.clone());
                    diagnostics.notices.push(CashFlowActivityNotice {
                        activity_id: act_id.clone(),
                        scenario: CashFlowScenario::Actual,
                        code: "INCOMPLETE_ACTUAL_DATE_HISTORY".to_string(),
                        message: format!(
                            "Activity '{act_id}' has known actual cost without complete actual_start/actual_finish dates"
                        ),
                    });
                }
            }
        }

        // 3. RemainingForecast
        let has_nonzero_remaining = comp
            .remaining
            .known_totals_by_currency
            .values()
            .any(|v| !v.is_zero());
        if !comp.remaining.is_complete {
            unknown_acts.insert(act_id.clone());
            scenario_unknowns
                .get_mut(&CashFlowScenario::RemainingForecast)
                .unwrap()
                .insert(act_id.clone());
        } else if has_nonzero_remaining {
            match resolve_remaining_interval(act, cal, cpm_row, project_data_date_tick)? {
                Some((rem_start, rem_finish)) => {
                    distribute_scenario_bucket(
                        CashFlowScenario::RemainingForecast,
                        act_id,
                        cal,
                        rem_start,
                        rem_finish,
                        &comp.remaining,
                        &bucket_tz,
                        &bucket_tz_id,
                        config,
                        false,
                        &mut scenario_buckets,
                        &mut scenario_unknowns,
                        &mut all_period_keys,
                        &mut zero_dur_events,
                        &mut unknown_acts,
                        &mut diagnostics.notices,
                    )?;
                }
                None => {
                    inc_forecast.insert(act_id.clone());
                    scenario_unknowns
                        .get_mut(&CashFlowScenario::RemainingForecast)
                        .unwrap()
                        .insert(act_id.clone());
                    diagnostics.notices.push(CashFlowActivityNotice {
                        activity_id: act_id.clone(),
                        scenario: CashFlowScenario::RemainingForecast,
                        code: "INCOMPLETE_REMAINING_FORECAST".to_string(),
                        message: format!(
                            "Activity '{act_id}' has remaining cost without a valid remaining forecast window at/after data_date"
                        ),
                    });
                }
            }
        }
    }

    // 4. Combined Actual + RemainingForecast scenario
    let combined_unknowns: BTreeSet<ActivityId> = scenario_unknowns[&CashFlowScenario::Actual]
        .union(&scenario_unknowns[&CashFlowScenario::RemainingForecast])
        .cloned()
        .collect();
    scenario_unknowns.insert(CashFlowScenario::ActualPlusRemaining, combined_unknowns);

    let mut combined_map: BTreeMap<(NaiveDate, NaiveDate), BTreeMap<CurrencyCode, ExactDecimal>> =
        BTreeMap::new();
    for src_scen in [
        CashFlowScenario::Actual,
        CashFlowScenario::RemainingForecast,
    ] {
        for (pkey, cur_map) in &scenario_buckets[&src_scen] {
            let dst_cur = combined_map.entry(*pkey).or_default();
            for (curr, amt) in cur_map {
                let entry = dst_cur.entry(curr.clone()).or_insert(ExactDecimal::ZERO);
                *entry = entry.checked_add(*amt)?;
            }
        }
    }
    scenario_buckets.insert(CashFlowScenario::ActualPlusRemaining, combined_map);

    // 5. Materialize ordered timeline, per-period entries, S-curves, and reconciliation totals
    let mut timeline = Vec::with_capacity(all_period_keys.len());
    let mut period_meta_map: BTreeMap<(NaiveDate, NaiveDate), CashFlowPeriod> = BTreeMap::new();
    for &(start_d, end_d) in &all_period_keys {
        let period = build_period(
            start_d,
            end_d,
            config.granularity,
            &bucket_tz,
            &bucket_tz_id,
        )?;
        period_meta_map.insert((start_d, end_d), period.clone());
        timeline.push(period);
    }

    let mut period_series = BTreeMap::new();
    let mut s_curves = BTreeMap::new();
    let mut scenario_reconciliation_totals = BTreeMap::new();

    for scenario in CashFlowScenario::ALL {
        let unknown_count = scenario_unknowns[&scenario].len();
        let is_complete = unknown_count == 0;
        let buckets = &scenario_buckets[&scenario];

        let mut entries = Vec::new();
        let mut s_curve_points = Vec::new();
        let mut cumulative: BTreeMap<CurrencyCode, ExactDecimal> = BTreeMap::new();
        let mut period_currencies: BTreeSet<CurrencyCode> = BTreeSet::new();

        for cur_map in buckets.values() {
            period_currencies.extend(cur_map.keys().cloned());
        }

        for &(start_d, end_d) in &all_period_keys {
            let period = period_meta_map[&(start_d, end_d)].clone();
            let raw_amounts = buckets.get(&(start_d, end_d)).cloned().unwrap_or_default();

            if !raw_amounts.is_empty() {
                entries.push(CashFlowPeriodEntry {
                    period: period.clone(),
                    scenario,
                    amounts_by_currency: raw_amounts.clone(),
                    is_complete,
                    unknown_activity_count: unknown_count,
                });
            }

            if !timeline.is_empty() && (!buckets.is_empty() || !is_complete) {
                for (curr, amt) in &raw_amounts {
                    let entry = cumulative.entry(curr.clone()).or_insert(ExactDecimal::ZERO);
                    *entry = entry.checked_add(*amt)?;
                }
                let mut period_filled = BTreeMap::new();
                let mut cum_filled = BTreeMap::new();
                for curr in &period_currencies {
                    period_filled.insert(
                        curr.clone(),
                        raw_amounts.get(curr).copied().unwrap_or(ExactDecimal::ZERO),
                    );
                    cum_filled.insert(
                        curr.clone(),
                        cumulative.get(curr).copied().unwrap_or(ExactDecimal::ZERO),
                    );
                }
                s_curve_points.push(CumulativeCashFlowPoint {
                    period,
                    scenario,
                    period_amounts_by_currency: period_filled,
                    cumulative_amounts_by_currency: cum_filled,
                    is_complete,
                    unknown_activity_count: unknown_count,
                });
            }
        }

        period_series.insert(scenario, entries);
        s_curves.insert(scenario, s_curve_points);
        scenario_reconciliation_totals.insert(scenario, cumulative);
    }

    diagnostics.skipped_missing_date_activities = skipped_missing.into_iter().collect();
    diagnostics.zero_duration_event_activities = zero_dur_events.into_iter().collect();
    diagnostics.incomplete_actual_activities = inc_actual.into_iter().collect();
    diagnostics.incomplete_forecast_activities = inc_forecast.into_iter().collect();
    diagnostics.unknown_cost_activities = unknown_acts.into_iter().collect();

    Ok(CashFlowResult {
        granularity: config.granularity,
        time_zone: bucket_tz_id,
        week_start_convention: "ISO_MONDAY".to_string(),
        distribution_method: CostDistributionMethod::LinearWorkingTime,
        allocation_scale: config.allocation_scale,
        rounding: config.rounding,
        timeline,
        period_series,
        s_curves,
        scenario_reconciliation_totals,
        diagnostics,
    })
}

#[allow(clippy::too_many_arguments)]
fn distribute_scenario_bucket(
    scenario: CashFlowScenario,
    act_id: &ActivityId,
    cal: &CompiledCalendar,
    span_start: ScheduleTickInstant,
    span_end: ScheduleTickInstant,
    cost_bucket: &CostBucketSummary,
    bucket_tz: &CompiledTimeZone,
    bucket_tz_id: &TimeZoneId,
    config: &CashFlowConfig,
    is_actual_interval: bool,
    scenario_buckets: &mut ScenarioBucketMap,
    scenario_unknowns: &mut BTreeMap<CashFlowScenario, BTreeSet<ActivityId>>,
    all_period_keys: &mut BTreeSet<PeriodKey>,
    zero_dur_events: &mut BTreeSet<ActivityId>,
    unknown_acts: &mut BTreeSet<ActivityId>,
    notices: &mut Vec<CashFlowActivityNotice>,
) -> Result<(), CashFlowError> {
    if !cost_bucket.is_complete {
        unknown_acts.insert(act_id.clone());
        scenario_unknowns
            .get_mut(&scenario)
            .unwrap()
            .insert(act_id.clone());
        return Ok(());
    }

    if cost_bucket.known_totals_by_currency.is_empty() {
        return Ok(());
    }

    let (period_weights, method) = compute_period_weights(
        cal,
        span_start,
        span_end,
        bucket_tz,
        bucket_tz_id,
        config.granularity,
        is_actual_interval,
    )?;

    if method == CostDistributionMethod::MilestoneEventDate {
        zero_dur_events.insert(act_id.clone());
        notices.push(CashFlowActivityNotice {
            activity_id: act_id.clone(),
            scenario,
            code: "ZERO_DURATION_MILESTONE_EVENT_COST".to_string(),
            message: format!(
                "Zero-duration activity '{act_id}' assigned deterministically to its event period containing tick {}",
                span_start.ticks()
            ),
        });
    } else if method == CostDistributionMethod::ActualCalendarElapsedFallback {
        notices.push(CashFlowActivityNotice {
            activity_id: act_id.clone(),
            scenario,
            code: "ACTUAL_OUTSIDE_CALENDAR_WORKING_HOURS".to_string(),
            message: format!(
                "Actual interval on '{act_id}' contained 0 scheduled calendar working seconds; used elapsed calendar-day linear weights"
            ),
        });
    }

    let keys: Vec<(NaiveDate, NaiveDate)> = period_weights.keys().copied().collect();
    let weights: Vec<i128> = period_weights.values().copied().collect();
    all_period_keys.extend(keys.iter().copied());

    let dest = scenario_buckets
        .get_mut(&scenario)
        .expect("scenario bucket initialized");

    for (curr, &total_amount) in &cost_bucket.known_totals_by_currency {
        let (allocated, _residual) = ExactDecimal::allocate_proportionally(
            total_amount,
            &weights,
            config.allocation_scale,
            config.rounding,
        )?;
        for (pkey, alloc_amt) in keys.iter().zip(allocated) {
            let p_curr_map = dest.entry(*pkey).or_default();
            let entry = p_curr_map.entry(curr.clone()).or_insert(ExactDecimal::ZERO);
            *entry = entry.checked_add(alloc_amt)?;
        }
    }

    Ok(())
}

fn compute_period_weights(
    cal: &CompiledCalendar,
    span_start: ScheduleTickInstant,
    span_end: ScheduleTickInstant,
    bucket_tz: &CompiledTimeZone,
    bucket_tz_id: &TimeZoneId,
    granularity: CashFlowGranularity,
    allow_elapsed_fallback: bool,
) -> Result<(PeriodWeights, CostDistributionMethod), CashFlowError> {
    let mut weights: PeriodWeights = BTreeMap::new();

    if span_start >= span_end {
        let event_date = bucket_tz.local_date_of(span_start)?;
        let key = period_key_for_date(event_date, granularity);
        weights.insert(key, 1);
        return Ok((weights, CostDistributionMethod::MilestoneEventDate));
    }

    let cal_d_start = cal.time_zone().local_date_of(span_start)?;
    let cal_d_end = cal
        .time_zone()
        .local_date_of(ScheduleTickInstant::from_ticks(span_end.ticks() - 1))?;

    let mut cur_cal_date = cal_d_start;
    while cur_cal_date <= cal_d_end {
        let intervals = cal.day_intervals(cur_cal_date)?;
        for (iv_s, iv_e) in intervals {
            let lo = iv_s.max(span_start.ticks());
            let hi = iv_e.min(span_end.ticks());
            if hi > lo {
                add_interval_to_bucket_weights(
                    lo,
                    hi,
                    bucket_tz,
                    bucket_tz_id,
                    granularity,
                    &mut weights,
                )?;
            }
        }
        cur_cal_date = cur_cal_date
            .checked_add_signed(ChronoDuration::days(1))
            .ok_or(CalendarEngineError::DateOutOfRange)?;
    }

    let total_weight: i128 = weights.values().copied().sum();
    if total_weight == 0 {
        if allow_elapsed_fallback {
            add_interval_to_bucket_weights(
                span_start.ticks(),
                span_end.ticks(),
                bucket_tz,
                bucket_tz_id,
                granularity,
                &mut weights,
            )?;
            return Ok((
                weights,
                CostDistributionMethod::ActualCalendarElapsedFallback,
            ));
        }
        // Fallback safety for zero working seconds inside a non-zero edge span:
        let event_date = bucket_tz.local_date_of(span_start)?;
        weights.insert(period_key_for_date(event_date, granularity), 1);
        return Ok((weights, CostDistributionMethod::MilestoneEventDate));
    }

    Ok((weights, CostDistributionMethod::LinearWorkingTime))
}

fn add_interval_to_bucket_weights(
    lo: i64,
    hi: i64,
    bucket_tz: &CompiledTimeZone,
    bucket_tz_id: &TimeZoneId,
    granularity: CashFlowGranularity,
    weights: &mut BTreeMap<(NaiveDate, NaiveDate), i128>,
) -> Result<(), CashFlowError> {
    let d_lo = bucket_tz.local_date_of(ScheduleTickInstant::from_ticks(lo))?;
    let d_hi = bucket_tz.local_date_of(ScheduleTickInstant::from_ticks(hi - 1))?;

    if d_lo == d_hi {
        let key = period_key_for_date(d_lo, granularity);
        let entry = weights.entry(key).or_insert(0);
        *entry += i128::from(hi - lo);
        return Ok(());
    }

    let mut cur_d = d_lo;
    while cur_d <= d_hi {
        let next_d = cur_d
            .checked_add_signed(ChronoDuration::days(1))
            .ok_or(CalendarEngineError::DateOutOfRange)?;
        let day_s = bucket_tz
            .resolve_local(cur_d.and_time(NaiveTime::MIN), bucket_tz_id)?
            .ticks();
        let day_e = bucket_tz
            .resolve_local(next_d.and_time(NaiveTime::MIN), bucket_tz_id)?
            .ticks();
        let ov_lo = lo.max(day_s);
        let ov_hi = hi.min(day_e);
        if ov_hi > ov_lo {
            let key = period_key_for_date(cur_d, granularity);
            let entry = weights.entry(key).or_insert(0);
            *entry += i128::from(ov_hi - ov_lo);
        }
        cur_d = next_d;
    }

    Ok(())
}

fn period_key_for_date(
    date: NaiveDate,
    granularity: CashFlowGranularity,
) -> (NaiveDate, NaiveDate) {
    match granularity {
        CashFlowGranularity::Daily => (
            date,
            date.checked_add_signed(ChronoDuration::days(1))
                .expect("valid next date"),
        ),
        CashFlowGranularity::WeeklyIsoMonday => {
            let days_from_mon = i64::from(date.weekday().num_days_from_monday());
            let start = date
                .checked_sub_signed(ChronoDuration::days(days_from_mon))
                .expect("valid week start");
            let end = start
                .checked_add_signed(ChronoDuration::days(7))
                .expect("valid week end");
            (start, end)
        }
        CashFlowGranularity::Monthly => {
            let start = NaiveDate::from_ymd_opt(date.year(), date.month(), 1).expect("day 1 valid");
            let end = if date.month() == 12 {
                NaiveDate::from_ymd_opt(date.year() + 1, 1, 1).expect("next year Jan 1 valid")
            } else {
                NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1).expect("next month valid")
            };
            (start, end)
        }
    }
}

fn build_period(
    start_date: NaiveDate,
    end_date_exclusive: NaiveDate,
    granularity: CashFlowGranularity,
    tz: &CompiledTimeZone,
    tz_id: &TimeZoneId,
) -> Result<CashFlowPeriod, CashFlowError> {
    let period_id = match granularity {
        CashFlowGranularity::Daily => start_date.format("%Y-%m-%d").to_string(),
        CashFlowGranularity::WeeklyIsoMonday => {
            let iso = start_date.iso_week();
            format!("{:04}-W{:02}", iso.year(), iso.week())
        }
        CashFlowGranularity::Monthly => start_date.format("%Y-%m").to_string(),
    };
    let start_instant = tz.resolve_local(start_date.and_time(NaiveTime::MIN), tz_id)?;
    let end_instant = tz.resolve_local(end_date_exclusive.and_time(NaiveTime::MIN), tz_id)?;

    Ok(CashFlowPeriod {
        start_date: CalendarDate(start_date),
        end_date_exclusive: CalendarDate(end_date_exclusive),
        period_id,
        start_instant,
        end_instant,
    })
}

fn resolve_actual_interval(
    act: &Activity,
    cal: &CompiledCalendar,
    _bucket_tz_id: &TimeZoneId,
    model: &ScheduleModel,
    registry: &CalendarRegistry,
) -> Result<Option<(ScheduleTickInstant, ScheduleTickInstant, bool)>, CashFlowError> {
    let Some(actual_start_dt) = &act.actual_start else {
        return Ok(None);
    };
    let start = cal.resolve_schedule_date_time(
        actual_start_dt,
        DateResolutionRole::StartBoundary,
        "activity.actual_start",
    )?;

    if let Some(actual_finish_dt) = &act.actual_finish {
        let finish = cal.resolve_schedule_date_time(
            actual_finish_dt,
            DateResolutionRole::FinishBoundary,
            "activity.actual_finish",
        )?;
        if finish < start {
            return Err(CashFlowError::InvertedActualInterval {
                activity_id: act.activity_id.clone(),
            });
        }
        return Ok(Some((start, finish, false)));
    }

    if act.status == ActivityStatus::InProgress {
        if let Some(dd) = &model.project.data_date {
            let dd_tick = resolve_project_datetime(
                dd,
                registry.default_calendar(),
                model.project.time_zone.as_ref(),
                DateResolutionRole::FinishBoundary,
                "project.data_date",
            )?;
            if dd_tick >= start {
                return Ok(Some((start, dd_tick, true)));
            }
        }
    }

    Ok(None)
}

fn resolve_remaining_interval(
    act: &Activity,
    cal: &CompiledCalendar,
    cpm_row: Option<&crate::result::CpmActivityResult>,
    data_date_tick: Option<ScheduleTickInstant>,
) -> Result<Option<(ScheduleTickInstant, ScheduleTickInstant)>, CashFlowError> {
    let (es, ef) = if let Some(row) = cpm_row {
        (row.early_start, row.early_finish)
    } else if let (Some(ps), Some(pf)) = (&act.planned_start, &act.planned_finish) {
        let s = cal.resolve_schedule_date_time(
            ps,
            DateResolutionRole::StartBoundary,
            "activity.planned_start",
        )?;
        let f = cal.resolve_schedule_date_time(
            pf,
            DateResolutionRole::FinishBoundary,
            "activity.planned_finish",
        )?;
        (s, f)
    } else {
        return Ok(None);
    };

    let forecast_start = match data_date_tick {
        Some(dd) if dd > es => {
            if let Some(rem_dur) = act.remaining_duration {
                if rem_dur.is_zero() {
                    dd
                } else {
                    cal.next_working_instant(dd)?
                }
            } else {
                cal.next_working_instant(dd)?
            }
        }
        _ => es,
    };

    let forecast_finish = match act.remaining_duration {
        Some(rem_dur) if !rem_dur.is_zero() && forecast_start > es => {
            cal.add_working_duration(forecast_start, rem_dur)?.max(ef)
        }
        _ => ef,
    };

    if forecast_start > forecast_finish {
        return Ok(None);
    }

    Ok(Some((forecast_start, forecast_finish)))
}

fn resolve_bucket_timezone(
    model: &ScheduleModel,
    registry: &CalendarRegistry,
) -> Result<TimeZoneId, CashFlowError> {
    if let Some(tz) = &model.project.time_zone {
        return Ok(tz.clone());
    }
    if let Some(def) = registry.default_calendar() {
        return Ok(def.calendar().time_zone.clone());
    }
    Err(CashFlowError::MissingTimeZone)
}
