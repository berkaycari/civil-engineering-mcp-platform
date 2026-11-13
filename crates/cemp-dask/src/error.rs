//! Structured error types for DASK engineering-v1 parsing, validation, and conversion.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors raised when parsing, validating, or converting DASK `engineering-v1` models.
#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DaskError {
    #[error("Missing required 'schemaVersion' field")]
    MissingSchemaVersion,

    #[error(
        "Unsupported DASK schemaVersion '{found}'; supported versions are 1.0.0 through 1.4.0"
    )]
    UnsupportedSchemaVersion { found: String },

    #[error("Invalid DASK unit '{found}' for '{field}'; expected '{expected}'")]
    InvalidUnits {
        field: &'static str,
        expected: &'static str,
        found: String,
    },

    #[error("Invalid coordinate system definition: {reason}")]
    InvalidCoordinateSystem { reason: String },

    #[error("Empty or whitespace-only ID in {entity}")]
    EmptyId { entity: &'static str },

    #[error("Duplicate ID '{id}' in {entity}")]
    DuplicateId { entity: &'static str, id: String },

    #[error("Missing reference in {entity} '{id}': target {target} '{target_id}' does not exist")]
    MissingReference {
        entity: &'static str,
        id: String,
        target: &'static str,
        target_id: String,
    },

    #[error("Non-finite numeric value (NaN or Infinity) in {entity} '{id}' field '{field}'")]
    NonFiniteValue {
        entity: &'static str,
        id: String,
        field: String,
    },

    #[error("Invalid engineering value in {entity} '{id}' field '{field}': {reason}")]
    InvalidValue {
        entity: &'static str,
        id: String,
        field: String,
        reason: String,
    },

    #[error("Unit conversion failed for {context}: {message}")]
    UnitConversion { context: String, message: String },

    #[error("Entity ID space overflow for kind '{kind}' exceeding u32::MAX")]
    IdOverflow { kind: String },

    #[error("Failed to parse DASK model JSON: {0}")]
    JsonParse(String),

    #[error("I/O error reading DASK model: {0}")]
    Io(String),
}
