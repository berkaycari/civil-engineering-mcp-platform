//! # DASK Engineering Readiness Cross-Check & Gate Audit
//!
//! Connects source DASK `engineering-v1` fabrication/design models (`DaskModel`) with
//! CEMP's canonical [`ExtendedStructuralModel`] readiness auditors in `cemp-structural`.
//! Never mutates original DASK competition files or fabricates missing parameters.

use crate::schema::DaskModel;
use cemp_structural::{
    evaluate_engineering_readiness_gates, DaskEngineeringReadinessSummary,
    EarthquakeRecordMetadata, ExcitationAxis, ExtendedStructuralModel, ReadbackConsistencySummary,
    SolverNumericalObservations, StructuralVerificationReport, TopologyAuditConfig,
    VerificationEvidenceContext, DASK_READINESS_SCHEMA_VERSION,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Breakdown of adhesive/contact joints in the source DASK fabrication model vs translated joints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskSourceJointSummary {
    pub total_joints: usize,
    pub joint_kind_counts: BTreeMap<String, usize>,
    pub skipped_other_joints: usize,
    pub modeled_semi_rigid_joints: usize,
    pub note: String,
}

/// Summary of competition test hardware boxes (ballast plates, weight rods, sensor plates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskSourceHardwareItem {
    pub id: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<String>,
    pub size_mm: [f64; 3],
    pub center_mm: [f64; 3],
    pub is_mass_contributing: bool,
}

/// Bridge axis determination used to validate DASK Spec §6.3 shake-table orientation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskBridgeAxisInference {
    pub bridge_part_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inferred_span_axis: Option<ExcitationAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_x_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_y_m: Option<f64>,
    pub rationale: String,
}

/// Cross-audit between raw DASK source JSON and canonical `ExtendedStructuralModel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskSourceCrossCheckSummary {
    pub source_part_count: usize,
    pub part_role_counts: BTreeMap<String, usize>,
    pub source_joint_summary: DaskSourceJointSummary,
    pub floor_plate_count: usize,
    pub floor_plates_without_structural_thickness: usize,
    pub floor_plate_note: String,
    pub hardware_items: Vec<DaskSourceHardwareItem>,
    pub modeled_nodal_mass_count: usize,
    pub modeled_total_translational_mass_kg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_mass_omission_warning: Option<String>,
    pub bridge_axis_inference: DaskBridgeAxisInference,
}

/// Full DASK readiness report combining source cross-check and Workstreams A–D / Gates A–E.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskFullReadinessReport {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cross_check: Option<DaskSourceCrossCheckSummary>,
    pub structural_readiness: DaskEngineeringReadinessSummary,
}

/// Computes read-only SHA-256 hex digest of an input file without modifying it.
pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| {
        format!(
            "Failed to read '{}' for SHA-256 verification: {e}",
            path.display()
        )
    })?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

/// Infers bridge axis orientation and cross-checks DASK fabrication source elements against `ext`.
pub fn cross_check_dask_source_vs_extended(
    dask: &DaskModel,
    ext: &ExtendedStructuralModel,
) -> DaskSourceCrossCheckSummary {
    let mut part_role_counts = BTreeMap::new();
    let mut bridge_part_count = 0usize;
    let mut bridge_node_ids = BTreeSet::new();

    let node_coords_m: BTreeMap<&str, [f64; 3]> = dask
        .nodes
        .iter()
        .map(|n| {
            (
                n.id.as_str(),
                [
                    n.position[0] / 1000.0,
                    n.position[1] / 1000.0,
                    n.position[2] / 1000.0,
                ],
            )
        })
        .collect();

    for p in &dask.parts {
        *part_role_counts.entry(p.role.clone()).or_insert(0) += 1;
        if p.role.eq_ignore_ascii_case("bridge") || p.id.starts_with("KP") {
            bridge_part_count += 1;
            if let Some(a) = &p.node_a {
                bridge_node_ids.insert(a.as_str());
            }
            if let Some(b) = &p.node_b {
                bridge_node_ids.insert(b.as_str());
            }
            for nid in &p.polygon_node_ids {
                bridge_node_ids.insert(nid.as_str());
            }
        }
    }

    let mut joint_kind_counts = BTreeMap::new();
    for j in &dask.joints {
        *joint_kind_counts.entry(j.kind.clone()).or_insert(0) += 1;
    }
    let skipped_other_joints = joint_kind_counts.get("other").copied().unwrap_or(0);
    let source_joint_summary = DaskSourceJointSummary {
        total_joints: dask.joints.len(),
        joint_kind_counts,
        skipped_other_joints,
        modeled_semi_rigid_joints: ext.semi_rigid_joints.len(),
        note: format!(
            "Source model declares {} glued joints ({} kind='other'); {} were mapped as SemiRigidJoints in ExtendedStructuralModel and 0 are coupled as solver springs/links in SAP2000 build spec.",
            dask.joints.len(),
            skipped_other_joints,
            ext.semi_rigid_joints.len()
        ),
    };

    let plates = dask.floor_plates.as_deref().unwrap_or(&[]);
    let floor_plates_without_structural_thickness = plates
        .iter()
        .filter(|fp| {
            !fp.extra_fields.contains_key("thicknessMm")
                && !fp.extra_fields.contains_key("thickness_mm")
        })
        .count();

    let mut hardware_items = Vec::new();
    let mut has_ballast_or_rods = false;
    if let Some(gd) = &dask.geometry_details {
        for hw in &gd.hardware {
            let role_l = hw.role.to_ascii_lowercase();
            let is_mass = role_l.contains("metal")
                || role_l.contains("ply")
                || role_l.contains("weight")
                || role_l.contains("accel")
                || role_l.contains("plate");
            if is_mass {
                has_ballast_or_rods = true;
            }
            hardware_items.push(DaskSourceHardwareItem {
                id: hw.id.clone(),
                role: hw.role.clone(),
                tower: hw.tower.clone(),
                size_mm: hw.size_mm,
                center_mm: hw.center,
                is_mass_contributing: is_mass,
            });
        }
    }

    let modeled_total_translational_mass_kg: f64 = ext
        .nodal_masses
        .iter()
        .map(|nm| (nm.mass_x.value() + nm.mass_y.value() + nm.mass_z.value()) / 3.0)
        .sum();
    let hardware_mass_omission_warning = if has_ballast_or_rods
        && modeled_total_translational_mass_kg < 1.0
    {
        Some(format!(
            "{} competition hardware boxes (roof steel/ply plates, threaded weight rods, accelerometer block; typically ~3.5+ kg) appear in geometryDetails.hardware, while ExtendedStructuralModel.nodal_masses sums to only {:.4} kg (balsa panels only).",
            hardware_items.len(),
            modeled_total_translational_mass_kg
        ))
    } else {
        None
    };

    let bridge_axis_inference = if bridge_node_ids.len() >= 2 {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for nid in bridge_node_ids {
            if let Some(c) = node_coords_m.get(nid) {
                min_x = min_x.min(c[0]);
                max_x = max_x.max(c[0]);
                min_y = min_y.min(c[1]);
                max_y = max_y.max(c[1]);
            }
        }
        let span_x = (max_x - min_x).max(0.0);
        let span_y = (max_y - min_y).max(0.0);
        let inferred = if span_x > span_y * 1.15 {
            Some(ExcitationAxis::GlobalX)
        } else if span_y > span_x * 1.15 {
            Some(ExcitationAxis::GlobalY)
        } else {
            None
        };
        DaskBridgeAxisInference {
            bridge_part_count,
            inferred_span_axis: inferred,
            span_x_m: Some(span_x),
            span_y_m: Some(span_y),
            rationale: format!(
                "DASK Spec §6.3 states 'Sarsma yönü köprü akslarına paralel olacaktır'; {} bridge parts span dx={:.4} m vs dy={:.4} m -> expected shake-table axis={:?}.",
                bridge_part_count, span_x, span_y, inferred
            ),
        }
    } else {
        DaskBridgeAxisInference {
            bridge_part_count,
            inferred_span_axis: None,
            span_x_m: None,
            span_y_m: None,
            rationale: "Insufficient bridge parts to infer span axis from DASK source.".to_string(),
        }
    };

    DaskSourceCrossCheckSummary {
        source_part_count: dask.parts.len(),
        part_role_counts,
        source_joint_summary,
        floor_plate_count: plates.len(),
        floor_plates_without_structural_thickness,
        floor_plate_note: format!(
            "{} floorPlates ({} without explicit structural thickness/material, boundaryBasis typically 'outer-face') are mapped into surfaces in ExtendedStructuralModel.",
            plates.len(),
            floor_plates_without_structural_thickness
        ),
        hardware_items,
        modeled_nodal_mass_count: ext.nodal_masses.len(),
        modeled_total_translational_mass_kg,
        hardware_mass_omission_warning,
        bridge_axis_inference,
    }
}

/// Runs the complete DASK engineering readiness evaluation (source cross-check + Workstreams A–D).
#[allow(clippy::too_many_arguments)]
pub fn audit_dask_engineering_readiness(
    dask: Option<&DaskModel>,
    ext: &ExtendedStructuralModel,
    topology_cfg: &TopologyAuditConfig,
    verification_ctx: &VerificationEvidenceContext,
    eq_metadata: &[EarthquakeRecordMetadata],
    expected_shake_axis_override: Option<ExcitationAxis>,
    allow_synthetic_for_software_test: bool,
    readback: &ReadbackConsistencySummary,
    numerical: &SolverNumericalObservations,
    cemp_report: Option<&StructuralVerificationReport>,
) -> DaskFullReadinessReport {
    let source_cross_check = dask.map(|dm| cross_check_dask_source_vs_extended(dm, ext));
    let expected_axis = expected_shake_axis_override.or_else(|| {
        source_cross_check
            .as_ref()
            .and_then(|s| s.bridge_axis_inference.inferred_span_axis)
    });
    let structural_readiness = evaluate_engineering_readiness_gates(
        ext,
        topology_cfg,
        verification_ctx,
        eq_metadata,
        expected_axis,
        allow_synthetic_for_software_test,
        readback,
        numerical,
        cemp_report,
    );
    DaskFullReadinessReport {
        schema_version: DASK_READINESS_SCHEMA_VERSION.to_string(),
        source_cross_check,
        structural_readiness,
    }
}
