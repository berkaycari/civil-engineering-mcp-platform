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

    for unit_field in ["matrix_unit", "rhs_unit", "solution_unit"] {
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
