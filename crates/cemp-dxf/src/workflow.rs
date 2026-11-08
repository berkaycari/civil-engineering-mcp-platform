use crate::{
    export_dxf_file, import_dxf_file, DxfDrawingUnits, DxfError, DxfExportOptions,
    DxfImportOptions, DxfPolylineEncoding, ImportPolicy, UnsupportedEntityWarning,
};
use cemp_geometry::{validate_model, GeometricTolerance, GeometryModel, ValidationReport};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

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
    pub manifest_registration: ManifestRegistrationStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ManifestRegistrationStatus {
    NotAttempted,
    Succeeded,
    Failed { reason: String },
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
        let layers = imported
            .model
            .entities()
            .iter()
            .filter(|entity| layer.is_none_or(|value| entity.layer() == value))
            .map(|entity| entity.layer().to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let warnings = imported
            .warnings
            .into_iter()
            .filter(|warning| layer.is_none_or(|value| warning.layer == value))
            .collect();
        Ok(DxfInspectionReport {
            units: imported.units,
            entity_count,
            layers,
            entity_types,
            warnings,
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
        let output_path = output_path.as_ref();
        let temporary_path = temporary_output_path(output_path)?;
        if let Err(error) = export_dxf_file(
            &imported.model,
            &temporary_path,
            &DxfExportOptions {
                units: options.export_units,
                polyline_encoding: options.polyline_encoding,
            },
        ) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }
        verify_readback(&temporary_path, &imported.model, &options.import.tolerance)?;
        replace_verified_output(&temporary_path, output_path)?;
        Ok(DxfWorkflowReport {
            source_units: imported.units,
            export_units: options.export_units,
            imported_entity_count: imported.model.len(),
            layers,
            warnings: imported.warnings,
            validation,
            exported: true,
            readback_verified: true,
            manifest_registration: ManifestRegistrationStatus::NotAttempted,
        })
    }
}

fn verify_readback(
    temporary_path: &Path,
    expected: &GeometryModel,
    tolerance: &GeometricTolerance,
) -> Result<(), DxfError> {
    let readback = import_dxf_file(
        temporary_path,
        &DxfImportOptions {
            policy: ImportPolicy::Strict,
            unit_override: None,
            tolerance: *tolerance,
        },
    );
    let verified = readback
        .map(|result| models_equivalent(expected, &result.model, tolerance))
        .unwrap_or(false);
    if !verified {
        let _ = fs::remove_file(temporary_path);
        return Err(DxfError::ExportVerificationFailed(
            "exported DXF did not preserve supported geometry or metadata".into(),
        ));
    }
    Ok(())
}

fn temporary_output_path(output_path: &Path) -> Result<std::path::PathBuf, DxfError> {
    let parent = output_path
        .parent()
        .ok_or_else(|| DxfError::ExportError("output path has no parent directory".into()))?;
    let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    Ok(parent.join(format!(
        ".{}.cemp-tmp-{}-{}",
        output_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("dxf"),
        std::process::id(),
        sequence
    )))
}

fn replace_verified_output(temporary_path: &Path, output_path: &Path) -> Result<(), DxfError> {
    let backup_path = output_path.with_extension(format!(
        "cemp-backup-{}",
        TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let had_existing = output_path.exists();
    if had_existing {
        if let Err(error) = fs::rename(output_path, &backup_path) {
            let _ = fs::remove_file(temporary_path);
            return Err(DxfError::ExportError(format!(
                "could not stage existing output: {error}"
            )));
        }
    }
    if let Err(error) = fs::rename(temporary_path, output_path) {
        if had_existing {
            let _ = fs::rename(&backup_path, output_path);
        }
        let _ = fs::remove_file(temporary_path);
        return Err(DxfError::ExportError(format!(
            "could not replace output after verification: {error}"
        )));
    }
    if had_existing {
        if let Err(error) = fs::remove_file(&backup_path) {
            let _ = fs::remove_file(output_path);
            let restored = fs::rename(&backup_path, output_path);
            let detail = match restored {
                Ok(()) => format!("could not remove output backup: {error}"),
                Err(restore_error) => format!(
                    "could not remove output backup: {error}; restoring previous output failed: {restore_error}"
                ),
            };
            return Err(DxfError::ExportError(detail));
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::verify_readback;
    use cemp_geometry::{GeometricTolerance, GeometryModel};
    use std::fs;

    #[test]
    fn failed_readback_does_not_touch_existing_target() {
        let directory = std::env::temp_dir().join(format!("cemp_readback_{}", std::process::id()));
        let _ = fs::create_dir_all(&directory);
        let temporary = directory.join("temporary.dxf");
        let target = directory.join("target.dxf");
        fs::write(&temporary, b"invalid dxf").unwrap();
        fs::write(&target, b"previous target").unwrap();

        assert!(verify_readback(
            &temporary,
            &GeometryModel::new(),
            &GeometricTolerance::default()
        )
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"previous target");
        assert!(!temporary.exists());
        let _ = fs::remove_dir_all(directory);
    }
}
