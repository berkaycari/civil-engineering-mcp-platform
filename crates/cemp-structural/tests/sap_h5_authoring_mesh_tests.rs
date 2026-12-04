use cemp_structural::{
    audit_mesh_and_topology, build_dask_6x6mm_calibration_fixture,
    compute_build_spec_load_resultants, generate_shell_mesh_refinement_plan,
    Sap2000BuildAreaUniformLoad, Sap2000BuildFrameDistributedLoad, Sap2000BuildFramePointLoad,
    Sap2000MeshRefinementLevel, Sap2000RawArea, Sap2000RawJoint, Sap2000StandardSectionSpec,
    Sap2000TopologyAuditKind,
};

#[test]
fn sap_h5_frame_and_area_loads_compute_exact_resultants() {
    let mut spec = build_dask_6x6mm_calibration_fixture();
    // Add a 6m horizontal beam and a 4x3m slab
    spec.joints = vec![
        Sap2000RawJoint {
            name: "1".to_string(),
            x: 0.0,
            y: 0.0,
            z: 0.0,
            restraint: [true; 6],
            spring: [0.0; 6],
            mass: [0.0; 6],
            local_axes_deg: [0.0; 3],
            local_axes_advanced: false,
        },
        Sap2000RawJoint {
            name: "2".to_string(),
            x: 6.0,
            y: 0.0,
            z: 0.0,
            restraint: [true; 6],
            spring: [0.0; 6],
            mass: [0.0; 6],
            local_axes_deg: [0.0; 3],
            local_axes_advanced: false,
        },
        Sap2000RawJoint {
            name: "3".to_string(),
            x: 6.0,
            y: 4.0,
            z: 0.0,
            restraint: [false; 6],
            spring: [0.0; 6],
            mass: [0.0; 6],
            local_axes_deg: [0.0; 3],
            local_axes_advanced: false,
        },
        Sap2000RawJoint {
            name: "4".to_string(),
            x: 0.0,
            y: 4.0,
            z: 0.0,
            restraint: [false; 6],
            spring: [0.0; 6],
            mass: [0.0; 6],
            local_axes_deg: [0.0; 3],
            local_axes_advanced: false,
        },
    ];
    spec.frames[0].point1 = "1".to_string();
    spec.frames[0].point2 = "2".to_string();
    spec.areas = vec![Sap2000RawArea {
        name: "SLAB1".to_string(),
        point_names: vec!["1".into(), "2".into(), "3".into(), "4".into()],
        property_name: "SLAB_150".to_string(),
        local_axis_angle_deg: 0.0,
        local_axes_advanced: false,
    }];
    // 10 kN/m downward over 6m = -60 kN; plus 20 kN point load at midspan = -20 kN;
    // plus 5 kN/m^2 over 24 m^2 = -120 kN => total -200 kN!
    spec.frame_distributed_loads
        .push(Sap2000BuildFrameDistributedLoad {
            frame_name: "1".to_string(),
            load_pattern: "DEAD".to_string(),
            load_type_code: 1,
            dir_code: 6,
            dist1: 0.0,
            dist2: 1.0,
            val1_n_per_m: -10_000.0,
            val2_n_per_m: -10_000.0,
            coord_sys: "Global".to_string(),
            is_rel_dist: true,
            replace: true,
        });
    spec.frame_point_loads.push(Sap2000BuildFramePointLoad {
        frame_name: "1".to_string(),
        load_pattern: "DEAD".to_string(),
        load_type_code: 1,
        dir_code: 6,
        dist: 0.5,
        val_n: -20_000.0,
        coord_sys: "Global".to_string(),
        is_rel_dist: true,
        replace: false,
    });
    spec.area_uniform_loads.push(Sap2000BuildAreaUniformLoad {
        area_name: "SLAB1".to_string(),
        load_pattern: "DEAD".to_string(),
        value_n_per_m2: -5_000.0,
        dir_code: 6,
        coord_sys: "Global".to_string(),
        replace: true,
    });

    let resultants = compute_build_spec_load_resultants(&spec).expect("resultants compute");
    assert_eq!(resultants.len(), 1);
    assert!((resultants[0].total_fz_n - (-200_000.0)).abs() < 1e-6);
    assert_eq!(resultants[0].assignment_count, 3);
}

#[test]
fn sap_h5_topology_audit_and_three_level_mesh_plan() {
    let mut spec = build_dask_6x6mm_calibration_fixture();
    // Add a near-miss joint 2 mm away from joint 2
    spec.joints.push(Sap2000RawJoint {
        name: "3".to_string(),
        x: 0.002,
        y: 0.0,
        z: 0.25,
        restraint: [false; 6],
        spring: [0.0; 6],
        mass: [0.0; 6],
        local_axes_deg: [0.0; 3],
        local_axes_advanced: false,
    });

    let audit = audit_mesh_and_topology(&spec, 0.005, 4.0).expect("audit succeeds");
    assert!(!audit.clean);
    assert!(audit
        .findings
        .iter()
        .any(|f| f.kind == Sap2000TopologyAuditKind::NearMissJoints));
    assert!(audit
        .findings
        .iter()
        .any(|f| f.kind == Sap2000TopologyAuditKind::DisconnectedComponent));

    let plan = generate_shell_mesh_refinement_plan(
        "mesh-plan-1",
        "a".repeat(64),
        6.0,
        4.0,
        "mat=C30|t=0.20|q=-5kPa",
        &[("MIDSPAN", [3.0, 2.0, 0.0])],
        1.0,
    )
    .expect("mesh refinement plan builds");
    assert!(plan.baseline_preserved);
    assert_eq!(plan.variants.len(), 3);
    assert_eq!(plan.variants[0].level, Sap2000MeshRefinementLevel::Coarse);
    assert_eq!(plan.variants[1].level, Sap2000MeshRefinementLevel::Medium);
    assert_eq!(plan.variants[2].level, Sap2000MeshRefinementLevel::Fine);
    assert!(plan.variants[0].element_count < plan.variants[1].element_count);
    assert!(plan.variants[1].element_count < plan.variants[2].element_count);
    assert_eq!(
        plan.variants[0].non_mesh_inputs_signature,
        plan.variants[2].non_mesh_inputs_signature
    );

    let bad_sec = Sap2000StandardSectionSpec {
        name: "BAD".to_string(),
        family: "Rectangular".to_string(),
        material_name: "CONC".to_string(),
        depth_m: 0.3,
        width_m: 0.2,
        web_thickness_m: None,
        flange_thickness_m: None,
        area_m2: 0.5, // > 0.3*0.2 = 0.06
        i33_m4: 1e-4,
        i22_m4: 1e-4,
        torsion_m4: 1e-4,
        modifiers: [1.0; 8],
    };
    assert!(bad_sec.validate().is_err());
}
