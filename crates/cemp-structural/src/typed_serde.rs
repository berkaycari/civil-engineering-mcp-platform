//! Backward-compatible serde helpers for typed `cemp-units` quantities.
//!
//! Serializes using `Quantity<U>`'s native `{ "value": <f64>, "unit": "<symbol>" }` structure
//! while accepting both typed quantity objects and legacy bare finite numbers during
//! deserialization so archived fixtures and external worker payloads remain readable.

use cemp_units::{AngleRad, Quantity, Unit};
use serde::{Deserialize, Deserializer};

pub(crate) fn zero_angle() -> AngleRad {
    AngleRad::new(0.0)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum QuantityOrScalar {
    Scalar(f64),
    Quantity { value: f64, unit: String },
}

fn decode_quantity<U: Unit>(raw: QuantityOrScalar) -> Result<Quantity<U>, String> {
    match raw {
        QuantityOrScalar::Scalar(v) => Quantity::try_new(v)
            .map_err(|e| format!("Invalid numeric value for {}: {e}", U::symbol())),
        QuantityOrScalar::Quantity { value, unit } => {
            if unit != U::symbol() {
                return Err(format!(
                    "Expected unit symbol '{}', found '{}'",
                    U::symbol(),
                    unit
                ));
            }
            Quantity::try_new(value)
                .map_err(|e| format!("Invalid quantity value for {}: {e}", U::symbol()))
        }
    }
}

pub fn de_quantity_or_f64<'de, D, U: Unit>(deserializer: D) -> Result<Quantity<U>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = QuantityOrScalar::deserialize(deserializer)?;
    decode_quantity::<U>(raw).map_err(serde::de::Error::custom)
}

pub fn de_opt_quantity_or_f64<'de, D, U: Unit>(
    deserializer: D,
) -> Result<Option<Quantity<U>>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<QuantityOrScalar>::deserialize(deserializer)?;
    match opt {
        None => Ok(None),
        Some(raw) => decode_quantity::<U>(raw)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}
