//! Parametric engineering model contracts and Rust-authoritative unit/constraint validation.

use crate::error::{codes, PythonRuntimeError, PythonWorkerDiagnostic};
use crate::protocol::PythonVerificationState;
use cemp_units::{Dimension, EngineeringUnit};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const MODEL_ID_RECTANGULAR_SECTION: &str = "cemp.parametric.rectangular_section.v1";

/// Static contract metadata for a parametric engineering model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParametricModelSpec {
    pub model_id: String,
    pub display_name: String,
    pub algorithm_version: String,
    pub parameters: Vec<ParameterDefinition>,
    pub supported_output_length_units: Vec<String>,
}

/// Parameter definition in a parametric model contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParameterDefinition {
    pub name: String,
    pub dimension: String,
    pub required: bool,
    pub supported_units: Vec<String>,
    pub constraints: Vec<ParameterConstraint>,
}

/// Typed constraint declared for a parametric input parameter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ParameterConstraint {
    StrictlyPositive,
    MaxMagnitude { limit: String },
    PositiveInteger,
}

/// Typed scalar parameter with mandatory explicit unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParametricParameter {
    pub value: Value,
    pub unit: String,
}

/// Named parameter collection for typed parametric evaluation.
pub type ParameterSet = BTreeMap<String, ParametricParameter>;

/// Strongly typed request for evaluating a parametric model via Python worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParametricModelRequest {
    pub model_id: String,
    pub parameters: ParameterSet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_length_unit: Option<String>,
    #[serde(default = "default_model_revision")]
    pub model_revision: u64,
}

fn default_model_revision() -> u64 {
    1
}

/// Numerical arithmetic semantics metadata for parametric outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParametricNumericalSemantics {
    pub mode: String,
    pub decimal_precision: u32,
    pub rounding: String,
    pub note: String,
}

/// Single unit-annotated output quantity from parametric evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParametricModelOutput {
    pub decimal: String,
    pub value: f64,
    pub unit: String,
    pub exact_decimal: bool,
    pub formula: String,
}

pub type ParametricModelDiagnostic = PythonWorkerDiagnostic;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParametricModelProvenance {
    pub protocol_version: String,
    pub model_id: String,
    pub algorithm_version: String,
    pub model_revision: u64,
    pub input_sha256: String,
    pub output_sha256: String,
    pub default_output_length_unit_applied: bool,
    pub engineering_certified: bool,
    pub executed_at_utc: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ParametricModelResult {
    pub model_id: String,
    pub model_revision: u64,
    pub algorithm_version: String,
    pub numerical_semantics: ParametricNumericalSemantics,
    pub normalized_inputs_si: Value,
    pub outputs: BTreeMap<String, ParametricModelOutput>,
    pub diagnostics: Vec<ParametricModelDiagnostic>,
    pub provenance: ParametricModelProvenance,
    pub verification_state: PythonVerificationState,
}

/// Returns the static contract specification for `cemp.parametric.rectangular_section.v1`.
pub fn rectangular_section_spec() -> ParametricModelSpec {
    ParametricModelSpec {
        model_id: MODEL_ID_RECTANGULAR_SECTION.to_string(),
        display_name: "Rectangular Section Parametric Geometry".to_string(),
        algorithm_version: "1.0.0".to_string(),
        parameters: vec![
            ParameterDefinition {
                name: "width".to_string(),
                dimension: "Length".to_string(),
                required: true,
                supported_units: vec!["m".into(), "cm".into(), "mm".into()],
                constraints: vec![
                    ParameterConstraint::StrictlyPositive,
                    ParameterConstraint::MaxMagnitude {
                        limit: "1e9".into(),
                    },
                ],
            },
            ParameterDefinition {
                name: "height".to_string(),
                dimension: "Length".to_string(),
                required: true,
                supported_units: vec!["m".into(), "cm".into(), "mm".into()],
                constraints: vec![
                    ParameterConstraint::StrictlyPositive,
                    ParameterConstraint::MaxMagnitude {
                        limit: "1e9".into(),
                    },
                ],
            },
        ],
        supported_output_length_units: vec!["m".into(), "cm".into(), "mm".into()],
    }
}

/// Authoritative Rust-side validation for `cemp.parametric.rectangular_section.v1` JSON payload.
///
/// Validates unknown keys, `cemp-units` `Dimension::Length` membership, finite base-10 decimals,
/// positive bounds, and revision validity before launching or messaging Python.
pub fn validate_rectangular_section_payload(payload: &Value) -> Result<(), PythonRuntimeError> {
    let obj = payload.as_object().ok_or_else(|| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            "Rectangular section payload must be a JSON object",
            false,
            None,
        )
    })?;

    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "width" | "height" | "output_length_unit" | "model_revision"
        ) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Unsupported rectangular section parameter '{}'", key),
                false,
                None,
            ));
        }
    }

    validate_length_param(obj.get("width"), "width")?;
    validate_length_param(obj.get("height"), "height")?;

    if let Some(out_unit_val) = obj.get("output_length_unit") {
        if !out_unit_val.is_null() {
            let out_unit = out_unit_val.as_str().ok_or_else(|| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                    "Parameter 'output_length_unit' must be a unit string",
                    false,
                    None,
                )
            })?;
            validate_metric_length_unit(out_unit, "output_length_unit")?;
        }
    }

    if let Some(rev) = obj.get("model_revision") {
        let rev_num = rev.as_u64().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Parameter 'model_revision' must be a positive integer",
                false,
                None,
            )
        })?;
        if rev_num == 0 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Parameter 'model_revision' must be >= 1",
                false,
                None,
            ));
        }
    }

    Ok(())
}

fn validate_length_param(raw: Option<&Value>, name: &str) -> Result<(), PythonRuntimeError> {
    let param_val = raw.ok_or_else(|| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!("Missing required parameter '{}'", name),
            false,
            None,
        )
    })?;
    let param = param_val.as_object().ok_or_else(|| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!(
                "Parameter '{}' must be an object with 'value' and 'unit'",
                name
            ),
            false,
            None,
        )
    })?;
    for key in param.keys() {
        if key != "value" && key != "unit" {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Parameter '{}' contains unsupported field '{}'", name, key),
                false,
                None,
            ));
        }
    }

    let unit_str = param
        .get("unit")
        .and_then(|u| u.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
                format!(
                    "Parameter '{}' is missing explicit 'unit'; bare unitless numbers are forbidden",
                    name
                ),
                false,
                Some("Provide explicit metric length unit ('m', 'cm', or 'mm')."),
            )
        })?;

    validate_metric_length_unit(unit_str, name)?;

    let raw_val = param.get("value").ok_or_else(|| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!("Parameter '{}' is missing required 'value'", name),
            false,
            None,
        )
    })?;
    let numeric = match raw_val {
        Value::Number(n) => n.as_f64().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!("Parameter '{}' value is not a finite real number", name),
                false,
                None,
            )
        })?,
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!("Parameter '{}' value cannot be empty", name),
                    false,
                    None,
                ));
            }
            trimmed.parse::<f64>().map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "Parameter '{}' value '{}' is not a valid decimal number",
                        name, s
                    ),
                    false,
                    None,
                )
            })?
        }
        _ => {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                format!(
                    "Parameter '{}' value must be a decimal string or number",
                    name
                ),
                false,
                None,
            ));
        }
    };

    if !numeric.is_finite() || numeric <= 0.0 || numeric > 1e9 {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_REQUEST_INVALID,
            format!(
                "Parameter '{}' must be finite and within (0, 1e9], got {}",
                name, numeric
            ),
            false,
            None,
        ));
    }

    Ok(())
}

fn validate_metric_length_unit(
    unit: &str,
    field: &str,
) -> Result<EngineeringUnit, PythonRuntimeError> {
    let parsed = EngineeringUnit::parse_for_dimension(unit, Dimension::Length).map_err(|_| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
            format!(
                "Unit '{}' for '{}' is incompatible with dimension Length",
                unit, field
            ),
            false,
            Some("Supported metric length units for this model: m, cm, mm."),
        )
    })?;

    if !matches!(
        parsed,
        EngineeringUnit::M | EngineeringUnit::Cm | EngineeringUnit::Mm
    ) {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE,
            format!(
                "Unsupported length unit '{}' for '{}'; supported: m, cm, mm",
                unit, field
            ),
            false,
            None,
        ));
    }
    Ok(parsed)
}

impl ParametricModelRequest {
    pub fn to_worker_payload(&self) -> Result<Value, PythonRuntimeError> {
        if self.model_id != MODEL_ID_RECTANGULAR_SECTION {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_OPERATION_NOT_REGISTERED,
                format!("Unsupported parametric model_id '{}'", self.model_id),
                false,
                None,
            ));
        }
        let width = self.parameters.get("width").ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Missing required parameter 'width'",
                false,
                None,
            )
        })?;
        let height = self.parameters.get("height").ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_REQUEST_INVALID,
                "Missing required parameter 'height'",
                false,
                None,
            )
        })?;
        let mut obj = serde_json::Map::new();
        obj.insert("width".into(), json!(width));
        obj.insert("height".into(), json!(height));
        if let Some(u) = &self.output_length_unit {
            obj.insert("output_length_unit".into(), json!(u));
        }
        obj.insert("model_revision".into(), json!(self.model_revision));
        let val = Value::Object(obj);
        validate_rectangular_section_payload(&val)?;
        Ok(val)
    }
}
