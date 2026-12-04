use cemp_dxf::DxfWorkflow;
use cemp_mcp::tools::{handle_dxf_inspect, DxfInspectParams};
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf02_mcp_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn wf02_clean_dxf_reconciles_exact_coverage_and_matches_mcp_inspect() {
    let ws = temp_dir("exact_cov");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    let dest = ws.join("minimal_line_mm.dxf");
    fs::copy(&fixture, &dest).expect("copy fixture DXF");

    let cov = DxfWorkflow::inspect_coverage(&dest, 8, 1000, None).unwrap();
    assert!(cov.reconciles());
    assert!(cov.total_discovered > 0);
    assert_eq!(cov.answer_completeness, "exact");
    assert!(cov.missing_dependencies_and_proxies.is_empty());

    let mcp_report = handle_dxf_inspect(
        &ws,
        &DxfInspectParams {
            input_file: "minimal_line_mm.dxf".to_string(),
            policy: Some("permissive".to_string()),
            unit_override: None,
            layer: None,
        },
    )
    .expect("MCP DXF inspect");
    assert_eq!(mcp_report.entity_count, cov.total_discovered);

    let _ = fs::remove_dir_all(&ws);
}
