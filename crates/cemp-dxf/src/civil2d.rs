//! CAD-X7: Civil / Structural 2D Drafting Workflows (`#85`–`#90`).
//!
//! Translates high-level civil/structural engineering 2D drafting requests
//! (`structural_grid_generate`, `structural_plan_elements_draft`,
//! `foundation_and_footing_plan_draft`, `section_elevation_and_detail_callouts`,
//! `rebar_annotation_and_bar_schedule`, `structural_sheet_compose`) into typed,
//! deterministic sequences of [`DxfMutationOp`]s plus analytically verified engineering
//! summaries (`grid_intersections_m`, `total_concrete_plan_area_m2`,
//! `total_footing_footprint_m2`, `EngineeringTable` rebar schedule, ISO sheet
//! `usable_drawing_area_bbox_m`).
//!
//! All coordinates and dimensions in requests/outputs are canonical SI meters (`m`)
//! unless explicitly suffixed (`_deg`, `_mm`, `_cm`, `_kg`, `_m2`).
//! Note: All outputs are 2D drafting representations (`WorkflowVerified`), not
//! structural design code compliance calculations.

use crate::cad_model::{DxfDimensionSubtype, DxfVertex2D};
use crate::error::DxfError;
use crate::mutation::{
    apply_dxf_batch, preview_dxf_batch, DxfAttdefSpec, DxfBatchApplyReport, DxfBatchApplyRequest,
    DxfBatchPreviewRequest, DxfBatchPreviewResponse, DxfMutationOp,
};
use crate::units::DxfDrawingUnits;
use cemp_units::{
    EngineeringTable, EngineeringUnit, QuantityValue, TableCell, TableCellValue, TableColumn,
    TableDataType, TableDefinition, TableRow,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::path::Path;

/// Standard metric reinforcing bar diameters allowed in ISO/TS500/Eurocode2 rebar schedules (mm).
pub const ALLOWED_REBAR_DIAMETERS_MM: [u16; 12] = [8, 10, 12, 14, 16, 18, 20, 22, 25, 28, 32, 40];

/// Default structural steel density in kg/m³.
pub const DEFAULT_STEEL_DENSITY_KG_M3: f64 = 7850.0;

fn default_origin_2d() -> [f64; 2] {
    [0.0, 0.0]
}

fn default_bubble_radius() -> f64 {
    0.45
}

fn default_grid_extension() -> f64 {
    2.5
}

fn default_bubble_ends() -> String {
    "both".to_string()
}

fn default_true() -> bool {
    true
}

fn default_text_height() -> f64 {
    0.25
}

fn default_hatch_pattern() -> String {
    "ANSI31".to_string()
}

fn default_hatch_scale() -> f64 {
    0.35
}

fn default_steel_density() -> f64 {
    DEFAULT_STEEL_DENSITY_KG_M3
}

fn default_rebar_dot_scale() -> f64 {
    1.5
}

fn default_sheet_size() -> String {
    "ISO_A1".to_string()
}

fn default_sheet_orientation() -> String {
    "landscape".to_string()
}

fn default_drawing_scale() -> f64 {
    50.0
}

fn default_direction_side() -> String {
    "left".to_string()
}

fn default_elevation_style() -> String {
    "section_triangle".to_string()
}

// =============================================================================
// #85 Structural Grid Generate
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridAxisSpec {
    pub label: String,
    pub offset_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuralGridGenerateRequest {
    #[serde(default = "default_origin_2d")]
    pub origin_m: [f64; 2],
    #[serde(default)]
    pub rotation_deg: f64,
    pub x_axes: Vec<GridAxisSpec>,
    pub y_axes: Vec<GridAxisSpec>,
    #[serde(default = "default_grid_extension")]
    pub extension_before_m: f64,
    #[serde(default = "default_grid_extension")]
    pub extension_after_m: f64,
    #[serde(default = "default_bubble_radius")]
    pub bubble_radius_m: f64,
    #[serde(default = "default_bubble_ends")]
    pub bubble_ends: String,
    #[serde(default = "default_true")]
    pub include_dimensions: bool,
    #[serde(default)]
    pub grid_layer: Option<String>,
    #[serde(default)]
    pub bubble_layer: Option<String>,
    #[serde(default)]
    pub dimension_layer: Option<String>,
}

// =============================================================================
// #86 Structural Plan Elements Draft
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanColumnSpec {
    pub id: String,
    pub center_m: [f64; 2],
    /// `"rect"` (default) or `"circle"`.
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub width_m: Option<f64>,
    #[serde(default)]
    pub depth_m: Option<f64>,
    #[serde(default)]
    pub diameter_m: Option<f64>,
    #[serde(default)]
    pub rotation_deg: f64,
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanShearWallSpec {
    pub id: String,
    pub start_m: [f64; 2],
    pub end_m: [f64; 2],
    pub thickness_m: f64,
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanBeamSpec {
    pub id: String,
    pub start_m: [f64; 2],
    pub end_m: [f64; 2],
    pub width_m: f64,
    #[serde(default)]
    pub height_cm: Option<f64>,
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSlabOpeningSpec {
    pub id: Option<String>,
    pub boundary_m: Vec<[f64; 2]>,
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSlabSpec {
    pub id: String,
    pub boundary_m: Vec<[f64; 2]>,
    #[serde(default)]
    pub thickness_cm: Option<f64>,
    #[serde(default)]
    pub label_point_m: Option<[f64; 2]>,
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuralPlanElementsDraftRequest {
    #[serde(default)]
    pub columns: Vec<PlanColumnSpec>,
    #[serde(default)]
    pub shear_walls: Vec<PlanShearWallSpec>,
    #[serde(default)]
    pub beams: Vec<PlanBeamSpec>,
    #[serde(default)]
    pub slabs: Vec<PlanSlabSpec>,
    #[serde(default)]
    pub slab_openings: Vec<PlanSlabOpeningSpec>,
    #[serde(default = "default_true")]
    pub trim_beams_at_supports: bool,
    #[serde(default = "default_true")]
    pub include_beam_centerlines: bool,
    #[serde(default = "default_true")]
    pub include_hatch: bool,
    #[serde(default = "default_hatch_pattern")]
    pub hatch_pattern: String,
    #[serde(default = "default_hatch_scale")]
    pub hatch_scale: f64,
    #[serde(default = "default_text_height")]
    pub tag_text_height_m: f64,
}

// =============================================================================
// #87 Foundation & Footing Plan Draft
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IsolatedFootingSpec {
    pub id: String,
    pub center_m: [f64; 2],
    pub footing_lx_m: f64,
    pub footing_ly_m: f64,
    #[serde(default)]
    pub footing_depth_cm: Option<f64>,
    #[serde(default)]
    pub pedestal_bx_m: Option<f64>,
    #[serde(default)]
    pub pedestal_hy_m: Option<f64>,
    #[serde(default)]
    pub blinding_offset_m: f64,
    #[serde(default)]
    pub rotation_deg: f64,
    #[serde(default)]
    pub include_dimensions: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StripFootingSpec {
    pub id: String,
    pub start_m: [f64; 2],
    pub end_m: [f64; 2],
    pub web_width_m: f64,
    pub base_width_m: f64,
    #[serde(default)]
    pub blinding_offset_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileCapSpec {
    pub id: String,
    pub boundary_m: Vec<[f64; 2]>,
    pub pile_centers_m: Vec<[f64; 2]>,
    pub pile_diameter_m: f64,
    #[serde(default)]
    pub blinding_offset_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundationAndFootingPlanDraftRequest {
    #[serde(default)]
    pub isolated_footings: Vec<IsolatedFootingSpec>,
    #[serde(default)]
    pub strip_footings: Vec<StripFootingSpec>,
    #[serde(default)]
    pub pile_caps: Vec<PileCapSpec>,
    #[serde(default = "default_text_height")]
    pub tag_text_height_m: f64,
}

// =============================================================================
// #88 Section, Elevation & Detail Callouts
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionCutSpec {
    pub section_label: String,
    pub sheet_ref: String,
    pub start_m: [f64; 2],
    pub end_m: [f64; 2],
    /// `"left"` or `"right"` looking along `start_m -> end_m`.
    #[serde(default = "default_direction_side")]
    pub view_direction: String,
    #[serde(default = "default_bubble_radius")]
    pub bubble_radius_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ElevationMarkerSpec {
    pub point_m: [f64; 2],
    pub elevation_value_m: f64,
    /// `"plan_circle"` or `"section_triangle"` (default).
    #[serde(default = "default_elevation_style")]
    pub marker_style: String,
    #[serde(default)]
    pub label_prefix: Option<String>,
    #[serde(default = "default_text_height")]
    pub text_height_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DetailCalloutSpec {
    pub detail_id: String,
    pub sheet_ref: String,
    pub center_m: [f64; 2],
    pub radius_m: f64,
    pub bubble_point_m: [f64; 2],
    #[serde(default = "default_bubble_radius")]
    pub bubble_radius_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NorthArrowSpec {
    pub origin_m: [f64; 2],
    pub radius_m: f64,
    #[serde(default)]
    pub north_angle_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionElevationAndDetailCalloutsRequest {
    #[serde(default)]
    pub section_cuts: Vec<SectionCutSpec>,
    #[serde(default)]
    pub elevation_markers: Vec<ElevationMarkerSpec>,
    #[serde(default)]
    pub detail_callouts: Vec<DetailCalloutSpec>,
    #[serde(default)]
    pub north_arrow: Option<NorthArrowSpec>,
    #[serde(default)]
    pub symbol_layer: Option<String>,
}

// =============================================================================
// #89 Rebar Annotation & Bar Schedule
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RebarItemSpec {
    pub bar_mark: String,
    /// `"longitudinal"` (default), `"stirrup"`, or `"section_dot"`.
    #[serde(default)]
    pub bar_kind: Option<String>,
    pub diameter_mm: u16,
    pub count: usize,
    #[serde(default)]
    pub spacing_cm: Option<f64>,
    /// Polyline geometry points in model meters (for longitudinal or section_dot centers).
    #[serde(default)]
    pub geometry_points_m: Vec<[f64; 2]>,
    /// Closed rectangle dimensions `[width_m, height_m]` around `geometry_points_m[0]` when `bar_kind == "stirrup"`.
    #[serde(default)]
    pub stirrup_box_m: Option<[f64; 2]>,
    #[serde(default)]
    pub hook_length_m: f64,
    /// Explicit single-bar cutting length (m); if omitted, computed from `geometry_points_m` / `stirrup_box_m` + 2 * `hook_length_m`.
    #[serde(default)]
    pub cutting_length_m: Option<f64>,
    #[serde(default)]
    pub callout_point_m: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RebarAnnotationAndBarScheduleRequest {
    pub items: Vec<RebarItemSpec>,
    pub table_insertion_point_m: [f64; 2],
    #[serde(default)]
    pub table_title: Option<String>,
    #[serde(default = "default_steel_density")]
    pub steel_density_kg_m3: f64,
    #[serde(default = "default_text_height")]
    pub text_height_m: f64,
    #[serde(default = "default_rebar_dot_scale")]
    pub section_dot_visual_scale: f64,
}

// =============================================================================
// #90 Structural Sheet Compose
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetRevisionEntry {
    pub rev: String,
    pub date: String,
    pub description: String,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuralSheetComposeRequest {
    #[serde(default)]
    pub origin_m: [f64; 2],
    /// `"ISO_A0"`, `"ISO_A1"` (default), `"ISO_A2"`, `"ISO_A3"`, `"ISO_A4"`.
    #[serde(default = "default_sheet_size")]
    pub sheet_size: String,
    /// `"landscape"` (default) or `"portrait"`.
    #[serde(default = "default_sheet_orientation")]
    pub orientation: String,
    /// Model-space drawing scale denominator (e.g. `50.0` for 1:50 -> ISO_A1 841mm = 42.05m).
    #[serde(default = "default_drawing_scale")]
    pub drawing_scale: f64,
    /// Required attributes map; must include non-empty `PROJECT_NAME`, `SHEET_NO`, `SHEET_TITLE`, `SCALE`.
    pub titleblock_attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub revisions: Vec<SheetRevisionEntry>,
    #[serde(default)]
    pub general_notes: Vec<String>,
    #[serde(default = "default_true")]
    pub bootstrap_standard_layers: bool,
    #[serde(default = "default_true")]
    pub include_layer_legend: bool,
    #[serde(default)]
    pub sheet_layer: Option<String>,
}

// =============================================================================
// Top-level Request / Compiled Plan / Preview / Apply DTOs
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "workflow", rename_all = "snake_case", deny_unknown_fields)]
pub enum Civil2dWorkflowRequest {
    StructuralGridGenerate(StructuralGridGenerateRequest),
    StructuralPlanElementsDraft(StructuralPlanElementsDraftRequest),
    FoundationAndFootingPlanDraft(FoundationAndFootingPlanDraftRequest),
    SectionElevationAndDetailCallouts(SectionElevationAndDetailCalloutsRequest),
    RebarAnnotationAndBarSchedule(RebarAnnotationAndBarScheduleRequest),
    StructuralSheetCompose(StructuralSheetComposeRequest),
}

impl Civil2dWorkflowRequest {
    pub fn workflow_name(&self) -> &'static str {
        match self {
            Self::StructuralGridGenerate(_) => "structural_grid_generate",
            Self::StructuralPlanElementsDraft(_) => "structural_plan_elements_draft",
            Self::FoundationAndFootingPlanDraft(_) => "foundation_and_footing_plan_draft",
            Self::SectionElevationAndDetailCallouts(_) => "section_elevation_and_detail_callouts",
            Self::RebarAnnotationAndBarSchedule(_) => "rebar_annotation_and_bar_schedule",
            Self::StructuralSheetCompose(_) => "structural_sheet_compose",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "workflow", rename_all = "snake_case")]
pub enum Civil2dAnalyticalSummary {
    StructuralGrid {
        grid_intersections_m: BTreeMap<String, [f64; 2]>,
        x_total_span_m: f64,
        y_total_span_m: f64,
        x_bays_m: Vec<f64>,
        y_bays_m: Vec<f64>,
        grid_line_handles: Vec<String>,
        bubble_insert_handles: Vec<String>,
        dimension_handles: Vec<String>,
    },
    StructuralPlan {
        total_concrete_plan_area_m2: f64,
        trimmed_beam_count: usize,
        created_column_handles: Vec<String>,
        created_wall_handles: Vec<String>,
        created_beam_handles: Vec<String>,
        created_slab_handles: Vec<String>,
        created_annotation_handles: Vec<String>,
    },
    FoundationPlan {
        total_footing_footprint_m2: f64,
        total_blinding_footprint_m2: f64,
        created_footing_handles: Vec<String>,
        created_blinding_handles: Vec<String>,
        created_pile_handles: Vec<String>,
        created_annotation_handles: Vec<String>,
    },
    SectionElevationCallouts {
        formatted_elevations: Vec<String>,
        created_section_cut_handles: Vec<String>,
        created_elevation_marker_handles: Vec<String>,
        created_detail_callout_handles: Vec<String>,
        created_north_arrow_handle: Option<String>,
    },
    RebarSchedule {
        total_length_by_diameter_m: BTreeMap<u16, f64>,
        total_mass_by_diameter_kg: BTreeMap<u16, f64>,
        grand_total_steel_mass_kg: f64,
        bar_schedule_table: EngineeringTable,
        created_rebar_handles: Vec<String>,
        created_callout_handles: Vec<String>,
        created_table_handles: Vec<String>,
    },
    StructuralSheet {
        sheet_size: String,
        sheet_width_m: f64,
        sheet_height_m: f64,
        usable_drawing_area_bbox_m: [f64; 4],
        titleblock_bbox_m: [f64; 4],
        bootstrapped_layers: Vec<String>,
        frame_handles: Vec<String>,
        titleblock_insert_handle: Option<String>,
        revision_table_handle: Option<String>,
        notes_mtext_handles: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Civil2dHandleRole {
    NoHandle,
    GridLine,
    BubbleInsert,
    GridDimension,
    PlanColumn,
    PlanWall,
    PlanBeam,
    PlanSlab,
    PlanAnnotation,
    FoundationFooting,
    FoundationBlinding,
    FoundationPile,
    FoundationAnnotation,
    CalloutSectionCut,
    CalloutElevation,
    CalloutDetail,
    CalloutNorthArrow,
    RebarEntity,
    RebarCallout,
    RebarTableTail,
    SheetFrame,
    SheetTitleblockInsert,
    SheetRevisionTable,
    SheetNotesText,
}

#[derive(Debug, Clone)]
pub struct Civil2dCompiledOp {
    pub op: DxfMutationOp,
    pub autocad_supported: bool,
    pub handle_role: Civil2dHandleRole,
}

#[derive(Debug, Clone)]
pub struct CompiledCivil2dPlan {
    pub workflow_name: &'static str,
    pub compiled_ops: Vec<Civil2dCompiledOp>,
    pub analytical_summary: Civil2dAnalyticalSummary,
}

impl CompiledCivil2dPlan {
    pub fn dxf_operations(&self) -> Vec<DxfMutationOp> {
        self.compiled_ops.iter().map(|c| c.op.clone()).collect()
    }

    pub fn autocad_operations(&self) -> Vec<DxfMutationOp> {
        self.compiled_ops
            .iter()
            .filter(|c| c.autocad_supported)
            .map(|c| c.op.clone())
            .collect()
    }

    /// Maps backend-returned `created_handles` into role-specific handle vectors on
    /// `analytical_summary` deterministically for both DXF and AutoCAD 2027.
    pub fn assign_handles(&mut self, created_handles: &[String], autocad_backend: bool) {
        let single_roles: Vec<Civil2dHandleRole> = self
            .compiled_ops
            .iter()
            .filter(|c| !autocad_backend || c.autocad_supported)
            .filter(|c| c.handle_role != Civil2dHandleRole::NoHandle)
            .map(|c| c.handle_role)
            .collect();

        let mut cursor = 0usize;
        let has_tail_table = single_roles
            .last()
            .is_some_and(|r| *r == Civil2dHandleRole::RebarTableTail);
        let single_limit = if has_tail_table {
            single_roles.len().saturating_sub(1)
        } else {
            single_roles.len()
        };

        for role in &single_roles[..single_limit] {
            let Some(h) = created_handles.get(cursor).cloned() else {
                break;
            };
            cursor += 1;
            push_handle_to_role(&mut self.analytical_summary, *role, h);
        }
        if has_tail_table && cursor < created_handles.len() {
            for h in &created_handles[cursor..] {
                push_handle_to_role(
                    &mut self.analytical_summary,
                    Civil2dHandleRole::RebarTableTail,
                    h.clone(),
                );
            }
        }
    }
}

fn push_handle_to_role(
    summary: &mut Civil2dAnalyticalSummary,
    role: Civil2dHandleRole,
    handle: String,
) {
    match (summary, role) {
        (
            Civil2dAnalyticalSummary::StructuralGrid {
                grid_line_handles, ..
            },
            Civil2dHandleRole::GridLine,
        ) => {
            grid_line_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralGrid {
                bubble_insert_handles,
                ..
            },
            Civil2dHandleRole::BubbleInsert,
        ) => {
            bubble_insert_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralGrid {
                dimension_handles, ..
            },
            Civil2dHandleRole::GridDimension,
        ) => {
            dimension_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralPlan {
                created_column_handles,
                ..
            },
            Civil2dHandleRole::PlanColumn,
        ) => {
            created_column_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralPlan {
                created_wall_handles,
                ..
            },
            Civil2dHandleRole::PlanWall,
        ) => {
            created_wall_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralPlan {
                created_beam_handles,
                ..
            },
            Civil2dHandleRole::PlanBeam,
        ) => {
            created_beam_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralPlan {
                created_slab_handles,
                ..
            },
            Civil2dHandleRole::PlanSlab,
        ) => {
            created_slab_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralPlan {
                created_annotation_handles,
                ..
            },
            Civil2dHandleRole::PlanAnnotation,
        ) => {
            created_annotation_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::FoundationPlan {
                created_footing_handles,
                ..
            },
            Civil2dHandleRole::FoundationFooting,
        ) => {
            created_footing_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::FoundationPlan {
                created_blinding_handles,
                ..
            },
            Civil2dHandleRole::FoundationBlinding,
        ) => {
            created_blinding_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::FoundationPlan {
                created_pile_handles,
                ..
            },
            Civil2dHandleRole::FoundationPile,
        ) => {
            created_pile_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::FoundationPlan {
                created_annotation_handles,
                ..
            },
            Civil2dHandleRole::FoundationAnnotation,
        ) => {
            created_annotation_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::SectionElevationCallouts {
                created_section_cut_handles,
                ..
            },
            Civil2dHandleRole::CalloutSectionCut,
        ) => {
            created_section_cut_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::SectionElevationCallouts {
                created_elevation_marker_handles,
                ..
            },
            Civil2dHandleRole::CalloutElevation,
        ) => {
            created_elevation_marker_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::SectionElevationCallouts {
                created_detail_callout_handles,
                ..
            },
            Civil2dHandleRole::CalloutDetail,
        ) => {
            created_detail_callout_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::SectionElevationCallouts {
                created_north_arrow_handle,
                ..
            },
            Civil2dHandleRole::CalloutNorthArrow,
        ) => {
            if created_north_arrow_handle.is_none() {
                *created_north_arrow_handle = Some(handle);
            }
        }
        (
            Civil2dAnalyticalSummary::RebarSchedule {
                created_rebar_handles,
                ..
            },
            Civil2dHandleRole::RebarEntity,
        ) => {
            created_rebar_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::RebarSchedule {
                created_callout_handles,
                ..
            },
            Civil2dHandleRole::RebarCallout,
        ) => {
            created_callout_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::RebarSchedule {
                created_table_handles,
                ..
            },
            Civil2dHandleRole::RebarTableTail,
        ) => {
            created_table_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralSheet { frame_handles, .. },
            Civil2dHandleRole::SheetFrame,
        ) => {
            frame_handles.push(handle);
        }
        (
            Civil2dAnalyticalSummary::StructuralSheet {
                titleblock_insert_handle,
                ..
            },
            Civil2dHandleRole::SheetTitleblockInsert,
        ) => {
            if titleblock_insert_handle.is_none() {
                *titleblock_insert_handle = Some(handle);
            }
        }
        (
            Civil2dAnalyticalSummary::StructuralSheet {
                revision_table_handle,
                ..
            },
            Civil2dHandleRole::SheetRevisionTable,
        ) => {
            if revision_table_handle.is_none() {
                *revision_table_handle = Some(handle);
            }
        }
        (
            Civil2dAnalyticalSummary::StructuralSheet {
                notes_mtext_handles,
                ..
            },
            Civil2dHandleRole::SheetNotesText,
        ) => {
            notes_mtext_handles.push(handle);
        }
        _ => {}
    }
}

/// Preview request wrapper for headless DXF Civil2D workflows (`#85`–`#90`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCivil2dPreviewRequest {
    #[serde(default)]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub chunk_size: Option<usize>,
    pub request: Civil2dWorkflowRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCivil2dPreviewResponse {
    pub workflow: String,
    pub verification_level: String,
    pub batch_preview: DxfBatchPreviewResponse,
    pub analytical_summary: Civil2dAnalyticalSummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCivil2dApplyRequest {
    #[serde(default)]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub chunk_size: Option<usize>,
    pub expected_source_fingerprint: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[serde(default)]
    pub output_path: Option<String>,
    pub request: Civil2dWorkflowRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCivil2dApplyReport {
    pub workflow: String,
    pub verification_level: String,
    pub readback_verified: bool,
    pub batch_report: DxfBatchApplyReport,
    pub analytical_summary: Civil2dAnalyticalSummary,
}

// =============================================================================
// Public Facade
// =============================================================================

pub fn compile_civil2d_workflow(
    request: &Civil2dWorkflowRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    match request {
        Civil2dWorkflowRequest::StructuralGridGenerate(r) => compile_structural_grid(r),
        Civil2dWorkflowRequest::StructuralPlanElementsDraft(r) => compile_structural_plan(r),
        Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(r) => compile_foundation_plan(r),
        Civil2dWorkflowRequest::SectionElevationAndDetailCallouts(r) => compile_callouts(r),
        Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(r) => compile_rebar_schedule(r),
        Civil2dWorkflowRequest::StructuralSheetCompose(r) => compile_structural_sheet(r),
    }
}

pub fn preview_dxf_civil2d(
    input_path: impl AsRef<Path>,
    req: &DxfCivil2dPreviewRequest,
) -> Result<DxfCivil2dPreviewResponse, DxfError> {
    let plan = compile_civil2d_workflow(&req.request)?;
    let batch_req = DxfBatchPreviewRequest {
        unit_override: req.unit_override,
        project_id: req.project_id.clone(),
        project_revision: req.project_revision,
        chunk_size: req.chunk_size,
        operations: plan.dxf_operations(),
    };
    let batch_preview = preview_dxf_batch(input_path, &batch_req)?;
    Ok(DxfCivil2dPreviewResponse {
        workflow: plan.workflow_name.to_string(),
        verification_level:
            "WorkflowVerified (2D drafting only; not structural design verification)".to_string(),
        batch_preview,
        analytical_summary: plan.analytical_summary,
    })
}

pub fn apply_dxf_civil2d(
    input_path: impl AsRef<Path>,
    workspace: Option<&Path>,
    req: &DxfCivil2dApplyRequest,
) -> Result<DxfCivil2dApplyReport, DxfError> {
    let mut plan = compile_civil2d_workflow(&req.request)?;
    let batch_req = DxfBatchApplyRequest {
        unit_override: req.unit_override,
        project_id: req.project_id.clone(),
        project_revision: req.project_revision,
        chunk_size: req.chunk_size,
        expected_source_fingerprint: req.expected_source_fingerprint.clone(),
        preview_token: req.preview_token.clone(),
        approved: req.approved,
        approval_reference: req.approval_reference.clone(),
        output_path: req.output_path.clone(),
        fail_on_chunk_index: None,
        operations: plan.dxf_operations(),
    };
    let batch_report = apply_dxf_batch(input_path, workspace, &batch_req)?;
    plan.assign_handles(&batch_report.created_handles, false);
    Ok(DxfCivil2dApplyReport {
        workflow: plan.workflow_name.to_string(),
        verification_level:
            "WorkflowVerified (2D drafting only; not structural design verification)".to_string(),
        readback_verified: batch_report.readback_verified,
        batch_report,
        analytical_summary: plan.analytical_summary,
    })
}

// =============================================================================
// Shared Geometry & Emission Helpers
// =============================================================================

#[derive(Clone, Copy)]
struct Transform2D {
    origin: [f64; 2],
    cos_a: f64,
    sin_a: f64,
}

impl Transform2D {
    fn from_origin_deg(origin: [f64; 2], rotation_deg: f64) -> Result<Self, DxfError> {
        ensure_finite_pt2(origin, "origin_m")?;
        if !rotation_deg.is_finite() {
            return Err(DxfError::MutationError(
                "rotation_deg must be finite".into(),
            ));
        }
        let rad = rotation_deg.to_radians();
        Ok(Self {
            origin,
            cos_a: rad.cos(),
            sin_a: rad.sin(),
        })
    }

    fn pt3(&self, lx: f64, ly: f64) -> [f64; 3] {
        [
            self.origin[0] + lx * self.cos_a - ly * self.sin_a,
            self.origin[1] + lx * self.sin_a + ly * self.cos_a,
            0.0,
        ]
    }

    fn pt2(&self, lx: f64, ly: f64) -> [f64; 2] {
        let p = self.pt3(lx, ly);
        [p[0], p[1]]
    }
}

fn ensure_finite(v: f64, name: &str) -> Result<f64, DxfError> {
    if !v.is_finite() {
        return Err(DxfError::MutationError(format!("{name} must be finite")));
    }
    Ok(v)
}

fn ensure_pos(v: f64, name: &str) -> Result<f64, DxfError> {
    if !v.is_finite() || v <= 0.0 {
        return Err(DxfError::MutationError(format!(
            "{name} must be finite and > 0 (got {v})"
        )));
    }
    Ok(v)
}

fn ensure_non_neg(v: f64, name: &str) -> Result<f64, DxfError> {
    if !v.is_finite() || v < 0.0 {
        return Err(DxfError::MutationError(format!(
            "{name} must be finite and >= 0 (got {v})"
        )));
    }
    Ok(v)
}

fn ensure_finite_pt2(pt: [f64; 2], name: &str) -> Result<(), DxfError> {
    if !pt[0].is_finite() || !pt[1].is_finite() {
        return Err(DxfError::MutationError(format!(
            "{name} coordinates must be finite"
        )));
    }
    Ok(())
}

fn push_layer(
    ops: &mut Vec<Civil2dCompiledOp>,
    name: &str,
    color_index: i16,
    linetype: Option<&str>,
) {
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateLayer {
            name: name.to_string(),
            color_index: Some(color_index),
            linetype: linetype.map(ToString::to_string),
            lineweight: None,
            is_frozen: false,
            is_locked: false,
            is_on: true,
        },
        autocad_supported: true,
        handle_role: Civil2dHandleRole::NoHandle,
    });
}

fn push_linetypes(ops: &mut Vec<Civil2dCompiledOp>, linetypes: &[&str]) {
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::LinetypeLoadAndList {
            linetypes_to_load: linetypes.iter().map(|s| s.to_string()).collect(),
            source_lin_file: None,
            list_only: Some(false),
        },
        autocad_supported: false,
        handle_role: Civil2dHandleRole::NoHandle,
    });
}

fn push_line(
    ops: &mut Vec<Civil2dCompiledOp>,
    role: Civil2dHandleRole,
    start_m: [f64; 3],
    end_m: [f64; 3],
    layer: &str,
    color_index: Option<i16>,
) {
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateLine {
            start_m,
            end_m,
            layer: layer.to_string(),
            color_index,
        },
        autocad_supported: true,
        handle_role: role,
    });
}

fn push_circle(
    ops: &mut Vec<Civil2dCompiledOp>,
    role: Civil2dHandleRole,
    center_m: [f64; 3],
    radius_m: f64,
    layer: &str,
    color_index: Option<i16>,
) {
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateCircle {
            center_m,
            radius_m,
            layer: layer.to_string(),
            color_index,
        },
        autocad_supported: true,
        handle_role: role,
    });
}

fn push_lwpolyline(
    ops: &mut Vec<Civil2dCompiledOp>,
    role: Civil2dHandleRole,
    pts: &[[f64; 2]],
    is_closed: bool,
    layer: &str,
    color_index: Option<i16>,
) {
    let vertices = pts
        .iter()
        .map(|p| DxfVertex2D {
            x_m: p[0],
            y_m: p[1],
            bulge: 0.0,
        })
        .collect();
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateLwPolyline {
            vertices,
            is_closed,
            layer: layer.to_string(),
            elevation_m: 0.0,
            color_index,
        },
        autocad_supported: true,
        handle_role: role,
    });
}

#[allow(clippy::too_many_arguments)]
fn push_text(
    ops: &mut Vec<Civil2dCompiledOp>,
    role: Civil2dHandleRole,
    value: String,
    location_m: [f64; 3],
    height_m: f64,
    rotation_deg: f64,
    layer: &str,
    color_index: Option<i16>,
) {
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateText {
            value,
            location_m,
            height_m,
            rotation_deg,
            layer: layer.to_string(),
            style: None,
            color_index,
        },
        autocad_supported: true,
        handle_role: role,
    });
}

fn rotated_rect_pts(center: [f64; 2], width: f64, height: f64, rot_deg: f64) -> [[f64; 2]; 4] {
    let tf = Transform2D {
        origin: center,
        cos_a: rot_deg.to_radians().cos(),
        sin_a: rot_deg.to_radians().sin(),
    };
    let hx = 0.5 * width;
    let hy = 0.5 * height;
    [
        tf.pt2(-hx, -hy),
        tf.pt2(hx, -hy),
        tf.pt2(hx, hy),
        tf.pt2(-hx, hy),
    ]
}

fn polygon_area_signed_2d(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

fn polygon_centroid_2d(pts: &[[f64; 2]]) -> [f64; 2] {
    let n = pts.len().max(1) as f64;
    let sx: f64 = pts.iter().map(|p| p[0]).sum();
    let sy: f64 = pts.iter().map(|p| p[1]).sum();
    [sx / n, sy / n]
}

#[allow(clippy::too_many_arguments)]
fn push_45deg_hatch_lines_in_rect(
    ops: &mut Vec<Civil2dCompiledOp>,
    role: Civil2dHandleRole,
    center: [f64; 2],
    width: f64,
    height: f64,
    rot_deg: f64,
    spacing: f64,
    layer: &str,
    color_index: Option<i16>,
) {
    let tf = Transform2D {
        origin: center,
        cos_a: rot_deg.to_radians().cos(),
        sin_a: rot_deg.to_radians().sin(),
    };
    let hx = 0.5 * width;
    let hy = 0.5 * height;
    let step = spacing.max((width.min(height)) / 4.0).clamp(0.04, 0.25);
    // Line equation in local frame: x - y = c  =>  y = x - c, c in (-hx - hy .. hx + hy)
    let min_c = -hx - hy + step;
    let max_c = hx + hy - step;
    let mut c = min_c;
    let mut count = 0usize;
    while c <= max_c + 1e-9 && count < 12 {
        let x0 = (-hx).max(-hy + c);
        let x1 = hx.min(hy + c);
        if x1 - x0 > 1e-4 {
            let y0 = x0 - c;
            let y1 = x1 - c;
            push_line(
                ops,
                role,
                tf.pt3(x0, y0),
                tf.pt3(x1, y1),
                layer,
                color_index,
            );
            count += 1;
        }
        c += step;
    }
}

fn clip_beam_against_oriented_box(
    ray_start: [f64; 2],
    ray_dir: [f64; 2],
    box_center: [f64; 2],
    box_ux: [f64; 2],
    half_x: f64,
    half_y: f64,
) -> Option<(f64, f64)> {
    let box_uy = [-box_ux[1], box_ux[0]];
    let d0 = [ray_start[0] - box_center[0], ray_start[1] - box_center[1]];
    let p_x = d0[0] * box_ux[0] + d0[1] * box_ux[1];
    let p_y = d0[0] * box_uy[0] + d0[1] * box_uy[1];
    let v_x = ray_dir[0] * box_ux[0] + ray_dir[1] * box_ux[1];
    let v_y = ray_dir[0] * box_uy[0] + ray_dir[1] * box_uy[1];

    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for (p, v, h) in [(p_x, v_x, half_x), (p_y, v_y, half_y)] {
        if v.abs() <= 1e-12 {
            if p.abs() > h + 1e-9 {
                return None;
            }
        } else {
            let mut t1 = (-h - p) / v;
            let mut t2 = (h - p) / v;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max + 1e-9 {
                return None;
            }
        }
    }
    Some((t_min, t_max))
}

fn clip_beam_against_circle(
    ray_start: [f64; 2],
    ray_dir: [f64; 2],
    center: [f64; 2],
    radius: f64,
) -> Option<(f64, f64)> {
    let dx = ray_start[0] - center[0];
    let dy = ray_start[1] - center[1];
    let b = dx * ray_dir[0] + dy * ray_dir[1];
    let c = dx * dx + dy * dy - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    Some((-b - root, -b + root))
}

/// Formats metric elevation consistently (`±0.00`, `+3.50`, `-1.80`).
pub fn format_elevation_string(elevation_value_m: f64) -> String {
    if elevation_value_m.abs() < 0.005 {
        "±0.00".to_string()
    } else if elevation_value_m > 0.0 {
        format!("+{:.2}", elevation_value_m)
    } else {
        format!("{:.2}", elevation_value_m)
    }
}

// =============================================================================
// #85 Compiler: Structural Grid
// =============================================================================

fn validate_axes(
    axes: &[GridAxisSpec],
    name: &str,
) -> Result<(Vec<GridAxisSpec>, Vec<f64>), DxfError> {
    if axes.is_empty() {
        return Err(DxfError::MutationError(format!("{name} must not be empty")));
    }
    let mut seen = BTreeSet::new();
    let mut sorted = axes.to_vec();
    for a in &sorted {
        if a.label.trim().is_empty() {
            return Err(DxfError::MutationError(format!(
                "{name} contains an empty axis label"
            )));
        }
        ensure_finite(a.offset_m, &format!("{name}[{}].offset_m", a.label))?;
        let key = a.label.trim().to_ascii_uppercase();
        if !seen.insert(key) {
            return Err(DxfError::MutationError(format!(
                "{name} contains duplicate axis label '{}'",
                a.label
            )));
        }
    }
    sorted.sort_by(|a, b| a.offset_m.total_cmp(&b.offset_m));
    let mut bays = Vec::with_capacity(sorted.len().saturating_sub(1));
    for w in sorted.windows(2) {
        let bay = w[1].offset_m - w[0].offset_m;
        if bay < 0.10 - 1e-9 {
            return Err(DxfError::MutationError(format!(
                "{name} consecutive axes '{}' and '{}' must be separated by at least 0.10 m (got {bay:.4} m)",
                w[0].label, w[1].label
            )));
        }
        bays.push(bay);
    }
    Ok((sorted, bays))
}

fn compile_structural_grid(
    req: &StructuralGridGenerateRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    let tf = Transform2D::from_origin_deg(req.origin_m, req.rotation_deg)?;
    let ext_before = ensure_pos(req.extension_before_m, "extension_before_m")?;
    let ext_after = ensure_pos(req.extension_after_m, "extension_after_m")?;
    let bubble_r = ensure_pos(req.bubble_radius_m, "bubble_radius_m")?;
    let ends = req.bubble_ends.trim().to_ascii_lowercase();
    if ends != "start" && ends != "both" {
        return Err(DxfError::MutationError(format!(
            "bubble_ends must be 'start' or 'both', got '{}'",
            req.bubble_ends
        )));
    }

    let (x_axes, x_bays_m) = validate_axes(&req.x_axes, "x_axes")?;
    let (y_axes, y_bays_m) = validate_axes(&req.y_axes, "y_axes")?;

    let x_min = x_axes.first().unwrap().offset_m;
    let x_max = x_axes.last().unwrap().offset_m;
    let y_min = y_axes.first().unwrap().offset_m;
    let y_max = y_axes.last().unwrap().offset_m;
    let x_total_span_m = x_max - x_min;
    let y_total_span_m = y_max - y_min;

    let x_bay_sum: f64 = x_bays_m.iter().sum();
    let y_bay_sum: f64 = y_bays_m.iter().sum();
    if (x_bay_sum - x_total_span_m).abs() > 1e-9 || (y_bay_sum - y_total_span_m).abs() > 1e-9 {
        return Err(DxfError::MutationError(
            "Grid bay sum mismatch against overall span".into(),
        ));
    }

    let grid_layer = req
        .grid_layer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("S-GRID");
    let bubble_layer = req
        .bubble_layer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("S-GRID-IDEN");
    let dim_layer = req
        .dimension_layer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("S-GRID-DIMS");

    let mut ops = Vec::new();
    push_linetypes(&mut ops, &["CENTER"]);
    push_layer(&mut ops, grid_layer, 8, Some("CENTER"));
    push_layer(&mut ops, bubble_layer, 1, None);
    push_layer(&mut ops, dim_layer, 3, None);

    // Define grid-bubble block with normalized radius r = 1.0 scaled at insertion
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::BlockDefine {
            block_name: "S-GRID-BUBBLE".to_string(),
            base_point_m: Some([0.0, 0.0, 0.0]),
            source_handles: None,
            inline_entities: Some(vec![DxfMutationOp::CreateCircle {
                center_m: [0.0, 0.0, 0.0],
                radius_m: 1.0,
                layer: "0".to_string(),
                color_index: None,
            }]),
            attribute_definitions: Some(vec![DxfAttdefSpec {
                tag: "AXIS_ID".to_string(),
                prompt: "Grid axis label".to_string(),
                default_value: "A".to_string(),
                position_m: [-0.35, -0.30, 0.0],
                height_m: 0.70,
                is_constant: Some(false),
                is_preset: Some(false),
                layer: Some("0".to_string()),
            }]),
            source_entity_disposition: None,
            overwrite_existing: Some(true),
        },
        autocad_supported: false,
        handle_role: Civil2dHandleRole::NoHandle,
    });

    let line_y_start = y_min - ext_before;
    let line_y_end = y_max + ext_after;
    let line_x_start = x_min - ext_before;
    let line_x_end = x_max + ext_after;

    // Vertical grid lines (X-axes) + bubbles
    for xa in &x_axes {
        push_line(
            &mut ops,
            Civil2dHandleRole::GridLine,
            tf.pt3(xa.offset_m, line_y_start),
            tf.pt3(xa.offset_m, line_y_end),
            grid_layer,
            None,
        );
        let b_start = tf.pt3(xa.offset_m, line_y_start - bubble_r);
        let mut attrs = BTreeMap::new();
        attrs.insert("AXIS_ID".to_string(), xa.label.clone());
        ops.push(Civil2dCompiledOp {
            op: DxfMutationOp::InsertBlock {
                block_name: "S-GRID-BUBBLE".to_string(),
                insertion_point_m: b_start,
                scale: [bubble_r, bubble_r, 1.0],
                rotation_deg: req.rotation_deg,
                layer: bubble_layer.to_string(),
                attributes: attrs.clone(),
            },
            autocad_supported: true,
            handle_role: Civil2dHandleRole::BubbleInsert,
        });
        if ends == "both" {
            let b_end = tf.pt3(xa.offset_m, line_y_end + bubble_r);
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::InsertBlock {
                    block_name: "S-GRID-BUBBLE".to_string(),
                    insertion_point_m: b_end,
                    scale: [bubble_r, bubble_r, 1.0],
                    rotation_deg: req.rotation_deg,
                    layer: bubble_layer.to_string(),
                    attributes: attrs,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::BubbleInsert,
            });
        }
    }

    // Horizontal grid lines (Y-axes) + bubbles
    for ya in &y_axes {
        push_line(
            &mut ops,
            Civil2dHandleRole::GridLine,
            tf.pt3(line_x_start, ya.offset_m),
            tf.pt3(line_x_end, ya.offset_m),
            grid_layer,
            None,
        );
        let b_start = tf.pt3(line_x_start - bubble_r, ya.offset_m);
        let mut attrs = BTreeMap::new();
        attrs.insert("AXIS_ID".to_string(), ya.label.clone());
        ops.push(Civil2dCompiledOp {
            op: DxfMutationOp::InsertBlock {
                block_name: "S-GRID-BUBBLE".to_string(),
                insertion_point_m: b_start,
                scale: [bubble_r, bubble_r, 1.0],
                rotation_deg: req.rotation_deg,
                layer: bubble_layer.to_string(),
                attributes: attrs.clone(),
            },
            autocad_supported: true,
            handle_role: Civil2dHandleRole::BubbleInsert,
        });
        if ends == "both" {
            let b_end = tf.pt3(line_x_end + bubble_r, ya.offset_m);
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::InsertBlock {
                    block_name: "S-GRID-BUBBLE".to_string(),
                    insertion_point_m: b_end,
                    scale: [bubble_r, bubble_r, 1.0],
                    rotation_deg: req.rotation_deg,
                    layer: bubble_layer.to_string(),
                    attributes: attrs,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::BubbleInsert,
            });
        }
    }

    // 2-tier dimensions along bottom X and left Y outside bubbles
    if req.include_dimensions {
        let dim_y_bay = line_y_start - 2.6 * bubble_r;
        let dim_y_all = line_y_start - 4.2 * bubble_r;
        for w in x_axes.windows(2) {
            let mid_x = 0.5 * (w[0].offset_m + w[1].offset_m);
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: tf.pt3(w[0].offset_m, line_y_start),
                    point2_m: tf.pt3(w[1].offset_m, line_y_start),
                    text_mid_point_m: tf.pt3(mid_x, dim_y_bay),
                    layer: dim_layer.to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::GridDimension,
            });
        }
        if x_axes.len() >= 2 {
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: tf.pt3(x_min, line_y_start),
                    point2_m: tf.pt3(x_max, line_y_start),
                    text_mid_point_m: tf.pt3(0.5 * (x_min + x_max), dim_y_all),
                    layer: dim_layer.to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::GridDimension,
            });
        }

        let dim_x_bay = line_x_start - 2.6 * bubble_r;
        let dim_x_all = line_x_start - 4.2 * bubble_r;
        for w in y_axes.windows(2) {
            let mid_y = 0.5 * (w[0].offset_m + w[1].offset_m);
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: tf.pt3(line_x_start, w[0].offset_m),
                    point2_m: tf.pt3(line_x_start, w[1].offset_m),
                    text_mid_point_m: tf.pt3(dim_x_bay, mid_y),
                    layer: dim_layer.to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::GridDimension,
            });
        }
        if y_axes.len() >= 2 {
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: tf.pt3(line_x_start, y_min),
                    point2_m: tf.pt3(line_x_start, y_max),
                    text_mid_point_m: tf.pt3(dim_x_all, 0.5 * (y_min + y_max)),
                    layer: dim_layer.to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::GridDimension,
            });
        }
    }

    let mut grid_intersections_m = BTreeMap::new();
    for xa in &x_axes {
        for ya in &y_axes {
            let key = format!("{}-{}", xa.label.trim(), ya.label.trim());
            grid_intersections_m.insert(key, tf.pt2(xa.offset_m, ya.offset_m));
        }
    }

    Ok(CompiledCivil2dPlan {
        workflow_name: "structural_grid_generate",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::StructuralGrid {
            grid_intersections_m,
            x_total_span_m,
            y_total_span_m,
            x_bays_m,
            y_bays_m,
            grid_line_handles: Vec::new(),
            bubble_insert_handles: Vec::new(),
            dimension_handles: Vec::new(),
        },
    })
}

// =============================================================================
// #86 Compiler: Structural Plan Elements Draft
// =============================================================================

enum SupportObstacle {
    Box {
        center: [f64; 2],
        ux: [f64; 2],
        hx: f64,
        hy: f64,
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
}

fn compile_structural_plan(
    req: &StructuralPlanElementsDraftRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    if req.columns.is_empty()
        && req.shear_walls.is_empty()
        && req.beams.is_empty()
        && req.slabs.is_empty()
        && req.slab_openings.is_empty()
    {
        return Err(DxfError::MutationError(
            "structural_plan_elements_draft requires at least one column, wall, beam, slab, or opening"
                .into(),
        ));
    }
    let text_h = ensure_pos(req.tag_text_height_m, "tag_text_height_m")?;

    let mut ops = Vec::new();
    push_linetypes(&mut ops, &["DASHED"]);
    push_layer(&mut ops, "S-COLS", 3, None);
    push_layer(&mut ops, "S-WALL", 4, None);
    push_layer(&mut ops, "S-BEAM", 2, None);
    push_layer(&mut ops, "S-BEAM-CNTR", 8, Some("DASHED"));
    push_layer(&mut ops, "S-SLAB", 7, None);
    push_layer(&mut ops, "S-SLAB-OPEN", 1, None);
    push_layer(&mut ops, "S-COLS-ANNO", 7, None);

    let mut obstacles = Vec::new();
    let mut total_area_m2 = 0.0_f64;

    // Columns
    for col in &req.columns {
        ensure_finite_pt2(col.center_m, "column.center_m")?;
        ensure_finite(col.rotation_deg, "column.rotation_deg")?;
        let layer = col
            .layer
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("S-COLS");
        let is_circle = col
            .shape
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("circle"));
        let tag_label;
        if is_circle {
            let d = ensure_pos(col.diameter_m.unwrap_or(0.0), "column.diameter_m")?;
            let r = 0.5 * d;
            total_area_m2 += PI * r * r;
            push_circle(
                &mut ops,
                Civil2dHandleRole::PlanColumn,
                [col.center_m[0], col.center_m[1], 0.0],
                r,
                layer,
                Some(3),
            );
            obstacles.push(SupportObstacle::Circle {
                center: col.center_m,
                radius: r,
            });
            tag_label = format!("{} Ø{:.0}", col.id, d * 100.0);
            if req.include_hatch {
                let d_chord = r * std::f64::consts::FRAC_1_SQRT_2;
                push_line(
                    &mut ops,
                    Civil2dHandleRole::PlanColumn,
                    [col.center_m[0] - d_chord, col.center_m[1] - d_chord, 0.0],
                    [col.center_m[0] + d_chord, col.center_m[1] + d_chord, 0.0],
                    layer,
                    Some(8),
                );
            }
            push_text(
                &mut ops,
                Civil2dHandleRole::PlanAnnotation,
                tag_label,
                [col.center_m[0] + r + 0.1, col.center_m[1] + r + 0.05, 0.0],
                text_h,
                0.0,
                "S-COLS-ANNO",
                None,
            );
        } else {
            let w = ensure_pos(col.width_m.unwrap_or(0.0), "column.width_m")?;
            let h = ensure_pos(col.depth_m.unwrap_or(0.0), "column.depth_m")?;
            total_area_m2 += w * h;
            let pts = rotated_rect_pts(col.center_m, w, h, col.rotation_deg);
            push_lwpolyline(
                &mut ops,
                Civil2dHandleRole::PlanColumn,
                &pts,
                true,
                layer,
                Some(3),
            );
            let rad = col.rotation_deg.to_radians();
            obstacles.push(SupportObstacle::Box {
                center: col.center_m,
                ux: [rad.cos(), rad.sin()],
                hx: 0.5 * w,
                hy: 0.5 * h,
            });
            if req.include_hatch {
                push_45deg_hatch_lines_in_rect(
                    &mut ops,
                    Civil2dHandleRole::PlanColumn,
                    col.center_m,
                    w,
                    h,
                    col.rotation_deg,
                    req.hatch_scale * 0.25,
                    layer,
                    Some(8),
                );
            }
            tag_label = format!("{} {:.0}/{:.0}", col.id, w * 100.0, h * 100.0);
            push_text(
                &mut ops,
                Civil2dHandleRole::PlanAnnotation,
                tag_label,
                [
                    col.center_m[0] + 0.5 * w + 0.1,
                    col.center_m[1] + 0.5 * h + 0.05,
                    0.0,
                ],
                text_h,
                0.0,
                "S-COLS-ANNO",
                None,
            );
        }
    }

    // Shear Walls
    for wall in &req.shear_walls {
        ensure_finite_pt2(wall.start_m, "shear_wall.start_m")?;
        ensure_finite_pt2(wall.end_m, "shear_wall.end_m")?;
        let t = ensure_pos(wall.thickness_m, "shear_wall.thickness_m")?;
        let dx = wall.end_m[0] - wall.start_m[0];
        let dy = wall.end_m[1] - wall.start_m[1];
        let len = (dx * dx + dy * dy).sqrt();
        ensure_pos(len, "shear_wall length")?;
        let ux = [dx / len, dy / len];
        let angle_deg = dy.atan2(dx).to_degrees();
        let center = [
            0.5 * (wall.start_m[0] + wall.end_m[0]),
            0.5 * (wall.start_m[1] + wall.end_m[1]),
        ];
        let layer = wall
            .layer
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("S-WALL");
        total_area_m2 += len * t;
        let pts = rotated_rect_pts(center, len, t, angle_deg);
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::PlanWall,
            &pts,
            true,
            layer,
            Some(4),
        );
        if req.include_hatch {
            push_45deg_hatch_lines_in_rect(
                &mut ops,
                Civil2dHandleRole::PlanWall,
                center,
                len,
                t,
                angle_deg,
                req.hatch_scale * 0.35,
                layer,
                Some(8),
            );
        }
        obstacles.push(SupportObstacle::Box {
            center,
            ux,
            hx: 0.5 * len,
            hy: 0.5 * t,
        });
        push_text(
            &mut ops,
            Civil2dHandleRole::PlanAnnotation,
            format!("{} {:.0}/{:.0}", wall.id, t * 100.0, len * 100.0),
            [center[0], center[1] + 0.5 * t + 0.15, 0.0],
            text_h,
            angle_deg,
            "S-COLS-ANNO",
            None,
        );
    }

    // Beams (double-line edges trimmed at support faces when requested)
    let mut trimmed_beam_count = 0usize;
    for beam in &req.beams {
        ensure_finite_pt2(beam.start_m, "beam.start_m")?;
        ensure_finite_pt2(beam.end_m, "beam.end_m")?;
        let bw = ensure_pos(beam.width_m, "beam.width_m")?;
        let dx = beam.end_m[0] - beam.start_m[0];
        let dy = beam.end_m[1] - beam.start_m[1];
        let len = (dx * dx + dy * dy).sqrt();
        ensure_pos(len, "beam length")?;
        let ux = [dx / len, dy / len];
        let ny = [-ux[1] * 0.5 * bw, ux[0] * 0.5 * bw];

        let mut t_start = 0.0_f64;
        let mut t_end = len;
        if req.trim_beams_at_supports {
            for obs in &obstacles {
                let hit = match obs {
                    SupportObstacle::Box {
                        center,
                        ux: bux,
                        hx,
                        hy,
                    } => clip_beam_against_oriented_box(beam.start_m, ux, *center, *bux, *hx, *hy),
                    SupportObstacle::Circle { center, radius } => {
                        clip_beam_against_circle(beam.start_m, ux, *center, *radius)
                    }
                };
                if let Some((a, b)) = hit {
                    if a <= 1e-3 && b > t_start && b < len - 1e-4 {
                        t_start = b;
                    }
                    if b >= len - 1e-3 && a < t_end && a > 1e-4 {
                        t_end = a;
                    }
                }
            }
            if t_start > 1e-6 || t_end < len - 1e-6 {
                trimmed_beam_count += 1;
            }
        }
        if t_end - t_start <= 1e-4 {
            return Err(DxfError::MutationError(format!(
                "Beam '{}' has zero or negative clear span after support trimming",
                beam.id
            )));
        }

        let s_trim = [
            beam.start_m[0] + t_start * ux[0],
            beam.start_m[1] + t_start * ux[1],
        ];
        let e_trim = [
            beam.start_m[0] + t_end * ux[0],
            beam.start_m[1] + t_end * ux[1],
        ];
        total_area_m2 += (t_end - t_start) * bw;

        let layer = beam
            .layer
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("S-BEAM");

        // Side 1 & Side 2
        push_line(
            &mut ops,
            Civil2dHandleRole::PlanBeam,
            [s_trim[0] + ny[0], s_trim[1] + ny[1], 0.0],
            [e_trim[0] + ny[0], e_trim[1] + ny[1], 0.0],
            layer,
            Some(2),
        );
        push_line(
            &mut ops,
            Civil2dHandleRole::PlanBeam,
            [s_trim[0] - ny[0], s_trim[1] - ny[1], 0.0],
            [e_trim[0] - ny[0], e_trim[1] - ny[1], 0.0],
            layer,
            Some(2),
        );
        if req.include_beam_centerlines {
            push_line(
                &mut ops,
                Civil2dHandleRole::PlanBeam,
                [s_trim[0], s_trim[1], 0.0],
                [e_trim[0], e_trim[1], 0.0],
                "S-BEAM-CNTR",
                Some(8),
            );
        }
        let h_cm = beam.height_cm.unwrap_or(50.0);
        let mid = [0.5 * (s_trim[0] + e_trim[0]), 0.5 * (s_trim[1] + e_trim[1])];
        push_text(
            &mut ops,
            Civil2dHandleRole::PlanAnnotation,
            format!("{} {:.0}/{:.0}", beam.id, bw * 100.0, h_cm),
            [mid[0], mid[1] + 0.5 * bw + 0.08, 0.0],
            text_h * 0.9,
            dy.atan2(dx).to_degrees(),
            "S-COLS-ANNO",
            None,
        );
    }

    // Slabs
    for slab in &req.slabs {
        if slab.boundary_m.len() < 3 {
            return Err(DxfError::MutationError(format!(
                "Slab '{}' requires >= 3 boundary vertices",
                slab.id
            )));
        }
        for p in &slab.boundary_m {
            ensure_finite_pt2(*p, "slab.boundary_m vertex")?;
        }
        let area = polygon_area_signed_2d(&slab.boundary_m).abs();
        total_area_m2 += area;
        let layer = slab
            .layer
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("S-SLAB");
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::PlanSlab,
            &slab.boundary_m,
            true,
            layer,
            None,
        );
        let lp = slab
            .label_point_m
            .unwrap_or_else(|| polygon_centroid_2d(&slab.boundary_m));
        let thick = slab.thickness_cm.unwrap_or(15.0);
        push_text(
            &mut ops,
            Civil2dHandleRole::PlanAnnotation,
            format!("{} d={:.0} cm", slab.id, thick),
            [lp[0], lp[1], 0.0],
            text_h,
            0.0,
            "S-COLS-ANNO",
            None,
        );
    }

    // Slab openings with X diagonal lines
    for open in &req.slab_openings {
        if open.boundary_m.len() < 3 {
            return Err(DxfError::MutationError(
                "Slab opening requires >= 3 boundary vertices".into(),
            ));
        }
        for p in &open.boundary_m {
            ensure_finite_pt2(*p, "slab_opening.boundary_m vertex")?;
        }
        let open_area = polygon_area_signed_2d(&open.boundary_m).abs();
        total_area_m2 = (total_area_m2 - open_area).max(0.0);
        let layer = open
            .layer
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("S-SLAB-OPEN");
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::PlanSlab,
            &open.boundary_m,
            true,
            layer,
            Some(1),
        );
        if open.boundary_m.len() >= 4 {
            let p0 = open.boundary_m[0];
            let p1 = open.boundary_m[1];
            let p2 = open.boundary_m[2];
            let p3 = open.boundary_m[3];
            push_line(
                &mut ops,
                Civil2dHandleRole::PlanSlab,
                [p0[0], p0[1], 0.0],
                [p2[0], p2[1], 0.0],
                layer,
                Some(1),
            );
            push_line(
                &mut ops,
                Civil2dHandleRole::PlanSlab,
                [p1[0], p1[1], 0.0],
                [p3[0], p3[1], 0.0],
                layer,
                Some(1),
            );
        }
    }

    Ok(CompiledCivil2dPlan {
        workflow_name: "structural_plan_elements_draft",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::StructuralPlan {
            total_concrete_plan_area_m2: total_area_m2,
            trimmed_beam_count,
            created_column_handles: Vec::new(),
            created_wall_handles: Vec::new(),
            created_beam_handles: Vec::new(),
            created_slab_handles: Vec::new(),
            created_annotation_handles: Vec::new(),
        },
    })
}

// =============================================================================
// #87 Compiler: Foundation & Footing Plan Draft
// =============================================================================

fn compile_foundation_plan(
    req: &FoundationAndFootingPlanDraftRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    if req.isolated_footings.is_empty() && req.strip_footings.is_empty() && req.pile_caps.is_empty()
    {
        return Err(DxfError::MutationError(
            "foundation_and_footing_plan_draft requires at least one footing or pile cap".into(),
        ));
    }
    let text_h = ensure_pos(req.tag_text_height_m, "tag_text_height_m")?;

    let mut ops = Vec::new();
    push_linetypes(&mut ops, &["DASHED"]);
    push_layer(&mut ops, "S-FNDN", 5, None);
    push_layer(&mut ops, "S-FNDN-BLND", 8, Some("DASHED"));
    push_layer(&mut ops, "S-FNDN-PILE", 1, None);
    push_layer(&mut ops, "S-FNDN-ANNO", 7, None);
    push_layer(&mut ops, "S-FNDN-DIMS", 3, None);

    let mut total_footing_footprint_m2 = 0.0_f64;
    let mut total_blinding_footprint_m2 = 0.0_f64;

    // Isolated pad footings
    for f in &req.isolated_footings {
        ensure_finite_pt2(f.center_m, "isolated_footing.center_m")?;
        ensure_finite(f.rotation_deg, "isolated_footing.rotation_deg")?;
        let lx = ensure_pos(f.footing_lx_m, "footing_lx_m")?;
        let ly = ensure_pos(f.footing_ly_m, "footing_ly_m")?;
        let blind = ensure_non_neg(f.blinding_offset_m, "blinding_offset_m")?;
        if let Some(bx) = f.pedestal_bx_m {
            let bx = ensure_pos(bx, "pedestal_bx_m")?;
            if bx > lx + 1e-9 {
                return Err(DxfError::MutationError(format!(
                    "Footing '{}' pedestal_bx_m ({bx}) exceeds footing_lx_m ({lx})",
                    f.id
                )));
            }
        }
        if let Some(hy) = f.pedestal_hy_m {
            let hy = ensure_pos(hy, "pedestal_hy_m")?;
            if hy > ly + 1e-9 {
                return Err(DxfError::MutationError(format!(
                    "Footing '{}' pedestal_hy_m ({hy}) exceeds footing_ly_m ({ly})",
                    f.id
                )));
            }
        }

        total_footing_footprint_m2 += lx * ly;
        let outer_pts = rotated_rect_pts(f.center_m, lx, ly, f.rotation_deg);
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::FoundationFooting,
            &outer_pts,
            true,
            "S-FNDN",
            None,
        );

        if let (Some(bx), Some(hy)) = (f.pedestal_bx_m, f.pedestal_hy_m) {
            let ped_pts = rotated_rect_pts(f.center_m, bx, hy, f.rotation_deg);
            push_lwpolyline(
                &mut ops,
                Civil2dHandleRole::FoundationFooting,
                &ped_pts,
                true,
                "S-FNDN",
                Some(3),
            );
        }

        if blind > 0.0 {
            let bl_x = lx + 2.0 * blind;
            let bl_y = ly + 2.0 * blind;
            total_blinding_footprint_m2 += bl_x * bl_y;
            let bl_pts = rotated_rect_pts(f.center_m, bl_x, bl_y, f.rotation_deg);
            push_lwpolyline(
                &mut ops,
                Civil2dHandleRole::FoundationBlinding,
                &bl_pts,
                true,
                "S-FNDN-BLND",
                Some(8),
            );
        }

        let depth_cm = f.footing_depth_cm.unwrap_or(50.0);
        push_text(
            &mut ops,
            Civil2dHandleRole::FoundationAnnotation,
            format!(
                "{} {:.0}/{:.0}/{:.0}",
                f.id,
                lx * 100.0,
                ly * 100.0,
                depth_cm
            ),
            [
                f.center_m[0] - 0.35 * lx,
                f.center_m[1] - 0.5 * ly - text_h - 0.1,
                0.0,
            ],
            text_h,
            f.rotation_deg,
            "S-FNDN-ANNO",
            None,
        );

        if f.include_dimensions {
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: [outer_pts[0][0], outer_pts[0][1], 0.0],
                    point2_m: [outer_pts[1][0], outer_pts[1][1], 0.0],
                    text_mid_point_m: [
                        0.5 * (outer_pts[0][0] + outer_pts[1][0]),
                        0.5 * (outer_pts[0][1] + outer_pts[1][1]) - 0.35,
                        0.0,
                    ],
                    layer: "S-FNDN-DIMS".to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::FoundationAnnotation,
            });
            ops.push(Civil2dCompiledOp {
                op: DxfMutationOp::CreateDimension {
                    subtype: DxfDimensionSubtype::LinearOrAligned,
                    point1_m: [outer_pts[1][0], outer_pts[1][1], 0.0],
                    point2_m: [outer_pts[2][0], outer_pts[2][1], 0.0],
                    text_mid_point_m: [
                        0.5 * (outer_pts[1][0] + outer_pts[2][0]) + 0.35,
                        0.5 * (outer_pts[1][1] + outer_pts[2][1]),
                        0.0,
                    ],
                    layer: "S-FNDN-DIMS".to_string(),
                    dim_style: None,
                    override_text: None,
                },
                autocad_supported: true,
                handle_role: Civil2dHandleRole::FoundationAnnotation,
            });
        }
    }

    // Strip footings / tie beams
    for sf in &req.strip_footings {
        ensure_finite_pt2(sf.start_m, "strip_footing.start_m")?;
        ensure_finite_pt2(sf.end_m, "strip_footing.end_m")?;
        let ww = ensure_pos(sf.web_width_m, "web_width_m")?;
        let bw = ensure_pos(sf.base_width_m, "base_width_m")?;
        let blind = ensure_non_neg(sf.blinding_offset_m, "blinding_offset_m")?;
        if bw < ww {
            return Err(DxfError::MutationError(format!(
                "Strip footing '{}' base_width_m ({bw}) must be >= web_width_m ({ww})",
                sf.id
            )));
        }
        let dx = sf.end_m[0] - sf.start_m[0];
        let dy = sf.end_m[1] - sf.start_m[1];
        let len = ensure_pos((dx * dx + dy * dy).sqrt(), "strip_footing length")?;
        let angle_deg = dy.atan2(dx).to_degrees();
        let center = [
            0.5 * (sf.start_m[0] + sf.end_m[0]),
            0.5 * (sf.start_m[1] + sf.end_m[1]),
        ];

        total_footing_footprint_m2 += len * bw;
        let base_pts = rotated_rect_pts(center, len, bw, angle_deg);
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::FoundationFooting,
            &base_pts,
            true,
            "S-FNDN",
            None,
        );
        let web_pts = rotated_rect_pts(center, len, ww, angle_deg);
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::FoundationFooting,
            &web_pts,
            true,
            "S-FNDN",
            Some(2),
        );
        if blind > 0.0 {
            total_blinding_footprint_m2 += (len + 2.0 * blind) * (bw + 2.0 * blind);
            let bl_pts = rotated_rect_pts(center, len + 2.0 * blind, bw + 2.0 * blind, angle_deg);
            push_lwpolyline(
                &mut ops,
                Civil2dHandleRole::FoundationBlinding,
                &bl_pts,
                true,
                "S-FNDN-BLND",
                Some(8),
            );
        }
        push_text(
            &mut ops,
            Civil2dHandleRole::FoundationAnnotation,
            format!("{} {:.0}/{:.0}", sf.id, ww * 100.0, bw * 100.0),
            [center[0], center[1] + 0.5 * bw + 0.1, 0.0],
            text_h * 0.9,
            angle_deg,
            "S-FNDN-ANNO",
            None,
        );
    }

    // Pile caps & piles
    for pc in &req.pile_caps {
        if pc.boundary_m.len() < 3 {
            return Err(DxfError::MutationError(format!(
                "Pile cap '{}' requires >= 3 boundary vertices",
                pc.id
            )));
        }
        for p in &pc.boundary_m {
            ensure_finite_pt2(*p, "pile_cap.boundary_m vertex")?;
        }
        let pd = ensure_pos(pc.pile_diameter_m, "pile_diameter_m")?;
        let pr = 0.5 * pd;
        let _blind = ensure_non_neg(pc.blinding_offset_m, "blinding_offset_m")?;
        total_footing_footprint_m2 += polygon_area_signed_2d(&pc.boundary_m).abs();
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::FoundationFooting,
            &pc.boundary_m,
            true,
            "S-FNDN",
            None,
        );
        for pile in &pc.pile_centers_m {
            ensure_finite_pt2(*pile, "pile_center_m")?;
            push_circle(
                &mut ops,
                Civil2dHandleRole::FoundationPile,
                [pile[0], pile[1], 0.0],
                pr,
                "S-FNDN-PILE",
                Some(1),
            );
            push_line(
                &mut ops,
                Civil2dHandleRole::FoundationPile,
                [pile[0] - 1.2 * pr, pile[1], 0.0],
                [pile[0] + 1.2 * pr, pile[1], 0.0],
                "S-FNDN-PILE",
                Some(1),
            );
            push_line(
                &mut ops,
                Civil2dHandleRole::FoundationPile,
                [pile[0], pile[1] - 1.2 * pr, 0.0],
                [pile[0], pile[1] + 1.2 * pr, 0.0],
                "S-FNDN-PILE",
                Some(1),
            );
        }
        let c = polygon_centroid_2d(&pc.boundary_m);
        push_text(
            &mut ops,
            Civil2dHandleRole::FoundationAnnotation,
            format!("{} ({}xØ{:.0})", pc.id, pc.pile_centers_m.len(), pd * 100.0),
            [c[0], c[1], 0.0],
            text_h,
            0.0,
            "S-FNDN-ANNO",
            None,
        );
    }

    Ok(CompiledCivil2dPlan {
        workflow_name: "foundation_and_footing_plan_draft",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::FoundationPlan {
            total_footing_footprint_m2,
            total_blinding_footprint_m2,
            created_footing_handles: Vec::new(),
            created_blinding_handles: Vec::new(),
            created_pile_handles: Vec::new(),
            created_annotation_handles: Vec::new(),
        },
    })
}

// =============================================================================
// #88 Compiler: Section, Elevation & Detail Callouts
// =============================================================================

fn compile_callouts(
    req: &SectionElevationAndDetailCalloutsRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    if req.section_cuts.is_empty()
        && req.elevation_markers.is_empty()
        && req.detail_callouts.is_empty()
        && req.north_arrow.is_none()
    {
        return Err(DxfError::MutationError(
            "section_elevation_and_detail_callouts requires at least one symbol".into(),
        ));
    }

    let sym_layer = req
        .symbol_layer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("S-ANNO-SYMB");

    let mut ops = Vec::new();
    push_linetypes(&mut ops, &["DASHED"]);
    push_layer(&mut ops, sym_layer, 1, None);
    push_layer(&mut ops, "S-ANNO-TEXT", 7, None);

    // Section cuts
    for sc in &req.section_cuts {
        ensure_finite_pt2(sc.start_m, "section_cut.start_m")?;
        ensure_finite_pt2(sc.end_m, "section_cut.end_m")?;
        let r = ensure_pos(sc.bubble_radius_m, "bubble_radius_m")?;
        let dx = sc.end_m[0] - sc.start_m[0];
        let dy = sc.end_m[1] - sc.start_m[1];
        let len = ensure_pos((dx * dx + dy * dy).sqrt(), "section cut length")?;
        let ux = [dx / len, dy / len];
        let side_sign = match sc.view_direction.trim().to_ascii_lowercase().as_str() {
            "left" => 1.0,
            "right" => -1.0,
            other => {
                return Err(DxfError::MutationError(format!(
                    "view_direction must be 'left' or 'right', got '{other}'"
                )));
            }
        };
        let n = [-ux[1] * side_sign, ux[0] * side_sign];

        // Main cut line
        push_line(
            &mut ops,
            Civil2dHandleRole::CalloutSectionCut,
            [sc.start_m[0], sc.start_m[1], 0.0],
            [sc.end_m[0], sc.end_m[1], 0.0],
            sym_layer,
            None,
        );
        // End flags + direction arrows + bubbles at start & end
        for end_pt in [sc.start_m, sc.end_m] {
            let arrow_tip = [end_pt[0] + n[0] * r * 1.4, end_pt[1] + n[1] * r * 1.4];
            push_line(
                &mut ops,
                Civil2dHandleRole::CalloutSectionCut,
                [end_pt[0], end_pt[1], 0.0],
                [arrow_tip[0], arrow_tip[1], 0.0],
                sym_layer,
                None,
            );
            let arrow_head = [
                [arrow_tip[0], arrow_tip[1]],
                [
                    arrow_tip[0] - n[0] * r * 0.45 + ux[0] * r * 0.22,
                    arrow_tip[1] - n[1] * r * 0.45 + ux[1] * r * 0.22,
                ],
                [
                    arrow_tip[0] - n[0] * r * 0.45 - ux[0] * r * 0.22,
                    arrow_tip[1] - n[1] * r * 0.45 - ux[1] * r * 0.22,
                ],
            ];
            push_lwpolyline(
                &mut ops,
                Civil2dHandleRole::CalloutSectionCut,
                &arrow_head,
                true,
                sym_layer,
                None,
            );
            push_circle(
                &mut ops,
                Civil2dHandleRole::CalloutSectionCut,
                [end_pt[0], end_pt[1], 0.0],
                r,
                sym_layer,
                None,
            );
            push_text(
                &mut ops,
                Civil2dHandleRole::CalloutSectionCut,
                format!("{}/{}", sc.section_label, sc.sheet_ref),
                [end_pt[0] - 0.6 * r, end_pt[1] - 0.2 * r, 0.0],
                0.45 * r,
                0.0,
                "S-ANNO-TEXT",
                None,
            );
        }
    }

    // Elevation markers
    let mut formatted_elevations = Vec::with_capacity(req.elevation_markers.len());
    for em in &req.elevation_markers {
        ensure_finite_pt2(em.point_m, "elevation_marker.point_m")?;
        let val = ensure_finite(em.elevation_value_m, "elevation_value_m")?;
        let th = ensure_pos(em.text_height_m, "text_height_m")?;
        let elev_str = format_elevation_string(val);
        let full_label = match &em.label_prefix {
            Some(p) if !p.trim().is_empty() => format!("{} {}", p.trim(), elev_str),
            _ => elev_str,
        };
        formatted_elevations.push(full_label.clone());

        let s = th * 1.4;
        match em.marker_style.trim().to_ascii_lowercase().as_str() {
            "plan_circle" => {
                push_circle(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    [em.point_m[0], em.point_m[1], 0.0],
                    s,
                    sym_layer,
                    None,
                );
                push_line(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    [em.point_m[0] - 1.2 * s, em.point_m[1], 0.0],
                    [em.point_m[0] + 1.2 * s, em.point_m[1], 0.0],
                    sym_layer,
                    None,
                );
                push_line(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    [em.point_m[0], em.point_m[1] - 1.2 * s, 0.0],
                    [em.point_m[0], em.point_m[1] + 1.2 * s, 0.0],
                    sym_layer,
                    None,
                );
                push_text(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    full_label,
                    [em.point_m[0] + 1.4 * s, em.point_m[1] - 0.4 * th, 0.0],
                    th,
                    0.0,
                    "S-ANNO-TEXT",
                    None,
                );
            }
            "section_triangle" => {
                let tri = [
                    [em.point_m[0], em.point_m[1]],
                    [em.point_m[0] - s, em.point_m[1] + 1.4 * s],
                    [em.point_m[0] + s, em.point_m[1] + 1.4 * s],
                ];
                push_lwpolyline(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    &tri,
                    true,
                    sym_layer,
                    None,
                );
                // Filled half-wing solid triangle
                ops.push(Civil2dCompiledOp {
                    op: DxfMutationOp::CreateDonutOrSolid2d {
                        sub_kind: "solid2d".to_string(),
                        center_m: None,
                        inner_diameter_m: None,
                        outer_diameter_m: None,
                        corners_m: Some(vec![
                            [em.point_m[0], em.point_m[1], 0.0],
                            [em.point_m[0], em.point_m[1] + 1.4 * s, 0.0],
                            [em.point_m[0] + s, em.point_m[1] + 1.4 * s, 0.0],
                        ]),
                        layer: sym_layer.to_string(),
                        color_index: None,
                    },
                    autocad_supported: true,
                    handle_role: Civil2dHandleRole::CalloutElevation,
                });
                push_line(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    [em.point_m[0] + s, em.point_m[1] + 1.4 * s, 0.0],
                    [em.point_m[0] + 4.5 * s, em.point_m[1] + 1.4 * s, 0.0],
                    sym_layer,
                    None,
                );
                push_text(
                    &mut ops,
                    Civil2dHandleRole::CalloutElevation,
                    full_label,
                    [em.point_m[0] + 1.2 * s, em.point_m[1] + 1.55 * s, 0.0],
                    th,
                    0.0,
                    "S-ANNO-TEXT",
                    None,
                );
            }
            other => {
                return Err(DxfError::MutationError(format!(
                    "marker_style must be 'plan_circle' or 'section_triangle', got '{other}'"
                )));
            }
        }
    }

    // Detail callouts
    for dc in &req.detail_callouts {
        ensure_finite_pt2(dc.center_m, "detail_callout.center_m")?;
        ensure_finite_pt2(dc.bubble_point_m, "detail_callout.bubble_point_m")?;
        let r = ensure_pos(dc.radius_m, "detail_callout.radius_m")?;
        let br = ensure_pos(dc.bubble_radius_m, "detail_callout.bubble_radius_m")?;
        push_circle(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            [dc.center_m[0], dc.center_m[1], 0.0],
            r,
            sym_layer,
            Some(2),
        );
        push_line(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            [dc.center_m[0] + r, dc.center_m[1], 0.0],
            [dc.bubble_point_m[0] - br, dc.bubble_point_m[1], 0.0],
            sym_layer,
            None,
        );
        push_circle(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            [dc.bubble_point_m[0], dc.bubble_point_m[1], 0.0],
            br,
            sym_layer,
            None,
        );
        push_line(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            [dc.bubble_point_m[0] - br, dc.bubble_point_m[1], 0.0],
            [dc.bubble_point_m[0] + br, dc.bubble_point_m[1], 0.0],
            sym_layer,
            None,
        );
        push_text(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            dc.detail_id.clone(),
            [
                dc.bubble_point_m[0] - 0.5 * br,
                dc.bubble_point_m[1] + 0.15 * br,
                0.0,
            ],
            0.40 * br,
            0.0,
            "S-ANNO-TEXT",
            None,
        );
        push_text(
            &mut ops,
            Civil2dHandleRole::CalloutDetail,
            dc.sheet_ref.clone(),
            [
                dc.bubble_point_m[0] - 0.5 * br,
                dc.bubble_point_m[1] - 0.55 * br,
                0.0,
            ],
            0.35 * br,
            0.0,
            "S-ANNO-TEXT",
            None,
        );
    }

    // North arrow
    if let Some(na) = &req.north_arrow {
        let tf = Transform2D::from_origin_deg(na.origin_m, na.north_angle_deg)?;
        let r = ensure_pos(na.radius_m, "north_arrow.radius_m")?;
        push_circle(
            &mut ops,
            Civil2dHandleRole::CalloutNorthArrow,
            [na.origin_m[0], na.origin_m[1], 0.0],
            r,
            sym_layer,
            None,
        );
        let arrow = [
            tf.pt2(0.0, r),
            tf.pt2(-0.35 * r, -0.55 * r),
            tf.pt2(0.0, -0.25 * r),
            tf.pt2(0.35 * r, -0.55 * r),
        ];
        push_lwpolyline(
            &mut ops,
            Civil2dHandleRole::CalloutNorthArrow,
            &arrow,
            true,
            sym_layer,
            None,
        );
        push_text(
            &mut ops,
            Civil2dHandleRole::CalloutNorthArrow,
            "N".to_string(),
            tf.pt3(-0.2 * r, 1.15 * r),
            0.5 * r,
            na.north_angle_deg,
            "S-ANNO-TEXT",
            None,
        );
    }

    Ok(CompiledCivil2dPlan {
        workflow_name: "section_elevation_and_detail_callouts",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::SectionElevationCallouts {
            formatted_elevations,
            created_section_cut_handles: Vec::new(),
            created_elevation_marker_handles: Vec::new(),
            created_detail_callout_handles: Vec::new(),
            created_north_arrow_handle: None,
        },
    })
}

// =============================================================================
// #89 Compiler: Rebar Annotation & Bar Bending Schedule
// =============================================================================

fn compile_rebar_schedule(
    req: &RebarAnnotationAndBarScheduleRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    if req.items.is_empty() {
        return Err(DxfError::MutationError(
            "rebar_annotation_and_bar_schedule requires at least one bar item".into(),
        ));
    }
    ensure_finite_pt2(req.table_insertion_point_m, "table_insertion_point_m")?;
    let density = ensure_pos(req.steel_density_kg_m3, "steel_density_kg_m3")?;
    let text_h = ensure_pos(req.text_height_m, "text_height_m")?;
    let dot_scale = ensure_pos(req.section_dot_visual_scale, "section_dot_visual_scale")?;

    let mut ops = Vec::new();
    push_layer(&mut ops, "S-REIN", 1, None);
    push_layer(&mut ops, "S-REIN-STIR", 5, None);
    push_layer(&mut ops, "S-REIN-ANNO", 7, None);
    push_layer(&mut ops, "S-REIN-SCHD", 7, None);

    let mut total_length_by_diameter_m: BTreeMap<u16, f64> = BTreeMap::new();
    let mut total_mass_by_diameter_kg: BTreeMap<u16, f64> = BTreeMap::new();
    let mut grand_total_steel_mass_kg = 0.0_f64;

    let headers = vec![
        "Poz".to_string(),
        "Dia (mm)".to_string(),
        "Count".to_string(),
        "Spacing (cm)".to_string(),
        "Single Len (m)".to_string(),
        "Total Len (m)".to_string(),
        "Unit Mass (kg/m)".to_string(),
        "Total Mass (kg)".to_string(),
    ];
    let mut raw_rows: Vec<Vec<String>> = Vec::with_capacity(req.items.len() + 1);

    let columns = vec![
        TableColumn {
            id: "bar_mark".into(),
            name: "Poz".into(),
            data_type: TableDataType::Text,
            required: true,
        },
        TableColumn {
            id: "diameter_mm".into(),
            name: "Diameter (mm)".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::Mm),
            required: true,
        },
        TableColumn {
            id: "count".into(),
            name: "Count".into(),
            data_type: TableDataType::Integer,
            required: true,
        },
        TableColumn {
            id: "spacing_cm".into(),
            name: "Spacing (cm)".into(),
            data_type: TableDataType::Text,
            required: true,
        },
        TableColumn {
            id: "single_length_m".into(),
            name: "Single Length (m)".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::M),
            required: true,
        },
        TableColumn {
            id: "total_length_m".into(),
            name: "Total Length (m)".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::M),
            required: true,
        },
        TableColumn {
            id: "unit_mass_kg_m".into(),
            name: "Unit Mass (kg/m)".into(),
            data_type: TableDataType::Number,
            required: true,
        },
        TableColumn {
            id: "total_mass_kg".into(),
            name: "Total Mass (kg)".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::Kg),
            required: true,
        },
    ];
    let mut eng_table = EngineeringTable::new(TableDefinition {
        id: "rebar_bending_schedule".into(),
        name: req
            .table_title
            .clone()
            .unwrap_or_else(|| "Donati Metraj Tablosu / Bar Bending Schedule".to_string()),
        worksheet: "REBAR_SCHEDULE".into(),
        columns,
        provenance: None,
    });

    for (idx, item) in req.items.iter().enumerate() {
        if item.bar_mark.trim().is_empty() {
            return Err(DxfError::MutationError(
                "Rebar item bar_mark must be non-empty".into(),
            ));
        }
        if !ALLOWED_REBAR_DIAMETERS_MM.contains(&item.diameter_mm) {
            return Err(DxfError::MutationError(format!(
                "Rebar '{}' unsupported diameter_mm {}; allowed: {:?}",
                item.bar_mark, item.diameter_mm, ALLOWED_REBAR_DIAMETERS_MM
            )));
        }
        if item.count == 0 {
            return Err(DxfError::MutationError(format!(
                "Rebar '{}' count must be > 0",
                item.bar_mark
            )));
        }
        if let Some(sp) = item.spacing_cm {
            ensure_pos(sp, "spacing_cm")?;
        }
        let hook = ensure_non_neg(item.hook_length_m, "hook_length_m")?;

        let kind = item
            .bar_kind
            .as_deref()
            .unwrap_or("longitudinal")
            .trim()
            .to_ascii_lowercase();

        let mut single_len = 0.0_f64;
        let callout_anchor: [f64; 2];

        match kind.as_str() {
            "longitudinal" => {
                if item.geometry_points_m.len() < 2 {
                    return Err(DxfError::MutationError(format!(
                        "Longitudinal rebar '{}' requires >= 2 geometry_points_m",
                        item.bar_mark
                    )));
                }
                for p in &item.geometry_points_m {
                    ensure_finite_pt2(*p, "rebar geometry point")?;
                }
                for w in item.geometry_points_m.windows(2) {
                    single_len +=
                        ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
                }
                let mut draw_pts = item.geometry_points_m.clone();
                if hook > 0.0 {
                    let p0 = draw_pts[0];
                    let p1 = draw_pts[1];
                    let d = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2))
                        .sqrt()
                        .max(1e-9);
                    let n0 = [-(p1[1] - p0[1]) / d * hook, (p1[0] - p0[0]) / d * hook];
                    draw_pts.insert(0, [p0[0] + n0[0], p0[1] + n0[1]]);

                    let n = draw_pts.len();
                    let pe0 = draw_pts[n - 2];
                    let pe1 = draw_pts[n - 1];
                    let de = ((pe1[0] - pe0[0]).powi(2) + (pe1[1] - pe0[1]).powi(2))
                        .sqrt()
                        .max(1e-9);
                    let n1 = [
                        -(pe1[1] - pe0[1]) / de * hook,
                        (pe1[0] - pe0[0]) / de * hook,
                    ];
                    draw_pts.push([pe1[0] + n1[0], pe1[1] + n1[1]]);
                    single_len += 2.0 * hook;
                }
                push_lwpolyline(
                    &mut ops,
                    Civil2dHandleRole::RebarEntity,
                    &draw_pts,
                    false,
                    "S-REIN",
                    Some(1),
                );
                let mid = item.geometry_points_m.len() / 2;
                callout_anchor = item.callout_point_m.unwrap_or([
                    item.geometry_points_m[mid][0],
                    item.geometry_points_m[mid][1] + 0.15,
                ]);
            }
            "stirrup" => {
                if item.geometry_points_m.is_empty() {
                    return Err(DxfError::MutationError(format!(
                        "Stirrup '{}' requires center point in geometry_points_m[0]",
                        item.bar_mark
                    )));
                }
                let box_sz = item.stirrup_box_m.ok_or_else(|| {
                    DxfError::MutationError(format!(
                        "Stirrup '{}' requires stirrup_box_m = [width_m, height_m]",
                        item.bar_mark
                    ))
                })?;
                let bw = ensure_pos(box_sz[0], "stirrup_box_m[0]")?;
                let bh = ensure_pos(box_sz[1], "stirrup_box_m[1]")?;
                let c = item.geometry_points_m[0];
                ensure_finite_pt2(c, "stirrup center")?;
                let pts = rotated_rect_pts(c, bw, bh, 0.0);
                push_lwpolyline(
                    &mut ops,
                    Civil2dHandleRole::RebarEntity,
                    &pts,
                    true,
                    "S-REIN-STIR",
                    Some(5),
                );
                single_len = 2.0 * (bw + bh) + 2.0 * hook.max(0.10);
                callout_anchor = item
                    .callout_point_m
                    .unwrap_or([c[0] + 0.5 * bw + 0.15, c[1]]);
            }
            "section_dot" => {
                if item.geometry_points_m.is_empty() {
                    return Err(DxfError::MutationError(format!(
                        "Section dot rebar '{}' requires at least one center point",
                        item.bar_mark
                    )));
                }
                let outer_d = (item.diameter_mm as f64 / 1000.0) * dot_scale;
                for pt in &item.geometry_points_m {
                    ensure_finite_pt2(*pt, "section_dot point")?;
                    ops.push(Civil2dCompiledOp {
                        op: DxfMutationOp::CreateDonutOrSolid2d {
                            sub_kind: "donut".to_string(),
                            center_m: Some([pt[0], pt[1], 0.0]),
                            inner_diameter_m: Some(0.0),
                            outer_diameter_m: Some(outer_d),
                            corners_m: None,
                            layer: "S-REIN".to_string(),
                            color_index: Some(1),
                        },
                        autocad_supported: true,
                        handle_role: Civil2dHandleRole::RebarEntity,
                    });
                }
                single_len = item.cutting_length_m.ok_or_else(|| {
                    DxfError::MutationError(format!(
                        "Section dot rebar '{}' requires cutting_length_m",
                        item.bar_mark
                    ))
                })?;
                callout_anchor = item.callout_point_m.unwrap_or([
                    item.geometry_points_m[0][0],
                    item.geometry_points_m[0][1] + 0.25,
                ]);
            }
            other => {
                return Err(DxfError::MutationError(format!(
                    "Rebar '{}' unsupported bar_kind '{other}'",
                    item.bar_mark
                )));
            }
        }

        if let Some(explicit_len) = item.cutting_length_m {
            single_len = ensure_pos(explicit_len, "cutting_length_m")?;
        } else {
            ensure_pos(single_len, "computed rebar length")?;
        }

        let d_m = item.diameter_mm as f64 / 1000.0;
        let unit_mass = (PI * d_m * d_m * 0.25) * density;
        let total_len = single_len * (item.count as f64);
        let total_mass = total_len * unit_mass;

        *total_length_by_diameter_m
            .entry(item.diameter_mm)
            .or_insert(0.0) += total_len;
        *total_mass_by_diameter_kg
            .entry(item.diameter_mm)
            .or_insert(0.0) += total_mass;
        grand_total_steel_mass_kg += total_mass;

        let spacing_txt = item
            .spacing_cm
            .map(|s| format!("/{:.0}", s))
            .unwrap_or_default();
        let len_mm = (single_len * 1000.0).round() as i64;
        let callout = format!(
            "Poz {} - {}Q{}{} L={}",
            item.bar_mark, item.count, item.diameter_mm, spacing_txt, len_mm
        );
        push_text(
            &mut ops,
            Civil2dHandleRole::RebarCallout,
            callout,
            [callout_anchor[0], callout_anchor[1], 0.0],
            text_h,
            0.0,
            "S-REIN-ANNO",
            None,
        );

        let sp_cell = item
            .spacing_cm
            .map(|s| format!("{:.0}", s))
            .unwrap_or_else(|| "-".into());
        raw_rows.push(vec![
            item.bar_mark.clone(),
            item.diameter_mm.to_string(),
            item.count.to_string(),
            sp_cell.clone(),
            format!("{single_len:.2}"),
            format!("{total_len:.2}"),
            format!("{unit_mass:.3}"),
            format!("{total_mass:.2}"),
        ]);

        eng_table.add_row(TableRow {
            id: format!("poz_{}", idx + 1),
            cells: vec![
                TableCell {
                    value: TableCellValue::Text(item.bar_mark.clone()),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(item.diameter_mm as f64, EngineeringUnit::Mm)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Integer(item.count as i64),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Text(sp_cell),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(single_len, EngineeringUnit::M)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(total_len, EngineeringUnit::M)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Number(unit_mass),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(total_mass, EngineeringUnit::Kg)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
            ],
        });
    }

    let grand_len: f64 = total_length_by_diameter_m.values().sum();
    raw_rows.push(vec![
        "TOTAL".to_string(),
        "-".to_string(),
        "-".to_string(),
        "-".to_string(),
        "-".to_string(),
        format!("{grand_len:.2}"),
        "-".to_string(),
        format!("{grand_total_steel_mass_kg:.2}"),
    ]);

    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::CreateTable {
            insertion_point_m: [
                req.table_insertion_point_m[0],
                req.table_insertion_point_m[1],
                0.0,
            ],
            title: Some(
                req.table_title
                    .clone()
                    .unwrap_or_else(|| "BAR BENDING SCHEDULE (Donati Metraj Tablosu)".into()),
            ),
            headers,
            table_rows: raw_rows,
            column_widths_m: vec![1.6, 1.4, 1.2, 1.8, 2.0, 2.0, 2.2, 2.2],
            row_height_m: text_h * 2.2,
            text_height_m: text_h,
            table_style: None,
            merged_ranges: None,
            layer: "S-REIN-SCHD".to_string(),
            color_index: None,
        },
        autocad_supported: true,
        handle_role: Civil2dHandleRole::RebarTableTail,
    });

    Ok(CompiledCivil2dPlan {
        workflow_name: "rebar_annotation_and_bar_schedule",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::RebarSchedule {
            total_length_by_diameter_m,
            total_mass_by_diameter_kg,
            grand_total_steel_mass_kg,
            bar_schedule_table: eng_table,
            created_rebar_handles: Vec::new(),
            created_callout_handles: Vec::new(),
            created_table_handles: Vec::new(),
        },
    })
}

// =============================================================================
// #90 Compiler: Structural Sheet Compose
// =============================================================================

fn iso_sheet_dimensions_mm(sheet_size: &str, orientation: &str) -> Result<(f64, f64), DxfError> {
    let (w, h) = match sheet_size.trim().to_ascii_uppercase().as_str() {
        "ISO_A0" => (1189.0, 841.0),
        "ISO_A1" => (841.0, 594.0),
        "ISO_A2" => (594.0, 420.0),
        "ISO_A3" => (420.0, 297.0),
        "ISO_A4" => (297.0, 210.0),
        other => {
            return Err(DxfError::MutationError(format!(
                "Unsupported sheet_size '{other}'; expected ISO_A0..ISO_A4"
            )));
        }
    };
    match orientation.trim().to_ascii_lowercase().as_str() {
        "landscape" => Ok((w, h)),
        "portrait" => Ok((h, w)),
        other => Err(DxfError::MutationError(format!(
            "Unsupported sheet orientation '{other}'; expected 'landscape' or 'portrait'"
        ))),
    }
}

fn compile_structural_sheet(
    req: &StructuralSheetComposeRequest,
) -> Result<CompiledCivil2dPlan, DxfError> {
    ensure_finite_pt2(req.origin_m, "sheet.origin_m")?;
    let scale_denom = ensure_pos(req.drawing_scale, "drawing_scale")?;
    let (w_mm, h_mm) = iso_sheet_dimensions_mm(&req.sheet_size, &req.orientation)?;

    for required in ["PROJECT_NAME", "SHEET_NO", "SHEET_TITLE", "SCALE"] {
        let missing = req
            .titleblock_attributes
            .get(required)
            .is_none_or(|v| v.trim().is_empty());
        if missing {
            return Err(DxfError::MutationError(format!(
                "titleblock_attributes requires non-empty '{required}'"
            )));
        }
    }

    let mm_to_model = 0.001 * scale_denom;
    let sheet_w = w_mm * mm_to_model;
    let sheet_h = h_mm * mm_to_model;
    let x0 = req.origin_m[0];
    let y0 = req.origin_m[1];

    // ISO 5457 margins: 20 mm left filing, 10 mm top/right/bottom
    let left_m = 20.0 * mm_to_model;
    let margin_m = 10.0 * mm_to_model;
    let ix0 = x0 + left_m;
    let iy0 = y0 + margin_m;
    let ix1 = x0 + sheet_w - margin_m;
    let iy1 = y0 + sheet_h - margin_m;

    let tb_w = (185.0 * mm_to_model).min(0.45 * (ix1 - ix0));
    let tb_h = (55.0 * mm_to_model).min(0.25 * (iy1 - iy0));
    let tb_x0 = ix1 - tb_w;
    let tb_y0 = iy0;
    let titleblock_bbox_m = [tb_x0, tb_y0, ix1, iy0 + tb_h];
    let notes_gap = 5.0 * mm_to_model;
    let usable_drawing_area_bbox_m = [ix0, iy0, tb_x0 - notes_gap, iy1];

    let sheet_layer = req
        .sheet_layer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("S-TTLB");

    let mut ops = Vec::new();
    let mut bootstrapped_layers = Vec::new();
    push_linetypes(&mut ops, &["CENTER", "DASHED"]);
    push_layer(&mut ops, sheet_layer, 7, None);
    bootstrapped_layers.push(sheet_layer.to_string());

    if req.bootstrap_standard_layers {
        let std_layers: [(&str, i16, Option<&str>); 9] = [
            ("S-GRID", 8, Some("CENTER")),
            ("S-COLS", 3, None),
            ("S-WALL", 4, None),
            ("S-BEAM", 2, None),
            ("S-SLAB", 7, None),
            ("S-FNDN", 5, None),
            ("S-REIN", 1, None),
            ("S-DIMS", 3, None),
            ("S-ANNO", 7, None),
        ];
        for (lname, color, lt) in std_layers {
            push_layer(&mut ops, lname, color, lt);
            bootstrapped_layers.push(lname.to_string());
        }
    }

    // Define CEMP_TITLEBLOCK normalized in titleblock coordinates (bottom-left at [0,0], width tb_w, height tb_h)
    let att_h = 3.2 * mm_to_model;
    let attdefs = vec![
        DxfAttdefSpec {
            tag: "PROJECT_NAME".into(),
            prompt: "Project Name".into(),
            default_value: "-".into(),
            position_m: [0.05 * tb_w, 0.78 * tb_h, 0.0],
            height_m: att_h,
            is_constant: Some(false),
            is_preset: Some(false),
            layer: Some("0".into()),
        },
        DxfAttdefSpec {
            tag: "SHEET_TITLE".into(),
            prompt: "Sheet Title".into(),
            default_value: "-".into(),
            position_m: [0.05 * tb_w, 0.52 * tb_h, 0.0],
            height_m: att_h,
            is_constant: Some(false),
            is_preset: Some(false),
            layer: Some("0".into()),
        },
        DxfAttdefSpec {
            tag: "SHEET_NO".into(),
            prompt: "Sheet No".into(),
            default_value: "S-101".into(),
            position_m: [0.05 * tb_w, 0.22 * tb_h, 0.0],
            height_m: att_h * 1.2,
            is_constant: Some(false),
            is_preset: Some(false),
            layer: Some("0".into()),
        },
        DxfAttdefSpec {
            tag: "SCALE".into(),
            prompt: "Scale".into(),
            default_value: "1:50".into(),
            position_m: [0.48 * tb_w, 0.22 * tb_h, 0.0],
            height_m: att_h,
            is_constant: Some(false),
            is_preset: Some(false),
            layer: Some("0".into()),
        },
        DxfAttdefSpec {
            tag: "REVISION".into(),
            prompt: "Revision".into(),
            default_value: "R0".into(),
            position_m: [0.78 * tb_w, 0.22 * tb_h, 0.0],
            height_m: att_h,
            is_constant: Some(false),
            is_preset: Some(false),
            layer: Some("0".into()),
        },
    ];
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::BlockDefine {
            block_name: "CEMP_TITLEBLOCK".to_string(),
            base_point_m: Some([0.0, 0.0, 0.0]),
            source_handles: None,
            inline_entities: Some(vec![DxfMutationOp::CreateLwPolyline {
                vertices: vec![
                    DxfVertex2D {
                        x_m: 0.0,
                        y_m: 0.0,
                        bulge: 0.0,
                    },
                    DxfVertex2D {
                        x_m: tb_w,
                        y_m: 0.0,
                        bulge: 0.0,
                    },
                    DxfVertex2D {
                        x_m: tb_w,
                        y_m: tb_h,
                        bulge: 0.0,
                    },
                    DxfVertex2D {
                        x_m: 0.0,
                        y_m: tb_h,
                        bulge: 0.0,
                    },
                ],
                is_closed: true,
                layer: "0".to_string(),
                elevation_m: 0.0,
                color_index: None,
            }]),
            attribute_definitions: Some(attdefs),
            source_entity_disposition: None,
            overwrite_existing: Some(true),
        },
        autocad_supported: false,
        handle_role: Civil2dHandleRole::NoHandle,
    });

    // Outer cut sheet frame & inner drawing border
    push_lwpolyline(
        &mut ops,
        Civil2dHandleRole::SheetFrame,
        &[
            [x0, y0],
            [x0 + sheet_w, y0],
            [x0 + sheet_w, y0 + sheet_h],
            [x0, y0 + sheet_h],
        ],
        true,
        sheet_layer,
        Some(8),
    );
    push_lwpolyline(
        &mut ops,
        Civil2dHandleRole::SheetFrame,
        &[[ix0, iy0], [ix1, iy0], [ix1, iy1], [ix0, iy1]],
        true,
        sheet_layer,
        Some(7),
    );

    // ISO grid zone tick marks (1..8 horizontal, A..F vertical)
    for i in 1..8 {
        let zx = ix0 + (i as f64) / 8.0 * (ix1 - ix0);
        push_line(
            &mut ops,
            Civil2dHandleRole::SheetFrame,
            [zx, iy1, 0.0],
            [zx, iy1 + margin_m, 0.0],
            sheet_layer,
            Some(8),
        );
        push_line(
            &mut ops,
            Civil2dHandleRole::SheetFrame,
            [zx, y0, 0.0],
            [zx, iy0, 0.0],
            sheet_layer,
            Some(8),
        );
    }
    for j in 1..6 {
        let zy = iy0 + (j as f64) / 6.0 * (iy1 - iy0);
        push_line(
            &mut ops,
            Civil2dHandleRole::SheetFrame,
            [ix1, zy, 0.0],
            [ix1 + margin_m, zy, 0.0],
            sheet_layer,
            Some(8),
        );
        push_line(
            &mut ops,
            Civil2dHandleRole::SheetFrame,
            [x0, zy, 0.0],
            [ix0, zy, 0.0],
            sheet_layer,
            Some(8),
        );
    }

    // Insert CEMP_TITLEBLOCK
    ops.push(Civil2dCompiledOp {
        op: DxfMutationOp::InsertBlock {
            block_name: "CEMP_TITLEBLOCK".to_string(),
            insertion_point_m: [tb_x0, tb_y0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation_deg: 0.0,
            layer: sheet_layer.to_string(),
            attributes: req.titleblock_attributes.clone(),
        },
        autocad_supported: true,
        handle_role: Civil2dHandleRole::SheetTitleblockInsert,
    });

    // Optional general notes column above titleblock/revision area (cleanly inside right panel)
    let mut notes_y = iy1 - 6.0 * mm_to_model;
    let note_th = 2.8 * mm_to_model;
    if !req.general_notes.is_empty() {
        push_text(
            &mut ops,
            Civil2dHandleRole::SheetNotesText,
            "GENERAL STRUCTURAL NOTES:".to_string(),
            [tb_x0 + 2.0 * mm_to_model, notes_y, 0.0],
            note_th * 1.15,
            0.0,
            sheet_layer,
            None,
        );
        for (i, note) in req.general_notes.iter().enumerate() {
            notes_y -= note_th * 1.8;
            push_text(
                &mut ops,
                Civil2dHandleRole::SheetNotesText,
                format!("{}. {}", i + 1, note),
                [tb_x0 + 2.0 * mm_to_model, notes_y, 0.0],
                note_th,
                0.0,
                sheet_layer,
                None,
            );
        }
    }

    if req.include_layer_legend {
        notes_y -= note_th * 2.5;
        push_text(
            &mut ops,
            Civil2dHandleRole::SheetNotesText,
            "LAYERS: S-GRID / S-COLS / S-WALL / S-BEAM / S-SLAB / S-FNDN / S-REIN".to_string(),
            [tb_x0 + 2.0 * mm_to_model, notes_y, 0.0],
            note_th * 0.85,
            0.0,
            sheet_layer,
            Some(8),
        );
    }

    // Optional Revision Table stacked directly above titleblock (placed near end, creates 1 handle in AutoCAD)
    if !req.revisions.is_empty() {
        let rev_row_h = 6.0 * mm_to_model;
        let rev_total_h = ((req.revisions.len() + 2) as f64) * rev_row_h;
        let rev_y = tb_y0 + tb_h + rev_total_h;
        let rev_rows: Vec<Vec<String>> = req
            .revisions
            .iter()
            .map(|r| {
                vec![
                    r.rev.clone(),
                    r.date.clone(),
                    r.description.clone(),
                    r.author.clone().unwrap_or_else(|| "-".into()),
                ]
            })
            .collect();
        ops.push(Civil2dCompiledOp {
            op: DxfMutationOp::CreateTable {
                insertion_point_m: [tb_x0, rev_y, 0.0],
                title: Some("REVISION HISTORY".to_string()),
                headers: vec![
                    "REV".into(),
                    "DATE".into(),
                    "DESCRIPTION".into(),
                    "BY".into(),
                ],
                table_rows: rev_rows,
                column_widths_m: vec![0.14 * tb_w, 0.22 * tb_w, 0.48 * tb_w, 0.16 * tb_w],
                row_height_m: rev_row_h,
                text_height_m: note_th * 0.85,
                table_style: None,
                merged_ranges: None,
                layer: sheet_layer.to_string(),
                color_index: None,
            },
            autocad_supported: true,
            handle_role: Civil2dHandleRole::SheetRevisionTable,
        });
    }

    Ok(CompiledCivil2dPlan {
        workflow_name: "structural_sheet_compose",
        compiled_ops: ops,
        analytical_summary: Civil2dAnalyticalSummary::StructuralSheet {
            sheet_size: req.sheet_size.to_ascii_uppercase(),
            sheet_width_m: sheet_w,
            sheet_height_m: sheet_h,
            usable_drawing_area_bbox_m,
            titleblock_bbox_m,
            bootstrapped_layers,
            frame_handles: Vec::new(),
            titleblock_insert_handle: None,
            revision_table_handle: None,
            notes_mtext_handles: Vec::new(),
        },
    })
}
