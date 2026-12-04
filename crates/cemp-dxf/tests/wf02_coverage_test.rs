use cemp_dxf::{analyze_dxf_read_coverage, DxfCoverageStatus, DxfWorkflow};
use dxf::entities::{Entity, EntityType, Insert, Line};
use dxf::{Block, Drawing, Point};
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf02_dxf_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn wf02_nested_rotated_mirrored_blocks_and_missing_xref_reconcile_cleanly() {
    let dir = temp_dir("coverage");
    let mut drawing = Drawing::new();
    drawing.header.default_drawing_units = dxf::enums::Units::Meters;

    let mut child_blk = Block {
        name: "COL_40X40".to_string(),
        ..Default::default()
    };
    child_blk
        .entities
        .push(Entity::new(EntityType::Line(Line::new(
            Point::new(-0.2, -0.2, 0.0),
            Point::new(0.2, -0.2, 0.0),
        ))));
    drawing.add_block(child_blk);

    let mut parent_blk = Block {
        name: "ASM_BAY".to_string(),
        ..Default::default()
    };
    parent_blk
        .entities
        .push(Entity::new(EntityType::Insert(Insert {
            name: "COL_40X40".to_string(),
            location: Point::new(3.0, 0.0, 0.0),
            x_scale_factor: -1.0,
            y_scale_factor: 1.0,
            z_scale_factor: 1.0,
            rotation: 0.0,
            ..Default::default()
        })));
    drawing.add_block(parent_blk);

    let xref_blk = Block {
        name: "MISSING_ARCH".to_string(),
        xref_path_name: "missing_arch_plan.dwg".to_string(),
        ..Default::default()
    };
    drawing.add_block(xref_blk);

    let mut ms_line = Entity::new(EntityType::Line(Line::new(
        Point::new(0.0, 0.0, 0.0),
        Point::new(6.0, 0.0, 0.0),
    )));
    ms_line.common.layer = "GRID".to_string();
    drawing.add_entity(ms_line);

    let mut ms_insert = Entity::new(EntityType::Insert(Insert {
        name: "ASM_BAY".to_string(),
        location: Point::new(10.0, 5.0, 0.0),
        x_scale_factor: 1.0,
        y_scale_factor: 1.0,
        z_scale_factor: 1.0,
        rotation: 90.0,
        ..Default::default()
    }));
    ms_insert.common.layer = "STRUCT_COL".to_string();
    drawing.add_entity(ms_insert);

    let mut ps_text = Entity::new(EntityType::Text(dxf::entities::Text {
        value: "SHEET A-101".to_string(),
        ..Default::default()
    }));
    ps_text.common.is_in_paper_space = true;
    ps_text.common.layer = "ANNO".to_string();
    drawing.add_entity(ps_text);

    let dxf_path = dir.join("nested_xref_test.dxf");
    drawing.save_file(&dxf_path).expect("save DXF fixture");

    let report =
        DxfWorkflow::inspect_coverage(&dxf_path, 8, 1000, None).expect("WF-02 coverage inspection");
    assert!(report.reconciles(), "Coverage bucket totals must reconcile");
    assert_eq!(report.total_discovered, 3);
    assert!(report.spaces_walked.contains(&"Model".to_string()));
    assert!(report.spaces_walked.contains(&"PaperSpace".to_string()));
    assert_eq!(report.nested_occurrences.len(), 2);
    assert!(report.nested_occurrences[1].is_mirrored);

    assert_eq!(report.xref_dependencies.len(), 1);
    assert_eq!(report.xref_dependencies[0].resolution_state, "Unresolved");
    assert!(!report.missing_dependencies_and_proxies.is_empty());
    assert_eq!(report.answer_completeness, "partial_with_omissions");

    let bytes = fs::read(&dxf_path).unwrap();
    let report_again = analyze_dxf_read_coverage(&bytes, Some(&dir), 8, 1000, None).unwrap();
    assert_eq!(report.source_sha256, report_again.source_sha256);

    let filtered = analyze_dxf_read_coverage(
        &bytes,
        Some(&dir),
        8,
        1000,
        Some(&["STRUCT_COL".to_string()]),
    )
    .unwrap();
    assert!(filtered.reconciles());
    assert!(filtered
        .counts_by_type_and_reason
        .iter()
        .any(|b| b.reason == DxfCoverageStatus::ExcludedByFilter));

    let _ = fs::remove_dir_all(&dir);
}
