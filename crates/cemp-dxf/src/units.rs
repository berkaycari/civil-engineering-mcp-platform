use crate::error::DxfError;
use dxf::enums::Units as DxfUnits;
use serde::{Deserialize, Serialize};

/// Supported drawing units for DXF import and export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DxfDrawingUnits {
    Unitless,
    Inches,
    Feet,
    Millimeters,
    Centimeters,
    Meters,
}

impl DxfDrawingUnits {
    /// Multiplier to convert 1 DXF drawing unit into canonical SI meters.
    pub fn to_meters_factor(&self) -> Result<f64, DxfError> {
        match self {
            DxfDrawingUnits::Meters => Ok(1.0),
            DxfDrawingUnits::Millimeters => Ok(0.001),
            DxfDrawingUnits::Centimeters => Ok(0.01),
            DxfDrawingUnits::Inches => Ok(0.0254),
            DxfDrawingUnits::Feet => Ok(0.3048),
            DxfDrawingUnits::Unitless => Err(DxfError::UnitlessDrawingWithoutOverride),
        }
    }

    /// Maps low-level DXF crate `$INSUNITS` enum to `DxfDrawingUnits`.
    pub fn from_dxf_units(units: DxfUnits) -> Result<Self, DxfError> {
        match units {
            DxfUnits::Unitless => Ok(DxfDrawingUnits::Unitless),
            DxfUnits::Inches => Ok(DxfDrawingUnits::Inches),
            DxfUnits::Feet => Ok(DxfDrawingUnits::Feet),
            DxfUnits::Millimeters => Ok(DxfDrawingUnits::Millimeters),
            DxfUnits::Centimeters => Ok(DxfDrawingUnits::Centimeters),
            DxfUnits::Meters => Ok(DxfDrawingUnits::Meters),
            other => Err(DxfError::UnsupportedDrawingUnits(format!("{other:?}"))),
        }
    }

    /// Converts `DxfDrawingUnits` to `dxf::enums::Units` for DXF file generation.
    pub fn to_dxf_units(&self) -> Result<DxfUnits, DxfError> {
        match self {
            DxfDrawingUnits::Unitless => Ok(DxfUnits::Unitless),
            DxfDrawingUnits::Inches => Ok(DxfUnits::Inches),
            DxfDrawingUnits::Feet => Ok(DxfUnits::Feet),
            DxfDrawingUnits::Millimeters => Ok(DxfUnits::Millimeters),
            DxfDrawingUnits::Centimeters => Ok(DxfUnits::Centimeters),
            DxfDrawingUnits::Meters => Ok(DxfUnits::Meters),
        }
    }
}
