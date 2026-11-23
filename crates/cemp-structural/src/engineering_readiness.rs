//! # Structural Engineering Readiness & Audit Gates
//!
//! Deterministic, fail-closed engineering auditors for:
//! - **Workstream A — Physical Model Topology Audit**: Complete connectivity graph,
//!   connected components, coincidence clustering vs physical near-node gaps,
//!   support connectivity, duplicate/zero-length members, surface axis orientation,
//!   releases/mechanisms, and analysis suitability matrix. Never mutates or auto-repairs.
//! - **Workstream B — Material Calibration & Provenance**: Inventory of isotropic and
//!   orthotropic materials, sections, and thicknesses; detection of unmeasured or
//!   silently substituted constitutive properties; isotropic G consistency checks.
//! - **Workstream C — Earthquake Ground-Motion Record Audit**: Strict separation between
//!   official/measured competition accelerograms and synthetic software-test waveforms;
//!   unit, dt, duration, corruption, duplicate-waveform, and excitation-axis checks.
//! - **Workstream D & Engineering Gates (A–E)**: Explicit distinction between software
//!   execution success, model readback consistency, input validity, numerical verification,
//!   and final `EngineeringChecked` acceptance.

use crate::verification::{
    CheckSeverity, GateStatus, HumanEngineeringReview, InputProvenanceStatus,
    StructuralVerificationReport, VerificationEvidenceContext,
};
use crate::{
    AccelerationTimeHistory, AccelerationUnitTag, AccelerogramSourceKind, ExcitationAxis,
    ExtendedStructuralModel, OrthotropicPropertyProvenance, RotationalDofBehavior,
    StructuralOrthotropicMaterial, StructuralSurface, StructuralSurfaceClassification,
    TranslationalDofBehavior,
};
use cemp_adapter_api::VerificationLevel;
use cemp_units::STANDARD_GRAVITY_M_S2;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const DASK_READINESS_SCHEMA_VERSION: &str = "cemp.dask.engineering_readiness.v1";

// ============================================================================
// Workstream A — Physical Model Topology Audit
// ============================================================================

/// Configurable geometric and reporting tolerances for physical topology auditing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TopologyAuditConfig {
    /// Maximum Euclidean node separation (m) treated as numerically coincident when
    /// comparing raw node-ID connectivity against solver auto-merge behavior (e.g., 0.1 mm).
    pub coincident_tol_m: f64,
    /// Outer search radius (m) for near-coincident gap inspection (e.g., 15 mm for 3-12 mm gaps).
    pub near_node_tol_m: f64,
    /// Maximum segment length (m) flagged as a zero-length degenerate member.
    pub zero_length_tol_m: f64,
    /// Maximum number of individual near-node gap pairs expanded in `findings`.
    pub max_detailed_gap_findings: usize,
    /// Optional explicit human determinations for physical discontinuities keyed by `finding_id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub intentional_discontinuity_notes: BTreeMap<String, String>,
}

impl Default for TopologyAuditConfig {
    fn default() -> Self {
        Self {
            coincident_tol_m: 1.0e-4,
            near_node_tol_m: 0.015,
            zero_length_tol_m: 1.0e-6,
            max_detailed_gap_findings: 500,
            intentional_discontinuity_notes: BTreeMap::new(),
        }
    }
}

/// Engineering classification of a physical topology finding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TopologyFindingCategory {
    ConfirmedModelingDefect,
    PotentialDefectRequiringReview,
    IntentionalOrAcceptableDiscontinuity,
    UnresolvedCase,
}

impl TopologyFindingCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ConfirmedModelingDefect => "confirmed_modeling_defect",
            Self::PotentialDefectRequiringReview => "potential_defect_requiring_review",
            Self::IntentionalOrAcceptableDiscontinuity => "intentional_or_acceptable_discontinuity",
            Self::UnresolvedCase => "unresolved_case",
        }
    }
}

/// Degrees of freedom affected by a connection defect or discontinuity.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AffectedDofKind {
    TranslationalUxUyUz,
    RotationalRxRyRz,
    InPlaneMembrane,
    OutOfPlaneBending,
    FullSixDof,
    TorsionAboutAxis,
}

/// Documented remediation option with explicit required evidence and engineering risk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProposedCorrectionOption {
    pub option_id: String,
    pub title: String,
    pub description: String,
    pub requires_physical_justification: bool,
    pub required_engineering_evidence: Vec<String>,
    pub engineering_risks: Vec<String>,
}

/// Detailed, traceable physical connection or discontinuity finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TopologyConnectionFinding {
    pub finding_id: String,
    pub category: TopologyFindingCategory,
    pub kind: String,
    pub entity_a_type: String,
    pub entity_a_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_a_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_a_coords_m: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_b_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_b_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_b_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_b_coords_m: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_distance_m: Option<f64>,
    pub affected_dofs: Vec<AffectedDofKind>,
    pub structural_significance: String,
    pub explanation: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proposed_correction_options: Vec<ProposedCorrectionOption>,
}

/// Structural significance category of a topological connected component.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ComponentSignificance {
    SupportedPrimaryStructure,
    DisconnectedFramingCluster,
    IsolatedSingleMember,
    FloatingWallOrGussetPanel,
    FloatingFloorPlatePanel,
    IsolatedOrphanNode,
}

/// Summary of one connected component in the raw node-ID connectivity graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectedComponentSummary {
    pub component_index: usize,
    pub node_count: usize,
    pub member_count: usize,
    pub surface_count: usize,
    pub has_support: bool,
    pub support_node_count: usize,
    pub nodal_mass_kg: f64,
    pub surface_classifications: Vec<String>,
    pub significance: ComponentSignificance,
    pub sample_node_ids: Vec<u32>,
    pub sample_member_ids: Vec<u32>,
    pub sample_surface_ids: Vec<u32>,
}

/// Component count sensitivity across Euclidean node-merge tolerances.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NearNodeBandSummary {
    pub tolerance_label: String,
    pub upper_distance_m: f64,
    pub merged_component_count: usize,
    pub cross_component_pair_count: usize,
}

/// Suitability status for a specific structural analysis method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisSuitabilityStatus {
    Suitable,
    Unsuitable,
    ConditionallySuitable,
    BlockedMissingEvidence,
}

/// Suitability verdict for one structural analysis workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisTypeSuitability {
    pub analysis_type: String,
    pub status: AnalysisSuitabilityStatus,
    pub blocking_reasons: Vec<String>,
    pub required_evidence: Vec<String>,
}

/// Reproducible, read-only audit report of structural physical connectivity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TopologyAuditReport {
    pub node_count: usize,
    pub line_count: usize,
    pub member_count: usize,
    pub surface_count: usize,
    pub nodal_support_node_count: usize,
    pub line_support_count: usize,
    pub semi_rigid_joint_count: usize,
    pub raw_component_count: usize,
    pub supported_raw_component_count: usize,
    pub floating_raw_component_count: usize,
    pub floating_mass_bearing_component_count: usize,
    pub isolated_orphan_node_count: usize,
    pub coincidence_merged_component_count: usize,
    pub zero_length_member_count: usize,
    pub duplicate_member_count: usize,
    pub surface_axis_mismatch_count: usize,
    pub mechanism_release_member_count: usize,
    pub coincident_tol_m: f64,
    pub near_node_tol_m: f64,
    pub zero_distance_cross_component_pairs: usize,
    pub within_coincident_tol_cross_pairs: usize,
    pub gap_band_cross_component_pairs: usize,
    pub distance_band_sensitivity: Vec<NearNodeBandSummary>,
    pub significance_breakdown: BTreeMap<String, usize>,
    pub counts_by_category: BTreeMap<String, usize>,
    pub components: Vec<ConnectedComponentSummary>,
    pub findings: Vec<TopologyConnectionFinding>,
    pub analysis_suitability: Vec<AnalysisTypeSuitability>,
}

struct DisjointSet {
    parent: Vec<usize>,
    size: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            size: vec![1; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let p = self.parent[x];
            self.parent[x] = self.parent[p];
            x = p;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) -> bool {
        let mut ra = self.find(a);
        let mut rb = self.find(b);
        if ra == rb {
            return false;
        }
        if self.size[ra] < self.size[rb] {
            std::mem::swap(&mut ra, &mut rb);
        }
        self.parent[rb] = ra;
        self.size[ra] += self.size[rb];
        true
    }
}

#[derive(Debug, Clone, Copy)]
struct NearNodePair {
    idx_a: usize,
    idx_b: usize,
    raw_comp_a: usize,
    raw_comp_b: usize,
    distance_m: f64,
}

fn node_coords(n: &crate::StructuralNode) -> [f64; 3] {
    [n.x.value(), n.y.value(), n.z.value()]
}

fn euclidean_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn vec3_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec3_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn vec3_norm(a: [f64; 3]) -> f64 {
    vec3_dot(a, a).sqrt()
}

/// Computes the exact SAP2000 default local-1/local-2 axes for an area normal `n`,
/// and returns the CCW rotation angle (radians) around `n` needed to align SAP2000
/// default local-1 with `explicit_x_axis`.
pub fn sap2000_area_rotation_from_explicit_x(
    normal: [f64; 3],
    explicit_x_axis: [f64; 3],
    additional_rotation_rad: f64,
) -> Result<f64, String> {
    let n_len = vec3_norm(normal);
    let x_len = vec3_norm(explicit_x_axis);
    if !n_len.is_finite() || n_len <= 1.0e-12 {
        return Err("Surface polygon normal has near-zero magnitude".to_string());
    }
    if !x_len.is_finite() || x_len <= 1.0e-12 {
        return Err("explicit_x_axis has near-zero magnitude".to_string());
    }
    let n = [normal[0] / n_len, normal[1] / n_len, normal[2] / n_len];
    let x_raw = [
        explicit_x_axis[0] / x_len,
        explicit_x_axis[1] / x_len,
        explicit_x_axis[2] / x_len,
    ];
    let out_of_plane = vec3_dot(x_raw, n).abs();
    if out_of_plane > 0.05 {
        return Err(format!(
            "explicit_x_axis is not orthogonal to surface normal (|dot|={out_of_plane:.4})"
        ));
    }
    // Project x onto the surface plane
    let d = vec3_dot(x_raw, n);
    let x_proj = [
        x_raw[0] - d * n[0],
        x_raw[1] - d * n[1],
        x_raw[2] - d * n[2],
    ];
    let x_proj_len = vec3_norm(x_proj);
    if x_proj_len <= 1.0e-12 {
        return Err("explicit_x_axis is parallel to surface normal".to_string());
    }
    let u = [
        x_proj[0] / x_proj_len,
        x_proj[1] / x_proj_len,
        x_proj[2] / x_proj_len,
    ];

    // CSI SAP2000 AreaObj default local-2 axis lies in the vertical plane containing Global +Z
    // unless the surface normal is vertical (horizontal slab -> default local-2 is Global +Y).
    let v2_ref = if n[0].abs() < 1.0e-3 && n[1].abs() < 1.0e-3 {
        [0.0, 1.0, 0.0]
    } else {
        let z = [0.0, 0.0, 1.0];
        let zn = vec3_dot(z, n);
        let proj = [z[0] - zn * n[0], z[1] - zn * n[1], z[2] - zn * n[2]];
        let plen = vec3_norm(proj);
        if plen <= 1.0e-12 {
            [0.0, 1.0, 0.0]
        } else {
            [proj[0] / plen, proj[1] / plen, proj[2] / plen]
        }
    };
    let v1_default_raw = vec3_cross(v2_ref, n);
    let v1_len = vec3_norm(v1_default_raw);
    if v1_len <= 1.0e-12 {
        return Err("Failed to construct SAP2000 default local-1 axis".to_string());
    }
    let v1_default = [
        v1_default_raw[0] / v1_len,
        v1_default_raw[1] / v1_len,
        v1_default_raw[2] / v1_len,
    ];

    let sin_theta = vec3_dot(n, vec3_cross(v1_default, u));
    let cos_theta = vec3_dot(v1_default, u);
    Ok(sin_theta.atan2(cos_theta) + additional_rotation_rad)
}

fn find_near_node_pairs(
    nodes: &[crate::StructuralNode],
    raw_comp_of_idx: &[usize],
    radius_m: f64,
) -> Vec<NearNodePair> {
    if nodes.len() < 2 || radius_m <= 0.0 || !radius_m.is_finite() {
        return Vec::new();
    }
    let cell = radius_m.max(1.0e-6);
    let mut grid: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        let c = (
            (n.x.value() / cell).floor() as i64,
            (n.y.value() / cell).floor() as i64,
            (n.z.value() / cell).floor() as i64,
        );
        grid.entry(c).or_default().push(idx);
    }

    let mut pairs = Vec::new();
    for (idx_a, na) in nodes.iter().enumerate() {
        let pa = node_coords(na);
        let cx = (pa[0] / cell).floor() as i64;
        let cy = (pa[1] / cell).floor() as i64;
        let cz = (pa[2] / cell).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                        for &idx_b in bucket {
                            if idx_b <= idx_a {
                                continue;
                            }
                            let dist = euclidean_dist(pa, node_coords(&nodes[idx_b]));
                            if dist <= radius_m {
                                pairs.push(NearNodePair {
                                    idx_a,
                                    idx_b,
                                    raw_comp_a: raw_comp_of_idx[idx_a],
                                    raw_comp_b: raw_comp_of_idx[idx_b],
                                    distance_m: dist,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    pairs.sort_by(|a, b| {
        a.distance_m
            .total_cmp(&b.distance_m)
            .then_with(|| a.idx_a.cmp(&b.idx_a))
            .then_with(|| a.idx_b.cmp(&b.idx_b))
    });
    pairs
}

fn common_connection_options(dist_mm: f64) -> Vec<ProposedCorrectionOption> {
    vec![
        ProposedCorrectionOption {
            option_id: "OPT-A-EXPERIMENTAL-JOINT-CALIBRATION".to_string(),
            title: "Represent physical contact with experimentally calibrated rotational/translational joint springs".to_string(),
            description: format!(
                "Maintain the {:.2} mm CAD geometric offset or connect matching nodes using a validated StructuralSemiRigidJoint once physical stiffness (k_trans, k_rot) and failure limits of the balsa/gusset glued joint are measured.",
                dist_mm
            ),
            requires_physical_justification: true,
            required_engineering_evidence: vec![
                "Single-lap / corner glue coupon test stiffness & strength data".to_string(),
                "Physical specimen confirmation that joint transfers intended shear/moment".to_string(),
            ],
            engineering_risks: vec![
                "Overestimating glue rotational stiffness artificially raises modal frequencies and base shear".to_string(),
                "Underestimating flexibility may mispredict drift under shake-table excitation".to_string(),
            ],
        },
        ProposedCorrectionOption {
            option_id: "OPT-B-CENTERLINE-FRAME-PLUS-END-OFFSETS".to_string(),
            title: "Use consistent structural centerline framing with verified finite joint-panel offsets".to_string(),
            description: format!(
                "Verify whether the {:.2} mm gap equals half-member width (3 mm for 6x6 balsa) or panel midplane offset (4.5 mm) from CAD face trimming rather than a physical air gap.",
                dist_mm
            ),
            requires_physical_justification: true,
            required_engineering_evidence: vec![
                "Fabrication drawing / CAD assembly rule verifying touching faces across this gap".to_string(),
                "Confirmation of eccentric offset vs centerline stiffness effects".to_string(),
            ],
            engineering_risks: vec![
                "Blanket rigid links or node merging across true construction gaps stiffens the tower unphysically".to_string(),
                "Suppresses shear-lag / gusset tear-out deformability".to_string(),
            ],
        },
    ]
}

/// Performs a complete, non-mutating physical topology audit of an [`ExtendedStructuralModel`].
pub fn audit_physical_topology(
    ext: &ExtendedStructuralModel,
    config: &TopologyAuditConfig,
) -> TopologyAuditReport {
    let nodes = &ext.base.nodes;
    let n_nodes = nodes.len();
    let mut node_idx_by_id: BTreeMap<u32, usize> = BTreeMap::new();
    let mut node_map: BTreeMap<u32, &crate::StructuralNode> = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        node_idx_by_id.insert(n.id, idx);
        node_map.insert(n.id, n);
    }

    let line_by_id: BTreeMap<u32, &crate::StructuralLine> =
        ext.base.lines.iter().map(|l| (l.id, l)).collect();
    let hinge_by_id: BTreeMap<u32, &crate::StructuralMemberHinge> =
        ext.base.member_hinges.iter().map(|h| (h.id, h)).collect();

    let mut supported_node_ids: BTreeSet<u32> = BTreeSet::new();
    for n in nodes {
        if n.support_id.is_some() {
            supported_node_ids.insert(n.id);
        }
    }
    for s in &ext.base.nodal_supports {
        for &nid in &s.node_ids {
            supported_node_ids.insert(nid);
        }
    }
    for ls in &ext.line_supports {
        for &lid in &ls.line_ids {
            if let Some(line) = line_by_id.get(&lid) {
                for &nid in &line.node_ids {
                    supported_node_ids.insert(nid);
                }
            }
        }
    }

    let mut nodal_mass_by_node: BTreeMap<u32, f64> = BTreeMap::new();
    for nm in &ext.nodal_masses {
        let m_avg = (nm.mass_x.value() + nm.mass_y.value() + nm.mass_z.value()) / 3.0;
        *nodal_mass_by_node.entry(nm.node_id).or_insert(0.0) += m_avg;
    }

    // 1. Build raw connectivity graph over node IDs actually used by members & surfaces.
    let mut raw_dsu = DisjointSet::new(n_nodes);
    let mut node_member_refs: Vec<Vec<u32>> = vec![Vec::new(); n_nodes];
    let mut node_surface_refs: Vec<Vec<(u32, String)>> = vec![Vec::new(); n_nodes];

    let mut zero_length_members = Vec::new();
    let mut endpoint_pairs: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
    let mut mechanism_release_members = Vec::new();

    for m in &ext.base.members {
        let Some(line) = line_by_id.get(&m.line_id) else {
            continue;
        };
        for win in line.node_ids.windows(2) {
            if let (Some(&ia), Some(&ib)) =
                (node_idx_by_id.get(&win[0]), node_idx_by_id.get(&win[1]))
            {
                raw_dsu.union(ia, ib);
            }
        }
        for &nid in &line.node_ids {
            if let Some(&idx) = node_idx_by_id.get(&nid) {
                node_member_refs[idx].push(m.id);
            }
        }
        if let (Some(&n_start), Some(&n_end)) = (line.node_ids.first(), line.node_ids.last()) {
            let key = (n_start.min(n_end), n_start.max(n_end));
            endpoint_pairs.entry(key).or_default().push(m.id);
            if let (Some(pa), Some(pb)) = (node_map.get(&n_start), node_map.get(&n_end)) {
                let len = euclidean_dist(node_coords(pa), node_coords(pb));
                if len <= config.zero_length_tol_m {
                    zero_length_members.push((m.id, n_start, n_end, len));
                }
            }
        }

        // Check if member hinges create an unrestrained spin or rigid-body release mechanism.
        let s_hinge = m.start_hinge_id.and_then(|id| hinge_by_id.get(&id));
        let e_hinge = m.end_hinge_id.and_then(|id| hinge_by_id.get(&id));
        if let (Some(sh), Some(eh)) = (s_hinge, e_hinge) {
            let both_free_torsion = matches!(sh.torsion_x, RotationalDofBehavior::Free)
                && matches!(eh.torsion_x, RotationalDofBehavior::Free);
            let both_free_axial = matches!(sh.axial_x, TranslationalDofBehavior::Free)
                && matches!(eh.axial_x, TranslationalDofBehavior::Free);
            if both_free_torsion || both_free_axial {
                mechanism_release_members.push((m.id, both_free_torsion, both_free_axial));
            }
        }
    }

    for group in &ext.rigid_body_node_groups {
        for pair in group.windows(2) {
            if let (Some(&a), Some(&b)) =
                (node_idx_by_id.get(&pair[0]), node_idx_by_id.get(&pair[1]))
            {
                raw_dsu.union(a, b);
            }
        }
    }

    let mut surface_axis_mismatches = Vec::new();
    for sf in &ext.surfaces {
        for win in sf.boundary_node_ids.windows(2) {
            if let (Some(&ia), Some(&ib)) =
                (node_idx_by_id.get(&win[0]), node_idx_by_id.get(&win[1]))
            {
                raw_dsu.union(ia, ib);
            }
        }
        if let (Some(&first), Some(&last)) =
            (sf.boundary_node_ids.first(), sf.boundary_node_ids.last())
        {
            if let (Some(&ia), Some(&ib)) = (node_idx_by_id.get(&first), node_idx_by_id.get(&last))
            {
                raw_dsu.union(ia, ib);
            }
        }
        for &nid in &sf.boundary_node_ids {
            if let Some(&idx) = node_idx_by_id.get(&nid) {
                node_surface_refs[idx].push((sf.id, sf.name.clone()));
            }
        }
        if let Some(explicit_x) = sf.local_axes.explicit_x_axis {
            if let Ok((normal, _, _, _)) =
                StructuralSurface::polygon_metrics(&sf.boundary_node_ids, &node_map)
            {
                if let Ok(req_rot_rad) = sap2000_area_rotation_from_explicit_x(
                    normal,
                    explicit_x,
                    sf.local_axes.local_rotation_rad.value(),
                ) {
                    if req_rot_rad.abs() > 1.0e-3
                        && sf.local_axes.local_rotation_rad.value().abs() <= 1.0e-6
                    {
                        surface_axis_mismatches.push((
                            sf.id,
                            sf.name.clone(),
                            explicit_x,
                            req_rot_rad.to_degrees(),
                        ));
                    }
                }
            }
        }
    }

    // 2. Canonicalize raw components deterministically by smallest node_id in each component.
    let mut members_by_raw_root: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    let mut nodes_by_raw_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for idx in 0..n_nodes {
        let root = raw_dsu.find(idx);
        nodes_by_raw_root.entry(root).or_default().push(idx);
    }
    let mut ordered_roots: Vec<usize> = nodes_by_raw_root.keys().copied().collect();
    ordered_roots.sort_by_key(|r| {
        nodes_by_raw_root[r]
            .iter()
            .map(|&idx| nodes[idx].id)
            .min()
            .unwrap_or(u32::MAX)
    });
    let mut root_to_comp_idx: BTreeMap<usize, usize> = BTreeMap::new();
    for (ci, r) in ordered_roots.iter().enumerate() {
        root_to_comp_idx.insert(*r, ci);
    }
    let mut raw_comp_of_idx = vec![0usize; n_nodes];
    for idx in 0..n_nodes {
        raw_comp_of_idx[idx] = root_to_comp_idx[&raw_dsu.find(idx)];
    }

    let mut surfaces_by_comp: BTreeMap<usize, Vec<&StructuralSurface>> = BTreeMap::new();
    for m in &ext.base.members {
        if let Some(line) = line_by_id.get(&m.line_id) {
            if let Some(&first_nid) = line.node_ids.first() {
                if let Some(&idx) = node_idx_by_id.get(&first_nid) {
                    members_by_raw_root
                        .entry(raw_comp_of_idx[idx])
                        .or_default()
                        .push(m.id);
                }
            }
        }
    }
    for sf in &ext.surfaces {
        if let Some(&first_nid) = sf.boundary_node_ids.first() {
            if let Some(&idx) = node_idx_by_id.get(&first_nid) {
                surfaces_by_comp
                    .entry(raw_comp_of_idx[idx])
                    .or_default()
                    .push(sf);
            }
        }
    }

    let mut components = Vec::with_capacity(ordered_roots.len());
    let mut supported_raw_component_count = 0usize;
    let mut floating_raw_component_count = 0usize;
    let mut floating_mass_bearing_component_count = 0usize;
    let mut isolated_orphan_node_count = 0usize;
    let mut significance_breakdown: BTreeMap<String, usize> = BTreeMap::new();

    for (ci, r) in ordered_roots.iter().enumerate() {
        let idxs = &nodes_by_raw_root[r];
        let mut node_ids: Vec<u32> = idxs.iter().map(|&i| nodes[i].id).collect();
        node_ids.sort_unstable();
        let mem_ids = members_by_raw_root.get(&ci).cloned().unwrap_or_default();
        let surf_refs = surfaces_by_comp.get(&ci).cloned().unwrap_or_default();
        let surf_ids: Vec<u32> = surf_refs.iter().map(|s| s.id).collect();
        let surf_classes: BTreeSet<String> = surf_refs
            .iter()
            .map(|s| format!("{:?}", s.classification))
            .collect();
        let sup_nodes = node_ids
            .iter()
            .filter(|nid| supported_node_ids.contains(nid))
            .count();
        let has_support = sup_nodes > 0;
        let mass_kg: f64 = node_ids
            .iter()
            .filter_map(|nid| nodal_mass_by_node.get(nid))
            .sum();

        let significance = if has_support {
            supported_raw_component_count += 1;
            ComponentSignificance::SupportedPrimaryStructure
        } else {
            floating_raw_component_count += 1;
            if mass_kg > 0.0 {
                floating_mass_bearing_component_count += 1;
            }
            if mem_ids.is_empty() && surf_ids.is_empty() {
                isolated_orphan_node_count += 1;
                ComponentSignificance::IsolatedOrphanNode
            } else if mem_ids.is_empty()
                && surf_refs
                    .iter()
                    .all(|s| s.classification == StructuralSurfaceClassification::FloorPlate)
            {
                ComponentSignificance::FloatingFloorPlatePanel
            } else if mem_ids.is_empty() {
                ComponentSignificance::FloatingWallOrGussetPanel
            } else if mem_ids.len() == 1 && surf_ids.is_empty() {
                ComponentSignificance::IsolatedSingleMember
            } else {
                ComponentSignificance::DisconnectedFramingCluster
            }
        };
        let sig_key = serde_json::to_value(significance)
            .ok()
            .and_then(|v| v.as_str().map(ToString::to_string))
            .unwrap_or_else(|| format!("{significance:?}"));
        *significance_breakdown.entry(sig_key).or_insert(0) += 1;

        components.push(ConnectedComponentSummary {
            component_index: ci,
            node_count: node_ids.len(),
            member_count: mem_ids.len(),
            surface_count: surf_ids.len(),
            has_support,
            support_node_count: sup_nodes,
            nodal_mass_kg: mass_kg,
            surface_classifications: surf_classes.into_iter().collect(),
            significance,
            sample_node_ids: node_ids.into_iter().take(8).collect(),
            sample_member_ids: mem_ids.into_iter().take(8).collect(),
            sample_surface_ids: surf_ids.into_iter().take(8).collect(),
        });
    }

    // 3. Spatial near-node search up to `config.near_node_tol_m` and tolerance sensitivity sweep.
    let near_pairs = find_near_node_pairs(nodes, &raw_comp_of_idx, config.near_node_tol_m);
    let cross_pairs: Vec<NearNodePair> = near_pairs
        .into_iter()
        .filter(|p| p.raw_comp_a != p.raw_comp_b)
        .collect();

    let zero_distance_cross_component_pairs = cross_pairs
        .iter()
        .filter(|p| p.distance_m <= 1.0e-9)
        .count();
    let within_coincident_tol_cross_pairs = cross_pairs
        .iter()
        .filter(|p| p.distance_m <= config.coincident_tol_m)
        .count();
    let gap_band_cross_component_pairs = cross_pairs
        .iter()
        .filter(|p| {
            p.distance_m > config.coincident_tol_m && p.distance_m <= config.near_node_tol_m
        })
        .count();

    let count_merged_at = |tol_m: f64| -> (usize, usize) {
        let mut dsu = DisjointSet::new(ordered_roots.len());
        let mut pair_count = 0usize;
        for p in &cross_pairs {
            if p.distance_m <= tol_m {
                pair_count += 1;
                dsu.union(p.raw_comp_a, p.raw_comp_b);
            }
        }
        let mut roots = BTreeSet::new();
        for c in 0..ordered_roots.len() {
            roots.insert(dsu.find(c));
        }
        (roots.len(), pair_count)
    };

    let (coincidence_merged_component_count, _) = count_merged_at(config.coincident_tol_m);
    let band_thresholds = [
        ("0.001 mm (exact duplicate)", 1.0e-6),
        ("0.100 mm (SAP2000 default)", config.coincident_tol_m),
        ("1.000 mm", 0.001),
        ("3.050 mm (half 6mm balsa)", 0.00305),
        ("4.550 mm (member+panel midplane)", 0.00455),
        ("6.050 mm (full 6mm member width)", 0.00605),
        ("9.050 mm (opposite panel clearance)", 0.00905),
        ("12.050 mm (corner gusset/brace)", 0.01205),
        (
            "15.050 mm (outer audit envelope)",
            config.near_node_tol_m.max(0.01505),
        ),
    ];
    let mut distance_band_sensitivity = Vec::new();
    for (label, thr) in band_thresholds {
        if thr <= config.near_node_tol_m + 1.0e-4 {
            let (mc, pc) = count_merged_at(thr);
            distance_band_sensitivity.push(NearNodeBandSummary {
                tolerance_label: label.to_string(),
                upper_distance_m: thr,
                merged_component_count: mc,
                cross_component_pair_count: pc,
            });
        }
    }

    // 4. Construct explicit categorized findings (never auto-repairing!).
    let mut findings = Vec::new();

    if floating_raw_component_count > 0 {
        let finding_id = "TOP-GLOBAL-DISCONNECTED-COMPONENTS".to_string();
        let cat = if let Some(_note) = config.intentional_discontinuity_notes.get(&finding_id) {
            TopologyFindingCategory::IntentionalOrAcceptableDiscontinuity
        } else {
            TopologyFindingCategory::ConfirmedModelingDefect
        };
        findings.push(TopologyConnectionFinding {
            finding_id,
            category: cat,
            kind: "disconnected_structural_graph".to_string(),
            entity_a_type: "structural_model".to_string(),
            entity_a_id: ext.base.metadata.model_name.clone(),
            node_a_id: None,
            node_a_coords_m: None,
            entity_b_type: None,
            entity_b_id: None,
            node_b_id: None,
            node_b_coords_m: None,
            measured_distance_m: None,
            affected_dofs: vec![AffectedDofKind::FullSixDof],
            structural_significance: format!(
                "{} of {} raw node-ID components ({} after {:.3} mm coincidence clustering) lack any continuous path to ground supports; {} carry explicit nodal mass.",
                floating_raw_component_count,
                ordered_roots.len(),
                coincidence_merged_component_count,
                config.coincident_tol_m * 1000.0,
                floating_mass_bearing_component_count,
            ),
            explanation: "Disconnected members and surface panels are not linked via shared nodes or structural solver coupling, creating zero-energy rigid-body mechanisms during modal and time-history solution.".to_string(),
            proposed_correction_options: common_connection_options(3.0),
        });
    }

    // Floor plate floating shells review
    let floor_plate_comps: Vec<&ConnectedComponentSummary> = components
        .iter()
        .filter(|c| c.significance == ComponentSignificance::FloatingFloorPlatePanel)
        .collect();
    if !floor_plate_comps.is_empty() {
        let sample_sf_ids: Vec<String> = floor_plate_comps
            .iter()
            .flat_map(|c| c.sample_surface_ids.iter().map(ToString::to_string))
            .take(10)
            .collect();
        let finding_id = "TOP-FLOOR-PLATES-FLOATING-SHELLS".to_string();
        let cat = if config
            .intentional_discontinuity_notes
            .contains_key(&finding_id)
        {
            TopologyFindingCategory::IntentionalOrAcceptableDiscontinuity
        } else {
            TopologyFindingCategory::ConfirmedModelingDefect
        };
        findings.push(TopologyConnectionFinding {
            finding_id,
            category: cat,
            kind: "architectural_floor_plate_as_disconnected_shell".to_string(),
            entity_a_type: "surface_group".to_string(),
            entity_a_id: sample_sf_ids.join(","),
            node_a_id: floor_plate_comps.first().and_then(|c| c.sample_node_ids.first().copied()),
            node_a_coords_m: None,
            entity_b_type: None,
            entity_b_id: None,
            node_b_id: None,
            node_b_coords_m: None,
            measured_distance_m: None,
            affected_dofs: vec![AffectedDofKind::InPlaneMembrane, AffectedDofKind::OutOfPlaneBending],
            structural_significance: format!(
                "{} floor-plate surfaces are modeled as structural shell elements without shared boundary nodes or slab connections to supporting perimeter beams.",
                floor_plate_comps.len()
            ),
            explanation: "If these floor plates represent non-structural DASK usable-floor-area/clearance envelopes, modeling them as detached structural shells creates unsupported rigid-body mechanisms; if physical diaphragms exist, their material, thickness, and perimeter attachment must be verified.".to_string(),
            proposed_correction_options: vec![
                ProposedCorrectionOption {
                    option_id: "OPT-FLOOR-REMOVE-IF-ARCHITECTURAL".to_string(),
                    title: "Exclude non-structural architectural floor clearance zones from FE stiffness mesh".to_string(),
                    description: "Keep floor plate envelopes in architectural audit metadata without emitting floating FE shell elements.".to_string(),
                    requires_physical_justification: true,
                    required_engineering_evidence: vec![
                        "Competition team confirmation of whether physical floor plates exist in the balsa tower or only stick framing + wall/gusset panels".to_string(),
                    ],
                    engineering_risks: vec![
                        "If physical cardboard/balsa slabs exist in the test specimen, removing them omits true in-plane diaphragm stiffness".to_string(),
                    ],
                },
            ],
        });
    }

    for (m_id, n1, n2, len) in &zero_length_members {
        findings.push(TopologyConnectionFinding {
            finding_id: format!("TOP-ZERO-LEN-M{m_id}"),
            category: TopologyFindingCategory::ConfirmedModelingDefect,
            kind: "zero_length_member".to_string(),
            entity_a_type: "member".to_string(),
            entity_a_id: m_id.to_string(),
            node_a_id: Some(*n1),
            node_a_coords_m: node_map.get(n1).map(|n| node_coords(n)),
            entity_b_type: Some("node".to_string()),
            entity_b_id: Some(n2.to_string()),
            node_b_id: Some(*n2),
            node_b_coords_m: node_map.get(n2).map(|n| node_coords(n)),
            measured_distance_m: Some(*len),
            affected_dofs: vec![AffectedDofKind::FullSixDof],
            structural_significance:
                "Zero-length frame member yields singular local stiffness matrix.".to_string(),
            explanation: "Start and end nodes coincide within zero_length_tol_m.".to_string(),
            proposed_correction_options: Vec::new(),
        });
    }

    let mut duplicate_member_count = 0usize;
    for ((n1, n2), mem_ids) in &endpoint_pairs {
        if mem_ids.len() > 1 {
            duplicate_member_count += mem_ids.len() - 1;
            findings.push(TopologyConnectionFinding {
                finding_id: format!("TOP-DUP-MEM-{n1}-{n2}"),
                category: TopologyFindingCategory::PotentialDefectRequiringReview,
                kind: "duplicate_overlapping_member".to_string(),
                entity_a_type: "member".to_string(),
                entity_a_id: mem_ids[0].to_string(),
                node_a_id: Some(*n1),
                node_a_coords_m: node_map.get(n1).map(|n| node_coords(n)),
                entity_b_type: Some("member".to_string()),
                entity_b_id: Some(mem_ids[1].to_string()),
                node_b_id: Some(*n2),
                node_b_coords_m: node_map.get(n2).map(|n| node_coords(n)),
                measured_distance_m: None,
                affected_dofs: vec![AffectedDofKind::FullSixDof],
                structural_significance: format!(
                    "Duplicate members {:?} share endpoints ({}, {}) and double axial/bending stiffness.",
                    mem_ids, n1, n2
                ),
                explanation: "Overlapping collinear members between identical nodes require verification against intended bundled/doubled balsa members.".to_string(),
                proposed_correction_options: Vec::new(),
            });
        }
    }

    for (sf_id, sf_name, explicit_x, req_deg) in &surface_axis_mismatches {
        findings.push(TopologyConnectionFinding {
            finding_id: format!("TOP-SURF-AXIS-{sf_id}"),
            category: TopologyFindingCategory::ConfirmedModelingDefect,
            kind: "surface_local_axis_mapping_mismatch".to_string(),
            entity_a_type: "surface".to_string(),
            entity_a_id: format!("{sf_id} ({sf_name})"),
            node_a_id: None,
            node_a_coords_m: None,
            entity_b_type: None,
            entity_b_id: None,
            node_b_id: None,
            node_b_coords_m: None,
            measured_distance_m: None,
            affected_dofs: vec![AffectedDofKind::InPlaneMembrane, AffectedDofKind::OutOfPlaneBending],
            structural_significance: format!(
                "Orthotropic surface '{}' specifies explicit_x_axis={:?} requiring SAP2000 local_axis_angle={:.2} deg, while local_rotation_rad=0.",
                sf_name, explicit_x, req_deg
            ),
            explanation: "Mapping orthotropic fiber orientation requires translating explicit_x_axis relative to SAP2000 default area local-1 axis.".to_string(),
            proposed_correction_options: Vec::new(),
        });
    }

    for (m_id, free_torsion, free_axial) in &mechanism_release_members {
        findings.push(TopologyConnectionFinding {
            finding_id: format!("TOP-REL-MECH-{m_id}"),
            category: TopologyFindingCategory::ConfirmedModelingDefect,
            kind: "unintended_release_mechanism".to_string(),
            entity_a_type: "member".to_string(),
            entity_a_id: m_id.to_string(),
            node_a_id: None,
            node_a_coords_m: None,
            entity_b_type: None,
            entity_b_id: None,
            node_b_id: None,
            node_b_coords_m: None,
            measured_distance_m: None,
            affected_dofs: if *free_torsion {
                vec![AffectedDofKind::TorsionAboutAxis]
            } else {
                vec![AffectedDofKind::TranslationalUxUyUz]
            },
            structural_significance: format!(
                "Member {} releases both ends in {} creating an internal mechanism.",
                m_id,
                if *free_axial { "axial translation" } else { "torsion" }
            ),
            explanation: "Both ends of a frame element cannot be simultaneously released for rigid-body axial or torsional motion.".to_string(),
            proposed_correction_options: Vec::new(),
        });
    }

    let describe_node_owner = |idx: usize| -> (String, String) {
        if !node_member_refs[idx].is_empty() {
            ("member".to_string(), node_member_refs[idx][0].to_string())
        } else if !node_surface_refs[idx].is_empty() {
            (
                "surface".to_string(),
                format!(
                    "{} ({})",
                    node_surface_refs[idx][0].0, node_surface_refs[idx][0].1
                ),
            )
        } else {
            ("orphan_node".to_string(), nodes[idx].id.to_string())
        }
    };

    for p in cross_pairs.iter().take(config.max_detailed_gap_findings) {
        let na = &nodes[p.idx_a];
        let nb = &nodes[p.idx_b];
        let (ta, ida) = describe_node_owner(p.idx_a);
        let (tb, idb) = describe_node_owner(p.idx_b);
        let dist_mm = p.distance_m * 1000.0;
        let is_coincident = p.distance_m <= config.coincident_tol_m;
        let finding_id = if is_coincident {
            format!("TOP-COINCIDENT-N{}-N{}", na.id, nb.id)
        } else {
            format!("TOP-GAP-N{}-N{}", na.id, nb.id)
        };

        let category = if config
            .intentional_discontinuity_notes
            .contains_key(&finding_id)
        {
            TopologyFindingCategory::IntentionalOrAcceptableDiscontinuity
        } else if is_coincident {
            TopologyFindingCategory::ConfirmedModelingDefect
        } else if p.distance_m <= 0.0125 {
            TopologyFindingCategory::PotentialDefectRequiringReview
        } else {
            TopologyFindingCategory::UnresolvedCase
        };

        findings.push(TopologyConnectionFinding {
            finding_id,
            category,
            kind: if is_coincident {
                "coincident_unmerged_component_interface".to_string()
            } else {
                "near_coincident_structural_gap".to_string()
            },
            entity_a_type: ta,
            entity_a_id: ida,
            node_a_id: Some(na.id),
            node_a_coords_m: Some(node_coords(na)),
            entity_b_type: Some(tb),
            entity_b_id: Some(idb),
            node_b_id: Some(nb.id),
            node_b_coords_m: Some(node_coords(nb)),
            measured_distance_m: Some(p.distance_m),
            affected_dofs: vec![AffectedDofKind::TranslationalUxUyUz, AffectedDofKind::RotationalRxRyRz],
            structural_significance: format!(
                "Cross-component node pair ({}, {}) separated by {:.3} mm (raw components #{} vs #{}).",
                na.id, nb.id, dist_mm, p.raw_comp_a, p.raw_comp_b
            ),
            explanation: if is_coincident {
                "Nodes share the exact physical coordinate across separate entities without shared node ID or explicit solver joint.".to_string()
            } else {
                format!(
                    "{:.3} mm offset is consistent with CAD face-trim / panel midplane offset or an explicit connection detail; requires physical verification before coupling.",
                    dist_mm
                )
            },
            proposed_correction_options: common_connection_options(dist_mm),
        });
    }

    let mut counts_by_category = BTreeMap::new();
    for f in &findings {
        *counts_by_category
            .entry(f.category.as_str().to_string())
            .or_insert(0) += 1;
    }

    // 5. Strict evidence-based Analysis Suitability Matrix.
    let mut base_blockers = Vec::new();
    if floating_raw_component_count > 0 {
        base_blockers.push(format!(
            "{} floating connected components in raw model ({} after {:.3} mm coincidence clustering)",
            floating_raw_component_count,
            coincidence_merged_component_count,
            config.coincident_tol_m * 1000.0
        ));
    }
    if !zero_length_members.is_empty() {
        base_blockers.push(format!("{} zero-length members", zero_length_members.len()));
    }
    if !mechanism_release_members.is_empty() {
        base_blockers.push(format!(
            "{} members with unstable dual-end releases",
            mechanism_release_members.len()
        ));
    }
    if supported_node_ids.is_empty() {
        base_blockers.push("No ground supports defined".to_string());
    }

    let base_status = if !base_blockers.is_empty() {
        AnalysisSuitabilityStatus::Unsuitable
    } else if findings
        .iter()
        .any(|f| f.category == TopologyFindingCategory::PotentialDefectRequiringReview)
    {
        AnalysisSuitabilityStatus::BlockedMissingEvidence
    } else {
        AnalysisSuitabilityStatus::Suitable
    };
    let dyn_req = vec![
        "Connected kinematic load paths for all load-bearing members and panels (zero floating mechanisms)".to_string(),
        "Verified physical joint constitutive model (rigid vs calibrated semi-rigid) without artificial auto-links".to_string(),
        "Confirmed structural vs non-structural role of floor plate shells".to_string(),
    ];
    let analysis_suitability = [
        "linear_static",
        "modal",
        "linear_time_history",
        "response_spectrum",
    ]
    .into_iter()
    .map(|kind| {
        let mut reasons = base_blockers.clone();
        if kind != "linear_static" && floating_mass_bearing_component_count > 0 {
            reasons.push(format!(
                "{floating_mass_bearing_component_count} floating components carry nodal mass"
            ));
        }
        if !surface_axis_mismatches.is_empty() {
            reasons.push(format!(
                "{} orthotropic surfaces have unmapped explicit_x_axis orientation",
                surface_axis_mismatches.len()
            ));
        }
        AnalysisTypeSuitability {
            analysis_type: kind.to_string(),
            status: base_status,
            blocking_reasons: reasons,
            required_evidence: dyn_req.clone(),
        }
    })
    .collect();

    TopologyAuditReport {
        node_count: n_nodes,
        line_count: ext.base.lines.len(),
        member_count: ext.base.members.len(),
        surface_count: ext.surfaces.len(),
        nodal_support_node_count: supported_node_ids.len(),
        line_support_count: ext.line_supports.len(),
        semi_rigid_joint_count: ext.semi_rigid_joints.len(),
        raw_component_count: ordered_roots.len(),
        supported_raw_component_count,
        floating_raw_component_count,
        floating_mass_bearing_component_count,
        isolated_orphan_node_count,
        coincidence_merged_component_count,
        zero_length_member_count: zero_length_members.len(),
        duplicate_member_count,
        surface_axis_mismatch_count: surface_axis_mismatches.len(),
        mechanism_release_member_count: mechanism_release_members.len(),
        coincident_tol_m: config.coincident_tol_m,
        near_node_tol_m: config.near_node_tol_m,
        zero_distance_cross_component_pairs,
        within_coincident_tol_cross_pairs,
        gap_band_cross_component_pairs,
        distance_band_sensitivity,
        significance_breakdown,
        counts_by_category,
        components,
        findings,
        analysis_suitability,
    }
}

// ============================================================================
// Workstream B — Material Calibration & Provenance
// ============================================================================

/// Explicit evidentiary basis distinguishing real measurements from assumptions.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MaterialEvidenceClass {
    ExperimentallyMeasured,
    ManufacturerProvided,
    PublishedReference,
    EngineeringAssumption,
    UnknownOrUnavailable,
}

/// Property-level material provenance & analysis-requirement record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MaterialPropertyProvenanceEntry {
    pub material_kind: String,
    pub material_id: u32,
    pub material_name: String,
    pub property_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    pub units: String,
    pub provenance_status: InputProvenanceStatus,
    pub evidence_class: MaterialEvidenceClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
    pub required_for_analyses: Vec<String>,
    pub confidence_note: String,
}

/// Constitutive or provenance anomaly detected in model materials/sections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MaterialAnomalyFinding {
    pub finding_id: String,
    pub severity: CheckSeverity,
    pub material_name: String,
    pub description: String,
    pub affected_analyses: Vec<String>,
}

/// Machine-readable material calibration & provenance report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MaterialCalibrationReport {
    pub isotropic_material_count: usize,
    pub orthotropic_material_count: usize,
    pub cross_section_count: usize,
    pub surface_thickness_count: usize,
    pub property_entries: Vec<MaterialPropertyProvenanceEntry>,
    pub anomalies: Vec<MaterialAnomalyFinding>,
    pub missing_experimental_data: Vec<String>,
    pub ready_for_competition_analysis: bool,
}

fn classify_material_evidence(
    status: InputProvenanceStatus,
    comment: Option<&str>,
) -> MaterialEvidenceClass {
    match status {
        InputProvenanceStatus::Measured => {
            if let Some(c) = comment {
                let lc = c.to_ascii_lowercase();
                if lc.contains("datasheet") || lc.contains("manufacturer") || lc.contains("vendor")
                {
                    return MaterialEvidenceClass::ManufacturerProvided;
                }
            }
            MaterialEvidenceClass::ExperimentallyMeasured
        }
        InputProvenanceStatus::Estimated => MaterialEvidenceClass::PublishedReference,
        InputProvenanceStatus::Assumed => MaterialEvidenceClass::EngineeringAssumption,
        InputProvenanceStatus::Unknown => MaterialEvidenceClass::UnknownOrUnavailable,
    }
}

fn push_ortho_entry(
    out: &mut Vec<MaterialPropertyProvenanceEntry>,
    om: &StructuralOrthotropicMaterial,
    prop: &str,
    value: Option<f64>,
    units: &str,
    status: InputProvenanceStatus,
    req: &[&str],
) {
    out.push(MaterialPropertyProvenanceEntry {
        material_kind: "orthotropic".to_string(),
        material_id: om.id,
        material_name: om.name.clone(),
        property_name: prop.to_string(),
        value,
        units: units.to_string(),
        provenance_status: status,
        evidence_class: classify_material_evidence(status, om.comment.as_deref()),
        source_reference: om.comment.clone(),
        required_for_analyses: req.iter().map(|s| s.to_string()).collect(),
        confidence_note: if value.is_none() {
            format!("Property '{prop}' is unset (None)")
        } else if status != InputProvenanceStatus::Measured {
            format!(
                "Property '{prop}' carries {status:?} provenance; experimental test data missing"
            )
        } else {
            "Verified experimental input".to_string()
        },
    });
}

/// Audits all isotropic/orthotropic materials, sections, and thicknesses in `ext`.
pub fn audit_material_calibration(
    ext: &ExtendedStructuralModel,
    external_provenance: &[crate::verification::PropertyProvenanceRecord],
) -> MaterialCalibrationReport {
    let mut entries = Vec::new();
    let mut anomalies = Vec::new();
    let mut missing_data = Vec::new();

    let lookup_iso_status = |mat_id: u32, prop: &str| -> (InputProvenanceStatus, Option<String>) {
        if let Some(rec) = external_provenance.iter().find(|r| {
            (r.entity_type == "material" || r.entity_type == "isotropic_material")
                && (r.entity_id.is_none() || r.entity_id == Some(mat_id))
                && r.property_name == prop
        }) {
            return (rec.status, rec.source_reference.clone());
        }
        (InputProvenanceStatus::Unknown, None)
    };

    for m in &ext.base.materials {
        let all_dyn = vec![
            "linear_static".to_string(),
            "modal".to_string(),
            "linear_time_history".to_string(),
            "response_spectrum".to_string(),
        ];
        for (prop, val, units, req) in [
            (
                "elastic_modulus",
                Some(m.elastic_modulus.value()),
                "Pa",
                all_dyn.as_slice(),
            ),
            (
                "shear_modulus",
                m.shear_modulus.map(|g| g.value()),
                "Pa",
                &all_dyn[0..3],
            ),
            (
                "poisson_ratio",
                Some(m.poisson_ratio.value()),
                "dimensionless",
                all_dyn.as_slice(),
            ),
            (
                "density",
                m.density.map(|d| d.value()),
                "kg/m3",
                &all_dyn[1..4],
            ),
            (
                "unit_weight",
                Some(m.unit_weight.value()),
                "N/m3",
                all_dyn.as_slice(),
            ),
            (
                "yield_strength",
                m.yield_strength.map(|y| y.value()),
                "Pa",
                &["strength_design_check".to_string()],
            ),
        ] {
            let (st, src) = lookup_iso_status(m.id, prop);
            let effective_st = if val.is_none() {
                InputProvenanceStatus::Unknown
            } else {
                st
            };
            entries.push(MaterialPropertyProvenanceEntry {
                material_kind: "isotropic".to_string(),
                material_id: m.id,
                material_name: m.name.clone(),
                property_name: prop.to_string(),
                value: val,
                units: units.to_string(),
                provenance_status: effective_st,
                evidence_class: classify_material_evidence(
                    effective_st,
                    src.as_deref().or(m.comment.as_deref()),
                ),
                source_reference: src.or_else(|| m.comment.clone()),
                required_for_analyses: req.to_vec(),
                confidence_note: if val.is_none() {
                    format!(
                        "Missing value for '{prop}' on isotropic material '{}'",
                        m.name
                    )
                } else if effective_st != InputProvenanceStatus::Measured {
                    format!(
                        "No measured coupon record attached for '{}' on '{}'",
                        prop, m.name
                    )
                } else {
                    "Measured property verified".to_string()
                },
            });
            if val.is_none() || effective_st != InputProvenanceStatus::Measured {
                missing_data.push(format!(
                    "isotropic_material '{}' ({}) -> {}",
                    m.name, m.id, prop
                ));
            }
        }

        // Check isotropic G = E / (2*(1+nu)) compatibility!
        if let Some(g) = m.shear_modulus {
            let g_iso = m.elastic_modulus.value() / (2.0 * (1.0 + m.poisson_ratio.value()));
            let rel_err = (g.value() - g_iso).abs() / g_iso.max(1.0);
            if rel_err > 0.02 {
                anomalies.push(MaterialAnomalyFinding {
                    finding_id: format!("MAT-ISO-G-MISMATCH-{}", m.id),
                    severity: CheckSeverity::Critical,
                    material_name: m.name.clone(),
                    description: format!(
                        "Isotropic material '{}' declares G={:.3e} Pa, deviating {:.2}% from E/(2*(1+nu))={:.3e} Pa. Note: CSI SAP2000 SetMPIsotropic ignores declared G and computes G_iso={:.3e} Pa (7x stiffer in torsion for balsa!).",
                        m.name,
                        g.value(),
                        rel_err * 100.0,
                        g_iso,
                        g_iso
                    ),
                    affected_analyses: all_dyn,
                });
            }
        }

        if let Some(rho) = m.density {
            let gamma_expected = rho.value() * STANDARD_GRAVITY_M_S2;
            let rel = (m.unit_weight.value() - gamma_expected).abs() / gamma_expected.max(1.0);
            if rel > 0.02 {
                anomalies.push(MaterialAnomalyFinding {
                    finding_id: format!("MAT-ISO-RHO-GAMMA-{}", m.id),
                    severity: CheckSeverity::Error,
                    material_name: m.name.clone(),
                    description: format!(
                        "Density {:.3} kg/m3 vs unit_weight {:.3} N/m3 mismatch ({:.2}%).",
                        rho.value(),
                        m.unit_weight.value(),
                        rel * 100.0
                    ),
                    affected_analyses: vec![
                        "modal".into(),
                        "linear_time_history".into(),
                        "response_spectrum".into(),
                    ],
                });
            }
        }
    }

    for om in &ext.orthotropic_materials {
        let pp = om.property_provenance.clone().unwrap_or_else(|| {
            OrthotropicPropertyProvenance::uniform(
                om.provenance.unwrap_or(InputProvenanceStatus::Unknown),
            )
        });
        let shell_req = &[
            "linear_static",
            "modal",
            "linear_time_history",
            "response_spectrum",
        ];
        push_ortho_entry(
            &mut entries,
            om,
            "e1",
            Some(om.e1.value()),
            "Pa",
            pp.e1,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "e2",
            Some(om.e2.value()),
            "Pa",
            pp.e2,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "e3",
            om.e3.map(|v| v.value()),
            "Pa",
            pp.e3,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "g12",
            Some(om.g12.value()),
            "Pa",
            pp.g12,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "g13",
            om.g13.map(|v| v.value()),
            "Pa",
            pp.g13,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "g23",
            om.g23.map(|v| v.value()),
            "Pa",
            pp.g23,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "nu12",
            Some(om.nu12.value()),
            "dimensionless",
            pp.nu12,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "nu13",
            om.nu13.map(|v| v.value()),
            "dimensionless",
            pp.nu13,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "nu23",
            om.nu23.map(|v| v.value()),
            "dimensionless",
            pp.nu23,
            shell_req,
        );
        push_ortho_entry(
            &mut entries,
            om,
            "density",
            om.density.map(|v| v.value()),
            "kg/m3",
            pp.density,
            &shell_req[1..],
        );
        push_ortho_entry(
            &mut entries,
            om,
            "parallel_strength",
            om.parallel_strength.map(|v| v.value()),
            "Pa",
            pp.parallel_strength,
            &["strength_design_check"],
        );
        push_ortho_entry(
            &mut entries,
            om,
            "perpendicular_strength",
            om.perpendicular_strength.map(|v| v.value()),
            "Pa",
            pp.perpendicular_strength,
            &["strength_design_check"],
        );
        push_ortho_entry(
            &mut entries,
            om,
            "shear_strength",
            om.shear_strength.map(|v| v.value()),
            "Pa",
            pp.shear_strength,
            &["strength_design_check"],
        );

        for (fname, fst) in pp.non_measured_fields() {
            missing_data.push(format!(
                "orthotropic_material '{}' ({}) -> {} ({:?})",
                om.name, om.id, fname, fst
            ));
        }

        // Flag missing or potentially auto-substituted constants without measured provenance.
        if om.e3.is_none()
            || om.g13.is_none()
            || om.g23.is_none()
            || om.nu13.is_none()
            || om.nu23.is_none()
        {
            anomalies.push(MaterialAnomalyFinding {
                finding_id: format!("MAT-ORTHO-INCOMPLETE-3D-{}", om.id),
                severity: CheckSeverity::Critical,
                material_name: om.name.clone(),
                description: format!(
                    "Orthotropic material '{}' omits out-of-plane 3D constants (e3={:?}, g13={:?}, g23={:?}, nu13={:?}, nu23={:?}); silent fallback to E2/G12/nu12 is prohibited.",
                    om.name, om.e3.is_some(), om.g13.is_some(), om.g23.is_some(), om.nu13.is_some(), om.nu23.is_some()
                ),
                affected_analyses: vec!["sap2000_set_mp_orthotropic".into(), "linear_static".into(), "modal".into()],
            });
        }
        let suspect_pairs = [
            (
                "e3==e2",
                om.e3
                    .is_some_and(|v| (v.value() - om.e2.value()).abs() < 1e-6)
                    && pp.e3 != InputProvenanceStatus::Measured,
            ),
            (
                "g13==g12",
                om.g13
                    .is_some_and(|v| (v.value() - om.g12.value()).abs() < 1e-6)
                    && pp.g13 != InputProvenanceStatus::Measured,
            ),
            (
                "g23==g12",
                om.g23
                    .is_some_and(|v| (v.value() - om.g12.value()).abs() < 1e-6)
                    && pp.g23 != InputProvenanceStatus::Measured,
            ),
            (
                "nu13==nu12",
                om.nu13
                    .is_some_and(|v| (v.value() - om.nu12.value()).abs() < 1e-9)
                    && pp.nu13 != InputProvenanceStatus::Measured,
            ),
            (
                "nu23==nu12",
                om.nu23
                    .is_some_and(|v| (v.value() - om.nu12.value()).abs() < 1e-9)
                    && pp.nu23 != InputProvenanceStatus::Measured,
            ),
        ];
        let matched_suspects: Vec<&str> = suspect_pairs
            .into_iter()
            .filter_map(|(k, b)| b.then_some(k))
            .collect();
        if !matched_suspects.is_empty() {
            anomalies.push(MaterialAnomalyFinding {
                finding_id: format!("MAT-ORTHO-SUSPECTED-SUBSTITUTION-{}", om.id),
                severity: CheckSeverity::Error,
                material_name: om.name.clone(),
                description: format!(
                    "Orthotropic material '{}' has potentially substituted unmeasured directional constants: {}.",
                    om.name,
                    matched_suspects.join(", ")
                ),
                affected_analyses: vec!["linear_static".into(), "modal".into(), "linear_time_history".into()],
            });
        }
        if let Err(err) = om.validate() {
            anomalies.push(MaterialAnomalyFinding {
                finding_id: format!("MAT-ORTHO-INVALID-TENSOR-{}", om.id),
                severity: CheckSeverity::Critical,
                material_name: om.name.clone(),
                description: format!("Orthotropic constitutive validation failed: {err}"),
                affected_analyses: vec!["all".into()],
            });
        }
    }

    for thk in &ext.surface_thicknesses {
        let st = thk.provenance.unwrap_or(InputProvenanceStatus::Unknown);
        if st != InputProvenanceStatus::Measured {
            missing_data.push(format!(
                "surface_thickness '{}' ({}) -> thickness ({:?})",
                thk.name, thk.id, st
            ));
        }
    }

    let critical_missing_elastic_or_mass = entries.iter().any(|e| {
        matches!(
            e.property_name.as_str(),
            "elastic_modulus" | "poisson_ratio" | "density" | "e1" | "e2" | "g12" | "nu12"
        ) && e.provenance_status != InputProvenanceStatus::Measured
    });
    let critical_anomaly = anomalies
        .iter()
        .any(|a| a.severity == CheckSeverity::Critical);

    MaterialCalibrationReport {
        isotropic_material_count: ext.base.materials.len(),
        orthotropic_material_count: ext.orthotropic_materials.len(),
        cross_section_count: ext.base.cross_sections.len(),
        surface_thickness_count: ext.surface_thicknesses.len(),
        property_entries: entries,
        anomalies,
        missing_experimental_data: missing_data,
        ready_for_competition_analysis: !critical_missing_elastic_or_mass && !critical_anomaly,
    }
}

// ============================================================================
// Workstream C — Real KYH Earthquake Records
// ============================================================================

/// High-level engineering validity classification of an accelerogram record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EarthquakeRecordClass {
    OfficialCompetitionRecord,
    MeasuredShakeTable,
    SyntheticSoftwareTest,
    PlaceholderOrUnmeasured,
    InvalidOrCorrupted,
}

/// Optional external provenance & processing metadata supplied alongside an accelerogram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EarthquakeRecordMetadata {
    pub accelerogram_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_record_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url_or_archive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intended_excitation_axis: Option<ExcitationAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_corrected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_history: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_factor_applied: Option<f64>,
}

/// Detailed validation record for one ground-motion time history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EarthquakeRecordValidationEntry {
    pub accelerogram_id: u32,
    pub name: String,
    pub record_class: EarthquakeRecordClass,
    pub source_kind: AccelerogramSourceKind,
    pub provenance: InputProvenanceStatus,
    pub source_unit: AccelerationUnitTag,
    pub sample_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dt_s: Option<f64>,
    pub dt_uniform: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dt_min_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dt_max_s: Option<f64>,
    pub duration_s: f64,
    pub min_accel_mps2: f64,
    pub max_accel_mps2: f64,
    pub pga_g: f64,
    pub has_non_finite: bool,
    pub has_duplicate_timestamps: bool,
    pub record_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<EarthquakeRecordMetadata>,
    pub issues: Vec<String>,
    pub valid_for_software_test: bool,
    pub valid_for_competition_evidence: bool,
}

/// Time-history case compatibility and excitation-axis verification entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeHistoryCaseAuditEntry {
    pub case_id: u32,
    pub case_name: String,
    pub accelerogram_id: u32,
    pub configured_axis: ExcitationAxis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_axis: Option<ExcitationAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_matches_expected: Option<bool>,
    pub case_time_step_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_dt_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_step_ratio: Option<f64>,
    pub case_duration_s: f64,
    pub record_duration_s: f64,
    pub scale_factor: f64,
    pub issues: Vec<String>,
}

/// Complete real-earthquake-record audit report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EarthquakeInputAuditReport {
    pub record_count: usize,
    pub case_count: usize,
    pub records: Vec<EarthquakeRecordValidationEntry>,
    pub cases: Vec<TimeHistoryCaseAuditEntry>,
    pub official_records_present: bool,
    pub real_competition_analysis_blocked: bool,
    pub blocking_reasons: Vec<String>,
}

/// Computes canonical SHA-256 over the waveform values (independent of record name/id).
fn waveform_sha256(acc: &AccelerationTimeHistory) -> String {
    let mut h = Sha256::new();
    for s in &acc.samples {
        h.update(s.time.value().to_le_bytes());
        h.update(s.acceleration.value().to_le_bytes());
    }
    hex::encode(h.finalize())
}

/// Validates a single ground-motion accelerogram strictly without modifying or rescaling it.
pub fn validate_earthquake_record(
    acc: &AccelerationTimeHistory,
    meta: Option<&EarthquakeRecordMetadata>,
    allow_synthetic_for_software_test: bool,
) -> EarthquakeRecordValidationEntry {
    let mut issues = Vec::new();
    let sample_count = acc.samples.len();
    let has_non_finite = acc
        .samples
        .iter()
        .any(|s| !s.time.is_finite() || !s.acceleration.is_finite());

    let mut has_duplicate_timestamps = false;
    let mut non_monotonic = false;
    let mut dts = Vec::new();
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;

    for (idx, s) in acc.samples.iter().enumerate() {
        let a = s.acceleration.value();
        if a.is_finite() {
            min_a = min_a.min(a);
            max_a = max_a.max(a);
        }
        if idx > 0 && !has_non_finite {
            let dt = s.time.value() - acc.samples[idx - 1].time.value();
            if dt.abs() <= 1.0e-15 {
                has_duplicate_timestamps = true;
            } else if dt < 0.0 {
                non_monotonic = true;
            } else {
                dts.push(dt);
            }
        }
    }
    if min_a == f64::INFINITY {
        min_a = 0.0;
        max_a = 0.0;
    }

    if sample_count < 2 {
        issues.push(format!(
            "Record '{}' has fewer than 2 samples ({sample_count})",
            acc.name
        ));
    }
    if has_non_finite {
        issues.push(format!(
            "Record '{}' contains NaN or infinite time/acceleration values",
            acc.name
        ));
    }
    if has_duplicate_timestamps {
        issues.push(format!(
            "Record '{}' contains duplicate timestamps (dt == 0)",
            acc.name
        ));
    }
    if non_monotonic {
        issues.push(format!(
            "Record '{}' has non-monotonic decreasing timestamps",
            acc.name
        ));
    }
    if let Err(err) = acc.validate() {
        issues.push(format!("Core schema validation error: {err}"));
    }

    let (dt_min, dt_max, dt_uniform, dt_nom) = if dts.is_empty() {
        (None, None, false, None)
    } else {
        let mn = dts.iter().copied().fold(f64::INFINITY, f64::min);
        let mx = dts.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let uniform = (mx - mn) <= 1.0e-6 * mx.max(1.0e-6);
        (Some(mn), Some(mx), uniform, Some(dts[0]))
    };

    let duration_s = if sample_count >= 2 && !has_non_finite {
        (acc.samples.last().unwrap().time.value() - acc.samples[0].time.value()).max(0.0)
    } else {
        0.0
    };
    let peak_abs = min_a.abs().max(max_a.abs());
    let pga_g = peak_abs / STANDARD_GRAVITY_M_S2;

    if acc
        .source_reference
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        issues.push("Missing source_reference (original download/archive reference)".to_string());
    }

    let name_looks_placeholder = acc.name.to_ascii_uppercase().contains("PLACEHOLDER")
        || acc.name.to_ascii_uppercase().contains("UNMEASURED");

    let numeric_valid = sample_count >= 2
        && !has_non_finite
        && !has_duplicate_timestamps
        && !non_monotonic
        && peak_abs > 0.0;

    let record_class = if !numeric_valid {
        EarthquakeRecordClass::InvalidOrCorrupted
    } else if name_looks_placeholder
        || matches!(
            acc.source_kind,
            AccelerogramSourceKind::Unknown | AccelerogramSourceKind::Assumed
        )
    {
        EarthquakeRecordClass::PlaceholderOrUnmeasured
    } else {
        match acc.source_kind {
            AccelerogramSourceKind::OfficialRecord => {
                if acc.provenance == InputProvenanceStatus::Measured {
                    EarthquakeRecordClass::OfficialCompetitionRecord
                } else {
                    EarthquakeRecordClass::PlaceholderOrUnmeasured
                }
            }
            AccelerogramSourceKind::Measured => EarthquakeRecordClass::MeasuredShakeTable,
            AccelerogramSourceKind::SyntheticTest => EarthquakeRecordClass::SyntheticSoftwareTest,
            AccelerogramSourceKind::Assumed | AccelerogramSourceKind::Unknown => {
                EarthquakeRecordClass::PlaceholderOrUnmeasured
            }
        }
    };

    let valid_for_competition_evidence = numeric_valid
        && matches!(
            record_class,
            EarthquakeRecordClass::OfficialCompetitionRecord
                | EarthquakeRecordClass::MeasuredShakeTable
        )
        && acc.provenance == InputProvenanceStatus::Measured
        && acc
            .source_reference
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    let valid_for_software_test = valid_for_competition_evidence
        || (allow_synthetic_for_software_test
            && numeric_valid
            && record_class == EarthquakeRecordClass::SyntheticSoftwareTest);

    if !valid_for_competition_evidence {
        issues.push(format!(
            "Record '{}' classified as {:?} (source_kind={:?}, provenance={:?}); NOT valid as official KYH competition evidence.",
            acc.name, record_class, acc.source_kind, acc.provenance
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(acc.name.as_bytes());
    hasher.update(format!("{:?}", acc.source_unit).as_bytes());
    hasher.update(waveform_sha256(acc).as_bytes());
    let record_sha256 = hex::encode(hasher.finalize());

    EarthquakeRecordValidationEntry {
        accelerogram_id: acc.id,
        name: acc.name.clone(),
        record_class,
        source_kind: acc.source_kind,
        provenance: acc.provenance,
        source_unit: acc.source_unit,
        sample_count,
        dt_s: dt_nom,
        dt_uniform,
        dt_min_s: dt_min,
        dt_max_s: dt_max,
        duration_s,
        min_accel_mps2: min_a,
        max_accel_mps2: max_a,
        pga_g,
        has_non_finite,
        has_duplicate_timestamps,
        record_sha256,
        metadata: meta.cloned(),
        issues,
        valid_for_software_test,
        valid_for_competition_evidence,
    }
}

/// Audits all accelerograms and time-history analysis cases in `ext`.
pub fn audit_earthquake_inputs(
    ext: &ExtendedStructuralModel,
    metadata: &[EarthquakeRecordMetadata],
    expected_shake_axis: Option<ExcitationAxis>,
    allow_synthetic_for_software_test: bool,
) -> EarthquakeInputAuditReport {
    let meta_by_id: BTreeMap<u32, &EarthquakeRecordMetadata> =
        metadata.iter().map(|m| (m.accelerogram_id, m)).collect();
    let mut records = Vec::with_capacity(ext.accelerograms.len());
    let mut waveform_hashes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut record_by_id: BTreeMap<u32, EarthquakeRecordValidationEntry> = BTreeMap::new();

    for acc in &ext.accelerograms {
        let entry = validate_earthquake_record(
            acc,
            meta_by_id.get(&acc.id).copied(),
            allow_synthetic_for_software_test,
        );
        waveform_hashes
            .entry(waveform_sha256(acc))
            .or_default()
            .push(acc.name.clone());
        record_by_id.insert(acc.id, entry.clone());
        records.push(entry);
    }

    let mut blocking_reasons = Vec::new();
    for (wh, names) in &waveform_hashes {
        if names.len() > 1 {
            let msg = format!(
                "Identical ground-motion samples shared across distinct records {:?} (waveform_sha256={}...)",
                names,
                &wh[..12.min(wh.len())]
            );
            blocking_reasons.push(msg.clone());
            for r in &mut records {
                if names.contains(&r.name) {
                    r.issues.push(msg.clone());
                }
            }
        }
    }

    let th_setting_by_id: BTreeMap<u32, &crate::StructuralTimeHistoryAnalysisSettings> = ext
        .time_history_analysis_settings
        .iter()
        .map(|s| (s.id, s))
        .collect();

    let mut cases = Vec::new();
    for thc in &ext.time_history_cases {
        let setting = th_setting_by_id.get(&thc.analysis_setting_id);
        for ex in &thc.excitations {
            let mut c_issues = Vec::new();
            let rec = record_by_id.get(&ex.accelerogram_id);
            let case_dt = setting.map(|s| s.time_step.value()).unwrap_or(0.0);
            let case_dur = setting.map(|s| s.duration.value()).unwrap_or(0.0);
            let rec_dt = rec.and_then(|r| r.dt_s);
            let rec_dur = rec.map(|r| r.duration_s).unwrap_or(0.0);
            let dt_ratio = rec_dt.and_then(|rdt| (rdt > 0.0).then_some(case_dt / rdt));

            let axis_matches = expected_shake_axis.map(|exp| exp == ex.direction);
            if let Some(false) = axis_matches {
                let msg = format!(
                    "Time-history case '{}' applies excitation along {:?} instead of expected competition axis {:?}",
                    thc.name, ex.direction, expected_shake_axis.unwrap()
                );
                c_issues.push(msg.clone());
                blocking_reasons.push(msg);
            }
            if let Some(rdt) = rec_dt {
                if (case_dt - rdt).abs() > 1.0e-6 {
                    let msg = format!(
                        "Case '{}' analysis dt={:.6} s differs from record '{}' dt={:.6} s (ratio={:.3})",
                        thc.name,
                        case_dt,
                        rec.map(|r| r.name.as_str()).unwrap_or("?"),
                        rdt,
                        case_dt / rdt
                    );
                    c_issues.push(msg);
                }
            }
            if case_dur > rec_dur + 1.0e-6 {
                c_issues.push(format!(
                    "Case '{}' requested duration ({:.3} s) exceeds record duration ({:.3} s); SAP2000 pads trailing time with zeros",
                    thc.name, case_dur, rec_dur
                ));
            }
            if ex.scale_factor.value() <= 0.0 || !ex.scale_factor.value().is_finite() {
                c_issues.push(format!("Invalid scale_factor {}", ex.scale_factor.value()));
            }
            if let Some(r) = rec {
                if !r.valid_for_competition_evidence {
                    blocking_reasons.push(format!(
                        "Case '{}' references non-official/unmeasured record '{}' ({:?})",
                        thc.name, r.name, r.record_class
                    ));
                }
            } else {
                let msg = format!(
                    "Case '{}' references missing accelerogram {}",
                    thc.name, ex.accelerogram_id
                );
                c_issues.push(msg.clone());
                blocking_reasons.push(msg);
            }

            cases.push(TimeHistoryCaseAuditEntry {
                case_id: thc.id,
                case_name: thc.name.clone(),
                accelerogram_id: ex.accelerogram_id,
                configured_axis: ex.direction,
                expected_axis: expected_shake_axis,
                axis_matches_expected: axis_matches,
                case_time_step_s: case_dt,
                record_dt_s: rec_dt,
                time_step_ratio: dt_ratio,
                case_duration_s: case_dur,
                record_duration_s: rec_dur,
                scale_factor: ex.scale_factor.value(),
                issues: c_issues,
            });
        }
    }

    let official_records_present =
        !records.is_empty() && records.iter().any(|r| r.valid_for_competition_evidence);
    let all_records_valid_for_competition =
        !records.is_empty() && records.iter().all(|r| r.valid_for_competition_evidence);

    if records.is_empty() {
        blocking_reasons.push("No accelerogram records present in structural model".to_string());
    } else if !all_records_valid_for_competition {
        blocking_reasons.push(
            "One or more earthquake records are placeholder/synthetic/unmeasured; official competition KYH1/KYH2/KYH3 inputs are missing."
                .to_string(),
        );
    }

    let real_competition_analysis_blocked =
        !all_records_valid_for_competition || !blocking_reasons.is_empty();

    EarthquakeInputAuditReport {
        record_count: records.len(),
        case_count: cases.len(),
        records,
        cases,
        official_records_present,
        real_competition_analysis_blocked,
        blocking_reasons,
    }
}

// ============================================================================
// Workstream D — End-to-End Engineering Verification & Acceptance Gates (A–E)
// ============================================================================

/// Standardized readiness gate verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GateStatusKind {
    Pass,
    Blocked,
    NeedsEngineeringReview,
    Fail,
}

/// Verification-separation status isolating software success from physical validity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageValidityStatus {
    Verified,
    Failed,
    Blocked,
    NotExecuted,
}

/// Mandatory separation between pipeline execution, model consistency, data validity,
/// numerical verification, and final engineering acceptance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationSeparationSummary {
    pub software_execution: StageValidityStatus,
    pub model_consistency: StageValidityStatus,
    pub input_data_validity: StageValidityStatus,
    pub numerical_verification: StageValidityStatus,
    pub engineering_acceptance: StageValidityStatus,
}

/// Readback consistency evidence collected from the host FE solver.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReadbackConsistencySummary {
    pub readback_executed: bool,
    pub readback_passed: bool,
    pub mismatches: Vec<String>,
}

/// Optional live or checked solver modal/numerical observations for Gate D.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
pub struct SolverNumericalObservations {
    pub solver_executed: bool,
    pub solver_succeeded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_modal_frequency_hz: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance_sealed: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numerical_anomalies: Vec<String>,
}

/// Verdict for a single competition engineering readiness gate (A–E).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EngineeringGateVerdict {
    pub gate_id: String,
    pub title: String,
    pub status: GateStatusKind,
    pub rationale: String,
    pub blocking_reasons: Vec<String>,
    pub required_evidence: Vec<String>,
}

/// Complete machine-readable DASK readiness summary combining Workstreams A–D.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskEngineeringReadinessSummary {
    pub schema_version: String,
    pub model_name: String,
    pub model_sha256: String,
    pub topology: TopologyAuditReport,
    pub materials: MaterialCalibrationReport,
    pub earthquake_inputs: EarthquakeInputAuditReport,
    pub verification_separation: VerificationSeparationSummary,
    pub gates: Vec<EngineeringGateVerdict>,
    pub overall_engineering_checked: bool,
}

/// Evaluates Gates A through E fail-closed across topology, material, earthquake,
/// readback/numerical, and final CEMP Level 7 human-reviewed acceptance evidence.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_engineering_readiness_gates(
    ext: &ExtendedStructuralModel,
    topology_cfg: &TopologyAuditConfig,
    verification_ctx: &VerificationEvidenceContext,
    eq_metadata: &[EarthquakeRecordMetadata],
    expected_shake_axis: Option<ExcitationAxis>,
    allow_synthetic_for_software_test: bool,
    readback: &ReadbackConsistencySummary,
    numerical: &SolverNumericalObservations,
    cemp_report: Option<&StructuralVerificationReport>,
) -> DaskEngineeringReadinessSummary {
    let model_sha256 = ext
        .canonical_sha256()
        .unwrap_or_else(|_| "UNSERIALIZABLE_MODEL".to_string());
    let topology = audit_physical_topology(ext, topology_cfg);
    let materials = audit_material_calibration(ext, &verification_ctx.provenance_records);
    let earthquake_inputs = audit_earthquake_inputs(
        ext,
        eq_metadata,
        expected_shake_axis,
        allow_synthetic_for_software_test,
    );

    // Gate A — Physical Topology
    let mut gate_a_blockers = Vec::new();
    let confirmed_defects = topology
        .findings
        .iter()
        .filter(|f| f.category == TopologyFindingCategory::ConfirmedModelingDefect)
        .count();
    let potential_defects = topology
        .findings
        .iter()
        .filter(|f| f.category == TopologyFindingCategory::PotentialDefectRequiringReview)
        .count();
    let unresolved = topology
        .findings
        .iter()
        .filter(|f| f.category == TopologyFindingCategory::UnresolvedCase)
        .count();

    if topology.floating_raw_component_count > 0 {
        gate_a_blockers.push(format!(
            "{} disconnected raw components ({} after coincidence merge)",
            topology.floating_raw_component_count, topology.coincidence_merged_component_count
        ));
    }
    if confirmed_defects > 0 {
        gate_a_blockers.push(format!("{confirmed_defects} confirmed modeling defects"));
    }
    if potential_defects > 0 || unresolved > 0 {
        gate_a_blockers.push(format!(
            "{potential_defects} potential defects requiring review and {unresolved} unresolved discontinuity cases"
        ));
    }
    let gate_a_status =
        if topology.floating_raw_component_count > 0 || confirmed_defects > 0 || unresolved > 0 {
            GateStatusKind::Blocked
        } else if potential_defects > 0 {
            GateStatusKind::NeedsEngineeringReview
        } else {
            GateStatusKind::Pass
        };

    // Gate B — Material Calibration
    let mut gate_b_blockers = Vec::new();
    if !materials.ready_for_competition_analysis {
        if !materials.missing_experimental_data.is_empty() {
            gate_b_blockers.push(format!(
                "{} material/thickness properties lack measured experimental provenance",
                materials.missing_experimental_data.len()
            ));
        }
        for anom in &materials.anomalies {
            gate_b_blockers.push(format!("{}: {}", anom.finding_id, anom.description));
        }
    }
    let gate_b_status = if !materials.ready_for_competition_analysis {
        GateStatusKind::Blocked
    } else if !materials.anomalies.is_empty() {
        GateStatusKind::NeedsEngineeringReview
    } else {
        GateStatusKind::Pass
    };

    // Gate C — Real KYH Inputs
    let gate_c_status = if earthquake_inputs.real_competition_analysis_blocked
        || !earthquake_inputs.official_records_present
    {
        GateStatusKind::Blocked
    } else {
        GateStatusKind::Pass
    };

    // Gate D — Solver & Numerical Verification
    let mut gate_d_blockers = Vec::new();
    if !readback.readback_executed {
        gate_d_blockers.push("Solver model readback comparison has not been executed".to_string());
    } else if !readback.readback_passed {
        gate_d_blockers.push(format!(
            "Solver readback mismatch(es): {}",
            readback.mismatches.join("; ")
        ));
    }
    if !numerical.solver_executed {
        gate_d_blockers.push("FE solver execution has not run on this revision".to_string());
    } else if !numerical.solver_succeeded {
        gate_d_blockers.push("FE solver execution failed".to_string());
    }
    if let Some(f1) = numerical.first_modal_frequency_hz {
        if !f1.is_finite() || f1 <= 0.0 {
            gate_d_blockers.push(format!(
                "First modal frequency f1={f1} Hz indicates zero-energy/rigid-body mechanism"
            ));
        }
    }
    if numerical.provenance_sealed == Some(false) {
        gate_d_blockers.push("Analysis provenance SHA-256 seal is invalid or unsealed".to_string());
    }
    for anom in &numerical.numerical_anomalies {
        gate_d_blockers.push(anom.clone());
    }
    let gate_d_status = if !readback.readback_executed || !numerical.solver_executed {
        GateStatusKind::Blocked
    } else if !readback.readback_passed
        || !numerical.solver_succeeded
        || numerical
            .first_modal_frequency_hz
            .is_some_and(|f| !f.is_finite() || f <= 0.0)
        || !numerical.numerical_anomalies.is_empty()
        || numerical.provenance_sealed == Some(false)
    {
        GateStatusKind::Fail
    } else {
        GateStatusKind::Pass
    };

    // Gate E — Engineering Acceptance (strict fail-closed conjunction!)
    let mut gate_e_blockers = Vec::new();
    if gate_a_status != GateStatusKind::Pass {
        gate_e_blockers.push(format!("Gate A is {:?}, not Pass", gate_a_status));
    }
    if gate_b_status != GateStatusKind::Pass {
        gate_e_blockers.push(format!("Gate B is {:?}, not Pass", gate_b_status));
    }
    if gate_c_status != GateStatusKind::Pass {
        gate_e_blockers.push(format!("Gate C is {:?}, not Pass", gate_c_status));
    }
    if gate_d_status != GateStatusKind::Pass {
        gate_e_blockers.push(format!("Gate D is {:?}, not Pass", gate_d_status));
    }
    let valid_review = has_valid_hash_review(verification_ctx.human_review.as_ref(), &model_sha256);
    if !valid_review {
        gate_e_blockers.push(
            "Valid hash-bound HumanEngineeringReview approving this model_sha256 is absent"
                .to_string(),
        );
    }
    if let Some(rep) = cemp_report {
        if rep.promotion.gate_status != GateStatus::Promoted
            || rep.promotion.achieved_level != VerificationLevel::EngineeringChecked
        {
            gate_e_blockers.push(format!(
                "CEMP verification report not promoted (gate={:?}, level={:?})",
                rep.promotion.gate_status, rep.promotion.achieved_level
            ));
        }
    } else {
        gate_e_blockers.push("StructuralVerificationReport has not been evaluated".to_string());
    }

    let overall_engineering_checked = gate_e_blockers.is_empty();
    let gate_e_status = if overall_engineering_checked {
        GateStatusKind::Pass
    } else {
        GateStatusKind::Blocked
    };

    let software_execution = if !numerical.solver_executed {
        StageValidityStatus::NotExecuted
    } else if numerical.solver_succeeded {
        StageValidityStatus::Verified
    } else {
        StageValidityStatus::Failed
    };
    let model_consistency = if !readback.readback_executed {
        StageValidityStatus::NotExecuted
    } else if readback.readback_passed {
        StageValidityStatus::Verified
    } else {
        StageValidityStatus::Failed
    };
    let input_data_validity = if gate_a_status == GateStatusKind::Pass
        && gate_b_status == GateStatusKind::Pass
        && gate_c_status == GateStatusKind::Pass
    {
        StageValidityStatus::Verified
    } else {
        StageValidityStatus::Blocked
    };
    let numerical_verification = match gate_d_status {
        GateStatusKind::Pass => StageValidityStatus::Verified,
        GateStatusKind::Fail => StageValidityStatus::Failed,
        _ => {
            if !numerical.solver_executed {
                StageValidityStatus::NotExecuted
            } else {
                StageValidityStatus::Blocked
            }
        }
    };
    let engineering_acceptance = if overall_engineering_checked {
        StageValidityStatus::Verified
    } else {
        StageValidityStatus::Blocked
    };

    let gates = vec![
        EngineeringGateVerdict {
            gate_id: "Gate A".to_string(),
            title: "Physical Topology".to_string(),
            status: gate_a_status,
            rationale: if gate_a_status == GateStatusKind::Pass {
                "Structural graph is connected, supported, and free of unverified gaps or mechanisms.".to_string()
            } else {
                "Physical topology contains unresolved disconnections, near-coincident gaps, or modeling defects.".to_string()
            },
            blocking_reasons: gate_a_blockers,
            required_evidence: vec![
                "Continuous load-path verification & calibrated semi-rigid joint specifications".to_string(),
                "Clarification of architectural floor plates vs structural diaphragms".to_string(),
            ],
        },
        EngineeringGateVerdict {
            gate_id: "Gate B".to_string(),
            title: "Material Calibration".to_string(),
            status: gate_b_status,
            rationale: if gate_b_status == GateStatusKind::Pass {
                "All constitutive parameters, orthotropic constants, and densities are experimentally measured and consistent.".to_string()
            } else {
                "Experimental balsa/glue property calibration and isotropic-G / orthotropic-3D resolution are incomplete.".to_string()
            },
            blocking_reasons: gate_b_blockers,
            required_evidence: vec![
                "Experimental coupon measurements for balsa sticks/panels (E1, E2, E3, G12, G13, G23, nu, rho, strengths)".to_string(),
                "Explicit resolution of balsa shear modulus (180 MPa vs isotropic 1230.8 MPa)".to_string(),
            ],
        },
        EngineeringGateVerdict {
            gate_id: "Gate C".to_string(),
            title: "Real KYH Inputs".to_string(),
            status: gate_c_status,
            rationale: if gate_c_status == GateStatusKind::Pass {
                "Verified official competition accelerograms, units, dt, and excitation axes present.".to_string()
            } else {
                "Verified competition KYH1/KYH2/KYH3 earthquake records are absent or excitation axis/time-step configuration is inconsistent.".to_string()
            },
            blocking_reasons: earthquake_inputs.blocking_reasons.clone(),
            required_evidence: vec![
                "Official DASK KYH1 (final Day-1) and KYH2/KYH3 time-history files with verified source URL/hash, units, and dt".to_string(),
                "Confirmed excitation axis aligned parallel to bridge span axis per DASK Spec §6.3".to_string(),
            ],
        },
        EngineeringGateVerdict {
            gate_id: "Gate D".to_string(),
            title: "Solver & Numerical Verification".to_string(),
            status: gate_d_status,
            rationale: if gate_d_status == GateStatusKind::Pass {
                "FE model readback matches canonical spec and numerical solution checks passed without zero-energy mechanisms.".to_string()
            } else {
                "Model readback, numerical stability (modal f1 > 0), or provenance seal did not pass.".to_string()
            },
            blocking_reasons: gate_d_blockers,
            required_evidence: vec![
                "Closed-loop SAP2000 model readback verification across joints, masses, connectivity, sections, and orthotropic properties".to_string(),
                "Positive modal eigenvalues and independent analytical/equilibrium cross-checks".to_string(),
            ],
        },
        EngineeringGateVerdict {
            gate_id: "Gate E".to_string(),
            title: "Engineering Acceptance".to_string(),
            status: gate_e_status,
            rationale: if overall_engineering_checked {
                "All technical gates (A–D) and hash-bound human engineering review satisfied.".to_string()
            } else {
                "EngineeringChecked cannot be granted while any prerequisite gate (A–D) is Blocked/Failed or review is missing.".to_string()
            },
            blocking_reasons: gate_e_blockers,
            required_evidence: vec![
                "Gate A = Pass, Gate B = Pass, Gate C = Pass, Gate D = Pass".to_string(),
                "Signed HumanEngineeringReview bound to final model_sha256 and result_bundle_sha256".to_string(),
            ],
        },
    ];

    DaskEngineeringReadinessSummary {
        schema_version: DASK_READINESS_SCHEMA_VERSION.to_string(),
        model_name: ext.base.metadata.model_name.clone(),
        model_sha256,
        topology,
        materials,
        earthquake_inputs,
        verification_separation: VerificationSeparationSummary {
            software_execution,
            model_consistency,
            input_data_validity,
            numerical_verification,
            engineering_acceptance,
        },
        gates,
        overall_engineering_checked,
    }
}

fn has_valid_hash_review(review: Option<&HumanEngineeringReview>, model_sha256: &str) -> bool {
    review.is_some_and(|r| {
        r.approved
            && !r.reviewer_name.trim().is_empty()
            && r.reviewed_model_sha256.eq_ignore_ascii_case(model_sha256)
    })
}
