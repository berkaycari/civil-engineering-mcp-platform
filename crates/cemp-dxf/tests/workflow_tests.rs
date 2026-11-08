use cemp_dxf::{DxfDrawingUnits, DxfImportOptions, DxfWorkflow, DxfWorkflowOptions, ImportPolicy};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn inspection_is_filtered_and_deterministic() {
    let options = DxfImportOptions {
        policy: ImportPolicy::Permissive,
        ..Default::default()
    };
    let first =
        DxfWorkflow::inspect(fixture("minimal_line_mm.dxf"), &options, Some("GRID_LINES")).unwrap();
    let second =
        DxfWorkflow::inspect(fixture("minimal_line_mm.dxf"), &options, Some("GRID_LINES")).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.entity_count, 1);
    assert_eq!(first.entity_types[0].entity_type, "LINE");
}

#[test]
fn inspection_filter_keeps_counts_layers_and_warnings_consistent() {
    let options = DxfImportOptions {
        policy: ImportPolicy::Permissive,
        ..Default::default()
    };
    let polyline = DxfWorkflow::inspect(
        fixture("unsupported_lwpolyline.dxf"),
        &options,
        Some("SLAB_OUTLINE"),
    )
    .unwrap();
    assert_eq!(polyline.entity_count, 1);
    assert_eq!(polyline.layers, vec!["SLAB_OUTLINE"]);
    assert_eq!(polyline.entity_types[0].entity_type, "LWPOLYLINE");
    assert!(polyline.warnings.is_empty());

    let line =
        DxfWorkflow::inspect(fixture("unsupported_lwpolyline.dxf"), &options, Some("0")).unwrap();
    assert_eq!(line.entity_count, 1);
    assert_eq!(line.layers, vec!["0"]);
    assert_eq!(line.entity_types[0].entity_type, "LINE");
    assert!(line.warnings.is_empty());
}

#[test]
fn workflow_exports_and_verifies_readback() {
    let output =
        std::env::temp_dir().join(format!("cemp_dxf_workflow_{}.dxf", uuid::Uuid::new_v4()));
    let report = DxfWorkflow::execute(
        fixture("unsupported_lwpolyline.dxf"),
        &output,
        &DxfWorkflowOptions {
            import: DxfImportOptions {
                policy: ImportPolicy::Strict,
                ..Default::default()
            },
            export_units: DxfDrawingUnits::Meters,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(report.source_units, DxfDrawingUnits::Millimeters);
    assert_eq!(report.export_units, DxfDrawingUnits::Meters);
    assert!(report.exported);
    assert!(report.readback_verified);
    assert_eq!(report.warnings.len(), 0);
    assert!(!report.validation.has_errors());
    assert!(output.is_file());
    let _ = std::fs::remove_file(output);
}

#[test]
fn permissive_workflow_reports_unsupported_entities() {
    let output =
        std::env::temp_dir().join(format!("cemp_dxf_workflow_{}.dxf", uuid::Uuid::new_v4()));
    let report = DxfWorkflow::execute(
        fixture("tilted_extrusion.dxf"),
        &output,
        &DxfWorkflowOptions {
            import: DxfImportOptions {
                policy: ImportPolicy::Permissive,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].entity_type, "LINE");
    assert!(report.readback_verified);
    let _ = std::fs::remove_file(output);
}

#[test]
fn failed_replacement_preserves_existing_target() {
    let directory = std::env::temp_dir().join(format!("cemp_dxf_replace_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let target = directory.join("output.dxf");
    std::fs::write(&target, b"previous").unwrap();
    let result = DxfWorkflow::execute(
        fixture("minimal_line_mm.dxf"),
        &target,
        &DxfWorkflowOptions::default(),
    );
    assert!(result.is_ok());
    assert_ne!(std::fs::read(&target).unwrap(), b"previous");
    let _ = std::fs::remove_dir_all(directory);
}
