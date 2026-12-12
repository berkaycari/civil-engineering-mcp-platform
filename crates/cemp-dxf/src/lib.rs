//! # CEMP DXF Adapter
//!
//! Headless DXF parsing, entity adaptation, unit normalization, and serialization
//! for the Civil Engineering MCP Platform.
//!
//! ## Architecture Principles:
//! 1. **Encapsulated Dependency:** The underlying DXF serialization engine (`dxf` crate)
//!    is completely hidden behind CEMP's geometry domain types (`cemp-geometry`).
//! 2. **Unit Discipline:** Drawings with `$INSUNITS` are converted into canonical SI meters.
//!    Unitless drawings require an explicit caller-provided override.
//! 3. **Non-Silent Diagnostics:** Unsupported entities and tilted 3D coordinates produce
//!    structured diagnostics rather than being silently discarded or flattened.
//!
//! The [`DxfWorkflow`] facade provides deterministic inspection and an
//! import -> validate -> export -> reopen/readback path. Supported geometry is
//! LINE, CIRCLE, ARC, LWPOLYLINE, and planar legacy 2D POLYLINE. Unsupported
//! entities remain explicit strict errors or permissive warnings.

pub mod analysis;
pub mod cad_model;
pub mod civil2d;
pub mod coverage;
pub mod drawing_intent;
pub mod error;
pub mod mutation;
pub mod query;
pub mod raw_scan;
pub mod reader;
pub mod units;
pub mod workflow;
pub mod writer;

pub use analysis::{
    analyze_dxf_intersections_and_osnaps, audit_dxf_dimension_measurement_truth,
    audit_dxf_drawing_preflight_and_completeness, audit_dxf_layer_usage_and_orphans,
    audit_dxf_standards_and_bylayer, audit_dxf_topology_gaps_overlaps_and_collisions,
    build_bom_engineering_table, build_extracted_engineering_table,
    build_layer_quantity_engineering_table, crosscheck_dxf_annotations_and_quantities,
    diff_dxf_drawings, extract_dxf_block_attributes_bom, extract_dxf_table_to_engineering_table,
    find_text_pattern_spans, glob_match, inspect_dxf_extents_and_outliers,
    measure_dxf_angle_and_curvature, measure_dxf_area_and_perimeter, measure_dxf_curves,
    measure_dxf_distance, measure_dxf_section_properties_2d, parse_engineering_callout_text,
    replace_text_pattern, select_and_filter_dxf_entities,
    summarize_dxf_layer_and_entity_quantities, validate_dxf_boundary_closure_and_islands,
    DxfAngleAndCurvatureReport, DxfAnnotationCrosscheckDiscrepancy, DxfAnnotationCrosscheckMatch,
    DxfAnnotationCrosscheckReport, DxfAreaAndPerimeterReport, DxfBbox2, DxfBlockAttributeBomReport,
    DxfBomGroupRow, DxfBoundaryClosureReport, DxfBoundaryGapDiagnostic, DxfByLayerViolation,
    DxfCurveIntersection, DxfCurveMeasurementEntity, DxfCurveMeasurementsReport, DxfDimensionDelta,
    DxfDimensionTruthAuditReport, DxfDimensionTruthFinding, DxfDistanceReport,
    DxfEntityRevisionDiff, DxfExtentsAndOutliersReport, DxfExtractedBlockInstance, DxfFenceHit,
    DxfLayerQuantityRow, DxfLayerQuantitySummaryReport, DxfLayerUsageAuditReport,
    DxfLayerUsageRecord, DxfMeasureAndAnalyzeReport, DxfOsnapPoint, DxfOutlierEntityRecord,
    DxfPreflightReport, DxfRevisionDiffReport, DxfSectionPropertiesReport,
    DxfSelectAndFilterReport, DxfSelectAndFilterRequest, DxfSelectionFilter,
    DxfSelfIntersectionDiagnostic, DxfStandardsAuditOptions, DxfStandardsAuditReport,
    DxfTableExtractReport, DxfTextDiffEntry, DxfTextMatchRecord, DxfTopologyQaReport,
    DxfUnboundAnnotation, ParsedCalloutQuantity, QaCoverageLane, QaCoverageStatus,
    QaPreflightIssue,
};
pub use cad_model::{
    convert_dxf_entity, convert_raw_hatch, expand_block_hierarchy_checked,
    extract_block_definitions, extract_layer_records, resolve_drawing_units,
    strip_mtext_formatting, DxfAttributeDefinitionInfo, DxfAttributeInfo, DxfBlockDefinition,
    DxfCadEntity, DxfCadEntityKind, DxfDimensionSubtype, DxfLayerRecord, DxfVertex2D, DxfVertex3D,
};
pub use civil2d::{
    apply_dxf_civil2d, compile_civil2d_workflow, format_elevation_string, preview_dxf_civil2d,
    Civil2dAnalyticalSummary, Civil2dCompiledOp, Civil2dHandleRole, Civil2dWorkflowRequest,
    CompiledCivil2dPlan, DetailCalloutSpec, DxfCivil2dApplyReport, DxfCivil2dApplyRequest,
    DxfCivil2dPreviewRequest, DxfCivil2dPreviewResponse, ElevationMarkerSpec,
    FoundationAndFootingPlanDraftRequest, GridAxisSpec, IsolatedFootingSpec, NorthArrowSpec,
    PileCapSpec, PlanBeamSpec, PlanColumnSpec, PlanShearWallSpec, PlanSlabOpeningSpec,
    PlanSlabSpec, RebarAnnotationAndBarScheduleRequest, RebarItemSpec, SectionCutSpec,
    SectionElevationAndDetailCalloutsRequest, SheetRevisionEntry, StripFootingSpec,
    StructuralGridGenerateRequest, StructuralPlanElementsDraftRequest,
    StructuralSheetComposeRequest, ALLOWED_REBAR_DIAMETERS_MM, DEFAULT_STEEL_DENSITY_KG_M3,
};
pub use coverage::{
    analyze_dxf_read_coverage, evaluate_custom_object_capability, DxfCoverageBucket,
    DxfCoverageStatus, DxfCustomObjectCapability, DxfGeometry3dSummary, DxfMissingAssetDiagnostic,
    DxfNestedOccurrence, DxfReadCoverageReport, DxfXrefDependencyStatus,
};
pub use drawing_intent::{
    apply_isolated_drawing_revision, execute_checked_drawing_deliverable,
    preview_isolated_drawing_revision, validate_drawing_intent_inputs,
    CheckedDrawingDeliverableReport, DrawingDeliverableIntent, DrawingIntentPreflight,
    IsolatedRevisionApplyReport, IsolatedRevisionPreview, MissingDrawingInputItem,
};
pub use error::{DxfError, UnsupportedEntityWarning};
pub use mutation::{
    apply_dxf_batch, apply_dxf_checkpoint_manage, compute_dxf_plan_sha256, list_dxf_checkpoints,
    list_dxf_layouts, list_dxf_named_views, list_dxf_viewports, parse_cadx4_scale_ratio,
    preview_dxf_batch, preview_dxf_checkpoint_manage, DxfAttdefSpec, DxfBatchApplyReport,
    DxfBatchApplyRequest, DxfBatchPreviewRequest, DxfBatchPreviewResponse, DxfBlockAttributeUpdate,
    DxfCheckpointEntry, DxfCheckpointManageApplyRequest, DxfCheckpointManageApplyResponse,
    DxfCheckpointManagePreviewRequest, DxfCheckpointManagePreviewResponse, DxfChunkExecutionRecord,
    DxfLayoutRecord, DxfModifyWhereAction, DxfMutationOp, DxfNamedView2dRecord, DxfTableCellPatch,
    DxfTableMergeRange, DxfViewportRecord, ALLOWED_DRAFTING_SYSVARS,
    DEFAULT_DXF_MUTATION_CHUNK_SIZE, DXF_BATCH_APPLY_TOKEN_DOMAIN, DXF_CHECKPOINT_TOKEN_DOMAIN,
    MAX_DXF_BATCH_TOTAL_OPERATIONS, MAX_DXF_MUTATION_CHUNK_SIZE,
};
pub use query::{
    inspect_dxf_blocks_and_text, load_dxf_document, query_dxf_entities, DxfBboxQuery,
    DxfBlocksAndTextReport, DxfBlocksAndTextRequest, DxfPropertyFilter, DxfQueryRequest,
    DxfQueryResponse, DEFAULT_DXF_QUERY_LIMIT, MAX_DXF_QUERY_LIMIT,
};
pub use raw_scan::{
    classify_dxf_entity, compute_bytes_sha256, scan_raw_dxf_bytes, DxfEntitySupportClass,
    DxfOrderedEntityToken, DxfPreservationSummary, DxfRawCodePair, RawDxfScan, RawHatchEntity,
    RawLayerMeta, RawPreservedEntity,
};
pub use reader::{DxfImportOptions, DxfReader, ImportPolicy, ImportResult};
pub use units::DxfDrawingUnits;
pub use workflow::{
    DxfInspectionReport, DxfReplacementStrategy, DxfWorkflow, DxfWorkflowOptions,
    DxfWorkflowReport, EntityTypeCount, ManifestRegistrationStatus, WarningGroup,
};
pub use writer::{DxfExportOptions, DxfPolylineEncoding, DxfWriter};

/// Convenience function to import DXF from file.
pub fn import_dxf_file(
    path: impl AsRef<std::path::Path>,
    options: &DxfImportOptions,
) -> Result<ImportResult, DxfError> {
    DxfReader::read_from_file(path, options)
}

/// Convenience function to export geometry model to DXF file.
pub fn export_dxf_file(
    model: &cemp_geometry::GeometryModel,
    path: impl AsRef<std::path::Path>,
    options: &DxfExportOptions,
) -> Result<(), DxfError> {
    DxfWriter::write_to_file(model, path, options)
}
