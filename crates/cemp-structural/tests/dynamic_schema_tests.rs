use cemp_adapter_api::VerificationLevel;
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultSource, StructuralSupportReaction,
};
use cemp_structural::*;
use cemp_units::{
    Acceleration, AccelerationMps2, Angle, Area, DampingRatio, Density, FiniteFactor, Force,
    Frequency, Length, Mass, Meter, Moment, NonNegativeFactor, PoissonRatio, RayleighMassCoeffPerS,
    RayleighStiffnessCoeffS, RotationalInertia, Second, SecondMomentOfArea, SpecificWeight, Stress,
    ThermalExpansion, Time, Velocity, STANDARD_GRAVITY_M_S2,
};
use std::collections::BTreeMap;

fn base_frame_for_dynamic() -> ExtendedStructuralModel {
    // 2 columns x 4 m + 1 beam x 4 m = 12 m * 0.00781 * 78500 = 7357.02 N
    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "DYNAMIC_FRAME_M673".to_string(),
            model_id: Some("dddddddd-1111-2222-3333-444444444444".to_string()),
            software_source: Some("Synthetic M6.7.3 Fixture".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            comment: None,
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(4.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: Length::meters(4.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: None,
            },
        ],
        lines: vec![
            StructuralLine {
                id: 1,
                node_ids: vec![1, 2],
                line_type: LineType::Polyline,
                comment: None,
            },
            StructuralLine {
                id: 2,
                node_ids: vec![2, 3],
                line_type: LineType::Polyline,
                comment: None,
            },
            StructuralLine {
                id: 3,
                node_ids: vec![3, 4],
                line_type: LineType::Polyline,
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(2.1e11),
            shear_modulus: Some(Stress::pascals(8.076923e10)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(8_004.767)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
            yield_strength: Some(Stress::pascals(2.35e8)),
            ultimate_strength: Some(Stress::pascals(3.6e8)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            shape_type: "I-Section".to_string(),
            material_id: 1,
            area: Area::square_meters(0.00781),
            depth_m: None,
            breadth_m: None,
            shear_area_y: Some(Area::square_meters(0.0030)),
            shear_area_z: Some(Area::square_meters(0.0025)),
            moment_of_inertia_y: SecondMomentOfArea::meters4(5.696e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(2.003e-5),
            torsion_constant: SecondMomentOfArea::meters4(5.93e-7),
            comment: None,
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                section_id: 1,
                member_type: MemberType::Column,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                section_id: 1,
                member_type: MemberType::Beam,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                section_id: 1,
                member_type: MemberType::Column,
                rotation_angle_rad: Angle::radians(0.0),
                start_hinge_id: None,
                end_hinge_id: None,
                comment: None,
            },
        ],
        nodal_supports: vec![StructuralNodalSupport {
            id: 1,
            node_ids: vec![1, 4],
            translation_x: TranslationalDofBehavior::Fixed,
            translation_y: TranslationalDofBehavior::Fixed,
            translation_z: TranslationalDofBehavior::Fixed,
            rotation_x: RotationalDofBehavior::Fixed,
            rotation_y: RotationalDofBehavior::Fixed,
            rotation_z: RotationalDofBehavior::Fixed,
            comment: None,
        }],
        member_hinges: Vec::new(),
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Linear Static".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "Self-Weight".to_string(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: true,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(-1.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Lateral Wind".to_string(),
                action_category: LoadActionCategory::Wind,
                self_weight_active: false,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: vec![StructuralLoadCombination {
            id: 1,
            name: "ULS".to_string(),
            combination_type: CombinationType::Uls,
            items: vec![
                LoadCombinationItem {
                    load_case_id: 1,
                    factor: FiniteFactor::try_new(1.35).unwrap(),
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: FiniteFactor::try_new(1.50).unwrap(),
                },
            ],
            comment: None,
        }],
        nodal_forces: vec![StructuralNodalForce {
            id: 1,
            load_case_id: 2,
            node_id: 2,
            fx: Force::newtons(10_000.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(0.0),
            comment: None,
        }],
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    };
    ExtendedStructuralModel::from_base(base)
}

fn attach_valid_dynamic_definitions(
    ext: &mut ExtendedStructuralModel,
    provenance: InputProvenanceStatus,
) {
    ext.nodal_masses.push(StructuralNodalMass {
        id: 1,
        name: "Eave-Lumped-Mass".to_string(),
        node_id: 2,
        mass_x: Mass::kilograms(1_500.0),
        mass_y: Mass::kilograms(1_500.0),
        mass_z: Mass::kilograms(1_500.0),
        inertia_xx_kg_m2: Some(RotationalInertia::kilogram_square_meters(120.0)),
        inertia_yy_kg_m2: Some(RotationalInertia::kilogram_square_meters(120.0)),
        inertia_zz_kg_m2: Some(RotationalInertia::kilogram_square_meters(180.0)),
        provenance,
        comment: None,
    });
    ext.load_to_mass_conversions.push(LoadToMassConversion {
        id: 1,
        name: "100% Permanent Load".to_string(),
        load_case_id: 1,
        factor: NonNegativeFactor::try_new(1.0).unwrap(),
        mass_directions: [true, true, false],
        comment: None,
    });
    ext.damping_definitions.push(StructuralDampingDefinition {
        id: 1,
        name: "2% Rayleigh".to_string(),
        model: DampingModel::RayleighDamping {
            alpha_mass_coeff: RayleighMassCoeffPerS::new(0.42),
            beta_stiffness_coeff: RayleighStiffnessCoeffS::new(0.0005),
            reference_frequencies_hz: Some([Frequency::hertz(2.5), Frequency::hertz(10.0)]),
        },
        provenance,
        comment: None,
    });
    ext.modal_analysis_settings
        .push(StructuralModalAnalysisSettings {
            id: 1,
            name: "Primary Modal 2-Mode".to_string(),
            mode_count: 2,
            mass_matrix_type: MassMatrixType::DiagonalLumped,
            eigen_solver: ModalEigenSolverMethod::Lanczos,
            neglect_masses_in_z: false,
            target_cumulative_mass_ratio: Some(NonNegativeFactor::try_new(0.90).unwrap()),
            comment: None,
        });
    let mut th = AccelerationTimeHistory::from_uniform_g0(
        1,
        "KYH1-Official-Record",
        Time::milliseconds(5.0).to::<Second>(),
        &[0.0, 0.15, -0.35, 0.22, 0.0],
        provenance,
        Some("official_kyh1_record.csv".to_string()),
    )
    .unwrap();
    th.source_kind = if provenance == InputProvenanceStatus::Measured {
        cemp_structural::AccelerogramSourceKind::OfficialRecord
    } else {
        cemp_structural::AccelerogramSourceKind::Assumed
    };
    ext.accelerograms.push(th);
    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 1,
            name: "Newmark-ConstAvgAccel".to_string(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: Time::milliseconds(5.0).to::<Second>(),
            duration: Time::seconds(0.020),
            output_interval_steps: 1,
            damping_id: 1,
            modal_analysis_setting_id: Some(1),
            comment: None,
        });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 1,
        name: "GM-Case-X".to_string(),
        analysis_setting_id: 1,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            arrival_time_offset: Time::seconds(0.0),
        }],
        initial_load_case_id: Some(1),
        load_to_mass_conversion_ids: vec![1],
        comment: None,
    });
}

fn static_results_for_frame() -> StructuralResultBundle {
    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: "DYNAMIC_FRAME_M673".to_string(),
            model_id: Some("dddddddd-1111-2222-3333-444444444444".to_string()),
            extraction_timestamp_utc: Some("2026-11-14T09:20:00Z".to_string()),
        },
        unit_metadata: BTreeMap::new(),
        loading_catalog: vec![
            StructuralLoadingMetadata {
                loading: "LC1".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(1),
                loading_name: Some("Self-Weight".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "LC2".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(2),
                loading_name: Some("Lateral Wind".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "CO1".to_string(),
                loading_type: Some("load_combination".to_string()),
                loading_id: Some(1),
                loading_name: Some("1.35*LC1 + 1.50*LC2".to_string()),
            },
        ],
        nodal_displacements: vec![
            StructuralNodalDisplacement {
                loading: "LC1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0002),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "LC2".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0020),
                u_y: Length::meters(0.0),
                u_z: Length::meters(0.0001),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0005),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(1.5 * 0.0020),
                u_y: Length::meters(0.0),
                u_z: Length::meters(1.35 * -0.0002 + 1.5 * 0.0001),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(1.5 * 0.0005),
                phi_z: Angle::radians(0.0),
            },
        ],
        support_reactions: vec![
            StructuralSupportReaction {
                loading: "LC1".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(0.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(-3_678.51),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(0.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(-3_678.51),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(5_000.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(10_000.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(5_000.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(-10_000.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(7_500.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * -3_678.51 + 15_000.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(7_500.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * -3_678.51 - 15_000.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
        ],
        member_internal_forces: vec![
            StructuralMemberInternalForce {
                loading: "LC1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(-3_678.51),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(0.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralMemberInternalForce {
                loading: "LC2".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(-10_000.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(5_000.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                axes_system: "principal".to_string(),
                tag: None,
                n: Force::newtons(1.35 * -3_678.51 - 15_000.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(7_500.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
        ],
        surface_internal_forces: Vec::new(),
        warnings: vec![],
    };
    StructuralResultBundle::build_si(set, Some("proj-m673".to_string()), Some(1)).unwrap()
}

fn valid_dynamic_bundle(model: &ExtendedStructuralModel) -> StructuralDynamicResultBundle {
    let f1 = 2.5_f64;
    let f2 = 8.0_f64;
    let two_pi = 2.0 * std::f64::consts::PI;

    let set = StructuralDynamicResultSet {
        schema_version: STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION.to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: "DYNAMIC_FRAME_M673".to_string(),
            model_id: Some("dddddddd-1111-2222-3333-444444444444".to_string()),
            extraction_timestamp_utc: Some("2026-11-14T09:25:00Z".to_string()),
        },
        modal_results: vec![StructuralModalResultSet {
            modal_setting_id: 1,
            total_participating_mass_x: Some(Mass::kilograms(1500.0)),
            total_participating_mass_y: Some(Mass::kilograms(1500.0)),
            total_participating_mass_z: Some(Mass::kilograms(1500.0)),
            modes: vec![
                StructuralModalModeResult {
                    modal_setting_id: 1,
                    mode_number: 1,
                    frequency: Frequency::hertz(f1),
                    period: Time::seconds(1.0 / f1),
                    angular_frequency: Frequency::radians_per_second(two_pi * f1),
                    effective_mass_factor_x: 0.85,
                    effective_mass_factor_y: 0.02,
                    effective_mass_factor_z: 0.0,
                    cumulative_mass_factor_x: 0.85,
                    cumulative_mass_factor_y: 0.02,
                    cumulative_mass_factor_z: 0.0,
                },
                StructuralModalModeResult {
                    modal_setting_id: 1,
                    mode_number: 2,
                    frequency: Frequency::hertz(f2),
                    period: Time::seconds(1.0 / f2),
                    angular_frequency: Frequency::radians_per_second(two_pi * f2),
                    effective_mass_factor_x: 0.08,
                    effective_mass_factor_y: 0.89,
                    effective_mass_factor_z: 0.01,
                    cumulative_mass_factor_x: 0.93,
                    cumulative_mass_factor_y: 0.91,
                    cumulative_mass_factor_z: 0.01,
                },
            ],
            mode_shapes: Vec::new(),
        }],
        time_history_results: vec![StructuralTimeHistoryResultSet {
            time_history_case_id: 1,
            nodal_peaks: vec![TimeHistoryPeakResponse {
                time_history_case_id: 1,
                node_id: 2,
                peak_time_u_x: Time::seconds(0.010),
                peak_time_u_y: Time::seconds(0.015),
                peak_time_u_z: Time::seconds(0.005),
                max_abs_displacement_x: Length::millimeters(12.4).to::<Meter>(),
                max_abs_displacement_y: Length::millimeters(1.1).to::<Meter>(),
                max_abs_displacement_z: Length::millimeters(0.4).to::<Meter>(),
                max_abs_velocity_x: Some(Velocity::meters_per_second(0.18)),
                max_abs_velocity_y: None,
                max_abs_velocity_z: None,
                max_abs_acceleration_x: Some(Acceleration::meters_per_second_squared(4.2)),
                max_abs_acceleration_y: None,
                max_abs_acceleration_z: None,
                min_displacement_x: Some(Length::millimeters(-12.4).to::<Meter>()),
                max_displacement_x: Some(Length::millimeters(9.8).to::<Meter>()),
                min_displacement_y: None,
                max_displacement_y: None,
                min_displacement_z: None,
                max_displacement_z: None,
            }],
            step_series: vec![TimeHistoryStepSeries {
                time_history_case_id: 1,
                node_id: 2,
                points: vec![
                    TimeHistoryStepPoint {
                        time: Time::seconds(0.0),
                        displacement_x: Length::meters(0.0),
                        displacement_y: Length::meters(0.0),
                        displacement_z: Length::meters(0.0),
                        acceleration_x: Some(AccelerationMps2::new(0.0)),
                        acceleration_y: None,
                        acceleration_z: None,
                    },
                    TimeHistoryStepPoint {
                        time: Time::seconds(0.005),
                        displacement_x: Length::millimeters(6.2).to::<Meter>(),
                        displacement_y: Length::meters(0.0),
                        displacement_z: Length::meters(0.0),
                        acceleration_x: Some(AccelerationMps2::new(2.1)),
                        acceleration_y: None,
                        acceleration_z: None,
                    },
                    TimeHistoryStepPoint {
                        time: Time::seconds(0.010),
                        displacement_x: Length::millimeters(-12.4).to::<Meter>(),
                        displacement_y: Length::meters(0.0),
                        displacement_z: Length::meters(0.0),
                        acceleration_x: Some(AccelerationMps2::new(-4.2)),
                        acceleration_y: None,
                        acceleration_z: None,
                    },
                ],
            }],
        }],
        warnings: Vec::new(),
    };
    StructuralDynamicResultBundle::build_si(
        set,
        Some("proj-m673".to_string()),
        Some(1),
        Some(model.canonical_sha256().unwrap()),
    )
    .unwrap()
}

#[test]
fn test_accelerogram_g0_conversion_validation_and_hash() {
    let acc = AccelerationTimeHistory::from_uniform_g0(
        10,
        "EQ-X-g0",
        Time::milliseconds(10.0).to::<Second>(),
        &[0.0, 0.25, -0.40, 0.10],
        InputProvenanceStatus::Measured,
        Some("eq_x.csv".to_string()),
    )
    .expect("valid accelerogram");

    assert!((acc.duration().value() - 0.030).abs() < 1e-12);
    assert!((acc.peak_ground_acceleration().value() - 0.40 * STANDARD_GRAVITY_M_S2).abs() < 1e-12);
    assert!(!acc.canonical_sha256().unwrap().is_empty());

    // Reject single sample, non-monotonic timestamp, negative timestamp, and NaN
    assert!(AccelerationTimeHistory::from_uniform_g0(
        11,
        "TooShort",
        Time::seconds(0.01),
        &[0.1],
        InputProvenanceStatus::Measured,
        None,
    )
    .is_err());

    let mut bad_time = acc.clone();
    bad_time.samples[2].time = bad_time.samples[1].time;
    assert!(bad_time.validate().is_err());

    let mut neg_time = acc.clone();
    neg_time.samples[0].time = Time::seconds(-0.01);
    assert!(neg_time.validate().is_err());

    let mut nan_acc = acc;
    nan_acc.samples[1].acceleration = Acceleration::meters_per_second_squared(f64::NAN);
    assert!(nan_acc.validate().is_err());
}

#[test]
fn test_damping_and_integration_scheme_validation() {
    let rayleigh = DampingModel::RayleighDamping {
        alpha_mass_coeff: RayleighMassCoeffPerS::new(0.40),
        beta_stiffness_coeff: RayleighStiffnessCoeffS::new(0.0005),
        reference_frequencies_hz: Some([Frequency::hertz(2.0), Frequency::hertz(10.0)]),
    };
    rayleigh.validate(1).expect("valid rayleigh");
    assert!(rayleigh.rayleigh_ratio_at(Frequency::hertz(2.0)).unwrap() > 0.01);

    assert!(DampingRatio::try_new(1.0).is_err());

    let zero_rayleigh = DampingModel::RayleighDamping {
        alpha_mass_coeff: RayleighMassCoeffPerS::new(0.0),
        beta_stiffness_coeff: RayleighStiffnessCoeffS::new(0.0),
        reference_frequencies_hz: None,
    };
    assert!(zero_rayleigh.validate(3).is_err());

    let mut bad_per_mode = BTreeMap::new();
    bad_per_mode.insert(0, DampingRatio::try_new(0.02).unwrap());
    assert!(DampingModel::PerModeDamping {
        mode_damping_ratios: bad_per_mode,
        default_ratio: DampingRatio::try_new(0.02).unwrap(),
    }
    .validate(4)
    .is_err());

    TimeIntegrationScheme::NewmarkBeta {
        gamma: 0.5,
        beta: 0.25,
    }
    .validate(1)
    .expect("stable Newmark");

    // Unstable Newmark beta < 0.25*(gamma+0.5)^2
    assert!(TimeIntegrationScheme::NewmarkBeta {
        gamma: 0.5,
        beta: 0.10,
    }
    .validate(2)
    .is_err());

    assert!(TimeIntegrationScheme::HhtAlpha { alpha: -0.2 }
        .validate(3)
        .is_ok());
    assert!(TimeIntegrationScheme::HhtAlpha { alpha: -0.5 }
        .validate(4)
        .is_err());
}

#[test]
fn test_extended_dynamic_model_validation_and_serialization() {
    let mut ext = base_frame_for_dynamic();
    let baseline_hash = ext.canonical_sha256().unwrap();

    // Base empty dynamic vectors match StructuralModel byte-for-byte
    assert_eq!(baseline_hash, ext.base.canonical_sha256().unwrap());

    attach_valid_dynamic_definitions(&mut ext, InputProvenanceStatus::Measured);
    ext.validate().expect("complete dynamic model validates");

    let roundtrip: ExtendedStructuralModel =
        serde_json::from_str(&serde_json::to_string(&ext).unwrap()).unwrap();
    assert_eq!(ext, roundtrip);
    assert_eq!(roundtrip.summary().accelerogram_count, 1);
    assert_eq!(roundtrip.summary().modal_analysis_setting_count, 1);
    assert_eq!(roundtrip.summary().time_history_case_count, 1);

    // Reject ModalSuperposition without modal_analysis_setting_id
    let mut bad_modal_sup = ext.clone();
    bad_modal_sup.time_history_analysis_settings[0].integration_scheme =
        TimeIntegrationScheme::ModalSuperposition {
            include_all_defined_modes: true,
            mode_limit: None,
        };
    bad_modal_sup.time_history_analysis_settings[0].modal_analysis_setting_id = None;
    assert!(bad_modal_sup.validate().is_err());

    // Reject negative nodal mass & missing accelerogram
    let mut neg_mass = ext.clone();
    neg_mass.nodal_masses[0].mass_x = Mass::kilograms(-5.0);
    assert!(neg_mass.validate().is_err());

    let mut missing_acc = ext;
    missing_acc.time_history_cases[0].excitations[0].accelerogram_id = 999;
    assert!(missing_acc.validate().is_err());
}

#[test]
fn test_dynamic_result_bundle_validation_tables_and_error_rejection() {
    let mut ext = base_frame_for_dynamic();
    attach_valid_dynamic_definitions(&mut ext, InputProvenanceStatus::Measured);
    let dyn_bundle = valid_dynamic_bundle(&ext);

    assert_eq!(dyn_bundle.summary.total_mode_count, 2);
    assert_eq!(dyn_bundle.summary.total_peak_row_count, 1);
    assert!(dyn_bundle.tables.modal_modes.validate().is_empty());
    assert!(dyn_bundle.tables.time_history_peaks.validate().is_empty());
    assert_eq!(
        dyn_bundle.canonical_sha256,
        dyn_bundle.compute_canonical_sha256().unwrap()
    );

    // Period/frequency mismatch rejected
    let mut bad_period = dyn_bundle.result_set.clone();
    bad_period.modal_results[0].modes[0].period = Time::seconds(10.0);
    assert!(bad_period.validate().is_err());

    // Decreasing cumulative modal mass rejected
    let mut bad_cum_mass = dyn_bundle.result_set.clone();
    bad_cum_mass.modal_results[0].modes[1].cumulative_mass_factor_x = 0.50;
    assert!(bad_cum_mass.validate().is_err());

    // Non-monotonic time series point rejected
    let mut bad_step = dyn_bundle.result_set;
    bad_step.time_history_results[0].step_series[0].points[2].time = Time::seconds(0.002);
    assert!(bad_step.validate().is_err());
}

#[test]
fn test_verify_dynamic_structural_engineering_promotion_and_safety_gates() {
    let mut ext = base_frame_for_dynamic();
    attach_valid_dynamic_definitions(&mut ext, InputProvenanceStatus::Measured);
    let static_bundle = static_results_for_frame();
    let dyn_bundle = valid_dynamic_bundle(&ext);

    let model_hash = ext.canonical_sha256().unwrap();
    let static_hash = static_bundle.canonical_sha256().unwrap();

    let ctx = VerificationEvidenceContext {
        project_id: Some("proj-m673".to_string()),
        project_revision: Some(1),
        expected_model_sha256: Some(model_hash.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "run-m673-001".to_string(),
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: model_hash,
            result_bundle_sha256: Some(static_hash),
            result_archive_path: Some("results/dyn_bundle.json".to_string()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T09:28:00Z".to_string()),
        }),
        ..Default::default()
    };

    let promoted_report =
        verify_dynamic_structural_engineering(&ext, Some(&static_bundle), Some(&dyn_bundle), &ctx);
    assert_eq!(
        promoted_report.promotion.gate_status,
        GateStatus::Promoted,
        "blocking reasons: {:?}",
        promoted_report.promotion.blocking_reasons
    );
    assert_eq!(
        promoted_report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );

    // SyntheticTest accelerogram must be blocked even when provenance is Marked Measured
    let mut synth_ext = ext.clone();
    synth_ext.accelerograms[0].source_kind = cemp_structural::AccelerogramSourceKind::SyntheticTest;
    let synth_bundle = valid_dynamic_bundle(&synth_ext);
    let mut synth_ctx = ctx.clone();
    let synth_hash = synth_ext.canonical_sha256().unwrap();
    synth_ctx.expected_model_sha256 = Some(synth_hash.clone());
    if let Some(ev) = &mut synth_ctx.solver_evidence {
        ev.solved_model_sha256 = synth_hash;
    }
    let synth_rep = verify_dynamic_structural_engineering(
        &synth_ext,
        Some(&static_bundle),
        Some(&synth_bundle),
        &synth_ctx,
    );
    assert_eq!(synth_rep.promotion.gate_status, GateStatus::Blocked);
    assert!(synth_rep
        .promotion
        .blocking_reasons
        .iter()
        .any(|r| r.contains("SyntheticTest")));

    // Missing dynamic bundle blocks Level 7 even when static results are valid
    let missing_dyn = verify_dynamic_structural_engineering(&ext, Some(&static_bundle), None, &ctx);
    assert_eq!(missing_dyn.promotion.gate_status, GateStatus::Blocked);
    assert!(missing_dyn
        .checks
        .iter()
        .any(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS"
            && c.status == CheckStatus::Blocked));

    // Stale dynamic bundle model_sha256 blocks Level 7
    let mut stale_dyn = dyn_bundle.clone();
    stale_dyn.model_sha256 = Some("00000000deadbeef".to_string());
    stale_dyn.canonical_sha256 = stale_dyn.compute_canonical_sha256().unwrap();
    let stale_report =
        verify_dynamic_structural_engineering(&ext, Some(&static_bundle), Some(&stale_dyn), &ctx);
    assert_eq!(stale_report.promotion.gate_status, GateStatus::Blocked);

    // Oversized time step exceeding shortest modal period fails CHK-15
    let mut coarse_step_ext = ext.clone();
    coarse_step_ext.time_history_analysis_settings[0].time_step = Time::seconds(0.20);
    coarse_step_ext.time_history_analysis_settings[0].duration = Time::seconds(1.0);
    let coarse_hash = coarse_step_ext.canonical_sha256().unwrap();
    let coarse_dyn = valid_dynamic_bundle(&coarse_step_ext);
    let mut coarse_ctx = ctx.clone();
    coarse_ctx.expected_model_sha256 = Some(coarse_hash.clone());
    coarse_ctx
        .solver_evidence
        .as_mut()
        .unwrap()
        .solved_model_sha256 = coarse_hash;
    let coarse_report = verify_dynamic_structural_engineering(
        &coarse_step_ext,
        Some(&static_bundle),
        Some(&coarse_dyn),
        &coarse_ctx,
    );
    assert_eq!(coarse_report.promotion.gate_status, GateStatus::Failed);

    // Assumed damping provenance requires HumanEngineeringReview
    let mut assumed_ext = base_frame_for_dynamic();
    attach_valid_dynamic_definitions(&mut assumed_ext, InputProvenanceStatus::Assumed);
    let assumed_hash = assumed_ext.canonical_sha256().unwrap();
    let assumed_dyn = valid_dynamic_bundle(&assumed_ext);
    let mut assumed_ctx = ctx;
    assumed_ctx.expected_model_sha256 = Some(assumed_hash.clone());
    assumed_ctx
        .solver_evidence
        .as_mut()
        .unwrap()
        .solved_model_sha256 = assumed_hash;
    let unreviewed = verify_dynamic_structural_engineering(
        &assumed_ext,
        Some(&static_bundle),
        Some(&assumed_dyn),
        &assumed_ctx,
    );
    assert_eq!(unreviewed.promotion.gate_status, GateStatus::Blocked);
    assert!(unreviewed.promotion.human_review_required);
}
