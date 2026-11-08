//! # CEMP DXF Adapter
//!
//! Headless DXF parsing, entity adaptation, unit normalization, and serialization
//! for the Civil Engineering MCP Platform.
//!
//! ## Architecture Principles:
//! 1. **Encapsulated Dependency:** The underlying DXF serialization engine (`dxf` crate)
//!    is completely hidden behind CEMP's geometry domain types (`cemp-geometry`).
//! 2. **Unit Discipline:** Drawings with `$INSUNITS` are converted into canonical SI meters.
//!    Unitless drawings require an explicit caller-provided override.
//! 3. **Non-Silent Diagnostics:** Unsupported entities and tilted 3D coordinates produce
//!    structured diagnostics rather than being silently discarded or flattened.

pub mod error;
pub mod reader;
pub mod units;
pub mod writer;

pub use error::{DxfError, UnsupportedEntityWarning};
pub use reader::{DxfImportOptions, DxfReader, ImportPolicy, ImportResult};
pub use units::DxfDrawingUnits;
pub use writer::{DxfExportOptions, DxfPolylineEncoding, DxfWriter};

/// Convenience function to import DXF from file.
pub fn import_dxf_file(
    path: impl AsRef<std::path::Path>,
    options: &DxfImportOptions,
) -> Result<ImportResult, DxfError> {
    DxfReader::read_from_file(path, options)
}

/// Convenience function to export geometry model to DXF file.
pub fn export_dxf_file(
    model: &cemp_geometry::GeometryModel,
    path: impl AsRef<std::path::Path>,
    options: &DxfExportOptions,
) -> Result<(), DxfError> {
    DxfWriter::write_to_file(model, path, options)
}
