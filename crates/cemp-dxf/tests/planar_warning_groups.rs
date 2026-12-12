use cemp_dxf::{DxfDrawingUnits, DxfImportOptions, DxfWorkflow, ImportPolicy};
use dxf::{
    entities::{Entity, EntityType, Face3D},
    Drawing, Point,
};

#[test]
fn unsupported_faces_share_type_without_coordinate_payloads() {
    let mut drawing = Drawing::new();
    for i in 0..32 {
        let face = Face3D {
            first_corner: Point::new(i as f64, 0.0, 1.0),
            ..Default::default()
        };
        drawing.add_entity(Entity::new(EntityType::Face3D(face)));
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("faces.dxf");
    drawing.save_file(&file).unwrap();
    let mut opts = DxfImportOptions {
        unit_override: Some(DxfDrawingUnits::Millimeters),
        ..Default::default()
    };
    assert!(matches!(
        DxfWorkflow::inspect(&file, &opts, None),
        Err(cemp_dxf::DxfError::UnsupportedEntity { .. })
    ));
    opts.policy = ImportPolicy::Permissive;
    let r = DxfWorkflow::inspect(file, &opts, None).unwrap();
    assert_eq!(r.warnings.len(), 32);
    assert_eq!(r.warning_groups.len(), 1);
    assert_eq!(r.warning_groups[0].entity_type, "3DFACE");
    assert_eq!(r.warning_groups[0].count, 32);
}
