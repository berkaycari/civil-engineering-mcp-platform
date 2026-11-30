//! Full M6.7.5 mapping from validated DASK `engineering-v1` models (via
//! [`DaskIntermediateModel`]) into CEMP [`ExtendedStructuralModel`] including
//! orthotropic balsa/timber materials, 2D wall/gusset/floor surfaces, supports,
//! semi-rigid joints, mass conservation, modal settings, and KYH1/KYH2
//! accelerograms without inventing `Measured` provenance.

use crate::converter::{
    convert_dask_to_cemp, ConversionCompleteness, DaskConversionOutput, DaskDiagnostic,
    DaskIntermediateModel, EntityConversionRecord, EntityDispositionStatus, IntermediateMassRange,
    IntermediatePanel,
};
use crate::error::DaskError;
use crate::id_map::{DaskEntityIdMap, DaskEntityKind};
use crate::schema::{DaskModel, DaskSchemaVersion};
use crate::units::gravity_g_to_mps2;
use crate::validation::validate_dask_model;
use cemp_structural::{
    find_column_story_continuity_gaps, AccelerationTimeHistory, AccelerationUnitTag,
    AccelerogramSourceKind, CombinationType, ConnectionModelKind, DampingModel, ExcitationAxis,
    ExtendedStructuralModel, InputProvenanceStatus, LineSupportCoordinateSystem,
    LoadActionCategory, LoadCombinationItem, LoadToMassConversion, MassMatrixType,
    MaterialCategory, MaterialReference, ModalEigenSolverMethod, OrthotropicAxisConvention,
    OrthotropicPropertyProvenance, PropertyProvenanceRecord, RotationalDofBehavior,
    StaticAnalysisType, StructuralDampingDefinition, StructuralLineSupport,
    StructuralLinearLinkProperty, StructuralLinkElement, StructuralLoadCase,
    StructuralLoadCombination, StructuralModalAnalysisSettings, StructuralNodalMass,
    StructuralNodalSupport, StructuralOrthotropicMaterial, StructuralSemiRigidJoint,
    StructuralStaticAnalysisSettings, StructuralSurface, StructuralSurfaceClassification,
    StructuralSurfaceLocalAxes, StructuralSurfaceOpening, StructuralSurfaceThickness,
    StructuralTimeHistoryAnalysisSettings, StructuralTimeHistoryCase, SurfaceNormalSense,
    SurfaceStiffnessType, TimeHistoryExcitation, TimeIntegrationScheme, TranslationalDofBehavior,
    UnsupportedEntityKind, UnsupportedEntityNotice,
};
use cemp_units::{
    AccelerationMps2, AngleRad, AreaM2, DampingRatio, DensityKgM3, FiniteFactor, LengthMeter,
    MassKg, NonNegativeFactor, RotationalStiffnessNmRad, SpecificWeightNM3, StressPa, TimeS,
    TranslationalStiffnessNM, STANDARD_GRAVITY_M_S2,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Provenance-tagged orthotropic timber/balsa constitutive input supplied by an engineer or laboratory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskOrthotropicMaterialOverride {
    pub e1_pa: f64,
    pub e2_pa: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e3_pa: Option<f64>,
    pub g12_pa: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g13_pa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g23_pa: Option<f64>,
    pub nu12: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nu13: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nu23: Option<f64>,
    pub density_kg_m3: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_strength_pa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perpendicular_strength_pa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shear_strength_pa: Option<f64>,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_provenance: Option<OrthotropicPropertyProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
}

/// Optional calibrated stiffness specification for a DASK joint ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskJointStiffnessOverride {
    pub rotational_stiffness_nm_rad: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axial_translational_stiffness_n_m: Option<f64>,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
}

/// Optional ground-motion accelerogram input (`KYH1` / `KYH2`) prior to SI conversion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskAccelerogramInput {
    pub name: String,
    pub dt_s: f64,
    pub values: Vec<f64>,
    pub unit: AccelerationUnitTag,
    pub direction: ExcitationAxis,
    #[serde(default = "default_scale_one")]
    pub scale_factor: f64,
    #[serde(default)]
    pub source_kind: AccelerogramSourceKind,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
}

fn default_scale_one() -> f64 {
    1.0
}

/// Explicit analytical coupling mode converting physical DASK face-offset `joints`
/// (`3–6 mm` rod/panel separations without `rigidNodePairs`) into intermediate station
/// nodes plus 2-node glue interface `StructuralLinkElement`s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskFaceOffsetJointCouplingOptions {
    #[serde(default = "default_true_flag")]
    pub enabled: bool,
    /// Maximum centerline/edge separation (m) treated as physical face contact (default `0.009` m = 9 mm).
    #[serde(default = "default_max_face_offset_m")]
    pub max_face_offset_m: f64,
    /// Default translational glue interface stiffness (N/m) when no joint calibration override exists.
    #[serde(default = "default_glue_translational_stiffness_nm")]
    pub translational_stiffness_n_m: f64,
    /// Default rotational glue interface stiffness (N*m/rad) when no joint calibration override exists.
    #[serde(default = "default_glue_rotational_stiffness_nm_rad")]
    pub rotational_stiffness_nm_rad: f64,
    /// Explicit provenance tag for uncalibrated glue springs (`Estimated` or `Assumed`; never `Measured`).
    #[serde(default = "default_estimated_provenance")]
    pub stiffness_provenance: InputProvenanceStatus,
    /// Also generate disjoint tower/level Z-diaphragm groups from DASK `levels`.
    #[serde(default)]
    pub generate_story_diaphragms: bool,
}

fn default_true_flag() -> bool {
    true
}

fn default_max_face_offset_m() -> f64 {
    0.009
}

fn default_glue_translational_stiffness_nm() -> f64 {
    1.0e8
}

fn default_glue_rotational_stiffness_nm_rad() -> f64 {
    25.0
}

fn default_estimated_provenance() -> InputProvenanceStatus {
    InputProvenanceStatus::Estimated
}

impl Default for DaskFaceOffsetJointCouplingOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            max_face_offset_m: default_max_face_offset_m(),
            translational_stiffness_n_m: default_glue_translational_stiffness_nm(),
            rotational_stiffness_nm_rad: default_glue_rotational_stiffness_nm_rad(),
            stiffness_provenance: default_estimated_provenance(),
            generate_story_diaphragms: false,
        }
    }
}

/// Explicit engineering options controlling M6.7.5 extended structural mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskExtendedConversionOptions {
    /// Material constitutive overrides keyed by DASK material name (e.g. `"balsa"`).
    #[serde(default)]
    pub orthotropic_materials: BTreeMap<String, DaskOrthotropicMaterialOverride>,
    /// Explicit structural floor opt-in and thickness in meters. Without it, floorPlates are architectural contours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_plate_thickness_m: Option<f64>,
    /// Provenance attached to `floor_plate_thickness_m`.
    #[serde(default = "default_unknown_provenance")]
    pub floor_plate_thickness_provenance: InputProvenanceStatus,
    /// Optional explicit mass overrides in kilograms keyed by DASK part/joint/hardware ID.
    #[serde(default)]
    pub part_mass_overrides_kg: BTreeMap<String, (f64, InputProvenanceStatus)>,
    /// Optional explicit hardware mass overrides in kilograms keyed by hardware DASK ID.
    #[serde(default)]
    pub hardware_mass_overrides_kg: BTreeMap<String, (f64, InputProvenanceStatus)>,
    /// Optional fallback wood density (kg/m^3) applied only when neither part nor stock mass exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_volume_density_kg_m3: Option<(f64, InputProvenanceStatus)>,
    /// Optional calibrated joint stiffnesses keyed by DASK joint ID.
    #[serde(default)]
    pub joint_stiffness_overrides: BTreeMap<String, DaskJointStiffnessOverride>,
    /// Default rotational stiffness (N*m/rad) used for semi-rigid joints without overrides (flagged Unknown).
    #[serde(default = "default_semi_rigid_rotational_stiffness")]
    pub default_semi_rigid_rotational_stiffness_nm_rad: f64,
    /// Minimum number of modal modes requested.
    #[serde(default = "default_modal_mode_count")]
    pub modal_mode_count: u32,
    /// Modal target cumulative mass participation ratio (`0..=1`).
    #[serde(default = "default_target_mass_ratio")]
    pub target_cumulative_mass_ratio: f64,
    /// Viscous damping ratio used for modal/time-history integration (e.g. `0.02` = 2%).
    #[serde(default = "default_timber_damping_ratio")]
    pub damping_ratio: f64,
    /// Provenance for damping definition (default `Assumed` unless lab-measured).
    #[serde(default = "default_assumed_provenance")]
    pub damping_provenance: InputProvenanceStatus,
    /// Integration time step (s) for Newmark-Beta direct time history analysis.
    #[serde(default = "default_time_step_s")]
    pub integration_time_step_s: f64,
    /// Optional `KYH1` accelerogram record; when `None`, an explicitly `Unknown` reference waveform is emitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kyh1: Option<DaskAccelerogramInput>,
    /// Optional `KYH2` accelerogram record; when `None`, an explicitly `Unknown` reference waveform is emitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kyh2: Option<DaskAccelerogramInput>,
    /// Coordinate tolerance (m) for classifying nodes/lines on the rigid shaking-table base elevation.
    #[serde(default = "default_base_elevation_tol_m")]
    pub base_elevation_tolerance_m: f64,
    /// Optional explicit coplanar opening polygons keyed by DASK opening ID (`4+` boundary node IDs on parent surface).
    #[serde(default)]
    pub coplanar_opening_polygons: BTreeMap<String, Vec<String>>,
    /// Optional explicit analytical coupling mode for physical face-offset `joints` (`3–6 mm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_offset_joint_coupling: Option<DaskFaceOffsetJointCouplingOptions>,
}

fn default_unknown_provenance() -> InputProvenanceStatus {
    InputProvenanceStatus::Unknown
}

fn default_assumed_provenance() -> InputProvenanceStatus {
    InputProvenanceStatus::Assumed
}

fn default_semi_rigid_rotational_stiffness() -> f64 {
    25.0
}

fn default_modal_mode_count() -> u32 {
    12
}

fn default_target_mass_ratio() -> f64 {
    0.90
}

fn default_timber_damping_ratio() -> f64 {
    0.02
}

fn default_time_step_s() -> f64 {
    0.005
}

fn default_base_elevation_tol_m() -> f64 {
    1.0e-5
}

impl Default for DaskExtendedConversionOptions {
    fn default() -> Self {
        Self {
            orthotropic_materials: BTreeMap::new(),
            floor_plate_thickness_m: None,
            floor_plate_thickness_provenance: default_unknown_provenance(),
            part_mass_overrides_kg: BTreeMap::new(),
            hardware_mass_overrides_kg: BTreeMap::new(),
            fallback_volume_density_kg_m3: None,
            joint_stiffness_overrides: BTreeMap::new(),
            default_semi_rigid_rotational_stiffness_nm_rad: default_semi_rigid_rotational_stiffness(
            ),
            modal_mode_count: default_modal_mode_count(),
            target_cumulative_mass_ratio: default_target_mass_ratio(),
            damping_ratio: default_timber_damping_ratio(),
            damping_provenance: default_assumed_provenance(),
            integration_time_step_s: default_time_step_s(),
            kyh1: None,
            kyh2: None,
            base_elevation_tolerance_m: default_base_elevation_tol_m(),
            coplanar_opening_polygons: BTreeMap::new(),
            face_offset_joint_coupling: None,
        }
    }
}

/// Quantitative conservation and entity-mapping summary for M6.7.5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskExtendedMappingSummary {
    pub orthotropic_material_count: usize,
    pub surface_thickness_count: usize,
    pub wall_surface_count: usize,
    pub gusset_surface_count: usize,
    pub floor_surface_count: usize,
    pub surface_opening_count: usize,
    pub architectural_clearance_opening_count: usize,
    pub base_supported_node_count: usize,
    pub line_support_count: usize,
    pub semi_rigid_joint_count: usize,
    pub nodal_mass_count: usize,
    pub total_source_mass_kg: f64,
    pub total_distributed_nodal_mass_kg: f64,
    pub mass_conservation_residual_kg: f64,
    pub load_case_count: usize,
    pub load_combination_count: usize,
    pub modal_setting_count: usize,
    pub accelerogram_count: usize,
    pub time_history_case_count: usize,
    pub critical_unmeasured_property_count: usize,
    #[serde(default)]
    pub generated_station_node_count: usize,
    #[serde(default)]
    pub generated_glue_link_count: usize,
    #[serde(default)]
    pub column_story_continuity_gap_count: usize,
}

/// Complete output of M6.7.5 full DASK-to-`ExtendedStructuralModel` conversion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaskExtendedConversionResult {
    pub completeness: ConversionCompleteness,
    pub intermediate_model: DaskIntermediateModel,
    pub extended_model: ExtendedStructuralModel,
    pub entity_id_map: DaskEntityIdMap,
    pub entity_dispositions: Vec<EntityConversionRecord>,
    pub provenance_records: Vec<PropertyProvenanceRecord>,
    pub unsupported_notices: Vec<UnsupportedEntityNotice>,
    pub diagnostics: Vec<DaskDiagnostic>,
    pub summary: DaskExtendedMappingSummary,
}

/// Parses, validates, and converts a DASK JSON payload directly into [`DaskExtendedConversionResult`].
pub fn parse_and_convert_dask_to_extended_str(
    json: &str,
    options: &DaskExtendedConversionOptions,
) -> Result<DaskExtendedConversionResult, DaskError> {
    let model: DaskModel =
        serde_json::from_str(json).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let schema_version = validate_dask_model(&model)?;
    convert_dask_to_extended_model(&model, schema_version, Some(json.as_bytes()), options)
}

/// Reads (read-only), validates, and converts a DASK JSON file into [`DaskExtendedConversionResult`].
pub fn parse_and_convert_dask_to_extended_file(
    path: &Path,
    options: &DaskExtendedConversionOptions,
) -> Result<DaskExtendedConversionResult, DaskError> {
    let bytes = std::fs::read(path).map_err(|e| DaskError::Io(e.to_string()))?;
    let json = std::str::from_utf8(&bytes).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let model: DaskModel =
        serde_json::from_str(json).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let schema_version = validate_dask_model(&model)?;
    convert_dask_to_extended_model(&model, schema_version, Some(&bytes), options)
}

/// Converts a raw [`DaskModel`] cleanly into [`DaskExtendedConversionResult`].
pub fn convert_dask_to_extended_model(
    model: &DaskModel,
    schema_version: DaskSchemaVersion,
    raw_source_bytes: Option<&[u8]>,
    options: &DaskExtendedConversionOptions,
) -> Result<DaskExtendedConversionResult, DaskError> {
    let base_output = convert_dask_to_cemp(model, schema_version, raw_source_bytes)?;
    convert_dask_intermediate_to_extended(&base_output, options)
}

/// Maps an existing M6.7.1 [`DaskConversionOutput`] into a validated M6.7.5
/// [`DaskExtendedConversionResult`] while preserving reversible DASK identity mapping
/// and honest input provenance.
pub fn convert_dask_intermediate_to_extended(
    base_output: &DaskConversionOutput,
    options: &DaskExtendedConversionOptions,
) -> Result<DaskExtendedConversionResult, DaskError> {
    validate_options(options)?;

    let inter = &base_output.intermediate_model;
    let mut base_model = base_output.partial_structural_model.clone();
    let mut rod_stations = crate::analysis_inputs::rod_stations(inter, &base_output.entity_id_map)?;
    let face_offset_plan = match &options.face_offset_joint_coupling {
        Some(cfg) if cfg.enabled => {
            Some(crate::analysis_inputs::prepare_face_offset_joint_couplings(
                inter,
                &mut base_model,
                &mut rod_stations,
                cfg.max_face_offset_m,
            ))
        }
        _ => None,
    };
    let structural_floors = options.floor_plate_thickness_m.is_some();
    if !structural_floors {
        let retained_nodes: BTreeSet<_> = base_model
            .lines
            .iter()
            .flat_map(|line| line.node_ids.iter().copied())
            .chain(rod_stations.values().flatten().map(|(node, _)| *node))
            .chain(
                inter
                    .wall_panels
                    .iter()
                    .chain(&inter.gusset_panels)
                    .flat_map(|panel| panel.polygon_node_cemp_ids.iter().copied()),
            )
            .chain(
                face_offset_plan
                    .iter()
                    .flat_map(|p| p.panel_polygons.values().flatten().copied()),
            )
            .chain(
                face_offset_plan
                    .iter()
                    .flat_map(|p| p.pending_links.iter().flat_map(|l| [l.node_i, l.node_j])),
            )
            .collect();
        let contour_nodes: BTreeSet<_> = inter
            .floor_plates
            .iter()
            .flat_map(|floor| &floor.polygon_node_ids)
            .filter_map(|node| {
                base_output
                    .entity_id_map
                    .get_cemp_id(DaskEntityKind::Node, node)
            })
            .collect();
        base_model
            .nodes
            .retain(|node| !contour_nodes.contains(&node.id) || retained_nodes.contains(&node.id));
    }

    let mut provenance_records: Vec<PropertyProvenanceRecord> = base_output
        .provenance_records
        .iter()
        .filter(|p| p.property_name != "elastic_modulus_and_constitutive_model")
        .cloned()
        .collect();
    let mut diagnostics = base_output.diagnostics.clone();
    let mut unsupported_notices = Vec::new();
    let mut entity_dispositions = Vec::new();

    // Retain M6.7.1 Complete/Level/Node/Section/Rod/InputRecord dispositions that already point to 1D targets.
    for rec in &base_output.entity_dispositions {
        if matches!(
            rec.entity_kind,
            DaskEntityKind::Level
                | DaskEntityKind::Node
                | DaskEntityKind::Section
                | DaskEntityKind::RodPart
                | DaskEntityKind::Stock
                | DaskEntityKind::InputRecord
                | DaskEntityKind::AnalysisSegment
                | DaskEntityKind::BridgeAssembly
                | DaskEntityKind::DesignRelation
        ) {
            entity_dispositions.push(rec.clone());
        }
    }

    // 1. Collect deterministic ID buckets for all extended entities before assignment.
    let material_names: Vec<String> = base_model
        .materials
        .iter()
        .map(|m| m.name.clone())
        .collect();

    let (thickness_keys, floor_plate_thickness_m, floor_thickness_status, floor_thickness_source) =
        collect_surface_thickness_keys(inter, options)?;

    let mut surface_keys: Vec<String> = Vec::new();
    for p in &inter.wall_panels {
        surface_keys.push(format!("panel:{}", p.dask_id));
    }
    for p in &inter.gusset_panels {
        surface_keys.push(format!("panel:{}", p.dask_id));
    }
    for fp in inter.floor_plates.iter().filter(|fp| {
        if !structural_floors {
            return false;
        }
        match fp.extra_fields.get("thicknessMm") {
            Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|v| v > 0.0),
            _ => true,
        }
    }) {
        surface_keys.push(format!("floor:{}", fp.id));
    }

    let opening_keys: Vec<String> = inter
        .geometry_details
        .as_ref()
        .map(|gd| {
            gd.openings
                .iter()
                .filter(|op| {
                    structural_floors && options.coplanar_opening_polygons.contains_key(&op.dask_id)
                })
                .map(|op| op.dask_id.clone())
                .collect()
        })
        .unwrap_or_default();

    // Base elevation and line support keys
    let min_z_m = base_model
        .nodes
        .iter()
        .map(|n| n.z.value())
        .fold(f64::INFINITY, f64::min);
    let base_node_ids: BTreeSet<u32> = base_model
        .nodes
        .iter()
        .filter(|n| {
            n.z.is_finite() && (n.z.value() - min_z_m).abs() <= options.base_elevation_tolerance_m
        })
        .map(|n| n.id)
        .collect();
    let base_line_ids: Vec<u32> = base_model
        .lines
        .iter()
        .filter(|l| l.node_ids.iter().all(|nid| base_node_ids.contains(nid)))
        .map(|l| l.id)
        .collect();
    let nodal_support_keys = if base_node_ids.is_empty() {
        vec![]
    } else {
        vec!["BASE_SHAKING_TABLE".to_string()]
    };
    let line_support_keys = if base_line_ids.is_empty() {
        vec![]
    } else {
        vec!["BASE_LINE_SUPPORT".to_string()]
    };

    // Precompute semi-rigid joint entries matching existing nodes on rods or surfaces.
    let node_dask_by_cemp: BTreeMap<u32, String> = base_output
        .entity_id_map
        .entries()
        .iter()
        .filter(|e| e.kind == DaskEntityKind::Node)
        .map(|e| (e.cemp_id, e.dask_id.clone()))
        .collect();
    let rod_line_by_dask: BTreeMap<String, (u32, [u32; 2])> = inter
        .rods
        .iter()
        .map(|r| {
            (
                r.dask_id.clone(),
                (r.cemp_member_id, [r.node_a_cemp_id, r.node_b_cemp_id]),
            )
        })
        .collect();
    let panel_poly_by_dask: BTreeMap<String, BTreeSet<u32>> = inter
        .wall_panels
        .iter()
        .chain(inter.gusset_panels.iter())
        .map(|p| {
            (
                p.dask_id.clone(),
                p.polygon_node_cemp_ids.iter().copied().collect(),
            )
        })
        .collect();

    // First build preliminary semi-rigid joint specs keyed by canonical ID string.
    let mut pending_joints = Vec::new();
    for joint in &inter.joints {
        if joint.extra_fields.contains_key("rigidNodePairs")
            || joint.extra_fields.contains_key("rigidOffsetNodePairs")
        {
            if options
                .joint_stiffness_overrides
                .contains_key(&joint.dask_id)
            {
                return Err(DaskError::InvalidValue {
                    entity: "joint",
                    id: joint.dask_id.clone(),
                    field: "rigidNodePairs".into(),
                    reason: "Conflicting rigid contact and calibrated spring assignments".into(),
                });
            }
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Complete,
                reason: "Explicit rigid contact mapped to solver connectivity".into(),
            });
            continue;
        }
        if let Some(link_indices) = face_offset_plan
            .as_ref()
            .and_then(|p| p.coupled_joint_ids.get(&joint.dask_id))
        {
            let j_prov = options
                .joint_stiffness_overrides
                .get(&joint.dask_id)
                .map(|ov| ov.provenance)
                .unwrap_or_else(|| {
                    options
                        .face_offset_joint_coupling
                        .as_ref()
                        .map(|c| c.stiffness_provenance)
                        .unwrap_or(InputProvenanceStatus::Estimated)
                });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: link_indices
                    .iter()
                    .map(|idx| format!("link:{}", idx + 1))
                    .collect(),
                status: if j_prov == InputProvenanceStatus::Measured {
                    EntityDispositionStatus::Complete
                } else {
                    EntityDispositionStatus::Partial
                },
                reason: format!(
                    "Face-offset joint mapped to {} 2-node glue link(s) with {j_prov:?} stiffness provenance",
                    link_indices.len()
                ),
            });
            continue;
        }
        if joint.kind == "other"
            && !options
                .joint_stiffness_overrides
                .contains_key(&joint.dask_id)
        {
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: vec![format!("intermediate.joint:{}", joint.cemp_id)],
                status: if joint.part_dask_ids.len() >= 2 {
                    provenance_records.push(PropertyProvenanceRecord {
                        entity_type: "joint".into(),
                        entity_id: Some(joint.cemp_id),
                        property_name: "contact_connection".into(),
                        status: InputProvenanceStatus::Unknown,
                        critical: true,
                        source_reference: Some(format!("dask:joint:{}", joint.dask_id)),
                        note: Some(
                            "Multiple parts listed without an explicit rigid contact mapping"
                                .into(),
                        ),
                    });
                    EntityDispositionStatus::Partial
                } else {
                    EntityDispositionStatus::Complete
                },
                reason: "Joint retained without an explicit analysis connection".into(),
            });
            continue;
        }
        if !options
            .joint_stiffness_overrides
            .contains_key(&joint.dask_id)
        {
            provenance_records.push(PropertyProvenanceRecord {
                entity_type: "joint".into(),
                entity_id: Some(joint.cemp_id),
                property_name: "contact_connection".into(),
                status: InputProvenanceStatus::Unknown,
                critical: true,
                source_reference: Some(format!("dask:joint:{}", joint.dask_id)),
                note: Some("Explicit rigid contact or measured stiffness required".into()),
            });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Partial,
                reason: "Unresolved contact retained without an assumed spring".into(),
            });
            continue;
        }
        if joint.node_dask_ids.is_empty() {
            diagnostics.push(DaskDiagnostic {
                code: "JOINT_NO_EXPLICIT_NODE_IDS".into(),
                severity: "warning".into(),
                entity_kind: Some(DaskEntityKind::Joint),
                dask_id: Some(joint.dask_id.clone()),
                message: format!(
                    "Joint '{}' ({}) has empty nodeIds; retained as Partial metadata without fabricating phantom node attachment",
                    joint.dask_id, joint.kind
                ),
            });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Partial,
                reason: "Joint lacks explicit nodeIds in DASK source; no phantom spring created"
                    .into(),
            });
            continue;
        }

        let mut matched_at_least_one = false;
        let mut seen_cemp_nodes = BTreeSet::new();
        for node_dask in &joint.node_dask_ids {
            let Some(node_cemp) = base_output
                .entity_id_map
                .get_cemp_id(DaskEntityKind::Node, node_dask)
            else {
                continue;
            };
            if !seen_cemp_nodes.insert(node_cemp) {
                continue;
            }
            let mut connected_members = BTreeSet::new();
            let mut connected_surface_keys = BTreeSet::new();
            for pid in &joint.part_dask_ids {
                if let Some((mid, [na, nb])) = rod_line_by_dask.get(pid) {
                    if *na == node_cemp || *nb == node_cemp {
                        connected_members.insert(*mid);
                    }
                }
                if let Some(poly) = panel_poly_by_dask.get(pid) {
                    if poly.contains(&node_cemp) {
                        connected_surface_keys.insert(format!("panel:{pid}"));
                    }
                }
            }
            if !connected_members.is_empty() || !connected_surface_keys.is_empty() {
                matched_at_least_one = true;
                let key = if seen_cemp_nodes.len() == 1 && joint.node_dask_ids.len() == 1 {
                    joint.dask_id.clone()
                } else {
                    format!("{}@{}", joint.dask_id, node_dask)
                };
                pending_joints.push((
                    key,
                    joint.clone(),
                    node_cemp,
                    connected_members.into_iter().collect::<Vec<_>>(),
                    connected_surface_keys.into_iter().collect::<Vec<_>>(),
                ));
            }
        }
        if !matched_at_least_one {
            diagnostics.push(DaskDiagnostic {
                code: "JOINT_NO_INCIDENT_PART_NODES".into(),
                severity: "warning".into(),
                entity_kind: Some(DaskEntityKind::Joint),
                dask_id: Some(joint.dask_id.clone()),
                message: format!(
                    "Joint '{}' ({}) nodes did not coincide with any listed partId boundary",
                    joint.dask_id, joint.kind
                ),
            });
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::Joint,
                dask_id: joint.dask_id.clone(),
                cemp_id: Some(joint.cemp_id),
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Partial,
                reason: "Joint nodeIds did not intersect listed partIds; retained safely in intermediate model".into(),
            });
        }
    }

    let joint_keys: Vec<String> = pending_joints.iter().map(|p| p.0.clone()).collect();

    // Load cases, combinations, load-to-mass, damping, modal, accelerograms, time-history settings & cases.
    let load_case_keys = vec!["LC-G-SELF".to_string()];
    let load_combo_keys = vec!["COMB-ULS-G".to_string(), "COMB-DYNAMIC-SEISMIC".to_string()];
    let load_to_mass_keys = vec!["LTM-G-SELF".to_string()];
    let damping_keys = vec!["DAMP-TIMBER-2PCT".to_string()];
    let modal_keys = vec!["MODAL-DASK".to_string()];
    let accelerogram_keys = vec!["KYH1".to_string(), "KYH2".to_string()];
    let th_setting_keys = vec!["TH-SET-KYH1".to_string(), "TH-SET-KYH2".to_string()];
    let th_case_keys = vec!["TH-KYH1".to_string(), "TH-KYH2".to_string()];

    // Collect nodal masses BEFORE finalizing ID buckets so every active mass node gets a deterministic ID.
    let mass_report = accumulate_nodal_masses(
        inter,
        &base_model,
        &base_output.entity_id_map,
        options,
        &rod_stations,
        &mut provenance_records,
        &mut diagnostics,
    )?;
    let nodal_mass_keys: Vec<String> = mass_report
        .by_node
        .keys()
        .map(|nid| {
            let dask_nid = node_dask_by_cemp
                .get(nid)
                .map(String::as_str)
                .unwrap_or("unknown");
            format!("NM:{nid}:{dask_nid}")
        })
        .collect();

    // 2. Build extended deterministic reversible DaskEntityIdMap.
    let id_map = base_output.entity_id_map.with_additional_buckets(vec![
        (DaskEntityKind::OrthotropicMaterial, material_names.clone()),
        (DaskEntityKind::SurfaceThickness, thickness_keys.clone()),
        (DaskEntityKind::StructuralSurface, surface_keys.clone()),
        (DaskEntityKind::SurfaceOpening, opening_keys),
        (DaskEntityKind::NodalSupport, nodal_support_keys),
        (DaskEntityKind::LineSupport, line_support_keys),
        (DaskEntityKind::SemiRigidJoint, joint_keys),
        (DaskEntityKind::NodalMass, nodal_mass_keys.clone()),
        (DaskEntityKind::LoadCase, load_case_keys),
        (DaskEntityKind::LoadCombination, load_combo_keys),
        (DaskEntityKind::LoadToMassConversion, load_to_mass_keys),
        (DaskEntityKind::DampingDefinition, damping_keys),
        (DaskEntityKind::ModalAnalysisSetting, modal_keys),
        (DaskEntityKind::Accelerogram, accelerogram_keys),
        (DaskEntityKind::TimeHistoryAnalysisSetting, th_setting_keys),
        (DaskEntityKind::TimeHistoryCase, th_case_keys),
    ])?;

    // 3. Map Orthotropic Materials and update base isotropic placeholders consistently.
    let mut orthotropic_materials = Vec::with_capacity(material_names.len());
    for mat_name in &material_names {
        let ortho_id = lookup_ext(&id_map, DaskEntityKind::OrthotropicMaterial, mat_name)?;
        let (ortho_mat, mat_prov, rho_used, e_iso_pa) =
            build_orthotropic_material(ortho_id, mat_name, options);

        // Align base isotropic entry with resolved E1, G12, strength, and density without fabricating 16 MPa when unmeasured.
        if let Some(iso) = base_model
            .materials
            .iter_mut()
            .find(|m| &m.name == mat_name)
        {
            iso.elastic_modulus = StressPa::new(e_iso_pa);
            iso.shear_modulus = Some(ortho_mat.g12);
            iso.yield_strength = ortho_mat.parallel_strength;
            iso.density = Some(DensityKgM3::new(rho_used));
            iso.unit_weight = SpecificWeightNM3::new(rho_used * STANDARD_GRAVITY_M_S2);
            iso.comment = Some(format!(
                "dask_material={mat_name}; orthotropic_id={ortho_id}; provenance={mat_prov:?}"
            ));
        }

        // Populate rectangular Timoshenko effective shear areas (5/6 * A) for base 1D sections when unset.
        for sec in &mut base_model.cross_sections {
            let av = AreaM2::new(sec.area.value() * (5.0 / 6.0));
            if sec.shear_area_y.is_none() {
                sec.shear_area_y = Some(av);
            }
            if sec.shear_area_z.is_none() {
                sec.shear_area_z = Some(av);
            }
        }

        let mat_src_ref = options
            .orthotropic_materials
            .get(mat_name)
            .and_then(|o| o.source_reference.clone())
            .unwrap_or_else(|| format!("dask:material:{mat_name}"));
        let prop_prov = ortho_mat
            .property_provenance
            .clone()
            .unwrap_or_else(|| OrthotropicPropertyProvenance::uniform(mat_prov));
        for (prop_name, prop_status) in prop_prov.entries() {
            provenance_records.push(PropertyProvenanceRecord {
                entity_type: "orthotropic_material".into(),
                entity_id: Some(ortho_id),
                property_name: prop_name.into(),
                status: prop_status,
                critical: true,
                source_reference: Some(mat_src_ref.clone()),
                note: Some(match prop_status {
                    InputProvenanceStatus::Measured => {
                        format!("Laboratory-measured orthotropic property '{prop_name}'")
                    }
                    _ => {
                        format!("Orthotropic property '{prop_name}' is {prop_status:?} (not lab-measured); blocks EngineeringChecked without verified measurement")
                    }
                }),
            });
        }
        if mat_prov != InputProvenanceStatus::Measured {
            diagnostics.push(DaskDiagnostic {
                code: "UNMEASURED_ORTHOTROPIC_CONSTITUTIVE".into(),
                severity: "warning".into(),
                entity_kind: Some(DaskEntityKind::OrthotropicMaterial),
                dask_id: Some(mat_name.clone()),
                message: format!(
                    "Orthotropic material '{mat_name}' constitutive constants are {mat_prov:?} (not lab-measured)"
                ),
            });
        }
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::OrthotropicMaterial,
            dask_id: mat_name.clone(),
            cemp_id: Some(ortho_id),
            target_cemp_refs: vec![format!("orthotropic_material:{ortho_id}")],
            status: if mat_prov == InputProvenanceStatus::Measured {
                EntityDispositionStatus::Complete
            } else {
                EntityDispositionStatus::Partial
            },
            reason: format!(
                "Mapped to StructuralOrthotropicMaterial with {mat_prov:?} constitutive provenance"
            ),
        });
        orthotropic_materials.push(ortho_mat);
    }

    // 4. Map Surface Thicknesses.
    let primary_ortho_id = orthotropic_materials.first().map(|m| m.id).unwrap_or(1);
    let mut surface_thicknesses = Vec::with_capacity(thickness_keys.len());
    for key in &thickness_keys {
        let tid = lookup_ext(&id_map, DaskEntityKind::SurfaceThickness, key)?;
        if let Some(mm_key) = key.strip_prefix("panel_mm:") {
            let t_mm: f64 = mm_key.parse().map_err(|_| DaskError::InvalidValue {
                entity: "surface_thickness",
                id: key.clone(),
                field: "thickness".into(),
                reason: "invalid thickness key".into(),
            })?;
            surface_thicknesses.push(StructuralSurfaceThickness {
                id: tid,
                name: format!("DASK Panel {t_mm:.3} mm Orthotropic"),
                thickness: LengthMeter::new(t_mm / 1000.0),
                material: MaterialReference::Orthotropic(primary_ortho_id),
                orthotropic_rotation_rad: AngleRad::new(0.0),
                provenance: Some(InputProvenanceStatus::Measured),
                comment: Some(format!("dask_thickness_key={key}")),
            });
        } else {
            surface_thicknesses.push(StructuralSurfaceThickness {
                id: tid,
                name: format!(
                    "DASK Floor Diaphragm {:.3} mm Orthotropic",
                    floor_plate_thickness_m * 1000.0
                ),
                thickness: LengthMeter::new(floor_plate_thickness_m),
                material: MaterialReference::Orthotropic(primary_ortho_id),
                orthotropic_rotation_rad: AngleRad::new(0.0),
                provenance: Some(floor_thickness_status),
                comment: Some(format!(
                    "dask_thickness_key={key}; source={floor_thickness_source}; provenance={floor_thickness_status:?}"
                )),
            });
            provenance_records.push(PropertyProvenanceRecord {
                entity_type: "surface_thickness".into(),
                entity_id: Some(tid),
                property_name: "floor_plate_thickness".into(),
                status: floor_thickness_status,
                critical: true,
                source_reference: Some(floor_thickness_source.clone()),
                note: Some(
                    "DASK floorPlates JSON omits explicit thicknessMm; provenance explicitly tracks source basis"
                        .into(),
                ),
            });
        }
    }

    // 5. Map 2D Surfaces: Wall Panels, Gussets, Floor Plates, and Coplanar Openings.
    let mut surfaces = Vec::new();
    let mut wall_surface_count = 0usize;
    let mut gusset_surface_count = 0usize;
    let mut floor_surface_count = 0usize;
    let mut surface_opening_count = 0usize;

    for panel in &inter.wall_panels {
        let poly_override = face_offset_plan
            .as_ref()
            .and_then(|p| p.panel_polygons.get(&panel.dask_id).map(Vec::as_slice));
        let surf = build_panel_surface(
            panel,
            StructuralSurfaceClassification::WallPanel,
            SurfaceStiffnessType::Standard,
            false,
            &id_map,
            poly_override,
        )?;
        wall_surface_count += 1;
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::PanelWallPart,
            dask_id: panel.dask_id.clone(),
            cemp_id: Some(surf.id),
            target_cemp_refs: vec![format!("surface:{}", surf.id)],
            status: EntityDispositionStatus::Complete,
            reason: "2D wall panel mapped to StructuralSurface with grain-direction local axes"
                .into(),
        });
        surfaces.push(surf);
    }

    for gusset in &inter.gusset_panels {
        let poly_override = face_offset_plan
            .as_ref()
            .and_then(|p| p.panel_polygons.get(&gusset.dask_id).map(Vec::as_slice));
        let surf = build_panel_surface(
            gusset,
            StructuralSurfaceClassification::GussetPlate,
            SurfaceStiffnessType::Standard,
            false,
            &id_map,
            poly_override,
        )?;
        gusset_surface_count += 1;
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::PanelGussetPart,
            dask_id: gusset.dask_id.clone(),
            cemp_id: Some(surf.id),
            target_cemp_refs: vec![format!("surface:{}", surf.id)],
            status: EntityDispositionStatus::Complete,
            reason: "2D gusset plate mapped to StructuralSurface with orthotropic thickness".into(),
        });
        surfaces.push(surf);
    }

    let floor_tid = if structural_floors && !inter.floor_plates.is_empty() {
        Some(lookup_ext(
            &id_map,
            DaskEntityKind::SurfaceThickness,
            "floor_default",
        )?)
    } else {
        None
    };

    let openings_by_floor = index_openings_by_floor(inter);
    let mut architectural_clearance_opening_count = 0usize;

    for fp in &inter.floor_plates {
        let explicit_null_or_zero_thickness = match fp.extra_fields.get("thicknessMm") {
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::Number(n)) => !n.as_f64().is_some_and(|v| v > 0.0),
            _ => false,
        };
        if !structural_floors || explicit_null_or_zero_thickness {
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::FloorPlate,
                dask_id: fp.id.clone(),
                cemp_id: None,
                target_cemp_refs: vec![],
                status: EntityDispositionStatus::Complete,
                reason: if explicit_null_or_zero_thickness {
                    "Architectural floor contour with thickness=null/0 retained in intermediate model (excluded from structural AreaObj)"
                        .into()
                } else {
                    "Architectural floor contour retained in the intermediate model".into()
                },
            });
            if let Some(openings) = openings_by_floor.get(&fp.id) {
                for opening in openings {
                    architectural_clearance_opening_count += 1;
                    entity_dispositions.push(EntityConversionRecord {
                        entity_kind: DaskEntityKind::AccessOpening,
                        dask_id: opening.dask_id.clone(),
                        cemp_id: Some(opening.cemp_id),
                        target_cemp_refs: vec![],
                        status: EntityDispositionStatus::Complete,
                        reason: "Architectural clearance retained in the intermediate model".into(),
                    });
                }
            }
            continue;
        }
        let surf_key = format!("floor:{}", fp.id);
        let surf_id = lookup_ext(&id_map, DaskEntityKind::StructuralSurface, &surf_key)?;
        let mut poly_cemp = Vec::with_capacity(fp.polygon_node_ids.len());
        for nid in &fp.polygon_node_ids {
            let cid = base_output
                .entity_id_map
                .get_cemp_id(DaskEntityKind::Node, nid)
                .ok_or_else(|| DaskError::MissingReference {
                    entity: "floorPlate",
                    id: fp.id.clone(),
                    target: "node",
                    target_id: nid.clone(),
                })?;
            poly_cemp.push(cid);
        }

        let mut coplanar_openings = Vec::new();
        if let Some(fp_openings) = openings_by_floor.get(&fp.id) {
            for op in fp_openings {
                if let Some(poly_dask) = options.coplanar_opening_polygons.get(&op.dask_id) {
                    let op_id = lookup_ext(&id_map, DaskEntityKind::SurfaceOpening, &op.dask_id)?;
                    let mut op_nodes = Vec::with_capacity(poly_dask.len());
                    for nid in poly_dask {
                        let cid = base_output
                            .entity_id_map
                            .get_cemp_id(DaskEntityKind::Node, nid)
                            .ok_or_else(|| DaskError::MissingReference {
                                entity: "opening",
                                id: op.dask_id.clone(),
                                target: "node",
                                target_id: nid.clone(),
                            })?;
                        op_nodes.push(cid);
                    }
                    coplanar_openings.push(StructuralSurfaceOpening {
                        id: op_id,
                        name: Some(op.dask_id.clone()),
                        boundary_node_ids: op_nodes,
                        comment: Some(format!("floor_plate={}", fp.id)),
                    });
                    surface_opening_count += 1;
                    entity_dispositions.push(EntityConversionRecord {
                        entity_kind: DaskEntityKind::AccessOpening,
                        dask_id: op.dask_id.clone(),
                        cemp_id: Some(op_id),
                        target_cemp_refs: vec![format!("surface:{surf_id}.opening:{op_id}")],
                        status: EntityDispositionStatus::Complete,
                        reason: "Coplanar polygonal opening attached to StructuralSurface".into(),
                    });
                } else {
                    architectural_clearance_opening_count += 1;
                    entity_dispositions.push(EntityConversionRecord {
                        entity_kind: DaskEntityKind::AccessOpening,
                        dask_id: op.dask_id.clone(),
                        cemp_id: Some(op.cemp_id),
                        target_cemp_refs: vec![format!("surface:{surf_id}.clearance")],
                        status: EntityDispositionStatus::Partial,
                        reason: "2-point vertical wall door/clearance check above floor plate; retained as architectural clearance envelope (not a 2D horizontal slab hole)".into(),
                    });
                }
            }
        }

        let tid = floor_tid.ok_or_else(|| DaskError::InvalidValue {
            entity: "floorPlate",
            id: fp.id.clone(),
            field: "thickness".into(),
            reason: "missing floor thickness".into(),
        })?;
        surfaces.push(StructuralSurface {
            id: surf_id,
            name: format!("{} ({})", fp.id, fp.role),
            surface_type: SurfaceStiffnessType::Standard,
            classification: if fp.role == "roof" {
                StructuralSurfaceClassification::RoofSlab
            } else {
                StructuralSurfaceClassification::FloorPlate
            },
            thickness_id: tid,
            boundary_node_ids: poly_cemp,
            boundary_line_ids: vec![],
            openings: coplanar_openings,
            local_axes: StructuralSurfaceLocalAxes {
                explicit_x_axis: Some([1.0, 0.0, 0.0]),
                local_rotation_rad: AngleRad::new(0.0),
                normal_sense: SurfaceNormalSense::PositiveZ,
            },
            diaphragm_rigid_in_plane: false,
            planarity_tolerance_m: LengthMeter::new(1.0e-3),
            comment: Some(format!(
                "dask_floor_plate={}; level={}; boundaryBasis={}",
                fp.id, fp.level_id, fp.boundary_basis
            )),
        });
        floor_surface_count += 1;
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::FloorPlate,
            dask_id: fp.id.clone(),
            cemp_id: Some(surf_id),
            target_cemp_refs: vec![format!("surface:{surf_id}")],
            status: if floor_thickness_status == InputProvenanceStatus::Measured {
                EntityDispositionStatus::Complete
            } else {
                EntityDispositionStatus::Partial
            },
            reason: format!(
                "Floor plate mapped to 2D StructuralSurface (thickness={:.3} mm, provenance={floor_thickness_status:?})",
                floor_plate_thickness_m * 1000.0
            ),
        });
    }

    // Preserve hardware & wall assembly records in provenance / disposition transparently.
    if let Some(gd) = &inter.geometry_details {
        for hw in &gd.hardware {
            entity_dispositions.push(EntityConversionRecord {
                entity_kind: DaskEntityKind::HardwareBox,
                dask_id: hw.dask_id.clone(),
                cemp_id: hw.cemp_id,
                target_cemp_refs: vec!["nodal_mass".into()],
                status: EntityDispositionStatus::Partial,
                reason: format!(
                    "Hardware box '{}' ({}) volume/mass tracked in dynamic mass allocation",
                    hw.dask_id, hw.role
                ),
            });
        }
    }

    // 6. Map Nodal & Line Base Supports.
    let mut line_supports = Vec::new();
    if !base_node_ids.is_empty() {
        let sup_id = lookup_ext(&id_map, DaskEntityKind::NodalSupport, "BASE_SHAKING_TABLE")?;
        base_model.nodal_supports.push(StructuralNodalSupport {
            id: sup_id,
            node_ids: base_node_ids.iter().copied().collect(),
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            comment: Some(format!(
                "Shaking-table fixed base nodes at z={min_z_m:.4} m +/- {:.1e} m",
                options.base_elevation_tolerance_m
            )),
        });
    }
    if !base_line_ids.is_empty() {
        let ls_id = lookup_ext(&id_map, DaskEntityKind::LineSupport, "BASE_LINE_SUPPORT")?;
        line_supports.push(StructuralLineSupport {
            id: ls_id,
            name: "Base Shaking-Table Boundary Line Support".into(),
            line_ids: base_line_ids,
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            coordinate_system: LineSupportCoordinateSystem::Global,
            comment: Some("Derived from lines wholly at base elevation".into()),
        });
    }

    // 7. Map Semi-Rigid Joints & Wall Assembly Splices.
    let mut semi_rigid_joints = Vec::with_capacity(pending_joints.len());
    for (joint_key, dask_joint, node_cemp, connected_members, connected_surface_keys) in
        pending_joints
    {
        let srj_id = lookup_ext(&id_map, DaskEntityKind::SemiRigidJoint, &joint_key)?;
        let mut connected_surface_ids = Vec::with_capacity(connected_surface_keys.len());
        for skey in connected_surface_keys {
            connected_surface_ids.push(lookup_ext(
                &id_map,
                DaskEntityKind::StructuralSurface,
                &skey,
            )?);
        }

        let override_data = &options.joint_stiffness_overrides[&dask_joint.dask_id];
        let rot_k = override_data.rotational_stiffness_nm_rad;
        let axial_k = override_data.axial_translational_stiffness_n_m;
        let j_prov = override_data.provenance;
        let src_ref = override_data
            .source_reference
            .clone()
            .unwrap_or_else(|| format!("dask:joint:{}", dask_joint.dask_id));

        let trans_behavior = match axial_k {
            Some(k) => TranslationalDofBehavior::Spring(TranslationalStiffnessNM::new(k)),
            None => TranslationalDofBehavior::Fixed,
        };
        semi_rigid_joints.push(StructuralSemiRigidJoint {
            id: srj_id,
            name: format!("{} ({})", joint_key, dask_joint.kind),
            node_id: node_cemp,
            connected_member_ids: connected_members,
            connected_surface_ids,
            connection_kind: ConnectionModelKind::SemiRigid,
            translation_x: trans_behavior,
            translation_y: trans_behavior,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(rot_k)),
            rotation_y: RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(rot_k)),
            rotation_z: RotationalDofBehavior::Fixed,
            provenance: j_prov,
            comment: dask_joint.detail.clone(),
        });

        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "semi_rigid_joint".into(),
            entity_id: Some(srj_id),
            property_name: "rotational_stiffness_and_continuity".into(),
            status: j_prov,
            critical: true,
            source_reference: Some(src_ref),
            note: Some(format!(
                "Joint kind '{}'; k_rot={rot_k:.3} N*m/rad",
                dask_joint.kind
            )),
        });

        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::SemiRigidJoint,
            dask_id: joint_key,
            cemp_id: Some(srj_id),
            target_cemp_refs: vec![format!("semi_rigid_joint:{srj_id}")],
            status: if j_prov == InputProvenanceStatus::Measured {
                EntityDispositionStatus::Complete
            } else {
                EntityDispositionStatus::Partial
            },
            reason: format!(
                "Mapped to StructuralSemiRigidJoint with {j_prov:?} stiffness provenance"
            ),
        });
    }

    for wa in &inter.wall_assemblies {
        let has_approval = wa.joint_approval.is_some();
        let status = if has_approval && wa.continuity_basis != "geometric-only" {
            InputProvenanceStatus::Measured
        } else {
            InputProvenanceStatus::Unknown
        };
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "wall_assembly".into(),
            entity_id: None,
            property_name: format!("wall_splice_continuity:{}", wa.id),
            status,
            critical: true,
            source_reference: Some(format!("dask:wallAssembly:{}", wa.id)),
            note: Some(format!(
                "continuityBasis={}, spliceJointCount={}, jointApprovalPresent={has_approval}",
                wa.continuity_basis,
                wa.splice_joint_ids.len()
            )),
        });
        if status != InputProvenanceStatus::Measured {
            unsupported_notices.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::WallAssembly,
                entity_id: Some(wa.id.clone()),
                name: Some(format!("WallAssembly {}", wa.id)),
                reason: format!(
                    "Multi-panel splice continuity uses '{}' with jointApproval={:?}; panels are mapped as 2D surfaces with semi-rigid splice joints, but engineering sign-off/testing of splice continuity remains open",
                    wa.continuity_basis, wa.joint_approval
                ),
                blocking_for_level7: true,
            });
        }
        entity_dispositions.push(EntityConversionRecord {
            entity_kind: DaskEntityKind::WallAssembly,
            dask_id: wa.id.clone(),
            cemp_id: base_output
                .entity_id_map
                .get_cemp_id(DaskEntityKind::WallAssembly, &wa.id),
            target_cemp_refs: wa
                .splice_joint_ids
                .iter()
                .map(|jid| format!("joint:{jid}"))
                .collect(),
            status: if status == InputProvenanceStatus::Measured {
                EntityDispositionStatus::Complete
            } else {
                EntityDispositionStatus::Partial
            },
            reason: format!(
                "WallAssembly panels mapped to surfaces & splice joints (continuityBasis={})",
                wa.continuity_basis
            ),
        });
    }

    // 8. Static Analysis Settings, Load Case & Load Combination Seed (used for G + Earthquake verification).
    base_model
        .static_analysis_settings
        .push(StructuralStaticAnalysisSettings {
            id: 1,
            name: "SA1_GEOMETRICALLY_LINEAR".into(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: Some("Static 1st-order geometrically linear reference setting".into()),
        });
    let lc_self_id = lookup_ext(&id_map, DaskEntityKind::LoadCase, "LC-G-SELF")?;
    base_model.load_cases.push(StructuralLoadCase {
        id: lc_self_id,
        name: "G_SELF_WEIGHT".into(),
        action_category: LoadActionCategory::Permanent,
        self_weight_active: true,
        self_weight_factor: [
            FiniteFactor::from_finite_unchecked(0.0),
            FiniteFactor::from_finite_unchecked(0.0),
            FiniteFactor::from_finite_unchecked(-1.0),
        ],
        static_analysis_setting_id: Some(1),
        comment: Some(
            "Self-weight + permanent gravity case for modal/seismic initialization".into(),
        ),
    });

    let comb_uls_id = lookup_ext(&id_map, DaskEntityKind::LoadCombination, "COMB-ULS-G")?;
    let comb_seis_id = lookup_ext(
        &id_map,
        DaskEntityKind::LoadCombination,
        "COMB-DYNAMIC-SEISMIC",
    )?;
    base_model
        .load_combinations
        .push(StructuralLoadCombination {
            id: comb_uls_id,
            name: "CO1_GRAVITY_SLS".into(),
            combination_type: CombinationType::Sls,
            items: vec![LoadCombinationItem {
                load_case_id: lc_self_id,
                factor: FiniteFactor::from_finite_unchecked(1.0),
            }],
            comment: Some("Nominal gravity check combination".into()),
        });
    base_model
        .load_combinations
        .push(StructuralLoadCombination {
            id: comb_seis_id,
            name: "CO2_SEISMIC_GRAVITY".into(),
            combination_type: CombinationType::Seismic,
            items: vec![LoadCombinationItem {
                load_case_id: lc_self_id,
                factor: FiniteFactor::from_finite_unchecked(1.0),
            }],
            comment: Some("Base gravity state paired with KYH1/KYH2 dynamic excitations".into()),
        });

    // 9. Nodal Masses (g -> kg) & Load-to-Mass Conversion.
    let mut nodal_masses = Vec::with_capacity(mass_report.by_node.len());
    let mut total_distributed_nodal_mass_kg = 0.0_f64;
    let mut worst_mass_prov = InputProvenanceStatus::Measured;
    for (node_cemp, acc) in &mass_report.by_node {
        let dask_nid = node_dask_by_cemp
            .get(node_cemp)
            .map(String::as_str)
            .unwrap_or("unknown");
        let nm_key = format!("NM:{node_cemp}:{dask_nid}");
        let nm_id = lookup_ext(&id_map, DaskEntityKind::NodalMass, &nm_key)?;
        total_distributed_nodal_mass_kg += acc.mass_kg;
        worst_mass_prov = combine_provenance(worst_mass_prov, acc.provenance);
        nodal_masses.push(StructuralNodalMass {
            id: nm_id,
            name: format!("Mass@{dask_nid}"),
            node_id: *node_cemp,
            mass_x: MassKg::new(acc.mass_kg),
            mass_y: MassKg::new(acc.mass_kg),
            mass_z: MassKg::new(acc.mass_kg),
            inertia_xx_kg_m2: None,
            inertia_yy_kg_m2: None,
            inertia_zz_kg_m2: None,
            provenance: acc.provenance,
            comment: Some(acc.sources.join("; ")),
        });
    }
    if !nodal_masses.is_empty() {
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "nodal_mass".into(),
            entity_id: None,
            property_name: "nodal_mass_properties".into(),
            status: worst_mass_prov,
            critical: true,
            source_reference: Some("dask:mass_allocation".into()),
            note: Some(format!(
                "nodal_mass_count={}, total_distributed_kg={total_distributed_nodal_mass_kg:.6}, worst_provenance={worst_mass_prov:?}",
                nodal_masses.len()
            )),
        });
    }

    let ltm_id = lookup_ext(&id_map, DaskEntityKind::LoadToMassConversion, "LTM-G-SELF")?;
    let load_to_mass_conversions = vec![LoadToMassConversion {
        id: ltm_id,
        name: "1.0 * G_SELF -> Mass XYZ".into(),
        load_case_id: lc_self_id,
        factor: NonNegativeFactor::try_new(1.0).map_err(|e| DaskError::InvalidValue {
            entity: "load_to_mass_conversion",
            id: "LTM-G-SELF".into(),
            field: "factor".into(),
            reason: e.to_string(),
        })?,
        mass_directions: [true, true, true],
        comment: Some("Consistent mass direction mapping".into()),
    }];

    // 10. Damping, Modal Settings, KYH1/KYH2 Accelerograms & Time-History Cases.
    let damp_id = lookup_ext(
        &id_map,
        DaskEntityKind::DampingDefinition,
        "DAMP-TIMBER-2PCT",
    )?;
    let validated_damping =
        DampingRatio::try_new(options.damping_ratio).map_err(|e| DaskError::InvalidValue {
            entity: "damping_definition",
            id: "DAMP-TIMBER-2PCT".into(),
            field: "damping_ratio".into(),
            reason: e.to_string(),
        })?;
    let damping_definitions = vec![StructuralDampingDefinition {
        id: damp_id,
        name: format!(
            "Timber/Balsa Damping (zeta={:.2}%)",
            options.damping_ratio * 100.0
        ),
        model: DampingModel::ConstantModalDamping {
            damping_ratio: validated_damping,
        },
        provenance: options.damping_provenance,
        comment: Some("Constant modal damping ratio for time-history/modal representation".into()),
    }];
    provenance_records.push(PropertyProvenanceRecord {
        entity_type: "damping_definition".into(),
        entity_id: Some(damp_id),
        property_name: "viscous_damping_ratio".into(),
        status: options.damping_provenance,
        critical: true,
        source_reference: Some("dask:dynamic:damping".into()),
        note: Some(format!("zeta = {:.4}", options.damping_ratio)),
    });

    let modal_id = lookup_ext(&id_map, DaskEntityKind::ModalAnalysisSetting, "MODAL-DASK")?;
    let validated_target_mass = NonNegativeFactor::try_new(options.target_cumulative_mass_ratio)
        .map_err(|e| DaskError::InvalidValue {
            entity: "modal_analysis_settings",
            id: "MODAL-DASK".into(),
            field: "target_cumulative_mass_ratio".into(),
            reason: e.to_string(),
        })?;
    let modal_analysis_settings = vec![StructuralModalAnalysisSettings {
        id: modal_id,
        name: "MODAL-DASK-EIGEN".into(),
        mode_count: options.modal_mode_count,
        mass_matrix_type: MassMatrixType::DiagonalLumped,
        eigen_solver: ModalEigenSolverMethod::Lanczos,
        neglect_masses_in_z: false,
        target_cumulative_mass_ratio: Some(validated_target_mass),
        comment: Some(
            "Lanczos modal eigensolver >= 90% cumulative mass participation target".into(),
        ),
    }];

    let expected_axis = crate::analysis_inputs::bridge_excitation_axis(inter)?;
    for (case, input) in [
        ("KYH1", options.kyh1.as_ref()),
        ("KYH2", options.kyh2.as_ref()),
    ] {
        if let (Some(expected), Some(input)) = (expected_axis, input) {
            if input.direction != expected {
                return Err(DaskError::InvalidValue {
                    entity: "accelerogram",
                    id: case.into(),
                    field: "direction".into(),
                    reason: format!("Bridge-parallel excitation requires {expected:?}"),
                });
            }
        }
    }
    let placeholder_axis = expected_axis.unwrap_or(ExcitationAxis::GlobalX);
    let kyh1_id = lookup_ext(&id_map, DaskEntityKind::Accelerogram, "KYH1")?;
    let kyh2_id = lookup_ext(&id_map, DaskEntityKind::Accelerogram, "KYH2")?;

    let (kyh1_th, kyh1_dir, kyh1_scale) = build_accelerogram(
        kyh1_id,
        "KYH1",
        placeholder_axis,
        options.kyh1.as_ref(),
        &mut provenance_records,
        &mut diagnostics,
    )?;
    let (kyh2_th, kyh2_dir, kyh2_scale) = build_accelerogram(
        kyh2_id,
        "KYH2",
        placeholder_axis,
        options.kyh2.as_ref(),
        &mut provenance_records,
        &mut diagnostics,
    )?;

    let th_set_1_id = lookup_ext(
        &id_map,
        DaskEntityKind::TimeHistoryAnalysisSetting,
        "TH-SET-KYH1",
    )?;
    let th_set_2_id = lookup_ext(
        &id_map,
        DaskEntityKind::TimeHistoryAnalysisSetting,
        "TH-SET-KYH2",
    )?;
    let th_case_1_id = lookup_ext(&id_map, DaskEntityKind::TimeHistoryCase, "TH-KYH1")?;
    let th_case_2_id = lookup_ext(&id_map, DaskEntityKind::TimeHistoryCase, "TH-KYH2")?;

    let kyh1_duration = TimeS::new(
        kyh1_th
            .duration()
            .value()
            .max(options.integration_time_step_s),
    );
    let kyh2_duration = TimeS::new(
        kyh2_th
            .duration()
            .value()
            .max(options.integration_time_step_s),
    );
    let dt = TimeS::new(options.integration_time_step_s);

    let time_history_analysis_settings = vec![
        StructuralTimeHistoryAnalysisSettings {
            id: th_set_1_id,
            name: "Newmark-Beta Direct Integration (KYH1)".into(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: dt,
            duration: kyh1_duration,
            output_interval_steps: 1,
            damping_id: damp_id,
            modal_analysis_setting_id: Some(modal_id),
            comment: Some(
                "Unconditionally stable constant-average-acceleration Newmark-Beta".into(),
            ),
        },
        StructuralTimeHistoryAnalysisSettings {
            id: th_set_2_id,
            name: "Newmark-Beta Direct Integration (KYH2)".into(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: dt,
            duration: kyh2_duration,
            output_interval_steps: 1,
            damping_id: damp_id,
            modal_analysis_setting_id: Some(modal_id),
            comment: Some(
                "Unconditionally stable constant-average-acceleration Newmark-Beta".into(),
            ),
        },
    ];

    let time_history_cases = vec![
        StructuralTimeHistoryCase {
            id: th_case_1_id,
            name: "TH-KYH1".into(),
            analysis_setting_id: th_set_1_id,
            excitations: vec![TimeHistoryExcitation {
                accelerogram_id: kyh1_id,
                direction: kyh1_dir,
                scale_factor: FiniteFactor::try_new(kyh1_scale).map_err(|e| {
                    DaskError::InvalidValue {
                        entity: "time_history_case",
                        id: "TH-KYH1".into(),
                        field: "scale_factor".into(),
                        reason: e.to_string(),
                    }
                })?,
                arrival_time_offset: TimeS::new(0.0),
            }],
            initial_load_case_id: Some(lc_self_id),
            load_to_mass_conversion_ids: vec![ltm_id],
            comment: Some("DASK KYH1 horizontal time-history excitation".into()),
        },
        StructuralTimeHistoryCase {
            id: th_case_2_id,
            name: "TH-KYH2".into(),
            analysis_setting_id: th_set_2_id,
            excitations: vec![TimeHistoryExcitation {
                accelerogram_id: kyh2_id,
                direction: kyh2_dir,
                scale_factor: FiniteFactor::try_new(kyh2_scale).map_err(|e| {
                    DaskError::InvalidValue {
                        entity: "time_history_case",
                        id: "TH-KYH2".into(),
                        field: "scale_factor".into(),
                        reason: e.to_string(),
                    }
                })?,
                arrival_time_offset: TimeS::new(0.0),
            }],
            initial_load_case_id: Some(lc_self_id),
            load_to_mass_conversion_ids: vec![ltm_id],
            comment: Some("DASK KYH2 horizontal time-history excitation".into()),
        },
    ];

    base_model.metadata.comment = Some(format!(
        "M6.7.5 ExtendedStructuralModel converted from DASK engineering-{} ({}/{}/{})",
        inter.source_schema_version.as_str(),
        inter.project_id,
        inter.alternative_id,
        inter.scenario_id
    ));

    let mut link_properties: Vec<StructuralLinearLinkProperty> = Vec::new();
    let mut links: Vec<StructuralLinkElement> = Vec::new();
    let generated_station_node_count = face_offset_plan
        .as_ref()
        .map(|p| p.generated_station_node_count)
        .unwrap_or(0);
    if let (Some(cfg), Some(plan)) = (&options.face_offset_joint_coupling, &face_offset_plan) {
        if cfg.enabled && !plan.pending_links.is_empty() {
            let mut next_prop_id = 1u32;
            let mut prop_by_joint: BTreeMap<String, u32> = BTreeMap::new();
            let mut default_prop_id: Option<u32> = None;

            for (idx, pending) in plan.pending_links.iter().enumerate() {
                let prop_id = if let Some(ov) = options
                    .joint_stiffness_overrides
                    .get(&pending.joint_dask_id)
                {
                    if let Some(&pid) = prop_by_joint.get(&pending.joint_dask_id) {
                        pid
                    } else {
                        let pid = next_prop_id;
                        next_prop_id += 1;
                        let kt = ov
                            .axial_translational_stiffness_n_m
                            .unwrap_or(cfg.translational_stiffness_n_m);
                        let kr = ov.rotational_stiffness_nm_rad;
                        link_properties.push(StructuralLinearLinkProperty {
                            id: pid,
                            name: format!("DASK_GLUE_{}", pending.joint_dask_id),
                            dof_active: [true; 6],
                            dof_fixed: [false; 6],
                            stiffness_si: [kt, kt, kt, kr, kr, kr],
                            damping_si: [0.0; 6],
                            dj2_m: 0.0,
                            dj3_m: 0.0,
                            ke_coupled: false,
                            ce_coupled: false,
                            comment: Some(format!(
                                "dask_joint={} prov={:?}",
                                pending.joint_dask_id, ov.provenance
                            )),
                        });
                        provenance_records.push(PropertyProvenanceRecord {
                            entity_type: "link_property".into(),
                            entity_id: Some(pid),
                            property_name: "face_offset_glue_link_stiffness".into(),
                            status: ov.provenance,
                            critical: true,
                            source_reference: Some(
                                ov.source_reference
                                    .clone()
                                    .unwrap_or_else(|| format!("dask:joint:{}", pending.joint_dask_id)),
                            ),
                            note: Some(format!(
                                "Calibrated face-offset glue link ({:?}): kt={kt:.3e} N/m, kr={kr:.3} N*m/rad",
                                ov.provenance
                            )),
                        });
                        prop_by_joint.insert(pending.joint_dask_id.clone(), pid);
                        pid
                    }
                } else {
                    *default_prop_id.get_or_insert_with(|| {
                        let pid = next_prop_id;
                        next_prop_id += 1;
                        let kt = cfg.translational_stiffness_n_m;
                        let kr = cfg.rotational_stiffness_nm_rad;
                        link_properties.push(StructuralLinearLinkProperty {
                            id: pid,
                            name: "DASK_FACE_GLUE_LINK".to_string(),
                            dof_active: [true; 6],
                            dof_fixed: [false; 6],
                            stiffness_si: [kt, kt, kt, kr, kr, kr],
                            damping_si: [0.0; 6],
                            dj2_m: 0.0,
                            dj3_m: 0.0,
                            ke_coupled: false,
                            ce_coupled: false,
                            comment: Some(format!(
                                "Analytic face-offset glue spring (prov={:?})",
                                cfg.stiffness_provenance
                            )),
                        });
                        provenance_records.push(PropertyProvenanceRecord {
                            entity_type: "link_property".into(),
                            entity_id: Some(pid),
                            property_name: "face_offset_glue_link_stiffness".into(),
                            status: cfg.stiffness_provenance,
                            critical: true,
                            source_reference: Some(
                                "options:face_offset_joint_coupling".to_string(),
                            ),
                            note: Some(format!(
                                "Analytic face-offset glue link ({:?}, unmeasured): kt={kt:.3e} N/m, kr={kr:.3} N*m/rad; blocks EngineeringChecked without coupon measurement",
                                cfg.stiffness_provenance
                            )),
                        });
                        pid
                    })
                };
                links.push(StructuralLinkElement {
                    id: (idx as u32) + 1,
                    name: format!("LK_FACE_{}", idx + 1),
                    node_i: pending.node_i,
                    node_j: pending.node_j,
                    property_id: prop_id,
                    local_axis_angle_deg: 0.0,
                    comment: Some(format!(
                        "dask_joint={} dist={:.3}mm prov={:?}",
                        pending.joint_dask_id,
                        pending.distance_m * 1000.0,
                        cfg.stiffness_provenance
                    )),
                });
            }

            diagnostics.push(DaskDiagnostic {
                code: "FACE_OFFSET_GLUE_LINKS_GENERATED".into(),
                severity: "info".into(),
                entity_kind: Some(DaskEntityKind::Joint),
                dask_id: None,
                message: format!(
                    "Generated {} intermediate station node(s) and {} 2-node glue link(s) across <= {:.2} mm face offsets (stiffness provenance: {:?})",
                    generated_station_node_count,
                    links.len(),
                    cfg.max_face_offset_m * 1000.0,
                    cfg.stiffness_provenance
                ),
            });
        }
    }

    let mut extended_model = ExtendedStructuralModel {
        base: base_model,
        orthotropic_materials,
        surface_thicknesses,
        surfaces,
        line_supports,
        semi_rigid_joints,
        nodal_masses,
        nodal_mass_includes_elements: true,
        load_to_mass_conversions,
        damping_definitions,
        modal_analysis_settings,
        accelerograms: vec![kyh1_th, kyh2_th],
        time_history_analysis_settings,
        time_history_cases,
        link_properties,
        links,
        ..Default::default()
    };

    let segment_members = crate::analysis_inputs::split_rods(&rod_stations, &mut extended_model);
    for entry in &mut entity_dispositions {
        if entry.entity_kind != DaskEntityKind::RodPart {
            continue;
        }
        let member = id_map.get_cemp_id(DaskEntityKind::StructuralMember, &entry.dask_id);
        if let Some(segments) = member.and_then(|id| segment_members.get(&id)) {
            entry
                .target_cemp_refs
                .extend(segments.iter().skip(1).map(|id| format!("member:{id}")));
        }
    }
    let aliases = crate::analysis_inputs::apply_rigid_contacts(
        inter,
        &id_map,
        &mut extended_model,
        &rod_stations,
    )?;
    if !aliases.is_empty() && !extended_model.links.is_empty() {
        for lk in &mut extended_model.links {
            if let Some(&mapped_i) = aliases.get(&lk.node_i) {
                lk.node_i = mapped_i;
            }
            if let Some(&mapped_j) = aliases.get(&lk.node_j) {
                lk.node_j = mapped_j;
            }
        }
        extended_model.links.retain(|lk| lk.node_i != lk.node_j);
    }
    if options
        .face_offset_joint_coupling
        .as_ref()
        .is_some_and(|c| c.enabled && c.generate_story_diaphragms)
    {
        extended_model.diaphragm_groups =
            crate::analysis_inputs::build_story_diaphragm_groups(inter, &extended_model);
    }

    let active_nodes: BTreeSet<_> = extended_model.base.nodes.iter().map(|n| n.id).collect();
    for entry in &mut entity_dispositions {
        if entry.entity_kind == DaskEntityKind::Node {
            if let Some(target) = entry.cemp_id.and_then(|id| aliases.get(&id)) {
                entry.target_cemp_refs = vec![format!("node:{target}")];
                entry.reason =
                    "Source node shares an analysis node through explicit rigid contact".into();
            } else if entry.cemp_id.is_some_and(|id| !active_nodes.contains(&id)) {
                entry.target_cemp_refs.clear();
                entry.reason =
                    "Architectural contour node retained in the intermediate model".into();
            }
        }
    }

    extended_model
        .validate()
        .map_err(|e| DaskError::InvalidValue {
            entity: "extended_structural_model",
            id: inter.project_id.clone(),
            field: "validate".into(),
            reason: e.to_string(),
        })?;

    let member_dask_by_cemp: BTreeMap<u32, String> = inter
        .rods
        .iter()
        .map(|r| (r.cemp_member_id, r.dask_id.clone()))
        .collect();
    let node_map: BTreeMap<u32, &cemp_structural::StructuralNode> = extended_model
        .base
        .nodes
        .iter()
        .map(|n| (n.id, n))
        .collect();
    let line_map: BTreeMap<u32, &cemp_structural::StructuralLine> = extended_model
        .base
        .lines
        .iter()
        .map(|l| (l.id, l))
        .collect();
    let mut coupling_adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for lk in &extended_model.links {
        coupling_adj.entry(lk.node_i).or_default().insert(lk.node_j);
        coupling_adj.entry(lk.node_j).or_default().insert(lk.node_i);
    }
    for grp in &extended_model.rigid_body_node_groups {
        for pair in grp.windows(2) {
            coupling_adj.entry(pair[0]).or_default().insert(pair[1]);
            coupling_adj.entry(pair[1]).or_default().insert(pair[0]);
        }
    }
    let continuity_gaps = find_column_story_continuity_gaps(
        &extended_model.base,
        Some(&extended_model),
        &node_map,
        &line_map,
        &coupling_adj,
    );
    let column_story_continuity_gap_count = continuity_gaps.len();
    for (member_id, z_lvl_m, reason) in continuity_gaps {
        let dask_id = member_dask_by_cemp.get(&member_id).cloned();
        diagnostics.push(DaskDiagnostic {
            code: "COLUMN_STORY_CONTINUITY_GAP".into(),
            severity: "warning".into(),
            entity_kind: Some(DaskEntityKind::RodPart),
            dask_id: dask_id.clone(),
            message: format!(
                "Member {} ({}) bypasses story elevation z={:.4} m: {}",
                member_id,
                dask_id.as_deref().unwrap_or("split_segment"),
                z_lvl_m,
                reason
            ),
        });
    }

    let critical_unmeasured = provenance_records
        .iter()
        .filter(|p| p.critical && p.status != InputProvenanceStatus::Measured)
        .count();

    let completeness = if critical_unmeasured == 0
        && unsupported_notices.is_empty()
        && !extended_model.surfaces.is_empty()
    {
        ConversionCompleteness::Complete
    } else {
        ConversionCompleteness::Partial
    };

    let mass_residual = (mass_report.total_source_mass_kg - total_distributed_nodal_mass_kg).abs();
    let ext_summary = extended_model.summary();
    let generated_glue_link_count = extended_model.links.len();
    let summary = DaskExtendedMappingSummary {
        orthotropic_material_count: ext_summary.orthotropic_material_count,
        surface_thickness_count: ext_summary.surface_thickness_count,
        wall_surface_count,
        gusset_surface_count,
        floor_surface_count,
        surface_opening_count,
        architectural_clearance_opening_count,
        base_supported_node_count: extended_model
            .base
            .nodal_supports
            .iter()
            .map(|s| s.node_ids.len())
            .sum(),
        line_support_count: ext_summary.line_support_count,
        semi_rigid_joint_count: ext_summary.semi_rigid_joint_count,
        nodal_mass_count: ext_summary.nodal_mass_count,
        total_source_mass_kg: mass_report.total_source_mass_kg,
        total_distributed_nodal_mass_kg,
        mass_conservation_residual_kg: mass_residual,
        load_case_count: extended_model.base.load_cases.len(),
        load_combination_count: extended_model.base.load_combinations.len(),
        modal_setting_count: ext_summary.modal_analysis_setting_count,
        accelerogram_count: ext_summary.accelerogram_count,
        time_history_case_count: ext_summary.time_history_case_count,
        critical_unmeasured_property_count: critical_unmeasured,
        generated_station_node_count,
        generated_glue_link_count,
        column_story_continuity_gap_count,
    };

    Ok(DaskExtendedConversionResult {
        completeness,
        intermediate_model: inter.clone(),
        extended_model,
        entity_id_map: id_map,
        entity_dispositions,
        provenance_records,
        unsupported_notices,
        diagnostics,
        summary,
    })
}

fn validate_options(options: &DaskExtendedConversionOptions) -> Result<(), DaskError> {
    for (field, value) in [
        ("floor_plate_thickness_m", options.floor_plate_thickness_m),
        (
            "fallback_volume_density_kg_m3",
            options.fallback_volume_density_kg_m3.map(|(rho, _)| rho),
        ),
    ] {
        if value.is_some_and(|v| !v.is_finite() || v <= 0.0) {
            return Err(DaskError::InvalidValue {
                entity: "options",
                id: field.into(),
                field: field.into(),
                reason: "must be finite and positive".into(),
            });
        }
    }

    if !options.damping_ratio.is_finite()
        || options.damping_ratio < 0.0
        || options.damping_ratio >= 1.0
    {
        return Err(DaskError::InvalidValue {
            entity: "options",
            id: "damping_ratio".into(),
            field: "damping_ratio".into(),
            reason: "must be finite in [0, 1)".into(),
        });
    }
    if !options.integration_time_step_s.is_finite() || options.integration_time_step_s <= 0.0 {
        return Err(DaskError::InvalidValue {
            entity: "options",
            id: "integration_time_step_s".into(),
            field: "integration_time_step_s".into(),
            reason: "must be finite positive".into(),
        });
    }
    if !options
        .default_semi_rigid_rotational_stiffness_nm_rad
        .is_finite()
        || options.default_semi_rigid_rotational_stiffness_nm_rad <= 0.0
    {
        return Err(DaskError::InvalidValue {
            entity: "options",
            id: "default_semi_rigid_rotational_stiffness_nm_rad".into(),
            field: "default_semi_rigid_rotational_stiffness_nm_rad".into(),
            reason: "must be finite positive".into(),
        });
    }
    if let Some(cfg) = &options.face_offset_joint_coupling {
        if cfg.enabled {
            if !cfg.max_face_offset_m.is_finite()
                || cfg.max_face_offset_m <= 0.0
                || cfg.max_face_offset_m > 0.05
            {
                return Err(DaskError::InvalidValue {
                    entity: "options",
                    id: "face_offset_joint_coupling".into(),
                    field: "max_face_offset_m".into(),
                    reason: "must be finite in (0, 0.05] meters".into(),
                });
            }
            if !cfg.translational_stiffness_n_m.is_finite()
                || cfg.translational_stiffness_n_m <= 0.0
            {
                return Err(DaskError::InvalidValue {
                    entity: "options",
                    id: "face_offset_joint_coupling".into(),
                    field: "translational_stiffness_n_m".into(),
                    reason: "must be finite positive".into(),
                });
            }
            if !cfg.rotational_stiffness_nm_rad.is_finite() || cfg.rotational_stiffness_nm_rad < 0.0
            {
                return Err(DaskError::InvalidValue {
                    entity: "options",
                    id: "face_offset_joint_coupling".into(),
                    field: "rotational_stiffness_nm_rad".into(),
                    reason: "must be finite non-negative".into(),
                });
            }
            if cfg.stiffness_provenance == InputProvenanceStatus::Measured {
                return Err(DaskError::InvalidValue {
                    entity: "options",
                    id: "face_offset_joint_coupling".into(),
                    field: "stiffness_provenance".into(),
                    reason: "Uncalibrated face-offset glue springs cannot be tagged Measured; use Estimated or Assumed".into(),
                });
            }
        }
    }
    Ok(())
}

fn lookup_ext(id_map: &DaskEntityIdMap, kind: DaskEntityKind, key: &str) -> Result<u32, DaskError> {
    id_map
        .get_cemp_id(kind, key)
        .ok_or_else(|| DaskError::MissingReference {
            entity: "id_map",
            id: key.to_string(),
            target: "DaskEntityKind",
            target_id: key.to_string(),
        })
}

fn collect_surface_thickness_keys(
    inter: &DaskIntermediateModel,
    options: &DaskExtendedConversionOptions,
) -> Result<(Vec<String>, f64, InputProvenanceStatus, String), DaskError> {
    let mut keys = BTreeSet::new();
    for p in inter.wall_panels.iter().chain(inter.gusset_panels.iter()) {
        let t_m = p
            .thickness_m
            .ok_or_else(|| DaskError::InvalidValue {
                entity: "panel",
                id: p.dask_id.clone(),
                field: "thicknessMm".into(),
                reason: "2D panel thicknessMm is required for StructuralSurface mapping".into(),
            })?
            .value();
        keys.insert(format!("panel_mm:{:.6}", t_mm_canonical(t_m)));
    }

    let (floor_t_m, floor_status, floor_src) = match options.floor_plate_thickness_m {
        Some(thickness) if !inter.floor_plates.is_empty() => {
            keys.insert("floor_default".to_string());
            (
                thickness,
                options.floor_plate_thickness_provenance,
                "options:floor_plate_thickness_m".into(),
            )
        }
        _ => (0.0, InputProvenanceStatus::Unknown, "unused".into()),
    };

    Ok((
        keys.into_iter().collect(),
        floor_t_m,
        floor_status,
        floor_src,
    ))
}

fn t_mm_canonical(t_m: f64) -> f64 {
    (t_m * 1000.0 * 1.0e6).round() / 1.0e6
}

fn build_orthotropic_material(
    id: u32,
    mat_name: &str,
    options: &DaskExtendedConversionOptions,
) -> (
    StructuralOrthotropicMaterial,
    InputProvenanceStatus,
    f64,
    f64,
) {
    if let Some(ov) = options.orthotropic_materials.get(mat_name) {
        let gamma = ov.density_kg_m3 * STANDARD_GRAVITY_M_S2;
        let base_pp = ov
            .property_provenance
            .clone()
            .unwrap_or_else(|| OrthotropicPropertyProvenance::uniform(ov.provenance));

        // Any omitted optional property MUST remain Unknown, never inheriting blanket Measured.
        let prop_prov = OrthotropicPropertyProvenance {
            e1: base_pp.e1,
            e2: base_pp.e2,
            e3: if ov.e3_pa.is_some() {
                base_pp.e3
            } else {
                InputProvenanceStatus::Unknown
            },
            g12: base_pp.g12,
            g13: if ov.g13_pa.is_some() {
                base_pp.g13
            } else {
                InputProvenanceStatus::Unknown
            },
            g23: if ov.g23_pa.is_some() {
                base_pp.g23
            } else {
                InputProvenanceStatus::Unknown
            },
            nu12: base_pp.nu12,
            nu13: if ov.nu13.is_some() {
                base_pp.nu13
            } else {
                InputProvenanceStatus::Unknown
            },
            nu23: if ov.nu23.is_some() {
                base_pp.nu23
            } else {
                InputProvenanceStatus::Unknown
            },
            density: base_pp.density,
            parallel_strength: if ov.parallel_strength_pa.is_some() {
                base_pp.parallel_strength
            } else {
                InputProvenanceStatus::Unknown
            },
            perpendicular_strength: if ov.perpendicular_strength_pa.is_some() {
                base_pp.perpendicular_strength
            } else {
                InputProvenanceStatus::Unknown
            },
            shear_strength: if ov.shear_strength_pa.is_some() {
                base_pp.shear_strength
            } else {
                InputProvenanceStatus::Unknown
            },
        };
        let effective_prov = prop_prov.worst_status();

        return (
            StructuralOrthotropicMaterial {
                id,
                name: format!("{mat_name}_orthotropic"),
                category: MaterialCategory::Timber,
                e1: StressPa::new(ov.e1_pa),
                e2: StressPa::new(ov.e2_pa),
                e3: ov.e3_pa.map(StressPa::new),
                g12: StressPa::new(ov.g12_pa),
                g13: ov.g13_pa.map(StressPa::new),
                g23: ov.g23_pa.map(StressPa::new),
                nu12: FiniteFactor::from_finite_unchecked(ov.nu12),
                nu13: ov.nu13.map(FiniteFactor::from_finite_unchecked),
                nu23: ov.nu23.map(FiniteFactor::from_finite_unchecked),
                unit_weight: SpecificWeightNM3::new(gamma),
                density: Some(DensityKgM3::new(ov.density_kg_m3)),
                fiber_axis_convention: OrthotropicAxisConvention::LocalX,
                parallel_strength: ov.parallel_strength_pa.map(StressPa::new),
                perpendicular_strength: ov.perpendicular_strength_pa.map(StressPa::new),
                shear_strength: ov.shear_strength_pa.map(StressPa::new),
                provenance: Some(effective_prov),
                property_provenance: Some(prop_prov),
                comment: Some(format!(
                    "Calibrated orthotropic timber properties from {}; effective_provenance={effective_prov:?}",
                    ov.source_reference.as_deref().unwrap_or("options")
                )),
            },
            effective_prov,
            ov.density_kg_m3,
            ov.e1_pa,
        );
    }

    // Nominal thermodynamic reference balsa values flagged Unknown so missing test data is never obscured.
    let (rho, density_provenance) = options
        .fallback_volume_density_kg_m3
        .unwrap_or((160.0, InputProvenanceStatus::Estimated));
    let e1 = 3.2e9;
    (
        StructuralOrthotropicMaterial {
            id,
            name: format!("{mat_name}_orthotropic_unmeasured"),
            category: MaterialCategory::Timber,
            e1: StressPa::new(e1),
            e2: StressPa::new(1.6e8),
            e3: Some(StressPa::new(9.0e7)),
            g12: StressPa::new(1.8e8),
            g13: Some(StressPa::new(1.6e8)),
            g23: Some(StressPa::new(4.5e7)),
            nu12: FiniteFactor::from_finite_unchecked(0.30),
            nu13: Some(FiniteFactor::from_finite_unchecked(0.28)),
            nu23: Some(FiniteFactor::from_finite_unchecked(0.24)),
            unit_weight: SpecificWeightNM3::new(rho * STANDARD_GRAVITY_M_S2),
            density: Some(DensityKgM3::new(rho)),
            fiber_axis_convention: OrthotropicAxisConvention::LocalX,
            parallel_strength: None,
            perpendicular_strength: None,
            shear_strength: None,
            provenance: Some(InputProvenanceStatus::Unknown),
            property_provenance: Some(OrthotropicPropertyProvenance {
                density: density_provenance,
                ..OrthotropicPropertyProvenance::uniform(InputProvenanceStatus::Unknown)
            }),
            comment: Some(format!(
                "PROVISIONAL_UNMEASURED_ORTHOTROPIC dask_material={mat_name}; requires coupon measurement"
            )),
        },
        InputProvenanceStatus::Unknown,
        rho,
        e1,
    )
}

fn build_panel_surface(
    panel: &IntermediatePanel,
    classification: StructuralSurfaceClassification,
    surface_type: SurfaceStiffnessType,
    diaphragm_rigid_in_plane: bool,
    id_map: &DaskEntityIdMap,
    polygon_override: Option<&[u32]>,
) -> Result<StructuralSurface, DaskError> {
    let surf_key = format!("panel:{}", panel.dask_id);
    let surf_id = lookup_ext(id_map, DaskEntityKind::StructuralSurface, &surf_key)?;
    let t_m = panel
        .thickness_m
        .ok_or_else(|| DaskError::InvalidValue {
            entity: "panel",
            id: panel.dask_id.clone(),
            field: "thicknessMm".into(),
            reason: "panel missing thickness".into(),
        })?
        .value();
    let t_key = format!("panel_mm:{:.6}", t_mm_canonical(t_m));
    let thickness_id = lookup_ext(id_map, DaskEntityKind::SurfaceThickness, &t_key)?;

    let explicit_x = panel
        .grain_direction
        .or_else(|| panel.local_axes.as_ref().map(|a| a.u));
    let normal_sense = match panel.local_axes.as_ref().map(|a| a.n) {
        Some(n) => SurfaceNormalSense::CustomVector(n),
        None => SurfaceNormalSense::AutoRightHandRule,
    };

    Ok(StructuralSurface {
        id: surf_id,
        name: format!("{} ({})", panel.dask_id, panel.role),
        surface_type,
        classification,
        thickness_id,
        boundary_node_ids: polygon_override
            .map(|p| p.to_vec())
            .unwrap_or_else(|| panel.polygon_node_cemp_ids.clone()),
        boundary_line_ids: vec![],
        openings: vec![],
        local_axes: StructuralSurfaceLocalAxes {
            explicit_x_axis: explicit_x,
            local_rotation_rad: AngleRad::new(0.0),
            normal_sense,
        },
        diaphragm_rigid_in_plane,
        planarity_tolerance_m: LengthMeter::new(1.0e-3),
        comment: Some(format!("dask_panel={}; role={}", panel.dask_id, panel.role)),
    })
}

fn index_openings_by_floor(
    inter: &DaskIntermediateModel,
) -> BTreeMap<String, Vec<&crate::converter::IntermediateAccessOpening>> {
    let mut map: BTreeMap<String, Vec<_>> = BTreeMap::new();
    if let Some(gd) = &inter.geometry_details {
        for op in &gd.openings {
            map.entry(op.floor_plate_id.clone()).or_default().push(op);
        }
    }
    map
}

struct NodalMassAcc {
    mass_kg: f64,
    provenance: InputProvenanceStatus,
    sources: Vec<String>,
}

struct MassAccumulationReport {
    by_node: BTreeMap<u32, NodalMassAcc>,
    total_source_mass_kg: f64,
}

fn combine_provenance(a: InputProvenanceStatus, b: InputProvenanceStatus) -> InputProvenanceStatus {
    match (a, b) {
        (InputProvenanceStatus::Unknown, _) | (_, InputProvenanceStatus::Unknown) => {
            InputProvenanceStatus::Unknown
        }
        (InputProvenanceStatus::Assumed, _) | (_, InputProvenanceStatus::Assumed) => {
            InputProvenanceStatus::Assumed
        }
        (InputProvenanceStatus::Estimated, _) | (_, InputProvenanceStatus::Estimated) => {
            InputProvenanceStatus::Estimated
        }
        (InputProvenanceStatus::Measured, InputProvenanceStatus::Measured) => {
            InputProvenanceStatus::Measured
        }
    }
}

fn resolve_mass_range(
    dask_id: &str,
    range: &IntermediateMassRange,
    options: &DaskExtendedConversionOptions,
) -> Option<(f64, InputProvenanceStatus, String)> {
    if let Some((m_kg, prov)) = options.part_mass_overrides_kg.get(dask_id) {
        return Some((*m_kg, *prov, format!("{dask_id}:override")));
    }
    let m_kg = match (range.low_kg, range.high_kg) {
        (Some(lo), Some(hi)) => 0.5 * (lo.value() + hi.value()),
        (Some(lo), None) => lo.value(),
        (None, Some(hi)) => hi.value(),
        (None, None) => return None,
    };
    let status = match range.basis.as_str() {
        "measured" => InputProvenanceStatus::Measured,
        "estimated" => InputProvenanceStatus::Estimated,
        "assumed" => InputProvenanceStatus::Assumed,
        _ => InputProvenanceStatus::Unknown,
    };
    Some((m_kg, status, format!("{dask_id}:direct_{}", range.basis)))
}

fn polygon_area_and_centroid(
    node_ids: &[u32],
    node_coords: &BTreeMap<u32, [f64; 3]>,
) -> Option<(f64, [f64; 3])> {
    if node_ids.len() < 3 {
        return None;
    }
    let pts: Vec<[f64; 3]> = node_ids
        .iter()
        .filter_map(|id| node_coords.get(id).copied())
        .collect();
    if pts.len() < 3 {
        return None;
    }
    let mut nx = 0.0;
    let mut ny = 0.0;
    let mut nz = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut cz = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        nx += (a[1] - b[1]) * (a[2] + b[2]);
        ny += (a[2] - b[2]) * (a[0] + b[0]);
        nz += (a[0] - b[0]) * (a[1] + b[1]);
        cx += a[0];
        cy += a[1];
        cz += a[2];
    }
    let area = 0.5 * (nx * nx + ny * ny + nz * nz).sqrt();
    let inv = 1.0 / (pts.len() as f64);
    Some((area, [cx * inv, cy * inv, cz * inv]))
}

fn accumulate_nodal_masses(
    inter: &DaskIntermediateModel,
    base_model: &cemp_structural::StructuralModel,
    id_map: &DaskEntityIdMap,
    options: &DaskExtendedConversionOptions,
    rod_stations: &BTreeMap<u32, Vec<(u32, f64)>>,
    provenance_records: &mut Vec<PropertyProvenanceRecord>,
    diagnostics: &mut Vec<DaskDiagnostic>,
) -> Result<MassAccumulationReport, DaskError> {
    let mut by_node: BTreeMap<u32, NodalMassAcc> = BTreeMap::new();
    let mut total_source_mass_kg = 0.0_f64;

    let add_to_nodes = |by_node: &mut BTreeMap<u32, NodalMassAcc>,
                        node_ids: &[u32],
                        mass_kg: f64,
                        prov: InputProvenanceStatus,
                        label: &str| {
        if mass_kg == 0.0 || node_ids.is_empty() {
            return;
        }
        let share = mass_kg / (node_ids.len() as f64);
        for &nid in node_ids {
            let entry = by_node.entry(nid).or_insert_with(|| NodalMassAcc {
                mass_kg: 0.0,
                provenance: prov,
                sources: Vec::new(),
            });
            entry.mass_kg += share;
            entry.provenance = combine_provenance(entry.provenance, prov);
            if entry.sources.len() < 8 {
                entry.sources.push(format!("{label}={share:.6}kg"));
            }
        }
    };

    let node_coords: BTreeMap<u32, [f64; 3]> = base_model
        .nodes
        .iter()
        .map(|n| (n.id, [n.x.value(), n.y.value(), n.z.value()]))
        .collect();
    let stock_by_id: BTreeMap<&str, &crate::converter::IntermediateStock> = inter
        .stocks
        .iter()
        .map(|s| (s.dask_id.as_str(), s))
        .collect();
    let section_by_id: BTreeMap<&str, &crate::converter::IntermediateSection> = inter
        .sections
        .iter()
        .map(|s| (s.dask_id.as_str(), s))
        .collect();

    // Rods
    let mut unmassed_rods = 0usize;
    for rod in &inter.rods {
        let resolved = if let Some((m_kg, prov, label)) =
            resolve_mass_range(&rod.dask_id, &rod.mass, options)
        {
            Some((m_kg, prov, label))
        } else if let Some(stock_id) = rod.stock_id.as_deref() {
            if let Some(stock) = stock_by_id.get(stock_id) {
                if let Some((stock_m, s_prov, _)) =
                    resolve_mass_range(&stock.dask_id, &stock.mass, options)
                {
                    let len_m = rod.cut_length_m.map(|l| l.value()).unwrap_or_else(|| {
                        let pa = node_coords[&rod.node_a_cemp_id];
                        let pb = node_coords[&rod.node_b_cemp_id];
                        let dx = pb[0] - pa[0];
                        let dy = pb[1] - pa[1];
                        let dz = pb[2] - pa[2];
                        (dx * dx + dy * dy + dz * dz).sqrt()
                    });
                    let area_m2 = section_by_id
                        .get(rod.section_dask_id.as_str())
                        .map(|s| s.area_m2.value())
                        .unwrap_or(stock.width_m.value() * stock.thickness_m.value());
                    let stock_vol =
                        stock.length_m.value() * stock.width_m.value() * stock.thickness_m.value();
                    let ratio = if stock_vol > 0.0 {
                        (len_m * area_m2) / stock_vol
                    } else {
                        0.0
                    };
                    Some((
                        stock_m * ratio,
                        combine_provenance(s_prov, InputProvenanceStatus::Estimated),
                        format!("{}:stock({})", rod.dask_id, stock.dask_id),
                    ))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            options
                .fallback_volume_density_kg_m3
                .or(Some((160.0, InputProvenanceStatus::Estimated)))
                .and_then(|(rho, prov)| {
                    let len_m = rod.cut_length_m.map(|l| l.value()).unwrap_or_else(|| {
                        let pa = node_coords[&rod.node_a_cemp_id];
                        let pb = node_coords[&rod.node_b_cemp_id];
                        let dx = pb[0] - pa[0];
                        let dy = pb[1] - pa[1];
                        let dz = pb[2] - pa[2];
                        (dx * dx + dy * dy + dz * dz).sqrt()
                    });
                    section_by_id.get(rod.section_dask_id.as_str()).map(|s| {
                        (
                            s.area_m2.value() * len_m * rho,
                            prov,
                            format!("{}:density_fallback", rod.dask_id),
                        )
                    })
                })
        });

        if let Some((m_kg, prov, label)) = resolved {
            total_source_mass_kg += m_kg;
            if let Some(stations) = rod_stations.get(&rod.cemp_member_id) {
                for pair in stations.windows(2) {
                    let segment_mass = m_kg * (pair[1].1 - pair[0].1);
                    add_to_nodes(
                        &mut by_node,
                        &[pair[0].0, pair[1].0],
                        segment_mass,
                        prov,
                        &label,
                    );
                }
            } else {
                add_to_nodes(
                    &mut by_node,
                    &[rod.node_a_cemp_id, rod.node_b_cemp_id],
                    m_kg,
                    prov,
                    &label,
                );
            }
        } else {
            unmassed_rods += 1;
        }
    }

    // Wall panels & Gusset panels
    let mut unmassed_panels = 0usize;
    for panel in inter.wall_panels.iter().chain(inter.gusset_panels.iter()) {
        let resolved = if let Some((m_kg, prov, label)) =
            resolve_mass_range(&panel.dask_id, &panel.mass, options)
        {
            Some((m_kg, prov, label))
        } else if let (Some(stock_id), Some(t_m)) = (
            panel.stock_id.as_deref(),
            panel.thickness_m.map(|t| t.value()),
        ) {
            if let Some(stock) = stock_by_id.get(stock_id) {
                if let (Some((stock_m, s_prov, _)), Some((area_m2, _))) = (
                    resolve_mass_range(&stock.dask_id, &stock.mass, options),
                    polygon_area_and_centroid(&panel.polygon_node_cemp_ids, &node_coords),
                ) {
                    let stock_vol =
                        stock.length_m.value() * stock.width_m.value() * stock.thickness_m.value();
                    let ratio = if stock_vol > 0.0 {
                        (area_m2 * t_m) / stock_vol
                    } else {
                        0.0
                    };
                    Some((
                        stock_m * ratio,
                        combine_provenance(s_prov, InputProvenanceStatus::Estimated),
                        format!("{}:stock({})", panel.dask_id, stock.dask_id),
                    ))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            options
                .fallback_volume_density_kg_m3
                .or(Some((160.0, InputProvenanceStatus::Estimated)))
                .and_then(|(rho, prov)| {
                    let t_m = panel.thickness_m?.value();
                    let (area_m2, _) =
                        polygon_area_and_centroid(&panel.polygon_node_cemp_ids, &node_coords)?;
                    Some((
                        area_m2 * t_m * rho,
                        prov,
                        format!("{}:density_fallback", panel.dask_id),
                    ))
                })
        });

        if let Some((m_kg, prov, label)) = resolved {
            total_source_mass_kg += m_kg;
            add_to_nodes(
                &mut by_node,
                &panel.polygon_node_cemp_ids,
                m_kg,
                prov,
                &label,
            );
        } else {
            unmassed_panels += 1;
        }
    }

    // Joints adhesive masses
    for joint in &inter.joints {
        if let Some((m_kg, prov, label)) =
            resolve_mass_range(&joint.dask_id, &joint.adhesive_mass, options)
        {
            let target_nodes: Vec<u32> = joint
                .node_dask_ids
                .iter()
                .filter_map(|nid| id_map.get_cemp_id(DaskEntityKind::Node, nid))
                .filter(|nid| node_coords.contains_key(nid))
                .collect();
            if !target_nodes.is_empty() {
                total_source_mass_kg += m_kg;
                add_to_nodes(&mut by_node, &target_nodes, m_kg, prov, &label);
            }
        }
    }

    if let Some(geometry) = &inter.geometry_details {
        for hw in &geometry.hardware {
            let Some(&(mass, status)) = options.hardware_mass_overrides_kg.get(&hw.dask_id) else {
                provenance_records.push(PropertyProvenanceRecord {
                    entity_type: "hardware".into(),
                    entity_id: hw.cemp_id,
                    property_name: "hardware_mass".into(),
                    status: InputProvenanceStatus::Unknown,
                    critical: true,
                    source_reference: Some(format!("dask:hardware:{}", hw.dask_id)),
                    note: Some(
                        "Provide the assembled hardware mass for this test configuration".into(),
                    ),
                });
                continue;
            };
            let invalid = |reason: String| DaskError::InvalidValue {
                entity: "hardware",
                id: hw.dask_id.clone(),
                field: "massAttachmentFractions".into(),
                reason,
            };
            if !mass.is_finite() || mass <= 0.0 {
                return Err(invalid(
                    "Installed hardware requires a finite positive mass".into(),
                ));
            }
            let fractions: BTreeMap<String, f64> = serde_json::from_value(
                hw.extra_fields.get("massAttachmentFractions").cloned()
                    .ok_or_else(|| invalid("Explicit structural attachments are required for a positive hardware mass".into()))?
            ).map_err(|e| invalid(e.to_string()))?;
            let sum: f64 = fractions.values().sum();
            if fractions.values().any(|f| !f.is_finite() || *f <= 0.0) || (sum - 1.0).abs() > 1e-9 {
                return Err(invalid(
                    "Positive attachment fractions must sum to 1".into(),
                ));
            }
            let mut centroid = [0.0; 3];
            for (source, fraction) in fractions {
                let node = id_map
                    .get_cemp_id(DaskEntityKind::Node, &source)
                    .filter(|id| node_coords.contains_key(id))
                    .ok_or_else(|| invalid(format!("'{source}' is not an active analysis node")))?;
                for (axis, coordinate) in centroid.iter_mut().enumerate() {
                    *coordinate += node_coords[&node][axis] * fraction / sum;
                }
                add_to_nodes(
                    &mut by_node,
                    &[node],
                    mass * fraction / sum,
                    status,
                    &format!("{}:hardware_override", hw.dask_id),
                );
            }
            // An eccentric center must be represented by an explicit reference node
            // and rigid offset; silently translating inertia changes the modal model.
            if centroid
                .iter()
                .zip(hw.center_m)
                .any(|(x, center)| (x - center.value()).abs() > 1.0e-6)
            {
                return Err(invalid(
                    "Attachment fractions must reproduce the documented hardware center".into(),
                ));
            }
            total_source_mass_kg += mass;
        }
    }

    // Explicit floor-plate mass overrides when provided
    for fp in inter
        .floor_plates
        .iter()
        .filter(|_| options.floor_plate_thickness_m.is_some())
    {
        if let Some((m_kg, prov)) = options.part_mass_overrides_kg.get(&fp.id) {
            let poly: Vec<u32> = fp
                .polygon_node_ids
                .iter()
                .filter_map(|nid| id_map.get_cemp_id(DaskEntityKind::Node, nid))
                .collect();
            if !poly.is_empty() {
                total_source_mass_kg += *m_kg;
                add_to_nodes(
                    &mut by_node,
                    &poly,
                    *m_kg,
                    *prov,
                    &format!("{}:floor_override", fp.id),
                );
            }
        }
    }

    if unmassed_rods > 0 || unmassed_panels > 0 {
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "nodal_mass".into(),
            entity_id: None,
            property_name: "structural_mass_inventory".into(),
            status: InputProvenanceStatus::Unknown,
            critical: true,
            source_reference: Some("dask:parts:mass".into()),
            note: Some(format!(
                "{unmassed_rods} rods and {unmassed_panels} panels had Unknown mass with no stock/density override and were left at 0 kg rather than fabricating mass"
            )),
        });
        diagnostics.push(DaskDiagnostic {
            code: "UNMEASURED_COMPONENT_MASS".into(),
            severity: "warning".into(),
            entity_kind: None,
            dask_id: None,
            message: format!(
                "{unmassed_rods} rods and {unmassed_panels} panels lack numeric mass estimates; only explicitly resolved masses were conserved into nodal_masses ({total_source_mass_kg:.6} kg total)"
            ),
        });
    } else if total_source_mass_kg > 0.0 {
        let worst_status = by_node
            .values()
            .fold(InputProvenanceStatus::Measured, |acc, v| {
                combine_provenance(acc, v.provenance)
            });
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "nodal_mass".into(),
            entity_id: None,
            property_name: "structural_mass_conservation".into(),
            status: worst_status,
            critical: true,
            source_reference: Some("dask:parts:mass".into()),
            note: Some(format!(
                "All component masses resolved and conserved across {} nodal masses ({total_source_mass_kg:.6} kg total)",
                by_node.len()
            )),
        });
    }

    Ok(MassAccumulationReport {
        by_node,
        total_source_mass_kg,
    })
}

fn build_accelerogram(
    id: u32,
    default_name: &str,
    default_axis: ExcitationAxis,
    input: Option<&DaskAccelerogramInput>,
    provenance_records: &mut Vec<PropertyProvenanceRecord>,
    diagnostics: &mut Vec<DaskDiagnostic>,
) -> Result<(AccelerationTimeHistory, ExcitationAxis, f64), DaskError> {
    let Some(inp) = input else {
        // Explicit Unknown baseline waveform for structural readiness check without faking Measured earthquake records.
        let dt = TimeS::new(0.01);
        let values_g0: Vec<f64> = (0..101)
            .map(|i| {
                let t = (i as f64) * 0.01;
                0.25 * (2.0 * std::f64::consts::PI * 3.0 * t).sin() * (-1.5 * t).exp()
            })
            .collect();
        let th = AccelerationTimeHistory::from_uniform_g0(
            id,
            format!("{default_name}_UNMEASURED_PLACEHOLDER"),
            dt,
            &values_g0,
            InputProvenanceStatus::Unknown,
            Some(format!("placeholder:missing_{default_name}")),
        )
        .map_err(|e| DaskError::InvalidValue {
            entity: "accelerogram",
            id: default_name.into(),
            field: "samples".into(),
            reason: e.to_string(),
        })?;
        provenance_records.push(PropertyProvenanceRecord {
            entity_type: "accelerogram".into(),
            entity_id: Some(id),
            property_name: format!("{default_name}_time_history"),
            status: InputProvenanceStatus::Unknown,
            critical: true,
            source_reference: None,
            note: Some(format!(
                "No real {default_name} ground motion record supplied; placeholder waveform flagged Unknown and blocks EngineeringChecked"
            )),
        });
        diagnostics.push(DaskDiagnostic {
            code: "UNMEASURED_ACCELEROGRAM".into(),
            severity: "warning".into(),
            entity_kind: Some(DaskEntityKind::Accelerogram),
            dask_id: Some(default_name.into()),
            message: format!(
                "{default_name} accelerogram was not supplied in DaskExtendedConversionOptions; placeholder waveform flagged Unknown"
            ),
        });
        return Ok((th, default_axis, 1.0));
    };

    if !inp.dt_s.is_finite() || inp.dt_s <= 0.0 {
        return Err(DaskError::InvalidValue {
            entity: "accelerogram",
            id: inp.name.clone(),
            field: "dt_s".into(),
            reason: "time step must be finite positive".into(),
        });
    }
    if !inp.scale_factor.is_finite() {
        return Err(DaskError::InvalidValue {
            entity: "accelerogram",
            id: inp.name.clone(),
            field: "scale_factor".into(),
            reason: "must be finite".into(),
        });
    }
    for (idx, v) in inp.values.iter().enumerate() {
        if !v.is_finite() {
            return Err(DaskError::InvalidValue {
                entity: "accelerogram",
                id: inp.name.clone(),
                field: format!("values[{idx}]"),
                reason: "non-finite acceleration sample".into(),
            });
        }
    }

    let effective_prov = match inp.source_kind {
        AccelerogramSourceKind::OfficialRecord | AccelerogramSourceKind::Measured => inp.provenance,
        AccelerogramSourceKind::SyntheticTest | AccelerogramSourceKind::Assumed => {
            if inp.provenance == InputProvenanceStatus::Unknown {
                InputProvenanceStatus::Unknown
            } else {
                InputProvenanceStatus::Assumed
            }
        }
        AccelerogramSourceKind::Unknown => InputProvenanceStatus::Unknown,
    };

    let dt = TimeS::new(inp.dt_s);
    let mut th = match inp.unit {
        AccelerationUnitTag::StandardGravityG => {
            // Validate unit conversion explicitly via cemp_dask::units::gravity_g_to_mps2 on sample check.
            for (idx, &v) in inp.values.iter().enumerate() {
                let si = gravity_g_to_mps2(v, &format!("{}[{}]", inp.name, idx))?;
                let _ = si;
            }
            AccelerationTimeHistory::from_uniform_g0(
                id,
                inp.name.clone(),
                dt,
                &inp.values,
                effective_prov,
                inp.source_reference.clone(),
            )
        }
        AccelerationUnitTag::MetersPerSecondSquared => AccelerationTimeHistory::from_uniform_mps2(
            id,
            inp.name.clone(),
            dt,
            &inp.values,
            effective_prov,
            inp.source_reference.clone(),
        ),
        AccelerationUnitTag::CentimetersPerSecondSquared => {
            let mps2: Vec<f64> = inp.values.iter().map(|v| v * 0.01).collect();
            let mut record = AccelerationTimeHistory::from_uniform_mps2(
                id,
                inp.name.clone(),
                dt,
                &mps2,
                effective_prov,
                inp.source_reference.clone(),
            )
            .map_err(|e| DaskError::InvalidValue {
                entity: "accelerogram",
                id: inp.name.clone(),
                field: "samples".into(),
                reason: e.to_string(),
            })?;
            record.source_unit = AccelerationUnitTag::CentimetersPerSecondSquared;
            Ok(record)
        }
    }
    .map_err(|e| DaskError::InvalidValue {
        entity: "accelerogram",
        id: inp.name.clone(),
        field: "samples".into(),
        reason: e.to_string(),
    })?;
    th.source_kind = inp.source_kind;

    if !matches!(
        inp.source_kind,
        AccelerogramSourceKind::OfficialRecord | AccelerogramSourceKind::Measured
    ) {
        diagnostics.push(DaskDiagnostic {
            code: "NON_OFFICIAL_ACCELEROGRAM".into(),
            severity: "warning".into(),
            entity_kind: Some(DaskEntityKind::Accelerogram),
            dask_id: Some(default_name.into()),
            message: format!(
                "{default_name} accelerogram has source_kind={:?}; cannot be used as official competition evidence",
                inp.source_kind
            ),
        });
    }

    // Check samples converted in SI accurately (zero unit confusion)
    let _pga_mps2: AccelerationMps2 = th.peak_ground_acceleration();
    provenance_records.push(PropertyProvenanceRecord {
        entity_type: "accelerogram".into(),
        entity_id: Some(id),
        property_name: format!("{default_name}_time_history"),
        status: effective_prov,
        critical: true,
        source_reference: inp.source_reference.clone(),
        note: Some(format!(
            "source_kind={:?}, source_unit={:?}, samples={}, duration_s={:.3}, pga_mps2={:.4}",
            inp.source_kind,
            inp.unit,
            th.samples.len(),
            th.duration().value(),
            th.peak_ground_acceleration().value()
        )),
    });

    Ok((th, inp.direction, inp.scale_factor))
}

/// Converts a DASK `g` acceleration vector to SI `m/s²` using [`STANDARD_GRAVITY_M_S2`].
pub fn convert_accelerogram_g_samples_to_mps2(values_g0: &[f64]) -> Result<Vec<f64>, DaskError> {
    let mut out = Vec::with_capacity(values_g0.len());
    for (idx, &v) in values_g0.iter().enumerate() {
        out.push(gravity_g_to_mps2(v, &format!("sample[{idx}]"))?.value());
    }
    Ok(out)
}
