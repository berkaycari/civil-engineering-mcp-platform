use cemp_adapter_api::VerificationLevel;
use cemp_dask::{
    parse_and_convert_dask_to_extended_str, verify_and_register_dask_workflow_artifacts,
    verify_dask_cross_artifact_provenance, verify_dask_extended_workflow, DaskAccelerogramInput,
    DaskEntityKind, DaskExtendedConversionOptions, DaskJointStiffnessOverride,
    DaskOrthotropicMaterialOverride, DaskWorkflowArtifactPaths,
};
use cemp_project::manifest::ArtifactManifest;
use cemp_project::{Project, UnitSystemPreset};
use cemp_structural::results::{
    StructuralLoadingMetadata, StructuralMemberInternalForce, StructuralNodalDisplacement,
    StructuralResultSource, StructuralSupportReaction,
};
use cemp_structural::{
    AccelerationUnitTag, CheckStatus, ExcitationAxis, GateStatus, InputProvenanceStatus,
    SolverExecutionEvidence, SolverLifecycleState, StructuralDynamicResultBundle,
    StructuralDynamicResultSet, StructuralModalModeResult, StructuralModalResultSet,
    StructuralModel, StructuralResultBundle, StructuralResultSet, StructuralTimeHistoryResultSet,
    SupportReactionConvention, TimeHistoryPeakResponse, VerificationEvidenceContext,
    STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION,
};
use cemp_units::{Angle, AngularFrequencyRadS, Force, FrequencyHz, Length, MassKg, Moment, TimeS};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn calibrated_dask_1_3_json(wall_approved: bool) -> String {
    let approval = if wall_approved {
        json!({"status": "approved", "recordId": "REC-TEST"})
    } else {
        json!(null)
    };
    let continuity = if wall_approved {
        "tested-splice-continuity"
    } else {
        "geometric-only"
    };
    json!({
        "schemaVersion": "1.3.0",
        "version": "1",
        "projectId": "DASK-E2E-SYNTH",
        "alternativeId": "ALT-A",
        "scenarioId": "R04-E2E",
        "track": "structural",
        "scope": "Synthetic M6.7.6 end-to-end calibrated tower fixture",
        "units": { "length": "mm", "mass": "g", "angle": "deg" },
        "coordinates": {
            "handedness": "right",
            "vertical": "+Z",
            "origin": [0, 0, 0],
            "datum": "table-top"
        },
        "provenance": {
            "adapter": "unit-test",
            "source": "synthetic-e2e-fixture",
            "date": "2026-11-14",
            "limitations": []
        },
        "levels": [
            { "id": "L0", "index": 0, "name": "Base", "zMm": 0, "axisZMm": 0 },
            { "id": "L1", "index": 1, "name": "Level 1", "zMm": 100, "axisZMm": 100 }
        ],
        "nodes": [
            { "id": "N00", "position": [0, 0, 0] },
            { "id": "N10", "position": [100, 0, 0] },
            { "id": "N11", "position": [100, 100, 0] },
            { "id": "N01", "position": [0, 100, 0] },
            { "id": "T00", "position": [0, 0, 100] },
            { "id": "T10", "position": [100, 0, 100] },
            { "id": "T11", "position": [100, 100, 100] },
            { "id": "T01", "position": [0, 100, 100] },
            { "id": "O1", "position": [30, 30, 100] },
            { "id": "O2", "position": [70, 30, 100] },
            { "id": "O3", "position": [70, 70, 100] },
            { "id": "O4", "position": [30, 70, 100] }
        ],
        "sections": [
            { "id": "S6", "shape": "rectangle", "breadthMm": 6, "depthMm": 6, "material": "balsa" }
        ],
        "columnLines": [
            { "id": "CL-00", "tower": "A", "partIds": ["C01"] },
            { "id": "CL-10", "tower": "A", "partIds": ["C02"] },
            { "id": "CL-11", "tower": "A", "partIds": ["C03"] },
            { "id": "CL-01", "tower": "A", "partIds": ["C04"] }
        ],
        "parts": [
            {
                "id": "C01",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-00",
                "levelRange": [0, 1],
                "nodeA": "N00",
                "nodeB": "T00",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "C02",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-10",
                "levelRange": [0, 1],
                "nodeA": "N10",
                "nodeB": "T10",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "C03",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-11",
                "levelRange": [0, 1],
                "nodeA": "N11",
                "nodeB": "T11",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "C04",
                "kind": "rod",
                "role": "column",
                "tower": "A",
                "columnLineId": "CL-01",
                "levelRange": [0, 1],
                "nodeA": "N01",
                "nodeB": "T01",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "BASE-SILL",
                "kind": "rod",
                "role": "beam",
                "tower": "A",
                "levelRange": [0, 0],
                "nodeA": "N00",
                "nodeB": "N10",
                "sectionId": "S6",
                "sectionRotationDeg": 0,
                "cutLengthMm": 100,
                "stockId": "STK-ROD",
                "mass": { "lowG": 0.6, "highG": 0.6, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "WALL-W1",
                "kind": "panel",
                "role": "wall",
                "tower": "A",
                "levelRange": [0, 1],
                "polygonNodeIds": ["N00", "N10", "T10", "T00"],
                "thicknessMm": 3,
                "localAxes": { "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] },
                "grainDirection": [0, 0, 1],
                "endMemberIds": ["C01", "C02"],
                "connectionEdges": [{ "edgeIndex": 0, "jointId": "J-BASE" }],
                "stockId": "STK-SHEET",
                "mass": { "lowG": 4.5, "highG": 4.5, "basis": "measured", "recordId": "REC-MASS" }
            },
            {
                "id": "GUSSET-G1",
                "kind": "panel",
                "role": "gusset",
                "tower": "A",
                "levelRange": [1, 1],
                "polygonNodeIds": ["N00", "N10", "T00"],
                "thicknessMm": 3,
                "localAxes": { "u": [1, 0, 0], "v": [0, 0, 1], "n": [0, -1, 0] },
                "grainDirection": [1, 0, 0],
                "endMemberIds": ["C01"],
                "connectionEdges": [],
                "stockId": "STK-SHEET",
                "mass": { "lowG": 1.0, "highG": 1.0, "basis": "measured", "recordId": "REC-MASS" },
                "jointId": "J-TOP",
                "side": "positive"
            }
        ],
        "joints": [
            {
                "id": "J-BASE",
                "kind": "panel-edge",
                "nodeIds": ["N00"],
                "partIds": ["C01", "WALL-W1"],
                "behaviorRecordIds": ["REC-JOINT"],
                "adhesiveMass": { "lowG": 0.2, "highG": 0.2, "basis": "measured", "recordId": "REC-MASS" },
                "detail": "Column-to-panel edge splice"
            },
            {
                "id": "J-TOP",
                "kind": "column-splice",
                "nodeIds": ["T00"],
                "partIds": ["C01", "GUSSET-G1"],
                "behaviorRecordIds": ["REC-JOINT"],
                "adhesiveMass": { "lowG": 0.2, "highG": 0.2, "basis": "measured", "recordId": "REC-MASS" },
                "detail": "Top gusset connection"
            }
        ],
        "stocks": [
            {
                "id": "STK-ROD",
                "kind": "rod",
                "lengthMm": 1000,
                "widthMm": 6,
                "thicknessMm": 6,
                "mass": { "lowG": 5.0, "highG": 7.0, "basis": "estimated", "recordId": "REC-MASS" }
            },
            {
                "id": "STK-SHEET",
                "kind": "sheet",
                "lengthMm": 1000,
                "widthMm": 100,
                "thicknessMm": 3,
                "mass": { "lowG": 40.0, "highG": 50.0, "basis": "estimated", "recordId": "REC-MASS" }
            }
        ],
        "inputRecords": [
            {
                "id": "REC-MASS",
                "kind": "measurement",
                "source": "Precision scale log",
                "date": "2026-11-14",
                "unit": "g",
                "value": 6.0,
                "basis": "measured"
            },
            {
                "id": "REC-JOINT",
                "kind": "measurement",
                "source": "Coupon joint test",
                "date": "2026-11-14",
                "unit": "N*m/rad",
                "value": 32.5,
                "basis": "measured"
            }
        ],
        "analysisSegments": [],
        "wallAssemblies": [
            {
                "id": "WA-1",
                "tower": "A",
                "partIds": ["WALL-W1"],
                "spliceJointIds": ["J-BASE"],
                "continuityBasis": continuity,
                "jointApproval": approval
            }
        ],
        "floorPlates": [
            {
                "id": "FP-L1",
                "levelId": "L1",
                "role": "tower",
                "groupId": "A",
                "polygonNodeIds": ["T00", "T10", "T11", "T01"],
                "boundaryMemberIds": ["C01", "C02", "C03", "C04"],
                "boundaryBasis": "outer-face",
                "checks": {}
            }
        ],
        "geometryDetails": {
            "coverage": { "roof": "complete" },
            "hardware": [
                {
                    "id": "ROOF-WEIGHT",
                    "massAttachmentFractions": { "T00": 0.5, "T11": 0.5 },
                    "role": "weight-rod",
                    "tower": "A",
                    "levelId": "L1",
                    "center": [50, 50, 100],
                    "sizeMm": [80, 10, 10],
                    "axes": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
                }
            ],
            "bridges": [],
            "openings": [
                {
                    "id": "OP-HOLE-L1",
                    "floorPlateId": "FP-L1",
                    "a": [30, 30, 100],
                    "b": [70, 30, 100],
                    "heightMm": 40
                }
            ]
        }
    })
    .to_string()
}

fn calibrated_options() -> DaskExtendedConversionOptions {
    let mut orthos = BTreeMap::new();
    orthos.insert(
        "balsa".to_string(),
        DaskOrthotropicMaterialOverride {
            e1_pa: 3.5e9,
            e2_pa: 1.75e8,
            e3_pa: Some(9.5e7),
            g12_pa: 1.9e8,
            g13_pa: Some(1.7e8),
            g23_pa: Some(5.0e7),
            nu12: 0.29,
            nu13: Some(0.27),
            nu23: Some(0.24),
            density_kg_m3: 155.0,
            parallel_strength_pa: Some(1.6e7),
            perpendicular_strength_pa: Some(1.2e6),
            shear_strength_pa: Some(2.5e6),
            provenance: InputProvenanceStatus::Measured,
            property_provenance: None,
            source_reference: Some("coupon-lab:BALSA-2026".into()),
        },
    );

    let mut joint_ov = BTreeMap::new();
    joint_ov.insert(
        "J-BASE".to_string(),
        DaskJointStiffnessOverride {
            rotational_stiffness_nm_rad: 32.5,
            axial_translational_stiffness_n_m: Some(1.2e5),
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("coupon-lab:JOINT-BASE".into()),
        },
    );
    joint_ov.insert(
        "J-TOP".to_string(),
        DaskJointStiffnessOverride {
            rotational_stiffness_nm_rad: 28.0,
            axial_translational_stiffness_n_m: None,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("coupon-lab:JOINT-TOP".into()),
        },
    );

    let mut hw_mass = BTreeMap::new();
    hw_mass.insert(
        "ROOF-WEIGHT".to_string(),
        (0.250, InputProvenanceStatus::Measured),
    );

    let mut floor_mass = BTreeMap::new();
    floor_mass.insert(
        "FP-L1".to_string(),
        (0.005, InputProvenanceStatus::Measured),
    );

    let mut coplanar_openings = BTreeMap::new();
    coplanar_openings.insert(
        "OP-HOLE-L1".to_string(),
        vec![
            "O1".to_string(),
            "O2".to_string(),
            "O3".to_string(),
            "O4".to_string(),
        ],
    );

    DaskExtendedConversionOptions {
        orthotropic_materials: orthos,
        floor_plate_thickness_m: Some(0.003),
        floor_plate_thickness_provenance: InputProvenanceStatus::Measured,
        part_mass_overrides_kg: floor_mass,
        hardware_mass_overrides_kg: hw_mass,
        joint_stiffness_overrides: joint_ov,
        damping_ratio: 0.02,
        damping_provenance: InputProvenanceStatus::Measured,
        integration_time_step_s: 0.005,
        kyh1: Some(DaskAccelerogramInput {
            name: "KYH1".into(),
            dt_s: 0.01,
            values: vec![0.0, 0.15, 0.42, -0.31, 0.08, 0.0],
            unit: AccelerationUnitTag::StandardGravityG,
            direction: ExcitationAxis::GlobalX,
            scale_factor: 1.0,
            source_kind: cemp_structural::AccelerogramSourceKind::OfficialRecord,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("DASK-2026:KYH1.txt".into()),
        }),
        kyh2: Some(DaskAccelerogramInput {
            name: "KYH2".into(),
            dt_s: 0.01,
            values: vec![0.0, -0.12, 0.35, 0.22, -0.05, 0.0],
            unit: AccelerationUnitTag::StandardGravityG,
            direction: ExcitationAxis::GlobalY,
            scale_factor: 1.0,
            source_kind: cemp_structural::AccelerogramSourceKind::OfficialRecord,
            provenance: InputProvenanceStatus::Measured,
            source_reference: Some("DASK-2026:KYH2.txt".into()),
        }),
        coplanar_opening_polygons: coplanar_openings,
        ..DaskExtendedConversionOptions::default()
    }
}

fn self_weight_wrench(model: &StructuralModel) -> ([f64; 3], [f64; 3]) {
    let lc = &model.load_cases[0];
    let node_map: BTreeMap<u32, _> = model.nodes.iter().map(|n| (n.id, n)).collect();
    let line_map: BTreeMap<u32, _> = model.lines.iter().map(|l| (l.id, l)).collect();
    let mat_map: BTreeMap<u32, _> = model.materials.iter().map(|m| (m.id, m)).collect();
    let sec_map: BTreeMap<u32, _> = model.cross_sections.iter().map(|s| (s.id, s)).collect();

    let mut total_f = [0.0_f64; 3];
    let mut total_m = [0.0_f64; 3];
    if lc.self_weight_active {
        for member in &model.members {
            let line = line_map[&member.line_id];
            let sec = sec_map[&member.section_id];
            let mat = mat_map[&sec.material_id];
            let weight_per_len = mat.unit_weight.value() * sec.area.value();
            for pair in line.node_ids.windows(2) {
                let a = node_map[&pair[0]];
                let b = node_map[&pair[1]];
                let dx = b.x.value() - a.x.value();
                let dy = b.y.value() - a.y.value();
                let dz = b.z.value() - a.z.value();
                let len = (dx * dx + dy * dy + dz * dz).sqrt();
                let mid = [
                    0.5 * (a.x.value() + b.x.value()),
                    0.5 * (a.y.value() + b.y.value()),
                    0.5 * (a.z.value() + b.z.value()),
                ];
                let f = [
                    weight_per_len * len * lc.self_weight_factor[0].value(),
                    weight_per_len * len * lc.self_weight_factor[1].value(),
                    weight_per_len * len * lc.self_weight_factor[2].value(),
                ];
                total_f[0] += f[0];
                total_f[1] += f[1];
                total_f[2] += f[2];
                total_m[0] += mid[1] * f[2] - mid[2] * f[1];
                total_m[1] += mid[2] * f[0] - mid[0] * f[2];
                total_m[2] += mid[0] * f[1] - mid[1] * f[0];
            }
        }
    }
    (total_f, total_m)
}

fn synthetic_matching_static_results(
    converted: &cemp_dask::DaskExtendedConversionResult,
    project: &Project,
) -> StructuralResultBundle {
    let base = &converted.extended_model.base;
    let lc_self = &base.load_cases[0];
    let co1 = &base.load_combinations[0];
    let co2 = &base.load_combinations[1];
    let origin_node_id = converted
        .entity_id_map
        .get_cemp_id(DaskEntityKind::Node, "N00")
        .expect("N00 cemp id");
    let top_node_id = converted
        .entity_id_map
        .get_cemp_id(DaskEntityKind::Node, "T00")
        .expect("T00 cemp id");
    let sample_member_id = base.members[0].id;

    // N00 sits at [0, 0, 0], so r x R = 0 and pure moment matches applied wrench moment exactly.
    let (f, m) = self_weight_wrench(base);

    let make_reaction = |loading: &str| StructuralSupportReaction {
        loading: loading.to_string(),
        node_id: origin_node_id,
        coordinate_system: "global_xyz".to_string(),
        tag: None,
        r_x: Force::newtons(f[0]),
        r_y: Force::newtons(f[1]),
        r_z: Force::newtons(f[2]),
        m_x: Moment::newton_meters(m[0]),
        m_y: Moment::newton_meters(m[1]),
        m_z: Moment::newton_meters(m[2]),
    };

    let make_disp = |loading: &str| StructuralNodalDisplacement {
        loading: loading.to_string(),
        node_id: top_node_id,
        coordinate_system: "global_xyz".to_string(),
        tag: None,
        u_x: Length::meters(0.0),
        u_y: Length::meters(0.0),
        u_z: Length::meters(-0.0001),
        phi_x: Angle::radians(0.0),
        phi_y: Angle::radians(0.0),
        phi_z: Angle::radians(0.0),
    };

    let make_force = |loading: &str| StructuralMemberInternalForce {
        loading: loading.to_string(),
        member_id: sample_member_id,
        station_index: 0,
        location_x: Length::meters(0.0),
        axes_system: "principal".to_string(),
        tag: None,
        n: Force::newtons(f[2] / 4.0),
        v_y: Force::newtons(0.0),
        v_z: Force::newtons(0.0),
        m_t: Some(Moment::newton_meters(0.0)),
        m_y: Moment::newton_meters(0.0),
        m_z: Moment::newton_meters(0.0),
    };

    let set = StructuralResultSet {
        schema_version: "cemp.structural.results.v1".to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: base.metadata.model_name.clone(),
            model_id: base.metadata.model_id.clone(),
            extraction_timestamp_utc: Some("2026-11-14T10:20:00Z".to_string()),
        },
        unit_metadata: BTreeMap::new(),
        loading_catalog: vec![
            StructuralLoadingMetadata {
                loading: "LC1".to_string(),
                loading_type: Some("load_case".to_string()),
                loading_id: Some(lc_self.id),
                loading_name: Some(lc_self.name.clone()),
            },
            StructuralLoadingMetadata {
                loading: "CO1".to_string(),
                loading_type: Some("load_combination".to_string()),
                loading_id: Some(co1.id),
                loading_name: Some(co1.name.clone()),
            },
            StructuralLoadingMetadata {
                loading: "CO2".to_string(),
                loading_type: Some("load_combination".to_string()),
                loading_id: Some(co2.id),
                loading_name: Some(co2.name.clone()),
            },
        ],
        nodal_displacements: vec![make_disp("LC1"), make_disp("CO1"), make_disp("CO2")],
        support_reactions: vec![
            make_reaction("LC1"),
            make_reaction("CO1"),
            make_reaction("CO2"),
        ],
        member_internal_forces: vec![make_force("LC1"), make_force("CO1"), make_force("CO2")],
        surface_internal_forces: Vec::new(),
        warnings: vec![],
    };
    StructuralResultBundle::build_si(set, Some(project.id.clone()), Some(project.revision))
        .expect("build static result bundle")
}

fn synthetic_matching_dynamic_results(
    converted: &cemp_dask::DaskExtendedConversionResult,
    project: &Project,
    ext_sha: &str,
) -> StructuralDynamicResultBundle {
    let ext = &converted.extended_model;
    let modal_setting = &ext.modal_analysis_settings[0];
    let modal_id = modal_setting.id;
    let mode_count = modal_setting.mode_count.max(1);
    let top_node_id = converted
        .entity_id_map
        .get_cemp_id(DaskEntityKind::Node, "T00")
        .expect("T00 cemp id");

    let th_results: Vec<StructuralTimeHistoryResultSet> = ext
        .time_history_cases
        .iter()
        .enumerate()
        .map(|(idx, th_case)| StructuralTimeHistoryResultSet {
            time_history_case_id: th_case.id,
            nodal_peaks: vec![TimeHistoryPeakResponse {
                time_history_case_id: th_case.id,
                node_id: top_node_id,
                peak_time_u_x: TimeS::new(0.02),
                peak_time_u_y: TimeS::new(0.02),
                peak_time_u_z: TimeS::new(0.02),
                max_abs_displacement_x: Length::meters(0.002 + 0.001 * idx as f64),
                max_abs_displacement_y: Length::meters(0.001 + 0.0015 * idx as f64),
                max_abs_displacement_z: Length::meters(0.0001),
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
        })
        .collect();

    let dyn_set = StructuralDynamicResultSet {
        schema_version: STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION.to_string(),
        source: StructuralResultSource {
            application: "RFEM 6".to_string(),
            application_version: Some("6.16.0006".to_string()),
            api_version: Some("rfem-grpc-6.16".to_string()),
            model_name: ext.base.metadata.model_name.clone(),
            model_id: ext.base.metadata.model_id.clone(),
            extraction_timestamp_utc: Some("2026-11-14T10:21:00Z".to_string()),
        },
        modal_results: vec![StructuralModalResultSet {
            modal_setting_id: modal_id,
            total_participating_mass_x: Some(MassKg::new(converted.summary.total_source_mass_kg)),
            total_participating_mass_y: Some(MassKg::new(converted.summary.total_source_mass_kg)),
            total_participating_mass_z: Some(MassKg::new(converted.summary.total_source_mass_kg)),
            modes: (1..=mode_count)
                .map(|m| {
                    let freq = 10.0 * (m as f64);
                    let frac_x = 0.94 / (mode_count as f64);
                    let frac_y = 0.92 / (mode_count as f64);
                    let frac_z = 0.15 / (mode_count as f64);
                    StructuralModalModeResult {
                        modal_setting_id: modal_id,
                        mode_number: m,
                        frequency: FrequencyHz::new(freq),
                        period: TimeS::new(1.0 / freq),
                        angular_frequency: AngularFrequencyRadS::new(
                            2.0 * std::f64::consts::PI * freq,
                        ),
                        effective_mass_factor_x: frac_x,
                        effective_mass_factor_y: frac_y,
                        effective_mass_factor_z: frac_z,
                        cumulative_mass_factor_x: frac_x * (m as f64),
                        cumulative_mass_factor_y: frac_y * (m as f64),
                        cumulative_mass_factor_z: frac_z * (m as f64),
                    }
                })
                .collect(),
            mode_shapes: Vec::new(),
        }],
        time_history_results: th_results,
        warnings: vec![],
    };

    StructuralDynamicResultBundle::build_si(
        dyn_set,
        Some(project.id.clone()),
        Some(project.revision),
        Some(ext_sha.to_string()),
    )
    .expect("build dynamic result bundle")
}

fn fresh_workspace(suffix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cemp_dask_m676_{suffix}_{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[test]
fn test_e2e_calibrated_dask_workflow_promotes_level7_and_verifies_cross_artifact_provenance() {
    let raw_dask = calibrated_dask_1_3_json(true);
    let converted = parse_and_convert_dask_to_extended_str(&raw_dask, &calibrated_options())
        .expect("calibrated conversion");

    let ext_sha = converted
        .extended_model
        .canonical_sha256()
        .expect("extended canonical sha256");

    let workspace = fresh_workspace("calibrated");
    let project = Project::new("DASK E2E Calibrated Tower", UnitSystemPreset::SiMKn);
    let static_bundle = synthetic_matching_static_results(&converted, &project);
    let static_sha = static_bundle
        .canonical_sha256()
        .expect("static canonical sha256");
    let dyn_bundle = synthetic_matching_dynamic_results(&converted, &project, &ext_sha);

    let ctx = VerificationEvidenceContext {
        project_id: Some(project.id.clone()),
        project_revision: Some(project.revision),
        expected_model_sha256: Some(ext_sha.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "rfem-dask-e2e-01".into(),
            application: "RFEM 6".into(),
            application_version: Some("6.16.0006".into()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: ext_sha.clone(),
            result_bundle_sha256: Some(static_sha),
            result_archive_path: Some("results/rfem_static.json".into()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T10:21:30Z".into()),
        }),
        ..VerificationEvidenceContext::default()
    };

    let report =
        verify_dask_extended_workflow(&converted, Some(&static_bundle), Some(&dyn_bundle), &ctx);
    assert_eq!(
        report.promotion.gate_status,
        GateStatus::Promoted,
        "Expected Promoted Level 7, got diagnostics: {:#?}",
        report
            .checks
            .iter()
            .filter(|c| c.status != CheckStatus::Pass && c.status != CheckStatus::NotApplicable)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );

    // Persist cross-discipline artifacts under unified workspace & manifest
    fs::create_dir_all(workspace.join("results")).expect("mkdir results");
    fs::write(workspace.join("dask_model.json"), &raw_dask).expect("write dask_model.json");
    fs::write(
        workspace.join("extended_model.json"),
        serde_json::to_string_pretty(&converted.extended_model).unwrap(),
    )
    .expect("write extended_model.json");
    fs::write(
        workspace.join("entity_id_map.json"),
        serde_json::to_string_pretty(&converted.entity_id_map).unwrap(),
    )
    .expect("write entity_id_map.json");
    // Realistic binary stub bytes for Excel schedule & DXF CAD sheet linked in the manifest
    fs::write(
        workspace.join("quantities.xlsx"),
        b"PK\x03\x04cemp-dask-e2e-schedule-v1",
    )
    .expect("write quantities.xlsx");
    fs::write(
        workspace.join("drawing.dxf"),
        b"  0\nSECTION\n  2\nENTITIES\n  0\nENDSEC\n  0\nEOF\n",
    )
    .expect("write drawing.dxf");
    fs::write(
        workspace.join("results/rfem_static.json"),
        serde_json::to_string_pretty(&static_bundle).unwrap(),
    )
    .expect("write rfem_static.json");
    fs::write(
        workspace.join("results/rfem_dynamic.json"),
        serde_json::to_string_pretty(&dyn_bundle).unwrap(),
    )
    .expect("write rfem_dynamic.json");
    fs::write(
        workspace.join("results/verification_report.json"),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .expect("write verification_report.json");

    let mut manifest = ArtifactManifest::new(project.id.clone(), project.revision);
    let workspace = workspace.as_path();
    let paths = DaskWorkflowArtifactPaths {
        dask_source_rel_path: "dask_model.json".into(),
        extended_model_rel_path: "extended_model.json".into(),
        entity_id_map_rel_path: "entity_id_map.json".into(),
        excel_schedule_rel_path: Some("quantities.xlsx".into()),
        autocad_drawing_rel_path: Some("drawing.dxf".into()),
        rfem_static_results_rel_path: Some("results/rfem_static.json".into()),
        rfem_dynamic_results_rel_path: Some("results/rfem_dynamic.json".into()),
        verification_report_rel_path: Some("results/verification_report.json".into()),
        ..Default::default()
    };

    let provenance_bundle = verify_and_register_dask_workflow_artifacts(
        workspace,
        &project,
        &mut manifest,
        &converted,
        &paths,
    )
    .expect("register cross-artifact provenance chain");

    let check =
        verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &provenance_bundle);
    assert!(
        check.all_valid,
        "Expected all cross-artifact checks valid, failures: {:?}",
        check.failures
    );
    assert!(check.manifest_all_valid);
    for expected_tag in [
        "dask_source_sha256_verified",
        "extended_model_canonical_sha256_verified",
        "entity_id_map_canonical_sha256_verified",
        "excel_schedule_sha256_verified",
        "autocad_drawing_sha256_verified",
        "rfem_static_results_verified",
        "rfem_dynamic_results_verified",
        "verification_report_verified",
    ] {
        assert!(
            check.checks_passed.iter().any(|c| c == expected_tag),
            "Missing check tag '{expected_tag}' in {:?}",
            check.checks_passed
        );
    }

    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_e2e_default_unmeasured_dask_workflow_blocks_level7_promotion() {
    let raw_dask = calibrated_dask_1_3_json(false);
    // Supply only geometric opening polygon mapping while leaving all material, joint, damping,
    // mass, and KYH properties strictly uncalibrated/default (Unknown / Assumed).
    let mut coplanar_openings = BTreeMap::new();
    coplanar_openings.insert(
        "OP-HOLE-L1".to_string(),
        vec![
            "O1".to_string(),
            "O2".to_string(),
            "O3".to_string(),
            "O4".to_string(),
        ],
    );
    let uncalibrated_opts = DaskExtendedConversionOptions {
        coplanar_opening_polygons: coplanar_openings,
        ..DaskExtendedConversionOptions::default()
    };
    let converted = parse_and_convert_dask_to_extended_str(&raw_dask, &uncalibrated_opts)
        .expect("default conversion succeeds safely");

    let ext_sha = converted
        .extended_model
        .canonical_sha256()
        .expect("extended sha");
    let project = Project::new("DASK Unmeasured Tower", UnitSystemPreset::SiMKn);
    let static_bundle = synthetic_matching_static_results(&converted, &project);
    let static_sha = static_bundle.canonical_sha256().expect("static sha");
    let dyn_bundle = synthetic_matching_dynamic_results(&converted, &project, &ext_sha);

    let ctx = VerificationEvidenceContext {
        project_id: Some(project.id.clone()),
        project_revision: Some(project.revision),
        expected_model_sha256: Some(ext_sha.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        reaction_convention: SupportReactionConvention::ActionOnSupport,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: "rfem-dask-unmeasured-01".into(),
            application: "RFEM 6".into(),
            application_version: Some("6.16.0006".into()),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: false,
            has_results: true,
            solved_model_sha256: ext_sha,
            result_bundle_sha256: Some(static_sha),
            result_archive_path: None,
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: Some("2026-11-14T10:22:00Z".into()),
        }),
        ..VerificationEvidenceContext::default()
    };

    let report =
        verify_dask_extended_workflow(&converted, Some(&static_bundle), Some(&dyn_bundle), &ctx);
    assert_ne!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "Unmeasured DASK model must NEVER promote to Level 7 EngineeringChecked"
    );
    assert!(
        matches!(
            report.promotion.gate_status,
            GateStatus::Blocked | GateStatus::Failed
        ),
        "Unmeasured checks: {:#?}",
        report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail || c.status == CheckStatus::Blocked)
            .collect::<Vec<_>>()
    );
    assert!(report.input_provenance_summary.critical_unknown_count >= 1);
}

#[test]
fn test_e2e_cross_artifact_provenance_detects_tampering_and_revision_drift() {
    let raw_dask = calibrated_dask_1_3_json(true);
    let converted = parse_and_convert_dask_to_extended_str(&raw_dask, &calibrated_options())
        .expect("calibrated conversion");
    let ext_sha = converted.extended_model.canonical_sha256().unwrap();

    let workspace = fresh_workspace("tamper");
    let project = Project::new("DASK Tamper Check", UnitSystemPreset::SiMKn);
    let static_bundle = synthetic_matching_static_results(&converted, &project);
    let dyn_bundle = synthetic_matching_dynamic_results(&converted, &project, &ext_sha);

    fs::create_dir_all(workspace.join("results")).unwrap();
    fs::write(workspace.join("dask_model.json"), &raw_dask).unwrap();
    fs::write(
        workspace.join("extended_model.json"),
        serde_json::to_string_pretty(&converted.extended_model).unwrap(),
    )
    .unwrap();
    fs::write(
        workspace.join("entity_id_map.json"),
        serde_json::to_string_pretty(&converted.entity_id_map).unwrap(),
    )
    .unwrap();
    let original_xlsx = b"PK\x03\x04cemp-dask-original-schedule".to_vec();
    let original_dxf = b"  0\nSECTION\n  2\nENTITIES\n  0\nENDSEC\n  0\nEOF\n".to_vec();
    fs::write(workspace.join("quantities.xlsx"), &original_xlsx).unwrap();
    fs::write(workspace.join("drawing.dxf"), &original_dxf).unwrap();
    fs::write(
        workspace.join("results/rfem_static.json"),
        serde_json::to_string_pretty(&static_bundle).unwrap(),
    )
    .unwrap();
    fs::write(
        workspace.join("results/rfem_dynamic.json"),
        serde_json::to_string_pretty(&dyn_bundle).unwrap(),
    )
    .unwrap();

    let mut manifest = ArtifactManifest::new(project.id.clone(), project.revision);
    let workspace = workspace.as_path();
    let paths = DaskWorkflowArtifactPaths {
        dask_source_rel_path: "dask_model.json".into(),
        extended_model_rel_path: "extended_model.json".into(),
        entity_id_map_rel_path: "entity_id_map.json".into(),
        excel_schedule_rel_path: Some("quantities.xlsx".into()),
        autocad_drawing_rel_path: Some("drawing.dxf".into()),
        rfem_static_results_rel_path: Some("results/rfem_static.json".into()),
        rfem_dynamic_results_rel_path: Some("results/rfem_dynamic.json".into()),
        verification_report_rel_path: None,
        ..Default::default()
    };

    let bundle = verify_and_register_dask_workflow_artifacts(
        workspace,
        &project,
        &mut manifest,
        &converted,
        &paths,
    )
    .expect("initial registration succeeds");

    // 1. Tamper Excel schedule bytes
    fs::write(
        workspace.join("quantities.xlsx"),
        b"PK\x03\x04TAMPERED-SCHEDULE",
    )
    .unwrap();
    let xlsx_tamper =
        verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &bundle);
    assert!(!xlsx_tamper.all_valid);
    assert!(!xlsx_tamper.manifest_all_valid);
    assert!(xlsx_tamper
        .failures
        .iter()
        .any(|f| f.contains("Excel artifact 'quantities.xlsx' SHA-256 drifted")));

    // 2. Restore Excel, tamper AutoCAD DXF bytes
    fs::write(workspace.join("quantities.xlsx"), &original_xlsx).unwrap();
    fs::write(workspace.join("drawing.dxf"), b"TAMPERED-DXF").unwrap();
    let dxf_tamper = verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &bundle);
    assert!(!dxf_tamper.all_valid);
    assert!(!dxf_tamper.manifest_all_valid);
    assert!(dxf_tamper
        .failures
        .iter()
        .any(|f| f.contains("AutoCAD artifact 'drawing.dxf' SHA-256 drifted")));

    // 3. Restore AutoCAD, bump project revision without regenerating bundle
    fs::write(workspace.join("drawing.dxf"), &original_dxf).unwrap();
    let mut bumped_project = project.clone();
    bumped_project.revision += 1;
    let rev_drift =
        verify_dask_cross_artifact_provenance(workspace, &bumped_project, &manifest, &bundle);
    assert!(!rev_drift.all_valid);
    assert!(
        rev_drift
            .failures
            .iter()
            .any(|f| f.contains("Provenance bundle") && f.contains("does not match project")),
        "Unexpected revision drift failures: {:?}",
        rev_drift.failures
    );

    let _ = fs::remove_dir_all(workspace);
}

#[test]
fn test_e2e_real_dask_r04_read_only_blocks_level7_when_uncalibrated() {
    let r04_path = Path::new(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R04\Orgu_Avlu_R04_Model.json",
    );
    if !r04_path.exists() {
        eprintln!(
            "Skipping read-only R04 E2E check because '{}' does not exist in this environment",
            r04_path.display()
        );
        return;
    }

    let raw = fs::read_to_string(r04_path).expect("read R04 read-only");
    let converted =
        parse_and_convert_dask_to_extended_str(&raw, &DaskExtendedConversionOptions::default())
            .expect("convert R04 extended");
    let ext_sha = converted
        .extended_model
        .canonical_sha256()
        .expect("R04 extended canonical sha");

    let ctx = VerificationEvidenceContext {
        expected_model_sha256: Some(ext_sha),
        baseline_level: VerificationLevel::WorkflowVerified,
        ..VerificationEvidenceContext::default()
    };

    let report = verify_dask_extended_workflow(&converted, None, None, &ctx);
    assert!(
        matches!(
            report.promotion.gate_status,
            GateStatus::Blocked | GateStatus::Failed
        ),
        "Real R04 without calibrated geometry/openings/materials must never promote (got {:?})",
        report.promotion.gate_status
    );
    assert_ne!(
        report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert!(report.input_provenance_summary.critical_unknown_count >= 1);
    assert!(!report.unsupported_findings.is_empty());
    assert!(report.checks.iter().any(|c| {
        c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS" && c.status == CheckStatus::Blocked
    }));
}

#[test]
fn test_m6761_engineering_provenance_hardening_negative_and_positive_gates() {
    let raw = calibrated_dask_1_3_json(true);
    let project = Project::new("DASK Hardening", UnitSystemPreset::SiMKn);

    // Helper: run full verification for given DaskExtendedConversionOptions
    let run_verify = |opts: &DaskExtendedConversionOptions| {
        let converted = parse_and_convert_dask_to_extended_str(&raw, opts).unwrap();
        let model_sha = converted.extended_model.canonical_sha256().unwrap();
        let static_bundle = synthetic_matching_static_results(&converted, &project);
        let dyn_bundle = synthetic_matching_dynamic_results(&converted, &project, &model_sha);
        let static_sha = static_bundle.canonical_sha256().unwrap();
        let ctx = VerificationEvidenceContext {
            project_id: Some(project.id.clone()),
            project_revision: Some(project.revision),
            expected_model_sha256: Some(model_sha.clone()),
            baseline_level: VerificationLevel::WorkflowVerified,
            solver_evidence: Some(SolverExecutionEvidence {
                solver_run_id: "rfem-run-hardening".into(),
                application: "RFEM 6".into(),
                application_version: Some("6.16.0006".into()),
                lifecycle_state: SolverLifecycleState::Completed,
                is_fake_solver: false,
                has_results: true,
                solved_model_sha256: model_sha.clone(),
                result_bundle_sha256: Some(static_sha.clone()),
                result_archive_path: Some("results/static.json".into()),
                manifest_integrity_valid: Some(true),
                manifest_freshness_current: Some(true),
                executed_at_utc: Some("2026-11-14T10:30:00Z".into()),
            }),
            human_review: Some(cemp_structural::HumanEngineeringReview {
                approved: true,
                reviewer_name: "Lead Structural Engineer".into(),
                reviewer_credential: Some("PE-DASK-2026".into()),
                reviewed_at_utc: Some("2026-11-14T10:35:00Z".into()),
                reviewed_model_sha256: model_sha,
                reviewed_result_sha256: Some(static_sha),
                notes: Some("M6.7.6.1 hardening gate verification".into()),
            }),
            ..VerificationEvidenceContext::default()
        };
        let rep = verify_dask_extended_workflow(
            &converted,
            Some(&static_bundle),
            Some(&dyn_bundle),
            &ctx,
        );
        (converted, rep)
    };

    // Case 1: Partial material measurements + blanket Measured provenance -> MUST block Level 7.
    let mut partial_pp_opts = calibrated_options();
    if let Some(balsa) = partial_pp_opts.orthotropic_materials.get_mut("balsa") {
        let mut pp = cemp_structural::OrthotropicPropertyProvenance::uniform(
            InputProvenanceStatus::Measured,
        );
        pp.g23 = InputProvenanceStatus::Assumed;
        pp.nu23 = InputProvenanceStatus::Estimated;
        balsa.property_provenance = Some(pp);
    }
    let (conv_pp, rep_pp) = run_verify(&partial_pp_opts);
    assert_eq!(rep_pp.promotion.gate_status, GateStatus::Blocked);
    assert_ne!(
        rep_pp.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    assert_ne!(
        conv_pp.extended_model.orthotropic_materials[0].provenance,
        Some(InputProvenanceStatus::Measured)
    );

    // Case 2: Missing G23 and nu23 even with blanket Measured -> MUST be forced Unknown and block Level 7.
    let mut missing_g23_nu23_opts = calibrated_options();
    if let Some(balsa) = missing_g23_nu23_opts.orthotropic_materials.get_mut("balsa") {
        balsa.g23_pa = None;
        balsa.nu23 = None;
        balsa.provenance = InputProvenanceStatus::Measured;
    }
    let (conv_missing, rep_missing) = run_verify(&missing_g23_nu23_opts);
    assert!(matches!(
        rep_missing.promotion.gate_status,
        GateStatus::Blocked | GateStatus::Failed
    ));
    assert_ne!(
        rep_missing.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
    let ortho_pp = conv_missing.extended_model.orthotropic_materials[0]
        .property_provenance
        .as_ref()
        .unwrap();
    assert_eq!(ortho_pp.g23, InputProvenanceStatus::Unknown);
    assert_eq!(ortho_pp.nu23, InputProvenanceStatus::Unknown);
    assert!(rep_missing.input_provenance_summary.critical_unknown_count >= 2);

    // Case 3: Unmeasured strength (parallel_strength_pa = None) -> MUST NOT fabricate 16 MPa as Measured.
    let mut missing_str_opts = calibrated_options();
    if let Some(balsa) = missing_str_opts.orthotropic_materials.get_mut("balsa") {
        balsa.parallel_strength_pa = None;
    }
    let (conv_str, rep_str) = run_verify(&missing_str_opts);
    assert!(conv_str.extended_model.base.materials[0]
        .yield_strength
        .is_none());
    assert!(matches!(
        rep_str.promotion.gate_status,
        GateStatus::Blocked | GateStatus::Failed
    ));
    assert_ne!(
        rep_str.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );

    // Case 4: Missing KYH records -> Unknown placeholder, MUST NOT pass as official evidence.
    let mut missing_kyh_opts = calibrated_options();
    missing_kyh_opts.kyh1 = None;
    missing_kyh_opts.kyh2 = None;
    let (conv_no_kyh, rep_no_kyh) = run_verify(&missing_kyh_opts);
    assert_eq!(
        conv_no_kyh.extended_model.accelerograms[0].source_kind,
        cemp_structural::AccelerogramSourceKind::Unknown
    );
    assert_eq!(
        conv_no_kyh.extended_model.accelerograms[0].provenance,
        InputProvenanceStatus::Unknown
    );
    assert_eq!(rep_no_kyh.promotion.gate_status, GateStatus::Blocked);

    // Case 5: SyntheticTest KYH records -> even with provenance = Measured, MUST block Level 7.
    let mut synth_kyh_opts = calibrated_options();
    if let Some(kyh1) = &mut synth_kyh_opts.kyh1 {
        kyh1.source_kind = cemp_structural::AccelerogramSourceKind::SyntheticTest;
        kyh1.provenance = InputProvenanceStatus::Measured;
    }
    let (conv_synth, rep_synth) = run_verify(&synth_kyh_opts);
    assert!(conv_synth
        .diagnostics
        .iter()
        .any(|d| d.code == "NON_OFFICIAL_ACCELEROGRAM"));
    assert_eq!(rep_synth.promotion.gate_status, GateStatus::Blocked);
    assert!(rep_synth
        .promotion
        .blocking_reasons
        .iter()
        .any(|r| r.contains("SyntheticTest")));

    // Case 6: Complete verified measurements + OfficialRecord KYH1/KYH2 + human sign-off -> Promoted!
    let full_opts = calibrated_options();
    let (_, rep_ok) = run_verify(&full_opts);
    assert_eq!(
        rep_ok.promotion.gate_status,
        GateStatus::Promoted,
        "Fully verified model should promote (blocking reasons: {:?})",
        rep_ok.promotion.blocking_reasons
    );
    assert_eq!(
        rep_ok.promotion.achieved_level,
        VerificationLevel::EngineeringChecked
    );
}

#[test]
fn sap2000_artifacts_in_dask_provenance_chain_and_tamper_detection() {
    use cemp_structural::{
        map_sap2000_results_to_bundles, Sap2000RawBaseReactRow, Sap2000RawJointDisplRow,
        Sap2000RawJointReactRow, Sap2000RawModalPeriodRow, Sap2000RawResultsSnapshot,
    };

    let workspace = std::env::temp_dir().join(format!(
        "cemp_dask_sap_prov_{}_{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&workspace).unwrap();
    let dask_path = workspace.join("dask_model.json");
    let sample_json = calibrated_dask_1_3_json(true);
    fs::write(&dask_path, sample_json).unwrap();

    let converted = cemp_dask::parse_and_convert_dask_to_extended_file(
        &dask_path,
        &DaskExtendedConversionOptions::default(),
    )
    .expect("convert");
    let project = Project::new("SAP-CHAIN", UnitSystemPreset::SiMmN);
    project
        .save_to_file(&workspace.join("cemp_project.json"))
        .unwrap();
    let mut manifest = ArtifactManifest::new(project.id.clone(), project.revision);

    fs::write(
        workspace.join("extended_model.json"),
        serde_json::to_string_pretty(&converted.extended_model).unwrap(),
    )
    .unwrap();
    fs::write(
        workspace.join("entity_id_map.json"),
        serde_json::to_string_pretty(&converted.entity_id_map).unwrap(),
    )
    .unwrap();
    fs::create_dir_all(workspace.join("sap2000")).unwrap();
    let sdb_rel = "sap2000/model.sdb";
    let sdb_bytes = b"MOCK_SOLVED_SDB_BINARY_V26";
    fs::write(workspace.join(sdb_rel), sdb_bytes).unwrap();
    let sdb_sha = cemp_project::sha256_workspace_file_safe(&workspace, sdb_rel)
        .unwrap()
        .1;

    let raw_snap = Sap2000RawResultsSnapshot {
        model_file: sdb_rel.into(),
        present_eunits_code: 9,
        program_version: Some("26.2.0".into()),
        oapi_version: Some(2.006),
        joint_displ_rows: vec![Sap2000RawJointDisplRow {
            joint_name: "2".into(),
            load_case: "DEAD".into(),
            step_type: None,
            step_num: 0.0,
            u1: 0.1,
            u2: 0.0,
            u3: -0.05,
            r1: 0.0,
            r2: 0.0,
            r3: 0.0,
        }],
        joint_react_rows: vec![Sap2000RawJointReactRow {
            joint_name: "1".into(),
            load_case: "DEAD".into(),
            step_type: None,
            step_num: 0.0,
            f1: 0.0,
            f2: 0.0,
            f3: 10.0,
            m1: 0.0,
            m2: 0.0,
            m3: 0.0,
        }],
        base_react_rows: vec![Sap2000RawBaseReactRow {
            load_case: "DEAD".into(),
            step_type: None,
            step_num: 0.0,
            fx: 0.0,
            fy: 0.0,
            fz: 10.0,
            mx: 0.0,
            my: 0.0,
            mz: 0.0,
        }],
        frame_force_rows: vec![],
        area_force_rows: vec![],
        link_force_rows: vec![],
        modal_period_rows: vec![Sap2000RawModalPeriodRow {
            load_case: "MODAL".into(),
            mode_num: 1,
            period_s: 0.25,
            frequency_hz: 4.0,
            circ_freq_rad_s: 25.1327,
            eigen_value: 631.65,
            ux: 0.9,
            uy: 0.0,
            uz: 0.0,
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
            sum_ux: 0.9,
            sum_uy: 0.0,
            sum_uz: 0.0,
            sum_rx: 0.0,
            sum_ry: 0.0,
            sum_rz: 0.0,
        }],
        mode_shape_rows: vec![],
        joint_acc_abs_rows: vec![],
    };
    let mapped = map_sap2000_results_to_bundles(
        &raw_snap,
        None,
        Some(project.id.clone()),
        Some(project.revision),
        Some(sdb_sha.clone()),
    )
    .expect("map sap2000 results");
    fs::write(
        workspace.join("sap2000/static_results.json"),
        serde_json::to_string_pretty(&mapped.result_bundle).unwrap(),
    )
    .unwrap();
    fs::write(
        workspace.join("sap2000/dynamic_results.json"),
        serde_json::to_string_pretty(mapped.dynamic_result_bundle.as_ref().unwrap()).unwrap(),
    )
    .unwrap();

    let workspace = workspace.as_path();
    let paths = DaskWorkflowArtifactPaths {
        dask_source_rel_path: "dask_model.json".into(),
        extended_model_rel_path: "extended_model.json".into(),
        entity_id_map_rel_path: "entity_id_map.json".into(),
        sap2000_model_rel_path: Some(sdb_rel.into()),
        sap2000_static_results_rel_path: Some("sap2000/static_results.json".into()),
        sap2000_dynamic_results_rel_path: Some("sap2000/dynamic_results.json".into()),
        ..Default::default()
    };

    let bundle = verify_and_register_dask_workflow_artifacts(
        workspace,
        &project,
        &mut manifest,
        &converted,
        &paths,
    )
    .expect("register with sap2000 artifacts");
    assert_eq!(
        bundle.sap2000_model_sha256.as_deref(),
        Some(sdb_sha.as_str())
    );
    assert!(manifest
        .artifacts
        .iter()
        .any(|a| a.path == sdb_rel
            && a.artifact_type == cemp_project::manifest::ArtifactType::ModelSdb));

    let chain = bundle
        .to_cross_artifact_chain(workspace, &project, &manifest)
        .expect("build chain with sap2000 nodes");
    assert!(chain.nodes.iter().any(|n| n.role == "sap2000_model"));
    assert!(chain
        .nodes
        .iter()
        .any(|n| n.role == "sap2000_static_results"));
    assert!(chain
        .nodes
        .iter()
        .any(|n| n.role == "sap2000_dynamic_results"));

    let ok = verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &bundle);
    assert!(ok.all_valid, "expected valid chain: {:?}", ok.failures);

    // Tamper .sdb bytes -> must fail closed
    fs::write(workspace.join(sdb_rel), b"TAMPERED_SDB").unwrap();
    let tampered = verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &bundle);
    assert!(!tampered.all_valid);
    assert!(tampered
        .failures
        .iter()
        .any(|f| f.contains("sap2000") || f.contains("Modified") || f.contains("SHA-256")));
    let _ = fs::remove_dir_all(workspace);
}
