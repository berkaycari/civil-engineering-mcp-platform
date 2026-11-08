use crate::{
    create_workbook, inspect_workbook, table_from_inspection, table_to_worksheet_spec, ExcelError,
    WorkbookSpec,
};
use cemp_geometry::{area, GeometryModel, GeometryPrimitive};
use cemp_project::Project;
use cemp_units::{
    AreaM2, EngineeringTable, EngineeringUnit, LengthMeter, MassKg, QuantityValue,
    SourceCoordinate, TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition,
    TableProvenance, TableRow, UnitError,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SourceArtifactContext {
    #[serde(default)]
    pub artifact_path: Option<String>,
    #[serde(default)]
    pub artifact_sha256: Option<String>,
    #[serde(default)]
    pub source_format: Option<String>,
    #[serde(default)]
    pub declared_units: Option<String>,
    #[serde(default)]
    pub effective_units: Option<String>,
    #[serde(default)]
    pub unit_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantitySource {
    pub project_id: String,
    pub project_revision: u64,
    pub element_id: String,
    pub source: String,
    #[serde(default)]
    pub artifact: Option<SourceArtifactContext>,
    #[serde(default)]
    pub entity_handle: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub source_entity_type: Option<String>,
}

impl QuantitySource {
    pub fn from_project(
        project: &Project,
        element_id: impl Into<String>,
        source: impl Into<String>,
    ) -> Self {
        Self {
            project_id: project.id.clone(),
            project_revision: project.revision,
            element_id: element_id.into(),
            source: source.into(),
            artifact: None,
            entity_handle: None,
            layer: None,
            source_entity_type: None,
        }
    }

    pub fn with_artifact_context(
        mut self,
        artifact: Option<SourceArtifactContext>,
        entity_handle: Option<String>,
        layer: Option<String>,
        source_entity_type: Option<String>,
    ) -> Self {
        self.artifact = artifact;
        self.entity_handle = entity_handle;
        self.layer = layer;
        self.source_entity_type = source_entity_type;
        self
    }

    fn validate(&self) -> Result<(), QuantityDiagnostic> {
        if self.project_id.trim().is_empty()
            || self.element_id.trim().is_empty()
            || self.source.trim().is_empty()
        {
            return Err(QuantityDiagnostic::MissingSource {
                element_id: self.element_id.clone(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Ord, PartialOrd)]
pub enum QuantityKind {
    ConcreteVolume,
    ReinforcementMass,
    FormworkArea,
    GeometricLength,
    GeometricArea,
    PerimeterLength,
    CircumferenceLength,
}

impl QuantityKind {
    pub fn unit(self) -> EngineeringUnit {
        match self {
            Self::ConcreteVolume => EngineeringUnit::M3,
            Self::ReinforcementMass => EngineeringUnit::Kg,
            Self::FormworkArea => EngineeringUnit::M2,
            Self::GeometricLength => EngineeringUnit::M,
            Self::GeometricArea => EngineeringUnit::M2,
            Self::PerimeterLength => EngineeringUnit::M,
            Self::CircumferenceLength => EngineeringUnit::M,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ConcreteVolume => "concrete_volume",
            Self::ReinforcementMass => "reinforcement_mass",
            Self::FormworkArea => "formwork_area",
            Self::GeometricLength => "length",
            Self::GeometricArea => "area",
            Self::PerimeterLength => "perimeter",
            Self::CircumferenceLength => "circumference",
        }
    }

    pub fn parse_label(value: &str) -> Option<Self> {
        match value {
            "concrete_volume" => Some(Self::ConcreteVolume),
            "reinforcement_mass" => Some(Self::ReinforcementMass),
            "formwork_area" => Some(Self::FormworkArea),
            "length" | "geometric_length" => Some(Self::GeometricLength),
            "area" | "geometric_area" => Some(Self::GeometricArea),
            "perimeter" | "perimeter_length" => Some(Self::PerimeterLength),
            "circumference" | "circumference_length" => Some(Self::CircumferenceLength),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QuantityInput {
    Concrete {
        element_id: String,
        length: LengthMeter,
        width: LengthMeter,
        thickness: LengthMeter,
        source: Option<QuantitySource>,
    },
    ConcreteAreaThickness {
        element_id: String,
        area: AreaM2,
        thickness: LengthMeter,
        source: Option<QuantitySource>,
    },
    DirectGeometry {
        element_id: String,
        quantity_type: QuantityKind,
        value: QuantityValue,
        source: Option<QuantitySource>,
    },
    Reinforcement {
        element_id: String,
        bar_length: LengthMeter,
        bar_count: u64,
        mass_per_length_kg: f64,
        source: Option<QuantitySource>,
    },
    Formwork {
        element_id: String,
        length: LengthMeter,
        width: LengthMeter,
        source: Option<QuantitySource>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculationInput {
    pub name: String,
    pub value: String,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuantityRow {
    pub element_id: String,
    pub quantity_type: QuantityKind,
    pub inputs: Vec<CalculationInput>,
    pub formula: String,
    pub quantity: QuantityValue,
    pub source: Option<QuantitySource>,
    pub validation: ValidationStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuantityReport {
    pub project_id: String,
    pub project_revision: u64,
    pub rows: Vec<QuantityRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationStatus {
    Valid,
    StaleSource,
    InvalidSource,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum QuantityDiagnostic {
    #[error("quantity input for element '{element_id}' is missing source information")]
    MissingSource { element_id: String },
    #[error("quantity input for element '{element_id}' has a stale source revision")]
    StaleRevision { element_id: String },
    #[error("quantity input for element '{element_id}' is invalid: {message}")]
    InvalidInput { element_id: String, message: String },
    #[error("quantity arithmetic failed for element '{element_id}': {message}")]
    Arithmetic { element_id: String, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconciliationIssue {
    InvalidCalculatedTotal,
    MissingIndependentTotal,
    InvalidIndependentTotal,
    IncompatibleUnit,
    Mismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationDiagnostic {
    pub quantity_type: QuantityKind,
    pub expected: String,
    pub actual: String,
    pub issue: ReconciliationIssue,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReconciliationReport {
    pub diagnostics: Vec<ReconciliationDiagnostic>,
    pub is_consistent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum GeometryMeasurementKind {
    #[serde(alias = "length")]
    Length,
    #[serde(alias = "area")]
    Area,
    #[serde(alias = "perimeter")]
    Perimeter,
    #[serde(alias = "circumference")]
    Circumference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MeasurementPolicy {
    #[default]
    Strict,
    Permissive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeasurementCompleteness {
    Complete,
    PartialWithDiagnostics,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryMeasurementReport {
    pub measurements: Vec<GeometryMeasurement>,
    pub diagnostics: Vec<GeometryDiagnostic>,
    pub total_entity_count: usize,
    pub measured_entity_count: usize,
    pub measurement_count: usize,
    pub excluded_entity_count: usize,
    pub completeness: MeasurementCompleteness,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryMeasurement {
    pub element_id: String,
    pub kind: GeometryMeasurementKind,
    pub value: QuantityValue,
    pub source: QuantitySource,
}

#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryDiagnostic {
    #[error("geometry entity at index {index} has no source handle")]
    MissingSource { index: usize },
    #[error("geometry entity '{element_id}' has unsupported or invalid measurement: {message}")]
    Unsupported { element_id: String, message: String },
}

impl QuantityReport {
    pub const RECONCILIATION_ABSOLUTE_TOLERANCE: f64 = 1e-9;
    pub const RECONCILIATION_RELATIVE_TOLERANCE: f64 = 1e-9;

    pub fn from_project(
        project: &Project,
        inputs: &[QuantityInput],
    ) -> Result<Self, QuantityDiagnostic> {
        let mut rows = inputs
            .iter()
            .map(|input| calculate_input(input, &project.id, project.revision))
            .collect::<Result<Vec<_>, _>>()?;
        rows.sort_by(|left, right| {
            left.element_id
                .cmp(&right.element_id)
                .then(left.quantity_type.cmp(&right.quantity_type))
        });
        Ok(Self {
            project_id: project.id.clone(),
            project_revision: project.revision,
            rows,
        })
    }

    pub fn aggregate(&self) -> Result<BTreeMap<QuantityKind, QuantityValue>, QuantityDiagnostic> {
        let mut totals: BTreeMap<QuantityKind, QuantityValue> = BTreeMap::new();
        for row in &self.rows {
            let total = match totals.get(&row.quantity_type) {
                Some(current) => current.try_add(&row.quantity).map_err(|error| {
                    QuantityDiagnostic::Arithmetic {
                        element_id: row.element_id.clone(),
                        message: error.to_string(),
                    }
                })?,
                None => row.quantity.clone(),
            };
            totals.insert(row.quantity_type, total);
        }
        Ok(totals)
    }

    /// Reconciles calculated report totals across all seven quantity kinds against independent totals.
    ///
    /// # Missing Independent Total Semantics
    /// - If an independent total for a `QuantityKind` is not present in `independent`:
    ///   - When the calculated total for that kind is non-zero, it produces a `MissingIndependentTotal`
    ///     diagnostic ("missing (interpreted as zero)") and sets `is_consistent = false`.
    ///   - When the calculated total for that kind is zero (i.e. no items of this kind exist in the report),
    ///     the missing entry is interpreted as expected zero, producing no diagnostic and maintaining consistency.
    /// - If an independent total is present:
    ///   - It must have finite value (`!is_finite()` produces `InvalidIndependentTotal`).
    ///   - It must have matching physical unit (`unit() != kind.unit()` produces `IncompatibleUnit`).
    ///   - Its difference must be within `RECONCILIATION_ABSOLUTE_TOLERANCE + RECONCILIATION_RELATIVE_TOLERANCE * scale`
    ///     (otherwise producing `Mismatch`).
    pub fn reconcile(
        &self,
        independent: &BTreeMap<QuantityKind, QuantityValue>,
    ) -> ReconciliationReport {
        let calculated = match self.aggregate() {
            Ok(value) => value,
            Err(error) => {
                return ReconciliationReport {
                    diagnostics: vec![ReconciliationDiagnostic {
                        quantity_type: QuantityKind::ConcreteVolume,
                        expected: "finite aggregate".into(),
                        actual: error.to_string(),
                        issue: ReconciliationIssue::InvalidCalculatedTotal,
                        message: "calculated aggregate is invalid".into(),
                    }],
                    is_consistent: false,
                }
            }
        };
        let mut diagnostics = Vec::new();
        for kind in [
            QuantityKind::ConcreteVolume,
            QuantityKind::ReinforcementMass,
            QuantityKind::FormworkArea,
            QuantityKind::GeometricLength,
            QuantityKind::GeometricArea,
            QuantityKind::PerimeterLength,
            QuantityKind::CircumferenceLength,
        ] {
            let actual_value = calculated
                .get(&kind)
                .cloned()
                .unwrap_or_else(|| QuantityValue::new(0.0, kind.unit()).unwrap());
            let Some(expected_value) = independent.get(&kind) else {
                if actual_value.value() != 0.0 {
                    diagnostics.push(ReconciliationDiagnostic {
                        quantity_type: kind,
                        expected: "missing (interpreted as zero)".into(),
                        actual: actual_value.value().to_string(),
                        issue: ReconciliationIssue::MissingIndependentTotal,
                        message: "missing independent total is interpreted as zero".into(),
                    });
                }
                continue;
            };
            if !expected_value.value().is_finite() {
                diagnostics.push(ReconciliationDiagnostic {
                    quantity_type: kind,
                    expected: expected_value.value().to_string(),
                    actual: actual_value.value().to_string(),
                    issue: ReconciliationIssue::InvalidIndependentTotal,
                    message: "independent total must be finite".into(),
                });
                continue;
            }
            if expected_value.unit() != kind.unit() {
                diagnostics.push(ReconciliationDiagnostic {
                    quantity_type: kind,
                    expected: expected_value.unit().symbol().into(),
                    actual: kind.unit().symbol().into(),
                    issue: ReconciliationIssue::IncompatibleUnit,
                    message: "independent total unit does not match quantity kind".into(),
                });
                continue;
            }
            let difference = (expected_value.value() - actual_value.value()).abs();
            let scale = expected_value.value().abs().max(actual_value.value().abs());
            let tolerance = Self::RECONCILIATION_ABSOLUTE_TOLERANCE
                + Self::RECONCILIATION_RELATIVE_TOLERANCE * scale;
            if difference > tolerance {
                diagnostics.push(ReconciliationDiagnostic {
                    quantity_type: kind,
                    expected: expected_value.value().to_string(),
                    actual: actual_value.value().to_string(),
                    issue: ReconciliationIssue::Mismatch,
                    message: "independent total does not match calculated total".into(),
                });
            }
        }
        ReconciliationReport {
            is_consistent: diagnostics.is_empty(),
            diagnostics,
        }
    }
}

fn calculate_input(
    input: &QuantityInput,
    project_id: &str,
    project_revision: u64,
) -> Result<QuantityRow, QuantityDiagnostic> {
    let (element_id, kind, inputs, formula, quantity, source) = match input {
        QuantityInput::Concrete {
            element_id,
            length,
            width,
            thickness,
            source,
        } => {
            validate_lengths(element_id, [length, width, thickness])?;
            let source = validate_source(source, element_id, project_id, project_revision)?;
            let area = length
                .try_mul_length(*width)
                .map_err(|error| arithmetic(element_id, error))?;
            let volume = area
                .try_mul_length(*thickness)
                .map_err(|error| arithmetic(element_id, error))?;
            (
                element_id,
                QuantityKind::ConcreteVolume,
                vec![
                    input_value("length", length.value(), Some("m")),
                    input_value("width", width.value(), Some("m")),
                    input_value("thickness", thickness.value(), Some("m")),
                ],
                "length × width × thickness".into(),
                QuantityValue::new(volume.value(), EngineeringUnit::M3)
                    .map_err(|error| arithmetic(element_id, error))?,
                source,
            )
        }
        QuantityInput::Reinforcement {
            element_id,
            bar_length,
            bar_count,
            mass_per_length_kg,
            source,
        } => {
            validate_lengths(element_id, [bar_length])?;
            if *bar_count == 0 || !mass_per_length_kg.is_finite() || *mass_per_length_kg < 0.0 {
                return Err(QuantityDiagnostic::InvalidInput {
                    element_id: element_id.clone(),
                    message: "bar count must be positive and mass per length must be finite and non-negative".into(),
                });
            }
            let source = validate_source(source, element_id, project_id, project_revision)?;
            let per_bar = MassKg::try_new(*mass_per_length_kg)
                .map_err(|error| arithmetic(element_id, error))?
                .try_mul_scalar(bar_length.value())
                .map_err(|error| arithmetic(element_id, error))?;
            let mass = per_bar
                .try_mul_scalar(*bar_count as f64)
                .map_err(|error| arithmetic(element_id, error))?;
            (
                element_id,
                QuantityKind::ReinforcementMass,
                vec![
                    input_value("bar_length", bar_length.value(), Some("m")),
                    input_value("bar_count", *bar_count as f64, None),
                    input_value("mass_per_length", *mass_per_length_kg, Some("kg/m")),
                ],
                "bar_length × bar_count × mass_per_length".into(),
                QuantityValue::new(mass.value(), EngineeringUnit::Kg)
                    .map_err(|error| arithmetic(element_id, error))?,
                source,
            )
        }
        QuantityInput::ConcreteAreaThickness {
            element_id,
            area,
            thickness,
            source,
        } => {
            if !area.value().is_finite() || area.value() <= 0.0 {
                return Err(QuantityDiagnostic::InvalidInput {
                    element_id: element_id.clone(),
                    message: "area must be finite and strictly positive".into(),
                });
            }
            if !thickness.value().is_finite() || thickness.value() <= 0.0 {
                return Err(QuantityDiagnostic::InvalidInput {
                    element_id: element_id.clone(),
                    message: "thickness must be finite and strictly positive".into(),
                });
            }
            let source = validate_source(source, element_id, project_id, project_revision)?;
            let volume = area
                .try_mul_length(*thickness)
                .map_err(|error| arithmetic(element_id, error))?;
            (
                element_id,
                QuantityKind::ConcreteVolume,
                vec![
                    input_value("area", area.value(), Some("m²")),
                    input_value("thickness", thickness.value(), Some("m")),
                ],
                "area × thickness".into(),
                QuantityValue::new(volume.value(), EngineeringUnit::M3)
                    .map_err(|error| arithmetic(element_id, error))?,
                source,
            )
        }
        QuantityInput::DirectGeometry {
            element_id,
            quantity_type,
            value,
            source,
        } => {
            match quantity_type {
                QuantityKind::GeometricLength
                | QuantityKind::GeometricArea
                | QuantityKind::PerimeterLength
                | QuantityKind::CircumferenceLength => {}
                _ => {
                    return Err(QuantityDiagnostic::InvalidInput {
                        element_id: element_id.clone(),
                        message: format!(
                            "direct geometry input only supports GeometricLength, GeometricArea, PerimeterLength, or CircumferenceLength; cannot bypass dedicated calculation paths for '{:?}'",
                            quantity_type
                        ),
                    });
                }
            }
            if !value.value().is_finite() || value.value() < 0.0 {
                return Err(QuantityDiagnostic::InvalidInput {
                    element_id: element_id.clone(),
                    message: "direct quantity value must be finite and non-negative".into(),
                });
            }
            if value.unit() != quantity_type.unit() {
                return Err(QuantityDiagnostic::InvalidInput {
                    element_id: element_id.clone(),
                    message: format!(
                        "unit '{}' is incompatible with quantity type '{:?}'",
                        value.unit().symbol(),
                        quantity_type
                    ),
                });
            }
            let source = validate_source(source, element_id, project_id, project_revision)?;
            (
                element_id,
                *quantity_type,
                vec![input_value(
                    "measured_value",
                    value.value(),
                    Some(value.unit().symbol()),
                )],
                format!("direct_{}", quantity_type.label()),
                value.clone(),
                source,
            )
        }
        QuantityInput::Formwork {
            element_id,
            length,
            width,
            source,
        } => {
            validate_lengths(element_id, [length, width])?;
            let source = validate_source(source, element_id, project_id, project_revision)?;
            let area = length
                .try_mul_length(*width)
                .map_err(|error| arithmetic(element_id, error))?;
            (
                element_id,
                QuantityKind::FormworkArea,
                vec![
                    input_value("length", length.value(), Some("m")),
                    input_value("width", width.value(), Some("m")),
                ],
                "length × width".into(),
                QuantityValue::new(area.value(), EngineeringUnit::M2)
                    .map_err(|error| arithmetic(element_id, error))?,
                source,
            )
        }
    };
    Ok(QuantityRow {
        element_id: element_id.clone(),
        quantity_type: kind,
        inputs,
        formula,
        quantity,
        validation: if source
            .as_ref()
            .is_some_and(|value| value.project_revision == project_revision)
        {
            ValidationStatus::Valid
        } else {
            ValidationStatus::StaleSource
        },
        source,
    })
}

fn validate_lengths<const N: usize>(
    element_id: &str,
    values: [&LengthMeter; N],
) -> Result<(), QuantityDiagnostic> {
    if values
        .iter()
        .any(|value| !value.is_finite() || value.value() < 0.0)
    {
        return Err(QuantityDiagnostic::InvalidInput {
            element_id: element_id.into(),
            message: "lengths must be finite and non-negative".into(),
        });
    }
    Ok(())
}

fn validate_source(
    source: &Option<QuantitySource>,
    element_id: &str,
    project_id: &str,
    project_revision: u64,
) -> Result<Option<QuantitySource>, QuantityDiagnostic> {
    let source = source
        .as_ref()
        .ok_or_else(|| QuantityDiagnostic::MissingSource {
            element_id: element_id.into(),
        })?;
    source.validate()?;
    if source.element_id != element_id {
        return Err(QuantityDiagnostic::InvalidInput {
            element_id: element_id.into(),
            message: "source element_id does not match calculated element".into(),
        });
    }
    if source.project_id != project_id || source.project_revision != project_revision {
        return Err(QuantityDiagnostic::StaleRevision {
            element_id: element_id.into(),
        });
    }
    Ok(Some(source.clone()))
}

fn input_value(name: &str, value: f64, unit: Option<&'static str>) -> CalculationInput {
    CalculationInput {
        name: name.into(),
        value: value.to_string(),
        unit: unit.map(str::to_string),
    }
}

fn arithmetic(element_id: &str, error: UnitError) -> QuantityDiagnostic {
    QuantityDiagnostic::Arithmetic {
        element_id: element_id.into(),
        message: error.to_string(),
    }
}

/// Deterministically computes a collision-resistant, unambiguous element ID for a source geometry entity.
///
/// Uses length-prefixed canonical encoding across all identity fields (project ID, project revision,
/// artifact path, artifact SHA-256, layer, handle, and source entity type) hashed with SHA-256.
pub fn compute_source_entity_id(
    project_id: &str,
    project_revision: u64,
    artifact_context: Option<&SourceArtifactContext>,
    layer: &str,
    handle: &str,
    source_type: Option<&str>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"CEMP_SOURCE_ENTITY_V1\n");
    feed_len_prefixed(&mut hasher, project_id.as_bytes());
    hasher.update(project_revision.to_le_bytes());

    let artifact_path = artifact_context.and_then(|c| c.artifact_path.as_deref());
    let artifact_sha256 = artifact_context.and_then(|c| c.artifact_sha256.as_deref());
    feed_opt_len_prefixed(&mut hasher, artifact_path.map(str::as_bytes));
    feed_opt_len_prefixed(&mut hasher, artifact_sha256.map(str::as_bytes));

    feed_len_prefixed(&mut hasher, layer.as_bytes());
    feed_len_prefixed(&mut hasher, handle.as_bytes());
    feed_opt_len_prefixed(&mut hasher, source_type.map(str::as_bytes));

    let digest = hex::encode(hasher.finalize());
    format!("entity:{}", digest)
}

fn feed_len_prefixed(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn feed_opt_len_prefixed(hasher: &mut Sha256, bytes: Option<&[u8]>) {
    match bytes {
        Some(b) => {
            hasher.update([1u8]);
            feed_len_prefixed(hasher, b);
        }
        None => {
            hasher.update([0u8]);
        }
    }
}

pub fn extract_geometry_measurements_with_policy(
    model: &GeometryModel,
    project: &Project,
    artifact_context: Option<&SourceArtifactContext>,
    policy: MeasurementPolicy,
) -> Result<GeometryMeasurementReport, Vec<GeometryDiagnostic>> {
    let mut measurements = Vec::new();
    let mut diagnostics = Vec::new();
    let total_entity_count = model.entities().len();
    let mut measured_entity_indices = std::collections::BTreeSet::new();

    for (index, entity) in model.entities().iter().enumerate() {
        let Some(handle) = entity.handle() else {
            diagnostics.push(GeometryDiagnostic::MissingSource { index });
            continue;
        };

        let element_id = compute_source_entity_id(
            &project.id,
            project.revision,
            artifact_context,
            entity.layer(),
            handle,
            entity.source_type(),
        );

        let source_label = artifact_context
            .as_ref()
            .and_then(|a| a.source_format.as_deref())
            .map(|fmt| format!("{}:{}", fmt, handle))
            .unwrap_or_else(|| format!("DXF:{}", handle));

        let source = QuantitySource::from_project(project, &element_id, source_label)
            .with_artifact_context(
                artifact_context.cloned(),
                Some(handle.to_string()),
                Some(entity.layer().to_string()),
                entity.source_type().map(str::to_string),
            );

        let initial_measurement_count = measurements.len();

        match &entity.primitive {
            GeometryPrimitive::Line(line) => {
                let len_val = line.length().value();
                match QuantityValue::new(len_val, EngineeringUnit::M) {
                    Ok(val) => {
                        measurements.push(GeometryMeasurement {
                            element_id: element_id.clone(),
                            kind: GeometryMeasurementKind::Length,
                            value: val,
                            source: source.clone(),
                        });
                    }
                    Err(err) => {
                        diagnostics.push(GeometryDiagnostic::Unsupported {
                            element_id: element_id.clone(),
                            message: format!("non-finite line length: {err}"),
                        });
                    }
                }
            }
            GeometryPrimitive::Arc(arc) => {
                let len_val = arc.length().value();
                match QuantityValue::new(len_val, EngineeringUnit::M) {
                    Ok(val) => {
                        measurements.push(GeometryMeasurement {
                            element_id: element_id.clone(),
                            kind: GeometryMeasurementKind::Length,
                            value: val,
                            source: source.clone(),
                        });
                    }
                    Err(err) => {
                        diagnostics.push(GeometryDiagnostic::Unsupported {
                            element_id: element_id.clone(),
                            message: format!("non-finite arc length: {err}"),
                        });
                    }
                }
            }
            GeometryPrimitive::Polyline(polyline) => {
                let kind = if polyline.is_closed() {
                    GeometryMeasurementKind::Perimeter
                } else {
                    GeometryMeasurementKind::Length
                };
                if let Some(length) = entity.primitive.length() {
                    let len_val = length.value();
                    match QuantityValue::new(len_val, EngineeringUnit::M) {
                        Ok(val) => {
                            measurements.push(GeometryMeasurement {
                                element_id: element_id.clone(),
                                kind,
                                value: val,
                                source: source.clone(),
                            });
                        }
                        Err(err) => {
                            diagnostics.push(GeometryDiagnostic::Unsupported {
                                element_id: element_id.clone(),
                                message: format!("non-finite polyline length: {err}"),
                            });
                        }
                    }
                }
                if polyline.is_closed() {
                    match area(&entity.primitive) {
                        Ok(value) => match QuantityValue::new(value.value(), EngineeringUnit::M2) {
                            Ok(val) => {
                                measurements.push(GeometryMeasurement {
                                    element_id: element_id.clone(),
                                    kind: GeometryMeasurementKind::Area,
                                    value: val,
                                    source: source.clone(),
                                });
                            }
                            Err(err) => {
                                diagnostics.push(GeometryDiagnostic::Unsupported {
                                    element_id: element_id.clone(),
                                    message: format!("non-finite closed polyline area: {err}"),
                                });
                            }
                        },
                        Err(err) => {
                            diagnostics.push(GeometryDiagnostic::Unsupported {
                                element_id: element_id.clone(),
                                message: format!(
                                    "closed polyline area could not be calculated: {err}"
                                ),
                            });
                        }
                    }
                }
            }
            GeometryPrimitive::Circle(circle) => {
                let area_val = circle.area().value();
                match QuantityValue::new(area_val, EngineeringUnit::M2) {
                    Ok(val) => {
                        measurements.push(GeometryMeasurement {
                            element_id: element_id.clone(),
                            kind: GeometryMeasurementKind::Area,
                            value: val,
                            source: source.clone(),
                        });
                    }
                    Err(err) => {
                        diagnostics.push(GeometryDiagnostic::Unsupported {
                            element_id: element_id.clone(),
                            message: format!("non-finite circle area: {err}"),
                        });
                    }
                }
                let circ_val = circle.circumference().value();
                match QuantityValue::new(circ_val, EngineeringUnit::M) {
                    Ok(val) => {
                        measurements.push(GeometryMeasurement {
                            element_id: element_id.clone(),
                            kind: GeometryMeasurementKind::Circumference,
                            value: val,
                            source: source.clone(),
                        });
                    }
                    Err(err) => {
                        diagnostics.push(GeometryDiagnostic::Unsupported {
                            element_id: element_id.clone(),
                            message: format!("non-finite circle circumference: {err}"),
                        });
                    }
                }
            }
        }

        if measurements.len() > initial_measurement_count {
            measured_entity_indices.insert(index);
        }
    }

    let measured_entity_count = measured_entity_indices.len();
    let excluded_entity_count = total_entity_count.saturating_sub(measured_entity_count);
    let measurement_count = measurements.len();

    let completeness = if measured_entity_count == 0 {
        MeasurementCompleteness::Failed
    } else if diagnostics.is_empty() && excluded_entity_count == 0 {
        MeasurementCompleteness::Complete
    } else {
        MeasurementCompleteness::PartialWithDiagnostics
    };

    let report = GeometryMeasurementReport {
        measurements,
        diagnostics,
        total_entity_count,
        measured_entity_count,
        measurement_count,
        excluded_entity_count,
        completeness,
    };

    if policy == MeasurementPolicy::Strict && !report.diagnostics.is_empty() {
        return Err(report.diagnostics);
    }

    Ok(report)
}

pub fn extract_geometry_measurements(
    model: &GeometryModel,
    project: &Project,
) -> Result<Vec<GeometryMeasurement>, Vec<GeometryDiagnostic>> {
    let report =
        extract_geometry_measurements_with_policy(model, project, None, MeasurementPolicy::Strict)?;
    Ok(report.measurements)
}

pub fn quantity_report_table(report: &QuantityReport) -> EngineeringTable {
    quantity_report_table_for_worksheet(report, "Quantities")
}

pub fn quantity_report_table_for_worksheet(
    report: &QuantityReport,
    worksheet: &str,
) -> EngineeringTable {
    let columns = vec![
        ("quantity_type", "Quantity type", TableDataType::Text),
        ("inputs", "Calculation inputs", TableDataType::Text),
        ("formula", "Formula", TableDataType::Text),
        ("quantity", "Calculated quantity", TableDataType::Number),
        ("unit", "Unit", TableDataType::Text),
        ("source", "Source/provenance", TableDataType::Text),
        ("validation", "Validation status", TableDataType::Text),
    ];
    let mut table = EngineeringTable::new(TableDefinition {
        id: "quantity-takeoff".into(),
        name: "Quantity Takeoff Report".into(),
        worksheet: worksheet.into(),
        columns: columns
            .into_iter()
            .map(|(id, name, data_type)| TableColumn {
                id: id.into(),
                name: name.into(),
                data_type,
                required: true,
            })
            .collect(),
        provenance: Some(TableProvenance {
            project_id: Some(report.project_id.clone()),
            project_revision: Some(report.project_revision),
        }),
    });
    for row in &report.rows {
        table.add_row(TableRow {
            id: format!("{}:{}", row.element_id, row.quantity_type.label()),
            cells: vec![
                text_cell(row.quantity_type.label()),
                text_cell(serde_json::to_string(&row.inputs).unwrap_or_default()),
                text_cell(&row.formula),
                TableCell {
                    value: TableCellValue::Number(row.quantity.value()),
                    source: Some(SourceCoordinate {
                        worksheet: worksheet.into(),
                        row: 0,
                        column: 3,
                    }),
                },
                text_cell(row.quantity.unit().symbol()),
                text_cell(serde_json::to_string(&row.source).unwrap_or_default()),
                text_cell(match row.validation {
                    ValidationStatus::Valid => "valid",
                    ValidationStatus::StaleSource => "stale",
                    ValidationStatus::InvalidSource => "invalid",
                }),
            ],
        });
    }
    table
}

fn text_cell(value: impl Into<String>) -> TableCell {
    TableCell {
        value: TableCellValue::Text(value.into()),
        source: None,
    }
}

pub fn write_quantity_report(
    path: impl AsRef<Path>,
    report: &QuantityReport,
) -> Result<QuantityReport, ExcelError> {
    let table = quantity_report_table(report);
    let worksheet = table_to_worksheet_spec(&table)?;
    create_workbook(
        path.as_ref(),
        &WorkbookSpec {
            worksheets: vec![worksheet],
        },
    )?;
    read_quantity_report(path, report)
}

pub fn quantity_report_from_table(
    imported: &EngineeringTable,
    report: &QuantityReport,
) -> Result<QuantityReport, ExcelError> {
    if imported.definition.provenance
        != Some(TableProvenance {
            project_id: Some(report.project_id.clone()),
            project_revision: Some(report.project_revision),
        })
    {
        return Err(ExcelError::TableMapping(
            "quantity report provenance readback does not match source report".into(),
        ));
    }
    if imported.definition.columns.len() != 7 {
        return Err(ExcelError::TableMapping(
            "quantity report schema column count mismatch".into(),
        ));
    }
    let mut rows = Vec::new();
    for row in &imported.rows {
        let cells = &row.cells;
        if cells.len() != 7 {
            return Err(ExcelError::TableMapping(
                "quantity report row cell count mismatch".into(),
            ));
        }
        let quantity_type = QuantityKind::parse_label(match &cells[0].value {
            TableCellValue::Text(value) => value,
            _ => {
                return Err(ExcelError::TableMapping(
                    "quantity type readback failed".into(),
                ))
            }
        })
        .ok_or_else(|| ExcelError::TableMapping("quantity type readback failed".into()))?;
        let unit = match &cells[4].value {
            TableCellValue::Text(value) => EngineeringUnit::parse(value).ok_or_else(|| {
                ExcelError::TableMapping("quantity unit readback is invalid".into())
            })?,
            _ => {
                return Err(ExcelError::TableMapping(
                    "quantity unit readback is missing".into(),
                ))
            }
        };
        if unit != quantity_type.unit() {
            return Err(ExcelError::TableMapping(
                "quantity unit does not match quantity type".into(),
            ));
        }
        let quantity = match &cells[3].value {
            TableCellValue::Number(value) => QuantityValue::new(*value, quantity_type.unit())
                .map_err(|error| {
                    ExcelError::TableMapping(format!("quantity readback failed: {error}"))
                })?,
            _ => {
                return Err(ExcelError::TableMapping(
                    "quantity report readback has invalid quantity cell".into(),
                ))
            }
        };
        let source: Option<QuantitySource> = serde_json::from_str(match &cells[5].value {
            TableCellValue::Text(value) => value,
            _ => "",
        })
        .map_err(|error| {
            ExcelError::TableMapping(format!("quantity source readback failed: {error}"))
        })?;
        let expected_suffix = format!(":{}", quantity_type.label());
        let element_id = row
            .id
            .strip_suffix(&expected_suffix)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                ExcelError::TableMapping(
                    "quantity row id does not match element:kind schema".into(),
                )
            })?;
        rows.push(QuantityRow {
            element_id: element_id.into(),
            quantity_type,
            inputs: serde_json::from_str(match &cells[1].value {
                TableCellValue::Text(value) => value,
                _ => "",
            })
            .map_err(|error| {
                ExcelError::TableMapping(format!("quantity inputs readback failed: {error}"))
            })?,
            formula: match &cells[2].value {
                TableCellValue::Text(value) => value.clone(),
                _ => {
                    return Err(ExcelError::TableMapping(
                        "quantity formula readback failed".into(),
                    ))
                }
            },
            quantity,
            source,
            validation: match &cells[6].value {
                TableCellValue::Text(value) if value == "valid" => ValidationStatus::Valid,
                TableCellValue::Text(value) if value == "stale" => ValidationStatus::StaleSource,
                TableCellValue::Text(value) if value == "invalid" => {
                    ValidationStatus::InvalidSource
                }
                _ => {
                    return Err(ExcelError::TableMapping(
                        "quantity validation readback failed".into(),
                    ))
                }
            },
        });
    }
    let readback = QuantityReport {
        project_id: report.project_id.clone(),
        project_revision: report.project_revision,
        rows,
    };
    if readback != *report {
        return Err(ExcelError::TableMapping(
            "quantity report readback does not semantically match source report".into(),
        ));
    }
    Ok(readback)
}

pub fn read_quantity_report_from_worksheet(
    path: impl AsRef<Path>,
    worksheet_name: &str,
    report: &QuantityReport,
) -> Result<QuantityReport, ExcelError> {
    let inspection = inspect_workbook(path)?;
    let worksheet = inspection
        .worksheets
        .iter()
        .find(|sheet| sheet.name == worksheet_name)
        .ok_or_else(|| {
            ExcelError::TableMapping(format!(
                "quantity report workbook is missing worksheet '{worksheet_name}'"
            ))
        })?;
    let imported = table_from_inspection(worksheet)?;
    quantity_report_from_table(&imported, report)
}

pub fn read_quantity_report(
    path: impl AsRef<Path>,
    report: &QuantityReport,
) -> Result<QuantityReport, ExcelError> {
    let inspection = inspect_workbook(path)?;
    let worksheet = inspection.worksheets.first().ok_or_else(|| {
        ExcelError::TableMapping("quantity report workbook has no worksheet".into())
    })?;
    let imported = table_from_inspection(worksheet)?;
    quantity_report_from_table(&imported, report)
}
