//! End-to-End integration tests for M11 — Cross-Application Engineering Workflow.

use cemp_dxf::{
    apply_dxf_civil2d, compile_civil2d_workflow, preview_dxf_batch, query_dxf_entities,
    Civil2dAnalyticalSummary, Civil2dWorkflowRequest, DxfBatchPreviewRequest,
    DxfCivil2dApplyRequest, DxfDrawingUnits, DxfExportOptions, DxfPolylineEncoding,
    DxfQueryRequest, DxfWriter, PlanBeamSpec, PlanColumnSpec, PlanShearWallSpec, PlanSlabSpec,
    StructuralPlanElementsDraftRequest,
};
use cemp_excel::inspect_workbook;
use cemp_mcp::workflows::m11::{
    handle_m11_workflow_apply, handle_m11_workflow_preview, handle_m11_workflow_verify,
    M11ElementRole, M11ElementSpec, M11ScheduleSpec, M11SolverImportSpec, M11StorySpec,
    M11WorkflowApplyParams, M11WorkflowPreviewParams, M11WorkflowVerifyParams,
};
use cemp_mcp::CempServer;
use cemp_project::security::{set_test_approval_signing_key, write_file_atomically};
use cemp_project::{ArtifactManifest, Project, UnitSystemPreset};
use cemp_structural::{
    ExtendedStructuralModel, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultBundle, StructuralResultSet, StructuralResultSource, StructuralSupportReaction,
    STRUCTURAL_RESULTS_SCHEMA_VERSION,
};
use cemp_units::{AngleRad, ForceN, LengthMeter, MomentNm};
use rmcp::handler::server::tool::Parameters;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn init_test_key() {
    let _ = set_test_approval_signing_key(Some(vec![0x4b; 32]));
}

fn seed_source_plan_dxf(
    workspace: &Path,
    project: &Project,
    rel_path: &str,
) -> (String, Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let abs = workspace.join(rel_path);
    let mut buf = Vec::new();
    DxfWriter::write_to_writer(
        &cemp_geometry::GeometryModel::new(),
        &mut buf,
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .unwrap();
    write_file_atomically(&abs, &buf).unwrap();

    let req =
        Civil2dWorkflowRequest::StructuralPlanElementsDraft(StructuralPlanElementsDraftRequest {
            columns: vec![
                PlanColumnSpec {
                    id: "C1".to_string(),
                    center_m: [0.0, 0.0],
                    shape: Some("rect".to_string()),
                    width_m: Some(0.30),
                    depth_m: Some(0.30),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: Some("CEMP_COLUMNS".to_string()),
                },
                PlanColumnSpec {
                    id: "C2".to_string(),
                    center_m: [4.0, 0.0],
                    shape: Some("rect".to_string()),
                    width_m: Some(0.30),
                    depth_m: Some(0.30),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: Some("CEMP_COLUMNS".to_string()),
                },
            ],
            shear_walls: vec![PlanShearWallSpec {
                id: "W1".to_string(),
                start_m: [0.0, 4.0],
                end_m: [4.0, 4.0],
                thickness_m: 0.25,
                layer: Some("CEMP_WALLS".to_string()),
            }],
            beams: vec![PlanBeamSpec {
                id: "B1".to_string(),
                start_m: [0.0, 0.0],
                end_m: [4.0, 0.0],
                width_m: 0.25,
                height_cm: Some(50.0),
                layer: Some("CEMP_BEAMS".to_string()),
            }],
            slabs: vec![PlanSlabSpec {
                id: "S1".to_string(),
                boundary_m: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
                thickness_cm: Some(15.0),
                label_point_m: Some([2.0, 2.0]),
                layer: Some("CEMP_SLABS".to_string()),
            }],
            slab_openings: Vec::new(),
            trim_beams_at_supports: false,
            include_beam_centerlines: true,
            include_hatch: false,
            hatch_pattern: "ANSI31".to_string(),
            hatch_scale: 0.35,
            tag_text_height_m: 0.25,
        });
    let plan = compile_civil2d_workflow(&req).unwrap();
    let prev = preview_dxf_batch(
        &abs,
        &DxfBatchPreviewRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: Some(project.id.clone()),
            project_revision: Some(project.revision),
            chunk_size: None,
            operations: plan.dxf_operations(),
        },
    )
    .unwrap();
    let app = apply_dxf_civil2d(
        &abs,
        Some(workspace),
        &DxfCivil2dApplyRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: Some(project.id.clone()),
            project_revision: Some(project.revision),
            chunk_size: None,
            expected_source_fingerprint: prev.source_fingerprint,
            preview_token: prev.preview_token,
            approved: true,
            approval_reference: "SEED-SRC".to_string(),
            output_path: None,
            request: req,
        },
    )
    .unwrap();
    let dxf_sha = hex::encode(Sha256::digest(fs::read(&abs).unwrap()));
    let q = query_dxf_entities(
        &abs,
        &DxfQueryRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            limit: Some(500),
            ..Default::default()
        },
    )
    .unwrap();
    let handles_on_layer = |layer: &str| -> Vec<String> {
        q.entities
            .iter()
            .filter(|e| e.layer == layer)
            .filter_map(|e| e.handle.clone())
            .collect()
    };
    assert!(matches!(
        app.analytical_summary,
        Civil2dAnalyticalSummary::StructuralPlan { .. }
    ));
    (
        dxf_sha,
        handles_on_layer("CEMP_COLUMNS"),
        handles_on_layer("CEMP_WALLS"),
        handles_on_layer("CEMP_BEAMS"),
        handles_on_layer("CEMP_SLABS"),
    )
}

fn two_story_dask_style_elements(
    col_handles: &[String],
    wall_handles: &[String],
    beam_handles: &[String],
    slab_handles: &[String],
) -> (Vec<M11StorySpec>, Vec<M11ElementSpec>) {
    let stories = vec![
        M11StorySpec {
            story_level: 1,
            elevation_base_m: 0.0,
            elevation_top_m: 3.0,
        },
        M11StorySpec {
            story_level: 2,
            elevation_base_m: 3.0,
            elevation_top_m: 6.0,
        },
    ];
    let c1_h = col_handles.first().cloned();
    let c2_h = col_handles.get(1).or_else(|| col_handles.first()).cloned();
    let w1_h = wall_handles.first().cloned();
    let b1_h = beam_handles.first().cloned();
    let s1_h = slab_handles.first().cloned();

    let elements = vec![
        M11ElementSpec {
            canonical_id: "COL-A1-L1".into(),
            role: M11ElementRole::Column,
            story_level: 1,
            start_or_center_m: [0.0, 0.0],
            end_m: None,
            slab_boundary_m: None,
            width_m: 0.30,
            depth_or_thickness_m: 0.30,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_COLUMNS".into()),
            dxf_handle: c1_h.clone(),
            sap2000_object_name: Some("C_A1_L1".into()),
            rfem_object_id: Some(101),
            schedule_activity_id: Some("ACT-COL-A1-L1".into()),
            cost_account_id: Some("CA-L01".into()),
            planned_cost_amount: Some("1200.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "COL-B1-L1".into(),
            role: M11ElementRole::Column,
            story_level: 1,
            start_or_center_m: [4.0, 0.0],
            end_m: None,
            slab_boundary_m: None,
            width_m: 0.30,
            depth_or_thickness_m: 0.30,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_COLUMNS".into()),
            dxf_handle: c2_h.clone(),
            sap2000_object_name: Some("C_B1_L1".into()),
            rfem_object_id: Some(102),
            schedule_activity_id: Some("ACT-COL-B1-L1".into()),
            cost_account_id: Some("CA-L01".into()),
            planned_cost_amount: Some("1200.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "WALL-N1-L1".into(),
            role: M11ElementRole::ShearWall,
            story_level: 1,
            start_or_center_m: [0.0, 4.0],
            end_m: Some([4.0, 4.0]),
            slab_boundary_m: None,
            width_m: 4.0,
            depth_or_thickness_m: 0.25,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_WALLS".into()),
            dxf_handle: w1_h.clone(),
            sap2000_object_name: Some("W_N1_L1".into()),
            rfem_object_id: Some(201),
            schedule_activity_id: Some("ACT-WALL-N1-L1".into()),
            cost_account_id: Some("CA-L01".into()),
            planned_cost_amount: Some("3400.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "BEAM-1-L1".into(),
            role: M11ElementRole::Beam,
            story_level: 1,
            start_or_center_m: [0.0, 0.0],
            end_m: Some([4.0, 0.0]),
            slab_boundary_m: None,
            width_m: 0.25,
            depth_or_thickness_m: 0.50,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_BEAMS".into()),
            dxf_handle: b1_h,
            sap2000_object_name: Some("B_1_L1".into()),
            rfem_object_id: Some(301),
            schedule_activity_id: Some("ACT-BEAM-1-L1".into()),
            cost_account_id: Some("CA-L01".into()),
            planned_cost_amount: Some("950.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "SLAB-1-L1".into(),
            role: M11ElementRole::Slab,
            story_level: 1,
            start_or_center_m: [0.0, 0.0],
            end_m: None,
            slab_boundary_m: Some(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]),
            width_m: 4.0,
            depth_or_thickness_m: 0.15,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_SLABS".into()),
            dxf_handle: s1_h,
            sap2000_object_name: Some("S_1_L1".into()),
            rfem_object_id: Some(401),
            schedule_activity_id: Some("ACT-SLAB-1-L1".into()),
            cost_account_id: Some("CA-L01".into()),
            planned_cost_amount: Some("2800.00".into()),
            currency: Some("USD".into()),
        },
        // Story 2 continuous columns + shear wall directly above Story 1
        M11ElementSpec {
            canonical_id: "COL-A1-L2".into(),
            role: M11ElementRole::Column,
            story_level: 2,
            start_or_center_m: [0.0, 0.0],
            end_m: None,
            slab_boundary_m: None,
            width_m: 0.30,
            depth_or_thickness_m: 0.30,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_COLUMNS".into()),
            dxf_handle: c1_h,
            sap2000_object_name: Some("C_A1_L2".into()),
            rfem_object_id: Some(103),
            schedule_activity_id: Some("ACT-COL-A1-L2".into()),
            cost_account_id: Some("CA-L02".into()),
            planned_cost_amount: Some("1200.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "COL-B1-L2".into(),
            role: M11ElementRole::Column,
            story_level: 2,
            start_or_center_m: [4.0, 0.0],
            end_m: None,
            slab_boundary_m: None,
            width_m: 0.30,
            depth_or_thickness_m: 0.30,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_COLUMNS".into()),
            dxf_handle: c2_h,
            sap2000_object_name: Some("C_B1_L2".into()),
            rfem_object_id: Some(104),
            schedule_activity_id: Some("ACT-COL-B1-L2".into()),
            cost_account_id: Some("CA-L02".into()),
            planned_cost_amount: Some("1200.00".into()),
            currency: Some("USD".into()),
        },
        M11ElementSpec {
            canonical_id: "WALL-N1-L2".into(),
            role: M11ElementRole::ShearWall,
            story_level: 2,
            start_or_center_m: [0.0, 4.0],
            end_m: Some([4.0, 4.0]),
            slab_boundary_m: None,
            width_m: 4.0,
            depth_or_thickness_m: 0.25,
            elevation_base_m: None,
            elevation_top_m: None,
            dxf_layer: Some("CEMP_WALLS".into()),
            dxf_handle: w1_h,
            sap2000_object_name: Some("W_N1_L2".into()),
            rfem_object_id: Some(202),
            schedule_activity_id: Some("ACT-WALL-N1-L2".into()),
            cost_account_id: Some("CA-L02".into()),
            planned_cost_amount: Some("3400.00".into()),
            currency: Some("USD".into()),
        },
    ];
    (stories, elements)
}

fn compute_dead_wrench_on_model(model: &cemp_structural::StructuralModel) -> ([f64; 3], [f64; 3]) {
    let mut f = [0.0_f64; 3];
    let mut m = [0.0_f64; 3];
    let mut add_pf = |p: [f64; 3], v: [f64; 3]| {
        f[0] += v[0];
        f[1] += v[1];
        f[2] += v[2];
        m[0] += p[1] * v[2] - p[2] * v[1];
        m[1] += p[2] * v[0] - p[0] * v[2];
        m[2] += p[0] * v[1] - p[1] * v[0];
    };
    let lc = &model.load_cases[0];
    if lc.self_weight_active {
        for mem in &model.members {
            let line = model.lines.iter().find(|l| l.id == mem.line_id).unwrap();
            let sec = model
                .cross_sections
                .iter()
                .find(|s| s.id == mem.section_id)
                .unwrap();
            let mat = model
                .materials
                .iter()
                .find(|mt| mt.id == sec.material_id)
                .unwrap();
            let w_per_len = mat.unit_weight.value() * sec.area.value();
            for pair in line.node_ids.windows(2) {
                let a = model.nodes.iter().find(|n| n.id == pair[0]).unwrap();
                let b = model.nodes.iter().find(|n| n.id == pair[1]).unwrap();
                let seg = [
                    b.x.value() - a.x.value(),
                    b.y.value() - a.y.value(),
                    b.z.value() - a.z.value(),
                ];
                let len = (seg[0] * seg[0] + seg[1] * seg[1] + seg[2] * seg[2]).sqrt();
                let mid = [
                    0.5 * (a.x.value() + b.x.value()),
                    0.5 * (a.y.value() + b.y.value()),
                    0.5 * (a.z.value() + b.z.value()),
                ];
                add_pf(
                    mid,
                    [
                        w_per_len * len * lc.self_weight_factor[0].value(),
                        w_per_len * len * lc.self_weight_factor[1].value(),
                        w_per_len * len * lc.self_weight_factor[2].value(),
                    ],
                );
            }
        }
    }
    for nf in &model.nodal_forces {
        let n = model.nodes.iter().find(|nd| nd.id == nf.node_id).unwrap();
        add_pf(
            [n.x.value(), n.y.value(), n.z.value()],
            [nf.fx.value(), nf.fy.value(), nf.fz.value()],
        );
    }
    (f, m)
}

fn synthetic_solver_bundle(
    solver_ver: &str,
    model_sha256: &str,
    project: &Project,
    ext_model: Option<&ExtendedStructuralModel>,
) -> StructuralResultBundle {
    let (model_name, react_node_id, (f, m)) = if let Some(em) = ext_model {
        let sup_id = em.base.nodal_supports[0].node_ids[0];
        let sup_node = em.base.nodes.iter().find(|n| n.id == sup_id).unwrap();
        let (wf, wm) = compute_dead_wrench_on_model(&em.base);
        // Shift wrench to support node: M_at_sup = wm - p_sup x wf
        let px = sup_node.x.value();
        let py = sup_node.y.value();
        let pz = sup_node.z.value();
        let pure_m = [
            wm[0] - (py * wf[2] - pz * wf[1]),
            wm[1] - (pz * wf[0] - px * wf[2]),
            wm[2] - (px * wf[1] - py * wf[0]),
        ];
        (em.base.metadata.model_name.clone(), sup_id, (wf, pure_m))
    } else {
        (
            format!("{}-M11-Model", project.name),
            1,
            ([10_000.0, 0.0, -25_000.0], [0.0, 0.0, 0.0]),
        )
    };

    let result_set = StructuralResultSet {
        schema_version: STRUCTURAL_RESULTS_SCHEMA_VERSION.to_string(),
        source: StructuralResultSource {
            application: format!("{solver_ver} (synthetic)"),
            application_version: Some(solver_ver.to_string()),
            api_version: None,
            model_name,
            model_id: Some(model_sha256.to_string()),
            extraction_timestamp_utc: None,
        },
        nodal_displacements: vec![StructuralNodalDisplacement {
            loading: "DEAD".to_string(),
            node_id: react_node_id,
            u_x: LengthMeter::new(0.0),
            u_y: LengthMeter::new(0.0),
            u_z: LengthMeter::new(0.0),
            phi_x: AngleRad::new(0.0),
            phi_y: AngleRad::new(0.0),
            phi_z: AngleRad::new(0.0),
            coordinate_system: "Global".to_string(),
            tag: None,
        }],
        support_reactions: vec![
            StructuralSupportReaction {
                loading: "DEAD".to_string(),
                node_id: react_node_id,
                r_x: ForceN::new(f[0]),
                r_y: ForceN::new(f[1]),
                r_z: ForceN::new(f[2]),
                m_x: MomentNm::new(m[0]),
                m_y: MomentNm::new(m[1]),
                m_z: MomentNm::new(m[2]),
                coordinate_system: "Global".to_string(),
                tag: None,
            },
            StructuralSupportReaction {
                loading: "ULS-1.35G".to_string(),
                node_id: react_node_id,
                r_x: ForceN::new(1.35 * f[0]),
                r_y: ForceN::new(1.35 * f[1]),
                r_z: ForceN::new(1.35 * f[2]),
                m_x: MomentNm::new(1.35 * m[0]),
                m_y: MomentNm::new(1.35 * m[1]),
                m_z: MomentNm::new(1.35 * m[2]),
                coordinate_system: "Global".to_string(),
                tag: None,
            },
        ],
        member_internal_forces: vec![StructuralMemberInternalForce {
            loading: "DEAD".to_string(),
            member_id: 1,
            station_index: 0,
            location_x: LengthMeter::new(0.0),
            n: ForceN::new(-25_000.0),
            v_y: ForceN::new(0.0),
            v_z: ForceN::new(0.0),
            m_t: Some(MomentNm::new(0.0)),
            m_y: MomentNm::new(0.0),
            m_z: MomentNm::new(0.0),
            axes_system: "Local".to_string(),
            tag: None,
        }],
        surface_internal_forces: Vec::new(),
        loading_catalog: Vec::new(),
        unit_metadata: BTreeMap::new(),
        warnings: vec!["synthetic test solver bundle".to_string()],
    };
    StructuralResultBundle::build_si(result_set, Some(project.id.clone()), Some(project.revision))
        .unwrap()
}

#[test]
fn m11_autocad_dxf_sap2000_excel_and_rfem_primavera_e2e_chain() {
    init_test_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();
    let (project, _manifest) =
        Project::create_new_in_workspace(ws, "M11 E2E Tower", UnitSystemPreset::SiMKn).unwrap();

    let (dxf_sha, col_h, wall_h, beam_h, slab_h) =
        seed_source_plan_dxf(ws, &project, "source_plan.dxf");
    let (stories, elements) = two_story_dask_style_elements(&col_h, &wall_h, &beam_h, &slab_h);

    // 1. Seed preview to obtain exact deterministic structural_model_sha256
    let seed_params = M11WorkflowPreviewParams {
        project_id: Some(project.id.clone()),
        expected_project_revision: Some(project.revision),
        source_dxf_file: Some("source_plan.dxf".into()),
        expected_source_dxf_sha256: Some(dxf_sha.clone()),
        dxf_unit_override: Some("Meters".into()),
        source_structural_model_file: None,
        expected_structural_model_sha256: None,
        stories: stories.clone(),
        elements: elements.clone(),
        continuity_tolerance_m: Some(1e-3),
        require_dxf_source_match: true,
        solver_inputs: None,
        schedule_inputs: Some(M11ScheduleSpec {
            schedule_model_file: None,
            primavera_target_version: Some("P6R25_12".into()),
            xer_template_file: None,
            export_xer_file: Some("out/schedule.xer".into()),
            export_pmxml_file: Some("out/schedule_pmxml.xml".into()),
            default_currency: Some("USD".into()),
        }),
        output_structural_model_file: Some("out/structural_model.json".into()),
        output_drawing_dxf: Some("out/structural_plan_generated.dxf".into()),
        output_entity_map_file: Some("out/entity_map.json".into()),
        output_workbook_xlsx: Some("out/deliverable.xlsx".into()),
        output_schedule_model_file: Some("out/schedule_model.json".into()),
        output_verification_report_file: Some("out/verification_summary.json".into()),
        output_provenance_chain_file: Some("out/provenance_chain.json".into()),
        resume_or_reconcile: false,
    };
    let seed_prev = handle_m11_workflow_preview(ws, &seed_params).unwrap();
    assert!(seed_prev.continuity_verified);
    assert_eq!(
        seed_prev.source_dxf_sha256.as_deref(),
        Some(dxf_sha.as_str())
    );
    let _seed_app = handle_m11_workflow_apply(
        ws,
        &M11WorkflowApplyParams {
            plan: seed_params.clone(),
            approved: true,
            approval_token: seed_prev.approval_token.clone(),
            approval_reference: Some("SEED-STRUCTURAL".into()),
            simulate_interrupt_after_step: None,
        },
    )
    .unwrap();
    let ext_model: ExtendedStructuralModel =
        serde_json::from_str(&fs::read_to_string(ws.join("out/structural_model.json")).unwrap())
            .unwrap();

    // 2. Write SAP2000 .sdb + SAP2000 results + RFEM6 results bound to canonical structural model SHA-256
    write_file_atomically(&ws.join("solver/model.sdb"), b"SAP2000-SDB-REF-PAYLOAD").unwrap();
    let sap_bundle = synthetic_solver_bundle(
        "SAP2000 v26.2.0",
        &seed_prev.structural_model_sha256,
        &project,
        Some(&ext_model),
    );
    write_file_atomically(
        &ws.join("solver/sap2000_results.json"),
        serde_json::to_string_pretty(&sap_bundle)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let rfem_bundle = synthetic_solver_bundle(
        "RFEM 6.16",
        &seed_prev.structural_model_sha256,
        &project,
        Some(&ext_model),
    );
    write_file_atomically(
        &ws.join("solver/rfem6_results.json"),
        serde_json::to_string_pretty(&rfem_bundle)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();

    let mut full_params = seed_params;
    full_params.solver_inputs = Some(M11SolverImportSpec {
        sap2000_model_file: Some("solver/model.sdb".into()),
        sap2000_results_file: Some("solver/sap2000_results.json".into()),
        rfem_model_file: None,
        rfem_results_file: Some("solver/rfem6_results.json".into()),
        require_verified_solver_evidence: true,
    });

    let full_prev = handle_m11_workflow_preview(ws, &full_params).unwrap();
    assert_eq!(full_prev.solver_checks.len(), 2);
    assert_eq!(full_prev.schedule_activity_count, 8);
    assert_eq!(
        full_prev
            .total_cost_by_currency
            .get("USD")
            .map(String::as_str),
        Some("15350")
    );

    // 3. Apply M11 workflow end-to-end
    let apply_report = handle_m11_workflow_apply(
        ws,
        &M11WorkflowApplyParams {
            plan: full_params.clone(),
            approved: true,
            approval_token: full_prev.approval_token.clone(),
            approval_reference: Some("ENG-REVIEW-01".into()),
            simulate_interrupt_after_step: None,
        },
    )
    .unwrap();
    assert!(apply_report.manifest_all_valid);
    assert!(apply_report.continuity_verified);
    assert!(apply_report.drawing_dxf_file.is_some());
    assert!(apply_report.primavera_xer_file.is_some());
    assert!(apply_report.primavera_pmxml_file.is_some());

    // 4. Inspect generated Excel & DXF & Manifest independently
    let wb = inspect_workbook(ws.join("out/deliverable.xlsx")).unwrap();
    let names: Vec<_> = wb.worksheets.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["Quantities", "Solver_Verification", "Schedule_Cost"]
    );
    assert_eq!(wb.worksheets[0].row_count, 9); // header + 8 canonical elements
    assert_eq!(wb.worksheets[1].row_count, 3); // header + SAP2000 + RFEM6
    assert_eq!(wb.worksheets[2].row_count, 9); // header + 8 schedule activities

    let out_dxf_q = query_dxf_entities(
        ws.join("out/structural_plan_generated.dxf"),
        &DxfQueryRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            limit: Some(500),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!out_dxf_q.entities.is_empty());

    let manifest = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    assert!(manifest.verify_on_disk(ws).is_all_valid);

    // 5. Read-only cross-app verification passes
    let verify = handle_m11_workflow_verify(
        ws,
        &M11WorkflowVerifyParams {
            project_id: Some(project.id.clone()),
            expected_project_revision: Some(project.revision),
            source_dxf_file: Some("source_plan.dxf".into()),
            structural_model_file: "out/structural_model.json".into(),
            drawing_dxf_file: Some("out/structural_plan_generated.dxf".into()),
            entity_map_file: "out/entity_map.json".into(),
            workbook_xlsx_file: "out/deliverable.xlsx".into(),
            schedule_model_file: "out/schedule_model.json".into(),
            primavera_xer_file: Some("out/schedule.xer".into()),
            primavera_pmxml_file: Some("out/schedule_pmxml.xml".into()),
            sap2000_model_file: Some("solver/model.sdb".into()),
            sap2000_results_file: Some("solver/sap2000_results.json".into()),
            rfem_results_file: Some("solver/rfem6_results.json".into()),
            provenance_chain_file: "out/provenance_chain.json".into(),
            strict_manifest_check: true,
        },
    )
    .unwrap();
    assert!(verify.all_valid, "verify failures: {:?}", verify.failures);
    assert!(verify.provenance_chain_valid);
}

#[test]
fn m11_rejects_discontinuous_elements_and_missing_dxf_mappings() {
    init_test_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();
    let (project, _) =
        Project::create_new_in_workspace(ws, "M11 Negatives", UnitSystemPreset::SiMKn).unwrap();
    let (_dxf_sha, col_h, wall_h, beam_h, slab_h) =
        seed_source_plan_dxf(ws, &project, "source_plan.dxf");
    let (stories, mut elements) = two_story_dask_style_elements(&col_h, &wall_h, &beam_h, &slab_h);

    // Offset Story 2 column beyond tolerance -> must fail with DISCONTINUOUS_COLUMN
    elements[5].start_or_center_m = [0.25, 0.0];
    let err = handle_m11_workflow_preview(
        ws,
        &M11WorkflowPreviewParams {
            project_id: Some(project.id.clone()),
            expected_project_revision: Some(project.revision),
            source_dxf_file: Some("source_plan.dxf".into()),
            expected_source_dxf_sha256: None,
            dxf_unit_override: Some("Meters".into()),
            source_structural_model_file: None,
            expected_structural_model_sha256: None,
            stories: stories.clone(),
            elements: elements.clone(),
            continuity_tolerance_m: Some(1e-3),
            require_dxf_source_match: true,
            solver_inputs: None,
            schedule_inputs: None,
            output_structural_model_file: None,
            output_drawing_dxf: None,
            output_entity_map_file: None,
            output_workbook_xlsx: None,
            output_schedule_model_file: None,
            output_verification_report_file: None,
            output_provenance_chain_file: None,
            resume_or_reconcile: false,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "DISCONTINUOUS_COLUMN");

    // Restore column, shift shear wall -> DISCONTINUOUS_SHEAR_WALL
    elements[5].start_or_center_m = [0.0, 0.0];
    elements[7].start_or_center_m = [0.0, 3.0];
    let err_wall = handle_m11_workflow_preview(
        ws,
        &M11WorkflowPreviewParams {
            project_id: Some(project.id.clone()),
            expected_project_revision: Some(project.revision),
            source_dxf_file: Some("source_plan.dxf".into()),
            expected_source_dxf_sha256: None,
            dxf_unit_override: Some("Meters".into()),
            source_structural_model_file: None,
            expected_structural_model_sha256: None,
            stories: stories.clone(),
            elements: elements.clone(),
            continuity_tolerance_m: Some(1e-3),
            require_dxf_source_match: true,
            solver_inputs: None,
            schedule_inputs: None,
            output_structural_model_file: None,
            output_drawing_dxf: None,
            output_entity_map_file: None,
            output_workbook_xlsx: None,
            output_schedule_model_file: None,
            output_verification_report_file: None,
            output_provenance_chain_file: None,
            resume_or_reconcile: false,
        },
    )
    .unwrap_err();
    assert_eq!(err_wall.code(), "DISCONTINUOUS_SHEAR_WALL");

    // Restore shear wall, supply missing DXF handle -> MISSING_MAPPED_ELEMENT
    elements[7].start_or_center_m = [0.0, 4.0];
    elements[0].dxf_handle = Some("DEADBEAF99".into());
    let err_missing = handle_m11_workflow_preview(
        ws,
        &M11WorkflowPreviewParams {
            project_id: Some(project.id),
            expected_project_revision: Some(project.revision),
            source_dxf_file: Some("source_plan.dxf".into()),
            expected_source_dxf_sha256: None,
            dxf_unit_override: Some("Meters".into()),
            source_structural_model_file: None,
            expected_structural_model_sha256: None,
            stories,
            elements,
            continuity_tolerance_m: Some(1e-3),
            require_dxf_source_match: true,
            solver_inputs: None,
            schedule_inputs: None,
            output_structural_model_file: None,
            output_drawing_dxf: None,
            output_entity_map_file: None,
            output_workbook_xlsx: None,
            output_schedule_model_file: None,
            output_verification_report_file: None,
            output_provenance_chain_file: None,
            resume_or_reconcile: false,
        },
    )
    .unwrap_err();
    assert_eq!(err_missing.code(), "MISSING_MAPPED_ELEMENT");
}

#[test]
fn m11_rejects_stale_inputs_revision_drift_and_recovers_interrupted_run() {
    init_test_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();
    let (mut project, _) =
        Project::create_new_in_workspace(ws, "M11 Recovery", UnitSystemPreset::SiMKn).unwrap();
    let (_dxf_sha, col_h, wall_h, beam_h, slab_h) =
        seed_source_plan_dxf(ws, &project, "source_plan.dxf");
    let (stories, elements) = two_story_dask_style_elements(&col_h, &wall_h, &beam_h, &slab_h);

    let params = M11WorkflowPreviewParams {
        project_id: Some(project.id.clone()),
        expected_project_revision: Some(project.revision),
        source_dxf_file: Some("source_plan.dxf".into()),
        expected_source_dxf_sha256: None,
        dxf_unit_override: Some("Meters".into()),
        source_structural_model_file: None,
        expected_structural_model_sha256: None,
        stories,
        elements,
        continuity_tolerance_m: Some(1e-3),
        require_dxf_source_match: true,
        solver_inputs: None,
        schedule_inputs: None,
        output_structural_model_file: Some("out/structural_model.json".into()),
        output_drawing_dxf: None,
        output_entity_map_file: Some("out/entity_map.json".into()),
        output_workbook_xlsx: Some("out/deliverable.xlsx".into()),
        output_schedule_model_file: Some("out/schedule.json".into()),
        output_verification_report_file: Some("out/verify.json".into()),
        output_provenance_chain_file: Some("out/prov.json".into()),
        resume_or_reconcile: false,
    };
    let prev = handle_m11_workflow_preview(ws, &params).unwrap();

    // 1. Stale solver results rejected
    let stale_bundle = synthetic_solver_bundle("SAP2000 v26.2.0", &"0".repeat(64), &project, None);
    write_file_atomically(
        &ws.join("stale_solver.json"),
        serde_json::to_string_pretty(&stale_bundle)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let mut bad_solver_params = params.clone();
    bad_solver_params.solver_inputs = Some(M11SolverImportSpec {
        sap2000_model_file: None,
        sap2000_results_file: Some("stale_solver.json".into()),
        rfem_model_file: None,
        rfem_results_file: None,
        require_verified_solver_evidence: true,
    });
    assert_eq!(
        handle_m11_workflow_preview(ws, &bad_solver_params)
            .unwrap_err()
            .code(),
        "STALE_SOLVER_RESULTS"
    );

    // 2. Simulated interrupted apply persists PartialFailure & blocks normal preview/verify until reconciled
    let err_int = handle_m11_workflow_apply(
        ws,
        &M11WorkflowApplyParams {
            plan: params.clone(),
            approved: true,
            approval_token: prev.approval_token.clone(),
            approval_reference: None,
            simulate_interrupt_after_step: Some("write_entity_map".into()),
        },
    )
    .unwrap_err();
    assert_eq!(err_int.code(), "WORKFLOW_INTERRUPTED");

    assert_eq!(
        handle_m11_workflow_preview(ws, &params).unwrap_err().code(),
        "PARTIAL_FAILURE_RECONCILE_REQUIRED"
    );
    assert_eq!(
        handle_m11_workflow_verify(
            ws,
            &M11WorkflowVerifyParams {
                project_id: None,
                expected_project_revision: None,
                source_dxf_file: None,
                structural_model_file: "out/structural_model.json".into(),
                drawing_dxf_file: None,
                entity_map_file: "out/entity_map.json".into(),
                workbook_xlsx_file: "out/deliverable.xlsx".into(),
                schedule_model_file: "out/schedule.json".into(),
                primavera_xer_file: None,
                primavera_pmxml_file: None,
                sap2000_model_file: None,
                sap2000_results_file: None,
                rfem_results_file: None,
                provenance_chain_file: "out/prov.json".into(),
                strict_manifest_check: true,
            }
        )
        .unwrap_err()
        .code(),
        "PARTIAL_FAILURE_PRESENT"
    );

    // 3. Reconcile / retry with resume_or_reconcile=true recovers cleanly
    let mut resume_params = params.clone();
    resume_params.resume_or_reconcile = true;
    let resume_prev = handle_m11_workflow_preview(ws, &resume_params).unwrap();
    assert!(resume_prev.prior_partial_state.is_some());

    // Bump project revision -> stale token bound to rev 1 must be rejected!
    project.bump_revision();
    project.save_to_file(&ws.join("cemp_project.json")).unwrap();
    let mut man = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    man.project_revision = project.revision;
    man.save_atomically(&ws.join("manifest.json")).unwrap();

    resume_params.expected_project_revision = Some(project.revision);
    let stale_rev_err = handle_m11_workflow_apply(
        ws,
        &M11WorkflowApplyParams {
            plan: resume_params.clone(),
            approved: true,
            approval_token: resume_prev.approval_token,
            approval_reference: None,
            simulate_interrupt_after_step: None,
        },
    )
    .unwrap_err();
    assert_eq!(stale_rev_err.code(), "INVALID_OR_STALE_APPROVAL_TOKEN");

    // Re-preview at revision 2 & finish recovery
    let rev2_prev = handle_m11_workflow_preview(ws, &resume_params).unwrap();
    let recovered = handle_m11_workflow_apply(
        ws,
        &M11WorkflowApplyParams {
            plan: resume_params,
            approved: true,
            approval_token: rev2_prev.approval_token,
            approval_reference: Some("RECOVERED-R2".into()),
            simulate_interrupt_after_step: None,
        },
    )
    .unwrap();
    assert!(recovered.manifest_all_valid);
    assert_eq!(recovered.project_revision, 2);
}

#[tokio::test]
async fn m11_mcp_tool_handlers_execute_cleanly() {
    init_test_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();
    let (project, _) =
        Project::create_new_in_workspace(ws, "M11 MCP", UnitSystemPreset::SiMKn).unwrap();
    let (_sha, col_h, wall_h, beam_h, slab_h) =
        seed_source_plan_dxf(ws, &project, "source_plan.dxf");
    let (stories, elements) = two_story_dask_style_elements(&col_h, &wall_h, &beam_h, &slab_h);

    let server = CempServer::new(ws.to_path_buf());
    let prev_params = M11WorkflowPreviewParams {
        project_id: Some(project.id.clone()),
        expected_project_revision: Some(project.revision),
        source_dxf_file: Some("source_plan.dxf".into()),
        expected_source_dxf_sha256: None,
        dxf_unit_override: Some("Meters".into()),
        source_structural_model_file: None,
        expected_structural_model_sha256: None,
        stories,
        elements,
        continuity_tolerance_m: Some(1e-3),
        require_dxf_source_match: true,
        solver_inputs: None,
        schedule_inputs: None,
        output_structural_model_file: Some("out/structural.json".into()),
        output_drawing_dxf: Some("out/out.dxf".into()),
        output_entity_map_file: Some("out/map.json".into()),
        output_workbook_xlsx: Some("out/wb.xlsx".into()),
        output_schedule_model_file: Some("out/sched.json".into()),
        output_verification_report_file: Some("out/ver.json".into()),
        output_provenance_chain_file: Some("out/prov.json".into()),
        resume_or_reconcile: false,
    };

    let prev_res = server
        .cemp_m11_workflow_preview(Parameters(prev_params.clone()))
        .await
        .unwrap();
    assert_ne!(prev_res.is_error, Some(true));
    let prev_json: serde_json::Value =
        serde_json::from_str(prev_res.content[0].as_text().unwrap().text.as_str()).unwrap();
    let tok = prev_json["approval_token"].as_str().unwrap().to_string();

    let app_res = server
        .cemp_m11_workflow_apply(Parameters(M11WorkflowApplyParams {
            plan: prev_params,
            approved: true,
            approval_token: tok,
            approval_reference: Some("MCP-E2E".into()),
            simulate_interrupt_after_step: None,
        }))
        .await
        .unwrap();
    assert_ne!(app_res.is_error, Some(true));

    let ver_res = server
        .cemp_m11_workflow_verify(Parameters(M11WorkflowVerifyParams {
            project_id: Some(project.id),
            expected_project_revision: Some(project.revision),
            source_dxf_file: Some("source_plan.dxf".into()),
            structural_model_file: "out/structural.json".into(),
            drawing_dxf_file: Some("out/out.dxf".into()),
            entity_map_file: "out/map.json".into(),
            workbook_xlsx_file: "out/wb.xlsx".into(),
            schedule_model_file: "out/sched.json".into(),
            primavera_xer_file: None,
            primavera_pmxml_file: None,
            sap2000_model_file: None,
            sap2000_results_file: None,
            rfem_results_file: None,
            provenance_chain_file: "out/prov.json".into(),
            strict_manifest_check: true,
        }))
        .await
        .unwrap();
    assert_ne!(ver_res.is_error, Some(true));
    let ver_json: serde_json::Value =
        serde_json::from_str(ver_res.content[0].as_text().unwrap().text.as_str()).unwrap();
    assert_eq!(ver_json["all_valid"], json!(true));
}
