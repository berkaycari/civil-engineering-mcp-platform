//! `SAP-H7` — Normalized result keys, richer stress/section-cut/link records,
//! 3-level mesh convergence evaluation, and row-linked SVG/JSON visual review artifacts.

use crate::sap2000_hardening::h5_authoring_mesh::Sap2000MeshRefinementLevel;
use crate::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Normalized result family discriminator (`SAP-H7`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ResultKind {
    JointDisplacement,
    JointReaction,
    BaseReaction,
    FrameForce,
    ShellForce,
    ShellStress,
    SectionCut,
    GeneralizedDisplacement,
    LinkDeformation,
    ModalPeriod,
}

/// Distinguishes time-series steps from sign-preserving or noncoincident envelopes.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000EnvelopeMode {
    TimeSeriesStep,
    SignPreservingMax,
    SignPreservingMin,
    AbsoluteMaxNonCoincident,
    CoincidentAssociated,
}

/// Shell stress extraction surface (`SAP-H7`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ShellFace {
    Top,
    Bottom,
    Middle,
    MaxSurface,
}

/// Canonical shared result key preserving object/element distinction, units, axes, and step provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000NormalizedResultKey {
    pub object_or_element_id: String,
    pub is_analysis_element: bool,
    pub location_label: String,
    pub output_case_or_combo: String,
    pub step_type: String,
    pub step_number_or_time: Option<f64>,
    pub coordinate_frame: String,
    pub native_unit: Sap2000UnitPreset,
    pub result_kind: Sap2000ResultKind,
    pub envelope_mode: Sap2000EnvelopeMode,
    pub shell_face: Option<Sap2000ShellFace>,
}

/// Single normalized signed result row tied to a specific model revision hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000NormalizedResultRow {
    pub row_id: String,
    pub key: Sap2000NormalizedResultKey,
    pub component: String,
    pub value: f64,
    pub si_unit: String,
    pub source_model_sha256: String,
}

/// Shell stress record with explicit face and coordinate axes (`SAP-H7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ShellStressRecord {
    pub area_name: String,
    pub element_name: String,
    pub output_case: String,
    pub face: Sap2000ShellFace,
    pub s11_pa: f64,
    pub s22_pa: f64,
    pub s12_pa: f64,
    pub s_vm_pa: f64,
}

/// Section-cut resultant record (`SAP-H7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SectionCutRecord {
    pub section_cut_name: String,
    pub output_case: String,
    pub f1_n: f64,
    pub f2_n: f64,
    pub f3_n: f64,
    pub m1_nm: f64,
    pub m2_nm: f64,
    pub m3_nm: f64,
}

/// Native SAP2000 result summary for a single refinement level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000MeshLevelResult {
    pub level: Sap2000MeshRefinementLevel,
    pub element_size_m: f64,
    pub solve_completed: bool,
    pub quantities: BTreeMap<String, f64>,
    #[serde(default)]
    pub mode_mac_scores: BTreeMap<String, f64>,
}

/// Fixture-specific mesh convergence criterion (`SAP-H7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ConvergenceCriterion {
    pub quantity_name: String,
    pub unit: String,
    pub abs_tol: f64,
    pub rel_tol: f64,
    pub singular_or_mesh_sensitive: bool,
    pub min_mac_threshold: Option<f64>,
}

/// Convergence status for an individual tracked engineering quantity.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ConvergenceStatus {
    Converged,
    NotConverged,
    Inconclusive,
}

/// Per-quantity comparison across Coarse, Medium, and Fine mesh runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000QuantityConvergenceFinding {
    pub quantity_name: String,
    pub unit: String,
    pub coarse_value: f64,
    pub medium_value: f64,
    pub fine_value: f64,
    pub delta_coarse_to_medium_abs: f64,
    pub delta_medium_to_fine_abs: f64,
    pub delta_medium_to_fine_rel: f64,
    pub status: Sap2000ConvergenceStatus,
    pub reason: String,
}

/// Three-level mesh convergence study report (`SAP-H7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000MeshConvergenceReport {
    pub fixture_id: String,
    pub overall_converged: bool,
    pub converged_count: usize,
    pub inconclusive_count: usize,
    pub not_converged_count: usize,
    pub findings: Vec<Sap2000QuantityConvergenceFinding>,
}

/// Compares completed Coarse/Medium/Fine mesh results against fixture tolerances,
/// flagging failed solves, ambiguous mode matches, and singular quantities as `Inconclusive`.
pub fn evaluate_mesh_convergence(
    fixture_id: impl Into<String>,
    levels: &[Sap2000MeshLevelResult],
    criteria: &[Sap2000ConvergenceCriterion],
) -> Result<Sap2000MeshConvergenceReport, String> {
    let find_level = |target: Sap2000MeshRefinementLevel| {
        levels
            .iter()
            .find(|l| l.level == target)
            .ok_or_else(|| format!("Missing mesh level {:?} in convergence study", target))
    };
    let coarse = find_level(Sap2000MeshRefinementLevel::Coarse)?;
    let medium = find_level(Sap2000MeshRefinementLevel::Medium)?;
    let fine = find_level(Sap2000MeshRefinementLevel::Fine)?;

    let mut findings = Vec::with_capacity(criteria.len());
    let mut converged_count = 0usize;
    let mut inconclusive_count = 0usize;
    let mut not_converged_count = 0usize;

    for c in criteria {
        if !c.abs_tol.is_finite() || !c.rel_tol.is_finite() || c.abs_tol <= 0.0 || c.rel_tol < 0.0 {
            return Err(format!(
                "Invalid convergence tolerance on '{}'",
                c.quantity_name
            ));
        }
        let vc = coarse
            .quantities
            .get(&c.quantity_name)
            .copied()
            .unwrap_or(f64::NAN);
        let vm = medium
            .quantities
            .get(&c.quantity_name)
            .copied()
            .unwrap_or(f64::NAN);
        let vf = fine
            .quantities
            .get(&c.quantity_name)
            .copied()
            .unwrap_or(f64::NAN);

        let all_solved = coarse.solve_completed && medium.solve_completed && fine.solve_completed;
        let all_finite = vc.is_finite() && vm.is_finite() && vf.is_finite();

        if !all_solved || !all_finite {
            inconclusive_count += 1;
            findings.push(Sap2000QuantityConvergenceFinding {
                quantity_name: c.quantity_name.clone(),
                unit: c.unit.clone(),
                coarse_value: vc,
                medium_value: vm,
                fine_value: vf,
                delta_coarse_to_medium_abs: 0.0,
                delta_medium_to_fine_abs: 0.0,
                delta_medium_to_fine_rel: 0.0,
                status: Sap2000ConvergenceStatus::Inconclusive,
                reason: "Incomplete solve or missing/non-finite quantity across refinement levels"
                    .to_string(),
            });
            continue;
        }

        let d_cm = (vm - vc).abs();
        let d_mf = (vf - vm).abs();
        let denom = vf.abs().max(1e-12);
        let rel_mf = d_mf / denom;

        let mac_ambiguous = if let Some(min_mac) = c.min_mac_threshold {
            let m_mac = fine
                .mode_mac_scores
                .get(&c.quantity_name)
                .copied()
                .unwrap_or(1.0);
            m_mac < min_mac
        } else {
            false
        };

        let within_tol = d_mf <= c.abs_tol || rel_mf <= c.rel_tol;

        let (status, reason) = if mac_ambiguous {
            inconclusive_count += 1;
            (
                Sap2000ConvergenceStatus::Inconclusive,
                "Mode shape correlation (MAC) fell below ambiguity threshold".to_string(),
            )
        } else if c.singular_or_mesh_sensitive && !within_tol && d_mf >= d_cm {
            inconclusive_count += 1;
            (
                Sap2000ConvergenceStatus::Inconclusive,
                "Mesh-sensitive or singular quantity did not stabilize monotonically upon refinement"
                    .to_string(),
            )
        } else if within_tol {
            converged_count += 1;
            (
                Sap2000ConvergenceStatus::Converged,
                format!("Medium->Fine delta {rel_mf:.5} within tolerance"),
            )
        } else {
            not_converged_count += 1;
            (
                Sap2000ConvergenceStatus::NotConverged,
                format!("Medium->Fine delta ({d_mf:.5} abs, {rel_mf:.5} rel) exceeded tolerance"),
            )
        };

        findings.push(Sap2000QuantityConvergenceFinding {
            quantity_name: c.quantity_name.clone(),
            unit: c.unit.clone(),
            coarse_value: vc,
            medium_value: vm,
            fine_value: vf,
            delta_coarse_to_medium_abs: d_cm,
            delta_medium_to_fine_abs: d_mf,
            delta_medium_to_fine_rel: rel_mf,
            status,
            reason,
        });
    }

    Ok(Sap2000MeshConvergenceReport {
        fixture_id: fixture_id.into(),
        overall_converged: not_converged_count == 0
            && inconclusive_count == 0
            && converged_count > 0,
        converged_count,
        inconclusive_count,
        not_converged_count,
        findings,
    })
}

/// Supported visual review artifact kinds (`SAP-H7`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000VisualPlotKind {
    UndeformedDeformedOverlay,
    ModeShape,
    FrameForceDiagram,
    ShellStressContour,
}

/// Plotted data point strictly tied to a verified result row (`SAP-H7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000VisualSamplePoint {
    pub label: String,
    pub x_m: f64,
    pub y_m: f64,
    pub z_m: f64,
    pub dx_m: f64,
    pub dy_m: f64,
    pub dz_m: f64,
    pub scalar_value: f64,
    pub source_row_id: String,
    pub interpolated: bool,
}

/// Input specification for generating deterministic SVG + JSON visual review artifacts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000VisualReviewSpec {
    pub plot_id: String,
    pub kind: Sap2000VisualPlotKind,
    pub case_or_combo: String,
    pub step_label: String,
    pub axes_label: String,
    pub component_label: String,
    pub shell_face: Option<Sap2000ShellFace>,
    pub unit_label: String,
    pub deformation_magnification: f64,
    pub modal_normalization: Option<String>,
    pub model_sha256: String,
    pub samples: Vec<Sap2000VisualSamplePoint>,
}

/// Generated visual review artifact pair (SVG + JSON metadata) with provenance hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000VisualReviewArtifact {
    pub plot_id: String,
    pub kind: Sap2000VisualPlotKind,
    pub svg_content: String,
    pub svg_sha256: String,
    pub metadata_json: String,
    pub metadata_sha256: String,
    pub linked_row_ids: Vec<String>,
    pub has_interpolated_values: bool,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Generates deterministic SVG and linked JSON visual review artifacts from verified
/// SAP2000 result rows, verifying row lineage and coordinate/scalar finiteness (`SAP-H7`).
pub fn generate_visual_review_artifact(
    spec: &Sap2000VisualReviewSpec,
    verified_rows: &[Sap2000NormalizedResultRow],
) -> Result<Sap2000VisualReviewArtifact, String> {
    if spec.plot_id.trim().is_empty() || spec.samples.is_empty() {
        return Err("Visual review spec requires non-empty plot_id and samples".to_string());
    }
    if !spec.deformation_magnification.is_finite() || spec.deformation_magnification <= 0.0 {
        return Err("deformation_magnification must be finite > 0".to_string());
    }

    let rows_by_id: BTreeMap<&str, &Sap2000NormalizedResultRow> = verified_rows
        .iter()
        .map(|r| (r.row_id.as_str(), r))
        .collect();

    let mut linked_row_ids = BTreeSet::new();
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_z = f64::MAX;
    let mut max_z = f64::MIN;
    let mut min_val = f64::MAX;
    let mut max_val = f64::MIN;
    let mut has_interpolated = false;

    for s in &spec.samples {
        let coords = [s.x_m, s.y_m, s.z_m, s.dx_m, s.dy_m, s.dz_m, s.scalar_value];
        if coords.iter().any(|v| !v.is_finite()) {
            return Err(format!(
                "Visual sample '{}' contains non-finite numbers",
                s.label
            ));
        }
        let row = rows_by_id.get(s.source_row_id.as_str()).ok_or_else(|| {
            format!(
                "Visual sample '{}' references unknown result row '{}'",
                s.label, s.source_row_id
            )
        })?;
        if row.source_model_sha256 != spec.model_sha256 {
            return Err(format!(
                "Result row '{}' belongs to model SHA '{}', expected '{}'",
                row.row_id, row.source_model_sha256, spec.model_sha256
            ));
        }
        linked_row_ids.insert(row.row_id.clone());
        has_interpolated |= s.interpolated;

        let def_x = s.x_m + s.dx_m * spec.deformation_magnification;
        let def_z = s.z_m + s.dz_m * spec.deformation_magnification;
        min_x = min_x.min(s.x_m).min(def_x);
        max_x = max_x.max(s.x_m).max(def_x);
        min_z = min_z.min(s.z_m).min(def_z);
        max_z = max_z.max(s.z_m).max(def_z);
        min_val = min_val.min(s.scalar_value);
        max_val = max_val.max(s.scalar_value);
    }

    let span_x = (max_x - min_x).max(1.0);
    let span_z = (max_z - min_z).max(1.0);
    let to_px = |x: f64, z: f64| -> (f64, f64) {
        let px = 60.0 + ((x - min_x) / span_x) * 480.0;
        let py = 320.0 - ((z - min_z) / span_z) * 220.0;
        (px, py)
    };

    let undef_pts: Vec<String> = spec
        .samples
        .iter()
        .map(|s| {
            let (px, py) = to_px(s.x_m, s.z_m);
            format!("{px:.2},{py:.2}")
        })
        .collect();
    let def_pts: Vec<String> = spec
        .samples
        .iter()
        .map(|s| {
            let (px, py) = to_px(
                s.x_m + s.dx_m * spec.deformation_magnification,
                s.z_m + s.dz_m * spec.deformation_magnification,
            );
            format!("{px:.2},{py:.2}")
        })
        .collect();

    let face_str = spec
        .shell_face
        .map(|f| format!("{f:?}"))
        .unwrap_or_else(|| "N/A".to_string());
    let svg_content = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"400\" viewBox=\"0 0 640 400\">\n\
         <rect width=\"640\" height=\"400\" fill=\"#0f172a\"/>\n\
         <text x=\"20\" y=\"28\" fill=\"#e2e8f0\" font-size=\"14\" font-family=\"monospace\">CEMP SAP2000 {:?} | {} ({}) | {} [{}]</text>\n\
         <text x=\"20\" y=\"48\" fill=\"#94a3b8\" font-size=\"11\" font-family=\"monospace\">Axes: {} | Face: {} | Mag: {:.2}x | Range: [{:.4}, {:.4}] {} | Interpolated: {}</text>\n\
         <polyline fill=\"none\" stroke=\"#64748b\" stroke-width=\"2\" stroke-dasharray=\"4,4\" points=\"{}\"/>\n\
         <polyline fill=\"none\" stroke=\"#38bdf8\" stroke-width=\"2.5\" points=\"{}\"/>\n\
         </svg>",
        spec.kind,
        spec.case_or_combo,
        spec.step_label,
        spec.component_label,
        spec.unit_label,
        spec.axes_label,
        face_str,
        spec.deformation_magnification,
        min_val,
        max_val,
        spec.unit_label,
        has_interpolated,
        undef_pts.join(" "),
        def_pts.join(" "),
    );

    let linked_vec: Vec<String> = linked_row_ids.into_iter().collect();
    let metadata = serde_json::json!({
        "plot_id": spec.plot_id,
        "kind": spec.kind,
        "case_or_combo": spec.case_or_combo,
        "step_label": spec.step_label,
        "axes_label": spec.axes_label,
        "component_label": spec.component_label,
        "shell_face": spec.shell_face,
        "unit_label": spec.unit_label,
        "deformation_magnification": spec.deformation_magnification,
        "modal_normalization": spec.modal_normalization,
        "model_sha256": spec.model_sha256,
        "min_value": min_val,
        "max_value": max_val,
        "has_interpolated_values": has_interpolated,
        "linked_row_ids": linked_vec,
        "samples": spec.samples,
    });
    let metadata_json = serde_json::to_string_pretty(&metadata)
        .map_err(|e| format!("Failed to serialize visual review metadata: {e}"))?;

    Ok(Sap2000VisualReviewArtifact {
        plot_id: spec.plot_id.clone(),
        kind: spec.kind,
        svg_sha256: sha256_hex(svg_content.as_bytes()),
        svg_content,
        metadata_sha256: sha256_hex(metadata_json.as_bytes()),
        metadata_json,
        linked_row_ids: linked_vec,
        has_interpolated_values: has_interpolated,
    })
}
