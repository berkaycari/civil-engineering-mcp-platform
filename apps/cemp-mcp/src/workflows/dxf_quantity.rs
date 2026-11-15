//! End-to-End Headless DXF-to-Quantity Takeoff Orchestration Workflow (M3.5).
//!
//! Connects DXF ingestion (`cemp-dxf`), planar geometry (`cemp-geometry`),
//! measurement and quantity takeoff (`cemp-excel::takeoff`), typed tables (`cemp-units`),
//! and transactional XLSX preview/apply (`apps/cemp-mcp::tools`) without coupling
//! `cemp-excel` to `cemp-dxf`.

use crate::tools::{
    excel_preview_payload_sha256, file_digest,
    handle_excel_table_apply_with_filesystem_and_validators, handle_excel_table_preview,
    load_project_and_manifest, ExcelApplyReport, ExcelFileSystem, ExcelTableApplyParams,
    ExcelTablePreview, ExcelTablePreviewParams, StandardExcelFileSystem,
};
use cemp_dxf::{
    DxfDrawingUnits, DxfImportOptions, DxfReader, ImportPolicy, UnsupportedEntityWarning,
};
use cemp_excel::{
    extract_geometry_measurements_with_policy, quantity_report_from_table,
    quantity_report_table_for_worksheet, GeometryMeasurementKind, MeasurementCompleteness,
    MeasurementPolicy, QuantityInput, QuantityKind, QuantityReport, QuantityRow,
    ReconciliationReport, SourceArtifactContext,
};
use cemp_geometry::{GeometricTolerance, GeometryModel, GeometryPrimitive};
use cemp_project::manifest::{normalize_rel_path_str, resolve_safe_workspace_path};
use cemp_units::{AreaM2, EngineeringTable, EngineeringUnit, LengthMeter, QuantityValue};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

/// Canonical schema version for the outer DXF quantity preview fingerprint.
pub const DXF_QUANTITY_PREVIEW_TOKEN_VERSION: &str = "cemp_dxf_quantity_preview_v1";

/// Configurable geometric tolerance parameters for DXF import and geometry validation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToleranceConfig {
    /// Linear distance tolerance in SI meters (must be finite and > 0).
    pub linear_m: f64,
    /// Angular tolerance in radians (must be finite and > 0).
    pub angular_rad: f64,
    /// Relative dimensionless scale tolerance (must be finite and >= 0).
    pub relative: f64,
}

impl Default for ToleranceConfig {
    fn default() -> Self {
        let tol = GeometricTolerance::default();
        Self {
            linear_m: tol.linear.value(),
            angular_rad: tol.angular_rad,
            relative: tol.relative,
        }
    }
}

impl ToleranceConfig {
    pub fn from_geometric_tolerance(tol: GeometricTolerance) -> Self {
        Self {
            linear_m: tol.linear.value(),
            angular_rad: tol.angular_rad,
            relative: tol.relative,
        }
    }

    pub fn to_geometric_tolerance(self) -> Result<GeometricTolerance, String> {
        if !self.linear_m.is_finite() || self.linear_m <= 0.0 {
            return Err("tolerance.linear_m must be finite and strictly positive".into());
        }
        if !self.angular_rad.is_finite() || self.angular_rad <= 0.0 {
            return Err("tolerance.angular_rad must be finite and strictly positive".into());
        }
        if !self.relative.is_finite() || self.relative < 0.0 {
            return Err("tolerance.relative must be finite and non-negative".into());
        }
        GeometricTolerance::try_new(
            LengthMeter::new(self.linear_m),
            self.angular_rad,
            self.relative,
        )
        .map_err(|err| format!("invalid geometric tolerance: {err}"))
    }
}

/// Explicit takeoff operation for a selected CAD layer.
///
/// Never infers structural element types, dimensions, thickness, or reinforcement from layer names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerRecipeOperation {
    /// Maps an explicit geometry measurement (`Length`, `Area`, `Perimeter`, `Circumference`)
    /// directly into its corresponding geometric quantity kind.
    DirectGeometry {
        /// Geometry measurement kind to consume: 'Length', 'Area', 'Perimeter', or 'Circumference'.
        #[schemars(with = "String")]
        measurement: GeometryMeasurementKind,
    },
    /// Computes concrete volume (`V = A * t`) from a closed planar area measurement and an
    /// explicitly supplied positive thickness in meters.
    ConcreteFromArea { thickness_m: f64 },
}

impl LayerRecipeOperation {
    pub fn direct_geometry(measurement: GeometryMeasurementKind) -> Self {
        Self::DirectGeometry { measurement }
    }

    pub fn concrete_from_area(thickness_m: f64) -> Self {
        Self::ConcreteFromArea { thickness_m }
    }

    /// Returns the `GeometryMeasurementKind` consumed by this recipe operation.
    pub fn required_measurement_kind(&self) -> GeometryMeasurementKind {
        match self {
            Self::DirectGeometry { measurement } => *measurement,
            Self::ConcreteFromArea { .. } => GeometryMeasurementKind::Area,
        }
    }

    /// Returns the target `QuantityKind` produced by this recipe operation.
    pub fn target_quantity_kind(&self) -> QuantityKind {
        match self {
            Self::DirectGeometry {
                measurement: GeometryMeasurementKind::Length,
            } => QuantityKind::GeometricLength,
            Self::DirectGeometry {
                measurement: GeometryMeasurementKind::Area,
            } => QuantityKind::GeometricArea,
            Self::DirectGeometry {
                measurement: GeometryMeasurementKind::Perimeter,
            } => QuantityKind::PerimeterLength,
            Self::DirectGeometry {
                measurement: GeometryMeasurementKind::Circumference,
            } => QuantityKind::CircumferenceLength,
            Self::ConcreteFromArea { .. } => QuantityKind::ConcreteVolume,
        }
    }

    pub fn validate(&self, layer: &str) -> Result<(), String> {
        match self {
            Self::DirectGeometry { .. } => Ok(()),
            Self::ConcreteFromArea { thickness_m } => {
                if !thickness_m.is_finite() || *thickness_m <= 0.0 {
                    return Err(format!(
                        "recipe on layer '{layer}' has invalid ConcreteFromArea thickness_m: must be finite and strictly positive"
                    ));
                }
                Ok(())
            }
        }
    }
}

/// Binds an exact, case-sensitive DXF layer name to an explicit takeoff operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayerTakeoffRecipe {
    pub layer: String,
    pub operation: LayerRecipeOperation,
}

impl LayerTakeoffRecipe {
    pub fn new(layer: impl Into<String>, operation: LayerRecipeOperation) -> Self {
        Self {
            layer: layer.into(),
            operation,
        }
    }
}

/// Independent expected quantity total supplied by the operator for reconciliation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExpectedQuantityTotalInput {
    pub quantity_type: String,
    pub value: f64,
    pub unit: String,
}

impl ExpectedQuantityTotalInput {
    pub fn new(quantity_type: impl Into<String>, value: f64, unit: impl Into<String>) -> Self {
        Self {
            quantity_type: quantity_type.into(),
            value,
            unit: unit.into(),
        }
    }

    pub fn from_typed(kind: QuantityKind, value: QuantityValue) -> Self {
        Self {
            quantity_type: kind.label().to_string(),
            value: value.value(),
            unit: value.unit().symbol().to_string(),
        }
    }
}

/// Overall completeness classification for a DXF-to-quantity workflow execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TakeoffCompleteness {
    /// All DXF entities were supported and imported without warnings, and all selected entities
    /// were measured and evaluated by recipes without diagnostics.
    Complete,
    /// Valid quantities were produced, but permissive import skipped unsupported entities or
    /// permissive measurement excluded/warned on one or more entities. Requires explicit
    /// partial-result approval before apply.
    Partial,
    /// No valid measurements or quantities were produced.
    Failed,
}

/// Typed headless workflow request for DXF-to-quantity preview and apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfQuantityRequest {
    /// Workspace-relative path to the source DXF file.
    pub input_file: String,
    /// Workspace-relative path to the target XLSX workbook.
    pub output_file: String,
    /// Target worksheet name in the XLSX workbook.
    pub worksheet: String,
    /// DXF import policy (`Strict` or `Permissive`).
    pub import_policy: ImportPolicy,
    /// Optional explicit DXF drawing unit override (mandatory for unitless drawings).
    pub unit_override: Option<DxfDrawingUnits>,
    /// Geometry measurement policy (`Strict` or `Permissive`).
    pub measurement_policy: MeasurementPolicy,
    /// Optional subset of enabled geometry measurement kinds. When `None`, all four kinds are enabled.
    pub enabled_measurements: Option<Vec<GeometryMeasurementKind>>,
    /// Optional geometric tolerance override.
    pub tolerance: Option<ToleranceConfig>,
    /// Exact, case-sensitive list of DXF layers selected for takeoff.
    pub selected_layers: Vec<String>,
    /// Explicit layer takeoff recipes for the selected layers.
    pub recipes: Vec<LayerTakeoffRecipe>,
    /// Optional independent expected totals for reconciliation.
    /// `None` means reconciliation was not requested; `Some` (even `Some(vec![])`) runs reconciliation.
    pub expected_totals: Option<Vec<ExpectedQuantityTotalInput>>,
    /// Optional expected project ID precondition.
    pub expected_project_id: Option<String>,
    /// Optional expected project revision precondition.
    pub expected_project_revision: Option<u64>,
}

impl DxfQuantityRequest {
    pub fn new(
        input_file: impl Into<String>,
        output_file: impl Into<String>,
        worksheet: impl Into<String>,
        selected_layers: Vec<String>,
        recipes: Vec<LayerTakeoffRecipe>,
    ) -> Self {
        Self {
            input_file: input_file.into(),
            output_file: output_file.into(),
            worksheet: worksheet.into(),
            import_policy: ImportPolicy::Strict,
            unit_override: None,
            measurement_policy: MeasurementPolicy::Strict,
            enabled_measurements: None,
            tolerance: None,
            selected_layers,
            recipes,
            expected_totals: None,
            expected_project_id: None,
            expected_project_revision: None,
        }
    }
}

/// Structured read-only preview output for the DXF-to-quantity workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfQuantityPreview {
    pub preview_token: String,
    pub inner_excel_preview_token: String,
    pub project_id: String,
    pub project_revision: u64,
    pub input_file: String,
    pub source_sha256: String,
    pub source_size_bytes: u64,
    pub output_file: String,
    pub worksheet: String,
    pub declared_units: DxfDrawingUnits,
    pub effective_units: DxfDrawingUnits,
    pub unit_override: Option<DxfDrawingUnits>,
    pub import_policy: ImportPolicy,
    pub measurement_policy: MeasurementPolicy,
    pub tolerance: ToleranceConfig,
    pub selected_layers: Vec<String>,
    pub recipes: Vec<LayerTakeoffRecipe>,
    pub source_entity_count: usize,
    pub imported_entity_count: usize,
    pub import_warning_count: usize,
    pub filtered_out_entity_count: usize,
    pub filtered_out_layers: Vec<String>,
    pub selected_entity_count: usize,
    pub measured_entity_count: usize,
    pub recipe_matched_entity_count: usize,
    pub measurement_count: usize,
    pub excluded_measurement_entity_count: usize,
    pub import_warnings: Vec<UnsupportedEntityWarning>,
    pub geometry_diagnostics: Vec<String>,
    pub completeness: TakeoffCompleteness,
    pub requires_partial_approval: bool,
    pub reconciliation_requested: bool,
    pub reconciliation_passed: Option<bool>,
    pub reconciliation: Option<ReconciliationReport>,
    pub aggregated_totals: BTreeMap<String, QuantityValue>,
    pub quantity_row_count: usize,
    pub preview_rows_truncated: bool,
    pub quantity_rows: Vec<QuantityRow>,
    pub quantity_report: QuantityReport,
    pub table: EngineeringTable,
    pub table_sha256: String,
    pub excel_preview: ExcelTablePreview,
    pub can_apply: bool,
    pub apply_blockers: Vec<String>,
}

/// Request to apply a previously previewed DXF-to-quantity takeoff to an XLSX workbook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfQuantityApplyRequest {
    pub request: DxfQuantityRequest,
    pub preview_token: String,
    /// Must be `true`. Apply is never implicit.
    pub approved: bool,
    /// Must be `true` when `preview.requires_partial_approval` is `true`.
    pub allow_partial_results: bool,
}

/// Result of a committed DXF-to-quantity XLSX apply transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfQuantityApplyReport {
    pub preview_token: String,
    pub inner_excel_preview_token: String,
    pub project_id: String,
    pub project_revision: u64,
    pub input_file: String,
    pub source_sha256: String,
    pub output_file: String,
    pub worksheet: String,
    pub output_sha256: String,
    pub output_size_bytes: u64,
    pub completeness: TakeoffCompleteness,
    pub partial_results_approved: bool,
    pub reconciliation_requested: bool,
    pub reconciliation_passed: Option<bool>,
    pub quantity_row_count: usize,
    pub readback_verified: bool,
    pub quantity_report_readback_verified: bool,
    pub manifest_registered: bool,
    pub committed: bool,
    pub warnings: Vec<String>,
    pub recovery_artifacts: Vec<String>,
}

/// Parses an engineering unit symbol or unambiguous ASCII alias without silent fallback.
pub fn parse_engineering_unit(raw: &str) -> Result<EngineeringUnit, String> {
    if raw.is_empty() || raw.trim() != raw {
        return Err(format!(
            "invalid engineering unit '{raw}': must not be empty or whitespace-padded"
        ));
    }
    if let Some(unit) = EngineeringUnit::parse(raw) {
        return Ok(unit);
    }
    match raw {
        "m2" | "M2" => Ok(EngineeringUnit::M2),
        "mm2" | "MM2" => Ok(EngineeringUnit::Mm2),
        "m3" | "M3" => Ok(EngineeringUnit::M3),
        "mm3" | "MM3" => Ok(EngineeringUnit::Mm3),
        _ => Err(format!("unsupported engineering unit '{raw}'")),
    }
}

fn validate_layer_name(layer: &str, context: &str) -> Result<(), String> {
    if layer.is_empty() {
        return Err(format!("{context}: layer name cannot be empty"));
    }
    if layer.trim() != layer {
        return Err(format!(
            "{context}: layer name '{layer}' must not have leading or trailing whitespace (exact case-sensitive matching required)"
        ));
    }
    if layer.trim().is_empty() {
        return Err(format!("{context}: layer name cannot be whitespace-only"));
    }
    Ok(())
}

fn validate_worksheet_name(worksheet: &str) -> Result<(), String> {
    if worksheet.is_empty() {
        return Err("worksheet name cannot be empty".into());
    }
    if worksheet.trim() != worksheet {
        return Err("worksheet name must not have leading or trailing whitespace".into());
    }
    if worksheet.chars().count() > 31 {
        return Err("worksheet name cannot exceed 31 characters".into());
    }
    if worksheet
        .chars()
        .any(|c| matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
    {
        return Err(format!(
            "worksheet name '{worksheet}' contains invalid Excel characters"
        ));
    }
    Ok(())
}

fn validate_expected_totals(
    raw: &Option<Vec<ExpectedQuantityTotalInput>>,
) -> Result<Option<BTreeMap<QuantityKind, QuantityValue>>, String> {
    let Some(entries) = raw else {
        return Ok(None);
    };
    let mut map = BTreeMap::new();
    for entry in entries {
        if entry.quantity_type.is_empty() || entry.quantity_type.trim() != entry.quantity_type {
            return Err(format!(
                "invalid expected total quantity_type '{}': must not be empty or whitespace-padded",
                entry.quantity_type
            ));
        }
        let kind = QuantityKind::parse_label(&entry.quantity_type).ok_or_else(|| {
            format!(
                "unknown quantity label '{}' in expected_totals",
                entry.quantity_type
            )
        })?;
        if map.contains_key(&kind) {
            return Err(format!(
                "duplicate expected total entry for quantity kind '{}'",
                kind.label()
            ));
        }
        if !entry.value.is_finite() || entry.value < 0.0 {
            return Err(format!(
                "expected total for '{}' must be finite and non-negative, got {}",
                kind.label(),
                entry.value
            ));
        }
        let unit = parse_engineering_unit(&entry.unit)?;
        let qv = QuantityValue::new(entry.value, unit)
            .map_err(|err| format!("invalid expected total value for '{}': {err}", kind.label()))?;
        map.insert(kind, qv);
    }
    Ok(Some(map))
}

fn canonical_f64_bits(value: f64, label: &str) -> Result<u64, String> {
    if !value.is_finite() {
        return Err(format!(
            "non-finite floating-point value in '{label}' cannot be fingerprinted"
        ));
    }
    if value == 0.0 {
        Ok(0.0f64.to_bits())
    } else {
        Ok(value.to_bits())
    }
}

/// computes a deterministic SHA-256 hash over an `EngineeringTable`, rejecting non-finite numbers.
pub fn compute_engineering_table_sha256(table: &EngineeringTable) -> Result<String, String> {
    let diagnostics = table.validate();
    if !diagnostics.is_empty() {
        return Err(format!(
            "cannot hash invalid EngineeringTable: {}",
            diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    let bytes = serde_json::to_vec(table)
        .map_err(|err| format!("table canonical serialization failed: {err}"))?;
    let mut hasher = Sha256::new();
    hasher.update(b"CEMP_ENGINEERING_TABLE_V1\n");
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct CanonicalRecipeEntry {
    layer: String,
    operation_kind: String,
    measurement_kind: String,
    target_quantity_kind: String,
    thickness_m_bits: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct CanonicalExpectedTotalEntry {
    quantity_kind: String,
    unit: String,
    value_bits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct CanonicalToleranceEntry {
    linear_m_bits: u64,
    angular_rad_bits: u64,
    relative_bits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct CanonicalPreviewFingerprintPayload {
    schema_version: String,
    project_id: String,
    project_revision: u64,
    source_dxf_path: String,
    source_dxf_sha256: String,
    declared_units: DxfDrawingUnits,
    effective_units: DxfDrawingUnits,
    unit_override: Option<DxfDrawingUnits>,
    import_policy: ImportPolicy,
    measurement_policy: MeasurementPolicy,
    enabled_measurements: Vec<GeometryMeasurementKind>,
    tolerance: CanonicalToleranceEntry,
    selected_layers: Vec<String>,
    recipes: Vec<CanonicalRecipeEntry>,
    expected_totals: Option<Vec<CanonicalExpectedTotalEntry>>,
    output_xlsx_path: String,
    worksheet: String,
    table_sha256: String,
    inner_excel_preview_token: String,
}

/// Inputs bound into the deterministic outer DXF quantity preview fingerprint.
#[derive(Debug, Clone)]
pub struct PreviewTokenInput<'a> {
    pub project_id: &'a str,
    pub project_revision: u64,
    pub source_dxf_path: &'a str,
    pub source_dxf_sha256: &'a str,
    pub declared_units: DxfDrawingUnits,
    pub effective_units: DxfDrawingUnits,
    pub unit_override: Option<DxfDrawingUnits>,
    pub import_policy: ImportPolicy,
    pub measurement_policy: MeasurementPolicy,
    pub enabled_measurements: &'a [GeometryMeasurementKind],
    pub tolerance: ToleranceConfig,
    pub selected_layers: &'a [String],
    pub recipes: &'a [LayerTakeoffRecipe],
    pub expected_totals: Option<&'a BTreeMap<QuantityKind, QuantityValue>>,
    pub output_xlsx_path: &'a str,
    pub worksheet: &'a str,
    pub table: &'a EngineeringTable,
    pub inner_excel_preview_token: &'a str,
}

/// Computes the deterministic, versioned SHA-256 preview fingerprint binding all inputs and preconditions.
pub fn compute_dxf_quantity_preview_token(input: &PreviewTokenInput<'_>) -> Result<String, String> {
    let tolerance = CanonicalToleranceEntry {
        linear_m_bits: canonical_f64_bits(input.tolerance.linear_m, "tolerance.linear_m")?,
        angular_rad_bits: canonical_f64_bits(input.tolerance.angular_rad, "tolerance.angular_rad")?,
        relative_bits: canonical_f64_bits(input.tolerance.relative, "tolerance.relative")?,
    };

    let mut enabled_measurements = input.enabled_measurements.to_vec();
    enabled_measurements.sort();

    let mut recipes = Vec::with_capacity(input.recipes.len());
    for recipe in input.recipes {
        let (op_kind, thickness_bits) = match &recipe.operation {
            LayerRecipeOperation::DirectGeometry { .. } => ("direct_geometry".to_string(), None),
            LayerRecipeOperation::ConcreteFromArea { thickness_m } => (
                "concrete_from_area".to_string(),
                Some(canonical_f64_bits(*thickness_m, "recipe.thickness_m")?),
            ),
        };
        recipes.push(CanonicalRecipeEntry {
            layer: recipe.layer.clone(),
            operation_kind: op_kind,
            measurement_kind: format!("{:?}", recipe.operation.required_measurement_kind()),
            target_quantity_kind: recipe.operation.target_quantity_kind().label().to_string(),
            thickness_m_bits: thickness_bits,
        });
    }
    recipes.sort();

    let expected_totals = match input.expected_totals {
        None => None,
        Some(map) => {
            let mut entries = Vec::with_capacity(map.len());
            for (kind, qv) in map {
                entries.push(CanonicalExpectedTotalEntry {
                    quantity_kind: kind.label().to_string(),
                    unit: qv.unit().symbol().to_string(),
                    value_bits: canonical_f64_bits(qv.value(), "expected_total.value")?,
                });
            }
            entries.sort();
            Some(entries)
        }
    };

    let table_sha256 = compute_engineering_table_sha256(input.table)?;

    let payload = CanonicalPreviewFingerprintPayload {
        schema_version: DXF_QUANTITY_PREVIEW_TOKEN_VERSION.to_string(),
        project_id: input.project_id.to_string(),
        project_revision: input.project_revision,
        source_dxf_path: input.source_dxf_path.to_string(),
        source_dxf_sha256: input.source_dxf_sha256.to_string(),
        declared_units: input.declared_units,
        effective_units: input.effective_units,
        unit_override: input.unit_override,
        import_policy: input.import_policy,
        measurement_policy: input.measurement_policy,
        enabled_measurements,
        tolerance,
        selected_layers: input.selected_layers.to_vec(),
        recipes,
        expected_totals,
        output_xlsx_path: input.output_xlsx_path.to_string(),
        worksheet: input.worksheet.to_string(),
        table_sha256,
        inner_excel_preview_token: input.inner_excel_preview_token.to_string(),
    };

    let canonical_bytes = serde_json::to_vec(&payload)
        .map_err(|err| format!("preview fingerprint serialization failed: {err}"))?;
    let mut hasher = Sha256::new();
    hasher.update(b"CEMP_DXF_QUANTITY_PREVIEW_TOKEN_V1\n");
    hasher.update(&canonical_bytes);
    Ok(hex::encode(hasher.finalize()))
}

fn primitive_supports_measurement(
    primitive: &GeometryPrimitive,
    kind: GeometryMeasurementKind,
) -> bool {
    match primitive {
        GeometryPrimitive::Line(_) | GeometryPrimitive::Arc(_) => {
            kind == GeometryMeasurementKind::Length
        }
        GeometryPrimitive::Polyline(poly) => {
            if poly.is_closed() {
                matches!(
                    kind,
                    GeometryMeasurementKind::Area | GeometryMeasurementKind::Perimeter
                )
            } else {
                kind == GeometryMeasurementKind::Length
            }
        }
        GeometryPrimitive::Circle(_) => matches!(
            kind,
            GeometryMeasurementKind::Area | GeometryMeasurementKind::Circumference
        ),
    }
}

struct ValidatedRequestConfig {
    input_path: std::path::PathBuf,
    norm_input: String,
    tolerance_cfg: ToleranceConfig,
    geometric_tolerance: GeometricTolerance,
    enabled_measurements: Vec<GeometryMeasurementKind>,
    expected_totals: Option<BTreeMap<QuantityKind, QuantityValue>>,
}

/// Validates all configuration parameters of a `DxfQuantityRequest` before expensive DXF parsing.
fn validate_request_config(
    workspace: &Path,
    request: &DxfQuantityRequest,
) -> Result<ValidatedRequestConfig, String> {
    if request.input_file.is_empty() || request.input_file.trim() != request.input_file {
        return Err("input_file path must not be empty or whitespace-padded".into());
    }
    if request.output_file.is_empty() || request.output_file.trim() != request.output_file {
        return Err("output_file path must not be empty or whitespace-padded".into());
    }
    validate_worksheet_name(&request.worksheet)?;

    let norm_input = normalize_rel_path_str(&request.input_file).map_err(|e| e.to_string())?;
    let norm_output = normalize_rel_path_str(&request.output_file).map_err(|e| e.to_string())?;
    if norm_input == norm_output {
        return Err("source DXF path and target XLSX path cannot be identical".into());
    }

    if !norm_input.to_ascii_lowercase().ends_with(".dxf") {
        return Err("input_file must have a .dxf extension".into());
    }
    if !norm_output.to_ascii_lowercase().ends_with(".xlsx") {
        return Err("output_file must have a .xlsx extension".into());
    }

    let input_path =
        resolve_safe_workspace_path(workspace, &request.input_file).map_err(|e| e.to_string())?;
    let output_path =
        resolve_safe_workspace_path(workspace, &request.output_file).map_err(|e| e.to_string())?;

    if !input_path.exists() || !input_path.is_file() {
        return Err(format!(
            "source DXF file '{}' does not exist in workspace",
            request.input_file
        ));
    }
    if output_path.is_dir() {
        return Err(format!(
            "target XLSX path '{}' points to a directory",
            request.output_file
        ));
    }
    if output_path.exists() && input_path == output_path {
        return Err("source DXF path and target XLSX path resolve to the same file".into());
    }

    let tolerance_cfg = request.tolerance.unwrap_or_default();
    let geometric_tolerance = tolerance_cfg.to_geometric_tolerance()?;

    let enabled_measurements = match &request.enabled_measurements {
        Some(kinds) => {
            if kinds.is_empty() {
                return Err("enabled_measurements cannot be empty when specified".into());
            }
            let mut seen = BTreeSet::new();
            for kind in kinds {
                if !seen.insert(*kind) {
                    return Err(format!(
                        "duplicate measurement kind '{kind:?}' in enabled_measurements"
                    ));
                }
            }
            kinds.clone()
        }
        None => vec![
            GeometryMeasurementKind::Length,
            GeometryMeasurementKind::Area,
            GeometryMeasurementKind::Perimeter,
            GeometryMeasurementKind::Circumference,
        ],
    };

    if request.selected_layers.is_empty() {
        return Err("selected_layers cannot be empty; explicit layer selection is required".into());
    }
    let mut selected_set = BTreeSet::new();
    for layer in &request.selected_layers {
        validate_layer_name(layer, "selected_layers")?;
        if !selected_set.insert(layer.as_str()) {
            return Err(format!(
                "duplicate layer '{layer}' in selected_layers configuration"
            ));
        }
    }

    if request.recipes.is_empty() {
        return Err("recipes cannot be empty; explicit layer takeoff recipes are required".into());
    }

    let mut recipes_by_layer: BTreeMap<&str, Vec<&LayerTakeoffRecipe>> = BTreeMap::new();
    let mut seen_layer_target_kinds: BTreeSet<(&str, QuantityKind)> = BTreeSet::new();
    for recipe in &request.recipes {
        validate_layer_name(&recipe.layer, "recipes")?;
        recipe.operation.validate(&recipe.layer)?;

        if !selected_set.contains(recipe.layer.as_str()) {
            return Err(format!(
                "unused recipe configured for layer '{}' which is not in selected_layers",
                recipe.layer
            ));
        }

        let req_measurement = recipe.operation.required_measurement_kind();
        if !enabled_measurements.contains(&req_measurement) {
            return Err(format!(
                "recipe on layer '{}' requires measurement kind '{:?}' which is not enabled in enabled_measurements",
                recipe.layer, req_measurement
            ));
        }

        let target_kind = recipe.operation.target_quantity_kind();
        if !seen_layer_target_kinds.insert((recipe.layer.as_str(), target_kind)) {
            return Err(format!(
                "duplicate or conflicting recipe on layer '{}' producing quantity kind '{}'",
                recipe.layer,
                target_kind.label()
            ));
        }

        recipes_by_layer
            .entry(recipe.layer.as_str())
            .or_default()
            .push(recipe);
    }

    for selected_layer in &request.selected_layers {
        if !recipes_by_layer.contains_key(selected_layer.as_str()) {
            return Err(format!(
                "selected layer '{selected_layer}' is missing a takeoff recipe"
            ));
        }
    }

    let expected_totals = validate_expected_totals(&request.expected_totals)?;

    Ok(ValidatedRequestConfig {
        input_path,
        norm_input,
        tolerance_cfg,
        geometric_tolerance,
        enabled_measurements,
        expected_totals,
    })
}

/// Executes the read-only DXF-to-Quantity preview workflow.
///
/// Never creates or mutates the target workbook, manifest, or source DXF.
pub fn preview_dxf_quantity(
    workspace: &Path,
    request: &DxfQuantityRequest,
) -> Result<DxfQuantityPreview, String> {
    let (preview, _digest) = preview_dxf_quantity_internal(workspace, request)?;
    Ok(preview)
}

fn preview_dxf_quantity_internal(
    workspace: &Path,
    request: &DxfQuantityRequest,
) -> Result<(DxfQuantityPreview, String), String> {
    let (project_opt, manifest_opt) = load_project_and_manifest(workspace)?;
    let project = project_opt.ok_or_else(|| {
        "active CEMP project (cemp_project.json) is required in workspace for DXF quantity takeoff"
            .to_string()
    })?;
    let _manifest = manifest_opt.ok_or_else(|| {
        "active project manifest (manifest.json) is required in workspace for DXF quantity takeoff"
            .to_string()
    })?;

    if let Some(ref expected_id) = request.expected_project_id {
        if expected_id != &project.id {
            return Err(format!(
                "project ID precondition failed: expected '{expected_id}', current '{}'",
                project.id
            ));
        }
    }
    if let Some(expected_rev) = request.expected_project_revision {
        if expected_rev != project.revision {
            return Err(format!(
                "project revision precondition failed: expected {expected_rev}, current {}",
                project.revision
            ));
        }
    }

    let ValidatedRequestConfig {
        input_path,
        norm_input,
        tolerance_cfg,
        geometric_tolerance,
        enabled_measurements,
        expected_totals,
    } = validate_request_config(workspace, request)?;

    let source_bytes = fs::read(&input_path).map_err(|e| {
        format!(
            "could not read source DXF file '{}': {e}",
            request.input_file
        )
    })?;
    let source_size_bytes = source_bytes.len() as u64;
    let mut hasher = Sha256::new();
    hasher.update(&source_bytes);
    let source_sha256 = hex::encode(hasher.finalize());

    let mut cursor = Cursor::new(&source_bytes);
    let import_options = DxfImportOptions {
        policy: request.import_policy,
        unit_override: request.unit_override,
        tolerance: geometric_tolerance,
    };
    let import_result =
        DxfReader::read_from_reader(&mut cursor, &import_options).map_err(|e| e.to_string())?;

    let imported_entity_count = import_result.model.len();
    let import_warning_count = import_result.warnings.len();
    let source_entity_count = imported_entity_count + import_warning_count;

    if imported_entity_count == 0 {
        return Err(
            "DXF import produced zero supported entities; empty geometry cannot produce a complete quantity takeoff"
                .into(),
        );
    }

    let selected_set: BTreeSet<&str> = request.selected_layers.iter().map(String::as_str).collect();
    let mut selected_model = GeometryModel::new();
    let mut filtered_out_entity_count = 0usize;
    let mut filtered_out_layers_set = BTreeSet::new();
    let mut entities_per_selected_layer: BTreeMap<&str, usize> = BTreeMap::new();
    for layer in &request.selected_layers {
        entities_per_selected_layer.insert(layer.as_str(), 0);
    }

    for entity in import_result.model.entities() {
        let layer_name = entity.layer();
        if selected_set.contains(layer_name) {
            if let Some(count) = entities_per_selected_layer.get_mut(layer_name) {
                *count += 1;
            }
            selected_model.add_entity(entity.clone());
        } else {
            filtered_out_entity_count += 1;
            filtered_out_layers_set.insert(layer_name.to_string());
        }
    }

    let selected_entity_count = selected_model.len();
    if selected_entity_count == 0 {
        return Err("configured layer selection matched zero entities in the imported DXF".into());
    }

    for (layer, count) in &entities_per_selected_layer {
        if *count == 0 {
            return Err(format!(
                "configured layer '{layer}' matched zero entities in the imported DXF (unused layer/recipe)"
            ));
        }
    }

    let artifact_context = SourceArtifactContext {
        artifact_path: Some(norm_input),
        artifact_sha256: Some(source_sha256.clone()),
        source_format: Some("DXF".into()),
        declared_units: Some(format!("{:?}", import_result.declared_units)),
        effective_units: Some(format!("{:?}", import_result.effective_units)),
        unit_override: import_result.unit_override.map(|u| format!("{u:?}")),
    };

    let measurement_report = extract_geometry_measurements_with_policy(
        &selected_model,
        &project,
        Some(&artifact_context),
        request.measurement_policy,
    )
    .map_err(|diags| {
        format!(
            "geometry measurement failed in strict mode: {}",
            diags
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;

    if measurement_report.completeness == MeasurementCompleteness::Failed
        || measurement_report.measured_entity_count == 0
    {
        return Err("geometry measurement failed: zero entities yielded valid measurements".into());
    }

    // Group measurements by element_id and check for duplicate entity identities
    let mut measurements_by_element: BTreeMap<String, Vec<&cemp_excel::GeometryMeasurement>> =
        BTreeMap::new();
    for m in &measurement_report.measurements {
        if enabled_measurements.contains(&m.kind) {
            measurements_by_element
                .entry(m.element_id.clone())
                .or_default()
                .push(m);
        }
    }

    let mut geometry_diagnostics: Vec<String> = measurement_report
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .collect();

    let mut recipe_match_counts = vec![0usize; request.recipes.len()];
    let mut quantity_inputs = Vec::new();
    let mut recipe_matched_entity_count = 0usize;
    let mut seen_entity_ids = BTreeSet::new();

    for (entity_idx, entity) in selected_model.entities().iter().enumerate() {
        let Some(handle) = entity.handle() else {
            // Missing handle already recorded in measurement_report.diagnostics
            continue;
        };

        let element_id = cemp_excel::compute_source_entity_id(
            &project.id,
            project.revision,
            Some(&artifact_context),
            entity.layer(),
            handle,
            entity.source_type(),
        );

        if !seen_entity_ids.insert(element_id.clone()) {
            return Err(format!(
                "duplicate source entity identity detected on layer '{}' with handle '{}': two entities cannot collapse into the same report row",
                entity.layer(),
                handle
            ));
        }

        let entity_measurements = measurements_by_element
            .get(&element_id)
            .cloned()
            .unwrap_or_default();

        let mut matched_this_entity = false;
        for (recipe_idx, recipe) in request.recipes.iter().enumerate() {
            if recipe.layer != entity.layer() {
                continue;
            }
            let req_kind = recipe.operation.required_measurement_kind();
            if !primitive_supports_measurement(&entity.primitive, req_kind) {
                return Err(format!(
                    "entity handle '{}' (type '{}') on selected layer '{}' does not support measurement '{:?}' required by recipe",
                    handle,
                    entity.source_type().unwrap_or_else(|| entity.primitive.type_name()),
                    entity.layer(),
                    req_kind
                ));
            }

            if let Some(m) = entity_measurements.iter().find(|m| m.kind == req_kind) {
                recipe_match_counts[recipe_idx] += 1;
                matched_this_entity = true;
                match &recipe.operation {
                    LayerRecipeOperation::DirectGeometry { .. } => {
                        quantity_inputs.push(QuantityInput::DirectGeometry {
                            element_id: m.element_id.clone(),
                            quantity_type: recipe.operation.target_quantity_kind(),
                            value: m.value.clone(),
                            source: Some(m.source.clone()),
                        });
                    }
                    LayerRecipeOperation::ConcreteFromArea { thickness_m } => {
                        quantity_inputs.push(QuantityInput::ConcreteAreaThickness {
                            element_id: m.element_id.clone(),
                            area: AreaM2::new(m.value.value()),
                            thickness: LengthMeter::new(*thickness_m),
                            source: Some(m.source.clone()),
                        });
                    }
                }
            } else {
                // The entity's primitive supports `req_kind` (e.g. closed polyline Area),
                // but the measurement failed (e.g. self-intersecting bowtie under Permissive policy).
                let msg = format!(
                    "entity index {entity_idx} (handle '{handle}', layer '{}') could not be evaluated for recipe measurement '{req_kind:?}' due to measurement failure",
                    entity.layer()
                );
                if request.measurement_policy == MeasurementPolicy::Strict {
                    return Err(msg);
                }
                if !geometry_diagnostics.contains(&msg) {
                    geometry_diagnostics.push(msg);
                }
            }
        }

        if matched_this_entity {
            recipe_matched_entity_count += 1;
        }
    }

    for (idx, recipe) in request.recipes.iter().enumerate() {
        if recipe_match_counts[idx] == 0 {
            return Err(format!(
                "recipe on layer '{}' requiring '{:?}' matched zero valid entity measurements (unused or incompatible recipe)",
                recipe.layer,
                recipe.operation.required_measurement_kind()
            ));
        }
    }

    if quantity_inputs.is_empty() || recipe_matched_entity_count == 0 {
        return Err("no valid quantity rows could be produced from the selected layers".into());
    }

    let excluded_measurement_entity_count =
        selected_entity_count.saturating_sub(recipe_matched_entity_count);

    geometry_diagnostics.sort();

    let quantity_report =
        QuantityReport::from_project(&project, &quantity_inputs).map_err(|e| e.to_string())?;
    let aggregated_map = quantity_report.aggregate().map_err(|e| e.to_string())?;
    let aggregated_totals: BTreeMap<String, QuantityValue> = aggregated_map
        .iter()
        .map(|(k, v)| (k.label().to_string(), v.clone()))
        .collect();

    let (reconciliation_requested, reconciliation_passed, reconciliation) = match &expected_totals {
        None => (false, None, None),
        Some(expected_map) => {
            let recon = quantity_report.reconcile(expected_map);
            (true, Some(recon.is_consistent), Some(recon))
        }
    };

    let completeness = if import_result.warnings.is_empty()
        && geometry_diagnostics.is_empty()
        && measurement_report.completeness == MeasurementCompleteness::Complete
        && excluded_measurement_entity_count == 0
        && recipe_matched_entity_count == selected_entity_count
    {
        TakeoffCompleteness::Complete
    } else {
        TakeoffCompleteness::Partial
    };

    let requires_partial_approval = completeness == TakeoffCompleteness::Partial;

    let table = quantity_report_table_for_worksheet(&quantity_report, &request.worksheet);
    let table_sha256 = compute_engineering_table_sha256(&table)?;

    let xlsx_target =
        resolve_safe_workspace_path(workspace, &request.output_file).map_err(|e| e.to_string())?;
    let existing_xlsx_sha256 = if xlsx_target.is_file() {
        Some(file_digest(&xlsx_target)?.0)
    } else {
        None
    };
    let inner_excel_digest = excel_preview_payload_sha256(
        &request.output_file,
        &request.worksheet,
        &table,
        existing_xlsx_sha256.as_deref(),
        Some(&project.id),
        Some(project.revision),
    )?;

    let excel_preview = handle_excel_table_preview(
        workspace,
        &ExcelTablePreviewParams {
            output_file: request.output_file.clone(),
            worksheet: request.worksheet.clone(),
            table: table.clone(),
        },
    )?;

    let dxf_qty_digest = compute_dxf_quantity_preview_token(&PreviewTokenInput {
        project_id: &project.id,
        project_revision: project.revision,
        source_dxf_path: &request.input_file,
        source_dxf_sha256: &source_sha256,
        declared_units: import_result.declared_units,
        effective_units: import_result.effective_units,
        unit_override: import_result.unit_override,
        import_policy: request.import_policy,
        measurement_policy: request.measurement_policy,
        enabled_measurements: &enabled_measurements,
        tolerance: tolerance_cfg,
        selected_layers: &request.selected_layers,
        recipes: &request.recipes,
        expected_totals: expected_totals.as_ref(),
        output_xlsx_path: &request.output_file,
        worksheet: &request.worksheet,
        table: &table,
        inner_excel_preview_token: &inner_excel_digest,
    })?;

    let preview_token = cemp_project::security::SignedApprovalToken::issue(
        "dxf.quantity.apply.v1",
        &dxf_qty_digest,
        Some(&project.id),
        Some(project.revision),
        cemp_project::security::DEFAULT_APPROVAL_TTL_SECONDS,
    )?;

    let mut apply_blockers = Vec::new();
    if reconciliation_passed == Some(false) {
        apply_blockers.push(
            "independent quantity reconciliation failed; resolve discrepancies before applying"
                .into(),
        );
    }
    if !excel_preview.preservation_safe {
        apply_blockers.push(format!(
            "target workbook '{}' failed preservation assessment (fail-closed policy): {}",
            request.output_file,
            excel_preview.preservation_issues.join("; ")
        ));
    }
    let can_apply = apply_blockers.is_empty();

    Ok((
        DxfQuantityPreview {
            preview_token,
            inner_excel_preview_token: excel_preview.preview_token.clone(),
            project_id: project.id,
            project_revision: project.revision,
            input_file: request.input_file.clone(),
            source_sha256,
            source_size_bytes,
            output_file: request.output_file.clone(),
            worksheet: request.worksheet.clone(),
            declared_units: import_result.declared_units,
            effective_units: import_result.effective_units,
            unit_override: import_result.unit_override,
            import_policy: request.import_policy,
            measurement_policy: request.measurement_policy,
            tolerance: tolerance_cfg,
            selected_layers: request.selected_layers.clone(),
            recipes: request.recipes.clone(),
            source_entity_count,
            imported_entity_count,
            import_warning_count,
            filtered_out_entity_count,
            filtered_out_layers: filtered_out_layers_set.into_iter().collect(),
            selected_entity_count,
            measured_entity_count: measurement_report.measured_entity_count,
            recipe_matched_entity_count,
            measurement_count: measurement_report.measurement_count,
            excluded_measurement_entity_count,
            import_warnings: import_result.warnings,
            geometry_diagnostics,
            completeness,
            requires_partial_approval,
            reconciliation_requested,
            reconciliation_passed,
            reconciliation,
            aggregated_totals,
            quantity_row_count: quantity_report.rows.len(),
            preview_rows_truncated: false,
            quantity_rows: quantity_report.rows.clone(),
            quantity_report,
            table,
            table_sha256,
            excel_preview,
            can_apply,
            apply_blockers,
        },
        dxf_qty_digest,
    ))
}

/// Applies a previewed DXF-to-Quantity takeoff using the standard M3.4 Excel transaction pipeline.
pub fn apply_dxf_quantity(
    workspace: &Path,
    apply_request: &DxfQuantityApplyRequest,
) -> Result<DxfQuantityApplyReport, String> {
    let mut filesystem = StandardExcelFileSystem;
    apply_dxf_quantity_with_filesystem(workspace, apply_request, &mut filesystem)
}

/// Applies a previewed DXF-to-Quantity takeoff with an injectable `ExcelFileSystem` for deterministic failure testing.
pub fn apply_dxf_quantity_with_filesystem(
    workspace: &Path,
    apply_request: &DxfQuantityApplyRequest,
    filesystem: &mut dyn ExcelFileSystem,
) -> Result<DxfQuantityApplyReport, String> {
    if !apply_request.approved {
        return Err(
            "apply requires explicit approved=true after reviewing cemp_dxf_quantity_preview"
                .into(),
        );
    }
    if apply_request.preview_token.trim().is_empty() {
        return Err("preview_token cannot be empty".into());
    }

    // Recompute the entire DXF -> Geometry -> Measurement -> Quantity -> Table -> Fingerprint pipeline
    let (recomputed, expected_dxf_digest) =
        preview_dxf_quantity_internal(workspace, &apply_request.request)?;

    let verified_payload = cemp_project::security::SignedApprovalToken::verify(
        &apply_request.preview_token,
        "dxf.quantity.apply.v1",
        &expected_dxf_digest,
        Some(&recomputed.project_id),
        Some(recomputed.project_revision),
    )?;

    if recomputed.reconciliation_passed == Some(false) {
        let diag_summary = recomputed
            .reconciliation
            .as_ref()
            .map(|r| {
                r.diagnostics
                    .iter()
                    .map(|d| {
                        format!(
                            "{}: {:?} (expected {}, actual {})",
                            d.quantity_type.label(),
                            d.issue,
                            d.expected,
                            d.actual
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        return Err(format!(
            "refusing to apply DXF quantities because independent reconciliation failed: {diag_summary}"
        ));
    }

    if recomputed.requires_partial_approval && !apply_request.allow_partial_results {
        return Err(
            "takeoff completeness is Partial (permissive import warnings or measurement diagnostics occurred); set allow_partial_results=true in addition to approved=true to apply partial results"
                .into(),
        );
    }

    cemp_project::security::ApprovalLedger::consume_platform_nonce(
        Some(workspace),
        &verified_payload.nonce,
    )?;

    let expected_report = recomputed.quantity_report.clone();
    let validator = |imported_table: &EngineeringTable| -> Result<(), String> {
        quantity_report_from_table(imported_table, &expected_report)
            .map(|_| ())
            .map_err(|err| err.to_string())
    };

    let expected_source_path =
        resolve_safe_workspace_path(workspace, &apply_request.request.input_file)
            .map_err(|e| e.to_string())?;
    let expected_source_sha256 = recomputed.source_sha256.clone();

    let pre_replacement_source_validator = || -> Result<(), String> {
        let re_resolved_source =
            resolve_safe_workspace_path(workspace, &apply_request.request.input_file).map_err(
                |e| {
                    format!(
                        "pre-replacement source resolution failed for '{}': {e}",
                        apply_request.request.input_file
                    )
                },
            )?;
        if !re_resolved_source.exists() || !re_resolved_source.is_file() {
            return Err(format!(
                "source DXF file '{}' does not exist or is not a file before replacement",
                re_resolved_source.display()
            ));
        }
        if re_resolved_source != expected_source_path {
            return Err(format!(
                "source DXF path resolved inconsistently before replacement; expected '{}', got '{}'",
                expected_source_path.display(),
                re_resolved_source.display()
            ));
        }
        let (current_sha256, _) = file_digest(&re_resolved_source).map_err(|e| {
            format!("could not calculate source DXF digest before replacement: {e}")
        })?;
        if current_sha256 != expected_source_sha256 {
            return Err(format!(
                "source DXF was modified concurrently before replacement: expected SHA-256 {}, current {}",
                expected_source_sha256,
                current_sha256
            ));
        }
        Ok(())
    };

    let excel_apply: ExcelApplyReport = handle_excel_table_apply_with_filesystem_and_validators(
        workspace,
        &ExcelTableApplyParams {
            output_file: recomputed.output_file.clone(),
            worksheet: recomputed.worksheet.clone(),
            table: recomputed.table.clone(),
            preview_token: recomputed.inner_excel_preview_token.clone(),
            approved: true,
            expected_project_revision: Some(recomputed.project_revision),
        },
        filesystem,
        Some(&validator),
        Some(&pre_replacement_source_validator),
    )?;

    if !excel_apply.manifest_registered {
        return Err(
            "workbook apply did not register artifact in manifest.json; active manifest is required"
                .into(),
        );
    }

    Ok(DxfQuantityApplyReport {
        preview_token: recomputed.preview_token,
        inner_excel_preview_token: recomputed.inner_excel_preview_token,
        project_id: recomputed.project_id,
        project_revision: recomputed.project_revision,
        input_file: recomputed.input_file,
        source_sha256: recomputed.source_sha256,
        output_file: excel_apply.output_file,
        worksheet: excel_apply.worksheet,
        output_sha256: excel_apply.sha256,
        output_size_bytes: excel_apply.size_bytes,
        completeness: recomputed.completeness,
        partial_results_approved: recomputed.requires_partial_approval
            && apply_request.allow_partial_results,
        reconciliation_requested: recomputed.reconciliation_requested,
        reconciliation_passed: recomputed.reconciliation_passed,
        quantity_row_count: recomputed.quantity_row_count,
        readback_verified: excel_apply.readback_verified,
        quantity_report_readback_verified: true,
        manifest_registered: excel_apply.manifest_registered,
        committed: excel_apply.committed,
        warnings: excel_apply.warnings,
        recovery_artifacts: excel_apply.recovery_artifacts,
    })
}
