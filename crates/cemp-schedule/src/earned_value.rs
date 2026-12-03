//! P6-H10 Earned Value Management (EVM) Calculation Engine.
//!
//! Calculates `PV`, `EV`, `AC`, `BAC`, `CV`, `SV`, `CPI`, `SPI`, `ETC`, and `EAC`
//! strictly under declared Primavera-style WBS/project policies, keeping zero-denominator
//! indices (`AC == 0` or `PV == 0`) and `CostAmount::Unknown` explicitly distinct from `0`.

use crate::activity::ActivityStatus;
use crate::cost::{CostAmount, CostError, CurrencyCode, ExactDecimal, RoundingMode};
use crate::ids::{ActivityId, WbsId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Policy governing how Earned Value (`EV`) is derived for an activity / WBS node.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum EarnedValueMethod {
    #[default]
    PhysicalPercentComplete,
    DurationPercentComplete,
    WeightedSteps,
    ZeroHundredMilestone,
    FiftyFifty,
}

/// Policy governing how Estimate to Complete (`ETC`) and Estimate at Completion (`EAC`) are forecast.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum EacFormula {
    /// `ETC = BAC - EV`, `EAC = AC + ETC` (remaining work executes at baseline budgeted rate).
    RemainingAtBudgetedRate,
    /// `ETC = (BAC - EV) / CPI`, `EAC = BAC / CPI` (typical cost-efficiency continuation).
    #[default]
    CpiTypical,
    /// Explicit manual `ETC` override; `EAC = AC + manual_ETC`.
    ManualEtcPlusAc,
    /// `ETC = (BAC - EV) / (CPI * SPI)`, `EAC = AC + ETC` (combined cost-schedule factor).
    CpiTimesSpiComposite,
}

/// Explicit Earned Value calculation policy bound to baseline identity and forecast formula.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EarnedValuePolicy {
    pub baseline_id: String,
    pub ev_method: EarnedValueMethod,
    pub eac_formula: EacFormula,
}

/// Explicit three-state Earned Value metric distinguishing known values, zero-denominator ratios,
/// and unknown/unmeasured values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EvMetricValue {
    Known { value: ExactDecimal },
    UndefinedZeroDenominator { denominator: String },
    Unknown { reason: String },
}

/// Per-activity Earned Value input record bound cleanly to baseline and cost figures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EarnedValueActivityInput {
    pub activity_id: ActivityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<WbsId>,
    pub currency: CurrencyCode,
    pub status: ActivityStatus,
    pub planned_value_pv: CostAmount,
    pub actual_cost_ac: CostAmount,
    pub budget_at_completion_bac: CostAmount,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_percent: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_percent: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_steps_bps: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_etc: Option<ExactDecimal>,
}

/// Computed Earned Value metrics and formula provenance for a single activity or summary level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EarnedValueMetricsRow {
    pub scope_id: String,
    pub currency: CurrencyCode,
    pub pv: EvMetricValue,
    pub ev: EvMetricValue,
    pub ac: EvMetricValue,
    pub bac: EvMetricValue,
    pub cv: EvMetricValue,
    pub sv: EvMetricValue,
    pub cpi: EvMetricValue,
    pub spi: EvMetricValue,
    pub etc_val: EvMetricValue,
    pub eac: EvMetricValue,
    pub formula_provenance: String,
}

/// Complete WBS and Project Earned Value report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectEarnedValueReport {
    pub policy: EarnedValuePolicy,
    pub by_activity: BTreeMap<ActivityId, EarnedValueMetricsRow>,
    pub by_wbs: BTreeMap<(WbsId, CurrencyCode), EarnedValueMetricsRow>,
    pub by_project: BTreeMap<CurrencyCode, EarnedValueMetricsRow>,
}

/// Errors returned by Earned Value calculation on invalid percentages or currencies.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum EarnedValueError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error("Percent out of [0, 100] bounds for activity '{activity_id}': {value}")]
    InvalidPercent { activity_id: String, value: String },
    #[error("Currency mismatch on activity '{activity_id}': expected {expected}, found {actual}")]
    CurrencyMismatch {
        activity_id: String,
        expected: String,
        actual: String,
    },
}

/// Computes deterministic EVM metrics at Activity, WBS, and Project levels under `policy`.
pub fn compute_earned_value(
    policy: &EarnedValuePolicy,
    inputs: &[EarnedValueActivityInput],
) -> Result<ProjectEarnedValueReport, EarnedValueError> {
    let mut by_activity = BTreeMap::new();
    let hundred = ExactDecimal::from_i64(100);
    let ten_k = ExactDecimal::from_i64(10_000);

    struct Accum {
        pv: ExactDecimal,
        ev: ExactDecimal,
        ac: ExactDecimal,
        bac: ExactDecimal,
        manual_etc: ExactDecimal,
        has_manual_etc: bool,
        unknown_reason: Option<String>,
    }

    let mut wbs_accums: BTreeMap<(WbsId, CurrencyCode), Accum> = BTreeMap::new();
    let mut proj_accums: BTreeMap<CurrencyCode, Accum> = BTreeMap::new();

    for inp in inputs {
        let extract_money = |ca: &CostAmount| -> Result<Option<ExactDecimal>, EarnedValueError> {
            match ca {
                CostAmount::Unknown { .. } => Ok(None),
                CostAmount::Known(m) => {
                    if m.currency != inp.currency {
                        return Err(EarnedValueError::CurrencyMismatch {
                            activity_id: inp.activity_id.to_string(),
                            expected: inp.currency.to_string(),
                            actual: m.currency.to_string(),
                        });
                    }
                    Ok(Some(m.amount))
                }
            }
        };

        let pv_opt = extract_money(&inp.planned_value_pv)?;
        let ac_opt = extract_money(&inp.actual_cost_ac)?;
        let bac_opt = extract_money(&inp.budget_at_completion_bac)?;

        let ev_opt = if let Some(bac) = bac_opt {
            match policy.ev_method {
                EarnedValueMethod::PhysicalPercentComplete => {
                    if let Some(pct) = inp.physical_percent {
                        if pct.is_negative() || pct > hundred {
                            return Err(EarnedValueError::InvalidPercent {
                                activity_id: inp.activity_id.to_string(),
                                value: pct.to_string(),
                            });
                        }
                        Some(bac.checked_mul(pct)?.checked_div_rounded(
                            hundred,
                            2,
                            RoundingMode::HalfUp,
                        )?)
                    } else {
                        None
                    }
                }
                EarnedValueMethod::DurationPercentComplete => {
                    if let Some(pct) = inp.duration_percent {
                        if pct.is_negative() || pct > hundred {
                            return Err(EarnedValueError::InvalidPercent {
                                activity_id: inp.activity_id.to_string(),
                                value: pct.to_string(),
                            });
                        }
                        Some(bac.checked_mul(pct)?.checked_div_rounded(
                            hundred,
                            2,
                            RoundingMode::HalfUp,
                        )?)
                    } else {
                        None
                    }
                }
                EarnedValueMethod::WeightedSteps => {
                    if let Some(bps) = inp.weighted_steps_bps {
                        if bps > 10_000 {
                            return Err(EarnedValueError::InvalidPercent {
                                activity_id: inp.activity_id.to_string(),
                                value: format!("{bps} bps"),
                            });
                        }
                        Some(
                            bac.checked_mul(ExactDecimal::from_i64(i64::from(bps)))?
                                .checked_div_rounded(ten_k, 2, RoundingMode::HalfUp)?,
                        )
                    } else {
                        None
                    }
                }
                EarnedValueMethod::ZeroHundredMilestone => match inp.status {
                    ActivityStatus::Completed => Some(bac),
                    _ => Some(ExactDecimal::ZERO),
                },
                EarnedValueMethod::FiftyFifty => match inp.status {
                    ActivityStatus::Completed => Some(bac),
                    ActivityStatus::InProgress => Some(bac.checked_div_rounded(
                        ExactDecimal::from_i64(2),
                        2,
                        RoundingMode::HalfUp,
                    )?),
                    _ => Some(ExactDecimal::ZERO),
                },
            }
        } else {
            None
        };

        let row = build_metrics_row(
            inp.activity_id.to_string(),
            inp.currency.clone(),
            pv_opt,
            ev_opt,
            ac_opt,
            bac_opt,
            inp.manual_etc,
            policy,
        )?;
        by_activity.insert(inp.activity_id.clone(), row);

        let update_accum = |acc: &mut Accum| -> Result<(), CostError> {
            match (pv_opt, ev_opt, ac_opt, bac_opt) {
                (Some(p), Some(e), Some(a), Some(b)) => {
                    acc.pv = acc.pv.checked_add(p)?;
                    acc.ev = acc.ev.checked_add(e)?;
                    acc.ac = acc.ac.checked_add(a)?;
                    acc.bac = acc.bac.checked_add(b)?;
                    if let Some(m_etc) = inp.manual_etc {
                        acc.manual_etc = acc.manual_etc.checked_add(m_etc)?;
                        acc.has_manual_etc = true;
                    }
                }
                _ => {
                    acc.unknown_reason.get_or_insert_with(|| {
                        format!(
                            "Contains unmeasured/unknown EVM input in activity '{}'",
                            inp.activity_id
                        )
                    });
                }
            }
            Ok(())
        };

        if let Some(ref wbs_id) = inp.wbs_id {
            let acc = wbs_accums
                .entry((wbs_id.clone(), inp.currency.clone()))
                .or_insert(Accum {
                    pv: ExactDecimal::ZERO,
                    ev: ExactDecimal::ZERO,
                    ac: ExactDecimal::ZERO,
                    bac: ExactDecimal::ZERO,
                    manual_etc: ExactDecimal::ZERO,
                    has_manual_etc: false,
                    unknown_reason: None,
                });
            update_accum(acc)?;
        }
        let p_acc = proj_accums.entry(inp.currency.clone()).or_insert(Accum {
            pv: ExactDecimal::ZERO,
            ev: ExactDecimal::ZERO,
            ac: ExactDecimal::ZERO,
            bac: ExactDecimal::ZERO,
            manual_etc: ExactDecimal::ZERO,
            has_manual_etc: false,
            unknown_reason: None,
        });
        update_accum(p_acc)?;
    }

    let mut by_wbs = BTreeMap::new();
    for ((wbs_id, curr), acc) in wbs_accums {
        let row = if let Some(reason) = acc.unknown_reason {
            unknown_summary_row(wbs_id.to_string(), curr.clone(), reason, policy)
        } else {
            build_metrics_row(
                wbs_id.to_string(),
                curr.clone(),
                Some(acc.pv),
                Some(acc.ev),
                Some(acc.ac),
                Some(acc.bac),
                acc.has_manual_etc.then_some(acc.manual_etc),
                policy,
            )?
        };
        by_wbs.insert((wbs_id, curr), row);
    }

    let mut by_project = BTreeMap::new();
    for (curr, acc) in proj_accums {
        let row = if let Some(reason) = acc.unknown_reason {
            unknown_summary_row(format!("PROJECT:{curr}"), curr.clone(), reason, policy)
        } else {
            build_metrics_row(
                format!("PROJECT:{curr}"),
                curr.clone(),
                Some(acc.pv),
                Some(acc.ev),
                Some(acc.ac),
                Some(acc.bac),
                acc.has_manual_etc.then_some(acc.manual_etc),
                policy,
            )?
        };
        by_project.insert(curr, row);
    }

    // Touch BTreeSet to prevent unused warning if optimized away cleanly
    let _ = BTreeSet::<String>::new();

    Ok(ProjectEarnedValueReport {
        policy: policy.clone(),
        by_activity,
        by_wbs,
        by_project,
    })
}

fn unknown_summary_row(
    scope_id: String,
    currency: CurrencyCode,
    reason: String,
    policy: &EarnedValuePolicy,
) -> EarnedValueMetricsRow {
    let u = || EvMetricValue::Unknown {
        reason: reason.clone(),
    };
    EarnedValueMetricsRow {
        scope_id,
        currency,
        pv: u(),
        ev: u(),
        ac: u(),
        bac: u(),
        cv: u(),
        sv: u(),
        cpi: u(),
        spi: u(),
        etc_val: u(),
        eac: u(),
        formula_provenance: format!(
            "baseline={}, ev_method={:?}, eac_formula={:?} (incomplete/unknown constituent inputs)",
            policy.baseline_id, policy.ev_method, policy.eac_formula
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_metrics_row(
    scope_id: String,
    currency: CurrencyCode,
    pv_opt: Option<ExactDecimal>,
    ev_opt: Option<ExactDecimal>,
    ac_opt: Option<ExactDecimal>,
    bac_opt: Option<ExactDecimal>,
    manual_etc: Option<ExactDecimal>,
    policy: &EarnedValuePolicy,
) -> Result<EarnedValueMetricsRow, CostError> {
    let wrap_opt = |opt: Option<ExactDecimal>, label: &str| match opt {
        Some(v) => EvMetricValue::Known { value: v },
        None => EvMetricValue::Unknown {
            reason: format!("{label} missing or unknown"),
        },
    };

    let cv = match (ev_opt, ac_opt) {
        (Some(ev), Some(ac)) => EvMetricValue::Known {
            value: ev.checked_sub(ac)?,
        },
        _ => EvMetricValue::Unknown {
            reason: "EV or AC unknown".to_string(),
        },
    };

    let sv = match (ev_opt, pv_opt) {
        (Some(ev), Some(pv)) => EvMetricValue::Known {
            value: ev.checked_sub(pv)?,
        },
        _ => EvMetricValue::Unknown {
            reason: "EV or PV unknown".to_string(),
        },
    };

    let cpi_num = match (ev_opt, ac_opt) {
        (Some(ev), Some(ac)) => {
            if ac.is_zero() {
                Err(EvMetricValue::UndefinedZeroDenominator {
                    denominator: "AC".to_string(),
                })
            } else {
                Ok(ev.checked_div_rounded(ac, 4, RoundingMode::HalfUp)?)
            }
        }
        _ => Err(EvMetricValue::Unknown {
            reason: "EV or AC unknown".to_string(),
        }),
    };
    let cpi = match cpi_num {
        Ok(v) => EvMetricValue::Known { value: v },
        Err(ref e) => e.clone(),
    };

    let spi_num = match (ev_opt, pv_opt) {
        (Some(ev), Some(pv)) => {
            if pv.is_zero() {
                Err(EvMetricValue::UndefinedZeroDenominator {
                    denominator: "PV".to_string(),
                })
            } else {
                Ok(ev.checked_div_rounded(pv, 4, RoundingMode::HalfUp)?)
            }
        }
        _ => Err(EvMetricValue::Unknown {
            reason: "EV or PV unknown".to_string(),
        }),
    };
    let spi = match spi_num {
        Ok(v) => EvMetricValue::Known { value: v },
        Err(ref e) => e.clone(),
    };

    let (etc_val, eac) = match (policy.eac_formula, bac_opt, ev_opt, ac_opt) {
        (EacFormula::RemainingAtBudgetedRate, Some(bac), Some(ev), Some(ac)) => {
            let etc = bac.checked_sub(ev)?;
            let eac = ac.checked_add(etc)?;
            (
                EvMetricValue::Known { value: etc },
                EvMetricValue::Known { value: eac },
            )
        }
        (EacFormula::CpiTypical, Some(bac), Some(ev), Some(ac)) => match cpi_num {
            Ok(c) if !c.is_zero() => {
                let etc = bac
                    .checked_sub(ev)?
                    .checked_div_rounded(c, 2, RoundingMode::HalfUp)?;
                let eac = ac.checked_add(etc)?;
                (
                    EvMetricValue::Known { value: etc },
                    EvMetricValue::Known { value: eac },
                )
            }
            Ok(_) => (
                EvMetricValue::UndefinedZeroDenominator {
                    denominator: "CPI".to_string(),
                },
                EvMetricValue::UndefinedZeroDenominator {
                    denominator: "CPI".to_string(),
                },
            ),
            Err(err) => (err.clone(), err),
        },
        (EacFormula::ManualEtcPlusAc, _, _, Some(ac)) => match manual_etc {
            Some(etc) => (
                EvMetricValue::Known { value: etc },
                EvMetricValue::Known {
                    value: ac.checked_add(etc)?,
                },
            ),
            None => (
                EvMetricValue::Unknown {
                    reason: "manual_etc not supplied".to_string(),
                },
                EvMetricValue::Unknown {
                    reason: "manual_etc not supplied".to_string(),
                },
            ),
        },
        (EacFormula::CpiTimesSpiComposite, Some(bac), Some(ev), Some(ac)) => {
            match (cpi_num, spi_num) {
                (Ok(c), Ok(s)) => {
                    let prod = c.checked_mul(s)?;
                    if prod.is_zero() {
                        (
                            EvMetricValue::UndefinedZeroDenominator {
                                denominator: "CPI*SPI".to_string(),
                            },
                            EvMetricValue::UndefinedZeroDenominator {
                                denominator: "CPI*SPI".to_string(),
                            },
                        )
                    } else {
                        let etc = bac.checked_sub(ev)?.checked_div_rounded(
                            prod,
                            2,
                            RoundingMode::HalfUp,
                        )?;
                        let eac = ac.checked_add(etc)?;
                        (
                            EvMetricValue::Known { value: etc },
                            EvMetricValue::Known { value: eac },
                        )
                    }
                }
                (Err(e), _) | (_, Err(e)) => (e.clone(), e),
            }
        }
        _ => (
            EvMetricValue::Unknown {
                reason: "Missing BAC/EV/AC input".to_string(),
            },
            EvMetricValue::Unknown {
                reason: "Missing BAC/EV/AC input".to_string(),
            },
        ),
    };

    Ok(EarnedValueMetricsRow {
        scope_id,
        currency,
        pv: wrap_opt(pv_opt, "PV"),
        ev: wrap_opt(ev_opt, "EV"),
        ac: wrap_opt(ac_opt, "AC"),
        bac: wrap_opt(bac_opt, "BAC"),
        cv,
        sv,
        cpi,
        spi,
        etc_val,
        eac,
        formula_provenance: format!(
            "baseline={}, ev_method={:?}, eac_formula={:?}",
            policy.baseline_id, policy.ev_method, policy.eac_formula
        ),
    })
}
