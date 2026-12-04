//! `SAP-H5` — Frame/area/temperature load authoring with static resultant verification,
//! structural geometry/property consistency, topology & mesh audit, 3-level shell mesh
//! refinement planning, and the DASK 6x6 mm calibration fixture.

use crate::sap2000_extensions::{
    Sap2000ModelBuildSpec, Sap2000RawArea, Sap2000RawAreaSection, Sap2000RawFrame,
    Sap2000RawFrameSection, Sap2000RawJoint, Sap2000RawLoadPattern, Sap2000RawMaterial,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit replacement vs additive semantics for SAP2000 load assignments.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000LoadApplyMode {
    Replace,
    Add,
}

/// Direction and coordinate system convention for SAP2000 frame and area loads.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000LoadDirectionSpec {
    Local1,
    Local2,
    Local3,
    GlobalX,
    GlobalY,
    GlobalZ,
    Gravity,
    GlobalZProjected,
}

impl Sap2000LoadDirectionSpec {
    /// Returns `(coord_sys, sap2000_dir_code)` matching CSI OAPI `SetLoadDistributed` / `SetLoadUniform`.
    pub fn to_oapi_coord_and_dir(self) -> (&'static str, i32) {
        match self {
            Self::Local1 => ("Local", 1),
            Self::Local2 => ("Local", 2),
            Self::Local3 => ("Local", 3),
            Self::GlobalX => ("Global", 4),
            Self::GlobalY => ("Global", 5),
            Self::GlobalZ => ("Global", 6),
            Self::Gravity => ("Global", 10),
            Self::GlobalZProjected => ("Global", 11),
        }
    }
}

/// Typed temperature field assignment for frames or areas (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TemperatureFieldLoad {
    pub target_kind: String,
    pub target_names: Vec<String>,
    pub load_pattern: String,
    pub delta_t_k: f64,
    pub gradient_k_per_m: Option<f64>,
    pub apply_mode: Sap2000LoadApplyMode,
}

/// Integrated static force and moment resultant summary per load pattern (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000LoadResultantSummary {
    pub load_pattern: String,
    pub total_fx_n: f64,
    pub total_fy_n: f64,
    pub total_fz_n: f64,
    pub total_mx_nm: f64,
    pub total_my_nm: f64,
    pub total_mz_nm: f64,
    pub assignment_count: usize,
}

/// Typed standard steel/concrete frame section authoring spec with geometric consistency validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000StandardSectionSpec {
    pub name: String,
    pub family: String,
    pub material_name: String,
    pub depth_m: f64,
    pub width_m: f64,
    pub web_thickness_m: Option<f64>,
    pub flange_thickness_m: Option<f64>,
    pub area_m2: f64,
    pub i33_m4: f64,
    pub i22_m4: f64,
    pub torsion_m4: f64,
    pub modifiers: [f64; 8],
}

impl Sap2000StandardSectionSpec {
    /// Validates finite geometry, non-negative modifiers, and area <= bounding box consistency.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.material_name.trim().is_empty() {
            return Err("Section name and material_name must be non-empty".to_string());
        }
        let scalars = [
            self.depth_m,
            self.width_m,
            self.area_m2,
            self.i33_m4,
            self.i22_m4,
            self.torsion_m4,
        ];
        if scalars.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Err(format!(
                "Section '{}' dimensions and inertias must be finite > 0",
                self.name
            ));
        }
        if self.area_m2 > self.depth_m * self.width_m * 1.001 {
            return Err(format!(
                "Section '{}' area ({}) exceeds bounding box depth*width ({})",
                self.name,
                self.area_m2,
                self.depth_m * self.width_m
            ));
        }
        if let (Some(tw), Some(tf)) = (self.web_thickness_m, self.flange_thickness_m) {
            if !tw.is_finite()
                || !tf.is_finite()
                || tw <= 0.0
                || tf <= 0.0
                || tw >= self.width_m
                || 2.0 * tf >= self.depth_m
            {
                return Err(format!(
                    "Section '{}' web/flange thicknesses are inconsistent with outer dimensions",
                    self.name
                ));
            }
        }
        if self.modifiers.iter().any(|m| !m.is_finite() || *m <= 0.0) {
            return Err(format!(
                "Section '{}' property modifiers must all be finite > 0",
                self.name
            ));
        }
        Ok(())
    }
}

/// Frame insertion point and rigid-end offset specification (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000FrameOffsetSpec {
    pub frame_name: String,
    pub cardinal_point: u8,
    pub end_offset_i_m: [f64; 3],
    pub end_offset_j_m: [f64; 3],
    pub rigid_zone_factor: f64,
}

/// Line or area spring definition (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SurfaceOrLineSpringSpec {
    pub target_kind: String,
    pub target_name: String,
    pub stiffness_per_dim: [f64; 3],
    pub local_axes: bool,
}

/// Computes static force & moment resultants across nodal, frame distributed, frame point,
/// and area uniform loads in a [`Sap2000ModelBuildSpec`].
pub fn compute_build_spec_load_resultants(
    spec: &Sap2000ModelBuildSpec,
) -> Result<Vec<Sap2000LoadResultantSummary>, String> {
    let joints: BTreeMap<&str, [f64; 3]> = spec
        .joints
        .iter()
        .map(|j| (j.name.as_str(), [j.x, j.y, j.z]))
        .collect();
    let frames: BTreeMap<&str, (&str, &str)> = spec
        .frames
        .iter()
        .map(|f| (f.name.as_str(), (f.point1.as_str(), f.point2.as_str())))
        .collect();
    let areas: BTreeMap<&str, &Sap2000RawArea> =
        spec.areas.iter().map(|a| (a.name.as_str(), a)).collect();

    let mut acc: BTreeMap<String, Sap2000LoadResultantSummary> = BTreeMap::new();
    let mut add_force = |pattern: &str, f: [f64; 3], r: [f64; 3]| {
        let entry = acc
            .entry(pattern.to_string())
            .or_insert_with(|| Sap2000LoadResultantSummary {
                load_pattern: pattern.to_string(),
                total_fx_n: 0.0,
                total_fy_n: 0.0,
                total_fz_n: 0.0,
                total_mx_nm: 0.0,
                total_my_nm: 0.0,
                total_mz_nm: 0.0,
                assignment_count: 0,
            });
        entry.total_fx_n += f[0];
        entry.total_fy_n += f[1];
        entry.total_fz_n += f[2];
        // M = r x F
        entry.total_mx_nm += r[1] * f[2] - r[2] * f[1];
        entry.total_my_nm += r[2] * f[0] - r[0] * f[2];
        entry.total_mz_nm += r[0] * f[1] - r[1] * f[0];
        entry.assignment_count += 1;
    };

    for nf in &spec.nodal_forces {
        let pos = joints
            .get(nf.joint_name.as_str())
            .copied()
            .ok_or_else(|| format!("NodalForce references missing joint '{}'", nf.joint_name))?;
        let vals = [nf.fx_n, nf.fy_n, nf.fz_n];
        if vals.iter().any(|v| !v.is_finite()) {
            return Err(format!("Non-finite nodal force on '{}'", nf.joint_name));
        }
        add_force(&nf.load_pattern, vals, pos);
    }

    for fl in &spec.frame_distributed_loads {
        let (p1n, p2n) = frames.get(fl.frame_name.as_str()).copied().ok_or_else(|| {
            format!(
                "FrameDistributedLoad references missing frame '{}'",
                fl.frame_name
            )
        })?;
        let p1 = joints
            .get(p1n)
            .copied()
            .ok_or_else(|| format!("Missing joint '{p1n}'"))?;
        let p2 = joints
            .get(p2n)
            .copied()
            .ok_or_else(|| format!("Missing joint '{p2n}'"))?;
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let dz = p2[2] - p1[2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if len <= 1e-12 {
            return Err(format!("Frame '{}' has zero length", fl.frame_name));
        }
        if ![fl.dist1, fl.dist2, fl.val1_n_per_m, fl.val2_n_per_m]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(format!(
                "Non-finite distributed load on frame '{}'",
                fl.frame_name
            ));
        }
        let seg_len = if fl.is_rel_dist {
            (fl.dist2 - fl.dist1).abs() * len
        } else {
            (fl.dist2 - fl.dist1).abs()
        };
        let total_mag = 0.5 * (fl.val1_n_per_m + fl.val2_n_per_m) * seg_len;
        let t_mid = if fl.is_rel_dist {
            0.5 * (fl.dist1 + fl.dist2)
        } else {
            (0.5 * (fl.dist1 + fl.dist2)) / len
        };
        let mid = [p1[0] + t_mid * dx, p1[1] + t_mid * dy, p1[2] + t_mid * dz];
        let fvec = direction_unit_vector(fl.dir_code, total_mag);
        add_force(&fl.load_pattern, fvec, mid);
    }

    for fp in &spec.frame_point_loads {
        let (p1n, p2n) = frames.get(fp.frame_name.as_str()).copied().ok_or_else(|| {
            format!(
                "FramePointLoad references missing frame '{}'",
                fp.frame_name
            )
        })?;
        let p1 = joints
            .get(p1n)
            .copied()
            .ok_or_else(|| format!("Missing joint '{p1n}'"))?;
        let p2 = joints
            .get(p2n)
            .copied()
            .ok_or_else(|| format!("Missing joint '{p2n}'"))?;
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let dz = p2[2] - p1[2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if !fp.dist.is_finite() || !fp.val_n.is_finite() || len <= 1e-12 {
            return Err(format!("Invalid point load on frame '{}'", fp.frame_name));
        }
        let t = if fp.is_rel_dist {
            fp.dist
        } else {
            fp.dist / len
        };
        let pos = [p1[0] + t * dx, p1[1] + t * dy, p1[2] + t * dz];
        let fvec = direction_unit_vector(fp.dir_code, fp.val_n);
        add_force(&fp.load_pattern, fvec, pos);
    }

    for al in &spec.area_uniform_loads {
        let area = areas
            .get(al.area_name.as_str())
            .copied()
            .ok_or_else(|| format!("AreaUniformLoad references missing area '{}'", al.area_name))?;
        if !al.value_n_per_m2.is_finite() {
            return Err(format!(
                "Non-finite area uniform load on '{}'",
                al.area_name
            ));
        }
        let pts: Vec<[f64; 3]> =
            area.point_names
                .iter()
                .map(|pn| {
                    joints.get(pn.as_str()).copied().ok_or_else(|| {
                        format!("Area '{}' references missing joint '{pn}'", area.name)
                    })
                })
                .collect::<Result<_, _>>()?;
        let (area_m2, centroid) = polygon_area_and_centroid(&pts)?;
        let fvec = direction_unit_vector(al.dir_code, al.value_n_per_m2 * area_m2);
        add_force(&al.load_pattern, fvec, centroid);
    }

    Ok(acc.into_values().collect())
}

fn direction_unit_vector(dir_code: i32, mag: f64) -> [f64; 3] {
    match dir_code {
        4 => [mag, 0.0, 0.0],
        5 => [0.0, mag, 0.0],
        6 | 11 => [0.0, 0.0, mag],
        10 => [0.0, 0.0, -mag],
        _ => [0.0, 0.0, mag],
    }
}

fn polygon_area_and_centroid(pts: &[[f64; 3]]) -> Result<(f64, [f64; 3]), String> {
    if pts.len() < 3 {
        return Err("Polygon area requires at least 3 joints".to_string());
    }
    let p0 = pts[0];
    let mut area_sum = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut cz = 0.0;
    for i in 1..(pts.len() - 1) {
        let a = pts[i];
        let b = pts[i + 1];
        let u = [a[0] - p0[0], a[1] - p0[1], a[2] - p0[2]];
        let v = [b[0] - p0[0], b[1] - p0[1], b[2] - p0[2]];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let tri_area =
            0.5 * (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
        let tri_c = [
            (p0[0] + a[0] + b[0]) / 3.0,
            (p0[1] + a[1] + b[1]) / 3.0,
            (p0[2] + a[2] + b[2]) / 3.0,
        ];
        area_sum += tri_area;
        cx += tri_c[0] * tri_area;
        cy += tri_c[1] * tri_area;
        cz += tri_c[2] * tri_area;
    }
    if area_sum <= 1e-12 {
        return Err("Degenerate polygon has near-zero area".to_string());
    }
    Ok((area_sum, [cx / area_sum, cy / area_sum, cz / area_sum]))
}

/// Finding category detected by [`audit_mesh_and_topology`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000TopologyAuditKind {
    DuplicateJoint,
    NearMissJoints,
    DuplicateFrame,
    DegenerateElement,
    DisconnectedComponent,
    PoorShellAspectRatio,
}

/// Reviewable finding emitted by the non-mutating topology & mesh auditor (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TopologyAuditFinding {
    pub kind: Sap2000TopologyAuditKind,
    pub element_ids: Vec<String>,
    pub metric_value: f64,
    pub recommended_action: String,
}

/// Reviewable mesh & topology audit report (never modifies model topology implicitly).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TopologyAuditReport {
    pub joint_count: usize,
    pub frame_count: usize,
    pub area_count: usize,
    pub connected_component_count: usize,
    pub clean: bool,
    pub findings: Vec<Sap2000TopologyAuditFinding>,
}

/// Audits joints, frames, and areas for duplicates, near-misses, disconnected DOFs,
/// degenerate elements, and poor shell aspect ratios (`SAP-H5`).
pub fn audit_mesh_and_topology(
    spec: &Sap2000ModelBuildSpec,
    near_miss_tol_m: f64,
    max_aspect_ratio: f64,
) -> Result<Sap2000TopologyAuditReport, String> {
    if !near_miss_tol_m.is_finite() || near_miss_tol_m <= 0.0 {
        return Err("near_miss_tol_m must be finite > 0".to_string());
    }
    let mut findings = Vec::new();
    let joints: BTreeMap<&str, &Sap2000RawJoint> =
        spec.joints.iter().map(|j| (j.name.as_str(), j)).collect();

    // Duplicate & near-miss joints
    for i in 0..spec.joints.len() {
        for j in (i + 1)..spec.joints.len() {
            let a = &spec.joints[i];
            let b = &spec.joints[j];
            let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt();
            if d <= 1e-9 {
                findings.push(Sap2000TopologyAuditFinding {
                    kind: Sap2000TopologyAuditKind::DuplicateJoint,
                    element_ids: vec![a.name.clone(), b.name.clone()],
                    metric_value: d,
                    recommended_action: "Review explicit point merge plan".to_string(),
                });
            } else if d <= near_miss_tol_m {
                findings.push(Sap2000TopologyAuditFinding {
                    kind: Sap2000TopologyAuditKind::NearMissJoints,
                    element_ids: vec![a.name.clone(), b.name.clone()],
                    metric_value: d,
                    recommended_action: format!(
                        "Inspect clearance {d:.6} m; merge only via explicit plan"
                    ),
                });
            }
        }
    }

    // Duplicate or degenerate frames
    let mut seen_edges: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for j in &spec.joints {
        adj.entry(j.name.as_str()).or_default();
    }
    for fr in &spec.frames {
        let Some(p1) = joints.get(fr.point1.as_str()) else {
            continue;
        };
        let Some(p2) = joints.get(fr.point2.as_str()) else {
            continue;
        };
        let len = ((p1.x - p2.x).powi(2) + (p1.y - p2.y).powi(2) + (p1.z - p2.z).powi(2)).sqrt();
        if len <= 1e-7 {
            findings.push(Sap2000TopologyAuditFinding {
                kind: Sap2000TopologyAuditKind::DegenerateElement,
                element_ids: vec![fr.name.clone()],
                metric_value: len,
                recommended_action: "Remove or split zero-length frame".to_string(),
            });
        }
        let key = if fr.point1 <= fr.point2 {
            (fr.point1.clone(), fr.point2.clone())
        } else {
            (fr.point2.clone(), fr.point1.clone())
        };
        if let Some(prev) = seen_edges.insert(key, fr.name.clone()) {
            findings.push(Sap2000TopologyAuditFinding {
                kind: Sap2000TopologyAuditKind::DuplicateFrame,
                element_ids: vec![prev, fr.name.clone()],
                metric_value: len,
                recommended_action: "Verify overlapping frame assignment".to_string(),
            });
        }
        adj.entry(fr.point1.as_str())
            .or_default()
            .push(fr.point2.as_str());
        adj.entry(fr.point2.as_str())
            .or_default()
            .push(fr.point1.as_str());
    }

    // Area aspect ratio & connectivity
    for ar in &spec.areas {
        let pts: Vec<[f64; 3]> = ar
            .point_names
            .iter()
            .filter_map(|pn| joints.get(pn.as_str()).map(|j| [j.x, j.y, j.z]))
            .collect();
        if pts.len() >= 3 {
            let mut min_edge = f64::MAX;
            let mut max_edge = 0.0_f64;
            for idx in 0..pts.len() {
                let a = pts[idx];
                let b = pts[(idx + 1) % pts.len()];
                let e =
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                min_edge = min_edge.min(e);
                max_edge = max_edge.max(e);
            }
            if min_edge <= 1e-7 {
                findings.push(Sap2000TopologyAuditFinding {
                    kind: Sap2000TopologyAuditKind::DegenerateElement,
                    element_ids: vec![ar.name.clone()],
                    metric_value: min_edge,
                    recommended_action: "Area has zero-length edge".to_string(),
                });
            } else if max_edge / min_edge > max_aspect_ratio {
                findings.push(Sap2000TopologyAuditFinding {
                    kind: Sap2000TopologyAuditKind::PoorShellAspectRatio,
                    element_ids: vec![ar.name.clone()],
                    metric_value: max_edge / min_edge,
                    recommended_action: "Subdivide shell to improve aspect ratio".to_string(),
                });
            }
        }
        for w in ar.point_names.windows(2) {
            adj.entry(w[0].as_str()).or_default().push(w[1].as_str());
            adj.entry(w[1].as_str()).or_default().push(w[0].as_str());
        }
    }

    // Connected component count across joints
    let mut visited = BTreeSet::new();
    let mut components = 0usize;
    for j in &spec.joints {
        if visited.insert(j.name.as_str()) {
            components += 1;
            let mut stack = vec![j.name.as_str()];
            while let Some(cur) = stack.pop() {
                if let Some(nbrs) = adj.get(cur) {
                    for &n in nbrs {
                        if visited.insert(n) {
                            stack.push(n);
                        }
                    }
                }
            }
        }
    }
    if components > 1 {
        findings.push(Sap2000TopologyAuditFinding {
            kind: Sap2000TopologyAuditKind::DisconnectedComponent,
            element_ids: Vec::new(),
            metric_value: components as f64,
            recommended_action: format!(
                "{components} disconnected structural components detected; verify constraints/links"
            ),
        });
    }

    Ok(Sap2000TopologyAuditReport {
        joint_count: spec.joints.len(),
        frame_count: spec.frames.len(),
        area_count: spec.areas.len(),
        connected_component_count: components,
        clean: findings.is_empty(),
        findings,
    })
}

/// Mesh refinement level for shell convergence planning (`SAP-H5`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000MeshRefinementLevel {
    Coarse,
    Medium,
    Fine,
}

/// Observation point mapped deterministically onto each mesh refinement variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ObservationMapping {
    pub observation_id: String,
    pub physical_xyz_m: [f64; 3],
    pub mapped_joint_name: String,
    pub mapped_area_element_ids: Vec<String>,
}

/// Single mesh refinement variant generated from a locked source revision (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000MeshVariantSpec {
    pub level: Sap2000MeshRefinementLevel,
    pub element_size_m: f64,
    pub nx: usize,
    pub ny: usize,
    pub element_count: usize,
    pub estimated_dof_count: usize,
    pub max_aspect_ratio: f64,
    pub non_mesh_inputs_signature: String,
    pub observation_map: Vec<Sap2000ObservationMapping>,
}

/// Complete 3-level mesh refinement plan preserving baseline geometry/material/loads (`SAP-H5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000MeshRefinementPlan {
    pub plan_id: String,
    pub source_revision_sha256: String,
    pub baseline_preserved: bool,
    pub plate_length_x_m: f64,
    pub plate_length_y_m: f64,
    pub variants: Vec<Sap2000MeshVariantSpec>,
}

/// Generates `Coarse`, `Medium`, and `Fine` shell mesh variants from a single locked
/// revision while guaranteeing identical non-mesh signatures and physical observation maps.
pub fn generate_shell_mesh_refinement_plan(
    plan_id: impl Into<String>,
    source_revision_sha256: impl Into<String>,
    plate_length_x_m: f64,
    plate_length_y_m: f64,
    non_mesh_inputs_signature: impl Into<String>,
    observation_points: &[(&str, [f64; 3])],
    coarse_size_m: f64,
) -> Result<Sap2000MeshRefinementPlan, String> {
    if !plate_length_x_m.is_finite()
        || !plate_length_y_m.is_finite()
        || !coarse_size_m.is_finite()
        || plate_length_x_m <= 0.0
        || plate_length_y_m <= 0.0
        || coarse_size_m <= 0.0
    {
        return Err("Plate dimensions and coarse_size_m must be finite > 0".to_string());
    }

    let sig = non_mesh_inputs_signature.into();
    let factors = [
        (Sap2000MeshRefinementLevel::Coarse, 1.0_f64),
        (Sap2000MeshRefinementLevel::Medium, 0.5_f64),
        (Sap2000MeshRefinementLevel::Fine, 0.25_f64),
    ];

    let mut variants = Vec::with_capacity(3);
    for (level, scale) in factors {
        let target_size = coarse_size_m * scale;
        let nx = (plate_length_x_m / target_size).ceil().max(1.0) as usize;
        let ny = (plate_length_y_m / target_size).ceil().max(1.0) as usize;
        let dx = plate_length_x_m / (nx as f64);
        let dy = plate_length_y_m / (ny as f64);
        let element_count = nx * ny;
        let joint_count = (nx + 1) * (ny + 1);
        let estimated_dof_count = joint_count * 6;
        let max_aspect_ratio = (dx / dy).max(dy / dx);

        let mut obs_map = Vec::with_capacity(observation_points.len());
        for &(obs_id, xyz) in observation_points {
            let ix = ((xyz[0] / dx).round() as usize).min(nx);
            let iy = ((xyz[1] / dy).round() as usize).min(ny);
            let ex = ((xyz[0] / dx).floor() as usize).min(nx - 1);
            let ey = ((xyz[1] / dy).floor() as usize).min(ny - 1);
            obs_map.push(Sap2000ObservationMapping {
                observation_id: obs_id.to_string(),
                physical_xyz_m: xyz,
                mapped_joint_name: format!("J_{ix}_{iy}"),
                mapped_area_element_ids: vec![format!("A_{ex}_{ey}")],
            });
        }

        variants.push(Sap2000MeshVariantSpec {
            level,
            element_size_m: dx.max(dy),
            nx,
            ny,
            element_count,
            estimated_dof_count,
            max_aspect_ratio,
            non_mesh_inputs_signature: sig.clone(),
            observation_map: obs_map,
        });
    }

    Ok(Sap2000MeshRefinementPlan {
        plan_id: plan_id.into(),
        source_revision_sha256: source_revision_sha256.into(),
        baseline_preserved: true,
        plate_length_x_m,
        plate_length_y_m,
        variants,
    })
}

/// Builds the DASK 6x6 mm balsa section calibration fixture with explicit merge tolerance
/// constraints so 6x6 mm members and close clearances are never merged unintentionally.
pub fn build_dask_6x6mm_calibration_fixture() -> Sap2000ModelBuildSpec {
    Sap2000ModelBuildSpec {
        merge_tol_m: 1.0e-4,
        suppress_automatic_element_mass: false,
        rigid_body_joint_groups: Vec::new(),
        diaphragm_groups: Vec::new(),
        materials: vec![Sap2000RawMaterial {
            name: "BALSA_6X6".to_string(),
            mat_type: "Other".to_string(),
            sym_type: 0,
            unit_weight: 1569.0,
            mass_density: 160.0,
            e: Some(3.2e9),
            nu: Some(0.25),
            alpha: Some(0.0),
            g: Some(1.28e9),
            e_ortho: None,
            g_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            is_referenced: Some(true),
            assigned_element_count: Some(1),
        }],
        frame_sections: vec![Sap2000RawFrameSection {
            name: "SQ_6X6MM".to_string(),
            prop_type: "Rectangular".to_string(),
            material_name: Some("BALSA_6X6".to_string()),
            area: 3.6e-5,
            as2: 3.0e-5,
            as3: 3.0e-5,
            torsion: 1.82e-10,
            i22: 1.08e-10,
            i33: 1.08e-10,
            depth_m: Some(0.006),
            breadth_m: Some(0.006),
            is_referenced: Some(true),
            assigned_element_count: Some(1),
        }],
        area_sections: Vec::<Sap2000RawAreaSection>::new(),
        link_properties: Vec::new(),
        joints: vec![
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
                x: 0.0,
                y: 0.0,
                z: 0.25,
                restraint: [false; 6],
                spring: [0.0; 6],
                mass: [0.0; 6],
                local_axes_deg: [0.0; 3],
                local_axes_advanced: false,
            },
        ],
        frames: vec![Sap2000RawFrame {
            name: "1".to_string(),
            point1: "1".to_string(),
            point2: "2".to_string(),
            section_name: "SQ_6X6MM".to_string(),
            auto_select_list: None,
            frame_type: Some("Column".to_string()),
            release_i: [false; 6],
            release_j: [false; 6],
            release_start_stiffness: [0.0; 6],
            release_end_stiffness: [0.0; 6],
            local_axis_angle_deg: 0.0,
            local_axes_advanced: false,
        }],
        areas: Vec::new(),
        links: Vec::new(),
        load_patterns: vec![Sap2000RawLoadPattern {
            name: "DEAD".to_string(),
            pattern_type: "Dead".to_string(),
            self_weight_multiplier: 1.0,
        }],
        nodal_forces: Vec::new(),
        frame_distributed_loads: Vec::new(),
        frame_point_loads: Vec::new(),
        area_uniform_loads: Vec::new(),
        mass_sources: Vec::new(),
        load_combos: Vec::new(),
        modal_cases: Vec::new(),
        th_functions: Vec::new(),
        th_cases: Vec::new(),
        groups: Vec::new(),
        rs_functions: Vec::new(),
        rs_cases: Vec::new(),
        filtered_non_structural_contours: Vec::new(),
    }
}
