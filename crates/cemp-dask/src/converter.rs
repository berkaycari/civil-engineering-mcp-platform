//! Converts validated DASK `engineering-v1` models into a lossless
//! `DaskIntermediateModel` plus an honest, non-coercive `Partial` 1D
//! `StructuralModel` seed pending M6.7.2/M6.7.3 2D and dynamic core schemas.

use crate::error::DaskError;
use crate::id_map::{DaskEntityIdMap, DaskEntityKind};
use crate::schema::{DaskMassEstimate, DaskModel, DaskProvenance, DaskSchemaVersion};
use crate::units::{
    box_size_mm_to_si, deg_to_radians, grams_to_kilograms, mm_positive_to_meters, mm_to_meters,
    point_mm_to_meters, rectangular_section_mm_to_si,
};
use cemp_structural::{
    InputProvenanceStatus, LineType, MaterialCategory, MemberType, PropertyProvenanceRecord,
    StructuralCrossSection, StructuralLine, StructuralMaterial, StructuralMember, StructuralModel,
    StructuralModelMetadata, StructuralNode, UnsupportedEntityKind, UnsupportedEntityNotice,
};
use cemp_units::{
    AngleDeg, AngleRad, AreaM2, DensityKgM3, LengthMeter, LengthMm, MassG, MassKg, PoissonRatio,
    SecondMomentOfAreaM4, SpecificWeightNM3, StressPa, VolumeM3,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Schema identifier for the M6.7.1 intermediate representation.
pub const DASK_INTERMEDIATE_SCHEMA_VERSION: &str = "cemp.dask.intermediate.v1";

/// Overall conversion completeness status (never overstates partial conversions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversionCompleteness {
    Complete,
    Partial,
    Unsupported,
}

/// Per-entity conversion disposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityDispositionStatus {
    Complete,
    Partial,
    Unsupported,
}

/// Structured diagnostic emitted during DASK conversion without silent fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaskDiagnostic {
    pub code: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_kind: Option<DaskEntityKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dask_id: Option<String>,
    pub message: String,
}

/// Auditable record mapping each source DASK entity to its CEMP status and IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityConversionRecord {
    pub entity_kind: DaskEntityKind,
    pub dask_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_cemp_refs: Vec<String>,
    pub status: EntityDispositionStatus,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateMassRange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_kg: Option<MassKg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_kg: Option<MassKg>,
    pub basis: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateLevel {
    pub dask_id: String,
    pub cemp_id: u32,
    pub index: u32,
    pub name: String,
    pub z_mm: LengthMm,
    pub z_m: LengthMeter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_z_m: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateNode {
    pub dask_id: String,
    pub cemp_id: u32,
    pub position_mm: [LengthMm; 3],
    pub position_m: [LengthMeter; 3],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateSection {
    pub dask_id: String,
    pub cemp_id: u32,
    pub shape: String,
    pub material_name: String,
    pub breadth_m: LengthMeter,
    pub depth_m: LengthMeter,
    pub area_m2: AreaM2,
    pub inertia_y_m4: SecondMomentOfAreaM4,
    pub inertia_z_m4: SecondMomentOfAreaM4,
    pub torsion_constant_m4: SecondMomentOfAreaM4,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateRod {
    pub dask_id: String,
    pub cemp_part_id: u32,
    pub cemp_line_id: u32,
    pub cemp_member_id: u32,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_line_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_range: Option<[i64; 2]>,
    pub node_a_dask_id: String,
    pub node_b_dask_id: String,
    pub node_a_cemp_id: u32,
    pub node_b_cemp_id: u32,
    pub section_dask_id: String,
    pub section_cemp_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_deg: Option<AngleDeg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_rad: Option<AngleRad>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_length_m: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_a_joint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_b_joint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_id: Option<String>,
    pub mass: IntermediateMassRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediatePanel {
    pub dask_id: String,
    pub cemp_id: u32,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_range: Option<[i64; 2]>,
    pub polygon_node_dask_ids: Vec<String>,
    pub polygon_node_cemp_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_m: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_axes: Option<crate::schema::DaskPanelLocalAxes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain_direction: Option<[f64; 3]>,
    pub end_member_dask_ids: Vec<String>,
    pub connection_edges: Vec<crate::schema::DaskConnectionEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_id: Option<String>,
    pub mass: IntermediateMassRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateJoint {
    pub dask_id: String,
    pub cemp_id: u32,
    pub kind: String,
    pub node_dask_ids: Vec<String>,
    pub part_dask_ids: Vec<String>,
    pub behavior_record_ids: Vec<String>,
    pub adhesive_mass: IntermediateMassRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateStock {
    pub dask_id: String,
    pub cemp_id: u32,
    pub kind: String,
    pub length_m: LengthMeter,
    pub width_m: LengthMeter,
    pub thickness_m: LengthMeter,
    pub mass: IntermediateMassRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediatePhysicalBox {
    pub dask_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_id: Option<u32>,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_id: Option<String>,
    pub center_m: [LengthMeter; 3],
    pub size_m: [LengthMeter; 3],
    pub volume_m3: VolumeM3,
    pub axes: [[f64; 3]; 3],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateAccessOpening {
    pub dask_id: String,
    pub cemp_id: u32,
    pub floor_plate_id: String,
    pub a_m: [LengthMeter; 3],
    pub b_m: [LengthMeter; 3],
    pub height_m: LengthMeter,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntermediateGeometryDetails {
    pub coverage: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<IntermediatePhysicalBox>,
    pub hardware: Vec<IntermediatePhysicalBox>,
    pub bridges: Vec<crate::schema::DaskBridgeAssembly>,
    pub openings: Vec<IntermediateAccessOpening>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: BTreeMap<String, Value>,
}

/// Lossless, SI-normalized intermediate DASK engineering model preserving all entities,
/// provenance records, and unknown/extra fields prior to M6.7.2/M6.7.3 full mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaskIntermediateModel {
    pub intermediate_schema_version: String,
    pub source_schema_version: DaskSchemaVersion,
    pub source_sha256: String,
    pub model_version: String,
    pub project_id: String,
    pub alternative_id: String,
    pub scenario_id: String,
    pub track: String,
    pub scope: String,
    pub raw_units: crate::schema::DaskUnits,
    pub origin_m: [LengthMeter; 3],
    pub coordinates_handedness: String,
    pub coordinates_vertical: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinates_datum: Option<String>,
    pub provenance: DaskProvenance,
    pub levels: Vec<IntermediateLevel>,
    pub nodes: Vec<IntermediateNode>,
    pub sections: Vec<IntermediateSection>,
    pub column_lines: Vec<crate::schema::DaskColumnLine>,
    pub rods: Vec<IntermediateRod>,
    pub wall_panels: Vec<IntermediatePanel>,
    pub gusset_panels: Vec<IntermediatePanel>,
    pub joints: Vec<IntermediateJoint>,
    pub stocks: Vec<IntermediateStock>,
    pub input_records: Vec<crate::schema::DaskInputRecord>,
    pub analysis_segments: Vec<crate::schema::DaskAnalysisSegment>,
    pub wall_assemblies: Vec<crate::schema::DaskWallAssembly>,
    pub floor_plates: Vec<crate::schema::DaskFloorPlate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_details: Option<IntermediateGeometryDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<crate::schema::DaskDrawing>,
    pub design_relations: Vec<crate::schema::DaskDesignRelation>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_root_fields: BTreeMap<String, Value>,
}

/// Quantitative inventory of converted, partial, and unsupported entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaskInventorySummary {
    pub level_count: usize,
    pub node_count: usize,
    pub section_count: usize,
    pub material_count: usize,
    pub rod_count: usize,
    pub wall_panel_count: usize,
    pub gusset_count: usize,
    pub joint_count: usize,
    pub wall_assembly_count: usize,
    pub floor_plate_count: usize,
    pub hardware_count: usize,
    pub bridge_count: usize,
    pub opening_count: usize,
    pub stock_count: usize,
    pub input_record_count: usize,
    pub analysis_segment_count: usize,
    pub design_relation_count: usize,
    pub complete_entity_count: usize,
    pub partial_entity_count: usize,
    pub unsupported_entity_count: usize,
}

/// Complete output of M6.7.1 DASK-to-CEMP conversion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaskConversionOutput {
    pub completeness: ConversionCompleteness,
    pub intermediate_model: DaskIntermediateModel,
    /// Strictly 1D partial `StructuralModel` seed (nodes, lines, rod members, rectangular
    /// sections, provenance-tracked material entries). Panels, gussets, wall assemblies,
    /// floor plates, openings, and hardware are never coerced into 1D elements.
    pub partial_structural_model: StructuralModel,
    pub entity_id_map: DaskEntityIdMap,
    pub entity_dispositions: Vec<EntityConversionRecord>,
    pub provenance_records: Vec<PropertyProvenanceRecord>,
    pub unsupported_notices: Vec<UnsupportedEntityNotice>,
    pub diagnostics: Vec<DaskDiagnostic>,
    pub inventory: DaskInventorySummary,
}

/// Converts a validated `DaskModel` (and optional canonical raw JSON bytes for source SHA-256)
/// into a `DaskConversionOutput`.
pub fn convert_dask_to_cemp(
    model: &DaskModel,
    schema_version: DaskSchemaVersion,
    raw_source_bytes: Option<&[u8]>,
) -> Result<DaskConversionOutput, DaskError> {
    let source_sha256 = compute_source_sha256(model, raw_source_bytes)?;
    let id_map = build_entity_id_map(model)?;

    let mut diagnostics = Vec::new();
    let mut entity_dispositions = Vec::new();
    let mut provenance_records = Vec::new();
    let mut unsupported_notices = Vec::new();

    collect_extra_field_diagnostics(model, &mut diagnostics);

    // 1. Levels (intermediate preservation + elevation provenance)
    let mut intermediate_levels = Vec::with_capacity(model.levels.len());
    for lvl in &model.levels {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::Level, &lvl.id, "level")?;
        let z_m = mm_to_meters(lvl.z_mm, &format!("level '{}' zMm", lvl.id))?;
        let axis_z_m = lvl
            .axis_z_mm
            .map(|az| mm_to_meters(az, &format!("level '{}' axisZMm", lvl.id)))
            .transpose()?;
        intermediate_levels.push(IntermediateLevel {
            dask_id: lvl.id.clone(),
            cemp_id,
            index: lvl.index,
            name: lvl.name.clone(),
            z_mm: LengthMm::new(lvl.z_mm),
            z_m,
            axis_z_m,
            extra_fields: lvl.extra_fields.clone(),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Level,
            dask_id: lvl.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![format!("intermediate.level:{cemp_id}")],
            status: EntityDispositionStatus::Partial,
            reason: "Preserved in intermediate model (mm -> m); StructuralModel story groupings arrive in M6.7.2/M6.7.3".into(),
        });
    }

    // 2. Nodes -> both IntermediateNode and StructuralNode (Complete)
    let mut intermediate_nodes = Vec::with_capacity(model.nodes.len());
    let mut cemp_nodes = Vec::with_capacity(model.nodes.len());
    for node in &model.nodes {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::Node, &node.id, "node")?;
        let pos_m = point_mm_to_meters(node.position, &format!("node '{}'", node.id))?;
        intermediate_nodes.push(IntermediateNode {
            dask_id: node.id.clone(),
            cemp_id,
            position_mm: [
                LengthMm::new(node.position[0]),
                LengthMm::new(node.position[1]),
                LengthMm::new(node.position[2]),
            ],
            position_m: pos_m,
            extra_fields: node.extra_fields.clone(),
        });
        cemp_nodes.push(StructuralNode {
            id: cemp_id,
            x: pos_m[0],
            y: pos_m[1],
            z: pos_m[2],
            support_id: None,
            comment: Some(format!("dask_id={}", node.id)),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Node,
            dask_id: node.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![format!("node:{cemp_id}")],
            status: EntityDispositionStatus::Complete,
            reason: "Converted mm -> m into cemp-structural Node".into(),
        });
    }

    // 3. Materials extracted deterministically from DASK section material names.
    // DASK engineering-v1 stores material names (e.g., "balsa") and optional gram masses,
    // without measured E/G/nu values. We emit explicit Unknown provenance records and
    // diagnostic notices rather than pretending values are measured.
    let material_names: BTreeSet<String> =
        model.sections.iter().map(|s| s.material.clone()).collect();
    let mut cemp_materials = Vec::with_capacity(material_names.len());
    for mat_name in &material_names {
        let mat_id = lookup_id(&id_map, DaskEntityKind::Material, mat_name, "material")?;
        let category = if mat_name.to_ascii_lowercase().contains("balsa")
            || mat_name.to_ascii_lowercase().contains("timber")
            || mat_name.to_ascii_lowercase().contains("wood")
        {
            MaterialCategory::Timber
        } else {
            MaterialCategory::Other
        };
        // Provisional structural placeholder solely to satisfy StructuralMaterial::validate
        // in the partial 1D preview; explicitly flagged Unknown in provenance_records.
        cemp_materials.push(StructuralMaterial {
            id: mat_id,
            name: mat_name.clone(),
            category,
            elastic_modulus: StressPa::new(3.0e9),
            shear_modulus: None,
            poisson_ratio: PoissonRatio::from_valid_unchecked(0.3),
            unit_weight: SpecificWeightNM3::new(1_500.0),
            density: Some(DensityKgM3::new(150.0)),
            thermal_expansion_coefficient: None,
            yield_strength: None,
            ultimate_strength: None,
            comment: Some(format!(
                "PROVISIONAL_UNMEASURED_PLACEHOLDER dask_material={mat_name}; requires measured/orthotropic constitutive values in M6.7.2"
            )),
        });
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "material".into(),
            entity_id: Some(mat_id),
            property_name: "elastic_modulus_and_constitutive_model".into(),
            status: InputProvenanceStatus::Unknown,
            critical: true,
            source_reference: Some(format!("dask:material:{mat_name}")),
            note: Some(
                "DASK engineering-v1 model does not carry measured orthotropic E/G/nu; provisional isotropic placeholder cannot be promoted to EngineeringChecked".into(),
            ),
        });
        diagnostics.push(DaskDiagnostic {
            code: "UNMEASURED_MATERIAL_CONSTITUTIVE".into(),
            severity: "warning".into(),
            entity_kind: Some(DaskEntityKind::Material),
            dask_id: Some(mat_name.clone()),
            message: format!(
                "Material '{mat_name}' lacks measured constitutive moduli (E, G, nu) in DASK JSON; flagged Unknown in provenance_records"
            ),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Material,
            dask_id: mat_name.clone(),
            cemp_id: Some(mat_id),
            target_cemp_refs: vec![format!("material:{mat_id}")],
            status: EntityDispositionStatus::Partial,
            reason: "Constitutive stiffness/orthotropic timber properties not yet measured in DASK source; marked Unknown provenance".into(),
        });
    }

    // 4. Cross sections (mm -> m, mm² -> m², mm⁴ -> m⁴)
    let mut intermediate_sections = Vec::with_capacity(model.sections.len());
    let mut cemp_sections = Vec::with_capacity(model.sections.len());
    for sec in &model.sections {
        let sec_id = lookup_id(&id_map, DaskEntityKind::Section, &sec.id, "section")?;
        let mat_id = lookup_id(&id_map, DaskEntityKind::Material, &sec.material, "material")?;
        let b_m =
            mm_positive_to_meters(sec.breadth_mm, &format!("section '{}' breadthMm", sec.id))?;
        let d_m = mm_positive_to_meters(sec.depth_mm, &format!("section '{}' depthMm", sec.id))?;
        let (area, iy, iz, j) = rectangular_section_mm_to_si(
            sec.breadth_mm,
            sec.depth_mm,
            &format!("section '{}'", sec.id),
        )?;
        let shape_supported = sec.shape.eq_ignore_ascii_case("rectangle");
        if !shape_supported {
            diagnostics.push(DaskDiagnostic {
                code: "UNSUPPORTED_SECTION_SHAPE".into(),
                severity: "error".into(),
                entity_kind: Some(DaskEntityKind::Section),
                dask_id: Some(sec.id.clone()),
                message: format!(
                    "Section '{}' uses unsupported shape '{}'",
                    sec.id, sec.shape
                ),
            });
            return Err(DaskError::InvalidValue {
                entity: "section",
                id: sec.id.clone(),
                field: "shape".into(),
                reason: format!(
                    "only 'rectangle' cross-sections are supported in M6.7.1, found '{}'",
                    sec.shape
                ),
            });
        }
        intermediate_sections.push(IntermediateSection {
            dask_id: sec.id.clone(),
            cemp_id: sec_id,
            shape: sec.shape.clone(),
            material_name: sec.material.clone(),
            breadth_m: b_m,
            depth_m: d_m,
            area_m2: area,
            inertia_y_m4: iy,
            inertia_z_m4: iz,
            torsion_constant_m4: j,
            extra_fields: sec.extra_fields.clone(),
        });
        cemp_sections.push(StructuralCrossSection {
            id: sec_id,
            name: format!(
                "{} ({}x{} mm {})",
                sec.id, sec.breadth_mm, sec.depth_mm, sec.material
            ),
            shape_type: format!("{}:{}x{}mm", sec.shape, sec.breadth_mm, sec.depth_mm),
            material_id: mat_id,
            area,
            depth_m: Some(d_m),
            breadth_m: Some(b_m),
            shear_area_y: None,
            shear_area_z: None,
            moment_of_inertia_y: iy,
            moment_of_inertia_z: iz,
            torsion_constant: j,
            comment: Some(format!(
                "dask_id={}, b={}m, d={}m; Saint-Venant J approximated",
                sec.id,
                b_m.value(),
                d_m.value()
            )),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Section,
            dask_id: sec.id.clone(),
            cemp_id: Some(sec_id),
            target_cemp_refs: vec![format!("cross_section:{sec_id}")],
            status: EntityDispositionStatus::Complete,
            reason: "Rectangular cross-section converted mm -> m / m² / m⁴".into(),
        });
    }

    // 5. Parts: strictly distinguish 1D rods vs 2D wall panels vs 2D gussets.
    // Never coerce panels or gussets into 1D members.
    let mut intermediate_rods = Vec::new();
    let mut wall_panels = Vec::new();
    let mut gusset_panels = Vec::new();
    let mut cemp_lines = Vec::new();
    let mut cemp_members = Vec::new();

    for part in &model.parts {
        let converted_mass = convert_mass_estimate(&part.mass, &format!("part '{}'", part.id))?;
        match part.kind.as_str() {
            "rod" => {
                let part_cemp_id = lookup_id(&id_map, DaskEntityKind::RodPart, &part.id, "rod")?;
                let line_cemp_id =
                    lookup_id(&id_map, DaskEntityKind::StructuralLine, &part.id, "line")?;
                let member_cemp_id = lookup_id(
                    &id_map,
                    DaskEntityKind::StructuralMember,
                    &part.id,
                    "member",
                )?;
                let node_a_dask = part.node_a.as_deref().unwrap_or_default();
                let node_b_dask = part.node_b.as_deref().unwrap_or_default();
                let node_a_cemp = lookup_id(&id_map, DaskEntityKind::Node, node_a_dask, "nodeA")?;
                let node_b_cemp = lookup_id(&id_map, DaskEntityKind::Node, node_b_dask, "nodeB")?;
                let sec_dask = part.section_id.as_deref().unwrap_or_default();
                let sec_cemp = lookup_id(&id_map, DaskEntityKind::Section, sec_dask, "sectionId")?;
                let rot_deg = part.section_rotation_deg.map(AngleDeg::new);
                let rot_rad = part
                    .section_rotation_deg
                    .map(|deg| {
                        deg_to_radians(deg, &format!("part '{}' sectionRotationDeg", part.id))
                    })
                    .transpose()?;
                let cut_length_m = part
                    .cut_length_mm
                    .map(|mm| mm_positive_to_meters(mm, &format!("part '{}' cutLengthMm", part.id)))
                    .transpose()?;
                let end_a_joint_id = part.end_a.as_ref().and_then(|e| e.joint_id.clone());
                let end_b_joint_id = part.end_b.as_ref().and_then(|e| e.joint_id.clone());

                let member_type = match part.role.as_str() {
                    "column" => MemberType::Column,
                    "beam" | "bridge" | "panel-edge" => MemberType::Beam,
                    "brace" => MemberType::Truss,
                    _ => MemberType::Other,
                };
                cemp_lines.push(StructuralLine {
                    id: line_cemp_id,
                    line_type: LineType::Line,
                    node_ids: vec![node_a_cemp, node_b_cemp],
                    comment: Some(format!("dask_part_id={}", part.id)),
                });
                cemp_members.push(StructuralMember {
                    id: member_cemp_id,
                    line_id: line_cemp_id,
                    member_type,
                    section_id: sec_cemp,
                    start_hinge_id: None,
                    end_hinge_id: None,
                    rotation_angle_rad: rot_rad.unwrap_or_else(|| AngleRad::new(0.0)),
                    comment: Some(format!("dask_id={} role={}", part.id, part.role)),
                });

                let has_unmodeled_end_joints = end_a_joint_id.is_some() || end_b_joint_id.is_some();
                let status = if has_unmodeled_end_joints {
                    EntityDispositionStatus::Partial
                } else {
                    EntityDispositionStatus::Complete
                };
                let reason = if has_unmodeled_end_joints {
                    "1D rod geometry mapped to StructuralLine+StructuralMember; end joint stiffness/cut planes retained in intermediate model pending M6.7.2".into()
                } else {
                    "1D rod geometry converted mm -> m into StructuralLine+StructuralMember".into()
                };

                entity_dispositions.push(EntityConversionRecord {
                    entity_kind: DaskEntityKind::RodPart,
                    dask_id: part.id.clone(),
                    cemp_id: Some(part_cemp_id),
                    target_cemp_refs: vec![
                        format!("line:{line_cemp_id}"),
                        format!("member:{member_cemp_id}"),
                    ],
                    status,
                    reason,
                });

                intermediate_rods.push(IntermediateRod {
                    dask_id: part.id.clone(),
                    cemp_part_id: part_cemp_id,
                    cemp_line_id: line_cemp_id,
                    cemp_member_id: member_cemp_id,
                    role: part.role.clone(),
                    tower: part.tower.clone(),
                    column_line_id: part.column_line_id.clone(),
                    level_range: part.level_range,
                    node_a_dask_id: node_a_dask.to_string(),
                    node_b_dask_id: node_b_dask.to_string(),
                    node_a_cemp_id: node_a_cemp,
                    node_b_cemp_id: node_b_cemp,
                    section_dask_id: sec_dask.to_string(),
                    section_cemp_id: sec_cemp,
                    rotation_deg: rot_deg,
                    rotation_rad: rot_rad,
                    cut_length_m,
                    end_a_joint_id,
                    end_b_joint_id,
                    stock_id: part.stock_id.clone(),
                    mass: converted_mass,
                    note: part.note.clone(),
                    extra_fields: part.extra_fields.clone(),
                });
            }
            "panel" => {
                let is_gusset = part.role == "gusset";
                let kind = if is_gusset {
                    DaskEntityKind::PanelGussetPart
                } else {
                    DaskEntityKind::PanelWallPart
                };
                let cemp_id = lookup_id(&id_map, kind, &part.id, &part.role)?;
                let mut poly_cemp = Vec::with_capacity(part.polygon_node_ids.len());
                for nid in &part.polygon_node_ids {
                    poly_cemp.push(lookup_id(
                        &id_map,
                        DaskEntityKind::Node,
                        nid,
                        "polygonNode",
                    )?);
                }
                let thickness_m = part
                    .thickness_mm
                    .map(|mm| {
                        mm_positive_to_meters(mm, &format!("panel '{}' thicknessMm", part.id))
                    })
                    .transpose()?;
                let panel_obj = IntermediatePanel {
                    dask_id: part.id.clone(),
                    cemp_id,
                    role: part.role.clone(),
                    tower: part.tower.clone(),
                    level_range: part.level_range,
                    polygon_node_dask_ids: part.polygon_node_ids.clone(),
                    polygon_node_cemp_ids: poly_cemp,
                    thickness_m,
                    local_axes: part.local_axes.clone(),
                    grain_direction: part.grain_direction,
                    end_member_dask_ids: part.end_member_ids.clone(),
                    connection_edges: part.connection_edges.clone(),
                    joint_id: part.joint_id.clone(),
                    side: part.side.clone(),
                    stock_id: part.stock_id.clone(),
                    mass: converted_mass,
                    note: part.note.clone(),
                    extra_fields: part.extra_fields.clone(),
                };
                if is_gusset {
                    gusset_panels.push(panel_obj);
                    unsupported_notices.push(UnsupportedEntityNotice {
                        kind: UnsupportedEntityKind::GussetPlate,
                        entity_id: Some(part.id.clone()),
                        name: Some(format!("DASK gusset {}", part.id)),
                        reason: "2D gusset plate preserved in intermediate model; not coerced into 1D StructuralModel pending M6.7.2 2D surface/plate schema".into(),
                        blocking_for_level7: true,
                    });
                } else {
                    wall_panels.push(panel_obj);
                    unsupported_notices.push(UnsupportedEntityNotice {
                        kind: UnsupportedEntityKind::Panel2D,
                        entity_id: Some(part.id.clone()),
                        name: Some(format!("DASK wall panel {}", part.id)),
                        reason: "2D orthotropic wall panel (with grainDirection & connectionEdges) preserved in intermediate model; not coerced into 1D StructuralModel pending M6.7.2".into(),
                        blocking_for_level7: true,
                    });
                }
                entity_dispositions.push(EntityConversionRecord {
                    entity_kind: kind,
                    dask_id: part.id.clone(),
                    cemp_id: Some(cemp_id),
                    target_cemp_refs: vec![],
                    status: EntityDispositionStatus::Unsupported,
                    reason: "Preserved losslessly in intermediate model; 2D panel schema arrives in M6.7.2".into(),
                });
            }
            _ => {}
        }
    }

    // 6. Wall assemblies
    let wall_assemblies = model.wall_assemblies.clone().unwrap_or_default();
    for wa in &wall_assemblies {
        let cemp_id = lookup_id(
            &id_map,
            DaskEntityKind::WallAssembly,
            &wa.id,
            "wallAssembly",
        )?;
        unsupported_notices.push(UnsupportedEntityNotice {
            kind: UnsupportedEntityKind::WallAssembly,
            entity_id: Some(wa.id.clone()),
            name: Some(format!("WallAssembly {}", wa.id)),
            reason: format!(
                "Multi-panel wall assembly ({}, jointApproval={}) requires M6.7.2 2D splice/line-hinge representation",
                wa.continuity_basis,
                wa.joint_approval.is_some()
            ),
            blocking_for_level7: true,
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::WallAssembly,
            dask_id: wa.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![],
            status: EntityDispositionStatus::Unsupported,
            reason:
                "Preserved in intermediate model; splice continuity modeling deferred to M6.7.2"
                    .into(),
        });
    }

    // 7. Floor plates
    let floor_plates = model.floor_plates.clone().unwrap_or_default();
    for fp in &floor_plates {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::FloorPlate, &fp.id, "floorPlate")?;
        unsupported_notices.push(UnsupportedEntityNotice {
            kind: UnsupportedEntityKind::Other,
            entity_id: Some(fp.id.clone()),
            name: Some(format!("FloorPlate {}", fp.id)),
            reason: format!(
                "2D floor plate ({}, boundaryBasis={}) not coerced into 1D StructuralModel; preserved in intermediate model for M6.7.2/M6.7.3",
                fp.role, fp.boundary_basis
            ),
            blocking_for_level7: true,
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::FloorPlate,
            dask_id: fp.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![],
            status: EntityDispositionStatus::Unsupported,
            reason: "Preserved in intermediate model; diaphragm/2D plate schema arrives in M6.7.2/M6.7.3".into(),
        });
    }

    // 8. Joints (with stiffness/behavior provenance)
    let mut intermediate_joints = Vec::with_capacity(model.joints.len());
    for joint in &model.joints {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::Joint, &joint.id, "joint")?;
        let adhesive_mass =
            convert_mass_estimate(&joint.adhesive_mass, &format!("joint '{}'", joint.id))?;
        let has_behavior = !joint.behavior_record_ids.is_empty();
        if !has_behavior && joint.kind != "other" {
            unsupported_notices.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::NonLinearSupportOrHinge,
                entity_id: Some(joint.id.clone()),
                name: Some(format!("Joint {} ({})", joint.id, joint.kind)),
                reason: "Joint stiffness/behavior records are empty; semi-rigid spring modeling deferred to M6.7.2".into(),
                blocking_for_level7: true,
            });
        }
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: format!("joint:{}", joint.kind),
            entity_id: Some(cemp_id),
            property_name: "stiffness_and_adhesive_mass".into(),
            status: map_basis_to_provenance(&joint.adhesive_mass.basis),
            critical: joint.kind != "other",
            source_reference: Some(format!("dask:joint:{}", joint.id)),
            note: joint.detail.clone(),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Joint,
            dask_id: joint.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![],
            status: EntityDispositionStatus::Unsupported,
            reason: format!(
                "Joint kind '{}' retained in intermediate model; hinges/line releases arrive in M6.7.2",
                joint.kind
            ),
        });
        intermediate_joints.push(IntermediateJoint {
            dask_id: joint.id.clone(),
            cemp_id,
            kind: joint.kind.clone(),
            node_dask_ids: joint.node_ids.clone(),
            part_dask_ids: joint.part_ids.clone(),
            behavior_record_ids: joint.behavior_record_ids.clone(),
            adhesive_mass,
            detail: joint.detail.clone(),
            extra_fields: joint.extra_fields.clone(),
        });
    }

    // 9. Stocks
    let mut intermediate_stocks = Vec::with_capacity(model.stocks.len());
    for stock in &model.stocks {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::Stock, &stock.id, "stock")?;
        let l_m =
            mm_positive_to_meters(stock.length_mm, &format!("stock '{}' lengthMm", stock.id))?;
        let w_m = mm_positive_to_meters(stock.width_mm, &format!("stock '{}' widthMm", stock.id))?;
        let t_m = mm_positive_to_meters(
            stock.thickness_mm,
            &format!("stock '{}' thicknessMm", stock.id),
        )?;
        let mass = convert_mass_estimate(&stock.mass, &format!("stock '{}'", stock.id))?;
        intermediate_stocks.push(IntermediateStock {
            dask_id: stock.id.clone(),
            cemp_id,
            kind: stock.kind.clone(),
            length_m: l_m,
            width_m: w_m,
            thickness_m: t_m,
            mass,
            record_id: stock.record_id.clone(),
            extra_fields: stock.extra_fields.clone(),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::Stock,
            dask_id: stock.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![format!("intermediate.stock:{cemp_id}")],
            status: EntityDispositionStatus::Partial,
            reason: "Stock inventory converted mm/g -> m/kg in intermediate model".into(),
        });
    }

    // 10. Input records provenance (including explicit unit checks without mass/accel confusion)
    for rec in &model.input_records {
        let cemp_id = lookup_id(&id_map, DaskEntityKind::InputRecord, &rec.id, "inputRecord")?;
        if let Some(unit_str) = rec.unit.as_deref() {
            if unit_str.trim() == "g" && rec.kind == "measurement" {
                diagnostics.push(DaskDiagnostic {
                    code: "UNIT_GRAM_MASS_RECORD".into(),
                    severity: "info".into(),
                    entity_kind: Some(DaskEntityKind::InputRecord),
                    dask_id: Some(rec.id.clone()),
                    message: format!("Input record '{}' unit 'g' interpreted as Mass (gram -> kg), never gravitational acceleration", rec.id),
                });
            }
        }
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "input_record".into(),
            entity_id: Some(cemp_id),
            property_name: format!("{} ({})", rec.id, rec.kind),
            status: map_basis_to_provenance(&rec.basis),
            critical: true,
            source_reference: Some(format!("dask:inputRecord:{}|{}", rec.id, rec.source)),
            note: rec.unit.as_ref().map(|u| format!("unit={u}")),
        });
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::InputRecord,
            dask_id: rec.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![format!("provenance:{cemp_id}")],
            status: EntityDispositionStatus::Complete,
            reason: format!("Provenance record preserved with basis='{}'", rec.basis),
        });
    }

    // 11. Geometry details: base, hardware boxes, bridges, access openings
    let intermediate_geometry_details = if let Some(gd) = &model.geometry_details {
        let base = if let Some(b) = &gd.base {
            Some(convert_physical_box(b, None)?)
        } else {
            None
        };
        let mut hardware = Vec::with_capacity(gd.hardware.len());
        for hw in &gd.hardware {
            let hw_id = lookup_id(&id_map, DaskEntityKind::HardwareBox, &hw.id, "hardware")?;
            hardware.push(convert_physical_box(hw, Some(hw_id))?);
            unsupported_notices.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(hw.id.clone()),
                name: Some(format!("HardwareBox {} ({})", hw.id, hw.role)),
                reason: "Hardware/superimposed mass geometry preserved in intermediate model; mass assignment arrives in M6.7.3".into(),
                blocking_for_level7: true,
            });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::HardwareBox,
                dask_id: hw.id.clone(),
                cemp_id: Some(hw_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Unsupported,
                reason: "Hardware/weight-rod/roof-plate box converted mm -> m in intermediate model; nodal mass mapping arrives in M6.7.3".into(),
            });
        }

        let mut openings = Vec::with_capacity(gd.openings.len());
        for op in &gd.openings {
            let op_id = lookup_id(&id_map, DaskEntityKind::AccessOpening, &op.id, "opening")?;
            let a_m = point_mm_to_meters(op.a, &format!("opening '{}' a", op.id))?;
            let b_m = point_mm_to_meters(op.b, &format!("opening '{}' b", op.id))?;
            let height_m =
                mm_positive_to_meters(op.height_mm, &format!("opening '{}' heightMm", op.id))?;
            openings.push(IntermediateAccessOpening {
                dask_id: op.id.clone(),
                cemp_id: op_id,
                floor_plate_id: op.floor_plate_id.clone(),
                a_m,
                b_m,
                height_m,
                extra_fields: op.extra_fields.clone(),
            });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::AccessOpening,
                dask_id: op.id.clone(),
                cemp_id: Some(op_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Partial,
                reason: "Access opening envelope converted mm -> m in intermediate model; StructuralOpening schema arrives in M6.7.2".into(),
            });
        }

        for br in &gd.bridges {
            let br_id = lookup_id(&id_map, DaskEntityKind::BridgeAssembly, &br.id, "bridge")?;
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::BridgeAssembly,
                dask_id: br.id.clone(),
                cemp_id: Some(br_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Partial,
                reason: "Bridge assembly grouping preserved in intermediate model".into(),
            });
        }

        Some(IntermediateGeometryDetails {
            coverage: gd.coverage.clone(),
            base,
            hardware,
            bridges: gd.bridges.clone(),
            openings,
            extra_fields: gd.extra_fields.clone(),
        })
    } else {
        None
    };

    for seg in &model.analysis_segments {
        let cemp_id = lookup_id(
            &id_map,
            DaskEntityKind::AnalysisSegment,
            &seg.id,
            "analysisSegment",
        )?;
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::AnalysisSegment,
            dask_id: seg.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![],
            status: EntityDispositionStatus::Partial,
            reason: "Analysis sub-segment preserved in intermediate model".into(),
        });
    }

    let design_relations = model.design_relations.clone().unwrap_or_default();
    for rel in &design_relations {
        let cemp_id = lookup_id(
            &id_map,
            DaskEntityKind::DesignRelation,
            &rel.id,
            "designRelation",
        )?;
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::DesignRelation,
            dask_id: rel.id.clone(),
            cemp_id: Some(cemp_id),
            target_cemp_refs: vec![],
            status: EntityDispositionStatus::Partial,
            reason: format!(
                "DesignRelation ({}) preserved in intermediate model",
                rel.family
            ),
        });
    }

    let intermediate_model = DaskIntermediateModel {
        intermediate_schema_version: DASK_INTERMEDIATE_SCHEMA_VERSION.into(),
        source_schema_version: schema_version,
        source_sha256: source_sha256.clone(),
        model_version: model.version.clone(),
        project_id: model.project_id.clone(),
        alternative_id: model.alternative_id.clone(),
        scenario_id: model.scenario_id.clone(),
        track: model.track.clone(),
        scope: model.scope.clone(),
        raw_units: model.units.clone(),
        origin_m: point_mm_to_meters(model.coordinates.origin, "coordinates.origin")?,
        coordinates_handedness: model.coordinates.handedness.clone(),
        coordinates_vertical: model.coordinates.vertical.clone(),
        coordinates_datum: model.coordinates.datum.clone(),
        provenance: model.provenance.clone(),
        levels: intermediate_levels,
        nodes: intermediate_nodes,
        sections: intermediate_sections,
        column_lines: model.column_lines.clone(),
        rods: intermediate_rods,
        wall_panels,
        gusset_panels,
        joints: intermediate_joints,
        stocks: intermediate_stocks,
        input_records: model.input_records.clone(),
        analysis_segments: model.analysis_segments.clone(),
        wall_assemblies,
        floor_plates,
        geometry_details: intermediate_geometry_details,
        drawing: model.drawing.clone(),
        design_relations,
        extra_root_fields: model.extra_fields.clone(),
    };

    let partial_structural_model = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: format!(
                "{}-{}-{}",
                model.project_id, model.alternative_id, model.scenario_id
            ),
            model_id: Some(source_sha256),
            unit_system: "MetricSI".into(),
            coordinate_system: "cartesian_z_up".into(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some(format!(
                "cemp-dask/engineering-{}",
                schema_version.as_str()
            )),
            comment: Some(
                "Partial 1D structural preview from DASK engineering-v1; 2D panels, gussets, wall assemblies, floor plates, joints, and hardware remain in DaskIntermediateModel pending M6.7.2/M6.7.3".into(),
            ),
        },
        nodes: cemp_nodes,
        lines: cemp_lines,
        members: cemp_members,
        materials: cemp_materials,
        cross_sections: cemp_sections,
        ..StructuralModel::default()
    };

    // Validate the generated 1D structural subset using cemp-structural itself.
    if !partial_structural_model.nodes.is_empty() {
        partial_structural_model
            .validate()
            .map_err(|e| DaskError::InvalidValue {
                entity: "partial_structural_model",
                id: model.project_id.clone(),
                field: "validate".into(),
                reason: e.to_string(),
            })?;
    }

    let complete_count = entity_dispositions
        .iter()
        .filter(|e| e.status == EntityDispositionStatus::Complete)
        .count();
    let partial_count = entity_dispositions
        .iter()
        .filter(|e| e.status == EntityDispositionStatus::Partial)
        .count();
    let unsupported_count = entity_dispositions
        .iter()
        .filter(|e| e.status == EntityDispositionStatus::Unsupported)
        .count();

    let completeness = if partial_structural_model.members.is_empty() {
        ConversionCompleteness::Unsupported
    } else if partial_count == 0
        && unsupported_count == 0
        && unsupported_notices.is_empty()
        && !provenance_records
            .iter()
            .any(|p| p.critical && p.status != InputProvenanceStatus::Measured)
    {
        ConversionCompleteness::Complete
    } else {
        ConversionCompleteness::Partial
    };

    let inventory = DaskInventorySummary {
        level_count: intermediate_model.levels.len(),
        node_count: intermediate_model.nodes.len(),
        section_count: intermediate_model.sections.len(),
        material_count: partial_structural_model.materials.len(),
        rod_count: intermediate_model.rods.len(),
        wall_panel_count: intermediate_model.wall_panels.len(),
        gusset_count: intermediate_model.gusset_panels.len(),
        joint_count: intermediate_model.joints.len(),
        wall_assembly_count: intermediate_model.wall_assemblies.len(),
        floor_plate_count: intermediate_model.floor_plates.len(),
        hardware_count: intermediate_model
            .geometry_details
            .as_ref()
            .map_or(0, |g| g.hardware.len()),
        bridge_count: intermediate_model
            .geometry_details
            .as_ref()
            .map_or(0, |g| g.bridges.len()),
        opening_count: intermediate_model
            .geometry_details
            .as_ref()
            .map_or(0, |g| g.openings.len()),
        stock_count: intermediate_model.stocks.len(),
        input_record_count: intermediate_model.input_records.len(),
        analysis_segment_count: intermediate_model.analysis_segments.len(),
        design_relation_count: intermediate_model.design_relations.len(),
        complete_entity_count: complete_count,
        partial_entity_count: partial_count,
        unsupported_entity_count: unsupported_count,
    };

    Ok(DaskConversionOutput {
        completeness,
        intermediate_model,
        partial_structural_model,
        entity_id_map: id_map,
        entity_dispositions,
        provenance_records,
        unsupported_notices,
        diagnostics,
        inventory,
    })
}

fn build_entity_id_map(model: &DaskModel) -> Result<DaskEntityIdMap, DaskError> {
    let material_names: Vec<String> = model
        .sections
        .iter()
        .map(|s| s.material.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let rod_ids: Vec<String> = model
        .parts
        .iter()
        .filter(|p| p.kind == "rod")
        .map(|p| p.id.clone())
        .collect();
    let wall_panel_ids: Vec<String> = model
        .parts
        .iter()
        .filter(|p| p.kind == "panel" && p.role != "gusset")
        .map(|p| p.id.clone())
        .collect();
    let gusset_ids: Vec<String> = model
        .parts
        .iter()
        .filter(|p| p.kind == "panel" && p.role == "gusset")
        .map(|p| p.id.clone())
        .collect();

    let mut buckets = vec![
        (
            DaskEntityKind::Level,
            model.levels.iter().map(|x| x.id.clone()).collect(),
        ),
        (
            DaskEntityKind::Node,
            model.nodes.iter().map(|x| x.id.clone()).collect(),
        ),
        (
            DaskEntityKind::Section,
            model.sections.iter().map(|x| x.id.clone()).collect(),
        ),
        (DaskEntityKind::Material, material_names),
        (
            DaskEntityKind::ColumnLine,
            model.column_lines.iter().map(|x| x.id.clone()).collect(),
        ),
        (DaskEntityKind::RodPart, rod_ids.clone()),
        (DaskEntityKind::StructuralLine, rod_ids.clone()),
        (DaskEntityKind::StructuralMember, rod_ids),
        (DaskEntityKind::PanelWallPart, wall_panel_ids),
        (DaskEntityKind::PanelGussetPart, gusset_ids),
        (
            DaskEntityKind::Joint,
            model.joints.iter().map(|x| x.id.clone()).collect(),
        ),
        (
            DaskEntityKind::Stock,
            model.stocks.iter().map(|x| x.id.clone()).collect(),
        ),
        (
            DaskEntityKind::InputRecord,
            model.input_records.iter().map(|x| x.id.clone()).collect(),
        ),
        (
            DaskEntityKind::AnalysisSegment,
            model
                .analysis_segments
                .iter()
                .map(|x| x.id.clone())
                .collect(),
        ),
    ];

    if let Some(walls) = &model.wall_assemblies {
        buckets.push((
            DaskEntityKind::WallAssembly,
            walls.iter().map(|x| x.id.clone()).collect(),
        ));
    }
    if let Some(plates) = &model.floor_plates {
        buckets.push((
            DaskEntityKind::FloorPlate,
            plates.iter().map(|x| x.id.clone()).collect(),
        ));
    }
    if let Some(gd) = &model.geometry_details {
        buckets.push((
            DaskEntityKind::HardwareBox,
            gd.hardware.iter().map(|x| x.id.clone()).collect(),
        ));
        buckets.push((
            DaskEntityKind::BridgeAssembly,
            gd.bridges.iter().map(|x| x.id.clone()).collect(),
        ));
        buckets.push((
            DaskEntityKind::AccessOpening,
            gd.openings.iter().map(|x| x.id.clone()).collect(),
        ));
    }
    if let Some(dr) = &model.drawing {
        buckets.push((
            DaskEntityKind::DrawingAxis,
            dr.grid_axes.iter().map(|x| x.id.clone()).collect(),
        ));
        buckets.push((
            DaskEntityKind::DrawingSection,
            dr.sections.iter().map(|x| x.id.clone()).collect(),
        ));
        buckets.push((
            DaskEntityKind::DrawingDetail,
            dr.details.iter().map(|x| x.id.clone()).collect(),
        ));
    }
    if let Some(rels) = &model.design_relations {
        buckets.push((
            DaskEntityKind::DesignRelation,
            rels.iter().map(|x| x.id.clone()).collect(),
        ));
    }

    DaskEntityIdMap::build(buckets)
}

fn lookup_id(
    id_map: &DaskEntityIdMap,
    kind: DaskEntityKind,
    dask_id: &str,
    field: &str,
) -> Result<u32, DaskError> {
    id_map
        .get_cemp_id(kind, dask_id)
        .ok_or_else(|| DaskError::InvalidValue {
            entity: "id_map",
            id: dask_id.to_string(),
            field: field.to_string(),
            reason: format!("missing mapped ID for {kind:?} '{dask_id}'"),
        })
}

fn convert_mass_estimate(
    mass: &DaskMassEstimate,
    context: &str,
) -> Result<IntermediateMassRange, DaskError> {
    let low_kg = mass
        .low_g
        .map(|g| grams_to_kilograms(g, &format!("{context} mass.lowG")))
        .transpose()?;
    let high_kg = mass
        .high_g
        .map(|g| grams_to_kilograms(g, &format!("{context} mass.highG")))
        .transpose()?;
    Ok(IntermediateMassRange {
        low_g: mass.low_g.map(MassG::new).map(|q| q.value()),
        high_g: mass.high_g.map(MassG::new).map(|q| q.value()),
        low_kg,
        high_kg,
        basis: mass.basis.clone(),
        record_id: mass.record_id.clone(),
    })
}

fn convert_physical_box(
    item: &crate::schema::DaskPhysicalBox,
    cemp_id: Option<u32>,
) -> Result<IntermediatePhysicalBox, DaskError> {
    let center_m = point_mm_to_meters(item.center, &format!("box '{}' center", item.id))?;
    let (size_m, volume_m3) =
        box_size_mm_to_si(item.size_mm, &format!("box '{}' sizeMm", item.id))?;
    Ok(IntermediatePhysicalBox {
        dask_id: item.id.clone(),
        cemp_id,
        role: item.role.clone(),
        tower: item.tower.clone(),
        level_id: item.level_id.clone(),
        center_m,
        size_m,
        volume_m3,
        axes: item.axes,
        extra_fields: item.extra_fields.clone(),
    })
}

fn map_basis_to_provenance(basis: &str) -> InputProvenanceStatus {
    match basis.trim().to_ascii_lowercase().as_str() {
        "measured" => InputProvenanceStatus::Measured,
        "estimated" => InputProvenanceStatus::Estimated,
        "assumed" => InputProvenanceStatus::Assumed,
        _ => InputProvenanceStatus::Unknown,
    }
}

fn compute_source_sha256(
    model: &DaskModel,
    raw_source_bytes: Option<&[u8]>,
) -> Result<String, DaskError> {
    let mut hasher = Sha256::new();
    if let Some(bytes) = raw_source_bytes {
        hasher.update(bytes);
    } else {
        let json = serde_json::to_vec(model)
            .map_err(|e| DaskError::JsonParse(format!("failed to hash DASK model: {e}")))?;
        hasher.update(json);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn collect_extra_field_diagnostics(model: &DaskModel, out: &mut Vec<DaskDiagnostic>) {
    record_extra_keys("root", None, None, &model.extra_fields, out);
    for l in &model.levels {
        record_extra_keys(
            "level",
            Some(DaskEntityKind::Level),
            Some(&l.id),
            &l.extra_fields,
            out,
        );
    }
    for n in &model.nodes {
        record_extra_keys(
            "node",
            Some(DaskEntityKind::Node),
            Some(&n.id),
            &n.extra_fields,
            out,
        );
    }
    for s in &model.sections {
        record_extra_keys(
            "section",
            Some(DaskEntityKind::Section),
            Some(&s.id),
            &s.extra_fields,
            out,
        );
    }
    for p in &model.parts {
        let k = match (p.kind.as_str(), p.role.as_str()) {
            ("rod", _) => Some(DaskEntityKind::RodPart),
            ("panel", "gusset") => Some(DaskEntityKind::PanelGussetPart),
            ("panel", _) => Some(DaskEntityKind::PanelWallPart),
            _ => None,
        };
        record_extra_keys("part", k, Some(&p.id), &p.extra_fields, out);
    }
    for j in &model.joints {
        record_extra_keys(
            "joint",
            Some(DaskEntityKind::Joint),
            Some(&j.id),
            &j.extra_fields,
            out,
        );
    }
}

fn record_extra_keys(
    scope: &str,
    entity_kind: Option<DaskEntityKind>,
    id: Option<&str>,
    extra: &BTreeMap<String, Value>,
    out: &mut Vec<DaskDiagnostic>,
) {
    for key in extra.keys() {
        out.push(DaskDiagnostic {
            code: "UNKNOWN_EXTRA_FIELD_PRESERVED".into(),
            severity: "warning".into(),
            entity_kind,
            dask_id: id.map(ToString::to_string),
            message: format!(
                "Unknown field '{key}' at {scope} preserved losslessly in extra_fields"
            ),
        });
    }
}
