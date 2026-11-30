use cemp_adapter_api::VerificationLevel;
use cemp_structural::*;
use cemp_units::{
    Angle, Area, Density, FiniteFactor, Length, PoissonRatio, SecondMomentOfAreaM4, SpecificWeight,
    Stress, ThermalExpansion, Time,
};

fn connected_balsa_cantilever_extended() -> ExtendedStructuralModel {
    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "BALSA_READINESS_TEST".to_string(),
            model_id: Some("11111111-1111-1111-1111-111111111111".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("TestFixture".to_string()),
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
                z: Length::meters(1.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: Length::meters(1.0),
                y: Length::meters(0.0),
                z: Length::meters(1.0),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: Length::meters(1.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: None,
            },
        ],
        lines: vec![
            StructuralLine {
                id: 1,
                line_type: LineType::Line,
                node_ids: vec![1, 2],
                comment: None,
            },
            StructuralLine {
                id: 2,
                line_type: LineType::Line,
                node_ids: vec![2, 3],
                comment: None,
            },
            StructuralLine {
                id: 3,
                line_type: LineType::Line,
                node_ids: vec![3, 4],
                comment: None,
            },
        ],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "BALSA_S6".to_string(),
            category: MaterialCategory::Timber,
            elastic_modulus: Stress::pascals(3.2e9),
            shear_modulus: Some(Stress::pascals(1.2307692e9)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(150.0 * 9.80665),
            density: Some(Density::kilogram_per_cubic_meter(150.0)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(0.0)),
            yield_strength: Some(Stress::pascals(1.8e7)),
            ultimate_strength: None,
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "S6".to_string(),
            shape_type: "Rectangular".to_string(),
            material_id: 1,
            area: Area::square_meters(3.6e-5),
            depth_m: Some(cemp_units::LengthMeter::new(0.006)),
            breadth_m: Some(cemp_units::LengthMeter::new(0.006)),
            shear_area_y: Some(Area::square_meters(3.0e-5)),
            shear_area_z: Some(Area::square_meters(3.0e-5)),
            moment_of_inertia_y: SecondMomentOfAreaM4::new(1.08e-10),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(1.08e-10),
            torsion_constant: SecondMomentOfAreaM4::new(1.823e-10),
            comment: None,
        }],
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
        load_cases: vec![StructuralLoadCase {
            id: 1,
            name: "DEAD".to_string(),
            action_category: LoadActionCategory::Permanent,
            self_weight_active: true,
            self_weight_factor: [
                FiniteFactor::try_new(0.0).unwrap(),
                FiniteFactor::try_new(0.0).unwrap(),
                FiniteFactor::try_new(-1.0).unwrap(),
            ],
            static_analysis_setting_id: None,
            comment: None,
        }],
        load_combinations: Vec::new(),
        static_analysis_settings: Vec::new(),
        nodal_forces: Vec::new(),
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    };
    ExtendedStructuralModel::from_base(base)
}

#[test]
fn topology_audit_detects_disconnected_and_near_coincident_gaps_without_mutation() {
    let mut ext = connected_balsa_cantilever_extended();
    let baseline_sha = ext.canonical_sha256().unwrap();

    // Add a disconnected member with 3.0 mm gap to node 3, a 0.0 mm duplicate node interface,
    // and an orphan node.
    ext.base.nodes.push(StructuralNode {
        id: 10,
        x: Length::meters(1.003), // 3.0 mm gap from node 3 (1.0, 0.0, 1.0)
        y: Length::meters(0.0),
        z: Length::meters(1.0),
        support_id: None,
        comment: None,
    });
    ext.base.nodes.push(StructuralNode {
        id: 11,
        x: Length::meters(1.5),
        y: Length::meters(0.0),
        z: Length::meters(1.0),
        support_id: None,
        comment: None,
    });
    ext.base.nodes.push(StructuralNode {
        id: 12,
        x: Length::meters(1.0), // 0.0 mm exact coincident with node 3, unshared ID!
        y: Length::meters(0.0),
        z: Length::meters(1.0),
        support_id: None,
        comment: None,
    });
    ext.base.nodes.push(StructuralNode {
        id: 13,
        x: Length::meters(2.0),
        y: Length::meters(0.0),
        z: Length::meters(1.0),
        support_id: None,
        comment: None,
    });
    ext.base.nodes.push(StructuralNode {
        id: 99, // isolated orphan
        x: Length::meters(5.0),
        y: Length::meters(5.0),
        z: Length::meters(0.0),
        support_id: None,
        comment: None,
    });
    ext.base.lines.push(StructuralLine {
        id: 10,
        line_type: LineType::Line,
        node_ids: vec![10, 11],
        comment: None,
    });
    ext.base.lines.push(StructuralLine {
        id: 11,
        line_type: LineType::Line,
        node_ids: vec![12, 13],
        comment: None,
    });
    ext.base.members.push(StructuralMember {
        id: 10,
        line_id: 10,
        member_type: MemberType::Beam,
        section_id: 1,
        start_hinge_id: None,
        end_hinge_id: None,
        rotation_angle_rad: Angle::radians(0.0),
        comment: None,
    });
    ext.base.members.push(StructuralMember {
        id: 11,
        line_id: 11,
        member_type: MemberType::Beam,
        section_id: 1,
        start_hinge_id: None,
        end_hinge_id: None,
        rotation_angle_rad: Angle::radians(0.0),
        comment: None,
    });

    let sha_before_audit = ext.canonical_sha256().unwrap();
    assert_ne!(baseline_sha, sha_before_audit);

    let report = audit_physical_topology(&ext, &TopologyAuditConfig::default());
    // Never mutates the model
    assert_eq!(ext.canonical_sha256().unwrap(), sha_before_audit);
    assert_eq!(report.raw_component_count, 4); // primary + beam10 + beam11 + orphan 99
    assert_eq!(report.supported_raw_component_count, 1);
    assert_eq!(report.floating_raw_component_count, 3);
    assert_eq!(report.isolated_orphan_node_count, 1);
    assert_eq!(report.zero_distance_cross_component_pairs, 1); // node 3 <-> 12
    assert_eq!(report.coincidence_merged_component_count, 3); // 3 and 12 merged at 0.1 mm
    assert!(report.gap_band_cross_component_pairs >= 1); // 3.0 mm gap detected
    assert!(report
        .findings
        .iter()
        .any(|f| f.kind == "coincident_unmerged_component_interface"
            && f.category == TopologyFindingCategory::ConfirmedModelingDefect));
    assert!(report
        .findings
        .iter()
        .any(|f| f.kind == "near_coincident_structural_gap"
            && f.category == TopologyFindingCategory::PotentialDefectRequiringReview));
    assert!(report
        .analysis_suitability
        .iter()
        .all(|s| s.status == AnalysisSuitabilityStatus::Unsuitable));

    // Intentional discontinuity note reclassifies that finding without changing physical component count
    let mut cfg = TopologyAuditConfig::default();
    cfg.intentional_discontinuity_notes.insert(
        "TOP-GAP-N3-N10".to_string(),
        "Confirmed seismic expansion joint with physical clearance".to_string(),
    );
    let rep_marked = audit_physical_topology(&ext, &cfg);
    assert_eq!(rep_marked.raw_component_count, 4);
    assert!(rep_marked.findings.iter().any(|f| {
        f.finding_id == "TOP-GAP-N3-N10"
            && f.category == TopologyFindingCategory::IntentionalOrAcceptableDiscontinuity
    }));
}

#[test]
fn material_audit_catches_isotropic_g_deviation_and_fail_closes_orthotropic_substitution() {
    let mut ext = connected_balsa_cantilever_extended();
    // Corrupt isotropic G to DASK balsa shear modulus (180 MPa vs isotropic 1230.8 MPa)
    ext.base.materials[0].shear_modulus = Some(Stress::pascals(1.8e8));
    // Add incomplete orthotropic material missing e3, g13, g23, nu13, nu23
    ext.orthotropic_materials
        .push(StructuralOrthotropicMaterial {
            id: 2,
            name: "BALSA_PANEL_INCOMPLETE".to_string(),
            category: MaterialCategory::Timber,
            e1: Stress::pascals(3.2e9),
            e2: Stress::pascals(1.6e8),
            e3: None,
            g12: Stress::pascals(1.8e8),
            g13: None,
            g23: None,
            nu12: FiniteFactor::try_new(0.3).unwrap(),
            nu13: None,
            nu23: None,
            unit_weight: SpecificWeight::newton_per_cubic_meter(150.0 * 9.80665),
            density: Some(Density::kilogram_per_cubic_meter(150.0)),
            fiber_axis_convention: OrthotropicAxisConvention::LocalX,
            parallel_strength: None,
            perpendicular_strength: None,
            shear_strength: None,
            provenance: Some(InputProvenanceStatus::Unknown),
            property_provenance: None,
            comment: None,
        });

    let mat_rep = audit_material_calibration(&ext, &[]);
    assert!(!mat_rep.ready_for_competition_analysis);
    assert!(mat_rep
        .anomalies
        .iter()
        .any(|a| a.finding_id == "MAT-ISO-G-MISMATCH-1"));
    assert!(mat_rep
        .anomalies
        .iter()
        .any(|a| a.finding_id == "MAT-ORTHO-INCOMPLETE-3D-2"));

    // build_sap2000_model_build_spec MUST fail closed rather than silently setting e3=e2!
    let err = build_sap2000_model_build_spec(&ext, Vec::new()).unwrap_err();
    assert!(
        err.contains("silent substitution") && err.contains("e3"),
        "unexpected error: {err}"
    );

    // Supply all 9 distinct orthotropic constants and verify exact preservation!
    ext.orthotropic_materials[0].e3 = Some(Stress::pascals(9.0e7));
    ext.orthotropic_materials[0].g13 = Some(Stress::pascals(1.6e8));
    ext.orthotropic_materials[0].g23 = Some(Stress::pascals(4.5e7));
    ext.orthotropic_materials[0].nu13 = Some(FiniteFactor::try_new(0.28).unwrap());
    ext.orthotropic_materials[0].nu23 = Some(FiniteFactor::try_new(0.24).unwrap());
    // Also check explicit_x_axis rotation calculation for a vertical X-Z wall panel
    ext.surface_thicknesses.push(StructuralSurfaceThickness {
        id: 1,
        name: "WALL_3MM".to_string(),
        thickness: Length::meters(0.003),
        material: MaterialReference::Orthotropic(2),
        orthotropic_rotation_rad: Angle::radians(0.0),
        provenance: Some(InputProvenanceStatus::Unknown),
        comment: None,
    });
    ext.surfaces.push(StructuralSurface {
        id: 1,
        name: "W1".to_string(),
        surface_type: SurfaceStiffnessType::Standard,
        classification: StructuralSurfaceClassification::WallPanel,
        thickness_id: 1,
        boundary_node_ids: vec![1, 4, 3, 2],
        boundary_line_ids: Vec::new(),
        openings: Vec::new(),
        local_axes: StructuralSurfaceLocalAxes {
            explicit_x_axis: Some([0.0, 0.0, 1.0]), // vertical grain (Global Z) on X-Z wall
            local_rotation_rad: Angle::radians(0.0),
            normal_sense: SurfaceNormalSense::AutoRightHandRule,
        },
        diaphragm_rigid_in_plane: false,
        planarity_tolerance_m: Length::meters(1.0e-4),
        comment: None,
    });

    let spec =
        build_sap2000_model_build_spec(&ext, Vec::new()).expect("complete 9-constant ortho builds");
    let ortho = spec
        .materials
        .iter()
        .find(|m| m.name == "BALSA_PANEL_INCOMPLETE")
        .unwrap();
    assert_eq!(ortho.e_ortho, Some([3.2e9, 1.6e8, 9.0e7]));
    assert_eq!(ortho.g_ortho, Some([1.8e8, 1.6e8, 4.5e7]));
    let csi_u = ortho.nu_ortho.expect("csi nu_ortho");
    let expected_csi_u = convert_engineering_nu_to_csi_u([3.2e9, 1.6e8, 9.0e7], [0.3, 0.28, 0.24]);
    for i in 0..3 {
        assert!(
            (csi_u[i] - expected_csi_u[i]).abs() < 1.0e-12,
            "CSI U[{i}] mismatch: actual={}, expected={}",
            csi_u[i],
            expected_csi_u[i]
        );
    }
    assert!(
        (spec.areas[0].local_axis_angle_deg.abs() - 90.0).abs() < 1.0e-6,
        "vertical grain explicit_x=[0,0,1] on X-Z wall must map to +-90 deg, got {}",
        spec.areas[0].local_axis_angle_deg
    );
}

#[test]
fn earthquake_audit_enforces_synthetic_vs_real_separation_and_rejects_corruption() {
    let mut syn = AccelerationTimeHistory::from_uniform_g0(
        1,
        "SYN-TEST",
        Time::seconds(0.005),
        &[0.0, 0.2, -0.15, 0.05],
        InputProvenanceStatus::Assumed,
        Some("Synthetic sine pulse for software test".to_string()),
    )
    .unwrap();
    syn.source_kind = AccelerogramSourceKind::SyntheticTest;

    // Allowed ONLY for software tests, NEVER for competition evidence
    let syn_entry = validate_earthquake_record(&syn, None, true);
    assert!(syn_entry.valid_for_software_test);
    assert!(!syn_entry.valid_for_competition_evidence);
    assert_eq!(
        syn_entry.record_class,
        EarthquakeRecordClass::SyntheticSoftwareTest
    );

    // Corrupted duplicate timestamp record constructed bypassing constructor check
    let bad = AccelerationTimeHistory {
        id: 2,
        name: "BAD-DUP-DT".to_string(),
        source_unit: AccelerationUnitTag::StandardGravityG,
        samples: vec![
            AccelerationSample {
                time: Time::seconds(0.0),
                acceleration: cemp_units::Acceleration::meters_per_second_squared(0.0),
            },
            AccelerationSample {
                time: Time::seconds(0.0), // duplicate!
                acceleration: cemp_units::Acceleration::meters_per_second_squared(1.0),
            },
        ],
        source_reference: None,
        source_kind: AccelerogramSourceKind::OfficialRecord,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    };
    let bad_entry = validate_earthquake_record(&bad, None, true);
    assert!(!bad_entry.valid_for_software_test);
    assert!(!bad_entry.valid_for_competition_evidence);
    assert_eq!(
        bad_entry.record_class,
        EarthquakeRecordClass::InvalidOrCorrupted
    );
    assert!(bad_entry.has_duplicate_timestamps);

    // Spec builder fails closed on oblique ArbitraryVector rather than silently picking U1
    let mut ext = connected_balsa_cantilever_extended();
    ext.accelerograms.push(syn);
    ext.damping_definitions.push(StructuralDampingDefinition {
        id: 1,
        name: "DAMP2".to_string(),
        model: DampingModel::ConstantModalDamping {
            damping_ratio: cemp_units::DampingRatio::try_new(0.02).unwrap(),
        },
        provenance: InputProvenanceStatus::Assumed,
        comment: None,
    });
    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 1,
            name: "TH-SET".to_string(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: Time::seconds(0.005),
            duration: Time::seconds(0.015),
            output_interval_steps: 1,
            damping_id: 1,
            modal_analysis_setting_id: None,
            comment: None,
        });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 1,
        name: "TH-OBLIQUE".to_string(),
        analysis_setting_id: 1,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::ArbitraryVector([0.707, 0.707, 0.0]),
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            arrival_time_offset: Time::seconds(0.0),
        }],
        initial_load_case_id: None,
        load_to_mass_conversion_ids: Vec::new(),
        comment: None,
    });
    let oblique_err = build_sap2000_model_build_spec(&ext, Vec::new()).unwrap_err();
    assert!(
        oblique_err.contains("ArbitraryVector"),
        "got: {oblique_err}"
    );
}

#[test]
fn provenance_bypass_attempts_with_forged_review_cannot_grant_engineering_checked() {
    let mut ext = connected_balsa_cantilever_extended();
    ext.orthotropic_materials
        .push(StructuralOrthotropicMaterial {
            id: 2,
            name: "UNMEASURED_BALSA".to_string(),
            category: MaterialCategory::Timber,
            e1: Stress::pascals(3.2e9),
            e2: Stress::pascals(1.6e8),
            e3: Some(Stress::pascals(9.0e7)),
            g12: Stress::pascals(1.8e8),
            g13: Some(Stress::pascals(1.6e8)),
            g23: Some(Stress::pascals(4.5e7)),
            nu12: FiniteFactor::try_new(0.3).unwrap(),
            nu13: Some(FiniteFactor::try_new(0.28).unwrap()),
            nu23: Some(FiniteFactor::try_new(0.24).unwrap()),
            unit_weight: SpecificWeight::newton_per_cubic_meter(150.0 * 9.80665),
            density: Some(Density::kilogram_per_cubic_meter(150.0)),
            fiber_axis_convention: OrthotropicAxisConvention::LocalX,
            parallel_strength: None,
            perpendicular_strength: None,
            shear_strength: None,
            provenance: Some(InputProvenanceStatus::Unknown),
            property_provenance: Some(OrthotropicPropertyProvenance::uniform(
                InputProvenanceStatus::Unknown,
            )),
            comment: None,
        });
    let model_sha = ext.canonical_sha256().unwrap();

    // Attacker tries to pass empty context.provenance_records + approved HumanEngineeringReview!
    let ctx = VerificationEvidenceContext {
        baseline_level: VerificationLevel::WorkflowVerified,
        expected_model_sha256: Some(model_sha.clone()),
        human_review: Some(HumanEngineeringReview {
            reviewer_name: "Attempted Bypass".to_string(),
            reviewer_credential: None,
            reviewed_model_sha256: model_sha,
            reviewed_result_sha256: None,
            approved: true,
            notes: None,
            reviewed_at_utc: Some("2026-11-22T12:00:00Z".to_string()),
        }),
        ..Default::default()
    };

    let cemp_report = verify_extended_structural_engineering(&ext, None, &ctx);
    assert_ne!(cemp_report.promotion.gate_status, GateStatus::Promoted);
    let chk11 = cemp_report
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-11-INPUT-PROVENANCE")
        .unwrap();
    assert_eq!(chk11.status, CheckStatus::Blocked);

    let summary = evaluate_engineering_readiness_gates(
        &ext,
        &TopologyAuditConfig::default(),
        &ctx,
        &[],
        Some(ExcitationAxis::GlobalX),
        true,
        &ReadbackConsistencySummary {
            readback_executed: true,
            readback_passed: true,
            mismatches: Vec::new(),
        },
        &SolverNumericalObservations {
            solver_executed: true,
            solver_succeeded: true,
            first_modal_frequency_hz: Some(4.5),
            provenance_sealed: Some(true),
            numerical_anomalies: Vec::new(),
        },
        Some(&cemp_report),
    );
    assert!(!summary.overall_engineering_checked);
    assert_eq!(
        summary
            .gates
            .iter()
            .find(|g| g.gate_id == "Gate E")
            .unwrap()
            .status,
        GateStatusKind::Blocked
    );
}
