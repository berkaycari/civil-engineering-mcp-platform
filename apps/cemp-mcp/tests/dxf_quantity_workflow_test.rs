use cemp_dxf::{DxfDrawingUnits, DxfExportOptions, DxfPolylineEncoding, DxfWriter, ImportPolicy};
use cemp_excel::{
    read_quantity_report_from_worksheet, GeometryMeasurementKind, MeasurementPolicy, QuantityKind,
    ReconciliationIssue,
};
use cemp_geometry::{
    Arc2, Circle2, GeometryEntity, GeometryModel, LineSegment2, Point2, Polyline2, PolylineVertex2,
};
use cemp_mcp::tools::handle_project_init;
use cemp_mcp::workflows::dxf_quantity::{
    apply_dxf_quantity, compute_dxf_quantity_preview_token, preview_dxf_quantity,
    DxfQuantityApplyRequest, DxfQuantityRequest, ExpectedQuantityTotalInput, LayerRecipeOperation,
    LayerTakeoffRecipe, PreviewTokenInput, TakeoffCompleteness, ToleranceConfig,
};
use cemp_units::{LengthMeter, QuantityValue, TableCell, TableCellValue, TableRow};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fs;
use std::path::Path;

fn setup_workspace() -> tempfile::TempDir {
    static INIT_KEY: std::sync::Once = std::sync::Once::new();
    INIT_KEY.call_once(|| {
        #[cfg(debug_assertions)]
        cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
            .expect("configure test approval signing key");
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp_test_approval_secret_key_32_bytes_long!",
        );
    });
    let dir = tempfile::tempdir().unwrap();
    handle_project_init(dir.path(), "M3.5 Headless Takeoff Test", Some("SI_M_KN")).unwrap();
    dir
}

/// Builds a rich multi-layer synthetic DXF containing LINE, ARC, CIRCLE, open LWPOLYLINE,
/// closed LWPOLYLINE, bulge LWPOLYLINE, and filtered-out layers.
fn write_comprehensive_geometry_dxf(path: &Path, units: DxfDrawingUnits) {
    let mut model = GeometryModel::new();

    // 1. LINE on "BEAMS" (handle "10"): length = 6.0 m
    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(6.0, 0.0).unwrap(),
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::line(line)
            .with_layer("BEAMS")
            .with_handle("10"),
    );

    // 2. ARC on "CURBS" (handle "20"): radius = 4.0 m, sweep = pi/2 -> length = 2*pi m
    let arc = Arc2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(4.0),
        0.0,
        PI / 2.0,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::arc(arc)
            .with_layer("CURBS")
            .with_handle("20"),
    );

    // 3. Open LWPOLYLINE on "WALLS" (handle "30"): segments 3.0m + 4.0m = 7.0m
    let open_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(3.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(3.0, 4.0).unwrap(), 0.0).unwrap(),
        ],
        false,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(open_poly)
            .with_layer("WALLS")
            .with_handle("30"),
    );

    // 4. Closed LWPOLYLINE on "SLABS" (handle "40"): 5.0m x 4.0m rectangle -> area = 20.0 m², perimeter = 18.0 m
    let closed_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(5.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(5.0, 4.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 4.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(closed_poly)
            .with_layer("SLABS")
            .with_handle("40"),
    );

    // 5. CIRCLE on "COLUMNS" (handle "50"): radius = 0.5 m -> area = 0.25*pi m², circumference = pi m
    let circle = Circle2::new(
        Point2::from_xy_meters(10.0, 10.0).unwrap(),
        LengthMeter::new(0.5),
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::circle(circle)
            .with_layer("COLUMNS")
            .with_handle("50"),
    );

    // 6. Bulge-based closed LWPOLYLINE on "BULGE_PADS" (handle "60"):
    // Stadium shape: 2.0m x 2.0m square plus two semicircle ends (bulge = 1.0, radius = 1.0m)
    // Area = (4.0 + pi) m², Perimeter = (4.0 + 2*pi) m
    let bulge_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 1.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 1.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(bulge_poly)
            .with_layer("BULGE_PADS")
            .with_handle("60"),
    );

    // 7. Unselected layer entity on "GRID_AXIS" (handle "70"): should be filtered out explicitly
    let grid_line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(100.0, 0.0).unwrap(),
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::line(grid_line)
            .with_layer("GRID_AXIS")
            .with_handle("70"),
    );

    DxfWriter::write_to_file(
        &model,
        path,
        &DxfExportOptions {
            units,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .unwrap();
}

#[test]
fn test_all_geometry_primitives_and_layer_recipes_end_to_end() {
    let dir = setup_workspace();
    let dxf_path = dir.path().join("structural_plan.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);

    let selected_layers = vec![
        "BEAMS".to_string(),
        "CURBS".to_string(),
        "WALLS".to_string(),
        "SLABS".to_string(),
        "COLUMNS".to_string(),
        "BULGE_PADS".to_string(),
    ];

    let recipes = vec![
        // LINE -> GeometricLength (6.0 m)
        LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        ),
        // ARC -> GeometricLength (2*pi m)
        LayerTakeoffRecipe::new(
            "CURBS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        ),
        // Open polyline -> GeometricLength (7.0 m)
        LayerTakeoffRecipe::new(
            "WALLS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        ),
        // Closed polyline -> ConcreteFromArea (20.0 m² * 0.25 m = 5.0 m³) AND PerimeterLength (18.0 m)
        LayerTakeoffRecipe::new("SLABS", LayerRecipeOperation::concrete_from_area(0.25)),
        LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Perimeter),
        ),
        // Circle -> GeometricArea (0.25*pi m²) AND CircumferenceLength (pi m)
        LayerTakeoffRecipe::new(
            "COLUMNS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Area),
        ),
        LayerTakeoffRecipe::new(
            "COLUMNS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Circumference),
        ),
        // Bulge closed polyline -> GeometricArea ((4.0 + pi) m²)
        LayerTakeoffRecipe::new(
            "BULGE_PADS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Area),
        ),
    ];

    let req = DxfQuantityRequest::new(
        "structural_plan.dxf",
        "takeoff.xlsx",
        "Quantities",
        selected_layers,
        recipes,
    );

    let preview = preview_dxf_quantity(dir.path(), &req).unwrap();

    // Preview is strictly read-only
    assert!(!dir.path().join("takeoff.xlsx").exists());
    assert_eq!(preview.completeness, TakeoffCompleteness::Complete);
    assert!(!preview.requires_partial_approval);
    assert!(preview.can_apply);
    assert_eq!(preview.source_entity_count, 7);
    assert_eq!(preview.imported_entity_count, 7);
    assert_eq!(preview.import_warning_count, 0);
    assert_eq!(preview.filtered_out_entity_count, 1);
    assert_eq!(preview.filtered_out_layers, vec!["GRID_AXIS".to_string()]);
    assert_eq!(preview.selected_entity_count, 6);
    assert_eq!(preview.measured_entity_count, 6);
    assert_eq!(preview.recipe_matched_entity_count, 6);
    assert_eq!(preview.excluded_measurement_entity_count, 0);
    assert_eq!(preview.quantity_row_count, 8);
    assert!(!preview.reconciliation_requested);
    assert_eq!(preview.reconciliation_passed, None);

    // Check aggregated quantities:
    // ConcreteVolume: 20.0 * 0.25 = 5.0 m³
    assert!(
        (preview.aggregated_totals["concrete_volume"].value() - 5.0).abs() < 1e-9,
        "ConcreteVolume mismatch"
    );
    // GeometricLength: 6.0 + 2*pi + 7.0 = 13.0 + 2*pi m
    assert!(
        (preview.aggregated_totals["length"].value() - (13.0 + 2.0 * PI)).abs() < 1e-6,
        "GeometricLength mismatch"
    );
    // PerimeterLength: 18.0 m
    assert!(
        (preview.aggregated_totals["perimeter"].value() - 18.0).abs() < 1e-9,
        "PerimeterLength mismatch"
    );
    // CircumferenceLength: pi m
    assert!(
        (preview.aggregated_totals["circumference"].value() - PI).abs() < 1e-6,
        "CircumferenceLength mismatch"
    );
    // GeometricArea: 0.25*pi + (4.0 + pi) = 4.0 + 1.25*pi m²
    assert!(
        (preview.aggregated_totals["area"].value() - (4.0 + 1.25 * PI)).abs() < 1e-6,
        "GeometricArea mismatch"
    );

    // Apply and verify readback + manifest registration
    let apply_res = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req,
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        },
    )
    .unwrap();

    assert!(apply_res.committed);
    assert!(apply_res.readback_verified);
    assert!(apply_res.quantity_report_readback_verified);
    assert!(apply_res.manifest_registered);

    let readback = read_quantity_report_from_worksheet(
        dir.path().join("takeoff.xlsx"),
        "Quantities",
        &preview.quantity_report,
    )
    .unwrap();
    assert_eq!(readback, preview.quantity_report);
}

#[test]
fn test_layer_matching_and_recipe_validation_rules() {
    let dir = setup_workspace();
    let dxf_path = dir.path().join("layers.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Meters);

    // 1. Case-sensitive layer mismatch ("beams" vs "BEAMS")
    let case_mismatch = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["beams".into()],
        vec![LayerTakeoffRecipe::new(
            "beams",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &case_mismatch).unwrap_err();
    assert!(err.contains("matched zero entities"));

    // 2. Whitespace-padded layer in selected_layers rejected
    let padded_selected = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec![" BEAMS ".into()],
        vec![LayerTakeoffRecipe::new(
            " BEAMS ",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &padded_selected).unwrap_err();
    assert!(err.contains("whitespace"));

    // 3. Whitespace-padded layer in recipe rejected
    let padded_recipe = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS ",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &padded_recipe).unwrap_err();
    assert!(err.contains("whitespace"));

    // 4. Empty layer name rejected
    let empty_layer = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["".into()],
        vec![LayerTakeoffRecipe::new(
            "",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &empty_layer).unwrap_err();
    assert!(err.contains("cannot be empty"));

    // 5. Empty layer selection rejected
    let empty_selection =
        DxfQuantityRequest::new("layers.dxf", "out.xlsx", "Quantities", vec![], vec![]);
    let err = preview_dxf_quantity(dir.path(), &empty_selection).unwrap_err();
    assert!(err.contains("selected_layers cannot be empty"));

    // 6. Missing recipe on a selected layer rejected
    let missing_recipe = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["BEAMS".into(), "WALLS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &missing_recipe).unwrap_err();
    assert!(err.contains("missing a takeoff recipe"));

    // 7. Unused recipe on unselected layer rejected
    let unselected_recipe = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![
            LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
            LayerTakeoffRecipe::new(
                "WALLS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
        ],
    );
    let err = preview_dxf_quantity(dir.path(), &unselected_recipe).unwrap_err();
    assert!(err.contains("unused recipe"));

    // 8. Unused recipe on selected layer with 0 entities in DXF rejected
    let nonexistent_layer = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["BEAMS".into(), "NONEXISTENT".into()],
        vec![
            LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
            LayerTakeoffRecipe::new(
                "NONEXISTENT",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
        ],
    );
    let err = preview_dxf_quantity(dir.path(), &nonexistent_layer).unwrap_err();
    assert!(err.contains("NONEXISTENT") && err.contains("matched zero entities"));

    // 9. Duplicate/conflicting recipe on the same layer rejected
    let conflicting_recipes = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![
            LayerTakeoffRecipe::new("SLABS", LayerRecipeOperation::concrete_from_area(0.20)),
            LayerTakeoffRecipe::new("SLABS", LayerRecipeOperation::concrete_from_area(0.30)),
        ],
    );
    let err = preview_dxf_quantity(dir.path(), &conflicting_recipes).unwrap_err();
    assert!(err.contains("duplicate or conflicting recipe"));

    // 10. Recipe incompatible with enabled_measurements rejected
    let mut disabled_meas_req = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::concrete_from_area(0.20),
        )],
    );
    disabled_meas_req.enabled_measurements = Some(vec![GeometryMeasurementKind::Length]);
    let err = preview_dxf_quantity(dir.path(), &disabled_meas_req).unwrap_err();
    assert!(err.contains("not enabled in enabled_measurements"));

    // 11. Recipe incompatible with entity geometry on layer (e.g. Area on LINE layer) rejected
    let incompatible_entity_recipe = DxfQuantityRequest::new(
        "layers.dxf",
        "out.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::concrete_from_area(0.25),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &incompatible_entity_recipe).unwrap_err();
    assert!(err.contains("does not support measurement 'Area'"));
}

#[test]
fn test_strict_and_permissive_import_and_measurement_policies_and_empty_dxf() {
    let dir = setup_workspace();

    // 1. Empty DXF must be rejected and never reported as complete
    let empty_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     6
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
ENDSEC
  0
EOF"#;
    fs::write(dir.path().join("empty.dxf"), empty_dxf).unwrap();
    let empty_req = DxfQuantityRequest::new(
        "empty.dxf",
        "out.xlsx",
        "Quantities",
        vec!["WALL".into()],
        vec![LayerTakeoffRecipe::new(
            "WALL",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let err = preview_dxf_quantity(dir.path(), &empty_req).unwrap_err();
    assert!(err.contains("zero supported entities"));

    // 2. DXF with 1 valid planar LINE and 1 non-planar 3D LINE
    let mixed_3d_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     6
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
WALL
  5
1A
 10
0.0
 20
0.0
 30
0.0
 11
4.0
 21
0.0
 31
0.0
  0
LINE
  8
WALL
  5
1B
 10
0.0
 20
0.0
 30
1.5
 11
4.0
 21
0.0
 31
1.5
  0
ENDSEC
  0
EOF"#;
    fs::write(dir.path().join("mixed_3d.dxf"), mixed_3d_dxf).unwrap();

    // Strict import policy -> rejected
    let strict_import_req = DxfQuantityRequest::new(
        "mixed_3d.dxf",
        "out.xlsx",
        "Quantities",
        vec!["WALL".into()],
        vec![LayerTakeoffRecipe::new(
            "WALL",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    assert!(preview_dxf_quantity(dir.path(), &strict_import_req).is_err());

    // Permissive import policy -> succeeds with Partial completeness & requires_partial_approval = true
    let mut perm_import_req = strict_import_req.clone();
    perm_import_req.import_policy = ImportPolicy::Permissive;
    let perm_preview = preview_dxf_quantity(dir.path(), &perm_import_req).unwrap();
    assert_eq!(perm_preview.source_entity_count, 2);
    assert_eq!(perm_preview.imported_entity_count, 1);
    assert_eq!(perm_preview.import_warning_count, 1);
    assert_eq!(perm_preview.completeness, TakeoffCompleteness::Partial);
    assert!(perm_preview.requires_partial_approval);

    // Apply with approved=true but allow_partial_results=false MUST be rejected
    let apply_without_partial = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: perm_import_req.clone(),
            preview_token: perm_preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        },
    );
    assert!(apply_without_partial
        .unwrap_err()
        .contains("allow_partial_results=true"));

    // Apply with approved=true AND allow_partial_results=true succeeds
    let apply_with_partial = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: perm_import_req,
            preview_token: perm_preview.preview_token,
            approved: true,
            allow_partial_results: true,
        },
    )
    .unwrap();
    assert!(apply_with_partial.committed);
    assert!(apply_with_partial.partial_results_approved);

    // 3. Strict vs Permissive measurement policy with a self-intersecting bowtie closed polyline
    let mut bowtie_model = GeometryModel::new();
    let valid_slab = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    bowtie_model.add_entity(
        GeometryEntity::polyline(valid_slab)
            .with_layer("SLABS")
            .with_handle("A1"),
    );
    let bowtie_slab = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    bowtie_model.add_entity(
        GeometryEntity::polyline(bowtie_slab)
            .with_layer("SLABS")
            .with_handle("A2"),
    );
    DxfWriter::write_to_file(
        &bowtie_model,
        dir.path().join("bowtie.dxf"),
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .unwrap();

    let strict_meas_req = DxfQuantityRequest::new(
        "bowtie.dxf",
        "bowtie.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::concrete_from_area(0.20),
        )],
    );
    assert!(preview_dxf_quantity(dir.path(), &strict_meas_req).is_err());

    let mut perm_meas_req = strict_meas_req;
    perm_meas_req.measurement_policy = MeasurementPolicy::Permissive;
    let perm_meas_preview = preview_dxf_quantity(dir.path(), &perm_meas_req).unwrap();
    assert_eq!(perm_meas_preview.selected_entity_count, 2);
    assert_eq!(perm_meas_preview.recipe_matched_entity_count, 1);
    assert_eq!(perm_meas_preview.excluded_measurement_entity_count, 1);
    assert!(!perm_meas_preview.geometry_diagnostics.is_empty());
    assert_eq!(perm_meas_preview.completeness, TakeoffCompleteness::Partial);
    assert!(perm_meas_preview.requires_partial_approval);
}

#[test]
fn test_units_and_provenance_matrix_and_entity_types() {
    let dir = setup_workspace();

    // 1. Unitless drawing without override rejected, with override accepted
    let unitless_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     0
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
WALL
  5
10
 10
0.0
 20
0.0
 30
0.0
 11
5000.0
 21
0.0
 31
0.0
  0
ENDSEC
  0
EOF"#;
    fs::write(dir.path().join("unitless.dxf"), unitless_dxf).unwrap();

    let mut req_unitless = DxfQuantityRequest::new(
        "unitless.dxf",
        "unitless.xlsx",
        "Quantities",
        vec!["WALL".into()],
        vec![LayerTakeoffRecipe::new(
            "WALL",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    assert!(preview_dxf_quantity(dir.path(), &req_unitless)
        .unwrap_err()
        .contains("unitless"));

    req_unitless.unit_override = Some(DxfDrawingUnits::Millimeters);
    let preview_unitless = preview_dxf_quantity(dir.path(), &req_unitless).unwrap();
    assert_eq!(preview_unitless.declared_units, DxfDrawingUnits::Unitless);
    assert_eq!(
        preview_unitless.effective_units,
        DxfDrawingUnits::Millimeters
    );
    assert_eq!(
        preview_unitless.unit_override,
        Some(DxfDrawingUnits::Millimeters)
    );
    assert!((preview_unitless.quantity_rows[0].quantity.value() - 5.0).abs() < 1e-9);

    // 2. Declared millimeter drawing overridden to meters (no double conversion)
    write_comprehensive_geometry_dxf(
        &dir.path().join("plan_mm.dxf"),
        DxfDrawingUnits::Millimeters,
    );
    let mut req_override = DxfQuantityRequest::new(
        "plan_mm.dxf",
        "override.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    // Without override: 6000 mm -> 6.0 m
    let p_mm = preview_dxf_quantity(dir.path(), &req_override).unwrap();
    assert_eq!(p_mm.declared_units, DxfDrawingUnits::Millimeters);
    assert_eq!(p_mm.effective_units, DxfDrawingUnits::Millimeters);
    assert_eq!(p_mm.unit_override, None);
    assert!((p_mm.quantity_rows[0].quantity.value() - 6.0).abs() < 1e-9);

    // With Meters override: 6000 units interpreted as 6000.0 m
    req_override.unit_override = Some(DxfDrawingUnits::Meters);
    let p_ovr = preview_dxf_quantity(dir.path(), &req_override).unwrap();
    assert_eq!(p_ovr.declared_units, DxfDrawingUnits::Millimeters);
    assert_eq!(p_ovr.effective_units, DxfDrawingUnits::Meters);
    assert_eq!(p_ovr.unit_override, Some(DxfDrawingUnits::Meters));
    assert!((p_ovr.quantity_rows[0].quantity.value() - 6000.0).abs() < 1e-6);

    // Verify source provenance on row
    let src = p_ovr.quantity_rows[0].source.as_ref().unwrap();
    assert_eq!(src.project_id, p_ovr.project_id);
    assert_eq!(src.project_revision, p_ovr.project_revision);
    assert_eq!(src.entity_handle.as_deref(), Some("10"));
    assert_eq!(src.layer.as_deref(), Some("BEAMS"));
    assert_eq!(src.source_entity_type.as_deref(), Some("LINE"));
    let art = src.artifact.as_ref().unwrap();
    assert_eq!(art.artifact_path.as_deref(), Some("plan_mm.dxf"));
    assert_eq!(
        art.artifact_sha256.as_deref(),
        Some(p_ovr.source_sha256.as_str())
    );
    assert_eq!(art.source_format.as_deref(), Some("DXF"));
    assert_eq!(art.declared_units.as_deref(), Some("Millimeters"));
    assert_eq!(art.effective_units.as_deref(), Some("Meters"));
    assert_eq!(art.unit_override.as_deref(), Some("Meters"));

    // 3. Legacy 2D POLYLINE source_entity_type preservation & distinct artifact handle identity
    let mut poly_model = GeometryModel::new();
    let poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(4.0, 0.0).unwrap(), 0.0).unwrap(),
        ],
        false,
    )
    .unwrap();
    poly_model.add_entity(
        GeometryEntity::polyline(poly)
            .with_layer("BEAMS")
            .with_handle("10"),
    );
    DxfWriter::write_to_file(
        &poly_model,
        dir.path().join("legacy_poly.dxf"),
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Legacy2D,
        },
    )
    .unwrap();

    let p_legacy = preview_dxf_quantity(
        dir.path(),
        &DxfQuantityRequest::new(
            "legacy_poly.dxf",
            "legacy.xlsx",
            "Quantities",
            vec!["BEAMS".into()],
            vec![LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            )],
        ),
    )
    .unwrap();
    let legacy_row = &p_legacy.quantity_rows[0];
    assert_eq!(
        legacy_row
            .source
            .as_ref()
            .unwrap()
            .source_entity_type
            .as_deref(),
        Some("POLYLINE")
    );
    // Same handle "10" and layer "BEAMS" in different artifacts must have distinct element_id
    assert_ne!(legacy_row.element_id, p_mm.quantity_rows[0].element_id);

    // 4. Deterministic output across repeated runs
    let p_mm_second = preview_dxf_quantity(
        dir.path(),
        &DxfQuantityRequest::new(
            "plan_mm.dxf",
            "override.xlsx",
            "Quantities",
            vec!["BEAMS".into()],
            vec![LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            )],
        ),
    )
    .unwrap();
    assert!(p_mm.preview_token.starts_with("cemp.ptok.v1."));
    assert!(p_mm_second.preview_token.starts_with("cemp.ptok.v1."));
    assert_ne!(p_mm.preview_token, p_mm_second.preview_token);
    assert_eq!(p_mm.table, p_mm_second.table);
    assert_eq!(p_mm.quantity_rows, p_mm_second.quantity_rows);
}

#[test]
fn test_reconciliation_validation_and_omitted_vs_empty_semantics() {
    let dir = setup_workspace();
    write_comprehensive_geometry_dxf(&dir.path().join("recon.dxf"), DxfDrawingUnits::Meters);

    let base_req = DxfQuantityRequest::new(
        "recon.dxf",
        "recon.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::concrete_from_area(0.25),
        )],
    );

    // 1. Omitted expected_totals (None) -> reconciliation_requested = false, can_apply = true
    let omitted = preview_dxf_quantity(dir.path(), &base_req).unwrap();
    assert!(!omitted.reconciliation_requested);
    assert_eq!(omitted.reconciliation_passed, None);
    assert!(omitted.reconciliation.is_none());
    assert!(omitted.can_apply);

    // 2. Explicitly supplied empty expected_totals (Some(vec![])) -> reconciliation_requested = true,
    // fails with MissingIndependentTotal for ConcreteVolume (5.0 m³), can_apply = false!
    let mut empty_expected_req = base_req.clone();
    empty_expected_req.expected_totals = Some(vec![]);
    let empty_recon = preview_dxf_quantity(dir.path(), &empty_expected_req).unwrap();
    assert!(empty_recon.reconciliation_requested);
    assert_eq!(empty_recon.reconciliation_passed, Some(false));
    assert!(!empty_recon.can_apply);
    assert_eq!(
        empty_recon.reconciliation.as_ref().unwrap().diagnostics[0].issue,
        ReconciliationIssue::MissingIndependentTotal
    );
    // Apply must be blocked when reconciliation fails
    let apply_failed_recon = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: empty_expected_req,
            preview_token: empty_recon.preview_token,
            approved: true,
            allow_partial_results: false,
        },
    );
    assert!(apply_failed_recon
        .unwrap_err()
        .contains("independent reconciliation failed"));

    // 3. Matching expected total within 1e-9 tolerance boundary -> passes
    let mut match_req = base_req.clone();
    match_req.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "concrete_volume",
        5.0 + 5e-10,
        "m³",
    )]);
    let match_preview = preview_dxf_quantity(dir.path(), &match_req).unwrap();
    assert!(match_preview.reconciliation_requested);
    assert_eq!(match_preview.reconciliation_passed, Some(true));
    assert!(match_preview.can_apply);

    // 4. Value mismatch outside tolerance -> reconciliation_passed = Some(false)
    let mut mismatch_req = base_req.clone();
    mismatch_req.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "concrete_volume",
        5.1,
        "m³",
    )]);
    let mismatch_preview = preview_dxf_quantity(dir.path(), &mismatch_req).unwrap();
    assert_eq!(mismatch_preview.reconciliation_passed, Some(false));
    assert!(!mismatch_preview.can_apply);
    assert_eq!(
        mismatch_preview
            .reconciliation
            .as_ref()
            .unwrap()
            .diagnostics[0]
            .issue,
        ReconciliationIssue::Mismatch
    );

    // 5. Unit dimension mismatch (e.g. m² for concrete_volume) -> IncompatibleUnit
    let mut unit_mismatch_req = base_req.clone();
    unit_mismatch_req.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "concrete_volume",
        5.0,
        "m²",
    )]);
    let unit_mismatch_preview = preview_dxf_quantity(dir.path(), &unit_mismatch_req).unwrap();
    assert_eq!(unit_mismatch_preview.reconciliation_passed, Some(false));
    assert_eq!(
        unit_mismatch_preview
            .reconciliation
            .as_ref()
            .unwrap()
            .diagnostics[0]
            .issue,
        ReconciliationIssue::IncompatibleUnit
    );

    // 6. Duplicate expected totals rejected
    let mut dup_req = base_req.clone();
    dup_req.expected_totals = Some(vec![
        ExpectedQuantityTotalInput::new("concrete_volume", 5.0, "m³"),
        ExpectedQuantityTotalInput::new("concrete_volume", 5.0, "m³"),
    ]);
    assert!(preview_dxf_quantity(dir.path(), &dup_req)
        .unwrap_err()
        .contains("duplicate expected total"));

    // 7. Unknown label rejected
    let mut unknown_label_req = base_req.clone();
    unknown_label_req.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "unknown_steel_beams",
        5.0,
        "m³",
    )]);
    assert!(preview_dxf_quantity(dir.path(), &unknown_label_req)
        .unwrap_err()
        .contains("unknown quantity label"));

    // 8. Non-finite value rejected
    let mut nan_req = base_req;
    nan_req.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "concrete_volume",
        f64::NAN,
        "m³",
    )]);
    assert!(preview_dxf_quantity(dir.path(), &nan_req)
        .unwrap_err()
        .contains("finite"));
}

#[test]
fn test_preview_token_sensitivity_across_all_bound_inputs() {
    let dir = setup_workspace();
    write_comprehensive_geometry_dxf(&dir.path().join("plan_a.dxf"), DxfDrawingUnits::Millimeters);
    write_comprehensive_geometry_dxf(&dir.path().join("plan_b.dxf"), DxfDrawingUnits::Millimeters);

    let base_req = DxfQuantityRequest::new(
        "plan_a.dxf",
        "output_a.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::concrete_from_area(0.25),
        )],
    );
    let base_preview = preview_dxf_quantity(dir.path(), &base_req).unwrap();

    // Identical inputs generate distinct single-use signed tokens (unique nonces)
    let repeat_preview = preview_dxf_quantity(dir.path(), &base_req).unwrap();
    assert!(base_preview.preview_token.starts_with("cemp.ptok.v1."));
    assert!(repeat_preview.preview_token.starts_with("cemp.ptok.v1."));
    assert_ne!(base_preview.preview_token, repeat_preview.preview_token);

    // 1. Source DXF path changed (even with identical bytes!)
    let mut req_path = base_req.clone();
    req_path.input_file = "plan_b.dxf".into();
    let p_path = preview_dxf_quantity(dir.path(), &req_path).unwrap();
    assert_ne!(base_preview.preview_token, p_path.preview_token);

    // 2. Source DXF bytes modified
    write_comprehensive_geometry_dxf(&dir.path().join("plan_b.dxf"), DxfDrawingUnits::Meters);
    let p_bytes = preview_dxf_quantity(dir.path(), &req_path).unwrap();
    assert_ne!(p_path.preview_token, p_bytes.preview_token);

    // 3. Unit override changed
    let mut req_unit = base_req.clone();
    req_unit.unit_override = Some(DxfDrawingUnits::Meters);
    let p_unit = preview_dxf_quantity(dir.path(), &req_unit).unwrap();
    assert_ne!(base_preview.preview_token, p_unit.preview_token);

    // 4. Import policy changed
    let mut req_imp = base_req.clone();
    req_imp.import_policy = ImportPolicy::Permissive;
    let p_imp = preview_dxf_quantity(dir.path(), &req_imp).unwrap();
    assert_ne!(base_preview.preview_token, p_imp.preview_token);

    // 5. Measurement policy changed
    let mut req_meas = base_req.clone();
    req_meas.measurement_policy = MeasurementPolicy::Permissive;
    let p_meas = preview_dxf_quantity(dir.path(), &req_meas).unwrap();
    assert_ne!(base_preview.preview_token, p_meas.preview_token);

    // 6. Tolerance changed
    let mut req_tol = base_req.clone();
    req_tol.tolerance = Some(ToleranceConfig {
        linear_m: 1e-5,
        angular_rad: 1e-5,
        relative: 1e-8,
    });
    let p_tol = preview_dxf_quantity(dir.path(), &req_tol).unwrap();
    assert_ne!(base_preview.preview_token, p_tol.preview_token);

    // 7. Layer filter changed
    let req_layers = DxfQuantityRequest::new(
        "plan_a.dxf",
        "output_a.xlsx",
        "Quantities",
        vec!["SLABS".into(), "BEAMS".into()],
        vec![
            LayerTakeoffRecipe::new("SLABS", LayerRecipeOperation::concrete_from_area(0.25)),
            LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
        ],
    );
    let p_layers = preview_dxf_quantity(dir.path(), &req_layers).unwrap();
    assert_ne!(base_preview.preview_token, p_layers.preview_token);

    // 8. Recipe operation changed
    let req_recipe = DxfQuantityRequest::new(
        "plan_a.dxf",
        "output_a.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Area),
        )],
    );
    let p_recipe = preview_dxf_quantity(dir.path(), &req_recipe).unwrap();
    assert_ne!(base_preview.preview_token, p_recipe.preview_token);

    // 9. Concrete thickness changed
    let req_thick = DxfQuantityRequest::new(
        "plan_a.dxf",
        "output_a.xlsx",
        "Quantities",
        vec!["SLABS".into()],
        vec![LayerTakeoffRecipe::new(
            "SLABS",
            LayerRecipeOperation::concrete_from_area(0.30),
        )],
    );
    let p_thick = preview_dxf_quantity(dir.path(), &req_thick).unwrap();
    assert_ne!(base_preview.preview_token, p_thick.preview_token);

    // 10. Independent expected total changed
    let mut req_exp = base_req.clone();
    req_exp.expected_totals = Some(vec![ExpectedQuantityTotalInput::new(
        "concrete_volume",
        5.0,
        "m³",
    )]);
    let p_exp = preview_dxf_quantity(dir.path(), &req_exp).unwrap();
    assert_ne!(base_preview.preview_token, p_exp.preview_token);

    // 11. Output path changed
    let mut req_out = base_req.clone();
    req_out.output_file = "output_b.xlsx".into();
    let p_out = preview_dxf_quantity(dir.path(), &req_out).unwrap();
    assert_ne!(base_preview.preview_token, p_out.preview_token);

    // 12. Worksheet name changed
    let mut req_ws = base_req.clone();
    req_ws.worksheet = "SlabSchedule".into();
    let p_ws = preview_dxf_quantity(dir.path(), &req_ws).unwrap();
    assert_ne!(base_preview.preview_token, p_ws.preview_token);

    // 13-16. Direct token sensitivity checks for project ID, project revision, EngineeringTable row/cell, and inner Excel preview token
    let enabled = vec![
        GeometryMeasurementKind::Length,
        GeometryMeasurementKind::Area,
        GeometryMeasurementKind::Perimeter,
        GeometryMeasurementKind::Circumference,
    ];
    let base_token_input = PreviewTokenInput {
        project_id: &base_preview.project_id,
        project_revision: base_preview.project_revision,
        source_dxf_path: &base_preview.input_file,
        source_dxf_sha256: &base_preview.source_sha256,
        declared_units: base_preview.declared_units,
        effective_units: base_preview.effective_units,
        unit_override: base_preview.unit_override,
        import_policy: base_preview.import_policy,
        measurement_policy: base_preview.measurement_policy,
        enabled_measurements: &enabled,
        tolerance: base_preview.tolerance,
        selected_layers: &base_preview.selected_layers,
        recipes: &base_preview.recipes,
        expected_totals: None,
        output_xlsx_path: &base_preview.output_file,
        worksheet: &base_preview.worksheet,
        table: &base_preview.table,
        inner_excel_preview_token: &base_preview.inner_excel_preview_token,
    };
    let base_fingerprint = compute_dxf_quantity_preview_token(&base_token_input).unwrap();
    assert_eq!(base_fingerprint.len(), 64);

    // 13. Project identity changed
    let mut by_proj_id = base_token_input.clone();
    by_proj_id.project_id = "DIFFERENT-PROJECT-ID";
    assert_ne!(
        compute_dxf_quantity_preview_token(&by_proj_id).unwrap(),
        base_fingerprint
    );

    // 14. Project revision changed
    let mut by_proj_rev = base_token_input.clone();
    by_proj_rev.project_revision = base_preview.project_revision + 1;
    assert_ne!(
        compute_dxf_quantity_preview_token(&by_proj_rev).unwrap(),
        base_fingerprint
    );

    // 15. EngineeringTable cell changed
    let mut modified_table = base_preview.table.clone();
    modified_table.rows[0].cells[3] = TableCell {
        value: TableCellValue::Number(999.0),
        source: None,
    };
    let mut by_table_cell = base_token_input.clone();
    by_table_cell.table = &modified_table;
    assert_ne!(
        compute_dxf_quantity_preview_token(&by_table_cell).unwrap(),
        base_fingerprint
    );

    // EngineeringTable row added
    let mut added_row_table = base_preview.table.clone();
    let mut extra_row: TableRow = added_row_table.rows[0].clone();
    extra_row.id = "extra_entity:concrete_volume".into();
    added_row_table.rows.push(extra_row);
    let mut by_table_row = base_token_input.clone();
    by_table_row.table = &added_row_table;
    assert_ne!(
        compute_dxf_quantity_preview_token(&by_table_row).unwrap(),
        base_fingerprint
    );

    // 16. Inner Excel preview token changed
    let mut by_inner_token = base_token_input;
    by_inner_token.inner_excel_preview_token = "modified_inner_excel_token";
    assert_ne!(
        compute_dxf_quantity_preview_token(&by_inner_token).unwrap(),
        base_fingerprint
    );

    // 17. Manually corrupted token rejected on apply
    let corrupted_apply = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: base_req,
            preview_token: "corrupted_token_000000".into(),
            approved: true,
            allow_partial_results: false,
        },
    );
    assert!(corrupted_apply.unwrap_err().contains("preview token"));
    assert!(
        !BTreeMap::<QuantityKind, QuantityValue>::new().contains_key(&QuantityKind::ConcreteVolume)
    );
}

// =============================================================================
// M3.5.4 — Transaction Hardening, Failure Injection, and Preservation Tests
// =============================================================================

struct FailingWorkbookTempWriter;

impl std::io::Write for FailingWorkbookTempWriter {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("injected temporary file write error"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct InjectedDxfExcelFileSystem {
    base: cemp_mcp::tools::StandardExcelFileSystem,
    fail_create_temp_label: Option<String>,
    fail_temp_write_label: Option<String>,
    fail_create_workbook_bytes: bool,
    corrupt_readback_quantity_value: bool,
    fail_readback_inspect: bool,
    fail_backup: bool,
    fail_backup_digest: bool,
    corrupt_backup_digest: bool,
    fail_replace_rename: bool,
    fail_restore_rename: bool,
    fail_manifest_replace: bool,
    fail_manifest_restore: bool,
    fail_manifest_cleanup: bool,
    fail_workbook_backup_cleanup: bool,
    on_inspect_workbook_hook: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl cemp_mcp::tools::ExcelFileSystem for InjectedDxfExcelFileSystem {
    fn create_temp(
        &mut self,
        directory: &Path,
        prefix: &str,
    ) -> Result<(std::path::PathBuf, Box<dyn std::io::Write>), String> {
        if let Some(ref label) = self.fail_create_temp_label {
            if prefix.contains(label) {
                return Err(format!("injected temp creation failure for {prefix}"));
            }
        }
        let (path, real_writer) = self.base.create_temp(directory, prefix)?;
        if let Some(ref label) = self.fail_temp_write_label {
            if prefix.contains(label) {
                drop(real_writer);
                return Ok((path, Box::new(FailingWorkbookTempWriter)));
            }
        }
        Ok((path, real_writer))
    }

    fn backup_file(&mut self, source: &Path, prefix: &str) -> Result<std::path::PathBuf, String> {
        if self.fail_backup {
            return Err("injected backup creation failure".into());
        }
        self.base.backup_file(source, prefix)
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        let from_str = from.to_string_lossy();
        let to_str = to.to_string_lossy();

        if self.fail_restore_rename && from_str.contains("backup") && to_str.ends_with(".xlsx") {
            return Err("injected workbook restore failure".into());
        }
        if self.fail_manifest_replace
            && from_str.contains(".manifest.cemp-tmp-")
            && to_str.ends_with("manifest.json")
        {
            return Err("injected manifest replacement failure".into());
        }
        if self.fail_manifest_restore
            && from_str.contains("manifest-backup")
            && to_str.ends_with("manifest.json")
        {
            return Err("injected manifest restoration failure".into());
        }
        if self.fail_replace_rename
            && from_str.contains(".workbook.cemp-tmp-")
            && to_str.ends_with(".xlsx")
        {
            return Err("injected workbook replacement failure".into());
        }
        self.base.rename(from, to)
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), String> {
        let path_str = path.to_string_lossy();
        if self.fail_manifest_cleanup && path_str.contains("manifest-backup") {
            return Err("injected manifest backup cleanup failure".into());
        }
        if self.fail_workbook_backup_cleanup && path_str.contains("workbook-backup") {
            return Err("injected workbook backup cleanup failure".into());
        }
        self.base.remove_file(path)
    }

    fn inspect_workbook(&self, path: &Path) -> Result<cemp_excel::WorkbookInspection, String> {
        let path_str = path.to_string_lossy();
        if path_str.contains(".workbook.cemp-tmp-") {
            if let Some(ref hook) = self.on_inspect_workbook_hook {
                hook();
            }
        }
        if self.fail_readback_inspect && path_str.contains(".workbook.cemp-tmp-") {
            return Err("injected readback inspection failure".into());
        }
        let mut inspection = self.base.inspect_workbook(path)?;
        if self.corrupt_readback_quantity_value && path_str.contains(".workbook.cemp-tmp-") {
            for sheet in &mut inspection.worksheets {
                for cell in &mut sheet.cells {
                    if cell.row >= 2 && matches!(cell.value, cemp_excel::CellValue::Number(_)) {
                        cell.value = cemp_excel::CellValue::Number(99999.0);
                    }
                }
            }
        }
        Ok(inspection)
    }

    fn assess_preservation(
        &self,
        path: &Path,
    ) -> Result<cemp_excel::WorkbookPreservationReport, String> {
        self.base.assess_preservation(path)
    }

    fn create_workbook_bytes(&self, spec: &cemp_excel::WorkbookSpec) -> Result<Vec<u8>, String> {
        if self.fail_create_workbook_bytes {
            return Err("injected workbook serialization failure".into());
        }
        self.base.create_workbook_bytes(spec)
    }

    fn file_digest(&self, path: &Path) -> Result<(String, u64), String> {
        let path_str = path.to_string_lossy();
        if self.fail_backup_digest && path_str.contains("backup") {
            return Err("injected backup digest failure".into());
        }
        if self.corrupt_backup_digest && path_str.contains("backup") {
            return Ok(("0".repeat(64), 1234));
        }
        self.base.file_digest(path)
    }
}

#[test]
fn test_m3_5_4_apply_preconditions_stale_state_and_path_safety() {
    let dir = setup_workspace();
    let dxf_path = dir.path().join("plan.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);

    let req = DxfQuantityRequest::new(
        "plan.dxf",
        "schedule.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let preview = preview_dxf_quantity(dir.path(), &req).unwrap();

    // 1. Apply without approved=true
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req.clone(),
            preview_token: preview.preview_token.clone(),
            approved: false,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("approved=true"));

    // 2. Apply with changed recipe / output_file / worksheet
    let mut modified_recipe_req = req.clone();
    modified_recipe_req.selected_layers = vec!["WALLS".into()];
    modified_recipe_req.recipes = vec![LayerTakeoffRecipe::new(
        "WALLS",
        LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
    )];
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: modified_recipe_req,
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("preview token is invalid or stale"));

    let mut modified_out_req = req.clone();
    modified_out_req.output_file = "other.xlsx".into();
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: modified_out_req,
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("preview token is invalid or stale"));

    let mut modified_ws_req = req.clone();
    modified_ws_req.worksheet = "OtherSheet".into();
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: modified_ws_req,
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("preview token is invalid or stale"));

    // 3. Stale source DXF modified after preview
    fs::write(
        &dxf_path,
        format!("{}\n", fs::read_to_string(&dxf_path).unwrap()),
    )
    .unwrap();
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req.clone(),
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("preview token is invalid or stale"));

    // Refresh preview and test stale project revision modified after preview
    let fresh_preview = preview_dxf_quantity(dir.path(), &req).unwrap();
    let proj_path = dir.path().join("cemp_project.json");
    let man_path = dir.path().join("manifest.json");
    let orig_proj_bytes = fs::read(&proj_path).unwrap();
    let orig_man_bytes = fs::read(&man_path).unwrap();
    let mut proj: cemp_project::Project = serde_json::from_slice(&orig_proj_bytes).unwrap();
    let mut man: cemp_project::manifest::ArtifactManifest =
        serde_json::from_slice(&orig_man_bytes).unwrap();
    proj.revision += 1;
    man.project_revision += 1;
    fs::write(&proj_path, serde_json::to_vec_pretty(&proj).unwrap()).unwrap();
    fs::write(&man_path, serde_json::to_vec_pretty(&man).unwrap()).unwrap();
    assert!(apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req.clone(),
            preview_token: fresh_preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        }
    )
    .unwrap_err()
    .contains("preview token is invalid or stale"));
    fs::write(&proj_path, orig_proj_bytes).unwrap();
    fs::write(&man_path, orig_man_bytes).unwrap();

    // 4. Path safety: traversal, absolute path, source/output collision
    let mut traversal_in = req.clone();
    traversal_in.input_file = "../escape.dxf".into();
    assert!(preview_dxf_quantity(dir.path(), &traversal_in).is_err());

    let mut traversal_out = req.clone();
    traversal_out.output_file = "../escape.xlsx".into();
    assert!(preview_dxf_quantity(dir.path(), &traversal_out).is_err());

    let mut abs_out = req.clone();
    abs_out.output_file = if cfg!(windows) {
        r"C:\Windows\Temp\escape.xlsx".into()
    } else {
        "/tmp/escape.xlsx".into()
    };
    assert!(preview_dxf_quantity(dir.path(), &abs_out).is_err());

    let mut collision = req;
    collision.output_file = "plan.dxf".into();
    assert!(preview_dxf_quantity(dir.path(), &collision)
        .unwrap_err()
        .contains("cannot be identical"));
}

#[test]
fn test_m3_5_4_fail_closed_preservation_for_unmanaged_workbooks_and_formulas() {
    use cemp_excel::{create_workbook, CellValue, WorkbookSpec, WorksheetSpec};
    use cemp_mcp::tools::file_digest;

    let dir = setup_workspace();
    let dxf_path = dir.path().join("plan.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);

    // Create an unmanaged XLSX workbook (has worksheet "UnmanagedSheet" without __CEMP_METADATA__)
    let unmanaged_xlsx = dir.path().join("unmanaged.xlsx");
    create_workbook(
        &unmanaged_xlsx,
        &WorkbookSpec {
            worksheets: vec![WorksheetSpec {
                name: "UnmanagedSheet".into(),
                rows: vec![vec![CellValue::Text("User Manual Data".into())]],
            }],
        },
    )
    .unwrap();
    let (orig_unmanaged_sha, _) = file_digest(&unmanaged_xlsx).unwrap();

    let req = DxfQuantityRequest::new(
        "plan.dxf",
        "unmanaged.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );
    let preview = preview_dxf_quantity(dir.path(), &req).unwrap();
    assert!(!preview.excel_preview.preservation_safe);
    assert!(!preview.can_apply);
    assert!(!preview.apply_blockers.is_empty());

    let apply_err = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req,
            preview_token: preview.preview_token,
            approved: true,
            allow_partial_results: false,
        },
    )
    .unwrap_err();
    assert!(apply_err.contains("preservation"));

    // Original unmanaged workbook SHA-256 is completely untouched
    let (after_unmanaged_sha, _) = file_digest(&unmanaged_xlsx).unwrap();
    assert_eq!(orig_unmanaged_sha, after_unmanaged_sha);
}

#[test]
fn test_m3_5_4_failure_injection_matrix_and_concurrency_locking() {
    use cemp_mcp::tools::{acquire_workbook_lock, file_digest, handle_manifest_verify};
    use cemp_mcp::workflows::dxf_quantity::apply_dxf_quantity_with_filesystem;

    let dir = setup_workspace();
    let dxf_path = dir.path().join("plan.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);

    let req = DxfQuantityRequest::new(
        "plan.dxf",
        "takeoff.xlsx",
        "Quantities",
        vec!["BEAMS".into()],
        vec![LayerTakeoffRecipe::new(
            "BEAMS",
            LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
        )],
    );

    // First create an initial valid takeoff workbook on disk so we can test both initial creation and existing-file replacement/backup/rollback!
    let initial_preview = preview_dxf_quantity(dir.path(), &req).unwrap();
    let initial_apply = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req.clone(),
            preview_token: initial_preview.preview_token,
            approved: true,
            allow_partial_results: false,
        },
    )
    .unwrap();
    assert!(initial_apply.committed);
    let xlsx_path = dir.path().join("takeoff.xlsx");
    let manifest_path = dir.path().join("manifest.json");
    let (baseline_xlsx_sha, _) = file_digest(&xlsx_path).unwrap();
    let (baseline_manifest_sha, _) = file_digest(&manifest_path).unwrap();

    // Now prepare an updated takeoff request (BEAMS + WALLS) against the existing takeoff.xlsx
    let update_req = DxfQuantityRequest::new(
        "plan.dxf",
        "takeoff.xlsx",
        "Quantities",
        vec!["BEAMS".into(), "WALLS".into()],
        vec![
            LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
            LayerTakeoffRecipe::new(
                "WALLS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
        ],
    );
    let fresh_apply = || {
        let p = preview_dxf_quantity(dir.path(), &update_req).unwrap();
        DxfQuantityApplyRequest {
            request: update_req.clone(),
            preview_token: p.preview_token,
            approved: true,
            allow_partial_results: false,
        }
    };

    // 1. Workbook temp creation failure -> preserves original workbook and manifest
    {
        let mut fs_inj = InjectedDxfExcelFileSystem {
            fail_create_temp_label: Some("workbook".into()),
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_inj)
            .unwrap_err();
        assert!(err.contains("injected temp creation failure"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
        assert_eq!(
            file_digest(&manifest_path).unwrap().0,
            baseline_manifest_sha
        );
    }

    // 2. Workbook write failure (create_workbook_bytes and temp write failure) -> preserves original workbook
    {
        let mut fs_inj = InjectedDxfExcelFileSystem {
            fail_create_workbook_bytes: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_inj)
            .unwrap_err();
        assert!(err.contains("injected workbook serialization failure"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);

        let mut fs_write_inj = InjectedDxfExcelFileSystem {
            fail_temp_write_label: Some("workbook".into()),
            ..Default::default()
        };
        let err_w =
            apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_write_inj)
                .unwrap_err();
        assert!(err_w.contains("failed to write temporary workbook"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    }

    // 3. Readback failure (inspection error AND semantic QuantityReport mismatch) -> cleans temp and preserves original workbook
    {
        let mut fs_insp = InjectedDxfExcelFileSystem {
            fail_readback_inspect: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_insp)
            .unwrap_err();
        assert!(err.contains("failed to inspect generated temporary workbook"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);

        let mut fs_sem = InjectedDxfExcelFileSystem {
            corrupt_readback_quantity_value: true,
            ..Default::default()
        };
        let err_sem = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_sem)
            .unwrap_err();
        assert!(err_sem.contains("readback verification"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    }

    // 4. Backup creation failure -> preserves original workbook
    {
        let mut fs_bak = InjectedDxfExcelFileSystem {
            fail_backup: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_bak)
            .unwrap_err();
        assert!(err.contains("injected backup creation failure"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    }

    // 5. Backup digest calculation failure & backup digest mismatch -> restores original workbook
    {
        let mut fs_dig = InjectedDxfExcelFileSystem {
            fail_backup_digest: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_dig)
            .unwrap_err();
        assert!(err.contains("backup digest calculation failed"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);

        let mut fs_corrupt_dig = InjectedDxfExcelFileSystem {
            corrupt_backup_digest: true,
            ..Default::default()
        };
        let err_mismatch =
            apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_corrupt_dig)
                .unwrap_err();
        assert!(err_mismatch.contains("backup digest mismatch"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    }

    // 6. Replacement failure -> restores original workbook
    {
        let mut fs_rep = InjectedDxfExcelFileSystem {
            fail_replace_rename: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_rep)
            .unwrap_err();
        assert!(err.contains("previous output restored"));
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    }

    // 7. Manifest update failure -> rolls back workbook to original state
    {
        let mut fs_man = InjectedDxfExcelFileSystem {
            fail_manifest_replace: true,
            ..Default::default()
        };
        let err = apply_dxf_quantity_with_filesystem(dir.path(), &fresh_apply(), &mut fs_man)
            .unwrap_err();
        assert!(
            err.contains("manifest registration failed")
                && err.contains("previous workbook restored")
        );
        assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
        assert_eq!(
            file_digest(&manifest_path).unwrap().0,
            baseline_manifest_sha
        );
    }

    // 8. Concurrent apply attempts blocked by in-process workbook lock
    {
        let _lock = acquire_workbook_lock(&xlsx_path).unwrap();
        let err = apply_dxf_quantity(dir.path(), &fresh_apply()).unwrap_err();
        assert!(err.contains("currently locked by another in-progress operation"));
    }

    // 9. Backup cleanup failures (both manifest and workbook) -> transaction stays committed with warnings & recovery_artifacts
    {
        let mut fs_clean = InjectedDxfExcelFileSystem {
            fail_manifest_cleanup: true,
            fail_workbook_backup_cleanup: true,
            ..Default::default()
        };
        let commit_req = fresh_apply();
        let report =
            apply_dxf_quantity_with_filesystem(dir.path(), &commit_req, &mut fs_clean).unwrap();
        assert!(report.committed);
        assert!(report.readback_verified);
        assert!(report.quantity_report_readback_verified);
        assert!(report.manifest_registered);
        assert_eq!(report.warnings.len(), 2);
        assert_eq!(report.recovery_artifacts.len(), 2);
        assert_ne!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
        assert!(
            handle_manifest_verify(dir.path(), None)
                .unwrap()
                .is_all_valid
        );

        // SEC-002: Replaying the consumed preview_token must fail closed even on the same workspace
        let replay_err = apply_dxf_quantity(dir.path(), &commit_req).unwrap_err();
        assert!(
            replay_err.contains("already been consumed")
                || replay_err.contains("replay")
                || replay_err.contains("stale"),
            "unexpected replay error: {replay_err}"
        );
    }

    // 10. Replacement + restoration failure -> preserves recovery artifact and reports its path
    {
        let second_preview = preview_dxf_quantity(dir.path(), &req).unwrap();
        let second_apply_req = DxfQuantityApplyRequest {
            request: req,
            preview_token: second_preview.preview_token,
            approved: true,
            allow_partial_results: false,
        };
        let mut fs_double_fail = InjectedDxfExcelFileSystem {
            fail_replace_rename: true,
            fail_restore_rename: true,
            ..Default::default()
        };
        let err =
            apply_dxf_quantity_with_filesystem(dir.path(), &second_apply_req, &mut fs_double_fail)
                .unwrap_err();
        assert!(err.contains("recovery artifact preserved at"));
        assert!(err.contains("restoration failed"));
    }
}

#[test]
fn test_m3_5_5_dxf_source_snapshot_integrity_and_pre_replacement_validation() {
    use cemp_mcp::tools::{file_digest, handle_manifest_verify};
    use cemp_mcp::workflows::dxf_quantity::apply_dxf_quantity_with_filesystem;
    use sha2::{Digest, Sha256};
    use std::sync::Arc;

    let dir = setup_workspace();
    let dxf_path = dir.path().join("source_model.dxf");
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);

    let req = DxfQuantityRequest::new(
        "source_model.dxf",
        "takeoff_schedule.xlsx",
        "Quantities",
        vec!["BEAMS".into(), "WALLS".into()],
        vec![
            LayerTakeoffRecipe::new(
                "BEAMS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
            LayerTakeoffRecipe::new(
                "WALLS",
                LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
            ),
        ],
    );

    // 1. Hash and parser use the exact same byte snapshot
    let raw_bytes_on_disk = fs::read(&dxf_path).unwrap();
    let expected_sha256 = hex::encode(Sha256::digest(&raw_bytes_on_disk));
    let expected_size_bytes = raw_bytes_on_disk.len() as u64;

    let preview = preview_dxf_quantity(dir.path(), &req).unwrap();
    assert_eq!(preview.source_sha256, expected_sha256);
    assert_eq!(preview.source_size_bytes, expected_size_bytes);
    assert_eq!(preview.quantity_row_count, 2);
    for row in &preview.quantity_rows {
        let source = row.source.as_ref().expect("source must exist");
        let art = source
            .artifact
            .as_ref()
            .expect("artifact context must exist");
        assert_eq!(art.artifact_path.as_deref(), Some("source_model.dxf"));
        assert_eq!(
            art.artifact_sha256.as_deref(),
            Some(expected_sha256.as_str())
        );
    }
    assert!(preview.preview_token.starts_with("cemp.ptok.v1."));
    assert!(preview.can_apply);

    // 2. Successful preview and apply with unchanged source
    let xlsx_path = dir.path().join("takeoff_schedule.xlsx");
    let manifest_path = dir.path().join("manifest.json");
    let apply_report = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: req.clone(),
            preview_token: preview.preview_token.clone(),
            approved: true,
            allow_partial_results: false,
        },
    )
    .unwrap();
    assert!(apply_report.committed);
    assert!(apply_report.readback_verified);
    assert!(apply_report.quantity_report_readback_verified);
    assert!(apply_report.manifest_registered);
    assert_eq!(apply_report.source_sha256, expected_sha256);

    let (baseline_xlsx_sha, _) = file_digest(&xlsx_path).unwrap();
    let (baseline_manifest_sha, _) = file_digest(&manifest_path).unwrap();
    let manifest_rep = handle_manifest_verify(dir.path(), None).unwrap();
    assert!(manifest_rep.is_all_valid);
    assert!(manifest_rep
        .items
        .iter()
        .any(|it| it.path == "takeoff_schedule.xlsx" && it.is_deliverable));

    // 3. Source DXF modified after preview but before apply -> caught by preview token recomputation
    let mut updated_req = req.clone();
    updated_req.selected_layers.push("CURBS".into());
    updated_req.recipes.push(LayerTakeoffRecipe::new(
        "CURBS",
        LayerRecipeOperation::direct_geometry(GeometryMeasurementKind::Length),
    ));
    let preview_before_mod = preview_dxf_quantity(dir.path(), &updated_req).unwrap();

    // Modify source DXF on disk
    let mut mod_bytes = fs::read(&dxf_path).unwrap();
    mod_bytes.extend_from_slice(b" ");
    fs::write(&dxf_path, &mod_bytes).unwrap();

    let err_stale = apply_dxf_quantity(
        dir.path(),
        &DxfQuantityApplyRequest {
            request: updated_req.clone(),
            preview_token: preview_before_mod.preview_token,
            approved: true,
            allow_partial_results: false,
        },
    )
    .unwrap_err();
    assert!(err_stale.contains("preview token is invalid or stale"));
    // Target XLSX and manifest remain untouched
    assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    assert_eq!(
        file_digest(&manifest_path).unwrap().0,
        baseline_manifest_sha
    );

    // 4. Source DXF modified after apply recomputation but before pre-replacement validator
    let fresh_preview = preview_dxf_quantity(dir.path(), &updated_req).unwrap();
    let fresh_apply_req = DxfQuantityApplyRequest {
        request: updated_req.clone(),
        preview_token: fresh_preview.preview_token,
        approved: true,
        allow_partial_results: false,
    };

    let dxf_path_clone = dxf_path.clone();
    let mut fs_mod_during_readback = InjectedDxfExcelFileSystem {
        on_inspect_workbook_hook: Some(Arc::new(move || {
            let mut b = fs::read(&dxf_path_clone).unwrap();
            b.push(b'\n');
            fs::write(&dxf_path_clone, b).unwrap();
        })),
        ..Default::default()
    };
    let err_pre_replace_mod = apply_dxf_quantity_with_filesystem(
        dir.path(),
        &fresh_apply_req,
        &mut fs_mod_during_readback,
    )
    .unwrap_err();
    assert!(err_pre_replace_mod.contains("source DXF was modified concurrently before replacement"));
    // Target XLSX and manifest remain strictly untouched
    assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    assert_eq!(
        file_digest(&manifest_path).unwrap().0,
        baseline_manifest_sha
    );

    // 5. Source path resolution changing or failing:
    // 5a. Source DXF file deleted after apply recomputation but before pre-replacement validator
    let fresh_preview_del = preview_dxf_quantity(dir.path(), &updated_req).unwrap();
    let fresh_apply_req_del = DxfQuantityApplyRequest {
        request: updated_req.clone(),
        preview_token: fresh_preview_del.preview_token,
        approved: true,
        allow_partial_results: false,
    };

    let dxf_path_clone2 = dxf_path.clone();
    let mut fs_del_during_readback = InjectedDxfExcelFileSystem {
        on_inspect_workbook_hook: Some(Arc::new(move || {
            let _ = fs::remove_file(&dxf_path_clone2);
        })),
        ..Default::default()
    };
    let err_pre_replace_del = apply_dxf_quantity_with_filesystem(
        dir.path(),
        &fresh_apply_req_del,
        &mut fs_del_during_readback,
    )
    .unwrap_err();
    assert!(err_pre_replace_del.contains("does not exist or is not a file before replacement"));
    assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    assert_eq!(
        file_digest(&manifest_path).unwrap().0,
        baseline_manifest_sha
    );

    // 5b. Source DXF replaced by a directory after apply recomputation but before pre-replacement validator
    write_comprehensive_geometry_dxf(&dxf_path, DxfDrawingUnits::Millimeters);
    let fresh_preview_dir = preview_dxf_quantity(dir.path(), &updated_req).unwrap();
    let fresh_apply_req_dir = DxfQuantityApplyRequest {
        request: updated_req,
        preview_token: fresh_preview_dir.preview_token,
        approved: true,
        allow_partial_results: false,
    };

    let dxf_path_clone3 = dxf_path.clone();
    let mut fs_dir_during_readback = InjectedDxfExcelFileSystem {
        on_inspect_workbook_hook: Some(Arc::new(move || {
            let _ = fs::remove_file(&dxf_path_clone3);
            fs::create_dir(&dxf_path_clone3).unwrap();
        })),
        ..Default::default()
    };
    let err_pre_replace_dir = apply_dxf_quantity_with_filesystem(
        dir.path(),
        &fresh_apply_req_dir,
        &mut fs_dir_during_readback,
    )
    .unwrap_err();
    assert!(err_pre_replace_dir.contains("does not exist or is not a file before replacement"));
    assert_eq!(file_digest(&xlsx_path).unwrap().0, baseline_xlsx_sha);
    assert_eq!(
        file_digest(&manifest_path).unwrap().0,
        baseline_manifest_sha
    );
}
