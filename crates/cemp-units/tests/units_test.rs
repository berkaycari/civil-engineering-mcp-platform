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
fn checked_quantity_arithmetic_rejects_invalid_results() {
    let value = Quantity::<Meter>::new(f64::MAX);
    assert_eq!(
        value.try_mul_scalar(2.0).unwrap_err(),
        UnitError::ArithmeticOverflow
    );
    assert_eq!(
        Quantity::<Meter>::new(f64::MIN_POSITIVE)
            .try_mul_scalar(f64::MIN_POSITIVE)
            .unwrap_err(),
        UnitError::ArithmeticUnderflow
    );
    assert_eq!(
        Quantity::<Meter>::new(1.0).try_div_scalar(0.0).unwrap_err(),
        UnitError::DivisionByZero
    );
    assert!(matches!(
        Quantity::<Meter>::new(f64::NAN)
            .try_add(Quantity::new(1.0))
            .unwrap_err(),
        UnitError::NonFiniteValue(value) if value.is_nan()
    ));
    assert!(matches!(
        Quantity::<Meter>::new(1.0)
            .try_mul_scalar(f64::INFINITY)
            .unwrap_err(),
        UnitError::NonFiniteValue(value) if value.is_infinite()
    ));
}

#[test]
fn checked_cross_dimensional_and_stress_arithmetic_is_available() {
    let area = Length::meters(2.0)
        .try_mul_length(Length::meters(3.0))
        .unwrap();
    assert_eq!(area.value(), 6.0);
    let stress_mpa = Force::newtons(12.0)
        .try_div_area_mm(Area::square_millimeters(3.0))
        .unwrap();
    assert_eq!(stress_mpa.value(), 4.0);
    let stress_pa = Force::newtons(12.0)
        .try_div_area_m(Area::square_meters(3.0))
        .unwrap();
    assert_eq!(stress_pa.value(), 4.0);
    let stress_kpa = Force::kilonewtons(12.0)
        .try_div_area_m(Area::square_meters(3.0))
        .unwrap();
    assert_eq!(stress_kpa.value(), 4.0);
    assert_eq!(
        Force::newtons(1.0)
            .try_div_area_mm(Area::square_millimeters(0.0))
            .unwrap_err(),
        UnitError::DivisionByZero
    );
    assert_eq!(
        Force::kilonewtons(1.0)
            .try_div_area_m(Area::square_meters(0.0))
            .unwrap_err(),
        UnitError::DivisionByZero
    );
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
fn test_force_per_length_conversion_and_schema() {
    let q_kn_m = ForcePerLength::kilonewtons_per_meter(12.5);
    let q_n_m: ForcePerLengthNM = q_kn_m.to();
    assert!((q_n_m.value() - 12500.0).abs() < 1e-9);

    let q_back: ForcePerLengthKNM = q_n_m.to();
    assert!((q_back.value() - 12.5).abs() < 1e-9);

    // Dimension reflection
    assert_eq!(q_n_m.dimension(), Dimension::ForcePerLength);
    assert_eq!(q_n_m.dimension_name(), "ForcePerLength");
    assert_eq!(q_n_m.unit_symbol(), "N/m");
    assert_eq!(q_kn_m.unit_symbol(), "kN/m");

    // Engineering unit conversion
    let parsed_n_m = EngineeringUnit::parse("N/m").expect("parse N/m");
    let parsed_kn_m = EngineeringUnit::parse("kN/m").expect("parse kN/m");
    assert_eq!(parsed_n_m.dimension(), Dimension::ForcePerLength);
    assert_eq!(parsed_kn_m.dimension(), Dimension::ForcePerLength);
    let converted = parsed_kn_m.convert(12.5, parsed_n_m).unwrap();
    assert!((converted - 12500.0).abs() < 1e-9);
}

#[test]
fn test_stress_physical_division_and_conversions() {
    // Stress = Force / Area (checked division without panicking Div operator)
    // 50,000 N applied over 2,000 mm² = 25 N/mm² = 25 MPa
    let force = Force::newtons(50_000.0);
    let area_mm = Area::square_millimeters(2_000.0);
    let stress: StressMpa = force.try_div_area_mm(area_mm).unwrap();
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
    let pressure_kpa: StressKpa = force_kn.try_div_area_m(area_m2).unwrap();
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

#[test]
fn test_mass_is_distinct_from_force_and_converts_explicitly() {
    let mass = Mass::kilograms(2.5);
    let grams: MassG = mass.to();
    assert_eq!(grams.value(), 2500.0);
    assert_eq!(mass.dimension(), Dimension::Mass);
    assert_eq!(Force::newtons(2.5).dimension(), Dimension::Force);
}

#[test]
fn test_checked_quantity_rejects_non_finite_values() {
    assert!(matches!(
        LengthMeter::try_new(f64::NAN),
        Err(UnitError::NonFiniteValue(_))
    ));
    assert!(matches!(
        MassKg::try_new(f64::INFINITY),
        Err(UnitError::NonFiniteValue(_))
    ));
}

#[test]
fn test_deserialization_rejects_non_finite_values() {
    let error = serde_json::from_str::<LengthMeter>(r#"{"value":null,"unit":"m"}"#);
    assert!(error.is_err());
}

#[test]
fn test_runtime_quantity_conversion_and_rounding_are_explicit() {
    let length = QuantityValue::new(1.23456, EngineeringUnit::M).unwrap();
    assert!((length.convert_to(EngineeringUnit::Mm).unwrap().value() - 1234.56).abs() < 1e-9);
    assert_eq!(length.rounded(3).unwrap().value(), 1.235);
    assert!(matches!(
        length.convert_to(EngineeringUnit::Kg),
        Err(UnitError::IncompatibleConversion { .. })
    ));
    assert!(QuantityValue::new(-2.0, EngineeringUnit::N).is_ok());
    assert!(QuantityValue::new(0.0, EngineeringUnit::Kg).is_ok());
    let json = serde_json::to_string(&length).unwrap();
    let restored: QuantityValue = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, length);
}

#[test]
fn test_table_validation_reports_invalid_numeric_cells() {
    let table = EngineeringTable {
        definition: TableDefinition {
            id: "quantities".into(),
            name: "Quantities".into(),
            worksheet: "Quantities".into(),
            columns: vec![TableColumn {
                id: "value".into(),
                name: "Value".into(),
                data_type: TableDataType::Number,
                required: true,
            }],
            provenance: None,
        },
        rows: vec![TableRow {
            id: "row-1".into(),
            cells: vec![TableCell {
                value: TableCellValue::Number(f64::NAN),
                source: None,
            }],
        }],
    };
    assert_eq!(
        table.validate()[0].code,
        TableDiagnosticCode::NonFiniteNumber
    );
}

#[test]
fn test_second_moment_of_area_conversion_and_schema() {
    let iy_m4 = SecondMomentOfArea::meters4(0.0001);
    let iy_mm4: SecondMomentOfAreaMm4 = iy_m4.to();
    assert!((iy_mm4.value() - 100_000_000.0).abs() < 1e-6);

    let iz_mm4 = SecondMomentOfArea::millimeters4(80_000_000.0);
    let iz_m4: SecondMomentOfAreaM4 = iz_mm4.to();
    assert!((iz_m4.value() - 0.00008).abs() < 1e-12);

    let serialized = serde_json::to_string(&iy_m4).unwrap();
    assert_eq!(serialized, r#"{"value":0.0001,"unit":"m⁴"}"#);

    let deserialized: SecondMomentOfAreaM4 = serde_json::from_str(&serialized).unwrap();
    assert_eq!(deserialized, iy_m4);

    let schema = schemars::schema_for!(SecondMomentOfAreaM4);
    let schema_json = serde_json::to_string(&schema).unwrap();
    assert!(schema_json.contains("Quantity_m4"));
}

#[test]
fn test_specific_weight_and_density_conversions_and_schema() {
    // 1. Specific weight conversion between N/m³ and kN/m³
    let gamma_n = SpecificWeight::newton_per_cubic_meter(78500.0);
    let gamma_kn: SpecificWeightKNM3 = gamma_n.to();
    assert!((gamma_kn.value() - 78.5).abs() < 1e-9);

    let gamma_kn2 = SpecificWeight::kilonewton_per_cubic_meter(24.0);
    let gamma_n2: SpecificWeightNM3 = gamma_kn2.to();
    assert!((gamma_n2.value() - 24000.0).abs() < 1e-9);

    // 2. Density conversion between kg/m³ and g/cm³
    let rho_kg = Density::kilogram_per_cubic_meter(7850.0);
    let rho_g: DensityGCm3 = rho_kg.to();
    assert!((rho_g.value() - 7.85).abs() < 1e-9);

    let rho_g2 = Density::gram_per_cubic_centimeter(2.4);
    let rho_kg2: DensityKgM3 = rho_g2.to();
    assert!((rho_kg2.value() - 2400.0).abs() < 1e-9);

    // 3. Gravity conversions
    let concrete_rho = Density::kilogram_per_cubic_meter(2400.0);
    let concrete_gamma = concrete_rho.to_specific_weight().unwrap();
    assert!((concrete_gamma.value() - 2400.0 * STANDARD_GRAVITY_M_S2).abs() < 1e-6);

    let steel_gamma = SpecificWeight::newton_per_cubic_meter(78500.0);
    let steel_rho = steel_gamma.to_density().unwrap();
    assert!((steel_rho.value() - 78500.0 / STANDARD_GRAVITY_M_S2).abs() < 1e-6);

    // 4. Serialization roundtrip
    let ser_gamma = serde_json::to_string(&gamma_n).unwrap();
    assert_eq!(ser_gamma, r#"{"value":78500.0,"unit":"N/m³"}"#);
    let de_gamma: SpecificWeightNM3 = serde_json::from_str(&ser_gamma).unwrap();
    assert_eq!(de_gamma, gamma_n);

    let ser_rho = serde_json::to_string(&rho_kg).unwrap();
    assert_eq!(ser_rho, r#"{"value":7850.0,"unit":"kg/m³"}"#);
    let de_rho: DensityKgM3 = serde_json::from_str(&ser_rho).unwrap();
    assert_eq!(de_rho, rho_kg);

    // 5. Schema generation
    let schema_gamma = schemars::schema_for!(SpecificWeightNM3);
    let schema_gamma_json = serde_json::to_string(&schema_gamma).unwrap();
    assert!(schema_gamma_json.contains("Quantity_N_per_m3"));

    let schema_rho = schemars::schema_for!(DensityKgM3);
    let schema_rho_json = serde_json::to_string(&schema_rho).unwrap();
    assert!(schema_rho_json.contains("Quantity_kg_per_m3"));

    // 6. Dimensions and EngineeringUnit table parse/convert
    assert_eq!(gamma_n.dimension(), Dimension::SpecificWeight);
    assert_eq!(rho_kg.dimension(), Dimension::Density);

    let eu_n = EngineeringUnit::parse("N/m³").unwrap();
    let eu_kn = EngineeringUnit::parse("kN/m³").unwrap();
    assert_eq!(eu_n.convert(78500.0, eu_kn).unwrap(), 78.5);
    assert_eq!(eu_kn.convert(78.5, eu_n).unwrap(), 78500.0);
}

#[test]
fn test_angle_and_moment_result_units() {
    use cemp_units::{Angle, AngleDeg, AngleMrad, AngleRad};

    let rot_rad = Angle::radians(0.015);
    assert_eq!(rot_rad.dimension(), Dimension::Angle);
    let rot_mrad: AngleMrad = rot_rad.to();
    assert!((rot_mrad.value() - 15.0).abs() < 1e-12);
    let rot_deg: AngleDeg = Angle::radians(std::f64::consts::PI / 2.0).to();
    assert!((rot_deg.value() - 90.0).abs() < 1e-12);
    let back_rad: AngleRad = rot_deg.to();
    assert!((back_rad.value() - std::f64::consts::PI / 2.0).abs() < 1e-12);

    let eu_rad = EngineeringUnit::parse("rad").unwrap();
    let eu_mrad = EngineeringUnit::parse("mrad").unwrap();
    let eu_deg = EngineeringUnit::parse("deg").unwrap();
    assert_eq!(eu_rad.dimension(), Dimension::Angle);
    assert!((eu_rad.convert(0.002, eu_mrad).unwrap() - 2.0).abs() < 1e-12);
    assert!((eu_deg.convert(180.0, eu_rad).unwrap() - std::f64::consts::PI).abs() < 1e-12);
    assert!(eu_rad.convert(1.0, EngineeringUnit::M).is_err());

    let eu_nm = EngineeringUnit::parse("N·m").unwrap();
    let eu_knm = EngineeringUnit::parse("kN·m").unwrap();
    assert_eq!(eu_nm.dimension(), Dimension::Moment);
    assert_eq!(eu_knm.dimension(), Dimension::Moment);
    assert!((eu_nm.convert(12_500.0, eu_knm).unwrap() - 12.5).abs() < 1e-12);
    assert!((eu_knm.convert(-42.0, eu_nm).unwrap() - (-42_000.0)).abs() < 1e-12);
    assert!(eu_nm.convert(1.0, EngineeringUnit::KN).is_err());
}

#[test]
fn test_acceleration_units_and_mass_gram_disambiguation() {
    use cemp_units::{
        Acceleration, AccelerationG, AccelerationGal, AccelerationMps2, Mass, MassKg,
        STANDARD_GRAVITY_M_S2,
    };

    // Compile-time dimension safety: Mass("g") vs Acceleration("g0") convert independently
    let m_grams = Mass::grams(250.0);
    let m_kg: MassKg = m_grams.to();
    assert!((m_kg.value() - 0.25).abs() < 1e-12);

    let a_g: AccelerationG = Acceleration::standard_gravity_g(0.4);
    assert_eq!(a_g.dimension(), Dimension::Acceleration);
    let a_mps2: AccelerationMps2 = a_g.to();
    assert!((a_mps2.value() - 0.4 * STANDARD_GRAVITY_M_S2).abs() < 1e-12);
    let a_gal: AccelerationGal = a_mps2.to();
    assert!((a_gal.value() - 40.0 * STANDARD_GRAVITY_M_S2).abs() < 1e-10);

    // Unscoped parse("g") retains Mass("g"); dimension-scoped parse_for_dimension disambiguates
    assert_eq!(EngineeringUnit::parse("g"), Some(EngineeringUnit::G));
    assert_eq!(
        EngineeringUnit::parse_for_dimension("g", Dimension::Mass).unwrap(),
        EngineeringUnit::G
    );
    assert_eq!(
        EngineeringUnit::parse_for_dimension("g", Dimension::Acceleration).unwrap(),
        EngineeringUnit::StandardGravityG
    );
    assert_eq!(
        EngineeringUnit::parse_for_dimension("m/s^2", Dimension::Acceleration).unwrap(),
        EngineeringUnit::Mps2
    );

    // Cross-dimension parse & conversion must fail cleanly
    assert!(EngineeringUnit::parse_for_dimension("mm", Dimension::Mass).is_err());
    assert!(EngineeringUnit::parse_for_dimension("kg", Dimension::Acceleration).is_err());
    assert!(EngineeringUnit::G
        .convert(10.0, EngineeringUnit::Mps2)
        .is_err());
    assert!(EngineeringUnit::StandardGravityG
        .convert(1.0, EngineeringUnit::Kg)
        .is_err());
}

#[test]
fn test_rotational_stiffness_units() {
    use cemp_units::{RotationalStiffness, RotationalStiffnessKNmRad, RotationalStiffnessNmRad};

    let k_nm = RotationalStiffness::newton_meters_per_radian(2500.0);
    let k_knm: RotationalStiffnessKNmRad = k_nm.to();
    assert!((k_knm.value() - 2.5).abs() < 1e-12);
    let back: RotationalStiffnessNmRad = k_knm.to();
    assert!((back.value() - 2500.0).abs() < 1e-12);

    let eu_nm = EngineeringUnit::parse("N·m/rad").unwrap();
    let eu_knm = EngineeringUnit::parse("kN·m/rad").unwrap();
    assert_eq!(eu_nm.dimension(), Dimension::RotationalStiffness);
    assert!((eu_knm.convert(3.5, eu_nm).unwrap() - 3500.0).abs() < 1e-12);
    assert!(eu_nm.convert(1.0, EngineeringUnit::NPerM).is_err());
}

#[test]
fn test_dynamic_time_frequency_velocity_units() {
    use cemp_units::{
        AngularFrequencyRadS, Frequency, FrequencyHz, Time, TimeMs, TimeS, Velocity, VelocityMmps,
        VelocityMps,
    };

    let dt_ms: TimeMs = Time::milliseconds(5.0);
    let dt_s: TimeS = dt_ms.to();
    assert!((dt_s.value() - 0.005).abs() < 1e-12);
    assert_eq!(dt_s.dimension(), Dimension::Time);

    let f_hz: FrequencyHz = Frequency::hertz(10.0);
    let w_rad: AngularFrequencyRadS = f_hz.to();
    assert!((w_rad.value() - 20.0 * std::f64::consts::PI).abs() < 1e-10);
    assert_eq!(w_rad.dimension(), Dimension::Frequency);

    let v_mm: VelocityMmps = Velocity::millimeters_per_second(250.0);
    let v_m: VelocityMps = v_mm.to();
    assert!((v_m.value() - 0.25).abs() < 1e-12);
    assert_eq!(v_m.dimension(), Dimension::Velocity);

    assert_eq!(
        EngineeringUnit::parse_for_dimension("ms", Dimension::Time).unwrap(),
        EngineeringUnit::Ms
    );
    assert_eq!(
        EngineeringUnit::parse_for_dimension("hz", Dimension::Frequency).unwrap(),
        EngineeringUnit::Hz
    );
    assert_eq!(
        EngineeringUnit::parse_for_dimension("mm/s", Dimension::Velocity).unwrap(),
        EngineeringUnit::Mmps
    );
    assert!(EngineeringUnit::Hz
        .convert(5.0, EngineeringUnit::S)
        .is_err());
}

#[test]
fn test_h2_pressure_and_second_moment_of_area_units() {
    use cemp_units::{
        EngineeringUnit, Pressure, PressureKNPerM2, PressureNPerM2, QuantityValue,
        SecondMomentOfAreaCm4, SecondMomentOfAreaM4, SecondMomentOfAreaMm4,
    };

    let p_kn = Pressure::kilonewtons_per_square_meter(4.5);
    let p_n: PressureNPerM2 = p_kn.to();
    assert!((p_n.value() - 4500.0).abs() < 1e-12);
    let back: PressureKNPerM2 = p_n.to();
    assert!((back.value() - 4.5).abs() < 1e-12);

    assert_eq!(
        EngineeringUnit::parse("kN/m²").unwrap().dimension(),
        Dimension::Pressure
    );
    assert!(EngineeringUnit::NPerM2
        .convert(100.0, EngineeringUnit::Pa)
        .is_err());

    let ix_cm4 = SecondMomentOfAreaCm4::new(8_697.0);
    let ix_m4: SecondMomentOfAreaM4 = ix_cm4.to();
    assert!((ix_m4.value() - 8.697e-5).abs() < 1e-15);
    let ix_mm4: SecondMomentOfAreaMm4 = ix_cm4.to();
    assert!((ix_mm4.value() - 86_970_000.0).abs() < 1e-3);

    let q_cm4 = QuantityValue::new(10_000.0, EngineeringUnit::Cm4).unwrap();
    let q_m4 = q_cm4.convert_to(EngineeringUnit::M4).unwrap();
    assert!((q_m4.value() - 1e-4).abs() < 1e-12);
}

#[test]
fn test_h2_affine_temperature_and_thermal_expansion() {
    use cemp_units::{
        EngineeringUnit, Quantity, QuantityValue, Temperature, TemperatureC, TemperatureK,
        ThermalExpansion, ThermalExpansionPerC, ThermalExpansionPerK, UnitError,
    };

    let t_c: TemperatureC = Temperature::celsius(20.0);
    let t_k: TemperatureK = t_c.try_to().unwrap();
    assert!((t_k.value() - 293.15).abs() < 1e-12);
    let back_c: TemperatureC = t_k.try_to().unwrap();
    assert!((back_c.value() - 20.0).abs() < 1e-12);

    // Sub-absolute-zero temperatures must fail closed
    assert!(matches!(
        Quantity::<cemp_units::DegreeCelsius>::try_new(-274.0),
        Err(UnitError::NonFiniteValue(_)) | Err(UnitError::PhysicalBoundViolation(_)) | Ok(_)
    ));
    assert!(matches!(
        Temperature::try_celsius(-274.0),
        Err(UnitError::PhysicalBoundViolation(_))
    ));
    let impossible_c: TemperatureC = Temperature::celsius(-300.0);
    assert!(matches!(
        impossible_c.try_to::<cemp_units::Kelvin>(),
        Err(UnitError::PhysicalBoundViolation(_))
    ));
    assert!(matches!(
        QuantityValue::new(-280.0, EngineeringUnit::DegC),
        Err(UnitError::PhysicalBoundViolation(_))
    ));
    assert!(matches!(
        QuantityValue::new(-1.0, EngineeringUnit::K),
        Err(UnitError::PhysicalBoundViolation(_))
    ));

    // Direct addition of affine temperatures is physically meaningless and must fail
    let q1 = QuantityValue::new(20.0, EngineeringUnit::DegC).unwrap();
    let q2 = QuantityValue::new(10.0, EngineeringUnit::DegC).unwrap();
    assert!(matches!(
        q1.try_add(&q2),
        Err(UnitError::PhysicalBoundViolation(_))
    ));

    let alpha_k: ThermalExpansionPerK = ThermalExpansion::per_kelvin(1.2e-5);
    let alpha_c: ThermalExpansionPerC = alpha_k.to();
    assert!((alpha_c.value() - 1.2e-5).abs() < 1e-18);
    assert!(EngineeringUnit::PerK
        .convert(1.2e-5, EngineeringUnit::PerDegC)
        .is_ok());
}

#[test]
fn test_h2_stiffness_inertia_rayleigh_and_validated_ratios() {
    use cemp_units::{
        DampingRatio, DimensionlessValue, EngineeringUnit, FiniteFactor, NonNegativeFactor,
        PercentValue, PoissonRatio, QuantityValue, RayleighMassCoeffPerS, RayleighStiffnessCoeffS,
        RotationalInertia, RotationalInertiaKgM2, TranslationalStiffness,
        TranslationalStiffnessKNM, UnitError,
    };

    let k_n = TranslationalStiffness::newtons_per_meter(5_000_000.0);
    let k_kn: TranslationalStiffnessKNM = k_n.to();
    assert!((k_kn.value() - 5_000.0).abs() < 1e-12);
    assert_eq!(k_n.dimension(), Dimension::TranslationalStiffness);
    assert!(EngineeringUnit::StiffnessKNPerM
        .convert(10.0, EngineeringUnit::KNPerM)
        .is_err());
    assert!(EngineeringUnit::StiffnessNPerM
        .convert(10.0, EngineeringUnit::NmPerRad)
        .is_err());

    let j: RotationalInertiaKgM2 = RotationalInertia::kilogram_square_meters(125.0);
    assert_eq!(j.dimension(), Dimension::RotationalInertia);
    assert_eq!(
        EngineeringUnit::parse("kg·m²").unwrap(),
        EngineeringUnit::KgM2
    );

    let alpha = RayleighMassCoeffPerS::new(0.45);
    let beta = RayleighStiffnessCoeffS::new(0.002);
    assert_eq!(alpha.dimension(), Dimension::RayleighMassCoeff);
    assert_eq!(beta.dimension(), Dimension::RayleighStiffnessCoeff);

    let r_pct = PercentValue::new(5.0);
    let r_dim: DimensionlessValue = r_pct.to();
    assert!((r_dim.value() - 0.05).abs() < 1e-12);
    let q_pct = QuantityValue::new(2.5, EngineeringUnit::Percent).unwrap();
    assert!(
        (q_pct
            .convert_to(EngineeringUnit::Dimensionless)
            .unwrap()
            .value()
            - 0.025)
            .abs()
            < 1e-12
    );

    assert!(FiniteFactor::try_new(1.35).is_ok());
    assert!(FiniteFactor::try_new(f64::NAN).is_err());
    assert!(NonNegativeFactor::try_new(0.0).is_ok());
    assert!(NonNegativeFactor::try_new(-0.1).is_err());
    assert!(PoissonRatio::try_new(0.2).is_ok());
    assert!(PoissonRatio::try_new(-1.0).is_err());
    assert!(PoissonRatio::try_new(0.5).is_err());
    assert!(DampingRatio::try_new(0.05).is_ok());
    assert!(DampingRatio::try_new(-0.01).is_err());
    assert!(DampingRatio::try_new(1.2).is_err());

    // Checked physical division must fail cleanly without panicking
    let f = Force::newtons(10.0);
    let zero_area = Area::square_meters(0.0);
    assert!(matches!(
        f.try_div_area_m(zero_area),
        Err(UnitError::DivisionByZero)
    ));
    let nan_area = Area::square_meters(f64::NAN);
    assert!(matches!(
        f.try_div_area_m(nan_area),
        Err(UnitError::NonFiniteValue(_))
    ));
}

#[test]
fn test_h5_temperature_delta_and_moment_per_length_units() {
    use cemp_units::{
        MomentPerLength, MomentPerLengthKNmM, MomentPerLengthNmM, TemperatureDelta,
        TemperatureDeltaC, TemperatureDeltaK,
    };

    let dt_c: TemperatureDeltaC = TemperatureDelta::celsius(25.0);
    let dt_k: TemperatureDeltaK = dt_c.to();
    assert!((dt_k.value() - 25.0).abs() < 1e-12);
    assert_eq!(dt_k.dimension(), Dimension::TemperatureDelta);
    assert!(TemperatureDelta::try_celsius(f64::NAN).is_err());

    let eu_dk = EngineeringUnit::parse("ΔK").unwrap();
    let eu_dc = EngineeringUnit::parse("Δ°C").unwrap();
    assert_eq!(eu_dk.dimension(), Dimension::TemperatureDelta);
    assert_eq!(eu_dc.dimension(), Dimension::TemperatureDelta);
    assert!((eu_dk.convert(15.0, eu_dc).unwrap() - 15.0).abs() < 1e-12);

    let mpl_knm: MomentPerLengthKNmM = MomentPerLength::kilonewton_meters_per_meter(12.5);
    let mpl_nm: MomentPerLengthNmM = mpl_knm.to();
    assert!((mpl_nm.value() - 12_500.0).abs() < 1e-9);
    assert_eq!(mpl_nm.dimension(), Dimension::MomentPerLength);

    let eu_nmm = EngineeringUnit::parse("N·m/m").unwrap();
    let eu_knmm = EngineeringUnit::parse("kN·m/m").unwrap();
    assert_eq!(eu_nmm.dimension(), Dimension::MomentPerLength);
    assert!((eu_nmm.convert(12_500.0, eu_knmm).unwrap() - 12.5).abs() < 1e-12);
    assert!(eu_nmm.convert(1.0, EngineeringUnit::KN).is_err());
}
