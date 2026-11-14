//! Deterministic offline foreign-exchange (FX) conversion and provenance engine.
//!
//! Operates strictly on canonical [`ExchangeRateRecord`] entries without network
//! requests or binary floating-point arithmetic.
//!
//! ## Rate Direction Convention
//!
//! Every [`ExchangeRateRecord`] specifies:
//! - `rate = target_currency_units per 1 source_currency_unit`
//! - Direct conversion: `target_amount = source_amount * rate`
//! - Inverse conversion (only when explicitly enabled via [`FxConfig::allow_inverse`]):
//!   `target_amount = source_amount / record.rate`

use crate::cost::{CostError, CurrencyCode, ExactDecimal, ExchangeRateRecord, Money, RoundingMode};
use crate::time::{CalendarDate, TimestampUtc};
use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors raised while validating or selecting foreign-exchange rates.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum FxError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error(
        "Missing applicable exchange rate for {source_currency} -> {target_currency} (as of {as_of_date:?})"
    )]
    MissingExchangeRate {
        source_currency: CurrencyCode,
        target_currency: CurrencyCode,
        as_of_date: Option<NaiveDate>,
    },
    #[error(
        "Ambiguous exchange rates for {source_currency} -> {target_currency} on effective date {effective_date}: conflicting rates {rates:?}"
    )]
    AmbiguousExchangeRate {
        source_currency: CurrencyCode,
        target_currency: CurrencyCode,
        effective_date: NaiveDate,
        rates: Vec<String>,
    },
    #[error("Invalid exchange rate record for {pair}: {reason}")]
    InvalidExchangeRateRecord { pair: String, reason: String },
}

/// Configuration controlling FX selection, inverse lookup, and rounding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FxConfig {
    /// Target fractional digits for converted monetary amounts (default `2`).
    pub target_scale: u8,
    /// Rounding policy applied during FX conversion (default `HalfUp`).
    pub rounding: RoundingMode,
    /// Whether an explicit `target -> source` record may be inverted when no direct rate applies.
    pub allow_inverse: bool,
    /// Optional reference date limiting eligible rates (`effective_date <= as_of_date`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_date: Option<CalendarDate>,
    /// Ordered list of preferred `rate_source` identifiers (earlier entries take precedence).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_priority: Vec<String>,
}

impl Default for FxConfig {
    fn default() -> Self {
        Self {
            target_scale: 2,
            rounding: RoundingMode::HalfUp,
            allow_inverse: false,
            as_of_date: None,
            source_priority: Vec::new(),
        }
    }
}

/// Complete audit record of one FX conversion operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FxConversionRecord {
    pub source_money: Money,
    pub target_money: Money,
    /// Stored rate from the chosen [`ExchangeRateRecord`].
    pub record_rate: ExactDecimal,
    /// Effective multiplier applied (`record_rate` for direct, rounded `1 / record_rate` for inverse).
    pub effective_rate: ExactDecimal,
    pub effective_date: CalendarDate,
    pub rate_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<TimestampUtc>,
    pub is_inverse: bool,
    pub rounding_mode: RoundingMode,
    /// Rounding adjustment `rounded_target - exact_unrounded_target` (always `0` for inverse/truncated beyond scale).
    pub rounding_delta: ExactDecimal,
}

/// Validates and indexes canonical [`ExchangeRateRecord`] entries for deterministic conversion.
#[derive(Debug, Clone)]
pub struct FxConverter {
    records: Vec<ExchangeRateRecord>,
    config: FxConfig,
}

impl FxConverter {
    /// Constructs a validated FX converter from project exchange-rate records.
    pub fn new(records: &[ExchangeRateRecord], config: FxConfig) -> Result<Self, FxError> {
        let mut validated = Vec::with_capacity(records.len());
        for rec in records {
            rec.source_currency.validate()?;
            rec.target_currency.validate()?;
            let pair = format!("{}->{}", rec.source_currency, rec.target_currency);
            if !rec.rate.is_positive() {
                return Err(FxError::InvalidExchangeRateRecord {
                    pair,
                    reason: format!("rate '{}' must be strictly positive", rec.rate),
                });
            }
            if rec.source_currency == rec.target_currency && rec.rate != ExactDecimal::ONE {
                return Err(FxError::InvalidExchangeRateRecord {
                    pair,
                    reason: "same-currency exchange rate must equal 1".to_string(),
                });
            }
            if rec.rate_source.trim().is_empty() {
                return Err(FxError::InvalidExchangeRateRecord {
                    pair,
                    reason: "rate_source cannot be empty".to_string(),
                });
            }
            validated.push(rec.clone());
        }

        Ok(Self {
            records: validated,
            config,
        })
    }

    /// Returns the active [`FxConfig`].
    pub fn config(&self) -> &FxConfig {
        &self.config
    }

    /// Converts `money` into `target_currency`, preserving original currency & provenance.
    pub fn convert(
        &self,
        money: &Money,
        target_currency: &CurrencyCode,
    ) -> Result<FxConversionRecord, FxError> {
        money.currency.validate()?;
        target_currency.validate()?;

        if &money.currency == target_currency {
            let rounded = money
                .amount
                .round_to_scale(self.config.target_scale, self.config.rounding)?;
            let delta = rounded.checked_sub(money.amount)?;
            return Ok(FxConversionRecord {
                source_money: money.clone(),
                target_money: Money::new(rounded, target_currency.clone()),
                record_rate: ExactDecimal::ONE,
                effective_rate: ExactDecimal::ONE,
                effective_date: self
                    .config
                    .as_of_date
                    .unwrap_or_else(|| CalendarDate(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())),
                rate_source: "IDENTITY_SAME_CURRENCY".to_string(),
                reference_id: None,
                recorded_at: None,
                is_inverse: false,
                rounding_mode: self.config.rounding,
                rounding_delta: delta,
            });
        }

        let (rec, is_inverse) = self.select_rate(&money.currency, target_currency)?;
        let (rounded, effective_rate, rounding_delta) = if !is_inverse {
            let exact = money.amount.checked_mul(rec.rate)?;
            let rounded = exact.round_to_scale(self.config.target_scale, self.config.rounding)?;
            let delta = rounded.checked_sub(exact)?;
            (rounded, rec.rate, delta)
        } else {
            let converted = money.amount.checked_div_rounded(
                rec.rate,
                self.config.target_scale,
                self.config.rounding,
            )?;
            let approx_eff_rate = ExactDecimal::ONE.checked_div_rounded(
                rec.rate,
                crate::cost::MAX_DECIMAL_SCALE.min(8),
                self.config.rounding,
            )?;
            (converted, approx_eff_rate, ExactDecimal::ZERO)
        };

        Ok(FxConversionRecord {
            source_money: money.clone(),
            target_money: Money::new(rounded, target_currency.clone()),
            record_rate: rec.rate,
            effective_rate,
            effective_date: rec.effective_date,
            rate_source: rec.rate_source.clone(),
            reference_id: rec.reference_id.clone(),
            recorded_at: rec.recorded_at,
            is_inverse,
            rounding_mode: self.config.rounding,
            rounding_delta,
        })
    }

    fn select_rate(
        &self,
        source: &CurrencyCode,
        target: &CurrencyCode,
    ) -> Result<(&ExchangeRateRecord, bool), FxError> {
        let direct: Vec<&ExchangeRateRecord> = self
            .records
            .iter()
            .filter(|r| {
                &r.source_currency == source
                    && &r.target_currency == target
                    && self
                        .config
                        .as_of_date
                        .is_none_or(|d| r.effective_date.0 <= d.0)
            })
            .collect();

        if !direct.is_empty() {
            return pick_unique_best(source, target, &direct, &self.config.source_priority)
                .map(|r| (r, false));
        }

        if self.config.allow_inverse {
            let inverse: Vec<&ExchangeRateRecord> = self
                .records
                .iter()
                .filter(|r| {
                    &r.source_currency == target
                        && &r.target_currency == source
                        && self
                            .config
                            .as_of_date
                            .is_none_or(|d| r.effective_date.0 <= d.0)
                })
                .collect();

            if !inverse.is_empty() {
                return pick_unique_best(source, target, &inverse, &self.config.source_priority)
                    .map(|r| (r, true));
            }
        }

        Err(FxError::MissingExchangeRate {
            source_currency: source.clone(),
            target_currency: target.clone(),
            as_of_date: self.config.as_of_date.map(|d| d.0),
        })
    }
}

fn pick_unique_best<'a>(
    source: &CurrencyCode,
    target: &CurrencyCode,
    candidates: &[&'a ExchangeRateRecord],
    source_priority: &[String],
) -> Result<&'a ExchangeRateRecord, FxError> {
    let best_date = candidates
        .iter()
        .map(|r| r.effective_date.0)
        .max()
        .expect("non-empty candidates");

    let on_best_date: Vec<&ExchangeRateRecord> = candidates
        .iter()
        .copied()
        .filter(|r| r.effective_date.0 == best_date)
        .collect();

    let priority_rank = |src: &str| -> usize {
        source_priority
            .iter()
            .position(|p| p == src)
            .unwrap_or(usize::MAX)
    };

    let best_rank = on_best_date
        .iter()
        .map(|r| priority_rank(&r.rate_source))
        .min()
        .expect("non-empty best-date candidates");

    let mut top: Vec<&ExchangeRateRecord> = on_best_date
        .into_iter()
        .filter(|r| priority_rank(&r.rate_source) == best_rank)
        .collect();

    let first_rate = top[0].rate;
    if top.iter().any(|r| r.rate != first_rate) {
        let mut rates: Vec<String> = top.iter().map(|r| r.rate.to_string()).collect();
        rates.sort();
        rates.dedup();
        return Err(FxError::AmbiguousExchangeRate {
            source_currency: source.clone(),
            target_currency: target.clone(),
            effective_date: best_date,
            rates,
        });
    }

    top.sort_by(|a, b| {
        (&a.rate_source, &a.reference_id, a.recorded_at).cmp(&(
            &b.rate_source,
            &b.reference_id,
            b.recorded_at,
        ))
    });
    Ok(top[0])
}
