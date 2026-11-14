//! Exact decimal monetary amounts, currency codes, cost accounts, and FX provenance.
//!
//! Binary floating-point numbers (`f32` / `f64`) are forbidden for money and
//! quantities. Monetary values use [`ExactDecimal`] (`mantissa * 10^-scale` with
//! `i128` arithmetic and canonical string serialization), and [`CostAmount`]
//! strictly separates an explicitly known zero cost from an unknown/missing cost.

use crate::ids::{CostAccountId, ProjectId};
use crate::time::{CalendarDate, TimestampUtc};
use schemars::JsonSchema;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use thiserror::Error;

/// Maximum fractional decimal scale supported by [`ExactDecimal`].
pub const MAX_DECIMAL_SCALE: u8 = 12;

/// Errors arising from exact decimal, currency, or cost operations.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CostError {
    #[error("Invalid decimal representation '{0}'")]
    InvalidDecimal(String),
    #[error("Decimal scale {0} exceeds maximum supported scale {MAX_DECIMAL_SCALE}")]
    ScaleOverflow(u8),
    #[error("Decimal arithmetic overflow")]
    ArithmeticOverflow,
    #[error("Invalid ISO-4217 currency code '{0}': expected 3 uppercase ASCII letters")]
    InvalidCurrency(String),
    #[error("Currency mismatch: expected {expected}, found {actual}")]
    CurrencyMismatch { expected: String, actual: String },
    #[error("Monetary cost cannot be negative: {0}")]
    NegativeCost(String),
    #[error("Exchange rate must be strictly positive: {0}")]
    InvalidExchangeRate(String),
    #[error("Division by zero in exact decimal arithmetic")]
    DivisionByZero,
    #[error("Invalid decimal allocation: {0}")]
    InvalidAllocation(String),
}

/// Deterministic rounding strategy used when scaling or dividing [`ExactDecimal`] values.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RoundingMode {
    /// Round halfway values away from zero (standard commercial rounding).
    HalfUp,
    /// Round halfway values to the nearest even digit (banker's rounding).
    HalfEven,
    /// Truncate fractional digits beyond target scale toward zero.
    TruncateTowardZero,
    /// Round toward negative infinity.
    Floor,
}

/// Exact base-10 decimal value stored as `(mantissa, scale)` where `value = mantissa * 10^(-scale)`.
///
/// Serializes deterministically as a canonical normalized decimal string (for example
/// `"125000.5"`, `"0"`, `"-10.25"`) so JSON interchange never suffers IEEE-754 precision loss.
#[derive(Debug, Clone, Copy, Eq)]
pub struct ExactDecimal {
    mantissa: i128,
    scale: u8,
}

impl ExactDecimal {
    /// Exact zero (`0`).
    pub const ZERO: Self = Self {
        mantissa: 0,
        scale: 0,
    };

    /// Exact one (`1`).
    pub const ONE: Self = Self {
        mantissa: 1,
        scale: 0,
    };

    /// Creates a decimal from a whole `i64` integer.
    pub const fn from_i64(value: i64) -> Self {
        Self {
            mantissa: value as i128,
            scale: 0,
        }
    }

    /// Creates a decimal from an integer mantissa and decimal scale (`0..=12`).
    pub fn from_scaled(mantissa: i128, scale: u8) -> Result<Self, CostError> {
        if scale > MAX_DECIMAL_SCALE {
            return Err(CostError::ScaleOverflow(scale));
        }
        Ok(Self { mantissa, scale }.normalized())
    }

    /// Parses an exact base-10 string such as `"1250.75"`, `"-0.5"`, or `"100"`.
    ///
    /// Rejects `NaN`, `inf`, scientific notation, underscores, or malformed inputs.
    pub fn parse(raw: &str) -> Result<Self, CostError> {
        let s = raw.trim();
        if s.is_empty() || raw != s {
            return Err(CostError::InvalidDecimal(raw.to_string()));
        }
        let (negative, unsigned) = if let Some(rest) = s.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = s.strip_prefix('+') {
            (false, rest)
        } else {
            (false, s)
        };
        if unsigned.is_empty() {
            return Err(CostError::InvalidDecimal(raw.to_string()));
        }

        let (int_part, frac_part) = match unsigned.split_once('.') {
            Some((a, b)) => {
                if b.contains('.') || (a.is_empty() && b.is_empty()) || b.is_empty() {
                    return Err(CostError::InvalidDecimal(raw.to_string()));
                }
                (a, b)
            }
            None => (unsigned, ""),
        };

        if int_part.is_empty() && frac_part.is_empty() {
            return Err(CostError::InvalidDecimal(raw.to_string()));
        }
        if !int_part.bytes().all(|b| b.is_ascii_digit())
            || !frac_part.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(CostError::InvalidDecimal(raw.to_string()));
        }
        if frac_part.len() > usize::from(MAX_DECIMAL_SCALE) {
            return Err(CostError::ScaleOverflow(frac_part.len() as u8));
        }

        let scale = frac_part.len() as u8;
        let combined = format!("{int_part}{frac_part}");
        let mut mantissa: i128 = combined
            .parse()
            .map_err(|_| CostError::InvalidDecimal(raw.to_string()))?;
        if negative && mantissa != 0 {
            mantissa = mantissa
                .checked_neg()
                .ok_or(CostError::ArithmeticOverflow)?;
        }
        Ok(Self { mantissa, scale }.normalized())
    }

    /// Normalizes trailing fractional zeros and sets scale of zero to `0`.
    pub fn normalized(mut self) -> Self {
        if self.mantissa == 0 {
            return Self::ZERO;
        }
        while self.scale > 0 && self.mantissa % 10 == 0 {
            self.mantissa /= 10;
            self.scale -= 1;
        }
        self
    }

    /// Returns the raw mantissa in canonical normalized form.
    pub const fn mantissa(self) -> i128 {
        self.mantissa
    }

    /// Returns the decimal scale (`0..=12`) in canonical normalized form.
    pub const fn scale(self) -> u8 {
        self.scale
    }

    /// Returns `true` if the value is zero.
    pub const fn is_zero(self) -> bool {
        self.mantissa == 0
    }

    /// Returns `true` if strictly negative.
    pub const fn is_negative(self) -> bool {
        self.mantissa < 0
    }

    /// Returns `true` if strictly positive.
    pub const fn is_positive(self) -> bool {
        self.mantissa > 0
    }

    fn rescale_to(self, target_scale: u8) -> Result<i128, CostError> {
        if target_scale < self.scale {
            return Err(CostError::ScaleOverflow(target_scale));
        }
        let diff = u32::from(target_scale - self.scale);
        let factor = 10_i128
            .checked_pow(diff)
            .ok_or(CostError::ArithmeticOverflow)?;
        self.mantissa
            .checked_mul(factor)
            .ok_or(CostError::ArithmeticOverflow)
    }

    /// Checked addition.
    pub fn checked_add(self, rhs: Self) -> Result<Self, CostError> {
        let target_scale = self.scale.max(rhs.scale);
        let a = self.rescale_to(target_scale)?;
        let b = rhs.rescale_to(target_scale)?;
        let sum = a.checked_add(b).ok_or(CostError::ArithmeticOverflow)?;
        Ok(Self {
            mantissa: sum,
            scale: target_scale,
        }
        .normalized())
    }

    /// Checked subtraction.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, CostError> {
        let target_scale = self.scale.max(rhs.scale);
        let a = self.rescale_to(target_scale)?;
        let b = rhs.rescale_to(target_scale)?;
        let diff = a.checked_sub(b).ok_or(CostError::ArithmeticOverflow)?;
        Ok(Self {
            mantissa: diff,
            scale: target_scale,
        }
        .normalized())
    }

    /// Checked multiplication.
    pub fn checked_mul(self, rhs: Self) -> Result<Self, CostError> {
        let combined_scale = self
            .scale
            .checked_add(rhs.scale)
            .ok_or(CostError::ArithmeticOverflow)?;
        let mut prod = self
            .mantissa
            .checked_mul(rhs.mantissa)
            .ok_or(CostError::ArithmeticOverflow)?;
        let mut scale = combined_scale;
        while scale > MAX_DECIMAL_SCALE && prod % 10 == 0 {
            prod /= 10;
            scale -= 1;
        }
        if scale > MAX_DECIMAL_SCALE {
            return Err(CostError::ScaleOverflow(scale));
        }
        Ok(Self {
            mantissa: prod,
            scale,
        }
        .normalized())
    }

    /// Checked negation.
    pub fn checked_neg(self) -> Result<Self, CostError> {
        let neg = self
            .mantissa
            .checked_neg()
            .ok_or(CostError::ArithmeticOverflow)?;
        Ok(Self {
            mantissa: neg,
            scale: self.scale,
        }
        .normalized())
    }

    /// Checked absolute value.
    pub fn abs(self) -> Result<Self, CostError> {
        if self.mantissa < 0 {
            self.checked_neg()
        } else {
            Ok(self.normalized())
        }
    }

    /// Rescales `self` to at most `target_scale` fractional digits using explicit `rounding`.
    pub fn round_to_scale(
        self,
        target_scale: u8,
        rounding: RoundingMode,
    ) -> Result<Self, CostError> {
        if target_scale > MAX_DECIMAL_SCALE {
            return Err(CostError::ScaleOverflow(target_scale));
        }
        let n = self.normalized();
        if n.scale <= target_scale {
            return Ok(n);
        }
        let drop_digits = u32::from(n.scale - target_scale);
        let divisor = 10_i128
            .checked_pow(drop_digits)
            .ok_or(CostError::ArithmeticOverflow)?;
        let rounded_mantissa = div_rem_rounded_i128(n.mantissa, divisor, rounding)?;
        Ok(Self {
            mantissa: rounded_mantissa,
            scale: target_scale,
        }
        .normalized())
    }

    /// Checked exact division rounded deterministically to `target_scale`.
    ///
    /// Uses integer cross-scaling without binary floats and fails closed on zero
    /// divisors, overflow, or invalid scale `> MAX_DECIMAL_SCALE`.
    pub fn checked_div_rounded(
        self,
        rhs: Self,
        target_scale: u8,
        rounding: RoundingMode,
    ) -> Result<Self, CostError> {
        if target_scale > MAX_DECIMAL_SCALE {
            return Err(CostError::ScaleOverflow(target_scale));
        }
        let num = self.normalized();
        let den = rhs.normalized();
        if den.mantissa == 0 {
            return Err(CostError::DivisionByZero);
        }
        if num.mantissa == 0 {
            return Ok(Self::ZERO);
        }

        // Value = (num.mantissa / den.mantissa) * 10^(den.scale - num.scale)
        // At target_scale: scaled = (num.mantissa * 10^(target_scale + den.scale - num.scale)) / den.mantissa
        let power_signed = i32::from(target_scale) + i32::from(den.scale) - i32::from(num.scale);
        let (numerator, denominator) = if power_signed >= 0 {
            let factor = 10_i128
                .checked_pow(power_signed as u32)
                .ok_or(CostError::ArithmeticOverflow)?;
            let scaled_num = num
                .mantissa
                .checked_mul(factor)
                .ok_or(CostError::ArithmeticOverflow)?;
            (scaled_num, den.mantissa)
        } else {
            let factor = 10_i128
                .checked_pow((-power_signed) as u32)
                .ok_or(CostError::ArithmeticOverflow)?;
            let scaled_den = den
                .mantissa
                .checked_mul(factor)
                .ok_or(CostError::ArithmeticOverflow)?;
            (num.mantissa, scaled_den)
        };

        let q = div_rem_rounded_i128(numerator, denominator, rounding)?;
        Ok(Self {
            mantissa: q,
            scale: target_scale,
        }
        .normalized())
    }

    /// Deterministically allocates `total` across non-negative integer `weights`
    /// rounded to `target_scale`, assigning any rounding residual to the final
    /// positive-weight bucket so `sum(allocated) == total` holds identically.
    ///
    /// Returns `(allocated_amounts, residual_assigned_to_last)`.
    pub fn allocate_proportionally(
        total: Self,
        weights: &[i128],
        target_scale: u8,
        rounding: RoundingMode,
    ) -> Result<(Vec<Self>, Self), CostError> {
        if target_scale > MAX_DECIMAL_SCALE {
            return Err(CostError::ScaleOverflow(target_scale));
        }
        if weights.is_empty() {
            return Err(CostError::InvalidAllocation(
                "Allocation weights cannot be empty".to_string(),
            ));
        }
        let mut total_weight: i128 = 0;
        let mut last_positive_idx: Option<usize> = None;
        for (idx, &w) in weights.iter().enumerate() {
            if w < 0 {
                return Err(CostError::InvalidAllocation(format!(
                    "Negative allocation weight {w} at index {idx}"
                )));
            }
            if w > 0 {
                last_positive_idx = Some(idx);
            }
            total_weight = total_weight
                .checked_add(w)
                .ok_or(CostError::ArithmeticOverflow)?;
        }
        let Some(last_idx) = last_positive_idx else {
            return Err(CostError::InvalidAllocation(
                "Total allocation weight must be strictly positive".to_string(),
            ));
        };

        let n_total = total.normalized();
        let total_weight_dec = Self {
            mantissa: total_weight,
            scale: 0,
        };

        let mut allocated = vec![Self::ZERO; weights.len()];
        let mut running_sum = Self::ZERO;

        for (idx, &w) in weights.iter().enumerate() {
            if w == 0 || idx == last_idx {
                continue;
            }
            let weighted = n_total.checked_mul(Self {
                mantissa: w,
                scale: 0,
            })?;
            let share = weighted.checked_div_rounded(total_weight_dec, target_scale, rounding)?;
            allocated[idx] = share;
            running_sum = running_sum.checked_add(share)?;
        }

        let remainder_exact = n_total.checked_sub(running_sum)?;
        let final_share_unadjusted = {
            let weighted = n_total.checked_mul(Self {
                mantissa: weights[last_idx],
                scale: 0,
            })?;
            weighted.checked_div_rounded(total_weight_dec, target_scale, rounding)?
        };
        let residual = remainder_exact.checked_sub(final_share_unadjusted)?;
        allocated[last_idx] = remainder_exact;

        Ok((allocated, residual))
    }
}

fn div_rem_rounded_i128(
    numerator: i128,
    denominator: i128,
    rounding: RoundingMode,
) -> Result<i128, CostError> {
    if denominator == 0 {
        return Err(CostError::DivisionByZero);
    }
    let result_neg = (numerator < 0) ^ (denominator < 0);
    let abs_num = numerator
        .checked_abs()
        .ok_or(CostError::ArithmeticOverflow)?;
    let abs_den = denominator
        .checked_abs()
        .ok_or(CostError::ArithmeticOverflow)?;

    let q_mag = abs_num / abs_den;
    let rem = abs_num % abs_den;

    let bump = if rem == 0 {
        false
    } else {
        match rounding {
            RoundingMode::TruncateTowardZero => false,
            RoundingMode::Floor => result_neg,
            RoundingMode::HalfUp => {
                // Compare 2 * rem >= abs_den without overflowing i128: rem >= abs_den - rem
                rem >= (abs_den - rem)
            }
            RoundingMode::HalfEven => {
                let half_floor = abs_den / 2;
                if abs_den % 2 == 0 {
                    rem > half_floor || (rem == half_floor && (q_mag % 2 == 1))
                } else {
                    rem > half_floor
                }
            }
        }
    };

    let adjusted_mag = if bump {
        q_mag.checked_add(1).ok_or(CostError::ArithmeticOverflow)?
    } else {
        q_mag
    };

    if adjusted_mag == 0 {
        return Ok(0);
    }
    if result_neg {
        adjusted_mag
            .checked_neg()
            .ok_or(CostError::ArithmeticOverflow)
    } else {
        Ok(adjusted_mag)
    }
}

impl PartialEq for ExactDecimal {
    fn eq(&self, other: &Self) -> bool {
        let a = self.normalized();
        let b = other.normalized();
        a.mantissa == b.mantissa && a.scale == b.scale
    }
}

impl std::hash::Hash for ExactDecimal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let n = self.normalized();
        n.mantissa.hash(state);
        n.scale.hash(state);
    }
}

impl Ord for ExactDecimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let a = self.normalized();
        let b = other.normalized();
        let target_scale = a.scale.max(b.scale);
        match (a.rescale_to(target_scale), b.rescale_to(target_scale)) {
            (Ok(av), Ok(bv)) => av.cmp(&bv),
            _ => {
                // Fallback sign comparison if extreme scales ever collide.
                a.mantissa.signum().cmp(&b.mantissa.signum())
            }
        }
    }
}

impl PartialOrd for ExactDecimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for ExactDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.normalized();
        if n.scale == 0 {
            return write!(f, "{}", n.mantissa);
        }
        let negative = n.mantissa < 0;
        let abs = n.mantissa.unsigned_abs();
        let divisor = 10_u128.pow(u32::from(n.scale));
        let int_part = abs / divisor;
        let frac_part = abs % divisor;
        if negative {
            write!(f, "-")?;
        }
        write!(
            f,
            "{int_part}.{frac_part:0width$}",
            width = usize::from(n.scale)
        )
    }
}

impl Serialize for ExactDecimal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ExactDecimal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DecimalVisitor;
        impl<'de> Visitor<'de> for DecimalVisitor {
            type Value = ExactDecimal;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a canonical base-10 decimal string or integer")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<ExactDecimal, E> {
                ExactDecimal::parse(value).map_err(de::Error::custom)
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<ExactDecimal, E> {
                Ok(ExactDecimal::from_i64(value))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<ExactDecimal, E> {
                ExactDecimal::from_scaled(i128::from(value), 0).map_err(de::Error::custom)
            }
        }
        deserializer.deserialize_any(DecimalVisitor)
    }
}

impl JsonSchema for ExactDecimal {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ExactDecimal".into()
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[+-]?[0-9]+(\\.[0-9]{1,12})?$",
            "description": "Exact base-10 decimal string (max 12 fractional digits)"
        })
    }
}

/// Validated 3-letter uppercase ISO-4217 currency code (e.g. `"USD"`, `"EUR"`, `"TRY"`).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct CurrencyCode(String);

impl CurrencyCode {
    /// Constructs a validated 3-letter uppercase ASCII currency code.
    pub fn new(raw: impl Into<String>) -> Result<Self, CostError> {
        let code = Self(raw.into());
        code.validate()?;
        Ok(code)
    }

    /// Returns the currency code string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Validates ISO-4217 format (3 uppercase ASCII letters).
    pub fn validate(&self) -> Result<(), CostError> {
        let bytes = self.0.as_bytes();
        if bytes.len() != 3 || !bytes.iter().all(u8::is_ascii_uppercase) {
            return Err(CostError::InvalidCurrency(self.0.clone()));
        }
        Ok(())
    }
}

impl fmt::Display for CurrencyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Exact monetary value paired with an explicit currency code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub amount: ExactDecimal,
    pub currency: CurrencyCode,
}

impl Money {
    /// Constructs a monetary amount with an explicit currency.
    pub fn new(amount: ExactDecimal, currency: CurrencyCode) -> Self {
        Self { amount, currency }
    }

    /// Constructs an explicitly known zero monetary amount in `currency`.
    pub fn zero(currency: CurrencyCode) -> Self {
        Self {
            amount: ExactDecimal::ZERO,
            currency,
        }
    }

    /// Validates currency code and non-negative amount when required.
    pub fn validate_non_negative(&self) -> Result<(), CostError> {
        self.currency.validate()?;
        if self.amount.is_negative() {
            return Err(CostError::NegativeCost(format!(
                "{} {}",
                self.amount, self.currency
            )));
        }
        Ok(())
    }
}

/// Explicit distinction between a known cost (including `0`) and an unknown/missing cost.
///
/// A missing cost must never be silently coerced to zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
pub enum CostAmount {
    /// Cost is explicitly known (including an explicitly recorded zero cost).
    Known(Money),
    /// Cost is unknown or missing from upstream data.
    Unknown {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

impl CostAmount {
    /// Constructs a known cost amount.
    pub fn known(money: Money) -> Self {
        Self::Known(money)
    }

    /// Constructs an explicitly known zero cost in `currency`.
    pub fn known_zero(currency: CurrencyCode) -> Self {
        Self::Known(Money::zero(currency))
    }

    /// Constructs an unknown/missing cost without a reason.
    pub fn unknown() -> Self {
        Self::Unknown { reason: None }
    }

    /// Constructs an unknown/missing cost with an explicit explanation.
    pub fn unknown_with_reason(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: Some(reason.into()),
        }
    }

    /// Returns `true` if cost is explicitly known.
    pub fn is_known(&self) -> bool {
        matches!(self, Self::Known(_))
    }

    /// Returns `true` if cost is unknown/missing.
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }

    /// Returns `true` if cost is explicitly known AND equal to zero.
    pub fn is_known_zero(&self) -> bool {
        matches!(self, Self::Known(m) if m.amount.is_zero())
    }

    /// Returns the inner [`Money`] if known.
    pub fn as_known(&self) -> Option<&Money> {
        match self {
            Self::Known(m) => Some(m),
            Self::Unknown { .. } => None,
        }
    }
}

/// Project cost account used for categorizing activity and resource costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostAccount {
    pub cost_account_id: CostAccountId,
    pub project_id: ProjectId,
    pub account_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_cost_account_id: Option<CostAccountId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub adapter_extensions: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
}

/// Explicit foreign-exchange conversion record with provenance metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExchangeRateRecord {
    pub source_currency: CurrencyCode,
    pub target_currency: CurrencyCode,
    /// Conversion multiplier: `amount_in_target = amount_in_source * rate`.
    pub rate: ExactDecimal,
    pub effective_date: CalendarDate,
    pub rate_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<TimestampUtc>,
}
