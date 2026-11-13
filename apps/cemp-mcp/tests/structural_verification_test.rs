use cemp_adapter_api::VerificationLevel;
use cemp_mcp::tools::{StructuralVerifyParams, StructuralVerifyToolReport};
use cemp_mcp::workflows::verification::run_structural_verification_workflow;
use cemp_mcp::CempServer;
use cemp_project::manifest::{ArtifactManifest, ArtifactType};
use cemp_project::{Project, UnitSystemPreset};
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultSource, StructuralSupportReaction,
};
use cemp_structural::{
    CheckStatus, CombinationType, GateStatus, LoadActionCategory, LoadCombinationItem,
    LoadDirection, MaterialCategory, MemberType, SolverExecutionEvidence, SolverLifecycleState,
    StaticAnalysisType, StructuralCrossSection, StructuralLine, StructuralLoadCase,
    StructuralLoadCombination, StructuralMaterial, StructuralMember, StructuralMemberUniformLoad,
    StructuralModel, StructuralModelMetadata, StructuralNodalForce, StructuralNodalSupport,
    StructuralNode, StructuralResultBundle, StructuralResultSet, StructuralStaticAnalysisSettings,
    SupportReactionConvention, SupportSpring, VerificationEvidenceContext,
};
use cemp_units::{
    Angle, Area, Density, Force, ForcePerLength, Length, Moment, SecondMomentOfArea,
    SpecificWeight, Stress,
};
use rmcp::{
    model::{CallToolRequestParam, ClientInfo},
    ClientHandler, ServiceExt,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

struct TestClientHandler;

impl ClientHandler for TestClientHandler {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }
}

fn synthetic_portal_model() -> StructuralModel {
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "MCP_PORTAL_M66".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            software_source: Some("Synthetic M6.6 MCP Test".to_string()),
            unit_system: "SI_M_KN".to_string(),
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
                line_type: cemp_structural::LineType::Polyline,
                comment: None,
            },
            StructuralLine {
                id: 2,
                node_ids: vec![2, 3],
                line_type: cemp_structural::LineType::Polyline,
                comment: None,
            },
            StructuralLine {
                id: 3,
                node_ids: vec![3, 4],
                line_type: cemp_structural::LineType::Polyline,
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(210.0e9),
            shear_modulus: Some(Stress::pascals(80.769e9)),
            poisson_ratio: 0.3,
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(1.2e-5),
            yield_strength: Some(Stress::pascals(235.0e6)),
            ultimate_strength: Some(Stress::pascals(360.0e6)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            material_id: 1,
            shape_type: "HEB".to_string(),
            area: Area::square_meters(0.00781),
            moment_of_inertia_y: SecondMomentOfArea::meters4(56.96e-6),
            moment_of_inertia_z: SecondMomentOfArea::meters4(20.03e-6),
            torsion_constant: SecondMomentOfArea::meters4(59.28e-8),
            shear_area_y: Some(Area::square_meters(0.0053)),
            shear_area_z: Some(Area::square_meters(0.00248)),
            comment: None,
        }],
        member_hinges: vec![],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
        ],
        nodal_supports: vec![StructuralNodalSupport {
            id: 1,
            node_ids: vec![1, 4],
            translation_x: SupportSpring::Fixed,
            translation_y: SupportSpring::Fixed,
            translation_z: SupportSpring::Fixed,
            rotation_x: SupportSpring::Fixed,
            rotation_y: SupportSpring::Fixed,
            rotation_z: SupportSpring::Fixed,
            comment: None,
        }],
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Geometrically Linear".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "Self-weight".to_string(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: true,
                self_weight_factor: [0.0, 0.0, -1.0],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Wind + UDL".to_string(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [0.0, 0.0, 0.0],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: vec![StructuralLoadCombination {
            id: 1,
            name: "CO1".to_string(),
            combination_type: CombinationType::Uls,
            items: vec![
                LoadCombinationItem {
                    load_case_id: 1,
                    factor: 1.35,
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: 1.50,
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
        nodal_moments: vec![],
        member_loads: vec![StructuralMemberUniformLoad {
            id: 1,
            load_case_id: 2,
            member_id: 2,
            direction: LoadDirection::GlobalZ,
            magnitude: ForcePerLength::newtons_per_meter(-18_750.0),
            comment: None,
        }],
    }
}

fn synthetic_portal_results(project_id: &str, revision: u64) -> StructuralResultBundle {
    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: "MCP_PORTAL_M66".to_string(),
            model_id: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            extraction_timestamp_utc: Some("2026-11-13T21:00:00Z".to_string()),
        },
        unit_metadata: BTreeMap::new(),
        loading_catalog: vec![
            StructuralLoadingMetadata {
                loading: "LC1".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(1),
                loading_name: Some("Self-weight".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "LC2".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(2),
                loading_name: Some("Wind + UDL".to_string()),
            },
            StructuralLoadingMetadata {
                loading: "CO1".to_string(),
                loading_type: Some("load_combination".to_string()),
                loading_id: Some(1),
                loading_name: Some("CO1".to_string()),
            },
        ],
        nodal_displacements: vec![
            StructuralNodalDisplacement {
                loading: "LC1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0001),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0005),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0002),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "LC2".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(0.0100),
                u_y: Length::meters(0.0),
                u_z: Length::meters(-0.0040),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(0.0020),
                phi_z: Angle::radians(0.0),
            },
            StructuralNodalDisplacement {
                loading: "CO1".to_string(),
                node_id: 2,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                u_x: Length::meters(1.35 * 0.0001 + 1.5 * 0.0100),
                u_y: Length::meters(0.0),
                u_z: Length::meters(1.35 * -0.0005 + 1.5 * -0.0040),
                phi_x: Angle::radians(0.0),
                phi_y: Angle::radians(1.35 * 0.0002 + 1.5 * 0.0020),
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
                r_z: Force::newtons(-3678.51),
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
                r_z: Force::newtons(-3678.51),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(5000.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(-27_500.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "LC2".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(5000.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(-47_500.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 1,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(7500.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * -3678.51 + 1.5 * -27_500.0),
                m_x: Moment::newton_meters(0.0),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
            StructuralSupportReaction {
                loading: "CO1".to_string(),
                node_id: 4,
                coordinate_system: "global_xyz".to_string(),
                tag: None,
                r_x: Force::newtons(7500.0),
                r_y: Force::newtons(0.0),
                r_z: Force::newtons(1.35 * -3678.51 + 1.5 * -47_500.0),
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
                n: Force::newtons(-3678.51),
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
                n: Force::newtons(-27_500.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(5000.0),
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
                n: Force::newtons(1.35 * -3678.51 + 1.5 * -27_500.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(1.5 * 5000.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(0.0),
                m_z: Moment::newton_meters(0.0),
            },
        ],
        warnings: vec![],
    };
    StructuralResultBundle::build_si(set, Some(project_id.to_string()), Some(revision))
        .expect("valid bundle")
}

fn fresh_test_dir(suffix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cemp_mcp_m66_{}_{}",
        suffix,
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[tokio::test]
async fn test_mcp_cemp_structural_verify_read_only_promotion_and_tamper_detection(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let test_dir = fresh_test_dir("protocol");
    let project = Project::new("M66 Verification Test", UnitSystemPreset::SiMKn);
    let model = synthetic_portal_model();
    let results = synthetic_portal_results(&project.id, project.revision);
    let model_hash = model.canonical_sha256()?;
    let results_hash = results.canonical_sha256()?;

    fs::write(
        test_dir.join("cemp_project.json"),
        serde_json::to_string_pretty(&project)?,
    )?;
    fs::write(
        test_dir.join("model.json"),
        serde_json::to_string_pretty(&model)?,
    )?;
    fs::write(
        test_dir.join("results.json"),
        serde_json::to_string_pretty(&results)?,
    )?;

    let mut manifest = ArtifactManifest::new(project.id.clone(), project.revision);
    manifest.add_artifact_from_file(&test_dir, "model.json", ArtifactType::MetadataJson)?;
    manifest.add_artifact_from_file(&test_dir, "results.json", ArtifactType::MetadataJson)?;
    fs::write(
        test_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    let files_before: Vec<String> = fs::read_dir(&test_dir)?
        .filter_map(|e| e.ok().map(|f| f.file_name().to_string_lossy().into_owned()))
        .collect();

    let (server_transport, client_transport) = tokio::io::duplex(65_536);
    let server = CempServer::new(test_dir.clone());
    let server_handle = tokio::spawn(async move {
        let service = server.serve(server_transport).await?;
        service.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });
    let client = TestClientHandler.serve(client_transport).await?;

    // 1. Full valid workspace verification over real MCP JSON-RPC -> Promoted (Level 7)
    let verify_params = StructuralVerifyParams {
        model: None,
        model_file: Some("model.json".to_string()),
        result_bundle: None,
        result_bundle_file: Some("results.json".to_string()),
        project_file: Some("cemp_project.json".to_string()),
        manifest_file: Some("manifest.json".to_string()),
        previous_report: None,
        previous_report_file: None,
        context: VerificationEvidenceContext {
            baseline_level: VerificationLevel::WorkflowVerified,
            reaction_convention: SupportReactionConvention::ActionOnSupport,
            solver_evidence: Some(SolverExecutionEvidence {
                solver_run_id: "rfem-run-m66".to_string(),
                application: "RFEM 6".to_string(),
                application_version: Some("6.16.0006".to_string()),
                lifecycle_state: SolverLifecycleState::Completed,
                is_fake_solver: false,
                has_results: true,
                solved_model_sha256: model_hash.clone(),
                result_bundle_sha256: Some(results_hash.clone()),
                result_archive_path: Some("results.json".to_string()),
                manifest_integrity_valid: None,
                manifest_freshness_current: None,
                executed_at_utc: Some("2026-11-13T21:00:05Z".to_string()),
            }),
            ..Default::default()
        },
    };
    let args = serde_json::to_value(&verify_params)?
        .as_object()
        .cloned()
        .unwrap();
    let res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_structural_verify".into(),
            arguments: Some(args),
        })
        .await?;
    assert_eq!(res.is_error, Some(false));
    let parsed: StructuralVerifyToolReport =
        serde_json::from_str(&res.content[0].as_text().unwrap().text)?;
    assert!(parsed.read_only);
    assert!(parsed.manifest_verification.as_ref().unwrap().all_valid);
    assert!(parsed.report.promotion.promoted_to_engineering_checked);
    assert_eq!(
        parsed.report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );

    // Strictly read-only: no files created or removed in workspace!
    let files_after: Vec<String> = fs::read_dir(&test_dir)?
        .filter_map(|e| e.ok().map(|f| f.file_name().to_string_lossy().into_owned()))
        .collect();
    assert_eq!(files_before, files_after);

    // 2. Inline verification without solver evidence -> Blocked (structured JSON, not protocol crash)
    let inline_params = StructuralVerifyParams {
        model: Some(model.clone()),
        model_file: None,
        result_bundle: None,
        result_bundle_file: None,
        project_file: None,
        manifest_file: None,
        previous_report: Some(parsed.report.clone()),
        previous_report_file: None,
        context: VerificationEvidenceContext::default(),
    };
    let inline_args = serde_json::to_value(&inline_params)?
        .as_object()
        .cloned()
        .unwrap();
    let res_blocked = client
        .call_tool(CallToolRequestParam {
            name: "cemp_structural_verify".into(),
            arguments: Some(inline_args),
        })
        .await?;
    assert_eq!(res_blocked.is_error, Some(false));
    let blocked_report: StructuralVerifyToolReport =
        serde_json::from_str(&res_blocked.content[0].as_text().unwrap().text)?;
    assert!(
        !blocked_report
            .report
            .promotion
            .promoted_to_engineering_checked
    );
    assert_eq!(
        blocked_report.report.promotion.gate_status,
        GateStatus::Blocked
    );
    assert!(!blocked_report.freshness_against_previous.unwrap().is_fresh);

    // 3. Path traversal rejection over MCP protocol
    let traversal = serde_json::json!({
        "model_file": "../escape.json"
    });
    let res_trav = client
        .call_tool(CallToolRequestParam {
            name: "cemp_structural_verify".into(),
            arguments: Some(traversal.as_object().cloned().unwrap()),
        })
        .await?;
    assert_eq!(res_trav.is_error, Some(true));

    // 4. Tamper results.json on disk -> manifest integrity fails & Level 7 blocked!
    let mut tampered = results.result_set.clone();
    tampered.support_reactions[2].r_x = Force::newtons(5250.0);
    let tampered_bundle = StructuralResultBundle::build_si(
        tampered,
        Some(project.id.clone()),
        Some(project.revision),
    )?;
    fs::write(
        test_dir.join("results.json"),
        serde_json::to_string_pretty(&tampered_bundle)?,
    )?;

    let tamper_report = run_structural_verification_workflow(&test_dir, &verify_params)
        .expect("workflow returns structured failure report");
    assert!(
        !tamper_report
            .manifest_verification
            .as_ref()
            .unwrap()
            .all_valid
    );
    assert_eq!(
        tamper_report.manifest_verification.unwrap().modified_count,
        1
    );
    assert!(!tamper_report.report.provenance.evidence_fresh);
    assert!(
        !tamper_report
            .report
            .promotion
            .promoted_to_engineering_checked
    );
    let chk10 = tamper_report
        .report
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-10-SOLVER-AND-RESULTS")
        .unwrap();
    assert_eq!(chk10.status, CheckStatus::Fail);

    let _ = client.cancel().await?;
    server_handle.await??;
    let _ = fs::remove_dir_all(&test_dir);
    Ok(())
}
