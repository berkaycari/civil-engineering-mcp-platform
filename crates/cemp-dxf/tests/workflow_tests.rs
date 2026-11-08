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
