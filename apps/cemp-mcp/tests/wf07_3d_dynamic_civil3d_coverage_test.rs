use cemp_dxf::{evaluate_custom_object_capability, DxfCoverageStatus, DxfWorkflow};
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf07_mcp_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn wf07_dxf_workflow_coverage_and_civil3d_capability_gate() {
    let ws = temp_dir("cov");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    let dest = ws.join("minimal_line_mm.dxf");
    fs::copy(&fixture, &dest).expect("copy fixture DXF");

    let cov = DxfWorkflow::inspect_coverage(&dest, 8, 1000, None).expect("coverage inspect");
    assert!(cov.reconciles());
    assert!(cov.geometry_3d_summaries.is_empty());
    assert!(cov.custom_object_capabilities.is_empty());

    let c3d_vanilla = evaluate_custom_object_capability("AeccDbCorridor", "autocad_vanilla");
    assert_eq!(c3d_vanilla.status, DxfCoverageStatus::KnownMetadataOnly);

    let c3d_native = evaluate_custom_object_capability("AeccDbCorridor", "civil_3d");
    assert_eq!(c3d_native.status, DxfCoverageStatus::NativeDecoded);

    let _ = fs::remove_dir_all(&ws);
}
