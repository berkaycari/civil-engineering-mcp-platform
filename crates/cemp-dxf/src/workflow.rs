use crate::{
    analyze_dxf_read_coverage, import_dxf_file, DxfDrawingUnits, DxfError, DxfExportOptions,
    DxfImportOptions, DxfPolylineEncoding, DxfReadCoverageReport, DxfWriter, ImportPolicy,
    UnsupportedEntityWarning,
};
use cemp_geometry::{validate_model, GeometricTolerance, GeometryModel, ValidationReport};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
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
pub struct WarningGroup {
    pub entity_type: String,
    pub layer: String,
    pub reason: String,
    pub count: usize,
    pub sample_handles: Vec<String>,
}

fn warning_groups(warnings: &[UnsupportedEntityWarning]) -> Vec<WarningGroup> {
    let mut groups = BTreeMap::new();
    for w in warnings {
        let group = groups
            .entry((&w.entity_type, &w.layer, &w.reason))
            .or_insert_with(|| WarningGroup {
                entity_type: w.entity_type.clone(),
                layer: w.layer.clone(),
                reason: w.reason.clone(),
                count: 0,
                sample_handles: Vec::new(),
            });
        group.count += 1;
        if let Some(handle) = &w.handle {
            if group.sample_handles.len() < 5 && !group.sample_handles.contains(handle) {
                group.sample_handles.push(handle.clone());
            }
        }
    }
    groups.into_values().collect()
}

#[test]
fn groups_preserve_warning_occurrences_and_bound_unique_samples() {
    let mut input: Vec<_> = (0..10_000)
        .map(|i| UnsupportedEntityWarning {
            entity_type: "POINT".into(),
            layer: "A".into(),
            handle: Some((i / 2).to_string()),
            reason: "unsupported".into(),
        })
        .collect();
    input[0].layer = "B".into();
    let groups = warning_groups(&input);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].count, 9999);
    assert_eq!(groups[0].sample_handles, ["0", "1", "2", "3", "4"]);
    assert_eq!(groups[1].count, 1);
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DxfInspectionReport {
    pub warning_groups: Vec<WarningGroup>,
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
    pub replacement_strategy: DxfReplacementStrategy,
    pub manifest_registration: ManifestRegistrationStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DxfReplacementStrategy {
    AtomicRename,
    RollbackRename,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ManifestRegistrationStatus {
    NotAttempted,
    Succeeded,
    Failed { reason: String },
}

pub struct DxfWorkflow;

trait WorkflowFileSystem {
    fn create_temp(
        &mut self,
        directory: &Path,
    ) -> Result<(std::path::PathBuf, Box<dyn Write>), DxfError>;
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), DxfError>;
    fn remove_file(&mut self, path: &Path) -> Result<(), DxfError>;
}

struct StandardWorkflowFileSystem;

impl WorkflowFileSystem for StandardWorkflowFileSystem {
    fn create_temp(
        &mut self,
        directory: &Path,
    ) -> Result<(std::path::PathBuf, Box<dyn Write>), DxfError> {
        loop {
            let path = temporary_output_path(directory)?;
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((path, Box::new(file))),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(DxfError::ExportError(format!(
                        "could not create exclusive temporary output: {error}"
                    )))
                }
            }
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), DxfError> {
        fs::rename(from, to)
            .map_err(|error| DxfError::ExportError(format!("filesystem rename failed: {error}")))
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), DxfError> {
        fs::remove_file(path)
            .map_err(|error| DxfError::ExportError(format!("filesystem cleanup failed: {error}")))
    }
}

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
                let type_name = entity
                    .source_type()
                    .unwrap_or_else(|| entity.primitive.type_name());
                *counts.entry(type_name.to_string()).or_insert(0) += 1;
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
        let warnings: Vec<_> = imported
            .warnings
            .into_iter()
            .filter(|warning| layer.is_none_or(|value| warning.layer == value))
            .collect();
        Ok(DxfInspectionReport {
            warning_groups: warning_groups(&warnings),
            units: imported.units,
            entity_count,
            layers,
            entity_types,
            warnings,
        })
    }

    /// Runs scope-aware WF-02 read coverage inspection on a DXF file without flattening
    /// nested blocks, missing XREFs, or unsupported/3D entities.
    pub fn inspect_coverage(
        input_path: impl AsRef<Path>,
        max_depth: usize,
        max_occurrences: usize,
        filter_layers: Option<&[String]>,
    ) -> Result<DxfReadCoverageReport, DxfError> {
        let path = input_path.as_ref();
        let bytes = fs::read(path).map_err(|e| {
            DxfError::ParseError(format!("Failed to read DXF '{}': {e}", path.display()))
        })?;
        analyze_dxf_read_coverage(
            &bytes,
            path.parent(),
            max_depth,
            max_occurrences,
            filter_layers,
        )
    }

    pub fn execute(
        input_path: impl AsRef<Path>,
        output_path: impl AsRef<Path>,
        options: &DxfWorkflowOptions,
    ) -> Result<DxfWorkflowReport, DxfError> {
        let imported = import_dxf_file(input_path, &options.import)?;
        let mut filesystem = StandardWorkflowFileSystem;
        Self::execute_with_filesystem(imported, output_path.as_ref(), options, &mut filesystem)
    }

    fn execute_with_filesystem(
        imported: crate::reader::ImportResult,
        output_path: &Path,
        options: &DxfWorkflowOptions,
        filesystem: &mut dyn WorkflowFileSystem,
    ) -> Result<DxfWorkflowReport, DxfError> {
        let validation = validate_model(&imported.model, &options.import.tolerance);
        let layers = imported.model.layers();
        let directory = output_path
            .parent()
            .ok_or_else(|| DxfError::ExportError("output path has no parent directory".into()))?;
        let (temporary_path, mut temporary_file) = filesystem.create_temp(directory)?;
        let write_result = DxfWriter::write_to_writer(
            &imported.model,
            &mut temporary_file,
            &DxfExportOptions {
                units: options.export_units,
                polyline_encoding: options.polyline_encoding,
            },
        );
        if let Err(error) = write_result {
            return Err(cleanup_temporary_file(filesystem, &temporary_path, error));
        }
        drop(temporary_file);
        if let Err(error) =
            verify_readback(&temporary_path, &imported.model, &options.import.tolerance)
        {
            return Err(cleanup_temporary_file(filesystem, &temporary_path, error));
        }
        let replacement_strategy =
            replace_verified_output(filesystem, &temporary_path, output_path)?;
        Ok(DxfWorkflowReport {
            source_units: imported.units,
            export_units: options.export_units,
            imported_entity_count: imported.model.len(),
            layers,
            warnings: imported.warnings,
            validation,
            exported: true,
            readback_verified: true,
            replacement_strategy,
            manifest_registration: ManifestRegistrationStatus::NotAttempted,
        })
    }
}

fn cleanup_temporary_file(
    filesystem: &mut dyn WorkflowFileSystem,
    temporary_path: &Path,
    error: DxfError,
) -> DxfError {
    match filesystem.remove_file(temporary_path) {
        Ok(()) => error,
        Err(cleanup_error) => DxfError::ExportError(format!(
            "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
            temporary_path.display()
        )),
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
        return Err(DxfError::ExportVerificationFailed(
            "exported DXF did not preserve supported geometry or metadata".into(),
        ));
    }
    Ok(())
}

fn temporary_output_path(directory: &Path) -> Result<std::path::PathBuf, DxfError> {
    let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    Ok(directory.join(format!(".cemp-dxf-tmp-{}-{}", std::process::id(), sequence)))
}

fn replace_verified_output(
    filesystem: &mut dyn WorkflowFileSystem,
    temporary_path: &Path,
    output_path: &Path,
) -> Result<DxfReplacementStrategy, DxfError> {
    let had_existing = output_path.exists();
    if !had_existing {
        if let Err(error) = filesystem.rename(temporary_path, output_path) {
            let cleanup = filesystem.remove_file(temporary_path);
            return Err(match cleanup {
                Ok(()) => error,
                Err(cleanup_error) => DxfError::ExportError(format!(
                    "atomic replacement failed: {error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                    temporary_path.display()
                )),
            });
        }
        return Ok(DxfReplacementStrategy::AtomicRename);
    }
    let directory = output_path
        .parent()
        .ok_or_else(|| DxfError::ExportError("output path has no parent directory".into()))?;
    let (backup_path, backup_file) = filesystem.create_temp(directory)?;
    drop(backup_file);
    if let Err(error) = filesystem.remove_file(&backup_path) {
        return Err(match filesystem.remove_file(temporary_path) {
            Ok(()) => error,
            Err(cleanup_error) => DxfError::ExportError(format!(
                "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            )),
        });
    }
    if let Err(error) = filesystem.rename(output_path, &backup_path) {
        return Err(match filesystem.remove_file(temporary_path) {
            Ok(()) => error,
            Err(cleanup_error) => DxfError::ExportError(format!(
                "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            )),
        });
    }
    if let Err(replace_error) = filesystem.rename(temporary_path, output_path) {
        if let Err(restore_error) = filesystem.rename(&backup_path, output_path) {
            return Err(DxfError::ExportError(format!(
                "replacement failed: {replace_error}; recovery artifact preserved at '{}'; temporary artifact preserved at '{}'; restoration failed: {restore_error}",
                backup_path.display(),
                temporary_path.display()
            )));
        }
        if let Err(cleanup_error) = filesystem.remove_file(temporary_path) {
            return Err(DxfError::ExportError(format!(
                "replacement failed; previous output restored; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            )));
        }
        return Err(DxfError::ExportError(format!(
            "replacement failed after verification; previous output restored: {replace_error}"
        )));
    }
    if let Err(cleanup_error) = filesystem.remove_file(&backup_path) {
        if let Err(remove_error) = filesystem.remove_file(output_path) {
            return Err(DxfError::ExportError(format!(
                "replacement succeeded but backup cleanup failed; recovery artifact preserved at '{}'; new output removal failed: {remove_error}",
                backup_path.display()
            )));
        }
        if let Err(restore_error) = filesystem.rename(&backup_path, output_path) {
            return Err(DxfError::ExportError(format!(
                "replacement succeeded but backup cleanup failed; recovery artifact preserved at '{}'; restoration failed: {restore_error}",
                backup_path.display()
            )));
        }
        return Err(DxfError::ExportError(format!(
            "replacement rolled back after backup cleanup failure; previous output restored: {cleanup_error}"
        )));
    }
    Ok(DxfReplacementStrategy::RollbackRename)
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
    use super::{
        verify_readback, DxfError, DxfWorkflow, DxfWorkflowOptions, StandardWorkflowFileSystem,
        WorkflowFileSystem,
    };
    use cemp_geometry::{GeometricTolerance, GeometryModel};
    use std::fs::{self, OpenOptions};
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("injected DXF write failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct InjectedFilesystem {
        fail_write: bool,
        temp_count: usize,
        rename_count: usize,
        fail_rename_at: Vec<usize>,
    }

    impl WorkflowFileSystem for InjectedFilesystem {
        fn create_temp(&mut self, directory: &Path) -> Result<(PathBuf, Box<dyn Write>), DxfError> {
            let path = directory.join(format!(
                ".injected-{}-{}",
                std::process::id(),
                self.temp_count
            ));
            self.temp_count += 1;
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| DxfError::ExportError(error.to_string()))?;
            if self.fail_write {
                drop(file);
                fs::remove_file(&path).unwrap();
                Ok((path, Box::new(FailingWriter)))
            } else {
                Ok((path, Box::new(file)))
            }
        }

        fn rename(&mut self, from: &Path, to: &Path) -> Result<(), DxfError> {
            self.rename_count += 1;
            if self.fail_rename_at.contains(&self.rename_count) {
                return Err(DxfError::ExportError("injected rename failure".into()));
            }
            fs::rename(from, to).map_err(|error| DxfError::ExportError(error.to_string()))
        }

        fn remove_file(&mut self, path: &Path) -> Result<(), DxfError> {
            fs::remove_file(path).map_err(|error| DxfError::ExportError(error.to_string()))
        }
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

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
        assert!(temporary.exists());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn temporary_output_collision_does_not_overwrite_existing_file() {
        let directory = std::env::temp_dir().join(format!("cemp_collision_{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let sequence = super::TEMP_FILE_SEQUENCE.load(Ordering::Relaxed);
        let collision = directory.join(format!(".cemp-dxf-tmp-{}-{sequence}", std::process::id()));
        fs::write(&collision, b"protected").unwrap();
        let mut filesystem = StandardWorkflowFileSystem;
        let (created, file) = filesystem.create_temp(&directory).unwrap();
        drop(file);
        assert_ne!(created, collision);
        assert_eq!(fs::read(&collision).unwrap(), b"protected");
        fs::remove_file(created).unwrap();
        fs::remove_file(collision).unwrap();
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn actual_export_write_failure_preserves_existing_target() {
        let directory = std::env::temp_dir().join(format!("cemp_write_{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let target = directory.join("output.dxf");
        fs::write(&target, b"previous").unwrap();
        let imported =
            super::import_dxf_file(fixture("minimal_line_mm.dxf"), &Default::default()).unwrap();
        let mut filesystem = InjectedFilesystem {
            fail_write: true,
            temp_count: 0,
            rename_count: 0,
            fail_rename_at: Vec::new(),
        };
        assert!(DxfWorkflow::execute_with_filesystem(
            imported,
            &target,
            &DxfWorkflowOptions::default(),
            &mut filesystem
        )
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn replacement_failure_restores_previous_target() {
        let directory = std::env::temp_dir().join(format!("cemp_replace_{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let target = directory.join("output.dxf");
        fs::write(&target, b"previous").unwrap();
        let imported =
            super::import_dxf_file(fixture("minimal_line_mm.dxf"), &Default::default()).unwrap();
        let mut filesystem = InjectedFilesystem {
            fail_write: false,
            temp_count: 0,
            rename_count: 0,
            fail_rename_at: vec![2],
        };
        assert!(DxfWorkflow::execute_with_filesystem(
            imported,
            &target,
            &DxfWorkflowOptions::default(),
            &mut filesystem
        )
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn restoration_failure_reports_recovery_artifact_path() {
        let directory = std::env::temp_dir().join(format!("cemp_restore_{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let target = directory.join("output.dxf");
        fs::write(&target, b"previous").unwrap();
        let imported =
            super::import_dxf_file(fixture("minimal_line_mm.dxf"), &Default::default()).unwrap();
        let mut filesystem = InjectedFilesystem {
            fail_write: false,
            temp_count: 0,
            rename_count: 0,
            fail_rename_at: vec![2, 3],
        };
        let error = DxfWorkflow::execute_with_filesystem(
            imported,
            &target,
            &DxfWorkflowOptions::default(),
            &mut filesystem,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("recovery artifact preserved at"));
        assert!(!target.exists());
        let _ = fs::remove_dir_all(directory);
    }
}
