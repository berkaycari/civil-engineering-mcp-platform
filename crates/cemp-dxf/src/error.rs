use cemp_geometry::GeometryError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured warning describing an entity or geometry that cannot be imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsupportedEntityWarning {
    pub entity_type: String,
    pub layer: String,
    pub handle: Option<String>,
    pub reason: String,
}

#[derive(Error, Debug, Clone, PartialEq)]
pub enum DxfError {
    #[error("DXF I/O or syntax error: {0}")]
    ParseError(String),

    #[error("Drawing is unitless ($INSUNITS=0 or missing) and no caller-provided unit override was specified")]
    UnitlessDrawingWithoutOverride,

    #[error("Unsupported or unknown DXF drawing unit code or type: {0}")]
    UnsupportedDrawingUnits(String),

    #[error(
        "Unsupported entity encountered in strict mode: type='{entity_type}', layer='{layer}', handle={handle:?}, reason='{reason}'"
    )]
    UnsupportedEntity {
        entity_type: String,
        layer: String,
        handle: Option<String>,
        reason: String,
    },

    #[error("Geometry validation failed during DXF conversion: {0}")]
    GeometryError(#[from] GeometryError),

    #[error("DXF export failed: {0}")]
    ExportError(String),

    #[error("DXF export readback verification failed: {0}")]
    ExportVerificationFailed(String),

    #[error("Stale drawing state or revision mismatch: expected fingerprint '{expected}', actual '{actual}'")]
    StaleDrawingRevision { expected: String, actual: String },

    #[error("Cyclic block reference detected: {cycle_path:?}")]
    CyclicBlockReference { cycle_path: Vec<String> },

    #[error("Invalid DXF query parameter: {0}")]
    InvalidQuery(String),

    #[error("DXF mutation validation or authorization failed: {0}")]
    MutationError(String),
}

impl From<dxf::DxfError> for DxfError {
    fn from(err: dxf::DxfError) -> Self {
        DxfError::ParseError(err.to_string())
    }
}
