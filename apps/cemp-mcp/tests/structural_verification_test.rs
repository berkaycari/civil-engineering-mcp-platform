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
    LoadDirection, MaterialCategory, MemberType, RotationalDofBehavior, SolverExecutionEvidence,
    SolverLifecycleState, StaticAnalysisType, StructuralCrossSection, StructuralLine,
    StructuralLoadCase, StructuralLoadCombination, StructuralMaterial, StructuralMember,
    StructuralMemberUniformLoad, StructuralModel, StructuralModelMetadata, StructuralNodalForce,
    StructuralNodalSupport, StructuralNode, StructuralResultBundle, StructuralResultSet,
    StructuralStaticAnalysisSettings, SupportReactionConvention, TranslationalDofBehavior,
    VerificationEvidenceContext,
};
use cemp_units::{
    Angle, Area, DampingRatio, Density, FiniteFactor, Force, ForcePerLength, Length, Moment,
    NonNegativeFactor, PoissonRatio, SecondMomentOfArea, SpecificWeight, Stress, ThermalExpansion,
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
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78_500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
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
            depth_m: None,
            breadth_m: None,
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
                name: "Wind + UDL".to_string(),
                action_category: LoadActionCategory::Variable,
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
            name: "CO1".to_string(),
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
        surface_internal_forces: Vec::new(),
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
        extended_model: None,
        extended_model_file: None,
        dynamic_result_bundle: None,
        dynamic_result_bundle_file: None,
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
        extended_model: None,
        extended_model_file: None,
        dynamic_result_bundle: None,
        dynamic_result_bundle_file: None,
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

#[tokio::test]
async fn test_mcp_cemp_structural_verify_extended_and_dynamic_checks(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use cemp_structural::{
        AccelerationTimeHistory, ConnectionModelKind, DampingModel, ExcitationAxis,
        ExtendedStructuralModel, InputProvenanceStatus, LoadToMassConversion, MassMatrixType,
        MaterialReference, ModalEigenSolverMethod, OrthotropicAxisConvention,
        RotationalDofBehavior, StructuralDampingDefinition, StructuralDynamicResultBundle,
        StructuralDynamicResultSet, StructuralModalAnalysisSettings, StructuralModalModeResult,
        StructuralModalResultSet, StructuralNodalMass, StructuralOrthotropicMaterial,
        StructuralSemiRigidJoint, StructuralSurface, StructuralSurfaceClassification,
        StructuralSurfaceLocalAxes, StructuralSurfaceThickness,
        StructuralTimeHistoryAnalysisSettings, StructuralTimeHistoryCase,
        StructuralTimeHistoryResultSet, SurfaceStiffnessType, TimeHistoryExcitation,
        TimeHistoryPeakResponse, TimeIntegrationScheme, TranslationalDofBehavior,
        STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION,
    };
    use cemp_units::{
        AngularFrequencyRadS, DensityKgM3, FrequencyHz, LengthMeter, MassKg,
        RotationalStiffnessNmRad, SpecificWeightNM3, TimeS,
    };

    let test_dir = fresh_test_dir("m676_dynamic");
    let project = Project::new("M676 Dynamic Verify", UnitSystemPreset::SiMKn);
    let base_model = synthetic_portal_model();
    let static_results = synthetic_portal_results(&project.id, project.revision);

    let mut ext = ExtendedStructuralModel::from_base(base_model);
    ext.orthotropic_materials
        .push(StructuralOrthotropicMaterial {
            id: 1,
            name: "Measured_Balsa_Ortho".to_string(),
            category: MaterialCategory::Timber,
            e1: Stress::pascals(3.5e9),
            e2: Stress::pascals(1.75e8),
            e3: Some(Stress::pascals(9.5e7)),
            g12: Stress::pascals(1.9e8),
            g13: Some(Stress::pascals(1.7e8)),
            g23: Some(Stress::pascals(5.0e7)),
            nu12: FiniteFactor::try_new(0.29).unwrap(),
            nu13: Some(FiniteFactor::try_new(0.27).unwrap()),
            nu23: Some(FiniteFactor::try_new(0.24).unwrap()),
            unit_weight: SpecificWeightNM3::new(1520.0),
            density: Some(DensityKgM3::new(155.0)),
            fiber_axis_convention: OrthotropicAxisConvention::LocalX,
            parallel_strength: Some(Stress::pascals(1.6e7)),
            perpendicular_strength: Some(Stress::pascals(1.2e6)),
            shear_strength: Some(Stress::pascals(2.5e6)),
            provenance: Some(InputProvenanceStatus::Measured),
            property_provenance: Some(cemp_structural::OrthotropicPropertyProvenance::uniform(
                InputProvenanceStatus::Measured,
            )),
            comment: None,
        });
    ext.surface_thicknesses.push(StructuralSurfaceThickness {
        id: 1,
        name: "Balsa_3mm".to_string(),
        thickness: LengthMeter::new(0.003),
        material: MaterialReference::Orthotropic(1),
        orthotropic_rotation_rad: Angle::radians(0.0),
        provenance: Some(InputProvenanceStatus::Measured),
        comment: None,
    });
    ext.surfaces.push(StructuralSurface {
        id: 1,
        name: "PortalShearWall".to_string(),
        surface_type: SurfaceStiffnessType::Standard,
        classification: StructuralSurfaceClassification::WallPanel,
        thickness_id: 1,
        boundary_node_ids: vec![1, 4, 3, 2],
        boundary_line_ids: vec![],
        openings: vec![],
        local_axes: StructuralSurfaceLocalAxes::default(),
        diaphragm_rigid_in_plane: false,
        planarity_tolerance_m: LengthMeter::new(1.0e-3),
        comment: None,
    });
    ext.semi_rigid_joints.push(StructuralSemiRigidJoint {
        id: 1,
        name: "ColumnTopJoint".to_string(),
        node_id: 2,
        connected_member_ids: vec![1],
        connected_surface_ids: vec![1],
        connection_kind: ConnectionModelKind::SemiRigid,
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(25.0)),
        rotation_y: RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(25.0)),
        rotation_z: RotationalDofBehavior::Fixed,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.nodal_masses.push(StructuralNodalMass {
        id: 1,
        name: "RoofMass_N2".to_string(),
        node_id: 2,
        mass_x: MassKg::new(0.25),
        mass_y: MassKg::new(0.25),
        mass_z: MassKg::new(0.25),
        inertia_xx_kg_m2: None,
        inertia_yy_kg_m2: None,
        inertia_zz_kg_m2: None,
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.load_to_mass_conversions.push(LoadToMassConversion {
        id: 1,
        name: "DL_to_Mass".to_string(),
        load_case_id: 1,
        factor: NonNegativeFactor::try_new(1.0).unwrap(),
        mass_directions: [true, true, true],
        comment: None,
    });
    ext.damping_definitions.push(StructuralDampingDefinition {
        id: 1,
        name: "Measured_2pct".to_string(),
        model: DampingModel::ConstantModalDamping {
            damping_ratio: DampingRatio::try_new(0.02).unwrap(),
        },
        provenance: InputProvenanceStatus::Measured,
        comment: None,
    });
    ext.modal_analysis_settings
        .push(StructuralModalAnalysisSettings {
            id: 1,
            name: "Modal_1".to_string(),
            mode_count: 1,
            mass_matrix_type: MassMatrixType::DiagonalLumped,
            eigen_solver: ModalEigenSolverMethod::Lanczos,
            neglect_masses_in_z: false,
            target_cumulative_mass_ratio: Some(NonNegativeFactor::try_new(0.90).unwrap()),
            comment: None,
        });
    let mut kyh1 = AccelerationTimeHistory::from_uniform_g0(
        1,
        "KYH1",
        TimeS::new(0.01),
        &[0.0, 0.25, -0.15, 0.0],
        InputProvenanceStatus::Measured,
        Some("DASK:KYH1".to_string()),
    )?;
    kyh1.source_kind = cemp_structural::AccelerogramSourceKind::OfficialRecord;
    ext.accelerograms.push(kyh1);
    ext.time_history_analysis_settings
        .push(StructuralTimeHistoryAnalysisSettings {
            id: 1,
            name: "TH_Newmark".to_string(),
            integration_scheme: TimeIntegrationScheme::NewmarkBeta {
                gamma: 0.5,
                beta: 0.25,
            },
            time_step: TimeS::new(0.005),
            duration: TimeS::new(0.03),
            output_interval_steps: 1,
            damping_id: 1,
            modal_analysis_setting_id: Some(1),
            comment: None,
        });
    ext.time_history_cases.push(StructuralTimeHistoryCase {
        id: 1,
        name: "TH-KYH1".to_string(),
        analysis_setting_id: 1,
        excitations: vec![TimeHistoryExcitation {
            accelerogram_id: 1,
            direction: ExcitationAxis::GlobalX,
            scale_factor: FiniteFactor::try_new(1.0).unwrap(),
            arrival_time_offset: TimeS::new(0.0),
        }],
        initial_load_case_id: Some(1),
        load_to_mass_conversion_ids: vec![1],
        comment: None,
    });

    ext.validate()?;
    let ext_hash = ext.canonical_sha256()?;
    let static_hash = static_results.canonical_sha256()?;

    let dyn_set = StructuralDynamicResultSet {
        schema_version: STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION.to_string(),
        source: static_results.result_set.source.clone(),
        modal_results: vec![StructuralModalResultSet {
            modal_setting_id: 1,
            total_participating_mass_x: Some(MassKg::new(0.25)),
            total_participating_mass_y: Some(MassKg::new(0.25)),
            total_participating_mass_z: Some(MassKg::new(0.25)),
            modes: vec![StructuralModalModeResult {
                modal_setting_id: 1,
                mode_number: 1,
                frequency: FrequencyHz::new(10.0),
                period: TimeS::new(0.1),
                angular_frequency: AngularFrequencyRadS::new(2.0 * std::f64::consts::PI * 10.0),
                effective_mass_factor_x: 0.94,
                effective_mass_factor_y: 0.92,
                effective_mass_factor_z: 0.10,
                cumulative_mass_factor_x: 0.94,
                cumulative_mass_factor_y: 0.92,
                cumulative_mass_factor_z: 0.10,
            }],
            mode_shapes: Vec::new(),
        }],
        time_history_results: vec![StructuralTimeHistoryResultSet {
            time_history_case_id: 1,
            nodal_peaks: vec![TimeHistoryPeakResponse {
                time_history_case_id: 1,
                node_id: 2,
                peak_time_u_x: TimeS::new(0.02),
                peak_time_u_y: TimeS::new(0.02),
                peak_time_u_z: TimeS::new(0.02),
                max_abs_displacement_x: LengthMeter::new(0.004),
                max_abs_displacement_y: LengthMeter::new(0.001),
                max_abs_displacement_z: LengthMeter::new(0.0002),
                max_abs_velocity_x: None,
                max_abs_velocity_y: None,
                max_abs_velocity_z: None,
                max_abs_acceleration_x: None,
                max_abs_acceleration_y: None,
                max_abs_acceleration_z: None,
                min_displacement_x: None,
                max_displacement_x: None,
                min_displacement_y: None,
                max_displacement_y: None,
                min_displacement_z: None,
                max_displacement_z: None,
            }],
            step_series: vec![],
        }],
        warnings: vec![],
    };
    let dyn_bundle = StructuralDynamicResultBundle::build_si(
        dyn_set.clone(),
        Some(project.id.clone()),
        Some(project.revision),
        Some(ext_hash.clone()),
    )?;

    fs::write(
        test_dir.join("cemp_project.json"),
        serde_json::to_string_pretty(&project)?,
    )?;
    fs::write(
        test_dir.join("extended_model.json"),
        serde_json::to_string_pretty(&ext)?,
    )?;
    fs::write(
        test_dir.join("results.json"),
        serde_json::to_string_pretty(&static_results)?,
    )?;
    fs::write(
        test_dir.join("dynamic_results.json"),
        serde_json::to_string_pretty(&dyn_bundle)?,
    )?;

    let mut manifest = ArtifactManifest::new(project.id.clone(), project.revision);
    manifest.add_artifact_from_file(
        &test_dir,
        "extended_model.json",
        ArtifactType::MetadataJson,
    )?;
    manifest.add_artifact_from_file(&test_dir, "results.json", ArtifactType::MetadataJson)?;
    manifest.add_artifact_from_file(
        &test_dir,
        "dynamic_results.json",
        ArtifactType::MetadataJson,
    )?;
    fs::write(
        test_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    let (server_transport, client_transport) = tokio::io::duplex(65_536);
    let server = CempServer::new(test_dir.clone());
    let server_handle = tokio::spawn(async move {
        let service = server.serve(server_transport).await?;
        service.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });
    let client = TestClientHandler.serve(client_transport).await?;

    let verify_params = StructuralVerifyParams {
        extended_model_file: Some("extended_model.json".to_string()),
        result_bundle_file: Some("results.json".to_string()),
        dynamic_result_bundle_file: Some("dynamic_results.json".to_string()),
        project_file: Some("cemp_project.json".to_string()),
        manifest_file: Some("manifest.json".to_string()),
        context: VerificationEvidenceContext {
            baseline_level: VerificationLevel::WorkflowVerified,
            reaction_convention: SupportReactionConvention::ActionOnSupport,
            solver_evidence: Some(SolverExecutionEvidence {
                solver_run_id: "rfem-m676-run".to_string(),
                application: "RFEM 6".to_string(),
                application_version: Some("6.16.0006".to_string()),
                lifecycle_state: SolverLifecycleState::Completed,
                is_fake_solver: false,
                has_results: true,
                solved_model_sha256: ext_hash.clone(),
                result_bundle_sha256: Some(static_hash),
                result_archive_path: Some("results.json".to_string()),
                manifest_integrity_valid: None,
                manifest_freshness_current: None,
                executed_at_utc: Some("2026-11-14T08:00:00Z".to_string()),
            }),
            ..Default::default()
        },
        ..Default::default()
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
    let tool_report: StructuralVerifyToolReport =
        serde_json::from_str(&res.content[0].as_text().unwrap().text)?;
    assert!(tool_report.report.promotion.promoted_to_engineering_checked);
    assert_eq!(
        tool_report.report.promotion.gate_status,
        GateStatus::Promoted
    );
    assert_eq!(tool_report.report.checks.len(), 15);
    assert_eq!(
        tool_report
            .report
            .checks
            .iter()
            .find(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS")
            .unwrap()
            .status,
        CheckStatus::Pass
    );

    // Check freshness against previous_report using extended SHA-256 directly
    let mut fresh_params = verify_params.clone();
    fresh_params.previous_report = Some(tool_report.report.clone());
    let fresh_report = run_structural_verification_workflow(&test_dir, &fresh_params)?;
    assert!(fresh_report.freshness_against_previous.unwrap().is_fresh);

    // Low cumulative modal mass participation (<90%) fails CHK-15 and blocks Level 7
    let mut low_mass_set = dyn_set;
    low_mass_set.modal_results[0].modes[0].cumulative_mass_factor_x = 0.65;
    low_mass_set.modal_results[0].modes[0].cumulative_mass_factor_y = 0.60;
    let bad_dyn = StructuralDynamicResultBundle::build_si(
        low_mass_set,
        Some(project.id.clone()),
        Some(project.revision),
        Some(ext_hash),
    )?;
    let mut blocked_params = verify_params;
    blocked_params.dynamic_result_bundle_file = None;
    blocked_params.dynamic_result_bundle = Some(bad_dyn);
    let blocked_report = run_structural_verification_workflow(&test_dir, &blocked_params)?;
    assert!(
        !blocked_report
            .report
            .promotion
            .promoted_to_engineering_checked
    );
    assert_eq!(
        blocked_report
            .report
            .checks
            .iter()
            .find(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS")
            .unwrap()
            .status,
        CheckStatus::Fail
    );

    let _ = client.cancel().await?;
    server_handle.await??;
    let _ = fs::remove_dir_all(&test_dir);
    Ok(())
}

#[tokio::test]
async fn test_mcp_m686_analysis_provenance_roundtrip_and_auto_manifest_binding(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use cemp_mcp::tools::{
        handle_rfem_analysis_provenance, LoadingFactorEntryDto, RfemAnalysisProvenanceAction,
        RfemAnalysisProvenanceParams,
    };
    use cemp_structural::{
        AnalysisLoadingFactor, AnalysisProvenanceEvidence, HumanEngineeringReview,
    };

    let test_dir = fresh_test_dir("m686_provenance");
    let project = Project::new("M686 Provenance Test", UnitSystemPreset::SiMKn);
    let model = synthetic_portal_model();
    let results = synthetic_portal_results(&project.id, project.revision);
    let model_sha = model.canonical_sha256()?;
    let result_sha = results.canonical_sha256()?;

    fs::write(
        test_dir.join("project.json"),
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

    let mut manifest = ArtifactManifest::new(&project.id, project.revision);
    manifest.add_artifact_from_file(&test_dir, "model.json", ArtifactType::MetadataJson)?;
    manifest.add_artifact_from_file(&test_dir, "results.json", ArtifactType::MetadataJson)?;
    fs::write(
        test_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    let initial_manifest_sha = manifest.canonical_manifest_sha256()?;

    // 1. Create sealed provenance record via cemp_rfem_analysis_provenance
    let mut loading_factors_dto = std::collections::BTreeMap::new();
    loading_factors_dto.insert(
        "CO1".to_string(),
        vec![
            LoadingFactorEntryDto {
                load_case_id: 1,
                factor: 1.35,
            },
            LoadingFactorEntryDto {
                load_case_id: 2,
                factor: 1.50,
            },
        ],
    );
    let mut result_units = std::collections::BTreeMap::new();
    result_units.insert("displacement".to_string(), "m".to_string());
    result_units.insert("force".to_string(), "N".to_string());
    result_units.insert("moment".to_string(), "N·m".to_string());

    let create_res = handle_rfem_analysis_provenance(
        &test_dir,
        &RfemAnalysisProvenanceParams {
            action: RfemAnalysisProvenanceAction::Create,
            project_file: Some("project.json".into()),
            manifest_file: Some("manifest.json".into()),
            record: None,
            record_file: None,
            output_file: Some("analysis_provenance.json".into()),
            analysis_id: Some("ana-m686-001".into()),
            project_id: None,
            manifest_sha256: None,
            solver_name: Some("Dlubal RFEM".into()),
            solver_version: Some("6.16.6.370".into()),
            api_version: Some("2.16.6.370".into()),
            model_name: Some("PORTAL_BENCHMARK_M66".into()),
            model_guid: Some("11111111-2222-3333-4444-555555555555".into()),
            model_revision: None,
            model_sha256: Some(model_sha.clone()),
            executed_at: Some("2026-11-14T16:10:00Z".into()),
            load_case_ids: vec![1, 2],
            load_combination_ids: vec![1],
            loading_factors: loading_factors_dto,
            analysis_type: Some("LINEAR_STATIC".into()),
            solver_status: Some("COMPLETED".into()),
            result_units: result_units.clone(),
            result_bundle_sha256: Some(result_sha.clone()),
            source: Some("rfem-6-live".into()),
            created_at: Some("2026-11-14T16:10:01Z".into()),
            solver_extensions: Default::default(),
            expected_model_sha256: None,
            expected_result_sha256: None,
        },
    )?;
    let sealed_record = create_res.record.expect("sealed record");
    assert_eq!(sealed_record.manifest_sha256, initial_manifest_sha);
    assert_eq!(sealed_record.model_revision, project.revision);

    // 2. Verify via cemp_structural_verify with auto-bound manifest_sha256 -> Level 7 Promoted
    let mut lf_ev = std::collections::BTreeMap::new();
    lf_ev.insert(
        "CO1".to_string(),
        vec![
            AnalysisLoadingFactor {
                load_case_id: 1,
                factor: 1.35,
            },
            AnalysisLoadingFactor {
                load_case_id: 2,
                factor: 1.50,
            },
        ],
    );
    let verify_params = StructuralVerifyParams {
        model_file: Some("model.json".into()),
        result_bundle_file: Some("results.json".into()),
        project_file: Some("project.json".into()),
        manifest_file: Some("manifest.json".into()),
        context: VerificationEvidenceContext {
            baseline_level: VerificationLevel::WorkflowVerified,
            reaction_convention: SupportReactionConvention::ActionOnSupport,
            solver_evidence: Some(SolverExecutionEvidence {
                solver_run_id: "run-m686-mcp".into(),
                application: "RFEM 6".into(),
                application_version: Some("6.16.6.370".into()),
                lifecycle_state: SolverLifecycleState::Completed,
                is_fake_solver: false,
                has_results: true,
                solved_model_sha256: model_sha.clone(),
                result_bundle_sha256: Some(result_sha.clone()),
                result_archive_path: Some("results.json".into()),
                manifest_integrity_valid: Some(true),
                manifest_freshness_current: Some(true),
                executed_at_utc: Some("2026-11-14T16:10:00Z".into()),
            }),
            human_review: Some(HumanEngineeringReview {
                reviewer_name: "M6.8.6 Reviewer".into(),
                reviewer_credential: Some("PE-999".into()),
                reviewed_at_utc: Some("2026-11-14T16:12:00Z".into()),
                reviewed_model_sha256: model_sha.clone(),
                reviewed_result_sha256: Some(result_sha.clone()),
                approved: true,
                notes: None,
            }),
            analysis_provenance: Some(AnalysisProvenanceEvidence {
                schema_version: sealed_record.schema_version.clone(),
                project_id: sealed_record.project_id.clone(),
                manifest_sha256: sealed_record.manifest_sha256.clone(),
                expected_manifest_sha256: None, // auto-bound by cemp_structural_verify!
                solver_name: sealed_record.solver_name.clone(),
                solver_version: sealed_record.solver_version.clone(),
                api_version: sealed_record.api_version.clone(),
                model_name: sealed_record.model_name.clone(),
                model_guid: sealed_record.model_guid.clone(),
                model_revision: sealed_record.model_revision,
                model_sha256: sealed_record.model_sha256.clone(),
                analysis_id: sealed_record.analysis_id.clone(),
                executed_at: sealed_record.executed_at.clone(),
                load_case_ids: sealed_record.load_case_ids.clone(),
                load_combination_ids: sealed_record.load_combination_ids.clone(),
                loading_factors: lf_ev,
                analysis_type: sealed_record.analysis_type.clone(),
                solver_status: sealed_record.solver_status.clone(),
                result_units,
                result_bundle_sha256: sealed_record.result_bundle_sha256.clone(),
                source: sealed_record.source.clone(),
                created_at: sealed_record.created_at.clone(),
                solver_extensions: sealed_record.solver_extensions.clone(),
                record_sha256: sealed_record.record_sha256.clone(),
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let ok_verify = run_structural_verification_workflow(&test_dir, &verify_params)?;
    assert!(
        ok_verify.report.promotion.promoted_to_engineering_checked,
        "blocking reasons: {:?}",
        ok_verify.report.promotion.blocking_reasons
    );

    // 3. Attach to manifest, verify, and confirm duplicate attach is rejected
    handle_rfem_analysis_provenance(
        &test_dir,
        &RfemAnalysisProvenanceParams {
            action: RfemAnalysisProvenanceAction::AttachToManifest,
            project_file: None,
            manifest_file: Some("manifest.json".into()),
            record: Some(sealed_record.clone()),
            record_file: None,
            output_file: None,
            analysis_id: None,
            project_id: None,
            manifest_sha256: None,
            solver_name: None,
            solver_version: None,
            api_version: None,
            model_name: None,
            model_guid: None,
            model_revision: None,
            model_sha256: None,
            executed_at: None,
            load_case_ids: vec![],
            load_combination_ids: vec![],
            loading_factors: Default::default(),
            analysis_type: None,
            solver_status: None,
            result_units: Default::default(),
            result_bundle_sha256: None,
            source: None,
            created_at: None,
            solver_extensions: Default::default(),
            expected_model_sha256: None,
            expected_result_sha256: None,
        },
    )?;

    let dup_err = handle_rfem_analysis_provenance(
        &test_dir,
        &RfemAnalysisProvenanceParams {
            action: RfemAnalysisProvenanceAction::AttachToManifest,
            project_file: None,
            manifest_file: Some("manifest.json".into()),
            record: Some(sealed_record),
            record_file: None,
            output_file: None,
            analysis_id: None,
            project_id: None,
            manifest_sha256: None,
            solver_name: None,
            solver_version: None,
            api_version: None,
            model_name: None,
            model_guid: None,
            model_revision: None,
            model_sha256: None,
            executed_at: None,
            load_case_ids: vec![],
            load_combination_ids: vec![],
            loading_factors: Default::default(),
            analysis_type: None,
            solver_status: None,
            result_units: Default::default(),
            result_bundle_sha256: None,
            source: None,
            created_at: None,
            solver_extensions: Default::default(),
            expected_model_sha256: None,
            expected_result_sha256: None,
        },
    )
    .expect_err("duplicate analysis_id must be rejected");
    assert!(
        dup_err.contains("duplicate")
            || dup_err.contains("Duplicate")
            || dup_err.contains("ana-m686-001")
    );

    // 4. Bump manifest project_revision and verify detect_stale catches the record
    let mut updated_manifest: ArtifactManifest =
        serde_json::from_str(&fs::read_to_string(test_dir.join("manifest.json"))?)?;
    updated_manifest.project_revision += 1;
    fs::write(
        test_dir.join("manifest.json"),
        serde_json::to_string_pretty(&updated_manifest)?,
    )?;

    let stale_res = handle_rfem_analysis_provenance(
        &test_dir,
        &RfemAnalysisProvenanceParams {
            action: RfemAnalysisProvenanceAction::DetectStale,
            project_file: None,
            manifest_file: Some("manifest.json".into()),
            record: None,
            record_file: None,
            output_file: None,
            analysis_id: None,
            project_id: None,
            manifest_sha256: None,
            solver_name: None,
            solver_version: None,
            api_version: None,
            model_name: None,
            model_guid: None,
            model_revision: None,
            model_sha256: None,
            executed_at: None,
            load_case_ids: vec![],
            load_combination_ids: vec![],
            loading_factors: Default::default(),
            analysis_type: None,
            solver_status: None,
            result_units: Default::default(),
            result_bundle_sha256: None,
            source: None,
            created_at: None,
            solver_extensions: Default::default(),
            expected_model_sha256: None,
            expected_result_sha256: None,
        },
    )?;
    assert_eq!(stale_res.stale_records.len(), 1);
    assert!(stale_res.stale_records[0].is_stale);

    let _ = fs::remove_dir_all(&test_dir);
    Ok(())
}
