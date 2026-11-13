//! Dimension-safe unit conversion helpers built exclusively on `cemp-units`.
//!
//! Ensures length (`mm -> m`), mass (`g -> kg`), angle (`deg -> rad`), area
//! (`mm² -> m²`), volume (`mm³ -> m³`), second moment of area (`mm⁴ -> m⁴`), and
//! acceleration (`g₀ -> m/s²`) are strictly isolated by physical dimension.

use crate::error::DaskError;
use cemp_units::{
    AccelerationG, AccelerationMps2, AngleDeg, AngleRad, AreaM2, AreaMm2, Dimension,
    EngineeringUnit, LengthMeter, LengthMm, MassG, MassKg, Millimeter4, Quantity,
    SecondMomentOfAreaM4, VolumeM3, VolumeMm3,
};

/// Converts a finite length in millimeters (`mm`) into SI meters (`m`).
pub fn mm_to_meters(mm: f64, context: &str) -> Result<LengthMeter, DaskError> {
    let q = LengthMm::try_new(mm).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    q.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })
}

/// Converts a strictly positive finite length in millimeters (`mm > 0`) into SI meters (`m`).
pub fn mm_positive_to_meters(mm: f64, context: &str) -> Result<LengthMeter, DaskError> {
    if !mm.is_finite() || mm <= 0.0 {
        return Err(DaskError::UnitConversion {
            context: context.to_string(),
            message: format!("positive millimeter value required, got {mm}"),
        });
    }
    mm_to_meters(mm, context)
}

/// Converts a finite mass in grams (`g`) into SI kilograms (`kg`).
///
/// Never confused with gravitational acceleration `g₀` thanks to `MassDimension`.
pub fn grams_to_kilograms(grams: f64, context: &str) -> Result<MassKg, DaskError> {
    if !grams.is_finite() || grams < 0.0 {
        return Err(DaskError::UnitConversion {
            context: context.to_string(),
            message: format!("non-negative finite mass in grams required, got {grams}"),
        });
    }
    let q = MassG::try_new(grams).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    q.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })
}

/// Converts an angle in degrees (`deg`) into SI radians (`rad`).
pub fn deg_to_radians(deg: f64, context: &str) -> Result<AngleRad, DaskError> {
    let q = AngleDeg::try_new(deg).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    q.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })
}

/// Converts seismic or base acceleration expressed as a multiple of standard gravity (`g₀`)
/// into SI `m/s²` (`1 g₀ = 9.80665 m/s²`).
pub fn gravity_g_to_mps2(g_accel: f64, context: &str) -> Result<AccelerationMps2, DaskError> {
    let q = AccelerationG::try_new(g_accel).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    q.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })
}

/// Converts a rectangular cross section defined in millimeters (`b_mm`, `d_mm`) into
/// SI section properties `(A, Iy, Iz, J)` using `cemp-units` area & inertia types.
pub fn rectangular_section_mm_to_si(
    b_mm: f64,
    d_mm: f64,
    context: &str,
) -> Result<
    (
        AreaM2,
        SecondMomentOfAreaM4,
        SecondMomentOfAreaM4,
        SecondMomentOfAreaM4,
    ),
    DaskError,
> {
    if !b_mm.is_finite() || b_mm <= 0.0 || !d_mm.is_finite() || d_mm <= 0.0 {
        return Err(DaskError::UnitConversion {
            context: context.to_string(),
            message: format!("section breadth and depth must be > 0, got {b_mm} x {d_mm} mm"),
        });
    }
    let area_mm2 = AreaMm2::try_new(b_mm * d_mm).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    let area_m2: AreaM2 = area_mm2.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;

    // Strong/weak axes matching RFEM/CEMP convention: Iy = b*d^3/12, Iz = d*b^3/12
    let iy_mm4 = Quantity::<Millimeter4>::try_new(b_mm * d_mm.powi(3) / 12.0).map_err(|e| {
        DaskError::UnitConversion {
            context: context.to_string(),
            message: e.to_string(),
        }
    })?;
    let iz_mm4 = Quantity::<Millimeter4>::try_new(d_mm * b_mm.powi(3) / 12.0).map_err(|e| {
        DaskError::UnitConversion {
            context: context.to_string(),
            message: e.to_string(),
        }
    })?;
    // Saint-Venant rectangular torsion approximation J = a * b^3 * (1/3 - 0.21*(b/a)*(1 - (b/a)^4/12))
    let (long_side, short_side) = if b_mm >= d_mm {
        (b_mm, d_mm)
    } else {
        (d_mm, b_mm)
    };
    let ratio = short_side / long_side;
    let j_val_mm4 =
        long_side * short_side.powi(3) * (1.0 / 3.0 - 0.21 * ratio * (1.0 - ratio.powi(4) / 12.0));
    let j_mm4 =
        Quantity::<Millimeter4>::try_new(j_val_mm4).map_err(|e| DaskError::UnitConversion {
            context: context.to_string(),
            message: e.to_string(),
        })?;

    let iy: SecondMomentOfAreaM4 = iy_mm4.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    let iz: SecondMomentOfAreaM4 = iz_mm4.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    let j: SecondMomentOfAreaM4 = j_mm4.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;

    Ok((area_m2, iy, iz, j))
}

/// Converts box dimensions in millimeters (`dx, dy, dz`) into SI meters `[m; 3]`
/// and box volume in SI `m³`.
pub fn box_size_mm_to_si(
    size_mm: [f64; 3],
    context: &str,
) -> Result<([LengthMeter; 3], VolumeM3), DaskError> {
    let sx = mm_positive_to_meters(size_mm[0], context)?;
    let sy = mm_positive_to_meters(size_mm[1], context)?;
    let sz = mm_positive_to_meters(size_mm[2], context)?;
    let vol_mm3 = VolumeMm3::try_new(size_mm[0] * size_mm[1] * size_mm[2]).map_err(|e| {
        DaskError::UnitConversion {
            context: context.to_string(),
            message: e.to_string(),
        }
    })?;
    let vol_m3: VolumeM3 = vol_mm3.try_to().map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })?;
    Ok(([sx, sy, sz], vol_m3))
}

/// Converts a 3D point vector `[x_mm, y_mm, z_mm]` into SI `[LengthMeter; 3]`.
pub fn point_mm_to_meters(
    point_mm: [f64; 3],
    context: &str,
) -> Result<[LengthMeter; 3], DaskError> {
    Ok([
        mm_to_meters(point_mm[0], context)?,
        mm_to_meters(point_mm[1], context)?,
        mm_to_meters(point_mm[2], context)?,
    ])
}

/// Parses an explicit unit string within a required physical dimension (`Mass` vs
/// `Acceleration` vs `Length` vs `Angle`), rejecting cross-dimension or ambiguous uses.
pub fn parse_unit_with_dimension(
    symbol: &str,
    expected: Dimension,
    context: &str,
) -> Result<EngineeringUnit, DaskError> {
    EngineeringUnit::parse_for_dimension(symbol, expected).map_err(|e| DaskError::UnitConversion {
        context: context.to_string(),
        message: e.to_string(),
    })
}

