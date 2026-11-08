use crate::{
    export_dxf_file, import_dxf_file, DxfDrawingUnits, DxfError, DxfExportOptions,
    DxfImportOptions, DxfPolylineEncoding, ImportPolicy, UnsupportedEntityWarning,
};
use cemp_geometry::{validate_model, GeometricTolerance, GeometryModel, ValidationReport};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct DxfWorkflowOptions {
    pub import: DxfImportOptions,
    pub export_units: DxfDrawingUnits,
    pub polyline_encoding: DxfPolylineEncoding,
}

impl Default for DxfWorkflowOptions {
    fn default() -> Self {
        Self {
            import: DxfImportOptions::default(),
            export_units: DxfDrawingUnits::Millimeters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntityTypeCount {
    pub entity_type: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DxfInspectionReport {
    pub units: DxfDrawingUnits,
    pub entity_count: usize,
    pub layers: Vec<String>,
    pub entity_types: Vec<EntityTypeCount>,
    pub warnings: Vec<UnsupportedEntityWarning>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DxfWorkflowReport {
    pub source_units: DxfDrawingUnits,
    pub export_units: DxfDrawingUnits,
    pub imported_entity_count: usize,
    pub layers: Vec<String>,
    pub warnings: Vec<UnsupportedEntityWarning>,
    pub validation: ValidationReport,
    pub exported: bool,
    pub readback_verified: bool,
}

pub struct DxfWorkflow;

impl DxfWorkflow {
    pub fn inspect(
        input_path: impl AsRef<Path>,
        options: &DxfImportOptions,
        layer: Option<&str>,
    ) -> Result<DxfInspectionReport, DxfError> {
        let imported = import_dxf_file(input_path, options)?;
        let mut counts = BTreeMap::new();
        let mut entity_count = 0;
        for entity in imported.model.entities() {
            if layer.is_none_or(|value| entity.layer() == value) {
                entity_count += 1;
                *counts
                    .entry(entity.primitive.type_name().to_string())
                    .or_insert(0) += 1;
            }
        }
        let entity_types = counts
            .into_iter()
            .map(|(entity_type, count)| EntityTypeCount { entity_type, count })
            .collect();
        let layers = imported.model.layers();
        Ok(DxfInspectionReport {
            units: imported.units,
            entity_count,
            layers,
            entity_types,
            warnings: imported.warnings,
        })
    }

    pub fn execute(
        input_path: impl AsRef<Path>,
        output_path: impl AsRef<Path>,
        options: &DxfWorkflowOptions,
    ) -> Result<DxfWorkflowReport, DxfError> {
        let imported = import_dxf_file(input_path, &options.import)?;
        let validation = validate_model(&imported.model, &options.import.tolerance);
        let layers = imported.model.layers();
        export_dxf_file(
            &imported.model,
            &output_path,
            &DxfExportOptions {
                units: options.export_units,
                polyline_encoding: options.polyline_encoding,
            },
        )?;
        let readback = import_dxf_file(
            &output_path,
            &DxfImportOptions {
                policy: ImportPolicy::Strict,
                unit_override: None,
                tolerance: options.import.tolerance,
            },
        )?;
        let readback_verified =
            models_equivalent(&imported.model, &readback.model, &options.import.tolerance);
        if !readback_verified {
            return Err(DxfError::ExportVerificationFailed(
                "exported DXF did not preserve supported geometry or metadata".into(),
            ));
        }
        Ok(DxfWorkflowReport {
            source_units: imported.units,
            export_units: options.export_units,
            imported_entity_count: imported.model.len(),
            layers,
            warnings: imported.warnings,
            validation,
            exported: true,
            readback_verified,
        })
    }
}

fn models_equivalent(
    expected: &GeometryModel,
    actual: &GeometryModel,
    tolerance: &GeometricTolerance,
) -> bool {
    expected.len() == actual.len()
        && expected
            .entities()
            .iter()
            .zip(actual.entities())
            .all(|(left, right)| {
                left.metadata == right.metadata
                    && primitives_equivalent(&left.primitive, &right.primitive, tolerance)
            })
}

fn primitives_equivalent(
    expected: &cemp_geometry::GeometryPrimitive,
    actual: &cemp_geometry::GeometryPrimitive,
    tolerance: &GeometricTolerance,
) -> bool {
    use cemp_geometry::GeometryPrimitive;
    match (expected, actual) {
        (GeometryPrimitive::Line(a), GeometryPrimitive::Line(b)) => {
            a.start.approx_eq(&b.start, tolerance) && a.end.approx_eq(&b.end, tolerance)
        }
        (GeometryPrimitive::Circle(a), GeometryPrimitive::Circle(b)) => {
            a.center.approx_eq(&b.center, tolerance)
                && tolerance.approx_eq(a.radius.value(), b.radius.value())
        }
        (GeometryPrimitive::Arc(a), GeometryPrimitive::Arc(b)) => {
            a.center.approx_eq(&b.center, tolerance)
                && tolerance.approx_eq(a.radius.value(), b.radius.value())
                && tolerance.approx_eq(a.start_angle_rad, b.start_angle_rad)
                && tolerance.approx_eq(a.sweep_angle_rad(), b.sweep_angle_rad())
        }
        (GeometryPrimitive::Polyline(a), GeometryPrimitive::Polyline(b)) => {
            a.is_closed() == b.is_closed()
                && a.vertices().len() == b.vertices().len()
                && a.vertices().iter().zip(b.vertices()).all(|(left, right)| {
                    left.point().approx_eq(&right.point(), tolerance)
                        && tolerance.approx_eq(left.bulge_to_next(), right.bulge_to_next())
                })
        }
        _ => false,
    }
}
