use cemp_structural::{
    evaluate_mesh_convergence, generate_visual_review_artifact, Sap2000ConvergenceCriterion,
    Sap2000ConvergenceStatus, Sap2000EnvelopeMode, Sap2000MeshLevelResult,
    Sap2000MeshRefinementLevel, Sap2000NormalizedResultKey, Sap2000NormalizedResultRow,
    Sap2000ResultKind, Sap2000ShellFace, Sap2000UnitPreset, Sap2000VisualPlotKind,
    Sap2000VisualReviewSpec, Sap2000VisualSamplePoint,
};
use std::collections::BTreeMap;

#[test]
fn sap_h7_mesh_convergence_reports_converged_and_inconclusive_quantities() {
    let mut c_q = BTreeMap::new();
    c_q.insert("midspan_uz_m".to_string(), -0.0080);
    c_q.insert("corner_stress_s11_pa".to_string(), 1.2e6);

    let mut m_q = BTreeMap::new();
    m_q.insert("midspan_uz_m".to_string(), -0.00848);
    m_q.insert("corner_stress_s11_pa".to_string(), 2.1e6);

    let mut f_q = BTreeMap::new();
    f_q.insert("midspan_uz_m".to_string(), -0.00850);
    f_q.insert("corner_stress_s11_pa".to_string(), 3.9e6);

    let levels = vec![
        Sap2000MeshLevelResult {
            level: Sap2000MeshRefinementLevel::Coarse,
            element_size_m: 1.0,
            solve_completed: true,
            quantities: c_q,
            mode_mac_scores: BTreeMap::new(),
        },
        Sap2000MeshLevelResult {
            level: Sap2000MeshRefinementLevel::Medium,
            element_size_m: 0.5,
            solve_completed: true,
            quantities: m_q,
            mode_mac_scores: BTreeMap::new(),
        },
        Sap2000MeshLevelResult {
            level: Sap2000MeshRefinementLevel::Fine,
            element_size_m: 0.25,
            solve_completed: true,
            quantities: f_q,
            mode_mac_scores: BTreeMap::new(),
        },
    ];

    let criteria = vec![
        Sap2000ConvergenceCriterion {
            quantity_name: "midspan_uz_m".to_string(),
            unit: "m".to_string(),
            abs_tol: 5e-5,
            rel_tol: 0.005,
            singular_or_mesh_sensitive: false,
            min_mac_threshold: None,
        },
        Sap2000ConvergenceCriterion {
            quantity_name: "corner_stress_s11_pa".to_string(),
            unit: "Pa".to_string(),
            abs_tol: 1e4,
            rel_tol: 0.02,
            singular_or_mesh_sensitive: true,
            min_mac_threshold: None,
        },
    ];

    let report = evaluate_mesh_convergence("shell-plate", &levels, &criteria)
        .expect("convergence report evaluates");
    assert_eq!(report.converged_count, 1);
    assert_eq!(report.inconclusive_count, 1);
    assert_eq!(
        report.findings[0].status,
        Sap2000ConvergenceStatus::Converged
    );
    assert_eq!(
        report.findings[1].status,
        Sap2000ConvergenceStatus::Inconclusive
    );
}

#[test]
fn sap_h7_visual_review_artifacts_link_verified_rows_and_preserve_units() {
    let model_sha = "a".repeat(64);
    let rows = vec![
        Sap2000NormalizedResultRow {
            row_id: "row-1".to_string(),
            key: Sap2000NormalizedResultKey {
                object_or_element_id: "J1".to_string(),
                is_analysis_element: false,
                location_label: "node".to_string(),
                output_case_or_combo: "DEAD".to_string(),
                step_type: "SingleStep".to_string(),
                step_number_or_time: None,
                coordinate_frame: "Global".to_string(),
                native_unit: Sap2000UnitPreset::KnMeterC,
                result_kind: Sap2000ResultKind::JointDisplacement,
                envelope_mode: Sap2000EnvelopeMode::SignPreservingMin,
                shell_face: None,
            },
            component: "U3".to_string(),
            value: 0.0,
            si_unit: "m".to_string(),
            source_model_sha256: model_sha.clone(),
        },
        Sap2000NormalizedResultRow {
            row_id: "row-2".to_string(),
            key: Sap2000NormalizedResultKey {
                object_or_element_id: "J2".to_string(),
                is_analysis_element: false,
                location_label: "node".to_string(),
                output_case_or_combo: "DEAD".to_string(),
                step_type: "SingleStep".to_string(),
                step_number_or_time: None,
                coordinate_frame: "Global".to_string(),
                native_unit: Sap2000UnitPreset::KnMeterC,
                result_kind: Sap2000ResultKind::JointDisplacement,
                envelope_mode: Sap2000EnvelopeMode::SignPreservingMin,
                shell_face: None,
            },
            component: "U3".to_string(),
            value: -0.0085,
            si_unit: "m".to_string(),
            source_model_sha256: model_sha.clone(),
        },
    ];

    let spec = Sap2000VisualReviewSpec {
        plot_id: "plot-def-1".to_string(),
        kind: Sap2000VisualPlotKind::UndeformedDeformedOverlay,
        case_or_combo: "DEAD".to_string(),
        step_label: "SingleStep".to_string(),
        axes_label: "Global X-Z".to_string(),
        component_label: "U3".to_string(),
        shell_face: Some(Sap2000ShellFace::Top),
        unit_label: "m".to_string(),
        deformation_magnification: 50.0,
        modal_normalization: None,
        model_sha256: model_sha,
        samples: vec![
            Sap2000VisualSamplePoint {
                label: "J1".to_string(),
                x_m: 0.0,
                y_m: 0.0,
                z_m: 0.0,
                dx_m: 0.0,
                dy_m: 0.0,
                dz_m: 0.0,
                scalar_value: 0.0,
                source_row_id: "row-1".to_string(),
                interpolated: false,
            },
            Sap2000VisualSamplePoint {
                label: "J2".to_string(),
                x_m: 3.0,
                y_m: 0.0,
                z_m: 0.0,
                dx_m: 0.0,
                dy_m: 0.0,
                dz_m: -0.0085,
                scalar_value: -0.0085,
                source_row_id: "row-2".to_string(),
                interpolated: true,
            },
        ],
    };

    let artifact = generate_visual_review_artifact(&spec, &rows).expect("visual review builds");
    assert!(artifact.svg_content.contains("<svg"));
    assert!(artifact.svg_content.contains("Mag: 50.00x"));
    assert!(artifact.has_interpolated_values);
    assert_eq!(artifact.linked_row_ids, vec!["row-1", "row-2"]);
}
