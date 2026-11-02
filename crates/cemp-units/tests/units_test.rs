use cemp_units::*;

#[test]
fn test_length_conversion() {
    let l_m = Length::meters(2.5);
    let l_mm: LengthMm = l_m.to();
    assert!((l_mm.value() - 2500.0).abs() < 1e-9);

    let l_mm2 = Length::millimeters(500.0);
    let l_m2: LengthMeter = l_mm2.to();
    assert!((l_m2.value() - 0.5).abs() < 1e-9);
}

#[test]
fn test_force_conversion() {
    let f_kn = Force::kilonewtons(15.0);
    let f_n: ForceN = f_kn.to();
    assert!((f_n.value() - 15000.0).abs() < 1e-9);
}

#[test]
fn test_stress_physical_division() {
    // Stress = Force / Area
    // 50,000 N applied over 2,000 mm² = 25 N/mm² = 25 MPa
    let force = Force::newtons(50_000.0);
    let area = Area::square_millimeters(2_000.0);
    let stress: StressMpa = force / area;
    assert!((stress.value() - 25.0).abs() < 1e-9);
    assert_eq!(stress.unit_symbol(), "MPa");
}

#[test]
fn test_moment_calculation() {
    // Moment = Force * Length
    let force = Force::kilonewtons(10.0);
    let arm = Length::meters(3.0);
    let moment: MomentKnM = arm * force;
    assert!((moment.value() - 30.0).abs() < 1e-9);
    assert_eq!(moment.unit_symbol(), "kN·m");
}

#[test]
fn test_serialization_preserves_unit() {
    let length = Length::millimeters(1250.0);
    let json = serde_json::to_string(&length).unwrap();
    assert!(json.contains("\"value\":1250.0"));
    assert!(json.contains("\"unit\":\"mm\""));

    let deserialized: LengthMm = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.value(), 1250.0);
}
