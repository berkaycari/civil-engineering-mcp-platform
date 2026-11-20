//! 2D Intersection, OSNAP Extraction (`#76`) and Spatial Topology QA (`#82`) on DXF documents.

use crate::cad_model::{convert_dxf_entity, resolve_drawing_units, DxfCadEntity, DxfCadEntityKind};
use crate::error::DxfError;
use crate::query::load_dxf_document;
use crate::units::DxfDrawingUnits;
use cemp_geometry::topology2d::{
    audit_topology_2d, compute_curve_intersections_2d, extract_osnap_points_2d, Curve2d,
    ExtendMode, IntersectionKind2d, OsnapKind, Pt2, TopologyAuditEntity, TopologyCollisionFinding,
    TopologyDuplicateFinding, TopologyNearGapFinding, TopologyOvershootFinding, Vertex2d,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfCurveIntersection {
    pub handle_a: String,
    pub handle_b: String,
    pub kind: IntersectionKind2d,
    pub point_m: [f64; 3],
    pub param_a: Option<f64>,
    pub param_b: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfOsnapPoint {
    pub handle: String,
    pub entity_type: String,
    pub osnap_kind: OsnapKind,
    pub point_m: [f64; 3],
    pub tangent_deg: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfMeasureAndAnalyzeReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub analyzed_handles: Vec<String>,
    pub pairwise_intersections: Vec<DxfCurveIntersection>,
    pub osnap_points: Vec<DxfOsnapPoint>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfTopologyQaReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub evaluated_entities: usize,
    pub skipped_unsupported_entities: usize,
    pub duplicate_pairs: Vec<TopologyDuplicateFinding>,
    pub collinear_overlap_pairs: Vec<TopologyDuplicateFinding>,
    pub near_gap_pairs: Vec<TopologyNearGapFinding>,
    pub dangling_overshoots: Vec<TopologyOvershootFinding>,
    pub annotation_collisions: Vec<TopologyCollisionFinding>,
    pub total_findings: usize,
    pub is_clean: bool,
    pub warnings: Vec<String>,
}

pub(crate) fn cad_entity_to_curve2d(cad: &DxfCadEntity) -> Option<Curve2d> {
    match &cad.kind {
        DxfCadEntityKind::Line { start, end, .. } => Some(Curve2d::Line {
            start: Pt2 {
                x: start.x.value(),
                y: start.y.value(),
            },
            end: Pt2 {
                x: end.x.value(),
                y: end.y.value(),
            },
        }),
        DxfCadEntityKind::Circle {
            center, radius_m, ..
        } => Some(Curve2d::Circle {
            center: Pt2 {
                x: center.x.value(),
                y: center.y.value(),
            },
            radius: *radius_m,
        }),
        DxfCadEntityKind::Arc {
            center,
            radius_m,
            start_angle_rad,
            end_angle_rad,
            ..
        } => Some(Curve2d::Arc {
            center: Pt2 {
                x: center.x.value(),
                y: center.y.value(),
            },
            radius: *radius_m,
            start_angle_rad: *start_angle_rad,
            end_angle_rad: *end_angle_rad,
        }),
        DxfCadEntityKind::LwPolyline {
            vertices,
            is_closed,
            ..
        } => Some(Curve2d::LwPolyline {
            vertices: vertices
                .iter()
                .map(|v| Vertex2d {
                    x: v.x_m,
                    y: v.y_m,
                    bulge: v.bulge,
                })
                .collect(),
            closed: *is_closed,
        }),
        DxfCadEntityKind::Ellipse {
            center,
            major_axis_m,
            minor_axis_ratio,
            start_parameter,
            end_parameter,
            ..
        } => Some(Curve2d::Ellipse {
            center: Pt2 {
                x: center.x.value(),
                y: center.y.value(),
            },
            major_axis: Pt2 {
                x: major_axis_m[0],
                y: major_axis_m[1],
            },
            radius_ratio: *minor_axis_ratio,
            start_angle_rad: *start_parameter,
            end_angle_rad: *end_parameter,
        }),
        DxfCadEntityKind::Ray {
            base_point,
            direction_vector,
        } => Some(Curve2d::Ray {
            base: Pt2 {
                x: base_point.x.value(),
                y: base_point.y.value(),
            },
            dir: Pt2 {
                x: direction_vector[0],
                y: direction_vector[1],
            },
        }),
        DxfCadEntityKind::XLine {
            base_point,
            direction_vector,
        } => Some(Curve2d::XLine {
            base: Pt2 {
                x: base_point.x.value(),
                y: base_point.y.value(),
            },
            dir: Pt2 {
                x: direction_vector[0],
                y: direction_vector[1],
            },
        }),
        DxfCadEntityKind::Spline {
            fit_points,
            control_points,
            is_closed,
            ..
        } => Some(Curve2d::Spline {
            fit_points: fit_points
                .iter()
                .map(|p| Pt2 {
                    x: p.x.value(),
                    y: p.y.value(),
                })
                .collect(),
            control_points: control_points
                .iter()
                .map(|p| Pt2 {
                    x: p.x.value(),
                    y: p.y.value(),
                })
                .collect(),
            closed: *is_closed,
        }),
        _ => None,
    }
}

/// Computes pairwise 2D intersections & OSNAP coordinates across DXF entities (`#76`).
#[allow(clippy::too_many_arguments)]
pub fn analyze_dxf_intersections_and_osnaps(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    handles: &[String],
    layer: Option<&str>,
    extend_mode: ExtendMode,
    osnap_kinds: &[OsnapKind],
    reference_point_m: Option<[f64; 2]>,
    tolerance_m: f64,
) -> Result<DxfMeasureAndAnalyzeReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();
    let target_set: BTreeSet<String> = handles
        .iter()
        .map(|h| {
            h.trim()
                .trim_start_matches("0x")
                .trim_start_matches("0X")
                .to_ascii_uppercase()
        })
        .collect();

    let mut targets: Vec<(String, String, Curve2d)> = Vec::new();
    let mut warnings = Vec::new();
    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let Some(ref h) = cad.handle else { continue };
        if !target_set.is_empty() && !target_set.contains(&h.to_ascii_uppercase()) {
            continue;
        }
        if target_set.is_empty() && layer.is_some_and(|l| !cad.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        if let Some(curve) = cad_entity_to_curve2d(&cad) {
            targets.push((h.clone(), cad.entity_type, curve));
        } else {
            warnings.push(format!(
                "Entity '{h}' ({}) is skipped for curve intersection/OSNAP analysis",
                cad.entity_type
            ));
        }
    }

    let ref_pt = reference_point_m.map(|[x, y]| Pt2 { x, y });
    let mut pairwise_intersections = Vec::new();
    let mut osnap_points = Vec::new();

    for (h, etype, curve) in &targets {
        for snap in extract_osnap_points_2d(curve, osnap_kinds, ref_pt, tolerance_m)? {
            osnap_points.push(DxfOsnapPoint {
                handle: h.clone(),
                entity_type: etype.clone(),
                osnap_kind: snap.kind,
                point_m: [snap.point.x, snap.point.y, 0.0],
                tangent_deg: snap.tangent_deg,
            });
        }
    }

    for i in 0..targets.len() {
        for j in (i + 1)..targets.len() {
            let (ref ha, _, ref ca) = targets[i];
            let (ref hb, _, ref cb) = targets[j];
            for hit in compute_curve_intersections_2d(ca, cb, extend_mode, tolerance_m)? {
                pairwise_intersections.push(DxfCurveIntersection {
                    handle_a: ha.clone(),
                    handle_b: hb.clone(),
                    kind: hit.kind,
                    point_m: [hit.point.x, hit.point.y, 0.0],
                    param_a: hit.param_a,
                    param_b: hit.param_b,
                });
            }
        }
    }

    Ok(DxfMeasureAndAnalyzeReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        analyzed_handles: targets.into_iter().map(|(h, _, _)| h).collect(),
        pairwise_intersections,
        osnap_points,
        warnings,
    })
}

/// Runs headless DXF topology gap, overlap, overshoot & annotation-collision QA (`#82`).
#[allow(clippy::too_many_arguments)]
pub fn audit_dxf_topology_gaps_overlaps_and_collisions(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    layer: Option<&str>,
    duplicate_tolerance_m: f64,
    gap_min_tolerance_m: f64,
    gap_max_threshold_m: f64,
    overshoot_max_length_m: f64,
    check_annotation_collisions: bool,
    limit: usize,
) -> Result<DxfTopologyQaReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut audit_entities = Vec::new();
    let mut skipped_unsupported = doc.raw_scan.model_unsupported.len();
    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        if crate::raw_scan::classify_dxf_entity(&cad.entity_type, doc.raw_scan.is_ascii)
            == crate::raw_scan::DxfEntitySupportClass::UnsupportedRawPreserved
        {
            continue;
        }
        if layer.is_some_and(|l| !cad.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        let Some(ref handle) = cad.handle else {
            skipped_unsupported += 1;
            continue;
        };
        let curve = cad_entity_to_curve2d(&cad);
        let bbox = cad.bbox.map(|b| {
            (
                Pt2 {
                    x: b.min.x.value(),
                    y: b.min.y.value(),
                },
                Pt2 {
                    x: b.max.x.value(),
                    y: b.max.y.value(),
                },
            )
        });
        audit_entities.push(TopologyAuditEntity {
            handle: handle.clone(),
            layer: cad.layer,
            entity_type: cad.entity_type,
            curve,
            bbox,
        });
    }

    let rep = audit_topology_2d(
        &audit_entities,
        duplicate_tolerance_m,
        gap_min_tolerance_m,
        gap_max_threshold_m,
        overshoot_max_length_m,
        check_annotation_collisions,
        limit.max(1),
    );
    let total_findings = rep.duplicate_pairs.len()
        + rep.collinear_overlap_pairs.len()
        + rep.near_gap_pairs.len()
        + rep.dangling_overshoots.len()
        + rep.annotation_collisions.len();
    Ok(DxfTopologyQaReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        evaluated_entities: rep.evaluated_count,
        skipped_unsupported_entities: skipped_unsupported + rep.skipped_count,
        duplicate_pairs: rep.duplicate_pairs,
        collinear_overlap_pairs: rep.collinear_overlap_pairs,
        near_gap_pairs: rep.near_gap_pairs,
        dangling_overshoots: rep.dangling_overshoots,
        annotation_collisions: rep.annotation_collisions,
        total_findings,
        is_clean: total_findings == 0,
        warnings: Vec::new(),
    })
}
