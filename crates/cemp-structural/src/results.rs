//! # Vendor-Neutral Structural Results & EngineeringTable Normalization
//!
//! Typed structural analysis results (nodal displacements/rotations,
//! support reactions, member internal forces), deterministic validation,
//! `EngineeringTable` conversion via `cemp-units`, and canonical SHA-256 digests.

use cemp_units::{
    AngleRad, Dimension, EngineeringTable, EngineeringUnit, ForceN, ForcePerLengthNM, LengthMeter,
    MomentNm, MomentPerLengthNmM, QuantityValue, SourceCoordinate, TableCell, TableCellValue,
    TableColumn, TableDataType, TableDefinition, TableDiagnostic, TableProvenance, TableRow,
    UnitError,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub const STRUCTURAL_RESULTS_SCHEMA_VERSION: &str = "cemp.structural.results.v1";
pub const STRUCTURAL_RESULT_BUNDLE_SCHEMA_VERSION: &str = "cemp.structural.result_bundle.v1";

/// Validation and conversion errors for structural analysis results.
#[derive(Error, Debug, PartialEq, Clone, Serialize, Deserialize, JsonSchema)]
pub enum StructuralResultValidationError {
    #[error("Missing or empty metadata field '{field}'")]
    MissingMetadata { field: &'static str },

    #[error("Non-finite floating-point value in {entity} ({key}) field '{field}'")]
    NonFiniteValue {
        entity: &'static str,
        key: String,
        field: &'static str,
    },

    #[error("Negative station position in {entity} ({key}) field '{field}': {value}")]
    NegativeStation {
        entity: &'static str,
        key: String,
        field: &'static str,
        value: f64,
    },

    #[error("Duplicate result row key in {entity}: '{key}'")]
    DuplicateRowKey { entity: &'static str, key: String },

    #[error("Empty identifier in {entity} field '{field}'")]
    EmptyIdentifier {
        entity: &'static str,
        field: &'static str,
    },

    #[error("Incompatible EngineeringUnit dimension for '{role}': expected {expected:?}, got {actual:?}")]
    IncompatibleDisplayUnit {
        role: &'static str,
        expected: String,
        actual: String,
    },

    #[error("Unit conversion failed for {entity} ({key}) field '{field}': {reason}")]
    UnitConversion {
        entity: &'static str,
        key: String,
        field: &'static str,
        reason: String,
    },

    #[error("EngineeringTable validation failed for '{table_id}': {diagnostics:?}")]
    TableValidationFailed {
        table_id: String,
        diagnostics: Vec<String>,
    },

    #[error("Serialization failed during canonical hashing: {0}")]
    Serialization(String),
}

impl From<UnitError> for StructuralResultValidationError {
    fn from(value: UnitError) -> Self {
        Self::UnitConversion {
            entity: "unit",
            key: "quantity".to_string(),
            field: "value",
            reason: value.to_string(),
        }
    }
}

/// Source provenance metadata describing the solver and model producing the results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralResultSource {
    pub application: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_timestamp_utc: Option<String>,
}

/// Optional deterministic or upstream-queried metadata for each loading key present in results.
///
/// Fields that require upstream model queries (such as `loading_name`) remain `None` unless
/// explicitly retrieved from authoritative application metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLoadingMetadata {
    pub loading: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_name: Option<String>,
}

/// Raw column unit metadata captured verbatim from the upstream solver response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RawResultUnitMetadata {
    pub column_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_unit: Option<String>,
    pub unit_source: String,
}

/// Normalized global nodal displacement and rotation result (SI base: m, rad).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNodalDisplacement {
    pub loading: String,
    pub node_id: u32,
    pub u_x: LengthMeter,
    pub u_y: LengthMeter,
    pub u_z: LengthMeter,
    pub phi_x: AngleRad,
    pub phi_y: AngleRad,
    pub phi_z: AngleRad,
    pub coordinate_system: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// Normalized global support reaction result for an actually supported node (SI base: N, N·m).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSupportReaction {
    pub loading: String,
    pub node_id: u32,
    pub r_x: ForceN,
    pub r_y: ForceN,
    pub r_z: ForceN,
    pub m_x: MomentNm,
    pub m_y: MomentNm,
    pub m_z: MomentNm,
    pub coordinate_system: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// Normalized member-local internal forces at a discrete station (SI base: m, N, N·m).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralMemberInternalForce {
    pub loading: String,
    pub member_id: u32,
    pub station_index: usize,
    pub location_x: LengthMeter,
    pub n: ForceN,
    pub v_y: ForceN,
    pub v_z: ForceN,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m_t: Option<MomentNm>,
    pub m_y: MomentNm,
    pub m_z: MomentNm,
    pub axes_system: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// Normalized 2D surface internal forces and plate moments at a grid/mesh point
/// (SI base: `N·m/m` for moments `m_x, m_y, m_xy`; `N/m` for membrane/shear `n_x, n_y, n_xy, v_x, v_y`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurfaceInternalForce {
    pub loading: String,
    pub surface_id: u32,
    pub point_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<LengthMeter>,
    pub m_x: MomentPerLengthNmM,
    pub m_y: MomentPerLengthNmM,
    pub m_xy: MomentPerLengthNmM,
    pub n_x: ForcePerLengthNM,
    pub n_y: ForcePerLengthNM,
    pub n_xy: ForcePerLengthNM,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v_x: Option<ForcePerLengthNM>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v_y: Option<ForcePerLengthNM>,
    pub axes_system: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// Summary statistics computed strictly from validated result rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralResultSummary {
    pub nodal_displacement_count: usize,
    pub support_reaction_count: usize,
    pub member_internal_force_count: usize,
    pub loadings: Vec<String>,
    pub distinct_nodes_with_displacements: usize,
    pub distinct_supported_nodes_with_reactions: usize,
    pub distinct_members_with_internal_forces: usize,
    #[serde(default)]
    pub surface_internal_force_count: usize,
    #[serde(default)]
    pub distinct_surfaces_with_internal_forces: usize,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub max_abs_displacement_magnitude_m: Option<LengthMeter>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub max_abs_support_reaction_z_n: Option<ForceN>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub max_abs_moment_y_nm: Option<MomentNm>,
}

/// Validated `EngineeringTable` collection produced from a [`StructuralResultSet`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralEngineeringTables {
    pub nodal_displacements: EngineeringTable,
    pub support_reactions: EngineeringTable,
    pub member_internal_forces: EngineeringTable,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_internal_forces: Option<EngineeringTable>,
}

/// Complete normalized structural result set across displacements, reactions, member forces, and surface forces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralResultSet {
    pub schema_version: String,
    pub source: StructuralResultSource,
    #[serde(default)]
    pub nodal_displacements: Vec<StructuralNodalDisplacement>,
    #[serde(default)]
    pub support_reactions: Vec<StructuralSupportReaction>,
    #[serde(default)]
    pub member_internal_forces: Vec<StructuralMemberInternalForce>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_internal_forces: Vec<StructuralSurfaceInternalForce>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loading_catalog: Vec<StructuralLoadingMetadata>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unit_metadata: BTreeMap<String, Vec<RawResultUnitMetadata>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Persistent bundle combining normalized results, summary, and validated `EngineeringTable` views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralResultBundle {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    pub result_set: StructuralResultSet,
    pub summary: StructuralResultSummary,
    pub tables: StructuralEngineeringTables,
}

fn displacement_row_key(row: &StructuralNodalDisplacement) -> String {
    match row.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tag) => format!("{}:N{}:{}", row.loading.trim(), row.node_id, tag),
        None => format!("{}:N{}", row.loading.trim(), row.node_id),
    }
}

fn reaction_row_key(row: &StructuralSupportReaction) -> String {
    match row.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tag) => format!("{}:S{}:{}", row.loading.trim(), row.node_id, tag),
        None => format!("{}:S{}", row.loading.trim(), row.node_id),
    }
}

fn internal_force_row_key(row: &StructuralMemberInternalForce) -> String {
    match row.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tag) => format!(
            "{}:M{}:idx{}:{}",
            row.loading.trim(),
            row.member_id,
            row.station_index,
            tag
        ),
        None => format!(
            "{}:M{}:idx{}",
            row.loading.trim(),
            row.member_id,
            row.station_index
        ),
    }
}

fn surface_force_row_key(row: &StructuralSurfaceInternalForce) -> String {
    match row.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tag) => format!(
            "{}:SF{}:P{}:{}",
            row.loading.trim(),
            row.surface_id,
            row.point_id,
            tag
        ),
        None => format!(
            "{}:SF{}:P{}",
            row.loading.trim(),
            row.surface_id,
            row.point_id
        ),
    }
}

fn check_finite(
    entity: &'static str,
    key: &str,
    field: &'static str,
    value: f64,
) -> Result<(), StructuralResultValidationError> {
    if !value.is_finite() {
        return Err(StructuralResultValidationError::NonFiniteValue {
            entity,
            key: key.to_string(),
            field,
        });
    }
    Ok(())
}

fn convert_cell_quantity(
    entity: &'static str,
    key: &str,
    field: &'static str,
    si_value: f64,
    from: EngineeringUnit,
    to: EngineeringUnit,
    source: Option<SourceCoordinate>,
) -> Result<TableCell, StructuralResultValidationError> {
    let converted = from.convert(si_value, to).map_err(|e| {
        StructuralResultValidationError::UnitConversion {
            entity,
            key: key.to_string(),
            field,
            reason: e.to_string(),
        }
    })?;
    let q = QuantityValue::new(converted, to).map_err(|e| {
        StructuralResultValidationError::UnitConversion {
            entity,
            key: key.to_string(),
            field,
            reason: e.to_string(),
        }
    })?;
    Ok(TableCell {
        value: TableCellValue::Quantity(q),
        source,
    })
}

fn validate_display_unit(
    role: &'static str,
    expected: Dimension,
    unit: EngineeringUnit,
) -> Result<(), StructuralResultValidationError> {
    if unit.dimension() != expected {
        return Err(StructuralResultValidationError::IncompatibleDisplayUnit {
            role,
            expected: format!("{expected:?}"),
            actual: format!("{:?}", unit.dimension()),
        });
    }
    Ok(())
}

fn validate_engineering_table(
    table: &EngineeringTable,
) -> Result<(), StructuralResultValidationError> {
    let diagnostics: Vec<TableDiagnostic> = table.validate();
    if !diagnostics.is_empty() {
        return Err(StructuralResultValidationError::TableValidationFailed {
            table_id: table.definition.id.clone(),
            diagnostics: diagnostics
                .into_iter()
                .map(|d| format!("{:?}: {}", d.code, d.message))
                .collect(),
        });
    }
    Ok(())
}

fn col(id: &str, name: &str, data_type: TableDataType, required: bool) -> TableColumn {
    TableColumn {
        id: id.to_string(),
        name: name.to_string(),
        data_type,
        required,
    }
}

fn text_cell(val: impl Into<String>, source: Option<SourceCoordinate>) -> TableCell {
    TableCell {
        value: TableCellValue::Text(val.into()),
        source,
    }
}

fn int_cell(val: i64, source: Option<SourceCoordinate>) -> TableCell {
    TableCell {
        value: TableCellValue::Integer(val),
        source,
    }
}

fn opt_text_cell(val: Option<&str>, source: Option<SourceCoordinate>) -> TableCell {
    match val.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => TableCell {
            value: TableCellValue::Text(s.to_string()),
            source,
        },
        None => TableCell {
            value: TableCellValue::Empty,
            source,
        },
    }
}

impl StructuralResultSet {
    /// Validates completeness, finite values, non-negative stations, and key uniqueness.
    pub fn validate(&self) -> Result<(), StructuralResultValidationError> {
        if self.schema_version.trim().is_empty() {
            return Err(StructuralResultValidationError::MissingMetadata {
                field: "schema_version",
            });
        }
        if self.source.application.trim().is_empty() {
            return Err(StructuralResultValidationError::MissingMetadata {
                field: "source.application",
            });
        }
        if self.source.model_name.trim().is_empty() {
            return Err(StructuralResultValidationError::MissingMetadata {
                field: "source.model_name",
            });
        }

        let mut disp_keys = BTreeSet::new();
        for row in &self.nodal_displacements {
            if row.loading.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "nodal_displacement",
                    field: "loading",
                });
            }
            if row.coordinate_system.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "nodal_displacement",
                    field: "coordinate_system",
                });
            }
            let key = displacement_row_key(row);
            if !disp_keys.insert(key.clone()) {
                return Err(StructuralResultValidationError::DuplicateRowKey {
                    entity: "nodal_displacement",
                    key,
                });
            }
            check_finite("nodal_displacement", &key, "u_x", row.u_x.value())?;
            check_finite("nodal_displacement", &key, "u_y", row.u_y.value())?;
            check_finite("nodal_displacement", &key, "u_z", row.u_z.value())?;
            check_finite("nodal_displacement", &key, "phi_x", row.phi_x.value())?;
            check_finite("nodal_displacement", &key, "phi_y", row.phi_y.value())?;
            check_finite("nodal_displacement", &key, "phi_z", row.phi_z.value())?;
        }

        let mut react_keys = BTreeSet::new();
        for row in &self.support_reactions {
            if row.loading.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "support_reaction",
                    field: "loading",
                });
            }
            if row.coordinate_system.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "support_reaction",
                    field: "coordinate_system",
                });
            }
            let key = reaction_row_key(row);
            if !react_keys.insert(key.clone()) {
                return Err(StructuralResultValidationError::DuplicateRowKey {
                    entity: "support_reaction",
                    key,
                });
            }
            check_finite("support_reaction", &key, "r_x", row.r_x.value())?;
            check_finite("support_reaction", &key, "r_y", row.r_y.value())?;
            check_finite("support_reaction", &key, "r_z", row.r_z.value())?;
            check_finite("support_reaction", &key, "m_x", row.m_x.value())?;
            check_finite("support_reaction", &key, "m_y", row.m_y.value())?;
            check_finite("support_reaction", &key, "m_z", row.m_z.value())?;
        }

        let mut force_keys = BTreeSet::new();
        for row in &self.member_internal_forces {
            if row.loading.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "member_internal_force",
                    field: "loading",
                });
            }
            if row.axes_system.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "member_internal_force",
                    field: "axes_system",
                });
            }
            let key = internal_force_row_key(row);
            if !force_keys.insert(key.clone()) {
                return Err(StructuralResultValidationError::DuplicateRowKey {
                    entity: "member_internal_force",
                    key,
                });
            }
            check_finite(
                "member_internal_force",
                &key,
                "location_x",
                row.location_x.value(),
            )?;
            if row.location_x.value() < 0.0 {
                return Err(StructuralResultValidationError::NegativeStation {
                    entity: "member_internal_force",
                    key,
                    field: "location_x",
                    value: row.location_x.value(),
                });
            }
            check_finite("member_internal_force", &key, "n", row.n.value())?;
            check_finite("member_internal_force", &key, "v_y", row.v_y.value())?;
            check_finite("member_internal_force", &key, "v_z", row.v_z.value())?;
            if let Some(m_t) = &row.m_t {
                check_finite("member_internal_force", &key, "m_t", m_t.value())?;
            }
            check_finite("member_internal_force", &key, "m_y", row.m_y.value())?;
            check_finite("member_internal_force", &key, "m_z", row.m_z.value())?;
        }

        let mut surf_keys = BTreeSet::new();
        for row in &self.surface_internal_forces {
            if row.loading.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "surface_internal_force",
                    field: "loading",
                });
            }
            if row.axes_system.trim().is_empty() {
                return Err(StructuralResultValidationError::EmptyIdentifier {
                    entity: "surface_internal_force",
                    field: "axes_system",
                });
            }
            let key = surface_force_row_key(row);
            if !surf_keys.insert(key.clone()) {
                return Err(StructuralResultValidationError::DuplicateRowKey {
                    entity: "surface_internal_force",
                    key,
                });
            }
            for (opt_coord, field) in [(row.x, "x"), (row.y, "y"), (row.z, "z")] {
                if let Some(c) = opt_coord {
                    check_finite("surface_internal_force", &key, field, c.value())?;
                }
            }
            check_finite("surface_internal_force", &key, "m_x", row.m_x.value())?;
            check_finite("surface_internal_force", &key, "m_y", row.m_y.value())?;
            check_finite("surface_internal_force", &key, "m_xy", row.m_xy.value())?;
            check_finite("surface_internal_force", &key, "n_x", row.n_x.value())?;
            check_finite("surface_internal_force", &key, "n_y", row.n_y.value())?;
            check_finite("surface_internal_force", &key, "n_xy", row.n_xy.value())?;
            if let Some(vx) = row.v_x {
                check_finite("surface_internal_force", &key, "v_x", vx.value())?;
            }
            if let Some(vy) = row.v_y {
                check_finite("surface_internal_force", &key, "v_y", vy.value())?;
            }
        }

        Ok(())
    }

    /// Computes summary metrics from the result set.
    pub fn summary(&self) -> StructuralResultSummary {
        let mut loadings = BTreeSet::new();
        let mut disp_nodes = BTreeSet::new();
        let mut max_u: Option<f64> = None;

        for row in &self.nodal_displacements {
            loadings.insert(row.loading.trim().to_string());
            disp_nodes.insert(row.node_id);
            let ux = row.u_x.value();
            let uy = row.u_y.value();
            let uz = row.u_z.value();
            if ux.is_finite() && uy.is_finite() && uz.is_finite() {
                let mag = (ux * ux + uy * uy + uz * uz).sqrt();
                max_u = Some(max_u.map_or(mag, |prev| prev.max(mag)));
            }
        }

        let mut react_nodes = BTreeSet::new();
        let mut max_rz: Option<f64> = None;
        for row in &self.support_reactions {
            loadings.insert(row.loading.trim().to_string());
            react_nodes.insert(row.node_id);
            let rz = row.r_z.value().abs();
            if rz.is_finite() {
                max_rz = Some(max_rz.map_or(rz, |prev| prev.max(rz)));
            }
        }

        let mut members = BTreeSet::new();
        let mut max_my: Option<f64> = None;
        for row in &self.member_internal_forces {
            loadings.insert(row.loading.trim().to_string());
            members.insert(row.member_id);
            let my = row.m_y.value().abs();
            if my.is_finite() {
                max_my = Some(max_my.map_or(my, |prev| prev.max(my)));
            }
        }

        let mut surfaces = BTreeSet::new();
        for row in &self.surface_internal_forces {
            loadings.insert(row.loading.trim().to_string());
            surfaces.insert(row.surface_id);
        }

        StructuralResultSummary {
            nodal_displacement_count: self.nodal_displacements.len(),
            support_reaction_count: self.support_reactions.len(),
            member_internal_force_count: self.member_internal_forces.len(),
            loadings: loadings.into_iter().collect(),
            distinct_nodes_with_displacements: disp_nodes.len(),
            distinct_supported_nodes_with_reactions: react_nodes.len(),
            distinct_members_with_internal_forces: members.len(),
            surface_internal_force_count: self.surface_internal_forces.len(),
            distinct_surfaces_with_internal_forces: surfaces.len(),
            max_abs_displacement_magnitude_m: max_u.map(LengthMeter::new),
            max_abs_support_reaction_z_n: max_rz.map(ForceN::new),
            max_abs_moment_y_nm: max_my.map(MomentNm::new),
        }
    }

    /// Converts the validated result set into three validated `EngineeringTable`s
    /// using SI base units (`m`, `rad`, `N`, `N·m`).
    pub fn to_si_engineering_tables(
        &self,
        project_id: Option<&str>,
        project_revision: Option<u64>,
    ) -> Result<StructuralEngineeringTables, StructuralResultValidationError> {
        self.to_engineering_tables(
            project_id,
            project_revision,
            EngineeringUnit::M,
            EngineeringUnit::Rad,
            EngineeringUnit::N,
            EngineeringUnit::Nm,
        )
    }

    /// Converts the validated result set into three validated `EngineeringTable`s
    /// in the requested dimension-compatible display units.
    pub fn to_engineering_tables(
        &self,
        project_id: Option<&str>,
        project_revision: Option<u64>,
        length_unit: EngineeringUnit,
        angle_unit: EngineeringUnit,
        force_unit: EngineeringUnit,
        moment_unit: EngineeringUnit,
    ) -> Result<StructuralEngineeringTables, StructuralResultValidationError> {
        self.validate()?;
        validate_display_unit("length_unit", Dimension::Length, length_unit)?;
        validate_display_unit("angle_unit", Dimension::Angle, angle_unit)?;
        validate_display_unit("force_unit", Dimension::Force, force_unit)?;
        validate_display_unit("moment_unit", Dimension::Moment, moment_unit)?;

        let provenance = if project_id.is_some() || project_revision.is_some() {
            Some(TableProvenance {
                project_id: project_id.map(|s| s.to_string()),
                project_revision,
            })
        } else {
            None
        };

        let mut disp_table = EngineeringTable::new(TableDefinition {
            id: "structural.nodal_displacements".to_string(),
            name: "Nodal Displacements and Rotations".to_string(),
            worksheet: "NodalDisplacements".to_string(),
            columns: vec![
                col("loading", "Loading", TableDataType::Text, true),
                col("node_id", "Node ID", TableDataType::Integer, true),
                col(
                    "coordinate_system",
                    "Coordinate System",
                    TableDataType::Text,
                    true,
                ),
                col("u_x", "u_x", TableDataType::Quantity(length_unit), true),
                col("u_y", "u_y", TableDataType::Quantity(length_unit), true),
                col("u_z", "u_z", TableDataType::Quantity(length_unit), true),
                col("phi_x", "phi_x", TableDataType::Quantity(angle_unit), true),
                col("phi_y", "phi_y", TableDataType::Quantity(angle_unit), true),
                col("phi_z", "phi_z", TableDataType::Quantity(angle_unit), true),
                col("tag", "Tag", TableDataType::Text, false),
            ],
            provenance: provenance.clone(),
        });

        for (idx, row) in self.nodal_displacements.iter().enumerate() {
            let key = displacement_row_key(row);
            let src = |col_idx: usize| {
                Some(SourceCoordinate {
                    worksheet: "NodalDisplacements".to_string(),
                    row: idx + 2,
                    column: col_idx,
                })
            };
            disp_table.add_row(TableRow {
                id: key.clone(),
                cells: vec![
                    text_cell(row.loading.trim(), src(1)),
                    int_cell(i64::from(row.node_id), src(2)),
                    text_cell(row.coordinate_system.trim(), src(3)),
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "u_x",
                        row.u_x.value(),
                        EngineeringUnit::M,
                        length_unit,
                        src(4),
                    )?,
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "u_y",
                        row.u_y.value(),
                        EngineeringUnit::M,
                        length_unit,
                        src(5),
                    )?,
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "u_z",
                        row.u_z.value(),
                        EngineeringUnit::M,
                        length_unit,
                        src(6),
                    )?,
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "phi_x",
                        row.phi_x.value(),
                        EngineeringUnit::Rad,
                        angle_unit,
                        src(7),
                    )?,
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "phi_y",
                        row.phi_y.value(),
                        EngineeringUnit::Rad,
                        angle_unit,
                        src(8),
                    )?,
                    convert_cell_quantity(
                        "nodal_displacement",
                        &key,
                        "phi_z",
                        row.phi_z.value(),
                        EngineeringUnit::Rad,
                        angle_unit,
                        src(9),
                    )?,
                    opt_text_cell(row.tag.as_deref(), src(10)),
                ],
            });
        }
        validate_engineering_table(&disp_table)?;

        let mut react_table = EngineeringTable::new(TableDefinition {
            id: "structural.support_reactions".to_string(),
            name: "Nodal Support Reactions".to_string(),
            worksheet: "SupportReactions".to_string(),
            columns: vec![
                col("loading", "Loading", TableDataType::Text, true),
                col("node_id", "Node ID", TableDataType::Integer, true),
                col(
                    "coordinate_system",
                    "Coordinate System",
                    TableDataType::Text,
                    true,
                ),
                col("r_x", "R_x", TableDataType::Quantity(force_unit), true),
                col("r_y", "R_y", TableDataType::Quantity(force_unit), true),
                col("r_z", "R_z", TableDataType::Quantity(force_unit), true),
                col("m_x", "M_x", TableDataType::Quantity(moment_unit), true),
                col("m_y", "M_y", TableDataType::Quantity(moment_unit), true),
                col("m_z", "M_z", TableDataType::Quantity(moment_unit), true),
                col("tag", "Tag", TableDataType::Text, false),
            ],
            provenance: provenance.clone(),
        });

        for (idx, row) in self.support_reactions.iter().enumerate() {
            let key = reaction_row_key(row);
            let src = |col_idx: usize| {
                Some(SourceCoordinate {
                    worksheet: "SupportReactions".to_string(),
                    row: idx + 2,
                    column: col_idx,
                })
            };
            react_table.add_row(TableRow {
                id: key.clone(),
                cells: vec![
                    text_cell(row.loading.trim(), src(1)),
                    int_cell(i64::from(row.node_id), src(2)),
                    text_cell(row.coordinate_system.trim(), src(3)),
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "r_x",
                        row.r_x.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(4),
                    )?,
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "r_y",
                        row.r_y.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(5),
                    )?,
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "r_z",
                        row.r_z.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(6),
                    )?,
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "m_x",
                        row.m_x.value(),
                        EngineeringUnit::Nm,
                        moment_unit,
                        src(7),
                    )?,
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "m_y",
                        row.m_y.value(),
                        EngineeringUnit::Nm,
                        moment_unit,
                        src(8),
                    )?,
                    convert_cell_quantity(
                        "support_reaction",
                        &key,
                        "m_z",
                        row.m_z.value(),
                        EngineeringUnit::Nm,
                        moment_unit,
                        src(9),
                    )?,
                    opt_text_cell(row.tag.as_deref(), src(10)),
                ],
            });
        }
        validate_engineering_table(&react_table)?;

        let mut force_table = EngineeringTable::new(TableDefinition {
            id: "structural.member_internal_forces".to_string(),
            name: "Member Internal Forces".to_string(),
            worksheet: "MemberInternalForces".to_string(),
            columns: vec![
                col("loading", "Loading", TableDataType::Text, true),
                col("member_id", "Member ID", TableDataType::Integer, true),
                col(
                    "station_index",
                    "Station Index",
                    TableDataType::Integer,
                    true,
                ),
                col(
                    "location_x",
                    "x",
                    TableDataType::Quantity(length_unit),
                    true,
                ),
                col("axes_system", "Axes System", TableDataType::Text, true),
                col("n", "N", TableDataType::Quantity(force_unit), true),
                col("v_y", "V_y", TableDataType::Quantity(force_unit), true),
                col("v_z", "V_z", TableDataType::Quantity(force_unit), true),
                col("m_t", "M_t", TableDataType::Quantity(moment_unit), false),
                col("m_y", "M_y", TableDataType::Quantity(moment_unit), true),
                col("m_z", "M_z", TableDataType::Quantity(moment_unit), true),
                col("tag", "Tag", TableDataType::Text, false),
            ],
            provenance,
        });

        for (idx, row) in self.member_internal_forces.iter().enumerate() {
            let key = internal_force_row_key(row);
            let src = |col_idx: usize| {
                Some(SourceCoordinate {
                    worksheet: "MemberInternalForces".to_string(),
                    row: idx + 2,
                    column: col_idx,
                })
            };
            let station_i64 = i64::try_from(row.station_index).map_err(|_| {
                StructuralResultValidationError::UnitConversion {
                    entity: "member_internal_force",
                    key: key.clone(),
                    field: "station_index",
                    reason: "station_index overflows i64".to_string(),
                }
            })?;
            let m_t_cell = match &row.m_t {
                Some(m_t) => convert_cell_quantity(
                    "member_internal_force",
                    &key,
                    "m_t",
                    m_t.value(),
                    EngineeringUnit::Nm,
                    moment_unit,
                    src(9),
                )?,
                None => TableCell {
                    value: TableCellValue::Empty,
                    source: src(9),
                },
            };
            force_table.add_row(TableRow {
                id: key.clone(),
                cells: vec![
                    text_cell(row.loading.trim(), src(1)),
                    int_cell(i64::from(row.member_id), src(2)),
                    int_cell(station_i64, src(3)),
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "location_x",
                        row.location_x.value(),
                        EngineeringUnit::M,
                        length_unit,
                        src(4),
                    )?,
                    text_cell(row.axes_system.trim(), src(5)),
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "n",
                        row.n.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(6),
                    )?,
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "v_y",
                        row.v_y.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(7),
                    )?,
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "v_z",
                        row.v_z.value(),
                        EngineeringUnit::N,
                        force_unit,
                        src(8),
                    )?,
                    m_t_cell,
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "m_y",
                        row.m_y.value(),
                        EngineeringUnit::Nm,
                        moment_unit,
                        src(10),
                    )?,
                    convert_cell_quantity(
                        "member_internal_force",
                        &key,
                        "m_z",
                        row.m_z.value(),
                        EngineeringUnit::Nm,
                        moment_unit,
                        src(11),
                    )?,
                    opt_text_cell(row.tag.as_deref(), src(12)),
                ],
            });
        }
        validate_engineering_table(&force_table)?;

        let surface_table = if self.surface_internal_forces.is_empty() {
            None
        } else {
            let surf_provenance = project_id.map(|id| TableProvenance {
                project_id: Some(id.to_string()),
                project_revision,
            });
            let mut tbl = EngineeringTable::new(TableDefinition {
                id: "structural.surface_internal_forces".to_string(),
                name: "Surface Internal Forces".to_string(),
                worksheet: "SurfaceInternalForces".to_string(),
                columns: vec![
                    col("loading", "Loading", TableDataType::Text, true),
                    col("surface_id", "Surface ID", TableDataType::Integer, true),
                    col("point_id", "Point ID", TableDataType::Integer, true),
                    col("axes_system", "Axes System", TableDataType::Text, true),
                    col(
                        "m_x",
                        "m_x",
                        TableDataType::Quantity(EngineeringUnit::NmPerM),
                        true,
                    ),
                    col(
                        "m_y",
                        "m_y",
                        TableDataType::Quantity(EngineeringUnit::NmPerM),
                        true,
                    ),
                    col(
                        "m_xy",
                        "m_xy",
                        TableDataType::Quantity(EngineeringUnit::NmPerM),
                        true,
                    ),
                    col(
                        "n_x",
                        "n_x",
                        TableDataType::Quantity(EngineeringUnit::NPerM),
                        true,
                    ),
                    col(
                        "n_y",
                        "n_y",
                        TableDataType::Quantity(EngineeringUnit::NPerM),
                        true,
                    ),
                    col(
                        "n_xy",
                        "n_xy",
                        TableDataType::Quantity(EngineeringUnit::NPerM),
                        true,
                    ),
                    col("tag", "Tag", TableDataType::Text, false),
                ],
                provenance: surf_provenance,
            });
            for (idx, row) in self.surface_internal_forces.iter().enumerate() {
                let key = surface_force_row_key(row);
                let src = |col_idx: usize| {
                    Some(SourceCoordinate {
                        worksheet: "SurfaceInternalForces".to_string(),
                        row: idx + 2,
                        column: col_idx,
                    })
                };
                tbl.add_row(TableRow {
                    id: key.clone(),
                    cells: vec![
                        text_cell(row.loading.trim(), src(1)),
                        int_cell(i64::from(row.surface_id), src(2)),
                        int_cell(i64::from(row.point_id), src(3)),
                        text_cell(row.axes_system.trim(), src(4)),
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "m_x",
                            row.m_x.value(),
                            EngineeringUnit::NmPerM,
                            EngineeringUnit::NmPerM,
                            src(5),
                        )?,
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "m_y",
                            row.m_y.value(),
                            EngineeringUnit::NmPerM,
                            EngineeringUnit::NmPerM,
                            src(6),
                        )?,
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "m_xy",
                            row.m_xy.value(),
                            EngineeringUnit::NmPerM,
                            EngineeringUnit::NmPerM,
                            src(7),
                        )?,
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "n_x",
                            row.n_x.value(),
                            EngineeringUnit::NPerM,
                            EngineeringUnit::NPerM,
                            src(8),
                        )?,
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "n_y",
                            row.n_y.value(),
                            EngineeringUnit::NPerM,
                            EngineeringUnit::NPerM,
                            src(9),
                        )?,
                        convert_cell_quantity(
                            "surface_internal_force",
                            &key,
                            "n_xy",
                            row.n_xy.value(),
                            EngineeringUnit::NPerM,
                            EngineeringUnit::NPerM,
                            src(10),
                        )?,
                        opt_text_cell(row.tag.as_deref(), src(11)),
                    ],
                });
            }
            validate_engineering_table(&tbl)?;
            Some(tbl)
        };

        Ok(StructuralEngineeringTables {
            nodal_displacements: disp_table,
            support_reactions: react_table,
            member_internal_forces: force_table,
            surface_internal_forces: surface_table,
        })
    }
}

impl StructuralResultBundle {
    /// Builds a validated persistent bundle with summary and SI `EngineeringTable`s.
    pub fn build_si(
        result_set: StructuralResultSet,
        project_id: Option<String>,
        project_revision: Option<u64>,
    ) -> Result<Self, StructuralResultValidationError> {
        let tables =
            result_set.to_si_engineering_tables(project_id.as_deref(), project_revision)?;
        let summary = result_set.summary();
        Ok(Self {
            schema_version: STRUCTURAL_RESULT_BUNDLE_SCHEMA_VERSION.to_string(),
            project_id,
            project_revision,
            result_set,
            summary,
            tables,
        })
    }

    /// Validates both the result set and all embedded `EngineeringTable` instances.
    pub fn validate(&self) -> Result<(), StructuralResultValidationError> {
        self.result_set.validate()?;
        validate_engineering_table(&self.tables.nodal_displacements)?;
        validate_engineering_table(&self.tables.support_reactions)?;
        validate_engineering_table(&self.tables.member_internal_forces)?;
        if let Some(surface_tbl) = &self.tables.surface_internal_forces {
            validate_engineering_table(surface_tbl)?;
        }
        Ok(())
    }

    /// Computes a deterministic SHA-256 digest of the canonical serialized bundle JSON.
    pub fn canonical_sha256(&self) -> Result<String, StructuralResultValidationError> {
        self.validate()?;
        let initial_bytes = serde_json::to_vec(self)
            .map_err(|e| StructuralResultValidationError::Serialization(e.to_string()))?;
        let normalized: Self = serde_json::from_slice(&initial_bytes)
            .map_err(|e| StructuralResultValidationError::Serialization(e.to_string()))?;
        let bytes = serde_json::to_vec(&normalized)
            .map_err(|e| StructuralResultValidationError::Serialization(e.to_string()))?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }
}
