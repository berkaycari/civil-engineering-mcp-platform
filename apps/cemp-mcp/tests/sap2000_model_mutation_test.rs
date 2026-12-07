use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workflows::sap2000::{
    handle_sap2000_model_apply_with_slot, handle_sap2000_model_preview_with_slot,
    Sap2000ModelApplyParams, Sap2000ModelPreviewParams,
};
use cemp_structural::{
    ExtendedStructuralModel, LineType, LoadActionCategory, MemberType, RotationalDofBehavior,
    StaticAnalysisType, StructuralCrossSection, StructuralLine, StructuralLoadCase,
    StructuralMaterial, StructuralMember, StructuralMemberHinge, StructuralModel,
    StructuralModelMetadata, StructuralNodalForce, StructuralNodalSupport, StructuralNode,
    StructuralStaticAnalysisSettings, TranslationalDofBehavior,
};
use cemp_units::{
    AngleRad, AreaM2, DensityKgM3, FiniteFactor, ForceN, LengthMeter, PoissonRatio,
    SecondMomentOfAreaM4, SpecificWeightNM3, StressPa, ThermalExpansionPerK,
};
use sha2::{Digest, Sha256};
use std::path::Path;

fn configure_test_signing_key() {
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    std::env::set_var(
        "CEMP_APPROVAL_KEY",
        "4242424242424242424242424242424242424242424242424242424242424242",
    );
}

fn build_portal_m63_extended_model(top_z_m: f64) -> ExtendedStructuralModel {
    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "PORTAL-M63".to_string(),
            model_id: Some("PORTAL-M63".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("CEMP SAP-7".to_string()),
            comment: None,
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.0),
                support_id: Some(1),
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: LengthMeter::new(0.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(top_z_m),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: LengthMeter::new(5.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(top_z_m),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: LengthMeter::new(5.0),
                y: LengthMeter::new(0.0),
                z: LengthMeter::new(0.0),
                support_id: Some(2),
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
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: cemp_structural::MaterialCategory::Steel,
            elastic_modulus: StressPa::new(2.1e11),
            shear_modulus: Some(StressPa::new(8.0769e10)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeightNM3::new(78_500.0),
            density: Some(DensityKgM3::new(7850.0)),
            thermal_expansion_coefficient: Some(ThermalExpansionPerK::new(1.2e-5)),
            yield_strength: Some(StressPa::new(235.0e6)),
            ultimate_strength: Some(StressPa::new(360.0e6)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            material_id: 1,
            shape_type: "General".to_string(),
            area: AreaM2::new(7.808e-3),
            depth_m: None,
            breadth_m: None,
            shear_area_y: Some(AreaM2::new(2.48e-3)),
            shear_area_z: Some(AreaM2::new(4.97e-3)),
            moment_of_inertia_y: SecondMomentOfAreaM4::new(5.696e-5),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(2.003e-5),
            torsion_constant: SecondMomentOfAreaM4::new(5.928e-7),
            comment: None,
        }],
        member_hinges: vec![StructuralMemberHinge {
            id: 1,
            axial_x: TranslationalDofBehavior::Fixed,
            shear_y: TranslationalDofBehavior::Fixed,
            shear_z: TranslationalDofBehavior::Fixed,
            torsion_x: RotationalDofBehavior::Fixed,
            bending_y: RotationalDofBehavior::Free,
            bending_z: RotationalDofBehavior::Free,
            comment: Some("PIN_BEND".to_string()),
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: AngleRad::new(0.0),
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: Some(1),
                end_hinge_id: Some(1),
                rotation_angle_rad: AngleRad::new(0.0),
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: AngleRad::new(0.0),
                comment: None,
            },
        ],
        nodal_supports: vec![
            StructuralNodalSupport {
                id: 1,
                node_ids: vec![1],
                translation_x: TranslationalDofBehavior::Fixed,
                translation_y: TranslationalDofBehavior::Fixed,
                translation_z: TranslationalDofBehavior::Fixed,
                rotation_x: RotationalDofBehavior::Fixed,
                rotation_y: RotationalDofBehavior::Fixed,
                rotation_z: RotationalDofBehavior::Fixed,
                comment: None,
            },
            StructuralNodalSupport {
                id: 2,
                node_ids: vec![4],
                translation_x: TranslationalDofBehavior::Fixed,
                translation_y: TranslationalDofBehavior::Fixed,
                translation_z: TranslationalDofBehavior::Fixed,
                rotation_x: RotationalDofBehavior::Free,
                rotation_y: RotationalDofBehavior::Free,
                rotation_z: RotationalDofBehavior::Free,
                comment: None,
            },
        ],
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Linear Static".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![StructuralLoadCase {
            id: 1,
            name: "DEAD".to_string(),
            action_category: LoadActionCategory::Permanent,
            self_weight_active: false,
            self_weight_factor: [
                FiniteFactor::from_finite_unchecked(0.0),
                FiniteFactor::from_finite_unchecked(0.0),
                FiniteFactor::from_finite_unchecked(0.0),
            ],
            static_analysis_setting_id: Some(1),
            comment: None,
        }],
        load_combinations: Vec::new(),
        nodal_forces: vec![
            StructuralNodalForce {
                id: 1,
                load_case_id: 1,
                node_id: 2,
                fx: ForceN::new(10_000.0),
                fy: ForceN::new(0.0),
                fz: ForceN::new(-10_000.0),
                comment: None,
            },
            StructuralNodalForce {
                id: 2,
                load_case_id: 1,
                node_id: 3,
                fx: ForceN::new(0.0),
                fy: ForceN::new(0.0),
                fz: ForceN::new(-10_000.0),
                comment: None,
            },
        ],
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    };
    let ext = ExtendedStructuralModel::from_base(base);
    ext.validate().expect("PORTAL-M63 valid");
    ext
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn sap7_preview_requires_approval_and_rejects_tamper_and_nonce_replay() {
    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir sap7 offline");
    let slot = PersistentWorkerSlot::new();
    let ext = build_portal_m63_extended_model(3.5);
    let model_json = serde_json::to_value(&ext).unwrap();

    let preview = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "portal_m63.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview should succeed");
    assert_eq!(preview["status"], "PREVIEW_READY");
    let token = preview["approval_token"].as_str().unwrap().to_string();

    // 1. approved=false must be blocked without consuming token
    let err_unapproved = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
            approved: false,
            approval_token: token.clone(),
            verify_readback: false,
            readback_tolerance_m: None,
        },
    )
    .await
    .expect_err("unapproved apply must fail");
    assert!(
        err_unapproved.contains("approval_required"),
        "unexpected unapproved err: {err_unapproved}"
    );

    // 2. Tampering model coordinates invalidates plan_hash and rejects token
    let tampered = build_portal_m63_extended_model(4.0);
    let err_tamper = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(serde_json::to_value(&tampered).unwrap()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
            approved: true,
            approval_token: token.clone(),
            verify_readback: false,
            readback_tolerance_m: None,
        },
    )
    .await
    .expect_err("tampered model must be rejected");
    assert!(
        !err_tamper.is_empty(),
        "tamper error should explain plan hash mismatch"
    );

    // 3. Valid apply succeeds and consumes single-use HMAC nonce
    let applied = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
            approved: true,
            approval_token: token.clone(),
            verify_readback: false,
            readback_tolerance_m: None,
        },
    )
    .await
    .expect("valid apply should succeed");
    assert_eq!(applied["status"], "APPLIED");
    assert_eq!(applied["approval_nonce_consumed"], true);
    assert_eq!(applied["joints_written"], 4);
    assert_eq!(applied["frames_written"], 3);

    // 4. Replaying the same single-use token must fail closed
    let err_replay = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
            approved: true,
            approval_token: token,
            verify_readback: false,
            readback_tolerance_m: None,
        },
    )
    .await
    .expect_err("nonce replay must fail closed");
    assert!(
        err_replay.to_ascii_lowercase().contains("replay")
            || err_replay.to_ascii_lowercase().contains("used")
            || err_replay.to_ascii_lowercase().contains("consumed"),
        "unexpected replay err: {err_replay}"
    );
}

#[tokio::test]
async fn sap7_rejects_path_escape_non_sdb_and_overwrite_guard() {
    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir sap7 guard");
    let slot = PersistentWorkerSlot::new();
    let model_json = serde_json::to_value(build_portal_m63_extended_model(3.5)).unwrap();

    let err_escape = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "../escape.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("path escape must be rejected");
    assert!(!err_escape.is_empty());

    let err_ext = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "not_a_model.txt".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("non-.sdb target must be rejected");
    assert!(err_ext.contains(".sdb"), "unexpected ext err: {err_ext}");

    std::fs::write(ws.path().join("existing.sdb"), b"dummy sdb").unwrap();
    let err_overwrite = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "existing.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(model_json),
            groups: None,
            overwrite: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("existing .sdb with overwrite=false must be blocked");
    assert!(
        err_overwrite.contains("target_exists"),
        "unexpected overwrite err: {err_overwrite}"
    );
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn sap7_live_windows_portal_m63_and_orgu_avlu_r05_readback_match() {
    configure_test_signing_key();
    let slot = PersistentWorkerSlot::new();

    // 1. PORTAL-M63 fresh creation + closed-loop readback verification
    let ws = tempfile::tempdir().expect("tempdir sap7 live");
    let ext_portal = build_portal_m63_extended_model(3.5);
    let portal_json = serde_json::to_value(&ext_portal).unwrap();

    let preview = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "portal_m63_live.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(portal_json.clone()),
            groups: None,
            overwrite: false,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live portal preview");
    let token = preview["approval_token"].as_str().unwrap().to_string();

    let apply = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63_live.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(portal_json),
            groups: None,
            overwrite: false,
            allow_mock_host: false,
            approved: true,
            approval_token: token,
            verify_readback: true,
            readback_tolerance_m: Some(1.0e-6),
        },
    )
    .await
    .expect("live portal apply");
    assert_eq!(apply["status"], "APPLIED");
    assert_eq!(apply["readback_status"], "VERIFIED_MATCH");
    assert_eq!(apply["backup_taken"], false);
    assert_eq!(apply["joints_written"], 4);
    assert_eq!(apply["frames_written"], 3);
    assert!(apply["max_coord_error_m"].as_f64().unwrap() <= 1.0e-6);

    // 2. Overwrite existing .sdb with backup taken & verified match
    let updated_json = serde_json::to_value(build_portal_m63_extended_model(4.25)).unwrap();
    let preview_ov = handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelPreviewParams {
            model_file: "portal_m63_live.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(updated_json.clone()),
            groups: None,
            overwrite: true,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live portal overwrite preview");
    assert_eq!(preview_ov["target_exists"], true);
    assert_eq!(preview_ov["backup_required"], true);
    let token_ov = preview_ov["approval_token"].as_str().unwrap().to_string();

    let apply_ov = handle_sap2000_model_apply_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelApplyParams {
            model_file: "portal_m63_live.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(updated_json),
            groups: None,
            overwrite: true,
            allow_mock_host: false,
            approved: true,
            approval_token: token_ov,
            verify_readback: true,
            readback_tolerance_m: Some(1.0e-6),
        },
    )
    .await
    .expect("live portal overwrite apply");
    assert_eq!(apply_ov["readback_status"], "VERIFIED_MATCH");
    assert_eq!(apply_ov["backup_taken"], true);
    println!(
        "SAP-7 LIVE PORTAL-M63: joints={}, frames={}, max_coord_err={:.3e} m, readback_hash={}",
        apply["joints_written"],
        apply["frames_written"],
        apply["max_coord_error_m"].as_f64().unwrap(),
        apply["readback_hash"].as_str().unwrap()
    );

    // 3. Read-only Orgu_Avlu_R05 roundtrip readback verification
    let r05_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json",
    );
    if r05_path.is_file() {
        let r05_bytes = std::fs::read(r05_path).unwrap();
        let sha_before = format!("{:x}", Sha256::digest(&r05_bytes));
        std::fs::write(ws.path().join("r05_copy.json"), &r05_bytes).unwrap();

        let prev_r05 = handle_sap2000_model_preview_with_slot(
            ws.path(),
            &slot,
            &Sap2000ModelPreviewParams {
                model_file: "orgu_avlu_r05_sap7.sdb".to_string(),
                extended_model_path: Some("r05_copy.json".to_string()),
                extended_model_json: None,
                groups: None,
                overwrite: false,
                allow_mock_host: false,
            },
        )
        .await
        .expect("live R05 preview");
        let token_r05 = prev_r05["approval_token"].as_str().unwrap().to_string();

        let apply_r05 = handle_sap2000_model_apply_with_slot(
            ws.path(),
            &slot,
            &Sap2000ModelApplyParams {
                model_file: "orgu_avlu_r05_sap7.sdb".to_string(),
                extended_model_path: Some("r05_copy.json".to_string()),
                extended_model_json: None,
                groups: None,
                overwrite: false,
                allow_mock_host: false,
                approved: true,
                approval_token: token_r05,
                verify_readback: true,
                readback_tolerance_m: Some(1.0e-6),
            },
        )
        .await
        .expect("live R05 apply + readback");

        assert_eq!(apply_r05["readback_status"], "VERIFIED_MATCH");
        assert_eq!(apply_r05["joints_written"], 2758);
        assert_eq!(apply_r05["frames_written"], 1067);
        assert_eq!(apply_r05["areas_written"], 116);
        assert!(apply_r05["max_coord_error_m"].as_f64().unwrap() <= 1.0e-6);

        let sha_after = format!("{:x}", Sha256::digest(std::fs::read(r05_path).unwrap()));
        assert_eq!(
            sha_before, sha_after,
            "DASK source file must remain untouched!"
        );
        println!(
            "SAP-7 LIVE ORGU_AVLU_R05: joints={}, frames={}, areas={}, max_coord_err={:.3e} m, readback_hash={}",
            apply_r05["joints_written"],
            apply_r05["frames_written"],
            apply_r05["areas_written"],
            apply_r05["max_coord_error_m"].as_f64().unwrap(),
            apply_r05["readback_hash"].as_str().unwrap()
        );
    }

    let _ = slot.shutdown("sap7 live e2e done").await;
}
