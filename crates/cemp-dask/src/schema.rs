//! Lossless Serde models for DASK `engineering-v1` schema versions `1.0.0` through `1.4.0`.
//!
//! Every struct preserves unexpected/unknown fields in `extra_fields` so that
//! unrecognized attributes are never silently discarded.

use crate::error::DaskError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Supported DASK `engineering-v1` schema versions.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum DaskSchemaVersion {
    V1_0,
    V1_1,
    V1_2,
    V1_3,
    V1_4,
}

impl DaskSchemaVersion {
    /// Parses exact supported DASK schemaVersion strings (`1.0.0`–`1.4.0`).
    pub fn parse(raw: &str) -> Result<Self, DaskError> {
        match raw.trim() {
            "1.0.0" => Ok(Self::V1_0),
            "1.1.0" => Ok(Self::V1_1),
            "1.2.0" => Ok(Self::V1_2),
            "1.3.0" => Ok(Self::V1_3),
            "1.4.0" => Ok(Self::V1_4),
            other => Err(DaskError::UnsupportedSchemaVersion {
                found: other.to_string(),
            }),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::V1_0 => "1.0.0",
            Self::V1_1 => "1.1.0",
            Self::V1_2 => "1.2.0",
            Self::V1_3 => "1.3.0",
            Self::V1_4 => "1.4.0",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskUnits {
    pub length: String,
    pub mass: String,
    pub angle: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskCoordinates {
    pub handedness: String,
    pub vertical: String,
    pub origin: [f64; 3],
    #[serde(default)]
    pub datum: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskProvenance {
    #[serde(default)]
    pub adapter: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub limitations: Vec<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskLevel {
    pub id: String,
    pub index: u32,
    pub name: String,
    pub z_mm: f64,
    #[serde(default)]
    pub axis_z_mm: Option<f64>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskNode {
    pub id: String,
    pub position: [f64; 3],
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskSection {
    pub id: String,
    pub shape: String,
    pub breadth_mm: f64,
    pub depth_mm: f64,
    pub material: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskColumnLine {
    pub id: String,
    pub tower: Option<String>,
    #[serde(default)]
    pub part_ids: Vec<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskMassEstimate {
    #[serde(default)]
    pub low_g: Option<f64>,
    #[serde(default)]
    pub high_g: Option<f64>,
    pub basis: String,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskCutPlane {
    pub point: [f64; 3],
    pub normal: [f64; 3],
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskRodEnd {
    #[serde(default)]
    pub joint_id: Option<String>,
    #[serde(default)]
    pub cut_plane: Option<DaskCutPlane>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskPanelLocalAxes {
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub n: [f64; 3],
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskConnectionEdge {
    pub edge_index: u32,
    pub joint_id: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

/// Polymorphic DASK part covering 1D `rod` and 2D `panel` (`wall` / `gusset`) elements
/// while retaining unknown fields for forward-compatibility and diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskPart {
    pub id: String,
    pub kind: String,
    pub role: String,
    #[serde(default)]
    pub tower: Option<String>,
    #[serde(default)]
    pub level_range: Option<[i64; 2]>,
    // 1D rod fields
    #[serde(default)]
    pub column_line_id: Option<String>,
    #[serde(default)]
    pub node_a: Option<String>,
    #[serde(default)]
    pub node_b: Option<String>,
    #[serde(default)]
    pub section_id: Option<String>,
    #[serde(default)]
    pub section_rotation_deg: Option<f64>,
    #[serde(default)]
    pub end_a: Option<DaskRodEnd>,
    #[serde(default)]
    pub end_b: Option<DaskRodEnd>,
    #[serde(default)]
    pub cut_length_mm: Option<f64>,
    // 2D panel / gusset fields
    #[serde(default)]
    pub polygon_node_ids: Vec<String>,
    #[serde(default)]
    pub thickness_mm: Option<f64>,
    #[serde(default)]
    pub local_axes: Option<DaskPanelLocalAxes>,
    #[serde(default)]
    pub grain_direction: Option<[f64; 3]>,
    #[serde(default)]
    pub end_member_ids: Vec<String>,
    #[serde(default)]
    pub connection_edges: Vec<DaskConnectionEdge>,
    #[serde(default)]
    pub joint_id: Option<String>,
    #[serde(default)]
    pub side: Option<String>,
    // Common fields
    #[serde(default)]
    pub stock_id: Option<String>,
    pub mass: DaskMassEstimate,
    #[serde(default)]
    pub display_color: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskJoint {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub node_ids: Vec<String>,
    #[serde(default)]
    pub part_ids: Vec<String>,
    #[serde(default)]
    pub behavior_record_ids: Vec<String>,
    pub adhesive_mass: DaskMassEstimate,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskStock {
    pub id: String,
    pub kind: String,
    pub length_mm: f64,
    pub width_mm: f64,
    pub thickness_mm: f64,
    pub mass: DaskMassEstimate,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskInputRecord {
    pub id: String,
    pub kind: String,
    pub source: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub range: Option<[f64; 2]>,
    pub basis: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskAnalysisSegment {
    pub id: String,
    pub physical_part_id: String,
    pub t0: f64,
    pub t1: f64,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskWallAssembly {
    pub id: String,
    #[serde(default)]
    pub tower: Option<String>,
    #[serde(default)]
    pub part_ids: Vec<String>,
    #[serde(default)]
    pub splice_joint_ids: Vec<String>,
    pub continuity_basis: String,
    #[serde(default)]
    pub joint_approval: Option<Value>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskFloorCheck {
    pub status: String,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskFloorPlate {
    pub id: String,
    pub level_id: String,
    pub role: String,
    pub group_id: String,
    #[serde(default)]
    pub polygon_node_ids: Vec<String>,
    #[serde(default)]
    pub boundary_member_ids: Vec<String>,
    pub boundary_basis: String,
    #[serde(default)]
    pub checks: BTreeMap<String, DaskFloorCheck>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskPhysicalBox {
    pub id: String,
    pub role: String,
    #[serde(default)]
    pub tower: Option<String>,
    #[serde(default)]
    pub level_id: Option<String>,
    pub center: [f64; 3],
    pub size_mm: [f64; 3],
    pub axes: [[f64; 3]; 3],
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskBridgeAssembly {
    pub id: String,
    pub from_level_id: String,
    pub to_level_id: String,
    #[serde(default)]
    pub part_ids: Vec<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskAccessOpening {
    pub id: String,
    pub floor_plate_id: String,
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub height_mm: f64,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskGeometryDetails {
    #[serde(default)]
    pub coverage: BTreeMap<String, String>,
    #[serde(default)]
    pub base: Option<DaskPhysicalBox>,
    #[serde(default)]
    pub hardware: Vec<DaskPhysicalBox>,
    #[serde(default)]
    pub bridges: Vec<DaskBridgeAssembly>,
    #[serde(default)]
    pub openings: Vec<DaskAccessOpening>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDrawingGridAxis {
    pub id: String,
    pub label: String,
    pub direction: String,
    pub position_mm: f64,
    #[serde(default)]
    pub tower: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDrawingSection {
    pub id: String,
    pub label: String,
    pub normal_axis: String,
    pub position_mm: f64,
    #[serde(default)]
    pub tower: Option<String>,
    #[serde(default)]
    pub axis_ref: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDrawingDetail {
    pub id: String,
    pub label: String,
    pub view: String,
    #[serde(default)]
    pub part_ids: Vec<String>,
    pub focus_mm: [f64; 3],
    pub window_mm: [f64; 2],
    #[serde(default)]
    pub joint_id: Option<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDrawing {
    #[serde(default)]
    pub grid_axes: Vec<DaskDrawingGridAxis>,
    #[serde(default)]
    pub sections: Vec<DaskDrawingSection>,
    #[serde(default)]
    pub details: Vec<DaskDrawingDetail>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDesignRelationBasis {
    pub kind: String,
    pub reference: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDesignRelationSource {
    pub path: String,
    pub sha256: String,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDesignRelationScope {
    #[serde(default)]
    pub part_ids: Vec<String>,
    #[serde(default)]
    pub column_line_ids: Vec<String>,
    #[serde(default)]
    pub joint_ids: Vec<String>,
    #[serde(default)]
    pub level_ids: Vec<String>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskDesignRelation {
    pub id: String,
    pub family: String,
    pub applicable: bool,
    pub purpose: String,
    pub revision_reason: String,
    pub basis: DaskDesignRelationBasis,
    pub source: DaskDesignRelationSource,
    pub scope: DaskDesignRelationScope,
    pub expected: Value,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}

fn deserialize_design_relations<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<DaskDesignRelation>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct VersionedRelations {
        schema_version: u32,
        records: Vec<DaskDesignRelation>,
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Relations {
        Legacy(Vec<DaskDesignRelation>),
        Versioned(VersionedRelations),
    }

    match Option::<Relations>::deserialize(deserializer)? {
        None => Ok(None),
        Some(Relations::Legacy(records)) => Ok(Some(records)),
        Some(Relations::Versioned(versioned)) if versioned.schema_version == 1 => {
            Ok(Some(versioned.records))
        }
        Some(Relations::Versioned(versioned)) => Err(serde::de::Error::custom(format!(
            "unsupported designRelations schemaVersion {}",
            versioned.schema_version
        ))),
    }
}

/// Raw parsed DASK `engineering-v1` model covering schema versions `1.0.0` through `1.4.0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaskModel {
    #[serde(default)]
    pub schema_version: Option<String>,
    pub version: String,
    pub project_id: String,
    pub alternative_id: String,
    pub scenario_id: String,
    pub track: String,
    pub scope: String,
    pub units: DaskUnits,
    pub coordinates: DaskCoordinates,
    pub provenance: DaskProvenance,
    #[serde(default)]
    pub levels: Vec<DaskLevel>,
    #[serde(default)]
    pub nodes: Vec<DaskNode>,
    #[serde(default)]
    pub sections: Vec<DaskSection>,
    #[serde(default)]
    pub column_lines: Vec<DaskColumnLine>,
    #[serde(default)]
    pub parts: Vec<DaskPart>,
    #[serde(default)]
    pub joints: Vec<DaskJoint>,
    #[serde(default)]
    pub stocks: Vec<DaskStock>,
    #[serde(default)]
    pub input_records: Vec<DaskInputRecord>,
    #[serde(default)]
    pub analysis_segments: Vec<DaskAnalysisSegment>,
    #[serde(default)]
    pub wall_assemblies: Option<Vec<DaskWallAssembly>>,
    #[serde(default)]
    pub floor_plates: Option<Vec<DaskFloorPlate>>,
    #[serde(default)]
    pub geometry_details: Option<DaskGeometryDetails>,
    #[serde(default)]
    pub drawing: Option<DaskDrawing>,
    #[serde(default, deserialize_with = "deserialize_design_relations")]
    pub design_relations: Option<Vec<DaskDesignRelation>>,
    #[serde(flatten)]
    pub extra_fields: BTreeMap<String, Value>,
}
