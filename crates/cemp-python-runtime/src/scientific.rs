//! Scientific computing contracts and Rust pre-validation for `cemp.scientific.linear_system.solve.v1`.

use crate::error::{codes, PythonRuntimeError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OP_LINEAR_SYSTEM_SOLVE: &str = "cemp.scientific.linear_system.solve.v1";
pub const MAX_MATRIX_DIMENSION: usize = 256;

/// Explicit numerical classification attached to scientific computations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum NumericalSemanticsMode {
    ExactDecimal,
    FloatingPointApproximate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinearSystemSolveRequest {
    pub matrix_a: Vec<Vec<f64>>,
    pub vector_b: Vec<f64>,
    pub matrix_unit: String,
    pub rhs_unit: String,
    pub solution_unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition_threshold: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residual_tolerance: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScientificNumericalSemantics {
    pub mode: String,
    pub dtype: String,
    pub algorithm: String,
    pub method: String,
    pub solver_identity: String,
    pub solver_version: String,
    pub numpy_version: Option<String>,
    pub scipy_version: Option<String>,
    pub residual_tolerance: f64,
    pub condition_threshold: f64,
    pub exact_mathematical_claim: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LinearSystemMetrics {
    pub condition_estimate: f64,
    pub residual_norm_l2: f64,
    pub relative_residual: f64,
    pub finiteness_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LinearSystemSolveResult {
    pub operation_id: String,
    pub dimension: usize,
    pub solution: Vec<f64>,
    pub solution_unit: String,
    pub matrix_unit: String,
    pub rhs_unit: String,
    pub numerical_semantics: ScientificNumericalSemantics,
    pub metrics: LinearSystemMetrics,
}

/// Validates `cemp.scientific.linear_system.solve.v1` request payload before launching Python.
pub fn validate_linear_system_payload(payload: &Value) -> Result<(), PythonRuntimeError> {
    let obj = payload.as_object().ok_or_else(|| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            "Linear system payload must be a JSON object",
            false,
            None,
        )
    })?;

    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "matrix_a"
                | "vector_b"
                | "matrix_unit"
                | "rhs_unit"
                | "solution_unit"
                | "condition_threshold"
                | "residual_tolerance"
        ) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Unsupported linear system parameter '{}'", key),
                false,
                None,
            ));
        }
    }

    let matrix = obj
        .get("matrix_a")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "'matrix_a' must be a non-empty square 2D array",
                false,
                None,
            )
        })?;

    let n = matrix.len();
    if n > MAX_MATRIX_DIMENSION {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!(
                "Matrix dimension {} exceeds maximum bounded size ({})",
                n, MAX_MATRIX_DIMENSION
            ),
            false,
            None,
        ));
    }

    for (r_idx, row_val) in matrix.iter().enumerate() {
        let row = row_val.as_array().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Matrix row {} must be an array", r_idx),
                false,
                None,
            )
        })?;
        if row.len() != n {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Matrix row {} length {} != {}", r_idx, row.len(), n),
                false,
                None,
            ));
        }
        for (c_idx, cell) in row.iter().enumerate() {
            let f = cell.as_f64().ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!("matrix_a[{}][{}] must be a finite number", r_idx, c_idx),
                    false,
                    None,
                )
            })?;
            if !f.is_finite() || f.abs() > 1e100 {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!("matrix_a[{}][{}] is out of bounded range", r_idx, c_idx),
                    false,
                    None,
                ));
            }
        }
    }

    let vector = obj
        .get("vector_b")
        .and_then(|v| v.as_array())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "'vector_b' must be a non-empty 1D numeric array",
                false,
                None,
            )
        })?;

    if vector.len() != n {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!(
                "Dimension mismatch: matrix_a is {}x{}, vector_b has length {}",
                n,
                n,
                vector.len()
            ),
            false,
            None,
        ));
    }
    for (idx, cell) in vector.iter().enumerate() {
        let f = cell.as_f64().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("vector_b[{}] must be a finite number", idx),
                false,
                None,
            )
        })?;
        if !f.is_finite() || f.abs() > 1e100 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("vector_b[{}] is out of bounded range", idx),
                false,
                None,
            ));
        }
    }

    let parse_unit = |unit_field: &str| -> Result<
        (cemp_units::EngineeringUnit, [i8; 5], f64),
        PythonRuntimeError,
    > {
        let label = obj
            .get(unit_field)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                    format!(
                        "Missing required unit label '{}' (use 'dimensionless' if unitless)",
                        unit_field
                    ),
                    false,
                    None,
                )
            })?;
        if label.len() > 64 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                format!("Unit label '{}' exceeds 64 characters", unit_field),
                false,
                None,
            ));
        }
        let unit = cemp_units::EngineeringUnit::parse(label).ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                format!(
                    "Unrecognized engineering unit '{}' in '{}'; must be a typed cemp-units symbol",
                    label, unit_field
                ),
                false,
                None,
            )
        })?;
        let (exps, scale) = unit.algebraic_si_exponents_and_scale().map_err(|err| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                format!("Unsupported algebraic unit in '{}': {}", unit_field, err),
                false,
                None,
            )
        })?;
        Ok((unit, exps, scale))
    };

    let (matrix_unit, matrix_dim, matrix_scale) = parse_unit("matrix_unit")?;
    let (rhs_unit, rhs_dim, rhs_scale) = parse_unit("rhs_unit")?;
    let (sol_unit, sol_dim, sol_scale) = parse_unit("solution_unit")?;

    let product_dim = [
        matrix_dim[0] + sol_dim[0],
        matrix_dim[1] + sol_dim[1],
        matrix_dim[2] + sol_dim[2],
        matrix_dim[3] + sol_dim[3],
        matrix_dim[4] + sol_dim[4],
    ];
    if product_dim != rhs_dim {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
            format!(
                "Linear system algebraic unit dimension mismatch: A ({}) * x ({}) does not equal b ({})",
                matrix_unit.symbol(),
                sol_unit.symbol(),
                rhs_unit.symbol()
            ),
            false,
            None,
        ));
    }

    let expected_rhs_scale = matrix_scale * sol_scale;
    let rel_scale_diff =
        (expected_rhs_scale - rhs_scale).abs() / rhs_scale.abs().max(f64::MIN_POSITIVE);
    if rel_scale_diff > 1e-9 {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
            format!(
                "Linear system unit prefix scale mismatch: A ({}) * x ({}) has SI factor {:e} which does not match b ({}, factor {:e})",
                matrix_unit.symbol(),
                sol_unit.symbol(),
                expected_rhs_scale,
                rhs_unit.symbol(),
                rhs_scale
            ),
            false,
            None,
        ));
    }

    for pos_field in ["condition_threshold", "residual_tolerance"] {
        if let Some(val) = obj.get(pos_field) {
            if !val.is_null() {
                let f = val.as_f64().ok_or_else(|| {
                    PythonRuntimeError::new(
                        codes::ERR_PYTHON_REQUEST_INVALID,
                        format!("'{}' must be a finite positive number", pos_field),
                        false,
                        None,
                    )
                })?;
                if !f.is_finite() || f <= 0.0 {
                    return Err(PythonRuntimeError::new(
                        codes::ERR_PYTHON_REQUEST_INVALID,
                        format!("'{}' must be strictly positive", pos_field),
                        false,
                        None,
                    ));
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_payload(matrix_unit: &str, solution_unit: &str, rhs_unit: &str) -> Value {
        json!({
            "matrix_a": [[2.0, 0.0], [0.0, 4.0]],
            "vector_b": [6.0, 8.0],
            "matrix_unit": matrix_unit,
            "solution_unit": solution_unit,
            "rhs_unit": rhs_unit
        })
    }

    #[test]
    fn test_unit003_accepts_algebraically_consistent_units() {
        for (a, x, b) in [
            ("kN/m", "m", "kN"),
            ("N/m", "m", "N"),
            ("kN/m", "mm", "N"),
            ("MPa", "mm^2", "N"),
            ("N·m/rad", "rad", "N·m"),
            ("dimensionless", "m", "m"),
            ("rad/s", "s", "rad"),
        ] {
            let payload = sample_payload(a, x, b);
            validate_linear_system_payload(&payload)
                .unwrap_or_else(|e| panic!("Expected {} * {} = {} to pass: {:?}", a, x, b, e));
        }
    }

    #[test]
    fn test_unit003_rejects_dimension_scale_affine_and_unknown_units() {
        for (a, x, b, label) in [
            ("kN/m", "s", "kN", "dimension mismatch"),
            ("kN/m", "m", "N", "prefix scale mismatch 1000x"),
            ("N/m", "m", "kN", "prefix scale mismatch 0.001x"),
            ("1/K", "°C", "dimensionless", "affine Celsius rejected"),
            ("kN/m", "bogus_unit", "kN", "unrecognized unit rejected"),
        ] {
            let err = validate_linear_system_payload(&sample_payload(a, x, b))
                .expect_err(&format!("Expected rejection for {}", label));
            assert_eq!(err.code, codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE);
        }
    }
}
