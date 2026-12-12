//! # CEMP DASK Adapter Crate (`cemp-dask`)
//!
//! Isolated converter and validator for DASK competition `engineering-v1`
//! (`1.0.0`–`1.4.0`) models. Keeps generic CEMP core crates (`cemp-structural`,
//! `cemp-adapter-api`, `cemp-project`) independent of DASK-specific conventions.

mod analysis_inputs;
pub mod assembly_schedule;
pub mod calibration;
pub mod converter;
pub mod error;
pub mod extended_mapping;
pub mod id_map;
pub mod provenance_chain;
pub mod readiness;
pub mod reconciliation;
pub mod schema;
pub mod stock;
pub mod units;
pub mod validation;

pub use assembly_schedule::{
    build_dask_assembly_schedule, DaskAssemblyScheduleOptions, DaskAssemblyScheduleReport,
};
pub use calibration::{
    apply_dask_calibration_update, DaskCalibrationProvenanceSummary, DaskCalibrationUpdateReport,
    DaskCalibrationUpdateRequest,
};
pub use converter::{
    convert_dask_to_cemp, ConversionCompleteness, DaskConversionOutput, DaskDiagnostic,
    DaskIntermediateModel, DaskInventorySummary, EntityConversionRecord, EntityDispositionStatus,
    IntermediateAccessOpening, IntermediateGeometryDetails, IntermediateJoint, IntermediateLevel,
    IntermediateMassRange, IntermediateNode, IntermediatePanel, IntermediatePhysicalBox,
    IntermediateRod, IntermediateSection, IntermediateStock, DASK_INTERMEDIATE_SCHEMA_VERSION,
};
pub use error::DaskError;
pub use extended_mapping::{
    convert_accelerogram_g_samples_to_mps2, convert_dask_intermediate_to_extended,
    convert_dask_to_extended_model, parse_and_convert_dask_to_extended_file,
    parse_and_convert_dask_to_extended_str, DaskAccelerogramInput, DaskExtendedConversionOptions,
    DaskExtendedConversionResult, DaskExtendedMappingSummary, DaskFaceOffsetJointCouplingOptions,
    DaskJointStiffnessOverride, DaskOrthotropicMaterialOverride,
};
pub use id_map::{DaskEntityIdMap, DaskEntityKind, IdMapEntry};
pub use provenance_chain::{
    verify_and_register_dask_workflow_artifacts, verify_dask_cross_artifact_provenance,
    verify_dask_extended_workflow, DaskCrossArtifactProvenanceBundle,
    DaskCrossArtifactVerificationReport, DaskWorkflowArtifactPaths,
    DASK_PROVENANCE_CHAIN_SCHEMA_VERSION,
};
pub use readiness::{
    audit_dask_engineering_readiness, cross_check_dask_source_vs_extended, sha256_file_hex,
    DaskBridgeAxisInference, DaskFullReadinessReport, DaskSourceCrossCheckSummary,
    DaskSourceHardwareItem, DaskSourceJointSummary,
};
pub use reconciliation::{
    compare_dask_models, reconcile_dask_mass_and_stock, DaskCompetitionRuleCheck,
    DaskDesignRelationsAudit, DaskLayoutDeltaItem, DaskMassAndStockReport, DaskMassComplianceBand,
    DaskMassReconciliationOptions, DaskRevisionComparisonReport, DaskWallAssemblyAudit,
};
pub use schema::{
    DaskAccessOpening, DaskAnalysisSegment, DaskBridgeAssembly, DaskColumnLine, DaskConnectionEdge,
    DaskCoordinates, DaskCutPlane, DaskDesignRelation, DaskDesignRelationBasis,
    DaskDesignRelationScope, DaskDesignRelationSource, DaskDrawing, DaskDrawingDetail,
    DaskDrawingGridAxis, DaskDrawingSection, DaskFloorCheck, DaskFloorPlate, DaskGeometryDetails,
    DaskInputRecord, DaskJoint, DaskLevel, DaskMassEstimate, DaskModel, DaskNode,
    DaskPanelLocalAxes, DaskPart, DaskPhysicalBox, DaskProvenance, DaskRodEnd, DaskSchemaVersion,
    DaskSection, DaskStock, DaskUnits, DaskWallAssembly,
};
pub use units::{
    box_size_mm_to_si, deg_to_radians, grams_to_kilograms, gravity_g_to_mps2,
    mm_positive_to_meters, mm_to_meters, parse_unit_with_dimension, point_mm_to_meters,
    rectangular_section_mm_to_si,
};
pub use validation::validate_dask_model;

use std::path::Path;

/// Parses, validates, and converts a DASK `engineering-v1` JSON payload string.
pub fn parse_and_convert_dask_str(json: &str) -> Result<DaskConversionOutput, DaskError> {
    let model: DaskModel =
        serde_json::from_str(json).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let schema_version = validate_dask_model(&model)?;
    convert_dask_to_cemp(&model, schema_version, Some(json.as_bytes()))
}

/// Reads, parses, validates, and converts a DASK `engineering-v1` JSON file (read-only).
pub fn parse_and_convert_dask_file(path: &Path) -> Result<DaskConversionOutput, DaskError> {
    let bytes = std::fs::read(path).map_err(|e| DaskError::Io(e.to_string()))?;
    let json = std::str::from_utf8(&bytes).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let model: DaskModel =
        serde_json::from_str(json).map_err(|e| DaskError::JsonParse(e.to_string()))?;
    let schema_version = validate_dask_model(&model)?;
    convert_dask_to_cemp(&model, schema_version, Some(&bytes))
}
