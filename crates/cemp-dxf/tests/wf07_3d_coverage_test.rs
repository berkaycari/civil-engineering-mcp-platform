use cemp_dxf::{analyze_dxf_read_coverage, evaluate_custom_object_capability, DxfCoverageStatus};
use dxf::entities::{Entity, EntityType, Face3D, Polyline, Vertex};
use dxf::{Drawing, Point};

#[test]
fn wf07_preserves_3d_z_extents_for_3dface_and_3d_polyline_and_flags_proxy_capabilities() {
    let mut drawing = Drawing::new();

    // 1. Add a 3DFACE spanning Z from 1.25 to 4.75
    let face = Face3D {
        first_corner: Point::new(0.0, 0.0, 1.25),
        second_corner: Point::new(5.0, 0.0, 2.50),
        third_corner: Point::new(5.0, 4.0, 4.75),
        fourth_corner: Point::new(0.0, 4.0, 3.00),
        edge_flags: 0,
    };
    drawing.add_entity(Entity::new(EntityType::Face3D(face)));

    // 2. Add a 3D POLYLINE spanning Z from -1.50 to 8.20
    let poly = Polyline {
        flags: 8, // 3D polyline
        __vertices_and_handles: vec![
            (Vertex::new(Point::new(0.0, 0.0, -1.5)), dxf::Handle(0)),
            (Vertex::new(Point::new(10.0, 2.0, 8.2)), dxf::Handle(0)),
        ],
        ..Default::default()
    };
    drawing.add_entity(Entity::new(EntityType::Polyline(poly)));

    let mut raw_bytes = Vec::new();
    drawing.save(&mut raw_bytes).expect("serialize DXF");
    let mut dxf_text = String::from_utf8(raw_bytes).expect("utf8 dxf");
    let ent_pos = dxf_text.find("ENTITIES").expect("ENTITIES section");
    let marker = dxf_text[ent_pos..]
        .find("  0\r\nENDSEC")
        .map(|i| ("  0\r\nENDSEC", ent_pos + i))
        .or_else(|| {
            dxf_text[ent_pos..]
                .find("  0\nENDSEC")
                .map(|i| ("  0\nENDSEC", ent_pos + i))
        })
        .expect("ENDSEC of ENTITIES");
    let nl = if marker.0.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let proxy_snippet =
        format!("  0{nl}ACAD_PROXY_ENTITY{nl}  5{nl}201{nl}  8{nl}0{nl} 90{nl}498{nl} 91{nl}1{nl}");
    dxf_text.insert_str(marker.1, &proxy_snippet);
    let bytes = dxf_text.into_bytes();

    let report = analyze_dxf_read_coverage(&bytes, None, 8, 1000, None).expect("analyze DXF");
    assert!(report.reconciles(), "coverage buckets must reconcile");
    assert_eq!(report.total_discovered, 3);
    assert_eq!(report.geometry_3d_summaries.len(), 2);

    let face_summary = report
        .geometry_3d_summaries
        .iter()
        .find(|s| s.entity_type == "3DFACE")
        .expect("3DFACE 3D summary");
    assert!((face_summary.min_z - 1.25).abs() < 1e-6);
    assert!((face_summary.max_z - 4.75).abs() < 1e-6);
    assert_eq!(face_summary.representation, "face3d_corners");

    let poly_summary = report
        .geometry_3d_summaries
        .iter()
        .find(|s| s.entity_type == "POLYLINE")
        .expect("3D POLYLINE summary");
    assert!((poly_summary.min_z - (-1.5)).abs() < 1e-6);
    assert!((poly_summary.max_z - 8.2).abs() < 1e-6);
    assert_eq!(poly_summary.representation, "3d_polyline_vertices");

    assert_eq!(report.custom_object_capabilities.len(), 1);
    assert_eq!(
        report.custom_object_capabilities[0].status,
        DxfCoverageStatus::Unavailable
    );
    assert_eq!(report.answer_completeness, "partial_with_omissions");
}

#[test]
fn wf07_custom_object_capability_gates_civil3d_vs_vanilla_hosts() {
    let vanilla = evaluate_custom_object_capability("AeccDbAlignment", "autocad_vanilla");
    assert_eq!(vanilla.status, DxfCoverageStatus::KnownMetadataOnly);
    assert!(vanilla.recovery_route.contains("Civil 3D"));

    let civil = evaluate_custom_object_capability("AeccDbAlignment", "civil_3d");
    assert_eq!(civil.status, DxfCoverageStatus::NativeDecoded);
    assert_eq!(civil.recovery_route, "none_required");

    let proxy = evaluate_custom_object_capability("ACAD_PROXY_ENTITY", "rust_dxf");
    assert_eq!(proxy.status, DxfCoverageStatus::Unavailable);
}
