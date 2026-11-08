use cemp_units::*;

#[test]
fn test_length_conversion() {
    let l_m = Length::meters(2.5);
    let l_mm: LengthMm = l_m.to();
    assert!((l_mm.value() - 2500.0).abs() < 1e-9);

    let l_cm: LengthCm = l_m.to();
    assert!((l_cm.value() - 250.0).abs() < 1e-9);

    let l_inch = Length::inches(10.0);
    let l_m_from_in: LengthMeter = l_inch.to();
    assert!((l_m_from_in.value() - 0.254).abs() < 1e-9);

    let l_foot = Length::feet(5.0);
    let l_m_from_ft: LengthMeter = l_foot.to();
    assert!((l_m_from_ft.value() - 1.524).abs() < 1e-9);

    let l_mm2 = Length::millimeters(500.0);
    let l_m2: LengthMeter = l_mm2.to();
    assert!((l_m2.value() - 0.5).abs() < 1e-9);
}

#[test]
fn test_force_conversion() {
    let f_kn = Force::kilonewtons(15.0);
    let f_n: ForceN = f_kn.to();
    assert!((f_n.value() - 15000.0).abs() < 1e-9);

    let f_n2 = Force::newtons(450.0);
    let f_kn2: ForceKn = f_n2.to();
    assert!((f_kn2.value() - 0.45).abs() < 1e-9);
}

#[test]
fn test_stress_physical_division_and_conversions() {
    // Stress = Force / Area
    // 50,000 N applied over 2,000 mm² = 25 N/mm² = 25 MPa
    let force = Force::newtons(50_000.0);
    let area_mm = Area::square_millimeters(2_000.0);
    let stress: StressMpa = force / area_mm;
    assert!((stress.value() - 25.0).abs() < 1e-9);
    assert_eq!(stress.unit_symbol(), "MPa");

    // 25 MPa = 25,000 kPa = 25,000,000 Pa
    let stress_kpa: StressKpa = stress.to();
    assert!((stress_kpa.value() - 25_000.0).abs() < 1e-6);

    let stress_pa: StressPa = stress.to();
    assert!((stress_pa.value() - 25_000_000.0).abs() < 1e-3);

    // kN / m² = kPa
    let force_kn = Force::kilonewtons(120.0);
    let area_m2 = Area::square_meters(4.0);
    let pressure_kpa: StressKpa = force_kn / area_m2;
    assert!((pressure_kpa.value() - 30.0).abs() < 1e-9);
    assert_eq!(pressure_kpa.unit_symbol(), "kPa");
}

#[test]
fn test_moment_calculation_and_conversions() {
    // Moment = Force * Length
    let force = Force::kilonewtons(10.0);
    let arm = Length::meters(3.0);
    let moment_knm: MomentKnM = arm * force;
    assert!((moment_knm.value() - 30.0).abs() < 1e-9);
    assert_eq!(moment_knm.unit_symbol(), "kN·m");

    // 30 kN·m = 30,000 N·m = 30,000,000 N·mm
    let moment_nm: MomentNm = moment_knm.to();
    assert!((moment_nm.value() - 30_000.0).abs() < 1e-6);

    let moment_nmm: MomentNmm = moment_knm.to();
    assert!((moment_nmm.value() - 30_000_000.0).abs() < 1e-3);

    // Commutative multiplication: force * arm == arm * force
    let moment_alt: MomentKnM = force * arm;
    assert_eq!(moment_knm.value(), moment_alt.value());
}

#[test]
fn test_area_and_volume_geometry() {
    let width = Length::meters(2.0);
    let height = Length::meters(3.5);
    let area: AreaM2 = width * height;
    assert!((area.value() - 7.0).abs() < 1e-9);

    let length = Length::meters(10.0);
    let volume: VolumeM3 = area * length;
    assert!((volume.value() - 70.0).abs() < 1e-9);

    // mm area and volume
    let b = Length::millimeters(200.0);
    let h = Length::millimeters(500.0);
    let a_mm: AreaMm2 = b * h;
    assert!((a_mm.value() - 100_000.0).abs() < 1e-9);

    let l_mm = Length::millimeters(6_000.0);
    let v_mm: VolumeMm3 = a_mm * l_mm;
    assert!((v_mm.value() - 600_000_000.0).abs() < 1e-9);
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

#[test]
fn test_dimension_reflection() {
    let l = Length::meters(1.0);
    assert_eq!(l.dimension(), Dimension::Length);
    assert_eq!(l.dimension_name(), "Length");

    let s = Stress::megapascals(35.0);
    assert_eq!(s.dimension(), Dimension::Stress);
    assert_eq!(s.dimension_name(), "Stress");
}
